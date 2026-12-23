// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Calibration, ClockMark, GpuClockState};

#[test]
fn card_clock_uses_existing_queue_marks_including_skipped_group_signals() {
    let mut state = GpuClockState::new();
    for value in [3, 7, 8] {
        state.sent_at(0, ClockMark::Host(value));
        assert!(state.sent[0] == ClockMark::Host(value));
        assert!(state.sent[1] == ClockMark::Host(0));
        assert!(state.idle[0].is_none() && state.idle[1].is_some());
    }
}

#[test]
fn a_restart_drops_the_time_the_clock_was_off() {
    let mut state = GpuClockState::new();
    let before = state.idle[1].expect("idle at start");
    std::thread::sleep(std::time::Duration::from_millis(2));
    state.restart();
    assert!(state.idle[0].is_some_and(|at| at > before));
    assert!(state.none.is_some_and(|(at, _)| at > before));
    state.sent_at(0, ClockMark::Host(1));
    assert!(state.none.is_none() && state.idle[0].is_none());
}

#[test]
fn a_moment_of_one_queue_is_found_on_the_clock_of_the_other() {
    let graphics = Calibration { card: 1_000_000, processor: 5_000, hz: 1_000_000_000 };
    let compute = Calibration { card: 40_000, processor: 5_020, hz: 1_000_000_000 };
    assert_eq!(compute.onto(&graphics, 40_000, 10_000_000), 1_002_000);
    assert_eq!(compute.onto(&graphics, 39_000, 10_000_000), 1_001_000);
    assert_eq!(graphics.onto(&graphics, 1_234_567, 10_000_000), 1_234_567);
    let slower = Calibration { card: 100, processor: 5_000, hz: 100_000_000 };
    assert_eq!(slower.onto(&graphics, 150, 10_000_000), 1_000_500);
}
