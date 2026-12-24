// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{Notes, ends, tape, translators};
use crate::device::object::This;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

thread_local! {
    static ASKED: Cell<Option<bool>> = const { Cell::new(None) };
    static DICE: Cell<u64> = const { Cell::new(0x9E37_79B9_7F4A_7C15) };
    static OVERTAKEN: Cell<Option<Owed>> = const { Cell::new(None) };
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

pub(super) fn overtaken(owed: Owed) {
    OVERTAKEN.set(Some(owed));
}

pub(super) fn before_it_waits() {
    if let Some(owed) = OVERTAKEN.take() {
        owed.carried_out();
        std::thread::sleep(Duration::from_millis(20));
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

pub(crate) fn ends() -> [u64; 2] {
    [super::N::Ends, super::N::PutOff].map(super::counts::of)
}

pub(crate) fn looked_for_late() -> u64 {
    super::counts::of(super::N::LookedForLate)
}

pub(crate) fn alone(module: &str, name: &str) -> bool {
    let child = is_the_child();
    if !child {
        in_a_process_of_its_own(module, name, false);
    }
    child
}

pub(crate) fn until(done: impl Fn() -> bool) -> bool {
    let from = Instant::now();
    while !done() && from.elapsed() < Duration::from_secs(10) {
        std::thread::yield_now();
    }
    done()
}

pub(crate) struct Owed {
    notes: Arc<Notes>,
    go: Arc<AtomicBool>,
}

impl Owed {
    pub(crate) fn new() -> Owed {
        unsafe fn held(_: This, at: *const u8) -> usize {
            let go = unsafe { &*tape::read::<*const AtomicBool>(at) };
            while !go.load(SeqCst) {
                std::thread::yield_now();
            }
            tape::one::<*const AtomicBool>()
        }
        assert!(translators::there_are());
        let owed = Owed { notes: Arc::new(Notes::new()), go: Arc::default() };
        owed.notes.begin();
        owed.notes.tape.write(held, Arc::as_ptr(&owed.go));
        owed
    }

    pub(crate) fn carried_out(self) {
        let before = self.notes.tape.written();
        self.go.store(true, SeqCst);
        assert!(until(|| self.notes.tape.played() >= before && !ends::waiting()));
    }
}

impl Drop for Owed {
    fn drop(&mut self) {
        self.go.store(true, SeqCst);
        self.notes.finish();
        self.notes.end();
    }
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
