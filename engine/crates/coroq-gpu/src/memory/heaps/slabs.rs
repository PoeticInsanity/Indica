// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;

mod clear;

pub(super) fn placed(device: &ID3D12Device, heap: &ID3D12Heap, at: u64, len: u64) -> Option<ID3D12Resource> {
    clear::place(device, heap, at, len)
}

pub(super) const LARGEST: u64 = 1 << 20;
const ALIGN: u64 = super::STEP;
const SLACK: u64 = 64 << 20;
const CLEAR_BATCH: usize = 64;
const SPARES: usize = 6;
const LONGEST_WAIT: Duration = Duration::from_millis(8);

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

fn spares() -> usize {
    static KEPT: OnceLock<usize> = OnceLock::new();
    *KEPT.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_COPY_SLAB_SPARES").ok().as_deref(), false);
        tracing::info!(
            on,
            "small copies on the card: a reusable heap made while another thread made one too {} \
             (COROQ_COPY_SLAB_SPARES=1: kept, {SPARES} empty ones at most; unset or =0: given back)",
            if on { "is kept for the next copies" } else { "goes back at once" }
        );
        if on { SPARES } else { 0 }
    })
}

fn wait_for_another() -> Option<Duration> {
    static WAIT: OnceLock<Option<Duration>> = OnceLock::new();
    *WAIT.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_COPY_SLAB_ONE_MAKER").ok().as_deref(), false);
        tracing::info!(
            on,
            "small copies: threads that need a new reusable heap at the same moment {} (COROQ_COPY_SLAB_ONE_MAKER=1: one \
             makes it, the others wait for it, {} ms at most; unset or =0: each makes its own)",
            if on { "share one" } else { "make one each" },
            LONGEST_WAIT.as_millis()
        );
        on.then_some(LONGEST_WAIT)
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
    opened: AtomicU64,
    waits: AtomicU64,
    waited_us: AtomicU64,
}

struct Book<'a> {
    counts: &'a Counts,
    capacity: u64,
    published: bool,
}

impl Book<'_> {
    fn came(&mut self, made: u64) {
        self.counts.reserved.fetch_add(made, Relaxed);
        self.counts.reserved.fetch_sub(self.capacity, Relaxed);
        self.capacity = made;
    }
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
    largest: u64,
    live_bytes: u64,
    free_bytes: u64,
    empty_since: Option<u64>,
    _book: Book<'static>,
}

impl<H> ReuseHeap<H> {
    fn fits(&self, bytes: u64) -> bool {
        self.largest >= bytes || self.size - self.zeroed_hwm >= bytes
    }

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
            if len == self.largest {
                self.largest = self.free.values().copied().max().unwrap_or(0);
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
        self.largest = self.largest.max(len);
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

type Pools<H> = ([Vec<ReuseHeap<H>>; 2], u64, [u32; 2]);

pub(super) struct Slabs<H: 'static> {
    pools: Mutex<Pools<H>>,
    made: Condvar,
    counts: Counts,
    dirty: Mutex<Vec<Dirty<H>>>,
    wake: Condvar,
    stopped: AtomicBool,
    over_budget: fn() -> bool,
    zero: Option<fn(&H, u64, u64)>,
    grain: fn() -> u64,
    spares: fn() -> usize,
    shared: fn() -> Option<Duration>,
}

pub(super) static SLABS: Slabs<Arc<SlabHeap>> =
    Slabs::new(tight_over_budget, None, super::packed::grain).keeping(spares).sharing(wait_for_another);
pub(super) static PC_SLABS: Slabs<Arc<SlabHeap>> =
    Slabs::new(|| false, Some(zero_mapped), || ALIGN).sharing(wait_for_another);
pub(super) static MAPPED_SLABS: Slabs<Arc<SlabHeap>> = mapped_slabs();

pub(super) const fn mapped_slabs() -> Slabs<Arc<SlabHeap>> {
    Slabs::new(tight_over_budget, Some(zero_mapped), super::packed::grain)
        .keeping(super::mapped::spares)
        .sharing(wait_for_another)
}

fn tight_over_budget() -> bool {
    crate::memory::card_budget::tight_budget() && crate::memory::card_budget::figures().is_some_and(|f| f.over_budget())
}

impl<H> Slabs<H> {
    const fn new(over_budget: fn() -> bool, zero: Option<fn(&H, u64, u64)>, grain: fn() -> u64) -> Self {
        Self {
            pools: Mutex::new(([Vec::new(), Vec::new()], 1, [0; 2])),
            made: Condvar::new(),
            counts: Counts {
                live: AtomicU64::new(0),
                kept: AtomicU64::new(0),
                reserved: AtomicU64::new(0),
                dirty: AtomicU64::new(0),
                reused: AtomicU64::new(0),
                cleared: AtomicU64::new(0),
                opened: AtomicU64::new(0),
                waits: AtomicU64::new(0),
                waited_us: AtomicU64::new(0),
            },
            dirty: Mutex::new(Vec::new()),
            wake: Condvar::new(),
            stopped: AtomicBool::new(false),
            over_budget,
            zero,
            grain,
            spares: || 0,
            shared: || None,
        }
    }

    const fn keeping(mut self, spares: fn() -> usize) -> Self {
        self.spares = spares;
        self
    }

    const fn sharing(mut self, shared: fn() -> Option<Duration>) -> Self {
        self.shared = shared;
        self
    }

    fn pools(&self) -> MutexGuard<'_, Pools<H>> {
        self.pools.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn begins(&self, mut pools: MutexGuard<'_, Pools<H>>, producer: Producer) -> Making<'_, H> {
        pools.2[producer as usize] += 1;
        Making { slabs: self, producer }
    }

    pub(super) fn waits(&self) -> String {
        match self.counts.waits.swap(0, Relaxed) {
            0 => String::new(),
            n => format!(" waited_for_another={n} ({:.1} ms)", self.counts.waited_us.swap(0, Relaxed) as f64 / 1e3),
        }
    }

    pub(super) fn stats(&self) -> [u64; 3] {
        [&self.counts.live, &self.counts.kept, &self.counts.reserved].map(|c| c.load(Relaxed))
    }

    pub(super) fn opened(&self) -> u64 {
        self.counts.opened.load(Relaxed)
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

struct Making<'a, H: 'static> {
    slabs: &'a Slabs<H>,
    producer: Producer,
}

impl<H> Drop for Making<'_, H> {
    fn drop(&mut self) {
        self.slabs.pools().2[self.producer as usize] -= 1;
        self.slabs.made.notify_all();
    }
}

fn empty<H>(heaps: &[ReuseHeap<H>]) -> usize {
    heaps.iter().filter(|h| h.live_bytes == 0).count()
}

impl<H: Clone> Slabs<H> {
    fn reserve(&'static self, capacity: u64) -> Book<'static> {
        self.counts.reserved.fetch_add(capacity, Relaxed);
        Book { counts: &self.counts, capacity, published: false }
    }

    fn publish(&self, pools: &mut Pools<H>, producer: Producer, heap: H, mut book: Book<'static>, spare: bool) {
        let (id, size) = (pools.1, book.capacity);
        pools.1 += 1;
        self.counts.kept.fetch_add(size, Relaxed);
        book.published = true;
        pools.0[producer as usize].push(ReuseHeap {
            id,
            heap,
            size,
            zeroed_hwm: 0,
            free: BTreeMap::new(),
            largest: 0,
            live_bytes: 0,
            free_bytes: size,
            empty_since: spare.then(crate::host::moment),
            _book: book,
        });
    }

    pub(super) fn stock(
        &'static self,
        producer: Producer,
        capacity: u64,
        make: impl FnOnce(u64) -> Option<(H, u64)>,
    ) -> bool {
        let spares = (self.spares)();
        if spares == 0 || (self.over_budget)() {
            return false;
        }
        let pools = self.pools();
        let [live, reserved] = [&self.counts.live, &self.counts.reserved].map(|c| c.load(Relaxed));
        if empty(&pools.0[producer as usize]) >= spares || !may_grow(live, reserved, 0, capacity) {
            return false;
        }
        let mut book = self.reserve(capacity);
        let making = self.begins(pools, producer);
        let Some((heap, made)) = make(capacity) else { return false };
        book.came(made);
        self.publish(&mut self.pools(), producer, heap, book, true);
        drop(making);
        true
    }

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
        let bytes = size.next_multiple_of((self.grain)());
        let counts = &self.counts;
        let place = |heaps: &mut Vec<ReuseHeap<H>>| {
            let h = heaps.iter_mut().filter(|h| h.fits(bytes)).min_by_key(|h| h.free_bytes)?;
            let offset = h.candidate(bytes)?;
            if h.live_bytes == 0 {
                counts.opened.fetch_add(1, Relaxed);
            }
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
        let mut waits = None;
        loop {
            if let Some(hit) = place(&mut pools.0[producer as usize]) {
                drop(pools);
                return Some(zeroed(hit));
            }
            if pools.2[producer as usize] == 0 {
                break;
            }
            let Some(longest) = (self.shared)() else { break };
            let began = *waits.get_or_insert_with(Instant::now);
            let Some(left) = longest.checked_sub(began.elapsed()).filter(|left| !left.is_zero()) else { break };
            pools = self.wait_for_the_one_being_made(pools, left);
        }
        if !may_grow(counts.live.load(Relaxed), counts.reserved.load(Relaxed), bytes, capacity) || !allow(capacity) {
            return None;
        }
        let mut book = self.reserve(capacity);
        let making = self.begins(pools, producer);
        let (heap, made) = make(capacity)?;
        if made < bytes {
            return None;
        }
        book.came(made);
        let spares = Some((self.spares)()).filter(|&n| n != 0 && !(self.over_budget)()).unwrap_or(0);
        let mut pools = self.pools();
        let hit = place(&mut pools.0[producer as usize]);
        if hit.is_some() && empty(&pools.0[producer as usize]) >= spares {
            drop(pools);
            drop(making);
            drop(heap);
            return hit.map(zeroed);
        }
        self.publish(&mut pools, producer, heap, book, hit.is_some());
        let hit = hit.or_else(|| place(&mut pools.0[producer as usize]));
        drop(pools);
        drop(making);
        hit.map(zeroed)
    }

    fn wait_for_the_one_being_made<'a>(&'a self, pools: MutexGuard<'a, Pools<H>>, left: Duration) -> MutexGuard<'a, Pools<H>> {
        let began = Instant::now();
        let pools = self.made.wait_timeout(pools, left).unwrap_or_else(|e| e.into_inner()).0;
        self.counts.waits.fetch_add(1, Relaxed);
        self.counts.waited_us.fetch_add(began.elapsed().as_micros() as u64, Relaxed);
        pools
    }

    fn retired(&self, slot: &Slot<H>) {
        self.counts.live.fetch_sub(slot.bytes, Relaxed);
        if let Some(zero) = self.zero {
            zero(&slot.heap, slot.offset, slot.bytes);
        }
        let most = (self.spares)().max(1);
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
        let gone = (empty(heaps) > most).then(|| heaps.swap_remove(index));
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(super) enum Where {
    Card = 0,
    Pc = 1,
    CardMapped = 2,
}

impl Where {
    fn place(self) -> crate::memory::host_pools::Place {
        if self == Where::Pc { super::Kind::Shared.place() } else { super::Kind::Card.place() }
    }
}

pub(super) struct SlabHeap {
    mapped: Option<Mapped>,
    whole: OnceLock<Option<ID3D12Resource>>,
    pub(super) heap: ID3D12Heap,
    size: u64,
    lies: Where,
}

impl SlabHeap {
    pub(super) fn new(heap: ID3D12Heap, size: u64) -> Arc<Self> {
        Arc::new(Self { mapped: None, whole: OnceLock::new(), heap, size, lies: Where::Card })
    }

    fn cleared_through(&self, device: &ID3D12Device, at: u64, len: u64) -> Option<(ID3D12Resource, u64)> {
        if (at | len).is_multiple_of(ALIGN) {
            return clear::place(device, &self.heap, at, len).map(|buffer| (buffer, 0));
        }
        self.whole.get_or_init(|| clear::place(device, &self.heap, 0, self.size)).clone().map(|buffer| (buffer, at))
    }

    pub(super) fn mapped(device: &ID3D12Device, heap: ID3D12Heap, size: u64, lies: Where) -> Option<Arc<Self>> {
        let whole = clear::place(device, &heap, 0, size)?;
        let mut at = std::ptr::null_mut();
        let made = unsafe { whole.Map(0, None, Some(&mut at)) }.is_ok() && !at.is_null();
        made.then(|| {
            let mapped = Some(Mapped { _whole: whole, at: at as usize });
            Arc::new(Self { mapped, whole: OnceLock::new(), heap, size, lies })
        })
    }
}

fn zero_mapped(heap: &Arc<SlabHeap>, offset: u64, bytes: u64) {
    if let Some(mapped) = &heap.mapped {
        unsafe { std::ptr::write_bytes((mapped.at as *mut u8).add(offset as usize), 0, bytes as usize) };
        if heap.lies == Where::CardMapped {
            std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
        }
    }
}

impl Drop for SlabHeap {
    fn drop(&mut self) {
        crate::memory::host_pools::heap_of_pieces_gone(self.lies.place(), self.size);
        if self.lies == Where::CardMapped {
            crate::memory::host_pools::gpu_upload(self.size, false);
        }
        RELEASED[self.lies as usize].fetch_add(1, Relaxed);
    }
}

static RELEASED: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(super) fn released_since(lies: Where) -> u64 {
    RELEASED[lies as usize].swap(0, Relaxed)
}

pub(super) fn pc_owned_by(device: &ID3D12Device) -> bool {
    static OWNER: OnceLock<ID3D12Device> = OnceLock::new();
    OWNER.get_or_init(|| device.clone()) == device
}

pub(super) fn mapped_owned_by(device: &ID3D12Device) -> bool {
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
        let ranges: Vec<_> = batch.iter().map(|d| (&*d.heap, d.offset, d.bytes)).collect();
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
        Box::leak(Box::new(Slabs::new(over_budget, None, || ALIGN)))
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

    fn made_at_once(threads: usize, over_budget: fn() -> bool, spares: fn() -> usize) -> (&'static Slabs<u32>, Vec<Slot<u32>>) {
        let slabs: &'static Slabs<u32> =
            Box::leak(Box::new(Slabs::new(over_budget, None, || ALIGN).keeping(spares)));
        let all = std::sync::Barrier::new(threads);
        let slots = std::thread::scope(|s| {
            let asked: Vec<_> = (0..threads)
                .map(|i| {
                    let all = &all;
                    s.spawn(move || {
                        slabs.allocate(Producer::Owned, ALIGN, 4 << 20, |_| true, |cap| {
                            all.wait();
                            Some((i as u32, cap))
                        })
                    })
                })
                .collect();
            asked.into_iter().map(|t| t.join().unwrap().expect("a place")).collect()
        });
        (slabs, slots)
    }

    #[test]
    fn heaps_made_at_the_same_time_all_serve_the_next_copies() {
        let (slabs, mut slots) = made_at_once(7, never, || SPARES);
        assert_eq!(slabs.stats(), [7 * ALIGN, 28 << 20, 28 << 20], "seven heaps, one of them in use");
        for _ in 7..7 * 64 {
            slots.push(slabs.allocate(Producer::Owned, ALIGN, 4 << 20, |_| true, |_| panic!("room left")).expect("a place"));
        }
        assert_eq!(slabs.stats(), [28 << 20, 28 << 20, 28 << 20]);
        let places: std::collections::BTreeSet<_> = slots.iter().map(|s| (s.heap, s.offset)).collect();
        assert_eq!(places.len(), slots.len(), "no place is given twice");
        slabs.sweep(|_| true);
        assert_eq!(slabs.stats()[1], 28 << 20, "none of them is empty");
        drop(slots);
        assert_eq!(slabs.stats()[1], SPARES as u64 * (4 << 20), "the empty ones stay, no more than that many");
    }

    #[test]
    fn heaps_nobody_came_to_use_go_with_the_idle_ones() {
        let (slabs, slots) = made_at_once(4, never, || SPARES);
        assert_eq!(slabs.stats()[1], 16 << 20);
        slabs.sweep(|_| false);
        assert_eq!(slabs.stats()[1], 16 << 20);
        slabs.sweep(|_| true);
        assert_eq!(slabs.stats(), [4 * ALIGN, 4 << 20, 4 << 20]);
        drop(slots);
    }

    #[test]
    fn no_heap_is_kept_beside_the_one_in_use_when_switched_off_or_past_the_budget() {
        let cases: [(fn() -> bool, fn() -> usize); 2] = [(never, || 0), (always, || SPARES)];
        for (over_budget, spares) in cases {
            let (slabs, slots) = made_at_once(5, over_budget, spares);
            assert_eq!(slabs.stats(), [5 * ALIGN, 4 << 20, 4 << 20]);
            drop(slots);
        }
    }

    const NOT_IN_A_TEST: Duration = Duration::from_secs(60);

    fn asked_at_once(threads: usize, bytes: u64, slabs: &'static Slabs<u32>, make: impl Fn(u32) -> Option<u32> + Sync) -> (u32, Vec<Slot<u32>>) {
        let (all, made) = (std::sync::Barrier::new(threads), std::sync::atomic::AtomicU32::new(0));
        let slots = std::thread::scope(|s| {
            let asked: Vec<_> = (0..threads)
                .map(|_| {
                    s.spawn(|| {
                        all.wait();
                        slabs.allocate(Producer::Owned, bytes, 4 << 20, |_| true, |cap| {
                            Some((make(made.fetch_add(1, Relaxed))?, cap))
                        })
                    })
                })
                .collect();
            asked.into_iter().filter_map(|t| t.join().unwrap()).collect::<Vec<_>>()
        });
        (made.load(Relaxed), slots)
    }

    fn sharing(shared: fn() -> Option<Duration>) -> &'static Slabs<u32> {
        Box::leak(Box::new(Slabs::new(never, None, || ALIGN).sharing(shared)))
    }

    fn no_place_is_given_twice(slots: &[Slot<u32>]) {
        let places: std::collections::BTreeSet<_> = slots.iter().map(|s| (s.heap, s.offset)).collect();
        assert_eq!(places.len(), slots.len());
    }

    #[test]
    fn threads_that_need_a_heap_at_once_share_the_one_being_made() {
        let slabs = sharing(|| Some(NOT_IN_A_TEST));
        let slow = |heap| {
            std::thread::sleep(Duration::from_millis(30));
            Some(heap)
        };
        let (made, slots) = asked_at_once(7, ALIGN, slabs, slow);
        assert_eq!((made, slots.len()), (1, 7), "one heap for seven threads");
        assert_eq!(slabs.stats(), [7 * ALIGN, 4 << 20, 4 << 20]);
        no_place_is_given_twice(&slots);
        let slabs = sharing(|| Some(NOT_IN_A_TEST));
        let (made, slots) = asked_at_once(7, 1 << 20, slabs, slow);
        assert_eq!((made, slots.len()), (2, 7), "four large copies in each");
        no_place_is_given_twice(&slots);
        assert_eq!(slabs.pools().2, [0, 0], "nobody makes one any more");
    }

    #[test]
    fn a_heap_that_could_not_be_made_leaves_the_others_to_try() {
        let slabs = sharing(|| Some(NOT_IN_A_TEST));
        let (tried, slots) = asked_at_once(7, ALIGN, slabs, |heap| (heap >= 2).then_some(heap));
        assert_eq!((tried, slots.len()), (3, 5), "two failed, the third served all who were left");
        let slabs = sharing(|| Some(NOT_IN_A_TEST));
        let (tried, slots) = asked_at_once(7, ALIGN, slabs, |_| None);
        assert_eq!((tried, slots.len()), (7, 0), "each was told no by its own call, none waits for ever");
        assert_eq!((slabs.stats(), slabs.pools().2), ([0; 3], [0, 0]));
    }

    #[test]
    fn a_thread_makes_its_own_when_the_one_it_waits_for_does_not_come() {
        let slabs = sharing(|| Some(Duration::from_millis(20)));
        let (begun, is_begun) = std::sync::mpsc::channel();
        let (go, told) = std::sync::mpsc::channel::<()>();
        std::thread::scope(|s| {
            let stuck = s.spawn(move || {
                slabs.allocate(Producer::Owned, ALIGN, 4 << 20, |_| true, |cap| {
                    begun.send(()).unwrap();
                    told.recv().unwrap();
                    Some((1, cap))
                })
            });
            is_begun.recv().unwrap();
            let other = slabs.allocate(Producer::Uploaded, ALIGN, 4 << 20, |_| true, |cap| Some((2, cap))).unwrap();
            assert_eq!(slabs.counts.waits.load(Relaxed), 0, "the other kind's heaps are not waited for");
            let began = Instant::now();
            let own = slabs.allocate(Producer::Owned, ALIGN, 4 << 20, |_| true, |cap| Some((3, cap))).unwrap();
            assert!(own.heap == 3 && began.elapsed() >= Duration::from_millis(20));
            go.send(()).unwrap();
            let late = stuck.join().unwrap().unwrap();
            assert_eq!((late.heap, late.offset), (3, ALIGN), "the late one finds room in the heap made meanwhile");
            drop((other, own, late));
        });
        assert_eq!(slabs.pools().2, [0, 0]);
    }

    #[test]
    fn the_heap_made_ahead_serves_those_who_came_while_it_was_made() {
        let slabs: &'static Slabs<u32> =
            Box::leak(Box::new(Slabs::new(never, None, || ALIGN).keeping(|| 1).sharing(|| Some(NOT_IN_A_TEST))));
        let (begun, is_begun) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            s.spawn(move || {
                assert!(slabs.stock(Producer::Owned, 4 << 20, |cap| {
                    begun.send(()).unwrap();
                    std::thread::sleep(Duration::from_millis(30));
                    Some((7, cap))
                }))
            });
            is_begun.recv().unwrap();
            let slot = slabs.allocate(Producer::Owned, ALIGN, 4 << 20, |_| true, |_| panic!("one is on its way")).unwrap();
            assert_eq!((slot.heap, slot.offset), (7, 0));
        });
    }

    #[test]
    #[ignore = "a measure: how long the copies of one pass wait for their heaps, each thread making its own or one for all"]
    fn what_a_pass_waits_for_its_heaps_each_way() {
        fn busy(us: u64) {
            let began = Instant::now();
            while began.elapsed() < Duration::from_micros(us) {
                std::hint::spin_loop();
            }
        }
        let kernel = Mutex::new(());
        let ways: [(&str, fn() -> Option<Duration>); 2] = [("each its own", || None), ("one for all", || Some(LONGEST_WAIT))];
        for copies in [20usize, 60, 120, 300, 3_300] {
            for (name, shared) in ways {
                let mut took: Vec<_> = (0..15)
                    .map(|_| {
                        let slabs = sharing(shared);
                        let (next, made) = (AtomicU64::new(0), AtomicU64::new(0));
                        let began = Instant::now();
                        let kept: Vec<Vec<Slot<u32>>> = std::thread::scope(|s| {
                            let helpers: Vec<_> = (0..7)
                                .map(|_| {
                                    s.spawn(|| {
                                        let mut kept = Vec::new();
                                        while next.fetch_add(1, Relaxed) < copies as u64 {
                                            let slot = slabs.allocate(Producer::Owned, ALIGN, 4 << 20, |_| true, |cap| {
                                                let _one = kernel.lock().unwrap();
                                                busy(2_700);
                                                Some((made.fetch_add(1, Relaxed) as u32, cap))
                                            });
                                            busy(40);
                                            kept.extend(slot);
                                        }
                                        kept
                                    })
                                })
                                .collect();
                            helpers.into_iter().map(|t| t.join().unwrap()).collect()
                        });
                        let ms = began.elapsed().as_secs_f64() * 1e3;
                        no_place_is_given_twice(&kept.into_iter().flatten().collect::<Vec<_>>());
                        (ms, made.load(Relaxed))
                    })
                    .collect();
                took.sort_by(|a, b| a.0.total_cmp(&b.0));
                println!("{copies:5} copies, {name:12}: {:6.1} ms, {} heaps (middle of 15); longest {:.1} ms", took[7].0, took[7].1, took[14].0);
            }
        }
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
        let slabs: &'static Slabs<Zeroed> = Box::leak(Box::new(Slabs::new(never, Some(note_zeroed), || ALIGN)));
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

    #[test]
    fn the_empty_heaps_made_ahead_serve_the_next_pass_which_makes_none() {
        let slabs: &'static Slabs<Zeroed> =
            Box::leak(Box::new(Slabs::new(never, Some(note_zeroed), || ALIGN).keeping(|| 3)));
        let made = std::cell::Cell::new(0);
        let ahead = || {
            while slabs.stock(Producer::Uploaded, 4 << 20, |cap| {
                made.set(made.get() + 1);
                Some((Zeroed::default(), cap))
            }) {}
            made.get()
        };
        let pass = |objects: usize| -> Vec<_> {
            (0..objects)
                .map(|_| slabs.allocate(Producer::Uploaded, 64 << 10, 4 << 20, |_| true, |_| panic!("made in the pass")).unwrap())
                .collect()
        };
        assert_eq!((ahead(), ahead(), slabs.stats()), (3, 3, [0, 12 << 20, 12 << 20]));
        let first = pass(3 * 64);
        assert_eq!((slabs.opened(), ahead(), slabs.stats()), (3, 6, [12 << 20, 24 << 20, 24 << 20]));
        let second = pass(40);
        assert_eq!((slabs.opened(), ahead()), (4, 7));
        drop((first, second));
        assert_eq!(slabs.stats(), [0, 12 << 20, 12 << 20], "three empty ones stay for the next pass");
        assert_eq!((pass(3 * 64).len(), slabs.opened()), (192, 7));
    }

    #[test]
    fn no_heap_is_made_ahead_past_the_cards_budget_nor_where_none_is_asked_for() {
        for (over, spares) in [(true, 3), (false, 0)] {
            let slabs: &'static Slabs<Zeroed> = Box::leak(Box::new(
                Slabs::new(if over { || true } else { never }, Some(note_zeroed), || ALIGN).keeping(if spares == 0 { || 0 } else { || 3 }),
            ));
            assert!(!slabs.stock(Producer::Uploaded, 4 << 20, |_| panic!("made")));
            assert_eq!(slabs.stats(), [0, 0, 0]);
        }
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
        let slabs: &'static Slabs<Memory> = Box::leak(Box::new(Slabs::new(never, Some(wipe), || ALIGN)));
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
        let slabs: &'static Slabs<Zeroed> = Box::leak(Box::new(Slabs::new(never, Some(note_zeroed), || ALIGN)));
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

    struct Dice(u64);

    impl Dice {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }

        fn small_length(&mut self) -> u64 {
            let up_to = 64 << self.below(11);
            1 + self.below(up_to)
        }
    }

    fn packed_slabs() -> &'static Slabs<u32> {
        Box::leak(Box::new(Slabs::new(never, None, || 256)))
    }

    fn check_the_holes(slabs: &Slabs<u32>, held: &[Slot<u32>]) {
        for h in slabs.pools().0.iter().flatten() {
            let mut taken: Vec<(u64, u64, bool)> = h.free.iter().map(|(&at, &len)| (at, len, true)).collect();
            taken.extend(held.iter().filter(|s| s.heap_id == h.id).map(|s| (s.offset, s.bytes, false)));
            taken.sort_unstable();
            let mut at = 0;
            let mut hole_before = false;
            for (from, len, hole) in taken {
                assert_eq!(from, at, "a gap or two pieces over one another in heap {}", h.id);
                assert!(!(hole && hole_before), "two holes side by side stay two");
                (at, hole_before) = (from + len, hole);
            }
            assert_eq!(at, h.zeroed_hwm);
            assert_eq!(h.largest, h.free.values().copied().max().unwrap_or(0));
            assert_eq!(h.free_bytes, h.size - h.live_bytes);
        }
    }

    #[test]
    fn packed_pieces_lie_side_by_side_and_their_places_join_again() {
        let slabs = packed_slabs();
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
        let mut held: Vec<Slot<u32>> = Vec::new();
        let mut heaps = 0;
        for turn in 0..4_000 {
            let width = super::super::packed::packed(dice.small_length());
            let slot = slabs
                .allocate(Producer::Uploaded, width, 1 << 20, |_| true, |cap| {
                    heaps += 1;
                    Some((heaps, cap))
                })
                .expect("a place");
            assert_eq!((slot.bytes, slot.offset % 256), (width, 0));
            held.push(slot);
            while held.len() > 200 + turn % 90 {
                held.swap_remove(dice.below(held.len() as u64) as usize);
            }
            if turn % 7 == 0 {
                clean_all(slabs);
                check_the_holes(slabs, &held);
            }
        }
        assert!(slabs.line_counts()[2] > 1_500, "the places of those gone are taken again");
        held.truncate(1);
        clean_all(slabs);
        check_the_holes(slabs, &held);
        let pools = slabs.pools();
        assert!(pools.0[Producer::Uploaded as usize].iter().all(|h| h.free.len() <= 2), "a hole each side of the one left");
    }

    fn a_city_of_copies(grain: fn() -> u64, width: fn(u64) -> u64) -> [u64; 2] {
        let slabs: &'static Slabs<u32> = Box::leak(Box::new(Slabs::new(never, None, grain)));
        let mut dice = Dice(0x2545_F491_4F6C_DD1D);
        let mut living = std::collections::BTreeMap::new();
        let (mut heaps, mut copies, mut kept_all, mut unused_all) = (0u32, 0u64, 0u64, 0u64);
        const FRAMES: u64 = 1_500;
        for frame in 0..FRAMES {
            living = living.split_off(&(frame, 0));
            clean_all(slabs);
            let mut lives: Vec<u64> = (0..1 + frame % 2).map(|_| 1 + dice.below(20)).collect();
            lives.extend((0..1 + frame % 3).map(|_| 1_500 + dice.below(4_500)));
            if frame == 0 {
                lives.extend((0..4_800).map(|_| 200 + dice.below(4_800)));
            }
            if dice.below(66) == 0 {
                lives.extend((0..30 + dice.below(90)).map(|_| 140 + dice.below(110)));
            }
            for life in lives {
                let len = if dice.below(40) == 0 { (64 << 10) + dice.below(960 << 10) } else { dice.small_length() };
                let slot = slabs.allocate(Producer::Owned, width(len), PC_CAPACITY, |_| true, |whole| {
                    heaps += 1;
                    Some((heaps, if frame == 0 { whole } else { (512 << 10).max(len.next_multiple_of(512 << 10)) }))
                });
                copies += 1;
                living.insert((frame + life, copies), slot.expect("a place"));
            }
            let [live, kept, _] = slabs.stats();
            kept_all += kept / FRAMES;
            unused_all += (kept - live) / FRAMES;
        }
        [kept_all, unused_all]
    }

    #[test]
    fn the_copies_of_a_city_take_less_than_half_the_memory_once_packed() {
        let [apart, _] = a_city_of_copies(|| ALIGN, |len| len.next_multiple_of(ALIGN));
        let [packed, unused] = a_city_of_copies(|| 256, super::super::packed::packed);
        assert!(packed * 2 < apart, "{} KiB packed, {} on 64 KiB each", packed >> 10, apart >> 10);
        assert!(unused * 8 < packed, "{} KiB of the {} KiB held serve nothing", unused >> 10, packed >> 10);
    }

    struct Copies {
        queue: ID3D12CommandQueue,
        allocator: ID3D12CommandAllocator,
        list: ID3D12GraphicsCommandList,
        fence: ID3D12Fence,
        sent: u64,
    }

    impl Copies {
        fn new(device: &ID3D12Device) -> Self {
            let kind = D3D12_COMMAND_LIST_TYPE_COPY;
            unsafe {
                let desc = D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() };
                let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("an allocator");
                let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, kind, &allocator, None).expect("a list");
                list.Close().expect("closed");
                Self {
                    queue: device.CreateCommandQueue(&desc).expect("a queue"),
                    fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence"),
                    allocator,
                    list,
                    sent: 0,
                }
            }
        }

        fn run(&mut self, record: impl FnOnce(&ID3D12GraphicsCommandList)) {
            use windows::core::Interface;
            self.sent += 1;
            unsafe {
                self.allocator.Reset().expect("reset");
                self.list.Reset(&self.allocator, None).expect("reset");
                record(&self.list);
                self.list.Close().expect("closed");
                self.queue.ExecuteCommandLists(&[Some(self.list.cast().expect("a list"))]);
                self.queue.Signal(&self.fence, self.sent).expect("signalled");
                self.fence.SetEventOnCompletion(self.sent, Default::default()).expect("waited");
            }
        }
    }

    fn seen_by_the_processor(device: &ID3D12Device, kind: D3D12_HEAP_TYPE, words: usize) -> (ID3D12Resource, &'static mut [u32]) {
        let props = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
        let state = if kind == D3D12_HEAP_TYPE_UPLOAD { D3D12_RESOURCE_STATE_GENERIC_READ } else { D3D12_RESOURCE_STATE_COPY_DEST };
        let (mut made, mut at) = (None::<ID3D12Resource>, std::ptr::null_mut());
        unsafe {
            let desc = clear::buffer(words as u64 * 4);
            device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made).expect("a buffer");
            let made = made.expect("a buffer");
            made.Map(0, None, Some(&mut at)).expect("mapped");
            (made, std::slice::from_raw_parts_mut(at.cast(), words))
        }
    }

    fn heap_on(device: &ID3D12Device, kind: super::super::Kind, properties: D3D12_HEAP_PROPERTIES, size: u64) -> ID3D12Heap {
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: size,
            Properties: properties,
            Alignment: 0,
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
        };
        let mut heap: Option<ID3D12Heap> = None;
        unsafe { device.CreateHeap(&desc, &mut heap) }.expect("a heap");
        crate::memory::host_pools::heap_of_pieces(kind.place(), size);
        heap.expect("a heap")
    }

    type Held = (ID3D12Resource, Slot<Arc<SlabHeap>>, u32);

    fn words_held(copies: &mut Copies, (back, seen): (&ID3D12Resource, &[u32]), held: &[Held]) -> Vec<Vec<u32>> {
        copies.run(|list| {
            let mut at = 0;
            for (buffer, slot, _) in held {
                unsafe { list.CopyBufferRegion(back, at, buffer, 0, slot.bytes) };
                at += slot.bytes;
            }
        });
        let mut rest = seen;
        let mut next = |slot: &Slot<Arc<SlabHeap>>| {
            let (words, left) = rest.split_at(slot.bytes as usize / 4);
            rest = left;
            words.to_vec()
        };
        held.iter().map(|(_, slot, _)| next(slot)).collect()
    }

    fn pattern(mark: u32, word: usize) -> u32 {
        mark << 12 ^ word as u32 ^ 0x8000_0000
    }

    #[test]
    fn packed_copies_keep_their_bytes_while_their_neighbours_come_and_go() {
        let _one = crate::host::software_device_alone();
        packed_copies_keep_their_bytes(&super::super::costs::device(false));
    }

    #[test]
    #[ignore = "runs on the card of this PC"]
    fn packed_copies_keep_their_bytes_on_this_pcs_card() {
        let device = super::super::costs::device(true);
        assert!(super::super::packed::offered(&device), "each on 64 KiB: this card, its driver or the runtime (COROQ_TEST_RUNTIME)");
        packed_copies_keep_their_bytes(&device);
    }

    #[test]
    #[ignore = "runs on the card of this PC"]
    fn this_pcs_card_as_one_of_six_gigabytes_lays_its_small_copies_side_by_side() {
        use super::super::packed::{copy_width, on, packed};
        const COPIES: u32 = 200;
        unsafe { std::env::set_var("COROQ_CARD_AS", "rtx2060") };
        let host = crate::host::host().expect("a Direct3D 12 device");
        assert!(on(), "each on 64 KiB: this card, its driver or the runtime (COROQ_TEST_RUNTIME)");
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
        let mut copies = Vec::new();
        for _ in 0..COPIES {
            let len = dice.small_length().next_multiple_of(4);
            let copy = host.owned_copy_buffer(copy_width(len)).expect("a small copy");
            assert_eq!(unsafe { copy.GetDesc() }.Width, packed(len));
            copies.push((copy, len as usize / 4, packed(len) as usize / 4));
        }
        let taken = copies.iter().map(|copy| copy.2).sum::<usize>();
        let blocks: std::collections::BTreeSet<u64> =
            copies.iter().map(|copy| unsafe { copy.0.GetGPUVirtualAddress() } / super::super::STEP).collect();
        println!("{COPIES} copies in {} KiB, over {} blocks of 64 KiB", taken / 256, blocks.len());
        assert_eq!(SLABS.stats()[0], taken as u64 * 4);
        assert!(blocks.len() < copies.len() / 3);

        let (up, sent) = seen_by_the_processor(&host.device, D3D12_HEAP_TYPE_UPLOAD, taken);
        let (back, seen) = seen_by_the_processor(&host.device, D3D12_HEAP_TYPE_READBACK, taken);
        let mut queue = Copies::new(&host.device);
        queue.run(|list| {
            let mut at = 0;
            for (mark, (copy, words, _)) in copies.iter().enumerate() {
                (0..*words).for_each(|word| sent[at + word] = pattern(mark as u32, word));
                unsafe { list.CopyBufferRegion(copy, 0, &up, at as u64 * 4, *words as u64 * 4) };
                at += words;
            }
        });
        queue.run(|list| {
            let mut at = 0;
            for (copy, _, width) in &copies {
                unsafe { list.CopyBufferRegion(&back, at, copy, 0, *width as u64 * 4) };
                at += *width as u64 * 4;
            }
        });
        let mut rest = &seen[..];
        for (mark, (_, words, width)) in copies.iter().enumerate() {
            let (held, left) = rest.split_at(*width);
            rest = left;
            let (its_own, zeros) = held.split_at(*words);
            assert!(its_own.iter().enumerate().all(|(at, &word)| word == pattern(mark as u32, at)), "copy {mark}: its bytes");
            assert!(zeros.iter().all(|&word| word == 0), "copy {mark}: the zeros after it");
        }
    }

    fn packed_copies_keep_their_bytes(device: &ID3D12Device) {
        const WORDS: usize = 1 << 20;
        let place = |heap: &ID3D12Heap, at: u64, width: u64| {
            let mut desc = clear::buffer(width);
            desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS | super::super::packed::USE_TIGHT_ALIGNMENT;
            let mut made = None::<ID3D12Resource>;
            unsafe { device.CreatePlacedResource(heap, at, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made) }.ok()?;
            made
        };
        let make = |size: u64| {
            let properties = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
            Some((SlabHeap::new(heap_on(device, super::super::Kind::Card, properties, size), size), size))
        };
        let offered = super::super::packed::offered(device);
        println!("256 bytes offered: {offered}");
        if !offered {
            let (heap, _) = make(1 << 20).expect("a heap");
            assert!(place(&heap.heap, 256, 4_352).is_none(), "a card that says no takes one all the same");
            return;
        }
        let slabs: &'static Slabs<Arc<SlabHeap>> = Box::leak(Box::new(Slabs::new(never, None, || 256)));
        let (mut copies, mut clears) = (Copies::new(device), clear::Queue::new(device).expect("a clear queue"));
        let (up, sent) = seen_by_the_processor(device, D3D12_HEAP_TYPE_UPLOAD, WORDS);
        let (back, seen) = seen_by_the_processor(device, D3D12_HEAP_TYPE_READBACK, WORDS);
        let kept = |words: &[u32], mark: u32| words.iter().enumerate().all(|(at, &word)| word == pattern(mark, at));
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
        let mut held: Vec<Held> = Vec::new();
        for turn in 1..=40u32 {
            let old = held.len();
            for n in 0..12 {
                let width = super::super::packed::packed(dice.small_length());
                let slot = slabs.allocate(Producer::Owned, width, 1 << 20, |_| true, make).expect("a place");
                let buffer = place(&slot.heap.heap, slot.offset, width).expect("a packed buffer");
                held.push((buffer, slot, turn << 8 | n));
            }
            for (i, words) in words_held(&mut copies, (&back, seen), &held).iter().enumerate() {
                let right = if i < old { kept(words, held[i].2) } else { words.iter().all(|&word| word == 0) };
                assert!(right, "turn {turn}: piece {i}, {old} of them written before, at {} + {}", held[i].1.offset, held[i].1.bytes);
            }
            copies.run(|list| {
                let mut at = 0;
                for (buffer, slot, mark) in &held[old..] {
                    let words = slot.bytes as usize / 4;
                    (0..words).for_each(|word| sent[at + word] = pattern(*mark, word));
                    unsafe { list.CopyBufferRegion(buffer, 0, &up, at as u64 * 4, slot.bytes) };
                    at += words;
                }
            });
            for (words, (_, slot, mark)) in words_held(&mut copies, (&back, seen), &held).iter().zip(&held) {
                assert!(kept(words, *mark), "turn {turn}: a neighbour wrote over {} + {}", slot.offset, slot.bytes);
            }
            while held.len() > 24 {
                let (buffer, slot, _) = held.swap_remove(dice.below(held.len() as u64) as usize);
                drop(buffer);
                drop(slot);
            }
            let gone = slabs.take_dirty(usize::MAX);
            for some in gone.chunks(CLEAR_BATCH) {
                let ranges: Vec<_> = some.iter().map(|d| (&*d.heap, d.offset, d.bytes)).collect();
                clears.clear(device, &ranges).expect("cleared");
            }
            gone.into_iter().for_each(|d| slabs.cleaned(d.producer, d.heap_id, d.offset, d.bytes));
        }
        assert!(slabs.line_counts()[2] > 200, "the places of those gone are taken again");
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
        let slabs: &'static Slabs<Arc<SlabHeap>> = Box::leak(Box::new(Slabs::new(never, Some(zero_mapped), || ALIGN)));
        let make = |size: u64| {
            let properties = D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_CUSTOM,
                CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
                MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
                ..Default::default()
            };
            let heap = heap_on(&device, super::super::Kind::Shared, properties, size);
            Some((SlabHeap::mapped(&device, heap, size, Where::Pc).expect("mapped"), size))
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
