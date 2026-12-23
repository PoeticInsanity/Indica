// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use super::{Lanes, scheduler};

type Kind = (usize, usize);

static ON: AtomicBool = AtomicBool::new(false);
static SENT: Mutex<BTreeMap<Kind, Sent>> = Mutex::new(BTreeMap::new());

#[derive(Default)]
struct Sent {
    batches: u64,
    reads: u64,
    last: Option<Instant>,
    between: Duration,
    longest: Duration,
    thread: u32,
}

impl Sent {
    fn one(&mut self, reads: usize, now: Instant, thread: u32) {
        self.thread = thread;
        if let Some(last) = self.last.replace(now) {
            let apart = now.saturating_duration_since(last);
            self.between += apart;
            self.longest = self.longest.max(apart);
        }
        self.batches += 1;
        self.reads += reads as u64;
    }

    fn since(&self, now: Instant) -> Duration {
        self.last.map_or(Duration::ZERO, |last| now.saturating_duration_since(last))
    }

    fn taken(&mut self, now: Instant) -> Sent {
        let open = self.since(now);
        let taken = std::mem::take(self);
        (self.last, self.thread) = (taken.last, taken.thread);
        Sent { longest: taken.longest.max(open), ..taken }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Flow {
    pub class: usize,
    pub capacity: usize,
    pub waiting: usize,
    pub running: usize,
    pub oldest: Duration,
    pub batches: u64,
    pub reads: u64,
    pub apart: Duration,
    pub longest_apart: Duration,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    pub flow: Flow,
    pub since: Duration,
    pub thread: u32,
}

pub fn start() {
    ON.store(true, Relaxed);
}

fn sent() -> MutexGuard<'static, BTreeMap<Kind, Sent>> {
    SENT.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn kind(lanes: &Lanes, id: u64) -> Option<Kind> {
    if !ON.load(Relaxed) {
        return None;
    }
    lanes.lanes.get(&id).map(|lane| (lane.class, lane.capacity))
}

pub(super) fn submitted(kind: Option<Kind>, reads: usize) {
    if let Some(kind) = kind {
        sent().entry(kind).or_default().one(reads, Instant::now(), unsafe { GetCurrentThreadId() });
    }
}

fn named((class, capacity): Kind, flow: Flow) -> Flow {
    Flow { class, capacity, ..flow }
}

fn in_lanes(now: Instant) -> BTreeMap<Kind, Flow> {
    let mut flows: BTreeMap<Kind, Flow> = BTreeMap::new();
    if let Some(scheduler) = scheduler() {
        for lane in scheduler.lock().lanes.values() {
            let flow = flows.entry((lane.class, lane.capacity)).or_default();
            flow.waiting += lane.reads.len();
            flow.running += lane.running.len();
            let oldest = lane.statuses.front().map_or(Duration::ZERO, |(_, status)| now.saturating_duration_since(status.at));
            flow.oldest = flow.oldest.max(oldest);
        }
    }
    flows
}

pub fn now() -> Vec<Standing> {
    let now = Instant::now();
    let mut flows = in_lanes(now);
    sent()
        .iter()
        .map(|(&kind, sent)| {
            let flow = named(kind, flows.remove(&kind).unwrap_or_default());
            Standing { flow, since: sent.since(now), thread: sent.thread }
        })
        .collect()
}

pub fn since_last() -> Vec<Flow> {
    let now = Instant::now();
    if sent().is_empty() {
        return Vec::new();
    }
    let mut flows = in_lanes(now);
    for (kind, sent) in sent().iter_mut() {
        let taken = sent.taken(now);
        let flow = flows.entry(*kind).or_default();
        flow.batches = taken.batches;
        flow.reads = taken.reads;
        flow.apart = taken.between.checked_div(u32::try_from(taken.batches).unwrap_or(u32::MAX)).unwrap_or(Duration::ZERO);
        flow.longest_apart = taken.longest;
    }
    flows.into_iter().map(|(kind, flow)| named(kind, flow)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_between_two_batches_is_kept_across_a_reading() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut sent = Sent::default();
        for (ms, reads) in [(0, 10), (4, 20), (10, 5)] {
            sent.one(reads, at(ms), 7);
        }
        let first = sent.taken(at(12));
        assert_eq!((first.batches, first.reads), (3, 35));
        assert_eq!((first.between, first.longest), (Duration::from_millis(10), Duration::from_millis(6)));
        assert_eq!((sent.since(at(12)), sent.thread), (Duration::from_millis(2), 7));
        sent.one(1, at(50), 9);
        let second = sent.taken(at(51));
        assert_eq!((second.batches, second.reads, second.longest), (1, 1, Duration::from_millis(40)));
        let third = sent.taken(at(151));
        assert_eq!((third.batches, third.reads, third.longest), (0, 0, Duration::from_millis(101)));
        assert_eq!((sent.since(at(151)), sent.thread), (Duration::from_millis(101), 9));
        assert_eq!(Sent::default().taken(at(1)).longest, Duration::ZERO);
    }
}
