// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

pub(crate) const STEP_MB: u64 = 512;
const MOST_MB: u64 = 2048;
const ASKED_MOST_MB: u64 = 8192;
const STARVED_REFUSALS: u64 = 1000;
const STARVED_SECONDS: u32 = 2;
const CALM_REFUSALS: u64 = 100;
const CALM_PERCENT: u64 = 92;
const CALM_SECONDS: u32 = 30;
const LEND_MARGIN_MB: u64 = 2 * STEP_MB + 2048;
const STEP_BACK_MB: u64 = 2048;
const ALL_BACK_MB: u64 = 1024;
const CARD_LEND_MB: u64 = STEP_MB + 2048;
const CARD_BACK_MB: u64 = 1024;
const ARENA_SPARE_MB: u64 = 256;

static LENT: AtomicU64 = AtomicU64::new(0);
static CAN_GROW: AtomicBool = AtomicBool::new(false);
static SEEN: AtomicU64 = AtomicU64::new(0);
static WATCH: Mutex<Watch> = Mutex::new(Watch::new());

fn asked_most(value: Option<&str>) -> Option<u64> {
    match value.map(str::trim) {
        None | Some("") => Some(MOST_MB),
        Some("0") => None,
        Some(v) => Some(v.parse::<u64>().map_or(MOST_MB, |mb| mb.min(ASKED_MOST_MB) / STEP_MB * STEP_MB)).filter(|mb| *mb != 0),
    }
}

fn switch_most() -> Option<u64> {
    static MOST: OnceLock<Option<u64>> = OnceLock::new();
    *MOST.get_or_init(|| asked_most(std::env::var("COROQ_POOL_LOAN").ok().as_deref()))
}

pub(crate) fn arena_most(arena_mb: u64, own_mb: u64, asked_mb: u64) -> u64 {
    let room = arena_mb.saturating_sub(own_mb).saturating_sub(ARENA_SPARE_MB);
    room.min(asked_mb) / STEP_MB * STEP_MB
}

pub(crate) fn lent() -> u64 {
    LENT.load(Relaxed)
}

pub(crate) fn can_grow() -> bool {
    CAN_GROW.load(Relaxed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Second {
    pub(crate) refused: u64,
    pub(crate) used_mb: u64,
    pub(crate) budget_mb: u64,
    pub(crate) own_mb: u64,
    pub(crate) margin_mb: u64,
    pub(crate) threshold_mb: u64,
    pub(crate) pressed: bool,
    pub(crate) card_free_mb: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    Starved,
    Calm,
    Commit,
    Card,
    Pressed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Watch {
    starved_s: u32,
    calm_s: u32,
    lent_mb: u64,
}

impl Watch {
    pub(crate) const fn new() -> Self {
        Watch { starved_s: 0, calm_s: 0, lent_mb: 0 }
    }

    pub(crate) fn room_for_step(&self, s: Second, most_mb: u64) -> bool {
        self.lent_mb < most_mb
            && !s.pressed
            && s.budget_mb >= s.own_mb + self.lent_mb
            && s.margin_mb >= s.threshold_mb + LEND_MARGIN_MB
            && s.card_free_mb.is_none_or(|free| free >= CARD_LEND_MB)
    }

    pub(crate) fn step(&mut self, s: Second, most_mb: u64) -> Option<(u64, Why)> {
        let starved = s.refused >= STARVED_REFUSALS;
        let calm = s.refused < CALM_REFUSALS && s.used_mb.saturating_mul(100) <= s.budget_mb.saturating_mul(CALM_PERCENT);
        self.starved_s = if starved { self.starved_s.saturating_add(1) } else { 0 };
        self.calm_s = if calm { self.calm_s.saturating_add(1) } else { 0 };
        if self.lent_mb > 0 {
            let past = s.margin_mb.saturating_sub(s.threshold_mb);
            let all = if s.pressed {
                Some(Why::Pressed)
            } else if s.margin_mb < s.threshold_mb + ALL_BACK_MB {
                Some(Why::Commit)
            } else {
                None
            };
            if let Some(why) = all {
                self.lent_mb = 0;
                self.starved_s = 0;
                self.calm_s = 0;
                return Some((0, why));
            }
            let short = if past < STEP_BACK_MB {
                Some(Why::Commit)
            } else if s.card_free_mb.is_some_and(|free| free < CARD_BACK_MB) {
                Some(Why::Card)
            } else if self.calm_s >= CALM_SECONDS {
                Some(Why::Calm)
            } else if self.lent_mb > most_mb {
                Some(Why::Calm)
            } else {
                None
            };
            if let Some(why) = short {
                self.lent_mb = self.lent_mb.saturating_sub(STEP_MB).min(most_mb);
                self.starved_s = 0;
                self.calm_s = 0;
                return Some((self.lent_mb, why));
            }
        }
        if self.starved_s >= STARVED_SECONDS && self.room_for_step(s, most_mb) {
            self.lent_mb = (self.lent_mb + STEP_MB).min(most_mb);
            self.starved_s = 0;
            self.calm_s = 0;
            return Some((self.lent_mb, Why::Starved));
        }
        None
    }
}

pub(crate) fn second() {
    let Some(asked) = switch_most() else {
        return;
    };
    let Some((used, budget, own)) = super::pool() else {
        return;
    };
    let mb = |b: u64| b >> 20;
    let arena_mb = mb(super::arena_bytes());
    let most = arena_most(arena_mb, mb(own), asked);
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        if most == 0 {
            tracing::info!(
                "streamed memory: the title's stream pool borrows nothing past its own budget of {} MB: its arena of {} \
                 MB holds no {STEP_MB} MB past it (COROQ_POOL_LOAN)",
                mb(own),
                arena_mb
            );
        } else {
            tracing::info!(
                "streamed memory: while it starves, the title's stream pool may borrow up to {most} MB past its own \
                 budget of {} MB, {STEP_MB} MB at a time, while the commit margin and the card have room (its arena \
                 {} MB; COROQ_POOL_LOAN=0: never, a number: the most in MB)",
                mb(own),
                arena_mb
            );
        }
    });
    let now = super::budget_refusals_with_waits();
    let refused = now.wrapping_sub(SEEN.swap(now, Relaxed));
    if most == 0 && lent() == 0 {
        CAN_GROW.store(false, Relaxed);
        return;
    }
    let room = crate::memory::commit::room();
    let card_free_mb = crate::memory::card_budget::figures().map(|f| mb(f.budget.saturating_sub(f.used)));
    let s = Second {
        refused,
        used_mb: mb(used),
        budget_mb: mb(budget),
        own_mb: mb(own),
        margin_mb: room.margin_mb,
        threshold_mb: crate::memory::commit::margin_threshold_mb(room.limit_mb),
        pressed: crate::memory::commit::margin::pressed(),
        card_free_mb,
    };
    let mut w = WATCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let was = w.lent_mb;
    let change = w.step(s, most);
    CAN_GROW.store(w.room_for_step(s, most), Relaxed);
    drop(w);
    let Some((lent_mb, why)) = change else {
        return;
    };
    let Some((before, after)) = super::lend_pool(lent_mb << 20) else {
        LENT.store(0, Relaxed);
        WATCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner).lent_mb = 0;
        if was != 0 {
            tracing::info!(
                "streamed memory: the title's stream pool's loan of {was} MB ends with its budget held by the commit \
                 margin's watch"
            );
        }
        return;
    };
    LENT.store(lent_mb << 20, Relaxed);
    if why == Why::Starved {
        tracing::warn!(
            "streamed memory: the title's stream pool starves ({refused} hand-outs refused in the last second, {} of {} \
             MB used, {STARVED_SECONDS} s in a row): {lent_mb} MB lent past its own budget, {} -> {} MB (commit margin \
             {} MB, threshold {} MB; the card {} MB free)",
            s.used_mb,
            s.budget_mb,
            mb(before),
            mb(after),
            s.margin_mb,
            s.threshold_mb,
            card_free_mb.map_or_else(|| "?".to_owned(), |f| f.to_string())
        );
    } else {
        let said = match why {
            Why::Calm => format!("the pool calm for {CALM_SECONDS} s"),
            Why::Commit => format!("the commit margin {} MB, {} MB past its threshold", s.margin_mb, s.margin_mb.saturating_sub(s.threshold_mb)),
            Why::Card => format!("the card {} MB free", card_free_mb.unwrap_or(0)),
            Why::Pressed => "the commit margin's watch presses".to_owned(),
            Why::Starved => unreachable!(),
        };
        tracing::info!(
            "streamed memory: {} MB of the title's stream pool's loan given back ({said}): {lent_mb} MB lent now, \
             its budget {} -> {} MB ({} MB used)",
            was.saturating_sub(lent_mb),
            mb(before),
            mb(after),
            s.used_mb
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starved() -> Second {
        Second {
            refused: 2500,
            used_mb: 6235,
            budget_mb: 6236,
            own_mb: 6236,
            margin_mb: 30_000,
            threshold_mb: 8000,
            pressed: false,
            card_free_mb: Some(7000),
        }
    }

    fn calm() -> Second {
        Second { refused: 0, used_mb: 4000, ..starved() }
    }

    fn with_budget(s: Second, w: &Watch) -> Second {
        Second { budget_mb: s.own_mb + w.lent_mb, used_mb: s.own_mb + w.lent_mb - 1, ..s }
    }

    #[test]
    fn two_starved_seconds_lend_a_step_up_to_the_most() {
        let mut w = Watch::new();
        assert_eq!(w.step(starved(), MOST_MB), None);
        assert_eq!(w.step(starved(), MOST_MB), Some((512, Why::Starved)));
        let mut lent = vec![512];
        for _ in 0..20 {
            let s = with_budget(starved(), &w);
            if let Some((mb, why)) = w.step(s, MOST_MB) {
                assert_eq!(why, Why::Starved);
                lent.push(mb);
            }
        }
        assert_eq!(lent, vec![512, 1024, 1536, 2048]);
        assert!(!w.room_for_step(with_budget(starved(), &w), MOST_MB));
    }

    #[test]
    fn no_step_while_the_budget_is_under_its_top_or_the_room_is_short() {
        let lowered = Second { budget_mb: 5000, ..starved() };
        let short = Second { margin_mb: 8000 + LEND_MARGIN_MB - 1, ..starved() };
        let card = Second { card_free_mb: Some(CARD_LEND_MB - 1), ..starved() };
        let pressed = Second { pressed: true, ..starved() };
        for s in [lowered, short, card, pressed] {
            let mut w = Watch::new();
            for _ in 0..10 {
                assert_eq!(w.step(s, MOST_MB), None, "{s:?}");
            }
        }
        let mut w = Watch::new();
        for _ in 0..10 {
            assert_eq!(w.step(starved(), 0), None);
        }
    }

    #[test]
    fn calm_gives_a_step_back_every_thirty_seconds() {
        let mut w = Watch { lent_mb: 1024, ..Watch::new() };
        for _ in 0..29 {
            assert_eq!(w.step(calm(), MOST_MB), None);
        }
        assert_eq!(w.step(calm(), MOST_MB), Some((512, Why::Calm)));
        for _ in 0..29 {
            assert_eq!(w.step(calm(), MOST_MB), None);
        }
        assert_eq!(w.step(calm(), MOST_MB), Some((0, Why::Calm)));
        for _ in 0..100 {
            assert_eq!(w.step(calm(), MOST_MB), None);
        }
    }

    #[test]
    fn a_short_margin_gives_back_a_step_a_second_and_all_of_it_under_one_gigabyte_or_pressed() {
        let near = Second { margin_mb: 8000 + STEP_BACK_MB - 1, ..calm() };
        let mut w = Watch { lent_mb: 2048, ..Watch::new() };
        assert_eq!(w.step(near, MOST_MB), Some((1536, Why::Commit)));
        assert_eq!(w.step(near, MOST_MB), Some((1024, Why::Commit)));
        let low = Second { margin_mb: 8000 + ALL_BACK_MB - 1, ..calm() };
        assert_eq!(w.step(low, MOST_MB), Some((0, Why::Commit)));
        let mut w = Watch { lent_mb: 1536, ..Watch::new() };
        assert_eq!(w.step(Second { pressed: true, ..starved() }, MOST_MB), Some((0, Why::Pressed)));
        let mut w = Watch { lent_mb: 1536, ..Watch::new() };
        assert_eq!(w.step(Second { card_free_mb: Some(CARD_BACK_MB - 1), ..starved() }, MOST_MB), Some((1024, Why::Card)));
    }

    #[test]
    fn a_starving_pool_with_a_short_margin_keeps_giving_back() {
        let near = Second { margin_mb: 8000 + STEP_BACK_MB - 1, ..starved() };
        let mut w = Watch { lent_mb: 1024, ..Watch::new() };
        assert_eq!(w.step(near, MOST_MB), Some((512, Why::Commit)));
        assert_eq!(w.step(near, MOST_MB), Some((0, Why::Commit)));
        for _ in 0..10 {
            assert_eq!(w.step(near, MOST_MB), None);
        }
    }

    #[test]
    fn the_arena_and_the_switch_cap_the_loan() {
        assert_eq!(arena_most(6236, 6236, MOST_MB), 0);
        assert_eq!(arena_most(6236 + 256 + 511, 6236, MOST_MB), 0);
        assert_eq!(arena_most(6236 + 256 + 512, 6236, MOST_MB), 512);
        assert_eq!(arena_most(16384, 6236, MOST_MB), 2048);
        assert_eq!(arena_most(16384, 6236, 4096), 4096);
        assert_eq!(asked_most(None), Some(2048));
        assert_eq!(asked_most(Some("0")), None);
        assert_eq!(asked_most(Some(" 0 ")), None);
        assert_eq!(asked_most(Some("1000")), Some(512));
        assert_eq!(asked_most(Some("100")), None);
        assert_eq!(asked_most(Some("99999")), Some(ASKED_MOST_MB));
        assert_eq!(asked_most(Some("yes")), Some(2048));
    }

    #[test]
    fn the_budget_grows_only_from_its_top_and_comes_down_to_the_loan() {
        use super::super::lent_budget;
        let (own, mb) = (6236u64 << 20, 1u64 << 20);
        assert_eq!(lent_budget(own, own, 512 * mb), own + 512 * mb);
        assert_eq!(lent_budget(own + 512 * mb, own, 1024 * mb), own + 1024 * mb);
        assert_eq!(lent_budget(5000 * mb, own, 512 * mb), 5000 * mb);
        assert_eq!(lent_budget(own + 1024 * mb, own, 512 * mb), own + 512 * mb);
        assert_eq!(lent_budget(own + 512 * mb, own, 0), own);
        assert_eq!(lent_budget(5000 * mb, own, 0), 5000 * mb);
    }

    #[test]
    fn a_loan_over_a_lowered_most_comes_down_a_step_a_second() {
        let mut w = Watch { lent_mb: 2048, ..Watch::new() };
        assert_eq!(w.step(starved(), 1024), Some((1024, Why::Calm)));
        assert_eq!(w.step(starved(), 1024), None);
    }
}
