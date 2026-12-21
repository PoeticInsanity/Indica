// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{LazyLock, OnceLock};
use std::time::Instant;

const ANCHOR_FRESH_US: u64 = 100_000;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MouseAnchor {
    pub time_us: u64,
    pub counts: [i32; 2],
    pub epoch: u64,
    pub gain: [f64; 2],
}

impl MouseAnchor {
    pub(crate) fn valid(self, now: u64) -> bool {
        self.time_us != 0 && now.saturating_sub(self.time_us) <= ANCHOR_FRESH_US
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    pub time_us: u64,
    pub mouse_us: u64,
    pub mouse: [i32; 2],
    pub mouse_phase: [f64; 2],
    pub anchor: MouseAnchor,
    pub stick: [f64; 2],
    pub stick_age_us: u64,
    pub gameplay: bool,
    pub first_person: bool,
    pub vehicle: bool,
}

static SOURCE: OnceLock<fn() -> Input> = OnceLock::new();

pub fn set_input_source(source: fn() -> Input) {
    let _ = SOURCE.set(source);
}

static WANTED: AtomicBool = AtomicBool::new(false);

pub fn wanted() -> bool {
    WANTED.load(Relaxed)
}

pub(super) fn want(on: bool) {
    WANTED.store(on, Relaxed);
}

static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);

pub fn now_us() -> u64 {
    (Instant::now().saturating_duration_since(*EPOCH).as_micros() as u64).max(1)
}

static STICK: AtomicU64 = AtomicU64::new(0);
static STICK_AT: AtomicU64 = AtomicU64::new(0);

pub fn stick(x: f32, y: f32) {
    if !wanted() {
        return;
    }
    STICK.store(
        u64::from(x.to_bits()) | u64::from(y.to_bits()) << 32,
        Relaxed,
    );
    STICK_AT.store(now_us(), Relaxed);
}

const STICK_FRESH_US: u64 = 100_000;

fn stick_now(now: u64) -> ([f64; 2], u64) {
    let at = STICK_AT.load(Relaxed);
    let age = now.saturating_sub(at);
    if at == 0 || age > STICK_FRESH_US {
        return ([0.0; 2], 0);
    }
    let bits = STICK.load(Relaxed);
    let axis = |b: u32| {
        let v = f64::from(f32::from_bits(b));
        if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 }
    };
    ([axis(bits as u32), axis((bits >> 32) as u32)], age)
}

pub(crate) fn sample() -> Input {
    let now = now_us();
    let (stick, stick_age_us) = stick_now(now);
    let mut input = match SOURCE.get() {
        Some(read) => read(),
        None => Input {
            time_us: now,
            gameplay: true,
            ..Input::default()
        },
    };
    if input.time_us == 0 {
        input.time_us = now;
    }
    input.stick = stick;
    input.stick_age_us = stick_age_us;
    input
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_anchor_is_valid_only_while_fresh() {
        let anchor = MouseAnchor { time_us: 1_000, ..MouseAnchor::default() };
        assert!(anchor.valid(1_000));
        assert!(anchor.valid(1_000 + ANCHOR_FRESH_US));
        assert!(!anchor.valid(1_001 + ANCHOR_FRESH_US));
        assert!(!MouseAnchor::default().valid(5));
    }

    #[test]
    fn without_a_source_the_sample_is_gameplay_with_no_mouse() {
        let input = sample();
        assert!(input.time_us != 0);
        assert_eq!(input.anchor, MouseAnchor::default());
    }
}
