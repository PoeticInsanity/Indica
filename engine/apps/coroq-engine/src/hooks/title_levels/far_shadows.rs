// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use coroq_hle::settings::levels::DISTANT_SUN_SHADOWS;

use super::{Cell, instead_of, title_has};

const GROUPS: (usize, [u8; 10]) = (0x68_8DBC, [0xC7, 0x86, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
const GROUPS_AT_RAX: [u8; 20] = [
    0x48, 0x8B, 0x00, 0x48, 0x89, 0x86, 0xD4, 0x00, 0x00, 0x00, 0xC7, 0x86, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];
const HOW: (usize, [u8; 9]) = (0x15C_D1BF, [0x44, 0x8B, 0x7E, 0x08, 0x48, 0x8D, 0x54, 0x24, 0x3F]);
const HOW_AT_RAX: [u8; 18] = [
    0x44, 0x8B, 0x7E, 0x08, 0x41, 0x83, 0xFF, 0x02, 0x75, 0x03, 0x44, 0x8B, 0x38, 0x48, 0x8D, 0x54, 0x24, 0x4F,
];

#[derive(Clone, Copy)]
struct Traced {
    groups_of_a_tile: [f32; 2],
    how: u32,
}

const EVERY_POINT: u32 = 1;
const ONE_POINT_IN_FOUR: u32 = 2;
const TITLE: Traced = Traced { groups_of_a_tile: [0.5, 2.0], how: ONE_POINT_IN_FOUR };
const LEVELS: [Traced; 3] =
    [Traced { groups_of_a_tile: [0.0; 2], ..TITLE }, TITLE, Traced { groups_of_a_tile: [2.0; 2], how: EVERY_POINT }];

const fn both([few, all]: [f32; 2]) -> u64 {
    few.to_bits() as u64 | (all.to_bits() as u64) << 32
}

static SPREAD: AtomicU64 = AtomicU64::new(both(TITLE.groups_of_a_tile));
static TRACED: Cell = Cell::of(TITLE.how);

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    let ((groups, last), (how, read)) = (GROUPS, HOW);
    unsafe {
        title_has(base, &[(groups, &last), (how, &read)])?;
        instead_of(base + groups, &last, &[(&GROUPS_AT_RAX, SPREAD.as_ptr() as usize)])?;
        instead_of(base + how, &read, &[(&HOW_AT_RAX, TRACED.at())])
    }
}

pub(super) fn applied(_: usize) {
    let traced = DISTANT_SUN_SHADOWS.level().and_then(|level| LEVELS.get(level)).copied().unwrap_or(TITLE);
    SPREAD.store(both(traced.groups_of_a_tile), Relaxed);
    TRACED.put(traced.how);
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image;
    use super::*;

    const START: (usize, [u8; 7]) = (0x5D4_2DF2, [0xC7, 0x46, 0x08, 0x02, 0x00, 0x00, 0x00]);
    const TABLE: usize = 0x63D_EF98;
    const READ: usize = 0x5A8_C820;
    const AT_START: (usize, [u8; 41]) = (
        0x5A8_C7DE,
        [
            0xB9, 0x01, 0x00, 0x00, 0x00, 0xC5, 0xFA, 0x11, 0x86, 0xD0, 0x00, 0x00, 0x00, 0xE8, 0x30, 0x00, 0x00, 0x00, 0x31,
            0xC9, 0xC5, 0xFA, 0x11, 0x86, 0xD4, 0x00, 0x00, 0x00, 0xE8, 0x21, 0x00, 0x00, 0x00, 0xC5, 0xFA, 0x11, 0x86, 0xD8,
            0x00, 0x00, 0x00,
        ],
    );
    const PASS: usize = 0x328_3FC0;
    const PASS_CALLED: usize = 0x15C_D1CB;
    const PASS_KEPT: usize = PASS_CALLED + 5;
    const MODE: usize = 0x08;
    const SPREAD_AT: usize = 0xD4;
    const LAST: usize = 0x100;

    #[repr(align(16))]
    struct Object([u8; 0x200]);

    impl Object {
        fn with(mode: u32) -> Box<Self> {
            let mut object = Box::new(Self([0xEE; 0x200]));
            object.0[MODE..MODE + 4].copy_from_slice(&mode.to_le_bytes());
            object
        }

        fn at(&self, field: usize) -> [u8; 4] {
            self.0[field..field + 4].try_into().unwrap()
        }
    }

    #[test]
    fn far_shadows_are_left_out_or_traced_at_every_point_only_once_chosen() {
        title_image::assert_holds(START.0, &START.1);
        title_image::assert_holds(AT_START.0, &AT_START.1);
        title_image::assert_holds(TABLE, &[2.0f32, 0.5].map(f32::to_le_bytes).concat());
        title_image::assert_aims(&[
            (READ, AT_START.0 + 14, 0),
            (READ, AT_START.0 + 29, 0),
            (TABLE, READ + 7 + 3, 0),
            (PASS, PASS_CALLED + 1, 0),
        ]);
        let code = [(GROUPS.0, GROUPS.1.len()), (HOW.0, PASS_KEPT - HOW.0), (PASS, 16)];
        let Some(base) = title_image::with_code(&code, &[]) else { return };
        const OBJECT_IN_RSI: [u8; 4] = [0x56, 0x48, 0x89, 0xCE];
        const ROOM: [u8; 10] = [0x56, 0x41, 0x57, 0x48, 0x83, 0xEC, 0x48, 0x48, 0x89, 0xCE];
        const PASS_AND_BELOW_FIVE: [u8; 18] = [
            0x0F, 0xB6, 0x4C, 0x24, 0x3F, 0xC1, 0xE1, 0x08, 0x09, 0xC8, 0x48, 0x83, 0xC4, 0x48, 0x41, 0x5F, 0x5E, 0xC3,
        ];
        title_image::write(base + GROUPS.0 - OBJECT_IN_RSI.len(), &OBJECT_IN_RSI);
        title_image::write(base + GROUPS.0 + GROUPS.1.len(), &[0x5E, 0xC3]);
        title_image::write(base + HOW.0 - ROOM.len(), &ROOM);
        title_image::write(base + PASS_KEPT, &PASS_AND_BELOW_FIVE);
        type OfObject = extern "system" fn(*const u8) -> u32;
        let [fills, launches]: [OfObject; 2] =
            [GROUPS.0 - OBJECT_IN_RSI.len(), HOW.0 - ROOM.len()].map(|at| unsafe { std::mem::transmute(base + at) });
        let seen = || {
            let object = Object::with(2);
            fills(object.0.as_ptr());
            assert_eq!((object.at(SPREAD_AT - 4), object.at(LAST), object.at(LAST + 4)), ([0xEE; 4], [0; 4], [0xEE; 4]));
            let spread = [0, 4].map(|field| object.at(SPREAD_AT + field)).map(f32::from_le_bytes);
            (spread, [1, 2, 6].map(|mode| launches(Object::with(mode).0.as_ptr())))
        };
        const TRACES: u32 = 1 << 8;
        const WITH_FEW: u32 = TRACES | 1;
        const OTHER_WAYS: [u32; 2] = [TRACES, 1];
        let passes = |running: u32| [OTHER_WAYS[0], running, OTHER_WAYS[1]];
        let untouched = f32::from_le_bytes([0xEE; 4]);
        assert_eq!(seen(), ([untouched; 2], passes(WITH_FEW)), "the title's own");
        unsafe { place(base) }.expect("the title's own code");
        assert_eq!(seen(), ([0.5, 2.0], passes(WITH_FEW)), "nothing chosen");
        for (chosen, spread, running) in [
            (Some(0.0), [0.0; 2], WITH_FEW),
            (Some(2.0), [2.0; 2], TRACES),
            (Some(1.0), [0.5, 2.0], WITH_FEW),
            (Some(0.0), [0.0; 2], WITH_FEW),
            (None, [0.5, 2.0], WITH_FEW),
        ] {
            DISTANT_SUN_SHADOWS.take(chosen);
            applied(base);
            assert_eq!(seen(), (spread, passes(running)), "{chosen:?}");
        }
        assert!(unsafe { place(base) }.is_err(), "placed once");
    }
}
