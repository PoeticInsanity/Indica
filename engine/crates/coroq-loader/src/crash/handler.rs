// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::fmt::{self, Write as _};

use windows_sys::Win32::Foundation::{
    EXCEPTION_ACCESS_VIOLATION, EXCEPTION_BREAKPOINT, EXCEPTION_ILLEGAL_INSTRUCTION, EXCEPTION_INT_DIVIDE_BY_ZERO,
    EXCEPTION_PRIV_INSTRUCTION,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, CONTEXT, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
    EXCEPTION_RECORD, SetUnhandledExceptionFilter,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use super::describe::{Memory, Place, jumped_off_code, jumped_to_data};
use super::first_chance::Verdict;
use super::heap_report::ThreadName;
use super::unwind::{Stack, diagnostic_bytes};
use super::{MSVC_THROW_CODE, MSVC_THROW_MAGIC, describe_throw, dump_instruction_bytes, journal, locate};

const BLOCK_WORDS: std::ops::RangeInclusive<usize> = 0x180..=0x1C8;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Printing,
    Reporting,
}

#[derive(Clone, Copy)]
struct Told {
    info: *const EXCEPTION_POINTERS,
    fault: [usize; 2],
    stage: Stage,
    again: bool,
}

thread_local! {
    static TELLING: Cell<Option<Told>> = const { Cell::new(None) };
}

fn fault_of(info: *const EXCEPTION_POINTERS) -> Option<[usize; 2]> {
    let bytes: [u8; 16] = diagnostic_bytes(info as usize)?;
    let (record, context) = bytes.split_at(8);
    Some([record, context].map(|half| usize::from_le_bytes(half.try_into().unwrap_or_default())))
}

fn telling<T>(info: *const EXCEPTION_POINTERS, stage: Stage, tell: impl FnOnce() -> T) -> T {
    let before = TELLING.get();
    TELLING.set(fault_of(info).map(|fault| Told { info, fault, stage, again: false }));
    let told = tell();
    TELLING.set(before);
    told
}

fn being_told() -> Option<Told> {
    let told = TELLING.get()?;
    let here = (&raw const told) as usize;
    let alive = here < told.info as usize && fault_of(told.info) == Some(told.fault);
    if !alive {
        TELLING.set(None);
    }
    alive.then_some(told)
}

pub(super) fn install() {
    super::title_faults::read_switches();
    super::first_chance::read_switch();
    let _ = unsafe { AddVectoredExceptionHandler(0, Some(first_pass)) };
    let _ = unsafe { SetUnhandledExceptionFilter(Some(super::unhandled_filter)) };
    super::heap_checks::begin();
}

pub(super) unsafe extern "system" fn first_pass(info: *mut EXCEPTION_POINTERS) -> i32 {
    if super::heap_report::started() {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let record = unsafe { &*(*info).ExceptionRecord };
    let code = record.ExceptionCode;
    if code == super::HEAP_CORRUPTION {
        unsafe { super::heap_report::report(info) };
        return EXCEPTION_CONTINUE_SEARCH;
    }
    if code == super::heap_checks::PRINTED {
        super::heap_checks::hear(record);
        return EXCEPTION_CONTINUE_SEARCH;
    }
    if code == EXCEPTION_BREAKPOINT && unsafe { super::heap_checks::found(info) } {
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    let context = unsafe { &mut *(*info).ContextRecord };
    if code == EXCEPTION_BREAKPOINT && record.ExceptionFlags == 0
        && super::frame_watch::resume(record.ExceptionAddress as usize, &mut context.Rip)
    {
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    if code == EXCEPTION_BREAKPOINT
        && record.ExceptionFlags == 0
        && super::pool_wait::resume(record.ExceptionAddress as usize, context.R12, &mut context.R14, &mut context.Rip)
    {
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    if code == EXCEPTION_BREAKPOINT
        && (super::batch_take::resume(record, context) || super::registry_release::resume(record, context))
    {
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    if code == EXCEPTION_ILLEGAL_INSTRUCTION
        && (crate::console_insn::emulate(context) || super::fallback::finish(context))
    {
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    if matches!(code, EXCEPTION_ACCESS_VIOLATION | EXCEPTION_INT_DIVIDE_BY_ZERO)
        && unsafe { super::title_faults::recover(info) }
    {
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    if code == EXCEPTION_ACCESS_VIOLATION && crate::stale_job::recover(record, context) {
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    let printed = [
        EXCEPTION_ACCESS_VIOLATION,
        EXCEPTION_ILLEGAL_INSTRUCTION,
        EXCEPTION_PRIV_INSTRUCTION,
        EXCEPTION_INT_DIVIDE_BY_ZERO,
        EXCEPTION_BREAKPOINT,
    ];
    let mut damaged = false;
    if printed.contains(&code) {
        let at = record.ExceptionAddress as usize;
        let in_the_heap = code == EXCEPTION_ACCESS_VIOLATION && unsafe { super::heap_calls::failed(info) };
        if let Some(told) = being_told() {
            if !told.again {
                TELLING.set(Some(Told { again: true, ..told }));
                eprintln!(
                    "Indica: a second exception, {:#010x} at {}, while the first of this thread was being written down",
                    code as u32,
                    Place(at)
                );
                match told.stage {
                    Stage::Printing if in_the_heap => unsafe { super::heap_report::report(told.info) },
                    Stage::Printing => {
                        telling(told.info, Stage::Reporting, || unsafe { crate::report::interrupted(told.info) });
                    }
                    Stage::Reporting => {}
                }
            }
            return EXCEPTION_CONTINUE_SEARCH;
        }
        match super::first_chance::verdict(code, at) {
            Verdict::Report if in_the_heap => super::heap_report::first_chance(record),
            Verdict::Report => {
                let print = || unsafe { print(info, "first-chance exception", false) };
                damaged = telling(info, Stage::Printing, print);
            }
            Verdict::Quiet => {}
            Verdict::Repeated(n) => eprintln!(
                "Indica: repeated first-chance exception {:#010x} at {} seen {n} times; reports after the first {} left \
                 out ({}=0: every one)",
                code as u32,
                locate(at),
                super::first_chance::REPORTS_PER_SITE,
                super::first_chance::SWITCH
            ),
        }
    }
    if code == EXCEPTION_BREAKPOINT {
        super::last_words::leave(record.ExceptionAddress as usize);
    }
    if jumped_off_code(record) {
        telling(info, Stage::Reporting, || unsafe { crate::report::wild_jump(info) });
    } else if damaged {
        telling(info, Stage::Reporting, || unsafe { crate::report::damaged_stack(info) });
    }
    EXCEPTION_CONTINUE_SEARCH
}

pub(super) unsafe fn unhandled(info: *const EXCEPTION_POINTERS, printed: bool) {
    let told = being_told();
    if told.is_some_and(|told| told.stage == Stage::Reporting) {
        return;
    }
    if printed && told.is_none() {
        telling(info, Stage::Printing, || unsafe { print(info, "unhandled exception", true) });
    }
    let first = told.map_or(info, |told| told.info);
    telling(first, Stage::Reporting, || unsafe { crate::report::unhandled(first) });
}

struct Head<'a> {
    what: &'a str,
    record: &'a EXCEPTION_RECORD,
    context: &'a CONTEXT,
}

impl fmt::Display for Head<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (record, c) = (self.record, self.context);
        let at = record.ExceptionAddress as usize;
        write!(f, "Indica: {} {:#010x} at {}", self.what, record.ExceptionCode as u32, Place(at))?;
        write_detail(f, record)?;
        write!(
            f,
            "\n  rax {:#x} rbx {:#x} rcx {:#x} rdx {:#x} rsi {:#x} rdi {:#x} rsp {:#x} rbp {:#x}",
            c.Rax, c.Rbx, c.Rcx, c.Rdx, c.Rsi, c.Rdi, c.Rsp, c.Rbp
        )?;
        write!(
            f,
            "\n  r8 {:#x} r9 {:#x} r10 {:#x} r11 {:#x} r12 {:#x} r13 {:#x} r14 {:#x} r15 {:#x}",
            c.R8, c.R9, c.R10, c.R11, c.R12, c.R13, c.R14, c.R15
        )?;
        write!(f, "\n  thread {} \"{ThreadName}\"", unsafe { GetCurrentThreadId() })
    }
}

fn write_detail(f: &mut fmt::Formatter<'_>, record: &EXCEPTION_RECORD) -> fmt::Result {
    let at = record.ExceptionAddress as usize;
    let p = &record.ExceptionInformation[..(record.NumberParameters as usize).min(15)];
    match record.ExceptionCode {
        EXCEPTION_ACCESS_VIOLATION if p.len() >= 2 => {
            let kind = match p[0] {
                0 => "read",
                1 => "write",
                _ => "execute",
            };
            write!(f, " ({kind} {:#x}: {})", p[1], Memory(p[1]))?;
            if jumped_to_data(record) {
                f.write_str(" (jumped to data)")?;
            }
            if p[0] <= 1 && super::crash_instruction_on() {
                write!(f, " (code {})", dump_instruction_bytes(at))?;
            }
            Ok(())
        }
        MSVC_THROW_CODE if p.len() >= 4 && p[0] == MSVC_THROW_MAGIC => write!(f, " (C++ {} thrown)", describe_throw(p)),
        EXCEPTION_ILLEGAL_INSTRUCTION | EXCEPTION_PRIV_INSTRUCTION => write!(f, " (code {})", dump_instruction_bytes(at)),
        _ => Ok(()),
    }
}

unsafe fn print(info: *const EXCEPTION_POINTERS, what: &str, logged: bool) -> bool {
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &*(*info).ContextRecord) };
    let head = Head { what, record, context };
    eprintln!("{head}");
    if logged {
        journal::append(&head.to_string());
    }
    #[cfg(test)]
    tests::fault_again();

    let stack = Stack::of_this_thread(context);
    let mut rest = String::new();
    for (i, &pc) in stack.frames.iter().enumerate() {
        let _ = writeln!(rest, "  #{i:<2} {}", Place(pc as usize));
    }
    stack.write_rest(&mut rest, "  ", |_| String::new());
    if let Some(script) = super::script_vm::running(Some(context), crate::tls::this_thread_block()) {
        let _ = writeln!(rest, "  script: {script}");
    }
    if record.ExceptionCode == EXCEPTION_BREAKPOINT {
        for line in title_block_lines() {
            let _ = writeln!(rest, "{line}");
        }
    }
    if logged {
        rest.push_str(&journal::title_tail());
        journal::go_on(&rest);
    }
    eprint!("{rest}");
    stack.damaged()
}

fn title_block_lines() -> Vec<String> {
    let Some(block) = crate::tls::this_thread_block() else {
        return Vec::new();
    };
    let mut words = String::new();
    for offset in BLOCK_WORDS.step_by(8) {
        let word = unsafe { ((block + offset) as *const u64).read_unaligned() };
        let _ = write!(words, "{}{word:#x}", if words.is_empty() { "" } else { " " });
    }
    let first = format!("  the title's thread-local block at {block:#x}, +0x180 to +0x1c8: {words}");
    std::iter::once(first).chain(watch_line()).collect()
}

#[cfg(feature = "diagnostics")]
fn watch_line() -> Option<String> {
    Some(crate::tls_watch::report_line())
}

#[cfg(not(feature = "diagnostics"))]
fn watch_line() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::super::child::{Ended, end, end_without_a_window, told_by_this_test};
    use super::*;
    use std::arch::asm;
    use windows_sys::Win32::Foundation::EXCEPTION_STACK_OVERFLOW;

    const CHILD: &str = "COROQ_TEST_DAMAGED_STACK";
    const CRASHED: Option<i32> = Some(3);
    static DATA: [u64; 2] = [u64::MAX; 2];

    thread_local! {
        static AGAIN: Cell<bool> = const { Cell::new(false) };
    }

    pub(super) fn fault_again() {
        if AGAIN.take() {
            unsafe { (0x18 as *const u64).read_volatile() };
        }
    }

    unsafe extern "system" fn last(info: *mut EXCEPTION_POINTERS) -> i32 {
        let code = unsafe { (*(*info).ExceptionRecord).ExceptionCode };
        if code == EXCEPTION_ACCESS_VIOLATION {
            end(code as u32);
        }
        EXCEPTION_CONTINUE_SEARCH
    }

    fn in_a_child(dispatched: bool, fault: fn()) {
        if std::env::var_os(CHILD).is_none() {
            return;
        }
        end_without_a_window();
        coroq_base::logging::init_session().unwrap();
        crate::report::install();
        super::super::report_crashes();
        if !dispatched {
            unsafe { AddVectoredExceptionHandler(0, Some(last)) };
        }
        let _ = std::thread::Builder::new().name("the thread that faults".into()).spawn(fault).unwrap().join();
        end(97);
    }

    struct Told {
        child: Ended,
        report: String,
    }

    fn told_by_a_child() -> Told {
        let mut told = told_by_this_test(&[(CHILD, "1".as_ref())]);
        assert_eq!(told.reports.len(), 1, "{}", told.child.stderr);
        assert!(!told.watches_the_next_run, "{}", told.reports[0]);
        Told { report: told.reports.remove(0), child: told.child }
    }

    fn in_order(text: &str, parts: &[&str]) {
        let lower = text.to_ascii_lowercase();
        let mut from = 0;
        for part in parts {
            let at = lower[from..].find(&part.to_ascii_lowercase());
            from += at.unwrap_or_else(|| panic!("no {part:?} in its place in\n{text}")) + part.len();
        }
    }

    fn here() -> String {
        std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned()
    }

    #[test]
    fn a_return_into_data_is_reported_with_a_guess_of_the_callers() {
        in_a_child(false, || unsafe {
            asm!("push 3", "push {}", "ret", in(reg) &raw const DATA, options(noreturn));
        });
        let Told { child, report } = told_by_a_child();
        assert_eq!(child.code, Some(EXCEPTION_ACCESS_VIOLATION), "{}", child.stderr);
        let exe = here();
        let damage = "\n  the stack is damaged: #0 is not code, and 0x3 on top of the stack is no return address\n  a guess, ";
        let first = format!("Indica: first-chance exception 0xc0000005 at {exe}+0x");
        let thread = " \"the thread that faults\"\n  #0  ";
        in_order(&child.stderr, &[&first, " (jumped to data)\n  rax ", thread, &exe, damage, &exe, "kernel32.dll+0x"]);
        let first = format!("\nexception: 0xC0000005 (an access violation) at {exe}+0x");
        let end = "\nWritten as the fault happened: a jump to where no code is, ";
        let summary = "\nsummary: The game crashed: a jump to data ";
        in_order(&report, &[summary, &first, " (jumped to data)\n", "\nbacktrace:\n  #0  ", damage, &exe, "kernel32.dll+0x", end]);
    }

    #[test]
    fn a_stack_overwritten_to_its_base_is_reported_before_windows_ends_the_run() {
        in_a_child(true, || unsafe {
            asm!(
                "mov rcx, rsp",
                "mov rdx, gs:[8]",
                "2:",
                "mov qword ptr [rcx], 3",
                "add rcx, 8",
                "cmp rcx, rdx",
                "jb 2b",
                "push rax",
                "ret",
                in("rax") &raw const DATA,
                options(noreturn)
            );
        });
        let Told { child, report } = told_by_a_child();
        assert_eq!(child.code, Some(EXCEPTION_ACCESS_VIOLATION), "{}", child.stderr);
        in_order(&report, &["\nbacktrace:\n  #0  ", "\n  the stack is damaged: #0 is not code, ", "\nWritten as the fault happened: "]);
        assert!(!report.contains("a guess"), "{report}");
    }

    #[test]
    fn a_stack_pointer_outside_the_stack_is_reported() {
        in_a_child(false, || unsafe {
            let room = vec![0u64; 0x4_0000].leak().as_mut_ptr_range();
            asm!("mov rsp, {}", "mov qword ptr [{}], 0", in(reg) room.end, in(reg) 0x10usize, options(noreturn));
        });
        let Told { child, report } = told_by_a_child();
        assert_eq!(child.code, Some(EXCEPTION_ACCESS_VIOLATION), "{}", child.stderr);
        let damage = "\n  the stack is damaged: at #0 the stack pointer, 0x";
        let outside = ", is outside the thread's stack\n  a guess, ";
        let (exe, end) = (here(), "\nWritten as the fault happened: the stack of its thread is damaged, ");
        in_order(&child.stderr, &[" (write 0x10: ", "\n  #0  ", damage, outside, &exe, "kernel32.dll+0x"]);
        in_order(&report, &["\n  write at 0x10: ", "\nbacktrace:\n  #0  ", damage, outside, &exe, "kernel32.dll+0x", end]);
    }

    #[test]
    fn a_second_fault_leaves_the_report_of_the_first() {
        in_a_child(true, || {
            AGAIN.set(true);
            unsafe { (0x10 as *const u64).read_volatile() };
        });
        let Told { child, report } = told_by_a_child();
        assert_eq!(child.code, CRASHED, "{}", child.stderr);
        let second = "\nIndica: a second exception, 0xc0000005 at ";
        in_order(&child.stderr, &["Indica: first-chance exception 0xc0000005 at ", " (read 0x10: ", second]);
        for (line, times) in [("first-chance exception", 1), ("a second exception", 1), ("unhandled exception", 0)] {
            assert_eq!(child.stderr.matches(line).count(), times, "{}", child.stderr);
        }
        let end = "\nWritten as the fault happened: a second one came ";
        in_order(&report, &["\n  read at 0x10: ", "\nbacktrace:\n  #0  ", &here(), "\n  #3 ", end]);
        assert!(!report.contains("the stack is damaged"), "{report}");
    }

    #[test]
    fn a_stack_overflow_keeps_its_backtrace() {
        fn deeper(n: u64) -> u64 {
            let room = std::hint::black_box([n; 32]);
            if n == u64::MAX { n } else { deeper(n + 1).wrapping_add(room[n as usize % 32]) }
        }
        in_a_child(true, || {
            std::hint::black_box(deeper(0));
        });
        let Told { child, report } = told_by_a_child();
        assert_eq!(child.code, CRASHED, "{}", child.stderr);
        let code = format!("\ncode: 0x{:08X}\n", EXCEPTION_STACK_OVERFLOW as u32);
        in_order(&report, &[&code, "\nbacktrace:\n  #0  ", "\n  #31 "]);
        assert!(!report.contains("the stack is damaged"), "{report}");
    }
}
