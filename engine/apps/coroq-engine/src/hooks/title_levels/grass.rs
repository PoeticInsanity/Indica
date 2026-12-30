// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_hle::settings::levels::GRASS_DISTANCE;

use super::{Cell, instead_of, title_has};

const WRITTEN: (usize, [u8; 8]) = (0x3E5_7A55, [0xC5, 0xFA, 0x11, 0x05, 0xB3, 0x66, 0x30, 0x06]);
const DISTANCE: usize = 0xA15_E110;
const TIMES_AT_RAX: [u8; 4] = [0xC5, 0xFA, 0x59, 0x00];
const WRITE_AT_RAX: [u8; 4] = [0xC5, 0xFA, 0x11, 0x00];

static FARTHER: Cell = Cell::holding(1.0);

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    let (at, code) = WRITTEN;
    unsafe {
        title_has(base, &[(at, &code)])?;
        instead_of(base + at, &code, &[(&TIMES_AT_RAX, FARTHER.at()), (&WRITE_AT_RAX, base + DISTANCE)])
    }
}

pub(super) fn applied(_: usize) {
    FARTHER.set(GRASS_DISTANCE.value().unwrap_or(1.0));
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image;
    use super::*;

    #[test]
    fn the_title_keeps_the_grass_as_far_as_the_choice_says() {
        title_image::assert_aims(&[(DISTANCE, WRITTEN.0 + 4, 0)]);
        let Some(base) = title_image::with_code(&[(WRITTEN.0, WRITTEN.1.len())], &[DISTANCE]) else { return };
        title_image::write(base + WRITTEN.0 + WRITTEN.1.len(), &[0xC3]);
        let write: extern "system" fn(f32) = unsafe { std::mem::transmute(base + WRITTEN.0) };
        let written = |own: f32| {
            write(own);
            unsafe { ((base + DISTANCE) as *const f32).read_volatile() }
        };
        assert_eq!(written(0.8), 0.8);
        unsafe { place(base) }.expect("the title's own code");
        assert_eq!(written(0.7).to_bits(), 0.7f32.to_bits(), "nothing chosen: to the bit");
        for farther in [0.5, 1.0, 2.0] {
            GRASS_DISTANCE.take(Some(f64::from(farther)));
            applied(base);
            assert_eq!(written(0.8), 0.8 * farther);
        }
        GRASS_DISTANCE.take(None);
        applied(base);
        assert_eq!(written(0.8).to_bits(), 0.8f32.to_bits(), "and back");
        assert!(unsafe { place(base) }.is_err(), "placed once");
    }
}
