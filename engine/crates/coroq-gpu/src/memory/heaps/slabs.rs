// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use windows::Win32::Graphics::Direct3D12::*;

mod clear;

pub(super) const LARGEST: u64 = 1 << 20;
const ALIGN: u64 = super::STEP;
const SLACK: u64 = 64 << 20;
const CLEAR_BATCH: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Producer {
    Owned = 0,
    Uploaded = 1,
}

pub(super) fn reuse_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_COPY_SLAB_REUSE").ok().as_deref(), true);
        tracing::info!(
            on,
            "small copies on the card: {} (COROQ_COPY_SLAB_REUSE unset or =1: reusable heaps per producer, freed \
             ranges cleared after their submissions; =0: fresh pieces that are never reused)",
            if on { "reusable heaps" } else { "fresh pieces" }
        );
        on
    })
}

pub(super) fn pc_reuse_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_PC_COPY_REUSE").ok().as_deref(), true);
        tracing::info!(
            on,
            "small copies in the PC's memory: {} (COROQ_PC_COPY_REUSE unset or =1: reusable heaps of 4 MiB, a freed \
             range zeroed by the processor after its submissions; =0: fresh pieces of 16 MiB heaps, never reused)",
            if on { "reusable heaps" } else { "fresh pieces" }
        );
        on
    })
}

pub(super) fn budget_gate_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_COPY_SLAB_BUDGET").ok().as_deref(), false);
        tracing::info!(
            on,
            "small copies on the card: a new reusable heap {} the card's growth gate (COROQ_COPY_SLAB_BUDGET=1 \
             asks it; unset or =0 leaves it to the room checks of the copy heaps)",
            if on { "also asks" } else { "does not ask" }
        );
        on
    })
}

fn switch_on(value: Option<&str>, default: bool) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true" | "yes") => true,
        Some("0" | "off" | "false" | "no") => false,
        _ => default,
    }
}

pub(super) fn capacity(requested: Option<&str>) -> u64 {
    match requested.map(str::trim) {
        Some("8") => 8 << 20,
        Some("16") => 16 << 20,
        _ => 4 << 20,
    }
}

pub(super) const PC_CAPACITY: u64 = 4 << 20;

fn may_grow(live: u64, kept: u64, size: u64, capacity: u64) -> bool {
    kept.saturating_add(capacity) <= live.saturating_add(size).saturating_mul(2).saturating_add(SLACK)
}

#[derive(Default)]
struct Counts {
    live: AtomicU64,
    kept: AtomicU64,
    reserved: AtomicU64,
    dirty: AtomicU64,
    reused: AtomicU64,
    cleared: AtomicU64,
}

struct Book<'a> {
    counts: &'a Counts,
    capacity: u64,
    published: bool,
}

impl Drop for Book<'_> {
    fn drop(&mut self) {
        if self.published {
            self.counts.kept.fetch_sub(self.capacity, Relaxed);
        }
        self.counts.reserved.fetch_sub(self.capacity, Relaxed);
    }
}

struct ReuseHeap<H: 'static> {
    id: u64,
    heap: H,
    size: u64,
    zeroed_hwm: u64,
    free: BTreeMap<u64, u64>,
    live_bytes: u64,
    free_bytes: u64,
    empty_since: Option<u64>,
    _book: Book<'static>,
}

impl<H> ReuseHeap<H> {
    fn candidate(&self, bytes: u64) -> Option<u64> {
        if self.size - self.zeroed_hwm >= bytes {
            return Some(self.zeroed_hwm);
        }
        self.free.iter().find_map(|(&at, &len)| (len >= bytes).then_some(at))
    }

    fn take(&mut self, offset: u64, bytes: u64) -> bool {
        let reused = offset < self.zeroed_hwm;
        if reused {
            let len = self.free.remove(&offset).unwrap_or(bytes);
            if len > bytes {
                self.free.insert(offset + bytes, len - bytes);
            }
        } else {
            self.zeroed_hwm += bytes;
        }
        self.empty_since = None;
        self.live_bytes += bytes;
        self.free_bytes -= bytes;
        reused
    }

    fn retire(&mut self, bytes: u64) {
        self.live_bytes -= bytes;
        if self.live_bytes == 0 {
            self.empty_since = Some(crate::host::moment());
        }
    }

    fn give(&mut self, mut offset: u64, bytes: u64) {
        let mut len = bytes;
        if let Some((&at, &prev)) = self.free.range(..offset).next_back()
            && at + prev == offset
        {
            self.free.remove(&at);
            offset = at;
            len += prev;
        }
        if let Some(next) = self.free.remove(&(offset + len)) {
            len += next;
        }
        self.free.insert(offset, len);
        self.free_bytes += bytes;
    }
}

struct Dirty<H> {
    producer: Producer,
    heap: H,
    heap_id: u64,
    offset: u64,
    bytes: u64,
}

pub(super) struct Slabs<H: 'static> {
    pools: Mutex<([Vec<ReuseHeap<H>>; 2], u64)>,
    counts: Counts,
    dirty: Mutex<Vec<Dirty<H>>>,
    wake: Condvar,
    stopped: AtomicBool,
    over_budget: fn() -> bool,
    zero: Option<fn(&H, u64, u64)>,
}

pub(super) static SLABS: Slabs<Arc<SlabHeap>> = Slabs::new(tight_over_budget, None);
pub(super) static PC_SLABS: Slabs<Arc<SlabHeap>> = Slabs::new(|| false, Some(zero_mapped));

fn tight_over_budget() -> bool {
    crate::memory::card_budget::tight_budget() && crate::memory::card_budget::figures().is_some_and(|f| f.over_budget())
}

impl<H> Slabs<H> {
    const fn new(over_budget: fn() -> bool, zero: Option<fn(&H, u64, u64)>) -> Self {
        Self {
            pools: Mutex::new(([Vec::new(), Vec::new()], 1)),
            counts: Counts {
                live: AtomicU64::new(0),
                kept: AtomicU64::new(0),
                reserved: AtomicU64::new(0),
                dirty: AtomicU64::new(0),
                reused: AtomicU64::new(0),
                cleared: AtomicU64::new(0),
            },
            dirty: Mutex::new(Vec::new()),
            wake: Condvar::new(),
            stopped: AtomicBool::new(false),
            over_budget,
            zero,
        }
    }

    fn pools(&self) -> MutexGuard<'_, ([Vec<ReuseHeap<H>>; 2], u64)> {
        self.pools.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn stats(&self) -> [u64; 3] {
        [&self.counts.live, &self.counts.kept, &self.counts.reserved].map(|c| c.load(Relaxed))
    }

    pub(super) fn line_counts(&self) -> [u64; 4] {
        let heaps = self.pools.try_lock().map_or(0, |p| (p.0[0].len() + p.0[1].len()) as u64);
        [heaps, self.counts.dirty.load(Relaxed), self.counts.reused.swap(0, Relaxed), self.counts.cleared.swap(0, Relaxed)]
    }

    pub(super) fn sweep(&self, idle: impl Fn(u64) -> bool) {
        let Ok(mut pools) = self.pools.try_lock() else { return };
        let mut gone = Vec::new();
        for pool in pools.0.iter_mut() {
            gone.extend(pool.extract_if(.., |h| h.live_bytes == 0 && h.empty_since.is_some_and(&idle)));
        }
        drop(pools);
        drop(gone);
    }

    fn cleaned(&self, producer: Producer, heap_id: u64, offset: u64, bytes: u64) {
        self.counts.dirty.fetch_sub(bytes, Relaxed);
        self.counts.cleared.fetch_add(bytes, Relaxed);
        let mut pools = self.pools();
        if let Some(h) = pools.0[producer as usize].iter_mut().find(|h| h.id == heap_id) {
            h.give(offset, bytes);
        }
    }

    fn take_dirty(&self, most: usize) -> Vec<Dirty<H>> {
        let mut dirty = self.dirty.lock().unwrap_or_else(|e| e.into_inner());
        let n = dirty.len().min(most);
        dirty.drain(..n).collect()
    }
}

impl<H: Clone> Slabs<H> {
    pub(super) fn allocate(
        &'static self,
        producer: Producer,
        size: u64,
        capacity: u64,
        allow: impl FnOnce(u64) -> bool,
        make: impl FnOnce(u64) -> Option<(H, u64)>,
    ) -> Option<Slot<H>> {
        if size == 0 || size > LARGEST {
            return None;
        }
        let bytes = size.next_multiple_of(ALIGN);
        let counts = &self.counts;
        let place = |heaps: &mut Vec<ReuseHeap<H>>| {
            let (h, offset) = heaps
                .iter_mut()
                .filter(|h| h.free_bytes >= bytes)
                .filter_map(|h| h.candidate(bytes).map(|at| (h, at)))
                .min_by_key(|(h, _)| h.free_bytes)?;
            let reused = h.take(offset, bytes);
            if reused {
                counts.reused.fetch_add(1, Relaxed);
            }
            counts.live.fetch_add(bytes, Relaxed);
            Some((Slot { slabs: self, producer, heap: h.heap.clone(), heap_id: h.id, offset, bytes }, reused))
        };
        let zeroed = |(slot, reused): (Slot<H>, bool)| {
            if !reused && let Some(zero) = self.zero {
                zero(&slot.heap, slot.offset, slot.bytes);
            }
            slot
        };
        let mut pools = self.pools();
        if let Some(hit) = place(&mut pools.0[producer as usize]) {
            drop(pools);
            return Some(zeroed(hit));
        }
        if !may_grow(counts.live.load(Relaxed), counts.reserved.load(Relaxed), bytes, capacity) || !allow(capacity) {
            return None;
        }
        counts.reserved.fetch_add(capacity, Relaxed);
        let mut book = Book { counts: &self.counts, capacity, published: false };
        drop(pools);
        let (heap, made) = make(capacity)?;
        if made < bytes {
            return None;
        }
        if made != capacity {
            counts.reserved.fetch_sub(capacity, Relaxed);
            counts.reserved.fetch_add(made, Relaxed);
            book.capacity = made;
        }
        let mut pools = self.pools();
        let id = pools.1;
        pools.1 += 1;
        let heaps = &mut pools.0[producer as usize];
        if let Some(hit) = place(heaps) {
            drop(pools);
            drop(heap);
            return Some(zeroed(hit));
        }
        counts.kept.fetch_add(made, Relaxed);
        book.published = true;
        heaps.push(ReuseHeap {
            id,
            heap,
            size: made,
            zeroed_hwm: 0,
            free: BTreeMap::new(),
            live_bytes: 0,
            free_bytes: made,
            empty_since: None,
            _book: book,
        });
        let hit = place(heaps);
        drop(pools);
        hit.map(zeroed)
    }

    fn retired(&self, slot: &Slot<H>) {
        self.counts.live.fetch_sub(slot.bytes, Relaxed);
        if let Some(zero) = self.zero {
            zero(&slot.heap, slot.offset, slot.bytes);
        }
        let mut pools = self.pools();
        let heaps = &mut pools.0[slot.producer as usize];
        let Some(index) = heaps.iter().position(|h| h.id == slot.heap_id) else { return };
        heaps[index].retire(slot.bytes);
        if self.zero.is_some() {
            heaps[index].give(slot.offset, slot.bytes);
            self.counts.cleared.fetch_add(slot.bytes, Relaxed);
        } else if !self.stopped.load(Relaxed) {
            self.counts.dirty.fetch_add(slot.bytes, Relaxed);
            self.dirty.lock().unwrap_or_else(|e| e.into_inner()).push(Dirty {
                producer: slot.producer,
                heap: slot.heap.clone(),
                heap_id: slot.heap_id,
                offset: slot.offset,
                bytes: slot.bytes,
            });
            self.wake.notify_one();
        }
        if heaps[index].live_bytes != 0 {
            return;
        }
        let other = heaps.iter().position(|h| h.id != slot.heap_id && h.live_bytes == 0);
        let gone = other.is_some().then(|| heaps.swap_remove(index));
        drop(pools);
        drop(gone);
        if !(self.over_budget)() {
            return;
        }
        let mut pools = self.pools();
        let heaps = &mut pools.0[slot.producer as usize];
        let spare = heaps.iter().position(|h| h.live_bytes == 0).map(|i| heaps.swap_remove(i));
        drop(pools);
        drop(spare);
    }
}

pub(super) struct Slot<H: Clone + 'static> {
    slabs: &'static Slabs<H>,
    producer: Producer,
    pub(super) heap: H,
    heap_id: u64,
    pub(super) offset: u64,
    pub(super) bytes: u64,
}

impl<H: Clone> Drop for Slot<H> {
    fn drop(&mut self) {
        self.slabs.retired(self);
    }
}

impl Slabs<Arc<SlabHeap>> {
    pub(super) fn living(&self, all: &mut crate::memory::host_pools::Living) {
        for h in self.pools().0.iter().flatten() {
            all.add(&h.heap.heap, h.size);
        }
    }
}

struct Mapped {
    _whole: ID3D12Resource,
    at: usize,
}

pub(super) struct SlabHeap {
    mapped: Option<Mapped>,
    pub(super) heap: ID3D12Heap,
    size: u64,
}

impl SlabHeap {
    pub(super) fn new(heap: ID3D12Heap, size: u64) -> Arc<Self> {
        Arc::new(Self { mapped: None, heap, size })
    }

    pub(super) fn mapped(device: &ID3D12Device, heap: ID3D12Heap, size: u64) -> Option<Arc<Self>> {
        let whole = clear::place(device, &heap, 0, size)?;
        let mut at = std::ptr::null_mut();
        let made = unsafe { whole.Map(0, None, Some(&mut at)) }.is_ok() && !at.is_null();
        made.then(|| Arc::new(Self { mapped: Some(Mapped { _whole: whole, at: at as usize }), heap, size }))
    }

    fn kind(&self) -> super::Kind {
        if self.mapped.is_some() { super::Kind::Shared } else { super::Kind::Card }
    }
}

fn zero_mapped(heap: &Arc<SlabHeap>, offset: u64, bytes: u64) {
    if let Some(mapped) = &heap.mapped {
        unsafe { std::ptr::write_bytes((mapped.at as *mut u8).add(offset as usize), 0, bytes as usize) };
    }
}

impl Drop for SlabHeap {
    fn drop(&mut self) {
        let kind = self.kind();
        crate::memory::host_pools::heap_of_pieces_gone(kind.place(), self.size);
        RELEASED[usize::from(kind == super::Kind::Shared)].fetch_add(1, Relaxed);
    }
}

static RELEASED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(super) fn released_since(kind: super::Kind) -> u64 {
    RELEASED[usize::from(kind == super::Kind::Shared)].swap(0, Relaxed)
}

pub(super) fn pc_owned_by(device: &ID3D12Device) -> bool {
    static OWNER: OnceLock<ID3D12Device> = OnceLock::new();
    OWNER.get_or_init(|| device.clone()) == device
}

pub(super) fn owned_by(device: &ID3D12Device) -> bool {
    static OWNER: OnceLock<ID3D12Device> = OnceLock::new();
    let owner = OWNER.get_or_init(|| {
        let worker = device.clone();
        let started = std::thread::Builder::new().name("coroq-copy-clear".into()).spawn(move || run(&worker));
        if let Err(error) = started {
            SLABS.stopped.store(true, Relaxed);
            tracing::warn!(%error, "small copies: no clear worker; freed ranges are not reused");
        }
        device.clone()
    });
    owner == device
}

fn run(device: &ID3D12Device) {
    let mut queue: Option<clear::Queue> = None;
    let mut tried_at = None;
    loop {
        {
            let dirty = SLABS.dirty.lock().unwrap_or_else(|e| e.into_inner());
            if dirty.is_empty() || queue.is_none() {
                drop(SLABS.wake.wait_timeout(dirty, Duration::from_millis(250)).unwrap_or_else(|e| e.into_inner()).0);
            }
        }
        if queue.is_none() {
            let frame = crate::submission::frame::current();
            if tried_at == Some(frame) {
                continue;
            }
            tried_at = Some(frame);
            queue = clear::Queue::new(device);
            if queue.is_none() {
                static SAID: std::sync::Once = std::sync::Once::new();
                SAID.call_once(|| tracing::warn!("small copies: no clear queue yet; freed ranges wait (said once)"));
                continue;
            }
        }
        let batch = SLABS.take_dirty(CLEAR_BATCH);
        if batch.is_empty() {
            continue;
        }
        let Some(q) = queue.as_mut() else { continue };
        let ranges: Vec<_> = batch.iter().map(|d| (&d.heap.heap, d.offset, d.bytes)).collect();
        match q.clear(device, &ranges) {
            Some(()) => {
                for d in batch {
                    SLABS.cleaned(d.producer, d.heap_id, d.offset, d.bytes);
                }
            }
            None => {
                SLABS.stopped.store(true, Relaxed);
                let left: u64 = batch.iter().map(|d| d.bytes).sum::<u64>()
                    + SLABS.take_dirty(usize::MAX).iter().map(|d| d.bytes).sum::<u64>();
                SLABS.counts.dirty.fetch_sub(left, Relaxed);
                if let Some(q) = queue.take() {
                    std::mem::forget(q);
                }
                tracing::warn!("small copies: the clear queue failed; freed ranges are no longer reused");
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaked(over_budget: fn() -> bool) -> &'static Slabs<u32> {
        Box::leak(Box::new(Slabs::new(over_budget, None)))
    }

    fn never() -> bool {
        false
    }

    fn always() -> bool {
        true
    }

    fn clean_all(slabs: &Slabs<u32>) {
        for d in slabs.take_dirty(usize::MAX) {
            slabs.cleaned(d.producer, d.heap_id, d.offset, d.bytes);
        }
    }

    #[test]
    fn capacity_is_four_mib_on_every_card_unless_asked() {
        assert_eq!(capacity(None), 4 << 20);
        assert_eq!(capacity(Some(" 4 ")), 4 << 20);
        assert_eq!(capacity(Some(" 8 ")), 8 << 20);
        assert_eq!(capacity(Some("16")), 16 << 20);
        assert_eq!(capacity(Some("7")), 4 << 20);
        assert_eq!(capacity(Some("bad")), 4 << 20);
    }

    #[test]
    fn growth_stays_within_twice_the_live_bytes_and_slack() {
        assert!(may_grow(0, 0, ALIGN, 8 << 20));
        assert!(may_grow(0, 56 << 20, ALIGN, 8 << 20));
        assert!(!may_grow(0, 64 << 20, ALIGN, 8 << 20));
        assert!(may_grow(32 << 20, 120 << 20, ALIGN, 8 << 20));
    }

    #[test]
    fn producers_never_share_a_heap_and_the_fullest_heap_is_chosen() {
        let slabs = leaked(never);
        let mut id = 0u32;
        let mut make = |cap| {
            id += 1;
            Some((id, cap))
        };
        let a = slabs.allocate(Producer::Owned, 1 << 20, 4 << 20, |_| true, &mut make).unwrap();
        let b = slabs.allocate(Producer::Uploaded, 1 << 20, 4 << 20, |_| true, &mut make).unwrap();
        assert_ne!(a.heap, b.heap);
        let c = slabs.allocate(Producer::Owned, 1 << 20, 4 << 20, |_| true, |_| panic!("room left")).unwrap();
        assert_eq!((c.heap, c.offset), (a.heap, 1 << 20));
        assert_eq!(slabs.stats()[1], 8 << 20);
        drop((a, b, c));
    }

    #[test]
    fn retired_ranges_are_reused_only_once_cleared() {
        let slabs = leaked(never);
        let first = slabs.allocate(Producer::Owned, 1 << 20, 2 << 20, |_| true, |cap| Some((7u32, cap))).unwrap();
        let keep = slabs.allocate(Producer::Owned, 1 << 20, 2 << 20, |_| true, |_| None).unwrap();
        assert_eq!(keep.offset, 1 << 20);
        drop(first);
        assert_eq!(slabs.stats()[0], 1 << 20);
        assert!(slabs.allocate(Producer::Owned, 1 << 20, 2 << 20, |_| false, |_| None).is_none(), "dirty bytes are not placed");
        clean_all(slabs);
        let again = slabs.allocate(Producer::Owned, 1 << 20, 2 << 20, |_| false, |_| None).unwrap();
        assert_eq!(again.offset, 0);
        assert_eq!(slabs.line_counts()[2], 1);
        drop((keep, again));
    }

    #[test]
    fn cleared_neighbours_merge_into_one_range() {
        let slabs = leaked(never);
        let slots: Vec<_> = (0..4)
            .map(|i| slabs.allocate(Producer::Uploaded, 1 << 20, 4 << 20, |_| true, |cap| (i == 0).then_some((1u32, cap))).unwrap())
            .collect();
        let mut slots = slots.into_iter();
        let (s0, s1, s2, s3) = (slots.next().unwrap(), slots.next().unwrap(), slots.next().unwrap(), slots.next().unwrap());
        drop(s2);
        drop(s1);
        clean_all(slabs);
        {
            let pools = slabs.pools();
            let free: Vec<_> = pools.0[Producer::Uploaded as usize][0].free.iter().map(|(&at, &len)| (at, len)).collect();
            assert_eq!(free, [(1 << 20, 2 << 20)]);
        }
        let next = slabs.allocate(Producer::Uploaded, 512 << 10, 4 << 20, |_| false, |_| None).unwrap();
        assert_eq!(next.offset, 1 << 20);
        drop((s0, s3, next));
    }

    #[test]
    fn an_empty_heap_goes_when_another_empty_one_is_kept() {
        let slabs = leaked(never);
        let mut next = 0u32;
        let mut make = |cap| {
            next += 1;
            Some((next, cap))
        };
        let a = slabs.allocate(Producer::Owned, 1 << 20, 1 << 20, |_| true, &mut make).unwrap();
        let b = slabs.allocate(Producer::Owned, 1 << 20, 1 << 20, |_| true, &mut make).unwrap();
        assert_ne!(a.heap, b.heap);
        drop(a);
        assert_eq!(slabs.stats()[1], 2 << 20, "the only empty heap stays");
        drop(b);
        assert_eq!(slabs.stats()[1], 1 << 20, "one of two empty heaps goes");
        assert_eq!(slabs.stats()[2], 1 << 20);
    }

    #[test]
    fn a_tight_card_over_budget_releases_the_last_empty_heap() {
        let slabs = leaked(always);
        let a = slabs.allocate(Producer::Owned, 1 << 20, 4 << 20, |_| true, |cap| Some((3u32, cap))).unwrap();
        drop(a);
        assert_eq!(slabs.stats(), [0, 0, 0]);
    }

    #[test]
    fn a_smaller_heap_than_asked_is_booked_at_its_size() {
        let slabs = leaked(never);
        let a = slabs.allocate(Producer::Owned, 256 << 10, 4 << 20, |_| true, |_| Some((9u32, 256 << 10))).unwrap();
        assert_eq!(slabs.stats(), [256 << 10, 256 << 10, 256 << 10]);
        assert!(slabs.allocate(Producer::Owned, 512 << 10, 4 << 20, |_| true, |_| Some((10u32, 256 << 10))).is_none());
        assert_eq!(slabs.stats()[2], 256 << 10, "a heap too small for the copy is not kept");
        drop(a);
    }

    #[test]
    fn sweep_releases_only_idle_empty_heaps() {
        let slabs = leaked(never);
        let a = slabs.allocate(Producer::Owned, 1 << 20, 1 << 20, |_| true, |cap| Some((1u32, cap))).unwrap();
        let b = slabs.allocate(Producer::Owned, 1 << 20, 1 << 20, |_| true, |cap| Some((2u32, cap))).unwrap();
        drop(a);
        slabs.sweep(|_| false);
        assert_eq!(slabs.stats()[1], 2 << 20);
        slabs.sweep(|_| true);
        assert_eq!(slabs.stats()[1], 1 << 20, "the heap still holding a copy stays");
        drop(b);
    }

    #[test]
    fn a_stopped_clear_queue_never_reuses_retired_ranges() {
        let slabs = leaked(never);
        slabs.stopped.store(true, Relaxed);
        let a = slabs.allocate(Producer::Owned, 1 << 20, 4 << 20, |_| true, |cap| Some((5u32, cap))).unwrap();
        let b = slabs.allocate(Producer::Owned, 1 << 20, 4 << 20, |_| true, |_| None).unwrap();
        drop(a);
        assert!(slabs.take_dirty(usize::MAX).is_empty());
        let c = slabs.allocate(Producer::Owned, 1 << 20, 4 << 20, |_| true, |_| None).unwrap();
        assert_eq!(c.offset, 2 << 20, "only the high-water mark is placed");
        drop((b, c));
    }

    type Zeroed = Arc<Mutex<Vec<(u64, u64)>>>;

    fn note_zeroed(heap: &Zeroed, offset: u64, bytes: u64) {
        heap.lock().unwrap().push((offset, bytes));
    }

    fn noted(heap: &Zeroed) -> Vec<(u64, u64)> {
        std::mem::take(&mut *heap.lock().unwrap())
    }

    #[test]
    fn a_range_is_zeroed_once_when_first_placed_and_once_where_it_goes_back() {
        let slabs: &'static Slabs<Zeroed> = Box::leak(Box::new(Slabs::new(never, Some(note_zeroed))));
        let mut slots: Vec<_> = (0..4)
            .map(|i| {
                slabs
                    .allocate(Producer::Uploaded, 1 << 20, PC_CAPACITY, |_| i == 0, |cap| Some((Zeroed::default(), cap)))
                    .unwrap()
            })
            .collect();
        let heap = slots[0].heap.clone();
        assert_eq!(noted(&heap), [0, 1, 2, 3].map(|n| (n << 20, 1 << 20)), "a new heap may hold anything");
        drop(slots.remove(2));
        assert_eq!(noted(&heap), [(2 << 20, 1 << 20)]);
        assert!(slabs.take_dirty(usize::MAX).is_empty(), "nothing waits for the card");
        let again = slabs.allocate(Producer::Uploaded, 64 << 10, PC_CAPACITY, |_| false, |_| None).unwrap();
        assert_eq!((again.offset, again.bytes), (2 << 20, 64 << 10));
        assert!(noted(&heap).is_empty(), "it was zeroed as it went back");
        assert_eq!(slabs.line_counts(), [1, 0, 1, 1 << 20]);
        drop((slots, again));
        assert_eq!(slabs.stats(), [0, PC_CAPACITY, PC_CAPACITY], "one empty heap is kept for the next copies");
    }

    type Memory = Arc<Vec<AtomicU64>>;

    fn words_of(memory: &Memory, offset: u64, bytes: u64) -> &[AtomicU64] {
        &memory[offset as usize / 8..][..bytes as usize / 8]
    }

    fn wipe(memory: &Memory, offset: u64, bytes: u64) {
        words_of(memory, offset, bytes).iter().for_each(|w| w.store(0, Relaxed));
    }

    #[test]
    fn a_copy_starts_on_zeros_whatever_its_heap_or_the_copy_before_it_held() {
        let slabs: &'static Slabs<Memory> = Box::leak(Box::new(Slabs::new(never, Some(wipe))));
        let turns = |thread: u64| {
            let mut held = std::collections::VecDeque::new();
            for turn in 1..=600u64 {
                let slot = slabs
                    .allocate(Producer::Uploaded, 64 << 10, 512 << 10, |_| true, |cap| {
                        let left = (0..cap / 8).map(|_| AtomicU64::new(u64::MAX)).collect();
                        Some((Arc::new(left), cap))
                    })
                    .expect("a place");
                let words = words_of(&slot.heap, slot.offset, slot.bytes);
                assert!(words.iter().all(|w| w.load(Relaxed) == 0), "turn {turn} starts on what another left");
                let mark = thread << 32 | turn;
                words.iter().for_each(|w| w.store(mark, Relaxed));
                held.push_back((slot, mark));
                if held.len() > 12 {
                    let (gone, mark) = held.pop_front().unwrap();
                    let words = words_of(&gone.heap, gone.offset, gone.bytes);
                    assert!(words.iter().all(|w| w.load(Relaxed) == mark), "written over while in use");
                }
            }
        };
        std::thread::scope(|s| (0..8).for_each(|thread| drop(s.spawn(move || turns(thread)))));
        assert!(slabs.line_counts()[2] > 4_000, "the places of those gone are taken again");
    }

    #[test]
    fn copies_that_come_and_go_beside_lasting_ones_are_never_refused() {
        let slabs: &'static Slabs<Zeroed> = Box::leak(Box::new(Slabs::new(never, Some(note_zeroed))));
        let (mut passing, mut lasting) = (std::collections::VecDeque::new(), std::collections::VecDeque::new());
        let (mut heaps, mut most) = (0u64, 0u64);
        for copy in 0..20_000u64 {
            let slot = slabs
                .allocate(Producer::Uploaded, 64 << 10, PC_CAPACITY, |_| true, |cap| {
                    heaps += 1;
                    Some((Zeroed::default(), cap))
                })
                .expect("a place");
            if copy % 100 == 0 { lasting.push_back(slot) } else { passing.push_back(slot) }
            if passing.len() > 180 {
                passing.pop_front();
            }
            if lasting.len() > 60 {
                lasting.pop_front();
            }
            most = most.max(slabs.stats()[1]);
        }
        let live = 241 * (64 << 10);
        assert!(most <= live + 3 * PC_CAPACITY, "held at most {} KiB for {} KiB in use", most >> 10, live >> 10);
        assert!(heaps <= 8, "{heaps} heaps made for 20,000 copies");
    }

    fn made_and_unused_under_pressure(small: u64) -> [u64; 2] {
        const PIECE: u64 = 64 << 10;
        let slabs = leaked(never);
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut below = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let mut living = std::collections::BTreeMap::new();
        let (mut made, mut copies, mut unused) = (0u64, 0u64, 0u64);
        for frame in 0..2_400u64 {
            living = living.split_off(&(frame, 0));
            clean_all(slabs);
            let mut lives = Vec::new();
            if frame == 0 {
                lives.resize(3_300, 1 << 20);
            }
            for _ in 0..1 + frame % 2 {
                lives.push(if below(5) == 0 { 800 + below(11_200) } else { 1 + below(20) });
            }
            if below(66) == 0 {
                lives.resize(lives.len() + 30 + below(90) as usize, 140 + below(110));
            }
            for life in lives {
                let slot = slabs.allocate(Producer::Uploaded, PIECE, PC_CAPACITY, |_| true, |whole| {
                    made += 1;
                    Some((made as u32, if made <= 50 { whole } else { small }))
                });
                copies += 1;
                living.insert((frame + life, copies), slot.expect("a place"));
            }
            let [live, kept, _] = slabs.stats();
            unused += (kept - live) / 2_400;
        }
        [made - 50, unused]
    }

    #[test]
    fn small_heaps_of_eight_pieces_are_made_less_than_half_as_often_for_little_more_memory() {
        let [[four, before], [eight, after]] = [256 << 10, 512 << 10].map(made_and_unused_under_pressure);
        assert!(eight * 2 < four, "{eight} heaps made, {four} of four pieces");
        assert!(after < before + (3 << 20), "{} KiB unused on average, {} with four pieces", after >> 10, before >> 10);
    }

    fn software_device() -> ID3D12Device {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
        use windows::Win32::Graphics::Dxgi::*;
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("WARP device");
            device.expect("WARP device")
        }
    }

    #[test]
    fn a_place_used_again_in_the_pcs_memory_reads_as_zeros() {
        let device = software_device();
        let slabs: &'static Slabs<Arc<SlabHeap>> = Box::leak(Box::new(Slabs::new(never, Some(zero_mapped))));
        let make = |size: u64| {
            let desc = D3D12_HEAP_DESC {
                SizeInBytes: size,
                Properties: D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_CUSTOM,
                    CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
                    MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
                    ..Default::default()
                },
                Alignment: 0,
                Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
            };
            let mut heap: Option<ID3D12Heap> = None;
            unsafe { device.CreateHeap(&desc, &mut heap) }.expect("a heap");
            crate::memory::host_pools::heap_of_pieces(super::super::Kind::Shared.place(), size);
            Some((SlabHeap::mapped(&device, heap.expect("a heap"), size).expect("mapped"), size))
        };
        let map = |slot: &Slot<Arc<SlabHeap>>| {
            let buffer = clear::place(&device, &slot.heap.heap, slot.offset, slot.bytes).expect("a buffer");
            let mut at = std::ptr::null_mut();
            unsafe { buffer.Map(0, None, Some(&mut at)) }.expect("mapped");
            (buffer, at.cast::<u8>(), slot.bytes as usize)
        };
        let whole = slabs.allocate(Producer::Uploaded, 1 << 20, 1 << 20, |_| true, make).unwrap();
        let (buffer, at, len) = map(&whole);
        unsafe { std::ptr::write_bytes(at, 0xA5, len) };
        drop(buffer);
        drop(whole);
        for _ in 0..2 {
            let again = slabs.allocate(Producer::Uploaded, 1 << 20, 1 << 20, |_| false, |_| None).expect("the same place");
            assert_eq!(again.offset, 0);
            let (buffer, at, len) = map(&again);
            let bytes = unsafe { std::slice::from_raw_parts_mut(at, len) };
            assert!(bytes.iter().all(|&b| b == 0));
            bytes.fill(0x5A);
            drop(buffer);
        }
    }

    #[test]
    fn small_copies_in_the_pcs_memory_take_the_places_of_those_gone() {
        const LEN: usize = 64 << 10;
        const HELD: usize = 240;
        let _one = crate::host::software_device_alone();
        let device = software_device();
        let mut held = std::collections::VecDeque::new();
        for copy in 0..5_000u32 {
            let buffer = crate::memory::heaps::fresh_buffer(
                &device,
                super::super::Kind::Shared,
                crate::memory::host_pools::Pool::Copies,
                Producer::Uploaded,
                LEN as u64,
                D3D12_RESOURCE_STATE_COMMON,
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            )
            .expect("a place in a reusable heap");
            let mut at = std::ptr::null_mut();
            unsafe { buffer.Map(0, None, Some(&mut at)) }.expect("mapped");
            let words = unsafe { std::slice::from_raw_parts_mut(at.cast::<u32>(), LEN / 4) };
            assert!(words.iter().all(|&w| w == 0), "copy {copy} starts on what another left");
            words.fill(!copy);
            held.push_back((buffer, copy, at as usize));
            if held.len() > HELD {
                let (gone, copy, at) = held.pop_front().unwrap();
                let words = unsafe { std::slice::from_raw_parts(at as *const u32, LEN / 4) };
                assert!(words.iter().all(|&w| w == !copy), "copy {copy} was written over while in use");
                drop(gone);
            }
        }
        let [live, kept, _] = PC_SLABS.stats();
        assert!(live >= (HELD * LEN) as u64);
        assert!(kept <= live + 3 * PC_CAPACITY, "{} KiB held for {} KiB in use", kept >> 10, live >> 10);
    }
}
