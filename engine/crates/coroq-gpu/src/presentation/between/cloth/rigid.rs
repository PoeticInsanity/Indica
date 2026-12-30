// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::*;
use std::array::from_fn;
use std::ops::{Add, Mul, Neg, Sub};
use std::sync::Arc;

use super::limbs::Hung;
use super::{Node, OFF_ONE};
use crate::presentation::between::bones::{Bone, STRAIGHT};

pub(super) const EIGHT: usize = 8;
const STILL: Node = [0, 0, 0, 0x3C00];
const TURNS_ALONE: f32 = 0.15;
const SLIDES_ALONE: f32 = 0.25;
const LEAPS: f32 = 2.0;
const BESIDE_AT_MOST: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rigid(pub(super) [f32; EIGHT]);

impl Rigid {
    pub(super) const STILL: Rigid = Rigid([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0]);

    pub(super) fn of(bone: &Bone) -> Option<Rigid> {
        let turn = turn_of(bone);
        let size = turn.iter().map(|n| n * n).sum::<f32>().sqrt().copysign(turn[3]);
        let [x, y, z, w] = turn.map(|n| n / size);
        let [a, b, c] = [3, 7, 11].map(|n| 0.5 * bone.0[n]);
        let push = [w * a + b * z - c * y, w * b + c * x - a * z, w * c + a * y - b * x, -(a * x + b * y + c * z)];
        let all: [f32; EIGHT] = from_fn(|n| if n < 4 { [x, y, z, w][n] } else { push[n - 4] });
        all.iter().all(|n| n.is_finite()).then_some(Rigid(all))
    }

    pub(super) fn undone(&self) -> Rigid {
        let [x, y, z, w, a, b, c, d] = self.0;
        Rigid([-x, -y, -z, w, -a, -b, -c, d])
    }
}

fn turn_of(Bone(b): &Bone) -> [f32; 4] {
    let at = |row: usize, column: usize| b[4 * row + column];
    let squares = [
        1.0 + at(0, 0) - at(1, 1) - at(2, 2),
        1.0 - at(0, 0) + at(1, 1) - at(2, 2),
        1.0 - at(0, 0) - at(1, 1) + at(2, 2),
        1.0 + at(0, 0) + at(1, 1) + at(2, 2),
    ];
    let most = (0..4).max_by(|&one, &other| squares[one].total_cmp(&squares[other])).unwrap_or(3);
    let sums = [at(1, 0) + at(0, 1), at(2, 0) + at(0, 2), at(2, 1) + at(1, 2)];
    let aside = [at(2, 1) - at(1, 2), at(0, 2) - at(2, 0), at(1, 0) - at(0, 1)];
    match most {
        0 => [squares[0], sums[0], sums[1], aside[0]],
        1 => [sums[0], squares[1], sums[2], aside[1]],
        2 => [sums[1], sums[2], squares[2], aside[2]],
        _ => [aside[0], aside[1], aside[2], squares[3]],
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Lanes(__m256);

type Four = [Lanes; 4];

impl Lanes {
    #[inline(always)]
    pub(super) fn of(of: [f32; EIGHT]) -> Lanes {
        Lanes(unsafe { _mm256_loadu_ps(of.as_ptr()) })
    }

    #[inline(always)]
    pub(super) fn all(of: f32) -> Lanes {
        Lanes(unsafe { _mm256_set1_ps(of) })
    }

    #[inline(always)]
    pub(super) fn told(self) -> [f32; EIGHT] {
        let mut told = [0.0; EIGHT];
        unsafe { _mm256_storeu_ps(told.as_mut_ptr(), self.0) };
        told
    }

    #[inline(always)]
    pub(super) fn and(self, by: Lanes, other: Lanes) -> Lanes {
        Lanes(unsafe { _mm256_fmadd_ps(by.0, other.0, self.0) })
    }

    #[inline(always)]
    pub(super) fn sum(self) -> f32 {
        self.told().iter().sum()
    }

    #[inline(always)]
    fn root(self) -> Lanes {
        Lanes(unsafe { _mm256_sqrt_ps(self.0) })
    }

    #[inline(always)]
    pub(super) fn one_over(self) -> Lanes {
        Lanes(unsafe { _mm256_div_ps(Lanes::all(1.0).0, self.0) })
    }

    #[inline(always)]
    pub(super) fn under(self, most: Lanes) -> Lanes {
        Lanes(unsafe { _mm256_cmp_ps::<_CMP_LT_OQ>(self.0, most.0) })
    }

    #[inline(always)]
    pub(super) fn at_most(self, most: f32) -> Lanes {
        Lanes(unsafe { _mm256_cmp_ps::<_CMP_LE_OQ>(self.0, Lanes::all(most).0) })
    }

    #[inline(always)]
    pub(super) fn chosen(self, then: Lanes, otherwise: Lanes) -> Lanes {
        Lanes(unsafe { _mm256_blendv_ps(otherwise.0, then.0, self.0) })
    }

    #[inline(always)]
    pub(super) fn which(self) -> u32 {
        unsafe { _mm256_movemask_ps(self.0) as u32 }
    }
}

impl PartialEq for Lanes {
    #[inline(always)]
    fn eq(&self, other: &Lanes) -> bool {
        self.told() == other.told()
    }
}

impl Add for Lanes {
    type Output = Lanes;
    #[inline(always)]
    fn add(self, other: Lanes) -> Lanes {
        Lanes(unsafe { _mm256_add_ps(self.0, other.0) })
    }
}

impl Sub for Lanes {
    type Output = Lanes;
    #[inline(always)]
    fn sub(self, other: Lanes) -> Lanes {
        Lanes(unsafe { _mm256_sub_ps(self.0, other.0) })
    }
}

impl Mul for Lanes {
    type Output = Lanes;
    #[inline(always)]
    fn mul(self, other: Lanes) -> Lanes {
        Lanes(unsafe { _mm256_mul_ps(self.0, other.0) })
    }
}

impl Neg for Lanes {
    type Output = Lanes;
    #[inline(always)]
    fn neg(self) -> Lanes {
        Lanes(unsafe { _mm256_xor_ps(self.0, Lanes::all(-0.0).0) })
    }
}

#[inline(always)]
fn times([a, b, c, d]: Four, [x, y, z, w]: Four) -> Four {
    [d * x + a * w + b * z - c * y, d * y - a * z + b * w + c * x, d * z + a * y - b * x + c * w, d * w - a * x - b * y - c * z]
}

#[inline(always)]
fn undone([x, y, z, w]: Four) -> Four {
    [-x, -y, -z, w]
}

#[inline(always)]
fn dot([a, b, c, d]: Four, [x, y, z, w]: Four) -> Lanes {
    a * x + b * y + c * z + d * w
}

#[inline(always)]
fn sum(one: Four, by: Lanes, other: Four) -> Four {
    from_fn(|n| one[n] + by * other[n])
}

#[inline(always)]
fn squares_of([x, y, z, _]: Four) -> Lanes {
    Lanes::all(8.0) * (x * x + y * y + z * z)
}

fn turned_over(rows: [__m256; EIGHT]) -> [__m256; EIGHT] {
    let twos: [__m256; EIGHT] = from_fn(|n| {
        let (one, other) = (rows[n & !1], rows[n | 1]);
        unsafe { if n % 2 == 0 { _mm256_unpacklo_ps(one, other) } else { _mm256_unpackhi_ps(one, other) } }
    });
    let fours: [__m256; EIGHT] = from_fn(|n| {
        let at = (n & 4) + (n >> 1 & 1);
        let (one, other) = (twos[at], twos[at + 2]);
        unsafe { if n % 2 == 0 { _mm256_shuffle_ps::<0x44>(one, other) } else { _mm256_shuffle_ps::<0xEE>(one, other) } }
    });
    from_fn(|n| {
        let (one, other) = (fours[n & 3], fours[(n & 3) + 4]);
        unsafe { if n < 4 { _mm256_permute2f128_ps::<0x20>(one, other) } else { _mm256_permute2f128_ps::<0x31>(one, other) } }
    })
}

pub(super) fn rows_of_eight(bones: &[Bone; EIGHT]) -> [Lanes; 12] {
    let from = |at: usize| turned_over(from_fn(|n| unsafe { _mm256_loadu_ps(bones[n].0[at..at + EIGHT].as_ptr()) }));
    let (first, last) = (from(0), from(4));
    from_fn(|at| Lanes(if at < EIGHT { first[at] } else { last[at - 4] }))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Eight {
    turn: Four,
    push: Four,
}

impl Eight {
    pub(super) fn of(nodes: &[Node]) -> Option<Eight> {
        let node = |n: usize| nodes.get(n).unwrap_or(&STILL);
        let told = turned_over(from_fn(|n| unsafe { _mm256_cvtph_ps(_mm_loadu_si128(node(n).as_ptr().cast())) })).map(Lanes);
        let (turn, push): (Four, Four) = (from_fn(|n| told[2 * n]), from_fn(|n| told[2 * n + 1]));
        let size = dot(turn, turn).root();
        let is_one =
            size.at_most(1.0 + OFF_ONE).which() & (-size).at_most(OFF_ONE - 1.0).which() & dot(push, push).at_most(f32::MAX).which();
        let by = size.one_over();
        (is_one == 0xFF).then(|| Eight { turn: turn.map(|n| n * by), push: push.map(|n| n * by) })
    }

    #[inline(always)]
    fn of_each(each: [&Rigid; EIGHT]) -> Eight {
        let told = turned_over(each.map(|one| Lanes::of(one.0).0)).map(Lanes);
        Eight { turn: from_fn(|n| told[n]), push: from_fn(|n| told[4 + n]) }
    }

    fn all_as(&self, lane: usize) -> Eight {
        let all = |of: Lanes| Lanes::all(of.told()[lane]);
        Eight { turn: self.turn.map(all), push: self.push.map(all) }
    }

    #[inline(always)]
    fn undone(&self) -> Eight {
        Eight { turn: undone(self.turn), push: undone(self.push) }
    }

    #[inline(always)]
    fn then(&self, next: &Eight) -> Eight {
        let push = sum(times(next.push, self.turn), Lanes::all(1.0), times(next.turn, self.push));
        Eight { turn: times(next.turn, self.turn), push }
    }

    #[inline(always)]
    fn sound(&self) -> Eight {
        let size = dot(self.turn, self.turn).root().one_over();
        let [turn, push] = [self.turn, self.push].map(|four| four.map(|n| n * size));
        Eight { turn, push: sum(push, -dot(turn, push), turn) }
    }

    #[inline(always)]
    fn further_by(&self, step: &Eight, ahead: Lanes) -> Eight {
        let [none, one] = [0.0, 1.0].map(Lanes::all);
        let by = step.turn[3].chosen(-ahead, ahead);
        let onward = Eight { turn: sum([none, none, none, one - ahead], by, step.turn), push: step.push.map(|n| n * by) };
        self.then(&onward).sound()
    }

    #[inline(always)]
    fn alone_since(&self, before: &Eight, back: &Eight) -> Eight {
        back.then(&before.undone()).then(self)
    }

    #[inline(always)]
    fn squares(&self) -> [Lanes; 2] {
        let [x, y, z, _] = self.place();
        [squares_of(self.turn), x * x + y * y + z * z]
    }

    fn beside(&self, before: &Eight, back: &Eight, ahead: f32) -> (Eight, u32) {
        let alone = self.alone_since(before, back);
        let [turned, slid] = alone.squares();
        let far = turned * Lanes::all(0.5 / (TURNS_ALONE * TURNS_ALONE)) + slid * Lanes::all(1.0 / (SLIDES_ALONE * SLIDES_ALONE));
        let ahead = Lanes::all(ahead);
        let by = far.at_most(1.0).chosen(ahead, ahead * far.one_over());
        (self.further_by(&alone, by), Lanes::all(LEAPS).under(far).which())
    }

    pub(super) fn nodes(&self) -> ([Node; EIGHT], u32) {
        let told = from_fn(|n| if n % 2 == 0 { self.turn[n / 2] } else { self.push[n / 2] }.0);
        let node = |row: __m256| {
            let mut node = [0u32; 4];
            unsafe { _mm_storeu_si128(node.as_mut_ptr().cast(), _mm256_cvtps_ph::<_MM_FROUND_TO_NEAREST_INT>(row)) };
            node
        };
        (turned_over(told).map(node), (dot(self.turn, self.turn) + dot(self.push, self.push)).at_most(f32::MAX).which())
    }

    fn place(&self) -> Four {
        times(self.push, undone(self.turn)).map(|n| n + n)
    }

    #[inline(always)]
    fn squares_since(&self, before: &Eight) -> [Lanes; 2] {
        let (to, from) = (self.place(), before.place());
        let [x, y, z]: [Lanes; 3] = from_fn(|n| to[n] - from[n]);
        [squares_of(times(self.turn, undone(before.turn))), x * x + y * y + z * z]
    }

    pub(super) fn step_since(&self, before: &Eight) -> [f32; EIGHT] {
        let [turned, slid] = self.squares_since(before);
        (turned + slid).told()
    }

    pub(super) fn further(&self, before: &Eight, ahead: f32) -> Eight {
        self.with_the_step([before, self], ahead)
    }

    fn towards(&self, next: &Eight, part: f32) -> Eight {
        self.with_the_step([self, next], part)
    }

    #[inline(always)]
    fn with_the_step(&self, [from, to]: [&Eight; 2], ahead: f32) -> Eight {
        let ([one, half], ahead) = ([1.0, 0.5].map(Lanes::all), Lanes::all(ahead));
        let step = from.undone().then(to);
        let Eight { turn, push } = self.further_by(&step, ahead);
        let straight = times(sum(self.place(), ahead, sum(to.place(), -one, from.place())), turn).map(|n| n * half);
        let is_straight = squares_of(step.turn).at_most(3.0 * STRAIGHT);
        Eight { turn, push: from_fn(|n| is_straight.chosen(straight[n], push[n])) }
    }

    fn bones(&self) -> [Bone; EIGHT] {
        let ([x, y, z, w], [a, b, c, _]) = (self.turn, self.place());
        let (one, two) = (Lanes::all(1.0), Lanes::all(2.0));
        let told = [
            one - two * (y * y + z * z),
            two * (x * y - z * w),
            two * (x * z + y * w),
            a,
            two * (x * y + z * w),
            one - two * (x * x + z * z),
            two * (y * z - x * w),
            b,
            two * (x * z - y * w),
            two * (y * z + x * w),
            one - two * (x * x + y * y),
            c,
        ]
        .map(Lanes::told);
        from_fn(|n| Bone(from_fn(|at| told[at][n])))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Pose {
    many: usize,
    eights: Arc<[Eight]>,
}

impl Pose {
    pub(super) fn of(nodes: &[Node]) -> Option<Pose> {
        let mut eights = Vec::with_capacity(nodes.len().div_ceil(EIGHT));
        for nodes in nodes.chunks(EIGHT) {
            eights.push(Eight::of(nodes)?);
        }
        Some(Pose { many: nodes.len(), eights: eights.into() })
    }

    pub(super) fn len(&self) -> usize {
        self.many
    }

    fn with<'a>(&'a self, before: &'a Pose) -> impl Iterator<Item = (&'a Eight, &'a Eight)> {
        self.eights.iter().zip(before.eights.iter())
    }

    pub(super) fn steps_since(&self, before: &Pose) -> Arc<[f32]> {
        let mut steps = Vec::with_capacity(self.eights.len() * EIGHT);
        self.with(before).for_each(|(now, before)| steps.extend_from_slice(&now.step_since(before)));
        steps.truncate(self.many);
        steps.into()
    }

    pub(super) fn leaps_since(&self, before: &Pose, most: f32) -> Option<usize> {
        let mut leaps = 0;
        for (now, before) in self.with(before) {
            let [turned, slid] = now.squares_since(before);
            if slid.at_most(most).which() != 0xFF {
                return None;
            }
            leaps += EIGHT - (turned + slid).at_most(most).which().count_ones() as usize;
        }
        Some(leaps)
    }

    pub(super) fn further(&self, before: &Pose, ahead: f32, as_told: &[Node], leap: &[usize]) -> Vec<Node> {
        let next: Vec<Eight> = self.with(before).map(|(now, before)| now.further(before, ahead)).collect();
        let mut nodes = nodes_of(next.iter().copied(), as_told);
        for (n, &one) in leap.iter().enumerate() {
            nodes[one] = (n < BESIDE_AT_MOST).then(|| self.with_the_nearest(before, &next, one, leap)).flatten().unwrap_or(as_told[one]);
        }
        nodes
    }

    pub(super) fn towards(&self, next: &Pose, part: f32, as_told: &[Node]) -> Vec<Node> {
        nodes_of(self.with(next).map(|(now, next)| now.towards(next, part)), as_told)
    }

    fn with_the_nearest(&self, before: &Pose, next: &[Eight], n: usize, leap: &[usize]) -> Option<Node> {
        let hung = before.eights[n / EIGHT].all_as(n % EIGHT);
        let each = before.eights.iter().enumerate().flat_map(|(at, eight)| {
            let off = hung.step_since(eight);
            (0..EIGHT).map(move |lane| (off[lane], at * EIGHT + lane))
        });
        let others = each.filter(|(_, other)| *other < self.many && leap.binary_search(other).is_err());
        let (_, nearest) = others.min_by(|(one, _), (other, _)| one.total_cmp(other))?;
        let at = nearest / EIGHT;
        let went = self.eights[at].undone().then(&next[at]).all_as(nearest % EIGHT);
        let (nodes, sound) = self.eights[n / EIGHT].then(&went).sound().nodes();
        (sound >> (n % EIGHT) & 1 == 1).then_some(nodes[n % EIGHT])
    }

    fn each<'a>(&'a self, before: &'a Pose, hung: &'a Hung) -> impl Iterator<Item = (&'a Eight, &'a Eight, Eight)> {
        self.with(before).zip(eights_of(&hung.by, &hung.back)).map(|((now, before), back)| (now, before, back))
    }

    pub(super) fn beside_their_limbs(&self, before: &Pose, hung: &Hung, ahead: f32) -> (Vec<Eight>, usize) {
        let (mut beside, mut leap) = (Vec::with_capacity(self.eights.len()), 0);
        for (now, before, back) in self.each(before, hung) {
            let (there, leaps) = now.beside(before, &back, ahead);
            beside.push(there);
            leap += leaps.count_ones() as usize;
        }
        (beside, leap)
    }

    pub(super) fn bones_at(&self, eight: usize) -> [Bone; EIGHT] {
        self.eights[eight].bones()
    }

    pub(super) fn bones(&self) -> Vec<Bone> {
        let mut bones = Vec::with_capacity(self.eights.len() * EIGHT);
        self.eights.iter().for_each(|eight| bones.extend(eight.bones()));
        bones.truncate(self.many);
        bones
    }
}

fn eights_of<'a>(by: &'a [u16], all: &'a [Rigid]) -> impl Iterator<Item = Eight> + 'a {
    by.chunks(EIGHT).map(|by| Eight::of_each(from_fn(|n| &all[usize::from(by.get(n).copied().unwrap_or(0))])))
}

pub(super) fn carried(beside: &[Eight], by: &[u16], goes: &[Rigid], as_told: &[Node]) -> Vec<Node> {
    nodes_of(beside.iter().zip(eights_of(by, goes)).map(|(there, goes)| there.then(&goes).sound()), as_told)
}

fn nodes_of(eights: impl Iterator<Item = Eight>, as_told: &[Node]) -> Vec<Node> {
    let mut all = Vec::with_capacity(as_told.len().next_multiple_of(EIGHT));
    for eight in eights {
        let (mut nodes, sound) = eight.nodes();
        if sound != 0xFF {
            let unsound = (0..EIGHT).filter(|n| sound >> n & 1 == 0);
            unsound.for_each(|n| nodes[n] = as_told.get(all.len() + n).copied().unwrap_or(STILL));
        }
        all.extend_from_slice(&nodes);
    }
    all.truncate(as_told.len());
    all
}
