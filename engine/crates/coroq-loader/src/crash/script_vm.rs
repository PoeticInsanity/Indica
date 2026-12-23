// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod turns;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use windows_sys::Win32::System::Diagnostics::Debug::CONTEXT;

use super::title_faults::{SCRIPT_VM, code_holds, running_thread, word};
use super::unwind::diagnostic_read;
use turns::{Turn, Turns, Where};

const SWITCH: &str = "COROQ_SCRIPT_SKIP";
const MOST_LINES: u32 = 256;

const READ_AT: usize = 8;
const JUMP_BYTES: usize = 5;
const OPCODE_BYTES: usize = 2;
const LOADS: [(usize, &[u8]); 6] = [
    (0x3de440a, &[0x49, 0x8b, 0x4d, 0x00, 0x48, 0x8b, 0x51, 0xf8, 0x0f, 0xbe, 0x12, 0xe9, 0xc8, 0x39, 0x00, 0x00]),
    (0x3de45d0, &[0x49, 0x8b, 0x4d, 0x00, 0x48, 0x8b, 0x51, 0xf8, 0x0f, 0xb6, 0x12, 0xe9, 0x02, 0x38, 0x00, 0x00]),
    (0x3de4754, &[0x49, 0x8b, 0x4d, 0x00, 0x48, 0x8b, 0x51, 0xf8, 0x0f, 0xbf, 0x12, 0xe9, 0x7e, 0x36, 0x00, 0x00]),
    (0x3de4adf, &[0x49, 0x8b, 0x4d, 0x00, 0x48, 0x8b, 0x51, 0xf8, 0x0f, 0xb7, 0x12, 0xe9, 0xf3, 0x32, 0x00, 0x00]),
    (0x3de5028, &[0x49, 0x8b, 0x4d, 0x00, 0x48, 0x8b, 0x51, 0xf8, 0x8b, 0x12, 0xe9, 0xab, 0x2d, 0x00, 0x00]),
    (0x3de554b, &[0x49, 0x8b, 0x4d, 0x00, 0x48, 0x8b, 0x51, 0xf8, 0x48, 0x8b, 0x12, 0xe9, 0xd0, 0x2d, 0x00, 0x00]),
];
const STORES: [(usize, &[u8]); 3] = [
    (0x3de7de2, &[0x89, 0x51, 0xf8, 0xe9, 0x3b, 0x18, 0x00, 0x00]),
    (0x3de832b, &[0x48, 0x89, 0x51, 0xf8, 0xe9, 0xf1, 0x12, 0x00, 0x00]),
    (0x3de9625, &[0xc5, 0xfa, 0x7e, 0x46, 0x02, 0x4c, 0x8d, 0x7e, 0x02, 0xe9, 0x18, 0x90, 0xff, 0xff]),
];

static IMAGE: AtomicUsize = AtomicUsize::new(0);
static SKIPS: AtomicBool = AtomicBool::new(true);
static PICTURES: OnceLock<fn() -> u64> = OnceLock::new();
static TURNS: Mutex<Turns> = Mutex::new(Turns::new());
static LINES: AtomicU32 = AtomicU32::new(0);

pub(crate) fn register(base: usize, hash: &blake3::Hash) {
    IMAGE.store(crate::report::assertions::selected(base, hash, None), Ordering::Release);
}

pub(crate) fn forget(base: usize) {
    let _ = IMAGE.compare_exchange(base, 0, Ordering::AcqRel, Ordering::Acquire);
}

pub fn count_pictures_with(count: fn() -> u64) {
    let _ = PICTURES.set(count);
}

pub(super) fn read_switch() {
    SKIPS.store(skips(std::env::var(SWITCH).ok().as_deref()), Ordering::Relaxed);
}

fn skips(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(super) fn image_of(rip: usize) -> Option<usize> {
    let base = IMAGE.load(Ordering::Acquire);
    (base != 0 && SCRIPT_VM.body.contains(&rip.checked_sub(base)?)).then_some(base)
}

struct Passed {
    at: Where,
    resume: usize,
}

fn past_a_load(
    base: usize,
    address: usize,
    context: &CONTEXT,
    read: &impl Fn(usize, &mut [u8]) -> bool,
) -> Option<Passed> {
    let rva = (context.Rip as usize).checked_sub(base)?;
    let load = LOADS.iter().find(|(start, _)| start + READ_AT == rva)?;
    let thread = running_thread(&SCRIPT_VM, base, context.Rsp as usize, read)?;
    let stack = thread.checked_add(SCRIPT_VM.stack_field)?;
    let (top, pointer) = (context.Rcx as usize, context.Rdx as usize);
    let its_own = pointer == address
        && context.R13 as usize == stack
        && word(stack, read)? == top
        && word(top.checked_sub(8)?, read)? == pointer
        && code_holds(base, std::slice::from_ref(load), read)
        && code_holds(base, &STORES, read);
    its_own.then(|| Passed {
        at: Where { thread, instruction: (context.Rsi as usize).wrapping_sub(OPCODE_BYTES) },
        resume: base + load.0 + load.1.len() - JUMP_BYTES,
    })
}

fn now_us() -> u64 {
    static STARTED: OnceLock<Instant> = OnceLock::new();
    STARTED.get_or_init(Instant::now).elapsed().as_micros() as u64
}

fn told(times: u64) -> bool {
    times.is_power_of_two() && LINES.fetch_add(1, Ordering::Relaxed) < MOST_LINES
}

pub(super) fn skip(base: usize, address: usize, context: &mut CONTEXT) -> bool {
    if !SKIPS.load(Ordering::Relaxed) {
        return false;
    }
    let Some(passed) = past_a_load(base, address, context, &diagnostic_read) else { return false };
    let rva = context.Rip as usize - base;
    let pictures = PICTURES.get().map(|count| count());
    let turn = TURNS.lock().unwrap_or_else(PoisonError::into_inner).take(passed.at, pictures, now_us());
    match turn {
        Turn::Skip { times } => {
            context.Rdx = 0;
            context.Rip = passed.resume as u64;
            if told(times) {
                tracing::warn!(
                    count = times,
                    "title fault: a script of the title's read through an empty pointer (address {address:#x}) at \
                     title+{rva:#x}: it got 0, as the title's scripts do past the end of a list, and goes on \
                     ({SWITCH}=0 ends that script call instead)"
                );
            }
            true
        }
        Turn::Loop { reads, us } => {
            tracing::warn!(
                reads,
                ms = us / 1_000,
                "title fault: that script of the title's reads through an empty pointer at title+{rva:#x} again and \
                 again and does not come to its end: its calls end there, until a minute passes without one"
            );
            false
        }
        Turn::End => false,
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod title_tests;
