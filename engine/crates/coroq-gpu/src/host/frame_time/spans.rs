// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: Candy v1.5.1 IndicaFX frame-time field (source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::again::{self, Again};
use super::wait::{Call, Early, Measure, Origin, Pace, Turned, measure, pace};

pub(crate) const SLOTS: usize = 4;

pub(crate) const TIMED_CALLS_MAX: u32 = 512;

pub(crate) const SLOT_TIMESTAMPS: u32 = 2 * TIMED_CALLS_MAX;

const GIVE_UP_FRAMES: u64 = 4 * SLOTS as u64;

#[derive(Clone, Copy, Debug)]
struct RecordingFrame {
    frame: u64,
    place: Option<usize>,
    used: u32,
    short: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sent {
    pub frame: u64,
    pub fence: u64,
    pub count: u32,
    pub whole: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Closed {
    Read { frame: u64, place: usize, count: u32, whole: bool },
    Missed { frame: u64 },
}

#[derive(Debug, Default)]
pub(crate) struct TimestampRing {
    open: Option<RecordingFrame>,
    places: [Option<Sent>; SLOTS],
}

impl TimestampRing {
    pub(crate) fn stamp(&mut self, frame: u64) -> Option<(usize, u32)> {
        let places = &self.places;
        let open = self.open.get_or_insert_with(|| {
            let place = (frame % SLOTS as u64) as usize;
            RecordingFrame { frame, place: places[place].is_none().then_some(place), used: 0, short: false }
        });
        let place = open.place?;
        if open.used + 2 > SLOT_TIMESTAMPS {
            open.short = true;
            return None;
        }
        let first = open.used;
        open.used += 2;
        Some((place, first))
    }

    pub(crate) fn spoil(&mut self) {
        if let Some(open) = &mut self.open {
            open.short = true;
        }
    }

    pub(crate) fn close(&mut self) -> Option<Closed> {
        let open = self.open.take()?;
        Some(match open.place {
            Some(place) if open.used > 0 => Closed::Read { frame: open.frame, place, count: open.used, whole: !open.short },
            _ => Closed::Missed { frame: open.frame },
        })
    }

    pub(crate) fn sent(&mut self, place: usize, frame: u64, fence: Option<u64>, count: u32, whole: bool) {
        self.places[place] = Some(Sent { frame, fence: fence.unwrap_or(u64::MAX), count, whole: whole && fence.is_some() });
    }

    pub(crate) fn landed(&mut self, done: u64, mut read: impl FnMut(usize, Sent)) {
        if done == u64::MAX {
            return;
        }
        for (place, slot) in self.places.iter_mut().enumerate() {
            if let Some(sent) = *slot
                && sent.fence <= done
            {
                *slot = None;
                read(place, sent);
            }
        }
    }
}

#[derive(Debug)]
struct PendingFrame {
    frame: u64,
    expect: u8,
    read: u8,
    whole: bool,
    began: Option<i64>,
    looked: Option<i64>,
    turned: Option<Turned>,
    spans: Vec<Call>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FrameResult {
    Measured {
        frame: u64,
        measure: Measure,
        joined: bool,
        pace: Option<Pace>,
        step: Option<Pace>,
        early: Option<Early>,
        course: Option<Course>,
        again: Option<Again>,
    },
    Missed { frame: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Course {
    pub began: i64,
    pub looked: Option<i64>,
    pub ended: u64,
}

#[derive(Clone, Copy, Debug)]
struct Last {
    frame: u64,
    end: u64,
    free: u64,
    busy: u64,
    span: u64,
}

#[derive(Debug, Default)]
pub(crate) struct FrameLedger {
    waiting: VecDeque<PendingFrame>,
    last: Option<Last>,
}

impl FrameLedger {
    fn at(&mut self, frame: u64) -> &mut PendingFrame {
        let i = match self.waiting.iter().position(|w| w.frame == frame) {
            Some(i) => i,
            None => {
                self.waiting.push_back(PendingFrame {
                    frame,
                    expect: 0,
                    read: 0,
                    whole: true,
                    began: None,
                    looked: None,
                    turned: None,
                    spans: Vec::new(),
                });
                self.waiting.len() - 1
            }
        };
        &mut self.waiting[i]
    }

    pub(crate) fn closed(&mut self, queue: usize, closed: Closed) {
        match closed {
            Closed::Read { frame, whole, .. } => {
                let w = self.at(frame);
                w.expect |= 1 << queue;
                w.whole &= whole;
            }
            Closed::Missed { frame } => self.at(frame).whole = false,
        }
    }

    pub(crate) fn began(&mut self, frame: u64, counter: i64, looked: Option<i64>) {
        if let Some(w) = self.waiting.iter_mut().find(|w| w.frame == frame) {
            (w.began, w.looked) = (Some(counter), looked);
        }
    }

    pub(crate) fn turned(&mut self, frame: u64, turned: Turned) {
        if let Some(w) = self.waiting.iter_mut().find(|w| w.frame == frame) {
            w.turned = Some(turned);
        }
    }

    pub(crate) fn read(
        &mut self,
        queue: usize,
        frame: u64,
        whole: bool,
        stamps: &[u64],
        longest: u64,
        sent: &[(Option<u64>, Origin)],
    ) {
        let Some(w) = self.waiting.iter_mut().find(|w| w.frame == frame) else {
            return;
        };
        w.read |= 1 << queue;
        w.whole &= whole && stamps.len().is_multiple_of(2);
        for (i, pair) in stamps.chunks_exact(2).enumerate() {
            let (start, end) = (pair[0], pair[1]);
            if start == 0 || end < start || end - start > longest {
                w.whole = false;
            } else {
                let (sent, origin) = sent.get(i).copied().unwrap_or_default();
                w.spans.push(Call { start, end, sent, origin });
            }
        }
    }

    pub(crate) fn done(&mut self, ended: u64, mut out: impl FnMut(FrameResult)) {
        let last = &mut self.last;
        self.waiting.retain_mut(|w| {
            let stale = w.frame.saturating_add(GIVE_UP_FRAMES) < ended;
            if w.read != w.expect && !stale {
                return true;
            }
            let mut before = last.filter(|l| l.frame.checked_add(1) == Some(w.frame));
            let whole = w.whole && w.read == w.expect;
            w.spans.sort_unstable_by_key(|c| (c.start, c.end));
            let paced = |calls: &[Call], since: Option<Last>| since.filter(|_| whole).and_then(|l| pace(calls, l.free));
            let step = paced(&w.spans, before);
            let again = again::taken_out(&mut w.spans).and_then(|again| {
                let l = before.as_mut()?;
                let price = again.price(&w.spans, l.free, [l.busy, l.span]);
                (l.end, l.free) = (l.end.max(again.end), l.free.max(again.end));
                price.filter(|_| whole)
            });
            let idle_since = before.map(|l| l.end);
            let free = w.spans.iter().map(|c| c.end).max();
            let pace = paced(&w.spans, before);
            let early = w.turned.zip(pace).map(|(turned, pace)| turned.early(&w.spans, pace.idle));
            let measured = if whole { measure(&mut w.spans, idle_since) } else { None };
            out(match measured {
                Some(m) => {
                    let ended = free.unwrap_or(m.end);
                    *last = Some(Last { frame: w.frame, end: m.end, free: ended, busy: m.busy, span: m.span });
                    let joined = idle_since.is_some_and(|end| end <= m.end - m.span);
                    let course = w.began.map(|began| Course { began, looked: w.looked, ended });
                    FrameResult::Measured { frame: w.frame, measure: m, joined, pace, step, early, course, again }
                }
                None => FrameResult::Missed { frame: w.frame },
            });
            false
        });
    }
}

pub(crate) const HALF: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Times<T> {
    pub busy: T,
    pub span: T,
    pub load: T,
    pub neural: T,
    pub candy: T,
    pub generation: T,
}

impl<T> Times<T> {
    pub(crate) fn map<U>(self, of: impl Fn(T) -> U) -> Times<U> {
        Times {
            busy: of(self.busy),
            span: of(self.span),
            load: of(self.load),
            neural: of(self.neural),
            candy: of(self.candy),
            generation: of(self.generation),
        }
    }
}

impl Times<f64> {
    pub(crate) fn add(&mut self, other: Times<f64>) {
        self.busy += other.busy;
        self.span += other.span;
        self.load += other.load;
        self.neural += other.neural;
        self.candy += other.candy;
        self.generation += other.generation;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mean {
    pub times: Times<f32>,
    pub unsent: Option<f32>,
}

#[derive(Debug, Default)]
pub(crate) struct Window {
    since: Option<Instant>,
    sum: Times<f64>,
    measured: u32,
    unsent: f64,
    split: u32,
}

impl Window {
    pub(crate) fn measured(&mut self, ms: Times<f64>, unsent_ms: Option<f64>) {
        self.sum.add(ms);
        self.measured += 1;
        if let Some(ms) = unsent_ms {
            self.unsent += ms;
            self.split += 1;
        }
    }

    pub(crate) fn frame(&mut self, now: Instant) -> Option<Option<Mean>> {
        let since = *self.since.get_or_insert(now);
        if now.saturating_duration_since(since) < HALF {
            return None;
        }
        let n = f64::from(self.measured);
        let mean = (self.measured > 0).then(|| Mean {
            times: self.sum.map(|ms| (ms / n) as f32),
            unsent: (2 * self.split > self.measured).then(|| (self.unsent / f64::from(self.split)) as f32),
        });
        *self = Window { since: Some(now), ..Window::default() };
        Some(mean)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_course_of_an_image_ends_with_its_last_list_generated_pictures_included() {
        let mut ledger = FrameLedger::default();
        ledger.began(3, 40, None);
        let mut results = Vec::new();
        for (frame, began) in [(3, Some(70)), (4, None)] {
            ledger.closed(0, Closed::Read { frame, place: 0, count: 4, whole: true });
            if let Some(began) = began {
                ledger.began(frame, began, Some(began + 25));
            }
            let from = frame * 1_000;
            let stamps = [from, from + 300, from + 300, from + 340];
            ledger.read(0, frame, true, &stamps, 10_000, &[(None, Origin::Title), (None, Origin::Generation)]);
            ledger.done(frame, |result| results.push(result));
        }
        let courses: Vec<_> = results
            .iter()
            .map(|result| match result {
                FrameResult::Measured { frame, measure, course, .. } => (*frame, measure.end, *course),
                FrameResult::Missed { frame } => (*frame, 0, None),
            })
            .collect();
        assert_eq!(courses, [(3, 3_300, Some(Course { began: 70, looked: Some(95), ended: 3_340 })), (4, 4_300, None)]);
        assert!(ledger.waiting.is_empty());
    }

    #[test]
    fn a_step_holds_the_second_drawing_of_the_image_before_and_the_image_does_not() {
        let mut ledger = FrameLedger::default();
        let mut paces = Vec::new();
        let first: &[_] = &[(Origin::Title, 2_000, 3_000, 3_300)];
        let both: &[_] = &[(Origin::Again, 3_100, 3_310, 3_500), (Origin::Title, 3_400, 3_500, 3_800), (Origin::Title, 3_810, 3_820, 4_000)];
        let late: &[_] = &[(Origin::Again, 4_050, 4_060, 4_200), (Origin::Title, 4_100, 4_200, 4_600)];
        let alone: &[_] = &[(Origin::Title, 4_500, 4_600, 4_900)];
        for (frame, calls) in (3u64..).zip([first, both, late, alone]) {
            ledger.closed(0, Closed::Read { frame, place: 0, count: 2 * calls.len() as u32, whole: true });
            let stamps: Vec<u64> = calls.iter().flat_map(|&(_, _, start, end)| [start, end]).collect();
            let sent: Vec<_> = calls.iter().map(|&(origin, sent, ..)| (Some(sent), origin)).collect();
            ledger.read(0, frame, true, &stamps, 10_000, &sent);
            ledger.done(frame, |result| {
                let FrameResult::Measured { pace, step, .. } = result else { panic!("{result:?}") };
                paces.push([pace, step].map(|pace| pace.map(|pace| [pace.work, pace.idle, pace.spare])));
            });
        }
        let told = [[500 - 10, 10, -10], [700 - 10, 10, -10], [400, 0, 100], [600 - 50, 50, -50], [300, 0, 100], [300, 0, 100]].map(Some);
        assert_eq!(paces, [[None; 2], [told[0], told[1]], [told[2], told[3]], [told[4], told[5]]]);
        let led = |[title, step]: [Option<[i64; 3]>; 2]| {
            let [title, step] = [title, step].map(|pace| pace.map(|[work, idle, spare]| Pace { work, idle, spare }).unwrap());
            let Pace { work, idle, spare } = step.led_by(title);
            [work, idle, spare]
        };
        let told = [[700 - 10, 10, -10], [600, 0, 100], [300, 0, 100]];
        assert_eq!([1, 2, 3].map(|step| led(paces[step])), told, "the title's own lists tell the lead, all the rest is the card's time");
    }
}
