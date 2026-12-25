// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cmp::Reverse;
use std::collections::HashMap;

use super::key;
use super::names::{Kind, Name, Role};
use super::track::{Event, What};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Piece {
    pub from: i64,
    pub to: i64,
    pub name: Name,
}

#[derive(Default)]
struct Thread {
    role: Role,
    ran: Vec<Piece>,
    waits: Vec<Event>,
}

#[derive(Clone, Copy, Debug)]
struct Batch {
    sent: i64,
    from: i64,
    to: i64,
    name: Name,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Reach {
    pub short: i64,
    pub apart: i64,
    pub clocks: i64,
}

impl Reach {
    pub(super) fn of(hz: i64) -> Reach {
        Reach { short: hz / 20_000, apart: hz / 10_000, clocks: hz / 50_000 }
    }
}

pub(super) struct Record {
    reach: Reach,
    threads: Vec<Thread>,
    whole: Vec<Piece>,
    wakes: HashMap<u64, Vec<(i64, usize)>>,
    senders: HashMap<i64, usize>,
    card: [Vec<Batch>; 2],
    presents: Vec<(i64, usize)>,
    full: Vec<[i64; 2]>,
    turns: Vec<[i64; 2]>,
}

fn innermost(mut spans: Vec<Piece>) -> Vec<Piece> {
    spans.sort_unstable_by_key(|s| (s.from, Reverse(s.to)));
    let mut out: Vec<Piece> = Vec::with_capacity(spans.len() * 2);
    let mut open: Vec<Piece> = Vec::new();
    let mut at = i64::MIN;
    let put = |out: &mut Vec<Piece>, at: &mut i64, to: i64, of: Piece| {
        let from = of.from.max(*at);
        if to > from {
            out.push(Piece { from, to, name: of.name });
        }
        *at = to.max(*at);
    };
    for span in spans {
        while let Some(&top) = open.last() {
            if top.to > span.from {
                put(&mut out, &mut at, span.from, top);
                break;
            }
            put(&mut out, &mut at, top.to, top);
            open.pop();
        }
        let to = open.last().map_or(span.to, |top| span.to.min(top.to));
        open.push(Piece { to, ..span });
    }
    while let Some(top) = open.pop() {
        put(&mut out, &mut at, top.to, top);
    }
    out
}

impl Record {
    pub(super) fn of<'a>(reach: Reach, threads: impl Iterator<Item = (Role, &'a [Event])>) -> Record {
        let mut record = Record {
            reach,
            threads: Vec::new(),
            whole: Vec::new(),
            wakes: HashMap::new(),
            senders: HashMap::new(),
            card: Default::default(),
            presents: Vec::new(),
            full: Vec::new(),
            turns: Vec::new(),
        };
        for (n, (role, events)) in threads.enumerate() {
            let mut spans = Vec::new();
            let mut waits = Vec::new();
            for e in events {
                match e.what {
                    What::Ran => {
                        let piece = Piece { from: e.from, to: e.to, name: e.name };
                        spans.push(piece);
                        match e.name.kind {
                            Kind::Present => {
                                record.presents.push((e.to, n));
                                record.whole.push(piece);
                            }
                            Kind::Update | Kind::BeforeWave | Kind::Wave | Kind::AfterWave | Kind::Submission => record.whole.push(piece),
                            _ => {}
                        }
                    }
                    What::Waited => {
                        match e.name.kind {
                            Kind::Full => record.full.push([e.from, e.to]),
                            Kind::Turn => record.turns.push([e.from, e.to]),
                            _ => {}
                        }
                        waits.push(*e);
                    }
                    What::Woke => record.wakes.entry(e.key).or_default().push((e.from, n)),
                    What::Queued | What::Job | What::Step | What::Holds | What::Worked => {}
                    What::Sent => {
                        record.senders.insert(e.from, n);
                    }
                    What::Card => {
                        if let Some(queue) = record.card.get_mut(usize::from(e.name.part)) {
                            queue.push(Batch { sent: e.key as i64, from: e.from, to: e.to, name: e.name });
                        }
                    }
                }
            }
            waits.sort_unstable_by_key(|w| (w.to, w.from));
            record.threads.push(Thread { role, ran: innermost(spans), waits });
        }
        record.wakes.values_mut().for_each(|at| at.sort_unstable());
        record.card.iter_mut().for_each(|queue| queue.sort_unstable_by_key(|b| (b.from, b.to)));
        record.whole.sort_unstable_by_key(|p| p.from);
        record.presents.sort_unstable();
        record
    }

    pub(super) fn presents(&self, since: Option<i64>, until: i64) -> Vec<(i64, usize)> {
        self.presents.iter().copied().filter(|&(at, _)| since.is_none_or(|since| at > since) && at <= until).collect()
    }

    fn woken(&self, key: u64, until: i64) -> Option<(i64, usize)> {
        let at = self.wakes.get(&key)?;
        at.partition_point(|&(at, _)| at <= until).checked_sub(1).map(|i| at[i])
    }

    fn tells(&self, thread: usize, until: i64) -> bool {
        let Thread { role, ran, waits } = &self.threads[thread];
        *role != Role::Other || waits.first().is_some_and(|w| w.to <= until) || ran.first().is_some_and(|p| p.from < until)
    }

    fn card_ended(&self, until: i64) -> Option<(i64, usize)> {
        let last = |queue: usize| {
            let batches = &self.card[queue];
            batches.partition_point(|b| b.to <= until).checked_sub(1).map(|i| (batches[i].to, queue))
        };
        last(0).max(last(1))
    }

    pub(super) fn chain(&self, thread: usize, from: i64, to: i64) -> Vec<Piece> {
        let mut walk = Walk { record: self, from, at: to, pieces: Vec::new() };
        let mut place = Place::Thread(thread);
        let mut still = 0;
        while walk.at > from {
            let before = walk.at;
            place = match place {
                Place::Thread(n) => walk.thread(n),
                Place::Card(queue) => walk.card(queue),
            };
            still = if walk.at < before { 0 } else { still + 1 };
            if still > 64 {
                walk.piece(from, Name::by(Kind::NoCause, Role::Other));
            }
        }
        walk.pieces
    }

    pub(super) fn shape(&self, from: i64, to: i64) -> Shape {
        let mut shape = Shape::default();
        let kinds = |kind: Kind| self.whole.iter().filter(move |p| p.name.kind == kind);
        let mut shown = from;
        for before in kinds(Kind::BeforeWave).filter(|p| p.from > from && p.from <= to) {
            let Some(wave) = kinds(Kind::Wave).find(|p| p.from >= before.to) else { continue };
            let after = kinds(Kind::AfterWave).find(|p| p.from >= wave.to).map_or(wave.to, |p| p.to);
            let Some(update) = kinds(Kind::Update).filter(|p| p.to <= before.from).max_by_key(|p| p.to) else { continue };
            let Some(present) = kinds(Kind::Present).find(|p| p.from >= wave.to) else { continue };
            let sends = || kinds(Kind::Submission).filter(|p| p.from >= before.from.max(shown) && p.from < present.from);
            let (Some(first), Some(last)) = (sends().map(|p| p.from).min(), sends().map(|p| p.to).max()) else { continue };
            let title = || {
                self.card
                    .iter()
                    .flatten()
                    .filter(|b| b.sent >= first && b.sent < present.from && b.name == Name::card(crate::host::frame_time::Origin::Title, usize::from(b.name.part)))
            };
            let (Some(lit), Some(done)) = (title().map(|b| b.from).min(), title().map(|b| b.to).max()) else { continue };
            shown = present.to;
            let base = update.from;
            let times = [update.to, before.from, before.to, wave.to, after, first, last, lit, done, present.from, present.to];
            shape.sums.iter_mut().zip(times).for_each(|(sum, at)| *sum += at - base);
            shape.images += 1;
            for &[began, ended] in self.full.iter().filter(|&&[began, _]| began >= first && began < present.from) {
                shape.full.times += 1;
                shape.full.ticks += ended - began;
                shape.full.from += began - base;
                shape.full.idle += ended - began - covered(self.card.iter().flatten().map(|b| [b.from, b.to]), began, ended);
                shape.full.behind += covered(self.turns.iter().copied(), began, ended);
            }
        }
        shape
    }
}

pub(super) fn covered(spans: impl Iterator<Item = [i64; 2]>, from: i64, to: i64) -> i64 {
    let mut met: Vec<[i64; 2]> = spans.filter(|&[began, ended]| began < to && ended > from).collect();
    met.sort_unstable();
    let mut at = from;
    let mut sum = 0;
    for [began, ended] in met {
        let (began, ended) = (began.max(at), ended.min(to));
        if ended > began {
            sum += ended - began;
            at = ended;
        }
    }
    sum
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Shape {
    pub sums: [i64; 11],
    pub images: usize,
    pub full: Full,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Full {
    pub times: usize,
    pub ticks: i64,
    pub from: i64,
    pub idle: i64,
    pub behind: i64,
}

#[derive(Clone, Copy)]
enum Place {
    Thread(usize),
    Card(usize),
}

struct Walk<'a> {
    record: &'a Record,
    from: i64,
    at: i64,
    pieces: Vec<Piece>,
}

impl Walk<'_> {
    fn piece(&mut self, down_to: i64, name: Name) {
        let from = down_to.max(self.from);
        if from >= self.at {
            return;
        }
        match self.pieces.last_mut() {
            Some(last) if last.name == name && last.from == self.at => last.from = from,
            _ => self.pieces.push(Piece { from, to: self.at, name }),
        }
        self.at = from;
    }

    fn run(&mut self, thread: usize, down_to: i64) {
        let down_to = down_to.max(self.from);
        let Thread { role, ran, .. } = &self.record.threads[thread];
        let rest = Name::by(Kind::Rest, *role);
        let mut left = ran.partition_point(|p| p.from < self.at);
        while self.at > down_to {
            match left.checked_sub(1).map(|i| ran[i]) {
                Some(p) if p.to > down_to => {
                    self.piece(p.to, rest);
                    self.piece(p.from.max(down_to), p.name);
                    left -= 1;
                }
                _ => self.piece(down_to, rest),
            }
        }
    }

    fn thread(&mut self, n: usize) -> Place {
        let here = Place::Thread(n);
        let Thread { role, ran, waits } = &self.record.threads[n];
        let next = waits.partition_point(|w| w.to <= self.at);
        if let Some(w) = waits.get(next)
            && w.from < self.at
        {
            self.piece(w.from, Name::by(Kind::NoCause, *role));
            return here;
        }
        let Some(wait) = next.checked_sub(1).map(|i| waits[i]) else {
            if *role != Role::Other {
                self.run(n, self.from);
                return here;
            }
            if let Some(first) = ran.first() {
                self.run(n, first.from);
            }
            let presents = &self.record.presents;
            let before = presents.partition_point(|&(shown, _)| shown < self.at).checked_sub(1).map(|i| presents[i]);
            self.piece(before.map_or(self.from, |(shown, _)| shown), Name::by(Kind::NoCause, Role::Other));
            return before.map_or(here, |(_, thread)| Place::Thread(thread));
        };
        self.run(n, wait.to);
        if self.at <= self.from {
            return here;
        }
        let waking = Name::by(Kind::WakeUp, *role);
        match wait.key {
            _ if wait.name.kind == Kind::Lock => self.piece(wait.from, Name::by(Kind::Lock, *role)),
            key::CLOCK => self.piece(wait.from, Name { id: *role as u16, ..wait.name }),
            key::CARD => match self.record.card_ended(wait.to + self.record.reach.clocks) {
                Some((end, queue)) if end > wait.from => {
                    self.piece(end, waking);
                    return Place::Card(queue);
                }
                _ => self.piece(wait.from, Name::by(Kind::NoCause, *role)),
            },
            key => match self.record.woken(key, wait.to) {
                Some((at, waker)) if at > wait.from && self.record.tells(waker, at) => {
                    self.piece(at, waking);
                    return Place::Thread(waker);
                }
                _ if wait.to - wait.from <= self.record.reach.short => self.run(n, wait.from),
                _ => self.piece(wait.from, Name::by(Kind::NoCause, *role)),
            },
        }
        here
    }

    fn card(&mut self, queue: usize) -> Place {
        let batches = &self.record.card[queue];
        let Some(i) = batches.partition_point(|b| b.from < self.at).checked_sub(1) else {
            self.piece(self.from, Name::of(Kind::CardGap));
            return Place::Card(queue);
        };
        let batch = batches[i];
        self.piece(batch.to, Name::of(Kind::CardGap));
        self.piece(batch.from, batch.name);
        let before = i.checked_sub(1).map_or(i64::MIN, |i| batches[i].to.min(batch.from));
        let other = &self.record.card[1 - queue];
        let across = other.partition_point(|b| b.to <= batch.from).checked_sub(1).map_or(i64::MIN, |i| other[i].to);
        if across > before.max(batch.sent) && across - before.max(batch.sent) > self.record.reach.apart {
            self.piece(across, Name::of(Kind::CardGap));
            return Place::Card(1 - queue);
        }
        match self.record.senders.get(&batch.sent) {
            Some(&sender) if batch.sent > before => {
                self.piece(batch.sent, Name::of(Kind::ToCard));
                Place::Thread(sender)
            }
            _ => {
                self.piece(before, Name::of(Kind::CardGap));
                Place::Card(queue)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Link {
    pub name: Name,
    pub ticks: i64,
    pub images: usize,
}

pub(super) fn links(pieces: &[Piece], edges: &[i64]) -> Vec<Link> {
    let mut all: HashMap<Name, (Link, usize)> = HashMap::new();
    for piece in pieces {
        let first = edges.partition_point(|&e| e <= piece.from).saturating_sub(1);
        let past = edges.partition_point(|&e| e < piece.to);
        let (link, uncounted) = all.entry(piece.name).or_insert((Link { name: piece.name, ticks: 0, images: 0 }, usize::MAX));
        link.ticks += piece.to - piece.from;
        let past = past.min(*uncounted);
        if first < past {
            link.images += past - first;
            *uncounted = first;
        }
    }
    let mut links: Vec<Link> = all.into_values().map(|(link, _)| link).collect();
    links.sort_unstable_by_key(|l| (Reverse(l.ticks), l.name));
    links
}
