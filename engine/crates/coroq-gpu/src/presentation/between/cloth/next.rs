// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{
    AtomicU64,
    Ordering::{Acquire, Relaxed, Release, SeqCst},
    fence,
};

use crate::diag::turns::Turns;
use crate::presentation::middle_image;

pub(super) const SWITCH: &str = "COROQ_MIDDLE_IMAGE_NEXT_CLOTH";
const PLACES: usize = 1 << 10;
const WAYS: usize = 8;
const TRIES: usize = 4;
const IMAGES: u64 = (1 << 11) - 1;
const WHOSE: u32 = 11;
const WHOSE_BITS: u64 = 0xFF << WHOSE;
const BUSY: u64 = 1 << 19;
const TWO_BEFORE: u64 = IMAGES - 1;
const PLACE: u32 = 20;
const NODE: u32 = 4;

pub(crate) static WRITTEN: Written = Written::NONE;

pub(crate) struct Written {
    marks: [AtomicU64; PLACES],
    awaited: AtomicU64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Its {
    Whole(u64),
    ToCome,
    OfAnother,
    Unknown,
}

pub(crate) fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let on = middle_image::brings(super::SWITCH) && middle_image::brings(SWITCH);
        if on {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: the cloth the player wears goes half way to where the title has it in the next image, once it \
                 is written there ({SWITCH})"
            );
        }
        on
    })
}

pub(crate) fn told() -> Option<&'static Written> {
    static TURNS: Turns = Turns::of(SWITCH);
    (asked() && TURNS.on()).then_some(&WRITTEN)
}

impl Written {
    pub(super) const NONE: Written = Written { marks: [const { AtomicU64::new(0) }; PLACES], awaited: AtomicU64::new(0) };

    fn places(&self, at: u64) -> impl Iterator<Item = &AtomicU64> {
        let first = ((at >> NODE).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (u64::BITS - PLACES.trailing_zeros())) as usize;
        (0..WAYS).map(move |n| &self.marks[(first + n) % PLACES])
    }

    fn puts(&self, mark: u64) -> bool {
        (0..TRIES).any(|_| {
            let mut to = None::<(&AtomicU64, u64)>;
            for place in self.places(mark >> PLACE << NODE) {
                let known = place.load(Relaxed);
                if known == 0 || known >> PLACE == mark >> PLACE {
                    to = Some((place, known));
                    break;
                }
                let age = |known: u64| mark.wrapping_sub(known) & IMAGES;
                if to.is_none_or(|(_, oldest)| age(known) > age(oldest)) {
                    to = Some((place, known));
                }
            }
            to.is_some_and(|(place, known)| place.compare_exchange(known, mark, SeqCst, Relaxed).is_ok())
        })
    }

    pub(crate) fn begins(&self, at: u64, whose: u64, image: u32) -> u64 {
        let whose = whose.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (u64::BITS - 8) << WHOSE;
        let mark = at >> NODE << PLACE | BUSY | whose | u64::from(image) & IMAGES;
        let begun = if self.puts(mark) { mark } else { 0 };
        fence(Release);
        begun
    }

    pub(crate) fn ends(&self, begun: u64) -> bool {
        let at = begun >> PLACE << NODE;
        begun != 0
            && self.puts(begun & !BUSY)
            && self.awaited.load(SeqCst) == at
            && self.awaited.compare_exchange(at, 0, SeqCst, Relaxed).is_ok()
    }

    fn mark(&self, at: u64) -> Option<u64> {
        self.places(at).map(|place| place.load(SeqCst)).find(|&mark| mark != 0 && mark >> PLACE == at >> NODE)
    }

    pub(super) fn whole(&self, at: u64) -> Option<u64> {
        self.mark(at).filter(|mark| mark & BUSY == 0)
    }

    pub(super) fn its(&self, now: u64, then: u64) -> Its {
        let Some(then) = self.mark(then) else { return Its::Unknown };
        match then.wrapping_sub(now) & IMAGES {
            TWO_BEFORE => Its::ToCome,
            1 if (then ^ now) & WHOSE_BITS != 0 => Its::OfAnother,
            1 if then & BUSY == 0 => Its::Whole(then),
            1 => Its::ToCome,
            _ => Its::OfAnother,
        }
    }

    pub(super) fn awaits(&self, now: u64, then: u64) -> bool {
        let is_to_come = || self.its(now, then) == Its::ToCome;
        is_to_come() && {
            self.awaited.store(then, SeqCst);
            is_to_come()
        }
    }

    pub(super) fn still_holds(&self, mark: u64) -> bool {
        fence(Acquire);
        self.mark(mark >> PLACE << NODE) == Some(mark)
    }
}
