// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::input::{Input, MouseAnchor};
use crate::presentation::framegen::dlssfg::{M4, View, perspective, single};

type V3 = [f64; 3];
type Q = [f64; 4];

fn dot<const N: usize>(a: [f64; N], b: [f64; N]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

fn xyz(row: [f64; 4]) -> V3 {
    [row[0], row[1], row[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn difference(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn axis_rotation(v: V3, axis: V3, angle: f64) -> V3 {
    let (s, c) = angle.sin_cos();
    let perp = cross(axis, v);
    let along = dot(axis, v) * (1.0 - c);
    std::array::from_fn(|i| c * v[i] + s * perp[i] + along * axis[i])
}

fn normalize(q: Q) -> Q {
    let n = dot(q, q).sqrt();
    q.map(|x| x / n)
}

fn forward(view: &View) -> V3 {
    xyz(view.to_world[2]).map(|v| -v)
}

fn quaternion(view: View) -> Q {
    let [x, y, z, _] = view.to_world.map(xyz);
    let m = [[x[0], y[0], z[0]], [x[1], y[1], z[1]], [x[2], y[2], z[2]]];
    let trace = m[0][0] + m[1][1] + m[2][2];
    if trace > 0.0 {
        let s = (1.0 + trace).sqrt() * 2.0;
        return normalize([
            (m[2][1] - m[1][2]) / s,
            (m[0][2] - m[2][0]) / s,
            (m[1][0] - m[0][1]) / s,
            s * 0.25,
        ]);
    }
    let i = (0..3).max_by(|&i, &j| m[i][i].total_cmp(&m[j][j])).unwrap_or(0);
    let (j, k) = ((i + 1) % 3, (i + 2) % 3);
    let s = (1.0 + m[i][i] - m[j][j] - m[k][k]).sqrt() * 2.0;
    let mut q = [0.0; 4];
    q[i] = s * 0.25;
    q[j] = (m[j][i] + m[i][j]) / s;
    q[k] = (m[k][i] + m[i][k]) / s;
    q[3] = (m[k][j] - m[j][k]) / s;
    normalize(q)
}

fn slerp(a: Q, mut b: Q, t: f64) -> Q {
    let mut cosine = dot(a, b);
    if cosine < 0.0 {
        b = b.map(|v| -v);
        cosine = -cosine;
    }
    if cosine > 0.9995 {
        return normalize(std::array::from_fn(|i| a[i] + t * (b[i] - a[i])));
    }
    let theta = cosine.clamp(-1.0, 1.0).acos();
    let (a_weight, b_weight) = (
        ((1.0 - t) * theta).sin() / theta.sin(),
        (t * theta).sin() / theta.sin(),
    );
    std::array::from_fn(|i| a[i] * a_weight + b[i] * b_weight)
}

fn rotate(q: Q, v: V3) -> V3 {
    let axis = xyz(q);
    let uv = cross(axis, v);
    let uuv = cross(axis, uv);
    std::array::from_fn(|i| v[i] + 2.0 * (q[3] * uv[i] + uuv[i]))
}

pub(super) fn with_basis(mut view: View, basis: [V3; 3], pos: V3) -> View {
    let [right, up, back] = basis;
    view.to_world = [
        [right[0], right[1], right[2], 0.0],
        [up[0], up[1], up[2], 0.0],
        [back[0], back[1], back[2], 0.0],
        [pos[0], pos[1], pos[2], 1.0],
    ];
    view.from_world = [
        [right[0], up[0], back[0], 0.0],
        [right[1], up[1], back[1], 0.0],
        [right[2], up[2], back[2], 0.0],
        [-dot(pos, right), -dot(pos, up), -dot(pos, back), 1.0],
    ];
    view
}

fn interpolate(a: View, b: View, t: f64, inverted: bool) -> View {
    let q = slerp(quaternion(a), quaternion(b), t);
    let basis = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|axis| rotate(q, axis));
    let (a_pos, b_pos) = (xyz(a.to_world[3]), xyz(b.to_world[3]));
    let pos = std::array::from_fn(|i| a_pos[i] + t * (b_pos[i] - a_pos[i]));
    let mut view = with_basis(b, basis, pos);
    let lerp = |a: f32, b: f32| f64::from(a) + t * (f64::from(b) - f64::from(a));
    let fov = lerp(a.fov, b.fov);
    let aspect = lerp(a.aspect, b.aspect);
    let (near, far) = (lerp(a.near, b.near), lerp(a.far, b.far));
    if let Some((to_clip, from_clip)) = perspective(near, far, fov, aspect, inverted) {
        view.to_clip = to_clip;
        view.from_clip = from_clip;
        view.near = near as f32;
        view.far = far as f32;
        view.fov = fov as f32;
        view.aspect = aspect as f32;
    }
    view
}

fn recenter(view: View, pos: V3) -> View {
    let [r, u, b, _] = view.to_world.map(xyz);
    with_basis(view, [r, u, b], pos)
}

fn stick_deadzone([x, y]: [f64; 2]) -> [f64; 2] {
    let mag = x.hypot(y);
    if mag <= 0.20 {
        return [0.0; 2];
    }
    let scale = ((mag - 0.20) / 0.80).min(1.0) / mag;
    [x * scale, y * scale]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stick {
    pitch: Option<bool>,
    guard: bool,
}

impl Stick {
    const SHIPPED: Stick = Stick { pitch: None, guard: true };

    fn of(pitch: Option<&str>, guard: Option<&str>) -> Stick {
        let shipped = Stick::SHIPPED;
        Stick {
            pitch: match pitch.map(str::trim) {
                Some("1") => Some(true),
                Some("0") => Some(false),
                _ => shipped.pitch,
            },
            guard: guard.map_or(shipped.guard, |v| v.trim() != "0"),
        }
    }

    fn asked() -> Stick {
        static ASKED: std::sync::OnceLock<Stick> = std::sync::OnceLock::new();
        *ASKED.get_or_init(|| {
            Stick::of(
                std::env::var("COROQ_FRAME_WARP_PITCH").ok().as_deref(),
                std::env::var("COROQ_FRAME_WARP_STICK_GUARD").ok().as_deref(),
            )
        })
    }
}

fn stick_lead(now: [f64; 2], tick: [f64; 2], omega: [f64; 2], elapsed: f64) -> [f64; 2] {
    stick_lead_as(now, tick, omega, elapsed, Stick::asked())
}

fn stick_lead_as(now: [f64; 2], tick: [f64; 2], omega: [f64; 2], elapsed: f64, asked: Stick) -> [f64; 2] {
    let now = stick_deadzone(now);
    let tick = stick_deadzone(tick);
    if now == [0.0; 2] || (asked.guard && dot(now, tick) <= 0.0) {
        return [0.0; 2];
    }
    let ratio = (now[0].hypot(now[1]) / tick[0].hypot(tick[1]).max(0.10)).min(1.35);
    let gate = match asked.pitch {
        Some(on) => !on,
        None => now[0].abs() > 2.5 * now[1].abs() && omega[1].abs() < 5.0_f64.to_radians(),
    };
    [
        omega[0] * ratio * elapsed,
        if gate {
            0.0
        } else {
            omega[1] * ratio * elapsed
        },
    ]
}

const MOUSE_HISTORY_CAP: usize = 16;
const MOUSE_HISTORY_WINDOW_US: u64 = 120_000;
const MOUSE_HISTORY_COALESCE_US: u64 = 7_500;

#[derive(Clone, Copy)]
struct MouseSample {
    time_us: u64,
    counts: [i32; 2],
}

#[derive(Clone, Copy)]
struct MouseHistory {
    entries: [MouseSample; MOUSE_HISTORY_CAP],
    head: usize,
    len: usize,
    epoch: u64,
}

impl Default for MouseHistory {
    fn default() -> Self {
        Self {
            entries: [MouseSample {
                time_us: 0,
                counts: [0; 2],
            }; MOUSE_HISTORY_CAP],
            head: 0,
            len: 0,
            epoch: 0,
        }
    }
}

impl MouseHistory {
    fn clear(&mut self, epoch: u64) {
        self.head = 0;
        self.len = 0;
        self.epoch = epoch;
    }

    fn at(&self, offset: usize) -> MouseSample {
        self.entries[(self.head + offset) % MOUSE_HISTORY_CAP]
    }

    fn set_at(&mut self, offset: usize, sample: MouseSample) {
        let idx = (self.head + offset) % MOUSE_HISTORY_CAP;
        self.entries[idx] = sample;
    }

    fn record(&mut self, epoch: u64, time_us: u64, counts: [i32; 2]) {
        if epoch == 0 || time_us == 0 {
            return;
        }
        if self.epoch != epoch {
            self.clear(epoch);
        }
        while self.len > 0 && time_us.saturating_sub(self.at(0).time_us) > MOUSE_HISTORY_WINDOW_US {
            self.head = (self.head + 1) % MOUSE_HISTORY_CAP;
            self.len -= 1;
        }
        if self.len > 0 {
            let newest = self.at(self.len - 1);
            if time_us < newest.time_us {
                return;
            }
            if time_us == newest.time_us {
                self.set_at(self.len - 1, MouseSample { time_us, counts });
                return;
            }
        }
        if self.len >= 2 {
            let prev = self.at(self.len - 2);
            if time_us.saturating_sub(prev.time_us) < MOUSE_HISTORY_COALESCE_US {
                self.set_at(self.len - 1, MouseSample { time_us, counts });
                return;
            }
        }
        if self.len == MOUSE_HISTORY_CAP {
            self.head = (self.head + 1) % MOUSE_HISTORY_CAP;
            self.len -= 1;
        }
        let slot = self.len;
        self.len += 1;
        self.set_at(slot, MouseSample { time_us, counts });
    }

    fn angular_speed(&mut self, now: Input, anchor: MouseAnchor) -> f64 {
        self.record(anchor.epoch, anchor.time_us, anchor.counts);
        self.record(now.anchor.epoch, now.time_us, now.mouse);
        let rate_from = |base_us: u64, base_counts: [i32; 2]| -> f64 {
            if base_us == 0 || now.time_us <= base_us {
                return 0.0;
            }
            let dt_us = now.time_us - base_us;
            if dt_us > MOUSE_HISTORY_WINDOW_US {
                return 0.0;
            }
            let dt = (dt_us.max(4_000) as f64) / 1e6;
            let mut rad = [0.0; 2];
            for i in 0..2 {
                let mut counts = f64::from(now.mouse[i].wrapping_sub(base_counts[i]));
                let taper = ((4.0 - counts.abs()) / 2.0).clamp(0.0, 1.0);
                if taper > 0.0 && (counts * now.mouse_phase[i] > 0.0 || counts == 0.0) {
                    counts += now.mouse_phase[i] * taper;
                }
                rad[i] = counts * anchor.gain[i];
            }
            rad[0].hypot(rad[1]) / dt
        };
        let mut best = rate_from(anchor.time_us, anchor.counts);
        if self.len > 0 {
            let oldest = self.at(0);
            best = best.max(rate_from(oldest.time_us, oldest.counts));
        }
        if self.len >= 2 {
            let recent = self.at(self.len - 2);
            best = best.max(rate_from(recent.time_us, recent.counts));
        }
        best
    }
}

#[derive(Clone, Copy)]
struct Followed {
    own: V3,
    own_seconds: f64,
    epoch: u64,
    mouse: [i32; 2],
}

pub(crate) struct Conditioning {
    budget: f64,
    span: f64,
    with_a_middle: bool,
    even: f64,
    correction: [f64; 2],
    followed: Option<Followed>,
    last_present_us: u64,
    stepped: bool,
    mouse_history: MouseHistory,
}

impl Default for Conditioning {
    fn default() -> Self {
        Self {
            budget: 1.0,
            span: 0.0,
            with_a_middle: false,
            even: 1.0,
            correction: [0.0; 2],
            followed: None,
            last_present_us: 0,
            stepped: false,
            mouse_history: MouseHistory::default(),
        }
    }
}

impl Conditioning {
    pub(crate) fn begin_frame(&mut self, motion: &Motion) {
        if motion.cut {
            *self = Self::default();
        } else {
            let target = (0.0167 / motion.step_seconds()).clamp(0.45, 1.0);
            self.budget += (target - self.budget) * 0.2;
            self.with_a_middle = motion.step.is_some();
            self.stepped = false;
            if !motion.alike {
                let delta = motion.view_delta();
                for (old, d) in self.correction.iter_mut().zip(delta) {
                    *old = caught_up(*old, d);
                }
            }
            let a = motion.earlier.input;
            let b = motion.current.input;
            if a.anchor.valid(a.time_us) {
                self.mouse_history.record(a.anchor.epoch, a.anchor.time_us, a.anchor.counts);
                self.mouse_history.record(a.anchor.epoch, a.time_us, a.mouse);
            }
            if b.anchor.valid(b.time_us) {
                self.mouse_history.record(b.anchor.epoch, b.anchor.time_us, b.anchor.counts);
                self.mouse_history.record(b.anchor.epoch, b.time_us, b.mouse);
            }
        }
    }

    fn limit(&self, input: Input, fov: f32) -> f64 {
        let profile = if input.first_person {
            1.0
        } else if input.vehicle {
            0.36
        } else {
            0.68
        };
        let zoom = (f64::from(fov) / 0.95).clamp(0.45, 1.0);
        super::reach_radians() * profile * self.budget * zoom
    }

    fn timing_gain(&mut self, elapsed: f64) -> f64 {
        let evened = if self.with_a_middle { STALE_SECONDS } else { EVENED_SECONDS };
        if !(0.002 < elapsed && elapsed < evened) {
            return 1.0;
        }
        if self.span == 0.0 {
            self.span = elapsed;
        } else {
            self.span += (elapsed - self.span) * 0.08;
        }
        (self.span / elapsed).clamp(0.6, MOST_EVENED)
    }

    fn told_by_the_reading(&self, age: f64) -> f64 {
        if self.with_a_middle && self.span > 0.0 { (MOST_EVENED * age / self.span).min(1.0) } else { 1.0 }
    }

    #[allow(clippy::too_many_arguments)]
    fn correct(
        &mut self,
        input: Input,
        present_us: u64,
        frame_seconds: f64,
        late_elapsed: f64,
        lead: [f64; 2],
        limit: f64,
        kept: bool,
    ) -> [f64; 2] {
        if kept && !self.stepped {
            self.stepped = true;
            self.even = self.timing_gain(late_elapsed);
        }
        let dt_pres = self.since_the_last(present_us, frame_seconds);
        let goal = radial_limit(lead.map(|axis| axis * self.even), |angle| soft_clamp(angle, limit));
        let alpha = share_in(dt_pres, response(input));
        for (old, goal) in self.correction.iter_mut().zip(goal) {
            let weight = if *old * goal < 0.0 || goal == 0.0 {
                alpha.max(0.88)
            } else {
                alpha
            };
            *old += (goal - *old) * weight;
        }
        self.correction = radial_limit(self.correction, |angle| angle.min(limit));
        self.correction
    }

    fn since_the_last(&mut self, present_us: u64, frame_seconds: f64) -> f64 {
        let dt_pres = if self.last_present_us != 0 && present_us > self.last_present_us {
            ((present_us - self.last_present_us) as f64 / 1e6).clamp(0.0005, 0.100)
        } else {
            frame_seconds.clamp(0.0005, 0.100)
        };
        if present_us != 0 {
            self.last_present_us = present_us;
        }
        dt_pres
    }

    #[allow(clippy::too_many_arguments)]
    fn follow(&mut self, own: V3, of: Input, now: Input, frame_seconds: f64, age: f64, lead: [f64; 2], limit: f64) -> [f64; 2] {
        let this = Followed { own, own_seconds: now.time_us as f64 / 1e6 - age, epoch: now.anchor.epoch, mouse: now.mouse };
        let last = self.followed.replace(this).unwrap_or(this);
        let turned = turn_between(last.own, own);
        let pushed: [f64; 2] = std::array::from_fn(|i| {
            let counts = if last.epoch == this.epoch { this.mouse[i].wrapping_sub(last.mouse[i]) } else { 0 };
            f64::from(counts) * of.anchor.gain[i]
        });
        let nearer = share_in(self.since_the_last(now.time_us, frame_seconds), response(of));
        let rest = share_in((this.own_seconds - last.own_seconds).clamp(0.0, 0.100), REST_SECONDS);
        let even = self.timing_gain(age);
        let told = self.told_by_the_reading(age);
        let lead: [f64; 2] = std::array::from_fn(|i| lead[i] * even + self.correction[i] * (1.0 - told));
        let fresh = late_fade(age);
        let goal = radial_limit(lead.map(|axis| axis * fresh), |angle| soft_clamp(angle, limit));
        for i in 0..2 {
            let before = self.correction[i];
            let drift = (before.abs() * rest - (before.signum() * turned[i]).max(0.0)).max(0.0);
            let mut least = 2.0 * turned[i].min(pushed[i]).min(0.0) - drift;
            let mut most = 2.0 * turned[i].max(pushed[i]).max(0.0) + drift;
            if before * turned[i] > 0.0 && lead[i] * before > 0.9 * before * before {
                least = if before > 0.0 { least.max(0.5 * turned[i]) } else { least };
                most = if before < 0.0 { most.min(0.5 * turned[i]) } else { most };
            }
            let shown = turned[i] + (goal[i] - before) * nearer;
            let next = before - turned[i] + shown.max(least).min(most);
            self.correction[i] = if next.is_finite() { next } else { 0.0 };
        }
        self.correction
    }
}

fn response(input: Input) -> f64 {
    if input.first_person {
        0.006
    } else if input.vehicle {
        0.022
    } else {
        0.013
    }
}

fn share_in(passed: f64, response: f64) -> f64 {
    1.0 - (-passed / response).exp()
}

fn caught_up(correction: f64, by: f64) -> f64 {
    if correction > 0.0 && by > 0.0 {
        (correction - by).max(0.0)
    } else if correction < 0.0 && by < 0.0 {
        (correction - by).min(0.0)
    } else {
        correction
    }
}

const REST_SECONDS: f64 = 0.250;
const EVENED_SECONDS: f64 = 0.100;
const MOST_EVENED: f64 = 1.6;
const FRESH_SECONDS: f64 = 0.120;
const STALE_SECONDS: f64 = 0.240;

fn late_fade(age: f64) -> f64 {
    ((STALE_SECONDS - age) / (STALE_SECONDS - FRESH_SECONDS)).clamp(0.0, 1.0)
}

fn turn_between(from: V3, to: V3) -> [f64; 2] {
    [
        cross(from, to)[2].atan2(from[0] * to[0] + from[1] * to[1]),
        to[2].clamp(-1.0, 1.0).asin() - from[2].clamp(-1.0, 1.0).asin(),
    ]
}

fn slow_fade(speed: f64) -> f64 {
    let t = ((speed.to_degrees() - 1.0) / 3.0).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn soft_clamp(angle: f64, limit: f64) -> f64 {
    let knee = limit * 0.75;
    if angle <= knee {
        return angle;
    }
    let excess = angle - knee;
    let span = limit - knee;
    knee + span * (excess / (excess + span))
}

fn radial_limit(turn: [f64; 2], limit: impl FnOnce(f64) -> f64) -> [f64; 2] {
    let mag = turn[0].hypot(turn[1]);
    if !mag.is_finite() || mag == 0.0 {
        return [0.0; 2];
    }
    let scale = limit(mag) / mag;
    turn.map(|axis| axis * scale)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Stamp {
    pub(crate) view: View,
    pub(crate) input: Input,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Motion {
    pub(crate) earlier: Stamp,
    pub(crate) current: Stamp,
    pub(crate) omega: [f64; 2],
    pub(crate) cut: bool,
    pub(crate) alike: bool,
    pub(crate) step: Option<f64>,
    pub(super) round: Option<V3>,
    pub(super) depth_of_the_earlier: bool,
}

impl Motion {
    pub(crate) fn alike(self, alike: bool) -> Self {
        Self { alike, ..self }
    }

    pub(crate) fn from_the_middle(self, middle: Option<Stamp>) -> Self {
        match middle.filter(|_| !self.cut) {
            Some(earlier) => Self { earlier, step: Some(self.frame_seconds()), ..self },
            None => self,
        }
    }

    pub(crate) fn to_the_middle(&self, middle: Stamp) -> Self {
        Self {
            earlier: self.current,
            current: middle,
            cut: false,
            alike: true,
            step: Some(self.frame_seconds()),
            depth_of_the_earlier: true,
            ..*self
        }
    }

    pub(crate) fn of_its_own_depth(self, own: bool) -> Self {
        Self { depth_of_the_earlier: self.depth_of_the_earlier && !own, ..self }
    }

    pub(crate) fn new(earlier: Stamp, current: Stamp, filtered: &mut [f64; 2], reset: bool) -> Self {
        let a = earlier.view;
        let b = current.view;
        let (f0, f1) = (forward(&a), forward(&b));
        let diff = difference(xyz(b.to_world[3]), xyz(a.to_world[3]));
        let dt = current.input.time_us.saturating_sub(earlier.input.time_us) as f64 / 1e6;
        let cut = reset
            || !(0.001..=0.150).contains(&dt)
            || !earlier.input.gameplay
            || !current.input.gameplay
            || earlier.input.first_person != current.input.first_person
            || dot(diff, diff) > 2.5 * 2.5
            || (a.fov - b.fov).abs() > 3.0_f32.to_radians()
            || dot(f0, f1) < 25.0_f64.to_radians().cos();
        if cut {
            *filtered = [0.0; 2];
        } else {
            let yaw = cross(f0, f1)[2].atan2(f0[0] * f1[0] + f0[1] * f1[1]);
            let pitch = f1[2].clamp(-1.0, 1.0).asin() - f0[2].clamp(-1.0, 1.0).asin();
            let raw = [yaw / dt, pitch / dt];
            let speed = raw[0].hypot(raw[1]).to_degrees();
            let blend = ((speed - 15.0) / 65.0).clamp(0.0, 1.0);
            let tau = (0.180 * (1.0 - blend) + dt * blend).max(dt);
            let alpha = 1.0 - (-dt / tau).exp();
            for (filtered, raw) in filtered.iter_mut().zip(raw) {
                let deadzone = ((raw.abs().to_degrees() - 2.5) / 2.5).clamp(0.0, 1.0);
                *filtered += (raw * deadzone - *filtered) * alpha;
            }
        }
        Self {
            earlier,
            current,
            omega: *filtered,
            cut,
            alike: false,
            step: None,
            round: None,
            depth_of_the_earlier: false,
        }
    }

    pub(super) fn frame_seconds(&self) -> f64 {
        self.current.input.time_us.saturating_sub(self.earlier.input.time_us) as f64 / 1e6
    }

    fn step_seconds(&self) -> f64 {
        self.step.unwrap_or_else(|| self.frame_seconds())
    }

    fn view_delta(&self) -> [f64; 2] {
        turn_between(forward(&self.earlier.view), forward(&self.current.view))
    }

    pub(super) fn own_angles(&self, t: f64, inverted: bool) -> [f64; 2] {
        let [x, y, z] = forward(&interpolate(self.earlier.view, self.current.view, t, inverted));
        [y.atan2(x), z.clamp(-1.0, 1.0).asin()].map(f64::to_degrees)
    }

    pub(crate) fn clip_to_earlier(&self) -> M4 {
        self.current.view.clip_to_clip_of(&self.earlier.view)
    }

    pub(crate) fn predict(
        &self,
        now: Input,
        t: f64,
        inverted: bool,
        output_size: [u32; 2],
        conditioning: &mut Conditioning,
        kept: bool,
    ) -> Prediction {
        let a = self.earlier;
        let b = self.current;
        let mut out = Prediction::default();
        if self.cut || !now.gameplay || !b.input.gameplay || now.first_person != b.input.first_person {
            return out;
        }
        let frame_seconds = self.frame_seconds();
        let interval = frame_seconds * 1e6;
        let late_us = now.time_us.saturating_sub(b.input.time_us) as f64;
        let late_elapsed = late_us / 1e6;
        let elapsed = (late_us + (1.0 - t) * interval) / 1e6;
        if !self.alike && late_elapsed > FRESH_SECONDS {
            return out;
        }
        let valid_mouse = a.input.anchor.valid(a.input.time_us)
            && b.input.anchor.valid(b.input.time_us)
            && now.anchor.valid(now.time_us)
            && a.input.anchor.epoch == b.input.anchor.epoch
            && b.input.anchor.epoch == now.anchor.epoch;
        let view_delta = self.view_delta();
        let mouse_moved_after_b = now.mouse != b.input.anchor.counts || now.mouse_phase != [0.0; 2];
        let mouse_recently_active = now.time_us.saturating_sub(now.mouse_us) <= 25_000;
        let mouse_active = valid_mouse
            && (mouse_moved_after_b
                || (b.input.anchor.counts != a.input.anchor.counts && (self.alike || mouse_recently_active)));
        let stale_anchor = b.input.anchor.time_us == a.input.anchor.time_us;
        let (mouse_bridge, mouse_lead): ([f64; 2], [f64; 2]) = if !mouse_active {
            ([0.0; 2], [0.0; 2])
        } else {
            let mut bridge = [0.0; 2];
            let mut lead = [0.0; 2];
            for i in 0..2 {
                let mut late_counts = b.input.anchor.counts_to(i, now.mouse[i]);
                let taper = ((4.0 - late_counts.abs()) / 2.0).clamp(0.0, 1.0);
                if taper > 0.0 && late_counts * now.mouse_phase[i] > 0.0 {
                    late_counts += now.mouse_phase[i] * taper;
                }
                let late_rad = late_counts * b.input.anchor.gain[i];
                let to_b = if self.alike && !stale_anchor {
                    a.input.anchor.counts_between(i, b.input.anchor) * b.input.anchor.gain[i]
                } else {
                    view_delta[i]
                };
                bridge[i] = (1.0 - t) * to_b;
                lead[i] = if stale_anchor {
                    let target_from_a = if late_rad * view_delta[i] > 0.0 && late_rad.abs() < view_delta[i].abs() {
                        view_delta[i]
                    } else {
                        late_rad
                    };
                    target_from_a - view_delta[i]
                } else {
                    late_rad
                };
            }
            (bridge, lead)
        };
        let used_mouse = mouse_active && (mouse_bridge != [0.0; 2] || mouse_lead != [0.0; 2]);
        let (bridge, lead) = if used_mouse {
            let mouse_speed = conditioning.mouse_history.angular_speed(now, b.input.anchor);
            let fade = slow_fade(mouse_speed);
            if self.alike {
                ([0.0; 2], std::array::from_fn(|i| (mouse_bridge[i] + mouse_lead[i]) * fade))
            } else {
                (mouse_bridge, mouse_lead.map(|axis| axis * fade))
            }
        } else if self.alike {
            ([0.0; 2], stick_lead(now.stick, b.input.stick, self.omega, elapsed))
        } else {
            let stick = stick_lead(now.stick, b.input.stick, self.omega, late_elapsed);
            if stick != [0.0; 2] {
                ([(1.0 - t) * view_delta[0], (1.0 - t) * view_delta[1]], stick)
            } else {
                ([0.0; 2], [0.0; 2])
            }
        };
        let limit = conditioning.limit(b.input, b.view.fov);
        let mut source = interpolate(a.view, b.view, t, inverted);
        let [lead_yaw, lead_pitch] = if self.alike {
            conditioning.follow(forward(&source), b.input, now, frame_seconds, elapsed, lead, limit)
        } else {
            conditioning.correct(b.input, now.time_us, frame_seconds, late_elapsed, lead, limit, kept)
        };
        let mut yaw = bridge[0] + lead_yaw;
        let mut pitch = bridge[1] + lead_pitch;
        let angle = yaw.hypot(pitch);
        let bridge_angle = bridge[0].hypot(bridge[1]);
        let lead_headroom = (limit * 1.75 - bridge_angle).clamp(limit * 0.25 * t.clamp(0.0, 1.0), limit);
        let total_limit = bridge_angle + lead_headroom;
        let angle_clamped = if bridge_angle > 0.0 && angle > total_limit {
            total_limit
        } else {
            angle
        };
        if angle > 0.0 && angle_clamped < angle {
            yaw *= angle_clamped / angle;
            pitch *= angle_clamped / angle;
        }
        let parallax = now.first_person && super::parallax_enabled();
        let [r, u, back, pos] = source.to_world.map(xyz);
        let mut target_basis = [r, u, back].map(|v| axis_rotation(v, [0.0, 0.0, 1.0], yaw));
        let pitch_axis = target_basis[0];
        target_basis = target_basis.map(|v| axis_rotation(v, pitch_axis, pitch));
        let round = self.round.filter(|_| !now.first_person);
        let velocity = difference(xyz(b.view.to_world[3]), xyz(a.view.to_world[3]));
        let translation = if parallax && interval > 0.0 {
            let k = (elapsed * 1e6 / interval).min(2.0 * self.step_seconds() / frame_seconds);
            let dist = dot(velocity, velocity).sqrt() * k;
            velocity.map(|v| v * k * if dist > 0.15 { 0.15 / dist } else { 1.0 })
        } else {
            round.map_or([0.0; 3], |arm| swung(arm, [r, u, back], target_basis))
        };
        let ahead = back.map(|v| -v);
        if angle == 0.0 && !visible_translation(translation, [r, u, ahead], source.to_clip, output_size) {
            return out;
        }
        source = recenter(source, [0.0; 3]);
        let target = with_basis(source, target_basis, translation);
        let previous_origin = if parallax || round.is_some() {
            difference(xyz(a.view.to_world[3]), pos)
        } else {
            [0.0; 3]
        };
        let previous = recenter(a.view, previous_origin);
        let seen = if self.depth_of_the_earlier { a.view } else { b.view };
        let by_depth = match round {
            Some(_) => target.clip_to_clip_of(&recenter(seen, difference(xyz(seen.to_world[3]), pos))),
            None => source.clip_to_clip_of(&target),
        };
        out.matrices = [
            single(&target.clip_to_clip_of(&source)),
            single(&by_depth),
            single(&target.clip_to_clip_of(&previous)),
        ];
        out.ngx_cameras = [
            single(&target.from_world),
            single(&target.to_clip),
            single(&source.from_world),
            single(&source.to_clip),
        ];
        out.active = true;
        out.parallax = parallax;
        out.around = round.map(|arm| dot(arm, arm).sqrt());
        out.degrees = angle_clamped.to_degrees();
        out.yaw_deg = yaw.to_degrees();
        out.pitch_deg = pitch.to_degrees();
        out.valid_mouse = valid_mouse;
        out.used_mouse = used_mouse;
        out.mouse_age_us = now.time_us.saturating_sub(now.mouse_us);
        out.aim_us = if used_mouse {
            out.mouse_age_us
        } else {
            now.stick_age_us
        };
        out
    }
}

fn swung(arm: V3, from: [V3; 3], to: [V3; 3]) -> V3 {
    std::array::from_fn(|i| (0..3).map(|n| arm[n] * (to[n][i] - from[n][i])).sum())
}

fn visible_translation(translation: V3, basis: [V3; 3], clip: M4, size: [u32; 2]) -> bool {
    let [x, y, z] = basis.map(|axis| dot(axis, translation));
    let depth = 0.75 - z;
    let dx = (clip[0][0] * x).abs() + z.abs();
    let dy = (clip[1][1] * y).abs() + z.abs();
    (dx * f64::from(size[0])).hypot(dy * f64::from(size[1])) >= depth
}

pub(crate) type Matrices = [[[f32; 4]; 4]; 3];
pub(crate) type NgxCameras = [[[f32; 4]; 4]; 4];
pub(crate) const IDENTITY: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

pub(crate) struct Prediction {
    pub(crate) matrices: Matrices,
    pub(crate) ngx_cameras: NgxCameras,
    pub(crate) active: bool,
    pub(crate) parallax: bool,
    pub(crate) around: Option<f64>,
    pub(crate) degrees: f64,
    pub(crate) yaw_deg: f64,
    pub(crate) pitch_deg: f64,
    pub(crate) valid_mouse: bool,
    pub(crate) used_mouse: bool,
    pub(crate) mouse_age_us: u64,
    pub(crate) aim_us: u64,
}

impl Default for Prediction {
    fn default() -> Self {
        Self {
            matrices: [IDENTITY; 3],
            ngx_cameras: [IDENTITY; 4],
            active: false,
            parallax: false,
            around: None,
            degrees: 0.0,
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            valid_mouse: false,
            used_mouse: false,
            mouse_age_us: 0,
            aim_us: 0,
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn translation_only_requires_at_least_half_an_output_pixel_at_the_nearest_world_depth() {
        let basis = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let clip = IDENTITY.map(|row| row.map(f64::from));
        let size = [1920, 1080];
        let half_pixel_sideways = 0.75 / f64::from(size[0]);
        assert!(!visible_translation([0.0; 3], basis, clip, size));
        assert!(!visible_translation([0.99 * half_pixel_sideways, 0.0, 0.0], basis, clip, size));
        assert!(visible_translation([1.01 * half_pixel_sideways, 0.0, 0.0], basis, clip, size));
        assert!(!visible_translation([0.0, 0.0, 0.0001], basis, clip, size));
        assert!(visible_translation([0.0, 0.0, 0.002], basis, clip, size));
    }

    #[test]
    fn slow_turn_fade_is_zero_below_one_degree_per_second() {
        for speed in [0.0_f64, 0.99, 1.0] {
            assert_eq!(slow_fade(speed.to_radians()), 0.0);
        }
        assert!((slow_fade(2.5_f64.to_radians()) - 0.5).abs() < 1e-12);
        assert_eq!(slow_fade(5.0_f64.to_radians()), 1.0);
    }

    pub(in crate::presentation::framewarp) fn yaw_view(yaw: f64) -> View {
        let (s, c) = yaw.sin_cos();
        let right = [c, s, 0.0];
        let back = [s, -c, 0.0];
        let up = [0.0, 0.0, 1.0];
        let (to_clip, from_clip) = perspective(0.1, 1000.0, 60.0_f64.to_radians(), 16.0 / 9.0, true).unwrap();
        let base = View {
            to_world: [[0.0; 4]; 4],
            from_world: [[0.0; 4]; 4],
            to_clip,
            from_clip,
            near: 0.1,
            far: 1000.0,
            fov: 60.0_f32.to_radians(),
            aspect: 16.0 / 9.0,
        };
        with_basis(base, [right, up, back], [0.0; 3])
    }

    fn motion_at_10ms() -> Motion {
        let earlier = Stamp { view: yaw_view(0.0), input: Input::default() };
        let current = Stamp { input: Input { time_us: 10_000, ..earlier.input }, ..earlier };
        Motion { earlier, current, omega: [0.0; 2], cut: false, alike: false, step: None, round: None, depth_of_the_earlier: false }
    }

    #[test]
    fn reach_scales_with_camera_profile_frame_budget_and_zoom() {
        let mut state = Conditioning::default();
        let on_foot = Input::default();
        let vehicle = Input { vehicle: true, ..on_foot };
        let first = Input { first_person: true, ..vehicle };
        let full = super::super::reach_radians();
        assert!((state.limit(first, 1.0) - full).abs() < 1e-12);
        assert!((state.limit(on_foot, 1.0) - full * 0.68).abs() < 1e-12);
        assert!((state.limit(vehicle, 1.0) - full * 0.36).abs() < 1e-12);

        let mut motion = motion_at_10ms();
        motion.current.input.time_us = 50_000;
        state.begin_frame(&motion);
        assert!((state.budget - 0.89).abs() < 1e-12);
        assert!((state.limit(on_foot, 0.475) - full * 0.68 * 0.89 * 0.5).abs() < 1e-8);
        assert!((state.limit(first, 0.1) - full * 0.89 * 0.45).abs() < 1e-12);
    }

    #[test]
    fn correction_advances_every_present_normalizes_span_once_on_kept_and_resets_on_cut() {
        let mut state = Conditioning::default();
        let mut motion = motion_at_10ms();
        let input = motion.current.input;
        state.begin_frame(&motion);

        let g0 = state.correct(input, 15_000, 0.010, 0.005, [0.010, 0.0], 0.1, false);
        let alpha_initial = 1.0 - (-0.010_f64 / 0.013).exp();
        assert!((g0[0] - 0.010 * alpha_initial).abs() < 1e-12);
        assert_eq!(state.span, 0.0);

        let g1 = state.correct(input, 20_000, 0.010, 0.010, [0.015, 0.0], 0.1, false);
        let alpha_5ms = 1.0 - (-0.005_f64 / 0.013).exp();
        assert!((g1[0] - (g0[0] + (0.015 - g0[0]) * alpha_5ms)).abs() < 1e-12);
        assert!(g1[0] > g0[0]);
        assert_eq!(state.span, 0.0);

        let kept = state.correct(input, 25_000, 0.010, 0.020, [0.020, 0.0], 0.1, true);
        assert!(kept[0] > g1[0]);
        assert_eq!(state.span, 0.020);
        let _ = state.correct(input, 30_000, 0.010, 0.080, [0.020, 0.0], 0.1, true);
        assert_eq!(state.span, 0.020);

        state.begin_frame(&motion);
        let prev = state.correction[0];
        let reversed = state.correct(input, 35_000, 0.010, 0.020, [-0.01, 0.0], 0.1, true);
        assert!((reversed[0] - (0.12 * prev - 0.88 * 0.01)).abs() < 1e-12);

        state.begin_frame(&motion);
        let released = state.correct(input, 40_000, 0.010, 0.020, [0.0; 2], 0.1, true);
        assert!((released[0] - 0.12 * reversed[0]).abs() < 1e-12);

        motion.cut = true;
        state.begin_frame(&motion);
        assert_eq!(state.correction, [0.0; 2]);
        assert_eq!(state.span, 0.0);
        assert_eq!(state.even, 1.0);
        assert_eq!(state.last_present_us, 0);
        assert_eq!(state.budget, 1.0);
    }

    #[test]
    fn timing_normalization_eases_and_clamps_the_kept_span() {
        let mut state = Conditioning::default();
        assert_eq!(state.timing_gain(0.020), 1.0);
        assert_eq!(state.timing_gain(0.010), 1.6);
        assert!((state.span - 0.0192).abs() < 1e-12);
        assert_eq!(state.timing_gain(0.090), 0.6);
        let span = state.span;
        assert_eq!(state.timing_gain(0.002), 1.0);
        assert_eq!(state.timing_gain(0.100), 1.0);
        assert_eq!(state.span, span);
    }

    #[test]
    fn soft_knee_is_linear_through_75_percent_and_bounded() {
        for angle in [0.0, 0.25, 0.75] {
            assert_eq!(soft_clamp(angle, 1.0), angle);
        }
        assert!((0.75..0.9).contains(&soft_clamp(0.9, 1.0)));
        assert!(soft_clamp(1000.0, 1.0) <= 1.0);
    }

    #[test]
    fn controller_pitch_noise_and_release_have_zero_overshoot() {
        let omega = [0.4, 4.0_f64.to_radians()];
        let stick = [0.80, 0.1];
        let shipped = Stick::SHIPPED;
        let pan = stick_lead_as(stick, stick, omega, 0.02, shipped);
        assert!(pan[0] > 0.0);
        assert_eq!(pan[1], 0.0);
        assert_eq!(stick_lead_as([0.0; 2], stick, omega, 0.02, shipped), [0.0; 2]);
        assert_eq!(stick_lead_as([-0.8, -0.1], stick, omega, 0.02, shipped), [0.0; 2]);
    }

    #[test]
    fn the_stick_switches_keep_their_meaning() {
        assert_eq!(Stick::of(None, None), Stick::SHIPPED);
        assert_eq!(Stick::of(Some("1"), Some("0")), Stick { pitch: Some(true), guard: false });
        assert_eq!(Stick::of(Some("0"), Some("1")), Stick { pitch: Some(false), guard: true });
        let omega = [0.4, 4.0_f64.to_radians()];
        let stick = [0.80, 0.1];
        let pitched = stick_lead_as(stick, stick, omega, 0.02, Stick { pitch: Some(true), guard: true });
        assert!(pitched[1] > 0.0);
        let level = stick_lead_as([0.3, 0.7], [0.3, 0.7], omega, 0.02, Stick { pitch: Some(false), guard: true });
        assert_eq!(level[1], 0.0);
        let unguarded = stick_lead_as([-0.8, -0.1], stick, omega, 0.02, Stick { pitch: None, guard: false });
        assert!(unguarded[0] != 0.0);
    }

    #[test]
    fn subframe_slerp_moves_monotonically_on_the_short_arc() {
        let i = [1.0, 0.0, 0.0];
        let angle = 2.8_f64;
        let b = [0.0, 0.0, (angle / 2.0).sin(), (angle / 2.0).cos()];
        for count in 2..=6 {
            let mut prev = 0.0;
            for k in 1..=count {
                let t = f64::from(k) / f64::from(count);
                let [x, y, _] = rotate(slerp([0.0, 0.0, 0.0, 1.0], b, t), i);
                let yaw = y.atan2(x);
                assert!(yaw > prev);
                assert!((yaw - angle * t).abs() < 1e-12);
                prev = yaw;
            }
        }
    }

    #[test]
    fn a_view_turns_back_into_its_own_quaternion() {
        for yaw in [0.0, 0.3, -1.2, 2.9] {
            let view = yaw_view(yaw);
            let same = interpolate(view, view, 0.5, true);
            for row in 0..3 {
                for col in 0..3 {
                    assert!((same.to_world[row][col] - view.to_world[row][col]).abs() < 1e-9, "yaw {yaw}");
                }
            }
        }
    }

    #[test]
    fn a_generated_picture_starts_from_the_camera_between_its_two_frames() {
        let (a, b) = (yaw_view(0.0), yaw_view(0.02));
        let halfway = interpolate(a, b, 0.5, true);
        let earlier = Stamp { view: a, input: Input::default() };
        let current = Stamp { view: b, input: Input::default() };
        let motion = Motion { earlier, current, ..motion_at_10ms() };
        let turned = Motion { earlier: Stamp { view: a, ..earlier }, current: Stamp { view: halfway, ..current }, ..motion };
        assert!((turned.view_delta()[0] - 0.01).abs() < 1e-9);
        assert!((motion.view_delta()[0] - 0.02).abs() < 1e-9);
    }

    fn stamp(view: View, input: Input) -> Stamp {
        Stamp { view, input }
    }

    #[test]
    fn slow_mouse_pan_stays_monotonic_across_subframes_and_30fps_anchor_age() {
        let gain = [0.002, 0.002];
        let a_anchor = MouseAnchor { counts: [100, 0], gain, time_us: 25_000, epoch: 1, ..MouseAnchor::default() };
        let b_anchor = MouseAnchor { counts: [101, 0], gain, time_us: 120_000, epoch: 1, ..MouseAnchor::default() };
        let a = stamp(
            yaw_view(0.0),
            Input { mouse: [100, 0], mouse_us: 99_000, anchor: a_anchor, time_us: 100_000, gameplay: true, ..Input::default() },
        );
        let b = stamp(
            yaw_view(0.006),
            Input { mouse: [101, 0], mouse_us: 132_000, anchor: b_anchor, time_us: 133_000, gameplay: true, ..Input::default() },
        );
        let mut omega = [0.0; 2];
        let motion = Motion::new(a, b, &mut omega, false);
        let mut conditioning = Conditioning::default();
        conditioning.begin_frame(&motion);
        let mut prev_total = 0.0;
        for step in 1i32..=3 {
            let t = f64::from(step) / 3.0;
            let now = Input {
                mouse: [101 + step, 0],
                mouse_phase: [0.3, 0.0],
                mouse_us: 133_000 + (step as u64) * 10_000,
                anchor: b_anchor,
                time_us: 133_000 + (step as u64) * 11_000,
                gameplay: true,
                ..Input::default()
            };
            let pred = motion.predict(now, t, true, [2560, 1440], &mut conditioning, t == 1.0);
            assert!(pred.active && pred.valid_mouse && pred.used_mouse);
            let total_yaw = t * 0.006 + pred.yaw_deg.to_radians();
            assert!(total_yaw > prev_total, "step {step}: {total_yaw} <= {prev_total}");
            prev_total = total_yaw;
        }
    }

    #[test]
    fn stopped_mouse_does_not_snap_generated_frame_to_kept() {
        let gain = [0.002, 0.002];
        let a_anchor = MouseAnchor { counts: [100, 0], gain, time_us: 90_000, epoch: 1, ..MouseAnchor::default() };
        let b_anchor = MouseAnchor { counts: [110, 0], gain, time_us: 120_000, epoch: 1, ..MouseAnchor::default() };
        let a = stamp(
            yaw_view(0.0),
            Input { mouse: [100, 0], mouse_us: 95_000, anchor: a_anchor, time_us: 100_000, gameplay: true, ..Input::default() },
        );
        let b = stamp(
            yaw_view(0.02),
            Input { mouse: [110, 0], mouse_us: 120_000, anchor: b_anchor, time_us: 133_000, gameplay: true, ..Input::default() },
        );
        let mut omega = [0.0; 2];
        let motion = Motion::new(a, b, &mut omega, false);
        let mut conditioning = Conditioning::default();
        conditioning.begin_frame(&motion);
        let now = Input { mouse: [110, 0], mouse_us: 120_000, anchor: b_anchor, time_us: 165_000, gameplay: true, ..Input::default() };
        let pred = motion.predict(now, 0.5, true, [2560, 1440], &mut conditioning, false);
        assert!(!pred.active);
    }

    #[test]
    fn constant_velocity_pan_is_strictly_monotonic_across_three_frames_at_3x_and_4x_fg() {
        let gain = [0.002, 0.002];
        let frame_us = 33_333_u64;
        for counts_per_frame in [12_i32, 36_i32] {
            let view_step = f64::from(counts_per_frame) * gain[0];
            for fg_mult in [3_u32, 4_u32] {
                let pres_us = frame_us / u64::from(fg_mult);
                let mut omega = [0.0; 2];
                let mut conditioning = Conditioning::default();
                let mut prev_mouse = 0.0_f64;
                for frame in 0_u32..3 {
                    let t_a = 100_000 + u64::from(frame) * frame_us;
                    let t_b = t_a + frame_us;
                    let c_a = 100 + (frame as i32) * counts_per_frame;
                    let c_b = c_a + counts_per_frame;
                    let a_yaw = f64::from(frame) * view_step;
                    let b_yaw = a_yaw + view_step;
                    let a_anchor = MouseAnchor { counts: [c_a, 0], gain, time_us: t_a - 2_000, epoch: 1, ..MouseAnchor::default() };
                    let b_anchor = MouseAnchor { counts: [c_b, 0], gain, time_us: t_b - 2_000, epoch: 1, ..MouseAnchor::default() };
                    let a = stamp(
                        yaw_view(a_yaw),
                        Input { mouse: [c_a, 0], mouse_us: t_a - 1_000, anchor: a_anchor, time_us: t_a, gameplay: true, ..Input::default() },
                    );
                    let b = stamp(
                        yaw_view(b_yaw),
                        Input { mouse: [c_b, 0], mouse_us: t_b - 1_000, anchor: b_anchor, time_us: t_b, gameplay: true, ..Input::default() },
                    );
                    let motion = Motion::new(a, b, &mut omega, false);
                    conditioning.begin_frame(&motion);
                    for step in 1..=fg_mult {
                        let t = f64::from(step) / f64::from(fg_mult);
                        let kept = step == fg_mult;
                        let now_us = t_b + 12_000 + u64::from(step) * pres_us;
                        let late_s = (now_us - b_anchor.time_us) as f64 / 1e6;
                        let exact_counts = (late_s / (frame_us as f64 / 1e6)) * f64::from(counts_per_frame);
                        let whole = exact_counts.floor() as i32;
                        let frac = exact_counts - f64::from(whole);
                        let now = Input {
                            mouse: [c_b + whole, 0],
                            mouse_phase: [frac, 0.0],
                            mouse_us: now_us - 500,
                            anchor: b_anchor,
                            time_us: now_us,
                            gameplay: true,
                            ..Input::default()
                        };
                        let pred = motion.predict(now, t, true, [2560, 1440], &mut conditioning, kept);
                        assert!(pred.active && pred.used_mouse, "{fg_mult}x frame {frame} step {step}");
                        let displayed = a_yaw + t * view_step + pred.yaw_deg.to_radians();
                        assert!(displayed > prev_mouse, "{fg_mult}x {counts_per_frame} frame {frame} step {step}");
                        prev_mouse = displayed;
                    }
                }
                let mut stick_omega = [0.0; 2];
                let mut stick_cond = Conditioning::default();
                let mut prev_stick = 0.0_f64;
                for frame in 0_u32..3 {
                    let t_a = 100_000 + u64::from(frame) * frame_us;
                    let t_b = t_a + frame_us;
                    let a_yaw = f64::from(frame) * view_step;
                    let b_yaw = a_yaw + view_step;
                    let held = |time_us| Input { stick: [0.85, 0.0], stick_age_us: 1_500, time_us, gameplay: true, ..Input::default() };
                    let motion = Motion::new(stamp(yaw_view(a_yaw), held(t_a)), stamp(yaw_view(b_yaw), held(t_b)), &mut stick_omega, false);
                    stick_cond.begin_frame(&motion);
                    for step in 1..=fg_mult {
                        let t = f64::from(step) / f64::from(fg_mult);
                        let now = held(t_b + 12_000 + u64::from(step) * pres_us);
                        let pred = motion.predict(now, t, true, [2560, 1440], &mut stick_cond, step == fg_mult);
                        assert!(pred.active && !pred.used_mouse, "stick {fg_mult}x frame {frame} step {step}");
                        let displayed = a_yaw + t * view_step + pred.yaw_deg.to_radians();
                        assert!(displayed > prev_stick, "stick {fg_mult}x {counts_per_frame} frame {frame} step {step}");
                        prev_stick = displayed;
                    }
                }
            }
        }
    }

    #[test]
    fn mouse_history_ring_responds_immediately_on_turn_onset_without_deadzone_lag() {
        let gain = [0.002, 0.002];
        let a_anchor = MouseAnchor { counts: [100, 0], gain, time_us: 100_000, epoch: 1, ..MouseAnchor::default() };
        let b_anchor = MouseAnchor { counts: [100, 0], gain, time_us: 116_000, epoch: 1, ..MouseAnchor::default() };
        let a = stamp(
            yaw_view(0.0),
            Input { mouse: [100, 0], mouse_us: 100_000, anchor: a_anchor, time_us: 100_000, gameplay: true, ..Input::default() },
        );
        let b = stamp(
            yaw_view(0.0),
            Input { mouse: [100, 0], mouse_us: 116_000, anchor: b_anchor, time_us: 116_667, gameplay: true, ..Input::default() },
        );
        let mut omega = [0.0; 2];
        let motion = Motion::new(a, b, &mut omega, false);
        assert_eq!(motion.omega, [0.0, 0.0]);
        let mut conditioning = Conditioning::default();
        conditioning.begin_frame(&motion);
        let now = Input { mouse: [104, 0], mouse_us: 121_000, anchor: b_anchor, time_us: 121_667, gameplay: true, ..Input::default() };
        let pred = motion.predict(now, 0.5, true, [2560, 1440], &mut conditioning, false);
        assert!(pred.active && pred.used_mouse);
        assert!(pred.yaw_deg > 0.1, "{}", pred.yaw_deg);
    }

    #[test]
    fn first_person_defaults_to_pure_eye_rotation_without_parallax() {
        let gain = [0.002, 0.002];
        let a_anchor = MouseAnchor { counts: [100, 0], gain, time_us: 100_000, epoch: 1, ..MouseAnchor::default() };
        let b_anchor = MouseAnchor { counts: [108, 0], gain, time_us: 116_000, epoch: 1, ..MouseAnchor::default() };
        let mut b_view = yaw_view(0.016);
        b_view.to_world[3] = [0.25, 0.0, 0.0, 1.0];
        let a = stamp(
            yaw_view(0.0),
            Input { mouse: [100, 0], mouse_us: 100_000, anchor: a_anchor, time_us: 100_000, gameplay: true, first_person: true, ..Input::default() },
        );
        let b = stamp(
            b_view,
            Input { mouse: [108, 0], mouse_us: 116_000, anchor: b_anchor, time_us: 116_667, gameplay: true, first_person: true, ..Input::default() },
        );
        let mut omega = [0.0; 2];
        let motion = Motion::new(a, b, &mut omega, false);
        let mut conditioning = Conditioning::default();
        conditioning.begin_frame(&motion);
        let now = Input {
            mouse: [114, 0],
            mouse_us: 121_000,
            anchor: b_anchor,
            time_us: 122_000,
            gameplay: true,
            first_person: true,
            ..Input::default()
        };
        let pred = motion.predict(now, 1.0, true, [2560, 1440], &mut conditioning, true);
        assert!(pred.active);
        assert!(!pred.parallax);
        assert_ne!(pred.ngx_cameras[0], pred.ngx_cameras[2]);
    }

    #[test]
    fn the_warp_is_a_turn_about_the_eye_with_no_world_offset() {
        let gain = [0.002, 0.002];
        let a_anchor = MouseAnchor { counts: [0, 0], gain, time_us: 100_000, epoch: 1, ..MouseAnchor::default() };
        let b_anchor = MouseAnchor { counts: [10, 0], gain, time_us: 116_000, epoch: 1, ..MouseAnchor::default() };
        let far = |yaw| {
            let mut view = yaw_view(yaw);
            view = recenter(view, [4_812.5, -2_250.25, 37.0]);
            view
        };
        let a = stamp(far(0.0), Input { mouse_us: 100_000, anchor: a_anchor, time_us: 100_000, gameplay: true, ..Input::default() });
        let b = stamp(far(0.02), Input { mouse: [10, 0], mouse_us: 116_000, anchor: b_anchor, time_us: 116_667, gameplay: true, ..Input::default() });
        let mut omega = [0.0; 2];
        let motion = Motion::new(a, b, &mut omega, false);
        let mut conditioning = Conditioning::default();
        conditioning.begin_frame(&motion);
        let now = Input { mouse: [16, 0], mouse_us: 121_000, anchor: b_anchor, time_us: 122_000, gameplay: true, ..Input::default() };
        let pred = motion.predict(now, 1.0, true, [2560, 1440], &mut conditioning, true);
        assert!(pred.active);
        for camera in [pred.ngx_cameras[0], pred.ngx_cameras[2]] {
            assert_eq!(camera[3][..3], [0.0, 0.0, 0.0]);
        }
    }
}
