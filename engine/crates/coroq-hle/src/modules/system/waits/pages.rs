// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::time::{Duration, Instant};

const NO_PAGE_LEFT: usize = 0x4B06;
const LINE: Duration = Duration::from_secs(5);

static SHORT: Mutex<Short> = Mutex::new(Short { all: Slept::NONE, told: Slept::NONE, told_at: None });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Slept {
    times: u64,
    took: Duration,
}

impl Slept {
    const NONE: Slept = Slept { times: 0, took: Duration::ZERO };

    fn since(self, before: Slept) -> Slept {
        Slept { times: self.times - before.times, took: self.took - before.took }
    }
}

struct Short {
    all: Slept,
    told: Slept,
    told_at: Option<Instant>,
}

impl Short {
    fn and(&mut self, took: Duration, now: Instant) -> Option<Slept> {
        self.all = Slept { times: self.all.times + 1, took: self.all.took + took };
        if self.told_at.is_some_and(|at| now.duration_since(at) < LINE) {
            return None;
        }
        self.told_at = Some(now);
        Some(self.all.since(std::mem::replace(&mut self.told, self.all)))
    }
}

pub(super) fn none_free(place: usize) -> bool {
    place == NO_PAGE_LEFT
}

pub(super) fn slept(took: Duration) {
    let (line, all) = {
        let mut short = SHORT.lock().unwrap_or_else(|e| e.into_inner());
        (short.and(took, Instant::now()), short.all)
    };
    if let Some(line) = line {
        tracing::info!(
            sleeps = line.times,
            ms = line.took.as_millis() as u64,
            sleeps_since_start = all.times,
            ms_since_start = all.took.as_millis() as u64,
            "the title's pages of constants: all in the hands of the card or of a list; the threads that record slept \
             until one was given back"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_loop_that_waits_for_a_page_is_counted() {
        assert!(none_free(0x4B06));
        for place in [0, 0x4B01, 0x4B05, 0x4B07, 0x4E9_B612, 0x1E9_51BB, 0x43A_E2AD] {
            assert!(!none_free(place), "{place:#x}");
        }
    }

    #[test]
    fn a_line_every_five_seconds_holds_what_was_slept_since_the_last_one() {
        let mut short = Short { all: Slept::NONE, told: Slept::NONE, told_at: None };
        let (start, ms) = (Instant::now(), Duration::from_millis);
        assert_eq!(short.and(ms(2), start), Some(Slept { times: 1, took: ms(2) }));
        for at in [1, 900, 4_999] {
            assert_eq!(short.and(ms(3), start + ms(at)), None, "{at}");
        }
        assert_eq!(short.and(ms(1), start + ms(5_000)), Some(Slept { times: 4, took: ms(10) }));
        assert_eq!(short.and(ms(7), start + ms(9_999)), None);
        assert_eq!(short.and(ms(1), start + ms(60_000)), Some(Slept { times: 2, took: ms(8) }));
        assert_eq!(short.all, Slept { times: 7, took: ms(20) });
    }
}
