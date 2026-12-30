// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) const UPDATE: usize = 0x22_CBA0;
pub(super) const UPDATE_ENTRY: [u8; 12] = [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xE8, 0x00, 0x00, 0x00];
const RAYS: usize = 0x22_9B60;
const RAYS_ENTRY: [u8; 9] = [0x48, 0x83, 0xEC, 0x28, 0xE8, 0x17, 0xC7, 0xD1, 0x04];
const CUT: usize = 0x202_E660;
const CUT_ENTRY: [u8; 16] =
    [0x80, 0x3D, 0x61, 0xBA, 0x73, 0x06, 0x00, 0x0F, 0x84, 0x03, 0xE7, 0xD7, 0x02, 0xB0, 0x01, 0xC3];
const TIME_JUMPS: usize = 0x356_5E20;
const TIME_JUMPS_ENTRY: [u8; 13] = [0x8B, 0x05, 0x6A, 0x4B, 0x81, 0x05, 0x89, 0xC1, 0xF7, 0xD9, 0x0F, 0x48, 0xC8];

pub(super) const KNOWN: [(usize, &[u8]); 4] =
    [(UPDATE, &UPDATE_ENTRY), (RAYS, &RAYS_ENTRY), (CUT, &CUT_ENTRY), (TIME_JUMPS, &TIME_JUMPS_ENTRY)];

#[derive(Clone, Copy)]
pub(super) struct Title(pub(super) usize);

impl Title {
    pub(super) unsafe fn read<T: Copy>(self, rva: usize) -> T {
        unsafe { ((self.0 + rva) as *const T).read_volatile() }
    }

    pub(super) unsafe fn write<T>(self, rva: usize, value: T) {
        unsafe { ((self.0 + rva) as *mut T).write_volatile(value) };
    }

    unsafe fn says(self, rva: usize) -> bool {
        let question: extern "system" fn() -> u8 = unsafe { std::mem::transmute(self.0 + rva) };
        question() != 0
    }

    pub(super) unsafe fn rays(self) -> bool {
        unsafe { self.says(RAYS) }
    }

    pub(super) unsafe fn cut(self) -> bool {
        unsafe { self.says(CUT) || self.says(TIME_JUMPS) }
    }
}

#[cfg(test)]
pub(super) mod for_test {
    use super::super::super::title_image::write;
    use super::{CUT_ENTRY, KNOWN, RAYS, RAYS_ENTRY};

    pub(in super::super) const PAGES: [std::ops::Range<usize>; 7] = [
        0x22_9000..0x22_A000,
        0x22_C000..0x22_D000,
        0x202_E000..0x203_1000,
        0x356_5000..0x356_6000,
        0x4DA_C000..0x4DA_D000,
        0x4F4_6000..0x4F4_7000,
        0x8D7_A000..0x8D7_B000,
    ];

    pub(in super::super) fn quiet(base: usize) {
        KNOWN.into_iter().for_each(|(rva, bytes)| write(base + rva, bytes));
        write(base + KNOWN[1].0 + RAYS_ENTRY.len(), &[0x48, 0x83, 0xC4, 0x28, 0xB0, 1, 0xC3]);
        write(base + KNOWN[3].0 + KNOWN[3].1.len(), &[0x31, 0xC0, 0xC3]);
        [0x4DA_CD70, 0x4F4_6280].into_iter().for_each(|no| write(base + no, &[0x31, 0xC0, 0xC3]));
        assert_eq!(CUT_ENTRY.len(), 16);
    }

    pub(in super::super) fn answers_rays(base: usize, on: bool) {
        write(base + RAYS + RAYS_ENTRY.len() + 5, &[on.into()]);
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image::{assert_aims, assert_holds};
    use super::*;

    #[test]
    fn the_title_asks_these_questions_where_it_updates_its_picture() {
        KNOWN.into_iter().for_each(|(rva, bytes)| assert_holds(rva, bytes));
        assert_aims(&[(UPDATE, 0x22_99E7, 0), (RAYS, 0x22_CBE9, 0), (CUT, 0x22_CD09, 0), (TIME_JUMPS, 0x22_CD2B, 0)]);
    }
}
