// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::ahead::{LOOKS_EVERY, goes_on_in_play};
use super::{change, dlss, reset};
use crate::diag::{long_present, long_send};

type Release = Box<dyn FnOnce() + Send>;

struct Calls {
    one: Mutex<()>,
    holder: AtomicU32,
    makers: Mutex<Makers>,
    waited_us: AtomicU64,
    passing: AtomicU32,
}

const LET_PASS: Duration = Duration::from_millis(100);

pub(crate) struct Passing<'a>(&'a Calls);

impl Drop for Passing<'_> {
    fn drop(&mut self) {
        self.0.passing.fetch_sub(1, SeqCst);
    }
}

struct Makers {
    at_work: u32,
    since: Option<Instant>,
    left: Vec<Release>,
}

static NGX: Calls = Calls::new();

pub(crate) fn lock() -> MutexGuard<'static, ()> {
    NGX.lock()
}

pub(crate) fn lock_if_free() -> Option<MutexGuard<'static, ()>> {
    NGX.free()
}

pub(crate) fn lock_to_make(settle: impl FnOnce()) -> Making<'static> {
    NGX.lock_to_make(settle)
}

pub(crate) fn announce() -> Told<'static> {
    NGX.announce()
}

pub(crate) fn making() -> bool {
    NGX.making()
}

pub(crate) fn passes_within(patience: Duration) -> Option<Passing<'static>> {
    NGX.passes_within(patience)
}

#[cfg(test)]
pub(crate) fn one_passes() -> bool {
    NGX.passing.load(SeqCst) > 0
}

pub(crate) fn release(release: impl FnOnce() + Send + 'static) {
    if !reset::old_parts_go_last() {
        return NGX.release(release);
    }
    if FORMER.keeps(Box::new(release)) {
        let thread = std::thread::Builder::new().name("coroq-ngx-back".into()).spawn(former_ones_go_after_the_change);
        if thread.is_err() {
            former_ones_go();
        }
    }
}

pub(crate) fn former_ones_go() -> u32 {
    let mut gone = 0;
    loop {
        {
            let _held = lock();
            let Some(release) = FORMER.next() else { return gone };
            release();
        }
        gone += 1;
        std::thread::sleep(LOOKS_EVERY);
    }
}

fn former_ones_go_after_the_change() {
    let began = Instant::now();
    while (change::under_way() || making()) && began.elapsed() < FORMER_KEPT_AT_MOST {
        std::thread::sleep(LOOKS_EVERY);
    }
    dlss::unclaimed();
    let Some(_inside) = enter() else { return };
    let (kept, began) = (began.elapsed(), Instant::now());
    let parts = former_ones_go();
    tracing::info!(
        parts,
        kept_ms = kept.as_millis() as u64,
        gone_in_ms = began.elapsed().as_millis() as u64,
        "upscaler: NVIDIA's parts of the former mode let go once the change was over"
    );
}

pub(crate) fn longest_wait() -> Duration {
    Duration::from_micros(NGX.waited_us.load(Relaxed))
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Calls {
    const fn new() -> Calls {
        Calls {
            one: Mutex::new(()),
            holder: AtomicU32::new(0),
            makers: Mutex::new(Makers { at_work: 0, since: None, left: Vec::new() }),
            waited_us: AtomicU64::new(0),
            passing: AtomicU32::new(0),
        }
    }

    fn free(&self) -> Option<MutexGuard<'_, ()>> {
        super::lock_if_free(&self.one).inspect(|_| self.is_held())
    }

    fn is_held(&self) {
        self.holder.store(long_send::this_thread(), Relaxed);
    }

    fn one(&self) -> MutexGuard<'_, ()> {
        let one = {
            let _long = long_send::behind(long_send::Call::LibraryTurn, self.holder.load(Relaxed));
            held(&self.one)
        };
        self.is_held();
        one
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        if let Some(free) = self.free() {
            return free;
        }
        let _part = long_present::inside(long_present::Part::Upscaler);
        if !self.making() {
            return self.one();
        }
        let began = Instant::now();
        let held = self.one();
        self.waited(began);
        held
    }

    fn waited(&self, began: Instant) {
        self.waited_us.fetch_max(began.elapsed().as_micros() as u64, Relaxed);
    }

    fn making(&self) -> bool {
        held(&self.makers).at_work > 0
    }

    fn passes_within(&self, patience: Duration) -> Option<Passing<'_>> {
        let began = Instant::now();
        loop {
            self.passing.fetch_add(1, SeqCst);
            let passing = Passing(self);
            if self.free().is_some() {
                return Some(passing);
            }
            let Some(since) = held(&self.makers).since else { return Some(passing) };
            drop(passing);
            if since.elapsed() >= patience {
                return None;
            }
            std::thread::sleep(Duration::from_millis(1));
            self.waited(began);
        }
    }

    fn lock_once_passed(&self, waits: bool) -> MutexGuard<'_, ()> {
        let began = Instant::now();
        loop {
            let one = self.one();
            if !waits || self.passing.load(SeqCst) == 0 || began.elapsed() >= LET_PASS {
                return one;
            }
            drop(one);
            std::thread::sleep(LOOKS_EVERY);
        }
    }

    fn release(&self, release: impl FnOnce() + Send + 'static) {
        if dlss::makes_ahead() {
            let mut makers = held(&self.makers);
            if makers.at_work > 0 {
                return makers.left.push(Box::new(release));
            }
        }
        let _held = self.lock();
        release();
    }

    fn release_what_is_left(&self) {
        let left = std::mem::take(&mut held(&self.makers).left);
        left.into_iter().for_each(|release| release());
    }

    fn announce(&self) -> Told<'_> {
        let mut makers = held(&self.makers);
        if makers.at_work == 0 {
            self.waited_us.store(0, Relaxed);
        }
        makers.at_work += 1;
        makers.since.get_or_insert_with(Instant::now);
        Told(self)
    }

    fn lock_to_make(&self, settle: impl FnOnce()) -> Making<'_> {
        let told = self.announce();
        settle();
        Making { _held: told.lock(), _told: told }
    }
}

pub(crate) struct Told<'a>(&'a Calls);

impl<'a> Told<'a> {
    pub(crate) fn lock(&self) -> MutexGuard<'a, ()> {
        let one = self.0.lock_once_passed(goes_on_in_play());
        self.0.release_what_is_left();
        one
    }
}

impl Drop for Told<'_> {
    fn drop(&mut self) {
        loop {
            {
                let mut makers = held(&self.0.makers);
                if makers.at_work > 1 || makers.left.is_empty() {
                    makers.at_work -= 1;
                    makers.since = makers.since.filter(|_| makers.at_work > 0);
                    return;
                }
            }
            drop(self.lock());
        }
    }
}

pub(crate) struct Making<'a> {
    _held: MutexGuard<'a, ()>,
    _told: Told<'a>,
}

static FORMER: Former = Former::new();
const FORMER_KEPT_AT_MOST: Duration = Duration::from_secs(5);

struct Former(Mutex<(VecDeque<Release>, bool)>);

impl Former {
    const fn new() -> Former {
        Former(Mutex::new((VecDeque::new(), false)))
    }

    fn keeps(&self, release: Release) -> bool {
        let mut former = held(&self.0);
        former.0.push_back(release);
        !std::mem::replace(&mut former.1, true)
    }

    fn next(&self) -> Option<Release> {
        let mut former = held(&self.0);
        let next = former.0.pop_front();
        former.1 = next.is_some();
        next
    }
}

static GATE: Gate = Gate::new();

pub(crate) fn enter() -> Option<Inside<'static>> {
    GATE.enter()
}

pub(crate) fn close(limit: Duration) -> (u64, u64) {
    GATE.close(limit)
}

struct Gate {
    inside: Mutex<(u64, bool)>,
    left: Condvar,
}

pub(crate) struct Inside<'a>(&'a Gate);

impl Gate {
    const fn new() -> Gate {
        Gate { inside: Mutex::new((0, false)), left: Condvar::new() }
    }

    fn enter(&self) -> Option<Inside<'_>> {
        let mut inside = held(&self.inside);
        if inside.1 {
            return None;
        }
        inside.0 += 1;
        Some(Inside(self))
    }

    fn close(&self, limit: Duration) -> (u64, u64) {
        let began = Instant::now();
        let mut inside = held(&self.inside);
        inside.1 = true;
        let (inside, _) = self
            .left
            .wait_timeout_while(inside, limit, |inside| inside.0 > 0)
            .unwrap_or_else(PoisonError::into_inner);
        (inside.0, began.elapsed().as_millis() as u64)
    }
}

impl Drop for Inside<'_> {
    fn drop(&mut self) {
        held(&self.0.inside).0 -= 1;
        self.0.left.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    fn waited(calls: &Calls) -> Duration {
        Duration::from_micros(calls.waited_us.load(Relaxed))
    }

    #[test]
    fn a_making_is_told_before_what_runs_is_waited_for_and_until_its_end() {
        let calls = Calls::new();
        let making = calls.lock_to_make(|| {
            assert!(calls.making(), "whoever looks from here on sees it coming");
            assert!(calls.one.try_lock().is_ok(), "and what runs already may still end its call");
        });
        assert!(calls.making() && calls.one.try_lock().is_err());
        drop(making);
        assert!(!calls.making() && calls.one.try_lock().is_ok());
    }

    fn meet<'a, T>(calls: &'a Calls, first: impl FnOnce() -> T) -> Duration {
        std::thread::scope(|threads| {
            let (tell, told) = std::sync::mpsc::channel();
            let held = first();
            let other = threads.spawn(move || {
                tell.send(()).unwrap();
                drop(calls.lock());
            });
            told.recv().unwrap();
            std::thread::sleep(Duration::from_millis(20));
            drop(held);
            other.join().unwrap();
        });
        waited(calls)
    }

    #[test]
    fn only_a_wait_for_a_making_is_counted_and_each_making_by_itself() {
        let calls = Calls::new();
        assert_eq!(meet(&calls, || calls.lock()), Duration::ZERO, "two short calls that meet are no making");
        let longest = (0..50).map(|_| meet(&calls, || calls.lock_to_make(|| ()))).find(|waited| !waited.is_zero());
        assert!(longest.is_some(), "a call that came during a making is told how long it waited");
        drop(calls.lock());
        assert_eq!(Some(waited(&calls)), longest, "a call that did not wait changes nothing");
        drop(calls.lock_to_make(|| ()));
        assert_eq!(waited(&calls), Duration::ZERO);
    }

    #[test]
    fn a_making_that_lasts_is_not_waited_for_beyond_the_patience_asked_for() {
        let ms = Duration::from_millis;
        let calls = Calls::new();
        assert!(calls.passes_within(Duration::ZERO).is_some(), "nothing is being made");
        let told = calls.announce();
        assert!(calls.passes_within(Duration::ZERO).is_some(), "what is only announced holds nothing up yet");
        let held = calls.lock();
        assert!(calls.passes_within(ms(5)).is_none(), "past its first five milliseconds");
        assert!(calls.passes_within(Duration::ZERO).is_none(), "the patience counts from the start of the making");
        std::thread::scope(|threads| {
            threads.spawn(|| assert!(calls.passes_within(Duration::from_secs(60)).is_some(), "one that ends in time is waited for"));
            std::thread::sleep(ms(20));
            drop(held);
        });
        assert!(waited(&calls) >= ms(5), "and the wait is counted");
        drop(told);
        let short = calls.lock();
        assert!(calls.passes_within(Duration::ZERO).is_some(), "a short call that is no making is no reason to do without");
        drop(short);
    }

    #[test]
    fn a_picture_that_was_let_through_is_over_before_the_making_begins() {
        let calls = Calls::new();
        let passing = calls.passes_within(Duration::ZERO).expect("nothing is being made");
        drop(calls.lock_once_passed(false));
        let began = Instant::now();
        std::thread::scope(|threads| {
            let maker = threads.spawn(|| {
                let _held = calls.lock_once_passed(true);
                began.elapsed()
            });
            std::thread::sleep(Duration::from_millis(20));
            drop(calls.lock());
            assert!(!maker.is_finished(), "the picture's own call was not held up");
            drop(passing);
            assert!(maker.join().unwrap() >= Duration::from_millis(20));
        });
        let _endless = calls.passes_within(Duration::ZERO);
        let began = Instant::now();
        drop(calls.lock_once_passed(true));
        assert!(began.elapsed() >= LET_PASS, "one that never ends does not keep the part from being made");
    }

    #[test]
    fn two_makers_at_once_are_one_making_until_the_last_has_ended() {
        let calls = Calls::new();
        let first = calls.announce();
        let since = held(&calls.makers).since;
        assert!(since.is_some());
        let second = calls.announce();
        drop(first);
        assert!(calls.making() && held(&calls.makers).since == since);
        drop(second);
        assert!(!calls.making() && held(&calls.makers).since.is_none());
    }

    #[test]
    fn what_the_former_mode_held_goes_in_order_and_asks_for_one_thread() {
        let former = Former::new();
        let released: std::sync::Arc<Mutex<Vec<u32>>> = Default::default();
        let keeps = |n: u32| {
            let released = released.clone();
            former.keeps(Box::new(move || held(&released).push(n)))
        };
        assert_eq!([1, 2, 3].map(keeps), [true, false, false], "the first one asks for the thread that lets them go");
        former.next().expect("the first")();
        assert_eq!((keeps(4), &*held(&released)), (false, &vec![1]), "the thread is still at work");
        std::iter::from_fn(|| former.next()).for_each(|release| release());
        assert_eq!(*held(&released), [1, 2, 3, 4]);
        assert!(keeps(5), "the thread has ended: the next one asks for another");
    }

    #[test]
    fn what_nvidia_held_for_the_former_mode_stays_until_the_change_is_over() {
        if !is_the_child() {
            let name = "what_nvidia_held_for_the_former_mode_stays_until_the_change_is_over";
            return in_a_process_of_its_own(module_path!(), name, false);
        }
        unsafe { std::env::set_var("COROQ_OLD_PARTS_FIRST", "0") };
        crate::submission::frame::begun_for_test(9);
        let released = std::sync::Arc::new(AtomicU64::new(0));
        let let_go = || {
            let count = released.clone();
            release(move || {
                count.fetch_add(1, Relaxed);
            });
        };
        let_go();
        assert_eq!(released.load(Relaxed), 1, "in play it goes at once");
        reset::begin(true, true);
        change::begins();
        let_go();
        let_go();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(released.load(Relaxed), 1, "the new parts and the first picture come first");
        let shown = Instant::now();
        change::presented(Some(400_000), shown);
        while released.load(Relaxed) < 3 {
            assert!(shown.elapsed() < Duration::from_secs(60));
            std::thread::yield_now();
        }
        let_go();
        while released.load(Relaxed) < 4 {
            assert!(shown.elapsed() < Duration::from_secs(60), "one let go after that has no change to wait for");
            std::thread::yield_now();
        }
    }

    #[test]
    fn what_is_let_go_during_a_making_waits_for_its_end_and_goes_before_the_next_is_made() {
        let calls = Calls::new();
        let released: std::sync::Arc<Mutex<Vec<u32>>> = Default::default();
        let let_go = |n: u32| {
            let released = released.clone();
            calls.release(move || held(&released).push(n));
        };
        let_go(1);
        assert_eq!(*held(&released), [1], "at once while nothing is being made");
        let first = calls.announce();
        let its_first = first.lock();
        let_go(2);
        let_go(3);
        assert_eq!(*held(&released), [1], "whoever lets go does not wait");
        drop(its_first);
        drop(first.lock());
        assert_eq!(*held(&released), [1, 2, 3], "in order, before the same maker makes another");
        let_go(4);
        let second = calls.lock_to_make(|| ());
        assert_eq!(*held(&released), [1, 2, 3, 4], "and before another maker does");
        let_go(5);
        drop(first);
        assert_eq!(*held(&released), [1, 2, 3, 4], "the other maker is still at work");
        drop(second);
        assert_eq!(*held(&released), [1, 2, 3, 4, 5]);
        assert!(!calls.making() && calls.one.try_lock().is_ok());
    }

    #[test]
    fn the_end_of_the_game_waits_for_what_is_being_made_and_lets_no_other_begin() {
        let gate = Gate::new();
        std::thread::scope(|threads| {
            let inside = gate.enter().expect("the gate is open");
            assert_eq!(gate.close(Duration::from_millis(1)).0, 1, "it waits no longer than told");
            assert!(gate.enter().is_none());
            threads.spawn(move || {
                std::thread::sleep(Duration::from_millis(20));
                drop(inside);
            });
            assert_eq!(gate.close(Duration::from_secs(60)).0, 0);
        });
        let gate = Gate::new();
        let gone = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _inside = gate.enter();
            std::panic::resume_unwind(Box::new("the maker"));
        }));
        assert!(gone.is_err());
        assert_eq!(gate.close(Duration::ZERO).0, 0, "one that ended in an error of ours is not waited for");
    }
}
