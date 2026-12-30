// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::{__cpuid, __m256i, _mm_sfence, _mm256_setzero_si256, _mm256_store_si256};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use coroq_hle::diag::turns::Turns;

use super::check_title_code;

#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_CONSOLE_CLEARS";
const CLEAR: usize = 0x04e8_aa10;
const CLEAR_LEN: usize = 0x1b1;
const CLEAR_BLAKE3: &str = "d256ba310936f969e073b5f10c55e7207b5b294ff019b84640c5e220220c0c72";
const ENTRY: [u8; 11] = [0x48, 0x8d, 0x41, 0x40, 0x4c, 0x8d, 0x91, 0xc0, 0x39, 0x00, 0x00];

const LINE: usize = 0x40;
const LINES: usize = 464;
const FIRST: usize = 0x40;
const LATE: [usize; 2] = [0xda40, 0xdac0];
const NOTHING_SET: usize = 0x20;
const NONE_YET: u64 = 0xff_ffff_ffff;

const TIMED_ONE_IN: u32 = 16;
const TOLD_EVERY: u64 = 1 << 18;

type Clear = unsafe extern "win64" fn(*mut u8) -> u64;

static TITLE: AtomicUsize = AtomicUsize::new(0);
static ON: Turns = Turns::of(SWITCH);
static TIMED: [[AtomicU64; 2]; 2] = [const { [const { AtomicU64::new(0) }; 2] }; 2];

unsafe fn clear_as_a_string(first: *mut u8) {
    unsafe {
        std::arch::asm!(
            "rep stosb",
            inout("rcx") LINES * LINE => _,
            inout("rdi") first => _,
            in("al") 0u8,
            options(nostack, preserves_flags)
        );
    }
}

#[target_feature(enable = "avx")]
unsafe fn clear_by_halves_of_lines(first: *mut u8) {
    let nothing = _mm256_setzero_si256();
    for half in 0..2 * LINES {
        unsafe { _mm256_store_si256(first.cast::<__m256i>().add(half), nothing) };
    }
}

unsafe fn by_stores(context: *mut u8, strings_are_fast: bool) -> u64 {
    unsafe {
        let first = context.add(FIRST).map_addr(|at| at & !(LINE - 1));
        if strings_are_fast {
            clear_as_a_string(first)
        } else {
            clear_by_halves_of_lines(first)
        }
        for at in LATE {
            context.add(at).cast::<[u64; 4]>().write([0; 4]);
        }
        _mm_sfence();
        context.add(NOTHING_SET).cast::<u64>().write(NONE_YET);
    }
    NONE_YET
}

fn its_turn_to_be_timed() -> bool {
    thread_local!(static SEEN: Cell<u32> = const { Cell::new(0) });
    let seen = SEEN.get().wrapping_add(1);
    SEEN.set(seen);
    seen % TIMED_ONE_IN == 0
}

unsafe extern "win64" fn clear(context: *mut u8) -> u64 {
    let stores = ON.on();
    let title: Clear = unsafe { std::mem::transmute(TITLE.load(Relaxed)) };
    let run = || unsafe { if stores { by_stores(context, is_x86_feature_detected!("ermsb")) } else { title(context) } };
    if !its_turn_to_be_timed() {
        return run();
    }
    let began = Instant::now();
    let returned = run();
    let took = began.elapsed().as_nanos() as u64;
    let [times, total] = &TIMED[usize::from(stores)];
    total.fetch_add(took, Relaxed);
    let times = times.fetch_add(1, Relaxed) + 1;
    if stores && times % (TOLD_EVERY / u64::from(TIMED_ONE_IN)) == 0 {
        tell();
    }
    returned
}

fn tell() {
    let [title, ours] = TIMED.each_ref().map(|[times, total]| (times.load(Relaxed), total.load(Relaxed)));
    let each = |(times, total): (u64, u64)| total / times.max(1);
    tracing::info!(
        "command contexts: {} cleared with plain stores, {} ns each; {} with the title's instruction, {} ns each \
         ({SWITCH}, one in {TIMED_ONE_IN} timed)",
        ours.0 * u64::from(TIMED_ONE_IN),
        each(ours),
        title.0 * u64::from(TIMED_ONE_IN),
        each(title),
    );
}

fn has_the_instruction() -> bool {
    __cpuid(0x8000_0000).eax >= 0x8000_0008 && __cpuid(0x8000_0008).ebx & 1 != 0
}

fn asked(value: Option<&str>) -> bool {
    match value.map(str::trim) {
        Some("stores") => true,
        None | Some("" | "0" | "title") => false,
        Some(other) => {
            tracing::warn!("{SWITCH}={other}: neither stores nor title; the title's own instruction it is");
            false
        }
    }
}

pub(super) fn wanted() -> bool {
    asked(std::env::var(SWITCH).ok().as_deref()) || ON.takes_turns()
}

fn place(base: usize, info: &coroq_image::Image) -> Result<(), String> {
    check_title_code(base, info, CLEAR, CLEAR_LEN, CLEAR_BLAKE3)?;
    unsafe { coroq_loader::detour(base + CLEAR, &ENTRY, &[], clear as *const () as usize, &TITLE) }
        .map_err(|e| e.to_string())
}

pub(super) fn install(base: usize, info: &coroq_image::Image) {
    if !has_the_instruction() || !is_x86_feature_detected!("avx") {
        tracing::info!(
            "command contexts: this processor lacks the title's instruction, already written again as stores"
        );
        return;
    }
    match place(base, info) {
        Ok(()) => tracing::info!(
            "command contexts: cleared with plain stores, which leave them in the cache ({SWITCH}=stores)"
        ),
        Err(e) => tracing::warn!("command contexts: cleared by the title's own instruction: {e}"),
    }
}
