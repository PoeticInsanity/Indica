// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;

use crate::raytracing::rested::{GATHERED, GATHERS, LAUNCHES, Pass, Place, REFLECTED, REFLECTS, Role, SHADES, SORTED, SORTS, TILES};
use crate::submission::descriptor::host::buffer_range;

use super::State;

type Bytes = Range<u64>;

struct Sorted {
    starts: Vec<Bytes>,
    launches: Vec<Bytes>,
}

#[derive(Default)]
pub(in crate::submission::draw) struct Hits {
    sorted: Vec<Sorted>,
    left_out: Vec<Bytes>,
}

fn apart(one: &Bytes, other: &Bytes) -> bool {
    one.end <= other.start || other.end <= one.start
}

impl Hits {
    pub(in crate::submission::draw) fn clear(&mut self) {
        self.sorted.clear();
        self.left_out.clear();
    }

    pub(super) fn leaves_out(&self, launch: u64) -> bool {
        self.left_out.iter().any(|launches| launches.contains(&launch))
    }

    fn sorts(&mut self, made: Sorted) {
        let still = |bytes: &Bytes| made.starts.iter().chain(&made.launches).all(|written| apart(bytes, written));
        self.left_out.retain(still);
        self.sorted.retain(|sorted| sorted.starts.iter().chain(&sorted.launches).all(still));
        self.sorted.push(made);
    }

    fn rests(&mut self, starts: &[Bytes]) {
        let of_these = |sorted: &mut Sorted| !sorted.starts.is_empty() && sorted.starts.iter().all(|start| starts.contains(start));
        for sorted in self.sorted.extract_if(.., of_these) {
            self.left_out.extend(sorted.launches);
        }
    }
}

impl State {
    fn bytes_at(&self, at: Place) -> Option<Bytes> {
        let (start, len) = self.view_read(at).and_then(|view| buffer_range(&view))?;
        (len > 0).then(|| start..start.saturating_add(len))
    }

    fn all_at(&self, places: &[Place]) -> Vec<Bytes> {
        places.iter().filter_map(|&at| self.bytes_at(at)).collect()
    }

    pub(super) fn follows_the_hits(&mut self, program: u64, pass: Option<&'static Pass>, launch: Option<u64>, rests: bool) {
        if pass.is_some_and(|pass| pass.role == Role::FirstGroupOnly) {
            return SHADES.tiles_of_the_mirrors(if rests { self.bytes_at(TILES) } else { None });
        }
        if program == SORTS {
            let made = Sorted { starts: self.all_at(&SORTED), launches: self.all_at(&LAUNCHES) };
            return self.hits.sorts(made);
        }
        let starts: &[Place] = match program {
            GATHERS if rests => &GATHERED,
            REFLECTS if launch.is_some_and(|at| SHADES.are_of_the_mirrors_at_rest(at)) => &REFLECTED,
            _ => return,
        };
        if SHADES.in_turn() {
            let starts = self.all_at(starts);
            self.hits.rests(&starts);
        }
    }
}
