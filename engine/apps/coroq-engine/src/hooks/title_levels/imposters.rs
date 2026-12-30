// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use coroq_hle::settings::levels::IMPOSTER_DETAIL;

use super::title_has;

const SET: (usize, [u8; 49]) = (
    0x5EB_78D0,
    [
        0x83, 0xF9, 0x03, 0x77, 0x2B, 0x89, 0xC8, 0x4C, 0x8D, 0x05, 0x32, 0x28, 0x2A, 0x00, 0x48, 0x8D, 0x15, 0x0B, 0xF6, 0x10,
        0x00, 0xC4, 0xC1, 0x7A, 0x10, 0x04, 0x80, 0xC5, 0xFA, 0x10, 0x0C, 0x82, 0xC5, 0xFA, 0x11, 0x05, 0x50, 0xED, 0x7B, 0x01,
        0xC5, 0xFA, 0x11, 0x0D, 0x34, 0x58, 0xA0, 0x00, 0xC3,
    ],
);
const FARTHER: usize = 0x767_6648;
const ONE_STEP: f32 = 1.0;

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &[(SET.0, &SET.1)]) }
}

pub(super) fn applied(base: usize) {
    if IMPOSTER_DETAIL.level() == Some(0) {
        unsafe { &*((base + FARTHER) as *const AtomicU32) }.store(ONE_STEP.to_bits(), Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image;
    use super::*;

    #[test]
    fn low_is_one_step_coarser_than_medium_and_the_others_stay_the_titles() {
        title_image::assert_aims(&[(FARTHER, SET.0 + 36, 0)]);
        let Some((base, _turn)) = title_image::mapped_without_running() else { return };
        unsafe { place(base) }.expect("the title's own code");
        let set: extern "system" fn(u32) = unsafe { std::mem::transmute(base + SET.0) };
        let farther = |level: u32, chosen: Option<f64>| {
            IMPOSTER_DETAIL.take(chosen);
            set(level);
            applied(base);
            unsafe { ((base + FARTHER) as *const f32).read_volatile() }
        };
        assert_eq!([0, 1, 2, 3].map(|level| farther(level, None)), [0.0, 0.0, -1.0, -1.0], "the title's own");
        assert_eq!([0, 1, 2, 3].map(|level| farther(level, Some(f64::from(level)))), [1.0, 0.0, -1.0, -1.0]);
        assert_eq!(farther(1, None), 0.0, "and back");
    }
}
