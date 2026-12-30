// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::{A, B, X};
use super::*;

const KEYBOARD: Ids = Some((0x31E3, 0x1312));
const XBOX: Ids = Some((0x045E, 0x0B12));
const COPIES: [Ids; 4] = [Some((0x045E, 0x028E)), Some((0x28DE, 0x11FF)), Some((0x054C, 0x0CE6)), None];
const MODES: [Mode; 4] = [Mode::Off, Mode::Auto, Mode::Alone, Mode::Both];

const FIRST: Owner = Owner::XInput(0);
const SECOND: Owner = Owner::XInput(1);
const DUALSENSE: Owner = Owner::Hid(7);
const SWITCH: Owner = Owner::Sdl(3);

const REST: PadState = PadState {
    buttons: 0,
    left_trigger: 0.0,
    right_trigger: 0.0,
    left_x: 0.0,
    left_y: 0.0,
    right_x: 0.0,
    right_y: 0.0,
};

fn press(buttons: u32) -> PadState {
    PadState { buttons, ..REST }
}

fn walk() -> PadState {
    PadState { left_y: 0.9, ..REST }
}

struct Room {
    mode: Mode,
    seats: Seats<PADS>,
    hands: Hands,
    xinput: [Option<(Ids, PadState)>; PADS],
    dualsense: Option<PadState>,
    switch: Option<PadState>,
    title: Option<usize>,
}

impl Room {
    fn new(mode: Mode) -> Room {
        Room {
            mode,
            seats: Seats::new(),
            hands: Hands::default(),
            xinput: [None; PADS],
            dualsense: None,
            switch: None,
            title: None,
        }
    }

    fn poll(&mut self) -> Arranged {
        let desk = Desk {
            mode: self.mode,
            xinput: self.xinput.map(|pad| pad.map(|(_, state)| state)),
            ids: self.xinput.map(|pad| pad.and_then(|(ids, _)| ids)),
            front: self.title,
        };
        let hid: Vec<_> = self.dualsense.iter().map(|&pad| Arrival { id: 7, key: 77, pad }).collect();
        let sdl: Vec<_> = self.switch.iter().map(|&pad| Arrival { id: 3, key: 33, pad }).collect();
        let arranged = arrange(&mut self.seats, &mut self.hands, desk, || hid, &sdl);
        let there = |slot: &usize| arranged.slots[*slot].is_some();
        self.title = self.title.filter(there).or_else(|| (0..PADS).find(there));
        arranged
    }

    fn title_reads(&mut self) -> PadState {
        let slots = self.poll().slots;
        self.title.and_then(|slot| slots[slot]).unwrap_or(REST)
    }

    fn held_by(&self) -> Option<Owner> {
        self.seats.owners()[self.title?]
    }
}

#[test]
fn a_pad_alone_is_read_as_before_and_in_the_same_slot() {
    let hour = [None, Some(REST), Some(press(A)), Some(walk()), Some(REST), None, None, Some(walk()), Some(REST)];
    for mode in MODES {
        for ids in [KEYBOARD, XBOX, COPIES[0], COPIES[1], COPIES[2], COPIES[3]] {
            for index in 0..PADS {
                let mut room = Room::new(mode);
                for pad in hour {
                    room.xinput[index] = pad.map(|pad| (ids, pad));
                    let mut alone = [None; PADS];
                    alone[index] = pad;
                    let arranged = room.poll();
                    assert_eq!((arranged.slots, arranged.traded), (alone, None), "{ids:04x?}, {mode:?}");
                    assert_eq!(room.seats.owners()[index], pad.map(|_| Owner::XInput(index)));
                }
            }
        }
        let (mut dualsense, mut switch) = (Room::new(mode), Room::new(mode));
        for pad in hour {
            (dualsense.dualsense, switch.switch) = (pad, pad);
            assert_eq!(switch.poll().slots, [pad, None, None, None]);
            let read = pad.filter(|_| mode != Mode::Off);
            assert_eq!(dualsense.poll().slots, [read, None, None, None], "{mode:?}");
        }
    }
}

#[test]
fn a_dualsense_plays_beside_a_keyboard_that_is_an_xinput_pad_too() {
    let mut room = Room::new(Mode::Auto);
    room.xinput[0] = Some((KEYBOARD, REST));
    assert_eq!(room.poll().changes, [Change::Came(0, FIRST)]);
    room.dualsense = Some(REST);
    let came = room.poll();
    assert_eq!((came.left_to, came.changes), (None, vec![Change::Came(1, DUALSENSE)]));
    assert_eq!((room.title_reads(), room.held_by()), (REST, Some(FIRST)));
    for pad in [press(A), walk(), press(B | X), REST, REST, walk()] {
        room.dualsense = Some(pad);
        assert_eq!(room.title_reads(), pad, "from its very first press");
    }
    room.dualsense = Some(REST);
    room.poll();
    room.xinput[0] = Some((KEYBOARD, walk()));
    assert_eq!(room.title_reads(), walk(), "the keyboard's own pad still plays");
    room.xinput[0] = Some((KEYBOARD, REST));
    room.poll();
    room.dualsense = Some(press(B));
    assert_eq!(room.title_reads(), press(B));
}

#[test]
fn a_keyboard_that_comes_later_takes_nothing_from_the_pad_in_hand() {
    let mut room = Room::new(Mode::Auto);
    room.dualsense = Some(walk());
    assert_eq!(room.poll().changes, [Change::Came(0, DUALSENSE)]);
    room.xinput[0] = Some((KEYBOARD, REST));
    let came = room.poll();
    assert_eq!((came.slots[0], came.changes), (Some(walk()), vec![Change::Came(1, FIRST)]));
    room.dualsense = Some(REST);
    room.poll();
    let hour = [(REST, walk()), (press(A), walk()), (press(A), press(B)), (REST, press(B)), (REST, REST)];
    for (keyboard, dualsense) in hour {
        room.xinput[0] = Some((KEYBOARD, keyboard));
        room.dualsense = Some(dualsense);
        let arranged = room.poll();
        assert_eq!(arranged.slots, [Some(dualsense), Some(keyboard), None, None]);
        assert!(arranged.changes.is_empty() && arranged.traded.is_none());
    }
    room.xinput[0] = None;
    assert_eq!(room.poll().changes, [Change::Gone(1, FIRST)]);
    assert_eq!(room.held_by(), Some(DUALSENSE));
}

#[test]
fn of_two_real_pads_the_one_touched_last_plays_and_a_pad_held_is_never_cut() {
    for xbox_first in [true, false] {
        let mut room = Room::new(Mode::Auto);
        for xbox in [xbox_first, !xbox_first] {
            if xbox {
                room.xinput[0] = Some((XBOX, REST));
            } else {
                room.dualsense = Some(REST);
            }
            room.poll();
        }
        room.poll();
        let hour = [
            (press(A), REST, FIRST),
            (REST, REST, FIRST),
            (REST, press(B), DUALSENSE),
            (press(A), press(B), DUALSENSE),
            (press(A), walk(), DUALSENSE),
            (press(A), REST, DUALSENSE),
            (REST, REST, DUALSENSE),
            (walk(), REST, FIRST),
            (walk(), press(X), FIRST),
            (PadState { left_y: 0.3, ..REST }, walk(), FIRST),
            (REST, REST, FIRST),
            (REST, PadState { right_x: 0.4, ..REST }, FIRST),
            (REST, PadState { right_x: 0.6, ..REST }, DUALSENSE),
        ];
        for (n, (xbox, dualsense, holder)) in hour.into_iter().enumerate() {
            room.xinput[0] = Some((XBOX, xbox));
            room.dualsense = Some(dualsense);
            let read = room.title_reads();
            assert_eq!(room.held_by(), Some(holder), "moment {n}, the Xbox pad first: {xbox_first}");
            assert_eq!(read, if holder == FIRST { xbox } else { dualsense }, "moment {n}");
        }
        assert_eq!(room.poll().slots.iter().flatten().count(), 2);
    }
}

#[test]
fn a_keyboard_leaves_its_place_to_an_xbox_pad_and_to_a_switch_pad_too() {
    let mut room = Room::new(Mode::Auto);
    room.xinput = [Some((KEYBOARD, REST)), Some((XBOX, REST)), None, None];
    room.switch = Some(REST);
    room.poll();
    room.poll();
    room.xinput[1] = Some((XBOX, press(A)));
    assert_eq!((room.title_reads(), room.held_by()), (press(A), Some(SECOND)));
    room.xinput[1] = Some((XBOX, REST));
    room.poll();
    room.switch = Some(walk());
    assert_eq!((room.title_reads(), room.held_by()), (walk(), Some(SWITCH)));
    assert_eq!(room.seats.owners(), [Some(SWITCH), Some(FIRST), Some(SECOND), None]);
}

#[test]
fn a_pad_another_program_may_have_copied_is_read_once() {
    for ids in COPIES {
        for (mode, read, left_to) in
            [(Mode::Off, 1, None), (Mode::Auto, 1, Some(0)), (Mode::Alone, 1, Some(0)), (Mode::Both, 2, None)]
        {
            let mut room = Room::new(mode);
            room.xinput[0] = Some((ids, press(A)));
            room.dualsense = Some(press(A));
            let arranged = room.poll();
            assert_eq!(arranged.slots.iter().flatten().count(), read, "{ids:04x?}, {mode:?}");
            assert_eq!(arranged.left_to, left_to, "{ids:04x?}, {mode:?}");
        }
    }
}

#[test]
fn pads_that_may_be_copies_of_each_other_keep_their_places_as_before() {
    let pairs = |mode: Mode, ids: [Ids; 2]| {
        let mut room = Room::new(mode);
        room.xinput = [Some((ids[0], REST)), Some((ids[1], REST)), None, None];
        room.poll();
        room.poll();
        room.xinput[1] = Some((ids[1], press(A)));
        room.poll().traded.is_some()
    };
    for copy in COPIES {
        for other in [XBOX, KEYBOARD, copy] {
            for mode in [Mode::Off, Mode::Auto, Mode::Alone] {
                assert!(!pairs(mode, [other, copy]) && !pairs(mode, [copy, other]), "{copy:04x?}, {other:04x?}");
            }
            assert!(pairs(Mode::Both, [other, copy]), "asked for");
        }
    }
    assert!(!pairs(Mode::Alone, [KEYBOARD, XBOX]) && pairs(Mode::Auto, [KEYBOARD, XBOX]));

    let mut room = Room::new(Mode::Auto);
    (room.dualsense, room.switch) = (Some(REST), Some(REST));
    room.poll();
    room.poll();
    room.switch = Some(press(A));
    assert!(room.poll().traded.is_none(), "neither is an XInput pad");
}

#[test]
fn a_dualsense_beside_a_keyboard_with_the_ids_of_an_xbox_360_pad_plays_with_both() {
    let mut room = Room::new(Mode::Both);
    room.xinput[0] = Some((COPIES[0], REST));
    room.dualsense = Some(REST);
    room.poll();
    room.poll();
    room.dualsense = Some(press(A));
    assert_eq!(room.title_reads(), press(A));
}

#[test]
fn a_copy_that_starts_in_the_game_takes_the_pads_place_at_once() {
    let mut room = Room::new(Mode::Auto);
    room.dualsense = Some(walk());
    room.poll();
    room.xinput[0] = Some((COPIES[0], REST));
    assert_eq!(room.poll().changes, [Change::Gone(0, DUALSENSE), Change::Came(0, FIRST)]);
    room.xinput[0] = None;
    assert_eq!(room.title_reads(), walk(), "the program stopped: the pad itself is read again");
}

#[test]
fn a_pad_unplugged_in_the_game_comes_back_to_its_place_and_the_other_goes_on() {
    for keyboard_first in [true, false] {
        let mut room = Room::new(Mode::Auto);
        for keyboard in [keyboard_first, !keyboard_first] {
            if keyboard {
                room.xinput[0] = Some((KEYBOARD, REST));
            } else {
                room.dualsense = Some(REST);
            }
            room.poll();
        }
        room.poll();
        room.dualsense = Some(walk());
        assert_eq!((room.title_reads(), room.held_by()), (walk(), Some(DUALSENSE)));
        room.dualsense = None;
        assert_eq!(room.poll().changes, [Change::Gone(0, DUALSENSE)]);
        room.xinput[0] = Some((KEYBOARD, press(X)));
        assert_eq!(room.title_reads(), press(X));
        room.xinput[0] = Some((KEYBOARD, REST));
        room.dualsense = Some(REST);
        assert_eq!(room.poll().changes, [Change::Came(0, DUALSENSE)]);
        room.poll();
        room.dualsense = Some(walk());
        assert_eq!((room.title_reads(), room.held_by()), (walk(), Some(DUALSENSE)));
        room.xinput[0] = None;
        room.poll();
        assert_eq!(room.title_reads(), walk());
    }
}

#[test]
fn a_device_stuck_since_it_came_neither_takes_nor_keeps_the_place() {
    let stuck = PadState { left_trigger: 1.0, ..REST };
    let mut room = Room::new(Mode::Auto);
    room.xinput[0] = Some((KEYBOARD, stuck));
    room.poll();
    room.dualsense = Some(REST);
    room.poll();
    room.poll();
    room.dualsense = Some(press(A));
    assert_eq!(room.title_reads(), press(A));
    for pad in [REST, REST, walk(), REST] {
        room.dualsense = Some(pad);
        assert_eq!((room.title_reads(), room.held_by()), (pad, Some(DUALSENSE)));
    }
}

#[test]
fn a_touch_waits_for_the_moment_after_a_pad_comes_or_goes() {
    let mut room = Room::new(Mode::Auto);
    room.xinput[0] = Some((KEYBOARD, REST));
    room.dualsense = Some(REST);
    room.poll();
    room.poll();
    room.dualsense = Some(press(A));
    room.switch = Some(REST);
    let busy = room.poll();
    assert_eq!((busy.changes, busy.traded), (vec![Change::Came(2, SWITCH)], None));
    assert_eq!(room.poll().traded, Some([0, 1]));
    assert_eq!(room.title_reads(), press(A));
}

#[test]
fn no_pad_is_put_out_of_its_slot_by_another_that_comes() {
    let mut room = Room::new(Mode::Auto);
    room.switch = Some(walk());
    room.poll();
    room.dualsense = Some(REST);
    assert_eq!(room.poll().changes, [Change::Came(1, DUALSENSE)]);
    for index in 0..PADS {
        room.xinput[index] = Some((XBOX, press(A)));
    }
    let full = room.poll();
    assert_eq!(full.changes, [Change::Came(2, FIRST), Change::Came(3, SECOND)]);
    assert_eq!(room.seats.owners()[..2], [Some(SWITCH), Some(DUALSENSE)]);
    room.switch = None;
    room.poll();
    assert_eq!(room.seats.owners(), [Some(Owner::XInput(2)), Some(DUALSENSE), Some(FIRST), Some(SECOND)]);
}

#[test]
fn the_pad_shown_is_the_one_used_last_then_a_playstation_pad_then_the_first() {
    let both = [Some(FIRST), Some(DUALSENSE), None, None];
    assert_eq!(shown(&both, None), Some(DUALSENSE));
    assert_eq!(shown(&both, Some(FIRST)), Some(FIRST));
    assert_eq!(shown(&both, Some(SWITCH)), Some(DUALSENSE), "the pad used last is gone");
    let two = [Some(FIRST), Some(SECOND), None, None];
    assert_eq!(shown(&two, Some(SECOND)), Some(SECOND));
    assert_eq!(shown(&two, None), Some(FIRST));
    for owner in [FIRST, DUALSENSE, SWITCH] {
        for used in [None, Some(owner), Some(Owner::Sdl(99))] {
            assert_eq!(shown(&[None, Some(owner), None, None], used), Some(owner));
        }
    }
    assert_eq!(shown(&[None; PADS], Some(FIRST)), None);
}
