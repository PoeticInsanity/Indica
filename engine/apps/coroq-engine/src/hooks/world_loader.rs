// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering::Acquire};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use coroq_hle::diag::turns::Turns;
use coroq_hle::platform::processors::fast;
use windows_sys::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, GetLastError, HANDLE, SetLastError};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread, GetThreadPriority, SetThreadPriority};

use super::title_has;

mod rounds;

use rounds::{LATE, Loader, ROOM_FROM, Seat};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_WORLD_LOADER_PRIORITY";
const ROUND: usize = 0x1B_2B00;
const ROUND_ENTRY: [u8; 5] = [0x56, 0x48, 0x83, 0xEC, 0x20];
const REST: usize = 0x221_9570;
const REST_ENTRY: [u8; 9] = [0x48, 0x83, 0xEC, 0x28, 0xBA, 0xFF, 0xFF, 0xFF, 0xFF];
const KNOWN: [(usize, &[u8]); 4] = [
    (ROUND, &ROUND_ENTRY),
    (REST, &REST_ENTRY),
    (0x259_324F, &[0xE8, 0xAC, 0xF8, 0xC1, 0xFD]),
    (0x259_33D5, &[0xE8, 0x96, 0x61, 0xC8, 0xFF]),
];

static ROUND_BODY: AtomicUsize = AtomicUsize::new(0);
static REST_BODY: AtomicUsize = AtomicUsize::new(0);
static SEATS: OnceLock<Vec<Seat>> = OnceLock::new();
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

struct Running {
    thread: usize,
    loader: Loader,
}

impl Running {
    fn here(now: Instant, seat: Seat) -> Running {
        let mut thread: HANDLE = std::ptr::null_mut();
        let own = unsafe {
            let process = GetCurrentProcess();
            DuplicateHandle(process, GetCurrentThread(), process, &mut thread, 0, 0, DUPLICATE_SAME_ACCESS);
            GetThreadPriority(GetCurrentThread())
        };
        Running { thread: thread as usize, loader: Loader::new(own, now, seat) }
    }

    fn give(&self, priority: Option<i32>) {
        if let Some(priority) = priority
            && self.thread != 0
        {
            unsafe { SetThreadPriority(self.thread as HANDLE, priority) };
        }
    }
}

pub(in crate::hooks) fn kept_on_time() -> bool {
    SEATS.get().is_some_and(|seats| Seat::in_turn(seats, None) != Seat::AsAsked)
}

fn seat() -> Seat {
    static TURNS: Turns = Turns::of(SWITCH);
    Seat::in_turn(SEATS.get().map_or(&[], Vec::as_slice), TURNS.turn())
}

fn error_kept<T>(does: impl FnOnce() -> T) -> T {
    let error = unsafe { GetLastError() };
    let done = does();
    unsafe { SetLastError(error) };
    done
}

fn with_running(does: impl FnOnce(&mut Running, Instant)) {
    if let Some(running) = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        does(running, Instant::now());
    }
}

extern "system" fn round() {
    let original: extern "system" fn() = unsafe { std::mem::transmute(ROUND_BODY.load(Acquire)) };
    error_kept(|| {
        let (now, seat) = (Instant::now(), seat());
        let line = {
            let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
            let running = running.get_or_insert_with(|| Running::here(now, seat));
            let (priority, line) = running.loader.round(now, seat);
            running.give(priority);
            line
        };
        if let Some(line) = line {
            tracing::info!("{line} ({SWITCH})");
        }
    });
    original();
}

extern "system" fn rest(signal: usize) -> usize {
    let original: extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(REST_BODY.load(Acquire)) };
    error_kept(|| {
        with_running(|running, now| {
            let priority = running.loader.rests(now);
            running.give(priority);
        });
    });
    let done = original(signal);
    with_running(|running, now| running.loader.wakes(now));
    done
}

pub(in crate::hooks) fn picture() {
    if SEATS.get().is_none_or(|seats| seats[..] == [Seat::AsAsked]) {
        return;
    }
    let Ok(mut running) = RUNNING.try_lock() else { return };
    if let Some(running) = running.as_mut() {
        error_kept(|| {
            let priority = running.loader.picture(Instant::now(), seat());
            running.give(priority);
        });
    }
}

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &KNOWN)? };
    let sites = [
        (ROUND, &ROUND_ENTRY[..], round as *const () as usize, &ROUND_BODY),
        (REST, &REST_ENTRY[..], rest as *const () as usize, &REST_BODY),
    ];
    for (rva, entry, hook, original) in sites {
        unsafe { coroq_loader::detour(base + rva, entry, &[], hook, original) }.map_err(|e| format!("title+{rva:#x}: {e}"))?;
    }
    Ok(())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    let (asked, fast) = (std::env::var(SWITCH).unwrap_or_default(), fast());
    let seats = Seat::all_of(&asked, fast).unwrap_or_else(|| {
        tracing::warn!("world loader: {SWITCH}={asked} is none of -1, 0, 1, 2 and late, nor a list of them: as if it were unset");
        Seat::all_of("", fast).unwrap_or_default()
    });
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("world loader: no site for this build: its rounds are not told and its priority is the title's ({SWITCH})");
        return;
    }
    match unsafe { place(base) } {
        Ok(()) => {
            tracing::info!(
                ?seats,
                fast,
                "world loader: the rounds of the title's thread that brings the world in are told every ten seconds; its \
                 priority ({SWITCH}: late, 0 from the moment a round has lasted {} ms until it has nothing left to do; -1, as \
                 the title asks; 0 to 2; or a list of them for COROQ_TURNS; unset, late where the fast cores have fewer than \
                 {ROOM_FROM} logical processors, else -1)",
                LATE.as_millis()
            );
            let _ = SEATS.set(seats);
        }
        Err(why) => tracing::warn!("world loader: {why}: its rounds are not told and its priority is the title's ({SWITCH})"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image::{self, assert_aims, assert_holds, with_pages, write};
    use super::*;

    const WENT_ROUND: usize = 0x259_4000;

    fn a_title() -> usize {
        let pages = [ROUND, REST, KNOWN[2].0, WENT_ROUND].map(|rva| rva & !0xFFF).map(|page| page..page + 0x1000);
        let base = with_pages(WENT_ROUND + 0x1000, &pages);
        KNOWN.into_iter().for_each(|(rva, bytes)| write(base + rva, bytes));
        let count_one = (WENT_ROUND as i32 - ROUND as i32 - 11).to_le_bytes();
        write(base + ROUND + 5, &[&[0xFF, 0x05][..], &count_one, &[0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3]].concat());
        write(base + REST + 9, &[0x48, 0x8D, 0x41, 0x01, 0x48, 0x83, 0xC4, 0x28, 0xC3]);
        base
    }

    #[test]
    fn the_title_is_as_it_was_read() {
        assert_eq!(title_image::BUILD, IMAGE);
        KNOWN.into_iter().for_each(|(rva, bytes)| assert_holds(rva, bytes));
        assert_aims(&[(ROUND, 0x259_3250, 0), (REST, 0x259_33D6, 0), (0x259_2C50, 0x259_2C41, 0)]);
        let stays_unless_told_to_end = [0x41, 0x8A, 0x45, 0x10, 0x84, 0xC0];
        assert_holds(0x259_33DA, &stays_unless_told_to_end);
    }

    #[test]
    fn the_thread_that_goes_round_is_raised_from_another_one_while_it_is_late_and_rests_at_its_own_priority() {
        let base = a_title();
        unsafe { place(base) }.expect("a title that is as it was read");
        assert!(!kept_on_time(), "nothing is asked for yet");
        SEATS.set(vec![Seat::WhileLate]).expect("asked once");
        assert!(kept_on_time());
        picture();
        let round: extern "system" fn() = unsafe { std::mem::transmute(base + ROUND) };
        let rest: extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(base + REST) };
        std::thread::spawn(move || {
            let mine = || unsafe { GetThreadPriority(GetCurrentThread()) };
            let elsewhere = || std::thread::spawn(picture).join().unwrap();
            assert_ne!(unsafe { SetThreadPriority(GetCurrentThread(), -1) }, 0);
            assert_eq!(rest(1), 2, "before its first round");
            for _ in 0..2 {
                round();
                assert_eq!(rest(41), 42);
                assert_eq!(mine(), -1);
                std::thread::sleep(LATE * 2);
                let held = RUNNING.lock().unwrap();
                elsewhere();
                assert_eq!(mine(), -1, "a picture never waits for it");
                drop(held);
                elsewhere();
                assert_eq!(mine(), 0);
                round();
                assert_eq!(mine(), 0, "there may be more to do");
                unsafe { SetLastError(1234) };
                rest(0);
                assert_eq!(unsafe { GetLastError() }, 1234);
                assert_eq!(mine(), -1);
            }
        })
        .join()
        .unwrap();
        assert_eq!(unsafe { ((base + WENT_ROUND) as *const u32).read_volatile() }, 4, "the title's own code ran");
    }
}
