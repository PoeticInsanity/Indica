// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::spans::Times;

const FRESH: Duration = Duration::from_secs(2);

static ROUNDS: AtomicU64 = AtomicU64::new(0);
static LAST: Mutex<Option<(Instant, Times<f32>)>> = Mutex::new(None);

pub(super) fn publish(mean: Option<Times<f32>>) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = mean.map(|ms| (Instant::now(), ms));
    ROUNDS.fetch_add(1, Relaxed);
}

pub(crate) fn rounds() -> u64 {
    ROUNDS.load(Relaxed)
}

pub(crate) fn mean() -> Option<Times<f32>> {
    let last = *LAST.lock().unwrap_or_else(|e| e.into_inner());
    last.filter(|(at, _)| at.elapsed() < FRESH).map(|(_, ms)| ms)
}
