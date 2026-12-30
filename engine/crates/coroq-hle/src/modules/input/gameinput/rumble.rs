// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::LazyLock;
use std::sync::atomic::{AtomicU32, Ordering};

use super::PADS;
use super::hotplug::Owner;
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

pub(super) struct Traded(AtomicU32);

pub(super) static TRADED: Traded = Traded::new();

impl Traded {
    const fn new() -> Traded {
        Traded(AtomicU32::new(0))
    }

    pub(super) fn places(&self, slots: [usize; 2]) {
        self.0.fetch_or(slots.iter().fold(0, |all, slot| all | 1 << slot), Ordering::Relaxed);
    }

    pub(super) fn take(&self, slot: usize) -> bool {
        self.0.fetch_and(!(1 << slot), Ordering::Relaxed) & (1 << slot) != 0
    }
}

#[derive(Default)]
pub(super) struct Routes([Option<Owner>; PADS]);

impl Routes {
    pub(super) fn left_and_now(&mut self, slot: usize, owners: &[Option<Owner>; PADS]) -> [Option<Owner>; 2] {
        let was = std::mem::replace(&mut self.0[slot], owners[slot]);
        let left = was.filter(|_| owners.contains(&was) && !self.0.contains(&was));
        [left, owners[slot]]
    }
}

#[derive(Default)]
pub(super) struct Motors {
    asked: [Levels; PADS],
    sent: [Levels; PADS],
}

impl Motors {
    pub(super) fn step(
        &mut self,
        slot: usize,
        call: Option<Levels>,
        laid_down: bool,
        another_pad: bool,
    ) -> Option<Levels> {
        let next = self.next(slot, call, laid_down);
        next.or_else(|| another_pad.then_some(self.sent[slot]))
    }

    fn next(&mut self, slot: usize, call: Option<Levels>, laid_down: bool) -> Option<Levels> {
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
    fn a_trade_stops_the_pad_that_leaves_and_shakes_the_one_that_comes_without_a_new_call() {
        const KEYBOARD: Owner = Owner::XInput(0);
        const DUALSENSE: Owner = Owner::Hid(7);
        for (front, other) in [(0, 1), (1, 0), (2, 0), (0, 3)] {
            for laid_down in [false, true] {
                let mut owners = [None; PADS];
                (owners[front], owners[other]) = (Some(KEYBOARD), Some(DUALSENSE));
                let (mut motors, mut routes) = (Motors::default(), Routes::default());
                let mut felt = [STILL; 2];
                let mut tick = |owners: &[Option<Owner>; PADS], call: Option<Levels>, traded: bool, laid_down: bool| {
                    for slot in 0..PADS {
                        let traded = traded && (slot == front || slot == other);
                        let call = call.filter(|_| slot == front);
                        let Some(levels) = motors.step(slot, call, laid_down, traded) else { continue };
                        let [left, now] = routes.left_and_now(slot, owners);
                        for (owner, levels) in [(left, STILL), (now, levels)] {
                            match owner {
                                Some(KEYBOARD) => felt[0] = levels,
                                Some(DUALSENSE) => felt[1] = levels,
                                _ => {}
                            }
                        }
                    }
                    felt
                };
                assert_eq!(tick(&owners, Some(SHOT), false, false), [SHOT, STILL]);
                for (n, expected) in [[STILL, SHOT], [SHOT, STILL], [STILL, SHOT]].into_iter().enumerate() {
                    owners.swap(front, other);
                    let expected = if laid_down { [STILL; 2] } else { expected };
                    assert_eq!(tick(&owners, None, true, laid_down), expected, "trade {n}, slots {front} and {other}");
                    assert_eq!(tick(&owners, None, false, laid_down), expected);
                }
                assert_eq!(tick(&owners, Some(STILL), false, false), [STILL; 2]);
            }
        }
    }

    #[test]
    fn a_pad_that_is_gone_gets_no_call_and_the_next_one_plays() {
        let mut routes = Routes::default();
        let (first, second) = (Some(Owner::Hid(7)), Some(Owner::Hid(8)));
        assert_eq!(routes.left_and_now(0, &[first, None, None, None]), [None, first]);
        assert_eq!(routes.left_and_now(0, &[second, None, None, None]), [None, second]);
        assert_eq!(routes.left_and_now(0, &[None; PADS]), [None, None]);
    }

    #[test]
    fn each_trade_is_seen_once_by_each_slot() {
        let traded = Traded::new();
        traded.places([1, 3]);
        let seen = || [0, 1, 2, 3].map(|slot| traded.take(slot));
        assert_eq!((seen(), seen()), ([false, true, false, true], [false; PADS]));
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
