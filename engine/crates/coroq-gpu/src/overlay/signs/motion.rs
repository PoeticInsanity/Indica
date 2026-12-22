// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

pub(in crate::overlay) const IN: Duration = Duration::from_millis(160);
pub(in crate::overlay) const OUT: Duration = Duration::from_millis(220);
pub(super) const TRAVEL: f32 = 8.0;
const LONGEST_STEP: Duration = Duration::from_millis(60);

#[derive(Debug, Default)]
pub(super) struct Fade {
    at: Option<Instant>,
    value: f32,
}

impl Fade {
    pub(super) fn step(&mut self, now: Instant, shown: bool, still: bool) -> f32 {
        let passed = self.at.map_or(Duration::ZERO, |at| now.saturating_duration_since(at)).min(LONGEST_STEP).as_secs_f32();
        self.at = Some(now);
        self.value = match (still, shown) {
            (true, _) => f32::from(u8::from(shown)),
            (false, true) => (self.value + passed / IN.as_secs_f32()).min(1.0),
            (false, false) => (self.value - passed / OUT.as_secs_f32()).max(0.0),
        };
        eased(self.value)
    }
}

pub(in crate::overlay) fn eased(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(fade: &mut Fade, from: Instant, count: u64, shown: bool) -> f32 {
        (0..=count).fold(0.0, |_, n| fade.step(from + Duration::from_millis(10 * n), shown, false))
    }

    #[test]
    fn a_sign_takes_160_ms_to_come_and_220_ms_to_go() {
        let start = Instant::now();
        let mut fade = Fade::default();
        assert_eq!(fade.step(start, true, false), 0.0);
        assert!(frames(&mut fade, start, 15, true) < 1.0);
        assert_eq!(fade.step(start + IN, true, false), 1.0);
        let end = start + IN;
        assert!(frames(&mut fade, end, 21, false) > 0.0);
        assert_eq!(fade.step(end + OUT, false, false), 0.0);
    }

    #[test]
    fn a_long_frame_does_not_skip_the_motion() {
        let start = Instant::now();
        let mut fade = Fade::default();
        fade.step(start, true, false);
        assert!(fade.step(start + Duration::from_secs(2), true, false) < 1.0);
    }

    #[test]
    fn with_reduced_motion_a_sign_is_there_or_not() {
        let start = Instant::now();
        let mut fade = Fade::default();
        assert_eq!(fade.step(start, true, true), 1.0);
        assert_eq!(fade.step(start, false, true), 0.0);
    }
}
