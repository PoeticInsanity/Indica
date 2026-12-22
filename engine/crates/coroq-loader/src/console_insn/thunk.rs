// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{Acquire, Relaxed, Release, SeqCst},
};

use windows_sys::Win32::System::Diagnostics::Debug::{
    FlushInstructionCache, IMAGE_RUNTIME_FUNCTION_ENTRY, IMAGE_RUNTIME_FUNCTION_ENTRY_0, RtlAddFunctionTable,
};
use windows_sys::Win32::System::Memory::{
    MEM_IMAGE, MEM_RELEASE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
    PAGE_EXECUTE_WRITECOPY, VirtualFree, VirtualProtect, VirtualQuery,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::decode::{self, Control, Op};
use super::patch::REPLACING;

const SWITCH: &str = "COROQ_PATCH_INSERTQ";
const SLOT: usize = 128;
const SITES: usize = 64;
const PAGE: usize = 4096;
const PROLOG: [u8; 5] = [0x48, 0x8D, 0x64, 0x24, 0xF0];
const EPILOG: [u8; 5] = [0x48, 0x8D, 0x64, 0x24, 0x10];

#[derive(Debug, Clone, PartialEq, Eq)]
struct Layout {
    bytes: Vec<u8>,
    ret: usize,
    unwind: usize,
    unwind_ret: usize,
    functions: usize,
}

fn layout(dst: u8, src: u8, len: u8, index: u8) -> Option<Layout> {
    let len = match len & 63 {
        0 => 64u32,
        n => u32::from(n),
    };
    let index = u32::from(index & 63);
    if dst > 15 || src > 15 || len + index > 64 {
        return None;
    }
    let scratch = (0..16u8).find(|&r| r != dst && r != src)?;
    let (d, s, from) = (dst, scratch, src);
    let sse = |code: &mut Vec<u8>, prefix: u8, op: u8, reg: u8, rm: u8, mode: u8| {
        code.push(prefix);
        let rex = 0x40 | (reg >> 3) << 2 | rm >> 3;
        if rex != 0x40 {
            code.push(rex);
        }
        code.extend_from_slice(&[0x0F, op, mode | (reg & 7) << 3 | (rm & 7)]);
    };
    let mut code = Vec::with_capacity(SLOT);
    code.extend_from_slice(&PROLOG);
    sse(&mut code, 0xF3, 0x7F, s, 4, 0x00);
    code.push(0x24);
    sse(&mut code, 0x66, 0x6F, s, from, 0xC0);
    sse(&mut code, 0x66, 0x73, 6, s, 0xC0);
    code.push((64 - len) as u8);
    sse(&mut code, 0x66, 0x73, 2, s, 0xC0);
    code.push((64 - len - index) as u8);
    sse(&mut code, 0xF3, 0x7E, s, s, 0xC0);
    sse(&mut code, 0x66, 0xDB, d, 5, 0x00);
    let keep_disp = code.len();
    code.extend_from_slice(&[0; 4]);
    sse(&mut code, 0x66, 0xEB, d, s, 0xC0);
    sse(&mut code, 0xF3, 0x6F, s, 4, 0x00);
    code.push(0x24);
    code.extend_from_slice(&EPILOG);
    let ret = code.len();
    code.push(0xC3);
    code.resize(code.len().next_multiple_of(16), 0xCC);
    let keep = code.len();
    let field = if len == 64 { u64::MAX } else { ((1u64 << len) - 1) << index };
    code.extend_from_slice(&(!field).to_le_bytes());
    code.extend_from_slice(&0u64.to_le_bytes());
    let disp = (keep - (keep_disp + 4)) as i32;
    code[keep_disp..keep_disp + 4].copy_from_slice(&disp.to_le_bytes());
    let unwind = code.len();
    code.extend_from_slice(&[0x01, PROLOG.len() as u8, 1, 0, PROLOG.len() as u8, 0x12, 0, 0]);
    let unwind_ret = code.len();
    code.extend_from_slice(&[0x01, 0, 0, 0]);
    let functions = code.len();
    (functions + 2 * 12 <= SLOT).then_some(Layout { bytes: code, ret, unwind, unwind_ret, functions })
}

fn site_bytes(rel: i32, n: usize) -> Option<[u8; 8]> {
    let mut new = [0u8; 8];
    new[0] = 0xE8;
    new[1..5].copy_from_slice(&rel.to_le_bytes());
    match n {
        6 => new[5] = 0x90,
        7 => new[5..7].copy_from_slice(&[0x66, 0x90]),
        _ => return None,
    }
    Some(new)
}

fn span(at: u64, n: usize) -> Option<(u64, usize)> {
    [8usize, 16].into_iter().find_map(|width| {
        let start = at & !(width as u64 - 1);
        (at + n as u64 <= start + width as u64).then_some((start, width))
    })
}

struct Pool {
    page: AtomicU64,
    used: AtomicU64,
}

impl Pool {
    const fn new() -> Self {
        Self { page: AtomicU64::new(0), used: AtomicU64::new(0) }
    }

    unsafe fn place(&self, at: u64, slot: &Layout) -> Result<u64, &'static str> {
        let reach = |page: u64| page.abs_diff(at) < (1u64 << 31) - PAGE as u64;
        let mut page = self.page.load(Relaxed);
        let mut used = self.used.load(Relaxed) as usize;
        let fresh_page = page == 0 || !reach(page) || used + SLOT > PAGE;
        if fresh_page {
            let fresh = crate::tls::alloc_near_bytes(at as usize & !0xFFFF, 0x1_0000, PAGE)
                .map_err(|_| "no free page near it")?;
            page = fresh as u64;
            used = 0;
        }
        let thunk = page + used as u64;
        let rva = |offset: usize| (thunk - page) as u32 + offset as u32;
        let entry = |begin: usize, end: usize, unwind: usize| IMAGE_RUNTIME_FUNCTION_ENTRY {
            BeginAddress: rva(begin),
            EndAddress: rva(end),
            Anonymous: IMAGE_RUNTIME_FUNCTION_ENTRY_0 { UnwindInfoAddress: rva(unwind) },
        };
        let table = [entry(0, slot.ret, slot.unwind), entry(slot.ret, slot.ret + 1, slot.unwind_ret)];
        let functions = (thunk + slot.functions as u64) as *mut IMAGE_RUNTIME_FUNCTION_ENTRY;
        let mut was = 0;
        unsafe {
            if !fresh_page && VirtualProtect(page as _, PAGE, PAGE_EXECUTE_READWRITE, &mut was) == 0 {
                return Err("its thunk page cannot be written");
            }
            std::ptr::copy_nonoverlapping(slot.bytes.as_ptr(), thunk as *mut u8, slot.bytes.len());
            std::ptr::copy_nonoverlapping(table.as_ptr(), functions, 2);
            if VirtualProtect(page as _, PAGE, PAGE_EXECUTE_READ, &mut was) == 0
                || FlushInstructionCache(GetCurrentProcess(), thunk as _, SLOT) == 0
            {
                if fresh_page {
                    VirtualFree(page as _, 0, MEM_RELEASE);
                }
                return Err("its thunk cannot be published");
            }
        }
        if fresh_page {
            self.page.store(page, Relaxed);
        }
        self.used.store((used + SLOT) as u64, Relaxed);
        if !unsafe { RtlAddFunctionTable(functions, 2, page) } {
            return Err("its unwind data was refused");
        }
        Ok(thunk)
    }
}

static ON: AtomicBool = AtomicBool::new(false);
static TRIED: [AtomicU64; SITES] = [const { AtomicU64::new(0) }; SITES];
static POOL: Pool = Pool::new();

pub(super) fn configure() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        let on = std::env::var_os(SWITCH).is_none_or(|v| v != "0");
        ON.store(on, Relaxed);
        if on {
            tracing::info!("console instructions: an emulated insertq becomes a call to native code where it first runs");
        } else {
            tracing::info!("console instructions: {SWITCH}=0: every emulated insertq stays emulated");
        }
    });
}

fn tried_in(table: &[AtomicU64], at: u64) -> Option<bool> {
    if at == 0 {
        return None;
    }
    table.iter().map(|s| s.load(Acquire)).find(|&v| v != 0 && v >> 1 == at).map(|v| v & 1 == 1)
}

fn has_free_slot_in(table: &[AtomicU64]) -> bool {
    table.iter().any(|s| s.load(Acquire) == 0)
}

fn remember_in(table: &[AtomicU64], at: u64, patched: bool) -> bool {
    if at == 0 {
        return false;
    }
    let value = at << 1 | u64::from(patched);
    let mut free: Option<&AtomicU64> = None;
    for slot in table {
        let current = slot.load(Acquire);
        if current == 0 {
            if free.is_none() {
                free = Some(slot);
            }
        } else if current >> 1 == at {
            slot.store(value, Release);
            return true;
        }
    }
    let Some(slot) = free else {
        return false;
    };
    slot.store(value, Release);
    true
}

fn forget_patch_in(table: &[AtomicU64], at: u64) {
    if at == 0 {
        return;
    }
    for slot in table {
        let _ = slot.compare_exchange(at << 1 | 1, at << 1, Release, Relaxed);
    }
}

pub(super) fn resumes(at: u64) -> bool {
    ON.load(Relaxed) && tried_in(&TRIED, at) == Some(true)
}

pub(super) unsafe fn patch(at: u64, next: u64, dst: u8, src: u8, len: u8, index: u8) {
    if !ON.load(Relaxed) || tried_in(&TRIED, at).is_some() || !has_free_slot_in(&TRIED) {
        return;
    }
    if REPLACING.swap(true, Acquire) {
        return;
    }
    if tried_in(&TRIED, at).is_none() && has_free_slot_in(&TRIED) {
        match unsafe { replace_with(&POOL, &TRIED, at, next, dst, src, len, index) } {
            Ok(()) => {
                tracing::debug!(at = format_args!("{at:#x}"), "console instructions: insertq calls native code")
            }
            Err(why) => {
                remember_in(&TRIED, at, false);
                tracing::debug!(at = format_args!("{at:#x}"), "console instructions: insertq left to the emulator: {why}");
            }
        }
    }
    REPLACING.store(false, Release);
}

#[allow(clippy::too_many_arguments)]
unsafe fn replace_with(
    pool: &Pool,
    tried: &[AtomicU64],
    at: u64,
    next: u64,
    dst: u8,
    src: u8,
    len: u8,
    index: u8,
) -> Result<(), &'static str> {
    let n = next.wrapping_sub(at) as usize;
    if !matches!(n, 6 | 7) {
        return Err("not 6 or 7 bytes");
    }
    let (start, width) = span(at, n).ok_or("its bytes cross a 16-byte boundary")?;
    if width == 16 && !std::arch::is_x86_feature_detected!("cmpxchg16b") {
        return Err("no 16-byte compare-exchange");
    }
    if !in_image_code(at) {
        return Err("not code of a mapped image");
    }
    let slot = layout(dst, src, len, index).ok_or("a field past bit 63")?;
    if !has_free_slot_in(tried) {
        return Err("no slot left to remember it");
    }
    let mut old = [0u8; 8];
    unsafe { std::ptr::copy_nonoverlapping(at as *const u8, old.as_mut_ptr(), n) };
    let reading = decode::read(&old[..n], at);
    let expected = Op::Insertq { target: dst, source: src, control: Control::Fixed { length: len, index } };
    if reading.len != n as u64 || reading.op != Some(expected) {
        return Err("the instruction changed");
    }
    let thunk = unsafe { pool.place(at, &slot) }?;
    let rel = i32::try_from(thunk as i64 - (at as i64 + 5)).map_err(|_| "its thunk out of reach")?;
    let new = site_bytes(rel, n).ok_or("not 6 or 7 bytes")?;
    if !remember_in(tried, at, true) {
        return Err("no slot left to remember it");
    }
    let written = unsafe { exchange(start, width, (at - start) as usize, &old[..n], &new[..n]) };
    if written.is_err() {
        forget_patch_in(tried, at);
    }
    written
}

fn in_image_code(at: u64) -> bool {
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let got = unsafe { VirtualQuery(at as *const _, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) };
    got != 0
        && info.Type == MEM_IMAGE
        && matches!(info.Protect & 0xFF, PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY)
}

unsafe fn exchange(start: u64, width: usize, offset: usize, old: &[u8], new: &[u8]) -> Result<(), &'static str> {
    let word = start as *mut u8;
    let mut was = 0;
    if unsafe { VirtualProtect(word.cast(), width, PAGE_EXECUTE_READWRITE, &mut was) } == 0 {
        return Err("its protection cannot be changed");
    }
    let swap = |now: u128, next: u128| -> u128 {
        if width == 8 {
            let cell = unsafe { AtomicU64::from_ptr(word.cast()) };
            u128::from(cell.compare_exchange(now as u64, next as u64, SeqCst, SeqCst).unwrap_or_else(|v| v))
        } else {
            unsafe { std::arch::x86_64::cmpxchg16b(word.cast(), now, next, SeqCst, SeqCst) }
        }
    };
    let now = swap(0, 0);
    let mut bytes = now.to_le_bytes();
    let result = if bytes[offset..offset + old.len()] != *old {
        Err("its bytes are not the instruction's")
    } else {
        bytes[offset..offset + new.len()].copy_from_slice(new);
        if swap(now, u128::from_le_bytes(bytes)) == now { Ok(()) } else { Err("its bytes changed meanwhile") }
    };
    unsafe {
        VirtualProtect(word.cast(), width, was, &mut was);
        FlushInstructionCache(GetCurrentProcess(), word.cast(), width);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{EPILOG, PROLOG, SLOT, forget_patch_in, has_free_slot_in, layout, remember_in, site_bytes, span, tried_in};
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    #[test]
    fn a_site_becomes_a_call_and_a_nop_of_its_length() {
        assert_eq!(site_bytes(0x1234, 6), Some([0xE8, 0x34, 0x12, 0, 0, 0x90, 0, 0]));
        assert_eq!(site_bytes(-5, 7), Some([0xE8, 0xFB, 0xFF, 0xFF, 0xFF, 0x66, 0x90, 0]));
        assert_eq!(site_bytes(0, 5), None);
        assert_eq!(site_bytes(0, 8), None);
    }

    #[test]
    fn a_span_holds_the_site_or_there_is_none() {
        assert_eq!(span(0x1000, 7), Some((0x1000, 8)));
        assert_eq!(span(0x1003, 6), Some((0x1000, 16)));
        assert_eq!(span(0x1006, 6), Some((0x1000, 16)));
        assert_eq!(span(0x100A, 6), Some((0x1008, 8)));
        assert_eq!(span(0x100B, 6), None);
    }

    #[test]
    fn fields_past_bit_63_are_left_to_emulation() {
        assert!(layout(1, 2, 16, 56).is_none());
        assert!(layout(1, 2, 0, 1).is_none());
        assert!(layout(1, 2, 0, 0).is_some());
        assert!(layout(16, 2, 8, 0).is_none());
    }

    #[test]
    fn the_unwind_data_matches_the_prolog() {
        for (dst, src) in [(1, 2), (9, 14), (0, 0)] {
            let slot = layout(dst, src, 8, 0).expect("a thunk");
            assert_eq!(slot.bytes[..5], PROLOG);
            assert_eq!(slot.bytes[slot.ret], 0xC3);
            assert_eq!(slot.bytes[slot.ret - 5..slot.ret], EPILOG);
            assert_eq!(slot.bytes[slot.unwind..slot.unwind + 8], [0x01, 5, 1, 0, 5, 0x12, 0, 0]);
            assert_eq!(slot.bytes[slot.unwind_ret..slot.unwind_ret + 4], [0x01, 0, 0, 0]);
            assert_eq!((slot.unwind % 4, slot.unwind_ret % 4, slot.functions % 4), (0, 0, 0));
            assert!(slot.functions + 24 <= SLOT);
        }
    }

    #[test]
    fn thunks_do_what_the_emulator_does_and_keep_everything_else() {
        use crate::console_insn::state::insert_field;
        use std::arch::x86_64::__m128i;
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree,
        };
        let fields = [(8u8, 0u8), (0x18, 0), (0x10, 0x10), (0x10, 0x30), (8, 8), (8, 0x10), (8, 0x18), (0, 0), (1, 63), (63, 1)];
        let pairs = [(1u8, 2u8), (0, 0), (9, 7), (14, 13), (0, 1), (8, 12), (5, 5), (15, 0)];
        let (d0, s0) = (0x0123_4567_89AB_CDEFu64, 0xFEDC_BA98_7654_3210u64);
        let page = unsafe {
            VirtualAlloc(std::ptr::null(), 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE)
        } as *mut u8;
        assert!(!page.is_null());
        let m = |v: [u64; 2]| -> __m128i { unsafe { std::mem::transmute(v) } };
        let back = |v: __m128i| -> [u64; 2] { unsafe { std::mem::transmute(v) } };
        for &(len, index) in &fields {
            for &(dst, src) in &pairs {
                let (dst_i, src_i) = (usize::from(dst), usize::from(src));
                let slot = layout(dst, src, len, index).expect("a thunk");
                unsafe { std::ptr::copy_nonoverlapping(slot.bytes.as_ptr(), page, slot.bytes.len()) };
                let mut regs = [[0u64; 2]; 16];
                for (r, v) in regs.iter_mut().enumerate() {
                    *v = [0x0101_0101_0101_0101 * (r as u64 + 1), !(r as u64)];
                }
                regs[src_i] = [s0, 0x7777];
                if dst != src {
                    regs[dst_i] = [d0, 0x5555];
                }
                let want = insert_field(regs[dst_i][0], regs[src_i][0], len, index);
                let mut x = regs.map(m);
                let (flags_in, flags_out, rsp_in, rsp_out): (u64, u64, u64, u64);
                unsafe {
                    std::arch::asm!(
                        "stc",
                        "pushfq", "pop {fi}",
                        "mov {ri}, rsp",
                        "call {thunk}",
                        "mov {ro}, rsp",
                        "pushfq", "pop {fo}",
                        thunk = in(reg) page,
                        fi = out(reg) flags_in, fo = out(reg) flags_out,
                        ri = out(reg) rsp_in, ro = out(reg) rsp_out,
                        inout("xmm0") x[0], inout("xmm1") x[1], inout("xmm2") x[2], inout("xmm3") x[3],
                        inout("xmm4") x[4], inout("xmm5") x[5], inout("xmm6") x[6], inout("xmm7") x[7],
                        inout("xmm8") x[8], inout("xmm9") x[9], inout("xmm10") x[10], inout("xmm11") x[11],
                        inout("xmm12") x[12], inout("xmm13") x[13], inout("xmm14") x[14], inout("xmm15") x[15],
                    );
                }
                for (r, v) in x.into_iter().map(back).enumerate() {
                    let expected = if r == dst_i { [want, 0] } else { regs[r] };
                    assert_eq!(v, expected, "xmm{r} after insertq xmm{dst}, xmm{src}, {len}, {index}");
                }
                assert_eq!(flags_out, flags_in, "flags");
                assert_eq!(rsp_out, rsp_in, "stack pointer");
            }
        }
        unsafe { VirtualFree(page as _, 0, MEM_RELEASE) };
    }

    #[test]
    fn tried_table_updates_in_place_and_stops_at_capacity() {
        let table = [const { AtomicU64::new(0) }; 4];
        let count_used = || table.iter().filter(|s| s.load(Relaxed) != 0).count();
        assert_eq!(tried_in(&table, 0), None);
        assert!(!remember_in(&table, 0, true));
        assert_eq!(count_used(), 0);
        let first = 0x1_4000_1000u64;
        assert!(remember_in(&table, first, true));
        assert_eq!(tried_in(&table, first), Some(true));
        forget_patch_in(&table, first);
        assert_eq!(tried_in(&table, first), Some(false));
        assert!(remember_in(&table, first, false));
        assert_eq!(count_used(), 1);
        for at in [0x1_4000_2000u64, 0x1_4000_3000, 0x1_4000_4000] {
            assert!(has_free_slot_in(&table));
            assert!(remember_in(&table, at, true));
        }
        assert!(!has_free_slot_in(&table));
        assert!(!remember_in(&table, 0x1_4000_5000, true));
        assert_eq!(tried_in(&table, 0x1_4000_5000), None);
        assert!(remember_in(&table, 0x1_4000_2000, false));
        assert_eq!(tried_in(&table, 0x1_4000_2000), Some(false));
    }
}
