// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use coroq_hle::rested;

use super::super::title_has;
use super::title::Title;

const GATHERS: usize = 0x22_A3B0;
const REFUSES_THE_PAST: usize = 0x22_A3CD;
const WITHOUT_THE_PAST: usize = 0x22_A3F7;
const COUNTS: usize = 0x22_A494;
const KEEPS_THE_COUNT: usize = 0x22_A4B5;
const KNOWN: [(usize, &[u8]); 5] = [
    (GATHERS, &[0x53, 0x48, 0x83, 0xEC, 0x20, 0xE8, 0xA6, 0xF7, 0xFF, 0xFF, 0x88, 0x05, 0xC0, 0xFD, 0x53, 0x08]),
    (REFUSES_THE_PAST, &[0x8A, 0x0D, 0x2D, 0x39, 0x92, 0x06]),
    (WITHOUT_THE_PAST, &[0x8B, 0x0D, 0xAB, 0xFD, 0x53, 0x08]),
    (COUNTS, &[0x8B, 0x0D, 0x8A, 0xFC, 0x53, 0x08, 0x41, 0xB8, 0xFF, 0xFF, 0, 0, 0xBA, 0x1F, 0, 0, 0, 0xFF, 0xC1]),
    (KEEPS_THE_COUNT, &[0x89, 0x15, 0x05, 0xFD, 0x53, 0x08]),
];

const REFUSED: usize = 0x6B4_DD00;
const REFUSED_FOR: usize = 0x876_A1A8;
const COUNT: usize = 0x876_A124;
const APART: u32 = 16;
const NO_REST: u32 = u32::MAX;

pub(super) const UNASKED: bool = true;

static PLACED: OnceLock<Diffuse> = OnceLock::new();

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &KNOWN)? };
    rested::LIGHT.asks();
    let _ = PLACED.set(Diffuse::of(Title(base)));
    Ok(())
}

pub(super) fn placed() -> Option<&'static Diffuse> {
    PLACED.get()
}

pub(super) struct Counted {
    title: Title,
    count: usize,
    apart: u32,
    last_whole: AtomicU32,
}

impl Counted {
    pub(super) fn of(title: Title, count: usize, apart: u32) -> Counted {
        Counted { title, count, apart, last_whole: AtomicU32::new(NO_REST) }
    }

    pub(super) unsafe fn picture(&self, rests: bool) -> u32 {
        let before = unsafe { self.title.read::<u32>(self.count) };
        let whole = match self.last_whole.load(Relaxed) {
            NO_REST => before,
            whole => whole,
        };
        let next = whole.wrapping_add(if rests { self.apart } else { 1 });
        if next.wrapping_sub(1) != before {
            unsafe { self.title.write(self.count, next.wrapping_sub(1)) };
        }
        self.last_whole.store(if rests { whole } else { NO_REST }, Relaxed);
        next
    }
}

pub(super) struct Diffuse {
    title: Title,
    counted: Counted,
}

impl Diffuse {
    fn of(title: Title) -> Diffuse {
        Diffuse { title, counted: Counted::of(title, COUNT, APART) }
    }

    pub(super) unsafe fn unsettled(&self) -> bool {
        let refused = unsafe { self.title.read::<u8>(REFUSED) != 0 || self.title.read::<i32>(REFUSED_FOR) > 1 };
        refused || !rested::LIGHT.ready() || !unsafe { self.title.rays() }
    }

    pub(super) unsafe fn picture(&self, rests: bool) {
        rested::LIGHT.picture(unsafe { self.counted.picture(rests) }, rests);
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image::{assert_aims, assert_holds, with_code, write};
    use super::super::title::UPDATE;
    use super::*;

    const COUNTED: usize = 0x876_A1C0;
    const LENGTH: usize = 0x111;
    const YES: [usize; 2] = [0x22_9B60, 0x22_9B80];
    const NO: [usize; 4] = [0x202_E660, 0x522_0E10, 0x4F8_62F0, 0x4F8_62D0];
    const LONG_COUNT: usize = 0x520_53D0;

    #[test]
    fn it_rests_unless_told_otherwise() {
        let rests = |value: Option<&str>| super::super::asked(value).0 >> super::super::DIFFUSE & 1;
        assert_eq!([None, Some("0"), Some("diffuse"), Some("probes")].map(rests), [1, 0, 1, 0]);
    }

    #[test]
    fn the_title_is_as_it_was_read() {
        KNOWN.into_iter().for_each(|(rva, bytes)| assert_holds(rva, bytes));
        assert_aims(&[
            (UPDATE, 0x22_99E7, 0),
            (GATHERS, 0x22_99EC, 0),
            (REFUSED, REFUSES_THE_PAST + 2, 0),
            (REFUSED_FOR, WITHOUT_THE_PAST + 2, 0),
            (COUNT, COUNTS + 2, 0),
            (COUNTED, KEEPS_THE_COUNT + 2, 0),
        ]);
    }

    #[test]
    fn whole_pictures_are_counted_one_by_one_as_on_the_console_and_the_ones_at_rest_apart() {
        let answers = YES.map(|at| (at, 1)).into_iter().chain(NO.map(|at| (at, 0)));
        let data: Vec<usize> = [YES[0], YES[1], LONG_COUNT, COUNT, REFUSED, 0x98C_1460].into_iter().chain(NO).collect();
        for (long, mask) in [(0, 0x1F_u32), (1, 0xFFFF)] {
            let Some(base) = with_code(&[(GATHERS, LENGTH)], &data) else { return };
            answers.clone().chain([(LONG_COUNT, long)]).for_each(|(at, answer)| write(base + at, &[0xB0, answer, 0xC3]));
            write(base + COUNT, &mask.saturating_sub(40).max(3).to_le_bytes());
            let gathers: extern "system" fn() = unsafe { std::mem::transmute(base + GATHERS) };
            let diffuse = Diffuse::of(Title(base));
            let mut whole = unsafe { diffuse.title.read::<u32>(COUNT) };
            for picture in 0..400 {
                let rests = match picture / 100 {
                    0 => false,
                    1 => picture % 3 == 0,
                    2 => picture % 2 == 0,
                    _ => picture % 3 != 0,
                };
                unsafe { diffuse.picture(rests) };
                gathers();
                let counted = unsafe { diffuse.title.read::<u32>(COUNTED) };
                let expected = if rests { whole + APART } else { whole + 1 } & mask;
                assert_eq!(counted, expected, "picture {picture}, at rest: {rests}");
                assert_eq!(rested::LIGHT.at_rest(counted), rests, "picture {picture}");
                if !rests {
                    whole = counted;
                }
            }
        }
    }
}
