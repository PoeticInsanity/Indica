// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

pub(super) const WAYS: usize = 2;
const TOWARDS: Range<usize> = 0xF0..0x100;
const FADE: usize = 0xE0;
const AND_THE_FADE: usize = 1;

impl Sheet {
    pub(super) fn but_for(mut self, way: usize) -> Sheet {
        self.0[TOWARDS.start / 4..TOWARDS.end / 4].fill(0);
        if way == AND_THE_FADE {
            self.0[FADE / 4] = u32::from(f32::from_bits(self.0[FADE / 4]) < 1.0);
        }
        self
    }
}

impl Made {
    fn but_for(self, way: usize) -> Made {
        Made { sheet: self.sheet.but_for(way), twice: self.nearly_twice[way], ..self }
    }

    pub(super) fn nearly_stands(&self, now: &Made) -> [bool; WAYS] {
        std::array::from_fn(|way| self.but_for(way).stands(&now.but_for(way)).is_ok())
    }
}

impl Held {
    pub(super) fn nearly_rests(&self, map: usize, now: &Made, sight: Option<Sight>, picture: u32) -> [bool; WAYS] {
        std::array::from_fn(|way| {
            let before = self.maps[map].map(|made| made.but_for(way));
            why(before.as_ref(), map, &now.but_for(way), sight, picture).is_ok()
        })
    }

    pub(super) fn more_would_rest(&self) -> [usize; WAYS] {
        let rest = |would: &dyn Fn(&Asked) -> bool| {
            let others_draw = self.asked[1..].iter().flatten().any(|asked| !would(asked));
            let first_draws_for_them = others_draw && self.asked[0].as_ref().is_some_and(would);
            self.asked.iter().flatten().filter(|asked| would(asked)).count() - usize::from(first_draws_for_them)
        };
        let now = rest(&|asked| asked.why.is_ok());
        std::array::from_fn(|way| rest(&|asked| asked.nearly_rests[way]).saturating_sub(now))
    }
}
