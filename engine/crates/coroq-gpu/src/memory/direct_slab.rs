// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

pub(crate) const ALIGN: u64 = 1536;

const SLAB_SIZE: u64 = 4 << 20;

const USABLE: u64 = (SLAB_SIZE / ALIGN) * ALIGN;

const MAX_SLICE: u64 = 48 << 10;

pub(crate) const MAX_PAYLOAD: u64 = MAX_SLICE - crate::submission::descriptor::host::VIEW_SLACK;

const _: () = assert!(MAX_SLICE < crate::memory::pager::PAGE as u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PoolKind {
    Uploaded,
    Taken,
}

#[derive(Default)]
struct FreeRuns {
    spans: BTreeMap<u64, u64>,
    bytes: u64,
}

impl FreeRuns {
    fn take(&mut self, len: u64) -> Option<u64> {
        if self.bytes < len {
            return None;
        }
        let (&at, &span_len) = self.spans.iter().find(|&(_, &n)| n >= len)?;
        self.spans.remove(&at);
        if span_len > len {
            self.spans.insert(at + len, span_len - len);
        }
        self.bytes -= len;
        Some(at)
    }

    fn give(&mut self, mut at: u64, mut len: u64) {
        let added = len;
        if let Some((&prev_at, &prev_len)) = self.spans.range(..at).next_back()
            && prev_at + prev_len == at
        {
            self.spans.remove(&prev_at);
            at = prev_at;
            len += prev_len;
        }
        if let Some(&next_len) = self.spans.get(&(at + len)) {
            self.spans.remove(&(at + len));
            len += next_len;
        }
        self.spans.insert(at, len);
        self.bytes += added;
    }
}

struct Slab {
    buffer: ID3D12Resource,
    data: *mut u8,
    gpu: u64,
    ranges: SlabRanges,
}

#[derive(Default)]
struct SlabRanges {
    bump: u64,
    free: FreeRuns,
    live: u32,
    retiring: u32,
}

impl SlabRanges {
    fn take(&mut self, len: u64) -> Option<(u64, bool)> {
        let slice = if let Some(at) = self.free.take(len) {
            (at, true)
        } else if self.bump + len <= USABLE {
            let at = self.bump;
            self.bump += len;
            (at, false)
        } else {
            return None;
        };
        self.live += 1;
        Some(slice)
    }

    fn retire(&mut self) {
        self.live -= 1;
        self.retiring += 1;
    }

    fn reclaim(&mut self, offset: u64, len: u64) -> bool {
        self.retiring -= 1;
        self.free.give(offset, len);
        self.live == 0 && self.retiring == 0
    }
}

unsafe impl Send for Slab {}

struct Retired {
    slab_id: u64,
    offset: u64,
    len: u64,
    retired_at: u64,
}

impl Retired {
    fn ready(&self, finished: u64) -> bool {
        self.retired_at <= finished
    }
}

struct SlabPool {
    next_id: u64,
    slabs: BTreeMap<u64, Slab>,
    retired: VecDeque<Retired>,
}

impl SlabPool {
    const fn new() -> Self {
        Self {
            next_id: 1,
            slabs: BTreeMap::new(),
            retired: VecDeque::new(),
        }
    }

    fn drain_retired(&mut self, finished: u64, dropped: &mut Vec<Slab>) {
        while self.retired.front().is_some_and(|item| item.ready(finished)) {
            let Some(item) = self.retired.pop_front() else { break };
            let Some(slab) = self.slabs.get_mut(&item.slab_id) else { continue };
            if slab.ranges.reclaim(item.offset, item.len)
                && let Some(empty) = self.slabs.remove(&item.slab_id)
            {
                dropped.push(empty);
            }
        }
    }

    fn try_take(&mut self, alloc_len: u64) -> Option<(u64, u64, ID3D12Resource, *mut u8, u64, bool)> {
        for (&slab_id, slab) in &mut self.slabs {
            if let Some((offset, needs_zero)) = slab.ranges.take(alloc_len) {
                return Some((slab_id, offset, slab.buffer.clone(), slab.data, slab.gpu + offset, needs_zero));
            }
        }
        None
    }
}

static UPLOADED: Mutex<SlabPool> = Mutex::new(SlabPool::new());
static TAKEN: Mutex<SlabPool> = Mutex::new(SlabPool::new());

static SLABS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static SLICES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn pool_for(kind: PoolKind) -> &'static Mutex<SlabPool> {
    match kind {
        PoolKind::Uploaded => &UPLOADED,
        PoolKind::Taken => &TAKEN,
    }
}

pub(crate) struct DirectLease {
    kind: PoolKind,
    slab_id: u64,
    offset: u64,
    alloc_len: u64,
}

impl Drop for DirectLease {
    fn drop(&mut self) {
        SLICES[0].fetch_sub(1, Ordering::Relaxed);
        SLICES[1].fetch_sub(self.alloc_len, Ordering::Relaxed);
        let mut pool = pool_for(self.kind).lock().unwrap_or_else(|e| e.into_inner());
        let Some(slab) = pool.slabs.get_mut(&self.slab_id) else { return };
        slab.ranges.retire();
        pool.retired.push_back(Retired {
            slab_id: self.slab_id,
            offset: self.offset,
            len: self.alloc_len,
            retired_at: crate::host::started().saturating_add(1),
        });
    }
}

pub(crate) struct DirectAlloc {
    pub(crate) buffer: ID3D12Resource,
    pub(crate) gpu: u64,
    pub(crate) base_offset: u64,
    pub(crate) alloc_len: u64,
    pub(crate) lease: Arc<DirectLease>,
}

thread_local! {
    static VIEW_LEASE: RefCell<Option<Option<Arc<DirectLease>>>> = const { RefCell::new(None) };
}

struct ViewLeaseScope(Option<Option<Arc<DirectLease>>>);

impl Drop for ViewLeaseScope {
    fn drop(&mut self) {
        let _ = VIEW_LEASE.replace(self.0.take());
    }
}

pub(crate) fn capture_view_lease<R>(make: impl FnOnce() -> R) -> (R, Option<Arc<DirectLease>>) {
    if ENABLED.get() == Some(&false) {
        return (make(), None);
    }
    let _scope = ViewLeaseScope(VIEW_LEASE.replace(Some(None)));
    let result = make();
    (result, VIEW_LEASE.take().flatten())
}

pub(crate) fn note_view_lease(lease: &Arc<DirectLease>) {
    VIEW_LEASE.with_borrow_mut(|capture| {
        if let Some(held) = capture {
            if held.as_ref().is_some_and(|previous| Arc::ptr_eq(previous, lease)) {
                return;
            }
            debug_assert!(held.is_none(), "a buffer descriptor refers to one direct slab slice");
            *held = Some(lease.clone());
        }
    });
}

pub(crate) fn view_lease_key() -> Option<usize> {
    VIEW_LEASE.with_borrow(|capture| capture.as_ref().and_then(|held| held.as_ref().map(|lease| Arc::as_ptr(lease) as usize)))
}

static ENABLED: OnceLock<bool> = OnceLock::new();

fn enabled() -> bool {
    *ENABLED.get_or_init(|| {
        let asked = match std::env::var("COROQ_FED_DIRECT").as_deref().map(str::trim) {
            Ok("1") => Some(true),
            Ok("auto") => None,
            _ => Some(false),
        };
        let dedicated = crate::memory::ballast::effective_size();
        let mapped = crate::host::gpu_upload::card_mapped();
        let on = enabled_for(asked, dedicated) && mapped;
        tracing::info!(
            on,
            dedicated_mb = dedicated >> 20,
            card_mapped = mapped,
            slice_most_kb = MAX_PAYLOAD >> 10,
            "small copies: {} (COROQ_FED_DIRECT: unset off, 1 on, auto on a card of less than 10 GiB with buffers in \
             its memory the CPU maps)",
            if on {
                "taken buffers and buffer objects of up to the slice size share 4 MiB buffers in card memory the CPU \
                 maps, in slices of 1536 bytes, each slice zeroed and reused only after the GPU is done with it"
            } else {
                "each copy in a buffer of its own on 64 KiB, as before"
            }
        );
        on
    })
}

fn enabled_for(asked: Option<bool>, dedicated: u64) -> bool {
    asked.unwrap_or(dedicated != 0 && dedicated < (10 << 30))
}

#[inline]
fn slice_len(len: u64) -> Option<u64> {
    if len > MAX_PAYLOAD {
        return None;
    }
    Some((len + crate::submission::descriptor::host::VIEW_SLACK).next_multiple_of(ALIGN))
}

pub(crate) fn alloc(kind: PoolKind, len: u64, readback: bool) -> Option<DirectAlloc> {
    let alloc_len = eligible_slice(len, readback)?;
    let host = crate::host::host()?;
    if !enabled() || !crate::memory::card_budget::share_pool() {
        return None;
    }
    alloc_slice(host, kind, alloc_len)
}

fn eligible_slice(len: u64, readback: bool) -> Option<u64> {
    (!readback).then(|| slice_len(len)).flatten()
}

fn alloc_slice(host: &crate::host::Host, kind: PoolKind, alloc_len: u64) -> Option<DirectAlloc> {
    let finished = crate::host::finished();
    let mut dropped = Vec::new();
    let hit = {
        let mut pool = pool_for(kind).lock().unwrap_or_else(|e| e.into_inner());
        pool.drain_retired(finished, &mut dropped);
        pool.try_take(alloc_len)
    };
    let_go(dropped);

    let (slab_id, offset, buffer, slab_data, gpu, needs_zero) = match hit {
        Some(hit) => hit,
        None => {
            let (buf, data) = host.direct_slab_buffer(SLAB_SIZE).filter(|(_, data)| !data.is_null())?;
            crate::host::name(&buf, || match kind {
                PoolKind::Uploaded => "small copies packed: buffer objects uploaded (4 MiB)".into(),
                PoolKind::Taken => "small copies packed: taken buffers (4 MiB)".into(),
            });
            let base_gpu = unsafe { buf.GetGPUVirtualAddress() };
            let mut pool = pool_for(kind).lock().unwrap_or_else(|e| e.into_inner());
            if let Some(hit) = pool.try_take(alloc_len) {
                drop(pool);
                drop(buf);
                hit
            } else {
                let slab_id = pool.next_id;
                pool.next_id += 1;
                let ret_buf = buf.clone();
                pool.slabs.insert(
                    slab_id,
                    Slab {
                        buffer: buf,
                        data,
                        gpu: base_gpu,
                        ranges: SlabRanges {
                            bump: alloc_len,
                            live: 1,
                            ..SlabRanges::default()
                        },
                    },
                );
                SLABS[0].fetch_add(1, Ordering::Relaxed);
                SLABS[1].fetch_add(SLAB_SIZE, Ordering::Relaxed);
                (slab_id, 0, ret_buf, data, base_gpu, false)
            }
        }
    };

    if needs_zero {
        let slice_ptr = unsafe { slab_data.add(offset as usize) };
        unsafe { zero_slice(slice_ptr, alloc_len as usize) };
    }

    SLICES[0].fetch_add(1, Ordering::Relaxed);
    SLICES[1].fetch_add(alloc_len, Ordering::Relaxed);
    Some(DirectAlloc {
        buffer,
        gpu,
        base_offset: offset,
        alloc_len,
        lease: Arc::new(DirectLease {
            kind,
            slab_id,
            offset,
            alloc_len,
        }),
    })
}

unsafe fn zero_slice(data: *mut u8, len: usize) {
    unsafe {
        std::ptr::write_bytes(data, 0, len);
        #[cfg(target_arch = "x86_64")]
        std::arch::x86_64::_mm_sfence();
    }
}

fn let_go(dropped: Vec<Slab>) {
    if dropped.is_empty() {
        return;
    }
    SLABS[0].fetch_sub(dropped.len() as u64, Ordering::Relaxed);
    SLABS[1].fetch_sub(dropped.len() as u64 * SLAB_SIZE, Ordering::Relaxed);
    drop(dropped);
}

pub(crate) fn reclaim() {
    let finished = crate::host::finished();
    let mut dropped = Vec::new();
    for kind in [PoolKind::Uploaded, PoolKind::Taken] {
        if let Ok(mut pool) = pool_for(kind).try_lock() {
            pool.drain_retired(finished, &mut dropped);
        }
    }
    let_go(dropped);
}

pub(crate) fn line() -> String {
    let [slabs, slab_bytes] = SLABS.each_ref().map(|c| c.load(Ordering::Relaxed));
    let [slices, slice_bytes] = SLICES.each_ref().map(|c| c.load(Ordering::Relaxed));
    if slabs == 0 && slices == 0 {
        return String::new();
    }
    format!(
        "; packed (COROQ_FED_DIRECT) slabs={slabs} ({} MiB) slices={slices} ({} KiB)",
        slab_bytes >> 20,
        slice_bytes >> 10
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alignment_satisfies_all_d3d12_view_and_footprint_requirements() {
        for req in [512u64, 256, 16, 12, 8, 4, 2, 1] {
            assert_eq!(ALIGN % req, 0, "{req} must divide ALIGN={ALIGN}");
        }
        assert_eq!(MAX_SLICE % ALIGN, 0);
        assert_eq!(USABLE % ALIGN, 0);
        const { assert!(USABLE <= SLAB_SIZE && SLAB_SIZE - USABLE < ALIGN) };
    }

    #[test]
    fn slice_len_rounds_up_and_rejects_oversized_buffers() {
        for len in 0..=MAX_PAYLOAD {
            let width = slice_len(len).unwrap();
            assert_eq!(width % ALIGN, 0);
            assert!(width <= MAX_SLICE);
            assert!((4096..4096 + ALIGN).contains(&(width - len)));
        }
        assert_eq!(slice_len(MAX_PAYLOAD), Some(MAX_SLICE));
        assert_eq!(slice_len(MAX_PAYLOAD + 1), None);
        assert_eq!(slice_len(u64::MAX), None);
    }

    #[test]
    fn free_runs_coalesce_left_right_and_both_neighbors() {
        let mut f = FreeRuns::default();
        f.give(0, ALIGN);
        f.give(2 * ALIGN, ALIGN);
        assert_eq!(f.spans.len(), 2);
        assert_eq!(f.bytes, 2 * ALIGN);

        f.give(ALIGN, ALIGN);
        assert_eq!(f.spans.len(), 1);
        assert_eq!(f.spans.get(&0), Some(&(3 * ALIGN)));
        assert_eq!(f.bytes, 3 * ALIGN);

        assert_eq!(f.take(2 * ALIGN), Some(0));
        assert_eq!(f.spans.len(), 1);
        assert_eq!(f.spans.get(&(2 * ALIGN)), Some(&ALIGN));
        assert_eq!(f.bytes, ALIGN);

        assert_eq!(f.take(ALIGN), Some(2 * ALIGN));
        assert!(f.spans.is_empty());
        assert_eq!(f.bytes, 0);
        assert_eq!(f.take(ALIGN), None);
    }

    #[test]
    fn packing_stops_before_the_unaligned_tail() {
        let mut ranges = SlabRanges::default();
        for at in (0..USABLE).step_by(ALIGN as usize) {
            assert_eq!(ranges.take(ALIGN), Some((at, false)));
        }
        assert_eq!(ranges.take(ALIGN), None);
        assert_eq!(ranges.bump, USABLE);
        ranges.retire();
        assert!(!ranges.reclaim(ALIGN, ALIGN));
        assert_eq!(ranges.take(ALIGN), Some((ALIGN, true)));
    }

    #[test]
    fn readback_and_large_copies_do_not_take_a_slice() {
        assert_eq!(eligible_slice(MAX_PAYLOAD, false), Some(MAX_SLICE));
        assert_eq!(eligible_slice(MAX_PAYLOAD, true), None);
        assert_eq!(eligible_slice(MAX_PAYLOAD + 1, false), None);
    }

    #[test]
    fn slab_ranges_reuse_only_fence_retired_slices_and_detect_empty() {
        let mut ranges = SlabRanges::default();
        assert_eq!(ranges.take(ALIGN), Some((0, false)));
        assert_eq!(ranges.take(ALIGN), Some((ALIGN, false)));
        ranges.retire();
        let entry = Retired {
            slab_id: 1,
            offset: 0,
            len: ALIGN,
            retired_at: 4,
        };
        assert!(!entry.ready(3));
        assert_eq!(ranges.take(ALIGN), Some((2 * ALIGN, false)));
        assert!(entry.ready(4));
        assert!(!ranges.reclaim(entry.offset, entry.len));
        assert_eq!(ranges.take(ALIGN), Some((0, true)));

        for _ in 0..3 {
            ranges.retire();
        }
        assert!(!ranges.reclaim(2 * ALIGN, ALIGN));
        assert!(!ranges.reclaim(ALIGN, ALIGN));
        assert!(ranges.reclaim(0, ALIGN));
    }

    #[test]
    fn zeroing_a_reused_slice_preserves_its_neighbors() {
        let mut bytes = [0xA5u8; 3 * ALIGN as usize];
        let start = ALIGN as usize;
        unsafe { zero_slice(bytes[start..].as_mut_ptr(), start) };
        assert!(bytes[..start].iter().all(|&value| value == 0xA5));
        assert!(bytes[start..2 * start].iter().all(|&value| value == 0));
        assert!(bytes[2 * start..].iter().all(|&value| value == 0xA5));
    }

    #[test]
    fn default_policy_requires_low_dedicated_vram_with_an_explicit_override() {
        assert!(enabled_for(None, 8 << 30));
        assert!(enabled_for(None, (10 << 30) - 1));
        assert!(!enabled_for(None, 10 << 30));
        assert!(!enabled_for(None, 0));
        assert!(enabled_for(Some(true), 24 << 30));
        assert!(!enabled_for(Some(false), 8 << 30));
    }

    #[test]
    fn a_captured_lease_is_keyed_and_released_with_its_scope() {
        let lease = Arc::new(DirectLease { kind: PoolKind::Taken, slab_id: 0, offset: 0, alloc_len: 0 });
        SLICES[0].fetch_add(1, Ordering::Relaxed);
        let (key, held) = capture_view_lease(|| {
            assert_eq!(view_lease_key(), None);
            note_view_lease(&lease);
            note_view_lease(&lease);
            view_lease_key()
        });
        assert_eq!(key, Some(Arc::as_ptr(&lease) as usize));
        assert!(Arc::ptr_eq(&held.unwrap(), &lease));
        assert_eq!(view_lease_key(), None);
        note_view_lease(&lease);
        assert_eq!(Arc::strong_count(&lease), 1);
    }
}
