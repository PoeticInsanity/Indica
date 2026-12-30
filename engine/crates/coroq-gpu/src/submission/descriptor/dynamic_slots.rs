// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicU32, AtomicU64};

pub(crate) mod on_demand;

static RINGS: AtomicU64 = AtomicU64::new(0);

pub(crate) trait Parked<R> {
    fn take_parked(&self) -> Option<R>;
}

impl<R> Parked<R> for Mutex<Option<R>> {
    fn take_parked(&self) -> Option<R> {
        self.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

static PEAK: AtomicU32 = AtomicU32::new(0);
static PEAK_EIGHTH: AtomicU32 = AtomicU32::new(0);

#[cfg(feature = "diagnostics")]
pub(crate) fn peak() -> u32 {
    PEAK.load(Relaxed)
}

#[cold]
fn note_peak(used: u32, capacity: u32) {
    if PEAK.fetch_max(used, Relaxed) >= used || capacity == 0 {
        return;
    }
    let eighth = (u64::from(used) * 8 / u64::from(capacity)) as u32;
    if eighth >= 4 && PEAK_EIGHTH.fetch_max(eighth, Relaxed) < eighth {
        tracing::info!(
            used,
            capacity,
            "dynamic descriptor slots: new peak, {}% of the slots in use",
            u64::from(used) * 100 / u64::from(capacity),
        );
    }
}

const SMALL_RUN: u32 = 16;

fn low_bits(len: u32) -> u64 {
    if len >= 64 { u64::MAX } else { (1u64 << len) - 1 }
}

fn word_mask(w: usize, start: u32, end: u32) -> u64 {
    let base = w as u32 * 64;
    let first = start.saturating_sub(base);
    let last = (end - base).min(64);
    low_bits(last) & !low_bits(first)
}

fn zero_run(mut bits: u64, n: u32) -> Option<u32> {
    if n == 0 || n > 64 {
        return None;
    }
    let mut offset = 0;
    while offset <= 64 - n {
        let clear = bits.trailing_zeros().min(64 - offset);
        if clear >= n {
            return Some(offset);
        }
        bits >>= clear;
        let taken = bits.trailing_ones();
        offset += clear + taken;
        if taken == 64 {
            break;
        }
        bits >>= taken;
    }
    None
}

fn hint(summary: &mut [u64], w: usize, set: bool) {
    let bit = 1u64 << (w % 64);
    if set {
        summary[w / 64] |= bit;
    } else {
        summary[w / 64] &= !bit;
    }
}

struct Slots {
    total: u32,
    bits: Vec<u64>,
    padding: u64,
    used: Vec<u64>,
    full: Vec<u64>,
    small: Vec<u64>,
    small_at: usize,
    large_at: u32,
    cursor: usize,
}

impl Slots {
    fn new(total: u32) -> Self {
        let words = total.div_ceil(64) as usize;
        let padding = if total.is_multiple_of(64) { 0 } else { !low_bits(total % 64) };
        let summaries = words.div_ceil(64);
        let mut slots = Self {
            total,
            bits: (0..words).map(|w| if w + 1 == words { padding } else { 0 }).collect(),
            padding,
            used: vec![0; summaries],
            full: vec![0; summaries],
            small: vec![0; summaries],
            small_at: usize::MAX,
            large_at: 0,
            cursor: 0,
        };
        if let Some(last) = words.checked_sub(1) {
            slots.note(last);
        }
        slots
    }

    fn picked(summary: &[u64], w: usize) -> bool {
        summary[w / 64] & 1 << (w % 64) != 0
    }

    fn note(&mut self, w: usize) {
        let padding = if w + 1 == self.bits.len() { self.padding } else { 0 };
        let bits = self.bits[w];
        hint(&mut self.used, w, bits & !padding != 0);
        hint(&mut self.full, w, bits == u64::MAX);
        if bits & !padding == 0 {
            hint(&mut self.small, w, false);
        }
    }

    fn alloc(&mut self, n: u32) -> Option<u32> {
        if n == 0 || n > self.total {
            return None;
        }
        let placed = if n <= SMALL_RUN { self.alloc_small(n) } else { self.alloc_large(n) };
        placed.or_else(|| self.alloc_scan(n))
    }

    fn alloc_small(&mut self, n: u32) -> Option<u32> {
        let words = self.bits.len();
        let at = self.small_at;
        let fits = |slots: &Self, w: usize| zero_run(slots.bits[w], n).is_some();
        let packed = (at < words
            && Self::picked(&self.small, at)
            && Self::picked(&self.used, at)
            && fits(self, at))
        .then_some(at);
        let below = at.min(words);
        let (w, opened) = match packed {
            Some(w) => (w, false),
            None => match self.word_down(below, |s, sw| s.small[sw] & s.used[sw] & !s.full[sw], fits) {
                Some(w) => (w, false),
                None => (self.word_down(words, |s, sw| !s.used[sw], fits)?, true),
            },
        };
        let placed = self.claim_in_word(w, n)?;
        if opened {
            hint(&mut self.small, w, true);
        }
        self.small_at = w;
        Some(placed)
    }

    fn alloc_large(&mut self, n: u32) -> Option<u32> {
        let at = self.large_at.min(self.total);
        for (from, to) in [(at, self.total), (0, at.saturating_add(n).min(self.total))] {
            if let Some(start) = self.find_large_run(from, to, n)
                && self.claim_range(start, n)
            {
                self.large_at = (start + n) % self.total;
                return Some(start);
            }
        }
        None
    }

    fn find_large_run(&self, mut at: u32, to: u32, n: u32) -> Option<u32> {
        let mut len = 0;
        while at < to {
            let w = (at / 64) as usize;
            if Self::picked(&self.small, w) || Self::picked(&self.full, w) {
                len = 0;
                at = (w as u32 + 1) * 64;
                continue;
            }
            let offset = at % 64;
            let bits = self.bits[w] >> offset;
            if bits & 1 != 0 {
                len = 0;
                at += bits.trailing_ones().min(64 - offset);
            } else {
                let clear = bits.trailing_zeros().min(64 - offset);
                let start = at - len;
                len += clear;
                if len >= n {
                    return Some(start);
                }
                at += clear;
            }
        }
        None
    }

    fn word_down(
        &self,
        below: usize,
        pick: impl Fn(&Self, usize) -> u64,
        fits: impl Fn(&Self, usize) -> bool,
    ) -> Option<usize> {
        let words = self.bits.len();
        for upper in [false, true] {
            if upper && below >= words {
                break;
            }
            for sw in (0..self.used.len()).rev() {
                let base = sw * 64;
                let valid = low_bits((words - base).min(64) as u32);
                let under = low_bits(below.saturating_sub(base).min(64) as u32);
                let mut picked = pick(self, sw) & valid & if upper { !under } else { under };
                while picked != 0 {
                    let bit = 63 - picked.leading_zeros() as usize;
                    picked &= !(1u64 << bit);
                    if fits(self, base + bit) {
                        return Some(base + bit);
                    }
                }
            }
        }
        None
    }

    fn alloc_scan(&mut self, n: u32) -> Option<u32> {
        let words = self.bits.len();
        if n <= 64 {
            let cursor = self.cursor % words;
            for offset in 0..words {
                if let Some(at) = self.claim_in_word((cursor + offset) % words, n) {
                    return Some(at);
                }
            }
            if n == 1 {
                return None;
            }
        }
        let start = self.find_run(0, n)?;
        self.claim_range(start, n).then_some(start)
    }

    fn claim_in_word(&mut self, w: usize, n: u32) -> Option<u32> {
        let bit = zero_run(self.bits[w], n)?;
        self.bits[w] |= low_bits(n) << bit;
        self.claimed(w);
        self.note(w);
        Some(w as u32 * 64 + bit)
    }

    fn claim_range(&mut self, start: u32, n: u32) -> bool {
        let end = start + n;
        let (first, last) = ((start / 64) as usize, ((end - 1) / 64) as usize);
        if (first..=last).any(|w| self.bits[w] & word_mask(w, start, end) != 0) {
            return false;
        }
        for w in first..=last {
            self.bits[w] |= word_mask(w, start, end);
            self.note(w);
        }
        self.claimed(last);
        true
    }

    fn claimed(&mut self, w: usize) {
        if self.bits[w] == u64::MAX {
            self.cursor = (w + 1) % self.bits.len();
        }
    }

    fn find_run(&self, mut at: u32, n: u32) -> Option<u32> {
        let mut len = 0;
        while at < self.total {
            let offset = at % 64;
            let bits = self.bits[(at / 64) as usize] >> offset;
            if bits & 1 != 0 {
                at += bits.trailing_ones().min(self.total - at);
                len = 0;
            } else {
                let clear = bits.trailing_zeros().min(64 - offset);
                let start = at - len;
                len += clear;
                if len >= n {
                    return Some(start);
                }
                at += clear;
            }
        }
        None
    }

    fn release(&mut self, first: u32, end: u32, was_empty: bool) -> u32 {
        if first >= end {
            return 0;
        }
        let mut freed = 0;
        for w in (first / 64) as usize..=((end - 1) / 64) as usize {
            let taken = self.bits[w] & word_mask(w, first, end);
            if taken == 0 {
                continue;
            }
            self.bits[w] &= !taken;
            self.note(w);
            freed += taken.count_ones();
        }
        if freed != 0 && was_empty {
            self.cursor = (first / 64) as usize;
        }
        freed
    }
}

pub(crate) struct SlotRing {
    serial: u64,
    count: u32,
    taken: Mutex<Slots>,
    free: AtomicU32,
    too_long: AtomicU32,
    peak: AtomicU32,
}

impl SlotRing {
    pub(crate) fn new(count: u32, reserved: u32) -> Self {
        let mut slots = Slots::new(count);
        let reserved = reserved.min(count);
        if reserved > 0 {
            slots.claim_range(0, reserved);
        }
        Self {
            serial: RINGS.fetch_add(1, Relaxed) + 1,
            count,
            taken: Mutex::new(slots),
            free: AtomicU32::new(count - reserved),
            too_long: AtomicU32::new(u32::MAX),
            peak: AtomicU32::new(reserved),
        }
    }

    pub(crate) fn serial(&self) -> u64 {
        self.serial
    }

    #[cfg(any(test, feature = "diagnostics"))]
    pub(crate) fn free(&self) -> u32 {
        self.free.load(Relaxed)
    }

    fn used(&self) -> u32 {
        self.count - self.free.load(Relaxed)
    }

    fn is_low(&self) -> bool {
        self.free.load(Relaxed) < self.count / 4
    }

    pub(crate) fn take(&self, n: u32) -> Option<u32> {
        if n == 0 || n > self.count {
            return None;
        }
        let mut slots = self.taken.lock().unwrap_or_else(|e| e.into_inner());
        let enough = self.free.load(Relaxed) >= n && n < self.too_long.load(Relaxed);
        let found = if enough { slots.alloc(n) } else { None };
        let Some(first) = found else {
            if enough {
                self.too_long.fetch_min(n, Relaxed);
            }
            return None;
        };
        self.free.fetch_sub(n, Relaxed);
        let used = self.count - self.free.load(Relaxed);
        let new_peak = used > self.peak.load(Relaxed);
        if new_peak {
            self.peak.store(used, Relaxed);
        }
        drop(slots);
        if new_peak {
            note_peak(used, self.count);
        }
        Some(first)
    }

    pub(crate) fn give_back<R, P: Parked<R>>(
        &self,
        serial: u64,
        first: u32,
        n: u32,
        parked: &[P],
    ) -> Vec<R> {
        if serial != self.serial {
            return Vec::new();
        }
        let first = first as usize;
        let end = first.saturating_add(n as usize).min(self.count as usize);
        let old: Vec<R> = parked
            .get(first..end)
            .into_iter()
            .flatten()
            .filter_map(Parked::take_parked)
            .collect();
        let mut slots = self.taken.lock().unwrap_or_else(|e| e.into_inner());
        let given = slots.release(first as u32, end as u32, self.free.load(Relaxed) == 0);
        if given != 0 {
            self.free.fetch_add(given, Relaxed);
            self.too_long.store(u32::MAX, Relaxed);
        }
        drop(slots);
        #[cfg(test)]
        tests::given_back();
        old
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        static GIVEN_BACK: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    pub(super) fn given_back() {
        GIVEN_BACK.with(|g| g.set(g.get() + 1));
    }

    fn release(slots: &mut Slots, at: u32, n: u32) -> u32 {
        slots.release(at, at + n, false)
    }

    #[test]
    fn small_runs_pack_from_the_top_and_large_runs_go_side_by_side() {
        let mut split = Slots::new(64 * 8);
        assert_eq!(split.alloc(8), Some(7 * 64), "a small run opens the highest free word");
        assert_eq!(split.alloc(16), Some(7 * 64 + 8), "and the next packs beside it");
        assert_eq!(split.alloc(42), Some(0), "a bundle starts at the bottom");
        assert_eq!(split.alloc(130), Some(42), "the next lies beside it");
        assert_eq!(split.alloc(1), Some(7 * 64 + 24));
        assert_eq!(release(&mut split, 7 * 64, 8), 8);
        assert_eq!(split.alloc(4), Some(7 * 64), "a hole of a word in use is filled first");

        let mut short = Slots::new(70);
        assert!(short.claim_range(0, 1));
        assert_eq!(short.alloc(64), Some(1), "64 slots across the word boundary");
        assert_eq!(short.alloc(16), None, "the last word is padded");
        assert_eq!(release(&mut short, 1, 64), 64);
        assert_eq!(release(&mut short, 1, 64), 0);
    }

    #[test]
    fn the_ring_gives_back_exactly_what_it_took() {
        let ring = SlotRing::new(2048 + 13, 1);
        let mut held = Vec::new();
        for turn in 0..400u32 {
            let n = [1, 16, 64, 128][(turn % 4) as usize];
            if let Some(at) = ring.take(n) {
                assert!(at >= 1 && at + n <= 2048 + 13);
                assert!(held.iter().all(|&(a, m): &(u32, u32)| at + n <= a || a + m <= at), "overlap at {at}");
                held.push((at, n));
            }
            if turn % 3 == 0 && !held.is_empty() {
                let (at, n) = held.remove(0);
                ring.give_back::<(), std::sync::Mutex<Option<()>>>(ring.serial(), at, n, &[]);
            }
        }
        for (at, n) in held.drain(..) {
            ring.give_back::<(), std::sync::Mutex<Option<()>>>(ring.serial(), at, n, &[]);
        }
        assert_eq!(ring.free(), 2048 + 12);
        assert_eq!(ring.take(2048 + 12), Some(1));
        assert_eq!(ring.take(1), None);
        assert!(GIVEN_BACK.with(|g| g.get()) > 0);
        assert!(SlotRing::new(0, 1).take(1).is_none());
    }

    fn churn(cap: u32, free_pct: u32, frames: u32) -> (u32, u32) {
        let mut pool = Slots::new(cap);
        assert!(pool.claim_range(0, 1));
        let mut free = cap - 1;
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut rand = move |m: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % m
        };
        let floor = cap / 100 * free_pct;
        let mut held: Vec<(u32, u32, u32)> = Vec::new();
        let (mut refused, mut asked) = (0u32, 0u32);
        for frame in 0..frames {
            held.retain(|&(retire, at, n)| {
                if retire > frame {
                    return true;
                }
                assert_eq!(release(&mut pool, at, n), n);
                free += n;
                false
            });
            while free > floor {
                let small = rand(10) < 7;
                let n = if small { [1, 8, 16][rand(3) as usize] } else { [33, 42, 48, 64][rand(4) as usize] };
                let long = rand(1000) < if small { 15 } else { 5 };
                let life = if long { 100 + rand(700) } else { 1 + rand(3) } as u32;
                asked += u32::from(!small);
                match pool.alloc(n) {
                    Some(at) => {
                        free -= n;
                        held.push((frame + life, at, n));
                    }
                    None => {
                        refused += u32::from(!small);
                        break;
                    }
                }
            }
            for n in 42..=64 {
                asked += 1;
                match pool.alloc(n) {
                    Some(at) => assert_eq!(release(&mut pool, at, n), n),
                    None => refused += 1,
                }
            }
        }
        for &(_, at, n) in &held {
            assert_eq!(release(&mut pool, at, n), n);
        }
        (refused, asked)
    }

    #[test]
    fn mixed_lifetimes_never_strand_a_bundle_run() {
        for cap in [130_816, 32 * 1024] {
            let (refused, asked) = churn(cap, 28, 1200);
            assert_eq!(refused, 0, "{refused} of {asked} bundles refused at 28% of {cap} free");
        }
        let (refused, asked) = churn(32 * 1024, 24, 1500);
        assert!(refused * 1000 < asked, "{refused} of {asked} bundles refused at 24% free");
    }
}
