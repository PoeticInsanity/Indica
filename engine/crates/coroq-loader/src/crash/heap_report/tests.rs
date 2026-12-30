// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::child::{CRASHES, Told, end, end_without_a_window, told_by_this_test};
use super::super::handler::first_pass;
use super::super::{AlignedContext, HEAP_CORRUPTION, log_crashes_to, report_crashes, report_unhandled};
use super::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU8, AtomicU32};
use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
use windows_sys::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, EXCEPTION_CONTINUE_SEARCH};
use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapAlloc, HeapCreate, HeapFree};

#[test]
fn crash_report_lines_are_cut_short_and_keep_their_newline() {
    let mut line = Line::new();
    let _ = write!(line, "Indica: {}", "x".repeat(300));
    let bytes = line.finish();
    assert_eq!(bytes.len(), 256);
    assert!(bytes.starts_with(b"Indica: xxx"));
    assert_eq!(bytes.last(), Some(&b'\n'));
    assert_eq!(Site(0x10).to_string(), "0x10");
}

#[test]
fn crash_report_stack_words_stay_inside_the_stack() {
    let words = [0x11_u64, 0x22, 0x33, 0x44, 0x55];
    let base = words.as_ptr() as usize;
    let (low, high) = (base, base + 32);
    assert_eq!(stack_word(base, 0, low, high), Ok(0x11));
    assert_eq!(stack_word(base, 3, low, high), Ok(0x44));
    assert_eq!(stack_word(base, 4, low, high), Err("off-stack"));
    assert_eq!(stack_word(base - 8, 0, low, high), Err("off-stack"));
    assert_eq!(stack_word(usize::MAX - 7, 1, 0, usize::MAX), Err("off-stack"));
    assert_eq!(stack_word(8, usize::MAX, 0, usize::MAX), Err("off-stack"));
    assert_eq!(stack_word(0x10, 0, 0, 0x1000), Err("unreadable"));
}

fn a_run_begins() {
    end_without_a_window();
    coroq_base::logging::init_session().unwrap();
    crate::report::install();
    log_crashes_to(coroq_base::logging::log_dir().unwrap().join(CRASHES));
}

struct Watched;

#[global_allocator]
static WATCHED: Watched = Watched;

static WITHOUT_THE_HEAP: AtomicU32 = AtomicU32::new(0);
const ALLOCATED: u32 = 96;

impl Watched {
    fn asked(&self) {
        let thread = WITHOUT_THE_HEAP.load(Ordering::Relaxed);
        if thread != 0 && thread == unsafe { GetCurrentThreadId() } {
            end(ALLOCATED);
        }
    }
}

unsafe impl GlobalAlloc for Watched {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.asked();
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        self.asked();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        self.asked();
        unsafe { System.dealloc(at, layout) }
    }

    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        self.asked();
        unsafe { System.realloc(at, layout, size) }
    }
}

static HELD: AtomicU8 = AtomicU8::new(0);

fn a_run_begins_with_its_heap_locked() {
    use windows_sys::Win32::System::Memory::HeapLock;
    use windows_sys::Win32::System::Threading::Sleep;

    a_run_begins();
    coroq_base::last_state::set(&["the state of\nthe engine\n"]);
    binds::named_by(|pipeline, out| write!(out, "the game's {pipeline:#x}"));
    binds::around(0x7100, 0x30, || ());
    binds::telling_the_driver(|| ());
    let stream = std::thread::Builder::new().name("coroq-stream-2".into());
    let held = stream.spawn(|| {
        binds::around(0x7110, 0x21, || ());
        let held = unsafe { HeapLock(GetProcessHeap()) } != 0;
        HELD.store(if held { 1 } else { 2 }, Ordering::Release);
        unsafe { Sleep(u32::MAX) };
    });
    held.expect("a thread");
    let held = loop {
        match HELD.load(Ordering::Acquire) {
            0 => std::hint::spin_loop(),
            state => break state == 1,
        }
    };
    if !held {
        std::process::exit(97);
    }
    WITHOUT_THE_HEAP.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
}

fn raise_heap_corruption() -> ! {
    use windows_sys::Win32::System::Diagnostics::Debug::RaiseException;

    unsafe extern "system" fn last(info: *mut EXCEPTION_POINTERS) -> i32 {
        let code = unsafe { (*(*info).ExceptionRecord).ExceptionCode };
        if code == HEAP_CORRUPTION {
            end(code as u32);
        }
        EXCEPTION_CONTINUE_SEARCH
    }

    unsafe {
        AddVectoredExceptionHandler(1, Some(first_pass));
        AddVectoredExceptionHandler(0, Some(last));
    }
    super::heap_checks::begin();
    a_run_begins_with_its_heap_locked();
    binds::around(0x7110, 0x31, || unsafe { RaiseException(HEAP_CORRUPTION as u32, 1, 0, std::ptr::null()) });
    unreachable!("heap corruption continued");
}

const PASSED_ON: u32 = 0x2A;

fn fault_after_heap_corruption() -> ! {
    use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureContext;

    a_run_begins_with_its_heap_locked();
    let mut context = AlignedContext(unsafe { std::mem::zeroed() });
    unsafe { RtlCaptureContext(&mut context.0) };
    let mut record: EXCEPTION_RECORD = unsafe { std::mem::zeroed() };
    record.ExceptionCode = HEAP_CORRUPTION;
    record.ExceptionAddress = context.0.Rip as *mut _;
    let mut info = EXCEPTION_POINTERS {
        ExceptionRecord: &mut record,
        ContextRecord: &mut context.0,
    };
    unsafe { first_pass(&mut info) };

    unsafe {
        let record = &mut *info.ExceptionRecord;
        record.ExceptionCode = EXCEPTION_ACCESS_VIOLATION;
        record.NumberParameters = 2;
        record.ExceptionInformation[0] = 0;
        record.ExceptionInformation[1] = 0x10;
    }
    if unsafe { first_pass(&mut info) } != EXCEPTION_CONTINUE_SEARCH {
        end(98);
    }
    if unsafe { report_unhandled(&info) } {
        end(99);
    }
    end(PASSED_ON);
}

const CHILD: &str = "COROQ_TEST_HEAP_CORRUPTION";

fn is_the_child() -> bool {
    std::env::var_os(CHILD).is_some()
}

fn told_by_a_child() -> Told {
    told_by_this_test(&[(CHILD, "1".as_ref())])
}

fn this_program() -> String {
    std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned()
}

fn in_order(text: &str, parts: &[&str]) {
    let mut from = 0;
    for part in parts {
        let at = text[from..].find(part);
        from += at.unwrap_or_else(|| panic!("no {part:?} in its place in\n{text}")) + part.len();
    }
}

#[test]
fn a_heap_corruption_is_reported_once_with_whoever_ends_the_process_named() {
    if is_the_child() {
        super::super::ended_by::install();
        raise_heap_corruption();
    }
    let told = told_by_this_test(&[(CHILD, "1".as_ref()), ("COROQ_END_NAMED", "1".as_ref())]);
    assert_eq!((told.child.code, told.reports.len()), (Some(HEAP_CORRUPTION), 1), "{}", told.child.stderr);
}

#[test]
fn heap_corruption_crash_is_reported_without_the_heap() {
    if is_the_child() {
        raise_heap_corruption();
    }
    let Told { child, crashes, reports, watches_the_next_run, .. } = told_by_a_child();
    assert_eq!(child.code, Some(HEAP_CORRUPTION), "{}", child.stderr);
    assert!(watches_the_next_run);

    let binary = this_program().to_ascii_lowercase();
    for report in [&child.stderr, &crashes] {
        let lower = report.to_ascii_lowercase();
        assert_eq!(lower.matches("coroq: unhandled exception 0xc0000374 at ").count(), 1, "{report}");
        assert!(
            lower.lines().any(|line| line.trim_start().starts_with('#') && line.contains(&format!(" {binary}+0x"))),
            "no frame in {binary}:\n{report}"
        );
        assert!(lower.contains("\n  stack rsp+0x00: 0x"), "{report}");
    }
    assert!(crashes.starts_with("unix time "), "{crashes}");
    in_order(&crashes, &["\n  stack rsp+0xe0:", "\n  #0 "]);

    assert_eq!(reports.len(), 1, "{}", child.stderr);
    in_order(
        &reports[0],
        &[
            "cause: crash\ncode: 0xC0000374\nengine: coroq unknown unknown\nconsole: series-x\ntime: 20",
            "Z\nsummary: The game crashed: a heap corruption found in the engine.",
            "\nhint: heap-guard\n\nthread: ",
            "\nthird-party modules",
            "\nexception: 0xC0000374 (a heap corruption) at ",
            "\nregisters:\n  rip 0x",
            "\nbacktrace:\n  #0  ",
            &format!("{}+0x", this_program()),
            "\nengine state: as the engine left it:\n  the state of\n  the engine\n",
            "\npipelines bound, in microseconds from this thread's last one; the damage was found at ",
            ":\n  this thread: 0x7110 on the list 0x31, from 0.0 on, not over\n  thread ",
            " \"coroq-stream-2\": the same one on the list 0x21, from -",
            " \"coroq-stream-2\", its last one by then: 0x7110 on the list 0x21, from -",
            "\n  the driver was told what its background threads may do, times: 1, the last from -",
            "\n  0x7110 is the game's 0x7110\n",
            "\nWritten as the damage was found, without the heap: ",
        ],
    );
}

#[test]
fn exceptions_after_heap_corruption_are_not_described_with_the_heap() {
    if is_the_child() {
        fault_after_heap_corruption();
    }
    let Told { child, crashes, reports, .. } = told_by_a_child();
    assert_eq!(child.code, Some(PASSED_ON as i32), "{}", child.stderr);
    for report in [&child.stderr, &crashes] {
        let lower = report.to_ascii_lowercase();
        assert_eq!(lower.matches("coroq: unhandled exception 0xc0000374 at ").count(), 1, "{report}");
        assert!(!lower.contains("0xc0000005"), "{report}");
    }
    assert_eq!(reports.len(), 1, "{}", child.stderr);
}

const BYTES: usize = 4000;

#[derive(Clone, Copy)]
enum Heap {
    Own(usize),
    Crt,
}

impl Heap {
    fn process() -> Heap {
        Heap::Own(unsafe { GetProcessHeap() } as usize)
    }

    fn library() -> Heap {
        Heap::Own(unsafe { HeapCreate(0, 0, 0) } as usize)
    }

    fn give(self) -> *mut u8 {
        match self {
            Heap::Own(heap) => unsafe { HeapAlloc(heap as HANDLE, 0, BYTES).cast() },
            Heap::Crt => unsafe { malloc(BYTES) },
        }
    }

    fn take(self, block: *mut u8) {
        match self {
            Heap::Own(heap) => _ = unsafe { HeapFree(heap as HANDLE, 0, block.cast()) },
            Heap::Crt => unsafe { free(block) },
        }
    }
}

unsafe extern "C" {
    fn malloc(bytes: usize) -> *mut u8;
    fn free(block: *mut u8);
}

fn in_a_child(heap: fn() -> Heap, damage: fn(Heap, *mut u8)) {
    if !is_the_child() {
        return;
    }
    a_run_begins();
    report_crashes();
    let damaged = std::thread::Builder::new().name("the thread that finds it".into()).spawn(move || {
        let heap = heap();
        let blocks: [*mut u8; 32] = std::array::from_fn(|_| heap.give());
        damage(heap, blocks[9]);
        blocks.into_iter().for_each(|block| heap.take(block));
    });
    let _ = damaged.unwrap().join();
    end(97);
}

#[test]
fn without_the_report_the_log_alone_tells_the_corruption() {
    in_a_child(Heap::process, |heap, block| heap.take(block));
    let variables: [(&str, &std::ffi::OsStr); 2] = [(CHILD, "1".as_ref()), ("COROQ_CRASH_HEAP", "0".as_ref())];
    let Told { child, crashes, reports, watches_the_next_run, .. } = told_by_this_test(&variables);
    assert_eq!(child.code, Some(HEAP_CORRUPTION), "{}", child.stderr);
    assert!(reports.is_empty() && !watches_the_next_run, "{reports:?}");
    in_order(&crashes, &["unhandled exception 0xc0000374 at ntdll.dll+0x", "\n  #0  ntdll.dll+0x"]);
}

fn a_child_tells(kinds: &[&str], whose: &str) {
    let Told { child, crashes, reports, .. } = told_by_a_child();
    assert_eq!(child.code, Some(HEAP_CORRUPTION), "{}", child.stderr);
    assert_eq!(reports.len(), 1, "{}\n{crashes}", child.stderr);
    let report = &reports[0];
    let exe = this_program();
    in_order(
        report,
        &[
            "\nsummary: The game crashed: a heap corruption found in the engine.",
            " \"the thread that finds it\"\nthird-party modules",
            "\nexception: 0xC0000374 (a heap corruption) at ntdll.dll+0x",
            "\n  damage: ",
            whose,
            "; block 0x",
            "\nbacktrace:\n  #0  ntdll.dll+0x",
            &format!("  {exe}+0x"),
            "\nmemory around the block, words that read as text left out:\n  0x",
            "  the block's head\n",
        ],
    );
    assert!(kinds.iter().any(|kind| report.contains(&format!("\n  damage: {kind}, "))), "{report}");
    let found = " \"the thread that finds it\"\n  damage: ";
    in_order(&crashes, &["unhandled exception 0xc0000374 at ntdll.dll+0x", found, "\n  #0  ntdll.dll+0x"]);
}

#[test]
fn a_block_of_the_process_written_before_its_start_is_reported() {
    in_a_child(Heap::process, |_, block| unsafe { block.sub(16).write_bytes(0x5A, 16) });
    a_child_tells(&["3", "4", "6"], "the process's own");
}

#[test]
fn a_block_of_the_c_library_given_back_twice_is_reported() {
    in_a_child(|| Heap::Crt, |heap, block| heap.take(block));
    a_child_tells(&["8"], "the process's own");
}

#[test]
fn a_block_of_a_library_written_past_its_end_is_reported() {
    in_a_child(Heap::library, |_, block| unsafe { block.write_bytes(0x5A, BYTES + 32) });
    a_child_tells(&["3", "4", "6"], "a library's own");
}

#[test]
fn a_block_given_back_to_another_heap_is_reported() {
    in_a_child(Heap::process, |_, block| Heap::library().take(block));
    a_child_tells(&["3", "8", "12"], "a library's own");
}

#[test]
fn a_heap_corruption_as_the_process_ends_ends_it_with_its_code() {
    in_a_child(Heap::process, |heap, block| {
        crate::report::process_ends(9);
        heap.take(block);
    });
    let Told { child, crashes, reports, watches_the_next_run, .. } = told_by_a_child();
    assert_eq!(child.code, Some(9), "{}", child.stderr);
    assert!(reports.is_empty() && !watches_the_next_run, "{reports:?}");
    in_order(&crashes, &["\n  #0  ", "\n  found as the process was ending, "]);
}

fn overwrite_the_free_blocks(heap: Heap, _: *mut u8) {
    let blocks: [*mut u8; 60] = std::array::from_fn(|_| heap.give());
    blocks.iter().step_by(2).for_each(|&block| heap.take(block));
    blocks.iter().step_by(2).for_each(|&block| unsafe { block.write_bytes(0x5A, 32) });
    blocks.iter().for_each(|_| _ = heap.give());
}

fn overwrite_them_with_the_heap_of_the_process_held(heap: Heap, block: *mut u8) {
    use windows_sys::Win32::System::Memory::HeapLock;

    if unsafe { HeapLock(GetProcessHeap()) } == 0 {
        end(98);
    }
    overwrite_the_free_blocks(heap, block);
}

fn overwrite_them_and_allocate_no_more(heap: Heap, block: *mut u8) {
    WITHOUT_THE_HEAP.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
    overwrite_them_with_the_heap_of_the_process_held(heap, block);
}

fn a_fault_inside_the_heap_is_told_at_once() {
    let started = std::time::Instant::now();
    let Told { child, crashes, reports, watches_the_next_run, .. } = told_by_a_child();
    assert_eq!(child.code, Some(3), "{}\n{crashes}", child.stderr);
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    assert!(watches_the_next_run);
    assert_eq!(reports.len(), 1, "{}\n{crashes}", child.stderr);
    let thread = " \"the thread that finds it\"\n";
    in_order(
        &reports[0],
        &[
            "cause: crash\ncode: 0xC0000005\n",
            "\nsummary: The game crashed: an access violation found in the engine.",
            "\nhint: heap-guard\n",
            thread,
            "\nexception: 0xC0000005 (an access violation) at ntdll.dll+0x",
            "\nbacktrace:\n  #0  ntdll.dll+0x",
            &format!("  {}+0x", this_program()),
            "\nWritten as the damage was found, without the heap: ",
        ],
    );
    let first = ["Indica: first-chance exception 0xc0000005 at ntdll.dll+0x", " (inside the heap)\n", thread];
    let last = ["Indica: unhandled exception 0xc0000005 at ntdll.dll+0x", first[1], thread, "\n  #0  ntdll.dll+0x"];
    in_order(&crashes, &last);
    in_order(&child.stderr, &first);
    in_order(&child.stderr, &last);
    assert!(!child.stderr.contains("a second exception"), "{}", child.stderr);
}

#[test]
fn a_fault_inside_the_heap_is_reported_with_the_heap_of_the_process_held() {
    in_a_child(Heap::library, overwrite_them_with_the_heap_of_the_process_held);
    a_fault_inside_the_heap_is_told_at_once();
}

#[test]
fn a_fault_inside_the_heap_is_reported_without_an_allocation() {
    in_a_child(Heap::library, overwrite_them_and_allocate_no_more);
    a_fault_inside_the_heap_is_told_at_once();
}

#[test]
fn a_fault_inside_the_heap_is_reported() {
    in_a_child(Heap::library, overwrite_the_free_blocks);
    a_fault_inside_the_heap_is_told_at_once();
}
