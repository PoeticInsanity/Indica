// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::Ordering::Acquire;

use super::eye::Point;
use super::given::{Given, Looks, place};
use super::lens::Lens;
use super::{Call, TITLE, VIEW_LEN, View, copied, through};

pub(super) const SWITCH: &str = "COROQ_VIEW_MARGIN_WATER";

const TILES_OF_A_VIEW: usize = 0x4E5_F6D0;
const BOX_OF_A_VIEW: usize = 0x1C_CB50;
const WATER_OF_A_VIEW: usize = 0x262_25D0;
pub(super) const TILES: Call = Call { at: 0x262_25B2, bytes: [0xE9, 0x19, 0xD1, 0x83, 0x02], to: TILES_OF_A_VIEW };
pub(super) const FAR_TILES: Call = Call { at: 0x291_F81C, bytes: [0xE8, 0x2F, 0xD3, 0x8A, 0xFD], to: BOX_OF_A_VIEW };
pub(super) const ANY_WATER: Call = Call { at: 0x65_384D, bytes: [0xE8, 0x7E, 0xED, 0xFC, 0x01], to: WATER_OF_A_VIEW };
pub(super) const HALVES: [usize; 2] = [0x6F0, 0x6F4];

type Of = unsafe extern "system" fn(usize) -> usize;
type BoxOf = unsafe extern "system" fn(*mut Point, *mut Point, usize) -> usize;

pub(super) static WIDER: [Given; 3] = [const { Given::by(SWITCH) }; 3];

pub(super) fn asked(said: Option<&str>) -> Result<bool, String> {
    let Some(said) = said else { return Ok(false) };
    match said.trim().to_ascii_lowercase().as_str() {
        "" | "0" | "off" | "false" | "no" => Ok(false),
        "1" | "on" | "true" | "yes" => Ok(true),
        _ => Err(format!("{SWITCH}={said} is neither 1 nor 0")),
    }
}

pub(super) unsafe fn install(base: usize) {
    let calls = [
        (TILES, tiles_of_the_water as *const () as usize),
        (FAR_TILES, box_of_the_far_water as *const () as usize),
        (ANY_WATER, any_water as *const () as usize),
    ];
    let placed = unsafe { place(base, &calls) };
    let [first, others @ ..] = &WIDER;
    others.iter().for_each(|given| given.takes_after(&placed));
    first.as_placed(placed, "the water, its tiles and the far ones are looked for as far beyond the picture as the objects");
}

unsafe fn goes_as_far(view: usize, own: Lens, even: Lens) {
    let half = |lens: Lens| {
        let [left, right, up, down] = lens.edges();
        [0.5 * (left + right), 0.5 * (up + down)]
    };
    for (at, (own, even)) in HALVES.into_iter().zip(half(own).into_iter().zip(half(even))) {
        let half = (view + at) as *mut f32;
        unsafe { half.write((f64::from(half.read()) * (even / own).max(1.0)) as f32) };
    }
}

unsafe fn seen_through(view: usize, given: &Given) -> Option<View> {
    let Looks { own, wider, picture } = unsafe { given.looks(view) }?;
    let even = wider.even();
    let mut copy = unsafe { through(view, even) };
    let at = &raw mut copy as usize;
    unsafe { goes_as_far(at, own, even) };
    if let Some(eye) = picture.eye {
        unsafe { eye.moves_the_sides_of(at) };
    }
    Some(copy)
}

unsafe fn of_a_view(function: usize, view: usize, given: &Given) -> usize {
    let original: Of = unsafe { std::mem::transmute(TITLE.load(Acquire) + function) };
    let wider = unsafe { seen_through(view, given) };
    unsafe { original(wider.as_ref().map_or(view, |wider| &raw const *wider as usize)) }
}

pub(super) unsafe extern "system" fn tiles_of_the_water(view: usize) -> usize {
    unsafe { of_a_view(TILES_OF_A_VIEW, view, &WIDER[0]) }
}

pub(super) unsafe extern "system" fn any_water(view: usize) -> usize {
    unsafe { of_a_view(WATER_OF_A_VIEW, view, &WIDER[2]) }
}

pub(super) unsafe extern "system" fn box_of_the_far_water(least: *mut Point, most: *mut Point, view: usize) -> usize {
    let original: BoxOf = unsafe { std::mem::transmute(TITLE.load(Acquire) + BOX_OF_A_VIEW) };
    let Some(Looks { own, wider, picture }) = (unsafe { WIDER[1].looks(view) }) else {
        return unsafe { original(least, most, view) };
    };
    let mut copy = unsafe { copied(view) };
    let at = &raw mut copy as usize;
    unsafe { goes_as_far(at, own, wider.even()) };
    let given = unsafe { original(least, most, at) };
    let moves = picture.eye.map_or(0.0, |eye| eye.farthest()) as f32;
    for (corner, by) in [(least, -moves), (most, moves)] {
        let [x, y, z, w] = unsafe { corner.read_unaligned() };
        unsafe { corner.write_unaligned([x + by, y + by, z + by, w]) };
    }
    given
}

const _: () = assert!(HALVES[1] + 4 <= VIEW_LEN);
