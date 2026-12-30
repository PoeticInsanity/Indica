// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::_rdtsc;
use std::fmt;
use std::ops::RangeInclusive;

use super::eye::turned;
use super::lens::{Lens, Margins};
use super::turning::{Axes, Vector, axes, dot};

pub(super) const ACROSS: usize = 128;
pub(super) const DOWN: usize = 72;
const NEAR_AND_FAR: usize = 0x6D0;
const LEAST_AHEAD: f64 = 0.05;
const LEAST_LEVEL: f64 = 0.2;
const LEAST_BEYOND: f32 = 1e-3;
const HALF_A_CELL: f64 = 0.5;

pub(super) type Image = [[f32; ACROSS]; DOWN];
type Aside = [[f32; DOWN]; ACROSS];

#[repr(C)]
pub(super) struct Lent {
    pub(super) at: *mut f32,
    pub(super) pitch: u32,
}

impl Lent {
    pub(super) unsafe fn takes(&self, image: &Image) {
        let pitch = self.pitch as usize;
        if self.at.is_null() || pitch < size_of::<[f32; ACROSS]>() {
            return;
        }
        for (down, row) in image.iter().enumerate() {
            unsafe { std::ptr::copy_nonoverlapping(row.as_ptr(), self.at.wrapping_byte_add(down * pitch), ACROSS) };
        }
    }
}

#[derive(Clone, Copy)]
struct Cells {
    from: f64,
    step: f64,
    count: usize,
}

impl Cells {
    fn of(lens: Lens) -> [Cells; 2] {
        let [left, right, up, down] = lens.edges();
        let across = Cells { from: -left, step: (left + right) / ACROSS as f64, count: ACROSS };
        [across, Cells { from: up, step: -(up + down) / DOWN as f64, count: DOWN }]
    }

    fn edges(self, cell: usize) -> [f64; 2] {
        [cell, cell + 1].map(|edge| self.from + self.step * edge as f64)
    }

    fn ends(self) -> [f64; 2] {
        [self.from, self.from + self.step * self.count as f64]
    }

    fn farthest_and_nearest(self, cell: usize) -> [f64; 2] {
        let [one, other] = self.edges(cell);
        [one.abs().max(other.abs()), if one * other < 0.0 { 0.0 } else { one.abs().min(other.abs()) }]
    }

    fn around(self, from: f64, to: f64) -> Option<RangeInclusive<usize>> {
        let [one, other] = [from, to].map(|at| (at - self.from) / self.step);
        let (first, last) = ((one.min(other) - HALF_A_CELL).floor(), (one.max(other) + HALF_A_CELL).floor());
        (first >= 0.0 && last < self.count as f64).then(|| first as usize..=last as usize)
    }
}

pub(super) struct Room {
    aside: Box<Aside>,
    spread: Box<Aside>,
    rows: Box<Image>,
}

fn empty<const N: usize, const M: usize>() -> Box<[[f32; N]; M]> {
    vec![[0.0; N]; M].into_boxed_slice().try_into().unwrap_or_else(|_| unreachable!("as many as asked"))
}

impl Room {
    pub(super) fn new() -> Room {
        Room { aside: empty(), spread: empty(), rows: empty() }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Masks {
    own: Lens,
    wider: Lens,
    axes: Axes,
    by: Margins,
    near: f64,
    unit: f64,
    moves: f64,
}

fn farther<const N: usize>(into: &mut [f32; N], than: &[f32; N]) {
    into.iter_mut().zip(than).for_each(|(into, than)| *into = if *than > *into { *than } else { *into });
}

pub(super) unsafe fn near_and_far(view: usize) -> [f64; 2] {
    unsafe { ((view + NEAR_AND_FAR) as *const [f32; 2]).read() }.map(f64::from)
}

fn one_in_a_cell(near: f64, far: f64) -> Option<f64> {
    (near >= 0.0 && far > near && far.is_finite()).then(|| (far - near) * (far - near) / far)
}

impl Masks {
    pub(super) unsafe fn of(view: usize, by: Margins, moves: f64) -> Option<Masks> {
        let own = unsafe { Lens::of(view) }?;
        let [near, far] = unsafe { near_and_far(view) };
        let unit = one_in_a_cell(near, far)?;
        Some(Masks { own, wider: own.wider(by)?, axes: unsafe { axes(view) }, by, near, unit, moves })
    }

    fn least_level(&self) -> f64 {
        let ([across, down], [right, up, back]) = (Cells::of(self.own).map(Cells::ends), self.axes);
        let ways = [across[0], 0.0, across[1]].into_iter().flat_map(|x| down.map(|y| (x, y)));
        let level = ways.map(|(x, y)| {
            let [a, b, c]: Vector = std::array::from_fn(|k| right[k] * x + up[k] * y - back[k]);
            a.hypot(b) / a.hypot(b).hypot(c)
        });
        level.fold(1.0, f64::min).max(LEAST_LEVEL)
    }

    fn turns(&self, nearest: f64) -> Vec<[Vector; 3]> {
        let shift = (self.moves / nearest).clamp(0.0, 1.0).asin();
        let [left, right, up, down] = self.by.sides().map(|degrees| f64::from(degrees).to_radians() + shift);
        let [left, right] = [left, right].map(|by| by + shift / self.least_level() - shift);
        let ways = [-right, 0.0, left].into_iter().flat_map(|heading| [-down, 0.0, up].map(|pitch| (heading, pitch)));
        ways.map(|(heading, pitch)| turned(&self.axes, heading, pitch).map(|axis| self.axes.map(|own| dot(axis, own)))).collect()
    }

    fn from_there<const N: usize>(turns: &[[Vector; 3]], side: usize, own: [Cells; 2], wide: Cells) -> [Option<RangeInclusive<usize>>; N] {
        let (cells, others) = (own[side], own[1 - side].ends());
        let mut found = ([f64::INFINITY; N], [f64::NEG_INFINITY; N]);
        for ([axes @ .., back], other) in turns.iter().flat_map(|turn| others.map(|other| (turn, other))) {
            let from: Vector = std::array::from_fn(|k| axes[side][k] * cells.from + axes[1 - side][k] * other - back[k]);
            let step = axes[side].map(|along| along * cells.step);
            let at = |edge: usize| {
                let ahead = -(from[2] + step[2] * edge as f64);
                let at = (from[side] + step[side] * edge as f64) / ahead;
                if ahead < LEAST_AHEAD { f64::NAN } else { at }
            };
            let mut edges = [at(0); N];
            edges.iter_mut().enumerate().for_each(|(cell, edge)| *edge = at(cell + 1));
            let mut last = at(0);
            for ((edge, least), most) in edges.into_iter().zip(&mut found.0).zip(&mut found.1) {
                (*least, *most) = if (last + edge).is_nan() {
                    (f64::NEG_INFINITY, f64::INFINITY)
                } else {
                    (least.min(last).min(edge), most.max(last).max(edge))
                };
                last = edge;
            }
        }
        std::array::from_fn(|cell| wide.around(found.0[cell], found.1[cell]))
    }

    pub(super) fn fit(&self, image: &mut Image, room: &mut Room) {
        let (own, wide) = (Cells::of(self.own), Cells::of(self.wider));
        let [near, unit, moves] = [self.near, self.unit, self.moves].map(|metres| metres as f32);
        let square = |cells: Cells, cell: usize, which: usize| cells.farthest_and_nearest(cell)[which].powi(2) as f32;
        let columns: [f32; ACROSS] = std::array::from_fn(|cell| square(wide[0], cell, 0));
        let mut least = [f32::INFINITY; ACROSS];
        for (row, (cells, away)) in image.iter().zip(room.rows.iter_mut()).enumerate() {
            let high = 1.0 + square(wide[1], row, 0);
            for ((away, hides), column) in away.iter_mut().zip(cells).zip(&columns) {
                let far = (near + unit / hides) * (high + column).sqrt() + moves;
                *away = if *hides > 0.0 { far } else { f32::INFINITY };
            }
            least.iter_mut().zip(away.iter()).for_each(|(least, away)| *least = if *away < *least { *away } else { *least });
        }
        let nearest = least.into_iter().fold(f32::INFINITY, f32::min) - moves - 2.0 * near;
        if nearest == f32::INFINITY {
            return;
        }
        for (cell, column) in room.aside.iter_mut().enumerate() {
            column.iter_mut().zip(room.rows.iter()).for_each(|(away, row)| *away = row[cell]);
        }
        let turns = self.turns(f64::from(nearest.max(LEAST_BEYOND)));
        let from: [_; ACROSS] = Masks::from_there(&turns, 0, own, wide[0]);
        for (spread, from) in room.spread.iter_mut().zip(from) {
            spread.fill(if from.is_some() { 0.0 } else { f32::INFINITY });
            from.into_iter().flatten().for_each(|from| farther(spread, &room.aside[from]));
        }
        for (row, cells) in room.rows.iter_mut().enumerate() {
            cells.iter_mut().zip(room.spread.iter()).for_each(|(cell, column)| *cell = column[row]);
        }
        let columns: [f32; ACROSS] = std::array::from_fn(|cell| square(own[0], cell, 1));
        let from: [_; DOWN] = Masks::from_there(&turns, 1, own, wide[1]);
        for (row, (cells, from)) in image.iter_mut().zip(from).enumerate() {
            cells.fill(if from.is_some() { 0.0 } else { f32::INFINITY });
            from.into_iter().flatten().for_each(|from| farther(cells, &room.rows[from]));
            let high = 1.0 + square(own[1], row, 1);
            for (away, column) in cells.iter_mut().zip(&columns) {
                let beyond = *away / (high + column).sqrt();
                *away = unit / if beyond > LEAST_BEYOND { beyond } else { LEAST_BEYOND };
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Fitted {
    pictures: u64,
    hid: u64,
    hide: u64,
    cycles: u64,
}

impl Fitted {
    pub(super) const NONE: Fitted = Fitted { pictures: 0, hid: 0, hide: 0, cycles: 0 };

    pub(super) fn one(&mut self, masks: &Masks, image: &mut Image, room: &mut Room) {
        let hiding = |image: &Image| image.iter().flatten().filter(|hides| **hides > 0.0).count() as u64;
        self.hid += hiding(image);
        let began = unsafe { _rdtsc() };
        masks.fit(image, room);
        self.cycles += unsafe { _rdtsc() }.wrapping_sub(began);
        self.hide += hiding(image);
        self.pictures += 1;
    }
}

impl fmt::Display for Fitted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Fitted { pictures, hid, hide, cycles } = *self;
        let each = pictures.max(1) as f64;
        let [hid, hide] = [hid, hide].map(|cells| 100.0 * cells as f64 / each / (ACROSS * DOWN) as f64);
        let cycles = cycles as f64 / each / 1e6;
        write!(f, "{pictures} pictures in {cycles:.4} million cycles each, {hide:.0}% of the picture behind them for {hid:.0}% found")
    }
}

#[cfg(test)]
impl Masks {
    pub(super) fn hides_from(&self, away: f64) -> f32 {
        (self.unit / away) as f32
    }

    pub(super) fn finds_at(&self, at: [f64; 2]) -> [f64; 2] {
        let [across, down] = Cells::of(self.wider);
        [(at[0] - across.from) / across.step, (at[1] - down.from) / down.step]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENS: Lens = Lens { opening: 50.0, shape: 16.0 / 9.0, aside: [0.0, 0.0] };
    const LEVEL: Axes = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]];
    const NEAR: f64 = 0.1;
    const UNITS: [(f64, f64); 4] = [(1.0, 0.0), (1.0, NEAR), (6999.9, 0.0), (6999.9, NEAR)];

    struct Wall {
        corner: Vector,
        along: [Vector; 2],
    }

    fn less(a: Vector, b: Vector) -> Vector {
        std::array::from_fn(|k| a[k] - b[k])
    }

    impl Wall {
        fn upright(corner: Vector, along: [f64; 2], high: f64) -> Wall {
            Wall { corner, along: [[along[0], along[1], 0.0], [0.0, 0.0, high]] }
        }

        fn is_met(&self, from: Vector, way: Vector) -> f64 {
            let [a, b] = self.along;
            let across = super::super::turning::cross(a, b);
            let away = dot(less(self.corner, from), across) / dot(way, across);
            let met = less(std::array::from_fn(|k| from[k] + away * way[k]), self.corner);
            let within = [a, b].into_iter().all(|side| (0.0..=1.0).contains(&(dot(met, side) / dot(side, side))));
            if away > NEAR && within { away } else { f64::INFINITY }
        }
    }

    fn a_street() -> Vec<Wall> {
        vec![
            Wall::upright([-6.0, 9.0, -2.0], [7.0, 1.0], 7.0),
            Wall::upright([3.5, 5.0, -2.0], [2.0, 6.0], 5.0),
            Wall::upright([-9.0, 4.0, -2.0], [2.5, 3.0], 9.0),
        ]
    }

    struct Eye {
        axes: Axes,
        at: Vector,
        lens: Lens,
    }

    impl Eye {
        fn meets(&self, street: &[Wall], cell: usize, row: usize, [x, y]: [f64; 2]) -> f64 {
            let ([across, down], [right, up, back]) = (Cells::of(self.lens), self.axes);
            let (x, y) = (across.from + across.step * (cell as f64 + x), down.from + down.step * (row as f64 + y));
            let way: Vector = std::array::from_fn(|k| right[k] * x + up[k] * y - back[k]);
            street.iter().map(|wall| wall.is_met(self.at, way)).fold(f64::INFINITY, f64::min)
        }

        fn found(&self, street: &[Wall], (unit, from): (f64, f64)) -> Box<Image> {
            let mut image: Box<Image> = empty();
            for (row, cells) in image.iter_mut().enumerate() {
                for (cell, hides) in cells.iter_mut().enumerate() {
                    *hides = (unit / (self.meets(street, cell, row, [0.5; 2]) - from)) as f32;
                }
            }
            image
        }

        fn hidden_wrongly(&self, street: &[Wall], image: &Image, (unit, from): (f64, f64)) -> usize {
            const IN_A_CELL: [[f64; 2]; 5] = [[0.5, 0.5], [0.02, 0.02], [0.98, 0.02], [0.02, 0.98], [0.98, 0.98]];
            let cells = image.iter().enumerate().flat_map(|(row, cells)| cells.iter().enumerate().map(move |(cell, at)| (row, cell, at)));
            let wrong = |&(row, cell, hides): &(usize, usize, &f32)| {
                let met = IN_A_CELL.map(|at| self.meets(street, cell, row, at)).into_iter().fold(0.0, f64::max);
                f64::from(*hides) > 1.001 * unit / (met - from)
            };
            cells.filter(wrong).count()
        }
    }

    fn hiding(image: &Image) -> usize {
        image.iter().flatten().filter(|hides| **hides > 0.0).count()
    }

    #[test]
    fn nothing_in_sight_is_hidden_wherever_the_camera_may_look_from_by_then() {
        let street = a_street();
        let mut room = Room::new();
        let mut wrong_as_found = 0;
        for (k, (heading, pitch)) in [(0.0, 0.0), (0.35, -0.2), (-0.3, 0.12)].into_iter().enumerate() {
            let axes = turned(&LEVEL, heading, pitch);
            let ways = [([2.0; 4], 0.0), ([2.0; 4], 0.12), ([12.0, 2.0, 5.0, 2.0], 0.0), ([2.0, 21.0, 2.0, 9.0], 0.25)];
            for (way, (by, moves)) in ways.into_iter().enumerate() {
                let unit = UNITS[(k + way) % UNITS.len()];
                let [left, right, up, down] = by;
                let by = Margins::of(left, right, up, down);
                let wider = LENS.wider(by).expect("a view that is known");
                let masks = Masks { own: LENS, wider, axes, by, near: NEAR, unit: unit.0, moves };
                let found = Eye { axes, at: [0.0; 3], lens: wider }.found(&street, unit);
                let mut fitted = found.clone();
                masks.fit(&mut fitted, &mut room);
                let turns = [(left, up), (left, -down), (-right, up), (-right, -down), (0.0, 0.0), (0.5 * left, 0.0), (0.0, -0.7 * down)];
                for (to_left, over) in turns.map(|(to_left, over)| (f64::from(to_left).to_radians(), f64::from(over).to_radians())) {
                    for gone in [[0.0, 0.0], [1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]].map(|[x, z]| [moves * x, 0.0, moves * z]) {
                        let eye = Eye { axes: turned(&axes, to_left, over), at: gone, lens: LENS };
                        assert_eq!(eye.hidden_wrongly(&street, &fitted, unit), 0, "{by}, {moves} m, {to_left} {over} {gone:?}");
                        wrong_as_found += eye.hidden_wrongly(&street, &found, unit);
                    }
                }
            }
        }
        assert!(wrong_as_found > 10_000, "as it was found, it hides what is in sight: {wrong_as_found}");
    }

    #[test]
    fn distances_that_cannot_be_are_not_taken_for_those_of_a_view() {
        assert!(one_in_a_cell(NEAR, 7000.0).is_some_and(|unit| (unit - 6999.8).abs() < 0.01));
        for [near, far] in [[7000.0, NEAR], [NEAR, NEAR], [-1.0, 7000.0], [NEAR, f64::INFINITY], [f64::NAN, 7000.0], [NEAR, f64::NAN]] {
            assert_eq!(one_in_a_cell(near, far), None, "{near} to {far}");
        }
    }

    #[test]
    fn most_of_what_a_wall_hides_stays_hidden_at_rest() {
        let street = a_street();
        let by = Margins::of(2.0, 2.0, 2.0, 2.0);
        let wider = LENS.wider(by).expect("a view that is known");
        let own = hiding(&Eye { axes: LEVEL, at: [0.0; 3], lens: LENS }.found(&street, UNITS[3]));
        let mut kept = Eye { axes: LEVEL, at: [0.0; 3], lens: wider }.found(&street, UNITS[3]);
        Masks { own: LENS, wider, axes: LEVEL, by, near: NEAR, unit: UNITS[3].0, moves: 0.1 }.fit(&mut kept, &mut Room::new());
        assert!(own > 1_000 && 2 * hiding(&kept) > own, "{} of {own}", hiding(&kept));
        let mut nothing: Box<Image> = empty();
        Masks { own: LENS, wider, axes: LEVEL, by, near: NEAR, unit: UNITS[3].0, moves: 0.1 }.fit(&mut nothing, &mut Room::new());
        assert_eq!(hiding(&nothing), 0);
    }

    #[test]
    fn the_card_is_lent_one_row_after_another() {
        let mut image: Box<Image> = empty();
        image.iter_mut().flatten().zip(0u16..).for_each(|(cell, k)| *cell = f32::from(k));
        let mut texture = vec![-1.0f32; 160 * DOWN];
        unsafe { Lent { at: texture.as_mut_ptr(), pitch: 640 }.takes(&image) };
        let rows = texture.chunks(160).zip(image.iter());
        assert!(rows.into_iter().all(|(row, own)| row[..ACROSS] == own[..] && row[ACROSS..].iter().all(|one| *one == -1.0)));
        unsafe { Lent { at: texture.as_mut_ptr(), pitch: 256 }.takes(&empty()) };
        assert_eq!(texture[1], 1.0, "a texture that is not as it was read is left as the title filled it");
    }
}
