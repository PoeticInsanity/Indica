// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::presentation::between::UNTURNED;
use crate::presentation::upscale::rr::bench::{Bench, half};

pub(crate) type V = [f64; 3];

const RENDER: [u32; 2] = [1712, 960];
pub(crate) const LENS: Lens = Lens { scale: [1.206_285_2, 2.144_507_2], off: [-0.000_644_1, 0.002_398_2], depth: [1.5e-5, 0.150_002_3] };
const A_STEP: f64 = 0.027;

pub(crate) fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[derive(Clone, Copy)]
pub(crate) struct Pose {
    pub(crate) right: f64,
    pub(crate) up: f64,
    pub(crate) at: V,
}

impl Pose {
    pub(crate) fn axes(&self) -> [V; 3] {
        let ((s, c), (t, d)) = (self.right.sin_cos(), self.up.sin_cos());
        [[c, 0.0, s], [s * t, d, -c * t], [-s * d, t, c * d]]
    }

    fn world(&self, v: V) -> V {
        let axes = self.axes();
        from_fn(|n| self.at[n] + (0..3).map(|k| axes[k][n] * v[k]).sum::<f64>())
    }

    pub(crate) fn seen(&self, point: V) -> V {
        self.axes().map(|axis| dot(axis, from_fn(|n| point[n] - self.at[n])))
    }

    fn after(&self, last: &Pose, part: f64) -> Pose {
        let on = |now: f64, was: f64| now + part * (now - was);
        Pose { right: on(self.right, last.right), up: on(self.up, last.up), at: from_fn(|n| on(self.at[n], last.at[n])) }
    }

    fn onto(&self, other: &Pose) -> Way {
        let (axes, others) = (self.axes(), other.axes());
        Way { turned: from_fn(|i| from_fn(|j| dot(others[i], axes[j]))), moved: other.seen(self.at) }
    }
}

fn from_pixel([x, y]: [f64; 2], depth: f64) -> V {
    let [width, height] = RENDER.map(f64::from);
    let far = LENS.depth[1] / (depth + LENS.depth[0]);
    [
        (2.0 * x / width - 1.0 + LENS.off[0]) / LENS.scale[0] * far,
        (1.0 - 2.0 * y / height + LENS.off[1]) / LENS.scale[1] * far,
        -far,
    ]
}

fn to_pixel(v: V, scale: [f64; 2]) -> [f64; 2] {
    let [width, height] = RENDER.map(f64::from);
    let [x, y] = [0, 1].map(|n| scale[n] * v[n] / -v[2] - LENS.off[n]);
    [0.5 * width * (1.0 + x), 0.5 * height * (1.0 - y)]
}

#[derive(Clone, Copy)]
pub(crate) struct Step {
    pub(crate) middle: Pose,
    pub(crate) title: Pose,
    pub(crate) former: Pose,
    since: f64,
    title_scale: [f64; 2],
    former_scale: [f64; 2],
}

pub(crate) const PART: f64 = 0.5;

impl Step {
    pub(crate) fn of([before, last]: [Pose; 2], next: impl Fn(Pose) -> Pose) -> Step {
        let title = next(last);
        let [title_scale, former_scale] = [LENS.scale; 2];
        Step { middle: title.after(&last, PART), title, former: last.after(&before, PART), since: 1.0 - PART, title_scale, former_scale }
    }

    pub(crate) fn sight(&self) -> Sight {
        let to = |pose: &Pose| self.middle.onto(pose);
        Sight {
            lens: LENS,
            to_title: to(&self.title),
            to_former: to(&self.former),
            title_scale: self.title_scale,
            former_scale: self.former_scale,
            axes: self.title.axes(),
        }
    }

    pub(crate) fn share(&self) -> f64 {
        PART / (self.since + PART)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Sky,
    Ground,
    Passing,
    Carried,
}

const EACH: [What; 4] = [What::Sky, What::Ground, What::Passing, What::Carried];

struct Texel {
    depth: f32,
    drawn: [f32; 2],
    wanted: [f64; 2],
}

fn what(x: u32) -> What {
    EACH[(x / 107 % 4) as usize]
}

fn texel(step: &Step, x: u32, y: u32) -> Texel {
    let at = [f64::from(x) + 0.5, f64::from(y) + 0.5];
    let what = what(x);
    let far = match what {
        What::Sky => f64::INFINITY,
        What::Carried => 0.6,
        _ => 3.0 + f64::from((x * 31 + y * 17) % 97),
    };
    let depth = ((LENS.depth[1] / far - LENS.depth[0]).max(0.0)) as f32;
    let point = step.middle.world(from_pixel(at, depth.into()));
    let own = if what == What::Passing { [4.0 * A_STEP, 0.0, -11.0 * A_STEP] } else { [0.0; 3] };
    let way = |pose: &Pose, scale: [f64; 2], back: f64| {
        let there = to_pixel(pose.seen(from_fn(|n| point[n] - back * own[n])), scale);
        [there[0] - at[0], there[1] - at[1]]
    };
    let (drawn, wanted) = match what {
        What::Carried => ([0.0; 2], [0.0; 2]),
        _ => (way(&step.former, step.former_scale, step.since + PART), way(&step.title, step.title_scale, PART)),
    };
    Texel { depth, drawn: drawn.map(|v| v as f32), wanted }
}

fn off([x, y]: [f64; 2], [wanted_x, wanted_y]: [f64; 2]) -> f64 {
    (x - wanted_x).hypot(y - wanted_y)
}

pub(crate) fn half_of(value: f32) -> u16 {
    let bits = value.to_bits();
    let (sign, exponent) = ((bits >> 16 & 0x8000) as u16, (bits >> 23 & 0xff) as i32 - 112);
    if exponent <= 0 { sign } else { sign | (((bits & 0x7fff_ffff) + 0x1000 - (112 << 23)) >> 13) as u16 }
}

type Off = [[f64; 2]; 4];

fn told(name: &str, step: &Step, halves: bool) -> [Off; 2] {
    told_and_counted(name, step, halves).0
}

fn told_and_counted(name: &str, step: &Step, halves: bool) -> ([Off; 2], [f64; 2]) {
    let mut bench = Bench::new();
    let (format, share) = (if halves { DXGI_FORMAT_R16G16_FLOAT } else { DXGI_FORMAT_R32G32_FLOAT }, step.share());
    let depth = bench.picture(DXGI_FORMAT_R32_FLOAT, RENDER, |x, y| texel(step, x, y).depth);
    let (drawn, given) = if halves {
        let of = |x, y| texel(step, x, y).drawn.map(half_of);
        (bench.picture(format, RENDER, of), bench.picture(format, RENDER, |_, _| [0u16; 2]))
    } else {
        (bench.picture(format, RENDER, |x, y| texel(step, x, y).drawn), bench.picture(format, RENDER, |_, _| [0f32; 2]))
    };
    let ways = Ways::of(&step.sight(), RENDER);
    let pass = Pass::on(&bench.device).expect("the pass");
    let seen = Seen { depth: depth.clone(), vectors: drawn.clone(), render: RENDER, to_pixels: [1.0; 2], inverted: true };
    let read = [(&depth, DXGI_FORMAT_R32_FLOAT), (&drawn, format)];
    let deep = bench.picture(DXGI_FORMAT_R32_FLOAT, RENDER, |_, _| [-1f32]);
    let deep = halves.then_some(&deep);
    let written = [(Some(&given), format), (deep, DXGI_FORMAT_R32_FLOAT)];
    pass.records(&bench.list, read, written, ways.words(&seen, share as f32), RENDER);
    let made: Vec<[f64; 2]> = if halves {
        let [made, deep] = bench.read::<[u16; 2]>(&[&given, deep.expect("a depth to keep")]).try_into().expect("two pictures");
        for (n, [low, high]) in (0..).zip(deep) {
            let kept = f32::from_bits(u32::from(low) | u32::from(high) << 16);
            assert_eq!(kept, texel(step, n % RENDER[0], n / RENDER[0]).depth, "its own depth, kept as it was at {n}");
        }
        made.into_iter().map(|v| v.map(|v| half(v).into())).collect()
    } else {
        bench.read::<[f32; 2]>(&[&given]).remove(0).into_iter().map(|v| v.map(f64::from)).collect()
    };
    let mut all: [Off; 2] = [[[0.0; 2]; 4]; 2];
    let mut counted = [0u32; 4];
    for (n, made) in (0..).zip(made) {
        let (x, y) = (n % RENDER[0], n / RENDER[0]);
        let (texel, what) = (texel(step, x, y), what(x) as usize);
        let parted = texel.drawn.map(|v| share * f64::from(v));
        counted[what] += 1;
        for (all, off) in all.iter_mut().zip([off(parted, texel.wanted), off(made, texel.wanted)]) {
            all[what] = [all[what][0].max(off), all[what][1] + off];
        }
    }
    let mean = |all: Off| from_fn(|n| [all[n][0], all[n][1] / f64::from(counted[n].max(1))]);
    let all = all.map(mean);
    for what in EACH {
        let [parted, made] = all.map(|all| all[what as usize]);
        println!("== {name}, {what:?}: pixels off (most, mean): a part of the vectors {parted:.3?}, worked out anew {made:.3?}");
    }
    let [stands, rides] = parts(pass.counts.since_the_last_time());
    assert_eq!(pass.counts.since_the_last_time(), [0; COUNTED], "told once");
    println!(
        "== {name}: at most {:.2} pixels between the two ways; {stands:.1} % stands still, {rides:.1} % goes with the camera",
        ways.far(LENS, RENDER, share)
    );
    (all, [stands, rides])
}

fn at_rest() -> Pose {
    Pose { right: 0.3, up: -0.05, at: [120.0, 34.5, -80.25] }
}

fn turning(by: f64) -> impl Fn(Pose) -> Pose {
    move |pose| Pose { right: pose.right + (by * A_STEP).to_radians(), up: pose.up + (0.2 * by * A_STEP).to_radians(), ..pose }
}

fn forward(by: f64) -> impl Fn(Pose) -> Pose {
    move |pose| Pose { at: from_fn(|n| pose.at[n] - by * A_STEP * pose.axes()[2][n]), ..pose }
}

const SKY: usize = What::Sky as usize;
const GROUND: usize = What::Ground as usize;
const PASSING: usize = What::Passing as usize;
const CARRIED: usize = What::Carried as usize;

#[test]
fn a_turn_that_begins_is_exact_wherever_the_world_stands_still() {
    let rest = [at_rest(); 2];
    for (name, by) in [("60 degrees a second", 60.0), ("120", 120.0), ("240", 240.0)] {
        let ([parted, made], [stands, rides]) = told_and_counted(&format!("a turn begins, {name}"), &Step::of(rest, turning(by)), false);
        assert!((49.0..75.0).contains(&stands) && (24.0..32.0).contains(&rides), "half of it at least stands still, a quarter goes with the camera");
        assert!(parted[GROUND][1] > 2.0 && parted[SKY][1] > 2.0);
        assert!(made[GROUND][0] < 0.02 && made[SKY][0] < 0.02, "{made:?}");
        assert!(made[PASSING][1] < 0.1 * parted[PASSING][1], "{made:?}");
        assert_eq!(made[CARRIED], [0.0; 2], "what turns with the camera stays as it was");
    }
}

#[test]
fn a_turn_that_ends_and_a_drive_are_exact_too() {
    let turned = [at_rest(), turning(120.0)(at_rest())];
    let [parted, made] = told("a turn ends", &Step::of(turned, |last| last), false);
    assert!(parted[GROUND][1] > 2.0 && made[GROUND][0] < 0.02 && made[SKY][0] < 0.02);
    let driven = [at_rest(), forward(30.0)(at_rest())];
    let [parted, made] = told("a drive at 30 metres a second", &Step::of(driven, forward(30.0)), false);
    assert!(parted[GROUND][0] > 2.0 && made[GROUND][0] < 0.02);
    assert!(made[PASSING][0] <= parted[PASSING][0] + 1e-3, "never worse for what drives by");
    let both = |pose: Pose| forward(30.0)(turning(90.0)(pose));
    let [parted, made] = told("a drive into a bend", &Step::of(driven, both), false);
    assert!(parted[GROUND][1] > 1.0 && made[GROUND][0] < 0.02 && made[SKY][0] < 0.02);
}

#[test]
fn a_zoom_goes_to_the_title_s_image_only() {
    let zoomed = Step { former_scale: LENS.scale.map(|scale| 0.96 * scale), ..Step::of([at_rest(); 2], |last| last) };
    let [parted, made] = told("a zoom", &zoomed, false);
    assert!(parted[GROUND][0] > 10.0 && made[GROUND][0] < 0.02 && made[SKY][0] < 0.02);
    let [title_scale, former_scale] = [0.99, 0.95].map(|by| LENS.scale.map(|scale| by * scale));
    let half_way = Step { title_scale, former_scale, ..Step::of([at_rest(); 2], |last| last) };
    let [parted, made] = told("a zoom the image in the middle takes half of", &half_way, false);
    assert!(parted[GROUND][0] > 5.0 && made[GROUND][0] < 0.02 && made[SKY][0] < 0.02);
}

#[test]
fn the_half_floats_of_the_title_are_enough() {
    let [_, made] = told("a turn begins, in half floats", &Step::of([at_rest(); 2], turning(60.0)), true);
    assert!(made[GROUND][0] < 0.04 && made[SKY][0] < 0.04, "{made:?}");
}

#[test]
fn a_camera_at_rest_or_turning_evenly_far_from_all_asks_for_little() {
    let far = |step: &Step| Ways::of(&step.sight(), RENDER).far(LENS, RENDER, step.share());
    let still = Step::of([at_rest(); 2], |last| last);
    assert!(far(&still) < 1e-9);
    let unturned = Way { turned: UNTURNED, moved: [0.0; 3] };
    let sight = Sight { to_title: unturned, to_former: unturned, ..still.sight() };
    let ways = Ways::of(&sight, RENDER);
    assert!(ways.to_title.iter().chain(&ways.to_former).flatten().all(|cell| cell.abs() < 1e-12));
    let even = Step::of([at_rest(), turning(5.0)(at_rest())], turning(5.0));
    let begun = Step::of([at_rest(); 2], turning(5.0));
    assert!(far(&even) < LEAST && far(&begun) > LEAST, "{} {}", far(&even), far(&begun));
}

#[test]
fn it_is_on_unless_turned_off() {
    assert!(on_by(None) && on_by(Some("1")) && on_by(Some("on")));
    assert!(["0", " OFF ", "false", "No"].into_iter().all(|off| !on_by(Some(off))));
}
