// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

pub const STEPS: u8 = 3;
const STARVED_REFUSALS: u64 = 1000;
const STARVED_SECONDS: u32 = 3;
const CALM_REFUSALS: u64 = 100;
const CALM_PERCENT: u64 = 92;
const CALM_SECONDS: u32 = 30;

static LEVEL: AtomicU8 = AtomicU8::new(0);
static SEEN: AtomicU64 = AtomicU64::new(0);
static WATCH: Mutex<Watch> = Mutex::new(Watch::new());

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked(std::env::var("COROQ_LOD_YIELD").ok().as_deref()))
}

fn asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub fn level() -> u8 {
    LEVEL.load(Relaxed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Second {
    pub(crate) refused: u64,
    pub(crate) used_mb: u64,
    pub(crate) budget_mb: u64,
    pub(crate) lending: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Watch {
    starved_s: u32,
    calm_s: u32,
    level: u8,
}

impl Watch {
    pub(crate) const fn new() -> Self {
        Watch { starved_s: 0, calm_s: 0, level: 0 }
    }

    pub(crate) fn step(&mut self, s: Second) -> Option<u8> {
        let starved = s.refused >= STARVED_REFUSALS && !s.lending;
        let calm = s.refused < CALM_REFUSALS && s.used_mb.saturating_mul(100) <= s.budget_mb.saturating_mul(CALM_PERCENT);
        self.starved_s = if starved { self.starved_s.saturating_add(1) } else { 0 };
        self.calm_s = if calm { self.calm_s.saturating_add(1) } else { 0 };
        if self.starved_s >= STARVED_SECONDS && self.level < STEPS {
            self.level += 1;
            self.starved_s = 0;
            self.calm_s = 0;
            return Some(self.level);
        }
        if self.calm_s >= CALM_SECONDS && self.level > 0 {
            self.level -= 1;
            self.calm_s = 0;
            return Some(self.level);
        }
        None
    }
}

pub(crate) fn second() {
    if !on() {
        return;
    }
    let Some((used, budget, _own)) = super::pool() else {
        return;
    };
    let now = super::budget_refusals_with_waits();
    let refused = now.wrapping_sub(SEEN.swap(now, Relaxed));
    let s = Second { refused, used_mb: used >> 20, budget_mb: budget >> 20, lending: super::loan::can_grow() };
    let mut w = WATCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let was = w.level;
    let Some(level) = w.step(s) else {
        return;
    };
    drop(w);
    LEVEL.store(level, Relaxed);
    if level > was {
        tracing::warn!(
            "draw distance: the title's stream pool starves ({} hand-outs refused in the last second, {} of {} MB \
             used, three seconds in a row): {level} of {STEPS} thirds of the distance past the title's own given up \
             until the pool is calm again (COROQ_LOD_YIELD=0: never)",
            s.refused,
            s.used_mb,
            s.budget_mb
        );
    } else {
        tracing::info!(
            "draw distance: the title's stream pool calm for {CALM_SECONDS} s ({} of {} MB used): a third of the \
             distance past the title's own given back, {level} of {STEPS} given up now",
            s.used_mb,
            s.budget_mb
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starved() -> Second {
        Second { refused: 2500, used_mb: 6235, budget_mb: 6236, lending: false }
    }

    fn calm() -> Second {
        Second { refused: 0, used_mb: 4000, budget_mb: 6236, lending: false }
    }

    #[test]
    fn three_starved_seconds_give_up_a_third_and_never_more_than_three() {
        let mut w = Watch::new();
        assert_eq!(w.step(starved()), None);
        assert_eq!(w.step(starved()), None);
        assert_eq!(w.step(starved()), Some(1));
        for _ in 0..2 {
            assert_eq!(w.step(starved()), None);
        }
        assert_eq!(w.step(starved()), Some(2));
        for _ in 0..2 {
            assert_eq!(w.step(starved()), None);
        }
        assert_eq!(w.step(starved()), Some(3));
        for _ in 0..30 {
            assert_eq!(w.step(starved()), None);
        }
        assert_eq!(w.level, STEPS);
    }

    #[test]
    fn a_second_with_room_breaks_the_run() {
        let mut w = Watch::new();
        w.step(starved());
        w.step(starved());
        assert_eq!(w.step(Second { refused: 999, ..starved() }), None);
        assert_eq!(w.step(starved()), None);
        assert_eq!(w.step(starved()), None);
        assert_eq!(w.step(starved()), Some(1));
    }

    #[test]
    fn thirty_calm_seconds_give_a_third_back_one_at_a_time() {
        let mut w = Watch::new();
        for _ in 0..6 {
            w.step(starved());
        }
        assert_eq!(w.level, 2);
        for _ in 0..29 {
            assert_eq!(w.step(calm()), None);
        }
        assert_eq!(w.step(calm()), Some(1));
        for _ in 0..29 {
            assert_eq!(w.step(calm()), None);
        }
        assert_eq!(w.step(calm()), Some(0));
        for _ in 0..60 {
            assert_eq!(w.step(calm()), None);
        }
    }

    #[test]
    fn a_full_pool_without_refusals_is_not_calm() {
        let mut w = Watch::new();
        for _ in 0..3 {
            w.step(starved());
        }
        let full = Second { refused: 0, used_mb: 6100, budget_mb: 6236, lending: false };
        for _ in 0..100 {
            assert_eq!(w.step(full), None);
        }
        assert_eq!(w.level, 1);
        for _ in 0..29 {
            w.step(Second { refused: 50, ..calm() });
        }
        assert_eq!(w.step(calm()), Some(0));
    }

    #[test]
    fn starving_seconds_wait_while_the_pool_may_still_borrow() {
        let mut w = Watch::new();
        let lending = Second { lending: true, ..starved() };
        for _ in 0..10 {
            assert_eq!(w.step(lending), None);
        }
        assert_eq!(w.step(starved()), None);
        assert_eq!(w.step(starved()), None);
        assert_eq!(w.step(starved()), Some(1));
    }

    #[test]
    fn the_switch_reads_zero_as_off() {
        assert!(asked(None));
        assert!(asked(Some("1")));
        assert!(!asked(Some("0")));
        assert!(!asked(Some(" 0 ")));
    }
}
