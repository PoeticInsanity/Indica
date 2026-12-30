// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) const HOW_MANY: usize = 0x4;
pub(super) const FIRST: usize = 0x10;
pub(super) const A_KEPT_ONE: usize = 0x20;
pub(super) const SEEN_BY: usize = 0x10;
pub(super) const NUMBERS: usize = 0xB8;
pub(super) const A_WHOLE_ONE: usize = 0x50;

const A_FADE: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Fate {
    Away,
    LeftOutByUs,
    LeftOut,
    Faded,
    Kept,
}

unsafe fn read<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read() }
}

pub(super) unsafe fn how_many(list: usize) -> usize {
    unsafe { read::<u32>(list + HOW_MANY) as usize }
}

pub(super) struct Kept {
    pub(super) list: usize,
    pub(super) before: usize,
    pub(super) numbers: usize,
    pub(super) objects: usize,
    pub(super) apart: bool,
}

impl Kept {
    unsafe fn object(&self, k: usize) -> usize {
        let number = unsafe { read::<u32>(self.numbers + 4 * k) } as usize;
        match self.apart {
            true => unsafe { read(read::<usize>(self.objects) + 8 * number) },
            false => unsafe { read(self.objects + A_WHOLE_ONE * number) },
        }
    }

    pub(super) unsafe fn fate(&self, k: usize, bit: usize) -> Fate {
        let object = unsafe { self.object(k) };
        let found = (self.before..unsafe { how_many(self.list) }).map(|one| self.list + FIRST + A_KEPT_ONE * one);
        let found = found.filter(|one| unsafe { read::<usize>(*one) } == object);
        let seen_by = found.map(|one| unsafe { read::<u64>(one + SEEN_BY) });
        seen_by.filter(|seen_by| seen_by >> A_FADE >> bit & 1 == 1).fold(Fate::LeftOut, |fate, seen_by| {
            fate.max(if seen_by & ((1 << A_FADE) - 1) == 0 { Fate::Faded } else { Fate::Kept })
        })
    }
}
