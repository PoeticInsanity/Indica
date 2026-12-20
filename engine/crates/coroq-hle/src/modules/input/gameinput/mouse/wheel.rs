// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::f32::consts::{FRAC_1_SQRT_2, TAU};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use super::super::{LEFT_SHOULDER, PadState, lock};

const RANGE: f32 = 120.0;
const CENTER: f32 = 0.25;
const HOLD: f32 = 0.17;
const CLOSE: Duration = Duration::from_millis(50);
const CLOSED: Duration = Duration::from_millis(250);
const SLOTS: [[f32; 2]; 8] = [
    [1.0, 0.0],
    [FRAC_1_SQRT_2, FRAC_1_SQRT_2],
    [0.0, 1.0],
    [-FRAC_1_SQRT_2, FRAC_1_SQRT_2],
    [-1.0, 0.0],
    [-FRAC_1_SQRT_2, -FRAC_1_SQRT_2],
    [0.0, -1.0],
    [FRAC_1_SQRT_2, -FRAC_1_SQRT_2],
];

pub(super) fn enabled() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = !super::off("COROQ_MOUSE_WHEEL_SLOTS");
        tracing::info!(
            on,
            "mouse: on the weapon wheel the mouse points at one of its 8 slots, kept through a tremor at a border and \
             while its key lets go (COROQ_MOUSE_WHEEL_SLOTS=0: the mouse's motion flicks the stick)"
        );
        on
    });
    *ON
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Point {
    at: [f32; 2],
    slot: Option<usize>,
    closing: Option<(Instant, usize)>,
    closed: Option<(Instant, usize)>,
    keyed: bool,
}

impl Point {
    const NEW: Point = Point { at: [0.0; 2], slot: None, closing: None, closed: None, keyed: false };

    fn busy(&self) -> bool {
        self.closing.is_some() || self.closed.is_some()
    }

    fn key(&mut self, raw: bool, now: Instant) -> bool {
        let was = std::mem::replace(&mut self.keyed, raw);
        if raw {
            self.closing = None;
            self.closed = None;
            return true;
        }
        if was {
            return match self.slot {
                Some(slot) => {
                    self.closing = Some((now + CLOSE, slot));
                    true
                }
                None => false,
            };
        }
        match self.closing {
            Some((until, _)) if now < until => true,
            Some((_, slot)) => {
                self.closing = None;
                self.closed = Some((now + CLOSED, slot));
                false
            }
            None => false,
        }
    }

    fn frame(&mut self, shown: bool, counts: Option<[f32; 2]>, now: Instant) -> Option<[f32; 2]> {
        if let Some((_, slot)) = self.closing {
            return counts.map(|_| SLOTS[slot]);
        }
        if let Some((until, slot)) = self.closed {
            if shown && now < until {
                return counts.map(|_| SLOTS[slot]);
            }
            *self = Point { keyed: self.keyed, ..Point::NEW };
        }
        let Some(counts) = counts.filter(|_| shown) else {
            *self = Point { keyed: self.keyed, ..Point::NEW };
            return None;
        };
        Some(self.step(counts))
    }

    fn step(&mut self, [dx, dy]: [f32; 2]) -> [f32; 2] {
        self.at = [self.at[0] + dx / RANGE, self.at[1] + dy / RANGE];
        let len = self.at[0].hypot(self.at[1]);
        if len > 1.0 {
            self.at = self.at.map(|v| v / len);
        }
        if len < CENTER {
            self.slot = None;
            return [0.0; 2];
        }
        let len = len.min(1.0);
        let way = self.at.map(|v| v / len);
        let step = TAU / SLOTS.len() as f32;
        let nearest = ((way[1].atan2(way[0]) / step).round().rem_euclid(SLOTS.len() as f32) as usize).min(SLOTS.len() - 1);
        let keep = (step / 2.0 + HOLD).cos();
        let slot = match self.slot {
            Some(s) if SLOTS[s][0] * way[0] + SLOTS[s][1] * way[1] >= keep => s,
            _ => nearest,
        };
        self.slot = Some(slot);
        SLOTS[slot]
    }
}

struct Wheel {
    point: Point,
    counts: [f32; 2],
    shown: bool,
    live: bool,
}

static WHEEL: Mutex<Wheel> = Mutex::new(Wheel { point: Point::NEW, counts: [0.0; 2], shown: false, live: false });

pub(super) fn takes(shown: bool, [dx, dy]: [i32; 2], factor: f32) -> bool {
    if !enabled() {
        return false;
    }
    let mut w = lock(&WHEEL);
    w.shown = shown;
    w.live = true;
    if !shown && !w.point.busy() {
        return false;
    }
    w.counts[0] += dx as f32 * factor;
    w.counts[1] -= dy as f32 * factor;
    true
}

pub(super) fn busy() -> bool {
    enabled() && lock(&WHEEL).point.busy()
}

pub(in super::super) fn settle(mut keys: PadState, mut mouse: PadState) -> (PadState, PadState) {
    if !enabled() {
        return (keys, mouse);
    }
    let now = Instant::now();
    let mut w = lock(&WHEEL);
    let shown = std::mem::take(&mut w.shown);
    let live = std::mem::take(&mut w.live);
    let counts = std::mem::take(&mut w.counts);
    if w.point.key(shown && keys.buttons & LEFT_SHOULDER != 0, now) {
        keys.buttons |= LEFT_SHOULDER;
    }
    if let Some([x, y]) = w.point.frame(shown, live.then_some(counts), now)
        && super::super::prompts::hands() != super::super::prompts::Hands::Pad
    {
        mouse.right_x = x;
        mouse.right_y = y;
    }
    (keys, mouse)
}
