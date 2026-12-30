// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod doubts;
pub mod in_card;
pub mod taken_items;

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use super::Event;
use crate::diag::turns::Turns;
use crate::memory::safe_copy::copy_known;
use doubts::{Apart, Doubts, WORD};

const SWITCH: &str = "COROQ_LASTING_CHANGED_PAGES";
const LEAST: usize = 8 << 20;
const MOST: usize = 64 << 20;
const PAGE: usize = 4 << 10;
const AT_ONCE: usize = 16;
const LOOKS: usize = 8;
const MOST_SAID: u64 = 16;
static TURNS: Turns = Turns::of(SWITCH);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    No,
    Changed,
    Checked,
}

type Card = (usize, usize);

struct Known {
    range: (usize, usize),
    card: Card,
    wholes: u32,
    held: Vec<u8>,
    read: Vec<u8>,
    pieces: Vec<(usize, usize)>,
    next_look: usize,
    marks: [Option<u32>; taken_items::TIMES],
    goes: Vec<u64>,
    turned: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Held(usize);

#[derive(Debug, Default, PartialEq, Eq)]
struct Looked {
    pages: u64,
    later: u64,
    otherwise: Vec<(usize, usize)>,
}

static KNOWN: Mutex<Known> = Mutex::new(Known::new());
static DOUBTS: Doubts = Doubts::new();
static LOOKED: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static SUMS: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
const COMPARED: usize = 0;
const WHOLE: usize = 1;
const PIECES: usize = 2;
const BYTES: usize = 3;
const DOUBTED: usize = 4;
const COMPARED_NS: usize = 5;
const COMPARING_NS: usize = 6;
const LEFT_ALONE: usize = 7;
const LEFT_ALONE_NS: usize = 8;

fn asked_in(value: Option<&str>) -> Asked {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off" | "false" | "no") => Asked::No,
        Some("2") => Asked::Checked,
        _ => Asked::Changed,
    }
}

fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = asked_in(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on = asked != Asked::No,
            checked = asked == Asked::Checked,
            "the title's lasting data, announced whole every frame: {} ({SWITCH}=0 sends all of it; 2 also reads some of it \
             back from the card each time; COROQ_TURNS={SWITCH}:32f compares both ways)",
            if asked == Asked::No { "all of it goes up" } else { "only its pages otherwise than what went up go up" }
        );
        asked
    })
}

impl Held {
    pub(super) const NONE: Held = Held(0);

    fn of(held: *mut u8, start: usize) -> Held {
        Held((held as usize).wrapping_sub(start))
    }

    pub(super) fn none(self) -> bool {
        self.0 == 0
    }

    pub(super) fn take(self, src: usize, dst: *mut u8, len: usize) {
        if self.none() {
            return super::take(src, dst, len);
        }
        for at in (0..len).step_by(AT_ONCE * PAGE) {
            let (held, len) = ((src + at).wrapping_add(self.0) as *mut u8, (len - at).min(AT_ONCE * PAGE));
            super::taken(src + at, held, len);
            unsafe { std::ptr::copy_nonoverlapping(held, dst.add(at), len) };
        }
    }
}

fn alike(title: &[u8], held: &[u8]) -> bool {
    let (title, title_end) = title.as_chunks::<8>();
    let (held, held_end) = held.as_chunks::<8>();
    let word = |bytes: &[u8; 8]| u64::from_ne_bytes(*bytes);
    title.iter().zip(held).fold(0, |unlike, (a, b)| unlike | (word(a) ^ word(b))) == 0 && title_end == held_end
}

impl Known {
    const fn new() -> Known {
        Known {
            range: (0, 0),
            card: (0, 0),
            wholes: 0,
            held: Vec::new(),
            read: Vec::new(),
            pieces: Vec::new(),
            next_look: 0,
            marks: [None; taken_items::TIMES],
            goes: Vec::new(),
            turned: 0,
        }
    }

    fn pages(&self) -> usize {
        self.range.1.div_ceil(PAGE) - self.range.0 / PAGE
    }

    fn page(&self, page: usize) -> usize {
        ((self.range.0 / PAGE + page) * PAGE).clamp(self.range.0, self.range.1)
    }

    fn begin(&mut self, doubts: &Doubts, range: (usize, usize), card: Card) -> bool {
        if (self.range, self.card) != (range, card) {
            doubts.put_at(range);
            (self.range, self.card, self.wholes, self.marks) = (range, card, 2, [None; taken_items::TIMES]);
            if self.held.len() != range.1 - range.0 {
                self.held = vec![0; range.1 - range.0];
            }
            self.read.resize(AT_ONCE * PAGE, 0);
        }
        let whole = self.wholes != 0;
        self.wholes = self.wholes.saturating_sub(1);
        whole
    }

    fn compare(&mut self, doubts: &Doubts, whole: bool) -> u64 {
        self.compare_and(doubts, whole, |_, _, _| ())
    }

    fn compare_and(&mut self, doubts: &Doubts, whole: bool, mut otherwise: impl FnMut(usize, &[u8], &[u8])) -> u64 {
        self.pieces.clear();
        let (start, pages) = (self.range.0, self.pages());
        let (mut raised, mut doubted) = (0, 0);
        for first in (0..pages).step_by(AT_ONCE) {
            if first % WORD == 0 {
                raised = doubts.settled(first / WORD);
                doubted += u64::from(raised.count_ones());
            }
            let all = u64::MAX >> (WORD - AT_ONCE);
            let mut unsure = if whole { all } else { raised >> (first % WORD) & all };
            let (from, to) = (self.page(first), self.page(first + AT_ONCE));
            if unsure != all && !copy_known(from as *const u8, self.read.as_mut_ptr(), to - from) {
                unsure = all;
            }
            for page in first..(first + AT_ONCE).min(pages) {
                let (at, end) = (self.page(page), self.page(page + 1));
                let sure = unsure >> (page - first) & 1 == 0;
                let (title, held) = (&self.read[at - from..end - from], &self.held[at - start..end - start]);
                if sure && alike(title, held) {
                    continue;
                }
                if sure {
                    otherwise(at, title, held);
                }
                match self.pieces.last_mut() {
                    Some(last) if last.1 == at => last.1 = end,
                    _ => self.pieces.push((at, end)),
                }
            }
        }
        doubted
    }

    fn send(&mut self, send: impl Fn(usize, usize, Held)) -> u64 {
        let held = Held::of(self.held.as_mut_ptr(), self.range.0);
        self.pieces.iter().for_each(|&(from, to)| send(from, to, held));
        self.pieces.iter().map(|&(from, to)| (to - from) as u64).sum()
    }

    fn look(
        &mut self,
        doubts: &Doubts,
        landed: impl Fn(usize, usize) -> bool,
        card: impl Fn(usize, &mut [u8]),
    ) -> Looked {
        let mut looked = Looked::default();
        for _ in 0..LOOKS.min(self.pages()) {
            let page = self.next_look % self.pages();
            self.next_look = page + 1;
            let (from, to) = (self.page(page), self.page(page + 1));
            let sure = || !doubts.raised(from, to) && landed(from, to);
            if self.wholes != 0 || !sure() {
                looked.later += 1;
                continue;
            }
            card(from, &mut self.read[..to - from]);
            let same = alike(&self.read[..to - from], &self.held[from - self.range.0..to - self.range.0]);
            if !same && sure() {
                looked.otherwise.push((from, to));
            }
            looked.pages += 1;
        }
        looked
    }
}

fn announced_whole(len: usize, event: Event) -> bool {
    (LEAST..=MOST - PAGE).contains(&len) && event == Event::WriteBack
}

pub(crate) fn of_the_data(address: u64, len: u64, event: u64) -> Option<(usize, usize)> {
    let event = if event == Event::WriteBack as u64 { Event::WriteBack } else { return None };
    announced_whole(len as usize, event).then_some((address as usize, len as usize))
}

pub(super) fn sent((at, len): (usize, usize), event: Event, send: impl Fn(usize, usize, Held)) -> bool {
    if !announced_whole(len, event) || asked() == Asked::No {
        return false;
    }
    if !super::holds(at as u64, len as u64) {
        return false;
    }
    let add = |sum: usize, n: u64| _ = SUMS[sum].fetch_add(n, Relaxed);
    let began = Instant::now();
    let took = || began.elapsed().as_nanos() as u64;
    if !TURNS.on() {
        send(at, at + len, Held::NONE);
        add(LEFT_ALONE, 1);
        add(LEFT_ALONE_NS, took());
        return true;
    }
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let (range, card) = ((at, at + len), card());
    if asked() == Asked::Checked && (known.range, known.card) == (range, card) {
        look_back(&mut known);
    }
    let compares = took();
    let whole = known.begin(&DOUBTS, range, card);
    let doubted = taken_items::looked(&mut known, &DOUBTS, whole);
    add(COMPARING_NS, took() - compares);
    let bytes = known.send(send);
    add(PIECES, known.pieces.len() as u64);
    drop(known);
    add(COMPARED, 1);
    add(WHOLE, u64::from(whole));
    add(BYTES, bytes);
    add(DOUBTED, doubted);
    add(COMPARED_NS, took());
    true
}

fn card() -> Card {
    super::FED.get().map_or((0, 0), |shadow| {
        (std::sync::Arc::as_ptr(shadow) as usize, shadow.fed_mapping().map_or(0, |mapped| mapped as usize))
    })
}

fn look_back(known: &mut Known) {
    let (_, mapped) = known.card;
    if mapped == 0 {
        return;
    }
    let (start, _) = super::published();
    let looked = known.look(
        &DOUBTS,
        |from, to| super::direct::copies_landed(from - start, to - start),
        |from, into| unsafe {
            super::frame_pages::read_card(mapped + (from - start), into.as_mut_ptr(), into.len());
        },
    );
    LOOKED[0].fetch_add(looked.pages, Relaxed);
    LOOKED[1].fetch_add(looked.later, Relaxed);
    for (from, to) in looked.otherwise {
        if LOOKED[2].fetch_add(1, Relaxed) < MOST_SAID {
            tracing::warn!(
                "the title's lasting data: the card holds {from:#x}..{to:#x} otherwise than what went up there, and nothing \
                 told of it ({SWITCH}; the first {MOST_SAID} are said)"
            );
        }
    }
}

pub(super) fn sent_apart(from: usize, to: usize) -> Option<Apart<'static>> {
    DOUBTS.sent_apart(from, to)
}

pub(super) fn in_doubt(from: usize, to: usize) {
    DOUBTS.raise(from, to);
}

pub(super) fn line(frames: f64) {
    in_card::line(frames);
    taken_items::line();
    let sums: [u64; 9] = std::array::from_fn(|i| SUMS[i].swap(0, Relaxed));
    if sums[COMPARED] + sums[LEFT_ALONE] == 0 {
        return;
    }
    let each = |sum: usize, of: usize| sums[sum] as f64 / sums[of].max(1) as f64;
    tracing::info!(
        "the title's lasting data, announced {:.2} times a frame: {} times compared with what went up before, {:.1} pieces \
         sent each time ({:.3} MB), {:.1} pages in doubt, all of it {} times, {:.3} ms each time, {:.3} of them to compare; {} \
         times sent whole, {:.3} ms each time ({SWITCH})",
        (sums[COMPARED] + sums[LEFT_ALONE]) as f64 / frames,
        sums[COMPARED],
        each(PIECES, COMPARED),
        each(BYTES, COMPARED) / 1e6,
        each(DOUBTED, COMPARED),
        sums[WHOLE],
        each(COMPARED_NS, COMPARED) / 1e6,
        each(COMPARING_NS, COMPARED) / 1e6,
        sums[LEFT_ALONE],
        each(LEFT_ALONE_NS, LEFT_ALONE) / 1e6,
    );
    if asked() == Asked::Checked {
        let [pages, later, otherwise] = LOOKED.each_ref().map(|n| n.load(Relaxed));
        tracing::info!(
            "the title's lasting data read back from the card since the start: {pages} pages, {later} left for later; to be \
             none: pages otherwise than what went up {otherwise}"
        );
    }
}

#[cfg(test)]
pub(super) mod tests;
