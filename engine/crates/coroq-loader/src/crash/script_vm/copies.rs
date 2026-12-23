// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::System::Diagnostics::Debug::CONTEXT;

use super::super::title_faults::{NULL_PAGE_END, SCRIPT_VM, code_holds, word, writable};
use super::ending::{THREAD_STACK, THREAD_STACK_END};
use super::loads::Code;

const COMPARES: usize = 0x5f40550;
pub(super) const COPIES: usize = 0x5f40560;
pub(super) const MOVES: usize = 0x5f40570;
const FILLS: usize = 0x5f40580;
const MOVES_AND_MARKS: usize = 0x53c7fe0;
pub(super) const MARKS_AT: usize = 0x53c7ffc;
const CALL: u8 = 0xe8;
const CALL_BYTES: usize = 5;
const VZEROUPPER_BYTES: usize = 3;
const OPERANDS_SLOT: usize = 0x30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Operands {
    Bytes,
    Words,
    OnlySize,
}

impl Operands {
    fn offset_and_size(self, [a, b, c, d]: [u8; 4]) -> (usize, usize) {
        let [first, second] = [[a, b], [c, d]].map(|word| u16::from_le_bytes(word).into());
        match self {
            Operands::Bytes => (a.into(), b.into()),
            Operands::Words => (first, second),
            Operands::OnlySize => (0, first),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct BlockLoad {
    pub(super) number: u16,
    pub(super) operands: Operands,
    pub(super) fields: Option<usize>,
    pub(super) before: Code,
    pub(super) call: Code,
}

const CALL_OF_72_AND_88: Code = (
    0x3de6489,
    &[
        0xc5, 0xf8, 0x77, 0xe8, 0xcf, 0xa0, 0x15, 0x02, 0x0f, 0xb6, 0x44, 0x24, 0x31, 0x83, 0xc0, 0x07, 0x83, 0xe0,
        0xf8, 0x49, 0x01, 0x45, 0x00, 0xe9, 0x42, 0x0b, 0x00, 0x00,
    ],
);
const CALL_OF_409_AND_424: Code = (
    0x3de78fc,
    &[
        0xc5, 0xf8, 0x77, 0xe8, 0x5c, 0x8c, 0x15, 0x02, 0x0f, 0xb7, 0x44, 0x24, 0x32, 0x83, 0xc0, 0x07, 0x83, 0xe0,
        0xf8, 0x49, 0x01, 0x45, 0x00, 0xc4, 0xc1, 0x7b, 0x10, 0x47, 0x06, 0xe9, 0x89, 0x19, 0x00, 0x00,
    ],
);

pub(super) static BLOCK_LOADS: [BlockLoad; 6] = [
    BlockLoad {
        number: 64,
        operands: Operands::Bytes,
        fields: Some(0x8),
        before: (
            0x3de4e28,
            &[
                0x49, 0x8b, 0x45, 0x00, 0x48, 0x8d, 0x48, 0xf8, 0x49, 0x89, 0x4d, 0x00, 0x48, 0x8b, 0x40, 0xf8, 0x0f,
                0xb6, 0x54, 0x24, 0x30, 0x44, 0x0f, 0xb6, 0x44, 0x24, 0x31, 0x48, 0x8d, 0x54, 0x10, 0x08,
            ],
        ),
        call: (
            0x3de4e48,
            &[
                0xc5, 0xf8, 0x77, 0xe8, 0x10, 0xb7, 0x15, 0x02, 0x0f, 0xb6, 0x44, 0x24, 0x31, 0x83, 0xc0, 0x07, 0x83,
                0xe0, 0xf8, 0x49, 0x01, 0x45, 0x00, 0xe9, 0x36, 0x40, 0x00, 0x00,
            ],
        ),
    },
    BlockLoad {
        number: 72,
        operands: Operands::Bytes,
        fields: Some(0x18),
        before: (
            0x3de6466,
            &[
                0x49, 0x8b, 0x45, 0x00, 0x49, 0x89, 0xf7, 0x48, 0x8d, 0x48, 0xf8, 0x49, 0x89, 0x4d, 0x00, 0x48, 0x8b,
                0x40, 0xf8, 0x0f, 0xb6, 0x54, 0x24, 0x30, 0x44, 0x0f, 0xb6, 0x44, 0x24, 0x31, 0x48, 0x8d, 0x54, 0x10,
                0x18,
            ],
        ),
        call: CALL_OF_72_AND_88,
    },
    BlockLoad {
        number: 88,
        operands: Operands::Bytes,
        fields: None,
        before: (
            0x3de479f,
            &[
                0x49, 0x8b, 0x45, 0x00, 0x49, 0x89, 0xf7, 0x48, 0x8d, 0x48, 0xf8, 0x49, 0x89, 0x4d, 0x00, 0x0f, 0xb6,
                0x54, 0x24, 0x30, 0x48, 0x03, 0x50, 0xf8, 0x44, 0x0f, 0xb6, 0x44, 0x24, 0x31, 0xe9, 0xc7, 0x1c, 0x00,
                0x00,
            ],
        ),
        call: CALL_OF_72_AND_88,
    },
    BlockLoad {
        number: 243,
        operands: Operands::OnlySize,
        fields: None,
        before: (
            0x3de5bd1,
            &[
                0x49, 0x8b, 0x4d, 0x00, 0x0f, 0xb7, 0x7c, 0x24, 0x30, 0x49, 0x89, 0xf7, 0x48, 0x8b, 0x51, 0xf8, 0x48,
                0x83, 0xc1, 0xf8, 0x49, 0x89, 0xf8,
            ],
        ),
        call: (
            0x3de5be8,
            &[
                0xc5, 0xf8, 0x77, 0xe8, 0x80, 0xa9, 0x15, 0x02, 0x49, 0x8b, 0x45, 0x00, 0x83, 0xc7, 0x07, 0x83, 0xe7,
                0xf8, 0x48, 0x8d, 0x44, 0x38, 0xf8, 0xe9, 0x49, 0x1b, 0x00, 0x00,
            ],
        ),
    },
    BlockLoad {
        number: 409,
        operands: Operands::Words,
        fields: Some(0x8),
        before: (
            0x3de2e05,
            &[
                0x49, 0x8b, 0x45, 0x00, 0x49, 0x89, 0xf7, 0x48, 0x8d, 0x48, 0xf8, 0x49, 0x89, 0x4d, 0x00, 0x48, 0x8b,
                0x40, 0xf8, 0x0f, 0xb7, 0x54, 0x24, 0x30, 0x44, 0x0f, 0xb7, 0x44, 0x24, 0x32, 0x48, 0x8d, 0x54, 0x10,
                0x08, 0xe9, 0xcf, 0x4a, 0x00, 0x00,
            ],
        ),
        call: CALL_OF_409_AND_424,
    },
    BlockLoad {
        number: 424,
        operands: Operands::Words,
        fields: None,
        before: (
            0x3de78de,
            &[
                0x49, 0x8b, 0x45, 0x00, 0x49, 0x89, 0xf7, 0x48, 0x8d, 0x48, 0xf8, 0x49, 0x89, 0x4d, 0x00, 0x0f, 0xb7,
                0x54, 0x24, 0x30, 0x48, 0x03, 0x50, 0xf8, 0x44, 0x0f, 0xb7, 0x44, 0x24, 0x32,
            ],
        ),
        call: CALL_OF_409_AND_424,
    },
];

impl BlockLoad {
    pub(super) fn calls_at(&self) -> usize {
        self.call.0 + VZEROUPPER_BYTES
    }
}

pub(super) fn call_of_a_script(
    base: usize,
    returns_to: usize,
    read: &impl Fn(usize, &mut [u8]) -> bool,
) -> Option<usize> {
    let at = returns_to.checked_sub(CALL_BYTES)?;
    let mut code = [0u8; CALL_BYTES];
    if !SCRIPT_VM.body.contains(&at.checked_sub(base)?) || !read(at, &mut code) {
        return None;
    }
    let [CALL, a, b, c, d] = code else { return None };
    let called = returns_to.checked_add_signed(i32::from_le_bytes([a, b, c, d]) as isize)?;
    let of_memory = [COMPARES, COPIES, MOVES, FILLS, MOVES_AND_MARKS];
    of_memory.contains(&called.checked_sub(base)?).then_some(at)
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Block {
    load: &'static BlockLoad,
    to: usize,
    size: usize,
}

impl Block {
    pub(super) fn from_nothing(
        base: usize,
        address: usize,
        thread: usize,
        script: &CONTEXT,
        read: &impl Fn(usize, &mut [u8]) -> bool,
    ) -> Option<Block> {
        let at = (script.Rip as usize).checked_sub(base)?;
        let load = BLOCK_LOADS.iter().find(|load| script.Rbx == load.number.into() && at == load.calls_at())?;
        let mut operands = [0u8; 4];
        if !read((script.Rsp as usize).checked_add(OPERANDS_SLOT)?, &mut operands) {
            return None;
        }
        let (offset, size) = load.operands.offset_and_size(operands);
        let field = |at: usize| word(thread.checked_add(at)?, read);
        let stack = thread.checked_add(SCRIPT_VM.stack_field)?;
        let top = word(stack, read)?;
        let to = if load.operands == Operands::OnlySize { top.checked_sub(8)? } else { top };
        let holder = word(to, read)?;
        let from = holder.checked_add(offset + load.fields.unwrap_or(0))?;
        let read_to = from.checked_add(size)?;
        let nothing = (load.fields.is_none() || holder == 0) && read_to <= NULL_PAGE_END;
        let fits = field(THREAD_STACK)? <= to
            && to.checked_add(size.next_multiple_of(8))? <= field(THREAD_STACK_END)?;
        let holds = nothing
            && fits
            && (from..read_to).contains(&address)
            && script.Rsi == script.R15
            && script.Rbp as usize == thread
            && script.R13 as usize == stack
            && code_holds(base, &[load.before, load.call], read);
        holds.then_some(Block { load, to, size })
    }

    pub(super) fn is_writable(&self) -> bool {
        writable(self.to) && writable(self.to + self.size - 1)
    }

    pub(super) fn give_nothing(&self, script: &mut CONTEXT) {
        unsafe { std::ptr::write_bytes(self.to as *mut u8, 0, self.size) };
        if self.load.operands == Operands::OnlySize {
            script.Rdi = self.size as u64;
        }
        script.Rip += CALL_BYTES as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_faults::tests::Memory;
    use super::*;

    const BASE: usize = 0x7ffd2f090000;
    const RSP: usize = 0x84b54fdf30;
    const THREAD: usize = 0x93aba1230;
    const STACK: usize = 0x93abe0000;
    const TO: usize = STACK + 0x40;
    const STACK_BYTES: usize = 0x200;
    const INSTRUCTION: u64 = 0x93abd0000;

    struct Copied {
        memory: Memory,
        script: CONTEXT,
        address: usize,
    }

    impl Copied {
        fn new(load: &BlockLoad, holder: usize, offset: usize, size: usize) -> Copied {
            let mut memory = Memory::of_a_script_call(BASE, RSP, THREAD);
            for (rva, code) in [load.before, load.call] {
                memory.set(BASE + rva, code);
            }
            let (moved, operands) = match load.operands {
                Operands::Bytes => (0, offset | size << 8),
                Operands::Words => (0, offset | size << 16),
                Operands::OnlySize => (8, size),
            };
            memory.set(RSP + OPERANDS_SLOT, &operands.to_le_bytes());
            for (at, value) in [
                (THREAD + SCRIPT_VM.stack_field, TO + moved),
                (THREAD + THREAD_STACK, STACK),
                (THREAD + THREAD_STACK_END, STACK + STACK_BYTES),
                (TO, holder),
            ] {
                memory.set(at, &value.to_le_bytes());
            }
            let mut script: CONTEXT = unsafe { std::mem::zeroed() };
            script.Rip = (BASE + load.calls_at()) as u64;
            script.Rsp = RSP as u64;
            script.Rbp = THREAD as u64;
            script.R13 = (THREAD + SCRIPT_VM.stack_field) as u64;
            (script.Rsi, script.R15) = (INSTRUCTION, INSTRUCTION);
            script.Rbx = load.number.into();
            Copied { memory, script, address: holder + offset + load.fields.unwrap_or(0) }
        }

        fn block(&self) -> Option<Block> {
            let read = |at: usize, buf: &mut [u8]| self.memory.read(at, buf);
            Block::from_nothing(BASE, self.address, THREAD, &self.script, &read)
        }
    }

    fn offset_of(load: &BlockLoad) -> usize {
        if load.operands == Operands::OnlySize { 0 } else { 0x24 }
    }

    #[test]
    fn a_block_of_an_object_that_is_not_there_is_known_wherever_its_copy_faults() {
        for load in &BLOCK_LOADS {
            let offset = offset_of(load);
            for size in [1, 3, 8, 0xfc] {
                for far in [0, size - 1] {
                    let mut copied = Copied::new(load, 0, offset, size);
                    copied.address += far;
                    assert_eq!(copied.block(), Some(Block { load, to: TO, size }), "{} {size}", load.number);
                }
            }
            let small = Copied::new(load, 0x40, offset, 8).block();
            assert_eq!(small.is_some(), load.fields.is_none(), "{}", load.number);
        }
    }

    #[test]
    fn a_copy_that_is_not_quite_one_of_them_is_left_alone() {
        let changes: [fn(&mut CONTEXT); 8] = [
            |c| c.Rip += 1,
            |c| c.Rip = 0x1000,
            |c| c.Rsp += 8,
            |c| c.Rbx += 1,
            |c| c.Rbp += 8,
            |c| c.R13 += 8,
            |c| c.R15 += 8,
            |c| c.Rsi += 8,
        ];
        for load in &BLOCK_LOADS {
            let copied = || Copied::new(load, 0, offset_of(load), 16);
            assert!(copied().block().is_some());
            for (i, change) in changes.iter().enumerate() {
                let mut copied = copied();
                change(&mut copied.script);
                assert_eq!(copied.block(), None, "{} {i}", load.number);
            }
            for (rva, code) in [load.before, load.call] {
                let (mut copied, mut other) = (copied(), code.to_vec());
                other[code.len() - 1] ^= 1;
                copied.memory.set(BASE + rva, &other);
                assert_eq!(copied.block(), None, "{} {rva:#x}", load.number);
            }
            for far in [16, usize::MAX] {
                let mut copied = copied();
                copied.address = copied.address.wrapping_add(far);
                assert_eq!(copied.block(), None, "{} {far:#x}", load.number);
            }
            for (at, value) in [
                (THREAD + THREAD_STACK, TO + 8),
                (THREAD + THREAD_STACK_END, TO + 8),
                (THREAD + SCRIPT_VM.stack_field, TO + 0x10),
                (TO, NULL_PAGE_END - 8),
            ] {
                let mut copied = copied();
                copied.memory.set(at, &value.to_le_bytes());
                assert_eq!(copied.block(), None, "{} {at:#x}", load.number);
            }
            assert_eq!(Copied::new(load, 0, offset_of(load), 0).block(), None, "{}", load.number);
        }
    }

    #[test]
    fn only_a_call_of_the_memory_functions_from_the_interpreter_is_a_script_s() {
        let asked = |from: usize, code: &[u8]| {
            let mut memory = Memory::of_a_script_call(BASE, RSP, THREAD);
            memory.set(BASE + from, code);
            call_of_a_script(BASE, BASE + from + CALL_BYTES, &|at, buf| memory.read(at, buf))
        };
        let call = |from: usize, to: usize| {
            let [a, b, c, d] = (to.wrapping_sub(from + CALL_BYTES) as u32).to_le_bytes();
            [CALL, a, b, c, d]
        };
        let from = 0x3de773d;
        for to in [COMPARES, COPIES, MOVES, FILLS, MOVES_AND_MARKS] {
            assert_eq!(asked(from, &call(from, to)), Some(BASE + from));
            assert_eq!(asked(from, &call(from, to + 0x10)).is_some(), (COMPARES..FILLS).contains(&to));
            let outside = SCRIPT_VM.body.end;
            assert_eq!(asked(outside, &call(outside, to)), None);
        }
        assert_eq!(asked(from, &[0xe9, 0x1e, 0x8e, 0x15, 0x02]), None);
        assert_eq!(asked(from, &[CALL, 0x1e, 0x8e]), None);
    }
}
