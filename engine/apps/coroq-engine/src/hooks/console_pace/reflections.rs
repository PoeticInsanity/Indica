// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use coroq_hle::rested;

use super::super::title_has;
use super::diffuse::Counted;
use super::title::Title;

const MIRRORS: usize = 0x22_AEE0;
const REFUSES_THE_PAST: usize = 0x22_AF02;
const COUNTS: usize = 0x22_AF84;
const KEEPS_THE_COUNT: usize = 0x22_AFAA;
const TRUSTS_THE_PAST: usize = 0x22_B003;
const KNOWN: [(usize, &[u8]); 5] = [
    (MIRRORS, &[0x56, 0x53, 0x48, 0x83, 0xEC, 0x28, 0xE8, 0x75, 0xEC, 0xFF, 0xFF, 0x88, 0x05, 0xCF, 0x32, 0x54, 0x08]),
    (REFUSES_THE_PAST, &[0x80, 0x3D, 0x2F, 0x31, 0x92, 0x06, 0]),
    (COUNTS, &[0x8B, 0x0D, 0x16, 0x32, 0x54, 0x08, 0x41, 0xB8, 0xFF, 0xFF, 0, 0, 0xBA, 0x3F, 0, 0, 0]),
    (KEEPS_THE_COUNT, &[0x89, 0x15, 0xF0, 0x31, 0x54, 0x08]),
    (TRUSTS_THE_PAST, &[0xC5, 0xFA, 0x11, 0x05, 0xF5, 0x31, 0x54, 0x08]),
];

const REFUSED: usize = 0x6B4_E038;
const COUNT: usize = 0x876_E1A0;
const TRUSTED: usize = 0x876_E200;
const APART: u32 = 32;

pub(super) const UNASKED: bool = true;

static PLACED: OnceLock<Reflections> = OnceLock::new();

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &KNOWN)? };
    rested::MIRRORS.asks();
    let _ = PLACED.set(Reflections::of(Title(base)));
    Ok(())
}

pub(super) fn placed() -> Option<&'static Reflections> {
    PLACED.get()
}

pub(super) struct Reflections {
    title: Title,
    counted: Counted,
}

impl Reflections {
    fn of(title: Title) -> Reflections {
        Reflections { title, counted: Counted::of(title, COUNT, APART) }
    }

    pub(super) unsafe fn unsettled(&self) -> bool {
        let trusted = unsafe { self.title.read::<u8>(REFUSED) == 0 && self.title.read::<f32>(TRUSTED) >= 1.0 };
        !trusted || !rested::MIRRORS.ready() || !unsafe { self.title.rays() }
    }

    pub(super) unsafe fn picture(&self, rests: bool) {
        rested::MIRRORS.picture(unsafe { self.counted.picture(rests) }, rests);
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image::{assert_aims, assert_holds, with_code, write};
    use super::*;

    const COUNTED: usize = 0x876_E1F0;
    const LENGTH: usize = 0x15B;
    const MOST: usize = 0x6B4_E004;
    const ONES: [usize; 2] = [0x5F4_3778, 0x5FC_6ED8];
    const YES: [usize; 2] = [0x22_9B60, 0x522_0E10];
    const NO: [usize; 2] = [0x202_E660, 0x356_5E20];
    const TAKES_TURNS: usize = 0x22_9B80;
    const TURNS: usize = 0x876_E190;
    const LONG_COUNT: usize = 0x520_53D0;
    const OTHERS: [usize; 2] = [0x98C_1460, 0xAB4_8E98];

    #[test]
    fn it_rests_unless_told_otherwise() {
        let rests = |value: Option<&str>| super::super::asked(value).0 >> super::super::REFLECTIONS & 1;
        assert_eq!([None, Some("0"), Some("reflections"), Some("probes")].map(rests), [1, 0, 1, 0]);
    }

    #[test]
    fn the_title_is_as_it_was_read() {
        KNOWN.into_iter().for_each(|(rva, bytes)| assert_holds(rva, bytes));
        assert_aims(&[
            (MIRRORS, 0x22_99F1, 0),
            (REFUSED, REFUSES_THE_PAST + 2, 1),
            (COUNT, COUNTS + 2, 0),
            (COUNT, KEEPS_THE_COUNT + 2, 0),
            (TRUSTED, TRUSTS_THE_PAST + 4, 0),
        ]);
    }

    #[test]
    fn whole_pictures_are_counted_one_by_one_and_what_the_title_keeps_takes_turns_in_every_picture() {
        let answers = YES.map(|at| (at, 1)).into_iter().chain(NO.map(|at| (at, 0)));
        let data = [YES, NO, ONES, OTHERS, [TAKES_TURNS, LONG_COUNT], [COUNT, REFUSED]].concat();
        for (long, mask) in [(0, 0x3F_u32), (1, 0xFFFF)] {
            let Some(base) = with_code(&[(MIRRORS, LENGTH)], &data) else { return };
            let answers = answers.clone().chain([(LONG_COUNT, long), (TAKES_TURNS, 1)]);
            answers.for_each(|(at, answer)| write(base + at, &[0xB0, answer, 0xC3]));
            write(base + ONES[0], &1u32.to_le_bytes());
            [ONES[1], OTHERS[1]].into_iter().for_each(|at| write(base + at, &1f32.to_le_bytes()));
            write(base + MOST, &8f32.to_le_bytes());
            write(base + COUNT, &mask.saturating_sub(40).max(3).to_le_bytes());
            let mirrors: extern "system" fn() = unsafe { std::mem::transmute(base + MIRRORS) };
            let reflections = Reflections::of(Title(base));
            let turns = || unsafe { reflections.title.read::<[u32; 4]>(TURNS) };
            let mut whole = unsafe { reflections.title.read::<u32>(COUNT) };
            for picture in 0..400 {
                let rests = match picture / 100 {
                    0 => false,
                    1 => picture % 3 == 0,
                    2 => picture % 2 == 0,
                    _ => picture % 3 != 0,
                };
                let before = turns();
                unsafe { reflections.picture(rests) };
                mirrors();
                let counted = unsafe { reflections.title.read::<u32>(COUNTED) };
                let expected = if rests { whole + APART } else { whole + 1 } & mask;
                assert_eq!(counted, expected, "picture {picture}, at rest: {rests}");
                assert_eq!(rested::MIRRORS.at_rest(counted), rests, "picture {picture}");
                assert_eq!(turns(), before.map(|turn| 1 - turn), "picture {picture}, at rest: {rests}");
                assert_eq!(unsafe { reflections.title.read::<f32>(TRUSTED) } >= 1.0, picture >= 8, "picture {picture}");
                if !rests {
                    whole = counted;
                }
            }
        }
    }
}
