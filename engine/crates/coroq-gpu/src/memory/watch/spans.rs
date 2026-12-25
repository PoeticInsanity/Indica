// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::OnceCell;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::diag::stall::Doing;

const SLOTS: usize = 64;
const TOLD: usize = 6;

pub(super) struct List {
    next: u64,
    reads: Vec<(u64, usize, usize)>,
    changes: Vec<(u64, usize, usize, bool)>,
    waiting: usize,
}

impl List {
    pub(super) fn changing(&self, at: usize) -> bool {
        self.changes.iter().any(|c| c.1 <= at && at < c.2)
    }

    fn change_meets(&self, from: usize, to: usize) -> bool {
        self.changes.iter().any(|c| meet(c.1, c.2, from, to))
    }

    fn begin(&mut self, id: u64) {
        if let Some(change) = self.changes.iter_mut().find(|c| c.0 == id) {
            change.3 = true;
        }
    }
}

#[repr(align(128))]
pub(super) struct Slot {
    from: AtomicUsize,
    to: AtomicUsize,
    taken: AtomicBool,
    orphan: AtomicBool,
}

impl Slot {
    const fn new() -> Slot {
        Slot {
            from: AtomicUsize::new(0),
            to: AtomicUsize::new(0),
            taken: AtomicBool::new(false),
            orphan: AtomicBool::new(false),
        }
    }

    fn take(&self) -> bool {
        !self.taken.load(Ordering::Relaxed)
            && self.taken.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_ok()
    }

    fn give_back(&self) {
        self.taken.store(false, Ordering::Release);
    }

    fn busy(&self) -> bool {
        self.to.load(Ordering::Relaxed) != 0
    }

    fn thread_ends(&self) {
        if self.busy() {
            self.orphan.store(true, Ordering::Relaxed);
        } else {
            self.give_back();
        }
    }

    fn range(&self) -> Option<(usize, usize)> {
        let to = self.to.load(Ordering::SeqCst);
        (to != 0).then(|| (self.from.load(Ordering::Acquire), to))
    }
}

#[repr(align(128))]
struct Registered(AtomicUsize);

pub(super) struct Spans {
    list: Mutex<List>,
    left: Condvar,
    changes: Registered,
    slots: [Slot; SLOTS],
}

pub(super) static SPANS: Spans = Spans::new();

struct Owner(&'static Slot);

impl Drop for Owner {
    fn drop(&mut self) {
        self.0.thread_ends();
    }
}

thread_local! {
    static OWN: OnceCell<Owner> = const { OnceCell::new() };
}

pub(super) fn own_slot() -> Option<&'static Slot> {
    OWN.try_with(|own| match own.get() {
        Some(owner) => Some(owner.0),
        None => {
            let slot = SPANS.slots.iter().find(|slot| slot.take())?;
            let _ = own.set(Owner(slot));
            Some(slot)
        }
    })
    .ok()
    .flatten()
}

fn meet(a: usize, b: usize, c: usize, d: usize) -> bool {
    a < d && c < b
}

impl Spans {
    const fn new() -> Spans {
        Spans {
            list: Mutex::new(List { next: 0, reads: Vec::new(), changes: Vec::new(), waiting: 0 }),
            left: Condvar::new(),
            changes: Registered(AtomicUsize::new(0)),
            slots: [const { Slot::new() }; SLOTS],
        }
    }

    pub(super) fn list(&self) -> MutexGuard<'_, List> {
        self.list.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn wait<'a>(&'a self, list: MutexGuard<'a, List>, what: Doing, at: usize) -> MutexGuard<'a, List> {
        self.wait_until(list, what, at, None)
    }

    fn wait_until<'a>(
        &'a self,
        mut list: MutexGuard<'a, List>,
        what: Doing,
        at: usize,
        until: Option<Instant>,
    ) -> MutexGuard<'a, List> {
        let _noted = crate::diag::stall::doing(what, at as u64);
        list.waiting += 1;
        let mut list = match until.map(|until| until.saturating_duration_since(Instant::now())) {
            None => self.left.wait(list).unwrap_or_else(|e| e.into_inner()),
            Some(left) => self.left.wait_timeout(list, left).unwrap_or_else(|e| e.into_inner()).0,
        };
        list.waiting -= 1;
        list
    }

    pub(super) fn read(&'static self, slot: Option<&'static Slot>, from: usize, to: usize) -> Read {
        if let Some(own) = slot.and_then(|slot| self.read_in(slot, from, to)) {
            return Read::Own(own);
        }
        let mut list = self.list();
        while list.change_meets(from, to) {
            list = self.wait(list, Doing::ReadingWait, from);
        }
        Read::Listed(self.enlist(&mut list, from, to))
    }

    pub(super) fn read_now(&'static self, slot: Option<&'static Slot>, from: usize, to: usize) -> Option<Read> {
        if let Some(own) = slot.and_then(|slot| self.read_in(slot, from, to)) {
            return Some(Read::Own(own));
        }
        let mut list = self.list();
        if list.change_meets(from, to) {
            return None;
        }
        Some(Read::Listed(self.enlist(&mut list, from, to)))
    }

    fn enlist(&'static self, list: &mut List, from: usize, to: usize) -> Entry {
        list.next += 1;
        list.reads.push((list.next, from, to));
        Entry { spans: self, id: list.next, change: false }
    }

    fn read_in(&'static self, slot: &'static Slot, from: usize, to: usize) -> Option<OwnRead> {
        if to <= from || self.changes.0.load(Ordering::Relaxed) != 0 || slot.busy() {
            return None;
        }
        self.publish(slot, from, to)
    }

    fn publish(&'static self, slot: &'static Slot, from: usize, to: usize) -> Option<OwnRead> {
        slot.from.store(from, Ordering::Release);
        slot.to.store(to, Ordering::SeqCst);
        let read = OwnRead { spans: self, slot, _here: PhantomData };
        (self.changes.0.load(Ordering::SeqCst) == 0).then_some(read)
    }

    fn busy(&self, list: &List, from: usize, to: usize) -> bool {
        list.reads.iter().any(|r| meet(r.1, r.2, from, to))
            || self.slots.iter().filter_map(Slot::range).any(|r| meet(r.0, r.1, from, to))
            || list.changes.iter().any(|c| c.3 && meet(c.1, c.2, from, to))
    }

    pub(super) fn change(&'static self, from: usize, to: usize) -> Entry {
        let entry = self.register(from, to);
        let mut list = self.list();
        while self.busy(&list, from, to) {
            list = self.wait(list, Doing::ChangeWait, from);
        }
        list.begin(entry.id);
        drop(list);
        entry
    }

    pub(super) fn change_within(&'static self, from: usize, to: usize, most: Duration) -> Option<Entry> {
        let until = Instant::now() + most;
        let entry = self.register(from, to);
        let mut list = self.list();
        while self.busy(&list, from, to) {
            if Instant::now() >= until {
                return None;
            }
            list = self.wait_until(list, Doing::ChangeWait, from, Some(until));
        }
        list.begin(entry.id);
        drop(list);
        Some(entry)
    }

    pub(super) fn changing_over(&self, from: usize, to: usize) -> bool {
        self.changes.0.load(Ordering::SeqCst) != 0 && self.list().change_meets(from, to)
    }

    pub(super) fn ended_over(&self, from: usize, to: usize) -> bool {
        if self.changes.0.load(Ordering::SeqCst) == 0 {
            return false;
        }
        let begun = |list: &List| list.changes.iter().any(|c| c.3 && meet(c.1, c.2, from, to));
        let mut list = self.list();
        let waits = begun(&list);
        while begun(&list) {
            list = self.wait(list, Doing::ReadingWait, from);
        }
        waits
    }

    fn register(&'static self, from: usize, to: usize) -> Entry {
        let mut list = self.list();
        list.next += 1;
        let id = list.next;
        list.changes.push((id, from, to, false));
        self.changes.0.fetch_add(1, Ordering::SeqCst);
        Entry { spans: self, id, change: true }
    }

    pub(super) fn state(&self) -> String {
        let own: Vec<(usize, usize)> = self.slots.iter().filter_map(Slot::range).collect();
        let slots = format!("{} in threads' slots (first {:x?})", own.len(), &own[..own.len().min(TOLD)]);
        match self.list.try_lock() {
            Ok(list) => format!(
                "reads in place {} (first {:x?}) and {slots}, changes of mapping {:x?}, threads waiting {}",
                list.reads.len(),
                list.reads.iter().take(TOLD).collect::<Vec<_>>(),
                list.changes.iter().take(TOLD).collect::<Vec<_>>(),
                list.waiting
            ),
            Err(_) => format!("the spans' lock held, reads in place {slots}"),
        }
    }
}

pub(super) struct Entry {
    spans: &'static Spans,
    id: u64,
    change: bool,
}

impl Drop for Entry {
    fn drop(&mut self) {
        let mut list = self.spans.list();
        if self.change {
            list.changes.retain(|c| c.0 != self.id);
            self.spans.changes.0.fetch_sub(1, Ordering::SeqCst);
        } else if let Some(i) = list.reads.iter().position(|r| r.0 == self.id) {
            list.reads.swap_remove(i);
        }
        if list.waiting > 0 {
            self.spans.left.notify_all();
        }
    }
}

pub(super) struct OwnRead {
    spans: &'static Spans,
    slot: &'static Slot,
    _here: PhantomData<*const ()>,
}

impl Drop for OwnRead {
    fn drop(&mut self) {
        self.slot.to.store(0, Ordering::SeqCst);
        if self.spans.changes.0.load(Ordering::SeqCst) != 0 {
            let list = self.spans.list();
            if list.waiting > 0 {
                self.spans.left.notify_all();
            }
        }
        if self.slot.orphan.load(Ordering::Relaxed) {
            self.slot.orphan.store(false, Ordering::Relaxed);
            self.slot.give_back();
        }
    }
}

#[allow(dead_code)]
pub(super) enum Read {
    Listed(Entry),
    Own(OwnRead),
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicU32, AtomicU64};

    fn spans() -> &'static Spans {
        Box::leak(Box::new(Spans::new()))
    }

    fn slot(spans: &'static Spans, i: usize) -> Option<&'static Slot> {
        assert!(spans.slots[i].take());
        Some(&spans.slots[i])
    }

    fn until_waiting(spans: &'static Spans, threads: usize) {
        while spans.list().waiting < threads {
            std::thread::yield_now();
        }
    }

    fn at_rest(spans: &'static Spans) {
        let list = spans.list();
        assert!(list.reads.is_empty() && list.changes.is_empty());
        assert_eq!(list.waiting, 0);
        assert_eq!(spans.changes.0.load(Ordering::SeqCst), 0);
        assert!(spans.slots.iter().all(|s| s.range().is_none()));
    }

    #[test]
    fn a_read_in_a_slot_takes_no_place_in_the_list() {
        let spans = spans();
        let own = slot(spans, 0);
        let held = spans.list();
        let read = spans.read(own, 0x1000, 0x2000);
        assert!(matches!(read, Read::Own(_)), "begun with the list's lock held by another");
        drop(read);
        assert!(spans.read_now(own, 0x1000, 0x2000).is_some_and(|r| matches!(r, Read::Own(_))));
        drop(held);
        at_rest(spans);
    }

    #[test]
    fn a_change_waits_for_a_read_in_a_slot_over_its_bytes() {
        let spans = spans();
        let read = spans.read(slot(spans, 3), 0x1000, 0x2000);
        drop(spans.change(0x2000, 0x3000));
        drop(spans.change(0, 0x1000));
        let begun = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                let change = spans.change(0x1fff, 0x3000);
                begun.store(true, Ordering::SeqCst);
                drop(change);
            });
            until_waiting(spans, 1);
            assert!(!begun.load(Ordering::SeqCst), "the change went ahead of a read under way");
            drop(read);
        });
        assert!(begun.load(Ordering::SeqCst));
        at_rest(spans);
    }

    #[test]
    fn a_change_registered_after_the_first_look_turns_the_read_back() {
        let spans = spans();
        let own = slot(spans, 0).unwrap();
        let change = spans.register(0x9000, 0xa000);
        assert!(spans.publish(own, 0x1000, 0x2000).is_none());
        assert!(!own.busy(), "a read turned back leaves its slot");
        assert!(matches!(spans.read(Some(own), 0x1000, 0x2000), Read::Listed(_)));
        drop(change);
        assert!(matches!(spans.read(Some(own), 0x1000, 0x2000), Read::Own(_)));
        at_rest(spans);
    }

    #[test]
    fn a_read_turned_back_wakes_the_change_that_saw_it() {
        let spans = spans();
        let own = slot(spans, 0).unwrap();
        own.from.store(0x1000, Ordering::Release);
        own.to.store(0x2000, Ordering::SeqCst);
        std::thread::scope(|s| {
            s.spawn(|| drop(spans.change(0x1000, 0x2000)));
            until_waiting(spans, 1);
            drop(OwnRead { spans, slot: own, _here: PhantomData });
        });
        at_rest(spans);
    }

    #[test]
    fn no_read_begins_over_a_change_and_others_go_on() {
        let spans = spans();
        let (here, there) = (slot(spans, 0), slot(spans, 1));
        let change = spans.change(0x1000, 0x2000);
        assert!(spans.read_now(here, 0x1800, 0x2800).is_none());
        assert!(spans.read_now(here, 0x2000, 0x2800).is_some_and(|r| matches!(r, Read::Listed(_))));
        let begun = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                let read = spans.read(there, 0x1800, 0x2800);
                begun.store(true, Ordering::SeqCst);
                drop(read);
            });
            until_waiting(spans, 1);
            assert!(!begun.load(Ordering::SeqCst), "a read began under a change");
            drop(change);
        });
        assert!(begun.load(Ordering::SeqCst));
        at_rest(spans);
    }

    #[test]
    fn a_second_read_by_one_thread_goes_to_the_list() {
        let spans = spans();
        let own = slot(spans, 0);
        let first = spans.read(own, 0x1000, 0x2000);
        let second = spans.read(own, 0x4000, 0x5000);
        assert!(matches!(second, Read::Listed(_)));
        drop(first);
        std::thread::scope(|s| {
            s.spawn(|| drop(spans.change(0x4000, 0x5000)));
            until_waiting(spans, 1);
            drop(second);
        });
        assert!(matches!(spans.read(None, 0x1000, 0x2000), Read::Listed(_)), "a thread with no slot");
        assert!(matches!(spans.read(own, 0x1000, 0x1000), Read::Listed(_)), "an empty read");
        at_rest(spans);
    }

    #[test]
    fn a_change_given_up_while_it_waits_leaves_no_trace() {
        let spans = spans();
        let own = slot(spans, 0);
        let read = spans.read(own, 0x1000, 0x2000);
        drop(spans.register(0x1000, 0x2000));
        drop(read);
        at_rest(spans);
        assert!(matches!(spans.read(own, 0x1000, 0x2000), Read::Own(_)));
    }

    #[test]
    fn a_change_that_may_not_wait_long_gives_up_and_lets_the_others_read() {
        let spans = spans();
        let own = slot(spans, 0);
        let read = spans.read(own, 0x1000, 0x2000);
        let began = Instant::now();
        assert!(spans.change_within(0x1fff, 0x3000, Duration::from_millis(5)).is_none());
        assert!(began.elapsed() >= Duration::from_millis(5));
        assert!(!spans.changing_over(0x1000, 0x3000), "no trace of it");
        assert!(spans.change_within(0x2000, 0x3000, Duration::ZERO).is_some(), "beside it, at once");
        drop(read);
        let change = spans.change_within(0x1fff, 0x3000, Duration::ZERO).expect("no one reads any more");
        assert!(spans.read_now(own, 0x2000, 0x2800).is_none());
        drop(change);
        at_rest(spans);
    }

    #[test]
    fn a_slot_is_freed_when_its_thread_and_its_read_have_ended() {
        let spans = spans();
        let own = slot(spans, 0).unwrap();
        drop(Owner(own));
        assert!(own.take(), "freed with its thread");
        let read = spans.read(Some(own), 0x1000, 0x2000);
        drop(Owner(own));
        assert!(!own.take(), "still read in after its thread's end");
        drop(read);
        assert!(own.take(), "freed with the read that outlived the thread");
        assert!(!own.orphan.load(Ordering::SeqCst));
        at_rest(spans);
    }

    #[test]
    fn the_slots_of_ended_threads_are_taken_again() {
        for _ in 0..4 * SLOTS {
            let found = std::thread::spawn(|| own_slot().is_some()).join().unwrap();
            assert!(found, "ended threads kept their slots");
        }
    }

    fn together(mine: &AtomicUsize, other: &AtomicUsize, round: usize) {
        mine.store(round, Ordering::Release);
        let mut waited = 0;
        while other.load(Ordering::Acquire) < round {
            waited += 1;
            if waited % 1024 == 0 {
                std::thread::yield_now();
            } else {
                std::hint::spin_loop();
            }
        }
    }

    #[test]
    fn a_read_and_a_change_begun_together_keep_apart_and_both_end() {
        const ROUNDS: usize = 20_000;
        let spans = spans();
        let slot = slot(spans, 0);
        let at: &'static [AtomicUsize; 2] = Box::leak(Box::new([const { AtomicUsize::new(0) }; 2]));
        let gone: &'static AtomicU32 = Box::leak(Box::new(AtomicU32::new(0)));
        let (reader, ended) = std::sync::mpsc::channel();
        let changer = reader.clone();
        std::thread::spawn(move || {
            for round in 1..=ROUNDS {
                together(&at[0], &at[1], round);
                for i in 0..round * 7 % 64 {
                    std::hint::black_box(i);
                }
                let read = spans.read(slot, 0x1000, 0x2000);
                for _ in 0..16 {
                    assert_eq!(gone.load(Ordering::Relaxed), 0, "read while its mapping changed");
                    std::hint::spin_loop();
                }
                drop(read);
            }
            let _ = reader.send(());
        });
        std::thread::spawn(move || {
            for round in 1..=ROUNDS {
                together(&at[1], &at[0], round);
                for i in 0..round * 5 % 64 {
                    std::hint::black_box(i);
                }
                let change = spans.change(0x1000, 0x2000);
                gone.store(1, Ordering::Relaxed);
                for _ in 0..16 {
                    std::hint::spin_loop();
                }
                gone.store(0, Ordering::Relaxed);
                drop(change);
            }
            let _ = changer.send(());
        });
        for _ in 0..2 {
            let end = ended.recv_timeout(std::time::Duration::from_secs(60));
            assert!(end.is_ok(), "a read met a change, or one still waits for the other's end");
        }
        at_rest(spans);
    }

    #[test]
    fn a_change_never_misses_the_end_of_the_read_it_waits_for() {
        const ROUNDS: usize = 20_000;
        let spans = spans();
        let slot = slot(spans, 0);
        let at: &'static [AtomicUsize; 2] = Box::leak(Box::new([const { AtomicUsize::new(0) }; 2]));
        let (reader, ended) = std::sync::mpsc::channel();
        let changer = reader.clone();
        std::thread::spawn(move || {
            for round in 1..=ROUNDS {
                let read = spans.read(slot, 0x1000, 0x2000);
                together(&at[0], &at[1], 2 * round - 1);
                for _ in 0..round % 8 {
                    std::hint::spin_loop();
                }
                drop(read);
                together(&at[0], &at[1], 2 * round);
            }
            let _ = reader.send(());
        });
        std::thread::spawn(move || {
            for round in 1..=ROUNDS {
                together(&at[1], &at[0], 2 * round - 1);
                for _ in 0..round / 8 % 8 {
                    std::hint::spin_loop();
                }
                drop(spans.change(0x1000, 0x2000));
                together(&at[1], &at[0], 2 * round);
            }
            let _ = changer.send(());
        });
        for _ in 0..2 {
            let end = ended.recv_timeout(std::time::Duration::from_secs(60));
            assert!(end.is_ok(), "a change still waits for a read that has ended");
        }
        at_rest(spans);
    }

    struct Ended<'a>(&'a AtomicUsize);

    impl Drop for Ended<'_> {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn reads_and_changes_never_overlap_under_contention() {
        const PAGES: usize = 8;
        const READERS: usize = 6;
        const CHANGERS: usize = 2;
        let spans = spans();
        let gone: [AtomicU32; PAGES] = [const { AtomicU32::new(0) }; PAGES];
        let (own, listed) = (AtomicU64::new(0), AtomicU64::new(0));
        let changers = AtomicUsize::new(CHANGERS);
        let start = Barrier::new(READERS + CHANGERS);
        std::thread::scope(|s| {
            for r in 0..READERS {
                let (gone, own, listed, changers, start) = (&gone, &own, &listed, &changers, &start);
                s.spawn(move || {
                    let slot = slot(spans, r);
                    start.wait();
                    let mut i = r;
                    while changers.load(Ordering::Relaxed) != 0 {
                        i = i.wrapping_add(1);
                        let (first, last) = (i % PAGES, (i % PAGES + 1 + i / PAGES % 3).min(PAGES));
                        let read = if i % 5 == 0 {
                            let Some(read) = spans.read_now(slot, first << 12, last << 12) else { continue };
                            read
                        } else {
                            spans.read(slot, first << 12, last << 12)
                        };
                        for _ in 0..32 {
                            for page in &gone[first..last] {
                                assert_eq!(page.load(Ordering::Relaxed), 0, "read while its mapping changed");
                            }
                            std::hint::spin_loop();
                        }
                        let way = if matches!(read, Read::Own(_)) { own } else { listed };
                        way.fetch_add(1, Ordering::Relaxed);
                        drop(read);
                    }
                });
            }
            for c in 0..CHANGERS {
                let (gone, changers, start) = (&gone, &changers, &start);
                s.spawn(move || {
                    let _ended = Ended(changers);
                    start.wait();
                    for i in 0..20_000 {
                        let (first, last) = ((i + c * 3) % PAGES, ((i + c * 3) % PAGES + 2).min(PAGES));
                        let change = spans.change(first << 12, last << 12);
                        for page in &gone[first..last] {
                            assert_eq!(page.fetch_add(1, Ordering::Relaxed), 0, "two changes at once");
                        }
                        std::hint::spin_loop();
                        for page in &gone[first..last] {
                            page.fetch_sub(1, Ordering::Relaxed);
                        }
                        drop(change);
                        for _ in 0..i % 1000 {
                            std::hint::spin_loop();
                        }
                    }
                });
            }
        });
        at_rest(spans);
        assert!(own.load(Ordering::Relaxed) > 0, "no read ever began in a slot");
        assert!(listed.load(Ordering::Relaxed) > 0, "no read ever went to the list");
    }
}
