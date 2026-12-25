// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};
use std::sync::{Arc, OnceLock, RwLock};

use super::{LARGE, UNIT, objects};
use crate::diag::lock_waits::{self, Lock};
use crate::diag::turns::Turns;

#[cfg(test)]
pub(super) mod tests;

pub(super) const SWITCH: &str = "COROQ_PIECES_READ_APART";
const PLACE: u64 = 1 << 16;
const PLACES: usize = (LARGE / PLACE) as usize;

static TURNS: Turns = Turns::of(SWITCH);

fn wanted(asked: Option<&str>) -> bool {
    asked.map(str::trim) != Some("0")
}

fn kept() -> bool {
    static KEPT: OnceLock<bool> = OnceLock::new();
    *KEPT.get_or_init(|| {
        let on = wanted(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on,
            "pieces: a thread that records the image finds a piece {} ({SWITCH}=0: behind that lock; \
             COROQ_TURNS={SWITCH}:1 compares both)",
            if on {
                "by its place, in a table apart, knows at once a buffer that has none, and never waits for a thread \
                 that loads"
            } else {
                "behind the lock of them all"
            }
        );
        on
    })
}

pub(super) fn on() -> bool {
    kept() && TURNS.on()
}

#[derive(Default)]
pub(super) struct Marks {
    read: AtomicBool,
    lately: AtomicBool,
    written: AtomicBool,
}

fn set(mark: &AtomicBool) {
    if !mark.load(Relaxed) {
        mark.store(true, Relaxed);
    }
}

impl Marks {
    pub(super) fn new(written: bool) -> Arc<Marks> {
        Arc::new(Marks { written: written.into(), ..Marks::default() })
    }

    pub(super) fn read_by_the_layer(&self) {
        set(&self.read);
        set(&self.lately);
    }

    pub(super) fn filled(&self) {
        set(&self.lately);
    }

    pub(super) fn write(&self) {
        self.written.store(true, Release);
    }

    pub(super) fn read(&self) -> bool {
        self.read.load(Relaxed)
    }

    pub(super) fn written(&self) -> bool {
        self.written.load(Acquire)
    }

    pub(super) fn lately_since(&self) -> bool {
        self.lately.swap(false, Relaxed)
    }
}

struct Standing {
    from: u64,
    to: u64,
    system: u64,
    marks: Arc<Marks>,
}

type Place = RwLock<Vec<Standing>>;

struct Table {
    base: u64,
    slots: Box<[OnceLock<Box<[Place]>>]>,
}

impl Table {
    fn new(base: u64, len: u64) -> Table {
        Table { base, slots: (0..len / LARGE).map(|_| OnceLock::new()).collect() }
    }

    fn place(&self, address: u64) -> Option<&Place> {
        let place = (address.checked_sub(self.base)? / PLACE) as usize;
        self.slots.get(place / PLACES)?.get()?.get(place % PLACES)
    }

    fn each(&self, from: u64, len: u64, mut change: impl FnMut(&mut Vec<Standing>)) {
        let Some(from) = from.checked_sub(self.base) else { return };
        for place in (from / PLACE) as usize..(from + len.max(UNIT)).div_ceil(PLACE) as usize {
            let Some(slot) = self.slots.get(place / PLACES) else { return };
            let places = slot.get_or_init(|| (0..PLACES).map(|_| Place::default()).collect());
            change(&mut lock_waits::write(Lock::PiecePlaces, &places[place % PLACES]));
        }
    }

    fn stands(&self, from: u64, len: u64, system: u64, marks: &Arc<Marks>) {
        self.each(from, len, |there| {
            there.retain(|piece| piece.from != from);
            there.push(Standing { from, to: from + len.max(UNIT), system, marks: marks.clone() });
        });
    }

    fn leaves(&self, from: u64, len: u64) {
        self.each(from, len, |there| there.retain(|piece| piece.from != from));
    }

    fn at<T>(&self, address: u64, of: impl FnOnce(u64, &Marks) -> T) -> Option<T> {
        let there = lock_waits::read(Lock::PiecePlaces, self.place(address)?);
        let nearest = there.iter().filter(|piece| piece.from <= address).max_by_key(|piece| piece.from)?;
        (address < nearest.to).then(|| of(nearest.system + (address - nearest.from), &nearest.marks))
    }
}

static TABLE: AtomicPtr<Table> = AtomicPtr::new(std::ptr::null_mut());

pub(super) fn opened(base: u64, len: u64) {
    if kept() {
        TABLE.store(Box::leak(Box::new(Table::new(base, len))), Release);
    }
}

fn table() -> Option<&'static Table> {
    unsafe { TABLE.load(Acquire).as_ref() }
}

pub(super) fn stands(from: u64, len: u64, system: usize, marks: &Arc<Marks>) {
    if let Some(table) = table() {
        table.stands(from, len, system as u64, marks);
    }
}

pub(super) fn leaves(from: u64, len: u64) {
    if let Some(table) = table() {
        table.leaves(from, len);
    }
}

const BY_PLACE: usize = 0;
const BEHIND: usize = 1;
const UNLIKE: usize = 2;
const WITHOUT_ONE: usize = 3;
static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(super) fn at<T>(address: u64, of: impl FnOnce(u64, &Marks) -> T) -> Option<T> {
    COUNT[BY_PLACE].fetch_add(1, Relaxed);
    table()?.at(address, of)
}

pub(super) fn compared(address: u64, found: Option<(u64, &Marks)>) {
    if !kept() {
        return;
    }
    COUNT[BEHIND].fetch_add(1, Relaxed);
    let alike = |system, marks: &Marks| found.is_some_and(|(of, by)| of == system && std::ptr::eq(by, marks));
    if !table().and_then(|table| table.at(address, alike)).unwrap_or(found.is_none()) {
        unlike("the table by place", address);
    }
}

pub(super) fn has_none() {
    COUNT[WITHOUT_ONE].fetch_add(1, Relaxed);
}

pub(super) fn compared_object(object: usize, has_one: bool) {
    if has_one && kept() && !objects::may_have_one(object) {
        unlike("the count of the buffers with a piece", object as u64);
    }
}

fn unlike(what: &str, address: u64) {
    let times = COUNT[UNLIKE].fetch_add(1, Relaxed) + 1;
    if times.is_power_of_two() {
        tracing::warn!(
            times,
            address = format_args!("{address:#x}"),
            "pieces: {what} does not say what the pieces themselves say (expected never; {SWITCH})"
        );
    }
}

pub(crate) fn line() {
    static SAID: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
    if !kept() {
        return;
    }
    let [by_place, behind, unlike, without] = COUNT.each_ref().map(|n| n.load(Relaxed));
    let since = |said: &AtomicU64, now: u64| now.wrapping_sub(said.swap(now, Relaxed));
    tracing::info!(
        "pieces the image looked for since the last line: {} by their place, without the lock of them all; {} behind it, \
         and compared with the table by place; unlike since the start: {unlike} (expected 0); buffers made or ended \
         without a piece, and without that lock: {} ({SWITCH})",
        since(&SAID[BY_PLACE], by_place),
        since(&SAID[BEHIND], behind),
        since(&SAID[2], without),
    );
}
