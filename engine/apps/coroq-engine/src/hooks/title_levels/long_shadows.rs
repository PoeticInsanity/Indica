// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_hle::settings::levels::LONG_SHADOWS;

use super::{Cell, instead_of, title_has};

const LOWEST_LIGHT: (usize, [u8; 8]) = (0x49_9B31, [0xC5, 0xFA, 0x10, 0x0D, 0xEB, 0x06, 0xCC, 0x05]);
const LOAD_AT_RAX: [u8; 4] = [0xC5, 0xFA, 0x10, 0x08];
const LOWEST_SHADOW: (usize, [u8; 9]) = (0x146_DAFE, [0xC4, 0xE2, 0x79, 0x18, 0x15, 0x0D, 0xF7, 0xCE, 0x04]);
const SPREAD_AT_RAX: [u8; 5] = [0xC4, 0xE2, 0x79, 0x18, 0x10];
const TITLE: f32 = 0.15;
const LOWER: f32 = 0.05;

static LIGHT: Cell = Cell::holding(TITLE);
static SHADOW: Cell = Cell::holding(-TITLE);

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    let ((light, held), (shadow, spread)) = (LOWEST_LIGHT, LOWEST_SHADOW);
    unsafe {
        title_has(base, &[(light, &held), (shadow, &spread)])?;
        instead_of(base + light, &held, &[(&LOAD_AT_RAX, LIGHT.at())])?;
        instead_of(base + shadow, &spread, &[(&SPREAD_AT_RAX, SHADOW.at())])
    }
}

pub(super) fn applied(_: usize) {
    let lowest = if LONG_SHADOWS.level() == Some(1) { LOWER } else { TITLE };
    LIGHT.set(lowest);
    SHADOW.set(-lowest);
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image;
    use super::*;

    const HELD: usize = 0x615_A224;
    const SPREAD: usize = 0x615_D214;

    #[test]
    fn the_sun_goes_lower_only_once_long_shadows_are_chosen() {
        title_image::assert_aims(&[(HELD, LOWEST_LIGHT.0 + 4, 0), (SPREAD, LOWEST_SHADOW.0 + 5, 0)]);
        title_image::assert_holds(HELD, &TITLE.to_le_bytes());
        title_image::assert_holds(SPREAD, &(-TITLE).to_le_bytes());
        let code = [(LOWEST_LIGHT.0, LOWEST_LIGHT.1.len()), (LOWEST_SHADOW.0, LOWEST_SHADOW.1.len())];
        let Some(base) = title_image::with_code(&code, &[HELD, SPREAD]) else { return };
        title_image::write(base + code[0].0 + code[0].1, &[0x0F, 0x28, 0xC1, 0xC3]);
        title_image::write(base + code[1].0 + code[1].1, &[0x0F, 0x28, 0xC2, 0xC3]);
        title_image::write(base + HELD, &TITLE.to_le_bytes());
        title_image::write(base + SPREAD, &(-TITLE).to_le_bytes());
        let lowest: [extern "system" fn() -> f32; 2] = code.map(|(at, _)| unsafe { std::mem::transmute(base + at) });
        let both = || lowest.map(|lowest| lowest().to_bits());
        let held = |sun: f32| [sun.to_bits(), (-sun).to_bits()];
        assert_eq!(both(), held(TITLE));
        unsafe { place(base) }.expect("the title's own code");
        assert_eq!(both(), held(TITLE), "nothing chosen: to the bit");
        for (chosen, sun) in [(Some(1.0), LOWER), (Some(0.0), TITLE), (None, TITLE)] {
            LONG_SHADOWS.take(chosen);
            applied(base);
            assert_eq!(both(), held(sun), "{chosen:?}");
        }
        assert!(unsafe { place(base) }.is_err(), "placed once");
    }
}
