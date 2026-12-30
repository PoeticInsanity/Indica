// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

use coroq_hle::settings::levels::DECAL_DISTANCE;

use super::{Cell, instead_of, title_has};

const FARTHER_FROM_HIGH: (usize, [u8; 17]) = (
    0x177_63AC,
    [0x83, 0x3D, 0xC9, 0x88, 0xD2, 0x08, 0x02, 0x7C, 0x08, 0xC5, 0xF2, 0x59, 0x0D, 0x03, 0x39, 0x9E, 0x04],
);
const TESTED: usize = 7;
const LEVEL: usize = 0xA49_EC7C;
const TIMES_AT_RAX: [u8; 4] = [0xC5, 0xF2, 0x59, 0x08];
const DISTANCES: [f32; 4] = [0.6, 1.0, 1.5, 2.25];

static FARTHER: Cell = Cell::holding(1.0);

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    let (at, code) = FARTHER_FROM_HIGH;
    unsafe {
        title_has(base, &[(at, &code)])?;
        instead_of(base + at + TESTED, &code[TESTED..], &[(&TIMES_AT_RAX, FARTHER.at())])
    }
}

fn titles(level: i32) -> f32 {
    if level >= 2 { 1.5 } else { 1.0 }
}

pub(super) fn applied(base: usize) {
    let own = || titles(unsafe { &*((base + LEVEL) as *const AtomicI32) }.load(Relaxed));
    FARTHER.set(DECAL_DISTANCE.level().map_or_else(own, |level| DISTANCES[level]));
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image;
    use super::*;

    const HALF_AS_FAR_AGAIN: usize = 0x615_9CC0;

    #[test]
    fn each_level_has_its_own_distance_and_the_titles_two_stay_those_of_medium_and_high() {
        title_image::assert_aims(&[(LEVEL, FARTHER_FROM_HIGH.0 + 2, 1), (HALF_AS_FAR_AGAIN, FARTHER_FROM_HIGH.0 + 13, 0)]);
        title_image::assert_holds(HALF_AS_FAR_AGAIN, &1.5f32.to_le_bytes());
        let (at, len) = (FARTHER_FROM_HIGH.0, FARTHER_FROM_HIGH.1.len());
        let Some(base) = title_image::with_code(&[(at, len)], &[LEVEL, HALF_AS_FAR_AGAIN]) else { return };
        title_image::write(base + at - 3, &[0x0F, 0x28, 0xC8]);
        title_image::write(base + at + len, &[0x0F, 0x28, 0xC1, 0xC3]);
        title_image::write(base + HALF_AS_FAR_AGAIN, &1.5f32.to_le_bytes());
        let as_far: extern "system" fn(f32) -> f32 = unsafe { std::mem::transmute(base + at - 3) };
        let given = |level: i32, chosen: Option<f64>| {
            title_image::write(base + LEVEL, &level.to_le_bytes());
            DECAL_DISTANCE.take(chosen);
            applied(base);
            as_far(40.3).to_bits()
        };
        let title = [0, 1, 2, 3].map(|level| given(level, None));
        assert_eq!(title.map(f32::from_bits), [40.3, 40.3, 40.3 * 1.5, 40.3 * 1.5]);
        unsafe { place(base) }.expect("the title's own code");
        assert_eq!([0, 1, 2, 3].map(|level| given(level, None)), title, "nothing chosen: to the bit");
        let ours = [0, 1, 2, 3].map(|level| given(level, Some(f64::from(level))));
        assert_eq!(ours.map(f32::from_bits), DISTANCES.map(|farther| 40.3 * farther));
        assert_eq!([ours[1], ours[2]], [title[1], title[2]]);
        assert!(DISTANCES.is_sorted_by(|low, high| low < high));
        given(2, None);
        assert!(unsafe { place(base) }.is_err(), "placed once");
    }
}
