// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use crate::hooks::asset_requests::larger_when_farther;
use crate::hooks::title_has;

const SWITCH: &str = "COROQ_SMALL_CONSTANTS_ROOM";

const ROOM: usize = 0x77A_EB18;
const READS_THE_SIZE: (usize, [u8; 3]) = (0xCC_8205, [0x8B, 0x69, 0x1C]);
const TURNS_IT_INTO_BYTES: (usize, [u8; 3]) = (0xCC_821C, [0xC1, 0xE7, 0x0A]);
const COUNTS_THE_PIECES: (usize, [u8; 10]) = (0xCC_8222, [0x48, 0xB9, 1, 0, 0, 0, 2, 0, 0, 0]);
const READS_THE_ROOM: (usize, [u8; 10]) = (0xCC_84F6, [0x48, 0x3B, 0x0D, 0x1B, 0x66, 0xAE, 0x06, 0x76, 0x01, 0xCC]);

const CONSTANTS: usize = 7;
const RECORD: u64 = 48;
const LINE: u64 = 128;
const STEP_KB: u64 = 3 * 64;
const LEAST_KB: u32 = 1024;

pub(super) type Settings = [u32; 8];

struct Asked {
    kb: Option<u32>,
    distance: f64,
}

static ASKED: OnceLock<Asked> = OnceLock::new();

pub(super) fn larger(settings: Settings, room: u64) -> u32 {
    let [_, _, _, _, one_piece, two_pieces, records, constants] = settings.map(u64::from);
    let taken = ((one_piece + 2 * two_pieces + constants) << 10) + RECORD * (records + 1) + LINE;
    let left = room.saturating_sub(taken) >> 10;
    (constants + left - left % STEP_KB) as u32
}

fn asked_kb(value: Option<&str>) -> Option<u32> {
    value.and_then(|value| value.trim().parse().ok()).filter(|&kb| kb >= LEAST_KB)
}

pub(super) unsafe fn enlarge(base: usize, settings: usize, kb: Option<u32>) -> [u32; 2] {
    unsafe {
        let asked = (settings as *const Settings).read_unaligned();
        let most = larger(asked, ((base + ROOM) as *const u64).read_unaligned());
        let new = kb.map_or(most, |kb| most.min(kb - kb % STEP_KB as u32));
        ((settings + 4 * CONSTANTS) as *mut u32).write_unaligned(new);
        [asked[CONSTANTS], new]
    }
}

pub(crate) fn grow(base: usize, settings: usize) {
    let Some(asked) = ASKED.get() else { return };
    match unsafe { enlarge(base, settings, asked.kb) } {
        [old, new] if asked.kb.is_some() => {
            tracing::warn!("small constants: the title's heap has {new} KB instead of {old} ({SWITCH})")
        }
        [old, new] if new > old => tracing::info!(
            distance = asked.distance,
            "small constants: the title's heap made larger, {old} -> {new} KB, in what its block leaves unused, for the world is \
             asked for farther than on the console ({SWITCH}=0: the title's size, =1: larger at any distance)"
        ),
        [old, _] => tracing::warn!("small constants: the title's heap keeps its {old} KB: its block has no room left ({SWITCH})"),
    }
}

pub(super) fn install(base: usize) {
    let (value, farther) = (std::env::var(SWITCH).ok(), coroq_hle::settings::world_asked_farther());
    if !larger_when_farther(value.as_deref(), farther.is_some()) && asked_kb(value.as_deref()).is_none() {
        return;
    }
    let known: [(usize, &[u8]); 4] = [
        (READS_THE_SIZE.0, &READS_THE_SIZE.1),
        (TURNS_IT_INTO_BYTES.0, &TURNS_IT_INTO_BYTES.1),
        (COUNTS_THE_PIECES.0, &COUNTS_THE_PIECES.1),
        (READS_THE_ROOM.0, &READS_THE_ROOM.1),
    ];
    match unsafe { title_has(base, &known) } {
        Ok(()) => {
            let _ = ASKED.set(Asked { kb: asked_kb(value.as_deref()), distance: farther.unwrap_or(1.0) });
        }
        Err(why) => tracing::warn!("small constants: the title's heap keeps its size: {why} ({SWITCH})"),
    }
}

#[cfg(test)]
mod tests;
