// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::panic::Location;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::AcqRel, Ordering::Acquire, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use super::super::Event;
use super::super::frame_pages::{LASTING, card_window, mark, read_card};
use super::{Doubts, Known};
use crate::diag::turns::Turns;

mod shut;

use shut::SHUT;

const SWITCH: &str = "COROQ_LASTING_IN_CARD";
const MARK: &str = "lasting-data-copied.txt";
const WORD: usize = 4;
const LEFT: u32 = 0x7FA5_5A5A;
const MOST_SAID: u64 = 16;
const MOST_CODE: usize = 256 << 20;
const PARTS: usize = 128;
static TURNS: Turns = Turns::of(SWITCH);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    No,
    Auto,
    InCard,
    Watched,
}

fn asked_in(value: Option<&str>) -> Asked {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("auto") => Asked::Auto,
        Some("1" | "on" | "true" | "yes") => Asked::InCard,
        Some("2") => Asked::Watched,
        _ => Asked::No,
    }
}

fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = asked_in(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on = asked != Asked::No,
            watched = asked == Asked::Watched,
            "the title's lasting data, announced whole every frame, {} ({SWITCH}=1 where the processor reaches the card's \
             memory; auto on cards of 8 GB or more with Resizable BAR; 2 also looks for addresses that nothing tells of; \
             COROQ_TURNS={SWITCH}:10 tells what the comparison the other way makes costs, by making it for nothing)",
            if asked == Asked::No { "stay in its own memory" } else { "are the card's own memory, which the title writes" }
        );
        asked
    })
}

pub fn wanted() -> bool {
    asked() != Asked::No
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Items {
    pub at: usize,
    pub size: usize,
    pub count: usize,
}

#[derive(Debug)]
struct Pool {
    range: (usize, usize),
    links: usize,
    edges: [(usize, usize); 2],
    code: usize,
}

static POOL: OnceLock<Pool> = OnceLock::new();
static REPAIRED: AtomicBool = AtomicBool::new(false);

const GIVEN: usize = 0;
const TAKEN: usize = 1;
const READ: usize = 2;
const READ_BYTES: usize = 3;
const OURS: usize = 4;
const TOLD: usize = 5;
const ASTRAY: usize = 6;
const LOST: usize = 7;
const ADDRESSES: usize = 8;
const ADDRESSES_LOOKED: usize = 9;
const COMPARED: usize = 10;
const DIFFERING: usize = 11;
const TOUCHES_SAID: usize = 12;
const AS_BEFORE: usize = 13;
const AS_BEFORE_NS: usize = 14;
const COUNTS_LEN: usize = 15;
static COUNTS: [AtomicU64; COUNTS_LEN] = [const { AtomicU64::new(0) }; COUNTS_LEN];

fn count(at: usize, n: u64) -> u64 {
    COUNTS[at].fetch_add(n, Relaxed)
}

fn words<'a>((from, to): (usize, usize)) -> &'a mut [u32] {
    unsafe { std::slice::from_raw_parts_mut(from as *mut u32, (to - from) / WORD) }
}

fn links_of(title: usize, len: usize, items: &[Items]) -> usize {
    const TOGETHER: usize = 64;
    let memory = Box::leak(vec![0u64; (len + 2 * TOGETHER).div_ceil(8)].into_boxed_slice());
    let links = (memory.as_ptr() as usize).next_multiple_of(TOGETHER) + title % TOGETHER;
    for items in items {
        for at in (0..items.count).map(|item| items.at + item * items.size) {
            unsafe { ((links + (at - title)) as *mut u32).write((at as *const u32).read()) };
        }
    }
    links
}

impl Pool {
    fn sent_from_the_edges(&self, card: impl Fn(usize) -> Option<usize>) -> usize {
        let (mut found, mut first) = (0, None);
        for edge in self.edges {
            for (n, word) in words(edge).iter_mut().enumerate().filter(|(_, word)| **word != LEFT) {
                let at = edge.0 + n * WORD;
                if let Some(card) = card(at) {
                    unsafe { (card as *mut u32).write_volatile(*word) };
                }
                first = first.or(Some((at, *word)));
                *word = LEFT;
                found += 1;
            }
        }
        if let Some((at, word)) = first
            && count(ASTRAY, found as u64) < MOST_SAID
        {
            tracing::warn!(
                "the title's lasting data: {found} words of {WORD} bytes were written in the title's own memory, the first at \
                 {at:#x}: {word:#010x}; they were sent to the card ({SWITCH})"
            );
        }
        found
    }

    fn looked_at(&self) {
        if self.sent_from_the_edges(|at| LASTING.card_side(at, WORD)) != 0 {
            repair("data were written in the title's own memory");
        }
        let ([read, written], _) = SHUT.touches();
        let said = COUNTS[TOUCHES_SAID].swap(read + written, Relaxed);
        if said == read + written {
            return;
        }
        for touch in (said..(read + written).min(MOST_SAID)).filter_map(|n| SHUT.first(n as usize)) {
            let code = match touch.code.checked_sub(self.code) {
                Some(within) if self.code != 0 && within < MOST_CODE => format!("title+{within:#x}"),
                _ => format!("{:#x}", touch.code),
            };
            tracing::warn!(
                "the title's lasting data: {code} {} {:#x}, in the title's own memory; it was given the card's ({SWITCH}; the \
                 first {MOST_SAID} are said)",
                if touch.written { "wrote" } else { "read" },
                touch.at
            );
        }
        repair("the title's own memory of them was still used");
    }

    fn addresses_in_the_next_part(&self) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let (from, end) = self.range;
        let part = (end - from).div_ceil(PARTS).next_multiple_of(WORD);
        let from = from + part * (NEXT.fetch_add(1, Relaxed) as usize % PARTS);
        let mut words = vec![0u32; end.saturating_sub(from).min(part + WORD) / WORD];
        let len = size_of_val(&words[..]);
        if let Some(card) = LASTING.card_side(from, len) {
            unsafe { read_card(card, words.as_mut_ptr().cast(), len) };
            addresses_among(from, words.into_iter());
        }
    }

    fn compared_as_before(&self) {
        static BEFORE: Mutex<Known> = Mutex::new(Known::new());
        static SURE: Doubts = Doubts::new();
        let began = Instant::now();
        let mut known = BEFORE.lock().unwrap_or_else(PoisonError::into_inner);
        let (title, end) = self.range;
        let links = (self.links, self.links + (end - title));
        if known.begin(&SURE, links, (1, 0)) {
            known.held.copy_from_slice(unsafe { std::slice::from_raw_parts(links.0 as *const u8, end - title) });
        }
        known.compare(&SURE, false);
        count(AS_BEFORE, 1);
        count(AS_BEFORE_NS, began.elapsed().as_nanos() as u64);
    }

    fn given_back(&self) {
        self.sent_from_the_edges(|at| LASTING.card_side(at, WORD));
        let (from, to) = self.range;
        SHUT.opened();
        for (at, end) in self.edges {
            if let Some(card) = LASTING.card_side(at, end - at) {
                unsafe { read_card(card, at as *mut u8, end - at) };
            }
        }
        LASTING.set(0, 0, 0);
        tracing::warn!(
            "the title lays its lasting data out again: {from:#x}..{to:#x} are its own memory, copied as before ({SWITCH})"
        );
    }
}

pub(crate) fn watching() -> bool {
    asked() == Asked::Watched && LASTING.handed_over()
}

#[cold]
fn repair(what: &str) {
    if asked() == Asked::Watched || crate::tape::replaying() || REPAIRED.swap(true, AcqRel) {
        return;
    }
    mark::leave(MARK, what);
    tracing::warn!(
        "the title's lasting data: {what}; until the end of this session whatever touches it there is given the card's, one \
         access at a time; with {SWITCH}=auto they are copied as before from the next start on"
    );
}

pub fn repaired() -> bool {
    REPAIRED.load(Acquire)
}

pub fn hand_over(title: usize, len: usize, items: &[Items], code: usize) -> bool {
    if !wanted() || len == 0 {
        return false;
    }
    let refused = |why: &str| {
        if asked() == Asked::Auto {
            tracing::info!("the title's lasting data stay in its own memory and are copied: {why} ({SWITCH})");
        } else {
            tracing::warn!(
                "the title's lasting data {title:#x}+{len:#x} stay in its own memory and are copied: {why} ({SWITCH})"
            );
        }
        false
    };
    if let Some(pool) = POOL.get() {
        if LASTING.handed_over() {
            pool.given_back();
        }
        return refused("they were handed over once already");
    }
    let end = title + len;
    let laid = |items: &Items| {
        let whole = [items.at, items.size].iter().all(|n| n.is_multiple_of(WORD)) && items.size != 0;
        whole && items.at >= title && items.at + items.size * items.count <= end
    };
    if !items.iter().all(laid) || !title.is_multiple_of(WORD) || !len.is_multiple_of(WORD) {
        return refused("they are not laid out as expected");
    }
    let card = match card_window(title, len, asked() == Asked::Auto, MARK) {
        Ok(card) => card,
        Err(why) => return refused(&why),
    };
    unsafe { std::ptr::copy_nonoverlapping(title as *const u8, card as *mut u8, len) };
    if !crate::tape::replaying() {
        let links = links_of(title, len, items);
        let Some((from, to)) = SHUT.shut((title, end), card) else {
            return refused("their pages cannot be shut");
        };
        let edges = [(title, from), (to, end)];
        edges.iter().for_each(|&edge| words(edge).fill(LEFT));
        let _ = POOL.set(Pool { range: (title, end), links, edges, code });
    }
    LASTING.set(title, card, len);
    tracing::info!(
        kb = len >> 10,
        pools = items.len(),
        items = items.iter().map(|items| items.count).sum::<usize>(),
        watched = asked() == Asked::Watched,
        "the title's lasting data {title:#x} are the card's own memory at {card:#x}: the title writes them there, nothing \
         copies nor compares them; the lists of the items nobody uses are in memory of their own"
    );
    true
}

pub fn on_card(address: usize) -> usize {
    LASTING.card_side(address, 1).unwrap_or(address)
}

fn moved(address: usize, (from, end): (usize, usize), to: usize) -> Option<usize> {
    let within = address.wrapping_sub(from);
    (within < end - from).then(|| to + within)
}

pub fn links(address: usize) -> usize {
    POOL.get().and_then(|pool| moved(address, pool.range, pool.links)).unwrap_or(address)
}

pub fn item_taken(address: usize) -> usize {
    let there = |pool: &Pool| {
        let (title, end) = pool.range;
        moved(address, (pool.links, pool.links + (end - title)), title)
    };
    match POOL.get().and_then(there) {
        Some(title) => {
            count(TAKEN, 1);
            on_card(title)
        }
        None => address,
    }
}

pub fn holds(address: usize) -> bool {
    LASTING.card_side(address, 1).is_some()
}

#[inline]
pub(crate) fn given(address: usize) -> Option<usize> {
    let title = LASTING.title_side(address)?;
    count(GIVEN, 1);
    Some(title)
}

pub(crate) fn read(card: usize, dst: *mut u8, len: usize) {
    count(READ, 1);
    count(READ_BYTES, len as u64);
    unsafe { read_card(card, dst, len) };
}

pub(crate) fn told((from, to): (usize, usize), event: Event, beside: impl Fn(usize, usize)) -> bool {
    if !LASTING.handed_over() {
        return false;
    }
    if LASTING.title_side(from).is_some() {
        return true;
    }
    if asked() == Asked::Watched {
        addresses_in(from, to);
    }
    let Some((at, end)) = LASTING.part_inside(from, to) else {
        return false;
    };
    if from < at {
        beside(from, at);
    }
    if end < to {
        beside(end, to);
    }
    count(if event == Event::Layer { OURS } else { TOLD }, 1);
    if let Some(pool) = POOL.get() {
        pool.looked_at();
        if (at, end) == pool.range {
            if asked() == Asked::Watched {
                pool.addresses_in_the_next_part();
            }
            if !TURNS.on() {
                pool.compared_as_before();
            }
        }
    } else if let Some(card) = LASTING.card_side(at, end - at) {
        if event == Event::Layer {
            unsafe { std::ptr::copy_nonoverlapping(at as *const u8, card as *mut u8, end - at) };
        } else {
            same(at, card, end - at);
        }
    }
    true
}

fn same(at: usize, card: usize, len: usize) {
    let mut on_card = vec![0u8; len];
    unsafe { read_card(card, on_card.as_mut_ptr(), len) };
    let title = unsafe { std::slice::from_raw_parts(at as *const u8, len) };
    let mut differing = (0..len).filter(|&k| on_card[k] != title[k]);
    count(COMPARED, len as u64);
    if let Some(first) = differing.next()
        && count(DIFFERING, 1 + differing.count() as u64) < MOST_SAID
    {
        tracing::warn!(
            "the title's lasting data: the card reads otherwise than the title wrote, the first byte at {:#x}",
            at + first
        );
    }
}

fn addresses_in(from: usize, to: usize) {
    let (from, to) = match super::super::published() {
        (start, stop) if stop != 0 => (from.max(start).next_multiple_of(WORD), to.min(stop)),
        _ => (from.next_multiple_of(WORD), to),
    };
    let shut = LASTING.part_inside(from, to).unwrap_or((to, to));
    for (from, to) in [(from, shut.0), (shut.1.next_multiple_of(WORD), to)] {
        let words = (from..to.saturating_sub(WORD - 1)).step_by(WORD);
        addresses_among(from, words.map(|at| unsafe { (at as *const u32).read_volatile() }));
    }
}

fn addresses_among(from: usize, mut words: impl Iterator<Item = u32>) {
    let (mut looked, mut found, mut first) = (0, 0, None);
    let Some(mut low) = words.next() else { return };
    for (at, high) in (from..).step_by(WORD).zip(words) {
        looked += WORD as u64;
        let address = u64::from(high) << 32 | u64::from(low);
        if LASTING.title_side(address as usize).is_some() {
            found += 1;
            first = first.or(Some((at, address)));
        }
        low = high;
    }
    count(ADDRESSES_LOOKED, looked);
    if let Some((at, address)) = first
        && count(ADDRESSES, found) < MOST_SAID
    {
        tracing::warn!(
            "the title's lasting data: {found} addresses of their card's side lie in what the card reads, the first at \
             {at:#x}: {address:#x}"
        );
    }
}

#[cold]
pub(crate) fn lost(address: u64, by: &Location<'_>) {
    if count(LOST, 1) < MOST_SAID {
        tracing::warn!(
            "the title's lasting data: an address in the card's own memory, {address:#x}, reached {by} as it is ({SWITCH}; the \
             first {MOST_SAID} are said)"
        );
        repair("an address in the card's own memory came by a way that was not known");
    }
}

pub(in super::super) fn line(frames: f64) {
    if !LASTING.handed_over() {
        return;
    }
    static SO_FAR: [AtomicU64; ASTRAY] = [const { AtomicU64::new(0) }; ASTRAY];
    let now: [u64; COUNTS_LEN] = std::array::from_fn(|i| COUNTS[i].load(Relaxed));
    let each: [f64; ASTRAY] = std::array::from_fn(|i| (now[i] - SO_FAR[i].swap(now[i], Relaxed)) as f64 / frames);
    let ([read, written], ns) = SHUT.touches();
    tracing::info!(
        "the title's lasting data, in the card's own memory, per frame: announced {:.1} times; {:.1} items taken to be written, \
         {:.1} addresses given; read back by the processor {:.2} times ({:.2} KB); our own writes {:.2}; to be none since the \
         start: the title's own memory read {read} times and written {written} ({:.1} ms), words written at its ends {}, \
         addresses nothing knows {}, addresses in what the card reads {} (of {:.1} MB looked at), bytes the card reads \
         otherwise {} (of {:.1} MB, in a replay)",
        each[TOLD],
        each[TAKEN],
        each[GIVEN],
        each[READ],
        each[READ_BYTES] / 1e3,
        each[OURS],
        ns as f64 / 1e6,
        now[ASTRAY],
        now[LOST],
        now[ADDRESSES],
        now[ADDRESSES_LOOKED] as f64 / 1e6,
        now[DIFFERING],
        now[COMPARED] as f64 / 1e6,
    );
    if now[AS_BEFORE] != 0 {
        tracing::info!(
            "the title's lasting data: as much memory compared for nothing as the other way does, {} times since the start, \
             {:.3} ms each time (COROQ_TURNS={SWITCH})",
            now[AS_BEFORE],
            now[AS_BEFORE_NS] as f64 / 1e6 / now[AS_BEFORE] as f64
        );
    }
}

#[cfg(test)]
mod tests;
