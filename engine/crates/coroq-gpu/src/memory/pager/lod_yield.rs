// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::memory::card_budget::{self, pressure};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

pub const STEPS: u8 = 3;
const STARVED_REFUSALS: u64 = 1000;
const STARVED_SECONDS: u32 = 3;
const CALM_REFUSALS: u64 = 100;
const CALM_PERCENT: u64 = 92;
const CALM_SECONDS: u32 = 30;
const RESERVE_FULL: u32 = 90;
const RESERVE_ROOMY: u32 = 65;
const CARD_FULL: u32 = 98;
const CARD_OVER: u32 = 100;
const CARD_SECONDS: u32 = 10;

static LEVEL: AtomicU8 = AtomicU8::new(0);
static SEEN: AtomicU64 = AtomicU64::new(0);
static RESERVES: AtomicU32 = AtomicU32::new(0);
static FARTHER: AtomicBool = AtomicBool::new(false);
static WATCH: Mutex<Watch> = Mutex::new(Watch::new());

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked(std::env::var("COROQ_LOD_YIELD").ok().as_deref()))
}

fn causes() -> [bool; 2] {
    static ON: OnceLock<[bool; 2]> = OnceLock::new();
    *ON.get_or_init(|| {
        let [reserves, card] =
            ["COROQ_LOD_YIELD_RESERVES", "COROQ_LOD_YIELD_CARD"].map(|name| asked(std::env::var(name).ok().as_deref()));
        tracing::info!(
            reserves,
            card,
            "draw distance: farther than the title's own, it is given up a third at a time while the title's stream pool \
             starves, while a reserve of the title is {RESERVE_FULL} % full (COROQ_LOD_YIELD_RESERVES) and while the card \
             holds {CARD_FULL} % of its budget (COROQ_LOD_YIELD_CARD)"
        );
        [reserves, card]
    })
}

fn asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub fn level() -> u8 {
    LEVEL.load(Relaxed)
}

pub fn farther(on: bool) {
    FARTHER.store(on, Relaxed);
}

pub fn reserves_fill(percent: u32) {
    RESERVES.store(percent, Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Second {
    pub(crate) refused: u64,
    pub(crate) used_mb: u64,
    pub(crate) budget_mb: u64,
    pub(crate) lending: bool,
    pub(crate) reserve_percent: u32,
    pub(crate) card_percent: u32,
    pub(crate) card_calm: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cause {
    Pool,
    Reserve,
    Card,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Watch {
    starved_s: u32,
    reserve_s: u32,
    card_s: u32,
    calm_s: u32,
    level: u8,
}

impl Watch {
    pub(crate) const fn new() -> Self {
        Watch { starved_s: 0, reserve_s: 0, card_s: 0, calm_s: 0, level: 0 }
    }

    pub(crate) fn step(&mut self, s: Second) -> Option<(u8, Option<Cause>)> {
        let run = |seconds: u32, more: u32| if more > 0 { seconds.saturating_add(more) } else { 0 };
        let calm = s.refused < CALM_REFUSALS
            && s.used_mb.saturating_mul(100) <= s.budget_mb.saturating_mul(CALM_PERCENT)
            && s.reserve_percent <= RESERVE_ROOMY
            && s.card_calm;
        self.starved_s = run(self.starved_s, u32::from(s.refused >= STARVED_REFUSALS && !s.lending));
        self.reserve_s = run(self.reserve_s, u32::from(s.reserve_percent >= RESERVE_FULL));
        self.card_s = run(self.card_s, u32::from(s.card_percent >= CARD_FULL) + u32::from(s.card_percent >= CARD_OVER));
        self.calm_s = run(self.calm_s, u32::from(calm));
        let cause = if self.starved_s >= STARVED_SECONDS {
            Some(Cause::Pool)
        } else if self.reserve_s >= STARVED_SECONDS {
            Some(Cause::Reserve)
        } else if self.card_s >= CARD_SECONDS {
            Some(Cause::Card)
        } else {
            None
        };
        if cause.is_some() && self.level < STEPS {
            *self = Watch { level: self.level + 1, ..Watch::new() };
            return Some((self.level, cause));
        }
        if self.calm_s >= CALM_SECONDS && self.level > 0 {
            self.level -= 1;
            self.calm_s = 0;
            return Some((self.level, None));
        }
        None
    }
}

fn card() -> (u32, bool) {
    let percent = card_budget::figures().map_or(0, |f| f.used.saturating_mul(100) / f.budget.max(1));
    (percent.min(1000) as u32, pressure::level() == pressure::CALM)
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
    let mut w = WATCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if !FARTHER.load(Relaxed) {
        *w = Watch::new();
        LEVEL.store(0, Relaxed);
        return;
    }
    let [by_reserves, by_card] = causes();
    let (card_percent, card_calm) = if by_card { card() } else { (0, true) };
    let s = Second {
        refused,
        used_mb: used >> 20,
        budget_mb: budget >> 20,
        lending: super::loan::can_grow(),
        reserve_percent: if by_reserves { RESERVES.load(Relaxed) } else { 0 },
        card_percent,
        card_calm,
    };
    let Some((level, cause)) = w.step(s) else {
        return;
    };
    drop(w);
    LEVEL.store(level, Relaxed);
    match cause {
        Some(Cause::Pool) => tracing::warn!(
            "draw distance: the title's stream pool starves ({} hand-outs refused in the last second, {} of {} MB \
             used, three seconds in a row): {level} of {STEPS} thirds of the distance past the title's own given up \
             until the pool is calm again (COROQ_LOD_YIELD=0: never)",
            s.refused,
            s.used_mb,
            s.budget_mb
        ),
        Some(Cause::Reserve) => tracing::warn!(
            "draw distance: a reserve of the title is {} % full, three seconds in a row: {level} of {STEPS} thirds of the \
             distance past the title's own given up until it has room again (COROQ_LOD_YIELD_RESERVES=0: never)",
            s.reserve_percent
        ),
        Some(Cause::Card) => tracing::warn!(
            "draw distance: the card holds {} % of its budget, near it for {CARD_SECONDS} s or over it for half as long: \
             {level} of {STEPS} thirds of the distance past the title's own given up until the card is calm again \
             (COROQ_LOD_YIELD_CARD=0: never)",
            s.card_percent
        ),
        None => tracing::info!(
            "draw distance: calm for {CALM_SECONDS} s ({} of {} MB of the title's stream pool used, its fullest reserve at \
             {} %, the card at {} %): a third of the distance past the title's own given back, {level} of {STEPS} given up now",
            s.used_mb,
            s.budget_mb,
            s.reserve_percent,
            s.card_percent
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calm() -> Second {
        Second {
            refused: 0,
            used_mb: 4000,
            budget_mb: 6236,
            lending: false,
            reserve_percent: 0,
            card_percent: 80,
            card_calm: true,
        }
    }

    fn starved() -> Second {
        Second { refused: 2500, used_mb: 6235, ..calm() }
    }

    fn filled(reserve_percent: u32) -> Second {
        Second { reserve_percent, ..calm() }
    }

    fn card_at(card_percent: u32) -> Second {
        Second { card_percent, card_calm: card_percent < 92, ..calm() }
    }

    fn levels(w: &mut Watch, s: Second, seconds: u32) -> Vec<(u32, u8, Option<Cause>)> {
        (1..=seconds).filter_map(|n| w.step(s).map(|(level, cause)| (n, level, cause))).collect()
    }

    #[test]
    fn three_starved_seconds_give_up_a_third_and_never_more_than_three() {
        let mut w = Watch::new();
        let pool = Some(Cause::Pool);
        assert_eq!(levels(&mut w, starved(), 40), [(3, 1, pool), (6, 2, pool), (9, 3, pool)]);
        assert_eq!(w.level, STEPS);
    }

    #[test]
    fn a_second_with_room_breaks_the_run() {
        for (bad, good, needed) in [
            (starved(), Second { refused: 999, ..starved() }, STARVED_SECONDS),
            (filled(RESERVE_FULL), filled(RESERVE_FULL - 1), STARVED_SECONDS),
            (card_at(CARD_FULL), card_at(CARD_FULL - 1), CARD_SECONDS),
        ] {
            let mut w = Watch::new();
            assert_eq!(levels(&mut w, bad, needed - 1), []);
            assert_eq!(levels(&mut w, good, 1), []);
            assert_eq!(levels(&mut w, bad, needed - 1), []);
            assert_eq!(levels(&mut w, bad, 1).len(), 1);
        }
    }

    #[test]
    fn thirty_calm_seconds_give_a_third_back_one_at_a_time() {
        let mut w = Watch::new();
        levels(&mut w, starved(), 6);
        assert_eq!(w.level, 2);
        assert_eq!(levels(&mut w, calm(), 120), [(30, 1, None), (60, 0, None)]);
    }

    #[test]
    fn a_full_pool_without_refusals_is_not_calm() {
        let mut w = Watch::new();
        levels(&mut w, starved(), 3);
        assert_eq!(levels(&mut w, Second { used_mb: 6100, ..calm() }, 100), []);
        assert_eq!(levels(&mut w, Second { refused: 50, ..calm() }, 30), [(30, 0, None)]);
    }

    #[test]
    fn starving_seconds_wait_while_the_pool_may_still_borrow() {
        let mut w = Watch::new();
        assert_eq!(levels(&mut w, Second { lending: true, ..starved() }, 10), []);
        assert_eq!(levels(&mut w, starved(), 3), [(3, 1, Some(Cause::Pool))]);
    }

    #[test]
    fn a_reserve_nearly_full_gives_up_a_third_and_keeps_it_until_the_reserve_has_room() {
        let mut w = Watch::new();
        assert_eq!(levels(&mut w, filled(RESERVE_FULL - 1), 60), []);
        assert_eq!(levels(&mut w, filled(RESERVE_FULL), 3), [(3, 1, Some(Cause::Reserve))]);
        assert_eq!(levels(&mut w, filled(RESERVE_ROOMY + 1), 300), []);
        assert_eq!(levels(&mut w, filled(RESERVE_ROOMY), 30), [(30, 0, None)]);
    }

    #[test]
    fn a_reserve_that_stays_full_gives_up_every_third_even_while_the_pool_may_borrow() {
        let mut w = Watch::new();
        let reserve = Some(Cause::Reserve);
        let full = Second { lending: true, ..filled(100) };
        assert_eq!(levels(&mut w, full, 30), [(3, 1, reserve), (6, 2, reserve), (9, 3, reserve)]);
    }

    #[test]
    fn a_card_at_the_brim_gives_up_a_third_every_ten_seconds_and_twice_as_fast_over_its_budget() {
        let card = Some(Cause::Card);
        let mut w = Watch::new();
        assert_eq!(levels(&mut w, card_at(CARD_FULL - 1), 300), []);
        assert_eq!(levels(&mut w, card_at(CARD_FULL), 60), [(10, 1, card), (20, 2, card), (30, 3, card)]);
        let mut w = Watch::new();
        assert_eq!(levels(&mut w, card_at(CARD_OVER), 60), [(5, 1, card), (10, 2, card), (15, 3, card)]);
    }

    #[test]
    fn the_recorded_drive_gives_up_a_third_eight_seconds_before_its_card_passes_its_budget() {
        let card = [
            96, 96, 97, 99, 99, 99, 99, 99, 99, 99, 98, 99, 99, 99, 99, 99, 99, 99, 99, 99, 101, 101, 100, 100, 99, 99, 98, 98,
        ];
        let mut w = Watch::new();
        let first = card.iter().position(|&percent| w.step(card_at(percent)).is_some());
        let over = card.iter().position(|&percent| percent > 100);
        assert_eq!((first, over), (Some(12), Some(20)));
        assert_eq!(w.level, 1);
    }

    #[test]
    fn a_card_that_is_not_calm_gets_nothing_back() {
        let mut w = Watch::new();
        levels(&mut w, card_at(CARD_OVER), 5);
        assert_eq!(levels(&mut w, card_at(95), 600), []);
        assert_eq!(levels(&mut w, card_at(85), 30), [(30, 0, None)]);
    }

    #[test]
    fn the_switch_reads_zero_as_off() {
        assert!(asked(None));
        assert!(asked(Some("1")));
        assert!(!asked(Some("0")));
        assert!(!asked(Some(" 0 ")));
    }
}
