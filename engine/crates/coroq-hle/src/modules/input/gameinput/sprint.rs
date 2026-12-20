// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::settings::bindings::{Action, Bindings};
use crate::settings::profile_text::{SprintMode, action_held};

const SPRINT_DELAY: Duration = Duration::from_millis(60);
const SPRINT_CLICK: Duration = Duration::from_millis(120);
const SPRINT_TAP_ON: Duration = Duration::from_millis(70);
const SPRINT_TAP_OFF: Duration = Duration::from_millis(90);

const MOVES: [Action; 4] = [Action::MoveUp, Action::MoveDown, Action::MoveLeft, Action::MoveRight];

#[derive(Default)]
struct Sprint {
    since: Option<Instant>,
}

impl Sprint {
    fn sample(&mut self, keys: &Bindings, held: impl Fn(u8) -> bool, enabled: bool, mode: SprintMode, now: Instant) -> u32 {
        let wanted = enabled
            && action_held(keys, Action::Sprint, &held)
            && MOVES.iter().any(|&a| action_held(keys, a, &held));
        self.step(wanted, now, mode)
    }

    fn step(&mut self, wanted: bool, now: Instant, mode: SprintMode) -> u32 {
        if !wanted {
            self.since = None;
            return 0;
        }
        let since = *self.since.get_or_insert(now);
        let t = now.duration_since(since);
        match mode {
            SprintMode::Click => {
                if t >= SPRINT_DELAY && t < SPRINT_DELAY + SPRINT_CLICK {
                    super::LEFT_STICK
                } else {
                    0
                }
            }
            SprintMode::HoldLs => super::LEFT_STICK,
            SprintMode::HoldA => super::A,
            SprintMode::TapA => {
                let period = (SPRINT_TAP_ON + SPRINT_TAP_OFF).as_micros();
                if t.as_micros() % period < SPRINT_TAP_ON.as_micros() { super::A } else { 0 }
            }
        }
    }
}

static SPRINT: Mutex<Sprint> = Mutex::new(Sprint { since: None });

pub(super) fn buttons(keys: &Bindings, held: impl Fn(u8) -> bool, enabled: bool, mode: SprintMode) -> u32 {
    SPRINT.lock().unwrap_or_else(|e| e.into_inner()).sample(keys, held, enabled, mode, Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64, from: Instant) -> Instant {
        from + Duration::from_millis(ms)
    }

    #[test]
    fn a_tap_sprint_presses_a_on_a_steady_rhythm_while_wanted() {
        let start = Instant::now();
        let mut s = Sprint::default();
        assert_eq!(s.step(true, at(0, start), SprintMode::TapA), super::super::A);
        assert_eq!(s.step(true, at(69, start), SprintMode::TapA), super::super::A);
        assert_eq!(s.step(true, at(71, start), SprintMode::TapA), 0);
        assert_eq!(s.step(true, at(161, start), SprintMode::TapA), super::super::A);
        assert_eq!(s.step(false, at(170, start), SprintMode::TapA), 0);
    }

    #[test]
    fn a_click_sprint_clicks_the_stick_once_after_the_move_starts() {
        let start = Instant::now();
        let mut s = Sprint::default();
        assert_eq!(s.step(true, at(0, start), SprintMode::Click), 0);
        assert_eq!(s.step(true, at(60, start), SprintMode::Click), super::super::LEFT_STICK);
        assert_eq!(s.step(true, at(179, start), SprintMode::Click), super::super::LEFT_STICK);
        assert_eq!(s.step(true, at(181, start), SprintMode::Click), 0);
        assert_eq!(s.step(true, at(5000, start), SprintMode::HoldLs), super::super::LEFT_STICK);
        assert_eq!(s.step(true, at(5000, start), SprintMode::HoldA), super::super::A);
    }
}
