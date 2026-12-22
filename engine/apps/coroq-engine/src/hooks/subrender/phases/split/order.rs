// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use super::switches;

pub(super) const UNSTARTED_MOST: Duration = Duration::from_secs(2);

pub(super) struct Whole {
    left: AtomicU32,
    times: AtomicU32,
}

impl Whole {
    const FIRST: u32 = 600;

    const fn new() -> Self {
        Self { left: AtomicU32::new(0), times: AtomicU32::new(0) }
    }

    fn ask(&self) -> u32 {
        let times = self.times.fetch_add(1, Ordering::Relaxed);
        let frames = if times < 8 { Self::FIRST << times } else { u32::MAX };
        self.left.store(frames, Ordering::Release);
        frames
    }

    pub(super) fn holds(&self) -> bool {
        let left = self.left.load(Ordering::Acquire);
        if left != 0 && left != u32::MAX {
            self.left.store(left - 1, Ordering::Release);
        }
        left != 0
    }
}

pub(super) static LIGHTING_WHOLE: Whole = Whole::new();
pub(super) static P11_WHOLE: Whole = Whole::new();

pub(super) fn went_on(whole: &Whole, late: &AtomicU64, what: &str, most: Duration) {
    let n = late.fetch_add(1, Ordering::Relaxed) + 1;
    let frames = if switches().fallback { whole.ask() } else { 0 };
    if n == 1 || n.is_power_of_two() {
        let next = match frames {
            0 => "the next frames keep their parts (COROQ_SPLIT_FALLBACK=0)".to_owned(),
            u32::MAX => "the phase stays whole for this session".to_owned(),
            n => format!("the phase stays whole for {n} frames"),
        };
        tracing::warn!("render phases: {what} after {} ms ({n} so far); {next}", most.as_millis());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_that_met_its_limit_keeps_the_phase_whole_longer_each_time() {
        let whole = Whole::new();
        assert!(!whole.holds());
        assert_eq!(whole.ask(), 600);
        assert_eq!((0..700).filter(|_| whole.holds()).count(), 600);
        assert_eq!(whole.ask(), 1200);
        assert_eq!((0..1300).filter(|_| whole.holds()).count(), 1200);
        for _ in 0..6 {
            whole.ask();
        }
        assert_eq!(whole.ask(), u32::MAX);
        assert!((0..10_000).all(|_| whole.holds()));
        assert_eq!(whole.left.load(Ordering::Relaxed), u32::MAX);
    }
}
