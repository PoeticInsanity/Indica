// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod copies;
mod ending;
mod loads;
mod program;
mod turns;

use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use windows_sys::Win32::System::Diagnostics::Debug::CONTEXT;

use super::title_faults::{SCRIPT_VM, running_thread};
use super::unwind::{callers_of, diagnostic_read};
use copies::{Block, MARKS_AT, call_of_a_script};
use ending::Ending;
use loads::{LOADS, Load, misaligned};
use program::{Calls, Named, Position};
use turns::{Turn, Turns, Where};

const SWITCH: &str = "COROQ_SCRIPT_SKIP";
const MOST_LINES: u32 = 256;

const OPCODE_BYTES: usize = 2;

static IMAGE: AtomicUsize = AtomicUsize::new(0);
static SKIPS: AtomicBool = AtomicBool::new(true);
static PICTURES: OnceLock<fn() -> u64> = OnceLock::new();
static TURNS: Mutex<Turns> = Mutex::new(Turns::new());
static SKIP_LINES: AtomicU32 = AtomicU32::new(0);
static END_LINES: AtomicU32 = AtomicU32::new(0);
static SKIPPED: AtomicU64 = AtomicU64::new(0);
static ENDED: AtomicU64 = AtomicU64::new(0);
static LAST: AtomicU64 = AtomicU64::new(0);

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

pub(super) fn inside(context: &CONTEXT) -> Option<usize> {
    image_of(context.Rip as usize).filter(|_| SKIPS.load(Ordering::Relaxed))
}

pub(super) fn meant(context: &CONTEXT) -> Option<(usize, usize)> {
    misaligned(inside(context)?, context, &diagnostic_read)
}

fn past_a_load(
    base: usize,
    address: usize,
    context: &CONTEXT,
    read: &impl Fn(usize, &mut [u8]) -> bool,
) -> Option<(&'static Load, Where)> {
    let rva = (context.Rip as usize).checked_sub(base)?;
    let load = LOADS.iter().find(|load| load.reads_at() == rva)?;
    let thread = running_thread(&SCRIPT_VM, base, context.Rsp as usize, read)?;
    let nothing = load.found_nothing(address, thread, context, read)? && load.is_there(base, read);
    nothing.then(|| (load, place(thread, context)))
}

fn place(thread: usize, context: &CONTEXT) -> Where {
    Where { thread, instruction: (context.Rsi as usize).wrapping_sub(OPCODE_BYTES) }
}

fn now_us() -> u64 {
    static STARTED: OnceLock<Instant> = OnceLock::new();
    STARTED.get_or_init(Instant::now).elapsed().as_micros() as u64
}

fn turns<T>(with: impl FnOnce(&mut Turns, u64) -> T) -> T {
    with(&mut TURNS.lock().unwrap_or_else(PoisonError::into_inner), now_us())
}

fn told(times: u64, lines: &AtomicU32) -> bool {
    times.is_power_of_two() && lines.fetch_add(1, Ordering::Relaxed) < MOST_LINES
}

fn note(count: &AtomicU64, script: Option<Position>) {
    count.fetch_add(1, Ordering::Relaxed);
    LAST.store(script.map_or(0, Position::packed), Ordering::Relaxed);
}

pub(super) fn skip(base: usize, address: usize, context: &mut CONTEXT) -> bool {
    if !SKIPS.load(Ordering::Relaxed) {
        return false;
    }
    let Some((load, at)) = past_a_load(base, address, context, &diagnostic_read) else { return false };
    let goes_on = goes_on(base, address, at, context, "that script call");
    if goes_on {
        load.give_nothing(base, context);
    }
    goes_on
}

pub(super) fn copying(context: &CONTEXT) -> Option<(usize, CONTEXT)> {
    let base = IMAGE.load(Ordering::Acquire);
    if base == 0 || !SKIPS.load(Ordering::Relaxed) {
        return None;
    }
    let mut callers = callers_of(context);
    let mut script = callers.next()?;
    if script.Rip as usize == base + MARKS_AT {
        script = callers.next()?;
    }
    script.Rip = call_of_a_script(base, script.Rip as usize, &diagnostic_read)? as u64;
    let kept = CONTEXT { Rsi: script.R15, ..script };
    Some((base, if Position::of_the_fault(&kept, &diagnostic_read).is_some() { kept } else { script }))
}

pub(super) fn skip_a_copy(base: usize, address: usize, script: &mut CONTEXT) -> bool {
    let Some(thread) = running_thread(&SCRIPT_VM, base, script.Rsp as usize, &diagnostic_read) else { return false };
    let block = Block::from_nothing(base, address, thread, script, &diagnostic_read).filter(Block::is_writable);
    let Some(block) = block else { return false };
    let goes_on = goes_on(base, address, place(thread, script), script, "the run there");
    if goes_on {
        block.give_nothing(script);
    }
    goes_on
}

fn goes_on(base: usize, address: usize, at: Where, context: &CONTEXT, ends: &str) -> bool {
    let rva = context.Rip as usize - base;
    let script = Position::of_the_fault(context, &diagnostic_read);
    let pictures = PICTURES.get().map(|count| count());
    match turns(|turns, now| turns.take(at, pictures, now)) {
        Turn::Skip { times } => {
            note(&SKIPPED, script);
            if told(times, &SKIP_LINES) {
                tracing::warn!(
                    count = times,
                    "title fault: a script of the title's, program {}, read through an empty pointer (address \
                     {address:#x}) at title+{rva:#x}: it got 0, as the title's scripts do past the end of a list, and \
                     goes on ({SWITCH}=0 ends {ends} instead)",
                    Named(script)
                );
            }
            true
        }
        Turn::Loop { reads, us } => {
            tracing::warn!(
                reads,
                ms = us / 1_000,
                "title fault: a script of the title's, program {}, reads through an empty pointer at title+{rva:#x} \
                 again and again and does not come to its end: its calls end there, until a minute passes without one",
                Named(script)
            );
            false
        }
        Turn::End => false,
    }
}

pub(super) enum End {
    GivenBack,
    Left,
    Endless,
}

pub(super) fn end(base: usize, thread: usize, context: &mut CONTEXT) -> End {
    if !SKIPS.load(Ordering::Relaxed) {
        return End::Left;
    }
    if turns(|turns, now| turns.ends_without_a_pause(now)) {
        return End::Endless;
    }
    let ending = Ending::of(base, thread, context.Rsp as usize, &diagnostic_read);
    if ending.is_some_and(|ending| ending.give_back(base, context)) { End::GivenBack } else { End::Left }
}

pub(super) fn ended(thread: usize, context: &CONTEXT) -> Option<(u64, String)> {
    let script = Position::of_the_fault(context, &diagnostic_read);
    note(&ENDED, script);
    let times = turns(|turns, now| turns.ended(place(thread, context), now));
    told(times, &END_LINES).then(|| (times, Named(script).to_string()))
}

pub(crate) fn running(context: Option<&CONTEXT>, block: Option<usize>) -> Option<String> {
    let base = IMAGE.load(Ordering::Acquire);
    let calls = (base != 0).then(|| Calls::of(base, context, block, &diagnostic_read))??;
    Some(calls.to_string())
}

pub(crate) fn report_line(out: &mut String) {
    let [skipped, ended, last] = [&SKIPPED, &ENDED, &LAST].map(|count| count.load(Ordering::Relaxed));
    line_of(skipped, ended, last, out);
}

fn line_of(skipped: u64, ended: u64, last: u64, out: &mut String) {
    if skipped != 0 || ended != 0 {
        let last = Named((last != 0).then(|| Position::unpacked(last)));
        let _ = writeln!(
            out,
            "script faults: {skipped} reads through an empty pointer got 0, {ended} script calls ended, the last in \
             program {last}"
        );
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod title_tests;
