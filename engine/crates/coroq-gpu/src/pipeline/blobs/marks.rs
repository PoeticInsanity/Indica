// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use super::super::driver_cache::places::{self, Before, Counts};

pub(super) const ELSEWHERE: &str = "its static samplers stood at other places when it was kept";

const TAG: &[u8; 8] = b"COROQ-SP";
const MARK: usize = TAG.len() + size_of::<u64>();

const SMALL: usize = 64 << 10;
const ENOUGH_ALIKE: u32 = 48;
const ENOUGH_APART: u32 = 6;
const ENOUGH_WITHOUT: u32 = 48;
const MOST: u32 = 96;

thread_local! {
    static NAMED: RefCell<(String, bool)> = const { RefCell::new((String::new(), false)) };
}

pub(super) fn named(name: &str, with_table: bool) {
    NAMED.with_borrow_mut(|named| {
        name.clone_into(&mut named.0);
        named.1 = with_table;
    });
}

fn with_table(name: &str) -> Option<bool> {
    NAMED.with_borrow(|named| (named.0 == name).then_some(named.1))
}

fn split(stored: &[u8]) -> (&[u8], Option<u64>) {
    match stored.split_last_chunk::<MARK>() {
        Some((blob, mark)) if mark.starts_with(TAG) => {
            (blob, mark[TAG.len()..].try_into().ok().map(u64::from_le_bytes))
        }
        _ => (stored, None),
    }
}

pub(super) fn blob(stored: &[u8]) -> &[u8] {
    split(stored).0
}

pub(super) fn start_of(name: &str, stored: &[u8]) -> Option<u64> {
    if with_table(name) == Some(false) { places::today() } else { split(stored).1 }
}

pub(super) fn marked(name: &str, blob: &[u8]) -> Arc<[u8]> {
    match places::today().filter(|_| with_table(name) != Some(false)) {
        Some(start) => with_mark(blob, start).into(),
        None => Arc::from(blob),
    }
}

fn with_mark(blob: &[u8], start: u64) -> Vec<u8> {
    [blob, TAG, &start.to_le_bytes()].concat()
}

pub(super) fn made_elsewhere(name: &str, stored: &[u8]) -> bool {
    let elsewhere = places::today().is_some_and(|today| match split(stored).1 {
        Some(start) => start != today,
        None => with_table(name) == Some(true) && places::before() == Before::Elsewhere,
    });
    static SAID: AtomicBool = AtomicBool::new(false);
    if elsewhere && !SAID.swap(true, Relaxed) {
        tracing::info!(name, "pipeline blobs: one is made again, as will be the others like it: {ELSEWHERE}");
    }
    elsewhere
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Compared {
    Alike,
    Apart,
    Unsure,
}

fn compared(kept: &[u8], now: impl Fn() -> Option<Vec<u8>>) -> Option<Compared> {
    let first = now()?;
    Some(if places::same_program(kept, &first) {
        Compared::Alike
    } else if now().is_some_and(|second| places::same_program(&second, &first)) {
        Compared::Apart
    } else {
        Compared::Unsure
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sample {
    with: [u32; 3],
    without: [u32; 3],
}

impl Sample {
    fn of([with, without]: Counts) -> Sample {
        Sample { with: with.map(u32::from), without: without.map(u32::from) }
    }

    fn counts(self) -> Counts {
        [self.with, self.without].map(|counts| counts.map(|count| count.min(u8::MAX.into()) as u8))
    }

    fn and(mut self, samplers: bool, one: Compared) -> Sample {
        let counts = if samplers { &mut self.with } else { &mut self.without };
        counts[one as usize] += 1;
        self
    }

    fn wants(self, samplers: bool) -> bool {
        let [alike, apart, unsure] = self.with;
        if samplers { alike + apart + unsure < MOST } else { apart > 0 && self.without[0] < ENOUGH_WITHOUT }
    }

    fn says(self) -> Before {
        let ([alike, apart, unsure], [without_alike, without_apart, without_unsure]) = (self.with, self.without);
        let some_apart = apart >= ENOUGH_APART && 8 * apart >= alike + apart;
        let told = without_alike >= ENOUGH_WITHOUT;
        if without_apart == 0 && some_apart && told {
            Before::Elsewhere
        } else if without_apart > 0
            || without_unsure >= MOST
            || (apart == 0 && alike >= ENOUGH_ALIKE)
            || (alike + apart + unsure >= MOST && (told || !some_apart))
        {
            Before::Fits
        } else {
            Before::NotAsked
        }
    }
}

static SAMPLE: LazyLock<Mutex<Sample>> = LazyLock::new(|| Mutex::new(Sample::of(places::sample())));
static STOPPED: AtomicBool = AtomicBool::new(false);

pub(super) struct Sampling {
    sample: MutexGuard<'static, Sample>,
    samplers: bool,
}

pub(super) fn sampling(name: &str, stored: &[u8]) -> Option<Sampling> {
    let (kept, mark) = split(stored);
    let asked = || mark.is_none() && kept.len() <= SMALL && places::sampled() && !STOPPED.load(Relaxed);
    let samplers = with_table(name).filter(|_| asked())?;
    let sample = SAMPLE.try_lock().ok().filter(|sample| sample.wants(samplers) && asked())?;
    Some(Sampling { sample, samplers })
}

impl Sampling {
    pub(super) fn found_elsewhere(self, name: &str, stored: &[u8], compiled: impl Fn() -> Option<Vec<u8>>) -> bool {
        let Sampling { mut sample, samplers } = self;
        let kept = blob(stored);
        let Some(one) = compared(kept, compiled) else {
            STOPPED.store(true, Relaxed);
            tracing::info!(
                name,
                "pipeline blobs: one could not be compiled beside its blob, the sample goes on in the next start"
            );
            return false;
        };
        *sample = sample.and(samplers, one);
        let (Sample { with, without }, verdict) = (*sample, sample.says());
        let settled = places::settle_before(verdict, sample.counts());
        drop(sample);
        tracing::debug!(
            name,
            samplers,
            bytes = kept.len(),
            ?one,
            "pipeline blobs: one kept before the starts were asked where the static samplers stand, compiled beside it"
        );
        match verdict {
            Before::Fits if settled => tracing::info!(
                ?with,
                ?without,
                "pipeline blobs: the ones kept before the starts were asked where the static samplers stand are used: \
                 a sample of them, compiled again, gives what was kept, or tells nothing (alike, apart, unsure; with \
                 static samplers, then without)"
            ),
            Before::Elsewhere if settled => tracing::warn!(
                ?with,
                ?without,
                "pipeline blobs: the ones kept before the starts were asked where the static samplers stand read \
                 others: those with static samplers are made again, once (alike, apart, unsure; with static samplers, \
                 then without)"
            ),
            _ => {}
        }
        samplers && one == Compared::Apart
    }
}

#[cfg(test)]
mod tests;
