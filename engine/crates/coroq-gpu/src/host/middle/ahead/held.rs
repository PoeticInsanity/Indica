// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::borrow::Cow;
use std::collections::VecDeque;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::{D3D12_RANGE, ID3D12CommandList, ID3D12Resource};

use self::behind::{AsDrawn, Behind, Place, Posed, as_drawn};
use super::owed::is_of_a_body;
use super::{Onto, Patch, Read, Seen, Side, lock};
use crate::diag::shown_snaps;
use crate::host::middle::pace;
use crate::host::{FastMap, Host, retire};
use crate::memory::fed_heap;
use crate::memory::host_pools::Pool;
use crate::presentation::between::{self, Drew, OWN_PLACES, Steps};

mod after;
mod behind;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_BONES_HELD";
const PIECE: usize = 16;
const BONE: usize = 48;
const STANDS_AT: u64 = 48;
const MOST: usize = 8 << 20;
const LISTS_KEPT: usize = 256;
const IMAGES_KEPT: usize = 4;
const MOST_SAID: u64 = 400;
const NAME: &str = "layer: the bones the card holds, looked at once their image is drawn";

const IMAGES: usize = 0;
const THINGS: usize = 1;
const BY_US: usize = 3;
const BY_OTHERS: usize = 5;
const SINCE: usize = 7;
const LATE: usize = 9;
const BACK: usize = 12;
const AS_SENT: usize = 14;
const DRAWN: usize = 18;
const LOST: usize = 23;
const CLOTH_BACK: usize = 25;
const COUNTED: usize = 27;

static SUMS: [[AtomicU64; COUNTED]; Side::ALL] = [const { [const { AtomicU64::new(0) }; COUNTED] }; Side::ALL];
static WAITS: Mutex<Vec<(u64, Held)>> = Mutex::new(Vec::new());
static GOES_BACK: Mutex<Vec<Patch>> = Mutex::new(Vec::new());
static WENT_BACK: Mutex<Vec<(u64, Vec<Patch>)>> = Mutex::new(Vec::new());
static WRITTEN: Mutex<VecDeque<Written>> = Mutex::new(VecDeque::new());
static POSED: Mutex<VecDeque<Posed>> = Mutex::new(VecDeque::new());

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var(SWITCH).is_ok_and(|value| value.trim() == "1");
        if on {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: the bones and the instances the card holds once an image of the title is drawn are \
                 compared with the title's, and who wrote those that differ is looked for ({SWITCH}=1, for trials, slow)"
            );
        }
        on
    })
}

#[derive(Clone)]
pub(super) struct Written {
    number: u64,
    name: &'static str,
    side: Side,
    places: Vec<(u64, usize, usize)>,
    bytes: Arc<[u8]>,
}

impl Written {
    pub(super) fn at(&self, at: u64, len: usize) -> Option<&[u8]> {
        let place = self.places.partition_point(|&(from, _, long)| from + long as u64 <= at);
        let &(from, start, long) = self.places.get(place)?;
        let first = usize::try_from(at.checked_sub(from)?).ok()?;
        (first + len <= long).then(|| &self.bytes[start + first..][..len])
    }
}

pub(super) fn written(onto: &[Onto], bytes: &[u8], (number, name): (u64, &'static str), side: Side) {
    if !on() && !super::reads::on() {
        return;
    }
    let of = |(copy, places): &Onto| {
        let (start, _) = copy.span();
        let first = copy.offset_in(start).filter(|_| copy.fed());
        let there = |first: u64| places.iter().map(move |&(to, from, len)| (start + (to - first), from, len));
        first.into_iter().flat_map(there).collect::<Vec<_>>()
    };
    let mut places: Vec<_> = onto.iter().flat_map(of).collect();
    places.sort_unstable();
    let mut all = lock(&WRITTEN);
    all.truncate(LISTS_KEPT - 1);
    all.push_front(Written { number, name, side, places, bytes: bytes.into() });
}

pub(super) fn among_written<T>(since: u64, of: impl FnOnce(&[&Written]) -> T) -> T {
    let written = lock(&WRITTEN);
    of(&written.iter().filter(|list| list.number >= since).collect::<Vec<_>>())
}

pub(super) fn goes_back(patches: Vec<&Patch>) {
    if on() {
        lock(&GOES_BACK).extend(patches.into_iter().cloned());
    }
}

pub(super) fn went_back(ends: u64) {
    let (bodies, cloth): (Vec<_>, Vec<_>) = std::mem::take(&mut *lock(&GOES_BACK)).into_iter().partition(is_of_a_body);
    written_among(CLOTH_BACK, cloth);
    if !bodies.is_empty() {
        lock(&WENT_BACK).push((ends, bodies));
    }
}

fn written_among(of: usize, patches: Vec<Patch>) -> Vec<(Vec<u8>, Patch)> {
    let sums = &SUMS[Side::With as usize];
    sums[of].fetch_add(patches.len() as u64, Relaxed);
    let written_since = |patch: Patch| Some((written_since(&patch)?, patch));
    let written: Vec<_> = patches.into_iter().filter_map(written_since).collect();
    sums[of + 1].fetch_add(written.len() as u64, Relaxed);
    written
}

fn is_back(patches: Vec<Patch>) {
    after::looks_at(written_among(BACK, patches));
}

#[derive(Default)]
pub(super) struct AsSent {
    seen: FastMap<Place, Option<Arc<[u8]>>>,
    draws: FastMap<Place, u32>,
    now: Vec<(Place, Arc<[u8]>)>,
    behind: Vec<Arc<Behind>>,
}

impl Drop for AsSent {
    fn drop(&mut self) {
        let posed: Posed = self.seen.drain().filter_map(|(place, bytes)| Some((place, bytes?))).collect();
        if !posed.is_empty() {
            let mut all = lock(&POSED);
            all.truncate(IMAGES_KEPT - 1);
            all.push_front(posed);
        }
    }
}

impl AsSent {
    pub(super) fn sees(&mut self, read: &Read<'_>, seen: &Seen) {
        let drawn = read.image(|image| between::bones_drawn_from(image, seen)).into_iter();
        let mut asked: Vec<_> = drawn.map(|place| (place.start, (place.end - place.start) as usize)).collect();
        asked.retain(|&(at, len)| len <= MOST && fed_heap::holds(at, len as u64));
        asked.sort_unstable();
        asked.dedup();
        self.now.clear();
        asked.iter().for_each(|&place| *self.draws.entry(place).or_default() += 1);
        let mut bytes = vec![0; asked.iter().map(|(_, len)| len).sum()];
        let title = Read { tables: &[], copied: &[], told: &[], over: [&[]; 2], filled: &[] };
        if !title.all(&asked, &mut bytes) {
            return;
        }
        let mut left = &bytes[..];
        for place in asked {
            let (there, rest) = left.split_at(place.1);
            left = rest;
            let there: Arc<[u8]> = there.into();
            let known = self.seen.entry(place).or_insert_with(|| Some(there.clone()));
            if known.as_deref().is_some_and(|known| *known != *there) {
                *known = None;
            }
            self.now.push((place, there));
        }
    }

    pub(super) fn reads(&mut self, host: &Host, number: u64, side: Side) -> Option<ID3D12CommandList> {
        let mut now = std::mem::take(&mut self.now);
        if !behind::on() {
            return None;
        }
        behind::posed_earlier(self.seen.keys().copied(), &mut now);
        let (behind, list) = Behind::recorded(host, number, now)?;
        let sums = &SUMS[side as usize];
        sums[DRAWN].fetch_add(1, Relaxed);
        sums[DRAWN + 1].fetch_add(behind.len() as u64, Relaxed);
        self.behind.push(Arc::new(behind));
        Some(list)
    }

    fn of(&self, thing: &Thing) -> Option<Arc<[u8]>> {
        self.seen.get(&(thing.at, thing.len)).cloned().flatten()
    }

    fn draws(&self, thing: &Thing) -> u32 {
        let end = thing.at + thing.len as u64;
        let meets = |&(&(at, len), _): &(&Place, &u32)| at < end && thing.at < at + len as u64;
        self.draws.iter().filter(meets).map(|(_, draws)| draws).sum()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Thing {
    at: u64,
    len: usize,
    of: u64,
    late: bool,
    stands: Option<[f32; 3]>,
}

impl Thing {
    fn is_a_body(&self) -> bool {
        self.of != 0
    }

    fn said(&self) -> String {
        match (self.is_a_body(), self.stands) {
            (false, _) => format!("{} bytes of instances", self.len),
            (true, None) => format!("a body of {} bones", self.len / BONE),
            (true, Some([x, y, z])) => format!("a body of {} bones, of a thing at {x:.1}, {y:.1}, {z:.1}", self.len / BONE),
        }
    }
}

#[derive(Debug, Default, PartialEq)]
struct Torn {
    since: usize,
    by_us: usize,
    by_others: usize,
    pieces: Range<usize>,
    by: Option<(&'static str, u64, Side)>,
}

fn written_since(patch: &Patch) -> Option<Vec<u8>> {
    let mut now = vec![0; patch.was.len()];
    (crate::host::read_title(patch.at as *const u8, &mut now) && now[..] != patch.was[..]).then_some(now)
}

fn piece(of: &[u8], n: usize) -> &[u8] {
    &of[n * PIECE..((n + 1) * PIECE).min(of.len())]
}

fn torn(at: u64, [title, card, now]: [&[u8]; 3], written: &VecDeque<Written>) -> Option<Torn> {
    let mut torn = Torn::default();
    for n in (0..title.len().div_ceil(PIECE)).filter(|&n| piece(title, n) != piece(card, n)) {
        let (card, now) = (piece(card, n), piece(now, n));
        if card == now {
            torn.since += 1;
            continue;
        }
        let here = at + (n * PIECE) as u64;
        let by = written.iter().find(|written| written.at(here, card.len()) == Some(card));
        match by {
            Some(by) => {
                torn.by_us += 1;
                torn.by.get_or_insert((by.name, by.number, by.side));
            }
            None => torn.by_others += 1,
        }
        let first = if torn.pieces.is_empty() { n } else { torn.pieces.start };
        torn.pieces = first..n + 1;
    }
    (torn.since + torn.by_us + torn.by_others != 0).then_some(torn)
}

#[derive(Debug, PartialEq)]
enum Stands {
    AsItIs,
    AsSent,
    Otherwise(Torn),
}

fn stands(at: u64, [title, card, now]: [&[u8]; 3], as_sent: Option<&[u8]>, written: &VecDeque<Written>) -> Stands {
    let (as_drawn, mut since) = (as_sent.unwrap_or(title), now.to_vec());
    for n in (0..title.len().div_ceil(PIECE)).filter(|&n| piece(title, n) == piece(card, n)) {
        since[n * PIECE..][..piece(title, n).len()].copy_from_slice(piece(title, n));
    }
    match torn(at, [as_drawn, card, &since], written) {
        Some(torn) => Stands::Otherwise(torn),
        None if as_drawn == title => Stands::AsItIs,
        None => Stands::AsSent,
    }
}

fn read_back(back: &ID3D12Resource, len: usize) -> Option<Vec<u8>> {
    let mut data = std::ptr::null_mut();
    let asked = D3D12_RANGE { Begin: 0, End: len };
    unsafe { back.Map(0, Some(&raw const asked), Some(&mut data)) }.ok()?;
    let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), len) }.to_vec();
    unsafe { back.Unmap(0, Some(&D3D12_RANGE::default())) };
    Some(bytes)
}

fn farthest(title: &[u8], card: &[u8]) -> f32 {
    let place = |bone: &[u8; BONE]| [12, 28, 44].map(|at| f32::from_le_bytes(std::array::from_fn(|n| bone[at + n])));
    let far = |(one, other): (&[u8; BONE], &[u8; BONE])| {
        let (one, other) = (place(one), place(other));
        (0..3).map(|n| (one[n] - other[n]).powi(2)).sum::<f32>().sqrt()
    };
    title.as_chunks::<BONE>().0.iter().zip(card.as_chunks::<BONE>().0).map(far).fold(0.0, f32::max)
}

pub(in crate::host::middle) struct Held {
    things: Vec<Thing>,
    bytes: Vec<u8>,
    as_sent: Vec<Option<Arc<[u8]>>>,
    draws: Vec<u32>,
    behind: Vec<Arc<Behind>>,
    posed: Vec<Posed>,
    shown: (Option<u32>, u64),
    number: u64,
    side: Side,
    back: Option<ID3D12Resource>,
}

unsafe impl Send for Held {}

impl Drop for Held {
    fn drop(&mut self) {
        self.back.take().into_iter().for_each(retire);
    }
}

impl Held {
    pub(super) fn begun(
        read: &Read<'_>, seen: &Seen, (steps, side): (Option<&Steps>, Side), as_sent: &AsSent,
    ) -> Option<Held> {
        let mut left = MOST;
        let mut things: Vec<Thing> = read
            .image(|image| between::drawn_from_the_places(image, seen, steps))
            .into_iter()
            .filter(|drew| fed_heap::holds(drew.at, drew.len as u64))
            .take_while(|drew| {
                left = left.saturating_sub(drew.len);
                left != 0
            })
            .map(|Drew { at, len, of, late }| Thing { at, len, of, late, stands: None })
            .collect();
        let asked: Vec<_> = things.iter().map(|thing| (thing.at, thing.len)).collect();
        let mut bytes = vec![0; asked.iter().map(|(_, len)| len).sum()];
        if things.is_empty() || !read.all(&asked, &mut bytes) {
            return None;
        }
        for thing in things.iter_mut().filter(|thing| thing.is_a_body()) {
            let mut stands = [0; 12];
            let known = read.all(&[(thing.of + STANDS_AT, stands.len())], &mut stands);
            let float = |n: usize| f32::from_le_bytes(std::array::from_fn(|k| stands[4 * n + k]));
            thing.stands = known.then(|| std::array::from_fn(float));
        }
        let draws = things.iter().map(|thing| if thing.late { as_sent.draws(thing) } else { 0 }).collect();
        let behind = as_sent.behind.clone();
        let as_sent = things.iter().map(|thing| as_sent.of(thing)).collect();
        let shown = (pace::shown(), shown_snaps::clock().as_millis() as u64);
        let posed = if behind.is_empty() { Vec::new() } else { lock(&POSED).iter().cloned().collect() };
        Some(Held { things, bytes, as_sent, draws, behind, posed, shown, number: 0, side, back: None })
    }

    pub(super) fn looks(&mut self, host: &Host, number: u64) -> Option<ID3D12CommandList> {
        let back = host.read_back_buffer(Pool::ReadBack, self.bytes.len() as u64)?;
        let first = self.things.first()?;
        let copy = fed_heap::copy_holding(first.at, first.len as u64)?;
        let (mut from, mut places) = (0, Vec::new());
        for thing in &self.things {
            places.push((copy.offset_in(thing.at)?, from, thing.len as u64));
            from += thing.len as u64;
        }
        let list = host.recorded_beside(number, NAME, vec![copy.clone()], |list| {
            for &(at, from, len) in &places {
                unsafe { list.CopyBufferRegion(&back, from, &copy.buffer, at, len) };
            }
        });
        if list.is_some() {
            (self.number, self.back) = (number, Some(back));
        }
        list
    }

    pub(super) fn until(self, ends: u64, was_sent: bool) {
        if was_sent && self.back.is_some() {
            lock(&WAITS).push((ends, self));
        }
    }

    fn on_the_card(&self) -> Option<Vec<u8>> {
        read_back(self.back.as_ref()?, self.bytes.len())
    }

    fn compared(&self) {
        let Some(card) = self.on_the_card() else { return };
        let count = |side: Side, of: usize, many: u64| _ = SUMS[side as usize][of].fetch_add(many, Relaxed);
        count(self.side, IMAGES, 1);
        let late = self.things.iter().filter(|thing| thing.late).count();
        let bodies = self.things.iter().filter(|thing| thing.is_a_body()).count() - late;
        count(self.side, LATE, late as u64);
        count(self.side, THINGS, bodies as u64);
        count(self.side, THINGS + 1, (self.things.len() - late - bodies) as u64);
        let behind: Vec<_> = self.behind.iter().filter_map(|behind| Some((behind.clone(), behind.on_the_card()?))).collect();
        let (mut from, written) = (0, lock(&WRITTEN));
        for ((thing, as_sent), &draws) in self.things.iter().zip(&self.as_sent).zip(&self.draws) {
            let all = from..from + thing.len;
            from = all.end;
            let (title, card, as_sent) = (&self.bytes[all.clone()], &card[all], as_sent.as_deref());
            let wrote_on = as_sent.is_some_and(|as_sent| as_sent != title);
            count(self.side, AS_SENT + 2, u64::from(as_sent.is_none() && thing.late));
            if title == card && !thing.late {
                count(self.side, AS_SENT + 3, u64::from(wrote_on));
                continue;
            }
            let mut now = vec![0; thing.len];
            if !crate::host::read_title(thing.at as *const u8, &mut now) {
                now.copy_from_slice(title);
            }
            let stood = match stands(thing.at, [title, card, &now], as_sent.filter(|_| thing.late), &written) {
                Stands::Otherwise(torn) => Some(torn),
                Stands::AsItIs => None,
                Stands::AsSent => None,
            };
            let is_known = |torn: &Torn| torn.by_us + torn.by_others != 0;
            let drawn = match stood.as_ref().is_some_and(is_known) || !thing.late {
                true => AsDrawn::Unknown,
                false => as_drawn((thing, draws), [title, &now], (&behind, &self.posed), &written),
            };
            let far = || farthest(as_sent.filter(|_| thing.late).unwrap_or(title), card);
            let (torn, far, read) = match (stood, drawn) {
                (_, AsDrawn::Otherwise { torn, far, number }) => (torn, far, Some(number)),
                (_, AsDrawn::Earlier) => {
                    [SINCE, AS_SENT + 1, DRAWN + 4].into_iter().for_each(|of| count(self.side, of, 1));
                    continue;
                }
                (Some(_), AsDrawn::Right) => {
                    count(self.side, DRAWN + 2, 1);
                    continue;
                }
                (Some(torn), AsDrawn::Unknown) => (torn, far(), None),
                (None, _) => {
                    if wrote_on {
                        count(self.side, AS_SENT, 1);
                        says_it_stood(thing, farthest(title, card));
                    }
                    continue;
                }
            };
            let of = match torn {
                Torn { by_us: 1.., .. } => BY_US,
                Torn { by_others: 1.., .. } => BY_OTHERS,
                _ => SINCE,
            };
            let side = torn.by.map_or(self.side, |(.., side)| side);
            match (thing.late, of) {
                (true, BY_US) => count(side, LATE + 1, 1),
                (true, BY_OTHERS) => count(side, LATE + 2, 1),
                (true, _) => [SINCE, AS_SENT + 1].into_iter().for_each(|of| count(side, of, 1)),
                _ => count(side, of + usize::from(!thing.is_a_body()), 1),
            }
            count(side, DRAWN + 3, u64::from(read.is_some()));
            if of != SINCE {
                self.says(thing, &torn, far, held_when(read, as_sent, card));
            }
        }
    }

    fn says(&self, thing: &Thing, torn: &Torn, far: f32, when: Cow<'_, str>) {
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) >= MOST_SAID {
            return;
        }
        let by = match torn.by {
            Some((name, number, side)) => format!(
                "\"{name}\", submission {number} ({} before this look, {OWN_PLACES} {})",
                self.number.saturating_sub(number),
                side.said()
            ),
            None => "nothing known here".to_owned(),
        };
        tracing::warn!(
            target: "coroq_gpu::host",
            "the image in the middle: the card drew {}{} at {:#x} otherwise than the title has it: {} pieces of {PIECE} bytes \
             by {by}, {} by nothing known here and {} the title wrote since, pieces {}..{} of {}, up to {far:.2} m away, \
             {when}; image {} of the title's, {} ms on the clock of the pictures kept ({SWITCH}; the first {MOST_SAID} are said)",
            if thing.late { "from where an earlier image was posed " } else { "" },
            thing.said(),
            thing.at,
            torn.by_us,
            torn.by_others,
            torn.since,
            torn.pieces.start,
            torn.pieces.end,
            thing.len / PIECE,
            self.shown.0.map_or("without a number".to_owned(), |image| image.to_string()),
            self.shown.1,
        );
    }
}

fn held_when(read: Option<u64>, as_sent: Option<&[u8]>, card: &[u8]) -> Cow<'static, str> {
    match (read, as_sent) {
        (Some(number), _) => format!(
            "read right behind the list that draws it, in submission {number}, otherwise than when the title sent that list, and \
             no longer to be told once the image was drawn"
        )
        .into(),
        (None, Some(as_sent)) if as_sent == card => "every byte as the title had it when it sent the list that draws it".into(),
        (None, Some(_)) => "otherwise too than when the title sent the list that draws it".into(),
        (None, None) => "not read when the title sent the list that draws it".into(),
    }
}

fn says_it_stood(thing: &Thing, far: f32) {
    static SAID: AtomicU64 = AtomicU64::new(0);
    if SAID.fetch_add(1, Relaxed) < MOST_SAID {
        tracing::info!(
            target: "coroq_gpu::host",
            "the image in the middle: {} at {:#x}, drawn from where an earlier image was posed, was on the card as the title had \
             it, every byte, when it sent the list that draws it; the title has written there since, up to {far:.2} m away \
             ({SWITCH}; the first {MOST_SAID} are said)",
            thing.said(),
            thing.at,
        );
    }
}

pub(in crate::host::middle) fn landed(done: u64) {
    if !on() {
        return;
    }
    after::landed();
    let back: Vec<_> = lock(&WENT_BACK).extract_if(.., |(ends, _)| *ends <= done).collect();
    back.into_iter().for_each(|(_, patches)| is_back(patches));
    let over: Vec<_> = lock(&WAITS).extract_if(.., |(ends, _)| *ends <= done).collect();
    over.iter().for_each(|(_, held)| held.compared());
}

pub(super) fn taken() -> String {
    let said = |side: Side| {
        let sums = SUMS[side as usize].each_ref().map(|sum| sum.swap(0, Relaxed));
        let both = |of: usize| format!("{} and {}", sums[of], sums[of + 1]);
        let [cloth, written_over] = [sums[CLOTH_BACK], sums[CLOTH_BACK + 1]];
        let cloth = match cloth {
            0 => String::new(),
            _ => format!("; of {cloth} sheets of cloth back in place, the title had written {written_over} before that was sent"),
        };
        sums.iter().any(|&sum| sum != 0).then(|| {
            format!(
                "with {OWN_PLACES} {}, {} images whose bodies and lots of instances on the card ({}) were compared with the \
                 title's: {} torn by the image in the middle, {} by nothing known here, {} the title wrote since; of {} bodies \
                 drawn from where an earlier image was posed, {} stood where the image in the middle had moved them and {} were \
                 otherwise by nothing known here; of {} put back, the title had written {} before the card was there, {} of them \
                 lost under what was put back and {} not told{cloth}; {} drawn \
                 from there were as the title had them when it sent the list that draws them, though it had written there since, \
                 {} could not be told as the card had what it wrote since, and {} had not been read as they were sent, or \
                 otherwise by one list than by the next; nor could {} of the image's own be told, written since on the card too; \
                 the card was read right behind {} submissions that draw from there, {} bytes ({}=0: not at all): {} more were \
                 right each time, though the card had what the title wrote since, and {} otherwise only there; {} had \
                 there, whole, what the title had posed for an earlier image, and are among those that could not be told",
                side.said(),
                sums[IMAGES],
                both(THINGS),
                both(BY_US),
                both(BY_OTHERS),
                both(SINCE),
                sums[LATE],
                sums[LATE + 1],
                sums[LATE + 2],
                sums[BACK],
                sums[BACK + 1],
                sums[LOST],
                sums[LOST + 1],
                sums[AS_SENT],
                sums[AS_SENT + 1],
                sums[AS_SENT + 2],
                sums[AS_SENT + 3],
                sums[DRAWN],
                sums[DRAWN + 1],
                behind::SWITCH,
                sums[DRAWN + 2],
                sums[DRAWN + 3],
                sums[DRAWN + 4]
            )
        })
    };
    let said: Vec<_> = [Side::Without, Side::With, Side::Across].into_iter().filter_map(said).collect();
    if said.is_empty() { String::new() } else { format!("; {} ({SWITCH})", said.join("; ")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: u64 = 0x1000;

    fn bones(of: f32) -> Vec<u8> {
        (0..4 * BONE / 4).flat_map(|n| (of + n as f32).to_le_bytes()).collect()
    }

    fn list(name: &'static str, number: u64, places: &[(u64, usize, usize)], bytes: Vec<u8>) -> Written {
        Written { number, name, side: Side::Without, places: places.to_vec(), bytes: bytes.into() }
    }

    #[test]
    fn who_wrote_over_a_body_is_found() {
        let (title, other) = (bones(1.0), bones(100.0));
        let mut card = title.clone();
        card[BONE..2 * BONE].copy_from_slice(&other[..BONE]);
        let places = [(AT - 64, 0, 32), (AT + BONE as u64, 32, BONE)];
        let bytes = [&[0; 32][..], &other[..BONE]].concat();
        let written = VecDeque::from([list("later", 9, &[(AT, 0, BONE)], bones(7.0)), list("earlier", 7, &places, bytes)]);
        let found = torn(AT, [&title, &card, &title], &written).expect("it is torn");
        assert_eq!(found, Torn { by_us: 3, pieces: 3..6, by: Some(("earlier", 7, Side::Without)), ..Torn::default() });
        assert!((farthest(&title, &card) - 87.0 * 3f32.sqrt()).abs() < 1e-3);
        let unknown = torn(AT, [&title, &card, &title], &VecDeque::new()).expect("it is torn");
        assert_eq!(unknown, Torn { by_others: 3, pieces: 3..6, ..Torn::default() });
    }

    #[test]
    fn a_body_drawn_late_is_held_against_what_the_title_had_as_it_sent_its_list() {
        let (as_sent, half, later) = (bones(1.0), bones(1.5), bones(100.0));
        let lists = |half: Vec<u8>| VecDeque::from([list("half a step on", 7, &[(AT, 0, 4 * BONE)], half)]);
        let held = |card: &[u8], as_sent: Option<&[u8]>, half: Vec<u8>| stands(AT, [&later, card, &later], as_sent, &lists(half));
        assert_eq!(held(&as_sent, Some(&as_sent), half.clone()), Stands::AsSent, "all of it by the title");
        let alike = [&as_sent[..PIECE], &half[PIECE..]].concat();
        assert_eq!(held(&as_sent, Some(&as_sent), alike), Stands::AsSent, "a piece the image in the middle left as it was");
        assert_eq!(held(&as_sent, Some(&as_sent), as_sent.clone()), Stands::AsSent, "all of it put back");
        let Stands::Otherwise(torn) = held(&as_sent, None, half.clone()) else { panic!("not read as it was sent: it is told") };
        assert_eq!((torn.by_us, torn.by_others), (0, 4 * BONE / PIECE));
        let Stands::Otherwise(torn) = held(&half, Some(&as_sent), half.clone()) else { panic!("it is half a step on") };
        assert_eq!((torn.by_us, torn.by_others, torn.since), (4 * BONE / PIECE, 0, 0));
        let mut torn_in_one = as_sent.clone();
        torn_in_one[PIECE..2 * PIECE].copy_from_slice(&half[PIECE..2 * PIECE]);
        let Stands::Otherwise(torn) = held(&torn_in_one, Some(&as_sent), half) else { panic!("a piece is half a step on") };
        assert_eq!((torn.by_us, torn.pieces), (1, 1..2));
        assert_eq!(stands(AT, [&as_sent; 3], Some(&as_sent), &VecDeque::new()), Stands::AsItIs);
        let fed_since = stands(AT, [&later, &later, &bones(9.0)], Some(&as_sent), &VecDeque::new());
        let Stands::Otherwise(torn) = fed_since else { panic!("the card holds what the title wrote since") };
        assert_eq!((torn.since, torn.by_us, torn.by_others), (4 * BONE / PIECE, 0, 0));
    }

    #[test]
    fn what_the_title_wrote_since_is_not_torn() {
        let (title, now) = (bones(1.0), bones(3.0));
        let found = torn(AT, [&title, &now, &now], &VecDeque::new()).expect("it differs");
        assert_eq!((found.since, found.by_us, found.by_others), (4 * BONE / PIECE, 0, 0));
        assert_eq!(torn(AT, [&title, &title, &now], &VecDeque::new()), None);
    }
}
