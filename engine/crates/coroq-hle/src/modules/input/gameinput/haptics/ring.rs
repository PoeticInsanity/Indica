// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

pub const BLOCK: usize = 256;

const FRAMES: usize = 16 * BLOCK;

const PROMPT: Patience = Patience { margin: 2 * BLOCK, backlog: 8 * BLOCK };
const PATIENT: Patience = Patience { margin: 4 * BLOCK, backlog: 12 * BLOCK };

pub const FLOOR: f32 = 1.0 / 1024.0;

pub const EIGHT_DECIBELS: f32 = 2.511_886_4;

pub static TITLE: Ring = Ring::new();

pub struct Ring {
    frames: [AtomicU64; FRAMES],
    written: AtomicU64,
    loud: AtomicU64,
    peak: AtomicU32,
    played: AtomicU64,
    listeners: AtomicU32,
    placed: AtomicBool,
    gain: AtomicU32,
}

impl Ring {
    pub const fn new() -> Ring {
        Ring {
            frames: [const { AtomicU64::new(0) }; FRAMES],
            written: AtomicU64::new(0),
            loud: AtomicU64::new(0),
            peak: AtomicU32::new(0),
            played: AtomicU64::new(0),
            listeners: AtomicU32::new(0),
            placed: AtomicBool::new(false),
            gain: AtomicU32::new(EIGHT_DECIBELS.to_bits()),
        }
    }

    pub fn place(&self) {
        self.placed.store(true, Ordering::Release);
    }

    pub fn placed(&self) -> bool {
        self.placed.load(Ordering::Acquire)
    }

    pub fn amplify(&self, gain: f32) {
        self.gain.store(gain.to_bits(), Ordering::Relaxed);
    }

    pub fn gain(&self) -> f32 {
        f32::from_bits(self.gain.load(Ordering::Relaxed))
    }

    pub fn heard(&self) -> bool {
        self.listeners.load(Ordering::Relaxed) != 0
    }

    pub fn push(&self, left: &[f32; BLOCK], right: &[f32; BLOCK]) {
        let at = self.written.load(Ordering::Relaxed);
        let mut peak = 0.0f32;
        for (i, (left, right)) in left.iter().zip(right).enumerate() {
            peak = peak.max(left.abs()).max(right.abs());
            let both = u64::from(left.to_bits()) << 32 | u64::from(right.to_bits());
            self.frames[(at as usize + i) % FRAMES].store(both, Ordering::Relaxed);
        }
        let written = at + BLOCK as u64;
        if peak >= FLOOR {
            self.peak.fetch_max(peak.to_bits(), Ordering::Relaxed);
            self.loud.store(written, Ordering::Relaxed);
        }
        self.written.store(written, Ordering::Release);
    }

    pub fn sounds(&self) -> bool {
        self.loud.load(Ordering::Relaxed) == self.written.load(Ordering::Relaxed)
    }

    pub fn since_last(&self) -> (f32, u64) {
        (
            f32::from_bits(self.peak.swap(0, Ordering::Relaxed)),
            self.played.swap(0, Ordering::Relaxed),
        )
    }
}

#[derive(Clone, Copy)]
struct Patience {
    margin: usize,
    backlog: usize,
}

pub struct Listener<'a> {
    ring: &'a Ring,
    patience: Patience,
    read: u64,
    handed: u64,
    flowing: bool,
}

impl<'a> Listener<'a> {
    pub fn new(ring: &'a Ring) -> Listener<'a> {
        Listener::with(ring, PROMPT)
    }

    pub fn patient(ring: &'a Ring) -> Listener<'a> {
        Listener::with(ring, PATIENT)
    }

    fn with(ring: &'a Ring, patience: Patience) -> Listener<'a> {
        ring.listeners.fetch_add(1, Ordering::Relaxed);
        Listener {
            ring,
            patience,
            read: ring.written.load(Ordering::Acquire),
            handed: 0,
            flowing: false,
        }
    }

    pub fn gain(&self) -> f32 {
        self.ring.gain()
    }

    pub fn sounds(&self) -> bool {
        self.ring.loud.load(Ordering::Relaxed) > self.read
    }

    pub fn skip(&mut self) {
        self.read = self.ring.written.load(Ordering::Acquire);
        self.flowing = false;
    }

    pub fn take(&mut self, wanted: usize) -> usize {
        self.ring
            .played
            .fetch_add(std::mem::take(&mut self.handed), Ordering::Relaxed);
        if !self.flowing && !self.sounds() {
            self.skip();
            return 0;
        }
        let Patience { margin, backlog } = self.patience;
        let written = self.ring.written.load(Ordering::Acquire);
        self.read = self.read.max(written.saturating_sub(backlog as u64));
        let waiting = (written - self.read) as usize;
        let enough = if self.flowing {
            wanted
        } else {
            (wanted + margin).min(backlog)
        };
        let flowed = std::mem::replace(&mut self.flowing, waiting >= enough);
        if flowed || self.flowing {
            waiting.min(wanted)
        } else {
            0
        }
    }

    pub fn next(&mut self) -> [f32; 2] {
        let both = self.ring.frames[self.read as usize % FRAMES].load(Ordering::Relaxed);
        self.read += 1;
        self.handed += 1;
        [
            f32::from_bits((both >> 32) as u32),
            f32::from_bits(both as u32),
        ]
    }
}

impl Drop for Listener<'_> {
    fn drop(&mut self) {
        self.ring.listeners.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PULL: usize = 480;

    fn push(ring: &Ring, blocks: usize) {
        for _ in 0..blocks {
            let at = ring.written.load(Ordering::Relaxed);
            let left = std::array::from_fn(|i| (at + i as u64 + 1) as f32);
            ring.push(&left, &left.map(|side: f32| -side));
        }
    }

    fn pull(listener: &mut Listener) -> Vec<f32> {
        (0..listener.take(PULL))
            .map(|_| {
                let [left, right] = listener.next();
                assert_eq!(left, -right);
                left
            })
            .collect()
    }

    fn frames(from: usize, count: usize) -> Vec<f32> {
        (from..from + count).map(|at| (at + 1) as f32).collect()
    }

    #[test]
    fn a_listener_waits_for_a_margin_and_then_misses_nothing() {
        let ring = Ring::new();
        push(&ring, 2);
        let mut listener = Listener::new(&ring);
        for _ in 0..3 {
            push(&ring, 1);
            assert!(pull(&mut listener).is_empty());
        }
        push(&ring, 1);
        assert_eq!(pull(&mut listener), frames(512, PULL));
        for turn in 1..60 {
            push(&ring, if turn % 8 == 7 { 1 } else { 2 });
            assert_eq!(pull(&mut listener), frames(512 + turn * PULL, PULL));
        }
        let last = ring.written.load(Ordering::Relaxed) as f32;
        listener.take(0);
        assert_eq!(ring.since_last(), (last, 60 * PULL as u64));
        assert_eq!(ring.since_last(), (0.0, 0));
    }

    #[test]
    fn a_late_listener_loses_the_oldest_and_a_dry_one_waits_again() {
        let ring = Ring::new();
        let mut listener = Listener::new(&ring);
        push(&ring, 40);
        for turn in 0..4 {
            let start = 40 * BLOCK - PROMPT.backlog + turn * PULL;
            assert_eq!(pull(&mut listener), frames(start, PULL));
        }
        assert_eq!(pull(&mut listener), frames(40 * BLOCK - 128, 128));
        push(&ring, 3);
        assert!(pull(&mut listener).is_empty());
        push(&ring, 1);
        assert_eq!(pull(&mut listener), frames(40 * BLOCK, PULL));
        assert_eq!(listener.take(10 * PROMPT.backlog), 4 * BLOCK - PULL);
    }

    #[test]
    fn a_patient_listener_waits_for_twice_the_margin_and_rides_over_a_late_mixer() {
        let ring = Ring::new();
        let mut listener = Listener::patient(&ring);
        push(&ring, 5);
        assert!(pull(&mut listener).is_empty());
        push(&ring, 1);
        assert_eq!(pull(&mut listener), frames(0, PULL));
        assert_eq!(pull(&mut listener), frames(PULL, PULL), "a mixer 10 ms late is not heard");
        push(&ring, 40);
        assert_eq!(pull(&mut listener), frames(46 * BLOCK - PATIENT.backlog, PULL));
    }

    #[test]
    fn silence_is_not_waited_for() {
        let ring = Ring::new();
        let mut listener = Listener::new(&ring);
        let quiet = [FLOOR * 0.99; BLOCK];
        for _ in 0..20 {
            ring.push(&quiet, &quiet);
            assert_eq!((ring.sounds(), listener.sounds(), listener.take(PULL)), (false, false, 0));
        }
        ring.push(&[0.0; BLOCK], &[-FLOOR; BLOCK]);
        assert!(ring.sounds() && listener.sounds());
        assert_eq!(ring.since_last(), (FLOOR, 0));
        listener.skip();
        assert!(!listener.sounds());
    }

    #[test]
    fn the_mixer_copies_only_for_a_listener() {
        let ring = Ring::new();
        assert!(!ring.heard());
        let listeners = [Listener::new(&ring), Listener::new(&ring)];
        assert!(ring.heard());
        let [first, second] = listeners;
        drop(first);
        assert!(ring.heard());
        drop(second);
        assert!(!ring.heard());
    }
}
