// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

const SWITCH: &str = "COROQ_INDIRECT_MISSING_GUARD";

pub(crate) const KEPT: u64 = 60;

const LANDED: u64 = 8;
const HOLD: u64 = 1 << 48;
const FRAMES: u64 = HOLD - 1;
const NAMED: usize = 16;
const BETWEEN: Duration = Duration::from_secs(30);

const WRITE_NO_NUMBERS: [&str; 2] = ["b6df66af105d8b2d", "edc43d3e658a4b9d"];

static BOUNDED: AtomicU64 = AtomicU64::new(0);
static NOT_BOUNDED: AtomicU64 = AtomicU64::new(0);
static NOTES: Mutex<Notes> = Mutex::new(Notes { left_out: BTreeMap::new(), empty: BTreeMap::new(), told: None });

struct Notes {
    left_out: BTreeMap<String, u64>,
    empty: BTreeMap<(String, &'static str), u64>,
    told: Option<Instant>,
}

#[cfg(not(test))]
fn doubt() -> &'static AtomicU64 {
    static DOUBT: AtomicU64 = AtomicU64::new(0);
    &DOUBT
}

#[cfg(test)]
fn doubt() -> &'static AtomicU64 {
    thread_local! {
        static DOUBT: &'static AtomicU64 = Box::leak(Box::default());
    }
    static OF_ALL: OnceLock<Option<&'static AtomicU64>> = OnceLock::new();
    let of_all = OF_ALL.get_or_init(|| crate::submission::draw::title_for_test::is_the_child().then(|| DOUBT.with(|own| *own)));
    of_all.unwrap_or_else(|| DOUBT.with(|own| *own))
}

fn notes() -> MutexGuard<'static, Notes> {
    NOTES.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var(SWITCH).ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "indirect calls: while a compute program is waited for, refused or held back for want of memory, and {KEPT} \
             frames after the last dispatch that went without its program, their numbers are bounded on the card, since \
             what the program should have written keeps older bytes ({SWITCH}=0: they run as they are, as before)"
        );
        on
    })
}

#[inline]
pub(crate) fn doubted() -> bool {
    let now = doubt().load(Relaxed);
    now != 0 && still(now, crate::submission::frame::current())
}

#[cold]
fn still(now: u64, frame: u64) -> bool {
    if now >= HOLD || frame <= now {
        return true;
    }
    if frame > now + LANDED && doubt().compare_exchange(now, 0, Relaxed, Relaxed).is_ok() {
        notes().tell();
    }
    false
}

pub(crate) fn may_run_unbounded() -> bool {
    NOT_BOUNDED.fetch_add(1, Relaxed);
    let until = doubt().load(Relaxed) & FRAMES;
    until == 0 || until < crate::submission::frame::current()
}

pub(crate) fn writes_none(hash: &str) -> bool {
    WRITE_NO_NUMBERS.contains(&hash)
}

#[derive(Default)]
pub(crate) struct Hold(AtomicBool);

impl Hold {
    pub(crate) const fn new() -> Hold {
        Hold(AtomicBool::new(false))
    }

    pub(crate) fn begun() -> Hold {
        let hold = Hold::new();
        hold.set(true);
        hold
    }

    pub(crate) fn held(&self) -> bool {
        self.0.load(Relaxed)
    }

    pub(crate) fn set(&self, held: bool) {
        if on() && self.0.swap(held, Relaxed) != held {
            if held {
                doubt().fetch_add(HOLD, Relaxed);
            } else {
                doubt().fetch_sub(HOLD, Relaxed);
            }
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.set(false);
    }
}

pub(crate) fn refused(program: &str) {
    if on() {
        doubt().fetch_add(HOLD, Relaxed);
        tracing::warn!(
            target: "coroq_gpu::host",
            program,
            "indirect calls: a compute program was refused: their numbers are bounded until it is made again"
        );
    }
}

pub(crate) fn made_again() {
    if on() {
        doubt().fetch_sub(HOLD, Relaxed);
    }
}

fn raised(now: u64, frame: u64) -> u64 {
    now & !FRAMES | (now & FRAMES).max(frame + KEPT)
}

pub(crate) fn left_out(program: impl FnOnce() -> String) {
    if !on() {
        return;
    }
    let frame = crate::submission::frame::current();
    let _ = doubt().fetch_update(Relaxed, Relaxed, |now| Some(raised(now, frame)));
    let program = program();
    let mut notes = notes();
    if !notes.left_out.contains_key(&program) && notes.left_out.len() < NAMED {
        tracing::warn!(
            target: "coroq_gpu::host",
            program,
            frame,
            "indirect calls: a dispatch went without its program: the numbers it should have written are bounded where \
             an indirect call reads them (said once for a program)"
        );
    }
    *notes.left_out.entry(program).or_default() += 1;
    if notes.told.get_or_insert_with(Instant::now).elapsed() > BETWEEN {
        notes.tell();
    }
}

pub(crate) fn bounded() {
    BOUNDED.fetch_add(1, Relaxed);
}

pub(crate) fn ran_empty(program: &str, phase: &'static str, calls: u32) {
    if calls > 0 {
        *notes().empty.entry((program.to_owned(), phase)).or_default() += u64::from(calls);
    }
}

fn most_first<K>(counts: &BTreeMap<K, u64>, name: impl Fn(&K) -> String) -> String {
    let mut all: Vec<(u64, String)> = counts.iter().map(|(of, n)| (*n, name(of))).collect();
    all.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let named: Vec<String> = all.iter().take(NAMED).map(|(n, name)| format!("{name}: {n}")).collect();
    match all.len().checked_sub(NAMED).filter(|&more| more > 0) {
        Some(more) => format!("{}, and {more} more", named.join(", ")),
        None => named.join(", "),
    }
}

impl Notes {
    fn tell(&mut self) {
        tracing::warn!(
            target: "coroq_gpu::host",
            left_out = %most_first(&self.left_out, String::clone),
            bounded = BOUNDED.load(Relaxed),
            could_not_be = NOT_BOUNDED.load(Relaxed),
            ran_empty = self.empty.values().sum::<u64>(),
            of = %most_first(&self.empty, |(program, phase)| format!("{program} in {phase}")),
            "indirect calls: bounded while compute programs were missing; counts since the start"
        );
        self.told = Some(Instant::now());
    }
}

#[cfg(test)]
pub(crate) fn empties() -> Vec<(String, u64)> {
    notes().empty.iter().map(|((program, phase), calls)| (format!("{program} in {phase}"), *calls)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dispatch_left_out_is_doubted_for_the_frames_after_it() {
        let until = raised(0, 100);
        assert_eq!(until, 100 + KEPT);
        assert_eq!(raised(until, 90), until, "an older frame shortens nothing");
        assert_eq!(raised(until, 101), 101 + KEPT);
        assert!(still(until, 100) && still(until, 100 + KEPT));
        assert!(!still(until, 101 + KEPT));
        assert_eq!(raised(2 * HOLD, 7), 2 * HOLD + 7 + KEPT, "what holds is kept beside the frame");
    }

    #[test]
    fn a_hold_is_doubted_until_it_ends_and_counts_once() {
        assert!(!doubted());
        let (memory, refused) = (Hold::new(), Hold::begun());
        assert!(doubted() && refused.held() && !memory.held());
        memory.set(true);
        memory.set(true);
        drop(refused);
        assert!(doubted());
        memory.set(false);
        assert!(!doubted());
        memory.set(false);
        assert!(!doubted());
    }

    #[test]
    fn an_unbounded_call_runs_only_while_no_dispatch_was_left_out() {
        let wait = Hold::begun();
        assert!(may_run_unbounded(), "a program is only waited for");
        left_out(|| "a program".to_owned());
        assert!(!may_run_unbounded());
        drop(wait);
        assert!(!may_run_unbounded() && doubted());
    }

    #[test]
    fn the_most_frequent_come_first() {
        let counts: BTreeMap<String, u64> = [("a", 2), ("b", 7), ("c", 7)].map(|(name, n)| (name.to_owned(), n)).into();
        assert_eq!(most_first(&counts, String::clone), "b: 7, c: 7, a: 2");
        let many: BTreeMap<String, u64> = (0..20).map(|n| (format!("{n:02}"), 1)).collect();
        assert!(most_first(&many, String::clone).ends_with("15: 1, and 4 more"));
    }
}
