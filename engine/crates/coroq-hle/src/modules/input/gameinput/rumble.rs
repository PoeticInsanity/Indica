// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::LazyLock;
use std::sync::atomic::{AtomicU32, Ordering};

use super::PADS;
use super::prompts::{Hands, hands};

pub(super) type Levels = (u16, u16, u32);

static LAID_DOWN: AtomicU32 = AtomicU32::new(0);

fn enabled() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = std::env::var("COROQ_RUMBLE_IN_HAND").map_or(true, |v| v.trim() != "0");
        tracing::info!(
            on,
            "pads: a pad laid down for the keyboard or the mouse stops vibrating until it is used again \
             (COROQ_RUMBLE_IN_HAND=0: it goes on)"
        );
        on
    });
    *ON
}

fn left_alone(hands: Hands, held: u32) -> u32 {
    if hands == Hands::Keyboard { !held } else { 0 }
}

pub(super) fn look() {
    let down = left_alone(hands(), super::remap::held());
    LAID_DOWN.store(if down != 0 && enabled() { down } else { 0 }, Ordering::Relaxed);
}

pub(super) fn laid_down(slot: usize) -> bool {
    LAID_DOWN.load(Ordering::Relaxed) & (1 << slot) != 0
}

#[derive(Default)]
pub(super) struct Motors {
    asked: [Levels; PADS],
    sent: [Levels; PADS],
}

impl Motors {
    pub(super) fn next(&mut self, slot: usize, call: Option<Levels>, laid_down: bool) -> Option<Levels> {
        if let Some(levels) = call {
            self.asked[slot] = levels;
        }
        let levels = if laid_down { Levels::default() } else { self.asked[slot] };
        let send = levels != self.sent[slot] || (call.is_some() && !laid_down);
        self.sent[slot] = levels;
        send.then_some(levels)
    }

    pub(super) fn gone(&mut self, slot: usize) {
        (self.asked[slot], self.sent[slot]) = Default::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STILL: Levels = (0, 0, 0);
    const SHOT: Levels = (9000, 40000, 0);
    const ROAD: Levels = (0, 0, 0x2000_1000);

    #[test]
    fn a_pad_in_hand_gets_each_call_and_nothing_else() {
        let mut motors = Motors::default();
        for call in [Some(SHOT), None, Some(SHOT), Some(STILL), None, Some(STILL), Some(ROAD)] {
            assert_eq!(motors.next(0, call, false), call);
        }
    }

    #[test]
    fn a_pad_laid_down_stops_at_once_and_stays_still() {
        for held in [SHOT, ROAD] {
            let mut motors = Motors::default();
            motors.next(0, Some(held), false);
            assert_eq!(motors.next(0, None, true), Some(STILL));
            for call in [None, Some(held), Some(STILL), Some(SHOT), None] {
                assert_eq!(motors.next(0, call, true), None);
            }
        }
    }

    #[test]
    fn a_pad_taken_back_plays_what_the_title_asks_now() {
        let mut motors = Motors::default();
        motors.next(0, Some(SHOT), false);
        motors.next(0, None, true);
        assert_eq!(motors.next(0, None, false), Some(SHOT));
        motors.next(0, Some(STILL), true);
        assert_eq!(motors.next(0, None, false), None);
        assert_eq!(motors.next(0, Some(ROAD), false), Some(ROAD));
    }

    #[test]
    fn a_pad_plugged_in_again_starts_still() {
        let mut motors = Motors::default();
        motors.next(0, Some(SHOT), false);
        motors.gone(0);
        for laid_down in [true, false] {
            assert_eq!(motors.next(0, None, laid_down), None);
        }
        assert_eq!(motors.next(0, Some(SHOT), false), Some(SHOT));
    }

    #[test]
    fn each_pad_keeps_its_own_levels() {
        let mut motors = Motors::default();
        motors.next(0, Some(SHOT), false);
        assert_eq!(motors.next(1, None, true), None);
        assert_eq!(motors.next(0, None, true), Some(STILL));
        assert_eq!(motors.next(1, Some(ROAD), false), Some(ROAD));
    }

    #[test]
    fn only_a_pad_nobody_holds_is_laid_down_for_the_keyboard() {
        for held in [0, 0b01, 0b10] {
            for hands in [Hands::NotYet, Hands::Pad] {
                assert_eq!(left_alone(hands, held), 0);
            }
            let down = left_alone(Hands::Keyboard, held);
            for slot in 0..PADS {
                assert_eq!(down & (1 << slot) != 0, held & (1 << slot) == 0, "pad {slot}, held {held:#b}");
            }
        }
    }
}
