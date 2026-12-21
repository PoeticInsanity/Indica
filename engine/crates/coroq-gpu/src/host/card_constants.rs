// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use super::bind_trim::TrimPressure;
use super::scratch::surplus::{GRACE, Surplus, most_under};

pub(super) const CARD_CONST_FIRST: u64 = 256 << 10;
pub(super) const CARD_CONST_FULL: u64 = 1 << 20;
const CARD_CONST_SPARE_MOST: u64 = 32 << 20;

pub(super) struct CardConstPool<T> {
    first: Vec<T>,
    full: Vec<T>,
    pub(super) bytes: u64,
    surplus: Surplus<T>,
    min_unused: [usize; 2],
    window_frame: u64,
    pub(super) last_alloc_frame: u64,
}

impl<T> CardConstPool<T> {
    pub(super) fn new() -> Self {
        Self {
            first: Vec::with_capacity((CARD_CONST_SPARE_MOST / CARD_CONST_FIRST) as usize),
            full: Vec::with_capacity((CARD_CONST_SPARE_MOST / CARD_CONST_FULL) as usize),
            bytes: 0,
            surplus: Surplus::new(CARD_CONST_SPARE_MOST, CARD_CONST_SPARE_MOST),
            min_unused: [0; 2],
            window_frame: 0,
            last_alloc_frame: 0,
        }
    }

    pub(super) fn take(&mut self, size: u64) -> Option<T> {
        let slab = match size {
            CARD_CONST_FIRST => self.first.pop()?,
            CARD_CONST_FULL => self.full.pop()?,
            _ => return None,
        };
        let bin = usize::from(size == CARD_CONST_FULL);
        let remaining = if bin == 0 { self.first.len() } else { self.full.len() };
        self.min_unused[bin] = self.min_unused[bin].min(remaining);
        self.bytes -= size;
        Some(slab)
    }

    pub(super) fn give(&mut self, slabs: &mut Vec<(T, u64)>) {
        let kept = slabs.extract_if(.., |&mut (_, size)| {
            if !matches!(size, CARD_CONST_FIRST | CARD_CONST_FULL) || size > CARD_CONST_SPARE_MOST - self.bytes {
                return false;
            }
            self.bytes += size;
            true
        });
        for (slab, size) in kept {
            if size == CARD_CONST_FIRST {
                self.first.push(slab);
            } else {
                self.full.push(slab);
            }
        }
    }

    pub(super) fn trim(&mut self, frame: u64) -> Vec<T> {
        let mut removed = Vec::new();
        if frame.saturating_sub(self.window_frame) < super::bind_trim::PRESSURE_WINDOW {
            return removed;
        }
        if frame.saturating_sub(self.last_alloc_frame) >= super::bind_trim::ALLOCATION_COOLDOWN || self.bytes > (16 << 20) {
            let mut budget = self.bytes.saturating_sub(8 << 20).min(8 << 20);
            for (i, bin, size) in [(1, &mut self.full, CARD_CONST_FULL), (0, &mut self.first, CARD_CONST_FIRST)] {
                let n = self.min_unused[i].saturating_sub(2).min((budget / size) as usize);
                super::bind_trim::drain_cold(bin, n, |_| true, &mut removed);
                budget -= n as u64 * size;
                self.bytes -= n as u64 * size;
            }
        }
        self.min_unused = [self.first.len(), self.full.len()];
        self.window_frame = frame;
        removed
    }
}

pub(super) static CARD_CONST_SPARE: std::sync::LazyLock<Mutex<CardConstPool<ID3D12Resource>>> =
    std::sync::LazyLock::new(|| Mutex::new(CardConstPool::new()));

pub(super) static CARD_CONST_SPARE_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(super) static CARD_CONST_PARKED_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn take_card_const_slab(host: &Host, size: u64) -> Option<ID3D12Resource> {
    let spare = {
        let mut pool = CARD_CONST_SPARE.lock().unwrap_or_else(|e| e.into_inner());
        let mut slab = pool.take(size);
        if slab.is_none() && matches!(size, CARD_CONST_FIRST | CARD_CONST_FULL) {
            pool.last_alloc_frame = crate::submission::frame::current();
            slab = pool.surplus.take(size);
            CARD_CONST_PARKED_BYTES.store(pool.surplus.bytes, Ordering::Relaxed);
        }
        CARD_CONST_SPARE_BYTES.store(pool.bytes, Ordering::Relaxed);
        slab
    };
    if let Some(slab) = spare {
        return Some(slab);
    }
    let buffer = host.uav_buffer(Pool::Bind, size)?;
    name(&buffer, || "list constants on the card".into());
    Some(buffer)
}

#[derive(Default)]
pub(crate) struct CardConstants {
    slabs: Vec<(ID3D12Resource, u64)>,
    used: u64,
    pub(super) readable: bool,
}

impl CardConstants {
    pub(super) fn alloc(&mut self, host: &Host, room: u64) -> Option<(&ID3D12Resource, u64, bool)> {
        if let Some((_, cap)) = self.slabs.last()
            && self.used + room <= *cap
        {
            let at = self.used;
            self.used += room;
            let was_readable = self.readable;
            return Some((&self.slabs.last()?.0, at, was_readable));
        }
        let size = if self.slabs.is_empty() && room <= CARD_CONST_FIRST {
            CARD_CONST_FIRST
        } else if room <= CARD_CONST_FULL {
            CARD_CONST_FULL
        } else {
            return None;
        };
        let slab = take_card_const_slab(host, size)?;
        self.slabs.push((slab, size));
        self.used = room;
        self.readable = false;
        Some((&self.slabs.last()?.0, 0, false))
    }

    fn detach(&mut self) -> Vec<(ID3D12Resource, u64)> {
        self.used = 0;
        self.readable = false;
        std::mem::take(&mut self.slabs)
    }
}

impl Drop for CardConstants {
    fn drop(&mut self) {
        give_back(self.detach());
    }
}

fn give_back(mut slabs: Vec<(ID3D12Resource, u64)>) {
    if !slabs.is_empty() && super::objects::release::on() {
        let (frame, pressure) = (crate::submission::frame::current(), super::bind_trim::bind_pressure());
        return_slabs(slabs, &CARD_CONST_SPARE, frame, pressure, |gone| {
            let bytes = gone.iter().fold(0u64, |sum, g| sum.saturating_add(g.1));
            super::objects::release::release_later(gone, bytes);
        });
        return;
    }
    if !slabs.is_empty() {
        let mut pool = CARD_CONST_SPARE.lock().unwrap_or_else(|e| e.into_inner());
        pool.give(&mut slabs);
        CARD_CONST_SPARE_BYTES.store(pool.bytes, Ordering::Relaxed);
    }
    drop(slabs);
}

fn return_slabs<T>(
    mut slabs: Vec<(T, u64)>,
    pool: &Mutex<CardConstPool<T>>,
    frame: u64,
    pressure: TrimPressure,
    release: impl FnOnce(Vec<(T, u64)>),
) {
    let mut gone = {
        let mut pool = pool.lock().unwrap_or_else(|e| e.into_inner());
        let most = most_under(CARD_CONST_SPARE_MOST, pressure);
        pool.surplus.bound(most, most);
        let gone = pool.surplus.sweep(frame, GRACE);
        pool.give(&mut slabs);
        pool.surplus.park(&mut slabs, frame, |size| matches!(size, CARD_CONST_FIRST | CARD_CONST_FULL), |_| true);
        CARD_CONST_SPARE_BYTES.store(pool.bytes, Ordering::Relaxed);
        CARD_CONST_PARKED_BYTES.store(pool.surplus.bytes, Ordering::Relaxed);
        gone
    };
    gone.append(&mut slabs);
    if !gone.is_empty() {
        release(gone);
    }
}

pub(super) fn sweep_surplus(frame: u64, pressure: TrimPressure) -> Vec<(ID3D12Resource, u64)> {
    sweep_pool_surplus(&CARD_CONST_SPARE, frame, pressure)
}

fn sweep_pool_surplus<T>(pool: &Mutex<CardConstPool<T>>, frame: u64, pressure: TrimPressure) -> Vec<(T, u64)> {
    let mut pool = pool.lock().unwrap_or_else(|e| e.into_inner());
    let most = most_under(CARD_CONST_SPARE_MOST, pressure);
    pool.surplus.bound(most, most);
    let parked = pool.surplus.bytes;
    let gone = pool.surplus.sweep(frame, GRACE);
    if !gone.is_empty() {
        CARD_CONST_PARKED_BYTES.store(pool.surplus.bytes, Ordering::Relaxed);
        super::bind_trim::bind_trimmed(parked - pool.surplus.bytes);
    }
    gone
}

pub(super) fn return_card_constants(constants: &Mutex<CardConstants>) {
    let slabs = constants.lock().unwrap_or_else(|e| e.into_inner()).detach();
    give_back(slabs);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_const_surplus_above_16_mib_escapes_cooldown() {
        for (count, expected) in [(16, 0), (17, 8)] {
            let mut pool = CardConstPool::new();
            pool.give(&mut (0..count).map(|i| (i, CARD_CONST_FULL)).collect());
            assert!(pool.trim(45).is_empty());
            pool.last_alloc_frame = 89;
            assert_eq!(pool.trim(90).len(), expected);
            assert_eq!(pool.bytes, (count - expected) as u64 * CARD_CONST_FULL);
        }
    }

    #[test]
    fn pressure_trim_keeps_constants_reused_within_window() {
        let mut pool = CardConstPool::new();
        pool.give(&mut (0..16).map(|i| (i, CARD_CONST_FULL)).collect());
        assert!(pool.trim(45).is_empty());
        let mut hot: Vec<_> = (0..14).map(|_| (pool.take(CARD_CONST_FULL).unwrap(), CARD_CONST_FULL)).collect();
        pool.give(&mut hot);
        assert!(pool.trim(90).is_empty());
        assert_eq!(pool.trim(135).len(), 8);
    }

    #[test]
    fn card_const_spare_trim_drops_cold_front_off_lock_down_to_floor() {
        let pool = Mutex::new(CardConstPool::new());
        let mut returned: Vec<_> =
            (0..24).map(|i| (i, if i < 20 { CARD_CONST_FULL } else { CARD_CONST_FIRST })).collect();
        pool.lock().unwrap().give(&mut returned);
        assert!(pool.lock().unwrap().trim(45).is_empty());
        let cold = pool.lock().unwrap().trim(90);
        assert!(pool.try_lock().is_ok());
        assert_eq!(cold, (0..8).collect::<Vec<_>>());
        let mut p = pool.lock().unwrap();
        assert_eq!(p.bytes, 13 << 20);
        assert_eq!(p.trim(135), (8..13).collect::<Vec<_>>());
        assert_eq!(p.bytes, 8 << 20);
        assert!(p.trim(180).is_empty());
        assert_eq!(p.take(CARD_CONST_FULL), Some(19));
        assert_eq!(p.take(CARD_CONST_FIRST), Some(23));
    }

    #[test]
    fn card_constant_slabs_past_the_cap_are_parked_reused_and_released_unlocked() {
        let pool = Mutex::new(CardConstPool::new());
        let full = (CARD_CONST_SPARE_MOST / CARD_CONST_FULL) as usize;
        let slabs: Vec<_> = (0..full + 2).map(|i| (i, CARD_CONST_FULL)).collect();
        return_slabs(slabs, &pool, 7, TrimPressure::Calm, |_| panic!("nothing leaves"));
        {
            let mut p = pool.lock().unwrap();
            assert_eq!((p.bytes, p.surplus.bytes), (CARD_CONST_SPARE_MOST, 2 * CARD_CONST_FULL));
            for _ in 0..full {
                p.take(CARD_CONST_FULL).unwrap();
            }
            assert_eq!(p.take(CARD_CONST_FULL), None);
            assert_eq!(p.surplus.take(CARD_CONST_FULL), Some(full + 1));
        }
        let mut released = Vec::new();
        return_slabs(vec![(90, 4096)], &pool, 7 + GRACE, TrimPressure::Calm, |gone| {
            assert!(pool.try_lock().is_ok());
            released = gone;
        });
        assert_eq!(released, [(full, CARD_CONST_FULL), (90, 4096)]);
        assert_eq!(pool.lock().unwrap().surplus.bytes, 0);
    }

    #[test]
    fn card_constant_surplus_expires_and_yields_to_pressure_at_the_periodic_sweep() {
        let pool = Mutex::new(CardConstPool::new());
        let full = (CARD_CONST_SPARE_MOST / CARD_CONST_FULL) as usize;
        let slabs: Vec<_> = (0..full + 12).map(|i| (i, CARD_CONST_FULL)).collect();
        return_slabs(slabs, &pool, 5, TrimPressure::Calm, |_| panic!("nothing leaves"));
        assert!(sweep_pool_surplus(&pool, 5 + GRACE - 1, TrimPressure::Calm).is_empty());
        let gone = sweep_pool_surplus(&pool, 6, TrimPressure::Target);
        assert!(pool.try_lock().is_ok());
        assert_eq!(gone.iter().map(|g| g.0).collect::<Vec<_>>(), (full..full + 4).collect::<Vec<_>>());
        assert_eq!(pool.lock().unwrap().surplus.bytes, CARD_CONST_SPARE_MOST / 4);
        let gone = sweep_pool_surplus(&pool, 5 + GRACE, TrimPressure::Calm);
        assert_eq!(gone.len(), 8);
        let pool = pool.lock().unwrap();
        assert_eq!((pool.bytes, pool.surplus.bytes), (CARD_CONST_SPARE_MOST, 0));
    }

    #[test]
    fn spare_constants_stop_at_32_mib_and_keep_both_sizes() {
        let mut pool = CardConstPool::new();
        let mut returned: Vec<_> = (0..40).map(|i| (i, CARD_CONST_FULL)).collect();
        pool.give(&mut returned);
        assert_eq!(pool.bytes, CARD_CONST_SPARE_MOST);
        assert_eq!(returned.len(), 8);
        let mut odd = vec![(100, 4096), (101, CARD_CONST_FIRST)];
        pool.give(&mut odd);
        assert_eq!(odd.len(), 2, "full pool and odd sizes are left to the caller");
        assert_eq!(pool.take(CARD_CONST_FIRST), None);
        assert!(pool.take(CARD_CONST_FULL).is_some());
        let mut small = vec![(102, CARD_CONST_FIRST)];
        pool.give(&mut small);
        assert!(small.is_empty());
        assert_eq!(pool.take(CARD_CONST_FIRST), Some(102));
    }
}
