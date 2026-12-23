// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, SetLastError};
use windows_sys::Win32::System::ProcessStatus::{K32GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows_sys::Win32::System::Threading::CreateMutexW;

use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const PROGRAMS_AT_ONCE: usize = 6;
const LEFT_TO_THE_PC: u64 = 10 << 30;
const PATIENCE: Duration = Duration::from_secs(20);
const LOOKED_AT_EVERY: Duration = Duration::from_millis(20);
const HAS_ITS_TURN: &str = "COROQ_TEST_HAS_ITS_TURN";

pub(super) fn wait_for_the_software_card() {
    if std::env::var_os(HAS_ITS_TURN).is_some() {
        return;
    }
    std::mem::forget(Place::among("coroq-tests-software-card", PROGRAMS_AT_ONCE));
    let began = Instant::now();
    while left_to_the_pc() < LEFT_TO_THE_PC && began.elapsed() < PATIENCE {
        std::thread::sleep(LOOKED_AT_EVERY);
    }
    unsafe { std::env::set_var(HAS_ITS_TURN, "1") };
}

fn left_to_the_pc() -> u64 {
    let mut pc = PERFORMANCE_INFORMATION::default();
    assert_ne!(unsafe { K32GetPerformanceInfo(&mut pc, size_of::<PERFORMANCE_INFORMATION>() as u32) }, 0);
    (pc.CommitLimit.saturating_sub(pc.CommitTotal) * pc.PageSize) as u64
}

struct Place(HANDLE);

impl Place {
    fn taken(name: &str, n: usize) -> Option<Place> {
        let name: Vec<u16> = format!("Local\\{name}-{n}\0").encode_utf16().collect();
        unsafe { SetLastError(0) };
        let place = Place(unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) });
        let new = unsafe { GetLastError() } != ERROR_ALREADY_EXISTS;
        assert!(!place.0.is_null());
        new.then_some(place)
    }

    fn among(name: &str, places: usize) -> Place {
        loop {
            match (0..places).find_map(|n| Place::taken(name, n)) {
                Some(place) => return place,
                None => std::thread::sleep(LOOKED_AT_EVERY),
            }
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

#[test]
fn a_place_is_taken_until_it_is_left() {
    let name = format!("coroq-places-of-{}", std::process::id());
    let mut held: Vec<Place> = (0..3).map(|_| Place::among(&name, 3)).collect();
    assert!((0..3).all(|n| Place::taken(&name, n).is_none()));
    held.remove(1);
    let left: Vec<bool> = (0..3).map(|n| Place::taken(&name, n).is_some()).collect();
    assert_eq!(left, [false, true, false]);
}

#[test]
fn a_program_keeps_its_place_after_the_thread_that_took_it() {
    let name = format!("coroq-place-of-a-thread-of-{}", std::process::id());
    std::thread::scope(|threads| {
        threads.spawn(|| std::mem::forget(Place::among(&name, 1)));
    });
    assert!(Place::taken(&name, 0).is_none());
}

#[test]
fn a_program_that_ends_leaves_its_place() {
    let name = "coroq-place-of-a-program-that-ends";
    if is_the_child() {
        return std::mem::forget(Place::among(name, 1));
    }
    in_a_process_of_its_own(module_path!(), "a_program_that_ends_leaves_its_place", false);
    drop(Place::among(name, 1));
}
