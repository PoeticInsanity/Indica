// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_hle::settings::levels::SKIN_SCATTERING;

use super::{Cell, instead_of, title_has};

const LOADED: [(usize, [u8; 16]); 2] = [
    (0xFF_D64A, [0xC5, 0x7A, 0x59, 0x05, 0x1E, 0xDF, 0x66, 0x06, 0xC5, 0x7A, 0x59, 0x0D, 0x1A, 0xDF, 0x66, 0x06]),
    (0xFF_D65A, [0xC5, 0xFA, 0x59, 0x3D, 0x16, 0xDF, 0x66, 0x06, 0xC5, 0xFA, 0x59, 0x35, 0x12, 0xDF, 0x66, 0x06]),
];
const TIMES_AT_RAX: [[[u8; 4]; 2]; 2] =
    [[[0xC5, 0x7A, 0x59, 0x00], [0xC5, 0x7A, 0x59, 0x08]], [[0xC5, 0xFA, 0x59, 0x38], [0xC5, 0xFA, 0x59, 0x30]]];
const WHOLE_NO_LESS_THAN_AT_RAX: [u8; 4] = [0xC5, 0x32, 0x5F, 0x08];

type Radii = [f32; 4];

const OF_THE_WIDTH: f32 = 1.0 / 1920.0;
const TITLE: Radii = [7.0, 20.0, 100.0, 60.0];
const UP_CLOSE: Radii = [14.0, 40.0, 10_000.0, 10_000.0];
const FARTHER: Radii = [2.0, 6.0, 6.0, 6.0];
const LEVELS: [Radii; 4] = [UP_CLOSE, TITLE, TITLE, FARTHER];

const fn cell(radius: f32) -> Cell {
    Cell::holding(radius * OF_THE_WIDTH)
}

static RADII: [[Cell; 2]; 2] = [[cell(TITLE[0]), cell(TITLE[1])], [cell(TITLE[2]), cell(TITLE[3])]];
static WHOLE_NO_LESS_THAN: Cell = Cell::holding(0.0);

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    unsafe {
        title_has(base, &LOADED.each_ref().map(|(at, code)| (*at, &code[..])))?;
        let loads = |pair: usize| [0, 1].map(|one| (&TIMES_AT_RAX[pair][one][..], RADII[pair][one].at()));
        let [from, whole] = loads(0);
        instead_of(base + LOADED[0].0, &LOADED[0].1, &[from, whole, (&WHOLE_NO_LESS_THAN_AT_RAX[..], WHOLE_NO_LESS_THAN.at())])?;
        instead_of(base + LOADED[1].0, &LOADED[1].1, &loads(1))?;
    }
    Ok(())
}

pub(super) fn applied(_: usize) {
    let radii = SKIN_SCATTERING.level().map_or(TITLE, |level| LEVELS[level]);
    WHOLE_NO_LESS_THAN.set(if radii == TITLE { 0.0 } else { 1.0 });
    for (cell, radius) in RADII.iter().flatten().zip(radii) {
        cell.set(radius * OF_THE_WIDTH);
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image;
    use super::*;

    const KEPT: [usize; 4] = [0x766_B570, 0x766_B574, 0x766_B578, 0x766_B57C];
    const AT_START: usize = 0x68B_BD20;
    const PART_OF_THE_WIDTH: usize = 0x615_F480;
    const HALF_BELOW_HIGH: (usize, [u8; 4]) = (0x570_536F, [0x83, 0x79, 0x78, 0x02]);
    const ENTER: [u8; 25] = [
        0x48, 0x83, 0xEC, 0x48, 0x0F, 0x11, 0x34, 0x24, 0x0F, 0x11, 0x7C, 0x24, 0x10, 0x44, 0x0F, 0x11, 0x44, 0x24, 0x20, 0x44, 0x0F,
        0x11, 0x4C, 0x24, 0x30,
    ];
    const LEAVE: [u8; 47] = [
        0xF3, 0x44, 0x0F, 0x11, 0x02, 0xF3, 0x44, 0x0F, 0x11, 0x4A, 0x04, 0xF3, 0x0F, 0x11, 0x7A, 0x08, 0xF3, 0x0F, 0x11, 0x72, 0x0C,
        0x0F, 0x10, 0x34, 0x24, 0x0F, 0x10, 0x7C, 0x24, 0x10, 0x44, 0x0F, 0x10, 0x44, 0x24, 0x20, 0x44, 0x0F, 0x10, 0x4C, 0x24, 0x30,
        0x48, 0x83, 0xC4, 0x48, 0xC3,
    ];

    #[test]
    fn the_radii_left_alone_are_the_title_s_to_the_bit() {
        assert!(TITLE.map(|radius| radius as i32) == [7, 20, 100, 60] && LEVELS[1] == TITLE && LEVELS[2] == TITLE);
        title_image::assert_holds(AT_START, TITLE.map(|radius| (radius as i32).to_le_bytes()).as_flattened());
        title_image::assert_holds(PART_OF_THE_WIDTH, &OF_THE_WIDTH.to_le_bytes());
        title_image::assert_holds(HALF_BELOW_HIGH.0, &HALF_BELOW_HIGH.1);
        title_image::assert_aims(&[
            (KEPT[0], LOADED[0].0 + 4, 0),
            (KEPT[1], LOADED[0].0 + 12, 0),
            (KEPT[2], LOADED[1].0 + 4, 0),
            (KEPT[3], LOADED[1].0 + 12, 0),
        ]);
    }

    #[test]
    fn a_level_moves_the_radii_the_title_blurs_from() {
        let (first, whole) = (LOADED[0].0, 2 * LOADED[0].1.len());
        let Some(base) = title_image::with_code(&[(first, whole)], &KEPT) else { return };
        title_image::write(base + first - ENTER.len(), &ENTER);
        title_image::write(base + first + whole, &LEAVE);
        for (at, radius) in KEPT.iter().zip(TITLE) {
            title_image::write(base + at, &(radius * OF_THE_WIDTH).to_le_bytes());
        }
        let ask: extern "system" fn(f32, *mut Radii) = unsafe { std::mem::transmute(base + first - ENTER.len()) };
        let seen = || {
            (1..=3840u16).map(|width| {
                let mut radii = [0.0; 4];
                ask(width.into(), &mut radii);
                radii.map(f32::to_bits)
            }).collect::<Vec<_>>()
        };
        let given = |chosen: Option<f64>| {
            SKIN_SCATTERING.take(chosen);
            applied(base);
            seen()
        };
        let title = seen();
        let points = |radii: [u32; 4]| radii.map(|radius| f32::from_bits(radius) as u32);
        assert_eq!(points(title[2560 - 1]), [9, 26, 133, 80]);
        unsafe { place(base) }.expect("the title's own code");
        assert!(seen() == title, "nothing chosen: to the bit");
        let ours = [0.0, 1.0, 2.0, 3.0].map(|level| given(Some(level)));
        assert!(ours[1] == title && ours[2] == title, "Medium and High: to the bit");
        for level in [0, 3] {
            for (width, radii) in (1..).zip(ours[level].iter().map(|&radii| points(radii))) {
                assert!(radii[0] < radii[1], "{level}, {width} points wide: the title divides by {} - {}", radii[1], radii[0]);
                assert!(width < 320 || (radii[1] <= radii[2] && radii[1] <= radii[3]), "{level}, {width} points wide: {radii:?}");
            }
        }
        let from = |level: usize, width: usize| f32::from_bits(ours[level][width][0]);
        assert!((0..3840).all(|width| from(0, width) > from(1, width) && from(2, width) > from(3, width)));
        assert!(given(None) == title, "taken back: to the bit");
        assert!(unsafe { place(base) }.is_err(), "placed once");
    }
}
