// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Diagnostics::Debug::{GetErrorMode, RtlCaptureContext, SEM_NOGPFAULTERRORBOX};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, GetProcessId};

use super::describe::Place;
use super::{AlignedContext, Stack};
use crate::detour::detour;
use crate::report::{self, Cause};

const SWITCH: &str = "COROQ_END_NAMED";
const FAILED: u32 = 0xC000_0000;
const FAST_FAIL: u32 = 0xC000_0409;
const FRAMES: usize = 16;
const STUB: usize = 8;
const STUB_STARTS: [u8; 4] = [0x4C, 0x8B, 0xD1, 0xB8];
const SYSTEM: [&str; 3] = ["ntdll.dll", "KERNELBASE.dll", "KERNEL32.DLL"];

type Terminates = unsafe extern "system" fn(HANDLE, u32) -> i32;

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static TELLING: AtomicBool = AtomicBool::new(false);

fn asked(switch: Option<&str>) -> bool {
    switch.is_some_and(|asked| asked.trim() == "1")
}

pub fn is_named() -> bool {
    asked(std::env::var(SWITCH).ok().as_deref())
}

pub(crate) fn install() {
    if !is_named() {
        return;
    }
    let placed = place().map_or_else(|why| format!("not placed: {why}"), |()| "placed".to_owned());
    let mode = unsafe { GetErrorMode() };
    let windows = if mode & SEM_NOGPFAULTERRORBOX == 0 { "on" } else { "off, as the program that started this one had it" };
    tracing::info!(
        "crash report: whoever asks Windows to end the process is named before it goes ({SWITCH}=1): {placed}; Windows' own \
         report of a stop is {windows} (error mode {mode:#x})"
    );
}

fn place() -> Result<(), String> {
    let system = unsafe { GetModuleHandleW(windows_sys::core::w!("ntdll.dll")) };
    let at = unsafe { GetProcAddress(system, windows_sys::core::s!("NtTerminateProcess")) };
    let at = at.ok_or("Windows does not name it")? as usize;
    let entry = unsafe { std::ptr::read_unaligned(at as *const [u8; STUB]) };
    if entry[..STUB_STARTS.len()] != STUB_STARTS || entry[6..] != [0, 0] {
        return Err(format!("another program has changed it: {entry:02x?}"));
    }
    unsafe { detour(at, &entry, &[], terminates as Terminates as usize, &ORIGINAL) }.map_err(|e| e.to_string())
}

fn is_this_process(process: HANDLE) -> bool {
    process.is_null()
        || process == unsafe { GetCurrentProcess() }
        || unsafe { GetProcessId(process) } == unsafe { GetCurrentProcessId() }
}

fn is_expected() -> bool {
    report::stopping().is_some() || report::ending().is_some() || super::heap_report::started()
}

unsafe extern "system" fn terminates(process: HANDLE, code: u32) -> i32 {
    if is_this_process(process) && !is_expected() && !TELLING.swap(true, Ordering::AcqRel) {
        tells(code, process.is_null());
    }
    let original: Terminates = unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    unsafe { original(process, code) }
}

fn is_of_the_system(place: &str) -> bool {
    place.split_once('+').is_some_and(|(module, _)| SYSTEM.iter().any(|system| system.eq_ignore_ascii_case(module)))
}

fn frames() -> Vec<usize> {
    let mut context = AlignedContext(unsafe { std::mem::zeroed() });
    unsafe { RtlCaptureContext(&mut context.0) };
    let walked = Stack::of_this_thread(&context.0).frames;
    walked.into_iter().take(FRAMES).map(|at| at as usize).collect()
}

fn asked_from() -> Vec<String> {
    let here = Place(terminates as Terminates as usize).to_string();
    let own = here.split('+').next().unwrap_or_default().to_owned();
    let places = frames().into_iter().map(|at| Place(at).to_string());
    let mut places: Vec<_> = places.skip_while(|place| place.starts_with(&own)).collect();
    let system = places.iter().take_while(|place| is_of_the_system(place)).count();
    if system < places.len() {
        places.drain(..system);
    }
    places
}

fn tells(code: u32, holds_windows_locks: bool) {
    let places = asked_from();
    let by = places.first().map_or("a place unknown", String::as_str);
    let id = unsafe { GetCurrentThreadId() };
    let line = format!("{by} ends the process with code {code:#010X} on thread {id}, through {}", places.join(" < "));
    if code < FAILED {
        super::note_the_end(&line);
        return;
    }
    coroq_base::last_state::ends_with(&["\nlast words: ", &line, "\n"]);
    super::note_the_end(&line);
    if holds_windows_locks {
        return;
    }
    let summary = format!("The game was ended at once by {by}, with code {code:#010X}.");
    report::stop(Cause::Crash, code, &summary, &line)
}

pub fn a_check_failed(from: usize) {
    if is_expected() || TELLING.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut places: Vec<_> = frames().into_iter().skip_while(|&at| at != from).map(|at| Place(at).to_string()).collect();
    if places.is_empty() {
        places.push(Place(from).to_string());
    }
    let by = places.get(1).unwrap_or(&places[0]);
    let id = unsafe { GetCurrentThreadId() };
    let through = places.join(" < ");
    let line = format!("{by} ends the process at once, a check of its own having failed, on thread {id}, through {through}");
    coroq_base::last_state::ends_with(&["\nlast words: ", &line, "\n"]);
    super::note_the_end(&line);
    let summary = format!("The game ended itself at {by}: a check of its own failed.");
    report::tell_before_the_end(FAST_FAIL, &summary, &line);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_is_named_unless_it_is_asked_for() {
        let all = [None, Some(""), Some("0"), Some("windows"), Some(" 1 ")].map(asked);
        assert_eq!(all, [false, false, false, false, true]);
    }

    #[test]
    fn the_first_place_out_of_windows_is_the_one_that_asked() {
        let places = ["ntdll.dll+0x1", "kernel32.dll+0x2", "KernelBase.dll+0x3", "a_driver.dll+0x4", "0x7ff0"];
        assert_eq!(places.map(is_of_the_system), [true, true, true, false, false]);
    }
}
