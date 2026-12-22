// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::signs::ms;

const CLOSED: u32 = u32::MAX;
const STEPS: f32 = 100.0;
const STAYS: Duration = Duration::from_millis(1200);

static LEVEL: AtomicU32 = AtomicU32::new(CLOSED);
static MOVED_AT: AtomicU64 = AtomicU64::new(0);

pub fn set(level: Option<f32>) {
    let value = level.map_or(CLOSED, |l| (l.clamp(0.0, 1.0) * STEPS).round() as u32);
    if LEVEL.swap(value, Ordering::AcqRel) != value && value != CLOSED {
        moved();
    }
}

pub fn moved() {
    MOVED_AT.store(ms(Instant::now()), Ordering::Release);
}

fn shown(level: u32, since: Duration) -> Option<f32> {
    (level != CLOSED && since < STAYS).then(|| level as f32 / STEPS)
}

pub(super) fn level() -> Option<f32> {
    let level = LEVEL.load(Ordering::Acquire);
    if level == CLOSED {
        return None;
    }
    shown(level, Duration::from_millis(ms(Instant::now()).saturating_sub(MOVED_AT.load(Ordering::Acquire))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gauge_goes_1_2_s_after_the_last_change_or_when_it_closes() {
        assert_eq!(shown(72, Duration::ZERO), Some(0.72));
        assert_eq!(shown(72, Duration::from_millis(1199)), Some(0.72));
        assert_eq!(shown(72, STAYS), None);
        assert_eq!(shown(CLOSED, Duration::ZERO), None);
    }
}
