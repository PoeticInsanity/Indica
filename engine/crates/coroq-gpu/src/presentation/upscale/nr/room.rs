// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::time::Instant;

use super::{held, passes};
use crate::memory::card_budget::{self, Source};
use crate::memory::commit::{self, Room, margin};

pub(super) const FIRST_MB: u64 = 4096;
const AFTER_ANOTHER_MB: u64 = 256;

static LOADED: Mutex<Option<Loaded>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Wanted {
    pub(super) work: [u32; 2],
    pub(super) model: [u32; 2],
    pub(super) passes: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Loaded {
    work: [u32; 2],
    model: [u32; 2],
    committed: u64,
}

impl Loaded {
    fn covers(&self, work: [u32; 2], model: [u32; 2]) -> bool {
        self.model == model && passes::pixels(work) <= passes::pixels(self.work)
    }

    fn after(self, before: Option<Loaded>) -> Loaded {
        match before.filter(|before| before.covers(self.work, self.model)) {
            Some(before) if before.work == self.work => {
                Loaded { committed: before.committed.min(self.committed), ..self }
            }
            Some(before) => before,
            None => self,
        }
    }
}

pub(super) fn grown([held, peak]: [u64; 2], [held_after, peak_after]: [u64; 2], [own, own_after]: [u64; 2]) -> u64 {
    let most = if peak_after > peak { peak_after } else { held_after };
    let grew = |from: u64, to: u64| i128::from(to) - i128::from(from);
    u64::try_from(grew(held, most) - grew(own, own_after)).unwrap_or(0)
}

pub(super) fn loaded(wanted: Wanted, committed: u64) {
    let Wanted { work, model, .. } = wanted;
    let mut last = held(&LOADED);
    *last = Some(Loaded { work, model, committed }.after(*last));
}

pub(super) fn forget() -> bool {
    held(&LOADED).take().is_some()
}

fn needs_mb(wanted: Wanted, loaded: Option<Loaded>, gone: Option<u64>, left_mb: u64) -> u64 {
    let Wanted { work, model, passes } = wanted;
    let takes = passes::set_bytes(work, passes);
    if gone.is_some_and(|gone| takes <= gone) {
        return FIRST_MB.min((takes >> 20) + AFTER_ANOTHER_MB);
    }
    loaded.filter(|loaded| loaded.covers(work, model)).map_or(FIRST_MB, |loaded| {
        let took = loaded.committed.saturating_mul(u64::from(passes));
        let took = took.saturating_add(passes::surfaces_bytes(work, passes)).max(takes);
        FIRST_MB.min((took >> 20) + left_mb)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Lack {
    needs_mb: u64,
    margin_mb: u64,
    limit_mb: u64,
}

impl Lack {
    pub(super) fn missing_mb(&self) -> u64 {
        self.needs_mb.saturating_sub(self.margin_mb)
    }

    pub(super) fn said(&self, growth_mb: u64) -> String {
        let Lack { needs_mb, margin_mb, limit_mb } = self;
        let more = match growth_mb {
            0 => "a system-managed page file raises the limit".to_owned(),
            mb => format!("its page files may still grow by {mb} MB"),
        };
        format!(
            "it can commit {margin_mb} MB more of its limit of {limit_mb} MB, {needs_mb} MB are asked before the \
             model is loaded, {} MB are missing ({more})",
            self.missing_mb()
        )
    }
}

fn judged(room: Room, wanted: Wanted, loaded: Option<Loaded>, gone: Option<u64>) -> Result<u64, Lack> {
    let needs_mb = needs_mb(wanted, loaded, gone, margin::calm_from_mb(&room));
    let Room { margin_mb, limit_mb, .. } = room;
    if margin_mb >= needs_mb { Ok(margin_mb) } else { Err(Lack { needs_mb, margin_mb, limit_mb }) }
}

pub(super) fn to_make(wanted: Wanted, gone: Option<u64>) -> Result<u64, Lack> {
    judged(commit::room_now(), wanted, *held(&LOADED), gone)
}

const OFF_THE_CARD: u64 = 64 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Short {
    Card,
    Others,
    Slowed,
    Windows,
}

impl Short {
    pub(super) fn now() -> Short {
        let (budget, source) = card_budget::held_by().unzip();
        Self::told(source, budget.unwrap_or(0), crate::memory::ballast::effective_size())
    }

    fn told(source: Option<Source>, budget: u64, capacity: u64) -> Short {
        if source == Some(Source::Margin) {
            Short::Windows
        } else if card_budget::taken_by_others(source, budget, capacity) {
            Short::Others
        } else {
            Short::Card
        }
    }

    pub(super) fn of_a_slow_model(missing: Option<u64>, now: Short) -> Short {
        if missing.is_some_and(|bytes| bytes < OFF_THE_CARD) { Short::Slowed } else { now }
    }

    pub(super) fn waiting(now: Short, lack: Option<Lack>, calm: bool, before: Option<Short>) -> Short {
        if now == Short::Windows || lack.is_some() { Short::Windows } else { before.filter(|_| calm).unwrap_or(now) }
    }

    pub(super) fn why(self) -> &'static str {
        match self {
            Short::Card => "the card is short of memory",
            Short::Others => "other programs hold the card's memory",
            Short::Slowed => "the card is slowed down, by another program or by a low clock",
            Short::Windows => "Windows is short of memory",
        }
    }
}

pub(super) struct Wait {
    pub(super) short: Short,
    pub(super) since: Instant,
    told: u8,
}

impl Wait {
    pub(super) fn new(short: Short) -> Wait {
        Wait { short, since: Instant::now(), told: 0 }
    }

    pub(super) fn tells(&mut self, short: Short, figure: bool) -> bool {
        let told = match (short, figure) {
            (Short::Card, _) => 1,
            (Short::Windows, false) => 2,
            (Short::Windows, true) => 6,
            (Short::Others, _) => 8,
            (Short::Slowed, _) => 16,
        };
        let news = told & !self.told != 0;
        (self.short, self.told) = (short, self.told | told);
        news
    }
}

#[cfg(test)]
mod tests {
    use super::super::choices::PASSES_MOST;
    use super::*;

    const MB: u64 = 1 << 20;
    const LEFT_MB: u64 = 1536;
    const FULL: [u32; 2] = [2560, 1440];
    const LIGHT: [u32; 2] = [1920, 1080];
    const LARGE: [u32; 2] = [3840, 2160];

    fn wanted(work: [u32; 2], passes: u32) -> Wanted {
        Wanted { work, model: [0; 2], passes }
    }

    fn at(work: [u32; 2], committed: u64) -> Loaded {
        Loaded { work, model: [0; 2], committed }
    }

    #[test]
    fn what_a_larger_set_gave_back_is_enough_for_a_lighter_one() {
        let (full, lighter) = (passes::set_bytes(FULL, 1), passes::set_bytes(LIGHT, 1));
        let needs = |work, passes, gone| needs_mb(wanted(work, passes), None, gone, LEFT_MB);
        assert_eq!(needs(LIGHT, 1, None), FIRST_MB);
        assert_eq!(needs(FULL, 1, Some(lighter)), FIRST_MB);
        assert_eq!(needs(LIGHT, 1, Some(full)), (lighter >> 20) + AFTER_ANOTHER_MB);
        assert_eq!(needs(FULL, 1, Some(full)), (full >> 20) + AFTER_ANOTHER_MB);
        assert!(needs(LIGHT, 1, Some(full)) < (full >> 20) + AFTER_ANOTHER_MB);
        let largest = passes::set_bytes([7680, 4320], PASSES_MOST);
        assert_eq!(needs([7680, 4320], PASSES_MOST, Some(largest)), FIRST_MB, "never more than for the first one");
    }

    #[test]
    fn a_model_loaded_before_asks_for_what_it_took_and_for_what_is_left_after_it() {
        let took = 690 * MB;
        let loaded = at(FULL, took);
        let needs = |wanted, loaded| needs_mb(wanted, loaded, None, LEFT_MB);
        assert_eq!(needs(wanted(FULL, 1), None), FIRST_MB, "never measured");
        let again = needs(wanted(FULL, 1), Some(loaded));
        assert_eq!(again, ((took + 2 * passes::surface_bytes(FULL)) >> 20) + LEFT_MB);
        assert!(needs(wanted(FULL, 2), Some(loaded)) >= again + 690);
        assert!(needs(wanted(LIGHT, 1), Some(loaded)) <= again);
        assert_eq!(needs(wanted(LARGE, 1), Some(loaded)), FIRST_MB, "a larger size was never measured");
        for model in [[2, 0], [0, 1]] {
            assert_eq!(needs(Wanted { model, ..wanted(FULL, 1) }, Some(loaded)), FIRST_MB, "nor was another model");
        }
        let little = needs(wanted(FULL, 1), Some(at(FULL, MB)));
        assert_eq!(little, (passes::set_bytes(FULL, 1) >> 20) + LEFT_MB, "never under the card's own part");
        assert_eq!(needs(wanted(FULL, 3), Some(at(FULL, 9 << 30))), FIRST_MB, "never more than for the first one");
    }

    #[test]
    fn a_load_is_counted_by_the_most_it_held_and_the_least_of_two_alike() {
        assert_eq!(grown([1000, 1000], [1700, 1900], [0; 2]), 900, "with what it gave back meanwhile");
        assert_eq!(grown([1000, 5000], [1700, 5000], [0; 2]), 700);
        assert_eq!(grown([1000, 5000], [800, 5000], [0; 2]), 0);
        assert_eq!(grown([1000, 5000], [1700, 5000], [400, 600]), 500, "without what the layer took meanwhile");
        assert_eq!(grown([1000, 5000], [1700, 5000], [600, 400]), 900, "nor what it gave back");
        assert_eq!(grown([1000, 5000], [1700, 5000], [0, 900]), 0);
        assert_eq!(at(FULL, 900).after(None), at(FULL, 900));
        assert_eq!(at(FULL, 700).after(Some(at(FULL, 900))), at(FULL, 700));
        assert_eq!(at(FULL, 900).after(Some(at(FULL, 700))), at(FULL, 700));
        assert_eq!(at(LIGHT, 500).after(Some(at(FULL, 700))), at(FULL, 700), "a smaller one is covered already");
        assert_eq!(at(LARGE, 1500).after(Some(at(FULL, 700))), at(LARGE, 1500));
        let other = Loaded { model: [1, 0], ..at(FULL, 700) };
        assert_eq!(at(FULL, 900).after(Some(other)), at(FULL, 900));
    }

    #[test]
    fn the_model_is_not_loaded_on_a_pc_that_can_commit_no_more() {
        let first = wanted(FULL, 1);
        let room = |margin_mb, limit_mb| Room { margin_mb, limit_mb, ..Room::UNKNOWN };
        assert!(judged(Room::UNKNOWN, first, None, None).is_ok(), "an unknown room keeps nothing back");
        assert_eq!(judged(room(4096, 48_818), first, None, None), Ok(4096));
        let lack = judged(room(8, 48_818), first, None, None).unwrap_err();
        assert_eq!(lack, Lack { needs_mb: 4096, margin_mb: 8, limit_mb: 48_818 });
        assert_eq!(lack.missing_mb(), 4088);
        let why = lack.said(0);
        for part in ["commit 8 MB more", "48818 MB", "4096 MB are asked", "4088 MB are missing", "system-managed page file"] {
            assert!(why.contains(part), "{part}: {why}");
        }
        let grows = lack.said(168_960);
        assert!(grows.contains("grow by 168960 MB") && !grows.contains("system-managed"), "{grows}");
    }

    #[test]
    fn after_a_pause_a_full_page_file_no_longer_keeps_the_model_off() {
        const LIMIT_MB: u64 = 90_532;
        let room = |margin_mb| Room { margin_mb, limit_mb: LIMIT_MB, total_mb: 62_884, ..Room::UNKNOWN };
        let took_mb = 690 + 28;
        let loaded = Some(at(FULL, 690 * MB));
        let first = judged(room(2903), wanted(FULL, 1), None, None).unwrap_err();
        assert_eq!(first.needs_mb, FIRST_MB, "never loaded: as much as before");
        assert_eq!(judged(room(2903), wanted(FULL, 1), loaded, None), Ok(2903));
        assert_eq!(judged(room(2903), wanted(LIGHT, 1), loaded, None), Ok(2903));
        let lack = judged(room(1762), wanted(FULL, 1), loaded, None).unwrap_err();
        assert!((300..700).contains(&lack.missing_mb()), "{lack:?}");
        assert!(lack.needs_mb - took_mb >= margin::calm_from_mb(&room(1762)), "Windows is still calm once it is loaded");
        let small = Room { limit_mb: 24_000, total_mb: 16_000, ..room(3000) };
        let lack = judged(small, wanted(FULL, 1), loaded, None).unwrap_err();
        assert!(lack.needs_mb > 3500 && lack.needs_mb <= FIRST_MB, "a small PC keeps more: {lack:?}");
    }

    #[test]
    fn a_budget_held_down_for_windows_is_not_a_full_card() {
        let lack = Some(Lack { needs_mb: 2236, margin_mb: 940, limit_mb: 90_532 });
        let of = Short::waiting;
        assert_eq!(of(Short::Windows, None, false, None), Short::Windows);
        assert_eq!(of(Short::Card, lack, false, Some(Short::Card)), Short::Windows, "Windows keeps it off by itself");
        assert_eq!(of(Short::Card, None, false, Some(Short::Windows)), Short::Card);
        assert_eq!(of(Short::Others, None, false, Some(Short::Slowed)), Short::Others);
        for before in [Short::Card, Short::Others, Short::Slowed, Short::Windows] {
            assert_eq!(of(Short::Card, None, true, Some(before)), before, "calm frames are counted: the same reason");
        }
    }

    #[test]
    fn a_card_other_programs_fill_or_slow_down_is_not_said_to_be_full_by_the_title() {
        const GIB: u64 = 1 << 30;
        for source in [Some(Source::Dxgi), Some(Source::Physical), None] {
            assert_eq!(Short::told(source, 15 * GIB, 16 * GIB), Short::Card, "{source:?}");
            assert_eq!(Short::told(source, 9 * GIB, 16 * GIB), Short::Others, "{source:?}");
        }
        assert_eq!(Short::told(Some(Source::Launcher), 6 * GIB, 16 * GIB), Short::Card, "the player's own limit");
        assert_eq!(Short::told(Some(Source::Margin), 6 * GIB, 16 * GIB), Short::Windows);
        for now in [Short::Card, Short::Others, Short::Windows] {
            assert_eq!(Short::of_a_slow_model(Some(0), now), Short::Slowed, "its memory is all on the card");
            assert_eq!(Short::of_a_slow_model(Some(168 * MB), now), now, "Windows has moved some of it");
            assert_eq!(Short::of_a_slow_model(None, now), now, "not known");
        }
    }

    #[test]
    fn a_wait_tells_each_reason_once_however_often_they_change() {
        let mut wait = Wait::new(Short::Windows);
        assert!(wait.tells(Short::Windows, false));
        assert!(!wait.tells(Short::Windows, false));
        assert!(wait.tells(Short::Windows, true), "how much is missing, once it is known");
        for _ in 0..4 {
            assert!(!wait.tells(Short::Windows, false) && !wait.tells(Short::Windows, true));
        }
        for short in [Short::Card, Short::Others, Short::Slowed] {
            assert!(wait.tells(short, false));
            assert_eq!(wait.short, short);
        }
        for short in [Short::Windows, Short::Card, Short::Others, Short::Slowed, Short::Windows] {
            assert!(!wait.tells(short, short == Short::Windows));
        }
        assert_eq!(wait.short, Short::Windows);
        let mut first = Wait::new(Short::Windows);
        assert!(first.tells(Short::Windows, true) && !first.tells(Short::Windows, false));
    }
}
