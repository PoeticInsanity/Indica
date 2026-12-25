// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod guard;
mod imports;
mod past;

use std::arch::asm;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, EXCEPTION_RECORD};
use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapValidate};

use super::heap_report;
use super::unwind::diagnostic_read;

pub(super) use self::guard::{mark_is_whole, ours as guards_own};
pub(super) use self::past::beside;

pub(super) const PRINTED: i32 = 0x4001_0006;
const CHECKS: u32 = 0x70;
const BEING_DEBUGGED: usize = 0x02;
const GLOBAL_FLAGS: usize = 0xBC;
const TEXT: usize = 152;
const HEAD: usize = 16;
const SITES: usize = 64;
const TOLD_A_SITE: u32 = 3;
const SAID_EVERY: Duration = Duration::from_millis(if cfg!(test) { 500 } else { 5000 });
const WALK_EVERY: &str = "COROQ_HEAP_WALK_EVERY";
const GUARD: &str = "COROQ_HEAP_GUARD";
const ROOMY: u64 = 24 << 30;

static ON: AtomicBool = AtomicBool::new(false);
static GUARDED: AtomicBool = AtomicBool::new(false);
static GUARDS_THE_NEXT: AtomicBool = AtomicBool::new(false);
static FOUND: AtomicU32 = AtomicU32::new(0);
static SAID: AtomicU32 = AtomicU32::new(0);
static SEEN: [(AtomicU64, AtomicU32); SITES] = [const { (AtomicU64::new(0), AtomicU32::new(0)) }; SITES];

thread_local! {
    static HEARD: Cell<Heard> = const { Cell::new(Heard::Nothing) };
    static BLOCK: Cell<usize> = const { Cell::new(0) };
    static WALKS: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy)]
enum Heard {
    Nothing,
    Named,
    Said(Text),
    Critical,
}

#[derive(Clone, Copy)]
pub(super) struct Text {
    bytes: [u8; TEXT],
    len: usize,
}

impl Text {
    fn read(at: usize, len: usize) -> Text {
        let mut text = Text { bytes: [0; TEXT], len: 0 };
        let told = &mut text.bytes[..len.min(TEXT)];
        if diagnostic_read(at, told) {
            text.len = told.iter().position(|byte| matches!(byte, 0 | b'\n')).unwrap_or(told.len());
        }
        text
    }

    pub(super) fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or("a text that does not read")
    }

    pub(super) fn addresses(&self) -> impl Iterator<Item = usize> {
        self.as_str()
            .split(|c: char| !c.is_ascii_hexdigit())
            .filter(|word| word.len() == 16)
            .filter_map(|word| usize::from_str_radix(word, 16).ok())
    }
}

fn peb() -> *mut u8 {
    let peb: *mut u8;
    unsafe { asm!("mov {}, gs:[0x60]", out(reg) peb, options(nostack, preserves_flags, readonly)) };
    peb
}

pub(super) fn begin() {
    let checked = checked_by_windows();
    let asked = std::env::var(GUARD).ok();
    let guarded = guard_asked(asked.as_deref(), asked_by_the_last_run)
        .is_some_and(|why| guard::begin(why, asked.is_some() || total_memory() > ROOMY));
    GUARDED.store(guarded, Relaxed);
    GUARDS_THE_NEXT.store(asked.is_none() && !guarded, Relaxed);
    if checked || guarded {
        let _ = std::thread::Builder::new().name("coroq-heap-checks".into()).spawn(move || tell(guarded));
    }
}

fn guard_asked(value: Option<&str>, by_the_last_run: impl FnOnce() -> bool) -> Option<&'static str> {
    match value.map(str::trim) {
        Some("1") => Some("COROQ_HEAP_GUARD=1"),
        Some(_) => None,
        None => by_the_last_run().then_some("the last one found damaged memory; COROQ_HEAP_GUARD=0: never"),
    }
}

fn total_memory() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 { m.ullTotalPhys } else { 0 }
}

fn asked_by_the_last_run() -> bool {
    let measured = std::env::var_os("BENCHMARK_RUN_DIR").is_some_and(|folder| !folder.is_empty());
    let mark = coroq_base::logging::title_log_dir().map(|folder| folder.join(heap_report::WATCH_THE_NEXT_RUN));
    !measured && mark.is_some_and(|mark| std::fs::remove_file(mark).is_ok())
}

pub(super) fn the_run_ends_well() {
    if guarded().is_some_and(|found| found > 0) {
        heap_report::watch_the_next_run();
    }
}

pub(super) fn guards_the_next_run() -> bool {
    GUARDS_THE_NEXT.load(Relaxed)
}

pub(super) fn guarded() -> Option<u32> {
    GUARDED.load(Relaxed).then(|| FOUND.load(Relaxed))
}

fn checked_by_windows() -> bool {
    let peb = peb();
    let (debugged, flags) = unsafe { (peb.add(BEING_DEBUGGED).read(), peb.add(GLOBAL_FLAGS).cast::<u32>().read()) };
    if debugged != 0 || flags & CHECKS == 0 {
        return false;
    }
    unsafe { peb.add(BEING_DEBUGGED).write_volatile(1) };
    ON.store(true, Relaxed);
    tracing::warn!(
        flags = format_args!("{flags:#x}"),
        "Windows' heap checks: on in this run, asked of Windows as the program started; each block of its heaps is \
         looked at as it is given back, and what is found goes to crashes.log while the game goes on, slower"
    );
    true
}

fn walk_every(value: Option<&str>) -> Option<Duration> {
    value?.trim().parse().ok().filter(|&seconds| seconds > 0).map(Duration::from_secs)
}

fn tell(guarded: bool) {
    let mut walks = walk_every(std::env::var(WALK_EVERY).ok().as_deref());
    let mut walked = Instant::now();
    WALKS.set(!guarded);
    loop {
        std::thread::sleep(SAID_EVERY);
        if walks.is_some_and(|every| walked.elapsed() >= every) {
            let started = Instant::now();
            let whole = match guarded {
                true => guard::walk(),
                false => unsafe { HeapValidate(GetProcessHeap(), 0, std::ptr::null()) != 0 },
            };
            walked = Instant::now();
            let ms = (walked - started).as_millis() as u64;
            tracing::info!(ms, whole, "heap checks: every block of the program's own heap looked at ({WALK_EVERY})");
            walks = walks.filter(|_| whole || guarded);
        }
        let (found, said) = (FOUND.load(Relaxed), SAID.load(Relaxed));
        if found != said {
            tracing::error!("heap checks: {found} damaged blocks found so far, {said} before; crashes.log says where");
            SAID.store(found, Relaxed);
        }
    }
}

pub(super) fn hear(record: &EXCEPTION_RECORD) {
    if !ON.load(Relaxed) || record.NumberParameters < 2 {
        return;
    }
    let text = Text::read(record.ExceptionInformation[1], record.ExceptionInformation[0]);
    let now = match HEARD.get() {
        _ if text.as_str().starts_with("Critical error detected ") => Heard::Critical,
        _ if text.as_str().starts_with("HEAP[") => Heard::Named,
        Heard::Named => Heard::Said(text),
        before => before,
    };
    HEARD.set(now);
}

pub(super) unsafe fn found(info: *mut EXCEPTION_POINTERS) -> bool {
    if !ON.load(Relaxed) {
        return false;
    }
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
    if !heap_report::in_ntdll(record.ExceptionAddress as usize) {
        return false;
    }
    match HEARD.replace(Heard::Nothing) {
        Heard::Said(text) => {
            let same = text.as_str().starts_with("Invalid address")
                && text.addresses().last().is_some_and(|given| given == BLOCK.get().wrapping_add(HEAD));
            if !same {
                count();
                BLOCK.set(text.addresses().next().unwrap_or(0));
                unsafe { heap_report::found(info, &text) };
            }
        }
        Heard::Critical => {}
        Heard::Nothing | Heard::Named => return false,
    }
    context.Rip += 1;
    true
}

pub(super) fn count() {
    FOUND.fetch_add(1, Relaxed);
}

pub(super) fn times(frames: impl Iterator<Item = u64>) -> u32 {
    if WALKS.get() {
        return TOLD_A_SITE;
    }
    let site = frames.fold(0xCBF2_9CE4_8422_2325u64, |site, pc| (site ^ pc).wrapping_mul(0x100_0000_01B3)) | 1;
    let mine = |held: &AtomicU64| match held.compare_exchange(0, site, Relaxed, Relaxed) {
        Ok(_) => true,
        Err(now) => now == site,
    };
    SEEN.iter().find(|(held, _)| mine(held)).map_or(u32::MAX, |(_, n)| n.fetch_add(1, Relaxed).saturating_add(1))
}

pub(super) fn told(times: u32) -> bool {
    times <= TOLD_A_SITE
}

#[cfg(test)]
pub(super) fn ask(process: &std::process::Child) {
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
    use windows_sys::Win32::System::Diagnostics::Debug::WriteProcessMemory;
    use windows_sys::Win32::System::Threading::PROCESS_BASIC_INFORMATION;

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtResumeProcess(process: windows_sys::Win32::Foundation::HANDLE) -> i32;
    }

    let handle = process.as_raw_handle();
    let mut basic: PROCESS_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let bytes = size_of_val(&basic) as u32;
    let asked = (&raw mut basic).cast();
    let status =
        unsafe { NtQueryInformationProcess(handle, ProcessBasicInformation, asked, bytes, std::ptr::null_mut()) };
    assert_eq!(status, 0);
    let at = unsafe { basic.PebBaseAddress.cast::<u8>().add(GLOBAL_FLAGS) };
    let flags = CHECKS;
    let from = (&raw const flags).cast();
    assert_ne!(unsafe { WriteProcessMemory(handle, at.cast(), from, 4, std::ptr::null_mut()) }, 0);
    assert_eq!(unsafe { NtResumeProcess(handle) }, 0);
}

#[cfg(test)]
mod tests {
    use super::super::child::{Told, end, end_without_a_window, told_with_checked_heaps};
    use super::super::{HEAP_CORRUPTION, log_crashes_to, report_crashes};
    use super::*;
    use std::ffi::OsStr;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Memory::{HeapAlloc, HeapCreate, HeapFree};

    pub(super) const CHILD: &str = "COROQ_TEST_HEAP_CHECKS";
    const LONGEST: Duration = Duration::from_secs(30);
    pub(super) const BYTES: usize = 100;
    pub(super) const WENT_ON: u32 = 0x2B;

    pub(super) fn variables<'a>(more: &[(&'a str, &'a OsStr)]) -> Vec<(&'a str, &'a OsStr)> {
        [&[(CHILD, "1".as_ref())], more].concat()
    }

    pub(super) fn in_a_child(work: fn()) {
        if std::env::var_os(CHILD).is_none() {
            return;
        }
        end_without_a_window();
        coroq_base::logging::init_session().unwrap();
        crate::report::install();
        log_crashes_to(coroq_base::logging::log_dir().unwrap().join(super::super::child::CRASHES));
        report_crashes();
        let done = std::thread::Builder::new().name("the thread that finds it".into()).spawn(work).unwrap().join();
        let (started, said) = (Instant::now(), || SAID.load(Relaxed));
        while started.elapsed() < LONGEST && (said() == 0 || said() != FOUND.load(Relaxed)) {
            std::thread::sleep(Duration::from_millis(20));
        }
        the_run_ends_well();
        coroq_base::logging::flush();
        end(if done.is_ok() { WENT_ON } else { 1 });
    }

    fn on_two_heaps(damage: fn(HANDLE)) {
        damage(unsafe { GetProcessHeap() });
        damage(unsafe { HeapCreate(0, 0, 0) });
    }

    pub(super) fn block(heap: HANDLE) -> *mut u8 {
        unsafe { HeapAlloc(heap, 0, BYTES).cast() }
    }

    pub(super) fn give_back(heap: HANDLE, block: *mut u8) {
        unsafe { HeapFree(heap, 0, block.cast()) };
    }

    pub(super) fn went_on(told: Told, start: &str, entries: usize, each: &[&str]) {
        let Told { child, crashes, reports, log, .. } = told;
        assert_eq!(child.code, Some(WENT_ON as i32), "{}\n{crashes}", child.stderr);
        assert!(reports.is_empty(), "{reports:?}");
        for report in [&crashes, &child.stderr] {
            let found: Vec<&str> = report.split(start).skip(1).collect();
            assert_eq!(found.len(), entries, "{report}");
            for one in found {
                for part in each.iter().chain(&[" \"the thread that finds it\"\n", "  the block's head\n"]) {
                    assert!(one.contains(part), "no {part:?} in\n{report}");
                }
            }
        }
        assert!(log.contains(" damaged blocks found so far, 0 before; crashes.log says where"), "{log}");
    }

    pub(super) fn our_name() -> String {
        std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned()
    }

    fn a_child_goes_on(what: &str) {
        let told = told_with_checked_heaps(&variables(&[]));
        assert!(told.log.contains("Windows' heap checks: on in this run"), "{}", told.log);
        let ours = format!(" {}+0x", our_name());
        went_on(told, "Indica: Windows' heap checks: ", 2, &[what, "\n  rax 0x", "\n  #0  ntdll.dll+0x", &ours]);
    }

    #[test]
    fn a_byte_past_the_end_is_told_and_the_program_goes_on() {
        in_a_child(|| {
            on_two_heaps(|heap| {
                let block = block(heap);
                unsafe { block.add(BYTES).write(7) };
                give_back(heap, block);
            });
        });
        a_child_goes_on(" past requested size of 64\n");
    }

    #[test]
    fn a_write_after_the_block_was_given_back_is_told() {
        in_a_child(|| {
            on_two_heaps(|heap| {
                let gone = block(heap);
                give_back(heap, gone);
                unsafe { gone.add(40).write(7) };
                (0..2000).for_each(|_| _ = block(heap));
            });
        });
        a_child_goes_on(" after it was freed\n");
    }

    #[test]
    fn a_block_that_is_never_given_back_is_found_by_a_walk() {
        in_a_child(|| unsafe { block(GetProcessHeap()).add(BYTES).write(7) });
        let Told { child, crashes, log, .. } =
            told_with_checked_heaps(&variables(&[(WALK_EVERY, "1".as_ref())]));
        assert_eq!(child.code, Some(WENT_ON as i32), "{}", child.stderr);
        let found: Vec<&str> = crashes.split("Indica: Windows' heap checks: ").skip(1).collect();
        assert_eq!(found.len(), 1, "{crashes}");
        assert!(found[0].contains(" past requested size of 64\n"), "{crashes}");
        assert!(found[0].contains(" \"coroq-heap-checks\"\n"), "{crashes}");
        assert!(log.contains("every block of the program's own heap looked at"), "{log}");
        assert!(log.contains("1 damaged blocks found so far, 0 before"), "{log}");
    }

    #[test]
    fn a_block_given_back_twice_ends_the_program_with_its_report() {
        in_a_child(|| {
            let heap = unsafe { GetProcessHeap() };
            let block = block(heap);
            give_back(heap, block);
            give_back(heap, block);
        });
        let Told { child, crashes, reports, .. } = told_with_checked_heaps(&variables(&[]));
        assert_eq!(child.code, Some(HEAP_CORRUPTION), "{}\n{crashes}", child.stderr);
        assert_eq!(reports.len(), 1, "{crashes}");
        assert!(crashes.contains("unhandled exception 0xc0000374 at ntdll.dll+0x"), "{crashes}");
    }

    #[test]
    fn the_guard_is_asked_for_by_the_switch_or_by_the_last_run() {
        let asked = |value, last| guard_asked(value, || last).is_some();
        let values = [None, Some("1"), Some(" 1 "), Some("0"), Some("")];
        assert_eq!(values.map(|value| asked(value, false)), [false, true, true, false, false]);
        assert_eq!(values.map(|value| asked(value, true)), [true, true, true, false, false]);
    }

    #[test]
    fn a_walk_is_asked_for_in_whole_seconds() {
        let seconds = |value| walk_every(value).map(|every| every.as_secs());
        assert_eq!([None, Some("0"), Some(""), Some("-3"), Some("soon")].map(seconds), [None; 5]);
        assert_eq!([Some("1"), Some(" 30 ")].map(seconds), [Some(1), Some(30)]);
    }

    #[test]
    fn what_windows_says_is_read_with_care() {
        let said = b"Heap block at 000001B981863D60 modified at 000001B981863DD4 past requested size of 64\n\0";
        let text = Text::read(said.as_ptr() as usize, said.len());
        assert_eq!(text.as_str().as_bytes(), &said[..said.len() - 2]);
        assert_eq!(text.addresses().collect::<Vec<_>>(), [0x1B9_8186_3D60, 0x1B9_8186_3DD4]);
        assert_eq!(Text::read(0x10, 40).as_str(), "");
        assert_eq!(Text::read(usize::MAX, 40).as_str(), "");
        let long = [b'a'; TEXT + 8];
        assert_eq!(Text::read(long.as_ptr() as usize, long.len()).as_str().len(), TEXT);
        let bad = [0xFFu8; 4];
        assert_eq!(Text::read(bad.as_ptr() as usize, 4).as_str(), "a text that does not read");
    }

    #[test]
    fn a_site_is_told_three_times() {
        let count = |frames: &[u64], n| (0..n).filter(|_| told(times(frames.iter().copied()))).count();
        assert_eq!(count(&[0x7001, 0x7002], 5), TOLD_A_SITE as usize);
        assert_eq!(count(&[0x7001, 0x7003], 2), 2);
        let once = |n| told(times(std::iter::once(0x9000 + n)));
        assert_eq!((0..2 * SITES as u64).filter(|&n| once(n)).count(), SITES - 2);
    }
}
