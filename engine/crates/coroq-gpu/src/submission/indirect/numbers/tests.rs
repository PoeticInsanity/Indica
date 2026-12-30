// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn a_launch(frame: u64, since_reset: u64, ran: u64) -> Launch {
    Launch { frame, since_reset, ran, program: 1, whole: false, slot: 0 }
}

#[test]
fn the_first_frames_one_in_a_while_and_what_is_past_are_said() {
    let quiet = EVERY + 1;
    assert!(!told(&a_launch(quiet, 900, 900), false));
    assert!(told(&a_launch(quiet, 900, 900), true));
    assert!(told(&a_launch(quiet, FIRST - 1, 900), false));
    assert!(told(&a_launch(quiet, 900, FIRST - 1), false));
    assert!(told(&a_launch(2 * EVERY, 900, 900), false));
    assert!(!told(&a_launch(quiet, FIRST, FIRST), false));
}

pub(crate) fn said_so_far() -> Vec<Said> {
    let mut all = launches();
    all.say(ring().expect("the ring"), frame::current());
    std::mem::take(&mut all.said)
}

pub(crate) fn said_once_the_card_is_lost() -> Vec<Said> {
    the_card_is_lost();
    std::mem::take(&mut launches().said)
}
