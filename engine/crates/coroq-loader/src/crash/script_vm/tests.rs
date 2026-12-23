// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::OsStr;
use std::ptr::null;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use windows_sys::Win32::System::Diagnostics::Debug::{
    IMAGE_RUNTIME_FUNCTION_ENTRY, IMAGE_RUNTIME_FUNCTION_ENTRY_0, RtlAddFunctionTable,
};
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_NOACCESS, VirtualAlloc};
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};

use super::super::child::{Told, end, end_without_a_window, told_by_this_test};
use super::super::title_faults::tests::Memory;
use super::copies::{BLOCK_LOADS, BlockLoad, COPIES, MOVES, Operands};
use super::ending::RETURN;
use super::loads::{ALIGNED, Holder};
use super::*;
use crate::console_insn::state::{set_xmm, xmm};

const CHILD: &str = "COROQ_TEST_SCRIPT_READS";
pub(super) const CRASHED: Option<i32> = Some(3);
const READ_32: usize = 0x3de5028;
const OBJECT_FIELD: usize = 0x2c;
const OPERAND: usize = 0x24;
const RUNS_ON: usize = 0x3de264b;
const CALL_LEAVES: usize = 0x671b00;
const LEAVE_CALL: usize = 0x3de7d69;
const ELSEWHERE: usize = 0x51900;
const ANOTHER_READ: usize = 0x3de5ce0;
const RUNS_ON_PAST_TWO_BYTES: usize = 0x3de9739;
const RUNS_ON_PAST_A_BLOCK: [usize; 3] = [0x3de6fe7, 0x3de8e9a, 0x3de92a7];
const MOVES_THE_STACK: usize = 0x3de774d;
const AFTER_THE_RETURN: usize = 0x3de7af1;
const UNWINDS: usize = 0x51a00;
const UNWIND: [u8; 24] = [
    0x01, 0x00, 0x0a, 0x00, 0x00, 0x01, 0xc1, 0x00, 0x00, 0xf0, 0x00, 0xe0, 0x00, 0xd0, 0x00, 0xc0, 0x00, 0x70, 0x00,
    0x60, 0x00, 0x50, 0x00, 0x30,
];
const IMAGE_END: usize = 0x5f41000;
const PAGES: [std::ops::Range<usize>; 4] =
    [0x51000..0x52000, 0x671000..0x672000, 0x3de1000..0x3dea000, 0x5f40000..IMAGE_END];
const COPY_AT: usize = 0x5f40600;
const COPY_THAT_KEEPS_RSI_IN_R8: &[u8] = &[
    0x48, 0x89, 0xc8, 0x49, 0x89, 0xfb, 0x48, 0x89, 0xcf, 0x4c, 0x89, 0xc1, 0x49, 0x89, 0xf0, 0x48, 0x89, 0xd6, 0xf3,
    0xa4, 0x4c, 0x89, 0xc6, 0x4c, 0x89, 0xdf, 0xc3,
];
const COPIED_ELSEWHERE: usize = 0x51940;
const BLOCK_STORE: u16 = 120;
const BLOCK_STORE_AT: usize = 0x3de7714;
const BLOCK_STORE_CALLS_AT: usize = 0x3de773d;
const BLOCK_STORE_CODE: &[u8] = &[
    0x0f, 0xb6, 0x44, 0x24, 0x31, 0x49, 0x8b, 0x55, 0x00, 0x0f, 0xb6, 0x4c, 0x24, 0x30, 0x49, 0x89, 0xf7, 0x8d, 0x3c,
    0xc5, 0x00, 0x00, 0x00, 0x00, 0xf7, 0xd0, 0x48, 0x98, 0x49, 0x89, 0xf8, 0x48, 0x03, 0x0c, 0xc2, 0x48, 0x29, 0xfa,
    0xc5, 0xf8, 0x77, 0xe8, 0x1e, 0x8e, 0x15, 0x02, 0x49, 0x8b, 0x45, 0x00, 0x48, 0x29, 0xf8, 0x48, 0x83, 0xc0, 0xf8,
    0x49, 0x89, 0x45, 0x00, 0xe9, 0x91, 0xf8, 0xff, 0xff,
];

const SIZE_OF_AN_ELEMENT: [(usize, &[u8]); 2] = [
    (0x3de9542, &[0x4c, 0x63, 0x40, 0x10, 0x49, 0x83, 0xf8, 0x08, 0x77, 0x08]),
    (0x3de3a07, &[0x4c, 0x63, 0x40, 0x10, 0x49, 0x83, 0xf8, 0x08, 0x77, 0x0c]),
];
const WIDE_STORE: usize = 0x3de2b51;
const WIDE_STORE_AT: usize = 0x3de2b63;
const WIDE_STORE_CODE: &[u8] = &[
    0x49, 0x8b, 0x45, 0x00, 0x0f, 0xb6, 0x4c, 0x24, 0x30, 0xc5, 0xf8, 0x10, 0x40, 0xf0, 0x48, 0x8b, 0x40, 0xe8, 0xc5,
    0xf8, 0x29, 0x44, 0x08, 0x08,
];

pub(super) struct Division {
    pub(super) number: u16,
    at: usize,
    pub(super) bytes: usize,
    divides: &'static [u8],
    then: &'static [u8],
    pub(super) gives: u32,
}

impl Division {
    pub(super) fn divides_at(&self) -> usize {
        self.at + self.divides.len() - if self.bytes == 8 { 4 } else { 3 }
    }
}

const SIGNED_32: &[u8] = &[
    0x49, 0x8b, 0x4d, 0x00, 0x48, 0x8d, 0x41, 0xf8, 0x49, 0x89, 0x45, 0x00, 0x8b, 0x41, 0xf0, 0x99, 0xf7, 0x79, 0xf8,
];
const UNSIGNED_32: &[u8] = &[
    0x49, 0x8b, 0x4d, 0x00, 0x31, 0xd2, 0x48, 0x8d, 0x41, 0xf8, 0x49, 0x89, 0x45, 0x00, 0x8b, 0x41, 0xf0, 0xf7, 0x71,
    0xf8,
];
const SIGNED_64: &[u8] = &[
    0x49, 0x8b, 0x4d, 0x00, 0x48, 0x8d, 0x41, 0xf8, 0x49, 0x89, 0x45, 0x00, 0x48, 0x8b, 0x41, 0xf0, 0x48, 0x99, 0x48,
    0xf7, 0x79, 0xf8,
];
const UNSIGNED_64: &[u8] = &[
    0x49, 0x8b, 0x4d, 0x00, 0x31, 0xd2, 0x48, 0x8d, 0x41, 0xf8, 0x49, 0x89, 0x45, 0x00, 0x48, 0x8b, 0x41, 0xf0, 0x48,
    0xf7, 0x71, 0xf8,
];
const QUOTIENT_32: &[u8] = &[0x89, 0x41, 0xf0, 0xe9, 0x58, 0x18, 0x00, 0x00];
const QUOTIENT_64: &[u8] = &[0x48, 0x89, 0x41, 0xf0, 0xe9, 0x66, 0x1c, 0x00, 0x00];
const REMAINDER_32: &[u8] = &[0x89, 0x51, 0xf0, 0xe9, 0x83, 0x13, 0x00, 0x00];
const REMAINDER_64: &[u8] = &[0x48, 0x89, 0x51, 0xf0, 0xe9, 0xb2, 0x12, 0x00, 0x00];
const REMAINDER_64_AT: usize = 0x3de836a;
const fn division(number: u16, at: usize, bytes: usize, divides: &'static [u8], then: &'static [u8]) -> Division {
    Division { number, at, bytes, divides, then, gives: if number < 282 { 1 } else { 3 } }
}
pub(super) const DIVISIONS: [Division; 8] = [
    division(276, 0x3de7db2, 4, SIGNED_32, QUOTIENT_32),
    division(277, 0x3de4f1a, 4, UNSIGNED_32, &[0xe9, 0x92, 0x2e, 0x00, 0x00]),
    division(278, 0x3de79a0, 8, SIGNED_64, QUOTIENT_64),
    division(279, 0x3de4ec6, 8, UNSIGNED_64, &[0xe9, 0xd5, 0x2a, 0x00, 0x00]),
    division(282, 0x3de8287, 4, SIGNED_32, REMAINDER_32),
    division(283, 0x3de573a, 4, UNSIGNED_32, &[0xe9, 0x47, 0x2b, 0x00, 0x00]),
    division(284, 0x3de36a1, 8, SIGNED_64, &[0xe9, 0xae, 0x4c, 0x00, 0x00]),
    division(285, 0x3de6609, 8, UNSIGNED_64, &[0xe9, 0x46, 0x1d, 0x00, 0x00]),
];
pub(super) const CHOSEN: &str = "COROQ_TEST_DIVISION";
const DIVIDED_ELSEWHERE: usize = 0x51960;

const PROGRAM: u32 = 0x1234_abcd;
const INSTRUCTION: usize = 0x10;
const CALLED_FROM: usize = 0x18;

const BASE: usize = 0x7ffd2f090000;
const RSP: usize = 0x84b54fdf30;
const THREAD: usize = 0x93aba1230;
const FRAME: usize = 0x93abb0000;
const TOP: usize = 0x93abc0040;
const ARGUMENTS: usize = 0x93abc0010;
const INSTRUCTION_AT: usize = 0x93abd0000;

pub(super) static PICTURE: AtomicU64 = AtomicU64::new(0);

fn nothing_for(load: &Load) -> [(usize, usize); 3] {
    match load.holder {
        Holder::Pointer => [(0, 0), (OBJECT_FIELD, 0), (0xfff8, 0)],
        Holder::Address | Holder::OwnAddress => [(0, 0), (OBJECT_FIELD, OPERAND), (0x40, 0xffb0)],
        Holder::Object if load.is_wide() => [(0, 0), (0, OPERAND), (0, 8)],
        Holder::Object | Holder::OwnObject => [(0, 0), (0, OPERAND), (0, 0xfff0)],
        Holder::Length => [(0, 0); 3],
        Holder::Element | Holder::ElementAddress => [(0, 0), (0, 5), (0, 0xffff_ffff)],
    }
}

struct Read {
    memory: Memory,
    context: CONTEXT,
    address: usize,
}

impl Read {
    fn new(load: &'static Load, (pointer, offset): (usize, usize)) -> Read {
        let mut memory = Memory::of_a_script_call(BASE, RSP, THREAD);
        for (rva, code) in code_of(load) {
            memory.set(BASE + rva, code);
        }
        let element = load.holder.is_an_element();
        let (before_last, last) = if element { (pointer, offset) } else { (0x5a5a, pointer) };
        for (at, value) in [
            (THREAD + 0x90, TOP),
            (TOP - 0x10, before_last),
            (TOP - 8, last),
            (THREAD + 0x48, FRAME),
            (FRAME + 0x10, ARGUMENTS),
            (ARGUMENTS, pointer),
        ] {
            memory.set(at, &value.to_le_bytes());
        }
        let mut context: CONTEXT = unsafe { std::mem::zeroed() };
        context.Rip = (BASE + load.reads_at()) as u64;
        context.Rsp = RSP as u64;
        context.Rbp = THREAD as u64;
        context.R13 = (THREAD + 0x90) as u64;
        context.Rsi = (INSTRUCTION_AT + OPCODE_BYTES) as u64;
        let (top, pointer, offset) = (TOP as u64, pointer as u64, offset as u64);
        (context.Rax, context.Rcx, context.Rdx) = match load.holder {
            Holder::Pointer | Holder::Length => (0, top, pointer),
            Holder::Address | Holder::Object => (top, pointer, offset),
            Holder::OwnAddress | Holder::OwnObject => (pointer, top, offset),
            Holder::Element => (pointer, top - 0x10, offset),
            Holder::ElementAddress => (top, offset, pointer),
        };
        let read = if element { pointer } else { pointer + offset };
        Read { memory, context, address: read as usize + load.field() }
    }

    fn passed(&self) -> Option<(&'static Load, Where)> {
        past_a_load(BASE, self.address, &self.context, &|at, buf| self.memory.read(at, buf))
    }

    fn passes(&self) -> bool {
        self.passed().is_some()
    }
}

fn code_of(load: &'static Load) -> impl Iterator<Item = (usize, &'static [u8])> {
    let its_own = [(load.at, load.before), (load.reads_at(), load.read), (load.after_the_read(), load.after)];
    its_own.into_iter().chain(load.store.iter().copied())
}

fn leads_to((rva, code): (usize, &[u8])) -> usize {
    let end = rva + code.len();
    match code {
        [.., 0xe9, a, b, c, d] => end.wrapping_add_signed(i32::from_le_bytes([*a, *b, *c, *d]) as isize),
        [.., 0x0f, 0x83, a, b, c, d] => end.wrapping_add_signed(i32::from_le_bytes([*a, *b, *c, *d]) as isize),
        [.., 0xeb | 0x73, a] => end.wrapping_add_signed((*a as i8).into()),
        _ => end,
    }
}

#[test]
fn each_load_goes_on_with_nothing_at_the_code_that_stores_it() {
    for load in &LOADS {
        for nothing in nothing_for(load) {
            let read = Read::new(load, nothing);
            assert_eq!(read.passed(), Some((load, Where { thread: THREAD, instruction: INSTRUCTION_AT })));
            let mut context = read.context;
            (context.Rax, context.Rcx, context.Rdx, context.R8) = (1, 1, 1, 1);
            set_xmm(&mut context, 0, 1, 1);
            load.give_nothing(BASE, &mut context);
            assert_eq!(xmm(&context, 0), if load.is_wide() { (0, 0) } else { (1, 1) });
            let given = match load.holder {
                _ if load.is_wide() => (1, 1, 1, 1),
                Holder::Pointer | Holder::Length => (1, 1, 0, 1),
                Holder::Address | Holder::Object => (1, 0, 1, 1),
                Holder::OwnAddress | Holder::OwnObject => (0, 1, 1, 1),
                Holder::Element => (1, 1, 1, 1),
                Holder::ElementAddress => (1, 1, 1, 0),
            };
            assert_eq!((context.Rax, context.Rcx, context.Rdx, context.R8), given);
            assert_eq!(context.Rip as usize, BASE + load.goes_on_at());
        }
        assert!(SCRIPT_VM.body.contains(&load.at) && SCRIPT_VM.body.contains(&load.goes_on_at()));
        let mut after = leads_to((load.after_the_read(), load.after));
        if load.holder.is_an_element() {
            let size = SIZE_OF_AN_ELEMENT.iter().find(|(rva, _)| *rva == after);
            after = size.map_or(after, |(rva, code)| rva + code.len());
            assert_eq!(after, load.goes_on_at(), "{:#x}", load.at);
        }
        for &(rva, code) in load.store {
            assert!([rva, rva + code.len()].contains(&after), "{:#x} {rva:#x}", load.at);
            after = leads_to((rva, code));
        }
        assert!([RUNS_ON, RUNS_ON - 4, RUNS_ON_PAST_TWO_BYTES].contains(&after), "{:#x} {after:#x}", load.at);
    }
}

#[test]
fn a_read_that_is_not_quite_one_of_them_is_left_alone() {
    let all: [fn(&mut CONTEXT); 6] = [
        |c| c.Rip += 2,
        |c| c.Rip = 0x1000,
        |c| c.Rsp += 8,
        |c| c.Rcx += 8,
        |c| c.Rdx += 8,
        |c| c.R13 += 8,
    ];
    let of_a_field: [fn(&mut CONTEXT); 1] = [|c| c.Rax += 8];
    let of_its_own: [fn(&mut CONTEXT); 1] = [|c| c.Rbp += 8];
    for load in &LOADS {
        let read = || Read::new(load, nothing_for(load)[1]);
        assert!(read().passes());
        let more: [&[fn(&mut CONTEXT)]; 2] = match load.holder {
            Holder::Pointer | Holder::Length => [&[], &[]],
            Holder::Address | Holder::Object | Holder::Element | Holder::ElementAddress => [&of_a_field, &[]],
            Holder::OwnAddress | Holder::OwnObject => [&of_a_field, &of_its_own],
        };
        for (i, change) in all.iter().chain(more.into_iter().flatten()).enumerate() {
            let mut read = read();
            change(&mut read.context);
            assert!(!read.passes(), "{:#x} {i}", load.at);
        }
        let mut elsewhere = read();
        elsewhere.address += 8;
        assert!(!elsewhere.passes(), "{:#x}", load.at);
        for (rva, code) in SCRIPT_VM.code.iter().copied().chain(code_of(load)) {
            let mut read = read();
            let mut other = code.to_vec();
            other[code.len() - 1] ^= 1;
            read.memory.set(BASE + rva, &other);
            assert!(!read.passes(), "{:#x} {rva:#x}", load.at);
        }
        let holds_it: &[usize] = match load.holder {
            Holder::OwnAddress | Holder::OwnObject => &[ARGUMENTS],
            Holder::Element | Holder::ElementAddress => &[TOP - 0x10, TOP - 8],
            _ => &[TOP - 8],
        };
        let of_the_thread = [(THREAD + 0x10, 2usize), (THREAD + 0x90, TOP + 8)];
        for (at, word) in of_the_thread.into_iter().chain(holds_it.iter().map(|&at| (at, 0x34))) {
            let mut read = read();
            read.memory.set(at, &word.to_le_bytes());
            assert!(!read.passes(), "{:#x} {at:#x}", load.at);
        }
    }
}

#[test]
fn a_field_of_an_object_that_is_there_is_left_alone() {
    for load in LOADS.iter().filter(|load| load.holder.is_an_object()) {
        assert!(!Read::new(load, (8, OPERAND)).passes(), "{:#x}", load.at);
    }
}

#[test]
fn the_address_of_16_bytes_that_are_not_aligned_is_found_again() {
    let mut memory = Memory::of_a_script_call(BASE, RSP, THREAD);
    for (rva, code) in ALIGNED {
        memory.set(BASE + rva, code);
    }
    let meant = |rip: usize, (rax, rcx, rdx): (u64, u64, u64)| {
        let mut context: CONTEXT = unsafe { std::mem::zeroed() };
        (context.Rip, context.Rax, context.Rcx, context.Rdx) = (rip as u64, rax, rcx, rdx);
        misaligned(BASE, &context, &|at, buf| memory.read(at, buf))
    };
    for (rva, code) in ALIGNED {
        let field = usize::from(code[5]);
        let (kind, registers): (usize, fn(u64) -> (u64, u64, u64)) =
            if code[2] == 0x28 { (0, |offset| (1 << 40, 0, offset)) } else { (1, |offset| (0, offset, 1 << 40)) };
        assert_eq!(meant(BASE + rva, registers(0x20)), Some((kind, 0x20 + field)), "{rva:#x}");
        assert_eq!(meant(BASE + rva, registers(0x28)), None, "{rva:#x}");
        assert_eq!(meant(BASE + rva, registers(u64::MAX)), None, "{rva:#x}");
        assert_eq!(meant(BASE + rva + 1, registers(0x20)), None, "{rva:#x}");
        assert_eq!(meant(BASE + rva + 0x100, registers(0x20)), None, "{rva:#x}");
        assert_eq!(meant(BASE + 0x1000 + rva, registers(0x20)), None, "{rva:#x}");
    }
    memory.set(BASE + ALIGNED[0].0, ALIGNED[1].1);
    let mut context: CONTEXT = unsafe { std::mem::zeroed() };
    (context.Rip, context.Rdx) = ((BASE + ALIGNED[0].0) as u64, 0x20);
    assert_eq!(misaligned(BASE, &context, &|at, buf| memory.read(at, buf)), None);
}

#[test]
fn only_zero_brings_back_the_end_of_the_script_call() {
    assert!(skips(None) && skips(Some("1")) && skips(Some("")));
    assert!(!skips(Some("0")) && !skips(Some(" 0 ")));
}

#[repr(C)]
struct Entry {
    thread: usize,
    operands: usize,
    at: usize,
    runs_on: usize,
    number: usize,
}

#[unsafe(naked)]
unsafe extern "C" fn enter(frame: *const [usize; 0xc0], entry: *const Entry) -> u32 {
    std::arch::naked_asm!(
        "push rbx",
        "push rbp",
        "push rsi",
        "push rdi",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        "mov rbx, rdx",
        "sub rsp, 0x608",
        "mov rsi, rcx",
        "mov rdi, rsp",
        "mov ecx, 0xc0",
        "rep movsq",
        "mov rbp, [rbx]",
        "mov rsi, [rbx + 8]",
        "mov r15, rsi",
        "lea r13, [rbp + 0x90]",
        "lea r12, [rip + 3f]",
        "mov r14, [rbx + 24]",
        "test r14, r14",
        "jne 5f",
        "lea r14, [rip + 2f]",
        "5:",
        "mov rax, [rbx + 16]",
        "mov rbx, [rbx + 32]",
        "jmp rax",
        "2:",
        "mov eax, 1",
        "jmp 4f",
        "3:",
        "add rsp, 8",
        "mov eax, 2",
        "4:",
        "add rsp, 0x608",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop rdi",
        "pop rsi",
        "pop rbp",
        "pop rbx",
        "ret",
    )
}

#[derive(Debug, PartialEq, Eq)]
enum Out {
    WentOn,
    Ended,
}

struct Image {
    base: usize,
}

impl Image {
    fn new() -> Image {
        let base = unsafe { VirtualAlloc(null(), IMAGE_END, MEM_RESERVE, PAGE_NOACCESS) } as usize;
        assert_ne!(base, 0);
        for page in PAGES {
            let at = (base + page.start) as *const _;
            assert!(!unsafe { VirtualAlloc(at, page.len(), MEM_COMMIT, PAGE_EXECUTE_READWRITE) }.is_null());
        }
        let image = Image { base };
        let loads = LOADS.iter().flat_map(code_of);
        let blocks = BLOCK_LOADS.iter().flat_map(|load| [load.before, load.call]);
        let more = RETURN.iter().chain(&SIZE_OF_AN_ELEMENT);
        for (rva, code) in SCRIPT_VM.code.iter().chain(more).copied().chain(loads).chain(blocks) {
            image.write(rva, code);
        }
        image.write(BLOCK_STORE_AT, BLOCK_STORE_CODE);
        image.write(COPY_AT, COPY_THAT_KEEPS_RSI_IN_R8);
        let calls = [(COPIES, 0xe9, COPY_AT), (MOVES, 0xe9, COPY_AT), (COPIED_ELSEWHERE + 4, 0xe8, COPIES)];
        for (from, code, to) in calls {
            image.write(from, &[code]);
            image.write(from + 1, &(to as i32 - (from as i32 + 5)).to_le_bytes());
        }
        image.write(COPIED_ELSEWHERE, &[0x48, 0x83, 0xec, 0x28]);
        image.write(COPIED_ELSEWHERE + 9, &[0x48, 0x83, 0xc4, 0x28, 0xc3]);
        image.write(ANOTHER_READ, &[0x49, 0x8b, 0x4d, 0x00, 0x48, 0x8b, 0x51, 0xf8, 0x8b, 0x12, 0x41, 0xff, 0xe6]);
        image.write(AFTER_THE_RETURN, &[0xe9]);
        image.write(AFTER_THE_RETURN + 1, &(LEAVE_CALL as i32 - 7 - (AFTER_THE_RETURN as i32 + 5)).to_le_bytes());
        for runs_on in [RUNS_ON, RUNS_ON_PAST_TWO_BYTES].into_iter().chain(RUNS_ON_PAST_A_BLOCK) {
            image.write(runs_on, &[0x41, 0xff, 0xe6]);
        }
        image.write(CALL_LEAVES, &[0x41, 0xff, 0xe4]);
        let distance = CALL_LEAVES as i32 - (LEAVE_CALL as i32 + 5);
        image.write(LEAVE_CALL + 1, &distance.to_le_bytes());
        image.write(ELSEWHERE, &[0x8b, 0x01, 0xc3]);
        for division in &DIVISIONS {
            image.write(division.at, division.divides);
            image.write(division.at + division.divides.len(), division.then);
        }
        image.write(REMAINDER_64_AT, REMAINDER_64);
        image.write(WIDE_STORE, WIDE_STORE_CODE);
        image.write(DIVIDED_ELSEWHERE, &[0x89, 0xc8, 0x41, 0x89, 0xd0, 0x99, 0x41, 0xf7, 0xf8, 0xc3]);
        image.write(UNWINDS, &UNWIND);
        let function = Box::leak(Box::new(IMAGE_RUNTIME_FUNCTION_ENTRY {
            BeginAddress: SCRIPT_VM.body.start as u32,
            EndAddress: SCRIPT_VM.body.end as u32,
            Anonymous: IMAGE_RUNTIME_FUNCTION_ENTRY_0 { UnwindInfoAddress: UNWINDS as u32 },
        }));
        assert!(unsafe { RtlAddFunctionTable(function, 1, base as u64) });
        image
    }

    fn write(&self, rva: usize, bytes: &[u8]) {
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), (self.base + rva) as *mut u8, bytes.len()) };
    }

    fn run(&self, script: &mut Script, load: usize, runs_on: usize) -> Out {
        let thread = script.thread.as_mut_ptr() as usize;
        script.thread[0x10 / 8] = 0x1111_1111_1111_1101;
        script.thread[0x90 / 8] = &raw const script.stack[script.depth] as usize;
        let [module, frames] = [script.module.as_ptr() as usize, script.frames.as_ptr() as usize];
        let code = script.code.as_ptr() as usize;
        (script.module[0x10 / 8], script.module[0xe8 / 8]) = (PROGRAM as usize, code);
        (script.frames[0], script.frames[1]) = (code + CALLED_FROM, module);
        (script.thread[0x40 / 8], script.thread[0x48 / 8], script.thread[0x60 / 8]) = (frames, frames + 0x38, 1);
        (script.thread[0x50 / 8], script.thread[0x58 / 8]) = (frames, frames + 0x70);
        let [locals, stack] = [&script.locals, &script.stack].map(|slots| slots.as_ptr() as usize);
        (script.thread[0x68 / 8], script.thread[0x70 / 8]) = (locals, locals + 24);
        (script.thread[0x78 / 8], script.thread[0x80 / 8]) = (locals + 32, stack);
        script.thread[0x88 / 8] = stack + 32;
        (script.frames[0x10 / 8], script.frames[0x20 / 8]) = (stack, locals + 8);
        script.frames[(0x38 + 0x10) / 8] = stack + 8;
        let mut frame = [0usize; 0xc0];
        frame[0x30 / 8] = script.offset;
        (frame[0x5b0 / 8], frame[0x5b8 / 8]) = (stack, 1);
        frame[0x50 / 8] = module;
        frame[SCRIPT_VM.thread_slot / 8] = thread;
        frame[SCRIPT_VM.stack_slot / 8] = thread + SCRIPT_VM.stack_field;
        frame[SCRIPT_VM.return_slot / 8] = self.base + SCRIPT_VM.called_from;
        frame[SCRIPT_VM.wrapper_slot / 8] = self.base + SCRIPT_VM.wrapper_return;
        let operands = &raw const script.code[INSTRUCTION + OPCODE_BYTES] as usize;
        let entry = Entry { thread, operands, at: self.base + load, runs_on, number: script.number.into() };
        match unsafe { enter(&frame, &entry) } {
            1 => Out::WentOn,
            2 => Out::Ended,
            other => panic!("{other}"),
        }
    }
}

struct Script {
    number: u16,
    offset: usize,
    depth: usize,
    thread: [usize; 0x20],
    stack: [usize; 4],
    locals: [usize; 4],
    module: [usize; 0x20],
    frames: [usize; 14],
    code: [u8; 32],
}

impl Script {
    fn reading(pointer: usize) -> Script {
        let guard = 0xa5a5_a5a5_a5a5_a5a5;
        Script {
            number: 0,
            offset: 0,
            depth: 2,
            thread: [guard; 0x20],
            stack: [guard, pointer, guard, guard],
            locals: [guard; 4],
            module: [guard; 0x20],
            frames: [guard; 14],
            code: [0; 32],
        }
    }

    fn state(&self) -> usize {
        self.thread[0x10 / 8]
    }

    fn at(&self) -> [isize; 3] {
        let far = |field: usize, from: *const usize| self.thread[field / 8].wrapping_sub(from as usize) as isize / 8;
        [far(0x48, self.frames.as_ptr()), far(0x70, self.locals.as_ptr()), far(0x90, self.stack.as_ptr())]
    }
}

pub(super) fn in_a_child(image: impl FnOnce() -> usize, run: impl FnOnce(usize)) {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    end_without_a_window();
    coroq_base::logging::init_session().unwrap();
    crate::report::install();
    super::super::report_crashes();
    let base = image();
    register(base, &blake3::Hash::from_hex(crate::report::assertions::BUILD).unwrap());
    count_pictures_with(|| PICTURE.load(Ordering::Relaxed));
    run(base);
    coroq_base::logging::flush();
    end(0);
}

fn with_an_image(run: fn(&Image)) {
    in_a_child(|| Image::new().base, |base| run(&Image { base }));
}

pub(super) fn told_by_a_child(variables: &[(&str, &str)]) -> Told {
    let mut all: Vec<(&str, &OsStr)> = vec![(CHILD, "1".as_ref())];
    all.extend(variables.iter().map(|&(name, value)| (name, OsStr::new(value))));
    told_by_this_test(&all)
}

pub(super) fn ended_well(told: &Told) {
    assert_eq!((told.child.code, told.reports.len()), (Some(0), 0), "{}\n{}", told.child.stderr, told.log);
}

const NAMED: &str = "program 0x1234abcd at +0x10";
pub(super) const GOES_ON: &str = "read through an empty pointer (address ";
pub(super) const ROUND_AND_ROUND: &str = "again and again and does not come to its end";
pub(super) const CALL_ENDED: &str = "that call ended there and the game goes on";

fn reading_for(load: &Load, (pointer, offset): (usize, usize)) -> Script {
    let mut script = Script { offset, ..Script::reading(pointer) };
    if load.holder.is_an_element() {
        (script.stack[0], script.stack[1]) = (pointer, offset);
    }
    script
}

#[test]
fn a_script_that_reads_through_an_empty_pointer_goes_on_as_with_a_zero() {
    with_an_image(|image| {
        let nothing = vec![0u64; 0x2010];
        let from = (nothing.as_ptr() as usize).next_multiple_of(16);
        let mut kept = Vec::new();
        for load in &LOADS {
            for (pointer, offset) in nothing_for(load) {
                let mut script = Box::new(reading_for(load, (pointer, offset)));
                let object = from + (offset + load.field()).wrapping_neg() % 16;
                let mut zero = reading_for(load, (object, offset));
                assert_eq!(image.run(&mut zero, load.at, 0), Out::WentOn);
                assert_eq!(image.run(&mut script, load.at, 0), Out::WentOn, "{:#x} {pointer:#x}", load.at);
                assert_eq!((script.state(), script.at()), (zero.state(), zero.at()));
                let (held, result, left) = match load.holder {
                    Holder::OwnAddress | Holder::OwnObject => (1, 2, pointer),
                    Holder::Element | Holder::ElementAddress => (0, 0, 0),
                    _ => (1, 1, 0),
                };
                assert_eq!((script.stack[held], script.stack[result] as u32), (left, 0));
                script.stack[held] = zero.stack[held];
                assert_eq!(script.stack, zero.stack, "{:#x}", load.at);
                kept.push(script);
            }
        }
    });
    let told = told_by_a_child(&[]);
    ended_well(&told);
    assert_eq!(told.log.matches(GOES_ON).count(), LOADS.len() * 3, "{}", told.log);
    for load in &LOADS {
        let Read { address, .. } = Read::new(load, nothing_for(load)[1]);
        let line = format!("{NAMED}, {GOES_ON}{address:#x}) at title+{:#x}: it got 0, ", load.reads_at());
        assert!(told.log.contains(&line), "{line}\n{}", told.log);
    }
    assert!(!told.log.contains(CALL_ENDED) && !told.log.contains(ROUND_AND_ROUND), "{}", told.log);
}

fn operands_of(load: &BlockLoad, offset: usize, size: usize) -> usize {
    match load.operands {
        Operands::Bytes => offset | size << 8,
        Operands::Words => offset | size << 16,
        Operands::OnlySize => size,
    }
}

#[test]
fn a_block_copied_from_an_object_that_is_not_there_is_full_of_zeros() {
    with_an_image(|image| {
        let full = [0x0123_4567_89ab_cdefusize; 0x40];
        let mut kept = Vec::new();
        for load in &BLOCK_LOADS {
            for (size, pointer) in [(3, 0), (8, 0), (12, 0), (24, 0), (16, 0x40)] {
                let mut run = |pointer: usize| {
                    let offset = operands_of(load, OPERAND, size);
                    let script = Script { number: load.number, offset, ..Script::reading(pointer) };
                    let mut script = Box::new(script);
                    let before = script.stack;
                    assert_eq!(image.run(&mut script, load.before.0, 0), Out::WentOn, "{} {size}", load.number);
                    assert_eq!(script.at(), [7, 3, 1 + size.div_ceil(8) as isize]);
                    let [before, after] = [before, script.stack].map(|stack| stack.map(usize::to_le_bytes));
                    let [before, after] = [before.as_flattened(), after.as_flattened()].map(<[u8]>::to_vec);
                    assert_eq!((&after[..8], &after[8 + size..]), (&before[..8], &before[8 + size..]));
                    kept.push(script);
                    after[8..8 + size].to_vec()
                };
                assert!(!run(full.as_ptr() as usize).contains(&0));
                if pointer == 0 || load.fields.is_none() {
                    assert_eq!(run(pointer), vec![0; size], "{} {size} {pointer:#x}", load.number);
                }
            }
        }
    });
    let told = told_by_a_child(&[]);
    ended_well(&told);
    for load in &BLOCK_LOADS {
        let offset = if load.operands == Operands::OnlySize { 0 } else { OPERAND };
        let address = offset + load.fields.unwrap_or(0);
        let line = format!("{NAMED}, {GOES_ON}{address:#x}) at title+{:#x}: it got 0, ", load.calls_at());
        assert!(told.log.contains(&line), "{line}\n{}", told.log);
    }
    assert!(!told.log.contains(CALL_ENDED) && !told.log.contains(ROUND_AND_ROUND), "{}", told.log);
}

#[test]
fn each_block_load_goes_on_at_the_code_that_moves_the_stack_past_it() {
    for load in &BLOCK_LOADS {
        let calls = leads_to(load.before);
        assert_eq!(calls, load.call.0, "{}", load.number);
        let after = leads_to(load.call);
        assert!(after == MOVES_THE_STACK || RUNS_ON_PAST_A_BLOCK.contains(&after), "{} {after:#x}", load.number);
        assert!(SCRIPT_VM.body.contains(&load.before.0) && SCRIPT_VM.body.contains(&load.calls_at()));
    }
}

fn storing_a_block(pointer: usize) -> Script {
    let mut script = Script { number: BLOCK_STORE, offset: OPERAND | 1 << 8, ..Script::reading(1234) };
    script.stack[0] = pointer;
    script
}

#[test]
fn a_block_copied_into_an_object_that_is_not_there_ends_the_script_call() {
    with_an_image(|image| {
        let mut object = vec![0usize; 8];
        let there = object.as_mut_ptr() as usize - OPERAND % 8;
        assert_eq!(image.run(&mut storing_a_block(there), BLOCK_STORE_AT, 0), Out::WentOn);
        assert_eq!(object[OPERAND / 8], 1234);
        for _ in 0..100 {
            let mut script = storing_a_block(0);
            assert_eq!(image.run(&mut script, BLOCK_STORE_AT, 0), Out::Ended);
            assert_eq!((script.state() & 0xff) as u8, SCRIPT_VM.returned);
            assert_eq!((script.at(), script.stack[0]), ([-7, 1, 1], 0));
        }
    });
    let told = told_by_a_child(&[]);
    ended_well(&told);
    let at = format!("(address {OPERAND:#x}) at title+{BLOCK_STORE_CALLS_AT:#x}, in a script call the game made");
    let line = format!("{NAMED}, wrote through an empty pointer {at}: {CALL_ENDED}");
    assert!(told.log.contains(&line) && !told.log.contains(GOES_ON), "{}", told.log);
}

#[test]
fn sixteen_bytes_written_into_an_object_that_is_not_there_end_the_script_call() {
    with_an_image(|image| {
        for offset in [OPERAND, 8] {
            let mut script = Script { offset, depth: 3, stack: [0, 1, 2, 3], ..Script::reading(0) };
            assert_eq!(image.run(&mut script, WIDE_STORE, 0), Out::Ended);
            assert_eq!((script.at(), script.stack), ([-7, 1, 1], [0, 1, 2, 3]));
        }
    });
    let told = told_by_a_child(&[]);
    ended_well(&told);
    for offset in [OPERAND, 8] {
        let at = format!("(address {:#x}) at title+{WIDE_STORE_AT:#x}, in a script call the game made", offset + 8);
        assert!(told.log.contains(&format!("wrote through an empty pointer {at}: {CALL_ENDED}")), "{}", told.log);
    }
}

fn reads_16_bytes_from_nothing(image: &Image) {
    let base = image.base;
    let load = LOADS.iter().find(|load| load.is_wide()).unwrap();
    let mut script = reading_for(load, nothing_for(load)[1]);
    let _ = std::thread::spawn(move || Image { base }.run(&mut script, load.at, 0)).join();
}

#[test]
fn without_the_switch_16_bytes_that_are_not_aligned_end_the_run_with_its_report() {
    with_an_image(reads_16_bytes_from_nothing);
    for switch in [(SWITCH, "0"), ("COROQ_SCRIPT_FAULT", "1")] {
        let told = told_by_a_child(&[switch]);
        assert_eq!((told.child.code, told.reports.len()), (CRASHED, 1), "{}\n{}", told.child.stderr, told.log);
        let report = &told.reports[0];
        assert!(report.contains("cause: crash") && report.contains("\n  read at 0xffffffffffffffff: "), "{report}");
        assert!(!told.log.contains("title fault"), "{}", told.log);
    }
}

fn copies_a_block_from_nothing(image: &Image) {
    let base = image.base;
    let [load, ..] = &BLOCK_LOADS;
    let mut script = Script { number: load.number, offset: operands_of(load, OPERAND, 8), ..Script::reading(0) };
    let _ = std::thread::spawn(move || Image { base }.run(&mut script, load.before.0, 0)).join();
}

#[test]
fn without_the_switch_a_block_copied_from_nothing_ends_the_run_with_its_report() {
    with_an_image(copies_a_block_from_nothing);
    for switch in [(SWITCH, "0"), ("COROQ_SCRIPT_FAULT", "1")] {
        let told = told_by_a_child(&[switch]);
        assert_eq!((told.child.code, told.reports.len()), (CRASHED, 1), "{}\n{}", told.child.stderr, told.log);
        let report = &told.reports[0];
        assert!(report.contains("cause: crash") && report.contains("\n  read at 0x2c: "), "{report}");
        assert!(!told.log.contains("title fault"), "{}", told.log);
    }
}

#[test]
fn a_block_that_no_script_copied_from_nothing_is_a_crash_with_its_report() {
    with_an_image(|image| {
        let copy: extern "C" fn(*mut u8, usize, usize) = unsafe { std::mem::transmute(image.base + COPIED_ELSEWHERE) };
        let _ = std::thread::spawn(move || copy([0u8; 8].as_mut_ptr(), OBJECT_FIELD, 8)).join();
    });
    let told = told_by_a_child(&[]);
    assert_eq!((told.child.code, told.reports.len()), (CRASHED, 1), "{}\n{}", told.child.stderr, told.log);
    assert!(told.reports[0].contains("\n  read at 0x2c: "), "{}", told.reports[0]);
    assert!(!told.log.contains("title fault"), "{}", told.log);
}

#[test]
fn a_script_that_reads_it_for_ever_is_ended_and_the_others_go_on() {
    with_an_image(|image| {
        let started = Instant::now();
        let mut round = Script::reading(OBJECT_FIELD);
        assert_eq!(image.run(&mut round, READ_32, image.base + READ_32), Out::Ended);
        assert_eq!((round.state() & 0xff) as u8, SCRIPT_VM.returned);
        assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
        assert_eq!(image.run(&mut round, READ_32, 0), Out::Ended);
        assert_eq!(image.run(&mut Script::reading(OBJECT_FIELD), READ_32, 0), Out::WentOn);
    });
    let told = told_by_a_child(&[]);
    ended_well(&told);
    assert_eq!(told.log.matches(ROUND_AND_ROUND).count(), 1, "{}", told.log);
    assert_eq!(told.log.matches(CALL_ENDED).count(), 2, "{}", told.log);
    let line = format!("{NAMED}, reads through an empty pointer at title+0x3de5030 {ROUND_AND_ROUND}");
    assert!(told.log.contains(&line), "{}", told.log);
}

#[test]
fn a_call_that_ends_gives_back_its_frames_and_answers_zero() {
    with_an_image(|image| {
        for _ in 0..100 {
            let mut script = Script::reading(OBJECT_FIELD);
            assert_eq!(image.run(&mut script, ANOTHER_READ, 0), Out::Ended);
            assert_eq!((script.state() & 0xff) as u8, SCRIPT_VM.returned);
            assert_eq!(script.at(), [-7, 1, 1]);
            assert_eq!((script.stack[0], script.stack[1]), (0, OBJECT_FIELD));
        }
    });
    let told = told_by_a_child(&[]);
    ended_well(&told);
    let line = format!("{NAMED}, read through an empty pointer (address 0x2c) at title+0x3de5ce8, in a script call");
    assert!(told.log.contains(&line) && told.log.contains(CALL_ENDED), "{}", told.log);
}

fn dividing_by(number: usize) -> Script {
    let mut script = Script::reading(number);
    script.stack[0] = 7;
    script
}

#[test]
fn a_script_that_divides_by_zero_ends_its_call() {
    with_an_image(|image| {
        let mut kept = Vec::new();
        for division in &DIVISIONS {
            let mut divide = |by: usize| {
                let mut script = Box::new(dividing_by(by));
                let out = image.run(&mut script, division.at, 0);
                let left = (out, script.at(), script.stack[0]);
                kept.push(script);
                left
            };
            assert_eq!(divide(4), (Out::WentOn, [7, 3, 1], division.gives as usize), "{}", division.number);
            assert_eq!(divide(1 << 32).0 == Out::WentOn, division.bytes == 8, "{}", division.number);
            for _ in 0..3 {
                assert_eq!(divide(0), (Out::Ended, [-7, 1, 1], 0), "{}", division.number);
            }
        }
        assert!(kept.iter().all(|script| (script.state() & 0xff) as u8 != 0));
    });
    let told = told_by_a_child(&[]);
    ended_well(&told);
    for division in &DIVISIONS {
        let at = format!("at title+{:#x}, in a script call the game made", division.divides_at());
        assert!(told.log.contains(&format!("{NAMED}, divided by zero {at}: {CALL_ENDED}")), "{at}\n{}", told.log);
    }
}

fn divided_by_zero_ends_the_run(variables: &[(&str, &str)]) {
    let told = told_by_a_child(variables);
    assert_eq!((told.child.code, told.reports.len()), (CRASHED, 1), "{}\n{}", told.child.stderr, told.log);
    let report = &told.reports[0];
    assert!(report.contains("cause: crash") && report.contains("exception: 0xC0000094 "), "{report}");
    assert!(!told.log.contains("title fault"), "{}", told.log);
}

pub(super) fn chosen() -> usize {
    std::env::var(CHOSEN).unwrap().parse().unwrap()
}

#[test]
fn without_the_switch_a_division_by_zero_ends_the_run_with_its_report() {
    with_an_image(|image| {
        let (base, at) = (image.base, DIVISIONS[chosen()].at);
        let _ = std::thread::spawn(move || Image { base }.run(&mut dividing_by(0), at, 0)).join();
    });
    for i in 0..DIVISIONS.len() {
        divided_by_zero_ends_the_run(&[(SWITCH, "0"), (CHOSEN, &i.to_string())]);
    }
    divided_by_zero_ends_the_run(&[("COROQ_SCRIPT_FAULT", "1"), (CHOSEN, "0")]);
}

#[test]
fn a_division_by_zero_that_no_script_made_is_a_crash_with_its_report() {
    with_an_image(|image| {
        let divide: extern "C" fn(i32, i32) -> i32 = unsafe { std::mem::transmute(image.base + DIVIDED_ELSEWHERE) };
        assert_eq!(divide(7, 4), 1);
        let _ = std::thread::spawn(move || divide(7, 0)).join();
    });
    divided_by_zero_ends_the_run(&[]);
}

fn asked_for_ever(image: &Image, at: usize, script: fn() -> Script) {
    let base = image.base;
    let _ = std::thread::spawn(move || {
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
        for _ in 0..1_000_000 {
            Image { base }.run(&mut script(), at, 0);
        }
    })
    .join();
}

fn ended_for_ever(at: usize) -> String {
    let told = told_by_a_child(&[]);
    assert_eq!((told.child.code, told.reports.len()), (CRASHED, 1), "{}\n{}", told.child.stderr, told.log);
    assert!(told.reports[0].contains(&format!("\nscript: {NAMED}")), "{}", told.reports[0]);
    let line = format!("again and again, at title+{at:#x}: the run ends there");
    assert!(told.log.contains(&line), "{}", told.log);
    told.reports[0].clone()
}

#[test]
fn calls_that_end_for_ever_end_the_run_with_a_report() {
    with_an_image(|image| asked_for_ever(image, ANOTHER_READ, || Script::reading(OBJECT_FIELD)));
    ended_for_ever(0x3de5ce8);
}

#[test]
fn a_division_by_zero_asked_for_ever_ends_the_run_with_a_report() {
    with_an_image(|image| asked_for_ever(image, DIVISIONS[0].at, || dividing_by(0)));
    let report = ended_for_ever(DIVISIONS[0].divides_at());
    assert!(report.contains("exception: 0xC0000094 "), "{report}");
}

#[test]
fn a_slow_round_is_ended_after_a_second_without_a_new_picture() {
    with_an_image(|image| {
        let turn = Duration::from_millis(5);
        let mut round = Script::reading(OBJECT_FIELD);
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(1_500) {
            PICTURE.fetch_add(1, Ordering::Relaxed);
            assert_eq!(image.run(&mut round, READ_32, 0), Out::WentOn);
            std::thread::sleep(turn);
        }
        let started = Instant::now();
        while image.run(&mut round, READ_32, 0) == Out::WentOn {
            assert!(started.elapsed() < Duration::from_secs(5));
            std::thread::sleep(turn);
        }
        assert!(started.elapsed() > Duration::from_millis(900), "{:?}", started.elapsed());
    });
    let told = told_by_a_child(&[]);
    ended_well(&told);
    assert_eq!(told.log.matches(ROUND_AND_ROUND).count(), 1, "{}", told.log);
}

#[test]
fn the_switch_ends_the_script_call_at_its_first_read_as_before() {
    with_an_image(|image| {
        for load in &LOADS {
            let mut script = reading_for(load, nothing_for(load)[if load.is_wide() { 2 } else { 1 }]);
            let before = script.stack;
            assert_eq!(image.run(&mut script, load.at, 0), Out::Ended, "{:#x}", load.at);
            assert_eq!((script.stack, script.at()), (before, [7, 3, 2]));
        }
    });
    let told = told_by_a_child(&[(SWITCH, "0")]);
    ended_well(&told);
    assert!(told.log.contains(CALL_ENDED) && !told.log.contains("it got 0"), "{}", told.log);
    assert!(told.log.contains(&format!("{NAMED}, read through an empty pointer (address 0x2c)")), "{}", told.log);
}

#[test]
fn the_same_read_at_another_address_is_a_crash_with_its_report() {
    with_an_image(|image| {
        let read: extern "C" fn(usize) -> u32 = unsafe { std::mem::transmute(image.base + ELSEWHERE) };
        let _ = std::thread::spawn(move || read(OBJECT_FIELD)).join();
    });
    let told = told_by_a_child(&[]);
    assert_eq!((told.child.code, told.reports.len()), (CRASHED, 1), "{}\n{}", told.child.stderr, told.log);
    let report = &told.reports[0];
    assert!(report.contains("cause: crash") && report.contains("\n  read at 0x2c: "), "{report}");
    assert!(!told.log.contains("title fault"), "{}", told.log);
    assert!(!report.contains("script"), "{report}");
}

#[test]
fn a_crash_in_a_script_names_it_in_its_report() {
    with_an_image(|image| {
        let base = image.base;
        let _ = std::thread::spawn(move || Image { base }.run(&mut Script::reading(OBJECT_FIELD), READ_32, 0)).join();
    });
    let told = told_by_a_child(&[("COROQ_SCRIPT_FAULT", "1")]);
    assert_eq!((told.child.code, told.reports.len()), (CRASHED, 1), "{}\n{}", told.child.stderr, told.log);
    let (report, script) = (&told.reports[0], format!("script: {NAMED}, called from 0x1234abcd at +0x18"));
    assert!(report.contains("cause: crash") && report.contains(&format!("\n{script}\n")), "{report}");
    assert!(!report.contains("script faults: "), "{report}");
    assert!(told.child.stderr.contains(&script), "{}", told.child.stderr);
}

#[test]
fn a_later_crash_tells_what_the_scripts_met_before() {
    with_an_image(|image| {
        for _ in 0..3 {
            assert_eq!(image.run(&mut Script::reading(OBJECT_FIELD), READ_32, 0), Out::WentOn);
        }
        let read: extern "C" fn(usize) -> u32 = unsafe { std::mem::transmute(image.base + ELSEWHERE) };
        let _ = std::thread::spawn(move || read(OBJECT_FIELD)).join();
    });
    let told = told_by_a_child(&[]);
    assert_eq!((told.child.code, told.reports.len()), (CRASHED, 1), "{}\n{}", told.child.stderr, told.log);
    let line = format!(
        "\nscript faults: 3 reads through an empty pointer got 0, 0 script calls ended, the last in {NAMED}\n"
    );
    assert!(told.reports[0].contains(&line), "{}", told.reports[0]);
}
