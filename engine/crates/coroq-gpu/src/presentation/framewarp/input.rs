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
    pub part: [f64; 2],
    pub epoch: u64,
    pub gain: [f64; 2],
}

impl MouseAnchor {
    pub(crate) fn valid(self, now: u64) -> bool {
        self.time_us != 0 && now.saturating_sub(self.time_us) <= ANCHOR_FRESH_US
    }

    pub(super) fn counts_to(self, axis: usize, counts: i32) -> f64 {
        f64::from(counts.wrapping_sub(self.counts[axis])) - self.part[axis]
    }

    pub(super) fn counts_between(self, axis: usize, to: MouseAnchor) -> f64 {
        self.counts_to(axis, to.counts[axis]) + to.part[axis]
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

impl Input {
    pub(crate) fn moved_on(self, counts: [f64; 2], us: u64) -> Input {
        let later = |at: u64| if at == 0 { 0 } else { at + us };
        let from = self.anchor;
        let taken = [0, 1].map(|i| from.part[i] + counts[i]);
        let counts = [0, 1].map(|i| from.counts[i].wrapping_add(taken[i].floor() as i32));
        let part = taken.map(|counts| counts - counts.floor());
        let anchor = MouseAnchor { time_us: later(from.time_us), counts, part, ..from };
        Input { time_us: later(self.time_us), mouse: counts, anchor, ..self }
    }

    pub(crate) fn on_the_way(self, to: Input, part: f64) -> Input {
        let time = |from: u64, to: u64| (from as f64 + (to as f64 - from as f64) * part).max(1.0) as u64;
        let after = |from: i32, counts: f64| from.wrapping_add(counts.floor() as i32);
        let (a, b) = (self.anchor, to.anchor);
        let comparable = a.time_us != 0 && b.time_us != 0 && a.epoch == b.epoch;
        let taken = [0, 1].map(|i| a.part[i] + a.counts_between(i, b) * part);
        let anchor = MouseAnchor {
            time_us: time(a.time_us, b.time_us),
            counts: [0, 1].map(|i| after(a.counts[i], taken[i])),
            part: taken.map(|counts| counts - counts.floor()),
            ..b
        };
        Input {
            time_us: time(self.time_us, to.time_us),
            mouse: [0, 1].map(|i| after(self.mouse[i], f64::from(to.mouse[i].wrapping_sub(self.mouse[i])) * part)),
            anchor: if comparable { anchor } else { MouseAnchor::default() },
            stick: [0, 1].map(|i| self.stick[i] + (to.stick[i] - self.stick[i]) * part.min(1.0)),
            gameplay: self.gameplay && to.gameplay,
            ..to
        }
    }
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

    fn read(time_us: u64, taken: [i32; 2], pending: i32) -> Input {
        let anchor = MouseAnchor { time_us: time_us - 400, counts: taken, epoch: 3, gain: [0.002; 2], ..MouseAnchor::default() };
        let mouse = [taken[0].wrapping_add(pending), taken[1]];
        Input { time_us, mouse, anchor, stick: [f64::from(pending) / 8.0, 0.0], gameplay: true, ..Input::default() }
    }

    #[test]
    fn what_was_read_half_way_keeps_the_half_of_a_count() {
        let (from, to) = (read(100_000, [i32::MAX - 2, 7], 2), read(128_000, [i32::MIN + 4, 2], 6));
        let half = from.on_the_way(to, 0.5);
        assert_eq!((half.time_us, half.anchor.time_us), (114_000, 113_600));
        assert_eq!((half.anchor.counts, half.anchor.part), ([i32::MIN, 4], [0.5; 2]), "seven counts one way, five the other");
        let to_the_half = [0, 1].map(|axis| from.anchor.counts_between(axis, half.anchor));
        let from_the_half = [0, 1].map(|axis| half.anchor.counts_between(axis, to.anchor));
        assert_eq!([to_the_half, from_the_half], [[3.5, -2.5]; 2]);
        assert_eq!(half.anchor.counts_to(0, i32::MIN + 4), 3.5);
        assert_eq!((half.mouse, half.stick), ([i32::MIN + 4, 4], [0.5, 0.0]));
        assert_eq!((half.anchor.gain, half.anchor.epoch, half.gameplay), ([0.002; 2], 3, true));
    }

    #[test]
    fn what_was_read_goes_on_as_it_went_past_the_last_reading() {
        let (from, to) = (read(100_000, [10, 0], 2), read(128_000, [20, 0], 6));
        let further = from.on_the_way(to, 1.25);
        assert_eq!((further.time_us, further.anchor.time_us, further.anchor.counts), (135_000, 134_600, [22, 0]));
        assert_eq!((further.anchor.part, further.stick), ([0.5, 0.0], to.stick));
        assert_eq!(from.on_the_way(to, 1.0), to);
    }

    #[test]
    fn what_was_read_moves_on_to_where_the_mouse_will_have_gone() {
        let (from, to) = (read(100_000, [i32::MAX - 2, 7], 2), read(128_000, [i32::MIN + 4, 2], 0));
        let there = from.moved_on([0, 1].map(|axis| from.anchor.counts_between(axis, to.anchor)), 28_000);
        assert_eq!((there.anchor, there.mouse, there.time_us), (to.anchor, to.mouse, to.time_us));
        let near = from.moved_on([7.25, -3.5], 28_000);
        assert_eq!((near.anchor.counts, near.anchor.part), ([i32::MIN + 4, 3], [0.25, 0.5]));
        let half = from.on_the_way(near, 0.5);
        assert_eq!([0, 1].map(|axis| from.anchor.counts_between(axis, half.anchor)), [3.625, -1.75]);
        assert_eq!((half.anchor.time_us, half.time_us), (113_600, 114_000));
        assert_eq!(Input::default().moved_on([3.0, 0.0], 9).anchor.time_us, 0, "a mouse no camera read");
    }

    #[test]
    fn no_mouse_is_said_half_way_between_two_counts_that_cannot_be_compared() {
        let from = read(100_000, [10, 0], 0);
        let anew = Input { anchor: MouseAnchor { epoch: 4, ..read(128_000, [90, 0], 0).anchor }, ..read(128_000, [90, 0], 0) };
        let without = Input { anchor: MouseAnchor::default(), ..anew };
        for to in [anew, without] {
            let half = from.on_the_way(to, 0.5);
            assert_eq!((half.anchor, half.time_us), (MouseAnchor::default(), 114_000));
        }
        assert!(!from.on_the_way(Input { gameplay: false, ..read(128_000, [20, 0], 0) }, 0.5).gameplay);
    }

    #[test]
    fn without_a_source_the_sample_is_gameplay_with_no_mouse() {
        let input = sample();
        assert!(input.time_us != 0);
        assert_eq!(input.anchor, MouseAnchor::default());
    }
}
