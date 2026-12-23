// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const SWITCH: &str = "COROQ_PHASES_LEAVE_S";
const MOST_S: f64 = 10.0;
const LOOKS_OVER: Duration = Duration::from_secs(1);
const LOOKS_AT_LEAST: Duration = Duration::from_millis(300);

fn asked(value: Option<&str>) -> Option<f64> {
    let seconds = value?.trim().parse::<f64>().ok()?;
    (seconds > 0.0).then(|| seconds.min(MOST_S))
}

pub(super) fn within_s() -> Option<f64> {
    static WITHIN: OnceLock<Option<f64>> = OnceLock::new();
    *WITHIN.get_or_init(|| {
        let within = asked(std::env::var(SWITCH).ok().as_deref());
        if let Some(seconds) = within {
            tracing::info!(
                seconds,
                "pipelines: the render phases' wait ends once the rest is made in no longer than this, at the pace of the \
                 last second; the workers go on while the world loads. One asked for or noted slow is always waited for \
                 ({SWITCH}; unset: all of them are)"
            );
        }
        within
    })
}

pub(super) struct Pace {
    looks: VecDeque<(Duration, u64)>,
}

impl Pace {
    pub(super) const fn new() -> Pace {
        Pace { looks: VecDeque::new() }
    }

    fn look(&mut self, at: Duration, made: u64) {
        self.looks.push_back((at, made));
        while self.looks.get(1).is_some_and(|(second, _)| at.saturating_sub(*second) >= LOOKS_OVER) {
            self.looks.pop_front();
        }
    }

    fn rest_s(&self, left: u64) -> Option<f64> {
        let (&(from, before), &(to, now)) = (self.looks.front()?, self.looks.back()?);
        let (over, made) = (to.saturating_sub(from), now.saturating_sub(before));
        (over >= LOOKS_AT_LEAST && made > 0).then(|| left as f64 * over.as_secs_f64() / made as f64)
    }

    pub(super) fn may_end(&mut self, must_wait: bool, at: Duration, made: u64, left: u64, within_s: f64) -> bool {
        if must_wait {
            self.looks.clear();
            return false;
        }
        self.look(at, made);
        self.rest_s(left).is_some_and(|rest| rest <= within_s)
    }
}

static LEFT: Mutex<Option<(Instant, u64)>> = Mutex::new(None);

pub(super) fn left_to_the_load(left: u64) {
    *LEFT.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), left));
}

pub(super) fn all_made() {
    if let Some((since, left)) = LEFT.lock().unwrap_or_else(|e| e.into_inner()).take() {
        tracing::info!(
            left,
            ms_after_the_phases = since.elapsed().as_millis() as u64,
            "pipelines: those the render phases left to the world's load are all made"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_millis(50);

    #[test]
    fn it_is_off_unless_a_number_of_seconds_is_asked() {
        for value in [None, Some(""), Some("0"), Some("-2"), Some("on"), Some("NaN")] {
            assert_eq!(asked(value), None, "{value:?}");
        }
        assert_eq!([" 3 ", "0.5", "99", "inf"].map(|v| asked(Some(v))), [3.0, 0.5, MOST_S, MOST_S].map(Some));
    }

    fn ends(per_tick: u64, waiting: u64, within_s: f64) -> Option<(Duration, u64)> {
        let mut pace = Pace::new();
        (0..2_000).map(|tick| (TICK * tick, per_tick * u64::from(tick))).find_map(|(at, made)| {
            let left = waiting.saturating_sub(made);
            pace.may_end(false, at, made, left, within_s).then_some((at, left))
        })
    }

    #[test]
    fn the_wait_ends_once_the_rest_fits_in_the_world_s_load() {
        assert_eq!(ends(100, 5_000, 3.0), Some((LOOKS_AT_LEAST, 4_400)));
        let (at, left) = ends(25, 5_000, 3.0).unwrap();
        assert_eq!((at, left), (Duration::from_secs(7), 1_500));
        assert_eq!(ends(0, 5_000, 3.0), None);
    }

    #[test]
    fn one_asked_for_or_noted_slow_is_waited_for_and_the_pace_is_taken_again_after_it() {
        let mut pace = Pace::new();
        for tick in 0..100 {
            assert!(!pace.may_end(true, TICK * tick, 1_000 * u64::from(tick), 1, 3.0));
        }
        let from = TICK * 100;
        let after: Vec<bool> =
            (0..8).map(|tick| pace.may_end(false, from + TICK * tick, u64::from(tick), 1, 3.0)).collect();
        assert_eq!(after, [false, false, false, false, false, false, true, true]);
    }

    #[test]
    fn the_pace_is_that_of_the_last_second() {
        let mut pace = Pace::new();
        let mut made = 0;
        for tick in 0..100 {
            made += if tick < 60 { 200 } else { 2 };
            pace.look(TICK * tick, made);
        }
        assert!((pace.rest_s(80).unwrap() - 2.0).abs() < 0.01, "{:?}", pace.rest_s(80));
    }
}
