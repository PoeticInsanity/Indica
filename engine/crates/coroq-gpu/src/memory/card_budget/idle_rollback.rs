// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

const IDLE_MS: u64 = 8_000;
const BLOCKS_PER_SECOND: u64 = 2;
const FUTILE_MS: u64 = 5_000;
const REST_MS: u64 = 15_000;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_VRAM_IDLE_ROLLBACK").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "streamed textures' heaps: on a budget of {} MB or more, space their heaps hold past the textures in them, \
             once past a floor (320 MB up to 16 GB, 384 MB above, never under three blocks) for {} s, is given back \
             by the sparse heaps' evacuation whatever the card's room, at most {BLOCKS_PER_SECOND} blocks a second, \
             resting {} s after a heap made meanwhile or {} s without one given back (COROQ_VRAM_IDLE_ROLLBACK: on \
             unless 0)",
            super::share_line() >> 20,
            IDLE_MS / 1000,
            REST_MS / 1000,
            FUTILE_MS / 1000
        );
        on
    })
}

fn floor(budget: u64, block: u64, share_under: u64) -> u64 {
    let floor = if budget < share_under {
        128 << 20
    } else if budget <= 16 << 30 {
        320 << 20
    } else {
        384 << 20
    };
    floor.max(block.saturating_mul(3))
}

#[derive(Debug, Default)]
struct Rollback {
    above_since: Option<u64>,
    second: Option<(u64, u64)>,
    last_heaps: u64,
    progress_at: u64,
    rest_until: u64,
    starts: u64,
    released: u64,
}

impl Rollback {
    const NEW: Self = Rollback {
        above_since: None,
        second: None,
        last_heaps: 0,
        progress_at: 0,
        rest_until: 0,
        starts: 0,
        released: 0,
    };

    fn end(&mut self) {
        self.above_since = None;
        self.second = None;
    }

    fn rest(&mut self, now: u64) {
        self.end();
        self.rest_until = now.saturating_add(REST_MS);
    }

    fn step(&mut self, now: u64, budget: u64, heaps: u64, taken: u64, block: u64, share_under: u64) -> bool {
        if self.second.is_some() {
            if heaps > self.last_heaps {
                self.rest(now);
                return false;
            }
            if heaps < self.last_heaps {
                self.released += self.last_heaps - heaps;
                self.progress_at = now;
            }
            self.last_heaps = heaps;
        }
        if budget == 0
            || block == 0
            || now < self.rest_until
            || heaps.saturating_sub(taken) < floor(budget, block, share_under)
        {
            self.end();
            return false;
        }
        let since = *self.above_since.get_or_insert(now);
        if now.saturating_sub(since) < IDLE_MS {
            return false;
        }
        let Some((start, at_start)) = self.second else {
            self.starts += 1;
            self.second = Some((now, heaps));
            self.last_heaps = heaps;
            self.progress_at = now;
            return true;
        };
        if now.saturating_sub(self.progress_at) >= FUTILE_MS {
            self.rest(now);
            return false;
        }
        let (start, at_start) = if now.saturating_sub(start) >= 1_000 { (now, heaps) } else { (start, at_start) };
        self.second = Some((start, at_start));
        at_start.saturating_sub(heaps) < block.saturating_mul(BLOCKS_PER_SECOND)
    }
}

static ROLLBACK: Mutex<Rollback> = Mutex::new(Rollback::NEW);
static ROLLING_BACK: AtomicBool = AtomicBool::new(false);
static LAST_FRAME: AtomicU64 = AtomicU64::new(u64::MAX);

pub(crate) fn active() -> bool {
    ROLLING_BACK.load(Relaxed)
}

pub(crate) fn frame(frame: u64) {
    if LAST_FRAME.swap(frame, Relaxed) == frame || !on() {
        return;
    }
    let Ok(mut r) = ROLLBACK.try_lock() else { return };
    let [heaps, taken] = crate::textures::heap::bytes().unwrap_or_default();
    let share_under = super::share_line();
    let budget = super::figures().map_or(0, |f| f.budget);
    let budget = if budget >= share_under { budget } else { 0 };
    let rolling = r.step(crate::host::now_ms(), budget, heaps, taken, crate::textures::heap::block(), share_under);
    if rolling != ROLLING_BACK.swap(rolling, Relaxed) {
        tracing::debug!(
            rolling,
            stranded_mb = heaps.saturating_sub(taken) >> 20,
            rollbacks = r.starts,
            released_mb = r.released >> 20,
            "streamed textures' heaps: idle rollback (COROQ_VRAM_IDLE_ROLLBACK)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;
    const GIB: u64 = 1 << 30;
    const SHARE: u64 = 10 << 30;

    fn hold(r: &mut Rollback, from: u64, to: u64, budget: u64, heaps: u64, taken: u64, block: u64) -> bool {
        let mut on = false;
        for now in (from..=to).step_by(100) {
            on = r.step(now, budget, heaps, taken, block, SHARE);
        }
        on
    }

    #[test]
    fn floors_follow_the_card_and_keep_three_blocks() {
        assert_eq!(floor(8 * GIB, 32 * MIB, SHARE), 128 * MIB);
        assert_eq!(floor(SHARE - 1, 32 * MIB, SHARE), 128 * MIB);
        assert_eq!(floor(SHARE, 32 * MIB, SHARE), 320 * MIB);
        assert_eq!(floor(15 * GIB, 64 * MIB, SHARE), 320 * MIB);
        assert_eq!(floor(16 * GIB, 128 * MIB, SHARE), 384 * MIB);
        assert_eq!(floor(22 * GIB, 128 * MIB, SHARE), 384 * MIB);
        assert_eq!(floor(8 * GIB, 64 * MIB, SHARE), 192 * MIB);
    }

    #[test]
    fn a_night_burst_rolls_back_paced_to_the_warm_reserve() {
        let (budget, block) = (15 * GIB, 64 * MIB);
        let taken = 5 * GIB;
        let mut heaps = taken + 640 * MIB;
        let mut r = Rollback::default();
        assert!(!hold(&mut r, 0, IDLE_MS - 100, budget, heaps, taken, block));
        assert!(r.step(IDLE_MS, budget, heaps, taken, block, SHARE));
        assert_eq!(r.starts, 1);
        let mut now = IDLE_MS + 100;
        heaps -= block;
        assert!(r.step(now, budget, heaps, taken, block, SHARE));
        now += 100;
        heaps -= block;
        assert!(!r.step(now, budget, heaps, taken, block, SHARE));
        assert!(!r.step(now + 500, budget, heaps, taken, block, SHARE));
        now = IDLE_MS + 1_000;
        assert!(r.step(now, budget, heaps, taken, block, SHARE));
        heaps -= 4 * block;
        assert!(heaps - taken < floor(budget, block, SHARE));
        assert!(!r.step(now + 100, budget, heaps, taken, block, SHARE));
        assert_eq!(r.released, 6 * block);
        assert!(r.above_since.is_none() && r.second.is_none());
        assert!(!hold(&mut r, now + 200, now + 60_000, budget, heaps, taken, block));
        assert_eq!(r.starts, 1);
    }

    #[test]
    fn a_rollback_waits_for_the_stranded_space_to_settle() {
        let (budget, block, taken) = (12 * GIB, 64 * MIB, 4 * GIB);
        let high = taken + GIB;
        let mut r = Rollback::default();
        assert!(!hold(&mut r, 0, 7_000, budget, high, taken, block));
        assert!(!r.step(7_100, budget, taken + 100 * MIB, taken, block, SHARE));
        assert!(!hold(&mut r, 7_200, 7_200 + IDLE_MS - 100, budget, high, taken, block));
        assert!(r.step(7_200 + IDLE_MS, budget, high, taken, block, SHARE));
    }

    #[test]
    fn growth_or_futility_rests_the_rollback() {
        let (budget, block, taken) = (16 * GIB, 64 * MIB, 6 * GIB);
        let heaps = taken + GIB;
        let mut r = Rollback::default();
        assert!(hold(&mut r, 0, IDLE_MS, budget, heaps, taken, block));
        let now = IDLE_MS + 100;
        assert!(!r.step(now, budget, heaps + block, taken, block, SHARE));
        assert_eq!(r.rest_until, now + REST_MS);
        assert!(!hold(&mut r, now, now + REST_MS - 100, budget, heaps, taken, block));
        let back = now + REST_MS;
        assert!(!hold(&mut r, back, back + IDLE_MS - 100, budget, heaps, taken, block));
        let start = back + IDLE_MS;
        assert!(r.step(start, budget, heaps, taken, block, SHARE));
        assert_eq!(r.starts, 2);
        assert!(hold(&mut r, start + 100, start + FUTILE_MS - 100, budget, heaps, taken, block));
        assert!(!r.step(start + FUTILE_MS, budget, heaps, taken, block, SHARE));
        assert_eq!(r.rest_until, start + FUTILE_MS + REST_MS);
    }

    #[test]
    fn no_rollback_without_a_budget_or_an_allocator() {
        let mut r = Rollback::default();
        assert!(!hold(&mut r, 0, 30_000, 0, 8 * GIB, GIB, 64 * MIB));
        assert!(!hold(&mut r, 0, 30_000, 16 * GIB, 8 * GIB, GIB, 0));
        assert_eq!(r.starts, 0);
    }
}
