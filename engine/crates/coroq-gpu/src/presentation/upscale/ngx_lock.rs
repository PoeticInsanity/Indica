// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use super::dlss;

struct Calls {
    one: Mutex<()>,
    makers: Mutex<Makers>,
    waited_us: AtomicU64,
}

struct Makers {
    at_work: u32,
    since: Option<Instant>,
    left: Vec<Box<dyn FnOnce() + Send>>,
}

static NGX: Calls = Calls::new();

pub(crate) fn lock() -> MutexGuard<'static, ()> {
    NGX.lock()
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

pub(crate) fn free_within(patience: Duration) -> bool {
    NGX.free_within(patience)
}

pub(crate) fn release(release: impl FnOnce() + Send + 'static) {
    NGX.release(release);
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
            makers: Mutex::new(Makers { at_work: 0, since: None, left: Vec::new() }),
            waited_us: AtomicU64::new(0),
        }
    }

    fn free(&self) -> Option<MutexGuard<'_, ()>> {
        match self.one.try_lock() {
            Ok(free) => Some(free),
            Err(TryLockError::Poisoned(free)) => Some(free.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        if let Some(free) = self.free() {
            return free;
        }
        if !self.making() {
            return held(&self.one);
        }
        let began = Instant::now();
        let held = held(&self.one);
        self.waited(began);
        held
    }

    fn waited(&self, began: Instant) {
        self.waited_us.fetch_max(began.elapsed().as_micros() as u64, Relaxed);
    }

    fn making(&self) -> bool {
        held(&self.makers).at_work > 0
    }

    fn free_within(&self, patience: Duration) -> bool {
        let began = Instant::now();
        loop {
            if self.free().is_some() {
                return true;
            }
            let Some(since) = held(&self.makers).since else { return true };
            if since.elapsed() >= patience {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
            self.waited(began);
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
        let one = held(&self.0.one);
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
        assert!(calls.free_within(Duration::ZERO), "nothing is being made");
        let told = calls.announce();
        assert!(calls.free_within(Duration::ZERO), "what is only announced holds nothing up yet");
        let held = calls.lock();
        assert!(!calls.free_within(ms(5)), "past its first five milliseconds");
        assert!(!calls.free_within(Duration::ZERO), "the patience counts from the start of the making");
        std::thread::scope(|threads| {
            threads.spawn(|| assert!(calls.free_within(Duration::from_secs(60)), "one that ends in time is waited for"));
            std::thread::sleep(ms(20));
            drop(held);
        });
        assert!(waited(&calls) >= ms(5), "and the wait is counted");
        drop(told);
        let short = calls.lock();
        assert!(calls.free_within(Duration::ZERO), "a short call that is no making is no reason to do without");
        drop(short);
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
