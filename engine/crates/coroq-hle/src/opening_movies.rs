// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static SHOWN: AtomicBool = AtomicBool::new(false);
static DOWN: AtomicBool = AtomicBool::new(false);
static PRESSES: AtomicU32 = AtomicU32::new(0);

pub fn show() {
    SHOWN.store(true, Ordering::Release);
}

pub fn shown() -> bool {
    SHOWN.load(Ordering::Acquire)
}

pub fn behind_the_launch_window() -> bool {
    coroq_gpu::presentation::window::opening_movie_waits()
}

pub fn presses() -> u32 {
    PRESSES.load(Ordering::Acquire)
}

pub(crate) fn note(down: bool) {
    if !DOWN.swap(down, Ordering::AcqRel) && down {
        PRESSES.fetch_add(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_held_counts_once() {
        let before = presses();
        for down in [false, true, true, true, false, false, true] {
            note(down);
        }
        assert_eq!(presses().wrapping_sub(before), 2);
        note(false);
    }
}
