// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::{self, Write as _};
use std::ops::Range;
use std::ptr::null_mut;

use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, IMAGE_RUNTIME_FUNCTION_ENTRY, RtlLookupFunctionEntry, RtlVirtualUnwind, UNW_FLAG_NHANDLER,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadStackLimits;

use super::describe::{Place, is_code, module_of, readable_from};

pub(crate) const MAX_FRAMES: usize = 64;
const MOST_GUESSES: usize = 24;
const SCANNED_WORDS: usize = 0x2000;
const START_ROOM: usize = 0x4000;
const LONGEST_CALL: usize = 8;
const LONGEST_EPILOGUE: usize = 32;
const LONGEST_CHAIN: usize = 8;

type Function = *const IMAGE_RUNTIME_FUNCTION_ENTRY;

#[repr(C, align(16))]
pub(crate) struct AlignedContext(pub(crate) CONTEXT);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    Start,
    Deep,
    Untold(usize),
    NotCode(usize),
    NoCaller(u64),
    Outside(usize, usize),
    Unreadable(usize, usize),
    Backwards(usize, usize),
    Misfit(usize),
}

impl End {
    pub(crate) fn whole(self) -> bool {
        matches!(self, End::Start | End::Deep)
    }

    pub(crate) fn damaged(self) -> bool {
        !self.whole() && !matches!(self, End::Untold(_))
    }
}

impl fmt::Display for End {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.damaged() {
            f.write_str("the stack is damaged: ")?;
        }
        match *self {
            End::Start => f.write_str("the backtrace is whole"),
            End::Deep => write!(f, "the backtrace stops after {MAX_FRAMES} calls"),
            End::Untold(at) => write!(f, "the backtrace stops at #{at}: this code has no unwind data"),
            End::NotCode(at) => write!(f, "#{at} is not code"),
            End::NoCaller(top) => write!(f, "#0 is not code, and {top:#x} on top of the stack is no return address"),
            End::Outside(at, sp) => write!(f, "at #{at} the stack pointer, {sp:#x}, is outside the thread's stack"),
            End::Unreadable(at, sp) => write!(f, "at #{at} the stack pointer, {sp:#x}, is on memory that cannot be read"),
            End::Backwards(at, sp) => write!(f, "after #{at} the stack pointer goes back, to {sp:#x}"),
            End::Misfit(at) => write!(f, "the frame of #{at} reaches outside the thread's stack"),
        }
    }
}

pub(super) struct Walk {
    state: AlignedContext,
    stack: Range<usize>,
    readable: Range<usize>,
    last: Option<usize>,
    given: usize,
    end: Option<End>,
}

impl Walk {
    pub(super) fn new(context: CONTEXT, low: usize, high: usize) -> Walk {
        let (stack, sp) = (low..high, context.Rsp as usize);
        let readable = readable_from(if stack.contains(&sp) { sp } else { low }, high);
        Walk { state: AlignedContext(context), stack, readable, last: None, given: 0, end: None }
    }

    pub(super) fn end(&self) -> End {
        self.end.unwrap_or(End::Deep)
    }

    pub(super) fn guesses(&self) -> impl Iterator<Item = (usize, u64)> {
        let at = |i: usize| match self.last {
            Some(sp) => sp.max(self.readable.start).next_multiple_of(8) + 8 * i,
            None => self.readable.end.wrapping_sub(8 * (i + 1)),
        };
        (0..SCANNED_WORDS)
            .map(at)
            .map_while(|at| word_in(&self.readable, at).map(|word| (at, word)))
            .filter(|&(_, word)| follows_a_call(word))
            .take(MOST_GUESSES)
    }

    fn caller(&mut self) -> Result<u64, End> {
        let at = self.given - 1;
        let c = &mut self.state.0;
        let sp = c.Rsp as usize;
        if !self.stack.contains(&sp) {
            return Err(End::Outside(at, sp));
        }
        self.last = Some(sp);
        let mut base = 0u64;
        let function = unsafe { RtlLookupFunctionEntry(c.Rip, &mut base, null_mut()) };
        if function.is_null() {
            let top = word_in(&self.readable, sp).ok_or(End::Unreadable(at, sp))?;
            let returns = || is_code(top as usize) && (follows_a_call(top) || module_of(c.Rip as usize).is_some());
            match (at, is_code(c.Rip as usize)) {
                (0, true) if returns() || is_a_return(c.Rip) => {}
                (0, false) if follows_a_call(top) => {}
                (_, true) => return Err(End::Untold(at)),
                (0, false) => return Err(End::NoCaller(top)),
                (_, false) => return Err(End::NotCode(at)),
            }
            c.Rip = top;
            c.Rsp += 8;
            return Ok(top);
        }
        let (low, high) = (self.readable.start as u64, self.readable.end as u64);
        let fits = unsafe {
            epilogue_fits(base, function, c, low, high).unwrap_or_else(|| frame_fits(base, function, c, low, high))
        };
        if !fits {
            return Err(if self.readable.contains(&sp) { End::Misfit(at) } else { End::Unreadable(at, sp) });
        }
        let (mut handler, mut frame) = (null_mut(), 0u64);
        unsafe { RtlVirtualUnwind(UNW_FLAG_NHANDLER, base, c.Rip, function, c, &mut handler, &mut frame, null_mut()) };
        let next = c.Rsp as usize;
        if next <= sp {
            return Err(End::Backwards(at, next));
        }
        if c.Rip == 0 && self.stack.end.saturating_sub(next) <= START_ROOM {
            return Err(End::Start);
        }
        Ok(c.Rip)
    }
}

impl Iterator for Walk {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        let next = match self.given {
            _ if self.end.is_some() => return None,
            0 => Ok(self.state.0.Rip),
            MAX_FRAMES => Err(End::Deep),
            _ => self.caller(),
        };
        self.given += 1;
        next.map_err(|end| self.end = Some(end)).ok()
    }
}

fn stack_of_this_thread() -> Range<usize> {
    let (mut low, mut high) = (0usize, 0usize);
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
    low..high
}

pub(super) fn callers_of(context: &CONTEXT) -> impl Iterator<Item = CONTEXT> {
    let stack = stack_of_this_thread();
    let mut walk = Walk::new(*context, stack.start, stack.end);
    walk.next();
    std::iter::from_fn(move || walk.next().map(|_| walk.state.0))
}

pub(crate) fn frames_while(context: CONTEXT, stack: Range<usize>, most: usize, mut goes_on: impl FnMut(u64) -> bool) -> Vec<u64> {
    let (mut walk, mut frames) = (Walk::new(context, stack.start, stack.end), Vec::with_capacity(most));
    while frames.len() < most
        && let Some(pc) = walk.next()
    {
        frames.push(pc);
        if !goes_on(pc) {
            break;
        }
    }
    frames
}

pub(crate) struct Stack {
    pub(crate) frames: Vec<u64>,
    guesses: Vec<(usize, u64)>,
    end: End,
}

impl Stack {
    pub(crate) fn new() -> Stack {
        Stack { frames: Vec::with_capacity(MAX_FRAMES), guesses: Vec::with_capacity(MOST_GUESSES), end: End::Start }
    }

    pub(crate) fn of_this_thread(context: &CONTEXT) -> Stack {
        let (limits, mut stack) = (stack_of_this_thread(), Stack::new());
        stack.walk(*context, limits.start, limits.end);
        stack
    }

    pub(crate) fn hold(&mut self, frames: &[u64]) {
        self.frames.clear();
        self.guesses.clear();
        self.frames.extend_from_slice(frames);
        self.end = End::Start;
    }

    pub(crate) fn walk(&mut self, context: CONTEXT, low: usize, high: usize) {
        self.hold(&[]);
        let mut walk = Walk::new(context, low, high);
        self.frames.extend(&mut walk);
        self.end = walk.end();
        if !self.end.whole() {
            self.guesses.extend(walk.guesses());
            self.guesses.sort_unstable();
        }
    }

    pub(crate) fn damaged(&self) -> bool {
        self.end.damaged()
    }

    pub(crate) fn write_rest(&self, out: &mut String, indent: &str, name: impl Fn(u64) -> String) {
        if self.end.whole() {
            return;
        }
        let _ = writeln!(out, "{indent}{}", self.end);
        if !self.guesses.is_empty() {
            let _ = writeln!(out, "{indent}a guess, the addresses found on the stack that follow a call:");
        }
        for &(at, pc) in &self.guesses {
            let name = name(pc);
            let gap = if name.is_empty() { "" } else { "  " };
            let _ = writeln!(out, "{indent}  {at:#x}  {}{gap}{name}", Place(pc as usize));
        }
    }
}

fn word_in(readable: &Range<usize>, at: usize) -> Option<u64> {
    readable.contains(&at).then(|| diagnostic_bytes(at))?.map(u64::from_le_bytes)
}

fn follows_a_call(address: u64) -> bool {
    let mut base = 0u64;
    !unsafe { RtlLookupFunctionEntry(address, &mut base, null_mut()) }.is_null()
        && diagnostic_bytes((address as usize).wrapping_sub(LONGEST_CALL)).is_some_and(|code| ends_a_call(&code))
}

fn ends_a_call(code: &[u8; LONGEST_CALL]) -> bool {
    let through_operand = |at: usize| {
        let (operand, base) = (code[at + 1], code.get(at + 2).map_or(0, |sib| sib & 7));
        let (mode, register) = (operand >> 6, operand & 7);
        let indexed = mode != 3 && register == 4;
        let displacement = match mode {
            0 if register == 5 || indexed && base == 5 => 4,
            1 => 1,
            2 => 4,
            _ => 0,
        };
        code[at] == 0xFF && operand >> 3 & 7 == 2 && at + 2 + usize::from(indexed) + displacement == LONGEST_CALL
    };
    code[LONGEST_CALL - 5] == 0xE8 || (0..LONGEST_CALL - 1).any(through_operand)
}

fn is_a_return(address: u64) -> bool {
    matches!(diagnostic_bytes(address as usize), Some([0xC3 | 0xC2, _] | [0xF3, 0xC3]))
}

unsafe fn epilogue_fits(base: u64, function: Function, c: &CONTEXT, low: u64, high: u64) -> Option<bool> {
    let code: [u8; LONGEST_EPILOGUE] = diagnostic_bytes(c.Rip as usize)?;
    let near = |at: usize| i64::from(code[at] as i8);
    let far = |at: usize| i64::from(i32::from_le_bytes([code[at], code[at + 1], code[at + 2], code[at + 3]]));
    let frame = unsafe { *info_of(base, function).add(3) } & 0xF;
    let based = |prefix: u8, operand: u8| frame != 0 && frame == (prefix & 1) << 3 | operand & 7;
    let (mut at, from) = match code {
        [0x48, 0x83, 0xC4, ..] => (4, c.Rsp.wrapping_add_signed(near(3))),
        [0x48, 0x81, 0xC4, ..] => (7, c.Rsp.wrapping_add_signed(far(3))),
        [prefix @ (0x48 | 0x49), 0x8D, operand @ 0x60..=0x67, ..] if based(prefix, operand) => {
            (4, held_by(c, frame).wrapping_add_signed(near(3)))
        }
        [prefix @ (0x48 | 0x49), 0x8D, operand @ 0xA0..=0xA7, ..] if based(prefix, operand) => {
            (7, held_by(c, frame).wrapping_add_signed(far(3)))
        }
        _ => (0, c.Rsp),
    };
    let (mut words, mut kept) = (1, true);
    while at + LONGEST_CALL <= LONGEST_EPILOGUE
        && let Some(bytes) = match code[at..] {
            [0x58..=0x5F, ..] => Some(1),
            [0x40..=0x4F, 0x58..=0x5F, ..] => Some(2),
            _ => None,
        }
    {
        let into_rsp = code[at + bytes - 1] == 0x5C && (bytes == 1 || code[at] & 1 == 0);
        (at, words, kept) = (at + bytes, words + 1, kept && !into_rsp);
    }
    let next = c.Rip.wrapping_add(at as u64);
    let leaves = match code[at..] {
        [0xC3 | 0xC2, ..] | [0xF3, 0xC3, ..] | [0xFF, 0x25, ..] => true,
        [0x48..=0x4F, 0xFF, operand, ..] => operand & 0x38 == 0x20,
        [0xEB, ..] => unsafe { is_outside(base, function, next.wrapping_add_signed(2 + near(at + 1))) },
        [0xE9, ..] => unsafe { is_outside(base, function, next.wrapping_add_signed(5 + far(at + 1))) },
        _ => false,
    };
    leaves.then(|| kept && from >= low && from.checked_add(8 * words).is_some_and(|end| end <= high))
}

unsafe fn is_outside(base: u64, function: Function, target: u64) -> bool {
    let mut its_base = 0u64;
    let its = unsafe { RtlLookupFunctionEntry(target, &mut its_base, null_mut()) };
    if its.is_null() {
        return true;
    }
    let (first, its_first) = unsafe { (first_part(base, function), first_part(its_base, its)) };
    its_first != first || target == first
}

unsafe fn first_part(base: u64, mut function: Function) -> u64 {
    for _ in 0..LONGEST_CHAIN {
        match unsafe { parent_of(info_of(base, function)) } {
            Some(parent) => function = parent,
            None => break,
        }
    }
    base + u64::from(unsafe { (*function).BeginAddress })
}

pub(super) fn start_of(pc: u64) -> Option<usize> {
    let mut base = 0u64;
    let function = unsafe { RtlLookupFunctionEntry(pc, &mut base, null_mut()) };
    (!function.is_null()).then(|| unsafe { first_part(base, function) } as usize)
}

unsafe fn info_of(base: u64, function: Function) -> *const u8 {
    (base + u64::from(unsafe { (*function).Anonymous.UnwindInfoAddress })) as *const u8
}

unsafe fn parent_of(info: *const u8) -> Option<Function> {
    let (head, count) = unsafe { (*info, usize::from(*info.add(2))) };
    (head >> 3 & 4 != 0).then(|| unsafe { info.add(4 + 2 * count.next_multiple_of(2)) }.cast())
}

pub(crate) unsafe fn frame_fits(base: u64, function: Function, c: &CONTEXT, low: u64, high: u64) -> bool {
    let fits = |from: u64, bytes: u64| from >= low && from.checked_add(bytes).is_some_and(|end| end <= high);
    let (mut sp, mut frame) = (c.Rsp, None);
    let mut function = function;
    for _ in 0..LONGEST_CHAIN {
        let ran = c.Rip.wrapping_sub(base + u64::from(unsafe { (*function).BeginAddress }));
        let info = unsafe { info_of(base, function) };
        let [_, prologue, count, register] = unsafe { info.cast::<[u8; 4]>().read() };
        let (parent, count) = (unsafe { parent_of(info) }, usize::from(count));
        let codes = unsafe { info.add(4) }.cast::<u16>();
        let slot = |i: usize| u64::from(unsafe { codes.add(i).read_unaligned() });
        let far = |i: usize| slot(i) | slot(i + 1) << 16;
        let set = held_by(c, register & 0xF).wrapping_sub(u64::from(register >> 4) * 16);
        let mut set_ran = parent.is_some() || ran >= u64::from(prologue);
        let mut i = 0;
        while !set_ran && i < count {
            set_ran = slot(i) >> 8 & 0xF == 3 && ran >= slot(i) & 0xFF;
            i += slots_of(slot(i));
        }
        let frame = *frame.get_or_insert(if register & 0xF != 0 && set_ran { set } else { c.Rsp });
        let mut i = 0;
        while i < count {
            let (code, at) = (slot(i), i + 1);
            i += slots_of(code);
            if ran < code & 0xFF {
                continue;
            }
            let (op, more) = (code >> 8 & 0xF, code >> 12);
            let fit = match op {
                0 => fits(sp, 8),
                4 => fits(frame.wrapping_add(slot(at) * 8), 8),
                5 => fits(frame.wrapping_add(far(at)), 8),
                8 => fits(frame.wrapping_add(slot(at) * 16), 16),
                9 => fits(frame.wrapping_add(far(at)), 16),
                10 => return fits(sp, 40 + more * 8),
                1..=3 | 6 | 7 => true,
                _ => false,
            };
            if !fit {
                return false;
            }
            sp = match op {
                0 => sp.wrapping_add(8),
                1 if more == 0 => sp.wrapping_add(slot(at) * 8),
                1 => sp.wrapping_add(far(at)),
                2 => sp.wrapping_add(more * 8 + 8),
                3 => set,
                _ => sp,
            };
        }
        match parent {
            Some(parent) => function = parent,
            None => return fits(sp, 8),
        }
    }
    false
}

fn slots_of(code: u64) -> usize {
    match (code >> 8 & 0xF, code >> 12) {
        (1, 0) | (4 | 6 | 8, _) => 2,
        (1 | 5 | 7 | 9, _) => 3,
        _ => 1,
    }
}

fn held_by(c: &CONTEXT, register: u8) -> u64 {
    match register {
        0 => c.Rax,
        1 => c.Rcx,
        2 => c.Rdx,
        3 => c.Rbx,
        4 => c.Rsp,
        5 => c.Rbp,
        6 => c.Rsi,
        7 => c.Rdi,
        8 => c.R8,
        9 => c.R9,
        10 => c.R10,
        11 => c.R11,
        12 => c.R12,
        13 => c.R13,
        14 => c.R14,
        _ => c.R15,
    }
}

pub(crate) fn diagnostic_read(address: usize, bytes: &mut [u8]) -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    if address == 0 || address.checked_add(bytes.len()).is_none() {
        return false;
    }
    let mut copied = 0;
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            address as *const _,
            bytes.as_mut_ptr().cast(),
            bytes.len(),
            &mut copied,
        )
    };
    ok != 0 && copied == bytes.len()
}

pub(crate) fn diagnostic_bytes<const N: usize>(address: usize) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    diagnostic_read(address, &mut bytes).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::super::describe::describe_memory;
    use super::*;
    use windows_sys::Win32::System::Diagnostics::Debug::{RtlAddFunctionTable, RtlCaptureContext, RtlDeleteFunctionTable};
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_GUARD, PAGE_READWRITE, VirtualAlloc, VirtualFree,
    };

    const PAGE: usize = 0x1000;
    const UNWIND_INFO: usize = 0x100;
    const TABLE: usize = 0x200;
    const PUSHED: u64 = 1;
    const GROWN: u64 = 5;
    const AFTER_CALL: u64 = 0x20;
    const NO_CALL: u64 = 0x30;
    const FUNCTION_END: u32 = 0x40;
    const NOT_IN_TABLE: u64 = 0x80;
    const NEAR_END: usize = 24;
    const FAR_END: usize = 0x1FFF;
    const WALKS: usize = 20_000;

    struct Code(usize);

    impl Code {
        fn new() -> Code {
            let page = unsafe { VirtualAlloc(null_mut(), PAGE, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE) };
            assert!(!page.is_null());
            let code = Code(page as usize);
            code.write(0, &[0x55, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8D, 0x6C, 0x24, 0x10]);
            code.write(AFTER_CALL as usize - 5, &[0xE8, 0, 0, 0, 0]);
            code.write(UNWIND_INFO, &[1, 0x0A, 3, 0x15, 0x0A, 0x03, 0x05, 0x32, 0x01, 0x50]);
            let entry = [0, FUNCTION_END, UNWIND_INFO as u32];
            code.write(TABLE, entry.map(u32::to_le_bytes).as_flattened());
            assert!(unsafe { RtlAddFunctionTable(code.table(), 1, code.0 as u64) });
            code
        }

        fn write(&self, at: usize, bytes: &[u8]) {
            unsafe { ((self.0 + at) as *mut u8).copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) };
        }

        fn table(&self) -> Function {
            (self.0 + TABLE) as *const _
        }

        fn at(&self, offset: u64) -> u64 {
            self.0 as u64 + offset
        }
    }

    impl Drop for Code {
        fn drop(&mut self) {
            unsafe {
                RtlDeleteFunctionTable(self.table());
                VirtualFree(self.0 as *mut _, 0, MEM_RELEASE);
            }
        }
    }

    struct Calls {
        code: Code,
        words: Vec<u64>,
        rip: u64,
        rsp: usize,
        rbp: u64,
    }

    impl Calls {
        fn two_deep() -> Calls {
            let mut calls = Calls { code: Code::new(), words: vec![0; FAR_END + 1], rip: 0, rsp: 4, rbp: 0 };
            calls.rip = calls.code.at(AFTER_CALL);
            calls.rbp = calls.slot(6);
            calls.words[8] = calls.slot(12);
            calls.words[9] = calls.code.at(AFTER_CALL);
            calls
        }

        fn slot(&self, index: usize) -> u64 {
            &raw const self.words[index] as u64
        }

        fn walked_from(&self, rsp: u64, high: usize) -> Stack {
            let mut context: CONTEXT = unsafe { std::mem::zeroed() };
            (context.Rip, context.Rsp, context.Rbp) = (self.rip, rsp, self.rbp);
            let mut stack = Stack::new();
            stack.walk(context, self.slot(0) as usize, high);
            stack
        }

        fn walked(&self) -> Stack {
            self.walked_from(self.slot(self.rsp), self.slot(NEAR_END) as usize)
        }
    }

    fn told(stack: &Stack) -> String {
        let mut text = String::new();
        stack.write_rest(&mut text, "  ", |_| String::new());
        text
    }

    #[test]
    fn a_whole_stack_is_walked_to_the_start_of_its_thread() {
        let mut context = AlignedContext(unsafe { std::mem::zeroed() });
        unsafe { RtlCaptureContext(&mut context.0) };
        let stack = Stack::of_this_thread(&context.0);
        assert_eq!(stack.end, End::Start);
        assert!(stack.frames.len() > 4);
        assert!(stack.frames[1..].iter().all(|&pc| follows_a_call(pc)));
        assert_eq!(told(&stack), "");
        assert!(!stack.damaged());

        let mut calls = Calls::two_deep();
        assert_eq!((calls.walked().frames, calls.walked().end), (vec![calls.rip; 2], End::Start));
        for (at, rsp) in [(0, 9), (PUSHED, 8), (GROWN, 4)] {
            (calls.rip, calls.rsp) = (calls.code.at(at), rsp);
            calls.rbp = calls.slot(12);
            assert_eq!(calls.walked().end, End::Start, "stopped at +{at:#x} of its first instructions");
            calls.words[8] = calls.slot(12);
            assert_eq!(calls.walked().frames.len(), 2);
        }
    }

    #[test]
    fn each_caller_comes_with_the_stack_it_has_after_its_call() {
        let mut context = AlignedContext(unsafe { std::mem::zeroed() });
        unsafe { RtlCaptureContext(&mut context.0) };
        let frames = Stack::of_this_thread(&context.0).frames;
        let callers: Vec<CONTEXT> = callers_of(&context.0).collect();
        assert_eq!(callers.iter().map(|caller| caller.Rip).collect::<Vec<_>>(), frames[1..]);
        for caller in callers {
            assert_eq!(diagnostic_bytes(caller.Rsp as usize - 8), Some(caller.Rip.to_le_bytes()));
        }
    }

    #[test]
    fn the_stack_of_a_fiber_is_whole_too() {
        use std::ffi::c_void;
        use windows_sys::Win32::System::Threading::{ConvertThreadToFiber, CreateFiber, DeleteFiber, SwitchToFiber};

        struct Fibers {
            from: *mut c_void,
            seen: Option<Stack>,
        }

        unsafe extern "system" fn look(fibers: *mut c_void) {
            let fibers = unsafe { &mut *fibers.cast::<Fibers>() };
            let mut context = AlignedContext(unsafe { std::mem::zeroed() });
            unsafe { RtlCaptureContext(&mut context.0) };
            fibers.seen = Some(Stack::of_this_thread(&context.0));
            unsafe { SwitchToFiber(fibers.from) };
        }

        let ends = std::thread::spawn(|| unsafe {
            let mut fibers = Fibers { from: ConvertThreadToFiber(null_mut()), seen: None };
            let mut context = AlignedContext(std::mem::zeroed());
            RtlCaptureContext(&mut context.0);
            let own = Stack::of_this_thread(&context.0).end;
            let fiber = CreateFiber(0, Some(look), (&raw mut fibers).cast());
            assert!(!fibers.from.is_null() && !fiber.is_null());
            SwitchToFiber(fiber);
            DeleteFiber(fiber);
            (own, fibers.seen.map(|stack| stack.end))
        });
        assert_eq!(ends.join().unwrap(), (End::Start, Some(End::Start)));
    }

    #[test]
    fn a_frame_register_is_trusted_from_the_instruction_that_sets_it() {
        let mut calls = Calls::two_deep();
        calls.rbp = 0x10;
        assert_eq!((calls.walked().frames.len(), calls.walked().end), (1, End::Misfit(0)));
        calls.rip = calls.code.at(GROWN);
        assert_eq!((calls.walked().frames.len(), calls.walked().end), (2, End::Start));
        calls.words[8] = 0x10;
        assert_eq!((calls.walked().frames.len(), calls.walked().end), (2, End::Misfit(1)));
        assert!(told(&calls.walked()).starts_with("  the stack is damaged: the frame of #1 reaches outside"));
    }

    #[test]
    fn an_overwritten_return_address_ends_the_backtrace_and_the_rest_is_a_guess() {
        let mut calls = Calls::two_deep();
        calls.words[12] = calls.code.at(NO_CALL);
        calls.words[13] = calls.code.at(AFTER_CALL);
        for data in [0, 3, calls.slot(1), u64::MAX] {
            calls.words[9] = data;
            let high = calls.slot(if data == 0 { FAR_END } else { NEAR_END });
            let stack = calls.walked_from(calls.slot(4), high as usize);
            assert_eq!((&stack.frames, stack.end), (&vec![calls.rip, data], End::NotCode(1)));
            assert_eq!(stack.guesses, [(calls.slot(13) as usize, calls.code.at(AFTER_CALL))]);
            let text = told(&stack);
            assert!(text.starts_with("  the stack is damaged: #1 is not code\n  a guess, "), "{text}");
            assert!(text.ends_with(&format!("\n    {:#x}  {:#x}\n", calls.slot(13), calls.code.at(AFTER_CALL))), "{text}");
        }
    }

    #[test]
    fn code_without_unwind_data_ends_the_backtrace_without_a_word_of_damage() {
        let mut calls = Calls::two_deep();
        calls.words[9] = calls.code.at(NOT_IN_TABLE);
        calls.words[11] = calls.code.at(AFTER_CALL);
        let stack = calls.walked();
        assert_eq!((stack.frames.len(), stack.end, stack.guesses.len()), (2, End::Untold(1), 1));
        assert!(!stack.damaged());
        assert!(told(&stack).starts_with("  the backtrace stops at #1: this code has no unwind data\n"));

        let mut leaf = Calls::two_deep();
        (leaf.rip, leaf.rsp) = (leaf.code.at(NOT_IN_TABLE), 9);
        leaf.rbp = leaf.slot(12);
        assert_eq!((leaf.walked().frames.len(), leaf.walked().end), (2, End::Start));
        for top in [3, leaf.code.at(NO_CALL)] {
            leaf.words[9] = top;
            assert_eq!((leaf.walked().frames.len(), leaf.walked().end), (1, End::Untold(0)));
            assert!(!leaf.walked().damaged());
        }
    }

    #[test]
    fn a_jump_to_data_keeps_its_caller_when_a_call_made_it() {
        let mut calls = Calls::two_deep();
        (calls.rip, calls.rsp) = (calls.slot(0), 9);
        calls.rbp = calls.slot(12);
        assert_eq!((calls.walked().frames.len(), calls.walked().end), (2, End::Start));
        calls.words[9] = calls.code.at(NO_CALL);
        calls.words[10] = calls.code.at(AFTER_CALL);
        let stack = calls.walked();
        assert_eq!((stack.frames.len(), stack.end), (1, End::NoCaller(calls.code.at(NO_CALL))));
        assert_eq!(stack.guesses.len(), 1);
    }

    #[test]
    fn a_stack_pointer_that_leaves_the_stack_or_goes_back_is_refused() {
        let mut calls = Calls::two_deep();
        let high = calls.slot(NEAR_END) as usize;
        calls.words[15] = calls.code.at(AFTER_CALL);
        for sp in [0, 8, calls.slot(NEAR_END), calls.slot(0) - 8, u64::MAX - 7] {
            let stack = calls.walked_from(sp, high);
            assert_eq!((stack.frames.len(), stack.end), (1, End::Outside(0, sp as usize)));
            assert_eq!(stack.guesses.last(), Some(&(calls.slot(15) as usize, calls.code.at(AFTER_CALL))));
        }
        calls.words[8] = calls.slot(6);
        let stack = calls.walked();
        assert_eq!((stack.frames.len(), stack.end), (2, End::Backwards(1, calls.slot(10) as usize)));

    }

    #[test]
    fn the_pages_below_a_stack_are_left_as_they_are() {
        let calls = Calls::two_deep();
        let commit = |at: usize, protect: u32| unsafe { VirtualAlloc(at as *const _, PAGE, MEM_COMMIT, protect) };
        let low = unsafe { VirtualAlloc(null_mut(), 3 * PAGE, MEM_RESERVE, PAGE_READWRITE) } as usize;
        let (guard, top, high) = (low + PAGE, low + 2 * PAGE, low + 3 * PAGE);
        let walked = |rip: u64, rsp: usize| {
            let mut context: CONTEXT = unsafe { std::mem::zeroed() };
            (context.Rip, context.Rsp, context.Rbp) = (rip, rsp as u64, rsp as u64 + 0x10);
            let mut stack = Stack::new();
            stack.walk(context, low, high);
            (stack.frames.len(), stack.end, stack.guesses.len())
        };
        let (called, leaf) = (calls.code.at(AFTER_CALL), calls.code.at(NOT_IN_TABLE));
        assert_eq!(walked(called, low + 8), (1, End::Unreadable(0, low + 8), 0));
        assert!(!commit(guard, PAGE_READWRITE | PAGE_GUARD).is_null() && !commit(top, PAGE_READWRITE).is_null());
        unsafe { ((top + 0x10) as *mut [u64; 2]).write([0, called]) };
        for (rip, rsp, told) in [
            (called, 0, (1, End::Outside(0, 0), 1)),
            (called, low + 8, (1, End::Unreadable(0, low + 8), 1)),
            (called, guard + 8, (1, End::Unreadable(0, guard + 8), 1)),
            (leaf, guard + 8, (1, End::Unreadable(0, guard + 8), 1)),
            (called, top - 0x10, (2, End::Misfit(1), 0)),
        ] {
            assert_eq!(walked(rip, rsp), told);
            assert_eq!(describe_memory(guard), "a guard page");
        }
        unsafe { VirtualFree(low as *mut _, 0, MEM_RELEASE) };
    }

    #[test]
    fn a_return_to_an_overwritten_address_names_it() {
        let mut calls = Calls::two_deep();
        calls.code.write(NO_CALL as usize, &[0xC3]);
        (calls.rip, calls.rsp, calls.rbp) = (calls.code.at(NO_CALL), 9, 0x3F80_0000);
        assert_eq!((calls.walked().frames.len(), calls.walked().end), (2, End::Misfit(1)));
        calls.words[9] = 0x3F80_0000_3F80_0000;
        calls.words[15] = calls.code.at(AFTER_CALL);
        let stack = calls.walked();
        assert_eq!((&stack.frames, stack.end), (&vec![calls.rip, calls.words[9]], End::NotCode(1)));
        assert_eq!(stack.guesses, [(calls.slot(15) as usize, calls.words[15])]);
    }

    #[test]
    fn an_epilogue_that_leaves_the_stack_is_refused() {
        let mut calls = Calls::two_deep();
        calls.rip = calls.code.at(NO_CALL);
        let end = |code: &[u8]| {
            calls.code.write(NO_CALL as usize, code);
            calls.walked().end
        };
        for code in [
            &[0x48, 0x83, 0xC4, 0x20, 0x5D, 0xC3][..],
            &[0x48, 0x81, 0xC4, 0x20, 0, 0, 0, 0x5D, 0xC3],
            &[0x48, 0x8D, 0x65, 0x10, 0x5D, 0xC3],
            &[0x48, 0x8D, 0xA5, 0x10, 0, 0, 0, 0x5D, 0xC3],
        ] {
            assert_eq!(end(code), End::Start, "{code:x?}");
        }
        for code in [
            &[0x48, 0x83, 0xC4, 0x20, 0x5C, 0xC3][..],
            &[0x48, 0x5C, 0x5D, 0xC3],
            &[0x5C, 0x5D, 0xC3],
            &[0x48, 0x81, 0xC4, 0, 1, 0, 0, 0xC3],
            &[0x48, 0x83, 0xC4, 0x80, 0x5D, 0xC3],
            &[0x48, 0x8D, 0xA5, 0, 0, 0, 0x70, 0xC3],
        ] {
            assert_eq!(end(code), End::Misfit(0), "{code:x?}");
        }
    }

    #[test]
    fn an_epilogue_no_longer_needs_the_frame_register() {
        let mut calls = Calls::two_deep();
        (calls.rip, calls.rsp, calls.rbp) = (calls.code.at(NO_CALL), 8, 0x10);
        let end = |code: &[u8]| {
            calls.code.write(NO_CALL as usize, code);
            calls.walked().end
        };
        for code in [
            &[0x5D, 0xC3][..],
            &[0x5D, 0xF3, 0xC3],
            &[0x5D, 0xEB, 0x10],
            &[0x5D, 0xE9, 0, 1, 0, 0],
            &[0x5D, 0x48, 0xFF, 0xE0],
        ] {
            assert_eq!(end(code), End::Start, "{code:x?}");
        }
        for code in [&[0x5D, 0x90][..], &[0x5D, 0xEB, 0], &[0x48, 0x8D, 0x60, 0x10, 0x5D, 0xC3]] {
            assert_eq!(end(code), End::Misfit(0), "{code:x?}");
        }
    }

    #[test]
    fn a_walk_over_any_words_ends_without_a_fault() {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut random = |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 16) as usize % below
        };
        let modules = [std::ptr::null(), windows_sys::core::w!("ntdll.dll"), windows_sys::core::w!("kernelbase.dll")]
            .map(|name| unsafe { GetModuleHandleW(name) } as usize);
        let mut code = Vec::new();
        while code.len() < 0x4000 {
            let address = (modules[random(3)] + random(0x10_0000)) as u64;
            if !unsafe { RtlLookupFunctionEntry(address, &mut 0, null_mut()) }.is_null() {
                code.push(address);
            }
        }
        let mut words = vec![0u64; 0x100];
        let range = words.as_ptr_range();
        let (low, high) = (range.start as usize, range.end as usize);
        let mut deepest = 0;
        for _ in 0..WALKS {
            let mut any = || match random(8) {
                0 => random(0x100) as u64,
                1 => u64::MAX - random(0x100) as u64,
                2 | 3 => (low + random(high - low)) as u64,
                _ => code[random(code.len())],
            };
            words.fill_with(&mut any);
            let mut context: CONTEXT = unsafe { std::mem::zeroed() };
            for register in [
                &mut context.Rip, &mut context.Rax, &mut context.Rbx, &mut context.Rcx, &mut context.Rdx, &mut context.Rsi,
                &mut context.Rdi, &mut context.Rbp, &mut context.R8, &mut context.R9, &mut context.R10, &mut context.R11,
                &mut context.R12, &mut context.R13, &mut context.R14, &mut context.R15,
            ] {
                *register = any();
            }
            context.Rsp = (low + (random(0x80) & !1) * 8) as u64;
            deepest = deepest.max(Walk::new(context, low, high).count());
        }
        assert!((5..=MAX_FRAMES).contains(&deepest), "{deepest}");
    }

    #[test]
    fn only_a_call_leaves_a_return_address() {
        let calls: [&[u8]; 10] = [
            &[0xE8, 1, 2, 3, 4],
            &[0xFF, 0x15, 1, 2, 3, 4],
            &[0xFF, 0xD0],
            &[0x41, 0xFF, 0xD7],
            &[0xFF, 0x10],
            &[0xFF, 0x50, 0x18],
            &[0xFF, 0x90, 1, 2, 3, 4],
            &[0xFF, 0x54, 0x24, 0x28],
            &[0x41, 0xFF, 0x94, 0x24, 1, 2, 3, 4],
            &[0xFF, 0x14, 0xC8],
        ];
        let others: [&[u8]; 6] = [
            &[0xE9, 1, 2, 3, 4],
            &[0xFF, 0x25, 1, 2, 3, 4],
            &[0xFF, 0xE0],
            &[0xFF, 0x15, 1, 2, 3],
            &[0xFF, 0x70, 0x18],
            &[0xC3],
        ];
        let ends = |tail: &[u8]| {
            let mut code = [0x90; LONGEST_CALL];
            code[LONGEST_CALL - tail.len()..].copy_from_slice(tail);
            ends_a_call(&code)
        };
        for code in calls {
            assert!(ends(code), "{code:x?}");
        }
        for code in others {
            assert!(!ends(code), "{code:x?}");
        }
    }
}
