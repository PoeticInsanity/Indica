// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::title_memory::{self, Opened};
use super::{EVENTS, Event, Feed, Outside, REFUSED, card_written, coalesce, count, direct, feed, lasting};
use crate::diag::turns::Turns;
use crate::host::{CopyClass, CopyLent};
use crate::memory::unified::early;
use crate::presentation::middle_image;
use marks::{LINE, Marks};
use watched::Watched;

mod marks;
#[cfg(test)]
pub(crate) mod tests;
mod watched;

pub(super) const SWITCH: &str = "COROQ_HEAP_FETCHED";
const WHERE_NOT_MAPPED: bool = false;
const GRAIN: usize = 64 << 10;
const JOINED_FROM: usize = 1024;

fn asked(value: Option<&str>, mapped: bool) -> bool {
    match value.map(str::trim) {
        Some("all") => true,
        Some("1") => !mapped,
        Some("0") => false,
        _ => !mapped && WHERE_NOT_MAPPED,
    }
}

fn switch() -> Option<String> {
    middle_image::given(SWITCH)
}

pub(super) fn wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    if crate::host::host().is_none() || crate::tape::on() || !asked(switch().as_deref(), false) {
        return false;
    }
    *WANTED.get_or_init(|| {
        let mapped = direct::wanted();
        let wanted = asked(switch().as_deref(), mapped) && !title_memory::wanted() && crate::host::copy_pieces();
        tracing::info!(
            mapped,
            "the title's graphics heap: what the title announces is {} (COROQ_HEAP_FETCHED: 0 by the processor; 1 by the \
             card, where the processor cannot write the card's memory; all, by the card everywhere)",
            if wanted { "to be copied by the card, from where the title wrote it" } else { "copied by the processor" }
        );
        wanted
    })
}

pub(super) struct Source {
    from: Opened,
    start: usize,
    len: usize,
    marks: Marks,
    beside: Mutex<Vec<(usize, usize)>>,
    runs: Mutex<Vec<(usize, usize)>>,
    watched: Option<Watched>,
}

static SOURCE: OnceLock<Option<Source>> = OnceLock::new();
static MARKED: AtomicBool = AtomicBool::new(false);
static MOVED: AtomicBool = AtomicBool::new(false);

fn source() -> Option<&'static Source> {
    SOURCE.get()?.as_ref()
}

pub(super) fn by_the_card() -> bool {
    source().is_some()
}

pub(super) fn opened(start: usize, len: usize) -> Option<&'static Source> {
    let made = SOURCE.get_or_init(|| {
        let len = len.next_multiple_of(GRAIN);
        let from = wanted().then(|| title_memory::opened_for_the_card(start as u64, len as u64)).flatten()?;
        tracing::info!(
            "the title's graphics heap {start:#x}+{len:#x}: opened to the card where the title writes it; an announcement \
             marks its lines of {LINE} bytes, a submission has the card copy the marked ones into its own memory"
        );
        Some(Source {
            from,
            start,
            len,
            marks: Marks::new(len),
            beside: Mutex::new(Vec::new()),
            runs: Mutex::new(Vec::new()),
            watched: watched::of(start, len),
        })
    });
    made.as_ref().filter(|source| source.start == start && len <= source.len)
}

const TALLIES: usize = 16;

#[repr(align(128))]
struct Tally([AtomicU64; 2 * EVENTS]);

static ANNOUNCED: [Tally; TALLIES] = [const { Tally([const { AtomicU64::new(0) }; 2 * EVENTS]) }; TALLIES];

fn announced(event: Event, bytes: usize) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    thread_local! {
        static MINE: &'static Tally = &ANNOUNCED[NEXT.fetch_add(1, Relaxed) % TALLIES];
    }
    MINE.with(|tally| {
        tally.0[2 * event as usize].fetch_add(1, Relaxed);
        tally.0[2 * event as usize + 1].fetch_add(bytes as u64, Relaxed);
    });
}

pub(super) fn told() -> [u64; 2 * EVENTS] {
    std::array::from_fn(|i| ANNOUNCED.iter().map(|tally| tally.0[i].swap(0, Relaxed)).sum())
}

static COUNTS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
const SENDS: usize = 0;
const RANGES: usize = 1;
const BYTES: usize = 2;
const BETWEEN: usize = 3;
const BESIDE: usize = 4;

fn written_over(event: Event) -> bool {
    matches!(event, Event::Material | Event::RecordPool | Event::InstanceLists)
}

pub(super) fn marked((from, to): (usize, usize), event: Event) -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    let Some(source) = source() else { return false };
    if written_over(event) || MOVED.load(Relaxed) || !TURNS.on() {
        return false;
    }
    if let Some(watched) = &source.watched {
        watched.announced(source.start, (from - source.start, to - source.start), event);
    }
    announced(event, source.mark(from, to));
    if !MARKED.load(SeqCst) {
        MARKED.store(true, SeqCst);
    }
    true
}

pub(super) fn queued() -> bool {
    MARKED.load(SeqCst)
}

pub(super) fn being_made(pieces: &[(usize, usize)]) {
    let Some((source, watched)) = source().and_then(|source| Some((source, source.watched.as_ref()?))) else { return };
    let inside = |&&(from, len): &&(usize, usize)| from >= source.start && from + len <= source.start + source.len;
    watched
        .being_made(pieces.iter().filter(inside).map(|(from, len)| (from - source.start, from - source.start + len)));
}

pub(super) fn waiting(from: usize, to: usize) -> bool {
    let Some(source) = source() else { return false };
    let Ok(_no_send) = source.runs.try_lock() else { return true };
    source.marks.any(from, to) || lock(&source.beside).iter().any(|&(a, b)| a < to && from < b)
}

impl Source {
    pub(super) fn mark_whole(&self) {
        self.marks.mark(0, self.len);
        MARKED.store(true, SeqCst);
    }

    fn mark(&self, from: usize, to: usize) -> usize {
        let (first, end) = ((from - self.start) / LINE * LINE, (to - self.start).next_multiple_of(LINE));
        if self.may_be_the_cards(first, end) {
            return self.mark_beside(from, to);
        }
        self.marks.mark(first, end);
        to - from
    }

    fn may_be_the_cards(&self, from: usize, to: usize) -> bool {
        card_written::PUBLISHED.may_hold((self.start + from) as u64, (to - from) as u64)
    }

    fn outside(&self, feed: &Feed, from: usize, to: usize) -> impl Iterator<Item = (usize, usize)> {
        Outside::new(from, to, &feed.cards_own).map(|(a, b)| (a - self.start, b - self.start))
    }

    fn mark_beside(&self, from: usize, to: usize) -> usize {
        let feed = feed();
        let mut beside = lock(&self.beside);
        if beside.len() >= JOINED_FROM && beside.len() == beside.capacity() {
            let joined = card_written::joined(&beside, &[]);
            beside.clear();
            beside.extend(joined);
        }
        let before = beside.len();
        beside.extend(self.outside(&feed, from, to));
        let bytes = beside[before..].iter().map(|(a, b)| b - a).sum();
        if bytes < to - from {
            count(REFUSED, 1);
            count(REFUSED + 1, (to - from - bytes) as u64);
        }
        bytes
    }

    fn take(&self, ranges: &mut Vec<(usize, usize)>) -> [usize; 2] {
        let most = coalesce::gaps() as usize;
        let (mut between, mut late) = (0, Vec::new());
        self.marks.take(|from, to| match ranges.last_mut() {
            _ if self.may_be_the_cards(from, to) => late.push((from, to)),
            Some(last) if from - last.1 <= most && !self.may_be_the_cards(last.1, from) => {
                between += from - last.1;
                last.1 = to;
            }
            _ => ranges.push((from, to)),
        });
        let lines = ranges.len();
        if !late.is_empty() {
            let feed = feed();
            for (from, to) in late {
                ranges.extend(self.outside(&feed, self.start + from, self.start + to));
            }
        }
        ranges.append(&mut lock(&self.beside));
        [between, ranges.len() - lines]
    }

    fn give_back(&self) {
        let mut ranges = Vec::new();
        self.take(&mut ranges);
        ranges.iter().for_each(|&(from, to)| super::owe(self.start + from, self.start + to));
    }
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) struct Fetched {
    source: &'static Source,
    ranges: MutexGuard<'static, Vec<(usize, usize)>>,
    beside: usize,
    flight: Option<watched::Flight>,
}

pub(super) fn taken(number: u64) -> Option<Fetched> {
    let source = source()?;
    if !MARKED.swap(false, SeqCst) {
        return None;
    }
    if MOVED.load(SeqCst) {
        source.give_back();
        return None;
    }
    let mut ranges = lock(&source.runs);
    ranges.clear();
    let [between, beside] = source.take(&mut ranges);
    if ranges.is_empty() {
        return None;
    }
    let flight = source.watched.as_ref().map(|watched| watched.taken(source.start, &ranges, number));
    if direct::in_use() {
        let epoch = {
            let _feed = feed();
            direct::sent(ranges.iter().map(|&(from, to)| (from as u64, (to - from) as u64)), number);
            direct::take_locked()
        };
        direct::wait_written(epoch);
    }
    let bytes: usize = ranges.iter().map(|(from, to)| to - from).sum();
    for (at, n) in [(SENDS, 1), (RANGES, ranges.len()), (BYTES, bytes), (BETWEEN, between), (BESIDE, beside)] {
        COUNTS[at].fetch_add(n as u64, Relaxed);
    }
    Some(Fetched { source, ranges, beside, flight })
}

impl Fetched {
    pub(super) fn not_sent(self) {
        let (lines, beside) = self.ranges.split_at(self.ranges.len() - self.beside);
        lines.iter().for_each(|&(from, to)| self.source.marks.mark(from, to));
        lock(&self.source.beside).extend_from_slice(beside);
        MARKED.store(true, SeqCst);
    }

    pub(super) fn put_in_doubt(&self) {
        let start = self.source.start;
        self.ranges.iter().for_each(|&(from, to)| lasting::in_doubt(start + from, start + to));
    }

    pub(super) fn sent(self, host: &crate::host::Host) {
        if let (Some(watched), Some(flight)) = (&self.source.watched, self.flight) {
            watched.follow(flight, host.copies_sent());
        }
    }

    pub(super) fn copies<'a>(&'a self, to: &'a ID3D12Resource) -> impl Iterator<Item = CopyLent<'a>> {
        let from = &self.source.from.buffer;
        self.ranges.iter().map(move |&(first, end)| {
            let (at, len) = (first as u64, (end - first) as u64);
            CopyLent { class: CopyClass::Heap, to, from, offset: at, at, len }
        })
    }
}

pub(super) fn view_mapped(at: usize, len: usize, section: usize, offset: u64) {
    let Some(source) = source() else { return };
    let (from, to) = (at.max(source.start), (at + len).min(source.start + source.len));
    let shown = (section, offset + from.saturating_sub(at) as u64);
    let opened = (source.from.section, source.from.offset + (from - source.start) as u64);
    let the_same = || early::of(section).is_some_and(|now| Arc::ptr_eq(&now, &source.from.early));
    if from >= to || shown == opened && the_same() || MOVED.swap(true, SeqCst) {
        return;
    }
    tracing::warn!(
        "the title's graphics heap: the title maps other memory at {at:#x}+{len:#x}; what it announces is copied by the \
         processor from now on"
    );
    source.give_back();
}

pub(super) fn line(frames: f64, told: &[u64; 2 * EVENTS]) {
    let counts = COUNTS.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames);
    if source().is_none() {
        return;
    }
    if source().is_some_and(|source| source.watched.is_some()) {
        watched::line(frames);
    }
    let of = |at: usize| told.iter().skip(at).step_by(2).sum::<u64>() as f64 / frames;
    tracing::info!(
        "the title's graphics heap copied by the card from where the title wrote it (COROQ_HEAP_FETCHED) per frame: {:.0} \
         announcements ({:.2} MB) only marked; {:.1} submissions, {:.0} copies ({:.2} MB), {:.3} MB of it between \
         announcements, {:.1} copies cut where the card writes",
        of(0),
        of(1) / 1e6,
        counts[SENDS],
        counts[RANGES],
        counts[BYTES] / 1e6,
        counts[BETWEEN] / 1e6,
        counts[BESIDE],
    );
    let [looked_at, waits, us, given_up] = crate::host::fences_after_copies();
    tracing::info!(
        "the title's fences behind the card's copies of its graphics heap (COROQ_FENCES_AFTER_COPIES) over {frames:.0} \
         frames: the copies looked at {looked_at} times before a fence was written, not over {waits} times (0 expected), \
         waited for {:.3} ms in all, given up {given_up} times",
        us as f64 / 1e3,
    );
}
