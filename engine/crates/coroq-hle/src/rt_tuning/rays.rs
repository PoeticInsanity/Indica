// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, PoisonError};

use super::{read, write};
use crate::settings::levels;

pub(super) const KINDS: usize = 3;

type Angles = [f32; 2];

const OF_A_ROW: [usize; KINDS] = [0x80, 0x90, 0xA0];
pub(super) const LEVELS: [Angles; 4] = [[1.0, 2.0], [0.75, 1.0], [0.0, 0.25], [-1.0, 0.0]];
pub(super) const ALL: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Held {
    level: Option<usize>,
    pictures: u64,
}

impl Held {
    const NOTHING: Self = Self { level: None, pictures: 0 };
}

pub(super) fn known([from, to]: Angles) -> bool {
    0.0 <= from && from < to && to <= 1.0
}

pub(super) fn all_asked_for() -> bool {
    levels::REFLECTION_RAYS.level() == Some(ALL)
}

fn said(level: Option<usize>) -> &'static str {
    match level {
        None => "the title's own",
        Some(0) => "one in four",
        Some(1) => "one in four, more seen at a slant",
        Some(2) => "all but those seen from the front",
        Some(_) => "all",
    }
}

unsafe fn hold(live: [usize; KINDS], row: usize, held: &mut Held, level: Option<usize>) -> Option<u64> {
    let titles = OF_A_ROW.map(|at| unsafe { read::<Angles>(row + at) });
    if !titles.iter().copied().all(known) {
        return None;
    }
    if level.or(held.level).is_some() {
        for (live, title) in live.into_iter().zip(titles) {
            unsafe { write(live, level.map_or(title, |level| LEVELS[level])) };
        }
    }
    if level == held.level {
        held.pictures += 1;
        return None;
    }
    let pictures = held.pictures;
    *held = Held { level, pictures: 1 };
    Some(pictures)
}

pub(super) unsafe fn each_picture(live: [usize; KINDS], row: Option<usize>) {
    static HELD: Mutex<Held> = Mutex::new(Held::NOTHING);
    let level = levels::REFLECTION_RAYS.level();
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    if level.is_none() && *held == Held::NOTHING {
        return;
    }
    let Some(row) = row else { return };
    if let Some(pictures) = unsafe { hold(live, row, &mut held, level) } {
        tracing::info!(
            points = said(level),
            pictures,
            "reflections: the points that get a ray of their own, {pictures} pictures after the last change ({})",
            levels::SWITCH
        );
    }
    if level.is_none() {
        *held = Held::NOTHING;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOW: usize = 0;
    const MEDIUM: usize = 1;
    const HIGH: usize = 2;
    const ULTRA: usize = 3;

    type Row = [f32; 0xB0 / 4];

    fn row(angles: Angles) -> Row {
        let mut row = [7.0; 0xB0 / 4];
        for at in OF_A_ROW {
            row[at / 4..at / 4 + 2].copy_from_slice(&angles);
        }
        row
    }

    struct Title {
        live: Box<[Angles; KINDS]>,
        held: Held,
    }

    impl Title {
        fn reset(&mut self, row: &Row) {
            *self.live = OF_A_ROW.map(|at| [row[at / 4], row[at / 4 + 1]]);
        }

        fn draws(&mut self, row: &Row, level: Option<usize>) -> ([Angles; KINDS], Option<u64>) {
            let live = std::array::from_fn(|kind| &raw mut self.live[kind] as usize);
            let changed = unsafe { hold(live, row.as_ptr() as usize, &mut self.held, level) };
            (*self.live, changed)
        }
    }

    #[test]
    fn a_level_is_held_on_the_three_kinds_and_the_running_row_s_own_come_back() {
        let (medium, high) = (row(LEVELS[MEDIUM]), row(LEVELS[HIGH]));
        let mut title = Title { live: Box::new([[0.4, 0.6]; KINDS]), held: Held::NOTHING };
        assert_eq!(title.draws(&high, None), ([[0.4, 0.6]; KINDS], None), "nothing asked, nothing written");
        title.reset(&high);
        for (level, after) in [(LOW, 1), (ULTRA, 1), (MEDIUM, 1), (HIGH, 1)] {
            assert_eq!(title.draws(&high, Some(level)), ([LEVELS[level]; KINDS], Some(after)), "{level}");
        }
        title.draws(&high, Some(LOW));
        title.reset(&medium);
        assert_eq!(title.draws(&medium, Some(LOW)), ([LEVELS[LOW]; KINDS], None), "held again after a reset");
        assert_eq!(title.draws(&medium, None), ([LEVELS[MEDIUM]; KINDS], Some(2)), "the row that runs now");
    }

    #[test]
    fn a_row_that_is_not_the_title_s_own_is_left_alone() {
        for unknown in [[1.0, 1.0], [0.0; 2], [f32::NAN, 1.0], [0.5, 2.0], [1.0, 0.5]] {
            let mut title = Title { live: Box::new([[0.25, 0.5]; KINDS]), held: Held::NOTHING };
            assert_eq!(title.draws(&row(unknown), Some(ULTRA)), ([[0.25, 0.5]; KINDS], None), "{unknown:?}");
        }
    }

    #[test]
    fn each_level_asks_for_more_rays_than_the_one_below_and_never_for_fewer_at_any_slant() {
        let share = |level: usize, slant: f32| {
            let [from, to] = LEVELS[level];
            ((slant - from) / (to - from)).clamp(0.0, 1.0)
        };
        let slants: Vec<f32> = (0..=100).map(|part| part as f32 / 100.0).collect();
        for &slant in &slants {
            assert_eq!((share(LOW, slant), share(ULTRA, slant)), (0.0, 1.0), "{slant}");
            assert!((LOW..ULTRA).all(|level| share(level, slant) <= share(level + 1, slant)), "{slant}");
        }
        for level in LOW..ULTRA {
            assert!(slants.iter().any(|&slant| share(level, slant) < share(level + 1, slant)), "{level}");
        }
    }
}
