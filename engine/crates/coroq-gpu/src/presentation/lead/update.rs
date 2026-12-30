// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use crate::diag::turns::{Turns, taken};
use crate::presentation::middle_image;

const SWITCH: &str = "COROQ_TICK_PACE_UPDATE";
const LOOKED_OVER: usize = 8;
const LEFT_US: i64 = 1_500;
const LONGER_US: i64 = 500;
const SHORTER_US: i64 = 2_000;
const MOST_US: i64 = 25_000;
const LATE_US: i64 = 400;

static UPDATES: Mutex<Updates> = Mutex::new(Updates::new());

#[derive(Clone, Copy)]
struct Sum {
    updates: u64,
    held_us: i64,
    stood_us: i64,
    late: u64,
}

impl Sum {
    const NONE: Sum = Sum { updates: 0, held_us: 0, stood_us: 0, late: 0 };

    fn said(&self) -> String {
        let ms = |us: i64| us as f64 / 1e3 / self.updates.max(1) as f64;
        format!(
            "over {} game ticks, held {:.2} ms before one and done {:.2} ms before its image was taken, {} times too late",
            self.updates,
            ms(self.held_us),
            ms(self.stood_us),
            self.late,
        )
    }
}

pub(super) struct Updates {
    could_wait: VecDeque<i64>,
    asked: i64,
    held: i64,
    on: bool,
    seen: bool,
    stood: [i64; 2],
    sums: [Sum; 2],
}

impl Updates {
    pub(super) const fn new() -> Updates {
        Updates { could_wait: VecDeque::new(), asked: 0, held: 0, on: false, seen: false, stood: [0; 2], sums: [Sum::NONE; 2] }
    }

    pub(super) fn one_image_a_step(&mut self) {
        self.asked = 0;
        self.seen = false;
    }

    pub(super) fn asks(&mut self, on: bool) -> i64 {
        self.on = on;
        if !on || !self.seen {
            self.could_wait.clear();
        }
        if !std::mem::take(&mut self.seen) {
            self.asked = 0;
        }
        let known = self.could_wait.len() == LOOKED_OVER;
        let least = self.could_wait.iter().copied().min().filter(|_| known).unwrap_or(0);
        self.asked = (least - LEFT_US).clamp(self.asked - SHORTER_US, self.asked + LONGER_US).clamp(0, MOST_US);
        self.asked
    }

    #[cfg(test)]
    pub(super) fn held(&mut self, us: i64) {
        self.held = us;
    }

    pub(super) fn stands(&self) -> bool {
        self.stood.iter().any(|stood| *stood >= LATE_US)
    }

    pub(super) fn handed_over(&mut self, stood: i64) -> i64 {
        let held = std::mem::take(&mut self.held);
        self.seen = true;
        self.stood = [self.stood[1], stood];
        if self.could_wait.len() == LOOKED_OVER {
            self.could_wait.pop_front();
        }
        self.could_wait.push_back(held + stood);
        let sum = &mut self.sums[usize::from(self.on)];
        sum.updates += 1;
        sum.held_us += held;
        sum.stood_us += stood;
        sum.late += u64::from(stood < LATE_US);
        if self.on { held } else { 0 }
    }
}

fn updates() -> MutexGuard<'static, Updates> {
    UPDATES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let refused = std::env::var(SWITCH).is_ok_and(|value| value.trim() == "0");
        if refused {
            tracing::info!("low latency: a game tick never starts later by what its update stands at its end ({SWITCH}=0)");
        }
        !refused
    })
}

pub(super) fn asks(always: bool) -> Duration {
    static TURNS: Turns = Turns::of(SWITCH);
    if !asked() {
        return Duration::ZERO;
    }
    let on = TURNS.on() && middle_image::running().is_some();
    let mut updates = updates();
    let us = updates.asks(on);
    Duration::from_micros(if always || updates.stands() { us.unsigned_abs() } else { 0 })
}

pub(super) fn one_image_a_step() {
    if asked() {
        updates().one_image_a_step();
    }
}

pub(super) fn forgets() {
    if asked() {
        let mut updates = updates();
        *updates = Updates { sums: updates.sums, ..Updates::new() };
    }
}

pub(super) fn held(us: u64) {
    if asked() {
        updates().held = us.cast_signed();
    }
}

pub(super) fn handed_over(stood: Duration) -> Duration {
    if !asked() {
        return Duration::ZERO;
    }
    let stood = i64::try_from(stood.as_micros()).unwrap_or(i64::MAX / 2);
    Duration::from_micros(updates().handed_over(stood).unsigned_abs())
}

pub(super) fn line() {
    if !asked() {
        return;
    }
    let [off, on] = std::mem::replace(&mut updates().sums, [Sum::NONE; 2]);
    if on.updates > 0 {
        tracing::info!("low latency, the update's own wait on ({SWITCH}): {}", on.said());
    }
    if off.updates > 0 && taken(SWITCH) {
        tracing::info!("low latency, the update's own wait off ({SWITCH}): {}", off.said());
    }
}

#[cfg(test)]
pub(super) fn asked_us() -> i64 {
    updates().asked
}

#[cfg(test)]
pub(super) fn held_us() -> u64 {
    updates().held.unsigned_abs()
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::*;

    #[derive(Debug, PartialEq)]
    struct Course {
        image_ms: f64,
        held_ms: f64,
        moved_ms: f64,
    }

    fn course(on: bool, update: impl Fn(usize) -> f64, render: impl Fn(usize) -> f64, images: Range<usize>) -> Course {
        let swing = |image: usize, every: usize| [0.0, 1.0, -0.6, 0.4, -1.0, 0.2][image / every % 6] * 0.06 + 1.0;
        let us = |ms: f64| (ms * 1e3) as i64;
        let mut updates = Updates::new();
        let (mut began, mut ready, mut taken) = (0, 0, 0);
        let (mut first, mut held, mut before, mut moved) = (0, 0, 0, 0);
        for image in 0..images.end {
            if image == images.start {
                (first, held) = (taken, 0);
            }
            let done = began + us(update(image) * swing(image, 1));
            taken = done.max(ready);
            updates.handed_over(taken - done);
            updates.held = updates.asks(on);
            held += updates.held;
            moved = moved.max((updates.held - before).abs());
            before = updates.held;
            began = taken + before;
            ready = taken + us(render(image) * swing(image, 5));
        }
        let mean = |us: i64| us as f64 / 1e3 / images.len() as f64;
        Course { image_ms: mean(taken - first), held_ms: mean(held), moved_ms: moved as f64 / 1e3 }
    }

    #[test]
    fn what_the_update_stands_at_its_end_goes_before_the_tick_and_no_image_is_lost() {
        for (update, least) in [(12.0, 7.5), (16.0, 3.5), (18.0, 1.0)] {
            let [without, with] = [false, true].map(|on| course(on, |_| update, |_| 24.0, 60..660));
            assert_eq!(without.held_ms, 0.0);
            assert!(with.held_ms > least, "{update}: {with:?}");
            assert!(with.image_ms < without.image_ms * 1.002, "{update}: {without:?} {with:?}");
            assert!(with.moved_ms <= 2.0, "{update}: {with:?}");
        }
    }

    #[test]
    fn nothing_is_held_where_the_update_ends_last() {
        for update in [24.0, 30.0] {
            let [without, with] = [false, true].map(|on| course(on, |_| update, |_| 20.0, 60..660));
            assert_eq!(without, with, "{update}");
        }
    }

    #[test]
    fn images_suddenly_shorter_and_updates_suddenly_longer_cost_two_images_at_most() {
        let shorter = |image: usize| if image < 600 { 24.0 } else { 15.0 };
        let longer = |image: usize| if image < 600 { 12.0 } else { 20.0 };
        for on_update in [false, true] {
            let run = |on: bool, images: Range<usize>| {
                let update = |image| if on_update { longer(image) } else { 12.0 };
                let render = |image| if on_update { 24.0 } else { shorter(image) };
                course(on, update, render, images)
            };
            let [without, with] = [false, true].map(|on| run(on, 600..660));
            assert!(run(true, 540..600).held_ms > 7.0);
            assert!((with.image_ms - without.image_ms) * 60.0 < 30.0, "{on_update}: {without:?} {with:?}");
        }
    }

    #[test]
    fn it_goes_back_by_steps_once_nothing_is_drawn_and_at_once_where_no_update_ends() {
        let grown = || {
            let mut updates = Updates::new();
            for _ in 0..LOOKED_OVER + 20 {
                updates.handed_over(9_000 - updates.held);
                updates.held = updates.asks(true);
            }
            assert_eq!(updates.held, 9_000 - LEFT_US);
            updates
        };
        let mut stops = grown();
        assert_eq!(stops.handed_over(LEFT_US), 9_000 - LEFT_US, "what it held counts as time the update had");
        assert_eq!(stops.handed_over(LEFT_US), 0, "and once, where another one ends before the next tick");
        assert_eq!(stops.could_wait.back(), Some(&LEFT_US));
        let left = [(); 5].map(|()| {
            let asked = stops.asks(false);
            stops.held = asked;
            assert_eq!(stops.handed_over(4_000), 0, "the choice by itself is told nothing more");
            asked
        });
        assert_eq!(left, [5_500, 3_500, 1_500, 0, 0]);
        let mut alone = grown();
        assert_eq!(alone.handed_over(LEFT_US), 9_000 - LEFT_US);
        alone.one_image_a_step();
        assert_eq!(alone.asks(true), 0, "no image in the middle follows any more, what it was held for is gone");
        let anew = [(); LOOKED_OVER + 1].map(|()| {
            alone.handed_over(4_000);
            alone.asks(true)
        });
        assert_eq!(anew[LOOKED_OVER - 2..], [0, LONGER_US, 2 * LONGER_US], "and it is learned anew");
        let mut pauses = grown();
        pauses.handed_over(LEFT_US);
        assert!(pauses.asks(true) > 0);
        assert_eq!(pauses.asks(true), 0, "no update ended since the last tick");
    }
}
