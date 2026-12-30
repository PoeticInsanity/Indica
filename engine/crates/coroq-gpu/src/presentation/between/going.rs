// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;

use super::bones::{self, Bone, Motion};
use super::objects::{EYE, POSE, Pose, ROWS, Vector, length, less};
use super::{Drawn, Image, Patch, Seen, instances};
use crate::host::FastMap;

const HALF_A_SCREEN: f64 = 720.0;
const USUAL_ZOOM: f64 = 2.144;
const NEAREST: f64 = 0.5;
const A_SHADOW_FALLS_NEARER: f64 = 2.0;
const REACHES: f64 = 3.0;
const A_BODY: [[f64; 2]; 3] = [[-0.7, 0.7], [-0.7, 0.7], [0.0, 1.8]];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Going {
    pub(crate) from: u64,
    pub(crate) to: u64,
    pub(crate) points: f32,
    pub(crate) of_a_lot: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Goings {
    each: Vec<Going>,
    reach: Vec<u64>,
}

impl Goings {
    pub(crate) fn of(mut each: Vec<Going>) -> Goings {
        each.sort_unstable_by_key(|going| (going.from, going.to));
        let furthest = |so_far: &mut u64, going: &Going| {
            *so_far = going.to.max(*so_far);
            Some(*so_far)
        };
        let reach = each.iter().scan(0, furthest).collect();
        Goings { each, reach }
    }

    pub(crate) fn furthest(&self, (from, to): (u64, u64)) -> f32 {
        let before = self.each.partition_point(|going| going.from < to);
        let there = (0..before).rev().take_while(|&n| self.reach[n] > from).filter(|&n| self.each[n].to > from);
        there.map(|n| self.each[n].points).fold(0.0, f32::max)
    }

    pub(crate) fn furthest_of_a_lot(&self) -> f32 {
        self.each.iter().filter(|going| going.of_a_lot).map(|going| going.points).fold(0.0, f32::max)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum What {
    Pose(u64),
    Before,
    Rows(u64),
    RowsOfBoth,
    SeenFrom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Known {
    from: u64,
    to: u64,
    what: What,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Pose(u64),
    Row,
    Before,
    SeenFrom,
    Untold,
}

impl Known {
    fn part(&self, at: u64) -> (Part, u64, u64) {
        const ROW: u64 = ROWS as u64;
        let of = |step: u64, parts: &[(Part, u64)]| {
            let start = self.from + (at - self.from) / step * step;
            let mut from = start;
            for &(part, len) in parts {
                if at < from + len {
                    return (part, from, from + len);
                }
                from += len;
            }
            (Part::Untold, from, start + step)
        };
        match self.what {
            What::Pose(view) => (Part::Pose(view), self.from, self.to),
            What::Before => (Part::Before, self.from, self.to),
            What::SeenFrom => (Part::SeenFrom, self.from, self.to),
            What::Rows(step) => of(step, &[(Part::Row, ROW)]),
            What::RowsOfBoth => of(2 * POSE as u64, &[(Part::Row, ROW), (Part::Before, ROW)]),
        }
    }
}

struct AllKnown {
    each: Vec<Known>,
    reach: Vec<u64>,
}

impl AllKnown {
    fn of(seen: &Seen) -> AllKnown {
        let mut each = Vec::new();
        let mut is = |from: u64, len: u64, what: What| each.push(Known { from, to: from + len, what });
        for &(_, card, view) in &seen.objects {
            if card.len as usize >= POSE {
                is(card.at, POSE as u64, What::Pose(view));
            }
            if card.len as usize >= 2 * POSE {
                is(card.at + POSE as u64, POSE as u64, What::Before);
            }
        }
        for (lot, held) in instances::lots(seen) {
            match held {
                Some(held) => {
                    is(lot.at, lot.len.into(), What::Rows(POSE as u64));
                    is(held, lot.len.into(), What::Before);
                }
                None => is(lot.at, lot.len.into(), What::RowsOfBoth),
            }
        }
        seen.constants.iter().chain(&seen.views).for_each(|(_, block, _)| is(block.at, block.len.into(), What::SeenFrom));
        seen.alone.iter().for_each(|(_, lot, _)| is(lot.at, lot.len.into(), What::Rows(POSE as u64)));
        each.sort_unstable();
        each.dedup();
        let reach = each.iter().scan(0, |so_far: &mut u64, known| {
            *so_far = known.to.max(*so_far);
            Some(*so_far)
        });
        AllKnown { reach: reach.collect(), each }
    }

    fn part(&self, at: u64) -> (Part, u64, u64) {
        let before = self.each.partition_point(|known| known.from <= at);
        let mut around = (0..before).rev().take_while(|&n| self.reach[n] > at).map(|n| self.each[n]);
        let next = self.each.get(before).map_or(u64::MAX, |known| known.from);
        around.find(|known| known.to > at).map_or((Part::Untold, at, next), |known| known.part(at))
    }
}

struct Sees {
    minus: Vector,
    zoom: f64,
}

impl Sees {
    fn points(&self, step: f64, place: Vector) -> f32 {
        let away = length(from_fn(|n| place[n] + self.minus[n])) / A_SHADOW_FALLS_NEARER;
        let points = step / if away < NEAREST { NEAREST } else { away } * self.zoom * HALF_A_SCREEN;
        if points.is_nan() { f32::INFINITY } else { points as f32 }
    }
}

fn step(was: &Pose, now: &Pose) -> f64 {
    let (was_turned, now_turned) = (was.turn(), now.turn());
    let turned: f64 = (0..3).map(|row| length(less(now_turned[row], was_turned[row])).powi(2)).sum();
    length(less(now.place(), was.place())) + REACHES * (turned / 2.0).sqrt()
}

fn bent(was: &[Bone], now: &[Bone]) -> f64 {
    let corner = |n: usize| from_fn(|axis| A_BODY[axis][n >> axis & 1]);
    let of_one = |(was, now): (&Bone, &Bone)| {
        let since = Motion::of(&now.since(was));
        (0..8).map(|n| length(since.carries(corner(n)))).fold(0.0, f64::max)
    };
    was.iter().zip(now).filter(|(was, now)| was != now).map(of_one).fold(0.0, f64::max)
}

type Eyes = FastMap<u64, Vector>;

fn eyes(image: &Image<'_>, views: impl Iterator<Item = u64>) -> Option<Eyes> {
    let mut views: Vec<u64> = views.filter(|&view| view != 0).collect();
    views.sort_unstable();
    views.dedup();
    const PLACE: usize = 12;
    let asked: Vec<_> = views.iter().map(|view| (view + EYE, PLACE)).collect();
    let mut room = vec![0; PLACE * views.len()];
    if !views.is_empty() && !(image.read_all)(&asked, &mut room) {
        return None;
    }
    let eye = |place: &[u8; PLACE]| from_fn(|n| f32::from_le_bytes(from_fn(|k| place[4 * n + k])).into());
    Some(views.into_iter().zip(room.as_chunks::<PLACE>().0.iter().map(eye)).collect())
}

fn parts_that_go_on(known: &AllKnown, patch: &Patch, mut goes: impl FnMut(Part, u64, u64, &[u8], &[u8])) {
    let end = patch.at + patch.now.len() as u64;
    let mut at = patch.at;
    while at < end {
        let (part, from, to) = known.part(at);
        let to = to.min(end);
        let bytes = (at - patch.at) as usize..(to - patch.at) as usize;
        if patch.stays() {
            goes(Part::Untold, at, to, &[], &[]);
        } else if patch.was[bytes.clone()] != patch.now[bytes.clone()] {
            let any_of_it = matches!(part, Part::Before | Part::SeenFrom);
            let part = if from < at && !any_of_it { Part::Untold } else { part };
            goes(part, at, to, &patch.was[bytes.clone()], &patch.now[bytes]);
        }
        at = to;
    }
}

impl Drawn {
    pub(crate) fn goings(&self, image: &Image<'_>, seen: &Seen, patches: &[&[Patch]]) -> Option<Goings> {
        let minus = self.camera.minus.map(f64::from);
        let zoom = Some(self.camera.lenses[0].scale[1]).filter(|&zoom| zoom > 0.0).unwrap_or(USUAL_ZOOM);
        let sees = Sees { minus, zoom };
        let known = AllKnown::of(seen);
        let room = bones::room(seen).map_or(0..0, |room| room.at..room.at + u64::from(room.len));
        let (mut each, mut posed) = (Vec::new(), Vec::new());
        let mut goes = |from: u64, to: u64, points: f32, of_a_lot: bool| each.push(Going { from, to, points, of_a_lot });
        let patches = patches.iter().flat_map(|patches| patches.iter());
        for patch in patches.filter(|patch| !(room.contains(&patch.at) && patch.at + patch.now.len() as u64 <= room.end)) {
            parts_that_go_on(&known, patch, |part, from, to, was, now| match part {
                Part::Before | Part::SeenFrom => {}
                Part::Pose(view) if was.len() == POSE => posed.push((from, view, [was, now].map(Pose::of))),
                Part::Row if was.len() == ROWS => {
                    let [was, now] = [was, now].map(Pose::of_axes);
                    goes(from, to, sees.points(step(&was, &now), was.place()), true);
                }
                _ => goes(from, to, f32::INFINITY, false),
            });
        }
        let bodies = self.bones.that_go_on(image, seen, bent)?;
        let views: FastMap<u64, u64> = seen.objects.iter().map(|&(_, card, view)| (card.at, view)).collect();
        let (stand, nowhere): (Vec<_>, Vec<_>) = bodies.into_iter().partition(|&(_, of, _)| of != 0);
        let mut stood = vec![0; POSE * stand.len()];
        if !stand.is_empty() && !(image.read_all)(&stand.iter().map(|&(_, of, _)| (of, POSE)).collect::<Vec<_>>(), &mut stood) {
            return None;
        }
        let view_of = |of: u64| views.get(&of).copied().unwrap_or(0);
        let eyes = eyes(image, posed.iter().map(|&(_, view, _)| view).chain(stand.iter().map(|&(_, of, _)| view_of(of))))?;
        let place = |pose: &Pose, view: u64| {
            let eye = eyes.get(&view).copied().unwrap_or(sees.minus);
            less(pose.place(), eye)
        };
        for (from, view, [was, now]) in posed {
            goes(from, from + POSE as u64, sees.points(step(&was, &now), place(&was, view)), false);
        }
        let stood = stand.into_iter().zip(stood.as_chunks::<POSE>().0);
        let stood = stood.map(|((card, of, bent), pose)| (card, sees.points(bent, place(&Pose::of(pose), view_of(of)))));
        for (card, points) in stood.chain(nowhere.into_iter().map(|(card, ..)| (card, f32::INFINITY))) {
            goes(card.at, card.at + u64::from(card.len), points, false);
        }
        Some(Goings::of(each))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::Block;

    const CARD: u64 = 0x1000;
    const LOT: u64 = 0x2000;
    const VIEW: u64 = 0x9000;

    fn pose(place: [f32; 3]) -> Vec<u8> {
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        Pose::standing(axes, place.map(f64::from)).bytes().to_vec()
    }

    fn rows(place: [f32; 3]) -> Vec<u8> {
        Pose::of(&pose(place)).axes().to_vec()
    }

    fn block(at: u64, len: usize) -> Block {
        Block { at, len: len as u32 }
    }

    fn seen() -> Seen {
        Seen {
            objects: vec![(282, block(CARD, 2 * POSE), VIEW), (282, block(CARD + 0x100, POSE), VIEW)],
            instances: vec![(717, block(LOT, 2 * POSE), LOT + 0x100), (1004, block(LOT + 0x200, 4 * POSE), 0)],
            alone: vec![(717, block(LOT + 0x400, POSE), 0)],
            ..Seen::default()
        }
    }

    fn parts(patch: &Patch) -> Vec<(Part, u64, u64)> {
        let mut parts = Vec::new();
        parts_that_go_on(&AllKnown::of(&seen()), patch, |part, from, to, _, _| parts.push((part, from, to)));
        parts
    }

    fn changed(at: u64, len: usize) -> Patch {
        Patch { at, was: vec![0; len].into(), now: vec![1; len].into() }
    }

    #[test]
    fn what_a_change_is_of_is_found_by_the_names_the_title_gives() {
        let (pose, rows) = (POSE as u64, ROWS as u64);
        assert_eq!(parts(&changed(CARD, 2 * POSE)), [(Part::Pose(VIEW), CARD, CARD + pose), (Part::Before, CARD + pose, CARD + 2 * pose)]);
        assert_eq!(parts(&changed(CARD + 0x100, POSE)), [(Part::Pose(VIEW), CARD + 0x100, CARD + 0x140)]);
        assert_eq!(parts(&changed(LOT + 0x40, ROWS)), [(Part::Row, LOT + 0x40, LOT + 0x40 + rows)]);
        assert_eq!(parts(&changed(LOT + 0x140, ROWS)), [(Part::Before, LOT + 0x140, LOT + 0x140 + rows)]);
        let both = LOT + 0x200 + 2 * pose;
        assert_eq!(parts(&changed(both, 2 * ROWS)), [(Part::Row, both, both + rows), (Part::Before, both + rows, both + 2 * rows)]);
        assert_eq!(parts(&changed(LOT + 0x400, ROWS)), [(Part::Row, LOT + 0x400, LOT + 0x400 + rows)]);
    }

    #[test]
    fn what_is_of_nothing_known_or_of_a_part_of_it_is_not_told() {
        let untold = |patch: Patch| parts(&patch).into_iter().filter(|(part, ..)| *part == Part::Untold).map(|(_, from, to)| to - from).sum::<u64>();
        assert_eq!(untold(changed(0x100, 32)), 32);
        assert_eq!(untold(changed(CARD - 16, 16 + POSE)), 16, "beside a card");
        assert_eq!(untold(changed(CARD + 16, 16)), 16, "the middle of a card");
        assert_eq!(untold(Patch { at: CARD, was: Default::default(), now: vec![1; POSE].into() }), POSE as u64, "nobody knows what it was");
        assert_eq!(untold(Patch { at: 0x100, was: vec![1; 32].into(), now: vec![1; 32].into() }), 0, "it stays");
    }

    #[test]
    fn where_it_is_seen_from_goes_on_alone_and_no_other_constant_does() {
        let (view, lamps) = (block(VIEW, 0x1E0), block(VIEW + 0x1000, 0x400));
        let seen = Seen { constants: vec![(18, view, 0)], views: vec![(33, lamps, 0)], ..seen() };
        let of = |at: u64| {
            let mut parts = Vec::new();
            parts_that_go_on(&AllKnown::of(&seen), &changed(at, 16), |part, _, _, _, _| parts.push(part));
            parts
        };
        assert_eq!([of(VIEW), of(VIEW + 0x1D0), of(VIEW + 0x1200)], [const { [Part::SeenFrom] }; 3]);
        assert_eq!([of(VIEW + 0x200), of(VIEW - 16), of(VIEW + 0x1400)], [const { [Part::Untold] }; 3], "of nothing anyone names");
    }

    #[test]
    fn a_step_is_as_wide_as_it_is_seen() {
        let sees = Sees { minus: [-10.0, 0.0, 0.0], zoom: 2.0 };
        let of = |x: f32, by: f32| {
            let [was, now] = [[x, 0.0, 0.0], [x, by, 0.0]].map(|place| Pose::of_axes(&rows(place)));
            sees.points(step(&was, &now), was.place())
        };
        let near = of(30.0, 0.1);
        assert!((near - 0.1 / 10.0 * 2.0 * 720.0).abs() < 1e-3, "twice as wide as at its twenty metres: {near}");
        assert!((of(50.0, 0.1) - near / 2.0).abs() < 1e-3);
        assert_eq!(of(30.0, 0.0), 0.0);
        assert_eq!(sees.points(1.0, [f64::NAN; 3]), f32::INFINITY);
        let turned = Pose::standing([[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], [0.0; 3]);
        assert!(step(&Pose::of(&pose([0.0; 3])), &turned) > REACHES);
    }

    #[test]
    fn bones_go_as_far_as_the_point_they_carry_furthest() {
        let still = Bone([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        let mut pushed = still;
        pushed.0[3] = 0.25;
        assert_eq!(bent(&[still, still], &[still, pushed]), 0.25);
        assert_eq!(bent(&[still], &[still]), 0.0);
        let mut turned = still;
        (turned.0[0], turned.0[2]) = (0.0, 1.0);
        assert!(bent(&[still], &[turned]) > 1.8);
    }

    #[test]
    fn the_furthest_of_all_that_meets_a_place_is_found() {
        let going = |from, to, points| Going { from, to, points, of_a_lot: points > 5.0 };
        let goings = Goings::of(vec![going(0, 1000, 1.0), going(300, 310, 7.0), going(100, 110, 3.0), going(105, 120, 2.0)]);
        assert_eq!(goings.furthest((0, 100)), 1.0);
        assert_eq!(goings.furthest((109, 111)), 3.0);
        assert_eq!(goings.furthest((110, 111)), 2.0);
        assert_eq!(goings.furthest((500, 600)), 1.0, "behind shorter ones that begin later");
        assert_eq!([goings.furthest((1000, 2000)), goings.furthest_of_a_lot()], [0.0, 7.0]);
    }
}
