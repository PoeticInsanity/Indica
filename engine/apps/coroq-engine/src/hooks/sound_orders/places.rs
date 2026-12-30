// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::super::sound_effects::{EFFECTS, PLACES};
use super::queues::{BUS, Title, read};

pub(super) const BUS_NUMBER: usize = 0x7D4;

const ATTACHES: u32 = 1;
const DETACHES: u32 = 2;
const EFFECT_ATTACHED: usize = 0x08;
const PLACE_ATTACHED: usize = 0x19;
const PLACE_DETACHED: usize = 0x04;
const EVERY_PLACE: usize = 0xFF;

fn locked<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Bus {
    effects: [usize; PLACES],
    waiting: Vec<(usize, u32)>,
}

impl Bus {
    fn forget_the_played(&mut self, title: &Title) -> bool {
        self.waiting.retain(|&(queue, number)| title.still_waits(queue, number));
        self.waiting.is_empty()
    }
}

pub(super) fn changes_the_places(order: usize) -> bool {
    matches!(read::<u32>(order) >> 3 & 0xFF, ATTACHES | DETACHES)
}

pub(super) struct Places(Mutex<BTreeMap<u32, Bus>>);

impl Places {
    pub(super) const fn new() -> Self {
        Places(Mutex::new(BTreeMap::new()))
    }

    pub(super) fn order_written(&self, title: &Title, queue: usize, bus: u32, order: usize) {
        let (attached, place) = match read::<u32>(order) >> 3 & 0xFF {
            ATTACHES => (Some(read::<usize>(order + EFFECT_ATTACHED)), usize::from(read::<u8>(order + PLACE_ATTACHED))),
            DETACHES => (None, usize::from(read::<u8>(order + PLACE_DETACHED))),
            _ => return,
        };
        let (Some((_, number)), Some(at)) = (title.batch_being_written(queue), title.bus(bus)) else { return };
        let mut buses = locked(&self.0);
        let held = buses.entry(bus).or_insert(Bus { effects: [0; PLACES], waiting: Vec::new() });
        if held.forget_the_played(title) {
            held.effects = std::array::from_fn(|place| read(at + EFFECTS + 8 * place));
        }
        match attached {
            None if place == EVERY_PLACE => held.effects = [0; PLACES],
            Some(0) => {}
            effect => {
                if let Some(held) = held.effects.get_mut(place) {
                    *held = effect.unwrap_or(0);
                }
            }
        }
        if !held.waiting.contains(&(queue, number)) {
            held.waiting.push((queue, number));
        }
    }

    pub(super) fn once_all_is_played(&self, title: &Title, bus: u32) -> Option<[usize; PLACES]> {
        let mut buses = locked(&self.0);
        let held = buses.get_mut(&bus)?;
        (!held.forget_the_played(title)).then_some(held.effects)
    }
}

pub(super) fn bus_that_holds(effects: &[usize; PLACES], number: u32) -> [usize; BUS / 8] {
    let mut bus = [0; BUS / 8];
    bus[EFFECTS / 8..EFFECTS / 8 + PLACES].copy_from_slice(effects);
    bus[BUS_NUMBER / 8] = (number as usize) << 32;
    bus
}
