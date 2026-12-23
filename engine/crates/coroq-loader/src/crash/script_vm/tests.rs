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
use super::ending::RETURN;
use super::*;

const CHILD: &str = "COROQ_TEST_SCRIPT_READS";
pub(super) const CRASHED: Option<i32> = Some(3);
const READ_32: usize = 0x3de5028;
const OBJECT_FIELD: usize = 0x2c;
const RUNS_ON: usize = 0x3de264b;
const CALL_LEAVES: usize = 0x671b00;
const LEAVE_CALL: usize = 0x3de7d69;
const ELSEWHERE: usize = 0x51900;
const READS_A_FIELD: usize = 0x3de5ce0;
const AFTER_THE_RETURN: usize = 0x3de7af1;
const UNWINDS: usize = 0x51a00;
const UNWIND: [u8; 24] = [
    0x01, 0x00, 0x0a, 0x00, 0x00, 0x01, 0xc1, 0x00, 0x00, 0xf0, 0x00, 0xe0, 0x00, 0xd0, 0x00, 0xc0, 0x00, 0x70, 0x00,
    0x60, 0x00, 0x50, 0x00, 0x30,
];
const IMAGE_END: usize = 0x3dea000;
const PAGES: [std::ops::Range<usize>; 3] = [0x51000..0x52000, 0x671000..0x672000, 0x3de1000..IMAGE_END];

const PROGRAM: u32 = 0x1234_abcd;
const INSTRUCTION: usize = 0x10;
const CALLED_FROM: usize = 0x18;

static PICTURE: AtomicU64 = AtomicU64::new(0);

fn read_at(base: usize, rsp: usize, thread: usize, load: usize, pointer: usize) -> CONTEXT {
    let mut context: CONTEXT = unsafe { std::mem::zeroed() };
    context.Rip = (base + load + READ_AT) as u64;
    context.Rsp = rsp as u64;
    context.Rcx = (thread + 0x1000) as u64;
    context.Rdx = pointer as u64;
    context.R13 = (thread + 0x90) as u64;
    context.Rsi = (thread + 0x2000 + OPCODE_BYTES) as u64;
    context
}

fn memory_of_a_read(base: usize, rsp: usize, thread: usize, pointer: usize) -> Memory {
    let mut memory = Memory::of_a_script_call(base, rsp, thread);
    for (rva, code) in LOADS.iter().chain(&STORES) {
        memory.set(base + rva, code);
    }
    memory.set(thread + 0x90, &(thread + 0x1000).to_le_bytes());
    memory.set(thread + 0x1000 - 8, &pointer.to_le_bytes());
    memory
}

#[test]
fn each_load_goes_on_at_the_jump_to_its_store() {
    let (base, rsp, thread) = (0x7ffd2f090000, 0x84b54fdf30, 0x93aba1230);
    for pointer in [0, OBJECT_FIELD, 0xfff8] {
        let memory = memory_of_a_read(base, rsp, thread, pointer);
        for (load, resume, store) in [
            (0x3de440a, 0x3de4415, 0x3de7de2),
            (0x3de45d0, 0x3de45db, 0x3de7de2),
            (0x3de4754, 0x3de475f, 0x3de7de2),
            (0x3de4adf, 0x3de4aea, 0x3de7de2),
            (READ_32, 0x3de5032, 0x3de7de2),
            (0x3de554b, 0x3de5556, 0x3de832b),
        ] {
            let context = read_at(base, rsp, thread, load, pointer);
            let passed = past_a_load(base, pointer, &context, &|at, buf| memory.read(at, buf)).unwrap();
            assert_eq!(passed.resume, base + resume);
            assert_eq!(passed.at, Where { thread, instruction: thread + 0x2000 });
            assert!(SCRIPT_VM.body.contains(&resume));
            let code = LOADS.iter().find(|(start, _)| *start == load).unwrap().1;
            let jump = &code[resume - load..];
            assert_eq!((jump[0], jump.len()), (0xe9, JUMP_BYTES));
            let distance = i32::from_le_bytes(jump[1..].try_into().unwrap()) as isize;
            assert_eq!((resume + JUMP_BYTES).wrapping_add_signed(distance), store);
        }
    }
}

#[test]
fn a_read_that_is_not_quite_that_one_is_left_alone() {
    let (base, rsp, thread) = (0x7ffd2f090000, 0x84b54fdf30, 0x93aba1230);
    let passes = |memory: &Memory, context: &CONTEXT, address: usize| {
        past_a_load(base, address, context, &|at, buf| memory.read(at, buf)).is_some()
    };
    let memory = memory_of_a_read(base, rsp, thread, OBJECT_FIELD);
    let context = read_at(base, rsp, thread, READ_32, OBJECT_FIELD);
    assert!(passes(&memory, &context, OBJECT_FIELD));
    assert!(!passes(&memory, &context, OBJECT_FIELD + 8));
    let changes: [fn(&mut CONTEXT); 6] = [
        |c| c.Rip += 2,
        |c| c.Rsp += 8,
        |c| c.Rcx += 8,
        |c| c.Rdx += 8,
        |c| c.R13 += 8,
        |c| c.Rip = 0x1000,
    ];
    for change in changes {
        let mut context = context;
        change(&mut context);
        assert!(!passes(&memory, &context, OBJECT_FIELD));
    }
    for (rva, code) in SCRIPT_VM.code.iter().chain([&LOADS[4]]).chain(&STORES) {
        let mut memory = memory_of_a_read(base, rsp, thread, OBJECT_FIELD);
        let mut other = code.to_vec();
        other[code.len() - 1] ^= 1;
        memory.set(base + rva, &other);
        assert!(!passes(&memory, &context, OBJECT_FIELD), "{rva:#x}");
    }
    for (at, word) in [(thread + 0x10, 2usize), (thread + 0x90, thread + 0x1008), (thread + 0x1000 - 8, 0x34)] {
        let mut memory = memory_of_a_read(base, rsp, thread, OBJECT_FIELD);
        memory.set(at, &word.to_le_bytes());
        assert!(!passes(&memory, &context, OBJECT_FIELD), "{at:#x}");
    }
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
        "mov rax, rsp",
        "sub rsp, 0x608",
        "mov rsi, rcx",
        "mov rdi, rsp",
        "mov ecx, 0xc0",
        "rep movsq",
        "mov rdi, rax",
        "mov rbp, [rbx]",
        "mov rsi, [rbx + 8]",
        "lea r13, [rbp + 0x90]",
        "lea r12, [rip + 3f]",
        "mov r14, [rbx + 24]",
        "test r14, r14",
        "jne 5f",
        "lea r14, [rip + 2f]",
        "5:",
        "jmp [rbx + 16]",
        "2:",
        "mov eax, 1",
        "jmp 4f",
        "3:",
        "mov eax, 2",
        "4:",
        "mov rsp, rdi",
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
        for (rva, code) in SCRIPT_VM.code.iter().chain(&LOADS).chain(&STORES).chain(&RETURN) {
            image.write(*rva, code);
        }
        image.write(READS_A_FIELD, &[0x49, 0x8b, 0x4d, 0x00, 0x48, 0x8b, 0x51, 0xf8, 0x8b, 0x12, 0x41, 0xff, 0xe6]);
        image.write(AFTER_THE_RETURN, &[0xe9]);
        image.write(AFTER_THE_RETURN + 1, &(LEAVE_CALL as i32 - 7 - (AFTER_THE_RETURN as i32 + 5)).to_le_bytes());
        image.write(RUNS_ON, &[0x41, 0xff, 0xe6]);
        image.write(CALL_LEAVES, &[0x41, 0xff, 0xe4]);
        let distance = CALL_LEAVES as i32 - (LEAVE_CALL as i32 + 5);
        image.write(LEAVE_CALL + 1, &distance.to_le_bytes());
        image.write(ELSEWHERE, &[0x8b, 0x01, 0xc3]);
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
        script.thread[0x90 / 8] = &raw const script.stack[2] as usize;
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
        let mut frame = [0usize; 0xc0];
        (frame[0x5b0 / 8], frame[0x5b8 / 8]) = (stack, 1);
        frame[0x50 / 8] = module;
        frame[SCRIPT_VM.thread_slot / 8] = thread;
        frame[SCRIPT_VM.stack_slot / 8] = thread + SCRIPT_VM.stack_field;
        frame[SCRIPT_VM.return_slot / 8] = self.base + SCRIPT_VM.called_from;
        frame[SCRIPT_VM.wrapper_slot / 8] = self.base + SCRIPT_VM.wrapper_return;
        let operands = &raw const script.code[INSTRUCTION + OPCODE_BYTES] as usize;
        let entry = Entry { thread, operands, at: self.base + load, runs_on };
        match unsafe { enter(&frame, &entry) } {
            1 => Out::WentOn,
            2 => Out::Ended,
            other => panic!("{other}"),
        }
    }
}

struct Script {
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

#[test]
fn a_script_that_reads_through_an_empty_pointer_goes_on_as_with_a_zero() {
    with_an_image(|image| {
        let nothing = 0u64;
        let mut kept = Vec::new();
        for (load, _) in LOADS {
            for pointer in [0, OBJECT_FIELD, 0xfff8] {
                let mut script = Box::new(Script::reading(pointer));
                let mut zero = Script::reading(&raw const nothing as usize);
                assert_eq!(image.run(&mut zero, load, 0), Out::WentOn);
                assert_eq!(image.run(&mut script, load, 0), Out::WentOn, "{load:#x} {pointer:#x}");
                assert_eq!(script.state(), zero.state());
                let written = if load == LOADS[5].0 { u64::MAX } else { 0xffff_ffff } as usize;
                assert_eq!(zero.stack[1] & written, 0);
                assert_eq!(script.stack, [zero.stack[0], 0, zero.stack[2], zero.stack[3]]);
                kept.push(script);
            }
        }
    });
    let told = told_by_a_child(&[]);
    ended_well(&told);
    assert_eq!(told.log.matches(GOES_ON).count(), LOADS.len() * 3, "{}", told.log);
    let line = format!("{NAMED}, {GOES_ON}0x2c) at title+0x3de5030: it got 0, ");
    assert!(told.log.contains(&line), "{}", told.log);
    assert!(!told.log.contains(CALL_ENDED) && !told.log.contains(ROUND_AND_ROUND), "{}", told.log);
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
            assert_eq!(image.run(&mut script, READS_A_FIELD, 0), Out::Ended);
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

#[test]
fn calls_that_end_for_ever_end_the_run_with_a_report() {
    with_an_image(|image| {
        let base = image.base;
        let _ = std::thread::spawn(move || {
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
            for _ in 0..1_000_000 {
                Image { base }.run(&mut Script::reading(OBJECT_FIELD), READS_A_FIELD, 0);
            }
        })
        .join();
    });
    let told = told_by_a_child(&[]);
    assert_eq!((told.child.code, told.reports.len()), (CRASHED, 1), "{}\n{}", told.child.stderr, told.log);
    assert!(told.reports[0].contains(&format!("\nscript: {NAMED}")), "{}", told.reports[0]);
    assert!(told.log.contains("again and again, at title+0x3de5ce8: the run ends there"), "{}", told.log);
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
        for (load, _) in LOADS {
            let mut script = Script::reading(OBJECT_FIELD);
            assert_eq!(image.run(&mut script, load, 0), Out::Ended);
            assert_eq!(script.stack[1], OBJECT_FIELD);
            assert_eq!(script.at(), [7, 3, 2]);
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
