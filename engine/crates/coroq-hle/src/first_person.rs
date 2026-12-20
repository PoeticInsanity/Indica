// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const FIRST_PERSON: u32 = 2;

pub const FIELDS_OF_VIEW: [u32; 12] = [0, 70, 75, 80, 85, 90, 95, 100, 105, 110, 115, 120];

static ON: AtomicBool = AtomicBool::new(false);
static HOOKED: AtomicBool = AtomicBool::new(false);
static FOV: AtomicU32 = AtomicU32::new(0);
static HELD: AtomicBool = AtomicBool::new(false);
static SAVED: AtomicU32 = AtomicU32::new(0);

pub fn set_hooked() {
    HOOKED.store(true, Ordering::Release);
}

pub fn hooked() -> bool {
    HOOKED.load(Ordering::Acquire)
}

pub fn set(on: bool) {
    if ON.swap(on, Ordering::AcqRel) != on {
        tracing::info!(on, "first-person view");
    }
}

pub fn on() -> bool {
    ON.load(Ordering::Acquire)
}

pub fn set_fov(degrees: u32) {
    let degrees = if FIELDS_OF_VIEW.contains(&degrees) { degrees } else { 0 };
    if FOV.swap(degrees, Ordering::AcqRel) != degrees {
        tracing::info!(degrees, "first-person view: the field of view (0: the game's)");
    }
}

pub fn fov_setting() -> u32 {
    FOV.load(Ordering::Acquire)
}

pub fn fov() -> Option<f32> {
    match FOV.load(Ordering::Acquire) {
        0 => None,
        degrees => Some(degrees as f32),
    }
}

pub unsafe fn selecting(mode: *mut u32) {
    let now = unsafe { mode.read_unaligned() };
    if on() {
        if now != FIRST_PERSON {
            if !HELD.swap(true, Ordering::Relaxed) {
                SAVED.store(now, Ordering::Relaxed);
            }
            unsafe { mode.write_unaligned(FIRST_PERSON) };
        }
    } else if HELD.swap(false, Ordering::Relaxed) {
        unsafe { mode.write_unaligned(SAVED.load(Ordering::Relaxed)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_first_person_and_gives_the_titles_mode_back() {
        let mut mode = 1u32;
        let mut select = || unsafe {
            selecting(&mut mode);
            mode
        };
        assert_eq!(select(), 1);
        set(true);
        assert_eq!(select(), FIRST_PERSON);
        assert_eq!(select(), FIRST_PERSON);
        set(false);
        assert_eq!(select(), 1);
        assert_eq!(select(), 1);
    }

    #[test]
    fn only_offered_fields_of_view_are_taken() {
        set_fov(95);
        assert_eq!(fov(), Some(95.0));
        set_fov(93);
        assert_eq!(fov(), None);
        set_fov(0);
        assert_eq!(fov_setting(), 0);
    }
}
