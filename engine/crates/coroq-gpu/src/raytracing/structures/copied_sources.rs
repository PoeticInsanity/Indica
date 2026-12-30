// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{
    AtomicBool, AtomicU64, AtomicUsize,
    Ordering::{AcqRel, Acquire, Relaxed, Release},
};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

use super::top_visibility::list_of;
use super::{SlabRange, lock_records};
use crate::host::HostList;

const HELD: &str = "COROQ_RT_COPY_SOURCES_HELD";
const COUNT: &str = "COROQ_RT_COPY_SOURCES_COUNTED";
const LINE_EVERY: u64 = 5;

#[derive(Clone, Copy)]
struct Switches {
    held: bool,
    counted: bool,
}

fn switches() -> Switches {
    static SWITCHES: OnceLock<Switches> = OnceLock::new();
    *SWITCHES.get_or_init(|| {
        let held = std::env::var(HELD).map_or(true, |v| v.trim() != "0");
        let counted = std::env::var(COUNT).is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            held,
            counted,
            "host ray tracing: the range of a slab that a copy reads {} ({HELD}); how many copies read one is said {} ({COUNT})",
            if held {
                "is not given to another structure until the list of the copy has run"
            } else {
                "can be given to another structure as soon as the name of the copy's source ends"
            },
            if counted { "every 5 s" } else { "when the name of a source ends before the list of its copy is sent" }
        );
        Switches { held, counted }
    })
}

struct Read {
    name: u64,
    list: u64,
    range: Weak<SlabRange>,
    gpu: u64,
    len: u64,
    given: AtomicBool,
    written: AtomicBool,
    sent: AtomicBool,
}

static READS: Mutex<Vec<Arc<Read>>> = Mutex::new(Vec::new());
static OPEN: AtomicUsize = AtomicUsize::new(0);

fn reads() -> MutexGuard<'static, Vec<Arc<Read>>> {
    READS.lock().unwrap_or_else(|e| e.into_inner())
}

impl Read {
    fn meets(&self, list: u64, range: &Arc<SlabRange>) -> bool {
        self.list != list
            && self.gpu < range.gpu + range.len
            && range.gpu < self.gpu + self.len
            && !std::ptr::eq(self.range.as_ptr(), Arc::as_ptr(range))
    }

    fn stands(&self) -> bool {
        let records = lock_records();
        let now = records.as_ref().and_then(|m| m.get(&self.name)).and_then(|s| s.lease.as_ref());
        now.is_some_and(|now| std::ptr::eq(self.range.as_ptr(), Arc::as_ptr(now)))
    }

    fn over(&self) {
        let mut reads = reads();
        reads.retain(|read| !std::ptr::eq(Arc::as_ptr(read), self));
        OPEN.store(reads.len(), Release);
    }

    fn sent(&self) {
        if self.sent.swap(true, AcqRel) {
            return;
        }
        self.over();
        let (ended, given, written) = (!self.stands(), self.given.load(Acquire), self.written.load(Acquire));
        let mut counts = counts();
        counts.copies += 1;
        counts.ended += u64::from(ended);
        counts.given += u64::from(given);
        counts.written += u64::from(written);
        let due = |new: bool, all: u64| new && all.is_power_of_two();
        if due(ended, counts.ended) || due(given, counts.given) || due(written, counts.written) {
            counts.say();
        }
    }
}

struct Reading(Arc<Read>);

impl Reading {
    fn sent(&self) {
        self.0.sent();
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        if !self.0.sent.load(Acquire) {
            self.0.over();
        }
    }
}

pub(super) fn read(l: &HostList, name: u64, range: &Arc<SlabRange>) {
    if switches().held {
        l.hold(Box::new(range.clone()));
    }
    let read = Arc::new(Read {
        name,
        list: list_of(l),
        range: Arc::downgrade(range),
        gpu: range.gpu,
        len: range.len,
        given: AtomicBool::new(false),
        written: AtomicBool::new(false),
        sent: AtomicBool::new(false),
    });
    {
        let mut reads = reads();
        reads.push(read.clone());
        OPEN.store(reads.len(), Release);
    }
    let reading = Reading(read);
    l.defer_host(move || reading.sent());
}

pub(super) fn taken(l: &HostList, range: &Arc<SlabRange>) {
    if OPEN.load(Acquire) == 0 {
        return;
    }
    let list = list_of(l);
    let met: Vec<Arc<Read>> = reads().iter().filter(|read| read.meets(list, range)).cloned().collect();
    for read in met {
        read.given.store(true, Release);
        l.defer_host(move || read.written.store(true, Release));
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Counts {
    copies: u64,
    ended: u64,
    given: u64,
    written: u64,
}

static COUNTS: Mutex<Counts> = Mutex::new(Counts { copies: 0, ended: 0, given: 0, written: 0 });

fn counts() -> MutexGuard<'static, Counts> {
    COUNTS.lock().unwrap_or_else(|e| e.into_inner())
}

impl Counts {
    fn say(&self) {
        let Counts { copies, ended, given, written } = *self;
        let held = switches().held;
        tracing::info!(
            copies,
            ended,
            given,
            written,
            held,
            "host ray tracing: copies of a structure that lies in a slab, since the start; ended: the name of the source \
             ended before the list of the copy was sent; given: its range went to another structure by then; written: \
             that one was built by a list sent first, and the copy took it for the source ({HELD}={}, {COUNT})",
            u8::from(held)
        );
    }
}

pub(crate) fn second() {
    static SECONDS: AtomicU64 = AtomicU64::new(0);
    if switches().counted && (SECONDS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
        counts().say();
    }
}

#[cfg(test)]
pub(crate) fn counted_for_test() -> [u64; 4] {
    let Counts { copies, ended, given, written } = *counts();
    [copies, ended, given, written]
}

#[cfg(test)]
pub(crate) fn open_for_test() -> usize {
    OPEN.load(Acquire)
}

#[cfg(test)]
pub(crate) fn free_for_test(place: u64) -> bool {
    let slabs = super::lock_slabs();
    slabs.by_id.values().any(|slab| slab.free.0.iter().any(|(at, len)| (slab.gpu + at..slab.gpu + at + len).contains(&place)))
}
