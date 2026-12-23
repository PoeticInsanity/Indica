// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::spans::Times;
use super::wait::Pace;

const FRESH: Duration = Duration::from_secs(2);
const PACES: usize = 16;

static ROUNDS: AtomicU64 = AtomicU64::new(0);
static LAST: Mutex<Option<(Instant, Times<f32>)>> = Mutex::new(None);
static NEURAL: AtomicU64 = AtomicU64::new(0);
static PACES_US: Mutex<VecDeque<Pace>> = Mutex::new(VecDeque::new());

pub(super) fn publish(mean: Option<Times<f32>>) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = mean.map(|ms| (Instant::now(), ms));
    ROUNDS.fetch_add(1, Relaxed);
}

pub(crate) fn rounds() -> u64 {
    ROUNDS.load(Relaxed)
}

pub(super) fn neural(ms: f32) {
    if ms > 0.0 {
        let (count, _) = last_neural();
        NEURAL.store(u64::from(count.wrapping_add(1)) << 32 | u64::from(ms.to_bits()), Relaxed);
    }
}

pub(crate) fn last_neural() -> (u32, f32) {
    let both = NEURAL.load(Relaxed);
    ((both >> 32) as u32, f32::from_bits(both as u32))
}

pub(crate) fn paced(us: Pace) {
    let mut paces = PACES_US.lock().unwrap_or_else(|e| e.into_inner());
    if paces.len() == PACES {
        paces.pop_front();
    }
    paces.push_back(us);
}

pub(crate) fn take_paces() -> VecDeque<Pace> {
    std::mem::take(&mut *PACES_US.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn mean() -> Option<Times<f32>> {
    let last = *LAST.lock().unwrap_or_else(|e| e.into_inner());
    last.filter(|(at, _)| at.elapsed() < FRESH).map(|(_, ms)| ms)
}
