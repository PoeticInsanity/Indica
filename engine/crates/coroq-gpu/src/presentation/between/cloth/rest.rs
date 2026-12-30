// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;
use std::ops::Range;

use super::limbs::{Rows, rows_of};
use super::rigid::{EIGHT, Lanes, Pose};
use crate::presentation::between::bones::Bone;

const NEAREST: usize = 6;
const ROUNDS: usize = 3;
const APART: usize = 8;
const TOLD_BY: [usize; 3] = [1, 4, 8];
const AT_ONCE: usize = 16;
const LEAST: f64 = 1e-6;
const FARTHEST: f64 = 2.0;

pub(super) type Point = [f32; 3];

#[derive(Debug, PartialEq)]
struct Sample {
    bones: Vec<Bone>,
    rows: Vec<Rows>,
}

#[derive(Debug, PartialEq)]
struct Work {
    round: usize,
    next: usize,
    from: Vec<[Lanes; 3]>,
    to: Vec<Point>,
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Rest {
    points: Vec<Point>,
    samples: Vec<Sample>,
    told_by: usize,
    images: usize,
    work: Option<Work>,
}

type Nearest = [(f32, usize); NEAREST];

fn takes(nearest: &mut Nearest, all: Lanes, (block, but): (usize, usize)) {
    let mut nearer = all.under(Lanes::all(nearest[NEAREST - 1].0)).which();
    let told = all.told();
    while nearer != 0 {
        let lane = nearer.trailing_zeros() as usize;
        nearer &= nearer - 1;
        let (off, other) = (told[lane], block * EIGHT + lane);
        if other == but || off >= nearest[NEAREST - 1].0 {
            continue;
        }
        nearest[NEAREST - 1] = (off, other);
        let mut n = NEAREST - 1;
        while n > 0 && nearest[n].0 < nearest[n - 1].0 {
            nearest.swap(n, n - 1);
            n -= 1;
        }
    }
}

impl Sample {
    fn of(bones: Vec<Bone>) -> Sample {
        let rows = bones.chunks(EIGHT).map(rows_of).collect();
        Sample { bones, rows }
    }

    fn apart(&self, n: usize, block: usize) -> Lanes {
        let (one, others) = (&self.bones[n], &self.rows[block]);
        (0..12).fold(Lanes::all(0.0), |sum, at| {
            let off = others[at] - Lanes::all(one.0[at]);
            sum + off * off
        })
    }
}

fn shared(samples: &[Sample], n: usize, others: impl Iterator<Item = usize> + Clone) -> Point {
    let (mut all, mut by) = ([[0.0f64; 3]; 3], [0.0f64; 3]);
    for Sample { bones, .. } in samples {
        for other in others.clone() {
            let off: [f64; 12] = from_fn(|at| f64::from(bones[n].0[at] - bones[other].0[at]));
            for row in off.as_chunks::<4>().0 {
                for i in 0..3 {
                    by[i] -= row[i] * row[3];
                    (0..3).for_each(|k| all[i][k] += row[i] * row[k]);
                }
            }
        }
    }
    let least = LEAST * (0..3).map(|n| all[n][n]).sum::<f64>() + 1e-12;
    (0..3).for_each(|n| all[n][n] += least);
    let cross = |[a, b, c]: [f64; 3], [x, y, z]: [f64; 3]| [b * z - c * y, c * x - a * z, a * y - b * x];
    let dot = |one: [f64; 3], other: [f64; 3]| (0..3).map(|n| one[n] * other[n]).sum::<f64>();
    let sides = [cross(all[1], all[2]), cross(all[2], all[0]), cross(all[0], all[1])];
    let size = dot(all[0], sides[0]);
    let at: [f64; 3] = from_fn(|n| (0..3).map(|k| sides[k][n] * by[k]).sum::<f64>() / size);
    if dot(at, at) <= FARTHEST * FARTHEST { at.map(|n| n as f32) } else { [0.0; 3] }
}

impl Work {
    fn begins(many: usize) -> Work {
        Work { round: 0, next: 0, from: Vec::new(), to: vec![[0.0; 3]; many] }
    }

    fn nearest(&self, samples: &[Sample], n: usize) -> Nearest {
        let mut nearest = [(f32::INFINITY, n); NEAREST];
        if self.round > 0 {
            let one = self.from[n / EIGHT].map(|at| Lanes::all(at.told()[n % EIGHT]));
            for (block, at) in self.from.iter().enumerate() {
                let off: [Lanes; 3] = from_fn(|k| at[k] - one[k]);
                takes(&mut nearest, off[0] * off[0] + off[1] * off[1] + off[2] * off[2], (block, n));
            }
            return nearest;
        }
        for block in 0..samples[0].rows.len() {
            let off = samples.iter().fold(Lanes::all(0.0), |sum, sample| sum + sample.apart(n, block));
            takes(&mut nearest, off, (block, n));
        }
        nearest
    }

    fn goes_on(&mut self, samples: &[Sample], at_once: usize) -> bool {
        let these: Range<usize> = self.next..(self.next + at_once).min(self.to.len());
        self.next = these.end;
        for n in these {
            let nearest = self.nearest(samples, n);
            let others = nearest.iter().filter(|(off, _)| off.is_finite()).map(|&(_, other)| other);
            self.to[n] = shared(samples, n, others);
        }
        if self.next < self.to.len() {
            return false;
        }
        (self.round, self.next) = (self.round + 1, 0);
        if self.round < ROUNDS {
            let some = |some: &[Point]| from_fn(|k| Lanes::of(from_fn(|lane| some.get(lane).map_or(f32::NAN, |at| at[k]))));
            self.from = self.to.chunks(EIGHT).map(some).collect();
        }
        self.round == ROUNDS
    }
}

impl Rest {
    #[cfg(test)]
    pub(super) fn at(points: Vec<Point>) -> Rest {
        Rest { points, told_by: TOLD_BY[TOLD_BY.len() - 1], ..Rest::default() }
    }

    pub(super) fn points(&self) -> &[Point] {
        &self.points
    }

    pub(super) fn learns(&mut self, now: &Pose, moved: bool) -> bool {
        if self.points.len() != now.len() {
            *self = Rest { samples: vec![Sample::of(now.bones())], told_by: 1, images: usize::from(moved), ..Rest::default() };
            let mut work = Work::begins(now.len());
            while !work.goes_on(&self.samples, now.len()) {}
            self.points = work.to;
            return false;
        }
        if !moved || self.told_by == TOLD_BY[TOLD_BY.len() - 1] {
            return false;
        }
        if let Some(work) = &mut self.work {
            if !work.goes_on(&self.samples, AT_ONCE) {
                return false;
            }
            self.points = self.work.take().map(|work| work.to).unwrap_or_default();
            self.told_by = self.samples.len();
            if self.told_by == TOLD_BY[TOLD_BY.len() - 1] {
                self.samples = Vec::new();
            }
            return true;
        }
        if self.images.is_multiple_of(APART) {
            self.samples.push(Sample::of(now.bones()));
            if TOLD_BY.contains(&self.samples.len()) {
                self.work = Some(Work::begins(now.len()));
            }
        }
        self.images += 1;
        false
    }
}
