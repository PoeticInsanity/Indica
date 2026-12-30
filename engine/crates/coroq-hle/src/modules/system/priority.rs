// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};

use windows_sys::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetPriorityClass, GetProcessPriorityBoost, NORMAL_PRIORITY_CLASS,
    SetPriorityClass, SetProcessPriorityBoost,
};

pub const SWITCH: &str = "COROQ_PROCESS_PRIORITY";
const WAKE_BOOST: &str = "COROQ_PRIORITY_BOOST";

pub const WORDS: [&str; 2] = ["normal", "above_normal"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Priority {
    #[default]
    Normal,
    AboveNormal,
}

impl Priority {
    pub const ALL: [Priority; 2] = [Priority::Normal, Priority::AboveNormal];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn word(self) -> &'static str {
        WORDS[self.index()]
    }

    pub fn of_word(word: &str) -> Option<Priority> {
        Priority::ALL.into_iter().find(|p| p.word().eq_ignore_ascii_case(word.trim()))
    }

    fn class(self) -> u32 {
        match self {
            Priority::Normal => NORMAL_PRIORITY_CLASS,
            Priority::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
        }
    }
}

fn forced_of(value: Option<&str>) -> Option<Priority> {
    value.and_then(Priority::of_word)
}

pub fn forced() -> Option<Priority> {
    static FORCED: OnceLock<Option<Priority>> = OnceLock::new();
    *FORCED.get_or_init(|| {
        let value = std::env::var(SWITCH).ok().filter(|v| !v.trim().is_empty());
        let forced = forced_of(value.as_deref());
        if let (Some(v), None) = (&value, forced) {
            tracing::warn!("process priority: {SWITCH}={v} is neither normal nor above_normal; the file's choice is used");
        }
        forced
    })
}

static SETTING: AtomicU8 = AtomicU8::new(0);

pub fn setting() -> Priority {
    match SETTING.load(Relaxed) {
        2 => Priority::AboveNormal,
        _ => Priority::Normal,
    }
}

fn wanted(forced: Option<Priority>, file: Option<Priority>) -> Option<(Priority, &'static str)> {
    match (forced, file) {
        (Some(p), _) => Some((p, SWITCH)),
        (None, Some(p)) => Some((p, "graphics.json process_priority")),
        (None, None) => None,
    }
}

pub fn start(file: Option<Priority>) {
    if let Some(p) = file {
        SETTING.store(p.index() as u8 + 1, Relaxed);
    }
    match wanted(forced(), file) {
        Some((p, by)) => {
            give(p, by);
        }
        None => tracing::info!("process priority: as Windows started the game (no process_priority in graphics.json)"),
    }
}

pub fn set(p: Priority) {
    SETTING.store(p.index() as u8 + 1, Relaxed);
    if let Some(fixed) = forced() {
        tracing::info!(asked = p.word(), kept = fixed.word(), "process priority: {SWITCH} fixes the class; the file's choice waits");
        return;
    }
    give(p, "graphics.json process_priority");
}

static AS_STARTED: AtomicBool = AtomicBool::new(false);

pub fn keep_as_started() {
    AS_STARTED.store(true, Relaxed);
}

fn class_now() -> u32 {
    unsafe { GetPriorityClass(GetCurrentProcess()) }
}

fn wake_boost_off() -> Option<bool> {
    let mut off = 0;
    (unsafe { GetProcessPriorityBoost(GetCurrentProcess(), &mut off) } != 0).then_some(off != 0)
}

fn settle_wake_boost(p: Priority, asked: bool) {
    let off = p == Priority::AboveNormal;
    if asked || wake_boost_off() == Some(off) {
        return;
    }
    let done = unsafe { SetProcessPriorityBoost(GetCurrentProcess(), off.into()) } != 0;
    tracing::info!(
        off,
        done,
        "process priority: what Windows adds to a thread that wakes is off while the game is above normal, as the title \
         asks: with both, the threads of the picture would rise to the rank of those that make the sound \
         ({WAKE_BOOST}=keep: never off)"
    );
}

fn give(p: Priority, by: &str) -> bool {
    if cfg!(test) {
        return true;
    }
    if AS_STARTED.load(Relaxed) {
        tracing::info!("process priority: as Windows started this run, not {} ({by}): it stays behind the PC's other programs", p.word());
        return true;
    }
    let boost_asked = std::env::var_os(WAKE_BOOST).is_some();
    if class_now() == p.class() {
        tracing::info!("process priority: {} ({by}), as it already was", p.word());
        settle_wake_boost(p, boost_asked);
        return true;
    }
    let taken = unsafe { SetPriorityClass(GetCurrentProcess(), p.class()) } != 0;
    if taken {
        tracing::info!("process priority: {} ({by})", p.word());
        settle_wake_boost(p, boost_asked);
    } else {
        tracing::warn!("process priority: Windows refused {} ({by}): {}", p.word(), std::io::Error::last_os_error());
    }
    taken
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, GetCurrentThread, INFINITE, SetEvent, SetThreadPriority, THREAD_PRIORITY_HIGHEST, WaitForSingleObject,
    };

    use super::{Priority, class_now, give, settle_wake_boost, wake_boost_off};

    const WAKES: usize = 31;

    #[repr(C)]
    #[derive(Default)]
    struct Basic {
        status: i32,
        block: usize,
        ids: [usize; 2],
        processors: usize,
        now: i32,
        asked: i32,
    }

    fn rank_now() -> i32 {
        type Query = unsafe extern "system" fn(HANDLE, u32, *mut Basic, u32, *mut u32) -> i32;
        let query = crate::host::function("ntdll.dll", "NtQueryInformationThread").expect("every Windows has it");
        let query = unsafe { std::mem::transmute::<usize, Query>(query) };
        let mut told = Basic::default();
        let size = size_of::<Basic>() as u32;
        assert_eq!(unsafe { query(GetCurrentThread(), 0, &mut told, size, std::ptr::null_mut()) }, 0);
        told.now
    }

    fn usual_rank_of_a_recorder_that_wakes() -> i32 {
        let work = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) } as usize;
        let (tell, told) = mpsc::channel();
        let recorder = std::thread::spawn(move || {
            assert_ne!(unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) }, 0);
            for _ in 0..WAKES {
                unsafe { WaitForSingleObject(work as HANDLE, INFINITE) };
                tell.send(rank_now()).unwrap();
            }
        });
        let mut ranks: Vec<i32> = (0..WAKES)
            .map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(1));
                assert_ne!(unsafe { SetEvent(work as HANDLE) }, 0);
                told.recv().unwrap()
            })
            .collect();
        recorder.join().unwrap();
        unsafe { CloseHandle(work as HANDLE) };
        ranks.sort_unstable();
        ranks[WAKES / 2]
    }

    #[test]
    fn a_thread_that_wakes_keeps_its_own_rank_while_the_game_is_above_normal() {
        let before = wake_boost_off().expect("Windows tells it");
        settle_wake_boost(Priority::Normal, false);
        assert_eq!(wake_boost_off(), Some(false));
        let normal = usual_rank_of_a_recorder_that_wakes();
        settle_wake_boost(Priority::AboveNormal, true);
        assert_eq!(wake_boost_off(), Some(false), "a value of the switch leaves it to the title's calls");
        settle_wake_boost(Priority::AboveNormal, false);
        assert_eq!(wake_boost_off(), Some(true));
        let above = usual_rank_of_a_recorder_that_wakes();
        settle_wake_boost(if before { Priority::AboveNormal } else { Priority::Normal }, false);
        assert_eq!(wake_boost_off(), Some(before));
        assert!(above < normal, "{above}, and {normal} with what Windows adds");
    }

    #[test]
    fn a_test_keeps_the_priority_it_was_started_with() {
        let started = class_now();
        assert!(Priority::ALL.into_iter().all(|p| give(p, "a test")));
        assert_eq!(class_now(), started);
    }
}
