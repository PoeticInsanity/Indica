// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::super::PadState;
use super::{live, prepared};

const RESTING: f32 = 1.0 / u16::MAX as f32;

pub(in super::super) fn in_hand() -> bool {
    static SAID: AtomicBool = AtomicBool::new(false);
    let held = prepared().is_some_and(|p| p.named.cue.iter().any(|&index| live(&p, index)));
    if held && !SAID.swap(true, Relaxed) {
        tracing::info!(
            "pool: a cue in hand: beside a pushed axis one at rest reads 1/65535, as the console's sticks do; the keys move \
             the stand-in pad's sticks"
        );
    }
    held
}

pub(in super::super) fn straight(mut pad: PadState, cue: impl FnOnce() -> bool) -> PadState {
    let (across, along) = (pad.left_x != 0.0, pad.left_y != 0.0);
    if across != along && cue() {
        if across {
            pad.left_y = -RESTING;
        } else {
            pad.left_x = RESTING;
        }
    }
    pad
}

pub(super) fn sticks(pad: &PadState) -> PadState {
    PadState { buttons: 0, left_trigger: 0.0, right_trigger: 0.0, ..*pad }
}

#[cfg(test)]
mod tests {
    use super::super::super::playstation::{Sony, read};
    use super::super::super::{A, with_keys};
    use super::super::{console, names};
    use super::*;

    #[test]
    fn a_straight_push_has_the_other_axis_as_the_consoles_stick_at_rest() {
        let rest = 1.5259022e-5;
        for (x, y, expected) in [
            (-1.0, 0.0, [-1.0, -rest]),
            (0.5, -0.0, [0.5, -rest]),
            (0.0, 1.0, [rest, 1.0]),
            (-0.0, -0.5, [rest, -0.5]),
        ] {
            let pad = PadState { left_x: x, left_y: y, right_x: 0.25, buttons: A, ..PadState::default() };
            let moved = straight(pad, || true);
            assert_eq!([moved.left_x, moved.left_y], expected);
            assert_eq!(PadState { left_x: x, left_y: y, ..moved }, pad);
            assert_eq!(straight(pad, || false), pad, "no cue in hand");
        }
    }

    #[test]
    fn a_controller_resting_at_its_centre_pushes_straight() {
        let stick = |x: u8, y: u8| {
            let mut report = [0; 64];
            report[..5].copy_from_slice(&[1, x, y, 128, 128]);
            read(Sony::DualSense, &report, false).unwrap().pad
        };
        let up = stick(128, 0);
        assert_eq!([up.left_x, up.left_y], [0.0, 1.0]);
        assert_eq!(straight(up, || true), PadState { left_x: RESTING, ..up });
        for held in [stick(128, 128), stick(130, 0)] {
            assert_eq!(straight(held, || unreachable!()), held);
        }
    }

    #[test]
    fn a_key_held_with_a_controller_plugged_in_pushes_straight() {
        let right = PadState { left_x: 1.0, ..PadState::default() };
        let at_rest = |left_y: f32| with_keys(PadState { buttons: A, left_y, ..PadState::default() }, &right);
        assert_eq!(straight(at_rest(0.0), || true), PadState { buttons: A, left_y: -RESTING, ..right });
        assert_eq!(straight(at_rest(0.01), || unreachable!()), PadState { buttons: A, left_y: 0.01, ..right });
    }

    #[test]
    fn the_aim_is_the_action_the_title_knows_by_its_hash() {
        assert_eq!(names::action_hash(names::CUE[0]), 0xEAFA_D9BA);
    }

    #[test]
    fn the_native_keyboard_leaves_the_sticks_to_the_stand_in_pad() {
        let keys = PadState { buttons: A, left_trigger: 1.0, left_y: 1.0, right_x: -0.3, ..PadState::default() };
        assert_eq!(sticks(&keys), PadState { left_y: 1.0, right_x: -0.3, ..PadState::default() });
        let given = console(&keys, true);
        assert_eq!((given.buttons, given.left_trigger, given.left, given.right), (A, 1.0, [0.0; 2], [0.0; 2]));
        let given = console(&keys, false);
        assert_eq!((given.left, given.right), ([0.0, 1.0], [-0.3, 0.0]));
    }

    #[test]
    fn a_stick_let_go_and_a_diagonal_stay_as_they_are() {
        for (left_x, left_y) in [(0.0, 0.0), (-0.0, 0.0), (-0.6, 0.8), (1.0, -RESTING)] {
            let pad = PadState { left_x, left_y, right_y: 1.0, ..PadState::default() };
            assert_eq!(straight(pad, || unreachable!()), pad);
        }
    }
}
