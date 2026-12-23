// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::LibraryLoader::{
    DONT_RESOLVE_DLL_REFERENCES, GetModuleHandleW, GetProcAddress, LoadLibraryA, LoadLibraryExW,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_READWRITE, VirtualAlloc, VirtualProtect,
};
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};

use super::super::child::{Told, end};
use super::copies::{BLOCK_LOADS, BlockLoad, Operands};
use super::loads::{Holder, LOADS, Load};
use super::running;
use super::tests::{
    CALL_ENDED, CHOSEN, CRASHED, DIVISIONS, GOES_ON, PICTURE, ROUND_AND_ROUND, chosen, ended_well, in_a_child,
    told_by_a_child,
};
use crate::report::assertions::BUILD;

const CALL_FROM_THE_GAME: usize = 0x51860;
const RUN_A_METHOD: usize = 0x3de1f10;
const INTERPRETER: [Range<usize>; 2] = [0x3de1f10..0x3de253a, 0x3de2550..0x3de9bab];
const TLS_INDEX: usize = 0x6e08b2c;
const ACTIONS: usize = 0x98c1810;
const OPCODE_SCALE: usize = 0x3de2603;
const OPERAND_KEY: usize = 0x6178ee0;
const OPERAND_SCALE: usize = 0x615957c;
const RETURN: &[u8] = &[0xc3];
const STAND_INS: [(usize, &[u8]); 2] = [(0x671590, RETURN), (0x671b00, RETURN)];
const OF_WINDOWS: [(usize, &[u8]); 4] =
    [(0x6794350, b"memcmp\0"), (0x6794358, b"memcpy\0"), (0x6794360, b"memmove\0"), (0x6794368, b"memset\0")];
const NEW_OBJECT: usize = 0x7cd470;
const TYPES: usize = 0xabc3cb0;
const TYPE_BYTES: usize = 0x88;
const VALUE_BYTES: usize = 0x70;
const HEAP: usize = 0xabce1e8;
const FAR_FROM_ALL: usize = 1 << 46;

const FRAMES: usize = 16;
const PROGRAM: u32 = 0x1234_abcd;
const EMPTY: usize = 0;
const SMALL: usize = 0x40;
const NOTHING: u32 = 5;

const ARGUMENT: u16 = 2;
const LOCAL: u16 = 13;
const KEEP: u16 = 24;
const NUMBER: u16 = 33;
const FIELD: u16 = 65;
const OFFSET: u16 = 84;
const READ_A_FIELD: u16 = 60;
const READ_AN_OBJECT: u16 = 62;
const WRITE_A_FIELD: u16 = 101;
const ARGUMENTS_AND_LOCALS: u16 = 131;
const CALL: u16 = 134;
const ASK_THE_GAME: u16 = 139;
const GIVE_ONE: u16 = 145;
const ELEMENT_ADDRESS: u16 = 155;
const JUMP: u16 = 157;
const IF_ZERO: u16 = 160;
const IF_NOT_LESS: u16 = 179;
const READ: u16 = 241;
const WRITE: u16 = 247;
const ADD: u16 = 250;
const LENGTH: u16 = 381;
const ELEMENT: u16 = 386;
const LOAD_SLOTS: [u16; LOADS.len()] = [
    237, 238, 239, 240, 241, 242, 56, 57, 58, 59, 60, 62, 66, 67, 68, 69, 70, 71, 403, 404, 405, 406, 407, 408, 61, 63,
    80, 81, 82, 83, 84, 86, 418, 419, 420, 421, 422, 423, 85, 87, 381, 460, 382, 383, 384, 385, 386, 154, 155, 495,
    497, 499,
];
const FAR: [Range<u16>; 2] = [403..409, 418..424];
const LISTS: [(u16, usize); 6] = [(382, 1), (383, 1), (384, 2), (385, 2), (386, 4), (154, 8)];
const LIST_LENGTH: u8 = 2;
const LIST_HEADER: usize = 0x28;
const BLOCK_SIZES: [u16; 8] = [1, 3, 8, 12, 17, 40, 130, 255];
const STORED: usize = 16;

struct BlockStore {
    slot: u16,
    operands: &'static [u8],
    at: usize,
    asks_at: usize,
    asks_for_the_heap_at: usize,
}

const BLOCK_STORES: [BlockStore; 8] = [
    BlockStore { slot: 104, operands: &[0x24, 16], at: 0x2c, asks_at: 0x3de70fd, asks_for_the_heap_at: 0x3de70ee },
    BlockStore { slot: 112, operands: &[0x24, 16], at: 0x3c, asks_at: 0x3de70fd, asks_for_the_heap_at: 0x3de70ee },
    BlockStore { slot: 118, operands: &[0x24, 16], at: 0x24, asks_at: 0x3de70fd, asks_for_the_heap_at: 0x3de70ee },
    BlockStore { slot: 106, operands: &[0x24, 2], at: 0x2c, asks_at: 0x3de4e17, asks_for_the_heap_at: 0x3de4e08 },
    BlockStore { slot: 120, operands: &[0x24, 2], at: 0x24, asks_at: 0x3de773d, asks_for_the_heap_at: 0x3de773d },
    BlockStore { slot: 439, operands: &[4, 1, 16, 0], at: 0x10c, asks_at: 0x3de9292, asks_for_the_heap_at: 0x3de9283 },
    BlockStore { slot: 445, operands: &[4, 1, 16, 0], at: 0x104, asks_at: 0x3de9292, asks_for_the_heap_at: 0x3de9283 },
    BlockStore { slot: 376, operands: &[1], at: 0, asks_at: 0x3de41a4, asks_for_the_heap_at: 0x3de4195 },
];
const WIDE_LOADS: [(u16, usize, usize); 3] = [(495, 8, 0x3de2dfa), (497, 0x18, 0x3de4eee), (499, 0, 0x3de4587)];
const WIDE_STORES: [(u16, usize, usize); 3] = [(496, 8, 0x3de2b63), (498, 0x18, 0x3de3548), (500, 0, 0x3de6968)];
const WIDE_OFFSETS: [u8; 2] = [0x20, 0x28];
const CLEAR_A_BLOCK: u16 = 377;
const COMPARE_BLOCKS: u16 = 378;
const HOLD_A_BLOCK: u16 = 373;

fn write(at: usize, bytes: &[u8]) {
    let mut before = 0;
    assert_ne!(unsafe { VirtualProtect(at as *const _, bytes.len(), PAGE_EXECUTE_READWRITE, &mut before) }, 0);
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len()) };
}

fn cached() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    coroq_base::names::cached_image(Path::new(&local), "series-x", &BUILD[..16])
}

fn mapped_without_running(at: &Path) -> usize {
    let wide: Vec<u16> = at.as_os_str().encode_wide().chain([0]).collect();
    let module = unsafe { LoadLibraryExW(wide.as_ptr(), null_mut(), DONT_RESOLVE_DLL_REFERENCES) };
    assert!(!module.is_null());
    module as usize
}

fn below_two_gigabytes(bytes: usize) -> usize {
    let kind = MEM_RESERVE | MEM_COMMIT;
    let place = |hint: usize| unsafe { VirtualAlloc(hint as *const _, bytes, kind, PAGE_READWRITE) } as usize;
    (0x1000_0000..0x7000_0000).step_by(0x100_0000).map(place).find(|&at| at != 0).unwrap()
}

fn give_it_a_thread_block(base: usize, slots: usize) {
    for code in INTERPRETER {
        let bytes = unsafe { std::slice::from_raw_parts((base + code.start) as *const u8, code.len()) }.to_vec();
        for (at, read) in bytes.windows(9).enumerate() {
            let fixed = [read[0], read[1] & !0x04, read[2], read[3] & 0xc7];
            if fixed != [0x65, 0x48, 0x8b, 0x04] || read[4..] != [0x25, 0x58, 0, 0, 0] {
                continue;
            }
            let (high, register) = (read[1] >> 2 & 1, read[3] >> 3 & 7);
            let [a, b, c, d] = (slots as u32).to_le_bytes();
            write(base + code.start + at, &[0x48 | high, 0xc7, 0xc0 | register, a, b, c, d, 0x66, 0x90]);
        }
    }
}

struct Encoding {
    opcode: u16,
    operand: u8,
    key: [u8; 8],
}

impl Encoding {
    fn of(base: usize) -> Encoding {
        fn inverse(odd: u16) -> u16 {
            (0..4).fold(odd, |x, _| x.wrapping_mul(2u16.wrapping_sub(odd.wrapping_mul(x))))
        }
        let word = |rva: usize| unsafe { ((base + rva) as *const u16).read_unaligned() };
        let key = unsafe { ((base + OPERAND_KEY) as *const [u8; 8]).read_unaligned() };
        Encoding { opcode: inverse(word(OPCODE_SCALE)), operand: inverse(word(OPERAND_SCALE)) as u8, key }
    }

    fn code(&self, instructions: &[(u16, &[u8])]) -> Vec<u8> {
        let mut code = Vec::new();
        for (slot, operands) in instructions {
            code.extend(slot.wrapping_mul(self.opcode).to_le_bytes());
            code.extend(operands.iter().zip(self.key).map(|(byte, key)| byte.wrapping_mul(self.operand) ^ key));
        }
        code
    }
}

struct Program {
    encoding: Encoding,
    code: Vec<u8>,
    methods: Vec<u32>,
}

impl Program {
    fn add(&mut self, body: &[(u16, &[u8])]) -> u16 {
        let at = self.code.len();
        self.methods.push(at as u32);
        self.code.extend(self.encoding.code(&[(ARGUMENTS_AND_LOCALS, &[0x12])]));
        self.code.extend(self.encoding.code(body));
        at as u16
    }

    fn add_with_a_local_of_six(&mut self, middle: &[(u16, &[u8])]) -> u16 {
        let mut body: Vec<(u16, &[u8])> = vec![(NUMBER + 6, &[]), (KEEP + 1, &[])];
        body.extend(middle);
        body.extend([(LOCAL + 1, &[][..]), (GIVE_ONE, &[])]);
        self.add(&body)
    }

    fn add_a_call_of(&mut self, method: u16) -> u16 {
        let [low, high] = method.to_le_bytes();
        self.add_with_a_local_of_six(&[(ARGUMENT, &[]), (CALL, &[0, low, high]), (KEEP, &[])])
    }

    fn add_a_sum_of(&mut self, count: &[(u16, &[u8])]) -> u16 {
        let bytes = 2 * count.len() as u8;
        let mut body: Vec<(u16, &[u8])> = vec![(NUMBER, &[]), (KEEP, &[]), (NUMBER, &[]), (KEEP + 1, &[])];
        body.push((LOCAL + 1, &[]));
        body.extend(count);
        let (past, again) = ([27, 0, 0, 0], [(30 + bytes).wrapping_neg()]);
        body.extend([(IF_NOT_LESS, &past[..]), (LOCAL, &[]), (ARGUMENT, &[]), (LOCAL + 1, &[]), (ELEMENT, &[])]);
        body.extend([(ADD, &[][..]), (KEEP, &[]), (LOCAL + 1, &[]), (NUMBER + 1, &[]), (ADD, &[]), (KEEP + 1, &[])]);
        body.extend([(JUMP, &again[..]), (LOCAL, &[]), (GIVE_ONE, &[])]);
        self.add(&body)
    }

    fn of_the_tests(base: usize) -> Program {
        let mut program = Program { encoding: Encoding::of(base), code: Vec::new(), methods: Vec::new() };
        let gives_the_field = program.add(&[
            (ARGUMENT, &[]),
            (FIELD, &[0x24]),
            (READ, &[]),
            (KEEP, &[]),
            (LOCAL, &[]),
            (IF_ZERO, &[5]),
            (LOCAL, &[]),
            (GIVE_ONE, &[]),
            (NUMBER + NOTHING as u16, &[]),
            (GIVE_ONE, &[]),
        ]);
        let goes_round = program.add(&[
            (ARGUMENT, &[]),
            (FIELD, &[0x24]),
            (READ, &[]),
            (IF_ZERO, &[(-9i8) as u8]),
            (NUMBER + 1, &[]),
            (GIVE_ONE, &[]),
        ]);
        let asks_the_game = program.add_with_a_local_of_six(&[(ASK_THE_GAME, &action(asked))]);
        program.add_a_call_of(gives_the_field);
        program.add_a_call_of(asks_the_game);
        program.add_a_call_of(goes_round);
        let faults = program.add(&[
            (ARGUMENT, &[]),
            (NUMBER + 1, &[]),
            (WRITE_A_FIELD, &[0x24]),
            (NUMBER + NOTHING as u16, &[]),
            (GIVE_ONE, &[]),
        ]);
        program.add_a_call_of(faults);
        program.add_with_a_local_of_six(&[(ASK_THE_GAME, &action(asked_for_a_call))]);
        program.add(&[(ARGUMENT, &[]), (READ_AN_OBJECT, &[0x10]), (READ_A_FIELD, &[0x24]), (GIVE_ONE, &[])]);
        for (load, slot) in LOADS.iter().zip(LOAD_SLOTS) {
            let [low, high] = offset_for(slot).to_le_bytes();
            let operands: &[u8] = if is_far(slot) { &[low, high] } else { &[low] };
            match load.holder {
                Holder::Pointer | Holder::Length => {
                    program.add(&[(ARGUMENT, &[]), (slot, &[]), (GIVE_ONE, &[])])
                }
                Holder::Address | Holder::Object => {
                    program.add(&[(ARGUMENT, &[]), (slot, operands), (GIVE_ONE, &[])])
                }
                Holder::Element | Holder::ElementAddress => {
                    program.add(&[(ARGUMENT, &[]), (NUMBER + 1, &[]), (slot, &[]), (GIVE_ONE, &[])])
                }
                Holder::OwnAddress | Holder::OwnObject => program.add(&[(slot, operands), (GIVE_ONE, &[])]),
            };
        }
        for (slot, _) in LISTS {
            for number in [NUMBER + 1, NUMBER + 5] {
                program.add(&[(ARGUMENT, &[]), (number, &[]), (slot, &[]), (GIVE_ONE, &[])]);
            }
        }
        for load in &BLOCK_LOADS {
            for size in sizes_of(load) {
                let operands = operands_of(load, size);
                program.add(&[(ARGUMENT, &[]), (load.number, &operands), (GIVE_ONE, &[])]);
            }
        }
        let nothing = [(NUMBER + NOTHING as u16, &[][..]), (GIVE_ONE, &[])];
        for store in &BLOCK_STORES {
            let block = [(ARGUMENT, &[][..]), (NUMBER + 1, &[]), (NUMBER + 2, &[]), (store.slot, store.operands)];
            program.add(&[&block[..], &nothing].concat());
        }
        let size = (STORED as u16).to_le_bytes();
        program.add(&[&[(ARGUMENT, &[][..]), (CLEAR_A_BLOCK, &size)][..], &nothing].concat());
        program.add(&[(ARGUMENT, &[]), (ARGUMENT, &[]), (COMPARE_BLOCKS, &size), (GIVE_ONE, &[])]);
        program.add(&[&[(ARGUMENT, &[][..]), (HOLD_A_BLOCK, &[0, 1])][..], &nothing].concat());
        program.add(&[
            (ARGUMENT, &[]),
            (BLOCK_LOADS[0].number, &[0x24, 8]),
            (IF_ZERO, &[(-8i8) as u8]),
            (NUMBER + 1, &[]),
            (GIVE_ONE, &[]),
        ]);
        for division in &DIVISIONS {
            let read = if division.bytes == 8 { READ_AN_OBJECT } else { READ_A_FIELD };
            let divides = [(NUMBER + 7, &[][..]), (ARGUMENT, &[]), (read, &[0x24]), (division.number, &[])];
            program.add(&[&divides[..], &[(GIVE_ONE, &[])]].concat());
        }
        program.add(&[
            (ARGUMENT, &[]),
            (LENGTH, &[]),
            (IF_ZERO, &[(-6i8) as u8]),
            (NUMBER + 1, &[]),
            (GIVE_ONE, &[]),
        ]);
        program.add_a_sum_of(&[(ARGUMENT, &[]), (LENGTH, &[])]);
        program.add_a_sum_of(&[(NUMBER + 6, &[])]);
        let element = [(ARGUMENT, &[][..]), (NUMBER + 1, &[]), (ELEMENT_ADDRESS, &[])];
        program.add(&[&element[..], &[(OFFSET, &[8][..]), (GIVE_ONE, &[])]].concat());
        program.add(&[&element[..], &[(NUMBER + 7, &[][..]), (WRITE, &[])], &nothing].concat());
        for offset in WIDE_OFFSETS {
            for (load, ..) in WIDE_LOADS {
                program.add(&[(ARGUMENT, &[]), (load, &[offset]), (GIVE_ONE, &[])]);
            }
            for (store, ..) in WIDE_STORES {
                let block = [(ARGUMENT, &[][..]), (NUMBER + 1, &[]), (NUMBER + 2, &[]), (store, &[offset])];
                program.add(&[&block[..], &nothing].concat());
            }
        }
        program.code.extend([0; 16]);
        program
    }
}

fn sizes_of(load: &BlockLoad) -> [u16; BLOCK_SIZES.len()] {
    BLOCK_SIZES.map(|size| if load.operands == Operands::Bytes { size } else { 3 * size })
}

fn block_offset(load: &BlockLoad) -> u16 {
    match load.operands {
        Operands::Bytes => load.number % 0x40,
        Operands::Words => 0x1230 + load.number,
        Operands::OnlySize => 0,
    }
}

fn operands_of(load: &BlockLoad, size: u16) -> Vec<u8> {
    let offset = block_offset(load);
    match load.operands {
        Operands::Bytes => vec![offset as u8, size as u8],
        Operands::Words => [offset, size].map(u16::to_le_bytes).concat(),
        Operands::OnlySize => size.to_le_bytes().to_vec(),
    }
}

fn is_far(slot: u16) -> bool {
    FAR.iter().any(|far| far.contains(&slot))
}

fn offset_for(slot: u16) -> u16 {
    if is_far(slot) { 0x1230 + slot } else { slot % 0x40 }
}

#[repr(C)]
struct Method {
    offset: u32,
    module: *const usize,
}

type Call = unsafe extern "system" fn(*mut usize, *const Method, u32, *const usize, *mut usize, u32);

struct Machine {
    base: usize,
    block: usize,
    thread: Vec<usize>,
    module: Vec<usize>,
    methods: Vec<u32>,
    stack: Vec<usize>,
    _kept: [Vec<usize>; 5],
    _code: Vec<u8>,
}

const GIVES_THE_FIELD: usize = 0;
const GOES_ROUND: usize = 1;
const ASKS_THE_GAME: usize = 2;
const CALLS_THE_FIRST: usize = 3;
const CALLS_THE_ASKING: usize = 4;
const CALLS_THE_ROUND: usize = 5;
const FAULTS: usize = 6;
const CALLS_THE_FAULTY: usize = 7;
const ASKS_FOR_A_CALL: usize = 8;
const READS_ITS_CHILD: usize = 9;
const FIRST_LOAD: usize = 10;
const FIRST_LIST: usize = FIRST_LOAD + LOADS.len();
const FIRST_BLOCK: usize = FIRST_LIST + 2 * LISTS.len();
const FIRST_STORE: usize = FIRST_BLOCK + BLOCK_LOADS.len() * BLOCK_SIZES.len();
const CLEARS_A_BLOCK: usize = FIRST_STORE + BLOCK_STORES.len();
const COMPARES_BLOCKS: usize = CLEARS_A_BLOCK + 1;
const HOLDS_A_BLOCK: usize = COMPARES_BLOCKS + 1;
const GOES_ROUND_A_BLOCK: usize = HOLDS_A_BLOCK + 1;
const FIRST_DIVISION: usize = GOES_ROUND_A_BLOCK + 1;
const GOES_ROUND_A_LENGTH: usize = FIRST_DIVISION + DIVISIONS.len();
const ADDS_A_LIST: usize = GOES_ROUND_A_LENGTH + 1;
const ADDS_SIX: usize = ADDS_A_LIST + 1;
const READS_IN_AN_ELEMENT: usize = ADDS_SIX + 1;
const WRITES_AN_ELEMENT: usize = READS_IN_AN_ELEMENT + 1;
const FIRST_WIDE: usize = WRITES_AN_ELEMENT + 1;
const READ_IN_THE_FIRST: u32 = 8;
const WRITES_A_FIELD: usize = 0x3de5f4f;
const ASKED_AT: u32 = 7;
const CALL_RETURNS_AT: u32 = 14;
const ENOUGH: usize = 50;

static BLOCK: AtomicUsize = AtomicUsize::new(0);
static MACHINE: AtomicPtr<Machine> = AtomicPtr::new(null_mut());
static ASKED_BY: Mutex<Option<String>> = Mutex::new(None);
static ASKED: AtomicUsize = AtomicUsize::new(0);
static STACK_AT_FIRST: AtomicUsize = AtomicUsize::new(0);

extern "system" fn asked(_: *const usize) {
    *ASKED_BY.lock().unwrap() = running(None, Some(BLOCK.load(Ordering::Relaxed)));
}

extern "system" fn asked_for_a_call(_: *const usize) {
    let machine = unsafe { &mut *MACHINE.load(Ordering::Relaxed) };
    let stack = machine.thread[0x90 / 8];
    match ASKED.fetch_add(1, Ordering::Relaxed) {
        0 => STACK_AT_FIRST.store(stack, Ordering::Relaxed),
        ENOUGH => {
            eprintln!("asked again {ENOUGH} times");
            assert!(stack >= STACK_AT_FIRST.load(Ordering::Relaxed) + 8 * ENOUGH);
            end(0);
        }
        _ => {}
    }
    machine.call(CALLS_THE_FAULTY, &[EMPTY]);
}

fn of_windows(name: &[u8]) -> usize {
    unsafe {
        let library = LoadLibraryA(c"vcruntime140.dll".as_ptr().cast());
        GetProcAddress(library, name.as_ptr()).unwrap() as usize
    }
}

fn gives_an_object_that_holds_a_block() -> Vec<u8> {
    let class = vec![0usize; VALUE_BYTES / 8 + 1].leak();
    class[VALUE_BYTES / 8] = STORED;
    let object = vec![class.as_ptr() as usize, 0, 0, 0].leak();
    [&[0x48, 0xb8][..], &(object.as_ptr() as usize).to_le_bytes(), &[0x48, 0x89, 0x01, 0xc3]].concat()
}

fn this_program() -> usize {
    unsafe { GetModuleHandleW(null()) as usize }
}

fn action(function: extern "system" fn(*const usize)) -> [u8; 6] {
    let [a, b, c, d] = ((function as usize - this_program()) as u32).to_le_bytes();
    [a, b, c, d, 0, 0]
}

impl Machine {
    fn new(base: usize) -> Machine {
        for (rva, code) in STAND_INS {
            write(base + rva, code);
        }
        for (rva, name) in OF_WINDOWS {
            write(base + rva, &of_windows(name).to_le_bytes());
        }
        write(base + NEW_OBJECT, &gives_an_object_that_holds_a_block());
        write(base + TYPES + TYPE_BYTES + VALUE_BYTES, &(STORED as u16).to_le_bytes());
        write(base + HEAP, &FAR_FROM_ALL.to_le_bytes());
        write(base + TLS_INDEX, &[0; 4]);
        let slots = below_two_gigabytes(0x1_0000);
        let block = slots + 0x1000;
        unsafe {
            (slots as *mut usize).write(block);
            ((block + 8) as *mut u8).write(1);
            ((block + 0xf48) as *mut u8).write(1);
            ((block + 0x1470) as *mut usize).write(slots + 0x8000);
        }
        BLOCK.store(block, Ordering::Relaxed);
        write(base + ACTIONS, &this_program().to_le_bytes());
        give_it_a_thread_block(base, slots);

        let Program { code, methods, .. } = Program::of_the_tests(base);
        let [mut table, mut module, mut modules, process] = [0x20, 0x40, 4, 0x80].map(|words| vec![0usize; words]);
        let [frames, locals, stack] = [FRAMES * 7, 0x500, 0x80].map(|words| vec![0usize; words]);
        table[0x88 / 8] = base + RUN_A_METHOD;
        module[0x10 / 8] = PROGRAM as usize;
        module[0xe8 / 8] = code.as_ptr() as usize;
        modules[0] = module.as_ptr() as usize;
        module[0x148 / 8] = modules.as_ptr() as usize;
        let mut thread = vec![0usize; 0x20];
        let [from, to] = [frames.as_ptr_range().start, frames.as_ptr_range().end].map(|at| at as usize);
        (thread[0], thread[0x08 / 8]) = (table.as_ptr() as usize, process.as_ptr() as usize);
        (thread[0x40 / 8], thread[0x48 / 8], thread[0x50 / 8], thread[0x58 / 8]) = (from, from - 0x38, from, to);
        for (field, values) in [(0x68, &locals), (0x80, &stack)] {
            thread[field / 8] = values.as_ptr() as usize;
            thread[field / 8 + 1] = values.as_ptr() as usize;
        }
        thread[0x78 / 8] = locals.as_ptr_range().end as usize;
        thread[0x88 / 8] = stack.as_ptr_range().end as usize;
        thread[0x90 / 8] = stack.as_ptr() as usize;
        let _kept = [table, modules, process, frames, locals];
        Machine { base, block, thread, module, methods, stack, _kept, _code: code }
    }

    fn call(&mut self, method: usize, arguments: &[usize]) -> u32 {
        self.whole(method, arguments) as u32
    }

    fn whole(&mut self, method: usize, arguments: &[usize]) -> usize {
        let method = Method { offset: self.methods[method], module: self.module.as_ptr() };
        let call: Call = unsafe { std::mem::transmute(self.base + CALL_FROM_THE_GAME) };
        let mut result = [0xa5a5_a5a5usize];
        let thread = self.thread.as_mut_ptr();
        unsafe { call(thread, &method, arguments.len() as u32, arguments.as_ptr(), result.as_mut_ptr(), 1) };
        result[0]
    }

    fn program_at(&self, method: usize, at: u32) -> String {
        format!("{PROGRAM:#010x} at +{:#x}", self.methods[method] + at)
    }

    fn at_rest(&self) -> ([usize; 6], u64) {
        let depths = unsafe { ((self.block + 0xf30) as *const u64).read() };
        ([0x10, 0x48, 0x50, 0x60, 0x70, 0x90].map(|field| self.thread[field / 8]), depths)
    }
}

fn object(field: u32) -> [u32; 16] {
    let mut object = [0xffff_ffff; 16];
    object[0x2c / 4] = field;
    object
}

fn told_by_the_title(variables: &[(&str, &str)], run: fn(&mut Machine)) -> Option<Told> {
    let Some(at) = cached() else {
        eprintln!("SKIPPED: the title's image is not on this machine");
        return None;
    };
    in_a_child(|| mapped_without_running(&at), |base| run(&mut Machine::new(base)));
    Some(told_by_a_child(variables))
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn the_title_s_interpreter_goes_on_past_an_empty_pointer_as_with_a_zero() {
    let told = told_by_the_title(&[], |machine| {
        let (some, zero) = (object(1234), object(0));
        let [some, zero] = [&some, &zero].map(|object| object.as_ptr() as usize);
        let before = machine.at_rest();
        for (method, of_some, of_none) in [(GIVES_THE_FIELD, 1234, NOTHING), (CALLS_THE_FIRST, 6, 6)] {
            for _ in 0..1_000 {
                assert_eq!(machine.call(method, &[some]), of_some);
                assert_eq!(machine.call(method, &[zero]), of_none);
                assert_eq!(machine.call(method, &[EMPTY]), of_none);
                assert_eq!(machine.at_rest(), before);
            }
        }
    });
    let Some(told) = told else { return };
    ended_well(&told);
    let line = format!("program {PROGRAM:#010x} at +{READ_IN_THE_FIRST:#x}, {GOES_ON}0x2c) at title+0x3de5030");
    assert!(told.log.contains(&line) && !told.log.contains(CALL_ENDED), "{}", told.log);
}

fn kept(bytes: &[u8], kind: usize) -> usize {
    let four = |value: i32| value as u32 as usize;
    match kind {
        0 => four((bytes[0] as i8).into()),
        1 => bytes[0].into(),
        2 => four(i16::from_le_bytes([bytes[0], bytes[1]]).into()),
        3 => u16::from_le_bytes([bytes[0], bytes[1]]).into(),
        4 => four(i32::from_le_bytes(bytes[..4].try_into().unwrap())),
        _ => usize::from_le_bytes(bytes[..8].try_into().unwrap()),
    }
}

fn kind_of(read: &[u8]) -> usize {
    match read {
        [0x0f, 0xbe, ..] => 0,
        [0x0f, 0xb6, ..] => 1,
        [0x0f, 0xbf, ..] => 2,
        [0x0f, 0xb7, ..] => 3,
        [0x8b, ..] => 4,
        [0x48, 0x8b, ..] => 5,
        _ => panic!("{read:x?}"),
    }
}

fn full_of_values() -> Vec<u8> {
    (0..0x2000u32).map(|i| 0x80 | (i * 37 % 127) as u8).collect()
}

fn cut(value: usize, kind: usize) -> usize {
    if kind == 5 { value } else { value as u32 as usize }
}

fn list_of(count: u8, element_bytes: usize, values: &[u8]) -> Vec<u8> {
    let mut list = vec![0u8; LIST_HEADER];
    (list[0x8], list[0x10]) = (count, element_bytes as u8);
    list.extend(values);
    list
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn a_read_past_the_end_of_a_list_gives_nothing_in_the_title_s_interpreter() {
    let told = told_by_the_title(&[], |machine| {
        let values = full_of_values();
        let before = machine.at_rest();
        for (kind, (slot, bytes)) in LISTS.into_iter().enumerate() {
            let list = list_of(LIST_LENGTH, bytes, &values[..0x100]);
            let mut read = |method: usize| cut(machine.whole(method, &[list.as_ptr() as usize]), kind);
            let method = FIRST_LIST + 2 * kind;
            assert_eq!(read(method), kept(&values[bytes..], kind), "{slot}");
            assert_eq!(read(method + 1), 0, "{slot}");
            assert_eq!(machine.at_rest(), before);
        }
    });
    let Some(told) = told else { return };
    ended_well(&told);
    assert!(!told.log.contains(GOES_ON) && !told.log.contains(CALL_ENDED), "{}", told.log);
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn each_load_of_the_title_s_interpreter_gives_nothing_for_an_object_that_is_not_there() {
    let told = told_by_the_title(&[], |machine| {
        let full = full_of_values();
        let zeros = vec![0u8; full.len()];
        let [some, zero] = [&full, &zeros].map(|object| object.as_ptr() as usize);
        let before = machine.at_rest();
        for (i, load, slot) in loads(|load| !is_of_a_list(load) && !load.is_wide()) {
            let kind = kind_of(load.read);
            let at = if load.holder == Holder::Pointer { 0 } else { usize::from(offset_for(slot)) + load.field() };
            assert_eq!(cut(machine.whole(FIRST_LOAD + i, &[some]), kind), kept(&full[at..], kind), "{slot}");
            let nothings = [zero, EMPTY, SMALL];
            for &nothing in &nothings[..if load.holder.is_an_object() { 2 } else { 3 }] {
                assert_eq!(cut(machine.whole(FIRST_LOAD + i, &[nothing]), kind), 0, "{slot}");
                assert_eq!(machine.at_rest(), before);
            }
            eprintln!("expected: {GOES_ON}{at:#x}) at title+{:#x}: it got 0, ", load.reads_at());
        }

        let child = object(1234);
        let parent = [0, 0, 0, child.as_ptr() as usize];
        let alone = [0usize; 4];
        for (first, number) in [(parent.as_ptr() as usize, 1234), (alone.as_ptr() as usize, 0), (EMPTY, 0)] {
            assert_eq!(machine.call(READS_ITS_CHILD, &[first]), number);
            assert_eq!(machine.at_rest(), before);
        }
    });
    let Some(told) = told else { return };
    ended_well(&told);
    let expected: Vec<&str> =
        told.child.stderr.lines().filter_map(|line| Some(line.split_once("expected: ")?.1)).collect();
    let count = loads(|load| !is_of_a_list(load) && !load.is_wide()).count();
    assert_eq!(expected.len(), count, "{}", told.child.stderr);
    for line in expected {
        assert_eq!(told.log.matches(line).count(), 1, "{line}\n{}", told.log);
    }
    assert!(!told.log.contains(CALL_ENDED) && !told.log.contains(ROUND_AND_ROUND), "{}", told.log);
}

fn is_of_a_list(load: &Load) -> bool {
    load.holder == Holder::Length || load.holder.is_an_element()
}

fn loads(wanted: fn(&Load) -> bool) -> impl Iterator<Item = (usize, &'static Load, u16)> {
    let all = LOADS.iter().zip(LOAD_SLOTS).enumerate().map(|(i, (load, slot))| (i, load, slot));
    all.filter(move |(_, load, _)| wanted(load))
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn a_list_that_is_not_there_is_an_empty_one_in_the_title_s_interpreter() {
    let told = told_by_the_title(&[], |machine| {
        let values = full_of_values();
        let before = machine.at_rest();
        for (i, load, slot) in loads(is_of_a_list) {
            let known = LISTS.iter().position(|&(element, _)| element == slot);
            let bytes = known.map_or(0x10, |kind| LISTS[kind].1);
            let list = list_of(LIST_LENGTH, bytes, &values);
            let (there, empty) = (list.as_ptr() as usize, list_of(0, bytes, &values));
            let gives = match (load.holder, known) {
                (Holder::Length, _) => LIST_LENGTH.into(),
                (_, Some(kind)) => kept(&values[bytes..], kind),
                (_, None) => there + LIST_HEADER + bytes,
            };
            let kind = known.unwrap_or(if slot == LENGTH { 0 } else { 5 });
            assert_eq!(cut(machine.whole(FIRST_LOAD + i, &[there]), kind), gives, "{slot}");
            assert_eq!(cut(machine.whole(FIRST_LOAD + i, &[empty.as_ptr() as usize]), kind), 0, "{slot}");
            assert_eq!(machine.whole(FIRST_LOAD + i, &[EMPTY]), 0, "{slot}");
            assert_eq!(machine.at_rest(), before);
            eprintln!("expected: {GOES_ON}0x8) at title+{:#x}: it got 0, ", load.reads_at());
        }

        let mut list = list_of(6, 4, &[1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 5, 0, 0, 0, 6, 0, 0, 0]);
        let there = list.as_mut_ptr() as usize;
        for method in [ADDS_A_LIST, ADDS_SIX] {
            assert_eq!((machine.call(method, &[there]), machine.call(method, &[EMPTY])), (21, 0));
            assert_eq!(machine.at_rest(), before);
        }
        assert_eq!((machine.call(READS_IN_AN_ELEMENT, &[there]), machine.call(READS_IN_AN_ELEMENT, &[EMPTY])), (4, 0));
        assert_eq!((machine.call(WRITES_AN_ELEMENT, &[there]), list[LIST_HEADER + 4]), (NOTHING, 7));
        assert_eq!((machine.call(WRITES_AN_ELEMENT, &[EMPTY]), machine.at_rest()), (0, before));
    });
    let Some(told) = told else { return };
    ended_well(&told);
    let expected: Vec<&str> =
        told.child.stderr.lines().filter_map(|line| Some(line.split_once("expected: ")?.1)).collect();
    assert_eq!(expected.len(), loads(is_of_a_list).count(), "{}", told.child.stderr);
    for line in expected {
        assert!(told.log.contains(line), "{line}\n{}", told.log);
    }
    assert_eq!(told.log.matches(CALL_ENDED).count(), 1, "{}", told.log);
    assert!(told.log.contains("wrote through an empty pointer (address 0x0)"), "{}", told.log);
    assert!(!told.log.contains(ROUND_AND_ROUND), "{}", told.log);
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn a_script_that_looks_for_a_missing_list_once_a_picture_goes_on_in_the_title_s_interpreter() {
    let told = told_by_the_title(&[], |machine| {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(2) {
            PICTURE.fetch_add(1, Ordering::Relaxed);
            assert_eq!(machine.call(ADDS_A_LIST, &[EMPTY]), 0);
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let Some(told) = told else { return };
    ended_well(&told);
    assert!(told.log.contains(GOES_ON) && !told.log.contains(CALL_ENDED), "{}", told.log);
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn a_script_asked_for_ever_to_wait_for_a_missing_list_ends_the_run_of_the_title() {
    let told = told_by_the_title(&[], |machine| {
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(20) {
            assert_eq!(machine.call(GOES_ROUND_A_LENGTH, &[EMPTY]), 0);
        }
    });
    let Some(told) = told else { return };
    assert_eq!((told.child.code, told.reports.len()), (CRASHED, 1), "{}\n{}", told.child.stderr, told.log);
    assert!(told.reports[0].contains("\n  read at 0x8: "), "{}", told.reports[0]);
    assert_eq!(told.log.matches(ROUND_AND_ROUND).count(), 1, "{}", told.log);
    assert!(told.log.contains("again and again, at title+0x3de915c: the run ends there"), "{}", told.log);
}

fn block_given(machine: &mut Machine, method: usize, object: usize) -> (usize, Vec<u8>) {
    let before = machine.at_rest();
    machine.stack.fill(0xa5a5_a5a5_a5a5_a5a5);
    let last = machine.whole(method, &[object]);
    assert_eq!(machine.at_rest(), before);
    (last, machine.stack[1..].iter().flat_map(|word| word.to_le_bytes()).collect())
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn each_block_load_of_the_title_s_interpreter_gives_zeros_for_an_object_that_is_not_there() {
    let told = told_by_the_title(&[], |machine| {
        let full = full_of_values();
        let zeros = vec![0u8; full.len()];
        let mut method = FIRST_BLOCK;
        for load in &BLOCK_LOADS {
            let at = usize::from(block_offset(load)) + load.fields.unwrap_or(0);
            for size in sizes_of(load).map(usize::from) {
                let (_, some) = block_given(machine, method, full.as_ptr() as usize);
                assert_eq!(some[..size], full[at..at + size], "{} {size}", load.number);
                assert_eq!(some[size.next_multiple_of(8)..], vec![0xa5; some.len() - size.next_multiple_of(8)]);
                let zero = block_given(machine, method, zeros.as_ptr() as usize);
                for nothing in [EMPTY, SMALL] {
                    if nothing != EMPTY && load.fields.is_some() {
                        continue;
                    }
                    let none = block_given(machine, method, nothing);
                    assert_eq!(none.1[..size], vec![0; size], "{} {size}", load.number);
                    assert_eq!(none.1[8..], zero.1[8..], "{} {size}", load.number);
                    assert!(size < 8 || none == zero, "{} {size}", load.number);
                }
                method += 1;
            }
            eprintln!("expected: {GOES_ON}{at:#x}) at title+{:#x}: it got 0, ", load.calls_at());
        }
    });
    let Some(told) = told else { return };
    ended_well(&told);
    let expected: Vec<&str> =
        told.child.stderr.lines().filter_map(|line| Some(line.split_once("expected: ")?.1)).collect();
    assert_eq!(expected.len(), BLOCK_LOADS.len(), "{}", told.child.stderr);
    for line in expected {
        assert!(told.log.contains(line), "{line}\n{}", told.log);
    }
    assert!(!told.log.contains(CALL_ENDED) && !told.log.contains(ROUND_AND_ROUND), "{}", told.log);
}

fn wide(first: usize) -> impl Iterator<Item = (usize, usize)> {
    let step = WIDE_LOADS.len() + WIDE_STORES.len();
    WIDE_OFFSETS.into_iter().enumerate().map(move |(i, offset)| (FIRST_WIDE + first + i * step, offset.into()))
}

fn place_of_16_bytes(object: &[u8], at: usize) -> usize {
    (object.as_ptr() as usize).next_multiple_of(16) + at.wrapping_neg() % 16
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn sixteen_bytes_of_an_object_that_is_not_there_are_zeros_in_the_title_s_interpreter() {
    let told = told_by_the_title(&[], |machine| {
        let full = full_of_values();
        let zeros = vec![0u8; full.len()];
        for (i, (number, field, read_at)) in WIDE_LOADS.into_iter().enumerate() {
            for (method, offset) in wide(i) {
                let at = offset + field;
                let [there, zero] = [&full, &zeros].map(|object| place_of_16_bytes(object, at));
                let from = there + at - full.as_ptr() as usize;
                assert_eq!(block_given(machine, method, there).1[..16], full[from..from + 16], "{number}");
                let none = block_given(machine, method, EMPTY);
                assert_eq!((&none.1[..16], &none), (&[0; 16][..], &block_given(machine, method, zero)), "{number}");
                eprintln!("expected: {GOES_ON}{at:#x}) at title+{read_at:#x}: it got 0, ");
            }
        }
    });
    let Some(told) = told else { return };
    ended_well(&told);
    let expected: Vec<&str> =
        told.child.stderr.lines().filter_map(|line| Some(line.split_once("expected: ")?.1)).collect();
    assert_eq!(expected.len(), WIDE_LOADS.len() * WIDE_OFFSETS.len(), "{}", told.child.stderr);
    for line in expected {
        assert!(told.log.contains(line), "{line}\n{}", told.log);
    }
    assert!(!told.log.contains(CALL_ENDED) && !told.log.contains(ROUND_AND_ROUND), "{}", told.log);
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn sixteen_bytes_written_into_an_object_that_is_not_there_end_the_call_in_the_title_s_interpreter() {
    let told = told_by_the_title(&[], |machine| {
        let before = machine.at_rest();
        for (i, (number, field, writes_at)) in WIDE_STORES.into_iter().enumerate() {
            for (method, offset) in wide(WIDE_LOADS.len() + i) {
                let (mut object, at) = (full_of_values(), offset + field);
                let there = place_of_16_bytes(&object, at);
                assert_eq!(machine.call(method, &[there]), NOTHING);
                let mut expected = full_of_values();
                let from = there + at - object.as_mut_ptr() as usize;
                expected[from..from + 16].copy_from_slice([1u64, 2].map(u64::to_le_bytes).as_flattened());
                assert!(object == expected, "{number}");
                assert_eq!((machine.call(method, &[EMPTY]), machine.at_rest()), (0, before));
                eprintln!("expected: wrote through an empty pointer (address {at:#x}) at title+{writes_at:#x}, in a ");
            }
        }
    });
    let Some(told) = told else { return };
    ended_well(&told);
    let expected: Vec<&str> =
        told.child.stderr.lines().filter_map(|line| Some(line.split_once("expected: ")?.1)).collect();
    assert_eq!(expected.len(), WIDE_STORES.len() * WIDE_OFFSETS.len(), "{}", told.child.stderr);
    for line in expected {
        assert!(told.log.contains(line), "{line}\n{}", told.log);
    }
    assert!(!told.log.contains("it got 0"), "{}", told.log);
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn a_block_copied_into_an_object_that_is_not_there_ends_the_call_in_the_title_s_interpreter() {
    let told = told_by_the_title(&[], |machine| {
        let before = machine.at_rest();
        let ends = |machine: &mut Machine, method: usize, what: &str, call: usize| {
            assert_eq!(machine.call(method, &[EMPTY]), 0);
            assert_eq!(machine.at_rest(), before);
            eprintln!("expected: {what} at title+{call:#x}, in a script call the game made: {CALL_ENDED}");
        };
        for (i, store) in BLOCK_STORES.iter().enumerate() {
            let mut object = full_of_values();
            assert_eq!(machine.call(FIRST_STORE + i, &[object.as_mut_ptr() as usize]), NOTHING);
            assert_eq!(machine.at_rest(), before);
            let mut expected = full_of_values();
            for (word, value) in [1u8, 2].into_iter().enumerate() {
                let word = store.at + 8 * word;
                assert_eq!(object[word..word + 4], [value, 0, 0, 0], "{}", store.slot);
                expected[word..word + 8].copy_from_slice(&object[word..word + 8]);
            }
            assert!(object == expected, "{}", store.slot);
            let wrote = format!("wrote through an empty pointer (address {:#x})", store.at);
            ends(machine, FIRST_STORE + i, &wrote, store.asks_at);
            write(machine.base + HEAP, &0usize.to_le_bytes());
            ends(machine, FIRST_STORE + i, &wrote, store.asks_for_the_heap_at);
            write(machine.base + HEAP, &FAR_FROM_ALL.to_le_bytes());
        }

        let mut object = full_of_values();
        let there = object.as_mut_ptr() as usize;
        assert_eq!(machine.call(COMPARES_BLOCKS, &[there]), 1);
        assert_eq!(machine.call(HOLDS_A_BLOCK, &[there]), NOTHING);
        assert_eq!(machine.call(CLEARS_A_BLOCK, &[there]), NOTHING);
        assert_eq!((&object[..STORED], &object[STORED..]), (&[0; STORED][..], &full_of_values()[STORED..]));
        ends(machine, CLEARS_A_BLOCK, "wrote through an empty pointer (address 0x0)", 0x3de612f);
        ends(machine, HOLDS_A_BLOCK, "read through an empty pointer (address 0x0)", 0x3de2c0f);
        assert_eq!(machine.call(COMPARES_BLOCKS, &[EMPTY]), 0);
        assert_eq!(machine.at_rest(), before);
    });
    let Some(told) = told else { return };
    ended_well(&told);
    let expected: Vec<&str> =
        told.child.stderr.lines().filter_map(|line| Some(line.split_once("expected: ")?.1)).collect();
    assert_eq!(expected.len(), 2 * BLOCK_STORES.len() + 2, "{}", told.child.stderr);
    for line in expected {
        assert!(told.log.contains(line), "{line}\n{}", told.log);
    }
    assert!(told.log.contains("at title+0x3de845d, in a script call"), "{}", told.log);
    assert!(!told.log.contains("it got 0"), "{}", told.log);
}

fn ends_the_run_without_the_switch(run: fn(&mut Machine), fault: &str) {
    let Some(told) = told_by_the_title(&[("COROQ_SCRIPT_SKIP", "0")], run) else { return };
    assert_eq!((told.child.code, told.reports.len()), (CRASHED, 1), "{}\n{}", told.child.stderr, told.log);
    assert!(told.reports[0].contains(fault) && !told.log.contains("title fault"), "{}", told.reports[0]);
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn without_the_switch_a_block_copied_from_nothing_ends_the_run_of_the_title() {
    ends_the_run_without_the_switch(|machine| _ = machine.call(FIRST_BLOCK, &[EMPTY]), "\n  read at 0x8: ");
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn without_the_switch_a_block_copied_into_nothing_ends_the_run_of_the_title() {
    ends_the_run_without_the_switch(|machine| _ = machine.call(FIRST_STORE, &[EMPTY]), "\n  write at 0x2c: ");
}

fn divisor(number: u32) -> [u32; 16] {
    let mut object = [0; 16];
    object[0x2c / 4] = number;
    object
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn a_division_by_what_was_read_from_nothing_ends_the_call_in_the_title_s_interpreter() {
    let told = told_by_the_title(&[], |machine| {
        let (four, zero) = (divisor(4), divisor(0));
        let [four, zero] = [&four, &zero].map(|object| object.as_ptr() as usize);
        let before = machine.at_rest();
        for (i, division) in DIVISIONS.iter().enumerate() {
            assert_eq!(machine.call(FIRST_DIVISION + i, &[four]), division.gives, "{}", division.number);
            for by in [zero, EMPTY] {
                assert_eq!(machine.call(FIRST_DIVISION + i, &[by]), 0, "{}", division.number);
                assert_eq!(machine.at_rest(), before);
            }
        }
    });
    let Some(told) = told else { return };
    ended_well(&told);
    for division in &DIVISIONS {
        let at = format!("at title+{:#x}, in a script call the game made", division.divides_at());
        assert!(told.log.contains(&format!(", divided by zero {at}: {CALL_ENDED}")), "{at}\n{}", told.log);
    }
    assert!(told.log.contains(GOES_ON), "{}", told.log);
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn without_the_switch_a_division_by_zero_ends_the_run_of_the_title() {
    for i in 0..DIVISIONS.len() {
        let told = told_by_the_title(&[("COROQ_SCRIPT_SKIP", "0"), (CHOSEN, &i.to_string())], |machine| {
            machine.call(FIRST_DIVISION + chosen(), &[divisor(0).as_ptr() as usize]);
        });
        let Some(told) = told else { return };
        assert_eq!((told.child.code, told.reports.len()), (CRASHED, 1), "{}\n{}", told.child.stderr, told.log);
        let report = &told.reports[0];
        assert!(report.contains("exception: 0xC0000094 ") && !told.log.contains("title fault"), "{report}");
    }
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn without_the_switch_16_bytes_that_are_not_there_end_the_run_of_the_title() {
    let nowhere = "\n  read at 0xffffffffffffffff: ";
    ends_the_run_without_the_switch(|machine| _ = machine.call(FIRST_WIDE, &[EMPTY]), nowhere);
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn without_the_switch_16_bytes_written_into_nothing_end_the_run_of_the_title() {
    let nowhere = "\n  read at 0xffffffffffffffff: ";
    ends_the_run_without_the_switch(|machine| _ = machine.call(FIRST_WIDE + WIDE_LOADS.len(), &[EMPTY]), nowhere);
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn the_title_s_interpreter_leaves_a_script_that_goes_round_for_ever() {
    let told = told_by_the_title(&[], |machine| {
        for method in [GOES_ROUND, GOES_ROUND_A_BLOCK, GOES_ROUND_A_LENGTH] {
            assert_eq!(machine.call(method, &[object(1).as_ptr() as usize]), 1);
            let (started, before) = (Instant::now(), machine.at_rest());
            assert_eq!(machine.call(method, &[EMPTY]), 0);
            assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
            assert_eq!(machine.at_rest(), before);
        }
    });
    let Some(told) = told else { return };
    ended_well(&told);
    assert_eq!(told.log.matches(ROUND_AND_ROUND).count(), 3, "{}", told.log);
}

fn ends_calls(machine: &mut Machine) {
    MACHINE.store(machine, Ordering::Relaxed);
    let some = object(1234);
    let some = some.as_ptr() as usize;
    let before = machine.at_rest();
    assert_eq!(machine.call(CALLS_THE_FAULTY, &[some]), 6);
    for _ in 0..10 * FRAMES {
        assert_eq!(machine.call(FAULTS, &[EMPTY]), 0);
        assert_eq!(machine.at_rest(), before);
    }
    for _ in 0..10 * FRAMES {
        assert_eq!(machine.call(CALLS_THE_FAULTY, &[EMPTY]), 0);
        assert_eq!(machine.at_rest().0, before.0);
    }
    for _ in 0..10 * FRAMES {
        ASKED.store(0, Ordering::Relaxed);
        assert_eq!(machine.call(ASKS_FOR_A_CALL, &[EMPTY]), 6);
        assert_eq!((machine.at_rest().0, ASKED.load(Ordering::Relaxed)), (before.0, 1));
    }
    assert_eq!(machine.call(CALLS_THE_ROUND, &[EMPTY]), 0);
    assert_eq!(machine.at_rest().0, before.0);
    assert_eq!(machine.call(CALLS_THE_FIRST, &[some]), 6);
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn a_call_that_ends_gives_back_all_it_took_from_the_title_s_interpreter() {
    let Some(told) = told_by_the_title(&[], ends_calls) else { return };
    ended_well(&told);
    let line = format!("wrote through an empty pointer (address 0x2c) at title+{WRITES_A_FIELD:#x}, in a script call");
    assert!(told.log.contains(&line), "{}", told.log);
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn without_the_switch_the_calls_that_end_use_up_the_title_s_frames() {
    let told = told_by_the_title(&[("COROQ_SCRIPT_SKIP", "0")], |machine| {
        for ended in 0..FRAMES {
            eprintln!("ended so far: {ended}");
            machine.call(FAULTS, &[EMPTY]);
        }
        machine.call(FAULTS, &[EMPTY]);
        eprintln!("one call more than there are frames");
    });
    let Some(told) = told else { return };
    assert_eq!((told.child.code, told.reports.len()), (CRASHED, 1), "{}\n{}", told.child.stderr, told.log);
    let last = format!("ended so far: {}", FRAMES - 1);
    assert!(told.child.stderr.contains(&last), "{}", told.child.stderr);
    assert!(!told.child.stderr.contains("one call more"), "{}", told.child.stderr);
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn without_the_switch_a_script_whose_action_ran_a_call_that_ends_asks_for_ever_and_fills_its_stack() {
    let told = told_by_the_title(&[("COROQ_SCRIPT_SKIP", "0")], |machine| {
        MACHINE.store(machine, Ordering::Relaxed);
        machine.call(ASKS_FOR_A_CALL, &[EMPTY]);
        eprintln!("the call came back");
    });
    let Some(told) = told else { return };
    ended_well(&told);
    assert!(told.child.stderr.contains(&format!("asked again {ENOUGH} times")), "{}", told.child.stderr);
    assert!(!told.child.stderr.contains("the call came back"), "{}", told.child.stderr);
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn the_scripts_that_run_are_told_from_the_title_s_own_frames() {
    let told = told_by_the_title(&[("COROQ_SCRIPT_FAULT", "1")], |machine| {
        assert_eq!(running(None, Some(machine.block)), None);
        let asked_at = machine.program_at(ASKS_THE_GAME, ASKED_AT);
        let asked_by = |machine: &mut Machine, method: usize| {
            assert_eq!(machine.call(method, &[EMPTY]), 6);
            ASKED_BY.lock().unwrap().take().unwrap()
        };
        assert_eq!(asked_by(machine, ASKS_THE_GAME), format!("program {asked_at}"));
        let called_from = machine.program_at(CALLS_THE_ASKING, CALL_RETURNS_AT);
        assert_eq!(asked_by(machine, CALLS_THE_ASKING), format!("program {asked_at}, called from {called_from}"));
        assert_eq!(running(None, Some(machine.block)), None);

        let read_at = machine.program_at(GIVES_THE_FIELD, READ_IN_THE_FIRST);
        let called_from = machine.program_at(CALLS_THE_FIRST, CALL_RETURNS_AT);
        eprintln!("expected: script: program {read_at}, called from {called_from}");
        machine.call(CALLS_THE_FIRST, &[EMPTY]);
    });
    let Some(told) = told else { return };
    assert_eq!((told.child.code, told.reports.len()), (CRASHED, 1), "{}\n{}", told.child.stderr, told.log);
    let expected = told.child.stderr.lines().find_map(|line| line.strip_prefix("expected: ")).unwrap();
    let report = &told.reports[0];
    assert!(report.contains("cause: crash") && report.contains(&format!("\n{expected}\n")), "{expected}\n{report}");
}
