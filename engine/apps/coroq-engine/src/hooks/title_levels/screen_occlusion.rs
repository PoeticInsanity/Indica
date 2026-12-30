// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_hle::settings::levels::SCREEN_OCCLUSION;

use super::{Cell, instead_of, title_has};

const PASS: (usize, [u8; 5]) = (0x357_1618, [0x49, 0x8D, 0x4C, 0xC9, 0x78]);
const PASS_AT_RAX: [u8; 9] = [0x8B, 0x00, 0x49, 0x8D, 0x0C, 0xC9, 0x48, 0x01, 0xC1];
const GROUPS: (usize, [u8; 7]) = (0x357_1789, [0xC1, 0xEA, 0x04, 0x41, 0xC1, 0xE8, 0x03]);
const GROUPS_AT_RAX: [u8; 11] = [0x8B, 0x00, 0xC4, 0xE2, 0x7B, 0xF7, 0xD2, 0x41, 0xC1, 0xE8, 0x03];

#[derive(Clone, Copy)]
struct Worked {
    pass: u32,
    columns_shift: u32,
}

const EVERY_POINT: Worked = Worked { pass: 4, columns_shift: 3 };
const TITLE: Worked = Worked { pass: 5, columns_shift: 4 };
const WITHOUT_NORMALS: Worked = Worked { pass: 6, columns_shift: 4 };
const LEVELS: [Worked; 3] = [WITHOUT_NORMALS, TITLE, EVERY_POINT];
const PASS_LEN: u32 = 0x18;

static WHICH: Cell = Cell::of(TITLE.pass * PASS_LEN);
static COLUMNS: Cell = Cell::of(TITLE.columns_shift);

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    let ((pass, found), (groups, shared)) = (PASS, GROUPS);
    unsafe {
        title_has(base, &[(pass, &found), (groups, &shared)])?;
        instead_of(base + pass, &found, &[(&PASS_AT_RAX, WHICH.at())])?;
        instead_of(base + groups, &shared, &[(&GROUPS_AT_RAX, COLUMNS.at())])
    }
}

pub(super) fn applied(_: usize) {
    let worked = SCREEN_OCCLUSION.level().and_then(|level| LEVELS.get(level)).copied().unwrap_or(TITLE);
    WHICH.put(worked.pass * PASS_LEN);
    COLUMNS.put(worked.columns_shift);
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image;
    use super::*;

    #[test]
    fn a_level_starts_its_own_pass_on_all_of_the_picture() {
        let Some(base) = title_image::with_code(&[(PASS.0, PASS.1.len()), (GROUPS.0, GROUPS.1.len())], &[]) else { return };
        title_image::write(base + PASS.0 + PASS.1.len(), &[0x48, 0x89, 0xC8, 0xC3]);
        title_image::write(base + GROUPS.0 + GROUPS.1.len(), &[0x89, 0xD0, 0xC1, 0xE0, 0x10, 0x44, 0x09, 0xC0, 0xC3]);
        let pass: extern "system" fn(usize, usize, usize, usize) -> usize = unsafe { std::mem::transmute(base + PASS.0) };
        let groups: extern "system" fn(usize, u32, u32) -> u32 = unsafe { std::mem::transmute(base + GROUPS.0) };
        const PASSES: usize = 0x7FF6_1234_5000;
        const FIRST: usize = 41;
        let seen = || {
            let at = pass(3 * FIRST, 0, 0, PASSES) - PASSES;
            assert_eq!(at % PASS_LEN as usize, 0);
            let of = |width: u32, height: u32| {
                let both = groups(0, width + 7, height + 7);
                [both >> 16, both & 0xFFFF]
            };
            (at / PASS_LEN as usize - FIRST, of(1712, 960), of(2560, 1440))
        };
        let (half, all) = (([107, 120], [160, 180]), ([214, 120], [320, 180]));
        let title = (5, half.0, half.1);
        assert_eq!(seen(), title, "the title's own");
        unsafe { place(base) }.expect("the title's own code");
        assert_eq!(seen(), title, "nothing chosen");
        for (chosen, drawn) in [
            (Some(0.0), (6, half.0, half.1)),
            (Some(2.0), (4, all.0, all.1)),
            (Some(1.0), title),
            (Some(2.0), (4, all.0, all.1)),
            (None, title),
        ] {
            SCREEN_OCCLUSION.take(chosen);
            applied(base);
            assert_eq!(seen(), drawn, "{chosen:?}");
        }
        assert!(unsafe { place(base) }.is_err(), "placed once");
    }
}
