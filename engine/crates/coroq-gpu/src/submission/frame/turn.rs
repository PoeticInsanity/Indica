// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Turn {
    pub(crate) interval: Duration,
    pub(crate) due: Instant,
    pub(crate) came: Instant,
    pub(crate) after_the_last: Option<Duration>,
}

impl Turn {
    pub(crate) fn passed(&self) -> Instant {
        self.due.max(self.came)
    }
}

struct Last {
    passed: Option<Instant>,
    turn: Option<Turn>,
}

static LAST: Mutex<Last> = Mutex::new(Last { passed: None, turn: None });

fn last() -> MutexGuard<'static, Last> {
    LAST.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Last {
    fn note(&mut self, interval: Duration, due: Instant, came: Instant) {
        let after_the_last = self.passed.map(|passed| came.saturating_duration_since(passed));
        let turn = Turn { interval, due, came, after_the_last };
        *self = Last { passed: Some(turn.passed()), turn: Some(turn) };
    }
}

pub(super) fn due(start: Instant, first: u64, last: u64, interval: Duration) -> Option<Instant> {
    let ticks = u32::try_from(last.checked_add(1)?.checked_sub(first)?).ok()?;
    start.checked_add(interval.checked_mul(ticks)?)
}

pub(super) fn note(interval: Duration, due: Instant, came: Instant) {
    last().note(interval, due, came);
}

pub(crate) fn take() -> Option<Turn> {
    last().turn.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn the_turn_of_an_image_is_one_interval_after_the_last_one_that_passed() {
        let start = Instant::now();
        assert_eq!(due(start, 0, 0, 33 * MS), Some(start + 33 * MS));
        assert_eq!(due(start, 7, 9, 33 * MS), Some(start + 99 * MS));
        assert_eq!(due(start, 7, 6, 33 * MS), Some(start));
        assert_eq!(due(start, 7, 5, 33 * MS), None, "the clock began after it");
        assert_eq!(due(start, 0, u64::MAX, 33 * MS), None);
        assert_eq!(due(start, 0, u64::from(u32::MAX), 33 * MS), None);
    }

    #[test]
    fn a_turn_says_how_long_after_the_last_one_its_image_came() {
        let start = Instant::now();
        let mut last = Last { passed: None, turn: None };
        let mut after = |due: u32, came: u32| {
            last.note(33 * MS, start + due * MS, start + came * MS);
            last.turn.unwrap().after_the_last
        };
        assert_eq!(after(33, 20), None);
        assert_eq!(after(66, 38), Some(5 * MS), "the last one passed when it was due");
        assert_eq!(after(99, 110), Some(44 * MS));
        assert_eq!(after(143, 111), Some(MS), "the last one passed when it came, late");
        assert_eq!(after(176, 130), Some(Duration::ZERO));
    }
}
