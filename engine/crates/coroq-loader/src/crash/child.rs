// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::OsStr;
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const LONGEST: Duration = Duration::from_secs(60);

pub(super) struct Ended {
    pub(super) in_time: bool,
    pub(super) code: Option<i32>,
    pub(super) stderr: String,
}

fn run_this_test(variables: &[(&str, &OsStr)], checked_heaps: bool) -> Ended {
    use std::os::windows::process::CommandExt as _;
    use windows_sys::Win32::System::Threading::CREATE_SUSPENDED;

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            std::thread::current().name().unwrap(),
            "--include-ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .envs(variables.iter().copied())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(if checked_heaps { CREATE_SUSPENDED } else { 0 })
        .spawn()
        .unwrap();
    if checked_heaps {
        super::heap_checks::ask(&child);
    }
    let drain = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            bytes
        })
    };
    let stdout = drain(Box::new(child.stdout.take().unwrap()));
    let stderr = drain(Box::new(child.stderr.take().unwrap()));
    let started = Instant::now();
    let in_time = loop {
        if child.try_wait().unwrap().is_some() {
            break true;
        }
        if started.elapsed() > LONGEST {
            let _ = child.kill();
            break false;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let status = child.wait().unwrap();
    let _ = stdout.join();
    let stderr = String::from_utf8_lossy(&stderr.join().unwrap()).into_owned();
    Ended { in_time, code: status.code(), stderr }
}

pub(super) struct Told {
    pub(super) child: Ended,
    pub(super) log: String,
    pub(super) crashes: String,
    pub(super) reports: Vec<String>,
    pub(super) watches_the_next_run: bool,
}

pub(super) const CRASHES: &str = "crashes.log";

pub(super) fn told_by_this_test(variables: &[(&str, &OsStr)]) -> Told {
    told(variables, false)
}

pub(super) fn told_with_checked_heaps(variables: &[(&str, &OsStr)]) -> Told {
    told(variables, true)
}

fn told(variables: &[(&str, &OsStr)], checked_heaps: bool) -> Told {
    let name = std::thread::current().name().unwrap().replace("::", "-");
    let dir = std::env::temp_dir().join(format!("coroq-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut variables = variables.to_vec();
    variables.extend([("COROQ_LOG_DIR", dir.as_os_str()), ("COROQ_CRASH_PARACHUTE_MB", "0".as_ref())]);
    let child = run_this_test(&variables, checked_heaps);
    let written = |extension: &str| -> Vec<String> {
        let files = std::fs::read_dir(&dir).unwrap().flatten().map(|entry| entry.path());
        let named = files.filter(|path| path.extension().is_some_and(|e| e == extension));
        named.map(|path| std::fs::read_to_string(path).unwrap()).collect()
    };
    let crashes = std::fs::read_to_string(dir.join(CRASHES)).unwrap_or_default();
    let watches_the_next_run = dir.join(super::heap_report::WATCH_THE_NEXT_RUN).exists();
    let told = Told { log: written("log").concat(), crashes, reports: written("txt"), watches_the_next_run, child };
    let _ = std::fs::remove_dir_all(&dir);
    assert!(told.child.in_time, "the child never ended:\n{}\n{}", told.child.stderr, told.log);
    told
}

pub(super) fn end_without_a_window() {
    use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode};

    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
}

pub(super) fn end(code: u32) -> ! {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

    unsafe { TerminateProcess(GetCurrentProcess(), code) };
    unreachable!("the process was ended");
}
