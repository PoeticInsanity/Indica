// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::System::LibraryLoader::{DONT_RESOLVE_DLL_REFERENCES, LoadLibraryExW};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_READWRITE, VirtualAlloc, VirtualProtect,
};

use super::super::child::Told;
use super::running;
use super::tests::{CALL_ENDED, CRASHED, GOES_ON, ROUND_AND_ROUND, ended_well, in_a_child, told_by_a_child};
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
const COPY: &[u8] = &[0x56, 0x57, 0x48, 0x89, 0xcf, 0x48, 0x89, 0xd6, 0x4c, 0x89, 0xc1, 0xf3, 0xa4, 0x5f, 0x5e, 0xc3];
const FILL: &[u8] = &[0x57, 0x48, 0x89, 0xcf, 0x89, 0xd0, 0x4c, 0x89, 0xc1, 0xf3, 0xaa, 0x5f, 0xc3];
const STAND_INS: [(usize, &[u8]); 4] = [(0x671590, RETURN), (0x671b00, RETURN), (0x5f40560, COPY), (0x5f40580, FILL)];

const FRAMES: usize = 16;
const PROGRAM: u32 = 0x1234_abcd;
const EMPTY: usize = 0;
const NOTHING: u32 = 5;

const ARGUMENT: u16 = 2;
const LOCAL: u16 = 13;
const KEEP: u16 = 24;
const NUMBER: u16 = 33;
const FIELD: u16 = 65;
const ARGUMENTS_AND_LOCALS: u16 = 131;
const CALL: u16 = 134;
const ASK_THE_GAME: u16 = 139;
const GIVE_ONE: u16 = 145;
const IF_ZERO: u16 = 160;
const READ: u16 = 241;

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
    methods: [u32; 5],
    _kept: [Vec<usize>; 6],
    _code: Vec<u8>,
}

const GIVES_THE_FIELD: usize = 0;
const GOES_ROUND: usize = 1;
const ASKS_THE_GAME: usize = 2;
const CALLS_THE_FIRST: usize = 3;
const CALLS_THE_ASKING: usize = 4;
const READ_IN_THE_FIRST: u32 = 8;
const ASKED_AT: u32 = 3;
const CALL_RETURNS_AT: u32 = 14;

static BLOCK: AtomicUsize = AtomicUsize::new(0);
static ASKED_BY: Mutex<Option<String>> = Mutex::new(None);

extern "system" fn asked(_: *const usize) {
    *ASKED_BY.lock().unwrap() = running(None, Some(BLOCK.load(Ordering::Relaxed)));
}

impl Machine {
    fn new(base: usize) -> Machine {
        for (rva, code) in STAND_INS {
            write(base + rva, code);
        }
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
        write(base + ACTIONS, &(asked as *const () as usize).to_le_bytes());
        give_it_a_thread_block(base, slots);

        let encoding = Encoding::of(base);
        let start = (ARGUMENTS_AND_LOCALS, &[0x10][..]);
        let gives_the_field = encoding.code(&[
            start,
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
        let goes_round = encoding.code(&[
            start,
            (ARGUMENT, &[]),
            (FIELD, &[0x24]),
            (READ, &[]),
            (IF_ZERO, &[(-9i8) as u8]),
            (NUMBER + 1, &[]),
            (GIVE_ONE, &[]),
        ]);
        let asks_the_game = encoding.code(&[start, (ASK_THE_GAME, &[0; 6]), (NUMBER + 1, &[]), (GIVE_ONE, &[])]);
        let caller = |at: usize| {
            encoding.code(&[
                start,
                (NUMBER + 6, &[]),
                (KEEP + 1, &[]),
                (ARGUMENT, &[]),
                (CALL, &[0, at as u8, 0]),
                (KEEP, &[]),
                (LOCAL + 1, &[]),
                (GIVE_ONE, &[]),
            ])
        };
        let calls_the_first = caller(0);
        let calls_the_asking = caller(gives_the_field.len() + goes_round.len());
        let parts = [gives_the_field, goes_round, asks_the_game, calls_the_first, calls_the_asking];
        let mut at = 0;
        let methods = parts.each_ref().map(|part| {
            at += part.len();
            (at - part.len()) as u32
        });
        let mut code = parts.concat();
        code.extend([0; 16]);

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
        let _kept = [table, modules, process, frames, locals, stack];
        Machine { base, block, thread, module, methods, _kept, _code: code }
    }

    fn call(&mut self, method: usize, arguments: &[usize]) -> u32 {
        let method = Method { offset: self.methods[method], module: self.module.as_ptr() };
        let call: Call = unsafe { std::mem::transmute(self.base + CALL_FROM_THE_GAME) };
        let mut result = [0xa5a5_a5a5usize];
        let thread = self.thread.as_mut_ptr();
        unsafe { call(thread, &method, arguments.len() as u32, arguments.as_ptr(), result.as_mut_ptr(), 1) };
        result[0] as u32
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

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn the_title_s_interpreter_leaves_a_script_that_goes_round_for_ever() {
    let told = told_by_the_title(&[], |machine| {
        let some = object(1);
        assert_eq!(machine.call(GOES_ROUND, &[some.as_ptr() as usize]), 1);
        let started = std::time::Instant::now();
        machine.call(GOES_ROUND, &[EMPTY]);
        assert!(started.elapsed() < std::time::Duration::from_secs(10), "{:?}", started.elapsed());
    });
    let Some(told) = told else { return };
    ended_well(&told);
    assert_eq!(told.log.matches(ROUND_AND_ROUND).count(), 1, "{}", told.log);
}

#[test]
#[ignore = "runs the title's own script interpreter, from the cached image"]
fn the_scripts_that_run_are_told_from_the_title_s_own_frames() {
    let told = told_by_the_title(&[("COROQ_SCRIPT_FAULT", "1")], |machine| {
        assert_eq!(running(None, Some(machine.block)), None);
        let asked_at = machine.program_at(ASKS_THE_GAME, ASKED_AT);
        let asked_by = |machine: &mut Machine, method: usize| {
            assert_eq!(machine.call(method, &[EMPTY]) & 0xff, if method == ASKS_THE_GAME { 1 } else { 6 });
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
