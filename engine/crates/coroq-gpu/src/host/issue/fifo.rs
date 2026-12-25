// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const DRAIN_SPIN: Duration = Duration::from_micros(50);
const MISSES_TO_PARK: u8 = 8;
const REARM: Duration = Duration::from_micros(250);

pub(crate) struct Idle {
    on: bool,
    misses: u8,
}

impl Idle {
    pub(crate) const fn new() -> Self {
        Self { on: true, misses: 0 }
    }

    fn spun(&mut self, found: bool) {
        if found {
            self.misses = 0;
        } else {
            self.misses += 1;
            if self.misses >= MISSES_TO_PARK {
                self.on = false;
                self.misses = 0;
            }
        }
    }

    fn woke_after(&mut self, parked: Duration) {
        if parked <= REARM {
            self.on = true;
        }
    }
}

struct State<T> {
    calls: VecDeque<(T, Instant)>,
    asleep: bool,
    waiting: usize,
    deepest: usize,
}

pub(crate) struct Line<T> {
    state: Mutex<State<T>>,
    moved: Condvar,
    ran_cv: Condvar,
    put: AtomicU64,
    done: AtomicU64,
    most: usize,
}

impl<T> Line<T> {
    pub(crate) const fn new(most: usize) -> Line<T> {
        Line {
            state: Mutex::new(State { calls: VecDeque::new(), asleep: false, waiting: 0, deepest: 0 }),
            moved: Condvar::new(),
            ran_cv: Condvar::new(),
            put: AtomicU64::new(0),
            done: AtomicU64::new(0),
            most: if most == 0 { 1 } else { most },
        }
    }

    fn lock(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn put(&self, call: T) -> Duration {
        let mut state = self.lock();
        let mut waited = Duration::ZERO;
        if state.calls.len() >= self.most {
            let began = Instant::now();
            state.waiting += 1;
            while state.calls.len() >= self.most {
                state = self.ran_cv.wait(state).unwrap_or_else(|e| e.into_inner());
            }
            state.waiting -= 1;
            waited = began.elapsed();
        }
        self.push(state, call);
        waited
    }

    pub(super) fn put_at_once(&self, call: T) {
        self.push(self.lock(), call);
    }

    fn push(&self, mut state: MutexGuard<'_, State<T>>, call: T) {
        state.calls.push_back((call, Instant::now()));
        state.deepest = state.deepest.max(state.calls.len());
        self.put.fetch_add(1, Ordering::Release);
        if state.asleep {
            state.asleep = false;
            self.moved.notify_one();
        }
    }

    pub(crate) fn put_count(&self) -> u64 {
        self.put.load(Ordering::Acquire)
    }

    pub(crate) fn done_count(&self) -> u64 {
        self.done.load(Ordering::Acquire)
    }

    pub(crate) fn drain(&self) -> Option<Duration> {
        self.drain_through(self.put_count())
    }

    pub(super) fn drain_through(&self, target: u64) -> Option<Duration> {
        if self.done_count() >= target {
            return None;
        }
        let began = Instant::now();
        while began.elapsed() < DRAIN_SPIN {
            if self.done.load(Ordering::Acquire) >= target {
                return Some(began.elapsed());
            }
            for _ in 0..32 {
                std::hint::spin_loop();
            }
        }
        let mut state = self.lock();
        state.waiting += 1;
        while self.done.load(Ordering::Acquire) < target {
            state = self.ran_cv.wait(state).unwrap_or_else(|e| e.into_inner());
        }
        state.waiting -= 1;
        Some(began.elapsed())
    }

    pub(crate) fn take(&self, into: &mut Vec<(T, Instant)>, spin: Duration, idle: &mut Idle) {
        let taken = self.done_count() + into.len() as u64;
        if self.put_count() <= taken && !spin.is_zero() && idle.on {
            let until = Instant::now() + spin;
            while self.put_count() <= taken && Instant::now() < until {
                std::hint::spin_loop();
            }
            idle.spun(self.put_count() > taken);
        }
        let mut state = self.lock();
        if state.calls.is_empty() {
            let parked = Instant::now();
            while state.calls.is_empty() {
                state.asleep = true;
                state = self.moved.wait(state).unwrap_or_else(|e| e.into_inner());
            }
            idle.woke_after(parked.elapsed());
        }
        state.asleep = false;
        into.extend(state.calls.drain(..));
    }

    pub(crate) fn ran(&self, n: usize) {
        if n == 0 {
            return;
        }
        let state = self.lock();
        self.done.fetch_add(n as u64, Ordering::Release);
        if state.waiting > 0 {
            self.ran_cv.notify_all();
        }
    }

    pub(crate) fn deepest(&self) -> usize {
        let mut state = self.lock();
        let deepest = state.deepest;
        state.deepest = state.calls.len();
        deepest
    }
}

#[cfg(test)]
#[test]
fn a_call_put_at_once_waits_for_no_room_and_keeps_its_turn() {
    let line = Line::new(1);
    assert_eq!(line.put("a list"), Duration::ZERO);
    line.put_at_once("tile mappings");
    line.put_at_once("a signal");
    let mut taken = Vec::new();
    line.take(&mut taken, Duration::ZERO, &mut Idle::new());
    assert_eq!(taken.iter().map(|&(call, _)| call).collect::<Vec<_>>(), ["a list", "tile mappings", "a signal"]);
    line.ran(taken.len());
    assert_eq!((line.put_count(), line.done_count(), line.drain()), (3, 3, None));
}
