// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

const MAX_AGE: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sample {
    pub(super) available_mb: u64,
    pub(super) margin_mb: u64,
    pub(super) generation: u64,
    pub(super) ram_weight: u64,
}

impl Sample {
    pub(super) fn ram_mb(&self) -> u64 {
        self.available_mb.saturating_mul(self.ram_weight)
    }

    pub(super) fn tighter_mb(&self) -> u64 {
        self.ram_mb().min(self.margin_mb)
    }

    pub(super) fn ram_is_tighter(&self) -> bool {
        self.available_mb <= self.margin_mb
    }
}

pub(super) struct Headroom {
    generation: AtomicU64,
    last: Mutex<Option<(Instant, Sample)>>,
    gate: Mutex<()>,
    freed: Condvar,
}

impl Headroom {
    pub(super) const fn new() -> Self {
        Self {
            generation: AtomicU64::new(0),
            last: Mutex::new(None),
            gate: Mutex::new(()),
            freed: Condvar::new(),
        }
    }

    pub(super) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub(super) fn sample(&self, now: Instant, ram_weight: u64, query: impl FnOnce() -> (u64, u64)) -> Sample {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let generation = self.generation();
        if let Some((at, sample)) = *last
            && sample.generation == generation
            && now.saturating_duration_since(at) < MAX_AGE
        {
            return sample;
        }
        let (available_mb, margin_mb) = query();
        let sample = Sample { available_mb, margin_mb, generation, ram_weight };
        *last = Some((now, sample));
        sample
    }

    pub(super) fn freed(&self) {
        self.generation.fetch_add(1, Ordering::Release);
        drop(self.gate.lock().unwrap_or_else(PoisonError::into_inner));
        self.freed.notify_all();
    }

    pub(super) fn wait(&self, generation: u64, most: Duration) {
        let gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner);
        drop(self.freed.wait_timeout_while(gate, most, |()| self.generation() == generation));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_measure_serves_every_worker_until_it_is_too_old() {
        let headroom = Headroom::new();
        let start = Instant::now();
        let first = Sample { available_mb: 5, margin_mb: 7, generation: 0, ram_weight: 1 };
        assert_eq!(headroom.sample(start, 1, || (5, 7)), first);
        let within = start + MAX_AGE - Duration::from_millis(1);
        assert_eq!(headroom.sample(within, 1, || panic!("still fresh")), first);
        assert_eq!(headroom.sample(start + MAX_AGE, 1, || (4, 6)).available_mb, 4);
        assert_eq!((first.tighter_mb(), first.ram_is_tighter()), (5, true));
        assert!(!Sample { available_mb: 7, margin_mb: 5, ..first }.ram_is_tighter());
        let small = Sample { ram_weight: 2, ..first };
        assert_eq!((small.ram_mb(), small.tighter_mb(), small.ram_is_tighter()), (10, 7, true));
    }

    #[test]
    fn freed_memory_is_measured_again_at_once() {
        let headroom = Headroom::new();
        let now = Instant::now();
        assert_eq!(headroom.sample(now, 1, || (1, 9)).generation, 0);
        headroom.freed();
        let after = Sample { available_mb: 8, margin_mb: 9, generation: 1, ram_weight: 1 };
        assert_eq!(headroom.sample(now, 1, || (8, 9)), after);
        assert_eq!(headroom.sample(now, 1, || panic!("fresh again")), after);
    }

    #[test]
    fn a_measure_that_raced_with_a_trim_is_not_taken_for_the_memory_after_it() {
        let headroom = Headroom::new();
        let now = Instant::now();
        let raced = headroom.sample(now, 1, || {
            headroom.freed();
            (1, 9)
        });
        assert_eq!(raced, Sample { available_mb: 1, margin_mb: 9, generation: 0, ram_weight: 1 });
        let again = headroom.sample(now, 1, || (8, 9));
        assert_eq!(again, Sample { available_mb: 8, margin_mb: 9, generation: 1, ram_weight: 1 });
    }

    #[test]
    fn a_held_worker_wakes_as_soon_as_memory_is_freed() {
        const LONG: Duration = Duration::from_secs(60);
        let headroom = Headroom::new();
        let began = Instant::now();
        std::thread::scope(|s| {
            let waiting: Vec<_> = (0..4).map(|_| s.spawn(|| headroom.wait(0, LONG))).collect();
            headroom.freed();
            for worker in waiting {
                worker.join().unwrap();
            }
        });
        headroom.wait(0, LONG);
        assert!(began.elapsed() < LONG);
        let began = Instant::now();
        headroom.wait(1, Duration::from_millis(20));
        assert!(began.elapsed() >= Duration::from_millis(15));
    }
}
