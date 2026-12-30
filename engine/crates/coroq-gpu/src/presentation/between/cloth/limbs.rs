// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::rest::{Point, Rest};
use super::rigid::{EIGHT, Lanes, Pose, Rigid, rows_of_eight};
use crate::presentation::between::bones::{Bone, Part, step};

const FLAT: f32 = 1e-6;
const CLEARLY: f32 = 0.25;
const REMEMBERED: f32 = 0.9;
const AT_FIRST: usize = 8;
const MOVED: f32 = 1e-4;
const TURN: f32 = 0.05;
const FAR_OFF: f32 = 0.04;
pub(super) const TURNS: usize = 16;
const NONE: usize = usize::MAX;

pub(super) type Limb = (u32, usize);
pub(super) type Rows = [Lanes; 12];

#[derive(Clone, Copy)]
pub(super) struct Worn<'a> {
    pub(super) first: u32,
    pub(super) part: &'a Part,
}

pub(super) struct Limbs {
    bodies: Vec<usize>,
    order: Vec<u16>,
    firsts: Vec<u32>,
    went: Vec<Rows>,
    moved: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Hung {
    pub(super) limbs: Vec<Option<Limb>>,
    pub(super) back: Vec<Rigid>,
    pub(super) by: Vec<u16>,
    pub(super) changed: usize,
}

#[derive(Debug, Default, PartialEq)]
struct Memory {
    bodies: Vec<usize>,
    order: Vec<u16>,
    looks: usize,
    waits: usize,
    slots: Vec<usize>,
    off: Vec<Lanes>,
    rest: Rest,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Kept(Arc<Mutex<Memory>>);

impl Kept {
    fn memory(&self) -> MutexGuard<'_, Memory> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn knows(&self, many: usize) -> bool {
        let memory = self.memory();
        memory.slots.len() == many && memory.looks >= AT_FIRST
    }

    #[cfg(test)]
    pub(super) fn resting_at(points: Vec<Point>) -> Kept {
        Kept(Arc::new(Mutex::new(Memory { rest: Rest::at(points), ..Memory::default() })))
    }

    #[cfg(test)]
    pub(super) fn rests(&self) -> Vec<Point> {
        self.memory().rest.points().to_vec()
    }
}

impl PartialEq for Kept {
    fn eq(&self, other: &Kept) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || *self.memory() == *other.memory()
    }
}

fn hung_from(slot: usize, among: &Limbs, limbs: &mut Vec<Option<Limb>>, back: &mut Vec<Rigid>, taken: &mut [u16]) -> u16 {
    if taken[slot] == 0
        && let Some(its) = among.back(slot)
        && let Ok(at) = u16::try_from(limbs.len())
    {
        limbs.push(Some(among.name(slot)));
        back.push(its);
        taken[slot] = at;
    }
    taken[slot]
}

pub(super) fn rows_of(some: &[Bone]) -> Rows {
    match some.first_chunk() {
        Some(eight) => rows_of_eight(eight),
        None => rows_of_eight(&from_fn(|n| some.get(n).cloned().unwrap_or(Bone([f32::NAN; 12])))),
    }
}

pub(super) fn steps(each: &[Option<[Bone; 2]>]) -> Vec<Rigid> {
    let mut steps = Vec::with_capacity(each.len().next_multiple_of(EIGHT));
    let none = Bone([f32::NAN; 12]);
    for some in each.chunks(EIGHT) {
        let side =
            |side: usize| rows_of_eight(&from_fn(|n| some.get(n).and_then(Option::as_ref).map_or(&none, |both| &both[side]).clone()));
        let went = went(&side(0), &side(1)).map(Lanes::told);
        steps.extend((0..some.len()).map(|lane| Rigid::of(&Bone(from_fn(|at| went[at][lane]))).unwrap_or(Rigid::STILL)));
    }
    steps
}

#[inline(always)]
fn dot([a, b, c]: [Lanes; 3], [x, y, z]: [Lanes; 3]) -> Lanes {
    (a * x).and(b, y).and(c, z)
}

#[inline(always)]
fn cross([a, b, c]: [Lanes; 3], [x, y, z]: [Lanes; 3]) -> [Lanes; 3] {
    [b * z - c * y, c * x - a * z, a * y - b * x]
}

fn went(was: &Rows, now: &Rows) -> Rows {
    let row = |of: &Rows, row: usize| from_fn::<_, 3, _>(|n| of[4 * row + n]);
    let push = |of: &Rows| from_fn::<_, 3, _>(|n| of[4 * n + 3]);
    let [a, b, c] = [0, 1, 2].map(|n| row(was, n));
    let sides = [cross(b, c), cross(c, a), cross(a, b)];
    let size = dot(a, sides[0]);
    let by = (size * size).at_most(FLAT * FLAT).chosen(Lanes::all(f32::NAN), size).one_over();
    let back: [[Lanes; 3]; 3] = from_fn(|row| from_fn(|n| sides[n][row] * by));
    let pushed = back.map(|row| -dot(row, push(was)));
    from_fn(|at| {
        let turn = row(now, at / 4);
        if at % 4 == 3 { dot(turn, pushed) + now[at] } else { dot(turn, from_fn(|k| back[k][at % 4])) }
    })
}

struct Step {
    turned: [Lanes; 9],
    from: [Lanes; 3],
    to: [Lanes; 3],
}

impl Step {
    fn of(Bone(was): &Bone, Bone(now): &Bone, at: Point) -> Step {
        let carried = |bone: &[f32; 12]| from_fn(|n| Lanes::all((0..3).map(|k| bone[4 * n + k] * at[k]).sum::<f32>() + bone[4 * n + 3]));
        let turned = from_fn(|n| Lanes::all((0..3).map(|k| now[4 * (n / 3) + k] * was[4 * (n % 3) + k]).sum()));
        Step { turned, from: carried(was), to: carried(now) }
    }

    #[inline(always)]
    fn off(&self, went: &Rows) -> Lanes {
        let (mut along, mut far) = (Lanes::all(0.0), Lanes::all(0.0));
        for row in 0..3 {
            let turn = [went[4 * row], went[4 * row + 1], went[4 * row + 2]];
            along = along + dot(turn, [self.turned[3 * row], self.turned[3 * row + 1], self.turned[3 * row + 2]]);
            let gone = dot(turn, self.from) + went[4 * row + 3] - self.to[row];
            far = far.and(gone, gone);
        }
        let turned = Lanes::all(3.0) - along;
        far.and(turned.under(Lanes::all(0.0)).chosen(Lanes::all(0.0), turned), Lanes::all(TURN * TURN))
    }
}

impl Memory {
    fn begins(&mut self, limbs: &Limbs, nodes: usize) {
        self.bodies.clone_from(&limbs.bodies);
        self.order.clone_from(&limbs.order);
        (self.looks, self.waits) = (0, 0);
        self.slots = vec![NONE; nodes];
        self.off = vec![Lanes::all(0.0); nodes * limbs.went.len()];
    }

    fn sees_from_elsewhere(&mut self) {
        (self.looks, self.waits) = (0, AT_FIRST);
        self.off.fill(Lanes::all(0.0));
    }

    fn looks_at(&mut self, n: usize, limbs: &Limbs, was: &Bone, now: &Bone) -> bool {
        let (many, step) = (limbs.went.len(), Step::of(was, now, self.rest.points()[n]));
        let (mut least, all) = ((f32::INFINITY, NONE), &mut self.off[n * many..][..many]);
        for (block, (sum, went)) in all.iter_mut().zip(&limbs.went).enumerate() {
            let off = step.off(went);
            let off = off.at_most(FAR_OFF).chosen(off, Lanes::all(FAR_OFF));
            *sum = off.and(*sum, Lanes::all(REMEMBERED));
            if sum.under(Lanes::all(least.0)).which() != 0 {
                let each = sum.told().into_iter().enumerate().map(|(lane, off)| (off, block * EIGHT + lane));
                least = each.fold(least, |known, other| if other.0 < known.0 { other } else { known });
            }
        }
        let slot = self.slots[n];
        let known = if slot == NONE { f32::NAN } else { all[slot / EIGHT].told()[slot % EIGHT] };
        let clearly = !known.is_finite() || self.waits == 0 && least.0 < CLEARLY * known;
        let another = least.1 != NONE && least.1 != slot && clearly;
        if another {
            self.slots[n] = least.1;
        }
        another && slot != NONE
    }
}

impl Limbs {
    pub(super) fn of<'a>(worn: impl Iterator<Item = Worn<'a>>) -> Limbs {
        let mut limbs = Limbs { bodies: Vec::new(), order: Vec::new(), firsts: Vec::new(), went: Vec::new(), moved: 0.0 };
        for Worn { first, part } in worn {
            limbs.bodies.push(part.now.len());
            limbs.firsts.push(first);
            for (now, was) in part.now.chunks(EIGHT).zip(part.was.chunks(EIGHT)) {
                let rows = [was, now].map(rows_of);
                let off = (0..12).fold(Lanes::all(0.0), |sum, at| {
                    let off = rows[1][at] - rows[0][at];
                    sum.and(off, off)
                });
                limbs.moved += if now.len() == EIGHT { off.sum() } else { step(now, was) };
                limbs.went.push(went(&rows[0], &rows[1]));
            }
        }
        limbs
    }

    pub(super) fn in_the_order_of(mut self, names: &[u16]) -> Limbs {
        self.order = names.to_vec();
        self
    }

    fn name(&self, slot: usize) -> Limb {
        let mut n = slot;
        for (&first, many) in self.firsts.iter().zip(&self.bodies) {
            let many = many.next_multiple_of(EIGHT);
            if n < many {
                return (first, n);
            }
            n -= many;
        }
        (u32::MAX, n)
    }

    fn back(&self, slot: usize) -> Option<Rigid> {
        let went = &self.went[slot / EIGHT];
        Some(Rigid::of(&Bone(from_fn(|at| went[at].told()[slot % EIGHT])))?.undone())
    }

    pub(super) fn carry(&self, was: &Pose, now: &Pose, kept: &Kept) -> Hung {
        let (mut memory, many) = (kept.memory(), now.len());
        if memory.slots.len() != many || memory.bodies != self.bodies || memory.order != self.order {
            memory.begins(self, many);
        }
        let mut hung = Hung { limbs: vec![None], back: vec![Rigid::STILL], by: vec![0; many], changed: 0 };
        let moved = self.moved > MOVED * self.bodies.iter().sum::<usize>() as f32;
        let begun = memory.slots.iter().any(|&slot| slot != NONE);
        if moved || !begun {
            if memory.rest.learns(now, moved) {
                memory.sees_from_elsewhere();
            }
            let looks = memory.looks;
            let each = if begun && looks >= AT_FIRST { TURNS } else { 1 };
            for block in (0..many.div_ceil(EIGHT)).filter(|block| (block + looks).is_multiple_of(each)) {
                let bones = [was, now].map(|pose| pose.bones_at(block));
                for n in block * EIGHT..many.min((block + 1) * EIGHT) {
                    let [was, now] = [0, 1].map(|side| &bones[side][n % EIGHT]);
                    hung.changed += usize::from(memory.looks_at(n, self, was, now));
                }
            }
            memory.looks += usize::from(moved);
            memory.waits = memory.waits.saturating_sub(usize::from(moved));
        }
        let mut taken = vec![0; self.went.len() * EIGHT];
        for (by, &slot) in hung.by.iter_mut().zip(&memory.slots).filter(|(_, slot)| **slot != NONE) {
            *by = hung_from(slot, self, &mut hung.limbs, &mut hung.back, &mut taken);
        }
        hung
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_exactly_with_a_limb_is_never_nearer_than_with_it() {
        let turned = |by: f32| {
            let ((s, c), (t, d)) = (by.sin_cos(), (1.7 * by).sin_cos());
            Bone([c, -s * d, s * t, 0.0, s, c * d, -c * t, 0.0, 0.0, t, d, 0.0])
        };
        let mut least = f32::INFINITY;
        for n in 0..4_000 {
            let [was, now] = [0.0, 0.01].map(|by| turned(n as f32 * 0.137 + by));
            let went = went(&rows_of_eight(&from_fn(|_| was.clone())), &rows_of_eight(&from_fn(|_| now.clone())));
            least = Step::of(&was, &now, [0.0; 3]).off(&went).told().into_iter().fold(least, f32::min);
        }
        assert!((0.0..1e-6).contains(&least), "{least}");
    }
}
