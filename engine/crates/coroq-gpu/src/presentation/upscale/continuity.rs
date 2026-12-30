// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

const MOST_GAP_US: u64 = 1_000_000;

pub(super) fn now_us() -> u64 {
    #[cfg(test)]
    if STOPPED.load(Relaxed) {
        return MOST_GAP_US + 1;
    }
    static EPOCH: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    EPOCH.elapsed().as_micros() as u64 + MOST_GAP_US + 1
}

#[cfg(test)]
static STOPPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
pub(crate) fn clock_stopped_for_test() {
    STOPPED.store(true, Relaxed);
}

pub(super) struct Continuity {
    next_dispatch: AtomicU64,
    last_us: AtomicU64,
}

impl Continuity {
    pub(super) const fn new() -> Self {
        Self { next_dispatch: AtomicU64::new(0), last_us: AtomicU64::new(0) }
    }

    pub(super) fn lost(&self, dispatch: u64, now_us: u64) -> bool {
        self.next_dispatch.load(Relaxed) != dispatch || now_us.saturating_sub(self.last_us.load(Relaxed)) > MOST_GAP_US
    }

    pub(super) fn evaluated(&self, dispatch: u64, now_us: u64, ok: bool) {
        self.last_us.store(now_us, Relaxed);
        self.next_dispatch.store(if ok { dispatch.wrapping_add(1) } else { 0 }, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::{Continuity, MOST_GAP_US};

    #[test]
    fn a_history_holds_from_one_dispatch_to_the_next() {
        let history = Continuity::new();
        assert!(history.lost(1, MOST_GAP_US + 1), "nothing is recorded yet");
        history.evaluated(1, MOST_GAP_US + 1, true);
        assert!(!history.lost(2, MOST_GAP_US + 17_000));
        history.evaluated(2, MOST_GAP_US + 17_000, true);
        assert!(!history.lost(3, MOST_GAP_US + 34_000));
    }

    #[test]
    fn a_dispatch_that_recorded_nothing_breaks_it_once() {
        let history = Continuity::new();
        history.evaluated(7, 2_000_000, true);
        assert!(!history.lost(8, 2_017_000));
        assert!(history.lost(9, 2_034_000));
        history.evaluated(9, 2_034_000, true);
        assert!(!history.lost(10, 2_051_000));
    }

    #[test]
    fn a_dispatch_that_failed_breaks_it() {
        let history = Continuity::new();
        history.evaluated(3, 2_000_000, true);
        history.evaluated(4, 2_017_000, false);
        assert!(history.lost(5, 2_034_000));
    }

    #[test]
    fn a_long_stop_breaks_it() {
        let history = Continuity::new();
        history.evaluated(3, 2_000_000, true);
        assert!(!history.lost(4, 2_000_000 + MOST_GAP_US));
        assert!(history.lost(4, 2_000_001 + MOST_GAP_US));
    }
}
