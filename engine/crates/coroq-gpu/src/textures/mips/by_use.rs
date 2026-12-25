// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use super::Mips;
use crate::memory::fed_heap;
use crate::submission::{descriptor, frame, tablefill};
use crate::textures::heap::refused::{SIZES, size_class};

const COUNTED: u64 = 8;
const LINE_SECONDS: u32 = 5;
const STILL: [u32; 4] = [1, 5, 15, 60];
const REST: [u32; 3] = [5, 15, 45];
const SOON: u32 = 5;
const IDLE: u32 = 15;
const A_SECOND: u64 = 64 << 20;
const SLOTS: usize = 1 << 17;
const RECORD: u64 = 32;
const LAYERS_WITHIN: u32 = 256;
const FIRST_SLOT: u32 = 0x140;
const HELD_AT_ONCE: usize = 1024;
const SPREAD: u64 = 0x9E37_79B9_7F4A_7C15;

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_TEXTURES_BY_USE").is_ok_and(|v| v.trim() == "count");
        tracing::info!(
            on,
            "mip handles: which of the streamed textures the title's draws and rays name is {} (COROQ_TEXTURES_BY_USE: \
             count, 0 or unset not; the draws of one picture in {COUNTED}, with two lines every {LINE_SECONDS} s; every \
             texture stays where it is)",
            if on { "counted" } else { "not counted" }
        );
        on
    })
}

struct Mark {
    picture: AtomicU32,
    times: AtomicU32,
    listed: AtomicU32,
}

static MARKS: [Mark; SLOTS] =
    [const { Mark { picture: AtomicU32::new(0), times: AtomicU32::new(0), listed: AtomicU32::new(0) } }; SLOTS];
static PICTURES: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static LISTS: AtomicU64 = AtomicU64::new(0);
static VIEWS: AtomicU64 = AtomicU64::new(0);
static SPENT: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];

fn ticks() -> u64 {
    unsafe { core::arch::x86_64::_rdtsc() }
}

fn spent_since(began: u64) {
    static THREADS: AtomicUsize = AtomicUsize::new(0);
    thread_local! {
        static PLACE: usize = THREADS.fetch_add(1, Relaxed) % SPENT.len();
    }
    let place = PLACE.try_with(|place| *place).unwrap_or(0);
    SPENT[place].fetch_add(ticks().saturating_sub(began), Relaxed);
}

fn counted_picture() -> Option<u32> {
    if !on() {
        return None;
    }
    let picture = frame::current() + 1;
    picture.is_multiple_of(COUNTED).then_some(picture as u32)
}

fn once(last: &AtomicU32, picture: u32) -> bool {
    last.load(Relaxed) != picture && last.swap(picture, Relaxed) != picture
}

fn begins(picture: u32) {
    if once(&PICTURES[0], picture) {
        PICTURES[1].fetch_add(1, Relaxed);
    }
}

fn first_in(picture: u32, at: u64) -> bool {
    const BITS: u32 = 13;
    static SEEN: [AtomicU64; 1 << BITS] = [const { AtomicU64::new(0) }; 1 << BITS];
    let key = u64::from(picture) << 48 | at & ((1 << 48) - 1);
    let seen = &SEEN[((at >> 4).wrapping_mul(SPREAD) >> (64 - BITS)) as usize];
    seen.load(Relaxed) != key && seen.swap(key, Relaxed) != key
}

fn listed(generation: u16) -> u32 {
    1 << 31 | u32::from(generation)
}

fn names(bits: u64, picture: u32, by_a_list: bool) {
    let (index, generation) = super::index_and_generation(bits);
    let Some(mark) = MARKS.get(index) else { return };
    if once(&mark.picture, picture) {
        mark.times.fetch_add(1, Relaxed);
    }
    if by_a_list && mark.listed.load(Relaxed) != listed(generation) {
        mark.listed.store(listed(generation), Relaxed);
    }
}

fn mip_at(views: u64, slot: u32) -> Option<u64> {
    descriptor::mip_named(descriptor::read_record(views + u64::from(slot) * RECORD))
}

fn mips_in(views: u64, slots: impl Iterator<Item = u32>) -> impl Iterator<Item = u64> {
    let most = descriptor::views_from(views);
    slots.filter(move |&slot| slot < most).filter_map(move |slot| mip_at(views, slot))
}

fn words(bytes: &[u8]) -> impl Iterator<Item = u32> {
    bytes.chunks_exact(size_of::<u32>()).map(|word| u32::from_le_bytes(word.try_into().expect("four bytes")))
}

pub(crate) fn table_filled(table: u64, layout: u64) {
    let Some(picture) = counted_picture().filter(|_| layout != 0) else { return };
    let began = ticks();
    begins(picture);
    for n in 0..u64::from(tablefill::size_of(layout)) {
        let record = unsafe { ((table + n * RECORD) as *const [u32; 3]).read_unaligned() };
        if let Some(bits) = descriptor::mip_named(record) {
            names(bits, picture, false);
        } else if let Some((at, size)) = descriptor::constants_named(record)
            && size <= LAYERS_WITHIN
            && of_the_title(at, u64::from(size))
            && first_in(picture, at)
        {
            layers(at, size, picture);
        }
    }
    spent_since(began);
}

fn layers(at: u64, size: u32, picture: u32) {
    let views = VIEWS.load(Relaxed);
    let mut bytes = [0; LAYERS_WITHIN as usize];
    let bytes = &mut bytes[..size as usize];
    if views == 0 || !crate::host::read_title(at as *const u8, bytes) {
        return;
    }
    let slots = FIRST_SLOT..descriptor::views_from(views);
    let mut left = &bytes[..];
    while let Some(three) = left.first_chunk::<12>() {
        let mut three = words(three).map(|slot| if slots.contains(&slot) { mip_at(views, slot) } else { None });
        let mips = std::array::from_fn(|_| three.next().flatten());
        let taken = if let [Some(a), Some(b), Some(c)] = mips {
            [a, b, c].into_iter().for_each(|bits| names(bits, picture, false));
            3
        } else {
            1
        };
        left = &left[taken * size_of::<u32>()..];
    }
}

fn of_the_title(at: u64, len: u64) -> bool {
    #[cfg(test)]
    if tests::lent(at) {
        return true;
    }
    fed_heap::holds(at, len)
}

#[derive(Clone, Copy, Debug)]
pub struct List {
    pub at: usize,
    pub slots: usize,
    pub views: u64,
}

impl List {
    fn held(self) -> impl Iterator<Item = u32> {
        (0..self.slots).map(move |n| unsafe { (self.at as *const u32).add(n).read_unaligned() })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Made {
    slots: usize,
    held: u64,
}

impl Made {
    fn of(slots: impl Iterator<Item = u32>) -> Made {
        slots.fold(Made { slots: 0, held: 0 }, |made, slot| Made {
            slots: made.slots + 1,
            held: (made.held ^ u64::from(slot)).wrapping_mul(SPREAD).rotate_left(29),
        })
    }

    fn still_at(self, at: usize) -> Option<Vec<u32>> {
        let mut bytes = vec![0; self.slots * size_of::<u32>()];
        if !of_the_title(at as u64, bytes.len() as u64) || !crate::host::read_title(at as *const u8, &mut bytes) {
            return None;
        }
        let slots: Vec<u32> = words(&bytes).collect();
        (Made::of(slots.iter().copied()) == self).then_some(slots)
    }
}

static MADE: Mutex<BTreeMap<usize, Made>> = Mutex::new(BTreeMap::new());

fn made() -> MutexGuard<'static, BTreeMap<usize, Made>> {
    MADE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn list_drawn(list: List) {
    let Some(picture) = counted_picture() else { return };
    let began = ticks();
    begins(picture);
    VIEWS.store(list.views, Relaxed);
    if first_in(picture, list.at as u64) {
        LISTS.fetch_add(1, Relaxed);
        HIT_RECORDS.get().into_iter().for_each(HitRecords::seen);
        mips_in(list.views, list.held()).for_each(|bits| names(bits, picture, true));
    }
    spent_since(began);
}

pub fn list_made(list: List) {
    if on() {
        VIEWS.store(list.views, Relaxed);
        made().insert(list.at, Made::of(list.held()));
    }
}

#[derive(Clone, Copy, Debug)]
pub struct HitRecords {
    pub first: usize,
    pub count: usize,
    pub lists: usize,
    pub record: usize,
    pub list_at: usize,
    pub textures_at: [usize; 2],
}

static HIT_RECORDS: OnceLock<HitRecords> = OnceLock::new();
static RECORDS: AtomicUsize = AtomicUsize::new(0);

pub fn hit_records_are_at(records: HitRecords) {
    if on() {
        let _ = HIT_RECORDS.set(records);
    }
}

struct Hit {
    list: usize,
    textures: [u32; 2],
}

impl HitRecords {
    fn seen(&self) {
        let written = usize::from(unsafe { (self.count as *const u16).read_volatile() });
        if written > RECORDS.load(Relaxed) {
            RECORDS.fetch_max(written, Relaxed);
        }
    }

    fn hits(self) -> Vec<Hit> {
        self.seen();
        let [first, lists] = [self.first, self.lists].map(|at| unsafe { (at as *const usize).read_volatile() });
        let mut bytes = vec![0; RECORDS.swap(0, Relaxed) * self.record];
        if first == 0 || !crate::host::read_title(first as *const u8, &mut bytes) {
            return Vec::new();
        }
        let hit = |record: &[u8]| {
            let word = |at: usize| words(&record[at..]).next().expect("a word of the record");
            Hit { list: lists + word(self.list_at) as usize, textures: self.textures_at.map(word) }
        };
        bytes.chunks_exact(self.record).map(hit).collect()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Listed {
    any: u32,
    by_rays: u32,
}

#[derive(Default)]
struct Lists {
    of: Vec<Listed>,
    made: usize,
    hit: usize,
    records: usize,
}

impl Lists {
    const fn new() -> Self {
        Lists { of: Vec::new(), made: 0, hit: 0, records: 0 }
    }

    fn look(&mut self, records: Option<HitRecords>) {
        let views = VIEWS.load(Relaxed);
        let made: Vec<(usize, Made)> = made().iter().map(|(&at, &made)| (at, made)).collect();
        let made: Vec<(usize, Vec<u32>)> =
            made.into_iter().filter_map(|(at, made)| Some((at, made.still_at(at)?))).collect();
        self.made = made.len();
        self.of.clear();
        self.of.resize(SLOTS, Listed::default());
        for (_, slots) in &made {
            self.each(views, slots, |listed, now| listed.any = now);
        }
        let hits = records.map_or_else(Vec::new, HitRecords::hits);
        self.records = hits.len();
        let mut hit: Vec<usize> = hits.iter().map(|hit| hit.list).collect();
        hit.sort_unstable();
        hit.dedup();
        self.hit = 0;
        for at in hit {
            if let Ok(n) = made.binary_search_by_key(&at, |&(at, _)| at) {
                self.hit += 1;
                self.each(views, &made[n].1, |listed, now| listed.by_rays = now);
            }
        }
        let slots = FIRST_SLOT..descriptor::views_from(views);
        for slot in hits.iter().flat_map(|hit| hit.textures).filter(|slot| slots.contains(slot)) {
            if let Some(bits) = mip_at(views, slot) {
                self.listed(bits, |listed, now| listed.by_rays = now);
            }
        }
    }

    fn each(&mut self, views: u64, slots: &[u32], mut marks: impl FnMut(&mut Listed, u32)) {
        mips_in(views, slots.iter().copied()).for_each(|bits| self.listed(bits, &mut marks));
    }

    fn listed(&mut self, bits: u64, marks: impl FnOnce(&mut Listed, u32)) {
        let (index, generation) = super::index_and_generation(bits);
        if let Some(listed_there) = self.of.get_mut(index) {
            marks(listed_there, listed(generation));
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Standing {
    slot: usize,
    generation: u16,
    texture: usize,
    bytes: u64,
    in_pc: bool,
}

fn standing_in(m: &Mips, slots: std::ops::Range<usize>, standing: &mut Vec<Standing>) -> bool {
    let end = slots.end.min(m.slots.len());
    for slot in slots.start..end {
        let of = &m.slots[slot];
        let Some((_, _, hosted)) = of.record.as_ref().and_then(|r| r.shown.as_ref()) else { continue };
        let Some(bytes) = hosted.bytes() else { continue };
        let texture = Arc::as_ptr(hosted) as usize;
        standing.push(Standing { slot, generation: of.generation, texture, bytes, in_pc: hosted.in_pc() });
    }
    end == slots.end
}

fn standing() -> Vec<Standing> {
    let mut standing = Vec::new();
    let mut from = 0;
    while super::with_mips_read(|m| standing_in(m, from..from + HELD_AT_ONCE, &mut standing)) {
        from += HELD_AT_ONCE;
    }
    standing
}

#[derive(Clone, Copy, Debug, Default)]
struct Known {
    any: bool,
    by_rays: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Past {
    generation: u16,
    named: u64,
    seconds: u32,
    in_pc: bool,
    left: Option<u32>,
}

impl Past {
    fn passes(&mut self, named: bool) {
        self.named = self.named << 1 | u64::from(named);
        self.seconds += 1;
        self.left = self.left.map(|seconds| seconds + 1);
    }

    fn named_ago(&self, seconds: u32) -> bool {
        self.named >> seconds & 1 != 0
    }

    fn quiet(&self) -> u32 {
        self.named.trailing_zeros().min(self.seconds)
    }
}

#[derive(Clone, Copy, Debug)]
struct Texture {
    slot: usize,
    bytes: u64,
    in_pc: bool,
    shared: bool,
    named: u32,
    known: Known,
    past: Past,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Used {
    Idle,
    Unknown,
    ByRays,
    Drawn,
}

impl Texture {
    fn used(&self) -> Used {
        match self.known {
            _ if self.past.quiet() < IDLE => Used::Drawn,
            Known { by_rays: true, .. } => Used::ByRays,
            Known { any: true, .. } => Used::Idle,
            _ => Used::Unknown,
        }
    }

    fn named_now(&self) -> bool {
        self.named > 0
    }

    fn rested(&self, seconds: u32) -> Option<bool> {
        let window = (1 << seconds) - 1;
        let rested = self.known.any
            && !self.known.by_rays
            && self.past.seconds >= seconds + SOON
            && self.past.named >> SOON & window == 0;
        rested.then_some(self.past.named & ((1 << SOON) - 1) != 0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sums {
    pictures: u64,
    named: [u64; 2],
    sorted_named: u64,
    still: [[u64; 2]; STILL.len()],
    new_most: u64,
    came: u64,
    left: u64,
    back: u64,
    waited: u64,
}

struct Count {
    second: u32,
    pictures: u32,
    before: Vec<u32>,
    past: Vec<Past>,
    lists: Lists,
    ticks: Option<(Instant, u64)>,
    longest_ms: f64,
    sums: Sums,
}

static COUNT: Mutex<Count> = Mutex::new(Count::new());

impl Count {
    const fn new() -> Self {
        Count {
            second: 0,
            pictures: 0,
            before: Vec::new(),
            past: Vec::new(),
            lists: Lists::new(),
            ticks: None,
            longest_ms: 0.0,
            sums: Sums {
                pictures: 0,
                named: [0; 2],
                sorted_named: 0,
                still: [[0; 2]; STILL.len()],
                new_most: 0,
                came: 0,
                left: 0,
                back: 0,
                waited: 0,
            },
        }
    }

    fn known(&self, slot: usize, generation: u16) -> Known {
        let of = self.lists.of.get(slot).copied().unwrap_or_default();
        let drawn = MARKS.get(slot).is_some_and(|mark| mark.listed.load(Relaxed) == listed(generation));
        Known { any: drawn || of.any == listed(generation), by_rays: of.by_rays == listed(generation) }
    }

    fn second(
        &mut self,
        mut standing: Vec<Standing>,
        pictures: u32,
        times: impl Fn(usize) -> u32,
        known: impl Fn(usize, u16) -> Known,
    ) -> Option<Vec<Texture>> {
        let counted = pictures.wrapping_sub(self.pictures);
        if counted == 0 {
            return None;
        }
        self.pictures = pictures;
        self.second += 1;
        self.sums.pictures += u64::from(counted);
        standing.sort_unstable_by_key(|s| (s.texture, s.slot));
        let slots = standing.iter().map(|s| s.slot + 1).max().unwrap_or(0);
        let now: Vec<u32> = (0..slots).map(times).collect();
        let before = std::mem::take(&mut self.before);
        let named = |s: &Standing| now[s.slot].wrapping_sub(before.get(s.slot).copied().unwrap_or(0));
        let mut textures = Vec::with_capacity(standing.len());
        let mut new = 0;
        for of in standing.chunk_by(|a, b| a.texture == b.texture) {
            let Standing { slot, generation, bytes, in_pc, .. } = of[0];
            let named = of.iter().map(named).max().unwrap_or(0).min(counted);
            let known = of.iter().map(|s| known(s.slot, s.generation)).fold(Known::default(), |all, one| Known {
                any: all.any || one.any,
                by_rays: all.by_rays || one.by_rays,
            });
            let past = self.past.get(slot).filter(|past| past.seconds > 0 && past.generation == generation);
            let mut past = past.copied().unwrap_or(Past { generation, in_pc, ..Past::default() });
            past.passes(named > 0);
            self.sums.named[usize::from(in_pc)] += bytes * u64::from(named);
            self.sums.sorted_named += if past.in_pc { bytes * u64::from(named) } else { 0 };
            for (still, &ago) in self.sums.still.iter_mut().zip(&STILL) {
                let was = if past.named_ago(ago) { bytes } else { 0 };
                *still = [still[0] + was, still[1] + if named > 0 { was } else { 0 }];
            }
            new += if named > 0 && past.seconds > 1 && !past.named_ago(1) { bytes } else { 0 };
            if named > 0 && past.left.take().is_some_and(|seconds| seconds <= SOON) {
                self.sums.back += bytes;
            }
            textures.push(Texture { slot, bytes, in_pc, shared: of.len() > 1, named, known, past });
        }
        self.sums.new_most = self.sums.new_most.max(new);
        self.before = now;
        let [came, left, waited] = sort_on_paper(&mut textures);
        self.sums.came += came;
        self.sums.left += left;
        self.sums.waited = self.sums.waited.max(waited);
        self.past.clear();
        self.past.resize(slots, Past::default());
        textures.iter().for_each(|t| self.past[t.slot] = t.past);
        Some(textures)
    }
}

struct Paper<'a> {
    textures: &'a mut [Texture],
    room: [u64; SIZES],
    held: [u64; SIZES],
    moved: [u64; 2],
}

impl Paper<'_> {
    fn comes(&mut self, n: usize) {
        let t = &mut self.textures[n];
        (t.past.in_pc, t.past.left) = (false, None);
        self.held[size_class(t.bytes)] += t.bytes;
        self.moved[0] += t.bytes;
    }

    fn leaves(&mut self, n: usize) {
        let t = &mut self.textures[n];
        (t.past.in_pc, t.past.left) = (true, Some(0));
        self.held[size_class(t.bytes)] -= t.bytes;
        self.moved[1] += t.bytes;
    }

    fn short_of(&self, size: usize, bytes: u64) -> u64 {
        (self.held[size] + bytes).saturating_sub(self.room[size])
    }

    fn idle_enough(&self, order: &[usize], short: u64) -> Option<usize> {
        let (mut left, mut freed) = (0, 0);
        for idle in order.iter().rev().map(|&n| &self.textures[n]).take_while(|t| t.used() == Used::Idle) {
            if freed >= short {
                break;
            }
            (left, freed) = (left + 1, freed + idle.bytes);
        }
        (freed >= short).then_some(left)
    }
}

fn by_size<'a>(textures: impl Iterator<Item = &'a Texture>) -> [u64; SIZES] {
    textures.fold([0; SIZES], |mut bytes, t| {
        bytes[size_class(t.bytes)] += t.bytes;
        bytes
    })
}

fn sort_on_paper(textures: &mut [Texture]) -> [u64; 3] {
    let room = by_size(textures.iter().filter(|t| !t.in_pc));
    let mut held = by_size(textures.iter().filter(|t| !t.past.in_pc && t.past.seconds > 1));
    for t in textures.iter_mut().filter(|t| !t.past.in_pc && t.past.seconds == 1) {
        let size = size_class(t.bytes);
        t.past.in_pc = held[size] + t.bytes > room[size];
        held[size] += if t.past.in_pc { 0 } else { t.bytes };
    }
    let mut order: [Vec<usize>; SIZES] = Default::default();
    for (n, t) in textures.iter().enumerate().filter(|(_, t)| !t.past.in_pc && !t.shared) {
        order[size_class(t.bytes)].push(n);
    }
    let least = |t: &Texture| (t.used(), Reverse(t.past.quiet()), Reverse(t.bytes));
    order.iter_mut().for_each(|of_a_size| of_a_size.sort_unstable_by_key(|&n| Reverse(least(&textures[n]))));
    let wanted = |t: &Texture| t.past.in_pc && !t.shared && (t.named_now() || t.used() == Used::ByRays);
    let mut wait: Vec<usize> = (0..textures.len()).filter(|&n| wanted(&textures[n])).collect();
    wait.sort_unstable_by_key(|&n| (Reverse(textures[n].named), Reverse(textures[n].bytes), n));

    let mut paper = Paper { textures, room, held, moved: [0; 2] };
    for (size, order) in order.iter_mut().enumerate() {
        while paper.short_of(size, 0) > 0 {
            let Some(n) = order.pop() else { break };
            paper.leaves(n);
        }
    }
    let mut waited = 0;
    for n in wait {
        let bytes = paper.textures[n].bytes;
        let size = size_class(bytes);
        let leave = paper.idle_enough(&order[size], paper.short_of(size, bytes));
        let Some(leave) = leave.filter(|_| paper.moved.iter().sum::<u64>() < A_SECOND) else {
            waited += bytes;
            continue;
        };
        let staying = order[size].len() - leave;
        order[size].drain(staying..).for_each(|n| paper.leaves(n));
        paper.comes(n);
    }
    let [came, left] = paper.moved;
    [came, left, waited]
}

pub(crate) fn second() {
    if !on() {
        return;
    }
    let began = Instant::now();
    let standing = standing();
    let mut count = COUNT.lock().unwrap_or_else(|e| e.into_inner());
    if count.second.is_multiple_of(LINE_SECONDS) {
        count.lists.look(HIT_RECORDS.get().copied());
    }
    let times = |slot: usize| MARKS.get(slot).map_or(0, |mark| mark.times.load(Relaxed));
    let known: Vec<Known> = {
        let most = standing.iter().map(|s| s.slot + 1).max().unwrap_or(0);
        let mut known = vec![Known::default(); most];
        standing.iter().for_each(|s| known[s.slot] = count.known(s.slot, s.generation));
        known
    };
    let Some(textures) = count.second(standing, PICTURES[1].load(Relaxed), times, |slot, _| known[slot]) else { return };
    count.longest_ms = count.longest_ms.max(began.elapsed().as_secs_f64() * 1e3);
    if count.second.is_multiple_of(LINE_SECONDS) {
        count.report(&textures);
    }
}

impl Count {
    fn milliseconds_a_picture(&mut self) -> [f64; 2] {
        let now = (Instant::now(), ticks());
        let since = self.ticks.replace(now);
        let spent = SPENT.each_ref().map(|spent| spent.swap(0, Relaxed));
        let Some((at, then)) = since else { return [0.0; 2] };
        let a_ms = now.1.saturating_sub(then) as f64 / ((now.0 - at).as_secs_f64() * 1e3).max(1.0);
        let pictures = self.sums.pictures.max(1) as f64;
        [spent.iter().sum::<u64>(), spent.into_iter().max().unwrap_or(0)].map(|t| t as f64 / a_ms.max(1.0) / pictures)
    }

    fn report(&mut self, textures: &[Texture]) {
        let [title_ms, title_thread_ms] = self.milliseconds_a_picture();
        let lists = LISTS.swap(0, Relaxed);
        let (sums, memory_ms) = (std::mem::take(&mut self.sums), std::mem::take(&mut self.longest_ms));
        let mb = |which: &dyn Fn(&Texture) -> bool| textures.iter().filter(|t| which(t)).map(|t| t.bytes).sum::<u64>() >> 20;
        let at = |used: Used, in_pc: bool| mb(&|t: &Texture| t.in_pc == in_pc && t.used() == used);
        let sizes = |used: Used, in_pc: bool| {
            by_size(textures.iter().filter(|t| t.in_pc == in_pc && t.used() == used)).map(|b| (b >> 20).to_string()).join("/")
        };
        let a_picture = |bytes: u64| bytes as f64 / (1 << 20) as f64 / sums.pictures.max(1) as f64;
        tracing::info!(
            pictures = sums.pictures,
            textures = textures.len(),
            lists = lists / sums.pictures.max(1),
            known_lists = self.lists.made,
            rays_records = self.lists.records,
            rays_lists = self.lists.hit,
            card_mb = mb(&|t| !t.in_pc),
            pc_mb = mb(&|t| t.in_pc),
            card_named = format_args!("{:.1}", a_picture(sums.named[0])),
            pc_named = format_args!("{:.1}", a_picture(sums.named[1])),
            sorted_pc_named = format_args!("{:.1}", a_picture(sums.sorted_named)),
            card_drawn_mb = at(Used::Drawn, false),
            pc_drawn_mb = at(Used::Drawn, true),
            card_rays_mb = at(Used::ByRays, false),
            pc_rays_mb = at(Used::ByRays, true),
            sorted_pc_rays_mb = mb(&|t| t.past.in_pc && t.used() == Used::ByRays),
            card_idle_mb = at(Used::Idle, false),
            pc_idle_mb = at(Used::Idle, true),
            unknown = textures.iter().filter(|t| t.used() == Used::Unknown).count(),
            card_unknown_mb = at(Used::Unknown, false),
            pc_unknown_mb = at(Used::Unknown, true),
            pc_shared_mb = mb(&|t| t.in_pc && t.shared),
            pc_drawn_by_size = sizes(Used::Drawn, true),
            card_idle_by_size = sizes(Used::Idle, false),
            "streamed textures by use: MB on the card and in the PC's memory, MB of those the title's draws name there in a \
             picture; sorted: the same with the idle ones in the PC's memory; drawn: named in the last {IDLE} s; rays: not \
             drawn, but in the list of a material rays may hit; idle: in a material's list, neither drawn nor of rays; \
             unknown: not drawn and in no list; shared: shown by several handles, so left where they are; by size: up to \
             256 KB, 1 MB, 4 MB, and above, each sorted apart"
        );
        let share = |[was, still]: [u64; 2]| still * 100 / was.max(1);
        let rested = REST.map(|seconds| {
            let of = |again: bool| mb(&|t: &Texture| t.rested(seconds).is_some_and(|named| !again || named));
            [of(false), of(true)]
        });
        tracing::info!(
            still_1s = share(sums.still[0]),
            still_5s = share(sums.still[1]),
            still_15s = share(sums.still[2]),
            still_60s = share(sums.still[3]),
            new_most_mb = sums.new_most >> 20,
            rest_5s_mb = rested[0][0],
            again_5s_mb = rested[0][1],
            rest_15s_mb = rested[1][0],
            again_15s_mb = rested[1][1],
            rest_45s_mb = rested[2][0],
            again_45s_mb = rested[2][1],
            sorted_came_mb = sums.came >> 20,
            sorted_left_mb = sums.left >> 20,
            sorted_back_mb = sums.back >> 20,
            sorted_waited_mb = sums.waited >> 20,
            title_ms = format_args!("{title_ms:.3}"),
            title_thread_ms = format_args!("{title_thread_ms:.3}"),
            memory_thread_ms = format_args!("{memory_ms:.1}"),
            "streamed textures by use, second by second: % of the MB named that still are 1, 5, 15 and 60 s later, the most \
             MB named in a second and not in the one before; rest: MB idle for 5, 15 and 45 s, {SOON} s ago, again: MB of \
             them named since; sorted: MB that came to the card and left it, MB of those named again within {SOON} s, the \
             most that waited; ms a counted picture takes on all the title's threads and on the busiest, ms of the longest \
             second on the memory thread"
        );
    }
}

#[cfg(test)]
mod tests;
