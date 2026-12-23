// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

struct Calls {
    one: Mutex<()>,
    making: AtomicBool,
    waited_us: AtomicU64,
}

static NGX: Calls = Calls::new();

pub(crate) fn lock() -> MutexGuard<'static, ()> {
    NGX.lock()
}

pub(crate) fn lock_to_make(settle: impl FnOnce()) -> Making<'static> {
    NGX.lock_to_make(settle)
}

pub(crate) fn making() -> bool {
    NGX.making.load(Acquire)
}

pub(crate) fn longest_wait() -> Duration {
    Duration::from_micros(NGX.waited_us.load(Relaxed))
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Calls {
    const fn new() -> Calls {
        Calls { one: Mutex::new(()), making: AtomicBool::new(false), waited_us: AtomicU64::new(0) }
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        match self.one.try_lock() {
            Ok(held) => return held,
            Err(TryLockError::Poisoned(held)) => return held.into_inner(),
            Err(TryLockError::WouldBlock) => {}
        }
        if !self.making.load(Acquire) {
            return held(&self.one);
        }
        let began = Instant::now();
        let held = held(&self.one);
        self.waited_us.fetch_max(began.elapsed().as_micros() as u64, Relaxed);
        held
    }

    fn lock_to_make(&self, settle: impl FnOnce()) -> Making<'_> {
        self.waited_us.store(0, Relaxed);
        self.making.store(true, Release);
        let told = Told(&self.making);
        settle();
        Making { _told: told, _held: held(&self.one) }
    }
}

struct Told<'a>(&'a AtomicBool);

impl Drop for Told<'_> {
    fn drop(&mut self) {
        self.0.store(false, Release);
    }
}

pub(crate) struct Making<'a> {
    _told: Told<'a>,
    _held: MutexGuard<'a, ()>,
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
            assert!(calls.making.load(Acquire), "whoever looks from here on sees it coming");
            assert!(calls.one.try_lock().is_ok(), "and what runs already may still end its call");
        });
        assert!(calls.making.load(Acquire) && calls.one.try_lock().is_err());
        drop(making);
        assert!(!calls.making.load(Acquire) && calls.one.try_lock().is_ok());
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
