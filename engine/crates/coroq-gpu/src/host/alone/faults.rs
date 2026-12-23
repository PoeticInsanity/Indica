// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write;
use std::sync::Once;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, HMODULE, NTSTATUS};
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, CONTEXT, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, ReadProcessMemory,
};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_FREE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
    PAGE_EXECUTE_WRITECOPY, VirtualQuery,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const KEPT: usize = 4;
const REGISTERS: [&str; 16] =
    ["rax", "rbx", "rcx", "rdx", "rsi", "rdi", "rbp", "rsp", "r8", "r9", "r10", "r11", "r12", "r13", "r14", "r15"];
const STACK: usize = 256;
const CODE: usize = 8;
const CODE_BEFORE: u64 = 24;
const OF_CODE: usize = 4 + REGISTERS.len();
const OF_STACK: usize = OF_CODE + CODE;
const WORDS: usize = OF_STACK + STACK;
const CALLS_TOLD: usize = 24;

static COUNT: AtomicUsize = AtomicUsize::new(0);
static SEEN: [[AtomicU64; WORDS]; KEPT] = [const { [const { AtomicU64::new(0) }; WORDS] }; KEPT];

fn registers(c: &CONTEXT) -> [u64; REGISTERS.len()] {
    [
        c.Rax, c.Rbx, c.Rcx, c.Rdx, c.Rsi, c.Rdi, c.Rbp, c.Rsp, c.R8, c.R9, c.R10, c.R11, c.R12, c.R13, c.R14, c.R15,
    ]
}

fn words_at<const N: usize>(at: u64) -> [u64; N] {
    let mut words = [0; N];
    let mut read = 0;
    unsafe { ReadProcessMemory(GetCurrentProcess(), at as usize as *const _, words.as_mut_ptr().cast(), size_of_val(&words), &raw mut read) };
    words
}

unsafe extern "system" fn on_fault(info: *mut EXCEPTION_POINTERS) -> i32 {
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &*(*info).ContextRecord) };
    let code = record.ExceptionCode as u32;
    if code >> 28 == 0xc
        && let Some(seen) = SEEN.get(COUNT.fetch_add(1, Relaxed))
    {
        let [kind, address, ..] = record.ExceptionInformation;
        let own = [context.Rip, kind as u64, address as u64, u64::from(code)];
        let (code, stack) = (words_at::<CODE>(context.Rip.saturating_sub(CODE_BEFORE)), words_at::<STACK>(context.Rsp));
        for (at, word) in own.into_iter().chain(registers(context)).chain(code).chain(stack).enumerate() {
            seen[at].store(word, Relaxed);
        }
    }
    EXCEPTION_CONTINUE_SEARCH
}

pub(super) fn watch() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        AddVectoredExceptionHandler(0, Some(on_fault));
    });
}

fn place_of(at: u64) -> String {
    const HOW: u32 = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let mut module: HMODULE = std::ptr::null_mut();
    if unsafe { GetModuleHandleExW(HOW, at as usize as *const u16, &raw mut module) } == 0 {
        return format!("{at:#x}, code made while it ran");
    }
    let mut name = [0u16; 260];
    let len = unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32) } as usize;
    let path = String::from_utf16_lossy(&name[..len.min(name.len())]);
    format!("{}+{:#x}", path.rsplit('\\').next().unwrap_or_default(), at - module as u64)
}

fn in_code(at: u64) -> bool {
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    at >= 0x10000
        && unsafe { VirtualQuery(at as usize as *const _, &raw mut m, size_of_val(&m)) } != 0
        && m.State == MEM_COMMIT
        && m.Protect & (PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY) != 0
}

fn memory_at(address: u64) -> String {
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { VirtualQuery(address as usize as *const _, &raw mut m, size_of_val(&m)) } == 0 {
        return "no address of this program".to_owned();
    }
    let (start, bytes) = (m.BaseAddress as u64, m.RegionSize as u64);
    let state = match m.State {
        MEM_COMMIT => format!("committed, protection {:#x}", m.Protect),
        MEM_FREE => "free".to_owned(),
        _ => "reserved".to_owned(),
    };
    format!("{state}, {start:#x} to {:#x}, allocated from {:#x}", start + bytes, m.AllocationBase as u64)
}

pub(super) fn told() -> String {
    let mut text = String::new();
    let count = COUNT.load(Relaxed);
    for seen in SEEN.iter().take(count) {
        let word = |at: usize| seen[at].load(Relaxed);
        let code = word(3);
        if code == 0 {
            continue;
        }
        let _ = write!(text, "; a program of the card failed with {code:#x} at {}", place_of(word(0)));
        if code as NTSTATUS == EXCEPTION_ACCESS_VIOLATION {
            let does = match word(1) {
                0 => "reading",
                1 => "writing",
                _ => "running",
            };
            let _ = write!(text, ", {does} {:#x} ({})", word(2), memory_at(word(2)));
        }
        for (name, at) in REGISTERS.iter().zip(4..) {
            let _ = write!(text, " {name}={:#x}", word(at));
        }
        let code: String = (OF_CODE..OF_STACK).flat_map(|at| word(at).to_le_bytes()).map(|byte| format!("{byte:02x}")).collect();
        let (before, after) = code.split_at(2 * CODE_BEFORE as usize);
        let _ = write!(text, "; its code {before} | {after}");
        let calls = (OF_STACK..WORDS).map(word).filter(|&at| in_code(at)).map(place_of);
        let _ = write!(text, "; called from {}", calls.take(CALLS_TOLD).collect::<Vec<_>>().join(", "));
    }
    if count > KEPT {
        let _ = write!(text, "; {} more", count - KEPT);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_of_memory_is_told_by_its_state() {
        let held = 7u64;
        let told = memory_at(std::ptr::from_ref(&held) as u64);
        assert!(told.starts_with("committed, protection 0x4,"), "{told}");
        assert!(memory_at(0x10).starts_with("free, 0x0 to "));
        assert_eq!(memory_at(u64::MAX), "no address of this program");
        assert!(in_code(place_of as fn(u64) -> String as usize as u64) && !in_code(std::ptr::from_ref(&held) as u64) && !in_code(0x10));
        assert_eq!(words_at::<1>(std::ptr::from_ref(&held) as u64), [7]);
        assert_eq!(words_at::<2>(0x10), [0; 2]);
        let own = place_of(place_of as fn(u64) -> String as usize as u64);
        let program = std::env::current_exe().expect("the tests' program");
        let name = program.file_name().expect("its name").to_string_lossy();
        assert!(own.starts_with(&format!("{name}+0x")), "{own}");
        assert_eq!(place_of(std::ptr::from_ref(&held) as u64).split_once(", "), Some((&*format!("{:#x}", std::ptr::from_ref(&held) as u64), "code made while it ran")));
    }
}
