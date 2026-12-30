// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write as _;
use std::fs::File;
use std::io::{Read, Seek, Write as _};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, DBG_CONTINUE, DBG_EXCEPTION_NOT_HANDLED, GetLastError, HANDLE, LocalFree, NTSTATUS, STATUS_BREAKPOINT,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_ALL_AMD64, CREATE_PROCESS_DEBUG_EVENT, ContinueDebugEvent, DEBUG_EVENT, DebugActiveProcess,
    DebugSetProcessKillOnExit, EXCEPTION_DEBUG_EVENT, EXCEPTION_DEBUG_INFO, EXCEPTION_POINTERS, EXIT_PROCESS_DEBUG_EVENT,
    GetThreadContext, LOAD_DLL_DEBUG_EVENT, MINIDUMP_EXCEPTION_INFORMATION, MiniDumpNormal, MiniDumpWithThreadInfo,
    MiniDumpWithUnloadedModules, MiniDumpWriteDump, WaitForDebugEvent,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetThreadDescription, INFINITE, OpenThread, THREAD_GET_CONTEXT, THREAD_QUERY_INFORMATION,
};

use super::{Library, bases, now_utc, when};

pub(super) const SWITCH: &str = "COROQ_WATCH_ATTACHES";

#[derive(Default)]
pub(super) struct Seen {
    pub(super) text: String,
    pub(super) stem: Option<String>,
}

#[repr(align(16))]
struct Registers(CONTEXT);

pub(super) fn asked(switch: Option<&str>) -> bool {
    switch.is_some_and(|asked| asked.trim() == "1")
}

pub(super) fn follow(pid: u32, logs: Option<PathBuf>) -> Option<JoinHandle<Seen>> {
    std::thread::Builder::new().name("coroq-watch-attached".into()).spawn(move || followed(pid, logs.as_deref())).ok()
}

pub(super) fn attach(pid: u32) -> Result<(), String> {
    if unsafe { DebugActiveProcess(pid) } == 0 {
        return Err(format!("the watcher could not follow the game as a debugger (error {})", unsafe { GetLastError() }));
    }
    unsafe { DebugSetProcessKillOnExit(0) };
    Ok(())
}

fn followed(pid: u32, logs: Option<&Path>) -> Seen {
    if let Err(why) = attach(pid) {
        return Seen { text: format!("{why}\n"), stem: None };
    }
    coroq_base::privacy::redact_user();
    let (began, mut run, ntdll) = (Instant::now(), null_mut(), ntdll());
    let mut dealt_with = DealtWith::default();
    let mut last: Option<(String, String)> = None;
    loop {
        let mut event: DEBUG_EVENT = unsafe { std::mem::zeroed() };
        if unsafe { WaitForDebugEvent(&mut event, INFINITE) } == 0 {
            break;
        }
        let since = Instant::now();
        let mut answer = DBG_CONTINUE;
        match event.dwDebugEventCode {
            CREATE_PROCESS_DEBUG_EVENT => {
                let created = unsafe { event.u.CreateProcessInfo };
                run = created.hProcess;
                closes(created.hFile);
            }
            LOAD_DLL_DEBUG_EVENT => closes(unsafe { event.u.LoadDll }.hFile),
            EXCEPTION_DEBUG_EVENT => {
                let exception = unsafe { event.u.Exception };
                let code = exception.ExceptionRecord.ExceptionCode;
                let at = exception.ExceptionRecord.ExceptionAddress as usize;
                if code == STATUS_BREAKPOINT && ntdll.holds(at) {
                    dealt_with.windows_own += 1;
                } else {
                    answer = DBG_EXCEPTION_NOT_HANDLED;
                    if exception.dwFirstChance == 0 {
                        last = Some(ends(run, pid, event.dwThreadId, &exception, logs));
                    } else {
                        dealt_with.counts(code);
                    }
                }
            }
            _ => {}
        }
        let over = event.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT;
        unsafe { ContinueDebugEvent(event.dwProcessId, event.dwThreadId, answer) };
        dealt_with.held(since.elapsed());
        if over {
            break;
        }
    }
    let (stem, line) = last.unzip();
    let mut text = line.unwrap_or_else(|| "no exception ended the game, as far as a debugger sees\n".to_owned());
    dealt_with.told(&mut text, began.elapsed());
    Seen { text, stem }
}

#[derive(Default)]
struct DealtWith {
    by_code: Vec<(NTSTATUS, u64)>,
    windows_own: u64,
    events: u64,
    took: Duration,
}

impl DealtWith {
    fn counts(&mut self, code: NTSTATUS) {
        match self.by_code.iter_mut().find(|(known, _)| *known == code) {
            Some((_, many)) => *many += 1,
            None => self.by_code.push((code, 1)),
        }
    }

    fn held(&mut self, took: Duration) {
        self.events += 1;
        self.took += took;
    }

    fn told(&self, text: &mut String, over: Duration) {
        let _ = write!(
            text,
            "followed as a debugger for {:.1} s ({SWITCH}=1): {} events, {:.1} ms spent on them here; {} stops of Windows' \
             own passed over, one or two of them as a debugger comes; exceptions the game dealt with itself:",
            over.as_secs_f64(),
            self.events,
            self.took.as_secs_f64() * 1e3,
            self.windows_own
        );
        if self.by_code.is_empty() {
            text.push_str(" none");
        }
        for (code, many) in &self.by_code {
            let _ = write!(text, " {many} of {code:#010X}");
        }
        text.push('\n');
    }
}

fn ntdll() -> Library {
    Library::read(unsafe { GetCurrentProcess() }, unsafe { GetModuleHandleW(windows_sys::core::w!("ntdll.dll")) })
}

fn closes(file: HANDLE) {
    if !file.is_null() {
        unsafe { CloseHandle(file) };
    }
}

fn ends(run: HANDLE, pid: u32, thread: u32, exception: &EXCEPTION_DEBUG_INFO, logs: Option<&Path>) -> (String, String) {
    let stem = format!("crash-{}", when(&now_utc()));
    let mut record = exception.ExceptionRecord;
    let at = record.ExceptionAddress as usize;
    let opened = unsafe { OpenThread(THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, thread) };
    let parameters = &record.ExceptionInformation[..(record.NumberParameters as usize).min(record.ExceptionInformation.len())];
    let first = parameters.first().map_or_else(|| "none".to_owned(), |first| format!("{first:#x}"));
    let mut line = format!(
        "the exception that ended the game: {:#010X} at {}, on thread {thread} ({}), first parameter {first}",
        record.ExceptionCode,
        place(run, at),
        name_of(opened)
    );
    let mut registers = Registers(unsafe { std::mem::zeroed() });
    registers.0.ContextFlags = CONTEXT_ALL_AMD64;
    let known = !opened.is_null() && unsafe { GetThreadContext(opened, &mut registers.0) } != 0;
    if let Some(logs) = logs {
        let mut pointers = EXCEPTION_POINTERS { ExceptionRecord: &mut record, ContextRecord: &mut registers.0 };
        let of = MINIDUMP_EXCEPTION_INFORMATION { ThreadId: thread, ExceptionPointers: &mut pointers, ClientPointers: 0 };
        let of = if known { &raw const of } else { null() };
        let path = logs.join(format!("{stem}.dmp"));
        let _ = match dump(&path, run, pid, of) {
            Ok(size) => write!(line, "; the stacks beside this file: {stem}.dmp, {:.1} MB", size as f64 / f64::from(1 << 20)),
            Err(why) => {
                let _ = std::fs::remove_file(&path);
                write!(line, "; no stacks kept ({why})")
            }
        };
    }
    closes(opened);
    line.push('\n');
    (stem, line)
}

fn place(run: HANDLE, at: usize) -> String {
    let libraries = bases(run).unwrap_or_default();
    let library = libraries.into_iter().map(|base| Library::read(run, base)).find(|library| library.holds(at));
    library.map_or_else(|| format!("{at:#x}, in no library"), |library| format!("{}+{:#x}", library.name, at - library.base))
}

fn name_of(thread: HANDLE) -> String {
    let mut name = null_mut();
    if thread.is_null() || unsafe { GetThreadDescription(thread, &mut name) } < 0 || name.is_null() {
        return "its name unknown".to_owned();
    }
    let len = (0..).take_while(|&at| unsafe { *name.add(at) } != 0).count();
    let told = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(name, len) });
    unsafe { LocalFree(name.cast()) };
    if told.is_empty() { "unnamed".to_owned() } else { told }
}

fn dump(path: &Path, run: HANDLE, pid: u32, of: *const MINIDUMP_EXCEPTION_INFORMATION) -> std::io::Result<u64> {
    let mut file = File::options().read(true).write(true).create(true).truncate(true).open(path)?;
    let kind = MiniDumpNormal | MiniDumpWithThreadInfo | MiniDumpWithUnloadedModules;
    if unsafe { MiniDumpWriteDump(run, pid, file.as_raw_handle(), kind, of, null(), null()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut data = Vec::new();
    file.rewind()?;
    file.read_to_end(&mut data)?;
    coroq_base::privacy::mask(&mut data);
    if coroq_base::privacy::left(&data) != 0 {
        return Err(std::io::Error::other("a name of the PC or of its owner would have stayed in them"));
    }
    file.rewind()?;
    file.write_all(&data)?;
    Ok(data.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};

    const ENDS: &str = "COROQ_TEST_WATCHED_ENDS_BY";
    const DEALT_WITH: u32 = 0xE000_4321;
    const FAST_FAIL: u32 = 0xC000_0409;
    const QUITS: i32 = 7;

    fn is_the_watched_one() -> bool {
        use windows_sys::Win32::System::Diagnostics::Debug::{
            AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, IsDebuggerPresent,
            RaiseException, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
        };

        unsafe extern "system" fn goes_on(of: *mut EXCEPTION_POINTERS) -> i32 {
            let code = unsafe { (*(*of).ExceptionRecord).ExceptionCode };
            if code as u32 == DEALT_WITH { EXCEPTION_CONTINUE_EXECUTION } else { EXCEPTION_CONTINUE_SEARCH }
        }
        let Ok(ends) = std::env::var(ENDS) else { return false };
        unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
        unsafe { AddVectoredExceptionHandler(1, Some(goes_on)) };
        if ends == "quits, let go" {
            std::thread::sleep(Duration::from_secs(2));
            std::process::exit(QUITS + unsafe { IsDebuggerPresent() });
        }
        let began = Instant::now();
        while unsafe { IsDebuggerPresent() } == 0 && began.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(5));
        }
        (0..3).for_each(|_| unsafe { RaiseException(DEALT_WITH, 0, 0, null()) });
        if ends == "quits" {
            std::process::exit(QUITS);
        }
        let library = || {
            let mut told = [0u16; 128];
            told.iter_mut().zip(the_owners_folder().encode_utf16()).for_each(|(to, unit)| *to = unit);
            std::hint::black_box(&told);
            unsafe { std::arch::asm!("int 0x29", in("ecx") 7, options(noreturn, nostack)) }
        };
        let _ = std::thread::Builder::new().name("a library's".into()).spawn(library).unwrap().join();
        true
    }

    fn the_owners_folder() -> String {
        format!("C:\\Users\\{}\\kept", std::env::var("USERNAME").unwrap())
    }

    fn a_run_that(ends: &str) -> Child {
        let mut run = Command::new(std::env::current_exe().unwrap());
        run.args(["--exact", std::thread::current().name().unwrap(), "--nocapture", "--test-threads=1"]).env(ENDS, ends);
        run.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap()
    }

    #[test]
    fn a_fast_fail_is_told_with_its_place_and_its_thread() {
        if is_the_watched_one() {
            return;
        }
        let logs = std::env::temp_dir().join(format!("coroq-watch-attached-{}", std::process::id()));
        std::fs::create_dir_all(&logs).unwrap();
        let mut run = a_run_that("fast fail");
        let seen = follow(run.id(), Some(logs.clone())).unwrap().join().unwrap();
        println!("{}", seen.text);
        assert_eq!(run.wait().unwrap().code().map(|code| code as u32), Some(FAST_FAIL), "it ends as it would have");
        let program = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        let place = format!("the exception that ended the game: 0xC0000409 at {program}+0x");
        assert!(seen.text.starts_with(&place), "{}", seen.text);
        assert!(seen.text.contains(" (a library's), first parameter 0x7; the stacks beside this file: crash-"), "{}", seen.text);
        let passed_over = |many: u32| format!("; {many} stops of Windows' own passed over, ");
        assert!([1, 2].iter().any(|&many| seen.text.contains(&passed_over(many))), "{}", seen.text);
        assert!(seen.text.contains(" dealt with itself: 3 of 0xE0004321\n"), "{}", seen.text);
        let dump = std::fs::read(logs.join(format!("{}.dmp", seen.stem.unwrap()))).unwrap();
        assert!(dump.starts_with(b"MDMP") && dump.len() > 10_000, "{} bytes", dump.len());
        assert_eq!(coroq_base::privacy::left(&dump), 0, "names of the PC or of its owner");
        let folder: Vec<u8> = the_owners_folder().encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(!dump.windows(folder.len()).any(|bytes| bytes == folder), "the owner's folder");
        std::fs::remove_dir_all(&logs).unwrap();
    }

    #[test]
    fn a_run_that_quits_is_told_nothing_of() {
        if is_the_watched_one() {
            return;
        }
        let mut run = a_run_that("quits");
        let seen = follow(run.id(), None).unwrap().join().unwrap();
        assert_eq!(run.wait().unwrap().code(), Some(QUITS));
        assert!(seen.text.starts_with("no exception ended the game, as far as a debugger sees\n"), "{}", seen.text);
        assert!(seen.text.contains("3 of 0xE0004321") && seen.stem.is_none(), "{}", seen.text);
    }

    #[test]
    fn a_run_goes_on_once_the_watcher_is_gone() {
        if is_the_watched_one() {
            return;
        }
        let mut run = a_run_that("quits, let go");
        let pid = run.id();
        std::thread::spawn(move || attach(pid)).join().unwrap().unwrap();
        assert_eq!(run.wait().unwrap().code(), Some(QUITS), "it was let go, and quit by itself");
        assert!([None, Some("0"), Some("")].iter().all(|&switch| !asked(switch)) && asked(Some(" 1 ")));
    }
}
