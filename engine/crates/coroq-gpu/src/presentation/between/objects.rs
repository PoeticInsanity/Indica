// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
pub(super) mod tests;

use std::array::from_fn;

use smallvec::SmallVec;

use super::camera::Camera;
use super::next_body::{Follow, Nearest};
use super::given::Given;
use super::{Block, Image, Lent, Patch, Seen, Why};
use crate::host::FastMap;

pub(super) const NAMES: &[u32] = &[282];

pub(super) const EYE: u64 = 0xC0;
const PLACE: usize = 12;
pub(super) const POSE: usize = 64;
const POSES: usize = 2 * POSE;
const FARTHEST: f64 = 8.0;
const WIDEST: f64 = 2.0;
const STILLEST: f64 = 1e-6;
const SQUARE: f64 = 1e-3;
const SAME_PLACE: f64 = 0.01;
const REACH: f64 = 3.0;
const SCALES: std::ops::RangeInclusive<f64> = 0.1..=10.0;
const SIZES: std::ops::RangeInclusive<f64> = 1e-3..=1e3;
const OUT_OF_SIGHT: f64 = 1e5;
pub(super) const STILL: Vector = [0.0; 3];
pub(super) const ROWS: usize = 48;

pub(super) type Vector = [f64; 3];
pub(super) type Turn = [Vector; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose([f32; 16]);

fn floats<const BYTES: usize>(of: impl Fn(usize) -> f32) -> [u8; BYTES] {
    let mut bytes = [0; BYTES];
    bytes.as_chunks_mut().0.iter_mut().enumerate().for_each(|(n, to)| *to = of(n).to_le_bytes());
    bytes
}

impl Pose {
    pub(super) fn of(bytes: &[u8]) -> Pose {
        let of = bytes[..POSE].as_chunks().0;
        Pose(from_fn(|n| f32::from_le_bytes(of[n])))
    }

    pub(super) fn bytes(&self) -> [u8; POSE] {
        floats(|n| self.0[n])
    }

    pub(super) fn standing(axes: [[f32; 3]; 3], place: Vector) -> Pose {
        Pose(from_fn(|n| match (n / 4, n % 4) {
            (3, 3) => 1.0,
            (_, 3) => 0.0,
            (3, n) => place[n] as f32,
            (row, n) => axes[row][n],
        }))
    }

    pub(super) fn axis(&self, row: usize) -> [f32; 3] {
        from_fn(|n| self.0[4 * row + n])
    }

    pub(super) fn of_rows(rows: &[u8]) -> Pose {
        let of = rows[..ROWS].as_chunks().0;
        let at = |row: usize, n: usize| f32::from_le_bytes(of[4 * row + n]);
        Pose(from_fn(|n| if n % 4 == 3 { f32::from(u8::from(n == 15)) } else { at(n % 4, n / 4) }))
    }

    pub(super) fn rows(&self) -> [u8; ROWS] {
        floats(|n| self.0[n % 4 * 4 + n / 4])
    }

    pub(super) fn of_axes(rows: &[u8]) -> Pose {
        let of = rows[..ROWS].as_chunks().0;
        let at = |row: usize, n: usize| f32::from_le_bytes(of[4 * row + n]);
        Pose(from_fn(|n| match (n / 4, n % 4) {
            (3, 3) => 1.0,
            (3, n) => at(n, 3),
            (_, 3) => 0.0,
            (row, n) => at(row, n),
        }))
    }

    pub(super) fn axes(&self) -> [u8; ROWS] {
        floats(|n| self.0[if n % 4 == 3 { 12 + n / 4 } else { n }])
    }

    pub(super) fn same(&self, other: &Pose) -> bool {
        self.0.map(f32::to_bits) == other.0.map(f32::to_bits)
    }

    fn turn_bits(&self) -> [u32; 9] {
        from_fn(|n| self.0[n / 3 * 4 + n % 3].to_bits())
    }

    pub(super) fn turn(&self) -> Turn {
        from_fn(|row| from_fn(|n| self.0[4 * row + n].into()))
    }

    pub(super) fn place(&self) -> Vector {
        from_fn(|n| self.0[12 + n].into())
    }

    pub(super) fn is_a_place(&self) -> bool {
        let turn = self.turn();
        turn.map(length).iter().all(|scale| SCALES.contains(scale)) && square(turn).is_some() && length(self.place()) < OUT_OF_SIGHT
    }

    pub(super) fn has_axes(&self) -> bool {
        self.turn().map(length).iter().all(|scale| SIZES.contains(scale)) && length(self.place()) < OUT_OF_SIGHT
    }

    pub(super) fn turned(mut self, by: &Turn) -> Pose {
        for (row, axis) in product(&self.turn(), by).into_iter().enumerate() {
            axis.into_iter().enumerate().for_each(|(n, value)| self.0[4 * row + n] = value as f32);
        }
        self
    }

    fn at(mut self, other: &Pose) -> Pose {
        self.0[12..].copy_from_slice(&other.0[12..]);
        self
    }

    pub(super) fn pushed(mut self, by: Vector) -> Pose {
        for (n, by) in by.into_iter().enumerate().filter(|&(_, by)| by != 0.0) {
            self.0[12 + n] = (f64::from(self.0[12 + n]) + by) as f32;
        }
        self
    }
}

pub(super) struct Moved {
    pub(super) from: Vector,
    pub(super) push: Vector,
    pub(super) spin: Option<Turn>,
    pub(super) with_the_body: bool,
    turned: Pose,
}

impl Moved {
    pub(super) fn shown(&self, pose: &Pose, back: Vector) -> Pose {
        self.turned.at(pose).pushed(less(self.push, back))
    }
}

pub(super) fn moved_by(push: Vector, spin: Option<&Turn>) -> f64 {
    let turned = |spin: &Turn| {
        let sum: f64 = (0..3).map(|n| spin[n][n]).sum();
        ((sum - 1.0) / 2.0).clamp(-1.0, 1.0).acos()
    };
    length(push) + REACH * spin.map_or(0.0, turned)
}

#[derive(Default)]
pub(super) struct Shown(FastMap<[u32; 9], SmallVec<[Moved; 1]>>, f64, bool, Vec<Given>, Option<Nearest>);

impl Shown {
    pub(super) fn widest_step(&self) -> f64 {
        self.1
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn has_the_body(&self) -> bool {
        self.2
    }

    pub(super) fn nearest_to_the_body(&self) -> Option<Nearest> {
        self.4
    }

    pub(super) fn with_the_body(&mut self) -> Vec<Given> {
        std::mem::take(&mut self.3)
    }

    pub(super) fn once_posed_again(&mut self, again: Shown) {
        self.1 = self.1.max(again.1);
        for (turn, all) in again.0 {
            let known = self.0.entry(turn).or_default();
            known.retain(|known| !all.iter().any(|moved| length(less(known.from, moved.from)) <= SAME_PLACE));
            known.extend(all);
        }
    }

    pub(super) fn of(&self, pose: &Pose, eye: Option<Vector>) -> Option<&Moved> {
        let from = less(pose.place(), eye?);
        self.0.get(&pose.turn_bits())?.iter().find(|moved| length(less(from, moved.from)) <= SAME_PLACE)
    }

    pub(super) fn apart(&self) -> impl Iterator<Item = &Moved> {
        let first = |all: &[Moved], n: usize| !all[..n].iter().any(|other| length(less(all[n].from, other.from)) <= SAME_PLACE);
        self.0.values().flat_map(move |all| (0..all.len()).filter(move |&n| first(all, n)).map(move |n| &all[n]))
    }
}

pub(super) type Own = FastMap<u64, Pose>;

struct Card<'a> {
    at: u64,
    view: u64,
    bytes: &'a [u8],
}

type Eyes = FastMap<u64, Vector>;

fn read<'a>(image: &Image<'_>, wanted: &[(u64, usize, u64)], room: &'a mut Lent) -> Result<(Vec<Card<'a>>, Eyes), Why> {
    let mut views: Vec<u64> = wanted.iter().map(|&(.., view)| view).filter(|&view| view != 0).collect();
    views.sort_unstable();
    views.dedup();
    let eyes = views.iter().map(|view| (view + EYE, PLACE));
    let pieces: Vec<_> = eyes.chain(wanted.iter().map(|&(at, len, _)| (at, len))).collect();
    *room = image.bytes(&pieces).ok_or(Why::Unread)?;
    let (places, mut rest) = room.split_at(PLACE * views.len());
    let eye = |place: &[u8]| from_fn(|n| f32::from_le_bytes(from_fn(|k| place[4 * n + k])).into());
    let eyes = views.into_iter().zip(places.chunks_exact(PLACE).map(eye)).collect();
    let cards = wanted.iter().map(|&(at, len, view)| {
        let (bytes, more) = rest.split_at(len);
        rest = more;
        Card { at, view, bytes }
    });
    Ok((cards.collect(), eyes))
}

fn poses(card: &Block) -> usize {
    match card.len as usize {
        POSES.. => POSES,
        POSE.. => POSE,
        _ => 0,
    }
}

pub(super) fn patches(
    image: &Image<'_>, seen: &Seen, ahead: f32, camera: &Camera, own: Option<&Own>, out: &mut Vec<Patch>,
) -> Result<Shown, Why> {
    let mut shown = Shown::default();
    if ahead == 0.0 && camera.shift == [0.0; 3] {
        return Ok(shown);
    }
    let again = camera.body.as_ref().is_some_and(Follow::is_told_again);
    let mut put = |at: u64, was: &[u8], now: &[u8]| {
        if again || was != now {
            out.push(Patch { at, was: was.into(), now: now.into() });
        }
    };
    let [flown, shift] = [camera.moved, camera.shift].map(|by| by.map(f64::from));
    let ahead = f64::from(ahead);
    let wanted = seen.objects.iter().map(|(_, card, view)| (card.at, poses(card), *view)).filter(|&(_, len, _)| len != 0);
    let mut room = Lent::default();
    let (cards, eyes) = read(image, &wanted.collect::<Vec<_>>(), &mut room)?;
    let (hand, mut lone) = (Hand::of(camera), Vec::new());
    let stands = |card: &Card<'_>, body: &Follow| body.stands_as(&Pose::of(card.bytes), eyes.get(&card.view).copied());
    let body = camera.body.as_ref().filter(|body| cards.iter().any(|card| stands(card, body)));
    shown.2 = body.is_some();
    if let Some(told) = camera.body.as_ref().filter(|_| body.is_none()) {
        shown.4 = told.nearest(cards.iter().map(|card| (Pose::of(card.bytes), eyes.get(&card.view).copied())));
    }
    let from = |view: u64| (view, if camera.blocks.contains(&view) { shift } else { STILL }, eyes.get(&view).copied());
    let mut seen_from = from(0);
    for Card { at, view, bytes } in cards {
        if view != seen_from.0 {
            seen_from = from(view);
        }
        let (_, back, eye) = seen_from;
        let now = Pose::of(bytes);
        if bytes.len() < POSES {
            lone.push((at, now, eye, back, view));
            continue;
        }
        let held = Pose::of(&bytes[POSE..]);
        let before = own.and_then(|own| own.get(&at)).copied().unwrap_or(held);
        let (mut turned, mut push) = (now, STILL);
        let known = body.and_then(|body| body.carries(&now, &before, eye));
        if known.is_some() || ahead != 0.0 && !now.same(&before) && (ahead == -1.0 || !jumps(&now, &before, flown, eye)) {
            let (by, spin) = known.unwrap_or_else(|| onward(&now, &before, ahead, hand.as_ref()));
            (turned, push) = (spin.map_or(now, |spin| now.turned(&spin)), by);
            let with_the_body = known.is_some();
            if with_the_body {
                shown.3.push((NAMES[0], Block { at, len: POSES as u32 }, view));
            }
            shown.1 = shown.1.max(moved_by(push, spin.as_ref()));
            if let Some(eye) = eye {
                let from = less(now.place(), eye);
                shown.0.entry(now.turn_bits()).or_default().push(Moved { from, push, spin, with_the_body, turned });
            }
        }
        let now = if ahead == -1.0 { before.pushed(less(STILL, back)) } else { turned.pushed(less(push, back)) };
        put(at, bytes, [now.bytes(), held.pushed(less(STILL, back)).bytes()].as_flattened());
    }
    for (at, now, eye, back, view) in lone {
        let still = || now.pushed(less(STILL, back));
        let moved = shown.of(&now, eye);
        let with_the_body = moved.is_some_and(|moved| moved.with_the_body);
        put(at, &now.bytes(), &moved.map_or_else(still, |moved| moved.shown(&now, back)).bytes());
        if with_the_body {
            shown.3.push((NAMES[0], Block { at, len: POSE as u32 }, view));
        }
    }
    Ok(shown)
}

pub(super) fn before(
    image: &Image<'_>, seen: &Seen, camera: &Camera, shown: &Shown, known: Option<&Own>, out: &mut Vec<Patch>,
) -> Result<Own, Why> {
    let mut own = Own::default();
    if shown.is_empty() {
        return Ok(own);
    }
    let new = |card: &Block| poses(card) == POSES && !known.is_some_and(|known| known.contains_key(&card.at));
    let two = seen.objects.iter().filter(|(_, card, view)| new(card) && camera.blocks.contains(view));
    let wanted: Vec<_> = two.map(|(_, card, view)| (card.at + POSE as u64, POSE, *view)).collect();
    let mut room = Lent::default();
    let (cards, eyes) = read(image, &wanted, &mut room)?;
    for Card { at, view, bytes } in cards {
        let before = Pose::of(bytes);
        if let Some(moved) = shown.of(&before, eyes.get(&view).copied()) {
            out.push(Patch { at, was: bytes.into(), now: moved.shown(&before, STILL).bytes().into() });
            own.insert(at - POSE as u64, before);
        }
    }
    Ok(own)
}

pub(super) fn jumps(now: &Pose, before: &Pose, flown: Vector, eye: Option<Vector>) -> bool {
    let from = before.place();
    let push = less(now.place(), from);
    let far = |push: Vector| length(push).is_nan() || length(push) > FARTHEST;
    far(push) && far(less(push, flown)) || eye == Some(from)
}

pub(super) struct Hand {
    turned: f64,
    flown: Vector,
    shift: Vector,
    former: Turn,
    from: Turn,
    back: Turn,
}

impl Hand {
    pub(super) fn of(camera: &Camera) -> Option<Hand> {
        let turned = camera.turned().filter(|_| camera.goes.towards_the_next().is_some())?;
        let (flown, shift) = (camera.moved.map(f64::from), camera.half_the_way());
        let [former, from, now] = [camera.former, camera.from, camera.now].map(|turn| turn.map(|row| row.map(f64::from)));
        Some(Hand { turned, flown, shift, former, from, back: from_fn(|row| from_fn(|n| now[n][row])) })
    }

    pub(super) fn holds(&self, now: &Pose, before: &Pose, ahead: f64) -> Option<(Vector, Option<Turn>)> {
        let seen = |pose: &Pose, moved: Vector, turn: &Turn| (pose.turned(turn), through(from_fn(|n| pose.place()[n] + moved[n]), turn));
        let ((now_seen, at), (before_seen, from)) = (seen(now, STILL, &self.from), seen(before, self.flown, &self.former));
        let (step, turned) = (less(at, from), roll(&now_seen, &before_seen)?.1);
        let in_the_world = length(less(now.place(), before.place())) + roll(now, before)?.1;
        if turned > self.turned / 2.0 || length(step) + turned > in_the_world / 2.0 {
            return None;
        }
        let there = through(from_fn(|n| at[n] + ahead * step[n]), &self.back);
        let on = spin(&now_seen, &before_seen, ahead).map_or(self.from, |on| product(&self.from, &on));
        Some((from_fn(|n| there[n] + self.shift[n] - now.place()[n]), Some(product(&on, &self.back))))
    }
}

pub(super) fn onward(now: &Pose, before: &Pose, ahead: f64, hand: Option<&Hand>) -> (Vector, Option<Turn>) {
    let in_the_world = || (less(now.place(), before.place()).map(|step| step * ahead), spin(now, before, ahead));
    hand.and_then(|hand| hand.holds(now, before, ahead)).unwrap_or_else(in_the_world)
}

pub(super) fn spin(now: &Pose, before: &Pose, ahead: f64) -> Option<Turn> {
    if now.turn_bits() == before.turn_bits() {
        return None;
    }
    let (axis, angle) = roll(now, before)?;
    (STILLEST..=WIDEST).contains(&angle).then(|| about(axis, angle * ahead))
}

fn roll(now: &Pose, before: &Pose) -> Option<(Vector, f64)> {
    let (now, before) = (square(now.turn())?, square(before.turn())?);
    let step = product(&from_fn(|row| from_fn(|n| before[n][row])), &now);
    if dot(cross(step[0], step[1]), step[2]) < 0.5 {
        return None;
    }
    let axis = [step[1][2] - step[2][1], step[2][0] - step[0][2], step[0][1] - step[1][0]];
    let (sine, cosine) = (length(axis) / 2.0, (step[0][0] + step[1][1] + step[2][2] - 1.0) / 2.0);
    Some((axis.map(|n| n / (2.0 * sine)), sine.atan2(cosine)))
}

fn about([x, y, z]: Vector, angle: f64) -> Turn {
    let (s, c) = angle.sin_cos();
    let k = 1.0 - c;
    [
        [c + x * x * k, x * y * k + z * s, x * z * k - y * s],
        [x * y * k - z * s, c + y * y * k, y * z * k + x * s],
        [x * z * k + y * s, y * z * k - x * s, c + z * z * k],
    ]
}

fn square(turn: Turn) -> Option<Turn> {
    let lengths = turn.map(length);
    let axes: Turn = from_fn(|row| turn[row].map(|n| n / lengths[row]));
    let right = |a: usize, b: usize| dot(axes[a], axes[b]).abs() <= SQUARE;
    (right(0, 1) && right(0, 2) && right(1, 2)).then_some(axes)
}

pub(super) fn product(a: &Turn, b: &Turn) -> Turn {
    from_fn(|row| from_fn(|n| (0..3).map(|k| a[row][k] * b[k][n]).sum()))
}

fn through(v: Vector, turn: &Turn) -> Vector {
    from_fn(|n| (0..3).map(|k| v[k] * turn[k][n]).sum())
}

pub(super) fn less(a: Vector, b: Vector) -> Vector {
    from_fn(|n| a[n] - b[n])
}

pub(super) fn dot(a: Vector, b: Vector) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

fn cross(a: Vector, b: Vector) -> Vector {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub(super) fn length(of: Vector) -> f64 {
    dot(of, of).sqrt()
}
