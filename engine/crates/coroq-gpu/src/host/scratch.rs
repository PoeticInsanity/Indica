// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

mod slices;

pub(super) use slices::copy_sources;

pub(super) struct ScratchBlock {
    pub(super) buffer: ID3D12Resource,
    pub(super) data: usize,
    gpu: u64,
    card: bool,
}

unsafe impl Send for ScratchBlock {}

#[derive(Default)]
pub(super) struct ListScratch {
    pub(super) chunks: Vec<(ScratchBlock, u64)>,
    pub(super) current: usize,
    pub(super) used: u64,
}

unsafe impl Send for ListScratch {}

impl Drop for ListScratch {
    fn drop(&mut self) {
        recycle_blocks(std::mem::take(&mut self.chunks));
    }
}

const BLOCK_BYTES: u64 = 4 << 20;
const FIRST_BLOCK_BYTES: u64 = 256 << 10;
const IDLE_POOL_BUDGET: u64 = 128 << 20;

fn idle_budget() -> u64 {
    let caps = crate::memory::commit::caps();
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        crate::memory::commit::say_cap(
            "idle scratch upload chunks",
            &match caps {
                Some(c) => format!("{} MB kept (64 MB under pressure, else 128 MB)", c.idle_scratch >> 20),
                None => "128 MB kept, the fixed bound".to_owned(),
            },
        );
    });
    caps.map_or(IDLE_POOL_BUDGET, |c| c.idle_scratch)
}

pub(super) static SCRATCH_IN_CARD: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

#[track_caller]
fn create_scratch_buffer(host: &Host, size: u64) -> Option<(ID3D12Resource, *mut u8)> {
    if super::gpu_upload::scratch_in_card()
        && !super::gpu_upload::chosen()
        && let Some(made) = host.card_mapped_buffer(Pool::Bind, size)
    {
        SCRATCH_IN_CARD[0].fetch_add(1, Ordering::Relaxed);
        SCRATCH_IN_CARD[1].fetch_add(size, Ordering::Relaxed);
        return Some(made);
    }
    host.upload_buffer(Pool::Bind, size)
}

const SPARE_CARD_MOST: u64 = 64 << 20;
const SPARE_CARD_MOST_TIGHT: u64 = 32 << 20;

pub(super) struct Spare<T> {
    first: Vec<T>,
    full: Vec<T>,
    bytes: u64,
    pub(super) card_bytes: u64,
    is_card: fn(&T) -> bool,
    unused: [usize; 2],
    min_unused: [usize; 2],
    prev_min: [usize; 2],
    window_frame: u64,
    last_alloc_frame: [u64; 2],
    cap: u64,
    card_cap: u64,
}

impl<T> Spare<T> {
    #[cfg(test)]
    fn with_card(is_card: fn(&T) -> bool) -> Self {
        Self::with_budget(is_card, false, IDLE_POOL_BUDGET)
    }

    fn with_budget(is_card: fn(&T) -> bool, tight: bool, cap: u64) -> Self {
        Spare {
            first: Vec::new(),
            full: Vec::new(),
            bytes: 0,
            card_bytes: 0,
            is_card,
            unused: [0; 2],
            min_unused: [0; 2],
            prev_min: [0; 2],
            window_frame: 0,
            last_alloc_frame: [0; 2],
            cap,
            card_cap: card_cap(tight),
        }
    }

    fn take(&mut self, size: u64) -> Option<T> {
        let chunk = match size {
            FIRST_BLOCK_BYTES => self.first.pop()?,
            BLOCK_BYTES => self.full.pop()?,
            _ => return None,
        };
        self.bytes -= size;
        if (self.is_card)(&chunk) {
            self.card_bytes -= size;
            let bin = usize::from(size == BLOCK_BYTES);
            self.unused[bin] -= 1;
            self.min_unused[bin] = self.min_unused[bin].min(self.unused[bin]);
        }
        Some(chunk)
    }

    fn give(&mut self, chunks: &mut Vec<(T, u64)>) {
        let kept = chunks.extract_if(.., |(chunk, size)| {
            let size = *size;
            let card = (self.is_card)(chunk);
            if !matches!(size, FIRST_BLOCK_BYTES | BLOCK_BYTES)
                || size > self.cap.saturating_sub(self.bytes)
                || (card && size > self.card_cap.saturating_sub(self.card_bytes))
            {
                return false;
            }
            self.bytes += size;
            if card {
                self.card_bytes += size;
            }
            true
        });
        for (chunk, size) in kept {
            if (self.is_card)(&chunk) {
                self.unused[usize::from(size == BLOCK_BYTES)] += 1;
            }
            if size == FIRST_BLOCK_BYTES {
                self.first.push(chunk);
            } else {
                self.full.push(chunk);
            }
        }
    }

    fn trim(&mut self, frame: u64, level: super::bind_trim::TrimPressure) -> Vec<T> {
        use super::bind_trim::{ALLOCATION_COOLDOWN, PRESSURE_WINDOW, TrimPressure, drain_cold};
        let pressure = level != TrimPressure::Calm;
        let window = if pressure { PRESSURE_WINDOW } else { 120 };
        let mut removed = Vec::new();
        if frame.saturating_sub(self.window_frame) < window {
            return removed;
        }
        let floor = if level == TrimPressure::OverBudget { 8 << 20 } else { 16 << 20 };
        let mut budget = self.card_bytes.saturating_sub(floor).min(4 * BLOCK_BYTES);
        for (i, bin, size) in [(1, &mut self.full, BLOCK_BYTES), (0, &mut self.first, FIRST_BLOCK_BYTES)] {
            let ready = frame.saturating_sub(self.last_alloc_frame[i]) >= ALLOCATION_COOLDOWN;
            let cold = self.prev_min[i].min(self.min_unused[i]);
            let unused = if pressure && ready { self.min_unused[i] } else { cold };
            let n = unused.saturating_sub(1).min((budget / size) as usize);
            drain_cold(bin, n, self.is_card, &mut removed);
            self.unused[i] -= n;
            self.min_unused[i] -= n;
            let bytes = n as u64 * size;
            self.bytes -= bytes;
            self.card_bytes -= bytes;
            budget -= bytes;
        }
        self.prev_min = self.min_unused;
        self.min_unused = self.unused;
        self.window_frame = frame;
        removed
    }
}

impl<T> Spare<T> {
    fn shed_pc(&mut self) -> Vec<T> {
        let is_card = self.is_card;
        let mut removed = Vec::new();
        for (bin, size) in [(&mut self.full, BLOCK_BYTES), (&mut self.first, FIRST_BLOCK_BYTES)] {
            let before = removed.len();
            removed.extend(bin.extract_if(.., |c| !is_card(c)));
            self.bytes -= (removed.len() - before) as u64 * size;
        }
        removed
    }
}

pub(super) fn shed_pc_spares() -> u64 {
    if !crate::memory::card_budget::shared_pressed() {
        return 0;
    }
    let (removed, bytes) = {
        let mut pool = IDLE_BLOCKS.lock().unwrap_or_else(|e| e.into_inner());
        let before = pool.bytes;
        let removed = pool.shed_pc();
        (removed, before - pool.bytes)
    };
    if !removed.is_empty() {
        for i in [1, 3] {
            ALIVE[i].fetch_sub(removed.len() as u64, Ordering::Relaxed);
            ALIVE[i + 1].fetch_sub(bytes, Ordering::Relaxed);
        }
    }
    drop(removed);
    bytes
}

fn card_cap(tight: bool) -> u64 {
    if tight { SPARE_CARD_MOST_TIGHT } else { SPARE_CARD_MOST }
}

static IDLE_BLOCKS: std::sync::LazyLock<Mutex<Spare<ScratchBlock>>> = std::sync::LazyLock::new(|| {
    Mutex::new(Spare::with_budget(|c: &ScratchBlock| c.card, crate::memory::card_budget::tight_budget(), IDLE_POOL_BUDGET))
});

pub(super) static SPARE_CARD_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn acquire_block(host: &Host, size: u64) -> Option<(ScratchBlock, bool)> {
    let spare = {
        let mut pool = IDLE_BLOCKS.lock().unwrap_or_else(|e| e.into_inner());
        let chunk = pool.take(size);
        if chunk.is_none() && matches!(size, FIRST_BLOCK_BYTES | BLOCK_BYTES) {
            pool.last_alloc_frame[usize::from(size == BLOCK_BYTES)] = crate::submission::frame::current();
        }
        SPARE_CARD_BYTES.store(pool.card_bytes, Ordering::Relaxed);
        chunk
    };
    if let Some(chunk) = spare {
        ALIVE[3].fetch_sub(1, Ordering::Relaxed);
        ALIVE[4].fetch_sub(size, Ordering::Relaxed);
        ALIVE[5].fetch_add(1, Ordering::Relaxed);
        return Some((chunk, false));
    }
    let (buffer, data) = create_scratch_buffer(host, size)?;
    name(&buffer, || "list scratch".into());
    let gpu = unsafe { buffer.GetGPUVirtualAddress() };
    let card = unsafe {
        let mut heap = D3D12_HEAP_PROPERTIES::default();
        buffer.GetHeapProperties(Some(&mut heap), None).is_ok() && heap.Type.0 == 5
    };
    ALIVE[1].fetch_add(1, Ordering::Relaxed);
    ALIVE[2].fetch_add(size, Ordering::Relaxed);
    let chunk = ScratchBlock {
        buffer,
        data: data as usize,
        gpu,
        card,
    };
    Some((chunk, true))
}

pub(super) fn recycle_blocks(mut chunks: Vec<(ScratchBlock, u64)>) {
    if chunks.is_empty() {
        return;
    }
    let cap = if crate::memory::card_budget::shared_pressed() { 0 } else { idle_budget() };
    let tight = crate::memory::card_budget::tight_budget();
    {
        let mut spare = IDLE_BLOCKS.lock().unwrap_or_else(|e| e.into_inner());
        (spare.cap, spare.card_cap) = (cap, card_cap(tight));
        give_blocks_to(&mut chunks, &mut spare, &ALIVE);
        SPARE_CARD_BYTES.store(spare.card_bytes, Ordering::Relaxed);
    }
    drop(chunks);
}

fn give_blocks_to<T>(chunks: &mut Vec<(T, u64)>, spare: &mut Spare<T>, alive: &[std::sync::atomic::AtomicU64; 8]) {
    let (count, bytes) = (chunks.len(), spare.bytes);
    spare.give(chunks);
    if chunks.len() != count {
        alive[3].fetch_add((count - chunks.len()) as u64, Ordering::Relaxed);
        alive[4].fetch_add(spare.bytes - bytes, Ordering::Relaxed);
    }
    if !chunks.is_empty() {
        alive[1].fetch_sub(chunks.len() as u64, Ordering::Relaxed);
        let released = chunks.iter().fold(0u64, |sum, c| sum.wrapping_add(c.1));
        alive[2].fetch_sub(released, Ordering::Relaxed);
    }
}

pub(super) fn trim_scratch(frame: u64, pressure: super::bind_trim::TrimPressure) -> u64 {
    trim_spare(&IDLE_BLOCKS, &ALIVE, frame, pressure)
}

fn trim_spare<T>(
    spare: &Mutex<Spare<T>>,
    alive: &[std::sync::atomic::AtomicU64; 8],
    frame: u64,
    pressure: super::bind_trim::TrimPressure,
) -> u64 {
    let (removed, bytes) = {
        let mut pool = spare.lock().unwrap_or_else(|e| e.into_inner());
        let before = pool.card_bytes;
        let removed = pool.trim(frame, pressure);
        let bytes = before - pool.card_bytes;
        if !removed.is_empty() {
            for i in [1, 3] {
                alive[i].fetch_sub(removed.len() as u64, Ordering::Relaxed);
                alive[i + 1].fetch_sub(bytes, Ordering::Relaxed);
            }
            SPARE_CARD_BYTES.store(pool.card_bytes, Ordering::Relaxed);
        }
        (removed, bytes)
    };
    drop(removed);
    bytes
}

impl HostList {
    pub(crate) fn upload(&self, host: &Host, size: u64) -> Option<(ID3D12Resource, *mut u8)> {
        let (buffer, data) = host.upload_buffer(Pool::Upload, size)?;
        name(&buffer, || format!("list upload {size:#x}"));
        self.deferred().hold_upload(buffer.clone(), size);
        Some((buffer, data))
    }

    pub(crate) fn scratch(&self, len: u64) -> Option<(u64, *mut u8)> {
        self.scratch_at(len, false, false).map(|(_, gpu, data)| (gpu, data))
    }

    #[allow(clippy::type_complexity)]
    pub(crate) fn scratch_view(&self, len: u64) -> Option<(windows::core::InterfaceRef<'_, ID3D12Resource>, u64, u64, *mut u8)> {
        let (place, gpu, data) = self.scratch_at(len, true, false)?;
        let (buffer, offset) = place?;
        Some((buffer, offset, gpu, data))
    }

    #[allow(clippy::type_complexity)]
    pub(crate) fn scratch_view_words(&self, len: u64) -> Option<(windows::core::InterfaceRef<'_, ID3D12Resource>, u64, u64, *mut u8)> {
        let (place, gpu, data) = self.scratch_at(len, true, words16())?;
        let (buffer, offset) = place?;
        Some((buffer, offset, gpu, data))
    }

    #[allow(clippy::type_complexity)]
    fn scratch_at(&self, len: u64, place: bool, words: bool) -> Option<(Option<(windows::core::InterfaceRef<'_, ID3D12Resource>, u64)>, u64, *mut u8)> {
        let lent = |buffer: &ID3D12Resource| unsafe {
            windows::core::InterfaceRef::from_raw(std::ptr::NonNull::new_unchecked(buffer.as_raw()))
        };
        let host = host()?;
        self.touch(super::lists::touched::SCRATCH);
        let mut s = self.scratch.lock().unwrap_or_else(|e| e.into_inner());
        let (len, align) = reservation(len, words);
        if len > BLOCK_BYTES {
            let (buffer, data) = create_scratch_buffer(host, len)?;
            name(&buffer, || format!("list scratch {len:#x}"));
            let gpu = unsafe { buffer.GetGPUVirtualAddress() };
            let place = place.then(|| (lent(&buffer), 0));
            self.deferred().hold_upload(buffer, len);
            return Some((place, gpu, data));
        }
        let (chunk, at) = s.carve(len, align, |size| {
            acquire_block(host, size).map(|(chunk, _)| chunk)
        })?;
        let (data, gpu) = (s.chunks[chunk].0.data, s.chunks[chunk].0.gpu);
        let place = place.then(|| (lent(&s.chunks[chunk].0.buffer), at));
        Some((place, gpu + at, (data + at as usize) as *mut u8))
    }

    pub(crate) fn scratch_kept(&self) -> u64 {
        let scratch = self.scratch.lock().unwrap_or_else(|e| e.into_inner());
        scratch.chunks.iter().map(|c| c.1).sum()
    }
}

const GRANULE: u64 = 256;

const WORD_GRANULE: u64 = 16;

fn reservation(len: u64, words: bool) -> (u64, u64) {
    let granule = if words { WORD_GRANULE } else { GRANULE };
    (len.max(1).next_multiple_of(granule), granule)
}

fn words16() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_SCRATCH_WORDS16").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "list scratch: the word lists take {} (COROQ_SCRATCH_WORDS16{})",
            if on { "16-byte ranges, the constant views 256-byte ones" } else { "256-byte ranges, as the constant views" },
            if on { "=0: 256-byte ranges, as before" } else { "=0" }
        );
        on
    })
}

impl ListScratch {
    fn carve(
        &mut self,
        len: u64,
        align: u64,
        acquire: impl FnOnce(u64) -> Option<ScratchBlock>,
    ) -> Option<(usize, u64)> {
        while self.current < self.chunks.len()
            && self.used.next_multiple_of(align) + len > self.chunks[self.current].1
        {
            (self.current, self.used) = (self.current + 1, 0);
        }
        if self.current == self.chunks.len() {
            let size = if self.chunks.is_empty() && len <= FIRST_BLOCK_BYTES {
                FIRST_BLOCK_BYTES
            } else {
                BLOCK_BYTES
            };
            let chunk = acquire(size)?;
            self.chunks.push((chunk, size));
            self.used = 0;
        }
        let at = self.used.next_multiple_of(align);
        self.used = at + len;
        Some((self.current, at))
    }
}

#[cfg(test)]
mod spare_tests {
    use super::super::bind_trim::TrimPressure;
    use super::*;
    use std::sync::atomic::AtomicU64;

    #[test]
    fn spare_trim_preserves_lifo_hot_end_skips_pc_chunks_and_keeps_alive_exact() {
        use std::sync::{Arc, Weak};
        struct Probe(usize, bool, Weak<Mutex<Spare<Probe>>>);
        impl Drop for Probe {
            fn drop(&mut self) {
                if let Some(pool) = self.2.upgrade() {
                    assert!(pool.try_lock().is_ok());
                }
            }
        }
        let pool = Arc::new(Mutex::new(Spare::with_card(|c: &Probe| c.1)));
        let alive = [const { AtomicU64::new(0) }; 8];
        let mut chunks: Vec<_> = (0..10)
            .map(|i| (Probe(i, i != 1 && i != 8, Arc::downgrade(&pool)), if i < 7 { BLOCK_BYTES } else { FIRST_BLOCK_BYTES }))
            .collect();
        alive[1].store(10, Ordering::Relaxed);
        alive[2].store(7 * BLOCK_BYTES + 3 * FIRST_BLOCK_BYTES, Ordering::Relaxed);
        give_blocks_to(&mut chunks, &mut pool.lock().unwrap(), &alive);
        assert!(chunks.is_empty());
        trim_spare(&pool, &alive, 45, TrimPressure::Target);
        trim_spare(&pool, &alive, 90, TrimPressure::Target);
        let pool = pool.lock().unwrap();
        assert_eq!(pool.full.iter().map(|p| p.0).collect::<Vec<_>>(), [1, 3, 4, 5, 6]);
        assert_eq!(pool.first.iter().map(|p| p.0).collect::<Vec<_>>(), [8, 9]);
        assert_eq!(pool.card_bytes, 4 * BLOCK_BYTES + FIRST_BLOCK_BYTES);
        assert_eq!(pool.bytes, 5 * BLOCK_BYTES + 2 * FIRST_BLOCK_BYTES);
        for i in [1, 3] {
            assert_eq!(alive[i].load(Ordering::Relaxed), 7);
            assert_eq!(alive[i + 1].load(Ordering::Relaxed), pool.bytes);
        }
    }

    #[test]
    fn pressure_trim_protects_recent_allocations_and_hot_chunks() {
        let mut pool = Spare::with_card(|_: &usize| true);
        pool.give(&mut (0..10).map(|i| (i, BLOCK_BYTES)).collect());
        pool.last_alloc_frame[1] = 100;
        assert!(pool.trim(100, TrimPressure::Target).is_empty());
        assert!(pool.trim(145, TrimPressure::Target).is_empty());
        let mut hot: Vec<_> = (0..8).map(|_| (pool.take(BLOCK_BYTES).unwrap(), BLOCK_BYTES)).collect();
        pool.give(&mut hot);
        assert!(pool.trim(189, TrimPressure::Target).is_empty());
        assert_eq!(pool.trim(190, TrimPressure::Target), [0]);
        assert_eq!(pool.card_bytes, 9 * BLOCK_BYTES);
        assert!(pool.trim(191, TrimPressure::Target).is_empty());
    }

    #[test]
    fn pressure_trim_reclaims_two_window_cold_chunks_during_cooldown() {
        let mut pool = Spare::with_card(|_: &usize| true);
        pool.give(&mut (0..10).map(|i| (i, BLOCK_BYTES)).collect());
        pool.last_alloc_frame[1] = 100;
        assert!(pool.trim(100, TrimPressure::Target).is_empty());
        assert!(pool.trim(145, TrimPressure::Target).is_empty());
        let mut hot: Vec<_> = (0..6).map(|_| (pool.take(BLOCK_BYTES).unwrap(), BLOCK_BYTES)).collect();
        pool.give(&mut hot);
        pool.last_alloc_frame[1] = 185;
        assert_eq!(pool.trim(190, TrimPressure::Target), [0, 1, 2]);
        assert_eq!(pool.card_bytes, 7 * BLOCK_BYTES);
    }

    #[test]
    fn first_bin_miss_does_not_block_full_bin_trim() {
        let mut pool = Spare::with_card(|_: &usize| true);
        pool.give(&mut (0..6).map(|i| (i, BLOCK_BYTES)).collect());
        pool.give(&mut (6..10).map(|i| (i, FIRST_BLOCK_BYTES)).collect());
        assert!(pool.trim(45, TrimPressure::Target).is_empty());
        pool.last_alloc_frame[0] = 89;
        assert_eq!(pool.trim(90, TrimPressure::Target), [0, 1]);
        assert_eq!(pool.first, [6, 7, 8, 9]);
        pool.last_alloc_frame = [130, 130];
        assert_eq!(pool.trim(135, TrimPressure::Target), [6, 7, 8]);
        assert_eq!(pool.first, [9]);
        assert_eq!(pool.full, [2, 3, 4, 5]);
    }

    #[test]
    fn tight_budget_caps_card_spare_admission_at_32_mib() {
        for (tight, cap) in [(true, 32 << 20), (false, 64 << 20)] {
            let mut pool = Spare::with_budget(|_: &usize| true, tight, IDLE_POOL_BUDGET);
            let mut returned = (0..17).map(|i| (i, BLOCK_BYTES)).collect();
            pool.give(&mut returned);
            assert_eq!(pool.card_bytes, cap);
            assert_eq!(returned.len(), 17 - (cap / BLOCK_BYTES) as usize);
            assert!(pool.trim(45, TrimPressure::OverBudget).is_empty());
            for frame in [90, 135, 180, 225] {
                pool.trim(frame, TrimPressure::OverBudget);
            }
            assert_eq!(pool.card_bytes, 8 << 20);
        }
    }

    #[test]
    fn chunks_in_the_pc_keep_the_idle_budget_and_are_never_trimmed() {
        let mut pool = Spare::with_budget(|_: &usize| false, true, 64 << 20);
        let mut returned = (0..20).map(|i| (i, BLOCK_BYTES)).collect();
        pool.give(&mut returned);
        assert_eq!(pool.bytes, 64 << 20);
        assert_eq!(pool.card_bytes, 0);
        assert_eq!(returned.len(), 4);
        for frame in [45, 90, 135, 180] {
            assert!(pool.trim(frame, TrimPressure::OverBudget).is_empty());
        }
    }

    #[test]
    fn shedding_takes_only_the_pcs_chunks() {
        let mut pool = Spare::with_card(|c: &usize| c % 2 == 0);
        pool.give(&mut (0..6).map(|i| (i, if i < 4 { BLOCK_BYTES } else { FIRST_BLOCK_BYTES })).collect());
        let shed = pool.shed_pc();
        assert_eq!(shed, [1, 3, 5]);
        assert_eq!(pool.bytes, 2 * BLOCK_BYTES + FIRST_BLOCK_BYTES);
        assert_eq!(pool.card_bytes, pool.bytes);
        assert_eq!(pool.take(BLOCK_BYTES), Some(2));
    }

    #[test]
    fn spare_demand_requires_two_cold_windows_after_burst_reuse() {
        let mut pool = Spare::with_card(|_: &usize| true);
        pool.give(&mut (0..10).map(|i| (i, BLOCK_BYTES)).collect());
        assert!(pool.trim(120, TrimPressure::Calm).is_empty());
        assert!(pool.trim(240, TrimPressure::Calm).is_empty());
        let mut busy: Vec<_> = (0..9).map(|_| (pool.take(BLOCK_BYTES).unwrap(), BLOCK_BYTES)).collect();
        pool.give(&mut busy);
        assert!(pool.trim(360, TrimPressure::Calm).is_empty());
        assert!(pool.trim(480, TrimPressure::Calm).is_empty());
        assert_eq!(pool.trim(600, TrimPressure::Calm).len(), 4);
        assert_eq!(pool.card_bytes, 6 * BLOCK_BYTES);
    }

    #[test]
    fn takes_the_last_returned_chunk_of_the_requested_size() {
        let mut pool = Spare::with_card(|_: &usize| false);
        let mut chunks = vec![(1, FIRST_BLOCK_BYTES), (2, BLOCK_BYTES)];
        pool.give(&mut chunks);
        chunks.extend([(3, FIRST_BLOCK_BYTES), (4, BLOCK_BYTES)]);
        pool.give(&mut chunks);
        assert!(chunks.is_empty());
        assert_eq!(pool.take(BLOCK_BYTES), Some(4));
        assert_eq!(pool.take(FIRST_BLOCK_BYTES), Some(3));
        assert_eq!(pool.take(4096), None);
    }
}
