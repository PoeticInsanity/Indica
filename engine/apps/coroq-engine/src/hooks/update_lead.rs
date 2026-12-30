// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::Instant;

const ENOUGH_US: u32 = 700;
const LEAST_US: u32 = 200;
const MOST_US: u32 = 8_000;
const LATE_US: u32 = 400;
const EARLY_US: u32 = 1_700;
const FRAMES: u32 = 32;
const SETTLED: u32 = 4 * FRAMES;

static HAS_TIME: AtomicBool = AtomicBool::new(false);
static IS_LATE: AtomicBool = AtomicBool::new(false);
static MEAN_US: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static JOINED: Cell<Option<Instant>> = const { Cell::new(None) };
    static LEAD: Cell<Lead> = const { Cell::new(Lead::UNKNOWN) };
}

#[derive(Clone, Copy)]
struct Lead {
    sum: u32,
    seen: u32,
    has_time: bool,
    late: bool,
}

impl Lead {
    const UNKNOWN: Lead = Lead { sum: 0, seen: 0, has_time: false, late: false };

    fn after(self, us: u32) -> Lead {
        let sum = self.sum - self.sum / FRAMES + us.min(MOST_US);
        let (mean, seen) = (sum / FRAMES, (self.seen + 1).min(SETTLED));
        Lead {
            sum,
            seen,
            has_time: mean >= if self.has_time { LEAST_US } else { ENOUGH_US },
            late: seen == SETTLED && mean < if self.late { EARLY_US } else { LATE_US },
        }
    }
}

pub(super) fn joined() {
    JOINED.set(Some(Instant::now()));
}

pub(super) fn handed_over() {
    let Some(joined) = JOINED.take() else {
        return;
    };
    let waited = joined.elapsed();
    coroq_hle::middle_image::update_waited(waited);
    let lead = LEAD.get().after(u32::try_from(waited.as_micros()).unwrap_or(MOST_US));
    LEAD.set(lead);
    MEAN_US.store(lead.sum / FRAMES, Relaxed);
    HAS_TIME.store(lead.has_time, Relaxed);
    IS_LATE.store(lead.late, Relaxed);
}

pub(super) fn has_time() -> bool {
    HAS_TIME.load(Relaxed)
}

pub(super) fn is_late() -> bool {
    IS_LATE.load(Relaxed)
}

pub(super) fn mean_us() -> u32 {
    MEAN_US.load(Relaxed)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn after(lead: Lead, us: u32, frames: usize) -> Lead {
        (0..frames).fold(lead, |lead, _| lead.after(us))
    }

    #[test]
    fn the_update_has_time_once_it_has_waited_long_enough_and_until_it_hardly_waits() {
        let none = Lead::UNKNOWN;
        assert!(!after(none, ENOUGH_US - 1, 1_000).has_time);
        assert!(!none.after(u32::MAX).has_time, "one long frame says nothing");
        assert!(!after(none, 2_000, 8).has_time);
        let early = after(none, 2_000, 40);
        assert!(early.has_time);
        assert!(after(early, LEAST_US + 1, 1_000).has_time);
        assert!(!after(early, 0, 100).has_time);
        assert!(after(after(early, 0, 100), 2_000, 40).has_time);
    }

    #[test]
    fn the_update_is_late_once_it_hardly_waits_and_until_it_is_well_ahead() {
        let none = Lead::UNKNOWN;
        assert!(!after(none, 0, SETTLED as usize - 1).late, "too few frames to say");
        let late = after(none, 250, SETTLED as usize);
        assert!(late.late);
        assert!(after(late, 250 + 1_250, 1_000).late, "what the late update gains does not take it back");
        let ahead = after(late, 3_000, 40);
        assert!(!ahead.late);
        assert!(!after(ahead, LATE_US + 50, 1_000).late);
        assert!(after(ahead, 250, 200).late);
    }

    #[test]
    fn only_the_time_between_the_last_join_and_the_hand_over_counts() {
        std::thread::spawn(|| {
            handed_over();
            assert_eq!(LEAD.get().sum, 0, "no join was seen");
            for _ in 0..3 {
                joined();
                std::thread::sleep(Duration::from_millis(3));
            }
            joined();
            handed_over();
            let short = LEAD.get().sum;
            assert!(short < 3_000, "{short} us");
            joined();
            std::thread::sleep(Duration::from_millis(3));
            handed_over();
            assert!(LEAD.get().sum >= short - short / FRAMES + 3_000);
            let told = LEAD.get().sum;
            handed_over();
            assert_eq!(LEAD.get().sum, told, "a join counts once");
        })
        .join()
        .unwrap();
    }
}
