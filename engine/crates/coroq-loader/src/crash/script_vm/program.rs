// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

use windows_sys::Win32::System::Diagnostics::Debug::CONTEXT;

use super::super::title_faults::{SCRIPT_VM, word};
use super::OPCODE_BYTES;

const MODULE_SLOT: usize = 0x50;
const MODULE_PROGRAM: usize = 0x10;
const MODULE_CODE: usize = 0xe8;
const BLOCK_THREAD: usize = 0x1478;
pub(super) const THREAD_FRAMES: usize = 0x40;
pub(super) const THREAD_FRAME: usize = 0x48;
const THREAD_CALLS: usize = 0x60;
pub(super) const FRAME_BYTES: usize = 0x38;
const FRAME_MODULE: usize = 0x8;
pub(super) const FRAME_ARGUMENTS: usize = 0x10;
const MOST_CODE: usize = 0x100_0000;
const MOST_FRAMES: usize = 0x1_0000;
const NAMED: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Position {
    program: u32,
    offset: u32,
}

impl Position {
    fn of(module: usize, at: usize, read: &impl Fn(usize, &mut [u8]) -> bool) -> Option<Position> {
        let program = half(module.checked_add(MODULE_PROGRAM)?, read)?;
        let offset = at.checked_sub(word(module.checked_add(MODULE_CODE)?, read)?)?;
        (offset < MOST_CODE).then_some(Position { program, offset: offset as u32 })
    }

    pub(super) fn of_the_fault(context: &CONTEXT, read: &impl Fn(usize, &mut [u8]) -> bool) -> Option<Position> {
        let module = word((context.Rsp as usize).checked_add(MODULE_SLOT)?, read)?;
        Position::of(module, (context.Rsi as usize).checked_sub(OPCODE_BYTES)?, read)
    }

    pub(super) fn packed(self) -> u64 {
        u64::from(self.program) << 32 | u64::from(self.offset)
    }

    pub(super) fn unpacked(word: u64) -> Position {
        Position { program: (word >> 32) as u32, offset: word as u32 }
    }
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#010x} at +{:#x}", self.program, self.offset)
    }
}

pub(super) struct Named(pub(super) Option<Position>);

impl fmt::Display for Named {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(position) => position.fmt(f),
            None => f.write_str("unknown"),
        }
    }
}

pub(super) fn half(at: usize, read: &impl Fn(usize, &mut [u8]) -> bool) -> Option<u32> {
    let mut bytes = [0u8; 4];
    read(at, &mut bytes).then(|| u32::from_le_bytes(bytes))
}

pub(super) struct Calls {
    named: [Named; NAMED],
    depth: usize,
}

impl Calls {
    pub(super) fn of(
        base: usize,
        context: Option<&CONTEXT>,
        block: Option<usize>,
        read: &impl Fn(usize, &mut [u8]) -> bool,
    ) -> Option<Calls> {
        let at = |c: &CONTEXT| (c.Rip as usize).checked_sub(base);
        let inside = context.filter(|c| at(c).is_some_and(|at| SCRIPT_VM.body.contains(&at)));
        let holder = match inside {
            Some(c) => (c.Rsp as usize).checked_add(SCRIPT_VM.thread_slot)?,
            None => block?.checked_add(BLOCK_THREAD)?,
        };
        let thread = word(holder, read)?;
        if half(thread.checked_add(THREAD_CALLS)?, read)? == 0 {
            return None;
        }
        let first = word(thread.checked_add(THREAD_FRAMES)?, read)?;
        let current = word(thread.checked_add(THREAD_FRAME)?, read)?;
        let above = current.checked_sub(first)?;
        if above % FRAME_BYTES != 0 || above / FRAME_BYTES >= MOST_FRAMES {
            return None;
        }
        let depth = above / FRAME_BYTES + 1;
        let caller = |i: usize| {
            let frame = current - i * FRAME_BYTES;
            Position::of(word(frame.checked_add(FRAME_MODULE)?, read)?, word(frame, read)?, read)
        };
        let named = std::array::from_fn(|i| {
            Named(match inside {
                _ if i >= depth => None,
                Some(c) if i == 0 => Position::of_the_fault(c, read),
                _ => caller(i),
            })
        });
        Some(Calls { named, depth })
    }
}

impl fmt::Display for Calls {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let shown = self.depth.min(NAMED);
        for (i, named) in self.named[..shown].iter().enumerate() {
            f.write_str(["program ", ", called from ", ", "][i.min(2)])?;
            named.fmt(f)?;
        }
        match self.depth - shown {
            0 => Ok(()),
            more => write!(f, " and {more} more"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_faults::tests::Memory;
    use super::*;

    const BASE: usize = 0x7ffd2f090000;
    const RSP: usize = 0x84b54fdf30;
    const THREAD: usize = 0x93aba1230;
    const BLOCK: usize = 0x93abb0000;
    const FRAMES: usize = 0x93abc0000;
    const MODULES: usize = 0x93abd0000;
    const INSIDE: usize = 0x3de5030;
    const IN_AN_ACTION: usize = 0x4aad563;

    fn set(memory: &mut Memory, at: usize, value: usize) {
        memory.set(at, &value.to_le_bytes());
    }

    fn scripts(depth: usize) -> Memory {
        let mut memory = Memory::of_a_script_call(BASE, RSP, THREAD);
        set(&mut memory, BLOCK + BLOCK_THREAD, THREAD);
        set(&mut memory, THREAD + THREAD_CALLS, 1);
        set(&mut memory, THREAD + THREAD_FRAMES, FRAMES);
        set(&mut memory, THREAD + THREAD_FRAME, FRAMES + (depth - 1) * FRAME_BYTES);
        for i in 0..depth {
            let (module, code) = (MODULES + i * 0x1000, MODULES + i * 0x1000 + 0x800);
            memory.set(module + MODULE_PROGRAM, &(0xa000_0000 + i as u32).to_le_bytes());
            set(&mut memory, module + MODULE_CODE, code);
            set(&mut memory, FRAMES + i * FRAME_BYTES, code + 0x10 + i);
            set(&mut memory, FRAMES + i * FRAME_BYTES + FRAME_MODULE, module);
        }
        set(&mut memory, RSP + MODULE_SLOT, MODULES + (depth - 1) * 0x1000);
        memory
    }

    fn at(rva: usize, depth: usize) -> CONTEXT {
        let mut context: CONTEXT = unsafe { std::mem::zeroed() };
        context.Rip = (BASE + rva) as u64;
        context.Rsp = RSP as u64;
        context.Rsi = (MODULES + (depth - 1) * 0x1000 + 0x800 + 0x5c + OPCODE_BYTES) as u64;
        context
    }

    fn calls(memory: &Memory, context: Option<&CONTEXT>, block: Option<usize>) -> Option<String> {
        Calls::of(BASE, context, block, &|at, buf| memory.read(at, buf)).map(|calls| calls.to_string())
    }

    #[test]
    fn a_fault_in_a_script_names_it_and_the_ones_that_called_it() {
        let named = |depth| calls(&scripts(depth), Some(&at(INSIDE, depth)), None).unwrap();
        assert_eq!(named(1), "program 0xa0000000 at +0x5c");
        assert_eq!(named(2), "program 0xa0000001 at +0x5c, called from 0xa0000000 at +0x10");
        assert_eq!(
            named(9),
            "program 0xa0000008 at +0x5c, called from 0xa0000007 at +0x17, 0xa0000006 at +0x16, 0xa0000005 at +0x15, \
             0xa0000004 at +0x14, 0xa0000003 at +0x13 and 3 more"
        );
    }

    #[test]
    fn a_fault_in_an_action_of_the_game_names_the_script_that_asked_for_it() {
        let (memory, context) = (scripts(2), at(IN_AN_ACTION, 2));
        let asked = Some("program 0xa0000001 at +0x11, called from 0xa0000000 at +0x10".to_string());
        assert_eq!(calls(&memory, Some(&context), Some(BLOCK)), asked);
        assert_eq!(calls(&memory, None, Some(BLOCK)), asked);
        assert_eq!(calls(&memory, Some(&context), None), None);
    }

    #[test]
    fn nothing_is_told_without_a_script_and_unknown_where_its_memory_does_not_hold() {
        let context = at(INSIDE, 2);
        let changed = |at: usize, value: usize| {
            let mut memory = scripts(2);
            set(&mut memory, at, value);
            calls(&memory, Some(&context), None)
        };
        assert_eq!(changed(THREAD + THREAD_CALLS, 0), None);
        assert_eq!(changed(THREAD + THREAD_FRAME, FRAMES - FRAME_BYTES), None);
        assert_eq!(changed(THREAD + THREAD_FRAME, FRAMES + 8), None);
        assert_eq!(changed(THREAD + THREAD_FRAME, FRAMES + MOST_FRAMES * FRAME_BYTES), None);
        assert_eq!(changed(RSP + SCRIPT_VM.thread_slot, 0), None);
        let caller = ", called from 0xa0000000 at +0x10";
        assert_eq!(changed(RSP + MODULE_SLOT, 0x10), Some(format!("program unknown{caller}")));
        assert_eq!(changed(MODULES + 0x1000 + MODULE_CODE, 0x1000), Some(format!("program unknown{caller}")));
        let first = Some("program 0xa0000001 at +0x5c, called from unknown".to_string());
        assert_eq!(changed(FRAMES + FRAME_MODULE, 0), first);
        assert_eq!(changed(FRAMES, MODULES), first);
    }

    #[test]
    fn a_position_fits_in_a_word() {
        let position = Position { program: 0xfedc_ba98, offset: 0x7654_3210 };
        assert_eq!(Position::unpacked(position.packed()), position);
    }
}
