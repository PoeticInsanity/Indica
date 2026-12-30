// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

const THREADS: usize = 64;

#[repr(align(128))]
struct OfAThread<const N: usize>([AtomicU64; N]);

pub(super) struct Tally<const N: usize>([OfAThread<N>; THREADS]);

#[inline]
fn this_thread() -> usize {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    thread_local! {
        static MINE: Cell<usize> = const { Cell::new(usize::MAX) };
    }
    MINE.with(|mine| {
        if mine.get() == usize::MAX {
            mine.set(NEXT.fetch_add(1, Relaxed).min(THREADS - 1));
        }
        mine.get()
    })
}

impl<const N: usize> Tally<N> {
    pub(super) const fn new() -> Tally<N> {
        Tally([const { OfAThread([const { AtomicU64::new(0) }; N]) }; THREADS])
    }

    #[inline]
    pub(super) fn add(&self, what: usize, n: u64) {
        let thread = this_thread();
        let count = &self.0[thread].0[what];
        if thread < THREADS - 1 {
            count.store(count.load(Relaxed).wrapping_add(n), Relaxed);
        } else {
            count.fetch_add(n, Relaxed);
        }
    }

    pub(super) fn total(&self, what: usize) -> u64 {
        self.0.iter().map(|of| of.0[what].load(Relaxed)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_thread_s_counts_are_in_the_total() {
        static TALLY: Tally<3> = Tally::new();
        const EACH: u64 = 10_000;
        for threads in [1, 8, 2 * THREADS] {
            let before = [0, 1, 2].map(|what| TALLY.total(what));
            std::thread::scope(|scope| {
                for thread in 0..threads as u64 {
                    scope.spawn(move || {
                        for n in 0..EACH {
                            TALLY.add(0, 1);
                            TALLY.add(1, thread + n);
                        }
                    });
                }
            });
            let threads = threads as u64;
            let sum = (0..threads).map(|thread| (0..EACH).map(|n| thread + n).sum::<u64>()).sum::<u64>();
            assert_eq!([0, 1, 2].map(|what| TALLY.total(what) - before[what]), [threads * EACH, sum, 0], "{threads} threads");
        }
    }
}
