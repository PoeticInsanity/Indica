// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::CStr;
use std::sync::OnceLock;

use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

use super::heap_report::frames_of;
use super::unwind::{diagnostic_bytes, start_of};

const NAMED: [(&CStr, &CStr); 8] = [
    (c"ntdll.dll", c"RtlAllocateHeap"),
    (c"ntdll.dll", c"RtlFreeHeap"),
    (c"ntdll.dll", c"RtlReAllocateHeap"),
    (c"ntdll.dll", c"RtlSizeHeap"),
    (c"kernel32.dll", c"HeapAlloc"),
    (c"kernel32.dll", c"HeapFree"),
    (c"kernel32.dll", c"HeapReAlloc"),
    (c"kernel32.dll", c"HeapSize"),
];
const NEAREST_CALL: usize = 6;

static CALLS: OnceLock<[usize; NAMED.len()]> = OnceLock::new();

pub(super) fn prepare() {
    CALLS.get_or_init(|| {
        NAMED.map(|(library, name)| unsafe {
            GetProcAddress(GetModuleHandleA(library.as_ptr().cast()), name.as_ptr().cast()).map_or(0, |at| at as usize)
        })
    });
}

pub(super) unsafe fn failed(info: *const EXCEPTION_POINTERS) -> bool {
    let Some(calls) = CALLS.get() else { return false };
    let (at, context) = unsafe { ((*(*info).ExceptionRecord).ExceptionAddress as usize, &*(*info).ContextRecord) };
    super::heap_report::in_ntdll(at) && frames_of(context, |pcs| pcs.iter().any(|&pc| is_one(calls, pc)))
}

fn is_one(calls: &[usize], pc: u64) -> bool {
    [start_of(pc), called_before(pc as usize)].into_iter().flatten().any(|at| at != 0 && calls.contains(&at))
}

fn called_before(pc: usize) -> Option<usize> {
    let code: [u8; NEAREST_CALL] = diagnostic_bytes(pc.wrapping_sub(NEAREST_CALL))?;
    let there = pc.wrapping_add_signed(i32::from_le_bytes([code[2], code[3], code[4], code[5]]) as isize);
    match code {
        [0xFF, 0x15, ..] => diagnostic_bytes(there).map(usize::from_le_bytes),
        [_, 0xE8, ..] => Some(there),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_target_of_a_call_is_read_from_its_code() {
        const TARGET: usize = 0x1122_3344_5566_7788;
        let mut code = [0u8; 32];
        let at = code.as_ptr() as usize;
        code[..6].copy_from_slice(&[0xFF, 0x15, 18, 0, 0, 0]);
        code[10] = 0xE8;
        code[11..15].copy_from_slice(&(-15i32).to_le_bytes());
        code[24..].copy_from_slice(&TARGET.to_le_bytes());
        std::hint::black_box(&code);
        assert_eq!([6, 15, 24].map(|pc| called_before(at + pc)), [Some(TARGET), Some(at), None]);
        assert_eq!(called_before(4), None);
    }

    #[test]
    fn a_call_into_the_heap_is_known_among_the_frames() {
        prepare();
        let calls = CALLS.get().unwrap();
        assert!(calls.iter().all(|&at| at != 0), "{calls:x?}");
        for &at in &calls[..4] {
            assert!(is_one(calls, at as u64 + 8), "{at:#x}");
        }
        assert!(!is_one(calls, prepare as *const () as u64 + 8));
    }
}
