// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
pub(super) mod tests;

use std::array::from_fn;
use std::ops::Range;

use super::next_body::Follow;
use super::objects::{Pose, ROWS};
use super::{Block, Image, Seen, strands};
use crate::device::primitive::decode_half;

pub(super) const GROUPS: u32 = 192;
pub(super) const POINTS: u32 = 253;

const POINT: u32 = 16;
const GROUP: usize = 336;
const MOST: usize = 1024 * GROUP;
const OF_A_STRAND: usize = 0x54;
const WORN_AS: usize = 0x58;
const REACH: [usize; 3] = [0x60, 0x64, 0x68];
const PLAIN: usize = 0x6c;
const PLAIN_OTHERS: usize = 0x110;
const FINER: usize = 0x7c;
const FINER_BYTES: usize = 0x80;
const STRANDS: [usize; 2] = [0x104, 0x10c];
const CELLS: f32 = 65535.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Points {
    pub(crate) at: u64,
    pub(crate) many: u32,
    pub(crate) on: [f32; 3],
    pub(crate) low: [f32; 3],
    pub(crate) cell: [f32; 3],
    pub(crate) worn: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub(crate) struct Carries {
    pub(crate) from: [f32; 3],
    pub(crate) wide: f32,
    pub(crate) to: [f32; 3],
    pub(crate) unused: f32,
    pub(crate) half: [[f32; 4]; 3],
    pub(crate) back: [[f32; 4]; 3],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Grown {
    pub(crate) points: Vec<Points>,
    pub(crate) limbs: Vec<Carries>,
    pub(crate) ahead: f32,
}

impl Points {
    pub(crate) fn bytes(&self) -> u64 {
        u64::from(self.many) * u64::from(POINT)
    }

    pub(crate) fn place(&self) -> Range<u64> {
        self.at..self.at + self.bytes()
    }

    fn of(group: &[u8], within: &Range<u64>, ahead: f32, worn: bool) -> Option<[Option<Points>; 2]> {
        let word = |at: usize| u32::from_le_bytes(std::array::from_fn(|n| group[at + n]));
        let [low, reach] = [0, 16].map(|from| REACH.map(|at| decode_half((word(at) >> from) as u16)));
        let on = reach.map(|reach| ahead * CELLS / reach);
        let [plain, finer] = [word(OF_A_STRAND) >> 16 & 255, word(OF_A_STRAND) >> 24];
        let [first, others] = STRANDS.map(word);
        let all = first.checked_add(others)?;
        let bytes = |strands: u32, of_a_strand: u32| strands.checked_mul(of_a_strand)?.checked_mul(POINT);
        let runs = [
            (word(PLAIN), bytes(all, plain)?, word(PLAIN).checked_add(bytes(first, plain)?)? == word(PLAIN_OTHERS)),
            (word(FINER), bytes(all, finer)?, bytes(all, finer)? == word(FINER_BYTES)),
        ];
        let run = |(from, bytes, told): (u32, u32, bool)| {
            let points = Points { at: within.start + u64::from(from), many: bytes / POINT, on, low, cell: reach.map(|reach| reach / CELLS), worn };
            let holds = told && points.many > 0 && from % POINT == 0 && points.place().end <= within.end;
            holds.then_some(points)
        };
        on.iter().chain(&low).all(|by| by.is_finite()).then(|| runs.map(run))
    }
}

fn worn_as(image: &Image<'_>, strands: Option<Block>, groups: &[u8]) -> Vec<Option<Pose>> {
    let Some(strands) = strands else { return Vec::new() };
    let of = |group: &[u8]| {
        let at = u64::from(u32::from_le_bytes(from_fn(|n| group[WORN_AS + n]))) * strands::RECORD as u64 + strands::NOW as u64;
        (at + ROWS as u64 <= u64::from(strands.len)).then_some((strands.at + at, ROWS))
    };
    let asked: Vec<_> = groups.chunks_exact(GROUP).map(of).collect();
    let pieces: Vec<_> = asked.iter().flatten().copied().collect();
    let mut rows = vec![0; ROWS * pieces.len()];
    if !(image.read_all)(&pieces, &mut rows) {
        return Vec::new();
    }
    let mut rows = rows.chunks_exact(ROWS).map(Pose::of_rows);
    asked.iter().map(|asked| asked.and_then(|_| rows.next())).collect()
}

pub(super) fn grown(image: &Image<'_>, seen: &Seen, ahead: f32, body: Option<&Follow>) -> Grown {
    let points = points(image, seen, ahead, body);
    let limbs = body.filter(|_| points.iter().any(|points| points.worn)).map_or_else(Vec::new, |body| body.limbs().to_vec());
    Grown { points, limbs, ahead }
}

pub(super) fn points(image: &Image<'_>, seen: &Seen, ahead: f32, body: Option<&Follow>) -> Vec<Points> {
    let (mut all, mut room) = (Vec::<Points>::new(), Vec::new());
    for ([groups, points], strands) in &seen.grown {
        let len = groups.len as usize / GROUP * GROUP;
        room.resize(len, 0);
        if ahead == 0.0 || !(GROUP..=MOST).contains(&len) || !(image.read_all)(&[(groups.at, len)], &mut room) {
            continue;
        }
        let within = points.at..points.at + u64::from(points.len);
        let worn = body.map_or_else(Vec::new, |_| worn_as(image, *strands, &room));
        let his = |n: usize| body.is_some_and(|body| worn.get(n).and_then(Option::as_ref).is_some_and(|wearer| body.wears(wearer)));
        let of = |(n, group)| Points::of(group, &within, ahead, his(n));
        all.extend(room.chunks_exact(GROUP).enumerate().filter_map(of).flatten().flatten());
    }
    apart(all)
}

fn apart(mut all: Vec<Points>) -> Vec<Points> {
    all.sort_by_key(|of| (of.at, !of.worn));
    let mut free = 0;
    all.retain(|of| {
        let apart = of.at >= free;
        if apart {
            free = of.place().end;
        }
        apart
    });
    all
}
