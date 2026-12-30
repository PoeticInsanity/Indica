// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
pub(super) mod tests;

use std::array::from_fn;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::{V, float, put, row};
use crate::diag::turns::Turns;
use crate::presentation::middle_image;

pub(crate) const SWITCH: &str = "COROQ_MIDDLE_IMAGE_TRACED_LIGHTS";

pub(super) const DOORS: u32 = 535;
pub(in crate::presentation::between) const LAMPS: u32 = 537;
pub(super) const CELLS: u32 = 538;

const DOOR: usize = 0x14;
const MOST_DOORS: usize = 1_200;
const ZONE: usize = 0x0C;
const ZONES: u32 = 1 << 13;
const FACES: usize = 0x10;

pub(in crate::presentation::between) const LAMP: usize = 0x5C;
const MOST_LAMPS: usize = 2_048;
pub(in crate::presentation::between) const REACH: usize = 0x0C;

const CELL: usize = 0x14;
const ACROSS: usize = 30;
const LAYER: usize = ACROSS * ACROSS;
const LAYERS: usize = 15;
const SIDE: f32 = 16.0;

const FARTHEST: f32 = 1e5;
const NOWHERE: f32 = 1e-3;

static MOVED: AtomicU64 = AtomicU64::new(0);
static CROSSED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| middle_image::brings(SWITCH))
}

pub(super) fn go_on() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    asked() && TURNS.on()
}

pub(crate) fn taken() -> [u64; 2] {
    [&MOVED, &CROSSED].map(|count| count.swap(0, Relaxed))
}

pub(crate) fn may_stay(name: u32) -> bool {
    matches!(name, DOORS | LAMPS | CELLS)
}

pub(super) const fn whole(name: u32) -> usize {
    match name {
        DOORS => MOST_DOORS * DOOR,
        LAMPS => MOST_LAMPS * LAMP,
        CELLS => LAYERS * LAYER * CELL,
        _ => 0,
    }
}

pub(super) fn each(name: u32) -> Option<usize> {
    match name {
        DOORS => Some(DOOR),
        LAMPS => Some(LAMP),
        CELLS => Some(CELL),
        _ => None,
    }
}

pub(in crate::presentation::between) fn lights(lamp: &[u8]) -> bool {
    float(lamp, REACH) > 0.0
}

fn opens(door: &[u8]) -> bool {
    let [zone, faces] = [ZONE, FACES].map(|at| u32::from_le_bytes(from_fn(|n| door[at + n])));
    zone < ZONES && faces != 0
}

pub(super) fn stays_in_the_world(name: u32, row_of_one: &[u8], shift: V) -> Option<V> {
    let there = match name {
        DOORS => opens(row_of_one),
        LAMPS => lights(row_of_one),
        _ => false,
    };
    let place: V = row(row_of_one, 0x00);
    let somewhere = || place.iter().all(|x| x.abs() < FARTHEST) && place.iter().any(|x| x.abs() > NOWHERE);
    (there && somewhere()).then(|| from_fn(|n| place[n] - shift[n]))
}

pub(super) fn count(moved: u64) {
    MOVED.fetch_add(moved, Relaxed);
}

pub(super) fn crossed(from: V, to: V) -> Option<[isize; 2]> {
    let cell = |place: f32| (place / SIDE).trunc() as isize;
    let by = [0, 1].map(|n| cell(to[n]) - cell(from[n]));
    (by != [0; 2]).then_some(by)
}

pub(super) fn cells(bytes: &mut [u8], [along, across]: [isize; 2]) {
    let was = bytes.to_vec();
    let from = |at: usize, by: isize| at.checked_add_signed(by).filter(|at| *at < ACROSS);
    for (n, cell) in bytes.chunks_exact_mut(CELL).enumerate() {
        match (from(n % ACROSS, along), from(n / ACROSS % ACROSS, across)) {
            (Some(x), Some(y)) => cell.copy_from_slice(&was[CELL * (n / LAYER * LAYER + y * ACROSS + x)..][..CELL]),
            _ => cell.fill(0),
        }
    }
    CROSSED.fetch_add(1, Relaxed);
}
