// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::RangeInclusive;
use std::time::Instant;

pub(super) const RANGE_MS: RangeInclusive<f32> = 1.0..=250.0;
const WEIGHT: f32 = 0.125;
const SPREAD: f32 = 1.25;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct FrameTime {
    last: Option<Instant>,
    smoothed_ms: f32,
}

impl FrameTime {
    pub(super) const fn new() -> Self {
        FrameTime { last: None, smoothed_ms: 0.0 }
    }

    pub(super) fn tick(&mut self, now: Instant) -> f32 {
        let Some(last) = self.last.replace(now) else {
            return 0.0;
        };
        let ms = now.saturating_duration_since(last).as_secs_f32() * 1000.0;
        if ms > *RANGE_MS.end() {
            self.smoothed_ms = 0.0;
            return 0.0;
        }
        let ms = ms.max(*RANGE_MS.start());
        self.smoothed_ms = if self.smoothed_ms == 0.0 { ms } else { smooth(self.smoothed_ms, ms) };
        self.smoothed_ms
    }

    pub(super) fn forget(&mut self) {
        *self = FrameTime::new();
    }
}

fn smooth(estimate: f32, sample: f32) -> f32 {
    let held = sample.clamp(estimate / SPREAD, estimate * SPREAD);
    (estimate + WEIGHT * (held - estimate)).clamp(*RANGE_MS.start(), *RANGE_MS.end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_frame_time_shrugs_off_one_hitch_and_follows_a_lasting_change() {
        let ms = |v: f32| Duration::from_secs_f32(v / 1000.0);
        let mut at = Instant::now();
        let mut t = FrameTime::default();
        assert_eq!(t.tick(at), 0.0);
        let mut step = |t: &mut FrameTime, v: f32| {
            at += ms(v);
            t.tick(at)
        };
        for _ in 0..30 {
            step(&mut t, 25.8);
        }
        let steady = step(&mut t, 25.8);
        assert!((steady - 25.8).abs() < 0.01, "{steady}");
        let hitch = step(&mut t, 40.0);
        assert!(hitch > steady && hitch - steady < 1.0, "{hitch}");
        for _ in 0..10 {
            let after = step(&mut t, 25.8);
            assert!((after - steady).abs() < 1.0, "{after}");
        }
        assert!(smooth(25.8, 40.0) - 25.8 < 0.82);
        assert!(25.8 - smooth(25.8, 1.0) < 0.65);
        let mut last = 0.0;
        for _ in 0..30 {
            last = step(&mut t, 40.0);
        }
        assert!((last - 40.0).abs() < 1.0, "{last}");
        assert_eq!(step(&mut t, 400.0), 0.0);
        assert!((step(&mut t, 16.7) - 16.7).abs() < 0.01);
        let mut fast = FrameTime::default();
        fast.tick(at);
        assert_eq!(fast.tick(at), *RANGE_MS.start());
        for (estimate, sample) in [(1.0, 0.0), (250.0, 250.0), (250.0, 1e9), (1.0, f32::MAX)] {
            assert!(RANGE_MS.contains(&smooth(estimate, sample)), "{estimate} {sample}");
        }
    }
}
