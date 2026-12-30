// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_hle::settings::levels::WATER_SCREEN_REFLECTIONS;

use super::{Cell, instead_of, title_has};

const SURFACES: (usize, [u8; 19]) = (
    0x359_2844,
    [
        0xB9, 0x01, 0x00, 0x00, 0x00, 0x48, 0x85, 0xFF, 0xC4, 0xE2, 0x41, 0xF7, 0xC9, 0x0F, 0x95, 0xC0, 0xF6, 0xC1, 0x05,
    ],
);
const LOADED: usize = 5;
const LOAD_AT_RAX: [u8; 2] = [0x8B, 0x08];
const EVERY_SURFACE: u32 = 1;
const ALL_BUT_WATER: u32 = 4;

static SEEN: Cell = Cell::of(EVERY_SURFACE);

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    let (at, code) = SURFACES;
    unsafe {
        title_has(base, &[(at, &code)])?;
        instead_of(base + at, &code[..LOADED], &[(&LOAD_AT_RAX, SEEN.at())])
    }
}

pub(super) fn applied(_: usize) {
    SEEN.put(if WATER_SCREEN_REFLECTIONS.level() == Some(0) { ALL_BUT_WATER } else { EVERY_SURFACE });
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image;
    use super::*;

    const END: usize = 0x359_287C;
    const WEIGHT: usize = 0xAB4_B8BC;
    const ONE: usize = 0x5FC_6ED8;

    #[test]
    fn only_water_loses_the_part_of_its_reflections_taken_from_the_screen() {
        let Some(base) = title_image::with_code(&[(SURFACES.0, END - SURFACES.0)], &[WEIGHT, ONE]) else { return };
        let before = [0x57, 0x89, 0xCF];
        title_image::write(base + SURFACES.0 - before.len(), &before);
        title_image::write(base + END, &[0x0F, 0xB6, 0xC0, 0x5F, 0xC3]);
        title_image::write(base + ONE, &1.0f32.to_le_bytes());
        let with_the_screen: extern "system" fn(u32) -> u32 = unsafe { std::mem::transmute(base + SURFACES.0 - before.len()) };
        let all = || {
            [0.0f32, 1.0].map(|weight| {
                title_image::write(base + WEIGHT, &weight.to_le_bytes());
                [0, 1, 2].map(|surface| with_the_screen(surface))
            })
        };
        const TITLE: [[u32; 3]; 2] = [[0, 0, 1], [1, 0, 1]];
        assert_eq!(all(), TITLE, "the title's own");
        unsafe { place(base) }.expect("the title's own code");
        assert_eq!(all(), TITLE, "nothing chosen");
        for (chosen, seen) in [(Some(0.0), [[0, 0, 0], [1, 0, 0]]), (Some(1.0), TITLE), (None, TITLE)] {
            WATER_SCREEN_REFLECTIONS.take(chosen);
            applied(base);
            assert_eq!(all(), seen, "{chosen:?}");
        }
        assert!(unsafe { place(base) }.is_err(), "placed once");
    }
}
