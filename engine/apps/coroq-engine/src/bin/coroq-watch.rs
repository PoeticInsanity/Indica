// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![windows_subsystem = "windows"]

use std::ffi::c_void;
use std::io::Write;
use std::ops::RangeInclusive;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, WAIT_TIMEOUT};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, PROCESS_VM_READ, TerminateProcess, WaitForSingleObject,
};

const LOOK_MS: u32 = 250;
const DEADLINE: u64 = (1 << 56) - 1;
const JUST_BEFORE: u64 = 10 * 10_000_000;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let pid = args.next().and_then(|a| a.parse::<u32>().ok());
    let at = args.next().and_then(|a| address(&a));
    let (Some(pid), Some(at)) = (pid, at) else {
        return ExitCode::from(2);
    };
    let (mut logs, mut state, mut keys) = (None, None, None);
    for arg in args {
        match arg.split_once('=') {
            Some(("state", at)) => state = address(at),
            Some(("keys", at)) => keys = address(at),
            _ => logs = Some(PathBuf::from(arg)),
        }
    }
    let run = unsafe {
        OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_VM_READ | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)
    };
    if run.is_null() {
        return ExitCode::from(1);
    }
    let mut last = None;
    let mut held = None;
    let stopping = watch(run, at, state, &mut last, || held = keys.and_then(|keys| twice(run, keys)).or(held));
    if let Some(held) = held {
        coroq_base::shortcuts::put_back_from(&held);
    }
    let mut code = 0u32;
    let ended = unsafe { GetExitCodeProcess(run, &mut code) } != 0;
    if let (Some(logs), true, false) = (logs, ended, stopping)
        && let Some(text) = unreported(code, &now_utc(), last.as_ref().map(|l: &Last| (l.text.as_str(), l.age_ms())))
    {
        let told = last_moments(run).and_then(|at| own_report(&logs, at)).is_some_and(|own| close(&own, code).is_ok());
        if !told {
            let (stem, body) = text;
            let _ = std::fs::write(logs.join(format!("{stem}.txt")), body);
        }
    }
    unsafe { CloseHandle(run) };
    ExitCode::SUCCESS
}

struct Last {
    text: String,
    at_ms: u64,
}

impl Last {
    fn age_ms(&self) -> u64 {
        unsafe { GetTickCount64() }.saturating_sub(self.at_ms)
    }
}

fn address(text: &str) -> Option<usize> {
    usize::from_str_radix(text.trim_start_matches("0x"), 16).ok()
}

fn watch(run: HANDLE, at: usize, state: Option<usize>, last: &mut Option<Last>, mut look: impl FnMut()) -> bool {
    let mut stopping = false;
    while unsafe { WaitForSingleObject(run, LOOK_MS) } == WAIT_TIMEOUT {
        look();
        if let Some(state) = state
            && let Some(text) = last_state(run, state)
        {
            *last = Some(Last { text, at_ms: unsafe { GetTickCount64() } });
        }
        let Some(word) = stop_word(run, at) else { continue };
        stopping = word != 0;
        if word == 0 {
            continue;
        }
        if unsafe { GetTickCount64() } >= word & DEADLINE {
            unsafe { TerminateProcess(run, (word >> 56) as u32) };
            return true;
        }
    }
    stopping
}

fn stop_word(run: HANDLE, at: usize) -> Option<u64> {
    twice(run, at).map(u64::from_ne_bytes)
}

fn twice<const N: usize>(run: HANDLE, at: usize) -> Option<[u8; N]> {
    let read = || {
        let mut bytes = [0u8; N];
        let ok = unsafe { ReadProcessMemory(run, at as *const c_void, bytes.as_mut_ptr().cast(), N, null_mut()) } != 0;
        ok.then_some(bytes)
    };
    let first = read()?;
    (read()? == first).then_some(first)
}

fn last_state(run: HANDLE, at: usize) -> Option<String> {
    let mut bytes = vec![0u8; coroq_base::last_state::BYTES];
    let ok = unsafe {
        ReadProcessMemory(run, at as *const c_void, bytes.as_mut_ptr().cast(), bytes.len(), null_mut())
    } != 0;
    if !ok {
        return None;
    }
    coroq_base::last_state::read(&bytes).map(|(_, text)| text).filter(|t| !t.is_empty())
}

fn last_moments(run: HANDLE) -> Option<RangeInclusive<u64>> {
    let mut times: [FILETIME; 4] = unsafe { std::mem::zeroed() };
    let [start, end, kernel, user] = &mut times;
    let known = unsafe { GetProcessTimes(run, start, end, kernel, user) } != 0;
    let [start, end, ..] = times.map(|t| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime));
    known.then(|| start.max(end.saturating_sub(JUST_BEFORE))..=end)
}

fn own_report(logs: &Path, written: RangeInclusive<u64>) -> Option<PathBuf> {
    let report = |path: PathBuf| {
        let name = path.file_name()?.to_str()?;
        let at = path.metadata().ok()?.last_write_time();
        (name.starts_with("crash-") && name.ends_with(".txt") && written.contains(&at)).then_some((at, path))
    };
    let entries = std::fs::read_dir(logs).ok()?.flatten();
    entries.filter_map(|entry| report(entry.path())).max().map(|(_, path)| path)
}

fn close(report: &Path, code: u32) -> std::io::Result<()> {
    let line = format!(
        "\nended: Windows stopped the game right after this report, with code 0x{code:08X}, {} (written by the stop \
         watcher, coroq-watch).\n",
        ending(code)
    );
    std::fs::OpenOptions::new().append(true).open(report)?.write_all(line.as_bytes())
}

fn now_utc() -> [u16; 6] {
    use windows_sys::Win32::System::SystemInformation::GetSystemTime;
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetSystemTime(&mut t) };
    [t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond]
}

fn ending(code: u32) -> &'static str {
    match code {
        0xC000_0409 => {
            "a fast fail: a library ended the process itself, as the graphics driver's shader compiler \
             does when it runs out of memory"
        }
        0xC000_00FD => "a stack overflow",
        0xC000_0005 => "an access violation",
        0xC000_0142 => "a library that failed to start",
        0xC000_012D => "the system's commit limit reached",
        0xC000_0017 => "memory refused by the system",
        _ => "an exception",
    }
}

fn unreported(code: u32, at: &[u16; 6], state: Option<(&str, u64)>) -> Option<(String, String)> {
    const CONTROL_C: u32 = 0xC000_013A;
    if code < 0xC000_0000 || code == CONTROL_C {
        return None;
    }
    let what = ending(code);
    let [y, mo, d, h, mi, s] = *at;
    let stem = format!("crash-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}");
    let mut text = format!(
        "cause: crash\ncode: 0x{code:08X}\ntime: {y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z\nsummary: The game \
         ended at once, without its own report: Windows stopped it with code 0x{code:08X}, {what}.\nwritten by: \
         the stop watcher (coroq-watch), after the run had gone; no backtrace, no minidump: the engine's log \
         beside this file holds what came before.\n"
    );
    if let Some((state, ms)) = state {
        text.push_str(&format!("engine state: as the engine left it, read {ms} ms before the end:\n"));
        for line in state.lines() {
            text.push_str("  ");
            text.push_str(line);
            text.push('\n');
        }
    }
    Some((stem, text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    use std::process::{Command, Stdio};
    use std::time::{Duration, SystemTime};

    #[test]
    fn a_report_written_just_before_the_end_is_closed_and_no_other() {
        let logs = std::env::temp_dir().join(format!("coroq-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&logs);
        std::fs::create_dir_all(&logs).unwrap();
        let end = SystemTime::now();
        let put = |name: &str, before: u64| {
            let path = logs.join(name);
            std::fs::write(&path, "cause: crash\n").unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(end - Duration::from_secs(before)).unwrap();
            path
        };
        let own = put("crash-20261222-095000.txt", 3);
        put("crash-20261222-094959.txt", 4);
        put("crash-20261222-094000.txt", 600);
        put("crash-20261222-095000.dmp", 1);
        put("launcher-crash-20261222-095001.txt", 1);
        let at = own.metadata().unwrap().last_write_time() + 3 * 10_000_000;

        assert_eq!(own_report(&logs, at - JUST_BEFORE..=at).as_ref(), Some(&own));
        assert_eq!(own_report(&logs, at - 2 * 10_000_000..=at), None);
        assert_eq!(own_report(&logs.join("none"), at - JUST_BEFORE..=at), None);
        close(&own, 0xC000_0005).unwrap();
        let text = std::fs::read_to_string(&own).unwrap();
        assert!(text.starts_with("cause: crash\n\nended: Windows stopped the game right after this report, "), "{text}");
        assert!(text.contains(" 0xC0000005, an access violation "), "{text}");
        std::fs::remove_dir_all(&logs).unwrap();
    }

    #[test]
    fn the_memory_of_the_run_is_read_whole_or_not_at_all() {
        let me = unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() };
        let held: [u32; coroq_base::shortcuts::BYTES / 4] = std::array::from_fn(|i| i as u32);
        let read: [u8; coroq_base::shortcuts::BYTES] = twice(me, (&raw const held) as usize).unwrap();
        assert!(read.as_chunks::<4>().0.iter().map(|w| u32::from_ne_bytes(*w)).eq(held));
        assert!(twice::<8>(me, 0).is_none() && stop_word(me, 0).is_none());
        assert_eq!((address("0x1f"), address("C:")), (Some(31), None));
    }

    #[test]
    fn only_an_end_by_windows_is_told() {
        let at = [2026, 12, 22, 9, 50, 0];
        assert!([0, 1, 3, 0xC000_013A].iter().all(|&code| unreported(code, &at, None).is_none()));
        let (stem, body) = unreported(0xC000_0409, &at, Some(("scene 1\nframe 2", 40))).unwrap();
        assert_eq!(stem, "crash-20261222-095000");
        assert!(body.contains("code 0xC0000409, a fast fail: "), "{body}");
        assert!(body.ends_with("read 40 ms before the end:\n  scene 1\n  frame 2\n"), "{body}");
    }

    #[test]
    fn the_last_moments_of_a_run_begin_with_it() {
        let program = std::env::current_exe().unwrap();
        let mut run = Command::new(program).args(["--exact", "none"]).stdout(Stdio::null()).spawn().unwrap();
        run.wait().unwrap();
        let at = last_moments(run.as_raw_handle()).unwrap();
        assert!(at.start() < at.end() && at.end() - at.start() < JUST_BEFORE, "{at:?}");
        assert!(last_moments(null_mut()).is_none());
    }
}
