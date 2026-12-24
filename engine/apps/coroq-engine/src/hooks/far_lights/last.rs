// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{
    AtomicU64, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

use coroq_hle::diag::turns::Turns;

use super::{IMAGE, title_has};

#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_FAR_LIGHTS_LAST";

const ADD: usize = 0x4E6_A930;
const ADD_BYTES: [u8; 14] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x20];
const CALLS: [(usize, [u8; 5]); 2] =
    [(0x3D9_65C0, [0xE8, 0x6B, 0x43, 0x0D, 0x01]), (0x3D9_6630, [0xE8, 0xFB, 0x42, 0x0D, 0x01])];

const AS_THE_GRAPH: u32 = 7;
const LEVEL_OF_THE_GRAPH: u32 = 5;
const LAST: u32 = LEVEL_OF_THE_GRAPH - 1;

type Add = unsafe extern "win64" fn(usize, u32, u32, usize);

static BASE: AtomicUsize = AtomicUsize::new(0);
static TURNS: Turns = Turns::of(SWITCH);
static PIECES: AtomicU64 = AtomicU64::new(0);

unsafe extern "win64" fn add_a_piece(group: usize, piece: u32, level: u32, list: usize) {
    let add: Add = unsafe { std::mem::transmute(BASE.load(Acquire) + ADD) };
    let last = level == AS_THE_GRAPH && TURNS.on();
    unsafe { add(group, piece, if last { LAST } else { level }, list) };
    if last {
        let pieces = PIECES.fetch_add(1, Relaxed) + 1;
        if pieces.is_power_of_two() && pieces.trailing_zeros() % 4 == 2 {
            tracing::info!("far lights: {pieces} pieces put after the other tasks of the update ({SWITCH})");
        }
    }
}

fn requested(value: Option<&str>) -> bool {
    matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("1" | "on" | "true" | "yes"))
}

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe {
        title_has(base, &[(ADD, &ADD_BYTES), (CALLS[0].0, &CALLS[0].1), (CALLS[1].0, &CALLS[1].1)])?;
        BASE.store(base, Release);
        for (rva, bytes) in &CALLS {
            coroq_loader::call_site(base + rva, bytes, add_a_piece as *const () as usize).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub(super) fn install(blake3_hex: &str, base: usize) {
    const AS_BEFORE: &str = "their pieces take their turn among the tasks of the update, as the title has it";
    if !requested(std::env::var(SWITCH).ok().as_deref()) || !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::info!("far lights: {AS_BEFORE} ({SWITCH}=1: after them)");
        return;
    }
    match unsafe { place(base) } {
        Ok(()) => tracing::info!("far lights: their pieces go after the other tasks of the update ({SWITCH})"),
        Err(e) => tracing::warn!("far lights: the order of their pieces is not changed: {e}; {AS_BEFORE}"),
    }
}
