// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use coroq_hle::diag::turns::Turns;

use super::schedule::{self, Raise, SAMPLE_CAP_US, ThreadPriority};

const SWITCH: &str = "COROQ_LONG_PHASES_FIRST";
const LEAST_US: u32 = 1_000;
const BEFORE_ALL: i32 = 15;

static TURNS: Turns = Turns::of(SWITCH);
static WENT_FIRST: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LongFirst {
    from_us: u32,
}

impl LongFirst {
    pub(super) fn read(value: &str) -> Option<LongFirst> {
        let from_us = value.trim().parse().ok().filter(|from_us| (LEAST_US..=SAMPLE_CAP_US).contains(from_us))?;
        Some(LongFirst { from_us })
    }

    pub(super) fn asked() -> Option<LongFirst> {
        let asked = LongFirst::read(&std::env::var(SWITCH).unwrap_or_default());
        if let Some(LongFirst { from_us }) = asked {
            tracing::info!(
                "render phases: a phase expected to take {:.1} ms or more runs before every other thread of the title, \
                 those of its update included ({SWITCH}, in microseconds, {LEAST_US} to {SAMPLE_CAP_US}; off by default)",
                f64::from(from_us) / 1e3
            );
        }
        asked
    }

    pub(super) fn raise(self, thread: &mut impl ThreadPriority, expected_us: u32) -> Option<Raise> {
        if expected_us < self.from_us || !TURNS.on() {
            return None;
        }
        let raised = schedule::raise(thread, BEFORE_ALL);
        WENT_FIRST.fetch_add(u64::from(matches!(raised, Raise::From(_))), Relaxed);
        Some(raised)
    }

    pub(super) fn log(self) {
        tracing::info!(
            "render phases: {} phases of {:.1} ms or more ran before every other thread ({SWITCH})",
            WENT_FIRST.load(Relaxed),
            f64::from(self.from_us) / 1e3
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Thread(i32);

    impl ThreadPriority for Thread {
        fn get(&mut self) -> i32 {
            self.0
        }

        fn set(&mut self, priority: i32) -> bool {
            self.0 = priority;
            true
        }
    }

    #[test]
    fn it_is_off_unless_a_time_in_microseconds_is_asked() {
        for asked in ["", " ", "0", "1", "on", "999", "50001", "-4000", "4 ms", "4000.5"] {
            assert_eq!(LongFirst::read(asked), None, "{asked}");
        }
        for (asked, from_us) in [("1000", 1_000), (" 4000 ", 4_000), ("50000", 50_000)] {
            assert_eq!(LongFirst::read(asked), Some(LongFirst { from_us }), "{asked}");
        }
    }

    #[test]
    fn a_long_phase_goes_before_all_and_a_short_one_stays_where_it_is() {
        let long = LongFirst { from_us: 4_000 };
        for (expected_us, before, raised, after) in [
            (0, 2, None, 2),
            (3_999, 2, None, 2),
            (4_000, 2, Some(Raise::From(2)), 15),
            (12_000, 0, Some(Raise::From(0)), 15),
            (12_000, 15, Some(Raise::Kept), 15),
            (12_000, schedule::UNREAD, Some(Raise::Kept), schedule::UNREAD),
        ] {
            let mut thread = Thread(before);
            assert_eq!(long.raise(&mut thread, expected_us), raised, "{expected_us} us from {before}");
            assert_eq!(thread.0, after, "{expected_us} us from {before}");
        }
    }
}
