// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

pub(super) const LONG_US: u64 = 250_000;
pub(super) const LIMIT: u32 = 3;

const UNSEEN: u32 = u32::MAX;

pub(super) struct Guard {
    run: AtomicU32,
    tripped: AtomicBool,
}

pub(super) static CARD: Guard = Guard::new();
pub(super) static XELL: Guard = Guard::new();
static SEEN: AtomicU32 = AtomicU32::new(UNSEEN);

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| on_by(std::env::var("COROQ_TICK_SLEEP_GUARD").ok().as_deref()))
}

pub(super) fn on_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(super) fn step(run: u32, slept_us: u64) -> (u32, bool) {
    if slept_us > LONG_US {
        let run = run.saturating_add(1);
        (run, run >= LIMIT)
    } else {
        (0, false)
    }
}

impl Guard {
    const fn new() -> Self {
        Self { run: AtomicU32::new(0), tripped: AtomicBool::new(false) }
    }

    pub(super) fn note(&self, slept_us: u64) -> bool {
        if !on() || self.tripped() {
            return false;
        }
        let (run, trip) = step(self.run.load(Relaxed), slept_us);
        self.run.store(run, Relaxed);
        trip && !self.tripped.swap(true, Relaxed)
    }

    pub(super) fn tripped(&self) -> bool {
        self.tripped.load(Relaxed)
    }

    fn rearm(&self) -> bool {
        self.run.store(0, Relaxed);
        self.tripped.swap(false, Relaxed)
    }
}

pub(super) fn rearms() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_by(std::env::var("COROQ_TICK_SLEEP_GUARD_REARM").ok().as_deref());
        tracing::info!(
            on,
            "latency: a driver's sleep given up for holding the frames {} (COROQ_TICK_SLEEP_GUARD_REARM)",
            if on {
                "gets a new chance when the low latency mode or frame generation is changed"
            } else {
                "stays off for the rest of the session"
            }
        );
        on
    })
}

pub(super) fn seen_of(asked: u8, frame_generation: bool) -> u32 {
    u32::from(asked) << 1 | u32::from(frame_generation)
}

pub(super) fn changed(before: u32, now: u32) -> bool {
    before != UNSEEN && before != now
}

pub(super) fn rearm(asked: u8, frame_generation: bool) -> bool {
    if !on() || !rearms() {
        return false;
    }
    let now = seen_of(asked, frame_generation);
    if !changed(SEEN.swap(now, Relaxed), now) {
        return false;
    }
    CARD.rearm() | XELL.rearm()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_change_of_the_mode_or_of_frame_generation_rearms() {
        let first = seen_of(1, false);
        assert!(!changed(UNSEEN, first));
        assert!(!changed(first, first));
        assert!(changed(first, seen_of(2, false)));
        assert!(changed(first, seen_of(1, true)));
        assert!(changed(seen_of(0, true), seen_of(0, false)));
        assert_ne!(seen_of(u8::MAX, true), UNSEEN);
    }

    #[test]
    fn three_long_sleeps_in_a_row_trip() {
        let (run, trip) = step(0, LONG_US + 1);
        assert!(!trip);
        let (run, trip) = step(run, LONG_US + 1);
        assert!(!trip);
        assert!(step(run, LONG_US + 1).1);
        assert_eq!(step(run, LONG_US), (0, false));
    }

    #[test]
    fn one_driver_s_long_sleeps_leave_the_other_s_alone() {
        let (card, xell) = (Guard::new(), Guard::new());
        let mut trips = 0;
        for _ in 0..LIMIT {
            assert!(!card.note(1_000));
            trips += u32::from(xell.note(LONG_US + 1));
        }
        assert_eq!((trips, card.tripped(), xell.tripped()), (1, false, true));
        assert!(xell.rearm() && !xell.tripped() && !card.rearm());
    }
}
