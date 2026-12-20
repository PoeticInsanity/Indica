// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub(super) const LONG_OPEN_SUBMISSIONS: u64 = 512;

const SHARD_BITS: u32 = 4;

pub(super) const SHARDS: usize = 1 << SHARD_BITS;

#[derive(Clone, Copy)]
pub(super) struct Opener {
    shard: usize,
    recordings: &'static AtomicU64,
}

impl Opener {
    #[cfg(test)]
    pub(super) fn own(shard: usize) -> Opener {
        Opener { shard: shard & (SHARDS - 1), recordings: Box::leak(Box::new(AtomicU64::new(0))) }
    }
}

pub(super) fn this_opener() -> Opener {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    thread_local! {
        static OPENER: Opener = Opener {
            shard: NEXT.fetch_add(1, Ordering::Relaxed) % SHARDS,
            recordings: Box::leak(Box::new(AtomicU64::new(0))),
        };
    }
    OPENER.with(|o| *o)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Opening {
    Recording,
    Part,
}

struct Entry {
    at: u64,
    seq: u64,
    recordings: &'static AtomicU64,
    pinned: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Oldest {
    number: u64,
    token: u64,
    at: u64,
    moved_on: u64,
    pinned: bool,
}

impl Oldest {
    pub(super) fn token(&self) -> u64 {
        self.token
    }

    pub(super) fn age(&self, started: u64) -> u64 {
        started.saturating_sub(self.at)
    }

    pub(super) fn moved_on(&self) -> u64 {
        self.moved_on
    }
}

pub(super) const GIVE_UP_SUBMISSIONS: u64 = 4096;

pub(super) const GIVE_UP_PRESSURE: u32 = 3;

pub(super) fn give_up(oldest: Option<Oldest>, started: u64, waiting: bool, pressure: u32, after: u64) -> Option<u64> {
    let oldest = oldest?;
    (after != 0 && waiting && !oldest.pinned && pressure >= GIVE_UP_PRESSURE && oldest.age(started) > after)
        .then_some(oldest.token)
}

pub(super) const EARLY_SUBMISSIONS: u64 = LONG_OPEN_SUBMISSIONS;
pub(super) const EARLY_MOVED_ON: u64 = 256;

pub(super) const EARLY_ALARM_BYTES: u64 = u64::MAX;

pub(super) const EARLY_PRESSURE: u32 = 2;

pub(super) const EARLY_STALE_SUBMISSIONS: u64 = 2048;

pub(super) const EARLY_DEEP_MOVED_ON: u64 = 4096;

pub(super) const RELEASE_BATCH: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Early {
    pub(super) after: u64,
    pub(super) moved_on: u64,
    pub(super) alarm_bytes: u64,
    pub(super) pressure: u32,
    pub(super) stale: u64,
    pub(super) deep: u64,
}

impl Early {
    pub(super) const DEFAULT: Early = Early {
        after: EARLY_SUBMISSIONS,
        moved_on: EARLY_MOVED_ON,
        alarm_bytes: EARLY_ALARM_BYTES,
        pressure: EARLY_PRESSURE,
        stale: EARLY_STALE_SUBMISSIONS,
        deep: EARLY_DEEP_MOVED_ON,
    };
}

pub(super) fn give_up_early(
    oldest: Option<Oldest>,
    started: u64,
    waiting: bool,
    waiting_bytes: u64,
    pressure: u32,
    early: Early,
) -> Option<u64> {
    let oldest = oldest?;
    let deep = early.deep != 0 && oldest.moved_on >= early.deep;
    let costly = deep || pressure >= early.pressure || waiting_bytes >= early.alarm_bytes;
    let age = oldest.age(started);
    let moved_on = oldest.moved_on >= early.moved_on || (early.stale != 0 && age > early.stale);
    (early.after != 0 && waiting && !oldest.pinned && age > early.after && moved_on && costly)
        .then_some(oldest.token)
}

struct Shard {
    numbers: BTreeMap<u64, Entry>,
}

pub(super) struct Lists {
    next: AtomicU64,
    out: AtomicU64,
    shards: [Mutex<Shard>; SHARDS],
}

impl Lists {
    pub(super) const fn new() -> Self {
        Lists {
            next: AtomicU64::new(1),
            out: AtomicU64::new(0),
            shards: [const { Mutex::new(Shard { numbers: BTreeMap::new() }) }; SHARDS],
        }
    }

    fn shard(&self, shard: usize) -> std::sync::MutexGuard<'_, Shard> {
        self.shards[shard & (SHARDS - 1)].lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn opened(&self, opener: Opener, opening: Opening, started: u64) -> u64 {
        let shard = opener.shard & (SHARDS - 1);
        let seq = match opening {
            Opening::Recording => opener.recordings.fetch_add(1, Ordering::AcqRel) + 1,
            Opening::Part => opener.recordings.load(Ordering::Acquire),
        };
        let mut s = self.shard(shard);
        let number = self.next.fetch_add(1, Ordering::AcqRel);
        s.numbers.insert(number, Entry { at: started, seq, recordings: opener.recordings, pinned: false });
        self.out.fetch_add(1, Ordering::AcqRel);
        (number << SHARD_BITS) | shard as u64
    }

    pub(super) fn pin(&self, token: u64) -> bool {
        if token == 0 {
            return true;
        }
        match self.shard(token as usize).numbers.get_mut(&(token >> SHARD_BITS)) {
            Some(entry) => {
                entry.pinned = true;
                true
            }
            None => false,
        }
    }

    pub(super) fn give_up_close(&self, token: u64) -> bool {
        if token == 0 {
            return false;
        }
        let removed = {
            let mut s = self.shard(token as usize);
            let number = token >> SHARD_BITS;
            match s.numbers.get(&number) {
                Some(entry) if !entry.pinned => s.numbers.remove(&number).is_some(),
                _ => false,
            }
        };
        if removed {
            self.out.fetch_sub(1, Ordering::AcqRel);
        }
        removed
    }

    pub(super) fn closed(&self, token: u64) -> bool {
        if token == 0 {
            return false;
        }
        let removed = self.shard(token as usize).numbers.remove(&(token >> SHARD_BITS)).is_some();
        if removed {
            self.out.fetch_sub(1, Ordering::AcqRel);
        }
        removed
    }

    pub(super) fn out(&self) -> u64 {
        self.out.load(Ordering::Acquire)
    }

    fn next(&self) -> u64 {
        self.next.load(Ordering::Acquire)
    }

    pub(super) fn oldest(&self) -> Option<Oldest> {
        let mut oldest: Option<Oldest> = None;
        for shard in 0..SHARDS {
            let first = self.shard(shard).numbers.first_key_value().map(|(&number, entry)| {
                let moved_on = entry.recordings.load(Ordering::Acquire).saturating_sub(entry.seq);
                (number, entry.at, moved_on, entry.pinned)
            });
            if let Some((number, at, moved_on, pinned)) = first
                && oldest.is_none_or(|o| number < o.number)
            {
                oldest = Some(Oldest { number, token: (number << SHARD_BITS) | shard as u64, at, moved_on, pinned });
            }
        }
        oldest
    }
}

pub(super) struct Waiting<T> {
    waiting: VecDeque<(u64, u64, T)>,
    bytes: u64,
    held: u64,
    long_open: u64,
    long_said: u64,
}

impl<T> Waiting<T> {
    pub(super) const fn new() -> Self {
        Waiting { waiting: VecDeque::new(), bytes: 0, held: 0, long_open: 0, long_said: 0 }
    }

    pub(super) fn hold(&mut self, lists: &Lists, object: T, bytes: u64) -> Option<T> {
        if lists.out() == 0 {
            return Some(object);
        }
        self.held += 1;
        self.bytes = self.bytes.saturating_add(bytes);
        self.waiting.push_back((lists.next(), bytes, object));
        None
    }

    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }

    pub(super) fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    #[cfg(test)]
    pub(super) fn due(&mut self, oldest: Option<Oldest>, due: &mut Vec<T>) {
        self.due_at_most(oldest, due, 0);
    }

    pub(super) fn due_at_most(&mut self, oldest: Option<Oldest>, due: &mut Vec<T>, batch: usize) {
        let floor = oldest.map_or(u64::MAX, |o| o.number);
        let mut n = self.waiting.partition_point(|(next, _, _)| *next <= floor);
        if batch != 0 {
            n = n.min(batch);
        }
        due.reserve(n);
        let mut gone = 0u64;
        due.extend(self.waiting.drain(..n).map(|(_, bytes, object)| {
            gone = gone.saturating_add(bytes);
            object
        }));
        self.bytes = if self.waiting.is_empty() { 0 } else { self.bytes.saturating_sub(gone) };
    }

    pub(super) fn long_open(&mut self, oldest: Option<Oldest>, started: u64) -> Option<(u64, u64)> {
        if self.waiting.is_empty() {
            return None;
        }
        let oldest = oldest?;
        let age = started.saturating_sub(oldest.at);
        if age <= LONG_OPEN_SUBMISSIONS || oldest.number <= self.long_said {
            return None;
        }
        self.long_said = oldest.number;
        self.long_open += 1;
        Some((oldest.token, age))
    }

    pub(super) fn counts(&self) -> [u64; 3] {
        [self.waiting.len() as u64, self.held, self.long_open]
    }
}

#[cfg(test)]
pub(super) struct Ledger<T> {
    lists: Lists,
    waiting: Waiting<T>,
}

#[cfg(test)]
impl<T> Ledger<T> {
    pub(super) const fn new() -> Self {
        Ledger { lists: Lists::new(), waiting: Waiting::new() }
    }

    pub(super) fn opened(&mut self, started: u64) -> u64 {
        self.lists.opened(this_opener(), Opening::Recording, started)
    }

    pub(super) fn closed(&mut self, token: u64) {
        self.lists.closed(token);
    }

    pub(super) fn give_up(&mut self, started: u64, pressure: u32, after: u64) -> Option<u64> {
        let token = give_up(self.lists.oldest(), started, !self.waiting.is_empty(), pressure, after)?;
        self.lists.give_up_close(token).then_some(token)
    }

    pub(super) fn give_up_early(&mut self, started: u64, pressure: u32, early: Early) -> Option<u64> {
        let oldest = self.lists.oldest();
        let token = give_up_early(oldest, started, !self.waiting.is_empty(), self.waiting.bytes(), pressure, early)?;
        self.lists.give_up_close(token).then_some(token)
    }

    pub(super) fn hold(&mut self, object: T) -> Option<T> {
        self.waiting.hold(&self.lists, object, 0)
    }

    pub(super) fn hold_sized(&mut self, object: T, bytes: u64) -> Option<T> {
        self.waiting.hold(&self.lists, object, bytes)
    }

    pub(super) fn opened_by(&mut self, opener: Opener, opening: Opening, started: u64) -> u64 {
        self.lists.opened(opener, opening, started)
    }

    pub(super) fn bytes(&self) -> u64 {
        self.waiting.bytes()
    }

    pub(super) fn due(&mut self, _started: u64) -> Vec<T> {
        let mut due = Vec::new();
        self.waiting.due(self.lists.oldest(), &mut due);
        due
    }

    pub(super) fn long_open(&mut self, started: u64) -> Option<(u64, u64)> {
        let oldest = self.lists.oldest();
        self.waiting.long_open(oldest, started)
    }

    pub(super) fn counts(&self) -> [u64; 4] {
        let [waiting, held, long] = self.waiting.counts();
        [self.lists.out(), waiting, held, long]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_let_go_at_once_when_no_title_list_is_open() {
        let mut ledger = Ledger::new();
        assert_eq!(ledger.hold("buffer"), Some("buffer"));
        let n = ledger.opened(10);
        ledger.closed(n);
        assert_eq!(ledger.hold("buffer"), Some("buffer"));
    }

    #[test]
    fn should_keep_what_an_unsubmitted_list_may_name_until_the_submission_that_carries_it() {
        let mut ledger = Ledger::new();
        let list = ledger.opened(16353);
        assert_eq!(ledger.hold("indirect arguments"), None);
        assert!(ledger.due(16354).is_empty());
        ledger.closed(list);
        assert_eq!(ledger.due(16355), vec!["indirect arguments"]);
        assert_eq!(ledger.counts()[1], 0);
    }

    #[test]
    fn should_not_wait_for_lists_opened_after_the_object_went() {
        let mut ledger = Ledger::new();
        let older = ledger.opened(1);
        assert_eq!(ledger.hold("a"), None);
        let newer = ledger.opened(1);
        assert_eq!(ledger.hold("b"), None);
        ledger.closed(older);
        assert_eq!(ledger.due(2), vec!["a"]);
        ledger.closed(newer);
        assert_eq!(ledger.due(3), vec!["b"]);
    }

    #[test]
    fn should_keep_the_order_of_what_waits() {
        let mut ledger = Ledger::new();
        let l = ledger.opened(0);
        for i in 0..5 {
            assert_eq!(ledger.hold(i), None);
        }
        ledger.closed(l);
        assert_eq!(ledger.due(1), vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn should_keep_waiting_for_a_list_kept_open_however_long() {
        let mut ledger = Ledger::new();
        let long = ledger.opened(100);
        assert_eq!(ledger.long_open(100 + 4 * LONG_OPEN_SUBMISSIONS), None, "nothing waits: not said");
        assert_eq!(ledger.hold("x"), None);
        assert!(ledger.due(101 + LONG_OPEN_SUBMISSIONS).is_empty());
        assert!(ledger.due(100 + 10 * LONG_OPEN_SUBMISSIONS).is_empty());
        assert_eq!(ledger.hold("y"), None);
        assert!(ledger.due(100 + 20 * LONG_OPEN_SUBMISSIONS).is_empty());
        assert_eq!(ledger.long_open(100 + LONG_OPEN_SUBMISSIONS), None, "not past the bound yet");
        assert_eq!(ledger.long_open(101 + LONG_OPEN_SUBMISSIONS), Some((long, LONG_OPEN_SUBMISSIONS + 1)));
        assert_eq!(ledger.long_open(102 + LONG_OPEN_SUBMISSIONS), None, "each list once");
        assert_eq!(ledger.counts(), [1, 2, 2, 1]);
        ledger.closed(long);
        assert_eq!(ledger.due(100 + 20 * LONG_OPEN_SUBMISSIONS), vec!["x", "y"]);
        assert_eq!(ledger.counts()[..2], [0, 0]);
    }

    #[test]
    fn should_pin_everything_while_a_list_never_submitted_is_out_and_free_it_once_discarded() {
        let mut ledger = Ledger::new();
        for _ in 0..4 {
            let early = ledger.opened(0);
            ledger.closed(early);
        }
        let abandoned = ledger.opened(0);
        let mut retired = 0u64;
        for submission in 1..=1000u64 {
            let list = ledger.opened(submission);
            assert_eq!(ledger.hold(submission), None, "kept for the lists out");
            retired += 1;
            ledger.closed(list);
            assert!(ledger.due(submission).is_empty(), "nothing due while the abandoned list is out");
        }
        assert_eq!(ledger.counts()[..2], [1, retired], "one list out pins all that was retired");
        assert_eq!(ledger.long_open(1000).map(|(token, _)| token), Some(abandoned));
        ledger.closed(abandoned);
        assert_eq!(ledger.due(1001).len() as u64, retired);
        assert_eq!(ledger.counts()[..2], [0, 0]);
        assert_eq!(ledger.hold(1), Some(1), "no list out: let go as before");
    }

    #[test]
    fn should_give_up_a_list_kept_out_only_under_pressure_past_the_bound_with_something_waiting() {
        const AFTER: u64 = 100;
        let mut ledger = Ledger::new();
        let kept = ledger.opened(10);
        assert_eq!(ledger.give_up(10 + 10 * AFTER, GIVE_UP_PRESSURE, AFTER), None, "nothing waits");
        assert_eq!(ledger.hold("a"), None);
        assert_eq!(ledger.give_up(10 + AFTER, GIVE_UP_PRESSURE, AFTER), None, "not past the bound");
        assert_eq!(ledger.give_up(11 + AFTER, GIVE_UP_PRESSURE - 1, AFTER), None, "no pressure enough");
        assert_eq!(ledger.give_up(10 + 10 * AFTER, 4, 0), None, "0: never");
        let newer = ledger.opened(11 + AFTER);
        assert_eq!(ledger.hold("b"), None);
        assert_eq!(ledger.give_up(11 + AFTER, GIVE_UP_PRESSURE, AFTER), Some(kept));
        assert_eq!(ledger.due(12 + AFTER), vec!["a"], "what waited for the given-up list alone");
        assert!(!ledger.lists.closed(kept));
        assert_eq!(ledger.give_up(12 + AFTER, 4, AFTER), None, "the newer list is young");
        ledger.closed(newer);
        assert_eq!(ledger.due(13 + AFTER), vec!["b"]);
    }

    #[test]
    fn should_give_up_an_abandoned_list_early_once_its_thread_moved_on_and_the_bytes_alarm() {
        const EARLY: Early = Early { after: 100, moved_on: 10, alarm_bytes: 1 << 30, pressure: EARLY_PRESSURE, stale: 0, deep: 0 };
        let mut ledger = Ledger::new();
        let (a, b) = (Opener::own(0), Opener::own(1));
        let abandoned = ledger.opened_by(a, Opening::Recording, 1);
        assert_eq!(ledger.hold_sized("old texture", 600 << 20), None);
        for s in 2..11 {
            let l = ledger.opened_by(a, Opening::Recording, s);
            ledger.closed(l);
        }
        assert_eq!(ledger.give_up_early(500, 0, Early { alarm_bytes: 1, ..EARLY }), None, "not moved on");
        let l = ledger.opened_by(a, Opening::Recording, 11);
        ledger.closed(l);
        assert_eq!(ledger.give_up_early(101, 0, Early { alarm_bytes: 1, ..EARLY }), None, "not past the bound");
        assert_eq!(ledger.give_up_early(500, 0, EARLY), None, "under the alarm and no pressure");
        assert_eq!(ledger.give_up_early(500, 4, Early { after: 0, ..EARLY }), None, "0: off");
        let newer = ledger.opened_by(b, Opening::Recording, 400);
        assert_eq!(ledger.hold_sized("new texture", 600 << 20), None);
        assert_eq!(ledger.bytes(), 1200 << 20);
        assert_eq!(ledger.give_up_early(500, 0, EARLY), Some(abandoned), "the bytes alarm, no pressure");
        assert_eq!(ledger.due(501), vec!["old texture"]);
        assert_eq!(ledger.bytes(), 600 << 20, "what is still waiting");
        assert!(!ledger.lists.closed(abandoned), "a late submission finds it given up");
        assert_eq!(ledger.give_up_early(501, 4, EARLY), None, "the newer list is young, its thread has not moved on");
        ledger.closed(newer);
        assert_eq!(ledger.due(502), vec!["new texture"]);
        assert_eq!(ledger.bytes(), 0);
    }

    #[test]
    fn should_give_up_early_under_pressure_only_a_list_whose_thread_moved_on() {
        const EARLY: Early = Early { after: 100, moved_on: 4, alarm_bytes: u64::MAX, pressure: EARLY_PRESSURE, stale: 0, deep: 0 };
        let mut ledger = Ledger::new();
        let (keeper, other) = (Opener::own(3), Opener::own(5));
        let long_recording = ledger.opened_by(keeper, Opening::Recording, 0);
        assert_eq!(ledger.hold_sized("x", 1), None);
        for s in 0..50 {
            let l = ledger.opened_by(other, Opening::Recording, s);
            ledger.closed(l);
        }
        assert_eq!(ledger.give_up_early(1000, EARLY_PRESSURE, EARLY), None, "its own thread did not move on");
        for s in 50..54 {
            let l = ledger.opened_by(keeper, Opening::Recording, s);
            ledger.closed(l);
        }
        assert_eq!(ledger.give_up_early(1000, EARLY_PRESSURE - 1, EARLY), None, "no pressure, no alarm");
        assert_eq!(ledger.give_up_early(1000, EARLY_PRESSURE, EARLY), Some(long_recording));
        assert_eq!(ledger.due(1001), vec!["x"]);
    }

    #[test]
    fn should_count_moving_on_per_thread_not_per_shard() {
        const EARLY: Early = Early { after: 10, moved_on: 4, alarm_bytes: u64::MAX, pressure: 1, stale: 0, deep: 0 };
        let mut ledger = Ledger::new();
        let (slow, busy) = (Opener::own(2), Opener::own(2 + SHARDS));
        let kept = ledger.opened_by(slow, Opening::Recording, 0);
        assert_eq!(ledger.hold_sized("x", 1), None);
        for s in 0..500 {
            let l = ledger.opened_by(busy, Opening::Recording, s);
            ledger.closed(l);
        }
        assert_eq!(ledger.lists.oldest().map(|o| o.moved_on()), Some(0), "the shard's other thread moved on, not it");
        assert_eq!(ledger.give_up_early(1000, 4, EARLY), None);
        for s in 0..4 {
            let l = ledger.opened_by(slow, Opening::Recording, 500 + s);
            ledger.closed(l);
        }
        assert_eq!(ledger.give_up_early(1000, 4, EARLY), Some(kept));
    }

    #[test]
    fn should_not_count_the_parts_of_one_recording_as_moving_on() {
        const EARLY: Early = Early { after: 10, moved_on: 4, alarm_bytes: u64::MAX, pressure: 1, stale: 0, deep: 0 };
        let mut ledger = Ledger::new();
        let t = Opener::own(7);
        let first = ledger.opened_by(t, Opening::Recording, 0);
        assert_eq!(ledger.hold_sized("x", 1), None);
        let parts: Vec<u64> = (0..300).map(|s| ledger.opened_by(t, Opening::Part, s)).collect();
        assert_eq!(ledger.lists.oldest().map(|o| o.moved_on()), Some(0));
        assert_eq!(ledger.give_up_early(1000, 4, EARLY), None, "one long recording, cut 300 times");
        let next = ledger.opened_by(t, Opening::Recording, 400);
        assert_eq!(ledger.lists.oldest().map(|o| o.moved_on()), Some(1));
        ledger.closed(first);
        assert_eq!(ledger.lists.oldest().map(|o| o.moved_on()), Some(1), "a part counts from its recording");
        for p in parts {
            ledger.closed(p);
        }
        ledger.closed(next);
    }

    #[test]
    fn should_need_pressure_two_for_the_early_path_by_default() {
        let mut ledger = Ledger::new();
        let t = Opener::own(9);
        let kept = ledger.opened_by(t, Opening::Recording, 0);
        assert_eq!(ledger.hold_sized("x", u64::MAX / 2), None);
        for s in 0..EARLY_MOVED_ON {
            let l = ledger.opened_by(t, Opening::Recording, s);
            ledger.closed(l);
        }
        let past = EARLY_SUBMISSIONS + 1;
        assert_eq!(EARLY_PRESSURE, 2);
        for pressure in 0..2 {
            assert_eq!(ledger.give_up_early(past, pressure, Early::DEFAULT), None, "pressure {pressure}, huge bytes");
        }
        assert_eq!(ledger.give_up_early(past, 2, Early::DEFAULT), Some(kept));
    }

    #[test]
    fn should_give_up_a_stale_list_early_even_if_its_thread_never_moved_on() {
        let mut ledger = Ledger::new();
        let (loader, other) = (Opener::own(4), Opener::own(6));
        let stale = ledger.opened_by(loader, Opening::Recording, 0);
        assert_eq!(ledger.hold_sized("x", 1), None);
        for s in 0..50 {
            let l = ledger.opened_by(other, Opening::Recording, s);
            ledger.closed(l);
        }
        let d = Early::DEFAULT;
        assert_eq!(d.stale, EARLY_STALE_SUBMISSIONS);
        assert!(d.stale > d.after && d.stale < GIVE_UP_SUBMISSIONS, "between the early bound and the last resort");
        assert_eq!(ledger.give_up_early(d.stale, 2, d), None, "not past stale, its thread did not move on");
        assert_eq!(ledger.give_up_early(42949, 2, Early { stale: 0, ..d }), None, "0: as before");
        assert_eq!(ledger.give_up_early(42949, 1, d), None, "pressure under the bound");
        assert_eq!(d.deep, EARLY_DEEP_MOVED_ON);
        assert!(ledger.lists.pin(stale));
        assert_eq!(ledger.give_up_early(42949, 2, d), None, "claimed by a submission");
        assert!(ledger.lists.closed(stale));
        assert_eq!(ledger.due(42950), vec!["x"]);
        let again = ledger.opened_by(loader, Opening::Recording, 43000);
        assert_eq!(ledger.hold_sized("y", 1), None);
        assert_eq!(ledger.give_up_early(43001 + d.stale, 2, d), Some(again));
        assert_eq!(ledger.due(43002 + d.stale), vec!["y"]);
    }

    #[test]
    fn should_let_go_at_most_a_batch_of_what_is_due_oldest_first() {
        let lists = Lists::new();
        let mut waiting = Waiting::new();
        let l = lists.opened(Opener::own(0), Opening::Recording, 0);
        for i in 0..10u32 {
            assert!(waiting.hold(&lists, i, 10).is_none());
        }
        let young = lists.opened(Opener::own(1), Opening::Recording, 0);
        assert!(waiting.hold(&lists, 99, 10).is_none(), "waits for the young list too");
        lists.closed(l);
        let mut due = Vec::new();
        waiting.due_at_most(lists.oldest(), &mut due, 4);
        assert_eq!(due, vec![0, 1, 2, 3]);
        assert_eq!(waiting.bytes(), 70);
        due.clear();
        waiting.due_at_most(lists.oldest(), &mut due, 4);
        assert_eq!(due, vec![4, 5, 6, 7]);
        due.clear();
        waiting.due_at_most(lists.oldest(), &mut due, 4);
        assert_eq!(due, vec![8, 9], "never what the young list still fences");
        due.clear();
        waiting.due_at_most(lists.oldest(), &mut due, 4);
        assert!(due.is_empty());
        lists.closed(young);
        waiting.due_at_most(lists.oldest(), &mut due, 0);
        assert_eq!(due, vec![99]);
        assert_eq!(waiting.bytes(), 0);
    }

    #[test]
    fn should_never_give_up_a_claimed_list_and_refuse_to_claim_a_given_up_one() {
        const EARLY: Early = Early { after: 10, moved_on: 1, alarm_bytes: u64::MAX, pressure: 1, stale: 0, deep: 0 };
        let mut ledger = Ledger::new();
        let t = Opener::own(11);
        let claimed = ledger.opened_by(t, Opening::Recording, 0);
        assert_eq!(ledger.hold("x"), None);
        let l = ledger.opened_by(t, Opening::Recording, 1);
        ledger.closed(l);
        assert!(ledger.lists.pin(claimed));
        assert!(ledger.lists.pin(claimed), "claimed twice");
        assert_eq!(ledger.give_up_early(1000, 4, EARLY), None, "claimed: not the early path's");
        assert_eq!(ledger.give_up(100_000, 4, 100), None, "claimed: not the last resort's");
        assert!(!ledger.lists.give_up_close(claimed));
        assert!(ledger.due(1001).is_empty(), "still fenced by it");
        assert!(ledger.lists.closed(claimed));
        assert_eq!(ledger.due(1002), vec!["x"]);
        let abandoned = ledger.opened_by(t, Opening::Recording, 2000);
        assert_eq!(ledger.hold("y"), None);
        let l = ledger.opened_by(t, Opening::Recording, 2001);
        ledger.closed(l);
        assert_eq!(ledger.give_up_early(3000, 4, EARLY), Some(abandoned));
        assert!(!ledger.lists.pin(abandoned), "given up: the submission drops it");
        assert!(ledger.lists.pin(0), "no number: nothing to claim");
    }

    #[test]
    fn should_ignore_the_none_number() {
        let mut ledger: Ledger<u8> = Ledger::new();
        let n = ledger.opened(0);
        ledger.closed(0);
        assert_eq!(ledger.counts()[0], 1);
        ledger.closed(n);
        assert_eq!(ledger.counts()[0], 0);
    }

    #[test]
    fn should_find_the_oldest_list_out_across_shards() {
        let lists = Lists::new();
        let (three, seven) = (Opener::own(3), Opener::own(7));
        let a = lists.opened(three, Opening::Recording, 10);
        let b = lists.opened(seven, Opening::Recording, 11);
        let c = lists.opened(three, Opening::Recording, 12);
        assert_eq!(lists.out(), 3);
        assert_eq!(lists.oldest().map(|o| (o.token, o.at)), Some((a, 10)));
        lists.closed(a);
        lists.closed(a);
        assert_eq!(lists.out(), 2);
        assert_eq!(lists.oldest().map(|o| (o.token, o.at)), Some((b, 11)));
        lists.closed(b);
        assert_eq!(lists.oldest().map(|o| o.token), Some(c));
        lists.closed(c);
        assert_eq!((lists.out(), lists.oldest()), (0, None));
        assert!([a, b, c].iter().all(|&t| t != 0));
    }

    #[test]
    fn should_never_let_go_while_a_list_numbered_below_is_out_across_threads() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        const LISTS_EACH: usize = 3000;
        const OPENERS: usize = 3;
        let lists = Arc::new(Lists::new());
        let waiting: Arc<Mutex<Waiting<u64>>> = Arc::new(Mutex::new(Waiting::new()));
        let closed: Arc<Vec<AtomicBool>> = Arc::new((0..=OPENERS * LISTS_EACH + 1).map(|_| AtomicBool::new(false)).collect());
        let done = Arc::new(AtomicBool::new(false));
        let openers: Vec<_> = (0..OPENERS)
            .map(|i| {
                let (lists, closed) = (Arc::clone(&lists), Arc::clone(&closed));
                std::thread::spawn(move || {
                    let opener = Opener::own(i);
                    for _ in 0..LISTS_EACH {
                        let token = lists.opened(opener, Opening::Recording, 0);
                        std::thread::yield_now();
                        closed[(token >> SHARD_BITS) as usize].store(true, SeqCst);
                        lists.closed(token);
                    }
                })
            })
            .collect();
        let retirer = {
            let (lists, waiting, done) = (Arc::clone(&lists), Arc::clone(&waiting), Arc::clone(&done));
            std::thread::spawn(move || {
                while !done.load(SeqCst) {
                    let mut w = waiting.lock().unwrap();
                    let mark = lists.next();
                    let _ = w.hold(&lists, mark, 1);
                    drop(w);
                    std::thread::yield_now();
                }
            })
        };
        let submitter = {
            let (lists, waiting, closed, done) = (Arc::clone(&lists), Arc::clone(&waiting), Arc::clone(&closed), Arc::clone(&done));
            std::thread::spawn(move || {
                let (mut early, mut let_go) = (0u64, 0u64);
                let mut low = 1usize;
                let mut due = Vec::new();
                while !done.load(SeqCst) {
                    due.clear();
                    let mut w = waiting.lock().unwrap();
                    w.due(lists.oldest(), &mut due);
                    drop(w);
                    while low < closed.len() && closed[low].load(SeqCst) {
                        low += 1;
                    }
                    let_go += due.len() as u64;
                    early += due.iter().filter(|&&mark| (low as u64) < mark).count() as u64;
                    std::thread::yield_now();
                }
                (early, let_go)
            })
        };
        for o in openers {
            o.join().unwrap();
        }
        done.store(true, SeqCst);
        retirer.join().unwrap();
        let (early, let_go) = submitter.join().unwrap();
        assert_eq!(early, 0, "let go while a list numbered below its mark was out (of {let_go} let go)");
        assert_eq!(lists.out(), 0);
    }

    #[test]
    fn should_give_up_a_list_whose_thread_moved_on_deeply_at_any_pressure() {
        const EARLY: Early = Early { after: 10, moved_on: 4, alarm_bytes: u64::MAX, pressure: 2, stale: 0, deep: 64 };
        let mut ledger = Ledger::new();
        let a = Opener::own(0);
        let abandoned = ledger.opened_by(a, Opening::Recording, 0);
        assert_eq!(ledger.hold_sized("dead texture", 1 << 20), None);
        for s in 0..63 {
            let l = ledger.opened_by(a, Opening::Recording, s);
            ledger.closed(l);
        }
        assert_eq!(ledger.give_up_early(500, 0, EARLY), None, "moved on, not deeply, and no pressure");
        let l = ledger.opened_by(a, Opening::Recording, 63);
        ledger.closed(l);
        assert_eq!(ledger.give_up_early(5, 0, EARLY), None, "not past the early bound");
        assert_eq!(ledger.give_up_early(500, 0, Early { deep: 0, ..EARLY }), None, "0: pressure only, as before");
        assert_eq!(ledger.give_up_early(500, 0, EARLY), Some(abandoned), "its thread opened 64 lists since");
        assert_eq!(ledger.due(501), vec!["dead texture"]);
    }
}
