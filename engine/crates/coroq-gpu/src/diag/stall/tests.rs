// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::stand::Looks;
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};
use crate::submission::frame;

pub(super) static LEAPT_MS: AtomicU64 = AtomicU64::new(0);

static PLAYS: AtomicBool = AtomicBool::new(true);

static ENDED_AFTER_S: AtomicU64 = AtomicU64::new(u64::MAX);

const NIGHT_MS: u64 = 8 * 3600 * 1000;

fn the_run_ends(seconds: u64, _stall: &str) -> ! {
    ENDED_AFTER_S.store(seconds, Relaxed);
    loop {
        std::thread::park();
    }
}

fn ended() -> Option<u64> {
    Some(ENDED_AFTER_S.load(Relaxed)).filter(|&s| s != u64::MAX)
}

fn wait(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn a_night_asleep(counts: bool) {
    super::on_hang(the_run_ends);
    super::start();
    std::thread::spawn(|| {
        loop {
            if PLAYS.load(Relaxed) {
                frame::pass_for_test(1);
            }
            wait(5);
        }
    });
    wait(500);
    PLAYS.store(false, Relaxed);
    wait(50);
    let looks = LOOKS.load(Relaxed);
    assert!(until(Duration::from_secs(60), || LOOKS.load(Relaxed) >= looks + 3), "the watch looks");
    assert_eq!(ended(), None);
    LEAPT_MS.fetch_add(NIGHT_MS, Relaxed);
    wait(700);
    if counts {
        let since = Instant::now();
        while ended().is_none() && since.elapsed() < Duration::from_secs(90) {
            wait(20);
        }
        assert!(ended().is_some_and(|s| s >= NIGHT_MS / 1000), "the night counts as a hang: {:?}", ended());
        return;
    }
    assert_eq!(ended(), None, "a PC that slept is no hang");
    PLAYS.store(true, Relaxed);
    wait(500);
    PLAYS.store(false, Relaxed);
    let since = Instant::now();
    let mut leapt_to = 0;
    while ended().is_none() && since.elapsed() < Duration::from_secs(90) {
        if super::COARSE_CLOCK_MS.load(Relaxed) >= leapt_to {
            LEAPT_MS.fetch_add(1000, Relaxed);
            leapt_to = super::read_clock_ms();
        }
        wait(20);
    }
    let hung = ended().expect("a game that begins no frame any more is still ended");
    println!("a game that hangs after a night asleep: ended once it stood {hung} s");
    assert!((30..200).contains(&hung), "{hung}");
}

#[test]
fn a_pc_that_slept_with_the_game_open_does_not_end_it() {
    const NAME: &str = "a_pc_that_slept_with_the_game_open_does_not_end_it";
    if is_the_child() {
        return a_night_asleep(super::stand::away_counts());
    }
    for counts in ["", "0"] {
        let output = a_process_for(module_path!(), NAME, false)
            .envs([("COROQ_HOST_DEVICE", "0"), ("COROQ_STALL_S", "1"), ("COROQ_HANG_S", "30"), ("COROQ_STALL_AWAY", counts)])
            .output()
            .expect("run the test in a process of its own");
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && said.contains("1 passed"), "COROQ_STALL_AWAY={counts:?}\n{said}");
        print!("{said}");
    }
}

#[test]
fn a_look_that_comes_seconds_late_is_time_away_unless_it_counts() {
    let mut looks = Looks::new(1_000, false);
    assert_eq!([1_100, 1_200, 6_199, 11_199, 11_299].map(|now| looks.away(now)), [None, None, None, Some(5_000), None]);
    assert_eq!(looks.away(11_299 + NIGHT_MS), Some(NIGHT_MS));
    assert_eq!(looks.away(11_000), None, "a clock that goes back is no time away");
    let mut looks = Looks::new(1_000, true);
    assert_eq!(looks.away(1_000 + NIGHT_MS), None);
}

pub(super) static LOOKS: AtomicU64 = AtomicU64::new(0);

struct Opened(windows_sys::Win32::Foundation::HANDLE, windows_sys::Win32::Foundation::HANDLE, Box<[usize; 4]>);

impl Opened {
    fn holding(file: &std::path::Path) -> Opened {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, GENERIC_READ, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{
            CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        };
        use windows_sys::Win32::System::Threading::CreateEventW;

        const BATCH_OPLOCK: u32 = 0x0009_0008;
        type Control = unsafe extern "system" fn(
            HANDLE,
            u32,
            *const std::ffi::c_void,
            u32,
            *mut std::ffi::c_void,
            u32,
            *mut u32,
            *mut usize,
        ) -> i32;
        let control = unsafe { crate::platform::proc_address("kernel32.dll", c"DeviceIoControl") }.expect("in every Windows");
        let control: Control = unsafe { std::mem::transmute(control) };
        let name: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let none: *mut std::ffi::c_void = std::ptr::null_mut();
        unsafe {
            let at = CreateFileW(name.as_ptr(), GENERIC_READ, share, none.cast(), OPEN_EXISTING, FILE_FLAG_OVERLAPPED, none);
            assert_ne!(at, INVALID_HANDLE_VALUE);
            let asked = CreateEventW(none.cast(), 1, 0, std::ptr::null());
            let mut over = Box::new([0usize, 0, 0, asked as usize]);
            let held = control(at, BATCH_OPLOCK, none, 0, none, 0, none.cast(), over.as_mut_ptr());
            assert_eq!((held, GetLastError()), (0, ERROR_IO_PENDING), "the file is held");
            Opened(at, asked, over)
        }
    }

    fn another_waits(&self, most: Duration) -> bool {
        unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(self.1, most.as_millis() as u32) == 0 }
    }

    fn let_go(self) {
        for handle in [self.0, self.1] {
            unsafe { windows_sys::Win32::Foundation::CloseHandle(handle) };
        }
        drop(self.2);
    }
}

fn until(most: Duration, there: impl Fn() -> bool) -> bool {
    let since = Instant::now();
    while !there() {
        if since.elapsed() >= most {
            return false;
        }
        wait(20);
    }
    true
}

fn stand_for(ms: u64) {
    for _ in 0..ms / 1000 {
        LEAPT_MS.fetch_add(1000, Relaxed);
        wait(250);
    }
}

fn a_file_that_stands(apart: bool) {
    static WALKED: AtomicBool = AtomicBool::new(false);
    const LONG: Duration = Duration::from_secs(60);
    let log = std::path::Path::new(&std::env::var_os("COROQ_DATA_DIR").expect("a folder")).join("stalls.log");
    std::fs::write(&log, "before\n").unwrap();
    super::set_stack_walker(|| {
        WALKED.store(true, Relaxed);
        "thread 1: here".to_owned()
    });
    super::start();
    assert_eq!(super::notes::apart(), apart);
    std::thread::spawn(|| {
        loop {
            if PLAYS.load(Relaxed) {
                frame::pass_for_test(1);
            }
            wait(5);
        }
    });
    wait(500);
    let file = Opened::holding(&log);
    PLAYS.store(false, Relaxed);
    wait(300);
    stand_for(6000);
    assert!(until(LONG, || super::last_report().contains("no frame begun for ")), "{}", super::last_report());
    assert!(file.another_waits(LONG), "its notes go to the file, which stands");
    wait(500);
    let looks = || LOOKS.load(Relaxed);
    let before = looks();
    if !apart {
        wait(1500);
        assert_eq!(looks(), before, "the watch stands with its file");
        file.let_go();
        return;
    }
    assert!(until(LONG, || looks() >= before + 3), "the watch goes on looking");
    stand_for(5000);
    assert!(until(LONG, || WALKED.load(Relaxed)), "the threads' stacks are read while the file still stands");
    assert_eq!(std::fs::metadata(&log).unwrap().len(), 7, "nothing written yet");
    file.let_go();
    let kept = || std::fs::read_to_string(&log).unwrap_or_default();
    assert!(until(LONG, || kept().contains("no frame begun for ") && kept().contains("thread 1: here")), "{}", kept());
    PLAYS.store(true, Relaxed);
    assert!(until(LONG, || kept().contains("frames resumed")), "{}", kept());
}

#[test]
fn a_disk_that_stands_does_not_blind_the_watch() {
    const NAME: &str = "a_disk_that_stands_does_not_blind_the_watch";
    if is_the_child() {
        return a_file_that_stands(!std::env::var("COROQ_STALL_NOTES_APART").is_ok_and(|v| v == "0"));
    }
    let folder = std::env::temp_dir().join(format!("coroq-stall-notes-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for asked in ["1", "0"] {
        let output = a_process_for(module_path!(), NAME, false)
            .envs([("COROQ_HOST_DEVICE", "0"), ("COROQ_HANG_S", "0"), ("COROQ_STALL_NOTES_APART", asked)])
            .env("COROQ_DATA_DIR", &folder)
            .output()
            .expect("run the test in a process of its own");
        let said = String::from_utf8_lossy(&output.stdout);
        let wrong = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success() && said.contains("1 passed"), "COROQ_STALL_NOTES_APART={asked}\n{said}\n{wrong}");
    }
    let _ = std::fs::remove_dir_all(&folder);
}
