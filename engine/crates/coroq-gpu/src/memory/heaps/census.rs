// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::submission::frame;

pub(in crate::memory) const CLASSES: usize = 16;

pub(in crate::memory) enum Source {
    Owned,
    Uploaded,
    Hash,
    Shared,
    Card,
}

pub(in crate::memory) fn class(bytes: u64) -> Option<usize> {
    (1..=CLASSES as u64 * super::STEP)
        .contains(&bytes)
        .then(|| ((bytes - 1) / super::STEP) as usize)
}

fn age(frames: u64) -> usize {
    match frames {
        0..2 => 0,
        2..10 => 1,
        10..60 => 2,
        _ => 3,
    }
}

#[derive(Default)]
struct Demand {
    live: AtomicU64,
    peak: AtomicU64,
    burst: AtomicU64,
    frame_peak: AtomicU64,
}

impl Demand {
    fn open(&self, frame: u64) {
        self.peak
            .fetch_max(self.live.fetch_add(1, Relaxed) + 1, Relaxed);
        let key = frame << 32;
        let old = self.burst.fetch_update(Relaxed, Relaxed, |old| {
            (old >> 32 <= frame).then(|| old.max(key) + 1)
        });
        if let Ok(old) = old {
            self.frame_peak
                .fetch_max(old.saturating_sub(key) + 1, Relaxed);
        }
    }

    fn close(&self) {
        self.live.fetch_sub(1, Relaxed);
    }

    fn take_peak(&self) -> u64 {
        let peak = self.peak.swap(0, Relaxed);
        let live = self.live.load(Relaxed);
        self.peak.fetch_max(live, Relaxed);
        peak.max(live)
    }
}

type Bins = [AtomicU64; CLASSES];
static MADE: [Bins; 5] = [const { [const { AtomicU64::new(0) }; CLASSES] }; 5];
static AGES: [Bins; 4] = [const { [const { AtomicU64::new(0) }; CLASSES] }; 4];
static DEMAND: std::sync::LazyLock<[[Demand; CLASSES]; 2]> =
    std::sync::LazyLock::new(Default::default);

struct Sizes([AtomicU64; 5]);

fn sizes_of(useful: u64, taken: u64) -> [u64; 5] {
    [1, useful, useful.next_multiple_of(256), useful.next_multiple_of(4 << 10), taken]
}

impl Sizes {
    fn add(&self, sizes: [u64; 5]) {
        for (sum, bytes) in self.0.iter().zip(sizes) {
            sum.fetch_add(bytes, Relaxed);
        }
    }

    fn take(&self, sizes: [u64; 5]) {
        for (sum, bytes) in self.0.iter().zip(sizes) {
            sum.fetch_sub(bytes, Relaxed);
        }
    }

    fn line(&self) -> String {
        let [copies, useful, on_256, on_4k, taken] = self.0.each_ref().map(|sum| sum.load(Relaxed));
        let kb = |bytes: u64| bytes >> 10;
        format!(
            " under_1m_live copies={copies} useful_kb={} on_256_bytes_kb={} on_4_kib_kb={} taken_kb={}",
            kb(useful),
            kb(on_256),
            kb(on_4k),
            kb(taken)
        )
    }
}

static SIZES: Sizes = Sizes([const { AtomicU64::new(0) }; 5]);

pub(in crate::memory) struct Life {
    born: u64,
    slot: u8,
    index: u8,
    sizes: [u64; 5],
}

impl Life {
    pub(in crate::memory) fn begin(source: Source, bytes: u64) -> Option<Self> {
        let index = class(bytes)?;
        let born = frame::current();
        let slot = usize::from(matches!(source, Source::Shared));
        MADE[source as usize][index].fetch_add(1, Relaxed);
        DEMAND[slot][index].open(born);
        Some(Self {
            born,
            slot: slot as u8,
            index: index as u8,
            sizes: [0; 5],
        })
    }

    pub(in crate::memory) fn of_copy(source: Source, useful: u64, taken: u64) -> Option<Self> {
        let mut life = Self::begin(source, taken)?;
        life.sizes = sizes_of(useful, taken);
        SIZES.add(life.sizes);
        Some(life)
    }
}

impl Drop for Life {
    fn drop(&mut self) {
        SIZES.take(self.sizes);
        DEMAND[self.slot as usize][self.index as usize].close();
        let bucket = age(frame::current().saturating_sub(self.born));
        AGES[bucket][self.index as usize].fetch_add(1, Relaxed);
    }
}

pub(super) fn line() -> String {
    use std::fmt::Write;
    let mut line = String::from("classes_64k");
    for (name, counts) in ["owned", "uploaded", "hash", "shared", "card"]
        .into_iter()
        .zip(&MADE)
        .chain(
            ["age_0_1", "age_2_9", "age_10_59", "age_60_plus"]
                .into_iter()
                .zip(&AGES),
        )
    {
        let _ = write!(
            line,
            " {name}={:?}",
            counts.each_ref().map(|n| n.swap(0, Relaxed))
        );
    }
    for (place, demand) in ["card", "pc"].into_iter().zip(DEMAND.iter()) {
        let peak = demand.each_ref().map(Demand::take_peak);
        let burst = demand.each_ref().map(|d| d.frame_peak.swap(0, Relaxed));
        let _ = write!(line, " {place}_peak={peak:?} {place}_burst={burst:?}");
    }
    line + &SIZES.line()
}

#[cfg(test)]
#[test]
fn the_sizes_of_the_small_copies_say_what_their_alignment_costs() {
    let sizes = Sizes([const { AtomicU64::new(0) }; 5]);
    let (small, large) = (sizes_of(700, 64 << 10), sizes_of(70_000, 128 << 10));
    sizes.add(small);
    sizes.add(large);
    let line = " under_1m_live copies=2 useful_kb=69 on_256_bytes_kb=69 on_4_kib_kb=76 taken_kb=192";
    assert_eq!(sizes.line(), line);
    sizes.take(large);
    assert_eq!(sizes.line(), " under_1m_live copies=1 useful_kb=0 on_256_bytes_kb=0 on_4_kib_kb=4 taken_kb=64");
}
