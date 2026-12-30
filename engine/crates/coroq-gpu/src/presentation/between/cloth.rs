// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod limbs;
pub(super) mod next;
mod rest;
mod rigid;
#[cfg(test)]
mod tests;

use std::array::from_fn;
use std::cell::{Cell, OnceCell};
use std::cmp::{Ordering, Reverse};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use super::bones::{self, Bone, FAR, POSE, Stands, Whose};
use super::next_body::Follow;
use super::{Bytes, Image, Patch, Seen};
use crate::diag::turns::Turns;
use crate::host::FastMap;
use crate::presentation::middle_image;
use limbs::{Hung, Kept, Limb, Limbs};
use next::{Its, Written};
use rigid::{Eight, Pose, Rigid};

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_CLOTH";
const AT_MOST: &str = "COROQ_MIDDLE_IMAGE_CLOTH_NODES";
const ONCE: &str = "COROQ_MIDDLE_IMAGE_CLOTH_ONCE";
pub(super) const NOW: u32 = 595;
pub(super) const BEFORE: u32 = 599;
pub(super) const CARD: u32 = 139;

pub(super) const TOLD: usize = 64;
const SHEETS: usize = 4;
const NODE: usize = size_of::<Node>();
const MOST: u32 = 4095;
const RING: u64 = 0x28_0000;
const STILL: f32 = 1e-10;
const LITTLE: f32 = 4e-4;
const LEAP: f32 = 16.0;
const OFF_ONE: f32 = 0.02;
const REMEMBERED: f32 = 0.9;
const FORGOTTEN: f32 = 0.01;
const RINGS_AT_MOST: usize = 8;
const NODES_AT_MOST: usize = 500;
const STILL_NEAR: f64 = 0.8;
const STILL_HOLDS: f64 = 1.25;
const OF_ITS_OWN: f32 = 0.5;
const HALF: f32 = 0.5;
const ONE_IN_AT_MOST: usize = 8;

type Node = [u32; 4];

pub(super) fn on() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    static ASKED: OnceLock<bool> = OnceLock::new();
    let asked = || {
        let on = middle_image::brings(SWITCH);
        if on {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: the cloth people wear goes half a step on as their bones do ({SWITCH})"
            );
        }
        on
    };
    *ASKED.get_or_init(asked) && TURNS.on()
}

pub(super) fn once() -> bool {
    static TURNS: Turns = Turns::of(ONCE);
    static ASKED: OnceLock<bool> = OnceLock::new();
    let is_off = |asked: String| matches!(asked.trim(), "0" | "off" | "false");
    *ASKED.get_or_init(|| !std::env::var(ONCE).is_ok_and(is_off)) && TURNS.on()
}

fn nodes_at_most() -> usize {
    static ASKED: OnceLock<usize> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = std::env::var(AT_MOST).ok().and_then(|asked| asked.trim().parse::<usize>().ok());
        asked.map_or(NODES_AT_MOST, |most| if most == 0 { usize::MAX } else { most })
    })
}

#[derive(Clone, Copy, Default)]
pub(super) struct People<'a> {
    pub(super) whose: Option<&'a [Whose]>,
    pub(super) follows: Option<&'a Follow>,
    pub(super) minus: Option<[f32; 3]>,
    pub(super) nodes_at_most: Option<usize>,
    pub(super) written: Option<&'a Written>,
    pub(super) is_posed: bool,
    pub(super) once: bool,
    pub(super) comes_again: bool,
}

impl People<'_> {
    fn metres_to(&self, wearer: &[u8; POSE]) -> f64 {
        let place: [f64; 3] = from_fn(|n| f32::from_le_bytes(from_fn(|k| wearer[4 * (12 + n) + k])).into());
        let metres = |minus: [f32; 3]| (0..3).map(|n| (place[n] + f64::from(minus[n])).powi(2)).sum::<f64>().sqrt();
        self.minus.map(metres).filter(|metres| metres.is_finite()).unwrap_or(f64::INFINITY)
    }

    fn knows_the_followed(&self) -> bool {
        self.whose.unwrap_or_default().iter().any(|whose| whose.part.is_some())
    }

    fn follows(&self, wearer: &Stands) -> bool {
        self.whose.unwrap_or_default().iter().any(|whose| whose.part.is_some() && whose.stands.as_ref() == Some(wearer))
    }
}

#[derive(Debug, PartialEq)]
struct Wearer {
    first: u32,
    nodes: usize,
    metres: f64,
    is_followed: bool,
    went_on: bool,
}

impl Wearer {
    fn before(&self, other: &Wearer) -> Ordering {
        let near = |wearer: &Wearer| wearer.metres * if wearer.went_on { STILL_NEAR } else { 1.0 };
        let apart = other.is_followed.cmp(&self.is_followed).then(near(self).total_cmp(&near(other)));
        apart.then(other.went_on.cmp(&self.went_on)).then(self.first.cmp(&other.first))
    }
}

fn nearest(mut wearers: Vec<(Stands, Wearer)>, at_most: usize) -> FastMap<Stands, bool> {
    wearers.sort_by(|(_, one), (_, other)| one.before(other));
    let mut taken = 0;
    let mut has_room = |n: usize, wearer: &Wearer| {
        let most = if wearer.went_on { (at_most as f64 * STILL_HOLDS) as usize } else { at_most };
        let has_room = n == 0 || wearer.is_followed || taken + wearer.nodes <= most;
        taken += if has_room { wearer.nodes } else { 0 };
        has_room
    };
    wearers.iter().enumerate().map(|(n, (stands, wearer))| (*stands, has_room(n, wearer))).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Went {
    On,
    Nowhere,
    Unknown,
    Leapt,
}

const WITH_ITS_WEARER: usize = 4;
const NODES: usize = 5;
const TIME: usize = 6;
const UNREAD: usize = 7;
const IMAGES: usize = 8;
const PUT_BACK: usize = 9;
const POSED: usize = 10;
const NODES_LEAP: usize = 11;
const OF_ANOTHER: usize = 12;
const NO_TURN: usize = 13;
const OF_NOBODY: usize = 14;
const FARTHER: usize = 15;
const NODES_FARTHER: usize = 16;
const COMES_AND_GOES: usize = 17;
const TOLD_OF: usize = 18;
const TO_FIND: usize = 19;
const TO_CHOOSE: usize = 20;
const TO_READ: usize = 21;
const TO_MATCH: usize = 22;
const TO_WRITE: usize = 23;
const IMAGES_LEAP: usize = 24;
const CHANGED: usize = 25;
const AS_NEXT: usize = 26;
const NOT_YET: usize = 27;
const NOT_WRITTEN: usize = 28;
const UNLIKELY: usize = 29;
const PASSED_BY: usize = 30;
const OF_ANOTHER_STEP: usize = 31;
const WHIRLING: usize = 32;
const GONE_FAR: usize = 33;
const WHIRLED: usize = 34;
const WORKED_OUT: usize = 35;
const BY_LOOK: usize = 36;
const SUMS_KEPT: usize = BY_LOOK + Look::ALL;
const LEARNS_EACH: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    First,
    Later,
    Posed,
    Learnt,
    Back,
    Strode,
}

impl Look {
    const ALL: usize = 6;
}

static SUMS: [AtomicU64; SUMS_KEPT] = [const { AtomicU64::new(0) }; SUMS_KEPT];

fn count(of: usize, many: usize) {
    SUMS[of].fetch_add(many as u64, Relaxed);
    #[cfg(test)]
    tests::counts(of, many as u64);
}

fn spent(on: Look, since: Instant) {
    let time = since.elapsed().as_nanos() as usize;
    count(TIME, time);
    count(BY_LOOK + on as usize, time);
}

fn took(of: usize, since: &mut Instant) {
    let now = Instant::now();
    count(of, (now - *since).as_nanos() as usize);
    *since = now;
}

pub(crate) fn taken() -> String {
    let sums = SUMS.each_ref().map(|sum| sum.swap(0, Relaxed));
    let [on, nowhere, unknown, leapt, with_its_wearer, nodes, time, unread, images, ..] = sums;
    let [put_back, posed, nodes_leap, of_another, no_turn, of_nobody, farther] = from_fn(|n| sums[PUT_BACK + n]);
    let [nodes_farther, comes_and_goes, told_of, find, choose, read, matched, write, images_leap, changed] =
        from_fn(|n| sums[NODES_FARTHER + n]);
    let [as_next, not_yet, not_written, unlikely, passed_by, of_another_step, whirling, gone_far, whirled] = from_fn(|n| sums[AS_NEXT + n]);
    if images + of_another + put_back == 0 {
        return String::new();
    }
    let each = |sum: u64| sum as f64 / images.max(1) as f64;
    let [first, later, once_posed, learnt, back, strode] = from_fn(|n| each(sums[BY_LOOK + n]) / 1e3);
    let by_look = format!(
        "; of that time, {first:.1} us in an image as it is first placed, {later:.1} as it is placed again, {once_posed:.1} once the pose \
         or the last moment has come, {learnt:.1} once it has left, {back:.1} to put it back and {strode:.1} where none is drawn; {} \
         sheets worked out for that: {ONCE}",
        sums[WORKED_OUT],
    );
    let by_the_next = match as_next + not_yet + not_written + unlikely + passed_by + of_another_step {
        0 => String::new(),
        _ => format!(
            "; {as_next} sheets of the player's went half way to where the title has them in the next image, {not_yet} had not been \
             written there yet, {not_written} were not told of there, {of_another_step} were of another image, {unlikely} were not \
             where they could be, and {passed_by} went on by themselves while the next image was not known: {}; {whirling} of those \
             that went half way have a piece that turned by over 40 degrees; {gone_far} of those not where they could be have one that \
             went more than a metre, and {whirled} have more than one in {ONE_IN_AT_MOST} that turned so",
            next::SWITCH
        ),
    };
    format!(
        ", {on} sheets of the cloth people wear with them in {images} images ({:.0} nodes and {:.3} ms in each: {:.1} us to \
         find them among {:.0} cards, {:.1} to choose the nearest, {:.1} to read them, {:.1} to know who wears them and {:.1} to \
         write them; {farther} on people farther than the {} nodes that go on, {:.0} nodes in each image, stay, and \
         {comes_and_goes} times someone's stopped going on for that: {AT_MOST}; {nodes_leap} nodes that leap, in {images_leap} \
         images, go with what they hang from alone, and {changed} hang from another bone than before; {posed} sheets as the \
         player's own pose has them, {nowhere} hang still, and {unknown} not seen before, \
         {leapt} that leap, {of_another} told in the list of another image, {no_turn} with a node that is no turn, \
         {with_its_wearer} whose wearer stays, {of_nobody} of nobody known and all of {unread} images not read stay as the \
         title has them; {put_back} put back for a title's image that draws them from the same place: {SWITCH}{by_the_next}{by_look})",
        each(nodes),
        each(time) / 1e6,
        each(find) / 1e3,
        each(told_of),
        each(choose) / 1e3,
        each(read) / 1e3,
        each(matched) / 1e3,
        each(write) / 1e3,
        nodes_at_most(),
        each(nodes_farther),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Worn {
    pub(super) card: u64,
    pub(super) nodes: u64,
    pub(super) of: u64,
}

impl Worn {
    pub(super) fn is_as(&self, other: &Worn) -> bool {
        (self.card, self.nodes) == (other.card, other.nodes)
    }

    pub(super) fn ring(&self) -> Range<u64> {
        self.nodes..self.nodes + RING
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sheet {
    ring: u64,
    first: u32,
    many: u32,
    holds: u32,
    of: u64,
}

impl Sheet {
    fn asked(self) -> (u64, usize) {
        (self.ring + u64::from(self.first) * NODE as u64, self.many as usize * NODE)
    }

    fn how_it_holds(self) -> Option<(u64, usize)> {
        let (from, len) = (u64::from(self.first) + u64::from(self.holds), (self.many as usize).next_multiple_of(NODE));
        let there = from * NODE as u64 + len as u64 <= RING;
        (self.holds >= self.many && there).then_some((self.ring + from * NODE as u64, len))
    }

    fn end(self) -> u32 {
        self.first + self.many
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Rings {
    shares: Vec<(u64, f32)>,
    before: FastMap<u64, u64>,
}

impl Rings {
    fn of(seen: &Seen, known: Option<&Rings>) -> Rings {
        let pairs = seen.rings.iter().map(|&([now, before], _)| (now, before));
        let known_before = known.filter(|known| known.before.len() < RINGS_AT_MOST).into_iter().flat_map(|known| known.before.clone());
        let before: FastMap<u64, u64> = known_before.chain(pairs).collect();
        let told = seen.rings.iter().map(|&([now, _], many)| (now, many)).chain(seen.cloth.iter().map(|worn| (worn.nodes, 1)));
        let all = told.clone().map(|(_, many)| many).sum::<u32>().max(1) as f32;
        let remembered = before.iter().filter_map(|(&now, before)| Some((now, REMEMBERED * known?.share(*before)?)));
        let mut rings = Rings::default();
        for (ring, share) in told.map(|(ring, many)| (ring, many as f32 / all)).chain(remembered) {
            match rings.shares.iter_mut().find(|(known, _)| *known == ring) {
                Some((_, known)) => *known += share,
                None => rings.shares.push((ring, share)),
            }
        }
        rings.shares.retain(|(_, share)| *share > FORGOTTEN);
        Rings { before, ..rings }
    }

    fn share(&self, of: u64) -> Option<f32> {
        self.shares.iter().find(|(ring, _)| *ring == of).map(|&(_, share)| share)
    }

    fn after(&self, ring: u64) -> Option<u64> {
        self.before.iter().find(|&(_, before)| *before == ring).map(|(&after, _)| after)
    }

    fn own(&self) -> Option<u64> {
        self.shares.iter().max_by(|(_, one), (_, other)| one.total_cmp(other)).map(|&(ring, _)| ring)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Posed {
    sheet: Sheet,
    mark: Option<u64>,
    nodes: Arc<[Node]>,
    holds: Option<(u64, Arc<[u8]>)>,
    now: Pose,
    was: Pose,
    wearers: Vec<usize>,
    kept: Kept,
    hung: OnceCell<Hung>,
    beside: OnceCell<Vec<Eight>>,
    alone: f32,
    as_next: Cell<bool>,
    was_read: Cell<bool>,
    owed: Cell<bool>,
    learns: Cell<bool>,
}

#[derive(Clone, Debug, PartialEq)]
struct Further {
    at: u64,
    nodes: Arc<[Node]>,
    now: Pose,
    was: Pose,
    leap: Vec<usize>,
    ahead: f32,
    owed: Cell<bool>,
}

impl Further {
    fn patch(&self) -> Patch {
        count(WORKED_OUT, 1);
        Patch { at: self.at, was: Bytes::default(), now: bytes_of(&self.now.further(&self.was, self.ahead, &self.nodes, &self.leap)) }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Steps {
    by: FastMap<u32, Arc<[f32]>>,
    poses: FastMap<(u64, u32), Pose>,
    left: FastMap<(u64, u32), Arc<[Node]>>,
    held: FastMap<(u64, u32), (u64, Arc<[u8]>)>,
    posed: Vec<Posed>,
    further: Vec<Further>,
    led: bool,
    unlearnt: u32,
    kept: FastMap<u32, Kept>,
    followed: Vec<u32>,
    rings: Rings,
}

impl Steps {
    pub(super) fn goes_on(&self) -> bool {
        !self.left.is_empty()
    }

    pub(super) fn owes(&self) -> bool {
        self.further.iter().any(|further| further.owed.get()) || self.posed.iter().any(|posed| posed.owed.get())
    }

    fn owed_further(&self) -> impl Iterator<Item = Patch> {
        self.further.iter().filter(|further| further.owed.replace(false)).map(Further::patch)
    }

    pub(super) fn left_where_moved(&self) -> impl Iterator<Item = Patch> {
        let nodes = self.left.iter().map(|(&(ring, first), nodes)| (ring + u64::from(first) * NODE as u64, bytes_of(nodes)));
        let held = self.held.values().map(|(at, holds)| (*at, Bytes::from(&holds[..])));
        nodes.chain(held).map(|(at, was)| Patch { at, now: was.clone(), was })
    }

    pub(super) fn awaits_the_next(&self, written: &Written) -> bool {
        self.posed.iter().any(|posed| posed.asks(&self.rings).is_some_and(|(now, then)| written.awaits(now, then)))
    }

    pub(super) fn gains_from_the_next(&self, written: &Written) -> bool {
        let is_new = |posed: &Posed| {
            !posed.as_next.get() && posed.asks(&self.rings).is_some_and(|(now, then)| matches!(written.its(now, then), Its::Whole(_)))
        };
        self.posed.iter().any(is_new)
    }

    fn went(&self, sheet: Sheet, by: &[f32], goes: bool) -> Went {
        let each = |of_one: f32| of_one * sheet.many as f32;
        let step = by.iter().sum::<f32>();
        match self.by.get(&sheet.first).filter(|known| known.len() == by.len()).map(|known| known.iter().sum::<f32>()) {
            _ if step <= each(STILL) => Went::Nowhere,
            Some(before) if step <= LEAP * before.max(each(LITTLE)) || goes && step <= each(FAR) => Went::On,
            Some(_) => Went::Leapt,
            None => Went::Unknown,
        }
    }
}

fn sheets(image: &Image<'_>, cloth: &[Worn]) -> Option<Vec<Sheet>> {
    let asked: Vec<_> = cloth.iter().map(|worn| (worn.card, TOLD)).collect();
    let mut told = vec![0; TOLD * asked.len()];
    count(TOLD_OF, asked.len());
    if !(image.read_all)(&asked, &mut told) {
        return None;
    }
    let of_one = |(told, worn): (&[u8; TOLD], &Worn)| -> [Option<Sheet>; SHEETS] {
        let word = |n: usize| u32::from_le_bytes(from_fn(|k| told[4 * n + k]));
        from_fn(|n| {
            let (first, weighs, holds, many) = (word(n), f32::from_bits(word(SHEETS + n)), word(2 * SHEETS + n), word(3 * SHEETS + n));
            let there = (u64::from(first) + u64::from(many)) * NODE as u64 <= RING;
            let worn = Sheet { ring: worn.nodes, first, many, holds, of: worn.of };
            (first != u32::MAX && weighs > 0.0 && (1..=MOST).contains(&many) && there).then_some(worn)
        })
    };
    let mut all: Vec<Sheet> = told.as_chunks::<TOLD>().0.iter().zip(cloth).flat_map(of_one).flatten().collect();
    all.sort_unstable_by_key(|sheet| (sheet.ring, sheet.first, Reverse(sheet.many)));
    let mut free = (0, 0);
    all.retain(|sheet| {
        let alone = sheet.ring != free.0 || sheet.first >= free.1;
        free = (sheet.ring, if sheet.ring == free.0 { free.1.max(sheet.end()) } else { sheet.end() });
        alone
    });
    Some(all)
}

fn of_this_image(image: &Image<'_>, seen: &Seen, rings: &Rings) -> Option<(Vec<Sheet>, Vec<Sheet>)> {
    let own = rings.own();
    let (all, late): (Vec<_>, Vec<_>) = sheets(image, &seen.cloth)?.into_iter().partition(|sheet| own == Some(sheet.ring));
    count(OF_ANOTHER, late.len());
    Some((all, late))
}

fn read(image: &Image<'_>, sheets: &[Sheet]) -> Option<Vec<Arc<[Node]>>> {
    let asked: Vec<_> = sheets.iter().map(|sheet| sheet.asked()).collect();
    let mut nodes: Vec<Node> = vec![[0; 4]; sheets.iter().map(|sheet| sheet.many as usize).sum()];
    let into = unsafe { std::slice::from_raw_parts_mut(nodes.as_mut_ptr().cast::<u8>(), size_of_val(&nodes[..])) };
    if !(image.read_all)(&asked, into) {
        return None;
    }
    let mut left = &nodes[..];
    let of_one = |sheet: &Sheet| {
        let (these, after) = left.split_at(sheet.many as usize);
        left = after;
        these.into()
    };
    Some(sheets.iter().map(of_one).collect())
}

type Wearers = FastMap<u64, [u8; POSE]>;

fn wearers(image: &Image<'_>, of: impl Iterator<Item = u64>) -> Option<Wearers> {
    let mut asked: Vec<_> = of.filter(|&of| of != 0).map(|of| (of, POSE)).collect();
    asked.sort_unstable();
    asked.dedup();
    let mut poses = vec![0; POSE * asked.len()];
    let read = asked.is_empty() || (image.read_all)(&asked, &mut poses);
    read.then(|| asked.iter().map(|&(of, _)| of).zip(poses.as_chunks::<POSE>().0.iter().copied()).collect())
}

fn chosen(
    image: &Image<'_>, sheets: &mut Vec<Sheet>, known: Option<&Steps>, people: &People<'_>,
) -> Option<(FastMap<u64, Stands>, Vec<u32>)> {
    let poses = wearers(image, sheets.iter().map(|sheet| sheet.of))?;
    let stands: FastMap<u64, Stands> = poses.iter().map(|(&of, pose)| (of, bones::turn_and_place(pose))).collect();
    let went_on = |sheet: &Sheet| known.is_some_and(|known| known.by.contains_key(&sheet.first));
    let nobody = |of: u64| [of as u32, (of >> 32) as u32, u32::MAX, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let stands_there = |of: u64| stands.get(&of).copied().unwrap_or_else(|| nobody(of));
    let of_the_followed = |sheet: &&Sheet| stands.get(&sheet.of).is_some_and(|stands| people.follows(stands));
    let followed: Vec<u32> = match people.knows_the_followed() {
        true => sheets.iter().filter(of_the_followed).map(|sheet| sheet.first).collect(),
        false => known.map(|known| known.followed.clone()).unwrap_or_default(),
    };
    let mut all = FastMap::<Stands, Wearer>::default();
    for sheet in &*sheets {
        let there = stands_there(sheet.of);
        let new = || Wearer {
            first: sheet.first,
            nodes: 0,
            metres: poses.get(&sheet.of).map_or(f64::INFINITY, |pose| people.metres_to(pose)),
            is_followed: false,
            went_on: false,
        };
        let wearer = all.entry(there).or_insert_with(new);
        wearer.nodes += sheet.many as usize;
        wearer.went_on |= went_on(sheet);
        wearer.is_followed |= followed.contains(&sheet.first);
    }
    let goes = nearest(all.into_iter().collect(), people.nodes_at_most.unwrap_or_else(nodes_at_most));
    sheets.retain(|sheet| {
        let goes = goes[&stands_there(sheet.of)];
        if !goes {
            count(FARTHER, 1);
            count(NODES_FARTHER, sheet.many as usize);
            count(COMES_AND_GOES, usize::from(went_on(sheet)));
        }
        goes
    });
    Some((stands, followed))
}

#[derive(Debug)]
struct Hangs {
    all: Vec<(u64, u32)>,
    stands: FastMap<u64, Stands>,
    followed: Vec<u32>,
    rings: Rings,
    late: Vec<Sheet>,
    sheets: Vec<Sheet>,
    marks: Vec<Option<u64>>,
    nodes: Vec<Arc<[Node]>>,
    now: Vec<Option<Pose>>,
    was: Vec<Option<Pose>>,
    stand: OnceLock<(Vec<u64>, Arc<[Option<Stands>]>)>,
    further: Vec<OnceLock<((u32, bool), Bytes)>>,
}

impl Hangs {
    fn read(image: &Image<'_>, seen: &Seen, known: Option<&Steps>, people: &People<'_>, since: &mut Instant) -> Option<Hangs> {
        let rings = Rings::of(seen, known.map(|known| &known.rings));
        let (mut sheets, late) = of_this_image(image, seen, &rings)?;
        took(TO_FIND, since);
        let all = sheets.iter().map(|sheet| (sheet.of, sheet.first)).collect();
        let (stands, followed) = chosen(image, &mut sheets, known, people)?;
        took(TO_CHOOSE, since);
        let marks = sheets.iter().map(|sheet| people.written?.whole(sheet.asked().0)).collect();
        let nodes = read(image, &sheets)?;
        let now = nodes.iter().map(|nodes| Pose::of(nodes)).collect();
        let as_known = |sheet: &Sheet| {
            let pose = known?.poses.get(&(*rings.before.get(&sheet.ring)?, sheet.first))?;
            (pose.len() == sheet.many as usize).then(|| pose.clone())
        };
        let mut was: Vec<Option<Pose>> = sheets.iter().map(as_known).collect();
        let there = |n: &usize| rings.before.get(&sheets[*n].ring).map(|&ring| (*n, Sheet { ring, ..sheets[*n] }));
        let (which, before): (Vec<usize>, Vec<Sheet>) = (0..sheets.len()).filter(|&n| was[n].is_none()).filter_map(|n| there(&n)).unzip();
        if !before.is_empty()
            && let Some(before) = read(image, &before)
        {
            which.into_iter().zip(before).for_each(|(n, nodes)| was[n] = Pose::of(&nodes));
        }
        took(TO_READ, since);
        let (stand, further) = (OnceLock::new(), sheets.iter().map(|_| OnceLock::new()).collect());
        Some(Hangs { all, stands, followed, rings, late, sheets, marks, nodes, now, was, stand, further })
    }

    fn follows_as(&self, people: &People<'_>) -> bool {
        let follows = |of: &u64| self.stands.get(of).is_some_and(|stands| people.follows(stands));
        !people.knows_the_followed() || self.all.iter().all(|(of, first)| follows(of) == self.followed.contains(first))
    }

    fn once_further(&self, n: usize, by: (u32, bool), further: impl Fn() -> Bytes) -> Bytes {
        let (known, there) = self.further[n].get_or_init(|| (by, further()));
        if *known == by { there.clone() } else { further() }
    }

    fn each(&self) -> impl Iterator<Item = (usize, Sheet, &Pose, &Pose)> {
        (0..self.sheets.len()).filter_map(|n| Some((n, self.sheets[n], self.now[n].as_ref()?, self.was[n].as_ref()?)))
    }

    fn who_stands(&self, image: &Image<'_>, whose: &[Whose]) -> Option<Arc<[Option<Stands>]>> {
        let is_of = |(of, _): &&(Vec<u64>, Arc<[Option<Stands>]>)| of.iter().copied().eq(whose.iter().map(|whose| whose.of));
        if let Some((_, stand)) = self.stand.get().filter(is_of) {
            return Some(stand.clone());
        }
        let left = whose.iter().filter(|whose| whose.stands.is_none() && !self.stands.contains_key(&whose.of)).map(|whose| whose.of);
        let others = wearers(image, left)?;
        let stands = |of: &u64| self.stands.get(of).copied().or_else(|| others.get(of).map(bones::turn_and_place));
        let stand: Arc<[_]> = whose.iter().map(|whose| whose.stands.or_else(|| stands(&whose.of))).collect();
        _ = self.stand.set((whose.iter().map(|whose| whose.of).collect(), stand.clone()));
        Some(stand)
    }

    fn steps(&self, known: Option<&Steps>) -> Steps {
        let late = self.late.iter().filter_map(|sheet| Some((sheet.first, known?.by.get(&sheet.first)?.clone())));
        let by = self.each().map(|(_, sheet, now, was)| (sheet.first, now.steps_since(was)));
        let by = late.chain(by).collect();
        let poses = self.sheets.iter().zip(&self.now).filter_map(|(sheet, now)| Some(((sheet.ring, sheet.first), now.clone()?)));
        let there = |first: &u32| self.sheets.iter().chain(&self.late).any(|sheet| sheet.first == *first);
        let kept = known.into_iter().flat_map(|known| &known.kept).filter(|(first, _)| there(first));
        let kept = kept.map(|(&first, kept)| (first, kept.clone())).collect();
        let (poses, followed, rings) = (poses.collect(), self.followed.clone(), self.rings.clone());
        Steps { by, poses, kept, followed, rings, ..Steps::default() }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Once {
    hangs: OnceLock<Option<Arc<Hangs>>>,
    once_known: OnceLock<Option<Arc<Hangs>>>,
    counted: OnceLock<()>,
}

impl PartialEq for Once {
    fn eq(&self, _: &Once) -> bool {
        true
    }
}

impl Eq for Once {}

impl Once {
    fn read(&self, people: &People<'_>, mut read: impl FnMut() -> Option<Hangs>) -> Option<Arc<Hangs>> {
        let mut read = || read().map(Arc::new);
        if people.written.is_none() {
            return read();
        }
        let first = self.hangs.get_or_init(&mut read);
        match first {
            Some(hangs) if !hangs.follows_as(people) => self.once_known.get_or_init(read).clone().or_else(|| first.clone()),
            _ => first.clone(),
        }
    }

    fn is_the_first(&self) -> bool {
        self.counted.set(()).is_ok()
    }
}

pub(super) fn strode(image: &Image<'_>, seen: &Seen, known: Option<&Steps>) -> Option<Steps> {
    if seen.cloth.is_empty() {
        return None;
    }
    let (since, mut at) = (Instant::now(), Instant::now());
    let steps = Hangs::read(image, seen, known, &People::default(), &mut at).map(|hangs| hangs.steps(known));
    spent(Look::Strode, since);
    steps
}

pub(super) fn patches(
    image: &Image<'_>, seen: &Seen, ahead: f32, known: Option<&Steps>, people: People<'_>, out: &mut Vec<Patch>,
) -> Steps {
    if seen.cloth.is_empty() || ahead == 0.0 {
        return Steps::default();
    }
    let since = Instant::now();
    let steps = moved(image, seen, ahead, known, people, out);
    let is_the_first = seen.hangs.is_the_first();
    count(UNREAD, usize::from(steps.is_none()));
    count(IMAGES, usize::from(steps.as_ref().is_none_or(|steps| !steps.poses.is_empty()) && is_the_first));
    spent(if is_the_first { Look::First } else { Look::Later }, since);
    steps.unwrap_or_default()
}

fn moved(image: &Image<'_>, seen: &Seen, ahead: f32, known: Option<&Steps>, people: People<'_>, out: &mut Vec<Patch>) -> Option<Steps> {
    let since = &mut Instant::now();
    let hangs = seen.hangs.read(&people, || Hangs::read(image, seen, known, &people, since))?;
    let unlearnt = known.map_or(0, |known| known.unlearnt + 1) % LEARNS_EACH;
    let mut steps = Steps { led: people.follows.is_some(), unlearnt, ..hangs.steps(known) };
    if hangs.sheets.is_empty() {
        return Some(steps);
    }
    let People { whose: Some(whose), follows, written, .. } = people else {
        count(WITH_ITS_WEARER, hangs.sheets.len());
        return Some(steps);
    };
    let (stand, none) = (hangs.who_stands(image, whose)?, Steps::default());
    let (known, mut limbs, mut leaps) = (known.unwrap_or(&none), None, 0);
    let passes_by = written.is_some() && follows.is_none() && known.led;
    let once = people.once && written.is_some();
    let no_turn = hangs.now.iter().filter(|now| now.is_none()).count();
    count(NO_TURN, no_turn);
    count(Went::Unknown as usize, hangs.sheets.len() - no_turn - hangs.each().count());
    took(TO_MATCH, since);
    for (n, sheet, now, was) in hangs.each() {
        let there = hangs.stands.get(&sheet.of);
        let wearers: Vec<usize> = (0..whose.len()).filter(|&n| there.is_some() && stand[n].as_ref() == there).collect();
        let wearer = |goes: Option<bool>| wearers.iter().any(|&wearer| whose[wearer].goes == goes);
        let [goes, stays, still] = [Some(true), Some(false), None].map(wearer);
        if !goes && (stays || !still) {
            count(if stays { WITH_ITS_WEARER } else { OF_NOBODY }, 1);
            continue;
        }
        let has_limbs = wearers.iter().any(|&wearer| whose[wearer].part.is_some());
        let by = &steps.by[&sheet.first];
        let went = match known.went(sheet, by, goes) {
            Went::Leapt if has_limbs => {
                steps.kept.remove(&sheet.first);
                Went::On
            }
            went => went,
        };
        count(went as usize, 1);
        if !(went == Went::On || went == Went::Nowhere && has_limbs) {
            continue;
        }
        count(NODES, now.len());
        steps.left.insert((sheet.ring, sheet.first), hangs.nodes[n].clone());
        let (at, nodes) = (sheet.asked().0, &hangs.nodes[n]);
        count(PASSED_BY, usize::from(has_limbs && passes_by));
        if !has_limbs || passes_by {
            let least = LITTLE.max(by.iter().sum::<f32>() / by.len() as f32);
            let before = known.by.get(&sheet.first).filter(|before| before.len() == by.len());
            let follows_on = |n: usize| by[n] <= LEAP * least.max(before.map_or(0.0, |before| before[n])) || goes && by[n] <= FAR;
            let leap: Vec<usize> = (0..by.len()).filter(|&n| !follows_on(n)).collect();
            leaps += leap.len();
            if once && (people.comes_again || passes_by && has_limbs) {
                let (nodes, now, was) = (nodes.clone(), now.clone(), was.clone());
                out.push(as_told(at, &nodes));
                steps.further.push(Further { at, nodes, now, was, leap, ahead, owed: Cell::new(true) });
                continue;
            }
            let further = || {
                count(WORKED_OUT, 1);
                bytes_of(&now.further(was, ahead, nodes, &leap))
            };
            out.push(Patch { at, was: Bytes::default(), now: hangs.once_further(n, (ahead.to_bits(), goes), further) });
            continue;
        }
        count(POSED, 1);
        let holds = sheet.how_it_holds().filter(|_| written.is_some()).and_then(|(at, len)| {
            let mut holds = vec![0; len];
            (image.read_all)(&[(at, len)], &mut holds).then(|| (at, holds.into()))
        });
        steps.held.extend(holds.clone().map(|holds| ((sheet.ring, sheet.first), holds)));
        let posed = Posed {
            sheet,
            mark: hangs.marks[n],
            nodes: nodes.clone(),
            holds,
            now: now.clone(),
            was: was.clone(),
            wearers,
            kept: steps.kept.entry(sheet.first).or_default().clone(),
            hung: OnceCell::new(),
            beside: OnceCell::new(),
            alone: OF_ITS_OWN * ahead,
            as_next: Cell::new(false),
            was_read: Cell::new(false),
            owed: Cell::new(false),
            learns: Cell::new(false),
        };
        let half_way = written.filter(|_| people.is_posed).and_then(|written| posed.half_way(image, &steps.rings, written));
        let learns = half_way.is_none() || steps.unlearnt == 0 || !posed.kept.knows(posed.now.len());
        if once {
            posed.learns.set(learns);
        } else if learns {
            posed.hangs(whose, follows, &mut limbs);
        }
        match half_way {
            Some(patches) => out.extend(patches),
            None if once => {
                posed.owed.set(true);
                out.push(as_told(at, nodes));
            }
            None => {
                leaps += posed.beside().1;
                out.push(posed.patch(whose, follows, ahead));
            }
        }
        steps.posed.push(posed);
    }
    count(NODES_LEAP, leaps);
    count(IMAGES_LEAP, usize::from(leaps > 0));
    took(TO_WRITE, since);
    Some(steps)
}

pub(super) fn posed_again(
    image: &Image<'_>, steps: &Steps, (whose, follows): (Option<&[Whose]>, Option<&Follow>), ahead: f32, written: Option<&Written>,
) -> Vec<Patch> {
    let (since, whose, mut limbs) = (Instant::now(), whose.unwrap_or_default(), None);
    let one = |posed: &Posed| {
        posed.owed.set(false);
        let half_way = written.and_then(|written| posed.half_way(image, &steps.rings, written));
        half_way.unwrap_or_else(|| {
            posed.hangs(whose, follows, &mut limbs);
            vec![posed.patch(whose, follows, ahead)]
        })
    };
    let patches: Vec<_> = steps.posed.iter().flat_map(one).chain(steps.owed_further()).collect();
    if !patches.is_empty() {
        spent(Look::Posed, since);
    }
    patches
}

pub(super) fn as_it_leaves(
    image: &Image<'_>, steps: &Steps, (whose, follows): (Option<&[Whose]>, Option<&Follow>), ahead: f32, written: Option<&Written>,
) -> Vec<Patch> {
    let (since, whose, mut limbs, mut leaps) = (Instant::now(), whose.unwrap_or_default(), None, 0);
    let one = |posed: &Posed| {
        let is_new = |written: &&Written| {
            let asks = posed.asks(&steps.rings).filter(|_| !posed.was_read.get());
            asks.is_some_and(|(now, then)| matches!(written.its(now, then), Its::Whole(_)))
        };
        let half_way = written.filter(is_new).and_then(|written| posed.half_way(image, &steps.rings, written));
        half_way.unwrap_or_else(|| {
            posed.hangs(whose, follows, &mut limbs);
            leaps += posed.beside().1;
            vec![posed.patch(whose, follows, ahead)]
        })
    };
    let mut patches: Vec<_> = steps.posed.iter().filter(|posed| posed.owed.replace(false)).flat_map(one).collect();
    patches.extend(steps.owed_further());
    count(NODES_LEAP, leaps);
    count(IMAGES_LEAP, usize::from(leaps > 0));
    spent(Look::Posed, since);
    patches
}

pub(super) fn learns(steps: &Steps, (whose, follows): (Option<&[Whose]>, Option<&Follow>)) {
    let left: Vec<_> = steps.posed.iter().filter(|posed| posed.learns.replace(false) && posed.hung.get().is_none()).collect();
    if !left.is_empty() {
        let (since, whose, mut limbs) = (Instant::now(), whose.unwrap_or_default(), None);
        left.into_iter().for_each(|posed| posed.hangs(whose, follows, &mut limbs));
        spent(Look::Learnt, since);
    }
}

pub(super) fn before(image: &Image<'_>, seen: &Seen, shown: &mut Steps, out: &mut Vec<Patch>) {
    if shown.left.is_empty() || seen.cloth.is_empty() {
        return;
    }
    let since = Instant::now();
    let there: Vec<Worn> = seen.cloth.iter().filter(|worn| shown.left.keys().any(|&(ring, _)| ring == worn.nodes)).copied().collect();
    let mut again = if there.is_empty() { Vec::new() } else { sheets(image, &there).unwrap_or_default() };
    again.retain(|sheet| shown.left.remove(&(sheet.ring, sheet.first)).is_some());
    let mut puts_back = |(at, len): (u64, usize)| {
        let mut now = vec![0; len];
        let is_read = (image.read_all)(&[(at, len)], &mut now);
        out.extend(is_read.then(|| Patch { at, was: Bytes::default(), now: now.into() }));
        is_read
    };
    for sheet in again {
        count(PUT_BACK, usize::from(puts_back(sheet.asked())));
        if let Some((at, holds)) = shown.held.remove(&(sheet.ring, sheet.first)) {
            puts_back((at, holds.len()));
        }
    }
    spent(Look::Back, since);
}

pub(super) fn drawn_from(image: &Image<'_>, seen: &Seen) -> Vec<Range<u64>> {
    let drawn = if seen.cloth.is_empty() { None } else { sheets(image, &seen.cloth) };
    drawn.into_iter().flatten().map(Sheet::asked).map(|(at, len)| at..at + len as u64).collect()
}

fn limbs_of(whose: &[Whose], wearers: &[usize]) -> Limbs {
    let worn = |&wearer: &usize| {
        let Whose { first, ref part, .. } = whose[wearer];
        Some(limbs::Worn { first, part: part.as_ref()? })
    };
    let mut all: Vec<_> = wearers.iter().filter_map(worn).collect();
    all.sort_by_key(|worn| Reverse(worn.part.now.len()));
    Limbs::of(all.into_iter())
}

fn half_a_step_of(whose: &[Whose], follows: Option<&Follow>, (first, n): Limb, ahead: f32) -> Option<[Bone; 2]> {
    let part = whose.iter().find(|whose| whose.first == first)?.part.as_ref()?;
    let (now, was) = (part.now.get(n)?, part.was.get(n)?);
    let half = match follows.and_then(|follows| follows.bones(first, part.now.len() as u32)) {
        Some(half) => half[n].clone(),
        None => now.further(was, ahead)?,
    };
    Some([now.clone(), half])
}

impl Posed {
    fn hangs(&self, whose: &[Whose], follows: Option<&Follow>, limbs: &mut Option<(Vec<usize>, Limbs)>) {
        self.hung.get_or_init(|| {
            if limbs.as_ref().is_none_or(|(of, _)| *of != self.wearers) {
                let names = follows.map_or(&[][..], Follow::names);
                *limbs = Some((self.wearers.clone(), limbs_of(whose, &self.wearers).in_the_order_of(names)));
            }
            let (_, limbs) = limbs.as_ref().expect("the limbs of who wears it");
            let hung = limbs.carry(&self.was, &self.now, &self.kept);
            count(CHANGED, hung.changed);
            hung
        });
    }

    fn hung(&self) -> &Hung {
        self.hung.get().expect("what it hangs from is found first")
    }

    fn beside(&self) -> (&[Eight], usize) {
        let mut leap = 0;
        let beside = self.beside.get_or_init(|| {
            let (beside, leaps) = self.now.beside_their_limbs(&self.was, self.hung(), self.alone);
            leap = leaps;
            beside
        });
        (beside, leap)
    }

    fn patch(&self, whose: &[Whose], follows: Option<&Follow>, ahead: f32) -> Patch {
        count(WORKED_OUT, 1);
        let nodes = self.carried(|limb| half_a_step_of(whose, follows, limb, ahead));
        Patch { at: self.sheet.asked().0, was: Bytes::default(), now: bytes_of(&nodes) }
    }

    fn there(&self, rings: &Rings) -> Option<Sheet> {
        Some(Sheet { ring: rings.after(self.sheet.ring)?, ..self.sheet })
    }

    fn asks(&self, rings: &Rings) -> Option<(u64, u64)> {
        Some((self.mark?, self.there(rings)?.asked().0))
    }

    fn half_way(&self, image: &Image<'_>, rings: &Rings, written: &Written) -> Option<Vec<Patch>> {
        let its = self.asks(rings).map_or(Its::Unknown, |(now, then)| written.its(now, then));
        let Its::Whole(mark) = its else {
            count([NOT_WRITTEN, OF_ANOTHER_STEP, NOT_YET][usize::from(its != Its::Unknown) + usize::from(its == Its::ToCome)], 1);
            return None;
        };
        self.was_read.set(true);
        count(WORKED_OUT, 1);
        let went = self.half_way_to(image, self.there(rings)?).filter(|_| written.still_holds(mark));
        count(if went.is_some() { AS_NEXT } else { UNLIKELY }, 1);
        self.as_next.set(went.is_some());
        let (patches, leaps) = went?;
        count(WHIRLING, usize::from(leaps > 0));
        Some(patches)
    }

    fn half_way_to(&self, image: &Image<'_>, there: Sheet) -> Option<(Vec<Patch>, usize)> {
        let next = Pose::of(&read(image, &[there])?[0])?;
        let leaps = next.leaps_since(&self.now, FAR);
        count(GONE_FAR, usize::from(leaps.is_none()));
        let leaps = leaps?;
        if leaps * ONE_IN_AT_MOST > self.now.len() {
            count(WHIRLED, 1);
            return None;
        }
        let nodes = self.now.towards(&next, HALF, &self.nodes);
        let mut patches = vec![Patch { at: self.sheet.asked().0, was: Bytes::default(), now: bytes_of(&nodes) }];
        if let Some(((at, now), (then, len))) = self.holds.as_ref().zip(there.how_it_holds()) {
            let mut holds = vec![0; len];
            if !(image.read_all)(&[(then, len)], &mut holds) {
                return None;
            }
            let own = self.sheet.many as usize;
            holds[..own].iter_mut().zip(&now[..]).for_each(|(then, now)| *then = then.midpoint(*now));
            holds[own..].copy_from_slice(&now[own..]);
            patches.push(Patch { at: *at, was: Bytes::default(), now: holds.into() });
        }
        Some((patches, leaps))
    }

    fn carried(&self, half_a_step: impl Fn(Limb) -> Option<[Bone; 2]>) -> Vec<Node> {
        let steps: Vec<_> = self.hung().limbs.iter().map(|limb| limb.and_then(&half_a_step)).collect();
        rigid::carried(self.beside().0, &self.hung().by, &limbs::steps(&steps), &self.nodes)
    }
}

fn as_told(at: u64, nodes: &[Node]) -> Patch {
    Patch { at, was: Bytes::default(), now: bytes_of(nodes) }
}

fn bytes_of(nodes: &[Node]) -> Bytes {
    unsafe { std::slice::from_raw_parts(nodes.as_ptr().cast::<u8>(), size_of_val(nodes)) }.into()
}
