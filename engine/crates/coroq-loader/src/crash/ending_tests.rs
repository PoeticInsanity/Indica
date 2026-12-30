// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::time::{Duration, Instant};

use super::child::{end_without_a_window, told_by_this_test};

const CHILD: &str = "COROQ_TEST_FAILS_AT_ITS_END";
const CODE: u32 = 9;

struct Fails(fn());

impl Drop for Fails {
    fn drop(&mut self) {
        (self.0)();
    }
}

thread_local! {
    static LAST: Cell<Option<Fails>> = const { Cell::new(None) };
}

fn a_child_ends_with(fails: fn()) {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    end_without_a_window();
    coroq_base::logging::init_session().unwrap();
    crate::report::install();
    super::report_crashes();
    let quits = std::thread::spawn(move || {
        LAST.set(Some(Fails(fails)));
        tracing::info!("the work is done");
        coroq_base::logging::shutdown();
        crate::report::process_ends(CODE);
        std::process::exit(CODE as i32)
    });
    let _ = quits.join();
    unreachable!("the process went on");
}

fn ends_at_once_with_its_code() {
    let began = Instant::now();
    let told = told_by_this_test(&[(CHILD, "1".as_ref())]);
    let took = began.elapsed();
    assert_eq!(told.child.code, Some(CODE as i32), "after {took:?}\n{}\n{}", told.child.stderr, told.log);
    assert!(took < Duration::from_secs(20), "{took:?}");
    assert!(told.reports.is_empty(), "{:?}", told.reports);
    assert!(told.log.contains("  warn   quit: something failed while the process was ending, "), "{}", told.log);
}

#[test]
fn a_panic_while_the_process_ends_does_not_hold_it() {
    a_child_ends_with(|| panic!("said too late"));
    ends_at_once_with_its_code();
}

#[test]
fn a_fault_while_the_process_ends_does_not_hold_it() {
    a_child_ends_with(|| {
        unsafe { (0x10 as *const u64).read_volatile() };
    });
    ends_at_once_with_its_code();
}

fn faults_while_others_load_libraries() {
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;

    if std::env::var_os(CHILD).is_none() {
        return;
    }
    end_without_a_window();
    coroq_base::logging::init_session().unwrap();
    crate::report::install();
    super::report_crashes();
    for _ in 0..8 {
        std::thread::spawn(|| {
            loop {
                let library = unsafe { LoadLibraryW(windows_sys::core::w!("version.dll")) };
                assert!(!library.is_null());
                unsafe { FreeLibrary(library) };
            }
        });
    }
    std::thread::sleep(Duration::from_millis(100));
    let _ = std::thread::spawn(|| unsafe { (0x10 as *const u64).read_volatile() }).join();
    unreachable!("the process went on");
}

#[test]
fn a_dump_that_waits_for_a_thread_it_stopped_does_not_hold_the_run() {
    faults_while_others_load_libraries();
    let told = told_by_this_test(&[(CHILD, "1".as_ref())]);
    assert_eq!((told.child.code, told.reports.len()), (Some(3), 1), "{}\n{}", told.child.stderr, told.log);
    let report = &told.reports[0];
    assert!(report.contains("\n  read at 0x10: ") && report.contains("\nlast log lines "), "{report}");
}

fn a_child_loses_a_return() {
    use coroq_base::last_state;

    if std::env::var_os(CHILD).is_none() {
        return;
    }
    end_without_a_window();
    coroq_base::logging::init_session().unwrap();
    crate::report::install();
    super::report_crashes();
    last_state::set(&["the state before"]);
    std::thread::spawn(|| {
        loop {
            last_state::set(&["the state a second later"]);
            if let Some(state) = last_state::read_here(&mut [0; last_state::TEXT_BYTES]).filter(|state| state.contains("last")) {
                eprintln!("the watcher reads: {}", state.replace('\n', "; "));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    let hook = std::thread::Builder::new().name("the title's".into()).spawn(crate::after::leaves_what_it_never_entered);
    let _ = hook.unwrap().join();
    unreachable!("the process went on");
}

#[test]
fn a_hook_that_lost_its_return_says_so_before_it_stops_the_process() {
    a_child_loses_a_return();
    let line = "a call the engine follows to its end lost its return address; the process stops (thread the title's, id ";
    for (asked, says) in [("1", true), ("0", false)] {
        let told = told_by_this_test(&[(CHILD, "1".as_ref()), ("COROQ_ABORT_NAMED", asked.as_ref())]);
        let (stderr, log) = (&told.child.stderr, &told.log);
        assert_eq!(told.child.code, Some(0xC000_0409_u32 as i32), "{stderr}\n{log}");
        assert_eq!([log, stderr].map(|text| text.contains(line)), [says; 2], "{asked}\n{stderr}\n{log}");
        let read = stderr.lines().find(|text| text.starts_with("the watcher reads: "));
        assert_eq!(read.is_some_and(|text| text.contains(&format!("last words: {line}"))), says, "{stderr}");
    }
}

const ENDS: &str = "COROQ_TEST_ENDS_THE_PROCESS_WITH";
const EXITS: &str = "COROQ_TEST_EXITS_THE_PROCESS";

fn a_child_is_ended_by_a_call_to_windows() {
    use windows_sys::Win32::System::Threading::{ExitProcess, GetCurrentProcess, TerminateProcess};

    let Some(code) = std::env::var(ENDS).ok().and_then(|code| code.parse::<u32>().ok()) else { return };
    coroq_base::logging::init_session().unwrap();
    crate::report::install();
    super::report_crashes();
    let exits = std::env::var_os(EXITS).is_some();
    let _ = std::thread::Builder::new().name("a library's".into()).spawn(move || match exits {
        true => unsafe { ExitProcess(code) },
        false => unsafe { TerminateProcess(GetCurrentProcess(), code) },
    });
    std::thread::sleep(Duration::from_secs(30));
}

#[test]
fn whoever_ends_the_process_is_named_before_it_goes() {
    a_child_is_ended_by_a_call_to_windows();
    const FAST_FAIL: u32 = 0xC000_0409;
    let ends = [(FAST_FAIL, "1"), (FAST_FAIL, "0"), (7, "1"), (7, "0")].map(|(code, asked)| (code, asked, false));
    let exits = [(CODE, "1"), (FAST_FAIL, "1")].map(|(code, asked)| (code, asked, true));
    for (code, asked, exits) in ends.into_iter().chain(exits) {
        let named = asked == "1";
        let mut variables = vec![(ENDS, code.to_string()), ("COROQ_END_NAMED", asked.to_owned())];
        variables.extend(exits.then(|| (EXITS, "1".to_owned())));
        let variables: Vec<_> = variables.iter().map(|(name, value)| (*name, value.as_ref())).collect();
        let began = Instant::now();
        let told = told_by_this_test(&variables);
        assert!(began.elapsed() < Duration::from_secs(20), "{code:#x} {asked} {exits}: {:?}", began.elapsed());
        let (stderr, log) = (&told.child.stderr, &told.log);
        let reported = named && code == FAST_FAIL && !exits;
        let ends = if reported { crate::report::Cause::Crash.exit_code() } else { code };
        assert_eq!(told.child.code, Some(ends as i32), "{code:#x} {asked}\n{stderr}\n{log}");
        assert_eq!(told.reports.len(), usize::from(reported), "{code:#x} {asked}\n{log}");
        assert_eq!(log.contains(&format!(" ends the process with code {code:#010X} on thread ")), named, "{log}");
        if let [report] = &told.reports[..] {
            let summary = report.lines().find(|line| line.starts_with("summary: ")).unwrap_or_default();
            let program = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
            assert!(summary.starts_with(&format!("summary: The game was ended at once by {program}+0x")), "{summary}");
            assert!(report.contains("0xC0000409") && report.contains("a library's"), "{report}");
        }
    }
}
