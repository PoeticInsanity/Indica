// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use super::doubts::{Doubts, WORD};
use super::in_card::Items;
use super::{AT_ONCE, KNOWN, Known, PAGE, alike};
use crate::diag::turns::Turns;
use crate::memory::safe_copy::copy_known;

const SWITCH: &str = "COROQ_LASTING_TAKEN_ITEMS";
pub(super) const KEPT: usize = 1 << 16;
pub(super) const TIMES: usize = 4;
pub(super) const IN_TURN: usize = 32;
const FOUR: usize = 4;
const MOST_SAID: u64 = 16;
const A_TAKE: Duration = Duration::from_millis(1);
static TURNS: Turns = Turns::of(SWITCH);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asked {
    No,
    Taken,
    Checked,
}

pub(super) fn asked_in(value: Option<&str>) -> Asked {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true" | "yes") => Asked::Taken,
        Some("2") => Asked::Checked,
        _ => Asked::No,
    }
}

pub(super) fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = asked_in(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on = asked == Asked::Taken,
            checked = asked == Asked::Checked,
            "the title's lasting data, announced whole every frame: {} ({SWITCH}=1 compares only the items the title has just \
             taken and what lies beside its pools; 2 compares all of it and tells what changes elsewhere; \
             COROQ_TURNS={SWITCH}:8f compares both ways)",
            match asked {
                Asked::No => "all of it is compared",
                Asked::Taken => "only the items just taken and what lies beside the pools are compared",
                Asked::Checked => "all of it is compared, to tell what changes outside the items just taken",
            }
        );
        asked
    })
}

pub fn wanted() -> bool {
    asked() != Asked::No
}

pub(super) struct Taken {
    next: AtomicU32,
    noted: AtomicU32,
    items: [AtomicUsize; KEPT],
}

static TAKEN: Taken = Taken::new();

impl Taken {
    pub(super) const fn new() -> Taken {
        Taken { next: AtomicU32::new(0), noted: AtomicU32::new(0), items: [const { AtomicUsize::new(0) }; KEPT] }
    }

    pub(super) fn take(&self, at: usize) {
        let nth = self.next.fetch_add(1, SeqCst);
        self.items[nth as usize % KEPT].store(at, SeqCst);
        self.noted.fetch_add(1, SeqCst);
    }

    fn count(&self) -> u32 {
        self.next.load(SeqCst)
    }

    fn nth(&self, nth: u32) -> usize {
        self.items[nth as usize % KEPT].load(SeqCst)
    }
}

pub fn taken(at: usize) {
    if wanted() {
        TAKEN.take(at);
    }
}

type Marks = [u32; TIMES];

fn times(marks: Marks, now: u32) -> impl Iterator<Item = (usize, u32)> {
    (0..TIMES).flat_map(move |time| {
        let (from, to) = (marks[time], if time == 0 { now } else { marks[time - 1] });
        (0..to.wrapping_sub(from)).map(move |n| (time, from.wrapping_add(n)))
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Pool {
    items: Items,
    used: usize,
}

impl Pool {
    fn end(&self) -> usize {
        self.items.at + self.items.size * self.items.count
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Laid {
    range: (usize, usize),
    pools: Vec<Pool>,
    beside: Vec<u64>,
}

static LAID: Mutex<Option<Arc<Laid>>> = Mutex::new(None);

impl Laid {
    pub(super) fn new(range: (usize, usize), items: &[Items], used: &[usize]) -> Option<Laid> {
        let pools = items.iter().zip(used).map(|(&items, &used)| Pool { items, used });
        let mut pools: Vec<Pool> = pools.filter(|pool| pool.items.at != pool.end()).collect();
        pools.sort_unstable_by_key(|pool| pool.items.at);
        let in_words = |n: usize| n.is_multiple_of(FOUR);
        let sound = pools.iter().all(|pool| in_words(pool.items.at) && in_words(pool.items.size) && pool.used != 0);
        let apart = pools.windows(2).all(|two| two[0].end() <= two[1].items.at);
        let inside = pools.first()?.items.at >= range.0 && pools.last()?.end() <= range.1;
        if !sound || !apart || !inside || !in_words(range.0) || !in_words(range.1) {
            return None;
        }
        let first = range.0 / PAGE;
        let mut beside = vec![0u64; (range.1.div_ceil(PAGE) - first).div_ceil(WORD)];
        let mut at = range.0;
        for (from, to) in pools.iter().map(|pool| (pool.items.at, pool.end())).chain([(range.1, range.1)]) {
            if at < from {
                (at / PAGE - first..from.div_ceil(PAGE) - first).for_each(|page| beside[page / WORD] |= 1 << (page % WORD));
            }
            at = to;
        }
        Some(Laid { range, pools, beside })
    }

    pub(super) fn item(&self, at: usize) -> Option<(usize, (usize, usize))> {
        let pool = self.pools.partition_point(|pool| pool.items.at <= at).checked_sub(1)?;
        let Items { at: first, size, count } = self.pools[pool].items;
        let nth = (at - first) / size;
        (nth < count).then(|| (pool, (first + nth * size, first + (nth + 1) * size)))
    }

    fn in_use(&self, pool: usize, item: usize) -> bool {
        let Pool { items, used } = self.pools[pool];
        let mut flags = 0u8;
        copy_known((used + (item - items.at) / items.size) as *const u8, &mut flags, 1) && flags & 1 != 0
    }

    pub(super) fn pages_beside(&self) -> u32 {
        self.beside.iter().map(|pages| pages.count_ones()).sum()
    }
}

pub fn laid_out(title: usize, len: usize, items: &[Items], used: &[usize]) {
    if !wanted() {
        return;
    }
    let laid = Laid::new((title, title + len), items, used);
    match &laid {
        Some(laid) => {
            let held: usize = laid.pools.iter().map(|pool| pool.end() - pool.items.at).sum();
            tracing::info!(
                pools = laid.pools.len(),
                items = laid.pools.iter().map(|pool| pool.items.count).sum::<usize>(),
                kb_beside = (len - held) >> 10,
                pages_beside = laid.pages_beside(),
                "the title's lasting data {title:#x}+{len:#x} are laid out: the items it takes are noted, and what lies beside \
                 its pools is compared every time ({SWITCH})"
            );
        }
        None => tracing::warn!(
            "the title's lasting data {title:#x}+{len:#x} are not laid out as expected: all of it is compared ({SWITCH})"
        ),
    }
    *LAID.lock().unwrap_or_else(PoisonError::into_inner) = laid.map(Arc::new);
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner).range = (0, 0);
}

fn laid(range: (usize, usize)) -> Option<Arc<Laid>> {
    let laid = LAID.lock().unwrap_or_else(PoisonError::into_inner);
    laid.as_ref().filter(|laid| laid.range == range).cloned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Outside {
    pub(super) at: usize,
    pub(super) pool: usize,
    pub(super) item: usize,
    pub(super) in_use: bool,
    was: u32,
    is: u32,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Met {
    pub(super) items: [u64; TIMES],
    pub(super) links: u64,
    pub(super) beside: u64,
    pub(super) outside: u64,
    pub(super) first: Option<Outside>,
}

struct Check<'a> {
    laid: &'a Laid,
    taken: &'a Taken,
    marks: Marks,
    noted: Option<u32>,
    recent: Vec<(usize, usize)>,
    met: Met,
}

impl<'a> Check<'a> {
    fn new(laid: &'a Laid, taken: &'a Taken, marks: Marks) -> Check<'a> {
        Check { laid, taken, marks, noted: None, recent: Vec::new(), met: Met::default() }
    }

    fn known(&self, item: usize) -> Option<usize> {
        let nth = self.recent.binary_search_by_key(&item, |&(at, _)| at).ok()?;
        Some(self.recent[nth].1)
    }

    fn time(&mut self, item: usize) -> Option<usize> {
        let time = self.known(item);
        let (laid, taken, noted) = (self.laid, self.taken, self.taken.noted.load(SeqCst));
        if time.is_some() || self.noted == Some(noted) {
            return time;
        }
        self.recent.clear();
        self.recent
            .extend(times(self.marks, taken.count()).filter_map(|(time, nth)| Some((laid.item(taken.nth(nth))?.1.0, time))));
        self.recent.sort_unstable();
        self.recent.dedup_by_key(|&mut (at, _)| at);
        self.noted = Some(noted);
        self.known(item)
    }

    fn being_taken(&mut self, item: usize) -> bool {
        let began = Instant::now();
        while began.elapsed() < A_TAKE {
            if self.time(item).is_some() {
                return true;
            }
            std::thread::yield_now();
        }
        false
    }

    fn page(&mut self, from: usize, title: &[u8], held: &[u8]) {
        let words = title.as_chunks::<FOUR>().0.iter().zip(held.as_chunks::<FOUR>().0);
        let mut last = None;
        for (n, (is, was)) in words.enumerate().filter(|(_, (is, was))| is != was) {
            let at = from + n * FOUR;
            let Some((pool, (item, _))) = self.laid.item(at) else {
                self.met.beside += FOUR as u64;
                continue;
            };
            if at == item && !self.laid.in_use(pool, item) {
                self.met.links += 1;
                continue;
            }
            let taken = match last {
                Some((met, taken)) if met == item => taken,
                _ => {
                    let time = self.time(item);
                    time.into_iter().for_each(|time| self.met.items[time] += 1);
                    time.is_some()
                }
            };
            last = Some((item, taken));
            if taken {
                continue;
            }
            if at == item && self.met.outside == 0 && self.being_taken(item) {
                self.met.links += 1;
                last = Some((item, true));
                continue;
            }
            self.met.outside += FOUR as u64;
            let in_use = self.laid.in_use(pool, item);
            let [was, is] = [was, is].map(|word| u32::from_le_bytes(*word));
            self.met.first.get_or_insert(Outside { at, pool, item, in_use, was, is });
        }
    }
}

pub(super) struct Found {
    pub(super) doubted: u64,
    pub(super) changed: [u64; TIMES],
    pub(super) met: Met,
}

impl Known {
    fn room_for(&self, now: u32) -> Option<Marks> {
        let marks = self.marks.map(|mark| mark.unwrap_or(now));
        let known = self.marks.iter().all(Option::is_some);
        (known && now.wrapping_sub(marks[TIMES - 1]) as usize <= KEPT).then_some(marks)
    }

    fn marked(&mut self, now: u32) {
        self.marks.rotate_right(1);
        self.marks[0] = Some(now);
    }

    fn compare_taken(&mut self, doubts: &Doubts, laid: &Laid, taken: &Taken) -> Option<Found> {
        let marks = self.room_for(taken.count())?;
        let (start, pages) = (self.range.0, self.pages());
        self.goes.clear();
        self.goes.extend((0..pages.div_ceil(WORD)).map(|word| doubts.settled(word)));
        let doubted = self.goes.iter().map(|pages| u64::from(pages.count_ones())).sum();
        let mut looked = laid.beside.clone();
        for page in (self.turned..self.turned + IN_TURN).map(|page| page % pages) {
            looked[page / WORD] |= 1 << (page % WORD);
        }
        self.turned = (self.turned + IN_TURN) % pages;
        let mut check = Check::new(laid, taken, marks);
        for (word, looked) in looked.into_iter().enumerate() {
            let mut left = looked & !self.goes[word];
            while left != 0 {
                let bit = left.trailing_zeros() as usize;
                let run = ((left >> bit).trailing_ones() as usize).min(AT_ONCE);
                left &= !(u64::MAX >> (WORD - run) << bit);
                let first = word * WORD + bit;
                let (from, to) = (self.page(first), self.page(first + run));
                let read = copy_known(from as *const u8, self.read.as_mut_ptr(), to - from);
                for page in first..first + run {
                    let (at, end) = (self.page(page), self.page(page + 1));
                    let (is, was) = (&self.read[at - from..end - from], &self.held[at - start..end - start]);
                    if read && alike(is, was) {
                        continue;
                    }
                    self.goes[word] |= 1 << (page % WORD);
                    if read {
                        check.page(at, is, was);
                    }
                }
            }
        }
        let now = taken.count();
        let marks = self.room_for(now).unwrap_or_else(|| {
            (0..pages).for_each(|page| self.goes[page / WORD] |= 1 << (page % WORD));
            [now; TIMES]
        });
        let mut changed = [0; TIMES];
        for (time, nth) in times(marks, now) {
            let Some((pool, (at, end))) = laid.item(taken.nth(nth)) else { continue };
            let there = at / PAGE - start / PAGE..end.div_ceil(PAGE) - start / PAGE;
            if there.clone().all(|page| self.goes[page / WORD] >> (page % WORD) & 1 != 0) {
                continue;
            }
            let (len, into) = (end - at, self.read.as_mut_ptr());
            let read = len <= self.read.len() && copy_known(at as *const u8, into, len);
            if read && alike(&self.read[..len], &self.held[at - start..end - start]) {
                continue;
            }
            there.for_each(|page| self.goes[page / WORD] |= 1 << (page % WORD));
            changed[time] += u64::from(laid.in_use(pool, at));
        }
        self.pieces.clear();
        for page in (0..pages).filter(|page| self.goes[page / WORD] >> (page % WORD) & 1 != 0) {
            let (at, end) = (self.page(page), self.page(page + 1));
            match self.pieces.last_mut() {
                Some(last) if last.1 == at => last.1 = end,
                _ => self.pieces.push((at, end)),
            }
        }
        Some(Found { doubted, changed, met: check.met })
    }

    fn compare_and_check(&mut self, doubts: &Doubts, laid: &Laid, taken: &Taken) -> Option<Found> {
        let mut check = Check::new(laid, taken, self.room_for(taken.count())?);
        let doubted = self.compare_and(doubts, false, |at, title, held| check.page(at, title, held));
        Some(Found { doubted, changed: check.met.items, met: check.met })
    }

    pub(super) fn by_items(&mut self, doubts: &Doubts, laid: Option<&Laid>, taken: &Taken, how: Asked) -> Option<Found> {
        let now = taken.count();
        let found = laid.and_then(|laid| match how {
            Asked::No => None,
            Asked::Taken => self.compare_taken(doubts, laid, taken),
            Asked::Checked => self.compare_and_check(doubts, laid, taken),
        });
        self.marked(now);
        found
    }
}

static MISSED: AtomicBool = AtomicBool::new(false);
static SUMS: [AtomicU64; SUMS_LEN] = [const { AtomicU64::new(0) }; SUMS_LEN];
const LOOKED: usize = 0;
const LOOKED_NS: usize = 1;
const TAKEN_ITEMS: usize = 2;
const LINKS: usize = 3;
const BESIDE: usize = 4;
const OTHERWISE: usize = 5;
const OTHERWISE_NS: usize = 6;
const CHANGED: usize = 7;
const SUMS_LEN: usize = CHANGED + TIMES;
static SINCE_THE_START: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn add(sum: usize, n: u64) {
    SUMS[sum].fetch_add(n, Relaxed);
}

pub(super) fn since_the_start() -> [u64; 2] {
    SINCE_THE_START.each_ref().map(|n| n.load(Relaxed))
}

pub(super) fn looked(known: &mut Known, doubts: &Doubts, whole: bool) -> u64 {
    if !wanted() {
        return known.compare(doubts, whole);
    }
    let began = Instant::now();
    let laid = laid(known.range).filter(|_| !whole);
    let how = match asked() {
        Asked::Taken if !TURNS.on() || MISSED.load(Relaxed) => Asked::No,
        how => how,
    };
    let before = known.marks[0];
    let found = known.by_items(doubts, laid.as_deref(), &TAKEN, how);
    let Some(found) = found else {
        let doubted = known.compare(doubts, whole);
        add(OTHERWISE, 1);
        add(OTHERWISE_NS, began.elapsed().as_nanos() as u64);
        return doubted;
    };
    add(LOOKED, 1);
    add(LOOKED_NS, began.elapsed().as_nanos() as u64);
    add(TAKEN_ITEMS, known.marks[0].zip(before).map_or(0, |(now, before)| u64::from(now.wrapping_sub(before))));
    add(LINKS, found.met.links);
    add(BESIDE, found.met.beside);
    found.changed.into_iter().enumerate().for_each(|(time, n)| add(CHANGED + time, n));
    SINCE_THE_START[0].fetch_add(1, Relaxed);
    if let Some(first) = found.met.first {
        missed(found.met.outside, first, how);
    }
    found.doubted
}

#[cold]
fn missed(bytes: u64, first: Outside, how: Asked) {
    static SAID: AtomicU64 = AtomicU64::new(0);
    SINCE_THE_START[1].fetch_add(bytes, Relaxed);
    if how == Asked::Taken {
        MISSED.store(true, Relaxed);
    }
    if SAID.fetch_add(1, Relaxed) < MOST_SAID {
        let Outside { at, pool, item, in_use, was, is } = first;
        tracing::warn!(
            "the title's lasting data: {bytes} bytes changed outside the items it took, the first at {at:#x}, {:#x} in the item \
             {item:#x} of the pool {pool}, {}: {was:#010x} before, {is:#010x} now{} ({SWITCH}; the first {MOST_SAID} are said)",
            at - item,
            if in_use { "in use" } else { "free" },
            if how == Asked::Taken { "; all of it is compared from now on" } else { "" }
        );
    }
}

pub(super) fn line() {
    if !wanted() {
        return;
    }
    let sums: [u64; SUMS_LEN] = std::array::from_fn(|i| SUMS[i].swap(0, Relaxed));
    if sums[LOOKED] + sums[OTHERWISE] == 0 {
        return;
    }
    let each = |sum: usize, of: usize| sums[sum] as f64 / sums[of].max(1) as f64;
    let changed: [f64; TIMES] = std::array::from_fn(|time| each(CHANGED + time, LOOKED));
    let [_, outside] = since_the_start();
    tracing::info!(
        "the title's lasting data by the items it takes, {}: {} times, {:.3} ms each time, {:.1} items taken since the time \
         before; otherwise than what went up: {:.1} of them, {:.2}, {:.2} and {:.2} of those taken one, two and three times \
         earlier, {:.1} links of free items, {:.1} bytes beside the pools; all of it compared {} times, {:.3} ms each time; to \
         be none since the start: bytes changed elsewhere {outside} ({SWITCH})",
        if asked() == Asked::Checked { "all of it compared too" } else { "nothing else compared" },
        sums[LOOKED],
        each(LOOKED_NS, LOOKED) / 1e6,
        each(TAKEN_ITEMS, LOOKED),
        changed[0],
        changed[1],
        changed[2],
        changed[3],
        each(LINKS, LOOKED),
        each(BESIDE, LOOKED),
        sums[OTHERWISE],
        each(OTHERWISE_NS, OTHERWISE) / 1e6,
    );
}
