// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

const APPEAR: Duration = Duration::from_millis(500);
const DIP: Duration = Duration::from_millis(150);
const STAYS: Duration = Duration::from_secs(1);
const REFRESH: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Debug)]
enum State {
    Hidden,
    Left { count: u64, at: Instant },
    Ready { until: Instant },
}

#[derive(Debug)]
pub struct Timing {
    state: State,
    busy_since: Option<Instant>,
    busy_last: Option<Instant>,
}

impl Timing {
    pub const fn new() -> Timing {
        Timing { state: State::Hidden, busy_since: None, busy_last: None }
    }

    pub fn idle(&self) -> bool {
        matches!(self.state, State::Hidden) && self.busy_since.is_none()
    }

    pub fn step(&mut self, now: Instant, pending: u64) -> Option<u64> {
        if pending > 0 {
            self.busy_last = Some(now);
            self.busy_since.get_or_insert(now);
        } else if self.busy_last.is_none_or(|at| now.saturating_duration_since(at) >= DIP) {
            self.busy_since = None;
        }
        let waits = pending > 0 && self.busy_since.is_some_and(|at| now.saturating_duration_since(at) >= APPEAR);
        self.state = match self.state {
            State::Left { at, .. } if pending > 0 && now.saturating_duration_since(at) >= REFRESH => State::Left { count: pending, at: now },
            State::Left { .. } if self.busy_since.is_none() => State::Ready { until: now + (STAYS - DIP) },
            State::Hidden | State::Ready { .. } if waits => State::Left { count: pending, at: now },
            State::Ready { until } if now >= until => State::Hidden,
            state => state,
        };
        match self.state {
            State::Hidden => None,
            State::Left { count, .. } => Some(count),
            State::Ready { .. } => Some(0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(timing: &mut Timing, from: Instant, millis: std::ops::Range<u64>, pending: u64) -> Vec<Option<u64>> {
        millis.step_by(10).map(|n| timing.step(from + Duration::from_millis(n), pending)).collect()
    }

    fn trickle(timing: &mut Timing, from: Instant, millis: std::ops::Range<u64>, busy: u64, every: u64) -> Vec<Option<u64>> {
        millis.step_by(10).map(|n| timing.step(from + Duration::from_millis(n), u64::from(n % every < busy))).collect()
    }

    #[test]
    fn a_short_burst_shows_nothing() {
        let start = Instant::now();
        let mut timing = Timing::new();
        assert!(play(&mut timing, start, 0..490, 3).iter().all(Option::is_none));
        assert!(play(&mut timing, start, 490..3000, 0).iter().all(Option::is_none));
        assert!(timing.idle());
    }

    #[test]
    fn it_says_ready_and_goes_one_second_after_the_last_shader() {
        let start = Instant::now();
        let mut timing = Timing::new();
        assert_eq!(play(&mut timing, start, 0..510, 12).last(), Some(&Some(12)));
        let after = play(&mut timing, start, 510..3000, 0);
        let ready = after.iter().position(|count| *count == Some(0)).unwrap();
        let gone = after.iter().position(Option::is_none).unwrap();
        assert!((13..=15).contains(&ready) && (98..=100).contains(&gone), "{ready} {gone}");
        assert!(after[..ready].iter().all(|count| *count == Some(12)));
        assert!(after[ready..gone].iter().all(|count| *count == Some(0)));
        assert!(timing.idle());
    }

    #[test]
    fn a_short_pause_between_two_shaders_changes_nothing() {
        let start = Instant::now();
        let mut timing = Timing::new();
        play(&mut timing, start, 0..600, 1);
        assert!(trickle(&mut timing, start, 600..6000, 60, 180).iter().all(|count| *count == Some(1)));
    }

    #[test]
    fn once_ready_a_short_burst_does_not_bring_the_figure_back() {
        let start = Instant::now();
        let mut timing = Timing::new();
        play(&mut timing, start, 0..600, 4);
        let after = trickle(&mut timing, start, 600..6000, 100, 600);
        let ready = after.iter().position(|count| *count == Some(0)).unwrap();
        assert!(after[ready..].iter().all(|count| count.is_none_or(|count| count == 0)));
        assert_eq!(after.last(), Some(&None));
        assert_eq!(play(&mut timing, start, 6000..6600, 7).last(), Some(&Some(7)));
    }

    #[test]
    fn the_figure_changes_five_times_a_second_at_most() {
        let start = Instant::now();
        let mut timing = Timing::new();
        play(&mut timing, start, 0..510, 900);
        let seen: Vec<u64> = (51..151).filter_map(|n| timing.step(start + Duration::from_millis(10 * n), 900 - n)).collect();
        let changes = seen.windows(2).filter(|w| w[0] != w[1]).count();
        assert!((4..=5).contains(&changes), "{changes}");
    }
}
