// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::time::{Duration, Instant};

use super::super::Hook;
use super::super::methods::{EXECUTE, EXECUTE_X, PLACED_VIEW};
use super::super::pack::Kind;
use super::super::pages::{self, PAGE};
use super::Player;
use super::memory::{self, Heap, Own, Pages, Part, Patches};
use super::steps::{Do, Program, Seen, Step};
use crate::device::object::{DEVICE, QUEUE};
use crate::memory::fed_heap;
use crate::submission::descriptor::recorded::{own_bytes, own_bytes_once_given_back, texture_shown};

const LINE: usize = 64;
const LINES: usize = PAGE / LINE;
const AT_THE_END: u32 = u32::MAX;

struct Turn {
    step: u32,
    at: usize,
    was: Vec<u8>,
    now: Vec<u8>,
}

impl Turn {
    fn is_whole(&self) -> bool {
        self.was.is_empty()
    }

    fn shown(&self) {
        if self.is_whole() {
            return memory::put(self.at, &self.now);
        }
        for (n, (was, now)) in self.was.iter().zip(&self.now).enumerate() {
            if was != now {
                unsafe { ((self.at + n) as *mut u8).write(*now) };
                crate::memory::fed_heap::frame_pages::written_again(self.at + n, std::slice::from_ref(now));
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Turns {
    coming: Vec<Turn>,
    rests: Vec<u32>,
    taken: Duration,
}

impl Turns {
    pub(super) fn size(&self) -> [usize; 3] {
        [self.coming.len(), self.coming.iter().map(|turn| turn.now.len()).sum(), self.rests.len()]
    }

    pub(super) fn taken(&self) -> Duration {
        self.taken
    }

    pub(super) fn took(&mut self, more: Duration) {
        self.taken += more;
    }

    pub(super) fn before(&mut self, step: usize) {
        let due = |next: Option<u32>| next.is_some_and(|next| next as usize <= step);
        let rest = due(self.rests.last().copied());
        if !rest && !due(self.coming.last().map(|turn| turn.step)) {
            return;
        }
        let began = Instant::now();
        if rest {
            while self.rests.pop_if(|rest| *rest as usize <= step).is_some() {}
            crate::host::idle();
        }
        while let Some(turn) = self.coming.pop_if(|turn| turn.step as usize <= step) {
            turn.shown();
        }
        self.taken += began.elapsed();
    }

    pub(super) fn at_the_end(&mut self) {
        self.before(AT_THE_END as usize);
    }
}

struct Readers<'a> {
    program: &'a Program,
    start: usize,
    by_thread: HashMap<u16, Vec<usize>>,
    sends: Vec<usize>,
}

fn sent_up_at_once(hook: Hook) -> bool {
    matches!(hook, Hook::HeapWritten | Hook::ObjectWritten | Hook::TakenWritten)
}

fn announced(step: &Step) -> Option<(usize, usize)> {
    let [first, second, third, ..] = step.words.map(|word| word as usize);
    match step.what {
        Do::Hook(Hook::HeapWritten) => Some((first, second)),
        Do::Hook(Hook::Final) => Some((second, third.saturating_sub(second))),
        _ => None,
    }
}

fn given_back(step: &Step) -> Option<(usize, usize)> {
    announced(step).filter(|_| matches!(step.what, Do::Hook(Hook::HeapWritten)) && fed_heap::recorded::gives_back(step.words[2]))
}

fn read_from_now_on(step: &Step) -> Option<(usize, usize)> {
    let [_, resource, desc, ..] = step.words;
    match step.what {
        Do::Call(method) if (method.table, method.slot) == (DEVICE, PLACED_VIEW) => texture_shown(resource as *const _, desc as *const _),
        _ => None,
    }
}

impl<'a> Readers<'a> {
    fn new(program: &'a Program, window: Range<usize>) -> Readers<'a> {
        let mut readers = Readers { program, start: window.start, by_thread: HashMap::new(), sends: Vec::new() };
        for n in window {
            let step = &program.steps[n];
            match step.what {
                Do::Hook(hook) if !sent_up_at_once(hook) && hook != Hook::Final => continue,
                Do::Call(method) if method.table == QUEUE && matches!(method.slot, EXECUTE | EXECUTE_X) => readers.sends.push(n),
                _ => {}
            }
            readers.by_thread.entry(step.thread).or_default().push(n);
        }
        readers
    }

    fn known(&self, seen: &Seen) -> bool {
        self.by_thread.contains_key(&seen.thread)
    }

    fn of(&self, seen: &Seen) -> Option<usize> {
        let steps = self.by_thread.get(&seen.thread).unwrap_or(&self.sends);
        let before = steps.partition_point(|&n| self.program.steps[n].order <= seen.order);
        steps[..before].last().copied()
    }

    fn own_in(&self, seen: &Seen) -> Own {
        let whole = |(at, len): (usize, usize)| at <= seen.at && seen.at + seen.bytes.len() <= at + len;
        match self.of(seen).and_then(|step| given_back(&self.program.steps[step])) {
            Some(back) if whole(back) => own_bytes_once_given_back,
            _ => own_bytes,
        }
    }

    fn sent_from(&self, step: usize) -> Option<usize> {
        self.sends.get(self.sends.partition_point(|&sent| sent < step)).copied()
    }

    fn sends_up(&self, step: usize) -> bool {
        matches!(self.program.steps[step].what, Do::Hook(hook) if sent_up_at_once(hook))
    }
}

enum Event<'a> {
    Announced { by: Seen, len: usize, once: bool, told: Vec<(usize, Vec<u8>)> },
    Landed(Vec<(usize, &'a [u8])>),
    Read(&'a Seen),
}

fn but_what_is_shown_already(events: &mut Vec<(u64, Event)>) {
    let mut touched: BTreeMap<usize, usize> = BTreeMap::new();
    let mut shown: HashMap<(usize, usize), usize> = HashMap::new();
    let mut now = 0;
    events.retain(|(_, event)| {
        now += 1;
        let mut touch = |at: usize, len: usize| parts(at, len).for_each(|(page, _)| _ = touched.insert(page, now));
        match event {
            Event::Read(seen) => touch(seen.at, seen.bytes.len()),
            Event::Landed(runs) => runs.iter().for_each(|(at, bytes)| touch(*at, bytes.len())),
            Event::Announced { by, len, once: true, .. } => touch(by.at, *len),
            Event::Announced { by, len, once: false, .. } => {
                let pages = by.at / PAGE * PAGE..by.at.saturating_add(*len);
                let before = shown.insert((by.at, *len), now);
                return !before.is_some_and(|before| touched.range(pages).all(|(_, &touched)| touched < before));
            }
        }
        true
    });
}

fn events<'a>(program: &'a Program, window: Range<usize>, seen: &'a [Seen]) -> Vec<(u64, Event<'a>)> {
    let readers = Readers::new(program, window.clone());
    let landed = program.landings(window.clone()).map(|(order, runs)| (order, Event::Landed(runs.collect())));
    let told = program.steps[window].iter().filter_map(|step| {
        let once = announced(step);
        let (at, len) = once.or_else(|| read_from_now_on(step))?;
        let by = Seen { order: step.order, thread: step.thread, at, landing: false, bytes: Vec::new() };
        Some((step.order, Event::Announced { by, len, once: once.is_some(), told: Vec::new() }))
    });
    let mut events: Vec<_> = landed.chain(told).chain(seen.iter().map(|seen| (seen.order, Event::Read(seen)))).collect();
    events.sort_by_key(|event| event.0);
    but_what_is_shown_already(&mut events);
    let mut to_come = Patches::default();
    for (_, event) in events.iter_mut().rev() {
        match event {
            Event::Read(seen) => {
                let (from, to) = (seen.at, seen.at + seen.bytes.len());
                let told = readers.of(seen).and_then(|step| announced(&program.steps[step]));
                let [first, end] = told.map_or([from; 2], |(at, len)| [at, at.saturating_add(len)].map(|at| at.clamp(from, to)));
                to_come.put(from, &seen.bytes[..first - from]);
                to_come.put(end, &seen.bytes[end - from..]);
                to_come.taken(first, end - first);
            }
            Event::Landed(runs) => {
                for (at, bytes) in runs {
                    to_come.taken(*at, bytes.len());
                }
            }
            Event::Announced { by, len, once, told } => {
                *told = to_come.taken(by.at, *len);
                if !*once {
                    told.iter().for_each(|(at, bytes)| to_come.put(*at, bytes));
                }
            }
        }
    }
    events
}

pub(super) type Lines = HashMap<usize, u64>;

struct Page {
    first: [u8; PAGE],
    now: [u8; PAGE],
    free: [u32; LINES],
    read: [u32; LINES],
    used: u64,
    landed: u64,
    by_the_card: bool,
}

fn parts(at: usize, len: usize) -> impl Iterator<Item = (usize, Range<usize>)> {
    let end = at + len;
    (at / PAGE..end.div_ceil(PAGE)).map(move |page| (page * PAGE, at.max(page * PAGE)..end.min((page + 1) * PAGE)))
}

fn lines(from: usize, to: usize) -> impl Iterator<Item = (usize, Range<usize>)> {
    (from / LINE..to.div_ceil(LINE)).map(move |line| (line, from.max(line * LINE)..to.min((line + 1) * LINE)))
}

fn mask(from: usize, to: usize) -> u64 {
    lines(from, to).fold(0, |mask, (line, _)| mask | 1 << line)
}

struct Followed {
    start: u32,
    used: Option<Lines>,
    pages: HashMap<usize, Option<Box<Page>>>,
}

impl Followed {
    fn at(&mut self, by_the_card: &Patches, at: usize) -> Option<&mut Page> {
        let Followed { start, used, pages } = self;
        let read = || {
            let mut first = [0; PAGE];
            pages::read(at, &mut first).then(|| {
                by_the_card.over(at, &mut first);
                let used = used.as_ref().map_or(u64::MAX, |used| used.get(&at).copied().unwrap_or_default());
                let from = [*start; LINES];
                Box::new(Page { first, now: first, free: from, read: from, used, landed: 0, by_the_card: false })
            })
        };
        pages.entry(at).or_insert_with(read).as_deref_mut()
    }
}

pub(super) struct Story<'a> {
    readers: Readers<'a>,
    by_the_card: &'a mut Patches,
    followed: Followed,
    landed: BTreeSet<usize>,
    turns: Vec<Turn>,
    rests: Vec<u32>,
    rested: u32,
}

fn shown(parts: Vec<Part>, at: usize, bytes: &[u8]) -> impl Iterator<Item = (Part, &[u8])> {
    parts.into_iter().map(move |part| (part, &bytes[part.from - at..part.to - at]))
}

fn turned(turns: &mut Vec<Turn>, by_the_card: &mut Patches, step: u32, at: usize, was: &mut [u8], now: &[u8], whole: bool) {
    let before: &[u8] = if whole { &[] } else { was };
    if whole {
        by_the_card.taken(at, now.len());
    } else {
        by_the_card.forget(at, was, now);
    }
    match turns.last_mut().filter(|last| last.step == step && last.at + last.now.len() == at && last.is_whole() == whole) {
        Some(last) => {
            last.was.extend_from_slice(before);
            last.now.extend_from_slice(now);
        }
        None => turns.push(Turn { step, at, was: before.to_vec(), now: now.to_vec() }),
    }
    was.copy_from_slice(now);
}

impl<'a> Story<'a> {
    pub(super) fn new(
        program: &'a Program,
        window: Range<usize>,
        used: Option<Lines>,
        by_the_card: &'a mut Patches,
    ) -> Story<'a> {
        let start = window.start as u32;
        Story {
            readers: Readers::new(program, window),
            by_the_card,
            followed: Followed { start, used, pages: HashMap::new() },
            landed: BTreeSet::new(),
            turns: Vec::new(),
            rests: Vec::new(),
            rested: start,
        }
    }

    fn rested(&mut self, step: u32) {
        self.rests.push(step);
        self.rested = step;
        for at in std::mem::take(&mut self.landed) {
            if let Some(page) = self.followed.at(self.by_the_card, at) {
                (0..LINES).filter(|line| page.landed >> line & 1 != 0).for_each(|line| page.free[line] = step);
                page.landed = 0;
            }
        }
    }

    fn landed_in(&mut self, at: usize, len: usize) -> bool {
        let Story { by_the_card, followed, landed, .. } = self;
        !landed.is_empty()
            && parts(at, len).filter(|(base, _)| landed.contains(base)).any(|(base, part)| {
                followed.at(by_the_card, base).is_some_and(|page| page.landed & mask(part.start - base, part.end - base) != 0)
            })
    }

    fn overwrites_what_is_used(&mut self, by: u32, at: usize, bytes: &[u8]) -> bool {
        let Story { readers, by_the_card, followed, rested, .. } = self;
        let sent_since = |read: u32| readers.sent_from(read.saturating_sub(1).max(*rested) as usize).is_some_and(|sent| sent < by as usize);
        parts(at, bytes.len()).any(|(base, part)| {
            let Some(page) = followed.at(by_the_card, base) else { return false };
            lines(part.start - base, part.end - base).any(|(line, inside)| {
                let wanted = &bytes[base + inside.start - at..base + inside.end - at];
                page.used >> line & 1 != 0 && sent_since(page.read[line]) && page.now[inside] != *wanted
            })
        })
    }

    fn followed(&mut self, events: Vec<(u64, Event)>, all_but: impl Fn(Own, usize, &[u8]) -> Vec<Part>) -> Vec<Option<usize>> {
        let mut readers = Vec::new();
        for (_, event) in events {
            match event {
                Event::Announced { by, told, .. } => {
                    let told = told.iter().flat_map(|(at, bytes)| shown(all_but(own_bytes, *at, bytes), *at, bytes));
                    self.read(&by, &told.collect::<Vec<_>>());
                }
                Event::Landed(runs) => {
                    for (at, bytes) in runs {
                        shown(all_but(own_bytes, at, bytes), at, bytes).for_each(|(part, bytes)| self.landed(part.from, bytes));
                    }
                }
                Event::Read(seen) => {
                    let parts = all_but(self.readers.own_in(seen), seen.at, &seen.bytes);
                    self.read(seen, &shown(parts, seen.at, &seen.bytes).collect::<Vec<_>>());
                    readers.push(self.readers.of(seen));
                }
            }
        }
        readers
    }

    fn read(&mut self, seen: &Seen, shown: &[(Part, &[u8])]) {
        let of = self.readers.of(seen);
        let by = of.unwrap_or(self.readers.start);
        let until = self.readers.sent_from(by).map_or(AT_THE_END, |sent| sent as u32 + 1);
        let (known, sent_up) = (self.readers.known(seen), of.is_some_and(|step| self.readers.sends_up(step)));
        let (by, kept) = (by as u32, of.map_or(by, |step| step + 1) as u32);
        let rests = |story: &mut Story, at: usize, bytes: &[u8]| {
            story.landed_in(at, bytes.len()) || sent_up && story.overwrites_what_is_used(by, at, bytes)
        };
        if !seen.landing && shown.iter().any(|(part, bytes)| rests(self, part.from, bytes)) {
            self.rested(by);
        }
        for &(Part { from: at, in_a_heap, .. }, bytes) in shown {
            for (base, part) in parts(at, bytes.len()) {
                let Some(page) = self.followed.at(self.by_the_card, base) else { continue };
                page.used |= mask(part.start - base, part.end - base);
                for (line, inside) in lines(part.start - base, part.end - base) {
                    let wanted = &bytes[base + inside.start - at..base + inside.end - at];
                    let (free, read) = (&mut page.free[line], &mut page.read[line]);
                    let held = &mut page.now[inside.clone()];
                    let whole = in_a_heap && *read <= by && page.landed >> line & 1 == 0;
                    if whole || held != wanted {
                        let step = if known || in_a_heap { by } else { by.min(*free) }.max(*read);
                        turned(&mut self.turns, self.by_the_card, step, base + inside.start, held, wanted, whole);
                        (*free, *read) = (0, step);
                    }
                }
            }
        }
        for (base, part) in shown.iter().flat_map(|(part, bytes)| parts(part.from, bytes.len())) {
            let Some(page) = self.followed.at(self.by_the_card, base) else { continue };
            for (line, _) in lines(part.start - base, part.end - base) {
                (page.free[line], page.read[line]) = (page.free[line].max(until), page.read[line].max(kept));
            }
        }
    }

    fn landed(&mut self, at: usize, bytes: &[u8]) {
        for (base, part) in parts(at, bytes.len()) {
            let Some(page) = self.followed.at(self.by_the_card, base) else { continue };
            let (inside, run) = (part.start - base..part.end - base, &bytes[part.start - at..part.end - at]);
            page.now[inside.clone()].copy_from_slice(run);
            page.landed |= mask(inside.start, inside.end);
            lines(inside.start, inside.end).for_each(|(line, _)| page.free[line] = AT_THE_END);
            page.by_the_card = true;
            self.landed.insert(base);
            self.by_the_card.put(part.start, run);
        }
    }

    pub(super) fn holds(&self, at: usize) -> bool {
        self.followed.pages.contains_key(&at) || self.by_the_card.holds(at)
    }

    pub(super) fn ended(self, changed: &Pages, heaps: &[Heap]) -> Told {
        let Story { by_the_card, mut followed, mut turns, mut rests, .. } = self;
        for &at in changed.keys() {
            followed.at(by_the_card, at);
        }
        let (mut unchanged, mut touched) = (Pages::new(), BTreeSet::new());
        for (&at, page) in followed.pages.iter_mut().filter_map(|(at, page)| Some((at, page.as_deref_mut()?))) {
            let end = changed.get(&at).map_or(&page.first[..], |page| page);
            if page.by_the_card {
                touched.insert(at);
                if !changed.contains_key(&at) {
                    unchanged.insert(at, page.first.to_vec());
                }
            }
            for Part { from, to, in_a_heap } in memory::of_the_title(heaps, at, end) {
                for (line, inside) in lines(from - at, to - at) {
                    let held = &mut page.now[inside.clone()];
                    let landed = page.landed >> line & 1 != 0;
                    let whole = in_a_heap && !landed;
                    if whole || *held != end[inside.clone()] {
                        let step = if landed || in_a_heap { AT_THE_END } else { page.free[line].max(page.read[line]) };
                        turned(&mut turns, by_the_card, step, at + inside.start, held, &end[inside], whole);
                    }
                }
            }
        }
        touched.extend(turns.iter().flat_map(|turn| parts(turn.at, turn.now.len()).map(|(page, _)| page)));
        turns.sort_by_key(|turn| turn.step);
        turns.reverse();
        rests.sort_unstable_by_key(|&step| std::cmp::Reverse(step));
        rests.dedup();
        Told { turns: Turns { coming: turns, rests, taken: Duration::ZERO }, unchanged, touched }
    }
}

pub(super) struct Told {
    pub(super) turns: Turns,
    pub(super) unchanged: Pages,
    pub(super) touched: BTreeSet<usize>,
}

fn sent_up(program: &Program, window: Range<usize>, seen: &[Seen], places: impl Fn(usize, usize) -> Vec<(usize, usize)>) -> Lines {
    let readers = Readers::new(program, window.clone());
    let told = window.filter(|&step| readers.sends_up(step)).filter_map(|step| announced(&program.steps[step]));
    let read = seen.iter().filter(|seen| !seen.landing && readers.of(seen).is_some_and(|step| readers.sends_up(step)));
    let mut lines = Lines::new();
    for (from, to) in told.chain(read.map(|seen| (seen.at, seen.bytes.len()))).flat_map(|(at, len)| places(at, len)) {
        for (base, part) in parts(from, to - from) {
            *lines.entry(base).or_default() |= mask(part.start - base, part.end - base);
        }
    }
    lines
}

impl Player {
    pub(super) fn memory_told(&mut self, frame: u64) -> anyhow::Result<memory::Written> {
        let n = frame as usize;
        let (window, last) = (self.windows[n - 1].clone(), self.windows.len().min(n + 1));
        let reads = |from: usize, to: usize| &self.program.seen[self.program.seen_at(self.orders[from])..self.program.seen_at(self.orders[to])];
        let heaps = &self.heaps;
        let places = |at: usize, len: usize| -> Vec<(usize, usize)> {
            let end = at.saturating_add(len);
            let first = self.ranges.partition_point(|range| range.1 <= at);
            let ranges = self.ranges[first..].iter().take_while(|range| range.0 < end);
            ranges.map(|range| (range.0.max(at), range.1.min(end))).collect()
        };
        let all_but = |own: Own, at: usize, bytes: &[u8]| -> Vec<Part> {
            let places = places(at, bytes.len()).into_iter();
            places.flat_map(|(from, to)| memory::all_but(own, heaps, from, &bytes[from - at..to - at])).collect()
        };
        let used = (n > 1).then(|| sent_up(&self.program, self.windows[n - 2].clone(), reads(n - 2, n - 1), places));
        let mut events = events(&self.program, window.start..self.windows[last - 1].end, reads(n - 1, last));
        events.truncate(events.partition_point(|event| event.0 <= self.orders[n]));
        let mut story = Story::new(&self.program, window, used, &mut self.by_the_card);
        let readers = story.followed(events, all_but);
        let in_a_heap = |at: usize| heaps.iter().any(|heap| heap.meets(at, PAGE));
        let written = memory::written(&self.reader, Kind::Changed, frame, |at| in_a_heap(at) || story.holds(at))?;
        let told = story.ended(&written.held, heaps);
        (self.turns, self.landed, self.readers) = (told.turns, told.unchanged, readers);
        self.touched.extend(told.touched);
        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::descriptor::recorded::slot_of_a_view;

    const THREAD: u16 = 3;
    const NO_STEP: u16 = 8;
    const HEAP: u16 = Hook::HeapWritten as u16;
    const SENT: u16 = (QUEUE << 8 | EXECUTE) as u16;
    const VIEW: u16 = (DEVICE << 8 | PLACED_VIEW) as u16;

    fn announcing(steps: &[(u64, u16, [u64; 4])]) -> Program {
        use super::super::super::event::Event;
        let event = |&(order, id, words): &(u64, u16, [u64; 4])| Event {
            order,
            thread: THREAD,
            id,
            answer: 0,
            words: words.to_vec(),
            blobs: Vec::new(),
        };
        let program = Program::new(steps.iter().map(event).collect(), 5);
        assert_eq!(program.steps.len(), steps.len());
        program
    }

    fn program(steps: &[(u64, u16)]) -> Program {
        announcing(&steps.iter().map(|&(order, id)| (order, id, [0; 4])).collect::<Vec<_>>())
    }

    fn seen(order: u64, thread: u16, at: usize, bytes: &[u8]) -> Seen {
        Seen { order, thread, at, landing: false, bytes: bytes.to_vec() }
    }

    fn two_pages(value: u8) -> (Vec<u8>, usize) {
        let mut memory = vec![value; 3 * PAGE];
        let at = (memory.as_mut_ptr() as usize).next_multiple_of(PAGE);
        (memory, at)
    }

    fn now(at: usize, len: usize) -> Vec<u8> {
        unsafe { std::slice::from_raw_parts(at as *const u8, len) }.to_vec()
    }

    fn now_as(lines: &[(usize, u8)]) -> Vec<u8> {
        let mut page = vec![0; PAGE];
        lines.iter().for_each(|&(at, value)| page[at..at + 64].fill(value));
        page
    }

    fn in_no_heap(own: Own, at: usize, bytes: &[u8]) -> Vec<Part> {
        memory::all_but(own, &[], at, bytes)
    }

    fn told_in(heaps: &[Heap], story: &mut Story, reads: &[Seen]) {
        let events = reads.iter().map(|seen| (seen.order, Event::Read(seen))).collect();
        story.followed(events, |own, at, bytes| memory::all_but(own, heaps, at, bytes));
    }

    fn told(story: &mut Story, reads: &[Seen]) {
        told_in(&[], story, reads);
    }

    #[test]
    fn memory_used_twice_in_a_frame_shows_each_of_its_contents_in_turn() {
        let program = program(&[(10, HEAP), (20, SENT), (30, HEAP), (40, SENT), (50, HEAP), (60, SENT)]);
        let (memory, at) = two_pages(0);
        let mut by_the_card = Patches::default();
        let mut story = Story::new(&program, 0..6, None, &mut by_the_card);
        told(
            &mut story,
            &[
                seen(11, THREAD, at, &[1; 256]),
                seen(12, THREAD, at + 1024, &[4; 256]),
                seen(21, THREAD, at + 64, &[1; 64]),
                seen(25, NO_STEP, at, &[1; 64]),
                seen(31, THREAD, at, &[2; 256]),
                seen(61, THREAD, at, &[9; 256]),
                seen(65, NO_STEP, at + 512, &[6; 64]),
                seen(66, NO_STEP, at + 1024, &[5; 64]),
            ],
        );
        assert!(story.holds(at) && !story.holds(at + PAGE));
        let mut end = vec![0; PAGE];
        end[..256].fill(7);
        end[512..576].fill(6);
        end[1024..1280].fill(5);
        let mut told = story.ended(&Pages::from([(at, end)]), &[]);
        assert!(told.unchanged.is_empty() && told.touched == BTreeSet::from([at]));
        for (step, first, second) in [(0, 1, 4), (1, 1, 4), (2, 2, 5), (3, 2, 5), (4, 2, 5), (5, 9, 5)] {
            told.turns.before(step);
            assert_eq!((now(at, 256), now(at + 1024, 256)), (vec![first; 256], vec![second; 256]), "before step {step}");
            assert_eq!(now(at + 512, 64), [6; 64], "a reader of its own thread may come before the send it follows");
        }
        told.turns.at_the_end();
        assert_eq!((now(at, 256), now(at + 1024, 256)), (vec![7; 256], vec![5; 256]));
        assert_eq!(told.turns.size(), [0; 3]);
        drop(memory);
    }

    #[test]
    fn what_is_read_in_a_heap_is_put_whatever_was_there_and_its_slots_are_left() {
        let program = program(&[(10, HEAP), (20, SENT), (30, HEAP), (40, SENT)]);
        let (memory, at) = two_pages(0);
        let heaps = [Heap { start: at, end: at + PAGE, step: 32, live: 0 }];
        let mut by_the_card = Patches::default();
        let mut story = Story::new(&program, 0..4, Some(Lines::new()), &mut by_the_card);
        let (mut read, of_the_title) = ([1; 128], [0..32, 76..96, 108..128]);
        read[32..64].copy_from_slice(&slot_of_a_view(7));
        [64, 96].into_iter().for_each(|slot| read[slot..slot + 12].copy_from_slice(&slot_of_a_view(8)[..12]));
        told_in(&heaps, &mut story, &[11, 12, 31].map(|order| seen(order, THREAD, at, &read)));
        let end = vec![2; PAGE];
        let mut told = story.ended(&Pages::from([(at, end.clone())]), &heaps);
        assert_eq!(told.turns.size(), [7, 2 * 72 + PAGE, 0], "once for the two reads of a step");
        for (step, there) in [(0, 9), (1, 8), (2, 7), (3, 6)] {
            let of_the_calls = [there; 128];
            memory::put(at, &of_the_calls);
            told.turns.before(step);
            let mut wanted = of_the_calls;
            if step % 2 == 0 {
                of_the_title.iter().for_each(|part| wanted[part.clone()].fill(1));
            }
            assert_eq!(now(at, 128), wanted, "before step {step}, all that one read shows of a line at once");
        }
        told.turns.at_the_end();
        assert_eq!(now(at, PAGE), end);
        drop(memory);
    }

    #[test]
    fn a_page_given_back_is_put_whole_with_what_was_written_over_its_names() {
        const GIVEN_BACK: u64 = 2;
        const KICKED: u64 = 3;
        let (memory, at) = two_pages(0);
        let heaps = [Heap { start: at, end: at + PAGE, step: 32, live: 0 }];
        let mut read = [1; 128];
        [(0, 32), (32, 32), (64, 4), (96, 4)].into_iter().for_each(|(slot, len)| read[slot..slot + len].copy_from_slice(&slot_of_a_view(7)[..len]));
        for (event, len, names) in [(KICKED, 128, [9; 12]), (GIVEN_BACK, 64, [9; 12]), (GIVEN_BACK, 128, [1; 12])] {
            let program = announcing(&[(10, HEAP, [at as u64, len, event, 0]), (20, SENT, [0; 4])]);
            let mut by_the_card = Patches::default();
            let mut story = Story::new(&program, 0..2, Some(Lines::new()), &mut by_the_card);
            told_in(&heaps, &mut story, &[seen(11, THREAD, at, &read)]);
            let mut told = story.ended(&Pages::new(), &heaps);
            memory::put(at, &[9; 128]);
            told.turns.before(0);
            let there = now(at, 128);
            assert_eq!([&there[68..76], &there[100..108]], [&names[4..]; 2], "event {event} of {len} bytes");
            assert_eq!([&there[76..96], &there[108..128]], [&[1; 20]; 2]);
            assert_eq!(there[..64] == read[..64], names[0] == 1);
        }
        drop(memory);
    }

    #[test]
    fn a_reader_without_a_step_keeps_nothing_from_the_first_step() {
        let program = program(&[(10, HEAP), (20, SENT)]);
        let (memory, at) = two_pages(0);
        let mut by_the_card = Patches::default();
        let mut story = Story::new(&program, 0..2, Some(Lines::new()), &mut by_the_card);
        told(&mut story, &[seen(5, NO_STEP, at, &[0; 64]), seen(11, THREAD, at, &[1; 64])]);
        let mut end = vec![0; PAGE];
        end[..64].fill(1);
        let mut told = story.ended(&Pages::from([(at, end)]), &[]);
        assert_eq!(told.turns.size(), [1, 64, 0]);
        told.turns.before(0);
        assert_eq!(now(at, 64), [1; 64]);
        drop(memory);
    }

    #[test]
    fn memory_announced_again_waits_for_the_card_that_reads_it() {
        const OF_BEFORE: usize = 256;
        const NOT_USED: usize = 512;
        let program = program(&[(10, HEAP), (20, SENT), (30, HEAP), (40, HEAP), (50, SENT), (60, HEAP), (70, SENT)]);
        let (memory, at) = two_pages(0);
        let used = Lines::from([(at, mask(OF_BEFORE, OF_BEFORE + 64))]);
        let reads = [
            seen(11, THREAD, at, &[1; 64]),
            seen(31, THREAD, at + NOT_USED, &[1; 64]),
            seen(41, THREAD, at + OF_BEFORE, &[1; 64]),
            seen(42, THREAD, at, &[1; 64]),
            seen(61, THREAD, at, &[2; 64]),
        ];
        let rests = |used: Option<Lines>| {
            let mut by_the_card = Patches::default();
            let mut story = Story::new(&program, 0..7, used, &mut by_the_card);
            told(&mut story, &reads);
            story.ended(&Pages::new(), &[]).turns.rests
        };
        assert_eq!(rests(Some(used)), [5, 3], "once a send has used it, not before");
        assert_eq!(rests(None), [5, 2], "what the frame before announced is not known");
        assert_eq!(rests(Some(Lines::new())), [5]);
        drop(memory);
    }

    #[test]
    fn what_is_read_when_it_is_sent_is_there_as_soon_as_it_is_announced() {
        let (memory, at) = two_pages(0);
        let told = |order: u64, at: usize, len: u64| (order, HEAP, [at as u64, len, 0, 0]);
        let sent = |order: u64| (order, SENT, [0; 4]);
        let program = announcing(&[
            told(10, at, 64),
            told(12, at, 128),
            sent(20),
            told(30, at, 256),
            sent(40),
            told(50, at, 64),
            told(55, at + 1024, 64),
            told(60, at + PAGE, 64),
            sent(70),
        ]);
        let reads = [
            seen(21, NO_STEP, at, &[1; 128]),
            seen(41, THREAD, at, &[2; 64]),
            seen(61, THREAD, at + PAGE, &[4; 64]),
            seen(62, THREAD, at + 1024, &[8; 64]),
            seen(71, NO_STEP, at, &[3; 64]),
        ];
        let mut events = events(&program, 0..9, &reads);
        let told: Vec<_> = events.iter().filter_map(|(_, event)| if let Event::Announced { told, .. } = event { Some(told.clone()) } else { None }).collect();
        let runs = |at: usize, value: u8, len: usize| vec![(at, vec![value; len])];
        assert_eq!(told, [vec![], runs(at, 1, 128), runs(at, 2, 64), runs(at, 3, 64), runs(at + 1024, 8, 64), vec![]]);
        events.truncate(events.partition_point(|event| event.0 <= 62));
        let mut by_the_card = Patches::default();
        let mut story = Story::new(&program, 0..8, Some(Lines::new()), &mut by_the_card);
        let readers = story.followed(events, in_no_heap);
        assert_eq!(readers, [Some(2), Some(4), Some(7), Some(7)]);
        let end = Pages::from([(at, now_as(&[(0, 3), (64, 1), (1024, 8)])), (at + PAGE, now_as(&[(0, 4)]))]);
        let mut told = story.ended(&end, &[]);
        assert_eq!(told.turns.rests, [5, 3], "the card may still read what a send named");
        for (step, first, second, third) in
            [(0, 0, 0, 0), (1, 1, 1, 0), (2, 1, 1, 0), (3, 2, 1, 0), (4, 2, 1, 0), (5, 3, 1, 0), (6, 3, 1, 8), (7, 3, 1, 8)]
        {
            told.turns.before(step);
            let held = [0, 64, 1024].map(|offset| now(at + offset, 64));
            assert_eq!(held, [first, second, third].map(|value| vec![value; 64]), "before step {step}");
        }
        assert_eq!(now(at + PAGE, 64), [4; 64]);
        drop(memory);
    }

    #[test]
    fn what_a_texture_shows_is_there_as_soon_as_a_view_of_it_is_made() {
        static TEXTURE: [u32; 14] = [3, 0, 0, 0, 64, 0, 64, 0x10001, 28, 1, 0, 1, 0, 0];
        let (memory, at) = two_pages(0);
        let mut view = [0u32; 16];
        [view[10], view[11]] = [at as u32, (at >> 32) as u32];
        let shown = |order: u64| (order, VIEW, [0, TEXTURE.as_ptr() as u64, view.as_ptr() as u64, 0]);
        let sent = |order: u64| (order, SENT, [0; 4]);
        let program = announcing(&[shown(10), shown(20), sent(30), shown(40), sent(50)]);
        let reads = [seen(31, THREAD, at, &[1; 64]), seen(51, NO_STEP, at + 128, &[2; 64])];
        let mut by_the_card = Patches::default();
        let mut story = Story::new(&program, 0..5, None, &mut by_the_card);
        let events = events(&program, 0..5, &reads);
        assert_eq!(events.iter().map(|event| event.0).collect::<Vec<_>>(), [10, 31, 40, 51], "the view at 20 shows nothing new");
        let readers = story.followed(events, in_no_heap);
        assert_eq!(readers, [Some(2), Some(4)]);
        let mut told = story.ended(&Pages::from([(at, now_as(&[(0, 1), (128, 2)]))]), &[]);
        assert_eq!(told.turns.size(), [2, 128, 0]);
        told.turns.before(0);
        assert_eq!([now(at, 64), now(at + 128, 64)], [vec![1; 64], vec![2; 64]], "for each of the views, whoever reads it");
        drop(memory);
    }

    #[test]
    fn what_the_card_wrote_is_left_as_it_wrote_it_and_waited_for() {
        let program = program(&[(10, SENT), (30, SENT), (50, SENT)]);
        let (memory, at) = two_pages(3);
        let mut by_the_card = Patches::default();
        let mut story = Story::new(&program, 0..3, None, &mut by_the_card);
        told(&mut story, &[seen(11, THREAD, at, &[3; 128])]);
        story.landed(at + 8, &[6; 4]);
        story.landed(at + PAGE, &[6; 4]);
        let mut read = [3; 128];
        read[8..12].fill(6);
        told(&mut story, &[Seen { landing: true, ..seen(21, NO_STEP, at, &read) }]);
        read[64..].fill(2);
        told(&mut story, &[seen(31, THREAD, at, &read)]);
        read[10] = 1;
        told(&mut story, &[seen(51, THREAD, at, &read)]);
        let mut end = vec![3; PAGE];
        end[..128].copy_from_slice(&read);
        let mut told = story.ended(&Pages::from([(at, end)]), &[]);
        assert_eq!(told.turns.size()[2], 1, "the card is waited for once");
        assert_eq!(told.unchanged.keys().copied().collect::<Vec<_>>(), [at + PAGE], "the second page comes back as it was");
        told.turns.before(0);
        assert_eq!(now(at, 128), [3; 128]);
        memory::put(at + 8, &[5; 4]);
        told.turns.before(1);
        assert_eq!((now(at + 8, 5), now(at + 64, 64)), (vec![5, 5, 5, 5, 3], vec![2; 64]), "the card's own bytes stay");
        told.turns.before(2);
        assert_eq!(now(at + 8, 5), [5, 5, 1, 5, 3], "but for the one the title wrote since");
        told.turns.at_the_end();
        assert_eq!(now(at + PAGE, 4), [3; 4]);
        let mut page = vec![5; PAGE];
        by_the_card.over(at, &mut page);
        assert_eq!(page[7..13], [5, 6, 6, 5, 6, 5], "what the recording's card left there");
        drop(memory);
    }
}
