// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::spans::Times;
use super::wait::{Drawn, Early, Pace};

const FRESH: Duration = Duration::from_secs(2);
const PACES: usize = 16;

static ROUNDS: AtomicU64 = AtomicU64::new(0);
static LAST: Mutex<Option<(Instant, Times<f32>)>> = Mutex::new(None);
static NEURAL: AtomicU64 = AtomicU64::new(0);
static UNSENT: Mutex<Option<f32>> = Mutex::new(None);
static AGAIN: Mutex<Option<(Instant, f32)>> = Mutex::new(None);
static PACES_US: Mutex<VecDeque<Pace>> = Mutex::new(VecDeque::new());
static TURNS_US: Mutex<VecDeque<Early>> = Mutex::new(VecDeque::new());
static DRAWN: Mutex<VecDeque<Drawn>> = Mutex::new(VecDeque::new());

pub(super) fn publish(mean: Option<Times<f32>>) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = mean.map(|ms| (Instant::now(), ms));
    ROUNDS.fetch_add(1, Relaxed);
}

pub(super) fn waited(unsent_ms: Option<f32>) {
    *UNSENT.lock().unwrap_or_else(|e| e.into_inner()) = unsent_ms;
}

pub(crate) fn unsent() -> Option<f32> {
    *UNSENT.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn rounds() -> u64 {
    ROUNDS.load(Relaxed)
}

pub(crate) fn neural(ms: f32) {
    if ms > 0.0 {
        let (count, _) = last_neural();
        NEURAL.store(u64::from(count.wrapping_add(1)) << 32 | u64::from(ms.to_bits()), Relaxed);
    }
}

pub(super) fn drew_again(ms: f64) {
    *AGAIN.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), ms as f32));
}

pub(crate) fn again() -> Option<f32> {
    let last = *AGAIN.lock().unwrap_or_else(|e| e.into_inner());
    last.filter(|(at, _)| at.elapsed() < FRESH).map(|(_, ms)| ms)
}

pub(crate) fn last_neural() -> (u32, f32) {
    let both = NEURAL.load(Relaxed);
    ((both >> 32) as u32, f32::from_bits(both as u32))
}

fn keep<T>(last: &Mutex<VecDeque<T>>, one: T) {
    let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
    if last.len() == PACES {
        last.pop_front();
    }
    last.push_back(one);
}

fn take<T>(last: &Mutex<VecDeque<T>>) -> VecDeque<T> {
    std::mem::take(&mut *last.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn paced(us: Pace) {
    keep(&PACES_US, us);
}

pub(crate) fn take_paces() -> VecDeque<Pace> {
    take(&PACES_US)
}

pub(crate) fn turned(us: Early) {
    keep(&TURNS_US, us);
}

pub(crate) fn take_turns() -> VecDeque<Early> {
    take(&TURNS_US)
}

pub(crate) fn drawn(image: Drawn) {
    keep(&DRAWN, image);
}

pub(crate) fn take_drawn() -> VecDeque<Drawn> {
    take(&DRAWN)
}

pub(crate) fn mean() -> Option<Times<f32>> {
    let last = *LAST.lock().unwrap_or_else(|e| e.into_inner());
    last.filter(|(at, _)| at.elapsed() < FRESH).map(|(_, ms)| ms)
}
