// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::panic::Location;
use std::sync::atomic::{
    AtomicBool, AtomicU64, AtomicUsize, Ordering::AcqRel, Ordering::Acquire, Ordering::Relaxed, Ordering::Release,
};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use super::super::frame_pages::{self, BLOCK, block_window, mark, read_card, title_side};
use super::super::lasting::in_card::{self as lasting, Asked, asked_in};
use super::super::tally::Tally;
use super::super::{Event, direct, look_alikes, published, touched};
use crate::diag::turns::Turns;

const SWITCH: &str = "COROQ_IMAGE_HEAPS_IN_CARD";
const MARK: &str = "image-heaps-copied.txt";
const PIECES: usize = 8;
const BEFORE_SHUT: u32 = 4;
const MOST_SAID: u64 = 16;
const PARTS: usize = 32;
const WHOLE: usize = 64 << 10;
const WORD: usize = 4;
const LATE_MOST: Duration = Duration::from_millis(50);
const AWAKE_FOR: Duration = Duration::from_micros(100);
static TURNS: Turns = Turns::of(SWITCH);

fn asked_of(value: Option<&str>) -> Asked {
    value.filter(|asked| !asked.trim().is_empty()).map_or(Asked::No, |asked| asked_in(Some(asked)))
}

fn unless_drawn_again(told: Asked, drawn_again: impl FnOnce() -> bool) -> (Asked, bool) {
    let gives_way = told != Asked::No && drawn_again();
    (if gives_way { Asked::No } else { told }, gives_way)
}

fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let told = asked_of(std::env::var(SWITCH).ok().as_deref());
        let (asked, gives_way) = unless_drawn_again(told, crate::host::middle::asked);
        tracing::info!(
            on = asked != Asked::No,
            watched = asked == Asked::Watched,
            "the heaps the title fills anew for each image {} ({SWITCH}=1 where the processor reaches the card's memory; auto \
             on cards of 8 GB or more with Resizable BAR; 2 also looks for addresses that nothing tells of; \
             COROQ_TURNS={SWITCH}:8f gives the title one memory then the other)",
            match asked {
                Asked::No if gives_way =>
                    "stay in its own memory whatever is asked: the image in the middle reads them again, moves what is drawn \
                     from them and puts it back (COROQ_MIDDLE_IMAGE=0: not asked for)",
                Asked::No => "stay in its own memory",
                _ => "are the card's own memory, which the title writes",
            }
        );
        asked
    })
}

pub fn wanted() -> bool {
    asked() != Asked::No
}

static ON_CARD: [AtomicU64; PIECES] = [const { AtomicU64::new(0) }; PIECES];
static AROUND: [AtomicUsize; 2] = [AtomicUsize::new(usize::MAX), AtomicUsize::new(0)];
static ANY: AtomicBool = AtomicBool::new(false);
static REPAIRED: AtomicBool = AtomicBool::new(false);

const THERE: usize = 0;
const LEFT: usize = 1;
const OURS: usize = 2;
const ASTRAY: usize = 3;
const LOST: usize = 4;
const EARLY: usize = 5;
const EARLY_US: usize = 6;
const COUNTS_LEN: usize = 7;
static COUNTS: [AtomicU64; COUNTS_LEN] = [const { AtomicU64::new(0) }; COUNTS_LEN];

fn count(at: usize, n: u64) -> u64 {
    COUNTS[at].fetch_add(n, Relaxed)
}

const TOLD: usize = 0;
const GIVEN: usize = 1;
const READ: usize = 2;
const READ_BYTES: usize = 3;
const OFTEN_LEN: usize = 4;
static OFTEN: Tally<OFTEN_LEN> = Tally::new();

static MASKS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub fn mask_written(words: &[u32]) {
    let bits: u32 = words.iter().map(|word| word.count_ones()).sum();
    for (count, n) in MASKS.iter().zip([1, size_of_val(words) as u64, u64::from(bits)]) {
        count.fetch_add(n, Relaxed);
    }
}

static LEAST_ROOM: AtomicU64 = AtomicU64::new(u64::MAX);
static WITHOUT_ROOM: AtomicU64 = AtomicU64::new(0);

pub fn counted_draw(room: u64, with_its_lists: bool) {
    LEAST_ROOM.fetch_min(room, Relaxed);
    if !with_its_lists {
        WITHOUT_ROOM.fetch_add(1, Relaxed);
    }
}

fn span(from: usize, to: usize) -> u64 {
    (from as u64) << 32 | to as u64
}

fn pieces_there() -> impl Iterator<Item = (usize, usize)> {
    ON_CARD.iter().map(|piece| piece.load(Acquire)).filter(|&piece| piece != 0).map(|piece| {
        let start = published().0;
        (start + (piece >> 32) as usize, start + piece as u32 as usize)
    })
}

#[inline]
fn beside_them(from: usize, to: usize) -> bool {
    to <= AROUND[0].load(Relaxed) || AROUND[1].load(Relaxed) <= from
}

fn noted((title, len): (usize, usize), there: bool) -> bool {
    if there {
        AROUND[0].fetch_min(title, Relaxed);
        AROUND[1].fetch_max(title + len, Relaxed);
    }
    let from = title.wrapping_sub(published().0);
    let piece = span(from, from.wrapping_add(len));
    let known = ON_CARD.iter().find(|on_card| on_card.load(Relaxed) == piece);
    match (known, there) {
        (None, false) => true,
        (Some(known), there) => {
            known.store(if there { piece } else { 0 }, Release);
            true
        }
        (None, true) => {
            let free = ON_CARD.iter().find(|on_card| on_card.load(Relaxed) == 0);
            free.inspect(|free| free.store(piece, Release)).is_some()
        }
    }
}

struct Taking {
    window: Option<bool>,
    in_a_row: u32,
    shut: bool,
    cut: u64,
}

static TAKING: Mutex<Taking> = Mutex::new(Taking { window: None, in_a_row: 0, shut: false, cut: 0 });

fn card_is_done(with: u64) -> bool {
    if crate::host::done_on_card() >= with {
        return true;
    }
    let began = Instant::now();
    let done = loop {
        if began.elapsed() < AWAKE_FOR {
            std::thread::yield_now();
        } else {
            std::thread::sleep(Duration::from_micros(200));
        }
        let done = crate::host::done_on_card() >= with;
        if done || began.elapsed() > LATE_MOST {
            break done;
        }
    };
    count(EARLY_US, began.elapsed().as_micros() as u64);
    if count(EARLY, 1) == 0 {
        tracing::warn!(
            done,
            "the heaps the title fills for each image: the title took their pieces again before the card was done with the \
             image before last; it waits for the card, {LATE_MOST:?} at most ({SWITCH}; said once)"
        );
    }
    done
}

impl Taking {
    fn reached(&mut self, (from, to): (usize, usize)) -> bool {
        *self.window.get_or_insert_with(|| {
            let auto = asked() == Asked::Auto;
            match block_window(from, to - from, auto, MARK) {
                Ok((card, _)) => {
                    tracing::info!(
                        kb = (to - from) >> 10,
                        watched = asked() == Asked::Watched,
                        "the heaps the title fills for each image, {from:#x}..{to:#x}, are the card's own memory at {card:#x}: \
                         the title writes them there, nothing copies them"
                    );
                    true
                }
                Err(why) if auto => {
                    tracing::info!(
                        "the heaps the title fills for each image stay in its own memory and are copied: {why} ({SWITCH})"
                    );
                    false
                }
                Err(why) => {
                    tracing::warn!(
                        "the heaps the title fills for each image stay in its own memory and are copied: {why} ({SWITCH})"
                    );
                    false
                }
            }
        })
    }

    fn opened(&mut self) {
        if std::mem::take(&mut self.shut) {
            touched::HEAPS.opened(false);
        }
    }

    fn all_there(&mut self, (from, to): (usize, usize), code: usize) {
        self.in_a_row += 1;
        if self.in_a_row != BEFORE_SHUT || TURNS.takes_turns() || crate::tape::replaying() {
            return;
        }
        let card = BLOCK.card_side(from, to - from);
        self.shut = card.is_some_and(|card| touched::HEAPS.shut((from, to), card, code).is_some());
        if !self.shut {
            tracing::warn!(
                "the heaps the title fills for each image: its own pages of them cannot be shut; what would still be written \
                 there is not seen ({SWITCH})"
            );
        }
    }
}

pub fn next<const N: usize>(code: usize, all: (usize, usize), taken: [(usize, usize); N]) -> [usize; N] {
    let titles = taken.map(|(at, len)| (title_side(at), len));
    let start = published().0;
    if !wanted() || published().1 == 0 {
        return titles.map(|(title, _)| title);
    }
    let mut taking = TAKING.lock().unwrap_or_else(PoisonError::into_inner);
    let cut = std::mem::replace(&mut taking.cut, direct::last_cut());
    let there = !repaired() && TURNS.on() && taking.reached(all) && card_is_done(cut);
    if !there {
        taking.opened();
    }
    let mut every = there;
    let given = titles.map(|(title, len)| {
        let landed = || taking.shut || direct::copies_landed(title - start, title - start + len);
        let card = if there { BLOCK.card_side(title, len).filter(|_| landed()) } else { None };
        let card = card.filter(|_| noted((title, len), true));
        if card.is_some() {
            ANY.store(true, Release);
        } else {
            noted((title, len), false);
            every = false;
        }
        count(if card.is_some() { THERE } else { LEFT }, 1);
        card.unwrap_or(title)
    });
    if every {
        taking.all_there(all, code);
    } else {
        taking.in_a_row = 0;
    }
    given
}

pub(crate) fn replayed(from: usize, to: usize) {
    let reached = wanted() && TAKING.lock().unwrap_or_else(PoisonError::into_inner).reached((from, to));
    if let Some(card) = reached.then(|| BLOCK.card_side(from, to - from)).flatten() {
        unsafe { std::ptr::copy_nonoverlapping(from as *const u8, card as *mut u8, to - from) };
        noted((from, to - from), true);
        ANY.store(true, Release);
    }
}

fn copied_to(
    pieces: impl Iterator<Item = (usize, usize)>,
    on_card: impl Fn(usize, usize) -> Option<usize>,
    (at, end): (usize, usize),
) {
    for (from, to) in pieces.map(|(first, last)| (at.max(first), end.min(last))) {
        if from < to
            && let Some(card) = on_card(from, to - from)
        {
            unsafe { std::ptr::copy_nonoverlapping(from as *const u8, card as *mut u8, to - from) };
        }
    }
}

pub(in super::super) fn sent_again(at: usize, len: usize) {
    copied_to(pieces_there(), |title, bytes| BLOCK.card_side(title, bytes), (at, at.saturating_add(len)));
}

pub fn some_there() -> bool {
    ANY.load(Relaxed)
}

pub(crate) fn watching() -> bool {
    asked() == Asked::Watched && some_there()
}

pub(crate) fn card_side(title: usize, bytes: usize) -> Option<usize> {
    let end = title.saturating_add(bytes);
    if !some_there() || beside_them(title, end) {
        return None;
    }
    let there = pieces_there().any(|(from, to)| from <= title && end <= to);
    there.then(|| BLOCK.card_side(title, bytes)).flatten()
}

pub(crate) fn part_inside(from: usize, to: usize) -> Option<(usize, usize)> {
    if !some_there() || beside_them(from, to) {
        return None;
    }
    pieces_there().map(|(first, last)| (from.max(first), to.min(last))).find(|(from, to)| from < to)
}

#[cold]
fn repair(what: &str) {
    if asked() == Asked::Watched || crate::tape::replaying() || REPAIRED.swap(true, AcqRel) {
        return;
    }
    mark::leave(MARK, what);
    tracing::warn!(
        "the heaps the title fills for each image: {what}; from the next image on they are its own memory again, copied as \
         before; with {SWITCH}=auto they stay so at the next start"
    );
}

pub(in super::super) fn read_by_a_program(title: usize) {
    if card_side(title, 1).is_some() {
        repair("a program of the card was given an address there to read memory from by itself");
    }
}

pub fn repaired() -> bool {
    REPAIRED.load(Acquire)
}

pub(in super::super) fn announced(card: usize, len: usize) {
    if !some_there() {
        return;
    }
    let title = title_side(card);
    if part_inside(title, title + len).is_none() {
        return;
    }
    frame_pages::landed();
    OFTEN.add(TOLD, 1);
    if len < WHOLE {
        return;
    }
    if touched::HEAPS.new_touches_said("the heaps the title fills for each image", SWITCH) {
        repair("the title's own memory of them was still used");
    }
    if asked() == Asked::Watched {
        addresses_in_a_part(card, len);
    }
}

fn addresses_in_a_part(card: usize, len: usize) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let part = len.div_ceil(PARTS).next_multiple_of(WORD);
    let from = part * (NEXT.fetch_add(1, Relaxed) as usize % PARTS);
    let mut words = vec![0u32; len.saturating_sub(from).min(part + WORD) / WORD];
    if !words.is_empty() {
        unsafe { read_card(card + from, words.as_mut_ptr().cast(), size_of_val(&words[..])) };
        look_alikes::in_what_was_read(title_side(card) + from, &words);
    }
}

pub(in super::super) fn told((from, to): (usize, usize), event: Event, beside: impl Fn(usize, usize)) -> bool {
    let Some((at, end)) = part_inside(from, to) else {
        if watching() && !lasting::watching() {
            look_alikes::in_what_is_told((from, to), event);
        }
        return false;
    };
    [(from, at), (end, to)].into_iter().filter(|(from, to)| from < to).for_each(|(from, to)| beside(from, to));
    if event == Event::Layer {
        count(OURS, 1);
    } else if crate::tape::replaying() {
        return true;
    } else {
        if count(ASTRAY, 1) < MOST_SAID {
            tracing::warn!(
                "the heaps the title fills for each image: {} bytes at {at:#x} were told of in the title's own memory; they go \
                 to the card all the same ({SWITCH}; the first {MOST_SAID} are said)",
                end - at
            );
        }
        repair("the title told of bytes written in its own memory");
    }
    let gone_when_written = touched::HEAPS.range().1 != 0;
    if let Some(card) = BLOCK.card_side(at, end - at).filter(|_| !gone_when_written) {
        unsafe { std::ptr::copy_nonoverlapping(at as *const u8, card as *mut u8, end - at) };
    }
    true
}

pub(crate) fn given() {
    OFTEN.add(GIVEN, 1);
}

pub(crate) fn read(card: usize, dst: *mut u8, len: usize) {
    OFTEN.add(READ, 1);
    OFTEN.add(READ_BYTES, len as u64);
    unsafe { read_card(card, dst, len) };
}

#[cold]
pub(crate) fn lost(address: u64, by: &Location<'_>) {
    if count(LOST, 1) < MOST_SAID {
        tracing::warn!(
            "the heaps the title fills for each image: an address in the card's own memory, {address:#x}, reached {by} as it is \
             ({SWITCH}; the first {MOST_SAID} are said)"
        );
        repair("an address in the card's own memory came by a way that was not known");
    }
}

pub(in super::super) fn line(frames: f64) {
    if !some_there() {
        return;
    }
    static SAID: [AtomicU64; ASTRAY] = [const { AtomicU64::new(0) }; ASTRAY];
    static OFTEN_SAID: [AtomicU64; OFTEN_LEN] = [const { AtomicU64::new(0) }; OFTEN_LEN];
    let since = |now: u64, said: &AtomicU64| (now - said.swap(now, Relaxed)) as f64 / frames;
    let now: [u64; COUNTS_LEN] = std::array::from_fn(|i| COUNTS[i].load(Relaxed));
    let each: [f64; ASTRAY] = std::array::from_fn(|i| since(now[i], &SAID[i]));
    let often: [f64; OFTEN_LEN] = std::array::from_fn(|i| since(OFTEN.total(i), &OFTEN_SAID[i]));
    let ([read, written], ns) = touched::HEAPS.touches();
    tracing::info!(
        "the heaps the title fills for each image, in the card's own memory, per frame: {:.2} pieces taken there, {:.2} in the \
         title's; announced {:.0} times; {:.1} addresses given; read back by the processor {:.1} times ({:.2} KB); our own \
         writes {:.2}; to be none since the start: the title's own memory read {read} times and written {written} ({:.1} ms), \
         told of there {}, addresses nothing knows {}, pieces taken before the card was done with them {} ({:.1} ms waited)",
        each[THERE],
        each[LEFT],
        often[TOLD],
        often[GIVEN],
        often[READ],
        often[READ_BYTES] / 1e3,
        each[OURS],
        ns as f64 / 1e6,
        now[ASTRAY],
        now[LOST],
        now[EARLY],
        now[EARLY_US] as f64 / 1e3,
    );
    let [masks, bytes, bits] = MASKS.each_ref().map(|count| count.swap(0, Relaxed) as f64 / frames);
    if masks != 0.0 {
        tracing::info!(
            "the heaps the title fills for each image: masks of instances it makes bit by bit, made in the PC's memory and \
             written once in the card, per frame: {masks:.1} ({bytes:.0} bytes, {bits:.0} bits set)"
        );
    }
    let room = LEAST_ROOM.swap(u64::MAX, Relaxed);
    if room != u64::MAX {
        tracing::info!(
            "the heaps the title fills for each image: the heap in the PC's memory where the arguments of the draws it counts \
             itself join their lists had {} KB left at least; arguments left in the card for want of room, since the start: {}",
            room >> 10,
            WITHOUT_ROOM.load(Relaxed)
        );
    }
}

#[cfg(test)]
mod tests;
