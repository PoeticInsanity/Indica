// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
mod tests;

use std::array::from_fn;
use std::sync::OnceLock;

use smallvec::SmallVec;

use super::camera::{Camera, LAMP as LIGHT, LAMPS, angle, carried, traced};
use super::joined::together;
use super::objects::{Hand, Pose, Turn};
use super::{Block, Drawn, Image, Lent, Patch, Seen};
use crate::presentation::middle_image;

pub(crate) const SWITCH: &str = "COROQ_MIDDLE_IMAGE_LAMPS";
pub(crate) const HELD: &str = "COROQ_MIDDLE_IMAGE_LAMPS_HELD";
pub(super) const TABLE: u32 = 634;
const VOLUMES: u32 = 930;

const LAMP: usize = 0x80;
const VOLUME: usize = 0x88;
const AIM: usize = 0x10;
const ACROSS: usize = 0x20;
const DEPTHS: usize = 0x80;
const LIGHT_AIM: usize = 0x14;
const LIGHT_ACROSS: usize = 0x20;
const LIGHT_HEAD: usize = 0x28;
const TRACED_HEAD: usize = 0x2C;
const CORNER: usize = 0x30;
const CENTRE: usize = 0x0C;
pub(crate) const HALO: usize = 4 * CORNER;

const FARTHEST: f64 = 8.0;
const WIDEST: f64 = 2.0;
const REACH: f64 = 0.5;
const SAME_PLACE: f64 = 0.01;
const SQUARE: f64 = 0.01;
const HARDLY: f64 = 2e-3;

type V = [f32; 3];
type Wide = [f64; 3];
type Step = (Wide, Option<Turn>);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stance {
    pub place: [f32; 3],
    pub aim: [f32; 3],
    pub across: [f32; 3],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TitleLamp {
    pub rank: usize,
    pub now: Stance,
    pub before: Stance,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Lamps {
    pub(crate) taken: Vec<TitleLamp>,
    pub(crate) halos: Vec<Block>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Count {
    pub(crate) lamps: usize,
    pub(crate) halos: usize,
    pub(crate) traced: usize,
    pub(crate) held: usize,
    pub(crate) turned: usize,
    pub(crate) on_him: usize,
}

struct Shown {
    rank: usize,
    was: Stance,
    now: Stance,
    push: Wide,
    on_him: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Told {
    All,
    OnHim,
}

pub(crate) fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| middle_image::brings(SWITCH))
}

fn wide(v: V) -> Wide {
    v.map(f64::from)
}

fn less(a: Wide, b: Wide) -> Wide {
    from_fn(|n| a[n] - b[n])
}

fn dot(a: Wide, b: Wide) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Wide, b: Wide) -> Wide {
    from_fn(|n| a[(n + 1) % 3] * b[(n + 2) % 3] - a[(n + 2) % 3] * b[(n + 1) % 3])
}

fn length(v: Wide) -> f64 {
    dot(v, v).sqrt()
}

fn same(a: V, b: V) -> bool {
    a.map(f32::to_bits) == b.map(f32::to_bits)
}

fn pushed(v: V, by: Wide) -> V {
    from_fn(|n| (f64::from(v[n]) + by[n]) as f32)
}

fn row<const N: usize>(bytes: &[u8], at: usize) -> [f32; N] {
    from_fn(|n| f32::from_le_bytes(from_fn(|k| bytes[at + 4 * n + k])))
}

fn put(bytes: &mut [u8], at: usize, values: &[f32]) {
    for (n, value) in values.iter().enumerate() {
        bytes[at + 4 * n..][..4].copy_from_slice(&value.to_le_bytes());
    }
}

impl Stance {
    fn turn(&self) -> Option<[V; 3]> {
        let [aim, across] = [self.aim, self.across].map(wide);
        let [aims, crosses, leans] = [dot(aim, aim) - 1.0, dot(across, across) - 1.0, dot(aim, across)];
        let third = cross(aim, across);
        let square = [aims, crosses, leans].into_iter().all(|off| off.abs() <= SQUARE);
        square.then(|| from_fn(|n| [self.aim[n], self.across[n], third[n] as f32]))
    }

    fn seen_from(&self, minus: V) -> Option<Pose> {
        let turn = self.turn()?;
        let place = from_fn(|n| f64::from(self.place[n]) + f64::from(minus[n]));
        Some(Pose::standing(from_fn(|axis| turn.map(|row| row[axis])), place))
    }
}

impl TitleLamp {
    fn poses(&self, camera: &Camera) -> Option<[Pose; 2]> {
        Some([self.now.seen_from(camera.minus)?, self.before.seen_from(camera.minus)?])
    }

    fn moves(&self) -> bool {
        self.now != self.before
    }

    fn with_him(&self, camera: &Camera) -> Option<Step> {
        let [now, before] = self.poses(camera)?;
        camera.body.as_ref()?.holds(&now, &before, wide(camera.minus))?.ok()
    }

    fn goes(&self, now: &Pose, (push, spin): Step, on_him: bool) -> Shown {
        let Self { rank, now: was, .. } = *self;
        let turned = spin.map_or(*now, |spin| now.turned(&spin));
        let now = Stance { place: pushed(was.place, push), aim: turned.axis(0), across: turned.axis(1) };
        Shown { rank, was, now, push, on_him }
    }

    fn shown(&self, ahead: f32, flown: Wide) -> Option<Shown> {
        let Self { rank, now: was, before } = *self;
        let step = less(wide(was.place), wide(before.place));
        let far = |step: Wide| length(step).is_nan() || length(step) > FARTHEST;
        if far(step) && far(less(step, flown)) {
            return None;
        }
        let push = step.map(|step| step * f64::from(ahead));
        let mut now = Stance { place: pushed(was.place, push), ..was };
        if ahead == -1.0 {
            now = before;
        } else if let (Some(from), Some(to)) = (before.turn(), was.turn())
            && angle(&from, &to) <= WIDEST
        {
            let turn = carried(&from, &to, ahead);
            [now.aim, now.across] = [0, 1].map(|axis| turn.map(|row| row[axis]));
        }
        Some(Shown { rank, was, now, push, on_him: false })
    }
}

impl Lamps {
    fn are_in(&self, table: &[u8]) -> bool {
        let its_own = |lamp: &TitleLamp| {
            let entry = table.get(LAMP * lamp.rank..).and_then(|rest| rest.get(..LAMP));
            entry.is_none_or(|entry| {
                let (place, aim) = (row(entry, 0), row(entry, AIM));
                same(place, lamp.now.place) && (aim == [0.0; 3] || same(aim, lamp.now.aim))
            })
        };
        !table.is_empty() && table.len() == LAMP * self.taken.len() && self.taken.iter().all(its_own)
    }
}

struct Placed<'a> {
    shown: &'a [Shown],
    by_x: Vec<(f64, usize)>,
}

impl Placed<'_> {
    fn of(shown: &[Shown]) -> Placed<'_> {
        let along = shown.iter().enumerate().map(|(n, lamp)| (f64::from(lamp.was.place[0]), n));
        let mut by_x: Vec<_> = along.filter(|(x, _)| !x.is_nan()).collect();
        by_x.sort_unstable_by(|(a, _), (b, _)| a.total_cmp(b));
        Placed { shown, by_x }
    }

    fn near(&self, place: Wide, reach: f64) -> impl Iterator<Item = &Shown> {
        let [from, to] = [-2.0, 2.0].map(|by| place[0] + by * reach);
        let first = self.by_x.partition_point(|(x, _)| *x < from);
        let near = self.by_x[first..].iter().take_while(|(x, _)| *x <= to);
        let mut near: SmallVec<[usize; 8]> = near.map(|(_, n)| *n).collect();
        near.sort_unstable();
        near.into_iter().map(|n| &self.shown[n])
    }

    fn at<'a>(&'a self, held: &[u8], camera: &Camera) -> impl Iterator<Item = &'a Shown> {
        self.near(less(wide(row(held, 0)), wide(camera.minus)), SAME_PLACE)
    }
}

impl Shown {
    fn entry(&self, table: &[u8]) -> Option<(usize, Vec<u8>, Vec<u8>)> {
        let at = LAMP * self.rank;
        let was = table.get(at..at + AIM + 12).filter(|was| same(row(was, 0), self.was.place))?;
        let mut now = was.to_vec();
        put(&mut now, 0, &self.now.place);
        if same(row(was, AIM), self.was.aim) {
            put(&mut now, AIM, &self.now.aim);
        }
        Some((at, was.to_vec(), now))
    }

    fn is_at(&self, volume: &[u8], camera: &Camera) -> bool {
        let place = less(wide(row(volume, 0)), wide(camera.minus));
        same(row(volume, AIM), self.was.aim)
            && same(row(volume, ACROSS), self.was.across)
            && length(less(place, wide(self.was.place))) <= SAME_PLACE
    }

    fn volume(&self, was: &[u8], camera: &Camera) -> Option<Vec<u8>> {
        let (place, depths): (V, [f32; 2]) = (row(was, 0), row(was, DEPTHS));
        let [front, then] = [camera.from, camera.now].map(|turn| turn.map(|row| -f64::from(row[2])));
        let deep = dot(wide(place), front);
        let middle = 0.5 * (f64::from(depths[0]) + f64::from(depths[1]));
        if (middle - deep).abs() > 1e-3 * (1.0 + deep.abs()) {
            return None;
        }
        let place = pushed(place, less(self.push, wide(camera.shift)));
        let deeper = dot(wide(place), then) - deep;
        let mut now = was.to_vec();
        put(&mut now, 0, &place);
        put(&mut now, AIM, &self.now.aim);
        put(&mut now, ACROSS, &self.now.across);
        put(&mut now, DEPTHS, &depths.map(|depth| (f64::from(depth) + deeper) as f32));
        Some(now)
    }

    fn from_the_eye(&self, was: &[u8], camera: &Camera) -> Option<V> {
        let from_the_eye = row(was, 0);
        let place = less(wide(from_the_eye), wide(camera.minus));
        let here = length(less(place, wide(self.was.place))) <= SAME_PLACE;
        here.then(|| pushed(from_the_eye, less(self.push, wide(camera.shift))))
    }

    fn axes(&self, at: [usize; 2]) -> [(usize, V, V); 2] {
        [(at[0], self.was.aim, self.now.aim), (at[1], self.was.across, self.now.across)]
    }

    fn traced(&self, was: &[u8], camera: &Camera) -> Option<Vec<u8>> {
        let place = self.from_the_eye(was, camera)?;
        let mut now = was.to_vec();
        put(&mut now, 0, &place);
        for (at, from, to) in self.axes([AIM, ACROSS]) {
            if length(less(wide(row(was, at)), wide(from))) <= HARDLY {
                put(&mut now, at, &to);
            }
        }
        Some(now)
    }

    fn light(&self, was: &[u8], camera: &Camera) -> Option<Vec<u8>> {
        let place = self.from_the_eye(was, camera)?;
        let mut now = was.to_vec();
        put(&mut now, 0, &place);
        for (at, from, to) in self.axes([LIGHT_AIM, LIGHT_ACROSS]) {
            if length(less(wide(halves(was, at)), wide(from))) <= HARDLY {
                to.into_iter().enumerate().for_each(|(n, x)| now[at + 2 * n..][..2].copy_from_slice(&to_half(x).to_le_bytes()));
            }
        }
        Some(now)
    }
}

fn halo(was: &[u8], placed: &Placed<'_>, is_told: impl Fn(&&Shown) -> bool) -> Option<Vec<u8>> {
    let [corners, centres]: [[V; 4]; 2] = [0, CENTRE].map(|at| from_fn(|n| row(was, CORNER * n + at)));
    let centre = wide(centres[0]);
    let across = |n: usize| length(from_fn(|k| 0.5 * (wide(corners[n])[k] + wide(corners[n + 2])[k]) - centre[k]));
    if centres.iter().any(|other| !same(*other, centres[0])) || across(0).max(across(1)) > SAME_PLACE {
        return None;
    }
    let apart = |lamp: &&Shown| length(less(centre, wide(lamp.was.place)));
    let nearest = placed.near(centre, REACH).min_by(|a, b| apart(a).total_cmp(&apart(b))).filter(|lamp| apart(lamp) <= REACH);
    let push = nearest.filter(is_told)?.push;
    let mut now = was.to_vec();
    for corner in now.chunks_exact_mut(CORNER) {
        for at in [0, CENTRE] {
            let place = row(corner, at);
            put(corner, at, &pushed(place, push));
        }
    }
    Some(now)
}

fn from_half(bits: u16) -> f32 {
    let (power, part) = (i32::from(bits >> 10 & 0x1F), f32::from(bits & 0x3FF));
    let size = if power == 0 { part * 2f32.powi(-24) } else { (1024.0 + part) * 2f32.powi(power - 25) };
    if bits & 0x8000 == 0 { size } else { -size }
}

fn to_half(x: f32) -> u16 {
    let (sign, size) = (if x.is_sign_negative() { 0x8000 } else { 0 }, x.abs());
    if size < 2f32.powi(-14) {
        return sign | (size * 2f32.powi(24)).round() as u16;
    }
    sign | (((size.to_bits() + (1 << 12)) >> 13) - (112 << 10)) as u16
}

fn halves(bytes: &[u8], at: usize) -> V {
    from_fn(|n| from_half(u16::from_le_bytes([bytes[at + 2 * n], bytes[at + 2 * n + 1]])))
}

fn read<'a>(image: &Image<'_>, blocks: &[Block], room: &'a mut Lent) -> Option<Vec<&'a [u8]>> {
    let pieces: Vec<(u64, usize)> = blocks.iter().map(|block| (block.at, block.len as usize)).collect();
    *room = image.bytes(&pieces)?;
    let mut left = &room[..];
    let take = |&(_, len): &(u64, usize)| {
        let (piece, rest) = left.split_at(len);
        left = rest;
        piece
    };
    Some(pieces.iter().map(take).collect())
}

fn moved(
    image: &Image<'_>, seen: &Seen, camera: &Camera, pictures: &[Lamps], (told, as_held): (Told, bool),
) -> Option<(Vec<Patch>, Count)> {
    let named = |name: u32| seen.views.iter().filter(move |(of, ..)| *of == name).map(|(_, block, _)| *block);
    let blocks: Vec<Block> = named(TABLE).chain(named(VOLUMES)).chain(named(LAMPS)).chain(named(traced::LAMPS)).collect();
    let [tables, volumes, lights] = [TABLE, VOLUMES, LAMPS].map(|name| named(name).count());
    if tables == 0 || camera.ahead == 0.0 {
        return None;
    }
    let mut room = Lent::default();
    let held = read(image, &blocks, &mut room)?;
    let picture = pictures.iter().rev().find(|lamps| held[..tables].iter().any(|table| lamps.are_in(table)))?;
    let moving = picture.taken.iter().filter(|lamp| lamp.moves());
    let hand = if as_held { Hand::of(&camera.before_the_hand()) } else { Hand::of(camera) };
    let mut count = Count::default();
    let mut in_hand = |lamp: &TitleLamp| {
        let [now, before] = lamp.poses(camera)?;
        let on_him = lamp.with_him(camera);
        let with_the_view = hand.as_ref().and_then(|hand| hand.holds(&now, &before, camera.ahead.into()));
        let held = on_him.is_some() || with_the_view.is_some();
        count.held += usize::from(held);
        count.turned += usize::from(held && camera.by_the_mouse);
        count.on_him += usize::from(on_him.is_some());
        let on_him = on_him.filter(|_| as_held);
        Some(lamp.goes(&now, on_him.or(with_the_view)?, on_him.is_some()))
    };
    let on = |lamp: &TitleLamp| in_hand(lamp).or_else(|| lamp.shown(camera.ahead, wide(camera.moved)));
    let shown: Vec<Shown> = moving.filter_map(on).collect();
    let placed = Placed::of(&shown);
    let is_told = |lamp: &&Shown| told == Told::All || lamp.on_him;
    count.lamps = shown.len();
    let mut out = Vec::new();
    for (block, held) in blocks.iter().zip(&held).take(tables) {
        let entries = shown.iter().filter(is_told).filter_map(|lamp| lamp.entry(held));
        out.extend(entries.map(|(at, was, now)| Patch { at: block.at + at as u64, was: was.into(), now: now.into() }));
    }
    for (block, held) in blocks.iter().zip(&held).skip(tables).take(volumes) {
        for (n, was) in held.chunks_exact(VOLUME).enumerate() {
            let lamp = placed.at(was, camera).find(|lamp| lamp.is_at(was, camera));
            if let Some(now) = lamp.filter(is_told).and_then(|lamp| lamp.volume(was, camera)) {
                out.push(Patch { at: block.at + (VOLUME * n) as u64, was: was.into(), now: now.into() });
            }
        }
    }
    for (block, held) in blocks.iter().zip(&held).skip(tables + volumes).take(lights) {
        for (n, was) in held.chunks_exact(LIGHT).map(|light| &light[..LIGHT_HEAD]).enumerate() {
            let light = placed.at(was, camera).find_map(|lamp| Some((lamp, lamp.light(was, camera)?)));
            if let Some((_, now)) = light.filter(|(lamp, _)| is_told(lamp)) {
                out.push(Patch { at: block.at + (LIGHT * n) as u64, was: was.into(), now: now.into() });
            }
        }
    }
    for (block, held) in blocks.iter().zip(&held).skip(tables + volumes + lights) {
        for (n, light) in held.chunks_exact(traced::LAMP).enumerate().filter(|(_, light)| traced::lights(light)) {
            let was = &light[..TRACED_HEAD];
            let light = placed.at(was, camera).find_map(|lamp| Some((lamp, lamp.traced(was, camera)?)));
            if let Some((_, now)) = light.filter(|(lamp, _)| is_told(lamp)) {
                out.push(Patch { at: block.at + (traced::LAMP * n) as u64, was: was.into(), now: now.into() });
                count.traced += 1;
            }
        }
    }
    let mut room = Lent::default();
    let halos = read(image, &picture.halos, &mut room).unwrap_or_default();
    for (block, held) in picture.halos.iter().zip(halos) {
        for (n, was) in held.chunks_exact(HALO).enumerate() {
            if let Some(now) = halo(was, &placed, is_told) {
                out.push(Patch { at: block.at + (HALO * n) as u64, was: was.into(), now: now.into() });
                count.halos += 1;
            }
        }
    }
    Some((out, count))
}

fn over(mut patches: Vec<Patch>, own: Vec<Patch>, told: Told) -> Vec<Patch> {
    let end = |patch: &Patch| patch.at + patch.was.len() as u64;
    let mut beside = Vec::new();
    for own in together(own) {
        let part = |from: u64, to: u64| (from - own.at) as usize..(to - own.at) as usize;
        let mut alone = |from: u64, to: u64| {
            if from < to && (told == Told::OnHim || own.was[part(from, to)] != own.now[part(from, to)]) {
                beside.push(Patch { at: from, was: (&own.was[part(from, to)]).into(), now: (&own.now[part(from, to)]).into() });
            }
        };
        let (mut from, to) = (own.at, end(&own));
        let first = patches.partition_point(|patch| end(patch) <= from);
        for patch in patches[first..].iter_mut().take_while(|patch| patch.at < to) {
            alone(from, patch.at);
            let (start, stop) = (patch.at.max(from), end(patch).min(to));
            patch.now.is_told((start - patch.at) as usize, &own.now[part(start, stop)]);
            from = stop;
        }
        alone(from, to);
    }
    patches.extend(beside);
    patches.sort_by_key(|patch| patch.at);
    patches
}

impl Drawn {
    pub(crate) fn with_lamps(
        &self, image: &Image<'_>, seen: &Seen, pictures: &[Lamps], patches: Vec<Patch>, as_held: bool,
    ) -> (Vec<Patch>, Option<Count>) {
        match moved(image, seen, &self.camera, pictures, (Told::All, as_held)) {
            Some((own, count)) if !own.is_empty() => (over(patches, own, Told::All), Some(count)),
            still => (patches, still.map(|(_, count)| count)),
        }
    }

    pub(crate) fn with_his_lamps(
        &self, image: &Image<'_>, seen: &Seen, pictures: &[Lamps], patches: Vec<Patch>,
    ) -> (Vec<Patch>, usize) {
        let mut taken = pictures.iter().flat_map(|picture| &picture.taken);
        if !taken.any(|lamp| lamp.moves() && lamp.with_him(&self.camera).is_some()) {
            return (patches, 0);
        }
        match moved(image, seen, &self.camera, pictures, (Told::OnHim, true)) {
            Some((own, count)) => (over(patches, own, Told::OnHim), count.on_him),
            None => (patches, 0),
        }
    }
}
