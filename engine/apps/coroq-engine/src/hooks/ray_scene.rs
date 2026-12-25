// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{
    AtomicBool, AtomicU64, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

use coroq_hle::diag::turns::Turns;
use coroq_hle::structures::title_structures_unused;

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_RT_ABSENT_SCENE";

const PREPARES: usize = 0x16E_F290;
const PREPARED: (usize, [u8; 5]) = (0x93_CD9C, [0xE8, 0xEF, 0x24, 0xDB, 0x00]);
const IN_FULL_OR_AT_REST: (usize, [u8; 8]) = (0x16E_F2FD, [0x84, 0xC9, 0x0F, 0x84, 0xCF, 0x28, 0x00, 0x00]);
const HAS_ITS_OWN_QUEUE: usize = 0x1F9_1A00;
const ASKED: (usize, [u8; 5]) = (0x325_EDD8, [0xE8, 0x23, 0x2C, 0xD3, 0xFE]);

static ON: Turns = Turns::of(SWITCH);
static UNUSED: OnceLock<fn() -> bool> = OnceLock::new();
static PREPARES_AT: AtomicUsize = AtomicUsize::new(0);
static HAS_ITS_OWN_QUEUE_AT: AtomicUsize = AtomicUsize::new(0);
static AT_REST: AtomicBool = AtomicBool::new(false);
static PICTURES: AtomicU64 = AtomicU64::new(0);
static RESTED: AtomicU64 = AtomicU64::new(0);

extern "system" fn has_its_own_queue() -> u8 {
    let rests = UNUSED.get().is_some_and(|unused| unused()) && ON.on();
    AT_REST.store(rests, Relaxed);
    if rests {
        return 0;
    }
    let title: extern "system" fn() -> u8 = unsafe { std::mem::transmute(HAS_ITS_OWN_QUEUE_AT.load(Acquire)) };
    title()
}

extern "system" fn prepare(in_full: u8) {
    let rests = AT_REST.load(Relaxed);
    if in_full != 0 {
        count(rests);
    }
    let title: extern "system" fn(u8) = unsafe { std::mem::transmute(PREPARES_AT.load(Acquire)) };
    title(if rests { 0 } else { in_full });
}

fn count(rests: bool) {
    let pictures = PICTURES.fetch_add(1, Relaxed) + 1;
    let rested = RESTED.fetch_add(u64::from(rests), Relaxed) + u64::from(rests);
    if rested > 0 && pictures.is_power_of_two() {
        tracing::info!("ray scene: not prepared in {rested} of the {pictures} pictures so far, as no ray reads it ({SWITCH})");
    }
}

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| ["0", "off", "false", "no"].iter().any(|off| v.trim().eq_ignore_ascii_case(off)))
}

unsafe fn place(base: usize, unused: fn() -> bool) -> Result<(), String> {
    let known: [(usize, &[u8]); 3] =
        [(PREPARED.0, &PREPARED.1), (ASKED.0, &ASKED.1), (IN_FULL_OR_AT_REST.0, &IN_FULL_OR_AT_REST.1)];
    unsafe { title_has(base, &known)? };
    let _ = UNUSED.set(unused);
    PREPARES_AT.store(base + PREPARES, Release);
    HAS_ITS_OWN_QUEUE_AT.store(base + HAS_ITS_OWN_QUEUE, Release);
    let to = |(at, call): (usize, [u8; 5]), hook: usize| {
        unsafe { coroq_loader::call_site(base + at, &call, hook) }.map_err(|e| format!("title+{at:#x}: {e}"))
    };
    to(PREPARED, prepare as *const () as usize)?;
    to(ASKED, has_its_own_queue as *const () as usize)
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const AS_BEFORE: &str = "the title prepares its scene for ray tracing in every picture, read or not";
    if !wanted(std::env::var(SWITCH).ok().as_deref()) {
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("ray scene: not known for this build: {AS_BEFORE}");
        return;
    }
    match unsafe { place(base, title_structures_unused) } {
        Ok(()) => tracing::info!(
            "ray scene: while ray tracing is off, the title's task that prepares its scene for the rays rests, in the form the \
             title has for its menus ({SWITCH}=0: it works in every picture)"
        ),
        Err(why) => tracing::warn!("ray scene: {why}: {AS_BEFORE}"),
    }
}

#[cfg(test)]
mod tests;
