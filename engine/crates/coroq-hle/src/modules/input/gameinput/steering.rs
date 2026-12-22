// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::settings::profile_text::{SteerSettings, SteeringSettings};

use super::{PadState, YAW_LEFT, YAW_RIGHT, native};

const REACH: f32 = 80.0;
const REST: Duration = Duration::from_millis(250);
const LEANS: f32 = 0.2;
const LEAST: f32 = 0.02;
const BESIDE: f32 = 0.005;
const LONGEST: Duration = Duration::from_millis(50);
const RAMP_RELEASE: f32 = 0.55;
const RAMP_REST: f32 = 0.01;
const RAMP_GAP: Duration = Duration::from_millis(250);
const RAMP_FIRST: f32 = 1.0 / 60.0;
const DEAD_ZONE: f32 = 0.24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Car,
    Boat,
    Bike,
    Plane,
    Helicopter,
}

impl Kind {
    const fn flies(self) -> bool {
        matches!(self, Kind::Plane | Kind::Helicopter)
    }

    pub(super) const fn of(vehicle_type: u32) -> Kind {
        match vehicle_type {
            1 | 6 => Kind::Plane,
            5 => Kind::Helicopter,
            7 | 8 => Kind::Bike,
            9..=11 => Kind::Boat,
            _ => Kind::Car,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Tuning {
    reach: f32,
    rest: Duration,
    hold_y: Option<f32>,
}

#[derive(Debug, Default)]
struct Stick {
    at: [f32; 2],
    last: Option<Instant>,
}

impl Stick {
    const fn new() -> Self {
        Stick { at: [0.0; 2], last: None }
    }

    fn reset(&mut self) {
        *self = Self::new();
    }

    fn since(&mut self, now: Instant) -> Option<Duration> {
        self.last.replace(now).map(|last| now.saturating_duration_since(last).min(LONGEST))
    }

    fn mouse(&mut self, (dx, dy): (i32, i32), now: Instant, t: &Tuning) -> [f32; 2] {
        let Some(passed) = self.since(now) else { return [0.0; 2] };
        let kept = (-passed.as_secs_f32() / t.rest.as_secs_f32().max(0.001)).exp();
        let kept_y = if t.hold_y.is_some_and(|past| self.at[1].abs() > past) { 1.0 } else { kept };
        let at = [self.at[0] * kept + dx as f32 / t.reach, self.at[1] * kept_y + dy as f32 / t.reach];
        self.at = if t.hold_y.is_some() { at.map(|v| v.clamp(-1.0, 1.0)) } else { within(at) };
        self.push()
    }

    fn push(&self) -> [f32; 2] {
        let [x, y] = self.at;
        if x.hypot(y) < LEAST {
            return [0.0; 2];
        }
        self.at.map(|v| if v.abs() < BESIDE { BESIDE } else { v })
    }
}

fn within(at: [f32; 2]) -> [f32; 2] {
    let len = at[0].hypot(at[1]);
    if len > 1.0 { at.map(|v| v / len) } else { at }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Push {
    car: f32,
    roll: f32,
    pitch: f32,
    yaw: f32,
    lean: f32,
}

fn leans(kind: Kind, s: SteerSettings) -> bool {
    kind == Kind::Bike && s.lean
}

fn push_of(kind: Kind, [x, y]: [f32; 2], s: SteerSettings) -> Push {
    if !kind.flies() {
        let lean = if leans(kind, s) { ((y.abs() - LEANS) / (1.0 - LEANS)).max(0.0).copysign(y) } else { 0.0 };
        return Push { car: x, lean, ..Push::default() };
    }
    let pitch = if s.invert { -y } else { y };
    if s.yaw { Push { pitch, yaw: x, ..Push::default() } } else { Push { pitch, roll: x, ..Push::default() } }
}

fn tuning(kind: Kind, s: SteerSettings) -> Tuning {
    let hold_y = if leans(kind, s) { Some(LEANS) } else { (kind == Kind::Helicopter).then_some(0.0) };
    Tuning { reach: REACH / s.speed(), rest: REST, hold_y }
}

const fn steers(always: bool, held: bool) -> bool {
    always != held
}

fn pulse(share: &mut f32, amount: f32) -> bool {
    if amount < 0.05 {
        *share = 0.0;
        return false;
    }
    *share += amount;
    if *share < 1.0 {
        return false;
    }
    *share -= 1.0;
    true
}

#[derive(Debug)]
struct Yaw {
    share: f32,
    tick: Option<u64>,
    pressed: u32,
}

impl Yaw {
    const fn new() -> Yaw {
        Yaw { share: 0.0, tick: None, pressed: 0 }
    }

    fn step(&mut self, push: f32, tick: Option<u64>) -> u32 {
        if tick.is_none() || tick != self.tick {
            self.tick = tick;
            let side = if push < 0.0 { YAW_LEFT } else { YAW_RIGHT };
            self.pressed = if pulse(&mut self.share, push.abs()) { side } else { 0 };
        }
        self.pressed
    }
}

struct Steering {
    stick: Stick,
    yaw: Yaw,
    was: bool,
}

static STATE: Mutex<Steering> = Mutex::new(Steering { stick: Stick::new(), yaw: Yaw::new(), was: false });
static STEERING: AtomicBool = AtomicBool::new(false);

pub(super) fn steering() -> bool {
    STEERING.load(Relaxed)
}

fn settings_of(all: &SteeringSettings, kind: Kind) -> SteerSettings {
    match kind {
        Kind::Car | Kind::Bike => all.vehicle,
        Kind::Boat => all.boat,
        Kind::Plane | Kind::Helicopter => all.aircraft,
    }
}

pub(super) fn step(pad: PadState, kind: Option<Kind>, held: bool, aiming: bool, all: &SteeringSettings) -> PadState {
    let motion = super::mouse::steer_motion();
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let kind = kind.filter(|&k| !(aiming && !k.flies()));
    let on = kind.filter(|&k| steers(settings_of(all, k).always, held));
    STEERING.store(on.is_some(), Relaxed);
    if st.was != on.is_some() {
        st.was = on.is_some();
        tracing::info!(on = on.is_some(), ?kind, "mouse steering");
    }
    let Some(kind) = on else {
        st.stick.reset();
        st.yaw = Yaw::new();
        return pad;
    };
    let s = settings_of(all, kind);
    let push = push_of(kind, st.stick.mouse(motion, Instant::now(), &tuning(kind, s)), s);
    let mut pad = pad;
    let or = |key: f32, mouse: f32| if key != 0.0 { key } else { mouse };
    if kind.flies() {
        pad.left_x = or(pad.left_x, push.roll);
        pad.left_y = or(pad.left_y, -push.pitch);
        pad.buttons |= st.yaw.step(push.yaw, native::tick_now());
    } else {
        pad.left_x = or(pad.left_x, push.car);
        if push.lean != 0.0 {
            pad.left_y = or(pad.left_y, -push.lean);
        }
    }
    pad
}

#[derive(Clone, Copy, Debug)]
struct Ramp {
    raw: f32,
    last: Option<Instant>,
}

impl Ramp {
    const fn new() -> Self {
        Ramp { raw: 0.0, last: None }
    }

    fn step(&mut self, target: f32, now: Instant, ramp_ms: u16) -> f32 {
        let target = target.clamp(-1.0, 1.0);
        let dt = match self.last {
            Some(last) if now.saturating_duration_since(last) <= RAMP_GAP => now.saturating_duration_since(last).as_secs_f32(),
            _ => {
                self.raw = 0.0;
                if target == 0.0 { 0.0 } else { RAMP_FIRST }
            }
        };
        self.last = Some(now);
        if dt > 0.0 {
            let (lo, hi) = (*SteeringSettings::KEY_RAMP_RANGE.start(), *SteeringSettings::KEY_RAMP_RANGE.end());
            let tau = f32::from(ramp_ms.clamp(lo, hi)) / 1000.0 * if target == 0.0 { RAMP_RELEASE } else { 1.0 };
            let alpha = 1.0 - (-dt / tau).exp();
            self.raw = (self.raw + (target - self.raw) * alpha).clamp(-1.0, 1.0);
            if target == 0.0 && self.raw.abs() < RAMP_REST {
                self.raw = 0.0;
            }
        }
        let reach = self.raw.abs();
        if reach < RAMP_REST { 0.0 } else { self.raw.signum() * (DEAD_ZONE + (1.0 - DEAD_ZONE) * reach.min(1.0)) }
    }
}

static RAMP: Mutex<Ramp> = Mutex::new(Ramp::new());

pub(super) fn ease_keys(pad: PadState, driving: bool, all: &SteeringSettings) -> PadState {
    let mut ramp = RAMP.lock().unwrap_or_else(|e| e.into_inner());
    if !driving || all.key_ramp == 0 {
        *ramp = Ramp::new();
        return pad;
    }
    PadState { left_x: ramp.step(pad.left_x, Instant::now(), all.key_ramp), ..pad }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_type_is_its_kind() {
        assert_eq!(
            [0, 1, 2, 5, 6, 7, 8, 9, 11, 12].map(Kind::of),
            [Kind::Car, Kind::Plane, Kind::Car, Kind::Helicopter, Kind::Plane, Kind::Bike, Kind::Bike, Kind::Boat, Kind::Boat, Kind::Car]
        );
    }

    #[test]
    fn the_key_turns_the_setting_round() {
        assert!(steers(false, true) && steers(true, false));
        assert!(!steers(false, false) && !steers(true, true));
    }

    #[test]
    fn a_resting_mouse_springs_back() {
        let t = Tuning { reach: 80.0, rest: REST, hold_y: None };
        let start = Instant::now();
        let mut stick = Stick::new();
        assert_eq!(stick.mouse((40, 0), start, &t), [0.0; 2]);
        let pushed = stick.mouse((40, 0), start + Duration::from_millis(8), &t);
        assert!(pushed[0] > 0.4);
        let mut later = pushed;
        for n in 2..60 {
            later = stick.mouse((0, 0), start + Duration::from_millis(8 * n), &t);
        }
        assert!(later[0] < pushed[0] / 3.0, "{later:?}");
    }

    #[test]
    fn a_pulse_presses_a_share_of_the_polls() {
        let mut share = 0.0;
        let pressed = (0..100).filter(|_| pulse(&mut share, 0.25)).count();
        assert_eq!(pressed, 25);
        assert!(!pulse(&mut share, 0.01));
    }

    #[test]
    fn a_part_of_the_yaw_is_that_part_of_the_titles_updates_however_many_the_polls() {
        let mut yaw = Yaw::new();
        let mut turned = 0;
        for tick in 0..100 {
            let polls: Vec<u32> = (0..5).map(|_| yaw.step(-0.25, Some(tick))).collect();
            assert!(polls.iter().all(|&p| p == polls[0]), "one choice per update");
            turned += u32::from(polls[0] == YAW_LEFT);
        }
        assert_eq!(turned, 25);
        assert_eq!(yaw.step(1.0, Some(100)), YAW_RIGHT);
        assert_eq!(yaw.step(0.0, Some(100)), YAW_RIGHT);
        assert_eq!(yaw.step(0.0, Some(101)), 0, "at rest from the next update");
        assert_eq!((0..100).filter(|_| yaw.step(0.5, None) == YAW_RIGHT).count(), 50, "no update: every poll");
    }
}
