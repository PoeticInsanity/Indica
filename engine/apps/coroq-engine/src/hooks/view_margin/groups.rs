// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering::Acquire, Ordering::Relaxed};

use super::given::{Given, place};
use super::{Call, TITLE, through};

pub(super) const SWITCH: &str = "COROQ_VIEW_MARGIN_GROUPS";

const VOLUME_OF_A_VIEW: usize = 0xA1_C600;
const LEVELS_OF_A_GROUP: usize = 0x517_3F60;
pub(super) const VOLUME: Call = Call { at: 0x1FA_7966, bytes: [0xE8, 0x95, 0x4C, 0xA7, 0xFE], to: VOLUME_OF_A_VIEW };
pub(super) const LEVELS: [Call; 3] = [
    Call { at: 0xD3_4EE3, bytes: [0xE8, 0x78, 0xF0, 0x43, 0x04], to: LEVELS_OF_A_GROUP },
    Call { at: 0xDE_1E4B, bytes: [0xE8, 0x10, 0x21, 0x39, 0x04], to: LEVELS_OF_A_GROUP },
    Call { at: 0xDE_1ED9, bytes: [0xE8, 0x82, 0x20, 0x39, 0x04], to: LEVELS_OF_A_GROUP },
];

type VolumeOf = unsafe extern "system" fn(usize, usize) -> usize;
type LevelsOf = unsafe extern "system" fn(usize, *mut [u8; 2], u32, usize, usize, usize) -> usize;

pub(super) static WIDER: Given = Given::by(SWITCH);
pub(super) static AS_NEAR: Given = Given::by(SWITCH);
static GROUPS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Asked {
    Volume,
    Bits,
}

pub(super) fn asked(said: Option<&str>) -> Result<Option<Asked>, String> {
    let Some(said) = said else { return Ok(None) };
    match said.trim().to_ascii_lowercase().as_str() {
        "" | "0" | "off" | "false" | "no" => Ok(None),
        "1" | "on" | "true" | "yes" => Ok(Some(Asked::Volume)),
        "bits" => Ok(Some(Asked::Bits)),
        _ => Err(format!("{SWITCH}={said} is neither 1, nor bits, nor 0")),
    }
}

pub(super) unsafe fn install(base: usize, asked: Asked) {
    match asked {
        Asked::Volume => WIDER.as_placed(
            unsafe { place(base, &[(VOLUME, volume_of_the_groups as *const () as usize)]) },
            "the groups of objects are looked for as far beyond the picture as the objects themselves",
        ),
        Asked::Bits => AS_NEAR.as_placed(
            unsafe { place(base, &LEVELS.map(|call| (call, levels_of_a_group as *const () as usize))) },
            "the groups of objects near enough keep all their levels, wherever they stand, for a trial",
        ),
    }
}

pub(super) unsafe extern "system" fn volume_of_the_groups(volume: usize, view: usize) -> usize {
    let original: VolumeOf = unsafe { std::mem::transmute(TITLE.load(Acquire) + VOLUME_OF_A_VIEW) };
    let wider = unsafe { WIDER.looks(view) }.map(|looks| {
        let mut wider = unsafe { through(view, looks.wider) };
        if let Some(eye) = looks.picture.eye {
            unsafe { eye.steps_back_in(&raw mut wider as usize) };
        }
        wider
    });
    unsafe { original(volume, wider.as_ref().map_or(view, |wider| &raw const *wider as usize)) }
}

pub(super) unsafe extern "system" fn levels_of_a_group(
    grid: usize, near_and_seen: *mut [u8; 2], levels: u32, eye: usize, one: usize, other: usize,
) -> usize {
    let original: LevelsOf = unsafe { std::mem::transmute(TITLE.load(Acquire) + LEVELS_OF_A_GROUP) };
    let given = unsafe { original(grid, near_and_seen, levels, eye, one, other) };
    if AS_NEAR.is_on() {
        let [near, seen] = unsafe { near_and_seen.read() };
        let kept = with_its_levels(near, seen, levels);
        unsafe { near_and_seen.write([near, kept]) };
        GROUPS[0].fetch_add(1, Relaxed);
        GROUPS[1].fetch_add(u64::from(kept != seen), Relaxed);
    }
    given
}

pub(super) fn with_its_levels(near: u8, seen: u8, levels: u32) -> u8 {
    let last = levels.checked_sub(1).and_then(|last| 1u8.checked_shl(last)).unwrap_or(0);
    seen | near | last
}

pub(super) struct Since;

impl fmt::Display for Since {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if AS_NEAR.is_asked() {
            let [groups, more] = GROUPS.each_ref().map(|count| count.swap(0, Relaxed));
            return write!(f, "{more} of {groups} given levels they had only for being near");
        }
        if WIDER.is_asked() { WIDER.since_the_last_line().fmt(f) } else { f.write_str("as before") }
    }
}
