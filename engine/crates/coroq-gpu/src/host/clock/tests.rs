// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{ClockMark, GpuClockState};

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
