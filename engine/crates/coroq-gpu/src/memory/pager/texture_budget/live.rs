// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

pub(crate) const ENGAGE_AFTER_S: u64 = 10;
pub(crate) const RETIRE_AFTER_S: u64 = 30;
pub(crate) const DWELL_S: u64 = 60;
pub(crate) const WORLD_S: u64 = 12;
pub(crate) const ROOM_S: u64 = 5;
const TOLD_AFTER_S: u64 = 60;

const START: &str = "COROQ_STREAM_START_HELD";

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked(std::env::var("COROQ_STREAM_THIRD_LIVE").ok().as_deref()))
}

fn asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn start_asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn starts_held() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| start_asked(std::env::var(START).ok().as_deref()))
}

#[derive(Clone, Copy, Debug)]
struct Held {
    fit: u64,
    refill: u64,
}

static HELD: OnceLock<Held> = OnceLock::new();

pub(super) fn hold(fit: u64, refill: u64) {
    if HELD.set(Held { fit, refill }).is_ok() && starts_held() {
        *watch() = Watch::begun_held();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Watch {
    pub(crate) holds: bool,
    starting: bool,
    over_since: Option<u64>,
    room_since: Option<u64>,
    changed_at: Option<u64>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Card {
    pub(crate) used: u64,
    pub(crate) kept: u64,
    pub(crate) budget: u64,
    pub(crate) reserve: u64,
}

impl Card {
    fn lacks(&self, refill: u64) -> u64 {
        let shown = self.used.saturating_sub(self.kept);
        shown.saturating_add(refill).saturating_add(self.reserve).saturating_sub(self.budget)
    }
}

impl Watch {
    const fn new() -> Watch {
        Watch { holds: false, starting: false, over_since: None, room_since: None, changed_at: None }
    }

    pub(crate) const fn begun_held() -> Watch {
        Watch { holds: true, starting: true, ..Watch::new() }
    }

    pub(crate) fn second(&mut self, at_ms: u64, card: Card, refill: u64, world_s: Option<u64>) -> Option<bool> {
        let Card { used, kept, budget, reserve } = card;
        let shown = if self.holds { used.saturating_sub(kept) } else { used };
        if !self.starting {
            return self.step(at_ms, shown, budget, reserve, refill);
        }
        if world_s.is_none() || budget == 0 || card.lacks(refill) != 0 {
            self.room_since = None;
            return None;
        }
        let from = *self.room_since.get_or_insert(at_ms);
        if world_s.is_none_or(|s| s < WORLD_S) || at_ms.saturating_sub(from) < ROOM_S * 1000 {
            return None;
        }
        *self = Watch::new();
        Some(false)
    }

    fn still_low(&self, card: Card, refill: u64, world_s: Option<u64>) -> Option<u64> {
        let waits = self.starting && card.budget != 0 && world_s.is_some_and(|s| s >= TOLD_AFTER_S);
        waits.then(|| card.lacks(refill)).filter(|&lacks| lacks != 0)
    }

    pub(crate) fn step(
        &mut self,
        at_ms: u64,
        used: u64,
        budget: u64,
        reserve: u64,
        refill: u64,
    ) -> Option<bool> {
        let dwelt = self
            .changed_at
            .is_none_or(|t| at_ms >= t.saturating_add(DWELL_S * 1000));
        let (holding, since, wait_s) = if self.holds {
            let room = budget != 0 && used.saturating_add(refill).saturating_add(reserve) <= budget;
            self.over_since = None;
            (room, &mut self.room_since, RETIRE_AFTER_S)
        } else {
            let over = budget != 0 && used > budget;
            self.room_since = None;
            (over, &mut self.over_since, ENGAGE_AFTER_S)
        };
        if !holding {
            *since = None;
            return None;
        }
        let from = *since.get_or_insert(at_ms);
        if at_ms.saturating_sub(from) < wait_s * 1000 || !dwelt {
            return None;
        }
        *since = None;
        self.holds = !self.holds;
        self.changed_at = Some(at_ms);
        Some(self.holds)
    }
}

static WATCH: Mutex<Watch> = Mutex::new(Watch::new());
static CLOCK: OnceLock<Instant> = OnceLock::new();
static LOWERED: AtomicBool = AtomicBool::new(false);
static STILL_LOW_TOLD: AtomicBool = AtomicBool::new(false);

fn watch() -> MutexGuard<'static, Watch> {
    WATCH.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lowered_at_the_start(held: Held) -> bool {
    if LOWERED.load(Relaxed) {
        return true;
    }
    if !crate::memory::pager::set_third_fit(Some(held.fit)) {
        return false;
    }
    LOWERED.store(true, Relaxed);
    tracing::info!(
        "texture streaming: the small card starts with its target held, the categories at {} MB of the pool's fit; {} MB of \
         them come back once the world has been drawn for {WORLD_S} s and the card has room for them, the textures kept for \
         later not counted ({START}=1)",
        held.fit >> 20,
        held.refill >> 20
    );
    true
}

pub(crate) fn second() {
    let Some(held) = HELD.get().copied() else {
        return;
    };
    let Some(f) = crate::memory::card_budget::figures() else {
        return;
    };
    let at = CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64;
    let reserve = crate::memory::card_budget::Figures {
        budget: f.system,
        ..f
    }
    .reserve();
    let used = f
        .used
        .saturating_add(crate::memory::card_budget::pressure::spill());
    let kept = if starts_held() { crate::textures::mips::kept_bytes() } else { 0 };
    let world_s = crate::diag::capture::world_drawn_for().map(|drawn| drawn.as_secs());
    let mut w = watch();
    let before = *w;
    if before.starting && !lowered_at_the_start(held) {
        return;
    }
    let card = Card { used, kept, budget: f.system, reserve };
    let changed = w.second(at, card, held.refill, world_s);
    if let Some(lacks) = w.still_low(card, held.refill, world_s)
        && !STILL_LOW_TOLD.swap(true, Relaxed)
    {
        tracing::info!(
            "texture streaming: the small card still has its start's target, the categories at {} MB of the pool's fit: the \
             world has been drawn for {TOLD_AFTER_S} s and the card lacks {} MB to give the whole back, with {} MB used, {} MB \
             of it textures kept for later, under the system's budget {} MB ({START}=0: the whole from the start)",
            held.fit >> 20,
            lacks.div_ceil(1 << 20),
            used >> 20,
            kept >> 20,
            f.system >> 20
        );
    }
    let Some(holds) = changed else {
        return;
    };
    if !crate::memory::pager::set_third_fit(holds.then_some(held.fit)) {
        *w = before;
        return;
    }
    let mb = |b: u64| b >> 20;
    if holds {
        tracing::info!(
            "texture streaming: the small card's target holds: the card's use {} MB past the \
             system's budget {} MB for {} s; the categories at {} MB of the pool's fit, {} MB \
             of them to come back (COROQ_STREAM_THIRD_LIVE)",
            mb(used),
            mb(f.system),
            ENGAGE_AFTER_S,
            mb(held.fit),
            mb(held.refill)
        );
    } else if before.starting {
        tracing::info!(
            "texture streaming: the small card's target lets go of the start: the world has been drawn for {} s, and the card's \
             use {} MB, {} MB of it textures kept for later, leaves {} MB under the system's budget {} MB for {ROOM_S} s; the \
             categories the title's again ({START})",
            world_s.unwrap_or(0),
            mb(used),
            mb(kept),
            mb(held.refill + reserve),
            mb(f.system)
        );
    } else {
        tracing::info!(
            "texture streaming: the small card's target lets go: the card's use {} MB leaves {} \
             MB under the system's budget {} MB for the categories and the reserve for {} s; the \
             categories the title's again (COROQ_STREAM_THIRD_LIVE)",
            mb(used),
            mb(held.refill + reserve),
            mb(f.system),
            RETIRE_AFTER_S
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;
    const REFILL: u64 = 1050 * MB;

    fn card(used: u64, kept: u64, budget: u64) -> Card {
        Card { used: used * MB, kept: kept * MB, budget: budget * MB, reserve: 450 * MB }
    }

    #[test]
    fn the_start_is_held_only_when_it_is_asked_for() {
        assert_eq!([None, Some(""), Some("0"), Some(" 1 ")].map(start_asked), [false, false, false, true]);
        assert!(!Watch::new().holds && Watch::begun_held().holds);
    }

    #[test]
    fn not_asked_for_it_follows_the_use_alone_as_before() {
        let (mut one, mut other) = (Watch::new(), Watch::new());
        for s in 0..600u64 {
            let used = if (100..300).contains(&s) { 7500 } else { 5000 };
            let c = card(used, 0, 7209);
            let before = one.step(s * 1000, c.used, c.budget, c.reserve, REFILL);
            assert_eq!(other.second(s * 1000, c, REFILL, (s > 50).then_some(s)), before, "{s} s");
            assert_eq!(one, other);
        }
        assert!(!one.holds && one.changed_at.is_some());
    }

    #[test]
    fn it_starts_low_and_goes_up_once_the_world_has_been_there_for_a_while() {
        let mut watch = Watch::begun_held();
        let empty = card(1500, 0, 7209);
        for s in 0..120 {
            assert_eq!(watch.second(s * 1000, empty, REFILL, None), None, "it loads on a card that looks empty, {s} s");
        }
        for s in 0..WORLD_S {
            assert_eq!(watch.second((120 + s) * 1000, empty, REFILL, Some(s)), None, "the world for {s} s");
        }
        let at = 120 + WORLD_S;
        assert_eq!(watch.second(at * 1000, empty, REFILL, Some(WORLD_S)), Some(false));
        assert!(!watch.holds && !watch.starting);
        let full = card(7400, 0, 7209);
        let again = (at..at + 200).find(|s| watch.second(s * 1000, full, REFILL, Some(*s)) == Some(true));
        assert_eq!(again, Some(at + ENGAGE_AFTER_S), "from there on it follows the use, as soon as a card that never started low");
        assert!(watch.holds && !watch.starting);
        let back = (at + 11..at + 300).find(|s| watch.second(s * 1000, empty, REFILL, Some(*s)) == Some(false));
        assert_eq!(back, Some(at + ENGAGE_AFTER_S + DWELL_S), "a change after another waits");
    }

    #[test]
    fn a_budget_that_the_system_takes_back_keeps_it_low_until_it_returns() {
        let mut watch = Watch::begun_held();
        for s in 0..300 {
            assert_eq!(watch.second(s * 1000, card(4300, 0, 4704), REFILL, Some(s)), None, "{s} s");
        }
        assert_eq!(watch.second(300_000, card(4300, 0, 0), REFILL, Some(300)), None, "no budget is known");
        for s in 301..301 + ROOM_S {
            assert_eq!(watch.second(s * 1000, card(4300, 0, 7188), REFILL, Some(s)), None, "it has just returned, {s} s");
        }
        assert_eq!(watch.second(306_000, card(4300, 0, 4704), REFILL, Some(306)), None, "and goes again");
        let steady = (307..400).find(|&s| watch.second(s * 1000, card(4300, 0, 7188), REFILL, Some(s)).is_some());
        assert_eq!(steady, Some(307 + ROOM_S), "there for {ROOM_S} s in a row");
    }

    #[test]
    fn what_a_card_that_stays_low_lacks_is_told_after_a_minute_of_the_world() {
        let low = Watch::begun_held();
        let short = card(6700, 600, 7209);
        assert_eq!([None, Some(TOLD_AFTER_S - 1)].map(|world| low.still_low(short, REFILL, world)), [None; 2]);
        assert_eq!(low.still_low(short, REFILL, Some(TOLD_AFTER_S)), Some(391 * MB));
        assert_eq!(low.still_low(card(5000, 0, 7209), REFILL, Some(TOLD_AFTER_S)), None, "there is room, it is about to go up");
        assert_eq!(low.still_low(card(5000, 0, 0), REFILL, Some(TOLD_AFTER_S)), None, "no budget is known");
        let follows = Watch { starting: false, ..low };
        assert_eq!(follows.still_low(short, REFILL, Some(TOLD_AFTER_S)), None, "held for the use past the budget, said elsewhere");
    }

    #[test]
    fn the_textures_kept_for_later_are_room() {
        let after = Some(WORLD_S);
        let up = |kept| {
            let mut watch = Watch::begun_held();
            (0..100).find(|s| watch.second(s * 1000, card(6700, kept, 7209), REFILL, after).is_some())
        };
        assert_eq!([0, 990, 991].map(up), [None, None, Some(ROOM_S)], "one megabyte short, then none");
        let mut later = Watch { starting: false, ..Watch::begun_held() };
        let back = (0..100).find(|s| later.second(s * 1000, card(6700, 991, 7209), REFILL, after).is_some());
        assert_eq!(back, Some(RETIRE_AFTER_S), "after the start too");
        let mut over = Watch::new();
        let held = (0..100).find(|s| over.second(s * 1000, card(7300, 3000, 7209), REFILL, after).is_some());
        assert_eq!(held, Some(ENGAGE_AFTER_S), "past the budget they count, as before");
    }
}
