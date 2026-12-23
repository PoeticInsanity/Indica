// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::Notes;
use crate::device::object::This;

thread_local! {
    static ASKED: Cell<Option<bool>> = const { Cell::new(None) };
    static DICE: Cell<u64> = const { Cell::new(0x9E37_79B9_7F4A_7C15) };
}

static SLOWED: AtomicBool = AtomicBool::new(false);
static SIZED: Mutex<BTreeMap<usize, Vec<(u32, u64)>>> = Mutex::new(BTreeMap::new());

pub(super) fn asked() -> Option<bool> {
    ASKED.get()
}

pub(super) fn between() {
    if SLOWED.load(Relaxed) {
        let mut dice = DICE.get();
        pause(&mut dice);
        DICE.set(dice);
    }
}

pub(crate) fn made_as<R>(noted: bool, make: impl FnOnce() -> R) -> R {
    SLOWED.store(true, Relaxed);
    let before = ASKED.replace(Some(noted));
    let made = make();
    ASKED.set(before);
    made
}

pub(crate) fn here(noted: bool) {
    super::HERE.set(noted);
}

pub(crate) fn pause(dice: &mut u64) {
    *dice ^= *dice << 13;
    *dice ^= *dice >> 7;
    *dice ^= *dice << 17;
    match (*dice >> 32) % 32 {
        0 => std::thread::sleep(std::time::Duration::from_micros(50)),
        1..=3 => std::thread::yield_now(),
        4..=7 => (0..(*dice >> 40) % 4000).for_each(|_| std::hint::spin_loop()),
        _ => {}
    }
}

pub(crate) fn owes(list: This) -> bool {
    super::of(list).is_some_and(|notes| Notes::owes(notes))
}

pub(crate) fn changed() -> [u64; 2] {
    [super::N::Changed, super::N::Rewritten].map(super::counts::of)
}

pub(crate) fn begun() -> u64 {
    super::counts::of(super::N::Lists)
}

pub(crate) fn ends() -> u64 {
    super::counts::of(super::N::Ends)
}

pub(crate) fn sized(list: This, slot: u32, size: u64) {
    if SLOWED.load(Relaxed) {
        SIZED.lock().unwrap().entry(list as usize).or_default().push((slot, size));
    }
}

pub(crate) fn sizes(lists: &[This]) -> Vec<Vec<(u32, u64)>> {
    let mut sized = SIZED.lock().unwrap();
    lists.iter().map(|&list| sized.remove(&(list as usize)).unwrap_or_default()).collect()
}

pub(crate) fn counts(frames: f64) -> String {
    super::counts::text_for_test(frames)
}
