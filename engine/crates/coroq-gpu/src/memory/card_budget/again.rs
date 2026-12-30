// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock, PoisonError};

use super::{Figures, pressure};
use crate::memory::host_pools::{Living, tell_again};

const CALM_FOR_MS: u64 = 10_000;
const APART_MS: u64 = 15_000;
pub(crate) const ROOM: u64 = 384 << 20;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_RESIDENCY_AGAIN").as_deref().map(str::trim) != Ok("0");
        tracing::info!(
            on,
            calm_for_ms = CALM_FOR_MS,
            apart_ms = APART_MS,
            room_mb = ROOM >> 20,
            "residency priorities: {} (COROQ_RESIDENCY_AGAIN)",
            if on {
                "told again once the card, full a moment before, has had room for that long, so that the system brings \
                 back what it had moved to the PC's memory"
            } else {
                "told once, when a block is made or its use changes"
            }
        );
        on
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Second {
    Full,
    Near,
    Calm,
}

pub(crate) fn has_room(used: u64, budget: u64, level: u8, over: bool, room: u64) -> bool {
    !over && level < pressure::GIVE && used.saturating_add(room) <= budget
}

fn fills_to(target: u64, budget: u64, pct: u64) -> u64 {
    target.min(budget / 100 * pct.saturating_sub(1))
}

pub(crate) fn may_fill_to(f: &Figures) -> u64 {
    fills_to(f.target(), f.budget, pressure::pct())
}

fn second_of(used: u64, budget: u64, level: u8, over: bool) -> Second {
    if !has_room(used, budget, level, over, 0) {
        Second::Full
    } else if has_room(used, budget, level, over, ROOM) {
        Second::Calm
    } else {
        Second::Near
    }
}

struct Watch {
    full: bool,
    calm_since: Option<u64>,
    last: Option<u64>,
}

impl Watch {
    const NEW: Self = Self { full: false, calm_since: None, last: None };

    fn due(&mut self, now: u64, second: Second) -> bool {
        self.full |= second == Second::Full;
        if !self.full || second != Second::Calm {
            self.calm_since = None;
            return false;
        }
        let since = *self.calm_since.get_or_insert(now);
        if now - since < CALM_FOR_MS || self.last.is_some_and(|last| now - last < APART_MS) {
            return false;
        }
        *self = Self { last: Some(now), ..Self::NEW };
        true
    }
}

fn living() -> Living {
    let mut all = Living::default();
    crate::textures::heap::living(&mut all);
    crate::textures::resource::living(&mut all);
    crate::memory::shadow::living(&mut all);
    crate::memory::heaps::living(&mut all);
    crate::memory::alias_pool::living(&mut all);
    crate::presentation::upscale::ngx_memory::living(&mut all);
    all
}

pub(crate) fn second() {
    static WATCH: Mutex<Watch> = Mutex::new(Watch::NEW);
    if !crate::memory::hybrid::residency_priority() || !on() {
        return;
    }
    let Some(Figures { used, budget, .. }) = super::figures() else { return };
    let second = second_of(used, budget, pressure::level(), pressure::over());
    if !WATCH.lock().unwrap_or_else(PoisonError::into_inner).due(crate::host::now_ms(), second) {
        return;
    }
    let started = std::time::Instant::now();
    let told = tell_again(living());
    tracing::info!(
        above_normal = told.above,
        normal = told.normal,
        mb = told.bytes >> 20,
        changed_meanwhile = told.changed,
        refused = told.refused,
        ms = started.elapsed().as_millis() as u64,
        used_mb = used >> 20,
        budget_mb = budget >> 20,
        moved_out_mb = crate::memory::resident::moved_out() >> 20,
        "residency priorities: told again, the card was full and has had room for {} s (COROQ_RESIDENCY_AGAIN)",
        CALM_FOR_MS / 1000
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;
    const EIGHT_GB: u64 = 7_209;

    type Step = (u64, u8, bool, u64, u64);

    fn times(seconds: impl IntoIterator<Item = Second>) -> Vec<u64> {
        let mut watch = Watch::NEW;
        (0u64..).zip(seconds).filter(|&(n, second)| watch.due(n * 1000, second)).map(|(n, _)| n).collect()
    }

    fn replayed(steps: &[Step], seconds: u64) -> Vec<u64> {
        times((0..seconds).map(|n| {
            let &(_, level, over, used, budget) = steps.iter().rev().find(|step| step.0 <= n).unwrap_or(&steps[0]);
            second_of(used << 20, budget << 20, level, over)
        }))
    }

    fn of(text: &str) -> Vec<Second> {
        text.chars()
            .map(|c| match c {
                'F' => Second::Full,
                'n' => Second::Near,
                _ => Second::Calm,
            })
            .collect()
    }

    #[test]
    fn a_card_that_was_never_full_is_left_alone() {
        assert!(times(of(&"-".repeat(60))).is_empty());
        assert!(times(of(&"n--------".repeat(8))).is_empty());
    }

    #[test]
    fn it_waits_for_ten_seconds_of_room_and_tells_once() {
        let room = |seconds: usize| "-".repeat(seconds);
        assert_eq!(times(of(&format!("FF{}", room(60)))), [12]);
        assert_eq!(times(of(&format!("F{}n{}F{}", room(9), room(9), room(11)))), [31]);
        assert!(times(of(&format!("F{0}n{0}n{0}F{0}", room(9)))).is_empty());
    }

    #[test]
    fn two_times_are_fifteen_seconds_apart_and_none_is_lost() {
        let room = |seconds: usize| "-".repeat(seconds);
        assert_eq!(times(of(&format!("F{}F{}", room(11), room(30)))), [11, 26]);
        assert_eq!(times(of(&format!("F{}F{}", room(31), room(30)))), [11, 43]);
    }

    #[test]
    fn an_8_gb_card_back_under_its_budget_need_not_be_calm_to_have_room() {
        const BUDGET: u64 = EIGHT_GB << 20;
        let after = |used: u64| {
            let peak = second_of(7_190 << 20, BUDGET, pressure::GIVE, false);
            let then = second_of(used << 20, BUDGET, pressure::LOWER, false);
            times(std::iter::repeat_n(peak, 5).chain(std::iter::repeat_n(then, 60)))
        };
        assert_eq!(after(6_825), [15]);
        assert!(after(6_826).is_empty());
    }

    #[test]
    fn after_a_peak_an_8_gb_card_takes_twenty_seconds_and_as_long_as_memory_has_just_been_moved() {
        use pressure::steps::{Card, Use};
        const PEAK_S: u64 = 20;
        let told = |used: u64, kept: u64, moved_s: u64| {
            let mut card = Card::new();
            times((0..200).map(|n| {
                let (used, kept) = if n < PEAK_S { (7_190, 0) } else { (used, kept) };
                let moved = if n < PEAK_S + moved_s { 128 } else { 0 };
                let u = Use { used: used << 20, kept: kept << 20, budget: EIGHT_GB << 20, moved: moved << 20 };
                card.second(&u, 92, 0);
                second_of(u.used, u.budget, card.level, card.over)
            }))
        };
        assert_eq!(told(6_600, 0, 0), [39]);
        assert_eq!(told(6_600, 0, 60), [99]);
        assert_eq!(told(6_825, 193, 0), [39]);
        assert!(told(6_825, 192, 0).is_empty(), "what the title asks for keeps the card at its highest level");
    }

    #[test]
    fn what_is_brought_back_leaves_the_card_calm_and_begins_with_more_room_than_the_ranks_ask_for() {
        use pressure::steps::{Card, Use};
        for (budget, most) in
            [(3_072, 2_560), (5_163, 4_651), (EIGHT_GB, 6_560), (11_264, 10_250), (15_209, 13_840), (23_552, 21_432)]
        {
            let bytes = budget << 20;
            let filled = fills_to(crate::memory::card_budget::rules::target(bytes), bytes, 92);
            assert_eq!(filled >> 20, most, "{budget}");
            assert!(filled - (192 << 20) + ROOM <= bytes);
            let mut card = Card::new();
            let u = Use { used: filled, kept: 0, budget: bytes, moved: 0 };
            assert!((0..60).all(|_| card.second(&u, 92, 0) == pressure::CALM));
        }
    }

    #[test]
    fn five_runs_held_to_8_gb_are_told_once_and_never_while_the_card_stays_full() {
        const NEVER_FULL: &[Step] = &[(36, 0, false, 1_393, EIGHT_GB), (66, 0, false, 6_509, EIGHT_GB)];
        const FULL_AT_THE_END: &[Step] =
            &[(23, 1, false, 6_789, EIGHT_GB), (221, 2, false, 6_809, EIGHT_GB), (293, 1, false, 6_734, EIGHT_GB)];
        const FULL_AND_OVER: &[Step] = &[
            (16, 0, false, 3_498, EIGHT_GB),
            (27, 1, false, 6_752, EIGHT_GB),
            (30, 2, true, 7_267, EIGHT_GB),
            (35, 2, false, 6_930, EIGHT_GB),
            (246, 2, true, 7_209, EIGHT_GB),
            (262, 2, false, 7_203, EIGHT_GB),
            (267, 2, true, 7_220, EIGHT_GB),
            (284, 2, false, 7_077, EIGHT_GB),
        ];
        const FULL_ALL_ALONG: &[Step] = &[(25, 1, false, 6_853, EIGHT_GB), (30, 2, false, 7_119, EIGHT_GB)];
        const FULL_THEN_NOT: &[Step] = &[
            (27, 0, false, 6_704, EIGHT_GB),
            (28, 1, false, 6_850, EIGHT_GB),
            (33, 2, false, 6_823, EIGHT_GB),
            (133, 1, false, 6_690, EIGHT_GB),
            (169, 2, false, 6_723, EIGHT_GB),
            (300, 1, false, 6_695, EIGHT_GB),
        ];
        assert!(replayed(NEVER_FULL, 318).is_empty());
        assert!(replayed(FULL_AT_THE_END, 298).is_empty());
        assert!(replayed(FULL_AND_OVER, 304).is_empty());
        assert!(replayed(FULL_ALL_ALONG, 300).is_empty());
        assert_eq!(replayed(FULL_THEN_NOT, 303), [143]);
    }

    #[test]
    fn a_card_is_full_past_its_budget_and_calm_with_room_only() {
        let calm = |used, budget| second_of(used, budget, pressure::CALM, false);
        assert_eq!(calm(13 * GB, 12 * GB), Second::Full);
        assert_eq!(calm(12 * GB, 12 * GB), Second::Near);
        assert_eq!(calm(12 * GB - ROOM + 1, 12 * GB), Second::Near);
        assert_eq!(calm(12 * GB - ROOM, 12 * GB), Second::Calm);
        assert_eq!(second_of(6 * GB, 12 * GB, pressure::GIVE, false), Second::Full);
        assert_eq!(second_of(6 * GB, 12 * GB, pressure::LOWER, false), Second::Calm);
        assert_eq!(second_of(12 * GB, 12 * GB, pressure::LOWER, false), Second::Near);
        assert_eq!(second_of(6 * GB, 12 * GB, pressure::CALM, true), Second::Full);
    }

    #[test]
    fn ten_minutes_on_a_16_gb_card_in_a_pc_short_of_commit_are_told_at_each_return_of_room() {
        const STEPS: [Step; 22] = [
            (0, 0, false, 9_853, 15_209),
            (105, 1, false, 10_860, 11_102),
            (110, 2, false, 10_871, 11_166),
            (115, 0, false, 11_071, 13_631),
            (143, 1, false, 10_907, 11_020),
            (148, 2, false, 10_841, 10_935),
            (152, 2, true, 10_488, 10_322),
            (162, 0, false, 10_731, 13_552),
            (307, 1, false, 12_227, 13_873),
            (322, 0, false, 12_236, 13_130),
            (323, 1, false, 12_237, 13_130),
            (328, 2, false, 12_246, 13_081),
            (334, 2, true, 12_124, 11_500),
            (345, 2, false, 11_984, 12_952),
            (360, 0, false, 11_972, 12_960),
            (414, 2, true, 12_238, 11_291),
            (429, 2, false, 11_902, 12_877),
            (434, 0, false, 11_912, 12_883),
            (518, 2, true, 13_102, 12_084),
            (529, 2, false, 12_877, 13_660),
            (539, 0, false, 12_859, 13_639),
            (555, 1, false, 12_968, 13_894),
        ];
        assert_eq!(replayed(&STEPS, 570), [125, 172, 370, 444, 549]);
    }
}
