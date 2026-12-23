// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::System::Diagnostics::Debug::CONTEXT;

use super::super::title_faults::{SCRIPT_VM, code_holds, word, writable};
use super::program::{FRAME_ARGUMENTS, FRAME_BYTES, THREAD_FRAME, THREAD_FRAMES, half};

const THREAD_FIRST: usize = 0x50;
const THREAD_FRAMES_END: usize = 0x58;
const THREAD_LOCALS: usize = 0x68;
const THREAD_LOCALS_END: usize = 0x78;
pub(super) const THREAD_STACK: usize = 0x80;
pub(super) const THREAD_STACK_END: usize = 0x88;
const FRAME_LOCALS_BEFORE: usize = 0x20;
const RESULTS_SLOT: usize = 0x5b0;
const RESULT_COUNT_SLOT: usize = 0x5b8;
const MOST_RESULTS: usize = 16;

const RETURNS_AT: usize = 0x3de7ad9;
pub(super) const RETURN: [(usize, &[u8]); 3] = [
    (
        RETURNS_AT,
        &[
            0x49, 0x89, 0x45, 0x00, 0x48, 0x8b, 0x42, 0x20, 0x48, 0x89, 0x45, 0x70, 0x48, 0x8d, 0x42, 0xc8, 0x48, 0x3b,
            0x55, 0x50, 0x48, 0x89, 0x45, 0x48,
        ],
    ),
    (0x3de7b04, &[0x8a, 0x80, 0x08, 0x00, 0x00, 0x00, 0x0f, 0x84, 0x42, 0x01, 0x00, 0x00]),
    (
        0x3de2071,
        &[0x8b, 0x94, 0x24, 0x98, 0x00, 0x00, 0x00, 0x48, 0x89, 0xc1, 0x48, 0xc1, 0xf9, 0x03, 0x48, 0x39, 0xd1],
    ),
];

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Ending {
    thread: usize,
    first: usize,
    results: usize,
    count: usize,
}

impl Ending {
    pub(super) fn of(
        base: usize,
        thread: usize,
        rsp: usize,
        read: &impl Fn(usize, &mut [u8]) -> bool,
    ) -> Option<Ending> {
        if !code_holds(base, &RETURN, read) {
            return None;
        }
        let field = |at: usize| word(thread.checked_add(at)?, read);
        let (first, current) = (field(THREAD_FIRST)?, field(THREAD_FRAME)?);
        let results = word(first.checked_add(FRAME_ARGUMENTS)?, read)?;
        let locals_before = word(first.checked_add(FRAME_LOCALS_BEFORE)?, read)?;
        let count = match word(rsp.checked_add(RESULTS_SLOT)?, read)? {
            0 => 0,
            _ => half(rsp.checked_add(RESULT_COUNT_SLOT)?, read)? as usize,
        };
        let holds = field(THREAD_FRAMES)? <= first
            && current < field(THREAD_FRAMES_END)?
            && current.checked_sub(first)? % FRAME_BYTES == 0
            && field(THREAD_LOCALS)? <= locals_before
            && locals_before <= field(THREAD_LOCALS_END)?
            && count <= MOST_RESULTS
            && results.checked_sub(field(THREAD_STACK)?)? % 8 == 0
            && results <= field(SCRIPT_VM.stack_field)?
            && results.checked_add(8 * count)? <= field(THREAD_STACK_END)?;
        holds.then_some(Ending { thread, first, results, count })
    }

    pub(super) fn after_results(&self) -> usize {
        self.results + 8 * self.count
    }

    pub(super) fn give_back(&self, base: usize, context: &mut CONTEXT) -> bool {
        if self.count != 0 && !(writable(self.results) && writable(self.after_results() - 1)) {
            return false;
        }
        unsafe { std::ptr::write_bytes(self.results as *mut u64, 0, self.count) };
        context.Rax = self.after_results() as u64;
        context.Rdx = self.first as u64;
        context.Rbp = self.thread as u64;
        context.R13 = (self.thread + SCRIPT_VM.stack_field) as u64;
        context.Rip = (base + RETURNS_AT) as u64;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_faults::tests::Memory;
    use super::*;

    const BASE: usize = 0x7ffd2f090000;
    const RSP: usize = 0x84b54fdf30;
    const THREAD: usize = 0x93aba1230;
    const FRAMES: usize = 0x93abc0000;
    const FIRST: usize = FRAMES + 2 * FRAME_BYTES;
    const CURRENT: usize = FRAMES + 4 * FRAME_BYTES;
    const LOCALS: usize = 0x93abd0000;
    const STACK: usize = 0x93abe0000;
    const ARGUMENTS: usize = STACK + 0x40;

    fn of_a_nested_call() -> Memory {
        let mut memory = Memory::of_a_script_call(BASE, RSP, THREAD);
        for (rva, code) in RETURN {
            memory.set(BASE + rva, code);
        }
        for (at, value) in [
            (THREAD + THREAD_FRAMES, FRAMES),
            (THREAD + THREAD_FRAME, CURRENT),
            (THREAD + THREAD_FIRST, FIRST),
            (THREAD + THREAD_FRAMES_END, FRAMES + 16 * FRAME_BYTES),
            (THREAD + THREAD_LOCALS, LOCALS),
            (THREAD + THREAD_LOCALS_END, LOCALS + 0x100),
            (THREAD + THREAD_STACK, STACK),
            (THREAD + THREAD_STACK_END, STACK + 0x80),
            (THREAD + SCRIPT_VM.stack_field, ARGUMENTS + 0x18),
            (FIRST + FRAME_ARGUMENTS, ARGUMENTS),
            (FIRST + FRAME_LOCALS_BEFORE, LOCALS + 0x20),
            (RSP + RESULTS_SLOT, 0x84b54fe800),
            (RSP + RESULT_COUNT_SLOT, 2),
        ] {
            memory.set(at, &value.to_le_bytes());
        }
        memory
    }

    fn ending(memory: &Memory) -> Option<Ending> {
        Ending::of(BASE, THREAD, RSP, &|at, buf| memory.read(at, buf))
    }

    #[test]
    fn the_whole_call_the_game_made_ends_with_its_results() {
        let ends = ending(&of_a_nested_call()).unwrap();
        assert_eq!(ends, Ending { thread: THREAD, first: FIRST, results: ARGUMENTS, count: 2 });
        assert_eq!(ends.after_results(), ARGUMENTS + 0x10);
        let mut memory = of_a_nested_call();
        memory.set(RSP + RESULTS_SLOT, &0usize.to_le_bytes());
        let ends = ending(&memory).unwrap();
        assert_eq!((ends.count, ends.after_results()), (0, ARGUMENTS));
    }

    #[test]
    fn nothing_is_given_back_when_one_of_its_limits_does_not_hold() {
        for (at, value) in [
            (THREAD + THREAD_FRAMES, FIRST + FRAME_BYTES),
            (THREAD + THREAD_FRAME, FIRST - FRAME_BYTES),
            (THREAD + THREAD_FRAME, CURRENT + 8),
            (THREAD + THREAD_FRAMES_END, CURRENT),
            (THREAD + THREAD_LOCALS, LOCALS + 0x28),
            (THREAD + THREAD_LOCALS_END, LOCALS + 0x18),
            (THREAD + THREAD_STACK, ARGUMENTS + 8),
            (THREAD + SCRIPT_VM.stack_field, ARGUMENTS - 8),
            (THREAD + THREAD_STACK_END, ARGUMENTS + 8),
            (RSP + RESULT_COUNT_SLOT, MOST_RESULTS + 1),
            (FIRST + FRAME_ARGUMENTS, 0),
            (FIRST + FRAME_ARGUMENTS, ARGUMENTS + 4),
        ] {
            let mut memory = of_a_nested_call();
            memory.set(at, &value.to_le_bytes());
            assert_eq!(ending(&memory), None, "{at:#x} {value:#x}");
        }
        for (rva, code) in RETURN {
            let mut memory = of_a_nested_call();
            let mut other = code.to_vec();
            other[code.len() - 1] ^= 1;
            memory.set(BASE + rva, &other);
            assert_eq!(ending(&memory), None, "{rva:#x}");
        }
    }
}
