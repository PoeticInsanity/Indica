// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
pub(crate) mod tests;

use std::array::from_fn;
use std::cmp::Reverse;
use std::f64::consts::PI;
use std::ops::Range;
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use super::given::Given;
use super::next_body::Follow;
use super::noted::{Named, known_already};
use super::{Block, Bytes, Image, Patch, Seen, cloth};
use crate::diag::turns::Turns;
use crate::host::FastMap;
use crate::memory::fed_heap::image_heaps;
use crate::presentation::middle_image;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_BONES";
pub(crate) const OWN_PLACES: &str = "COROQ_MIDDLE_IMAGE_OWN_BONES";
const IN_TURN: &str = "COROQ_MIDDLE_IMAGE_BONES_IN_TURN";
const REMEMBERED: f32 = 0.9;
pub(super) const BONES: u32 = 5;
const BETWEEN_BODIES: &str = "the bones between two bodies";
pub(super) const BODY: u32 = 283;
pub(super) const NAMES: &[u32] = &[BONES, BODY];

const TOLD_AT: u64 = 0x30;
const TOLD: usize = 16;
pub(super) const BONE: usize = size_of::<Bone>();
const BRIDGED: u32 = 64;
const STILL: f32 = 1e-10;
const LEAPS: &str = "COROQ_MIDDLE_IMAGE_BONE_LEAPS";
const LEAP: f32 = 16.0;
pub(super) const FAR: f32 = 1.0;
const AT_ONCE: f32 = 0.2;
pub(super) const STRAIGHT: f32 = 0.0067;
const FARTHEST: f32 = 8.0;
const WIDEST: f64 = 2.0;
const ROLLS: f64 = 0.5;
const HALF_ROUND: f64 = 1e-3;
const OFF_ITS_AXLE: f64 = 0.02;
const SQUARE: f64 = 0.01;
const FLAT: f64 = 1e-6;
const STRETCH: f64 = 0.5;
const HALVED: u32 = 3;
const NEAR: f64 = 0.36;
pub(super) const POSE: usize = 64;
const ROUNDS: usize = 7;
const TERMS: u32 = 14;

type Vector = [f64; 3];

fn on() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    static ASKED: OnceLock<bool> = OnceLock::new();
    let asked = || {
        let on = middle_image::brings(SWITCH);
        if on {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: the bones of what walks or bends go half a step on as the rest does ({SWITCH})"
            );
        }
        on
    };
    *ASKED.get_or_init(asked) && TURNS.on()
}

pub(super) fn wanted(name: u32) -> bool {
    NAMES.contains(&name) && on()
}

pub(crate) fn only_its_own() -> bool {
    static TURNS: Turns = Turns::of(OWN_PLACES);
    static ASKED: OnceLock<bool> = OnceLock::new();
    let asked = || std::env::var(OWN_PLACES).map_or(true, |asked| !["0", "off", "false"].contains(&asked.trim()));
    *ASKED.get_or_init(asked) && TURNS.on()
}

fn in_turn() -> bool {
    static TURNS: Turns = Turns::of(IN_TURN);
    static ASKED: OnceLock<bool> = OnceLock::new();
    let asked = || std::env::var(IN_TURN).map_or(true, |asked| !["0", "off", "false"].contains(&asked.trim()));
    *ASKED.get_or_init(asked) && TURNS.on()
}

fn as_far_at_once() -> f32 {
    static ASKED: OnceLock<bool> = OnceLock::new();
    let asked = || std::env::var(LEAPS).map_or(true, |asked| !["0", "off", "false"].contains(&asked.trim()));
    if *ASKED.get_or_init(asked) { AT_ONCE } else { FAR }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Went {
    On,
    Nowhere,
    Unknown,
    Leapt,
}

const BONES_ON: usize = 4;
const PLACES: usize = 5;
const BYTES: usize = 6;
const TIME: usize = 7;
const UNREAD: usize = 8;
const IMAGES: usize = 9;
const PUT_BACK: usize = 10;
const STRETCHED: usize = 11;
const BESIDE: usize = 12;
const AS_ONE: usize = 13;
const FROM_THE_TITLE: usize = 14;
const BLURRED: usize = 15;
const SHARPER: usize = 17;
const NOT_ITS_OWN: usize = 18;
const KEPT: usize = 2;
const TOLD_BY_THOSE_BEFORE: usize = 21;
const SUMS_KEPT: usize = 22;
const AS_BLURRED: f32 = 0.9;
const SINCE_THE_ONE_BETWEEN: f32 = 0.5;
static SUMS: [AtomicU64; SUMS_KEPT] = [const { AtomicU64::new(0) }; SUMS_KEPT];

fn count(of: usize, many: usize) {
    SUMS[of].fetch_add(many as u64, Relaxed);
    #[cfg(test)]
    tests::counts(of, many as u64);
}

pub(crate) fn taken() -> String {
    let sums = SUMS.each_ref().map(|sum| sum.swap(0, Relaxed) as f64);
    if sums[IMAGES] == 0.0 {
        return String::new();
    }
    let each = |of: usize| sums[of] / sums[IMAGES];
    let bodies = |went: Went| each(went as usize);
    format!(
        ", the bones of {:.0} bodies with them ({:.0} bones, {:.1} KB in {:.1} places, {:.3} ms; {:.0} bodies stand still, and {:.1} that did \
         not move before, {:.1} that leap and all of {} images not read stay as the title has them; {} put back for a title's image that \
         draws them from the same place; {:.1} bones stretch as they turn, {:.1} follow the one that moves most as they do, and {:.1} people \
         whose parts did not agree went as one; the step of {:.1} bodies from where the title had them, not from the image shown between, \
         {:.2} times as far blurred as in the title's own, {:.1} less than in both images beside theirs; left as the title \
         has them, as their bones are not in the place of this image: {} in that of the image before, {} in that the title \
         fills next, {} in what it keeps ({OWN_PLACES}); {} images whose place was told by those before, not by the most \
         bones ({IN_TURN}): {SWITCH})",
        bodies(Went::On),
        each(BONES_ON),
        each(BYTES) / 1024.0,
        each(PLACES),
        each(TIME) / 1e6,
        bodies(Went::Nowhere),
        bodies(Went::Unknown),
        bodies(Went::Leapt),
        sums[UNREAD],
        sums[PUT_BACK],
        each(STRETCHED),
        each(BESIDE),
        each(AS_ONE),
        each(FROM_THE_TITLE),
        sums[BLURRED] / sums[BLURRED + 1].max(1.0),
        each(SHARPER),
        sums[NOT_ITS_OWN],
        sums[NOT_ITS_OWN + 1],
        sums[NOT_ITS_OWN + 2],
        sums[TOLD_BY_THOSE_BEFORE],
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Body {
    now: u32,
    before: u32,
    bones: u32,
    of: u64,
}

impl Body {
    fn end(self) -> u32 {
        self.now + self.bones
    }
}

pub(crate) struct Drew {
    pub(crate) at: u64,
    pub(crate) len: usize,
    pub(crate) of: u64,
    pub(crate) late: bool,
}

fn cards(seen: &Seen) -> impl Iterator<Item = &Given> {
    seen.bodies.iter().filter(|(name, card, _)| *name == BODY && u64::from(card.len) >= TOLD_AT + TOLD as u64)
}

pub(super) fn told_at(seen: &Seen) -> impl Iterator<Item = (u64, usize, u64)> {
    cards(seen).map(|(_, card, _)| (card.at + TOLD_AT, TOLD, card.at))
}

pub(super) fn where_posed(image: &Image<'_>, seen: &Seen) -> Vec<Named> {
    let Some((room, bodies)) = room(seen).zip(told(image, seen)) else { return Vec::new() };
    let there = |first: u32, many: u32| (u64::from(first) + u64::from(many)) * BONE as u64 <= room.len.into();
    let named = |(body, (_, _, card)): (Body, (u64, usize, u64))| {
        let of = |first: u32, what: &'static str| {
            let at = room.at + u64::from(first) * BONE as u64;
            Named { at, len: body.bones as usize * BONE, what, number: BONES, told_by: card }
        };
        [(body.now, "the bones of a body"), (body.before, "the bones a body had")].map(|(first, what)| {
            there(first, body.bones).then(|| of(first, what))
        })
    };
    let each: Vec<_> = bodies.iter().copied().zip(told_at(seen)).flat_map(named).flatten().collect();
    let bodies = moving(bodies, room);
    let between = |at: u64, len: usize| Named { at, len, what: BETWEEN_BODIES, number: BONES, told_by: room.at };
    let together = places(&bodies).into_iter().map(|place| {
        let (first, end) = (bodies[place.start].now, bodies[place.end - 1].end());
        between(room.at + u64::from(first) * BONE as u64, (end - first) as usize * BONE)
    });
    each.into_iter().chain(together).chain([between(room.at, room.len as usize)]).collect()
}

fn told(image: &Image<'_>, seen: &Seen) -> Option<Vec<Body>> {
    let cards: Vec<_> = cards(seen).collect();
    let asked: Vec<_> = cards.iter().map(|(_, card, _)| (card.at + TOLD_AT, TOLD)).collect();
    let mut told = vec![0; TOLD * asked.len()];
    let word = |told: &[u8; TOLD], n: usize| u32::from_le_bytes(from_fn(|k| told[4 * n + k]));
    let body = |(told, card): (&[u8; TOLD], &&Given)| Body { now: word(told, 0), before: word(told, 1), bones: word(told, 2), of: card.2 };
    (image.read_all)(&asked, &mut told).then(|| told.as_chunks::<TOLD>().0.iter().zip(&cards).map(body).collect())
}

pub(super) fn all_told(image: &Image<'_>, seen: &Seen) -> Vec<([u32; 3], u64)> {
    let told = told(image, seen).unwrap_or_default();
    told.into_iter().map(|Body { now, before, bones, of }| ([now, before, bones], of)).collect()
}

pub(super) fn drawn_from(image: &Image<'_>, seen: &Seen) -> Vec<Range<u64>> {
    let Some((room, bodies)) = room(seen).zip(told(image, seen)) else { return Vec::new() };
    let place = |body: Body| [body.now, body.bones].map(|bones| u64::from(bones) * BONE as u64);
    let places = bodies.into_iter().map(place).map(|[from, len]| room.at + from..room.at + from + len);
    places.filter(|place| !place.is_empty()).collect()
}

pub(super) fn posed_in_the_places(image: &Image<'_>, seen: &Seen, steps: Option<&Steps>) -> Vec<Drew> {
    let Some((room, mut bodies)) = room(seen).zip(told(image, seen)) else { return Vec::new() };
    bodies.retain(|body| body.bones != 0 && (u64::from(body.now) + u64::from(body.bones)) * BONE as u64 <= room.len.into());
    bodies.sort_unstable_by_key(|body| (body.now, Reverse(body.bones), Reverse(body.of)));
    bodies.dedup_by_key(|body| body.now);
    let pieces = pieces_of(room);
    let known = steps.map_or(&[][..], |steps| &steps.filled);
    let shares = if known.is_empty() { shares(&bodies, room, &pieces, known) } else { known.to_vec() };
    let place = |body: Body, late: bool| Drew {
        at: room.at + u64::from(body.now) * BONE as u64, len: body.bones as usize * BONE, of: body.of, late,
    };
    let (own, others) = own_and_others(bodies, room, &pieces, &shares);
    let late = others.into_iter().filter(|&(_, whose)| whose != KEPT).map(|(body, _)| place(body, true));
    own.into_iter().map(|body| place(body, false)).chain(late).collect()
}

#[cfg(test)]
pub(super) fn that_move_for_test(image: &Image<'_>, seen: &Seen) -> Vec<[u32; 3]> {
    let bodies = moving(told(image, seen).expect("the bodies"), room(seen).expect("their bones"));
    bodies.into_iter().map(|Body { now, before, bones, .. }| [now, before, bones]).collect()
}

fn moving(mut bodies: Vec<Body>, room: Block) -> Vec<Body> {
    let there = |from: u32, bones: u32| (u64::from(from) + u64::from(bones)) * BONE as u64 <= room.len.into();
    bodies.retain(|&Body { now, before, bones, .. }| {
        now != before && bones != 0 && there(now, bones) && there(before, bones)
    });
    bodies.sort_unstable_by_key(|body| (body.now, Reverse(body.bones), body.before));
    let mut free = 0;
    bodies.retain(|body| {
        let alone = body.now >= free;
        free = free.max(body.end());
        alone
    });
    bodies
}

fn pieces_of(room: Block) -> Vec<Range<u64>> {
    image_heaps::pieces_in_turn(&(room.at..room.at + u64::from(room.len)))
}

fn piece_of(bones: Range<u32>, room: Block, pieces: &[Range<u64>]) -> Option<usize> {
    let [from, end] = [bones.start, bones.end].map(|bone| room.at + u64::from(bone) * BONE as u64);
    pieces.iter().position(|piece| piece.start <= from && end <= piece.end)
}

fn one_before(piece: usize, pieces: &[Range<u64>]) -> Option<usize> {
    (pieces.len() == image_heaps::IMAGES).then(|| (piece + pieces.len() - 1) % pieces.len())
}

fn shares(bodies: &[Body], room: Block, pieces: &[Range<u64>], known: &[(u64, f32)]) -> Vec<(u64, f32)> {
    let mut many = vec![0; pieces.len()];
    let there = |body: &Body| Some((piece_of(body.now..body.end(), room, pieces)?, body.bones));
    bodies.iter().filter_map(there).for_each(|(piece, bones)| many[piece] += bones);
    let all = many.iter().sum::<u32>().max(1) as f32;
    let remembered = |piece: usize| {
        let before = pieces[one_before(piece, pieces)?].start;
        known.iter().find(|(from, _)| *from == before).map(|(_, share)| REMEMBERED * share)
    };
    let share = |(piece, many): (usize, u32)| (pieces[piece].start, many as f32 / all + remembered(piece).unwrap_or(0.0));
    many.into_iter().enumerate().map(share).collect()
}

fn heaviest(shares: &[(u64, f32)]) -> Option<u64> {
    let some = shares.iter().filter(|(_, share)| *share > 0.0);
    some.max_by(|(_, one), (_, other)| one.total_cmp(other)).map(|&(from, _)| from)
}

fn own_and_others(
    bodies: Vec<Body>, room: Block, pieces: &[Range<u64>], shares: &[(u64, f32)],
) -> (Vec<Body>, Vec<(Body, usize)>) {
    if pieces.is_empty() {
        return (bodies, Vec::new());
    }
    let own = heaviest(shares).and_then(|from| pieces.iter().position(|piece| piece.start == from));
    let before = own.and_then(|own| one_before(own, pieces));
    let now = |body: &Body| piece_of(body.now..body.end(), room, pieces);
    let (own, others): (Vec<_>, Vec<_>) = bodies.into_iter().partition(|body| own.is_some() && now(body) == own);
    let whose = |body: Body| (body, now(&body).map_or(KEPT, |piece| usize::from(Some(piece) != before)));
    (own, others.into_iter().map(whose).collect())
}

fn places(bodies: &[Body]) -> Vec<Range<usize>> {
    let mut places: Vec<Range<usize>> = Vec::new();
    for (n, body) in bodies.iter().enumerate() {
        match places.last_mut() {
            Some(place) if body.now - bodies[n - 1].end() <= BRIDGED => place.end = n + 1,
            _ => places.push(n..n + 1),
        }
    }
    places
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Part {
    pub(super) now: Arc<[Bone]>,
    pub(super) was: Arc<[Bone]>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Whose {
    pub(super) of: u64,
    pub(super) stands: Option<Stands>,
    pub(super) first: u32,
    pub(super) goes: Option<bool>,
    pub(super) part: Option<Part>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Steps {
    by: FastMap<u32, f32>,
    left: FastMap<u32, (u64, usize)>,
    poses: FastMap<u32, Arc<[Bone]>>,
    since: FastMap<u32, Arc<[Bone]>>,
    drawn: FastMap<u32, Arc<[Bone]>>,
    blurs: FastMap<u32, [f32; 2]>,
    filled: Vec<(u64, f32)>,
    only_its_own: bool,
    pub(super) whose: Option<Vec<Whose>>,
    pub(super) cloth: cloth::Steps,
}

impl Steps {
    pub(crate) fn only_its_own(&self) -> bool {
        self.only_its_own
    }

    #[cfg(test)]
    pub(crate) fn knows_a_body(&self) -> bool {
        self.by.values().any(|step| *step > 0.0)
    }

    pub(super) fn bodies_go_on(&self) -> bool {
        !self.left.is_empty() || self.cloth.goes_on()
    }

    pub(super) fn left_where_moved(&self) -> Vec<Patch> {
        let as_the_title_posed_it = |(now, &(at, len)): (&u32, &(u64, usize))| {
            let mut pose = self.poses.get(now).filter(|pose| pose.len() * BONE == len)?.to_vec();
            let pose = Bytes::from(&*bytes_of(&mut pose));
            Some(Patch { at, was: pose.clone(), now: pose })
        };
        let mut left: Vec<_> = self.left.iter().filter_map(as_the_title_posed_it).collect();
        left.sort_unstable_by_key(|patch| patch.at);
        left
    }

    pub(super) fn that_go_on(
        &self, image: &Image<'_>, seen: &Seen, bent: fn(&[Bone], &[Bone]) -> f64,
    ) -> Option<Vec<(Block, u64, f64)>> {
        let there = |&now: &u32| Some((now, self.poses.get(&now)?.as_ref(), self.drawn.get(&now)?.as_ref()));
        let mut moved: Vec<(u32, &[Bone], &[Bone])> = self.left.keys().filter_map(there).collect();
        if moved.is_empty() {
            return Some(Vec::new());
        }
        moved.sort_unstable_by_key(|&(now, ..)| now);
        let mut known = FastMap::<(u32, u32), f64>::default();
        let far = |body: &Body| {
            let first = moved.partition_point(|(from, was, _)| from + was.len() as u32 <= body.now);
            let there = moved[first..].iter().take_while(|(from, ..)| *from < body.end());
            let of_one = |&(from, was, drawn): &(u32, &[Bone], &[Bone])| {
                let bones = (body.now.max(from) - from) as usize..((body.end() - from) as usize).min(was.len());
                bent(&was[bones.clone()], &drawn[bones])
            };
            there.map(of_one).fold(0.0, f64::max)
        };
        let told = told(image, seen)?;
        let each = told.iter().zip(cards(seen)).map(|(body, &(_, card, _))| {
            let bent = *known.entry((body.now, body.bones)).or_insert_with(|| far(body));
            (card, body.of, bent)
        });
        Some(each.filter(|&(.., bent)| bent > 0.0).collect())
    }

    pub(super) fn once_posed_again(&mut self, follows: &Follow, ahead: f32) {
        for (&body, &(_, len)) in &self.left {
            if let Some(shown) = follows.bones(body, (len / BONE) as u32) {
                let since = self.since.get(&body);
                self.blurs.entry(body).or_default()[1] = since.map_or(0.0, |since| blur_in_between(shown, since, ahead));
                self.drawn.insert(body, shown.into());
            }
        }
    }

    fn went(&self, body: Body, step: f32) -> Went {
        match self.by.get(&body.before) {
            _ if step <= STILL * body.bones as f32 => Went::Nowhere,
            Some(&before) if step <= LEAP * before => Went::On,
            Some(&before) if before <= STILL * body.bones as f32 => Went::Unknown,
            Some(_) if step <= as_far_at_once() * body.bones as f32 => Went::On,
            Some(_) => Went::Leapt,
            None => Went::Unknown,
        }
    }
}

pub(super) type Stands = [u32; 12];

fn people(image: &Image<'_>, bodies: &[Body]) -> (Vec<usize>, Vec<Option<Stands>>) {
    let mut asked: Vec<_> = bodies.iter().filter(|body| body.of != 0).map(|body| (body.of, POSE)).collect();
    asked.sort_unstable();
    asked.dedup();
    let mut poses = vec![0; POSE * asked.len()];
    if !(image.read_all)(&asked, &mut poses) {
        return ((0..bodies.len()).collect(), vec![None; bodies.len()]);
    }
    let poses: Vec<_> = poses.as_chunks::<POSE>().0.iter().map(turn_and_place).collect();
    let mut first = FastMap::<&Stands, usize>::default();
    let who = |(n, body): (usize, &Body)| match asked.binary_search(&(body.of, POSE)) {
        Ok(at) => (*first.entry(&poses[at]).or_insert(n), Some(poses[at])),
        Err(_) => (n, None),
    };
    bodies.iter().enumerate().map(who).unzip()
}

pub(super) fn turn_and_place(pose: &[u8; POSE]) -> Stands {
    let word = |n: usize| u32::from_le_bytes(from_fn(|k| pose[4 * n + k]));
    let turn: [u32; 9] = from_fn(|n| word(n / 3 * 4 + n % 3));
    let stands_square = turn.iter().filter(|&&n| f32::from_bits(n) == 0.0).count() >= 6;
    from_fn(|n| if n < 9 { turn[n] } else if stands_square { word(n + 3) } else { 0 })
}

fn as_one(who: &[usize], went: &mut [Went]) {
    let mut all: Vec<(Option<Went>, bool)> = vec![(None, false); went.len()];
    for (&who, &went) in who.iter().zip(&*went).filter(|(_, went)| **went != Went::Nowhere) {
        let (so_far, apart) = &mut all[who];
        *apart |= so_far.is_some_and(|other| other != went);
        *so_far = Some(match (*so_far, went) {
            (Some(Went::Leapt), _) | (_, Went::Leapt) => Went::Leapt,
            (Some(Went::On), _) | (_, Went::On) => Went::On,
            _ => Went::Unknown,
        });
    }
    count(AS_ONE, all.iter().filter(|(_, apart)| *apart).count());
    for (&who, went) in who.iter().zip(went).filter(|(_, went)| **went != Went::Nowhere) {
        *went = all[who].0.unwrap_or(*went);
    }
}

pub(super) fn room(seen: &Seen) -> Option<Block> {
    let rooms = seen.bodies.iter().filter(|(name, ..)| *name == BONES).map(|&(_, room, _)| room);
    rooms.max_by_key(|room| room.len)
}

pub(super) fn patches(
    image: &Image<'_>,
    seen: &Seen,
    ahead: f32,
    known: Option<&Steps>,
    follows: Option<&Follow>,
    out: &mut Vec<Patch>,
) -> Steps {
    let pieces = room(seen).map(pieces_of).unwrap_or_default();
    patches_among(image, seen, ahead, (known, follows), (&pieces, only_its_own()), out)
}

fn patches_among(
    image: &Image<'_>, seen: &Seen, ahead: f32, (known, follows): (Option<&Steps>, Option<&Follow>),
    (pieces, only_its_own): (&[Range<u64>], bool), out: &mut Vec<Patch>,
) -> Steps {
    let nothing = Steps { only_its_own, ..Steps::default() };
    let Some(room) = room(seen).filter(|_| ahead != 0.0) else { return nothing };
    let (since, none) = (Instant::now(), Steps::default());
    let known = known.unwrap_or(&none);
    let steps = told(image, seen).and_then(|told| {
        let bodies = moving(told, room);
        let filled = shares(&bodies, room, pieces, if in_turn() { &known.filled } else { &[] });
        let alone = heaviest(&shares(&bodies, room, pieces, &[]));
        count(TOLD_BY_THOSE_BEFORE, usize::from(alone.is_some_and(|alone| Some(alone) != heaviest(&filled))));
        let (own, others) = own_and_others(bodies, room, if only_its_own { pieces } else { &[] }, &filled);
        let mut steps = Steps { filled, ..moved(image, room, &own, (ahead, known, follows), out)? };
        others.iter().for_each(|&(_, whose)| count(NOT_ITS_OWN + whose, 1));
        steps.by.extend(others.iter().filter_map(|(body, _)| Some((body.now, *known.by.get(&body.now)?))));
        let of_a_late_one = |body: &Body| {
            let Body { now, before, of, .. } = *body;
            Whose { of, stands: None, first: now, goes: Some(false), part: None }
        };
        let late = others.iter().map(|(body, _)| of_a_late_one(body));
        steps.whose.iter_mut().for_each(|whose| whose.extend(late.clone()));
        Some(steps)
    });
    count(UNREAD, usize::from(steps.is_none()));
    count(TIME, since.elapsed().as_nanos() as usize);
    count(IMAGES, 1);
    steps.map_or(nothing, |steps| Steps { only_its_own, ..steps })
}

pub(super) fn posed_again(steps: &Steps, follows: &Follow) -> Vec<Patch> {
    let half = |(&first, &(at, len)): (&u32, &(u64, usize))| {
        let mut half = follows.bones(first, (len / BONE) as u32)?.to_vec();
        Some(Patch { at, was: Bytes::default(), now: Bytes::from(&*bytes_of(&mut half)) })
    };
    steps.left.iter().filter_map(half).collect()
}

pub(super) fn strode(image: &Image<'_>, seen: &Seen, known: Option<&Steps>) -> Option<Steps> {
    let room = room(seen)?;
    let bodies = moving(told(image, seen)?, room);
    let posed = Posed::read(image, room, &bodies)?;
    let by = bodies.iter().zip(posed.steps(&bodies)).map(|(body, step)| (body.now, step)).collect();
    let cloth = cloth::strode(image, seen, known.map(|known| &known.cloth)).unwrap_or_default();
    let known = known.filter(|_| in_turn()).map_or(&[][..], |known| &known.filled);
    Some(Steps { by, cloth, filled: shares(&bodies, room, &pieces_of(room), known), ..Steps::default() })
}

pub(super) fn before(image: &Image<'_>, seen: &Seen, shown: &mut Steps, out: &mut Vec<Patch>) {
    if shown.left.is_empty() {
        return;
    }
    let drawn = told(image, seen).unwrap_or_default();
    for (body, (at, len)) in drawn.iter().filter_map(|body| Some((body.now, shown.left.remove(&body.now)?))) {
        shown.drawn.remove(&body);
        let mut now = vec![0; len];
        if (image.read_all)(&[(at, len)], &mut now) {
            count(PUT_BACK, 1);
            out.push(Patch { at, was: Bytes::default(), now: now.into() });
        }
    }
}

struct Posed {
    places: Vec<Range<usize>>,
    asked: Vec<(u64, usize)>,
    now: Vec<Bone>,
    before: Vec<Bone>,
}

impl Posed {
    fn read(image: &Image<'_>, room: Block, bodies: &[Body]) -> Option<Posed> {
        let places = places(bodies);
        let nows = places.iter().map(|place| (bodies[place.start].now, bodies[place.end - 1].end()));
        let befores = bodies.iter().map(|body| (body.before, body.before + body.bones));
        let mut asked: Vec<_> = (nows.chain(befores))
            .map(|(first, end)| (room.at + u64::from(first) * BONE as u64, (end - first) as usize * BONE))
            .collect();
        let many = |asked: &[(u64, usize)]| asked.iter().map(|(_, len)| len / BONE).sum();
        let mut now = vec![Bone([0.0; 12]); many(&asked)];
        if !(image.read_all)(&asked, bytes_of(&mut now)) {
            return None;
        }
        let before = now.split_off(many(&asked[..places.len()]));
        asked.truncate(places.len());
        Some(Posed { places, asked, now, before })
    }

    fn each<'a>(&'a self, bodies: &'a [Body]) -> impl Iterator<Item = (Range<usize>, Range<usize>)> + 'a {
        let mut from = 0;
        let mut taken = move |many: usize| {
            from += many;
            from - many..from
        };
        let starts: Vec<usize> = self.asked.iter().map(|(_, len)| taken(len / BONE).start).collect();
        let nows = self.places.iter().zip(starts).flat_map(move |(place, start)| {
            let first = bodies[place.start].now;
            bodies[place.clone()].iter().map(move |body| start + (body.now - first) as usize)
        });
        let mut was = 0;
        nows.zip(bodies).map(move |(now, body)| {
            let many = body.bones as usize;
            was += many;
            (now..now + many, was - many..was)
        })
    }

    fn steps(&self, bodies: &[Body]) -> Vec<f32> {
        self.each(bodies).map(|(now, before)| step(&self.now[now], &self.before[before])).collect()
    }
}

fn moved(
    image: &Image<'_>,
    room: Block,
    bodies: &[Body],
    (ahead, known, follows): (f32, &Steps, Option<&Follow>),
    out: &mut Vec<Patch>,
) -> Option<Steps> {
    let mut posed = Posed::read(image, room, bodies)?;
    let each: Vec<_> = posed.each(bodies).collect();
    for (body, (_, before)) in bodies.iter().zip(&each) {
        if let Some(pose) = known.poses.get(&body.before).and_then(|pose| pose.get(..before.len())) {
            posed.before[before.clone()].copy_from_slice(pose);
            known_already(room.at + u64::from(body.before) * BONE as u64, before.len() * BONE);
            count(FROM_THE_TITLE, 1);
        }
    }
    let by = posed.steps(bodies);
    let mut went: Vec<Went> = bodies.iter().zip(&by).map(|(&body, &step)| known.went(body, step)).collect();
    let (who, stand) = people(image, bodies);
    as_one(&who, &mut went);
    let half: Vec<_> = bodies.iter().map(|body| follows.and_then(|follows| follows.bones(body.now, body.bones))).collect();
    went.iter_mut().zip(&half).filter(|(_, half)| half.is_some()).for_each(|(went, _)| *went = Went::On);
    let mut steps = Steps { by: bodies.iter().zip(by).map(|(body, step)| (body.now, step)).collect(), ..Steps::default() };
    let in_order = follows.is_some_and(Follow::keeps_the_order);
    let whose = |(n, body): (usize, &Body)| {
        let (now, before) = each[n].clone();
        let part = half[n].filter(|_| in_order).map(|_| Part { now: posed.now[now].into(), was: posed.before[before].into() });
        let goes = (went[n] != Went::Nowhere).then_some(went[n] == Went::On);
        Whose { of: body.of, stands: stand[n], first: body.now, goes, part }
    };
    steps.whose = cloth::on().then(|| bodies.iter().enumerate().map(whose).collect());
    let mut start = 0;
    for (place, &(at, len)) in posed.places.iter().zip(&posed.asked) {
        let mut goes = false;
        for n in place.clone() {
            count(went[n] as usize, 1);
            if went[n] == Went::On {
                let (now, before) = each[n].clone();
                steps.left.insert(bodies[n].now, (at + ((now.start - start) * BONE) as u64, now.len() * BONE));
                steps.poses.insert(bodies[n].now, posed.now[now.clone()].into());
                count(BONES_ON, now.len());
                let shown = known.drawn.get(&bodies[n].before);
                let in_the_title = shown.map_or(0.0, |shown| step(&posed.now[now.clone()], shown).sqrt());
                match half[n] {
                    Some(half) => posed.now[now.clone()].copy_from_slice(half),
                    None => go_on(&mut posed.now[now.clone()], &posed.before[before], ahead),
                }
                let here = shown.map_or(0.0, |shown| blur_in_between(&posed.now[now.clone()], shown, ahead));
                steps.since.extend(shown.map(|shown| (bodies[n].now, shown.clone())));
                steps.drawn.insert(bodies[n].now, posed.now[now].into());
                count(BLURRED, (1e6 * here) as usize);
                count(BLURRED + 1, (1e6 * in_the_title) as usize);
                let last = known.blurs.get(&bodies[n].before).copied().unwrap_or_default();
                count(SHARPER, usize::from(last[1] < AS_BLURRED * last[0].min(in_the_title)));
                steps.blurs.insert(bodies[n].now, [in_the_title, here]);
                goes = true;
            }
        }
        let there = start..start + len / BONE;
        start = there.end;
        if goes {
            count(PLACES, 1);
            count(BYTES, len);
            out.push(Patch { at, was: Bytes::default(), now: Bytes::from(&*bytes_of(&mut posed.now[there])) });
        }
    }
    Some(steps)
}

fn blur_in_between(bones: &[Bone], since: &[Bone], ahead: f32) -> f32 {
    step(bones, since).sqrt() * (ahead / (SINCE_THE_ONE_BETWEEN + ahead))
}

pub(super) fn step(bones: &[Bone], before: &[Bone]) -> f32 {
    let squares = |(now, before): (&Bone, &Bone)| now.since(before).squares();
    bones.iter().zip(before).map(squares).map(|[turned, pushed]| turned + pushed).sum()
}

pub(super) fn go_on(bones: &mut [Bone], before: &[Bone], ahead: f32) {
    count(BESIDE, further_on(bones, before, ahead));
}

pub(super) fn further_on(bones: &mut [Bone], before: &[Bone], ahead: f32) -> usize {
    let next: Vec<Option<Bone>> = bones.iter().zip(before).map(|(now, before)| now.further(before, ahead)).collect();
    let beside: Vec<(usize, Bone)> = (0..bones.len())
        .filter(|&n| next[n].is_none())
        .filter_map(|n| Some((n, beside(n, bones, before, &next)?)))
        .collect();
    let too_quick = next.iter().filter(|next| next.is_none()).count();
    bones.iter_mut().zip(next).for_each(|(bone, next)| *bone = next.unwrap_or(*bone));
    beside.into_iter().for_each(|(n, next)| bones[n] = next);
    too_quick
}

fn beside(of: usize, bones: &[Bone], before: &[Bone], next: &[Option<Bone>]) -> Option<Bone> {
    let (now, was) = (Motion::of(&bones[of]), Motion::of(&before[of]));
    let rolls = was.undone().and_then(|undone| undone.then(&now).rolls_on());
    let on_its_axle = |step: &Motion| {
        rolls.is_none_or(|axle| axle.iter().all(|&(from, to)| square(step.carries(from), to) <= OFF_ITS_AXLE * OFF_ITS_AXLE))
    };
    let steps = (0..bones.len()).filter(|&n| next[n].is_some()).filter_map(|n| {
        let step = Motion::of(&before[n]).undone()?.then(&Motion::of(&bones[n]));
        let apart: f64 = was.then(&step).bone().since(&bones[of]).squares().map(f64::from).iter().sum();
        (apart.is_finite() && on_its_axle(&step)).then_some((n, apart))
    });
    let (with, _) = steps.min_by(|(_, one), (_, other)| one.total_cmp(other))?;
    Some(now.then(&Motion::of(&bones[with]).undone()?.then(&Motion::of(next[with].as_ref()?))).bone())
}

pub(super) fn bytes_of(bones: &mut [Bone]) -> &mut [u8] {
    unsafe { std::slice::from_raw_parts_mut(bones.as_mut_ptr().cast(), size_of_val(bones)) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(transparent)]
pub(super) struct Bone(pub(super) [f32; 12]);

impl Bone {
    pub(super) fn since(&self, before: &Bone) -> Bone {
        Bone(from_fn(|n| self.0[n] - before.0[n]))
    }

    pub(super) fn squares(&self) -> [f32; 2] {
        let mut sums = [0.0; 4];
        for row in self.0.as_chunks::<4>().0 {
            sums = from_fn(|n| sums[n] + row[n] * row[n]);
        }
        [sums[0] + sums[1] + sums[2], sums[3]]
    }

    pub(super) fn further(&self, before: &Bone, ahead: f32) -> Option<Bone> {
        if self == before {
            return Some(*self);
        }
        let step = self.since(before);
        let ([turned, pushed], [size, _]) = (step.squares(), self.squares());
        if turned <= STRAIGHT * size {
            return (pushed <= FARTHEST * FARTHEST).then(|| Bone(from_fn(|n| self.0[n] + ahead * step.0[n])));
        }
        let now = Motion::of(self);
        let step = Motion::of(before).undone()?.then(&now);
        let part = if step.is_square() {
            step.part(ahead.into())
        } else {
            let stretched = step.stretched(ahead.into());
            count(STRETCHED, usize::from(stretched.is_some()));
            stretched
        };
        Some(now.then(&part?).bone())
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Motion {
    pub(super) turn: [Vector; 3],
    pub(super) push: Vector,
}

impl Motion {
    pub(super) fn of(bone: &Bone) -> Motion {
        let at = |row: usize, n: usize| f64::from(bone.0[4 * row + n]);
        Motion { turn: from_fn(|row| from_fn(|n| at(row, n))), push: from_fn(|row| at(row, 3)) }
    }

    pub(super) fn bone(&self) -> Bone {
        Bone(from_fn(|n| if n % 4 == 3 { self.push[n / 4] } else { self.turn[n / 4][n % 4] } as f32))
    }

    pub(super) fn carries(&self, point: Vector) -> Vector {
        from_fn(|row| dot(self.turn[row], point) + self.push[row])
    }

    pub(super) fn undone(&self) -> Option<Motion> {
        let [a, b, c] = self.turn;
        let sides = [cross(b, c), cross(c, a), cross(a, b)];
        let size = dot(a, sides[0]);
        if size.is_nan() || size.abs() <= FLAT {
            return None;
        }
        let turn: [Vector; 3] = from_fn(|row| from_fn(|n| sides[n][row] / size));
        Some(Motion { push: turn.map(|row| -dot(row, self.push)), turn })
    }

    pub(super) fn then(&self, next: &Motion) -> Motion {
        let turn = next.turn.map(|row| from_fn(|n| (0..3).map(|k| row[k] * self.turn[k][n]).sum()));
        Motion { turn, push: from_fn(|row| dot(next.turn[row], self.push) + next.push[row]) }
    }

    fn is_off_square(&self) -> f64 {
        let [a, b, c] = self.turn;
        let square = [dot(a, a) - 1.0, dot(b, b) - 1.0, dot(c, c) - 1.0, dot(a, b), dot(a, c), dot(b, c)];
        square.iter().fold(0.0, |most: f64, off| if off.is_nan() { f64::INFINITY } else { most.max(off.abs()) })
    }

    fn is_square(&self) -> bool {
        self.is_off_square() <= SQUARE
    }

    fn mean(&self, other: &Motion) -> Motion {
        Motion {
            turn: from_fn(|row| from_fn(|n| (self.turn[row][n] + other.turn[row][n]) / 2.0)),
            push: from_fn(|n| (self.push[n] + other.push[n]) / 2.0),
        }
    }

    fn halved(self) -> Option<Motion> {
        let (mut half, mut rest) = (self, Motion { turn: turned([1.0, 0.0, 0.0], 0.0), push: [0.0; 3] });
        for _ in 0..ROUNDS {
            (half, rest) = (half.mean(&rest.undone()?), rest.mean(&half.undone()?));
        }
        Some(half)
    }

    fn stretched(self, share: f64) -> Option<Motion> {
        let [a, b, c] = self.turn;
        if self.is_off_square() > STRETCH || dot(cross(a, b), c) < 0.0 || !(0.0..=FARTHEST.into()).contains(&length(self.push)) {
            return None;
        }
        let mut small = self;
        for _ in 0..HALVED {
            small = small.halved()?;
        }
        (0..3).for_each(|n| small.turn[n][n] -= 1.0);
        if !(small.turn.iter().map(|row| dot(*row, *row)).sum::<f64>() <= NEAR * NEAR) {
            return None;
        }
        let (power, mut by) = (share * f64::from(1 << HALVED), 1.0);
        let (mut term, mut all) = (Motion { turn: turned([1.0, 0.0, 0.0], 0.0), push: [0.0; 3] }, [[0.0; 4]; 3]);
        (0..3).for_each(|n| all[n][n] = 1.0);
        for n in 0..TERMS {
            by *= (power - f64::from(n)) / f64::from(n + 1);
            term = Motion {
                push: term.turn.map(|row| dot(row, small.push)),
                turn: term.turn.map(|row| from_fn(|n| (0..3).map(|k| row[k] * small.turn[k][n]).sum())),
            };
            for (row, all) in all.iter_mut().enumerate() {
                (0..3).for_each(|n| all[n] += by * term.turn[row][n]);
                all[3] += by * term.push[row];
            }
        }
        Some(Motion { turn: all.map(|[x, y, z, _]| [x, y, z]), push: all.map(|[.., push]| push) })
    }

    fn turns(&self) -> Option<(Vector, f64)> {
        let [a, b, c] = self.turn;
        if dot(cross(a, b), c) < 0.0 {
            return None;
        }
        let axis = [c[1] - b[2], a[2] - c[0], b[0] - a[1]];
        let sine = length(axis) / 2.0;
        let angle = sine.atan2((a[0] + b[1] + c[2] - 1.0) / 2.0);
        (angle >= FLAT).then(|| (axis.map(|n| n / (2.0 * sine)), angle))
    }

    fn about(&self, axis: Vector, angle: f64) -> (Vector, Vector) {
        let along = axis.map(|n| n * dot(self.push, axis));
        let across: Vector = from_fn(|n| self.push[n] - along[n]);
        let aside = cross(axis, across).map(|n| n / (angle / 2.0).tan());
        (from_fn(|n| (across[n] + aside[n]) / 2.0), along)
    }

    fn rolls_on(&self) -> Option<[(Vector, Vector); 2]> {
        let (axis, angle) = self.turns().filter(|&(_, angle)| angle >= ROLLS && self.is_square())?;
        let axis = if PI - angle < HALF_ROUND { self.half_round() } else { axis };
        let (centre, along) = self.about(axis, angle);
        Some([0.0, 1.0].map(|by| {
            let from: Vector = from_fn(|n| centre[n] + by * axis[n]);
            (from, from_fn(|n| from[n] + along[n]))
        }))
    }

    fn half_round(&self) -> Vector {
        let twice: [Vector; 3] = from_fn(|row| from_fn(|n| self.turn[row][n] + f64::from(u8::from(row == n))));
        let widest = twice.into_iter().max_by(|one, other| length(*one).total_cmp(&length(*other))).unwrap_or_default();
        widest.map(|n| n / length(widest))
    }

    pub(super) fn part(&self, share: f64) -> Option<Motion> {
        let (axis, angle) = self.turns().filter(|&(_, angle)| angle <= WIDEST)?;
        if !(0.0..=FARTHEST.into()).contains(&length(self.push)) {
            return None;
        }
        let ((centre, along), turn) = (self.about(axis, angle), turned(axis, angle * share));
        Some(Motion { push: from_fn(|row| centre[row] - dot(turn[row], centre) + along[row] * share), turn })
    }
}

fn turned([x, y, z]: Vector, angle: f64) -> [Vector; 3] {
    let (s, c) = angle.sin_cos();
    let k = 1.0 - c;
    [
        [c + x * x * k, x * y * k - z * s, x * z * k + y * s],
        [x * y * k + z * s, c + y * y * k, y * z * k - x * s],
        [x * z * k - y * s, y * z * k + x * s, c + z * z * k],
    ]
}

fn dot(a: Vector, b: Vector) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

fn cross(a: Vector, b: Vector) -> Vector {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn square(from: Vector, to: Vector) -> f64 {
    from.into_iter().zip(to).map(|(from, to)| (from - to) * (from - to)).sum()
}

fn length(of: Vector) -> f64 {
    dot(of, of).sqrt()
}
