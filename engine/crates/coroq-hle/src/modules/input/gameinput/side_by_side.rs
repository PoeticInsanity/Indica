// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::hotplug::{self, Arrival, Change, Owner, Seats};
use super::playstation::Mode;
use super::{PADS, PadState, route};

pub(super) type Ids = Option<(u16, u16)>;

#[derive(Clone, Copy)]
pub(super) struct Desk {
    pub mode: Mode,
    pub xinput: [Option<PadState>; PADS],
    pub ids: [Ids; PADS],
    pub front: Option<usize>,
}

pub(super) struct Arranged {
    pub slots: [Option<PadState>; PADS],
    pub changes: Vec<Change>,
    pub left_to: Option<usize>,
    pub traded: Option<[usize; 2]>,
}

impl Desk {
    fn left_to(&self) -> Option<usize> {
        let leaves = |index: usize| match self.mode {
            Mode::Off | Mode::Both => false,
            Mode::Alone => true,
            Mode::Auto => route::may_be_a_copy(self.ids[index]),
        };
        (0..PADS).find(|&index| self.xinput[index].is_some() && leaves(index))
    }

    fn may_trade(&self, a: Owner, b: Owner) -> bool {
        let sure = |owner: Owner| match owner {
            Owner::XInput(index) => Some(self.mode == Mode::Both || !route::may_be_a_copy(self.ids[index])),
            Owner::Hid(_) | Owner::Sdl(_) => None,
        };
        let sides = [sure(a), sure(b)];
        self.mode != Mode::Alone && sides.contains(&Some(true)) && !sides.contains(&Some(false))
    }
}

const FIRM: f32 = 0.5;

fn touched(pad: &PadState) -> bool {
    let axes = [pad.left_trigger, pad.right_trigger, pad.left_x, pad.left_y, pad.right_x, pad.right_y];
    pad.buttons != 0 || axes.iter().any(|axis| axis.abs() > FIRM)
}

#[derive(Clone, Copy)]
struct Hand {
    owner: Owner,
    touched: bool,
    rested: bool,
}

#[derive(Default)]
pub(super) struct Hands(Vec<Hand>);

impl Hands {
    fn just_touched(&mut self, owners: &[Option<Owner>; PADS], slots: &[Option<PadState>; PADS]) -> [bool; PADS] {
        let before = std::mem::take(&mut self.0);
        let mut just = [false; PADS];
        for (slot, seat) in owners.iter().zip(slots).enumerate() {
            let (Some(owner), Some(pad)) = seat else { continue };
            let was = before.iter().find(|hand| hand.owner == *owner);
            let touched = touched(pad);
            just[slot] = touched && was.is_some_and(|was| !was.touched);
            let rested = !pad.pressed() || was.is_some_and(|was| was.rested);
            self.0.push(Hand { owner: *owner, touched, rested });
        }
        just
    }

    fn holds(&self, owner: Owner, pad: &PadState) -> bool {
        pad.pressed() && self.0.iter().any(|hand| hand.owner == owner && hand.rested)
    }

    fn taker(
        &mut self,
        desk: &Desk,
        owners: &[Option<Owner>; PADS],
        slots: &[Option<PadState>; PADS],
    ) -> Option<[usize; 2]> {
        let just = self.just_touched(owners, slots);
        let front = desk.front.filter(|&front| front < PADS)?;
        let (owner, pad) = (owners[front]?, slots[front]?);
        if self.holds(owner, &pad) {
            return None;
        }
        let trades = |slot: usize| owners[slot].is_some_and(|other| desk.may_trade(owner, other));
        let other = (0..PADS).find(|&slot| slot != front && just[slot] && trades(slot))?;
        Some([front, other])
    }
}

pub(super) fn arrange(
    seats: &mut Seats<PADS>,
    hands: &mut Hands,
    desk: Desk,
    playstation: impl FnOnce() -> Vec<Arrival<PadState>>,
    sdl: &[Arrival<PadState>],
) -> Arranged {
    let left_to = desk.left_to();
    let hid = if desk.mode == Mode::Off || left_to.is_some() { Vec::new() } else { playstation() };
    let keys = desk.ids.map(|ids| ids.map(|(v, p)| hotplug::key(&[b"xinput", &v.to_le_bytes(), &p.to_le_bytes()])));
    let (mut slots, changes) = seats.seat(desk.xinput, keys, &hid, sdl);
    let traded = if changes.is_empty() { hands.taker(&desk, &seats.owners(), &slots) } else { None };
    if let Some([front, other]) = traded {
        seats.trade(front, other);
        slots.swap(front, other);
    }
    Arranged { slots, changes, left_to, traded }
}

pub(super) fn shown(owners: &[Option<Owner>; PADS], used: Option<Owner>) -> Option<Owner> {
    let seated = || owners.iter().flatten().copied();
    seated()
        .find(|&owner| Some(owner) == used)
        .or_else(|| seated().find(|owner| matches!(owner, Owner::Hid(_))))
        .or_else(|| seated().next())
}

#[cfg(test)]
mod tests;
