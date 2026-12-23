// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed, Ordering::SeqCst};
use std::time::Instant;

use super::{sleep_on, wake};
use crate::diag::lock_waits::{self, Lock};

#[cfg(test)]
mod costs;

const UNIT: usize = 128;
const IN_WORD: usize = u64::BITS as usize;

const SPINS: u32 = 512;
const YIELDS: u32 = 16;

pub(super) struct Units {
    taken: Box<[AtomicU64]>,
    asleep: Asleep,
}

#[repr(align(64))]
struct Asleep(AtomicU32);

pub(super) struct Held<'a> {
    units: &'a Units,
    from: usize,
    to: usize,
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.units.give(self.from, self.to);
    }
}

fn words_of(from: usize, to: usize) -> impl Iterator<Item = (usize, u64)> {
    let (first, last) = (from / UNIT, (to - 1) / UNIT);
    (first / IN_WORD..=last / IN_WORD).map(move |word| {
        let low = if word == first / IN_WORD { first % IN_WORD } else { 0 };
        let high = if word == last / IN_WORD { last % IN_WORD } else { IN_WORD - 1 };
        (word, (u64::MAX >> (IN_WORD - 1 - (high - low))) << low)
    })
}

fn below_the_first(busy: u64) -> u64 {
    busy.wrapping_sub(1) & !busy
}

impl Units {
    pub(super) fn new(len: usize) -> Units {
        Units {
            taken: (0..len.div_ceil(UNIT * IN_WORD)).map(|_| AtomicU64::new(0)).collect(),
            asleep: Asleep(AtomicU32::new(0)),
        }
    }

    pub(super) fn hold(&self, from: usize, to: usize) -> Held<'_> {
        for (at, units) in words_of(from, to) {
            if let Some(word) = self.taken.get(at) {
                self.take(word, units);
            }
        }
        Held { units: self, from, to }
    }

    fn take(&self, word: &AtomicU64, units: u64) {
        let (mut left, mut now) = (units, word.load(Relaxed));
        while left != 0 {
            let next = left & below_the_first(now & left);
            if next == 0 {
                now = self.wait(word, left & left.wrapping_neg());
                continue;
            }
            match word.compare_exchange_weak(now, now | next, SeqCst, Relaxed) {
                Ok(_) => (left, now) = (left & !next, now | next),
                Err(seen) => now = seen,
            }
        }
    }

    fn give(&self, from: usize, to: usize) {
        for (at, units) in words_of(from, to) {
            if let Some(word) = self.taken.get(at) {
                word.fetch_and(!units, SeqCst);
                if self.asleep.0.load(SeqCst) != 0 {
                    wake(word);
                }
            }
        }
    }

    #[cold]
    fn wait(&self, word: &AtomicU64, unit: u64) -> u64 {
        let since = Instant::now();
        let now = self.once_free(word, unit);
        lock_waits::waited(Lock::FeedAnnounce, since);
        now
    }

    fn once_free(&self, word: &AtomicU64, unit: u64) -> u64 {
        for tries in 0..SPINS + YIELDS {
            let now = word.load(Relaxed);
            if now & unit == 0 {
                return now;
            }
            if tries < SPINS {
                std::hint::spin_loop();
            } else {
                std::thread::yield_now();
            }
        }
        self.asleep.0.fetch_add(1, SeqCst);
        let free = loop {
            let now = word.load(SeqCst);
            if now & unit == 0 {
                break now;
            }
            sleep_on(word, now);
        };
        self.asleep.0.fetch_sub(1, SeqCst);
        free
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    use super::{IN_WORD, UNIT, Units, words_of};

    fn random(seed: usize) -> impl FnMut(usize) -> usize {
        let mut x = 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(seed as u64 + 1);
        move |most| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % most as u64) as usize
        }
    }

    #[test]
    fn a_range_takes_every_unit_it_touches_and_no_other() {
        let mut next = random(3);
        for _ in 0..40_000 {
            let (from, most) = (next(40 * UNIT * IN_WORD), [100, 3 * UNIT * IN_WORD][next(2)]);
            let to = from + 1 + next(most);
            let taken: Vec<usize> = words_of(from, to)
                .flat_map(|(word, units)| (0..IN_WORD).filter(move |bit| units >> bit & 1 == 1).map(move |bit| word * IN_WORD + bit))
                .collect();
            assert!(taken.iter().copied().eq(from / UNIT..=(to - 1) / UNIT), "{from}..{to}");
        }
    }

    #[test]
    fn no_two_writers_hold_the_same_bytes() {
        const COUNT: usize = 300;
        const THREADS: usize = 6;
        let units = Units::new(COUNT * UNIT);
        let owners: Vec<AtomicU64> = (0..COUNT).map(|_| AtomicU64::new(0)).collect();
        std::thread::scope(|s| {
            for t in 0..THREADS {
                let (units, owners) = (&units, &owners);
                s.spawn(move || {
                    let (me, mut next) = (t as u64 + 1, random(t));
                    for _ in 0..30_000 {
                        let from = next(COUNT * UNIT - 1);
                        let len = if next(16) == 0 { next(2 * IN_WORD * UNIT) } else { next(300) };
                        let to = (from + 1 + len).min(COUNT * UNIT);
                        let mine = &owners[from / UNIT..=(to - 1) / UNIT];
                        let held = units.hold(from, to);
                        assert!(mine.iter().all(|owner| owner.swap(me, SeqCst) == 0), "bytes held twice");
                        if next(64) == 0 {
                            std::thread::yield_now();
                        }
                        assert!(mine.iter().all(|owner| owner.swap(0, SeqCst) == me), "bytes taken from their writer");
                        drop(held);
                    }
                });
            }
        });
        assert!(units.taken.iter().all(|word| word.load(SeqCst) == 0));
        assert_eq!(units.asleep.0.load(SeqCst), 0);
    }

    #[test]
    fn a_long_range_keeps_what_it_has_while_it_waits_for_the_rest() {
        let (long, short) = (Duration::from_secs(20), Duration::from_millis(30));
        let units = Units::new(4 * IN_WORD * UNIT);
        let middle = IN_WORD * UNIT + 5 * UNIT;
        std::thread::scope(|s| {
            let units = &units;
            let first = units.hold(middle, middle + 92);
            let (done, whole) = channel();
            s.spawn(move || {
                let held = units.hold(0, 3 * IN_WORD * UNIT);
                done.send(()).unwrap();
                drop(held);
            });
            let since = Instant::now();
            while units.taken[1].load(SeqCst) != (1 << 6) - 1 && since.elapsed() < long {
                std::thread::yield_now();
            }
            assert!(whole.recv_timeout(short).is_err(), "the whole range beside a writer inside it");
            assert_eq!(units.taken[0].load(SeqCst), u64::MAX);
            assert_eq!(units.taken[1].load(SeqCst), (1 << 6) - 1);
            assert_eq!(units.taken[2].load(SeqCst), 0);
            drop(units.hold(middle + UNIT, middle + UNIT + 92));
            drop(first);
            whole.recv_timeout(long).unwrap();
        });
        assert!(units.taken.iter().all(|word| word.load(SeqCst) == 0));
    }
}
