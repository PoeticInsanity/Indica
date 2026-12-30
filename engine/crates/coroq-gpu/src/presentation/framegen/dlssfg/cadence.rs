// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub(super) const FORCED_GAP: Duration = Duration::from_micros(1_500);

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(in crate::presentation::framegen) struct Cadence {
    pub(in crate::presentation::framegen) due: Option<Instant>,
    pub(in crate::presentation::framegen) shown: Option<Instant>,
}

impl Cadence {
    pub(in crate::presentation::framegen) fn shown_at(at: Instant, now: Instant) -> Cadence {
        Cadence { due: Some(at), shown: Some(now) }
    }

    pub(super) fn now() -> Cadence {
        let now = Instant::now();
        Cadence { due: Some(now), shown: Some(now) }
    }
}

fn on_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_by(std::env::var("COROQ_FG_CADENCE").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame generation pacer: {} (COROQ_FG_CADENCE)",
            if on {
                "each picture is shown a step after the last one's time, from when the card has made its series, \
                 never closer than three quarters of a step to the picture before, a lagging series catching up an \
                 eighth of a step at a time, and the title's next frame only lets go of the series two frames back"
            } else {
                "each series from when the card has made its first picture, the next frame of the title showing \
                 what was still waiting, as before"
            }
        );
        on
    })
}

pub(in crate::presentation::framegen) fn due(cadence: Cadence, made: Instant, nth: u32, last: u32, step: Duration, by: Instant) -> Instant {
    due_from(cadence, [made; 2], nth, last, step, by)
}

pub(in crate::presentation::framegen) fn due_from(
    cadence: Cadence,
    [begins, made]: [Instant; 2],
    nth: u32,
    last: u32,
    step: Duration,
    by: Instant,
) -> Instant {
    let floor = step * 3 / 4;
    let ideal = begins + step * nth;
    let paced = cadence.due.map_or(ideal, |due| {
        let lagging = (due + step).saturating_duration_since(ideal) > step / 2;
        due + if lagging { step * 7 / 8 } else { step }
    });
    let latest = by.checked_sub(floor * last.saturating_sub(nth)).unwrap_or(by);
    let after = cadence.shown.map_or(made, |shown| shown + floor);
    paced.min(latest).max(made).max(after)
}

pub(super) fn forced_at(cadence: Cadence, now: Instant) -> Instant {
    cadence.shown.map_or(now, |shown| (shown + FORCED_GAP).max(now))
}

pub(super) fn hold_until(at: Instant) {
    while Instant::now() < at {
        std::hint::spin_loop();
    }
}

pub(in crate::presentation::framegen) fn reuse_by(present: Instant, interval: Duration, step: Duration) -> Instant {
    present + interval * 2 - step / 4
}

pub(in crate::presentation::framegen) fn clamp_step(step: Duration) -> Duration {
    step.clamp(Duration::from_millis(4), Duration::from_millis(160))
}

#[cfg(test)]
mod tests {
    use super::{Cadence, Duration, Instant, clamp_step, due, forced_at, on_by, reuse_by};

    fn us(v: u64) -> Duration {
        Duration::from_micros(v)
    }

    #[test]
    fn on_unless_zero() {
        assert!(on_by(None));
        assert!(on_by(Some("1")));
        assert!(!on_by(Some(" 0 ")));
    }

    #[test]
    fn a_picture_is_never_due_before_it_is_made() {
        let made = Instant::now() + us(20_000);
        let step = us(7_000);
        assert_eq!(due(Cadence::default(), made, 0, 1, step, made + step * 4), made);
        let behind = Cadence { due: Some(made - step * 2), shown: Some(made - step * 2) };
        assert_eq!(due(behind, made, 1, 1, step, made + step * 4), made);
    }

    #[test]
    fn consecutive_flips_keep_three_quarters_of_a_step_apart() {
        let made = Instant::now() + us(20_000);
        let step = us(8_000);
        let late = Cadence { due: Some(made - step), shown: Some(made + step / 2) };
        assert_eq!(due(late, made, 0, 1, step, made + step * 4), made + step / 2 + step * 3 / 4);
    }

    #[test]
    fn a_lagging_cadence_recentres_by_an_eighth_of_a_step() {
        let made = Instant::now() + us(20_000);
        let step = us(8_000);
        let ahead = Cadence { due: Some(made + step), shown: Some(made + step) };
        assert_eq!(due(ahead, made, 0, 1, step, made + step * 8), made + step * 15 / 8);
        let on_time = Cadence { due: Some(made), shown: Some(made) };
        assert_eq!(due(on_time, made, 1, 1, step, made + step * 8), made + step);
    }

    #[test]
    fn the_reuse_deadline_compresses_the_remaining_pictures() {
        let made = Instant::now() + us(20_000);
        let step = us(8_000);
        let floor = step * 3 / 4;
        let on_time = Cadence { due: Some(made), shown: Some(made - step) };
        let by = made + step / 2 + floor;
        assert_eq!(due(on_time, made, 1, 2, step, by), made + step / 2);
        assert_eq!(due(on_time, made, 1, 2, step, made + step * 8), made + step);
    }

    #[test]
    fn a_forced_picture_waits_out_a_short_gap_only() {
        let now = Instant::now() + us(20_000);
        assert_eq!(forced_at(Cadence::default(), now), now);
        assert_eq!(forced_at(Cadence { due: None, shown: Some(now - us(500)) }, now), now + us(1_000));
        assert_eq!(forced_at(Cadence { due: None, shown: Some(now - us(5_000)) }, now), now);
    }

    #[test]
    fn a_slot_is_reused_a_quarter_step_before_two_intervals_pass() {
        let now = Instant::now();
        assert_eq!(reuse_by(now, us(14_000), us(7_000)), now + us(28_000) - us(1_750));
    }

    #[test]
    fn clamp_step_bounds_low_fps_and_spikes() {
        assert_eq!(clamp_step(Duration::from_millis(1)), Duration::from_millis(4));
        assert_eq!(clamp_step(Duration::from_micros(33_333)), Duration::from_micros(33_333));
        assert_eq!(clamp_step(Duration::from_millis(120)), Duration::from_millis(120));
        assert_eq!(clamp_step(Duration::from_millis(250)), Duration::from_millis(160));
    }

    #[test]
    fn an_even_series_follows_the_last_due_by_a_step() {
        let made = Instant::now() + us(20_000);
        let step = us(7_000);
        let by = made + step * 6;
        let mut cadence = Cadence::default();
        let mut times = Vec::new();
        for nth in 0..=2 {
            let at = due(cadence, made, nth, 2, step, by);
            cadence = Cadence { due: Some(at), shown: Some(at) };
            times.push(at);
        }
        assert_eq!(times[1] - times[0], step);
        assert_eq!(times[2] - times[1], step);
    }
}
