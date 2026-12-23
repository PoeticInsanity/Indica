// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod damage;
mod file;
mod modules;
#[cfg(test)]
mod tests;

use std::fmt::{self, Write};
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Wdk::System::Threading::{NtQueryInformationThread, ThreadNameInformation};
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, UNICODE_STRING};
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_POINTERS, EXCEPTION_RECORD};
use windows_sys::Win32::System::Memory::{MEM_IMAGE, MEMORY_BASIC_INFORMATION, VirtualQuery};
use windows_sys::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, GetCurrentThreadStackLimits};

use coroq_base::last_state;

use self::damage::Damage;
pub(super) use self::file::prepare;
use self::modules::image_name;
use super::{
    MAX_FRAMES,
    journal::SEH_LOG,
    unwind::{Walk, diagnostic_bytes},
};
use crate::report::{Cause, Utc, end_process_with, ending, exception_name, stopping, write_who};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetStdHandle(which: u32) -> HANDLE;
    fn WriteFile(file: HANDLE, bytes: *const u8, len: u32, written: *mut u32, overlapped: *mut std::ffi::c_void)
    -> i32;
}
const STD_ERROR_HANDLE: u32 = -12_i32 as u32;

const STACK_WORDS: usize = 32;
const NAME_UNITS: usize = 128;
const HEAPS: [&str; 9] = [
    "ntdll.dll",
    "kernelbase.dll",
    "kernel32.dll",
    "ucrtbase.dll",
    "ucrtbased.dll",
    "msvcrt.dll",
    "combase.dll",
    "oleaut32.dll",
    "vcruntime140.dll",
];

static REPORTED: AtomicBool = AtomicBool::new(false);

pub(super) fn started() -> bool {
    REPORTED.load(Ordering::Acquire)
}

struct Line {
    bytes: [u8; 256],
    len: usize,
}

impl Line {
    const fn new() -> Self {
        Self {
            bytes: [0; 256],
            len: 0,
        }
    }

    fn finish(&mut self) -> &[u8] {
        self.bytes[self.len] = b'\n';
        &self.bytes[..=self.len]
    }
}

impl std::fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let n = s.len().min(self.bytes.len() - 1 - self.len);
        self.bytes[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

fn write_all(handle: HANDLE, mut bytes: &[u8]) {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return;
    }
    while !bytes.is_empty() {
        let mut written = 0;
        let ok = unsafe {
            WriteFile(
                handle,
                bytes.as_ptr(),
                bytes.len().min(u32::MAX as usize) as u32,
                &mut written,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || written == 0 {
            return;
        }
        bytes = &bytes[(written as usize).min(bytes.len())..];
    }
}

fn image_base(address: usize) -> Option<usize> {
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let n = unsafe { VirtualQuery(address as *const _, &mut info, size_of_val(&info)) };
    (n != 0 && info.Type == MEM_IMAGE && !info.AllocationBase.is_null()).then_some(info.AllocationBase as usize)
}

struct Module {
    base: usize,
    name: [u16; NAME_UNITS],
    units: usize,
}

impl Module {
    fn of(address: usize) -> Option<Module> {
        let base = image_base(address)?;
        let mut name = [0; NAME_UNITS];
        let units = image_name(base, &mut name).filter(|&units| units > 0)?;
        Some(Module { base, name, units })
    }

    fn is(&self, name: &str) -> bool {
        let same = |(&unit, byte): (&u16, u8)| u8::try_from(unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(&byte));
        self.units == name.len() && self.name.iter().zip(name.bytes()).all(same)
    }

    fn starts_with(&self, name: &str) -> bool {
        self.units >= name.len() && self.name.iter().zip(name.bytes()).all(|(&unit, byte)| unit == u16::from(byte))
    }
}

impl fmt::Display for Module {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_units(f, &self.name[..self.units])
    }
}

fn write_units(out: &mut impl Write, units: &[u16]) -> fmt::Result {
    let shown = |c: Result<char, _>| c.ok().filter(|c| !c.is_control()).unwrap_or(char::REPLACEMENT_CHARACTER);
    char::decode_utf16(units.iter().copied()).try_for_each(|c| out.write_char(shown(c)))
}

struct Site(usize);

impl fmt::Display for Site {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match Module::of(self.0) {
            Some(module) => write!(f, "{module}+{:#x}", self.0.wrapping_sub(module.base)),
            None => write!(f, "{:#x}", self.0),
        }
    }
}

struct ThreadName;

impl fmt::Display for ThreadName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const HEAD: usize = size_of::<UNICODE_STRING>() / 8;
        let mut told = [0u64; HEAD + NAME_UNITS / 4];
        let bytes = size_of_val(&told) as u32;
        let status = unsafe {
            let told = told.as_mut_ptr().cast();
            NtQueryInformationThread(GetCurrentThread(), ThreadNameInformation, told, bytes, std::ptr::null_mut())
        };
        if status < 0 {
            return Ok(());
        }
        let units = (told[0] as u16 / 2).min(NAME_UNITS as u16);
        let name = unsafe { std::slice::from_raw_parts(told.as_ptr().add(HEAD).cast::<u16>(), usize::from(units)) };
        write_units(f, name)
    }
}

fn stack_word(rsp: usize, index: usize, low: usize, high: usize) -> Result<u64, &'static str> {
    let Some(at) = index
        .checked_mul(8)
        .and_then(|offset| rsp.checked_add(offset))
        .filter(|&at| at >= low && at.checked_add(8).is_some_and(|end| end <= high))
    else {
        return Err("off-stack");
    };
    diagnostic_bytes::<8>(at).map(u64::from_le_bytes).ok_or("unreadable")
}

fn write_core(handle: HANDLE, record: &EXCEPTION_RECORD, context: &CONTEXT, low: usize, high: usize) {
    let emit = |line: &mut Line| write_all(handle, line.finish());

    let mut line = Line::new();
    let _ = write!(
        line,
        "Coroq: unhandled exception {:#010x} at ",
        record.ExceptionCode as u32
    );
    let _ = write!(line, "{} (heap corruption)", Site(record.ExceptionAddress as usize));
    emit(&mut line);
    let mut line = Line::new();
    let _ = write!(line, "  thread {} \"{ThreadName}\"", unsafe { GetCurrentThreadId() });
    emit(&mut line);
    if let Some(damage) = Damage::told_by(record) {
        let mut line = Line::new();
        let _ = write!(line, "  damage: {damage}");
        emit(&mut line);
    }

    let count = (record.NumberParameters as usize).min(record.ExceptionInformation.len());
    if count > 0 {
        let mut line = Line::new();
        let _ = write!(line, "  parameters:");
        for p in &record.ExceptionInformation[..count] {
            let _ = write!(line, " {p:#x}");
        }
        emit(&mut line);
    }

    let mut line = Line::new();
    let _ = write!(
        line,
        "  rax {:#x} rbx {:#x} rcx {:#x} rdx {:#x} rsi {:#x} rdi {:#x} rsp {:#x} rbp {:#x}",
        context.Rax, context.Rbx, context.Rcx, context.Rdx, context.Rsi, context.Rdi, context.Rsp, context.Rbp
    );
    emit(&mut line);
    let mut line = Line::new();
    let _ = write!(
        line,
        "  r8 {:#x} r9 {:#x} r10 {:#x} r11 {:#x} r12 {:#x} r13 {:#x} r14 {:#x} r15 {:#x}",
        context.R8, context.R9, context.R10, context.R11, context.R12, context.R13, context.R14, context.R15
    );
    emit(&mut line);

    let rsp = context.Rsp as usize;
    for row in (0..STACK_WORDS).step_by(4) {
        let mut line = Line::new();
        let _ = write!(line, "  stack rsp+{:#04x}:", row * 8);
        for i in row..row + 4 {
            match stack_word(rsp, i, low, high) {
                Ok(word) => {
                    let _ = write!(line, " {word:#018x}");
                }
                Err(why) => {
                    let _ = write!(line, " {why}");
                }
            }
        }
        emit(&mut line);
    }
}

fn write_frames(handle: HANDLE, frames: &[u64], walk: &Walk) {
    for (index, &pc) in frames.iter().enumerate() {
        let mut line = Line::new();
        let _ = write!(line, "  #{index:<2} {}", Site(pc as usize));
        write_all(handle, line.finish());
    }
    if walk.end().whole() {
        return;
    }
    let mut line = Line::new();
    let _ = write!(line, "  {}", walk.end());
    write_all(handle, line.finish());
    for (at, pc) in walk.guesses() {
        let mut line = Line::new();
        let _ = write!(line, "  a guess, on the stack at {at:#x}: {}", Site(pc as usize));
        write_all(handle, line.finish());
    }
}

struct Finder<'a>(&'a [u64]);

impl fmt::Display for Finder<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut callers = self.0.iter().filter_map(|&pc| Module::of(pc as usize));
        let Some(module) = callers.find(|module| !HEAPS.iter().any(|heap| module.is(heap))) else { return Ok(()) };
        match () {
            () if module.starts_with("coroq-image-") => f.write_str(" found in the game's code"),
            () if image_base(report as *const () as usize) == Some(module.base) => f.write_str(" found in the engine"),
            () => write!(f, " found in {module}"),
        }
    }
}

fn write_report(
    out: &mut impl Write,
    record: &EXCEPTION_RECORD,
    context: &CONTEXT,
    (frames, walk): (&[u64], &Walk),
    now: &Utc,
) -> fmt::Result {
    let code = record.ExceptionCode as u32;
    write_who(Cause::Crash, code, now, out)?;
    write!(out, "summary: The game crashed: {}{}.", exception_name(code), Finder(frames))?;
    modules::sentence(out)?;
    write!(out, "\n\nthread: {} \"{ThreadName}\"\n", unsafe { GetCurrentThreadId() })?;
    modules::line(out)?;
    writeln!(out, "exception: 0x{code:08X} ({}) at {}", exception_name(code), Site(record.ExceptionAddress as usize))?;
    let damage = Damage::told_by(record);
    if let Some(damage) = &damage {
        writeln!(out, "  damage: {damage}")?;
    }
    let c = context;
    writeln!(
        out,
        "registers:\n  rip {:#x} rsp {:#x} rbp {:#x} rax {:#x} rbx {:#x} rcx {:#x} rdx {:#x} rsi {:#x} rdi {:#x}",
        c.Rip, c.Rsp, c.Rbp, c.Rax, c.Rbx, c.Rcx, c.Rdx, c.Rsi, c.Rdi
    )?;
    writeln!(
        out,
        "  r8 {:#x} r9 {:#x} r10 {:#x} r11 {:#x} r12 {:#x} r13 {:#x} r14 {:#x} r15 {:#x} eflags {:#x}",
        c.R8, c.R9, c.R10, c.R11, c.R12, c.R13, c.R14, c.R15, c.EFlags
    )?;
    out.write_str("backtrace:\n")?;
    for (index, &pc) in frames.iter().enumerate() {
        writeln!(out, "  #{index:<2} {}", Site(pc as usize))?;
    }
    if !walk.end().whole() {
        writeln!(out, "  {}", walk.end())?;
        for (at, pc) in walk.guesses() {
            writeln!(out, "  a guess, on the stack at {at:#x}: {}", Site(pc as usize))?;
        }
    }
    if let Some(damage) = &damage {
        out.write_str("\nmemory around the block, words that read as text left out:\n")?;
        damage.write_around(out)?;
    }
    if let Some(state) = last_state::read_here(&mut [0; last_state::TEXT_BYTES]) {
        out.write_str("\nengine state: as the engine left it:\n")?;
        state.lines().try_for_each(|line| writeln!(out, "  {line}"))?;
    }
    out.write_str(
        "\nWritten as the damage was found, without the heap: no minidump, and engine.log holds what came before.\n",
    )
}

pub(super) unsafe fn report(info: *const EXCEPTION_POINTERS) {
    if REPORTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &*(*info).ContextRecord) };
    let stderr = unsafe { GetStdHandle(STD_ERROR_HANDLE) };
    let log = SEH_LOG.get().map_or(std::ptr::null_mut(), |file| file.as_raw_handle());
    let has_log = !log.is_null() && log != INVALID_HANDLE_VALUE;
    let (mut low, mut high) = (0, 0);
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };

    let mut line = Line::new();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let _ = write!(line, "unix time {now}, process {}", std::process::id());
    write_all(log, line.finish());
    write_core(log, record, context, low, high);
    if !has_log {
        write_core(stderr, record, context, low, high);
    }

    let mut pcs = [0u64; MAX_FRAMES];
    let mut count = 0;
    let mut walk = Walk::new(*context, low, high);
    for pc in &mut walk {
        pcs[count] = pc;
        count += 1;
    }
    write_frames(log, &pcs[..count], &walk);
    if let Some(code) = ending().filter(|_| file::prepared()) {
        let mut line = Line::new();
        let _ = write!(line, "  found as the process was ending, its work done: it ends at once with code {code:#x}");
        write_all(log, line.finish());
        end_process_with(code);
    }
    if stopping().is_none() {
        let now = Utc::now();
        if let Some(mut file) = file::create(&now) {
            let _ = write_report(&mut file, record, context, (&pcs[..count], &walk), &now);
        }
    }

    if has_log {
        write_core(stderr, record, context, low, high);
    }
    write_frames(stderr, &pcs[..count], &walk);
}
