// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_hle::settings::levels::{PEOPLE_TEXTURES, Pick, VEHICLE_TEXTURES, WEAPON_TEXTURES};

use super::{Cell, instead_of, title_has};

struct Kind {
    pick: &'static Pick,
    as_if_farther: [f32; 4],
    squared: Cell,
    read: (usize, [u8; 8]),
    scale: usize,
    at_rax: [u8; 4],
}

const TIMES_AT_RAX: [u8; 4] = [0xC5, 0xCA, 0x59, 0x30];

static KINDS: [Kind; 3] = [
    Kind {
        pick: &PEOPLE_TEXTURES,
        as_if_farther: [8.0, 4.0, 2.0, 1.0],
        squared: Cell::holding(1.0),
        read: (0x510_955F, [0xC5, 0xFA, 0x10, 0x35, 0xD9, 0xFB, 0x01, 0x02]),
        scale: 0x712_9140,
        at_rax: [0xC5, 0xFA, 0x10, 0x30],
    },
    Kind {
        pick: &VEHICLE_TEXTURES,
        as_if_farther: [8.0, 4.0, 2.0, 1.0],
        squared: Cell::holding(1.0),
        read: (0x548_E53A, [0xC5, 0xFA, 0x59, 0x35, 0xF6, 0xAB, 0xC9, 0x01]),
        scale: 0x712_9138,
        at_rax: [0xC5, 0xFA, 0x59, 0x30],
    },
    Kind {
        pick: &WEAPON_TEXTURES,
        as_if_farther: [2.0, 1.0, 0.5, 0.25],
        squared: Cell::holding(1.0),
        read: (0x168_DEF0, [0xC5, 0xF9, 0x6E, 0x35, 0x54, 0xB2, 0xA9, 0x05]),
        scale: 0x712_914C,
        at_rax: [0xC5, 0xF9, 0x6E, 0x30],
    },
];

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    let known: Vec<(usize, &[u8])> = KINDS.iter().map(|kind| (kind.read.0, &kind.read.1[..])).collect();
    unsafe { title_has(base, &known) }?;
    for kind in &KINDS {
        let (at, code) = kind.read;
        let steps: [(&[u8], usize); 2] = [(&kind.at_rax, base + kind.scale), (&TIMES_AT_RAX, kind.squared.at())];
        unsafe { instead_of(base + at, &code, &steps) }?;
    }
    Ok(())
}

pub(super) fn applied(_: usize) {
    for kind in &KINDS {
        let farther = kind.pick.level().map_or(1.0, |level| kind.as_if_farther[level]);
        kind.squared.set(farther * farther);
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image;
    use super::*;

    const BEFORE: [u8; 8] = [0x48, 0x83, 0xEC, 0x18, 0x0F, 0x11, 0x34, 0x24];
    const AFTER: [u8; 12] = [0x0F, 0x28, 0xC6, 0x0F, 0x10, 0x34, 0x24, 0x48, 0x83, 0xC4, 0x18, 0xC3];

    #[test]
    fn a_level_makes_its_models_ask_for_textures_as_if_they_stood_farther() {
        for kind in &KINDS {
            title_image::assert_aims(&[(kind.scale, kind.read.0 + 4, 0)]);
        }
        let code = KINDS.each_ref().map(|kind| (kind.read.0, kind.read.1.len()));
        let Some(base) = title_image::with_code(&code, &KINDS.each_ref().map(|kind| kind.scale)) else { return };
        let scales = [4.0f32, 1.0, 0.7];
        for (kind, scale) in KINDS.iter().zip(scales) {
            title_image::write(base + kind.read.0 - BEFORE.len(), &BEFORE);
            title_image::write(base + kind.read.0 + kind.read.1.len(), &AFTER);
            title_image::write(base + kind.scale, &scale.to_le_bytes());
        }
        let asked = |kind: &Kind, squared: f32| {
            let run: extern "system" fn(f32) -> f32 = unsafe { std::mem::transmute(base + kind.read.0 - BEFORE.len()) };
            run(squared)
        };
        let all = |squared: f32| KINDS.each_ref().map(|kind| asked(kind, squared).to_bits());
        let title = [0.0, 1.0, 1234.5].map(all);
        unsafe { place(base) }.expect("the title's own code");
        assert_eq!([0.0, 1.0, 1234.5].map(all), title, "nothing chosen: to the bit");
        for (kind, scale) in KINDS.iter().zip(scales) {
            let at = kind.pick.key().starts_with("vehicle").then_some(100.0).unwrap_or(1.0);
            for (level, farther) in kind.as_if_farther.into_iter().enumerate() {
                kind.pick.take(Some(level as f64));
                applied(base);
                assert_eq!(asked(kind, at), at * scale * (farther * farther), "{} {level}", kind.pick.key());
            }
            kind.pick.take(None);
            applied(base);
        }
        assert_eq!([0.0, 1.0, 1234.5].map(all), title, "and back");
        assert!(unsafe { place(base) }.is_err(), "placed once");
    }

    #[test]
    fn a_higher_level_is_never_less_sharp_and_todays_is_one_of_them() {
        for kind in &KINDS {
            assert!(kind.as_if_farther.is_sorted_by(|low, high| low > high), "{}", kind.pick.key());
            assert!(kind.as_if_farther.contains(&1.0), "{}", kind.pick.key());
        }
    }
}
