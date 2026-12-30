// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::card_tests::{Bench, HIGH, Picture, SIZE, WIDE, mouse, packed, unpacked};
use super::input;
use super::pose::tests::yaw_view;
use super::pose::{Motion, Prediction, Stamp, with_basis};
use super::round::tests::{ARM, round_a_body};
use super::warp::{Context, Outcome, Prepare, READ, Record, WAITING};
use crate::host::{Host, transition};
use crate::presentation::framegen::dlssfg::View;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

type V3 = [f64; 3];

const BODY: V3 = [100.0, 200.0, 30.0];
const BODY_LOOKS: V3 = [0.9, 0.1, 0.1];
const POST_LOOKS: V3 = [0.1, 0.9, 0.2];
const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const MOVED: [i32; 2] = [12, 0];
const STEP_US: u64 = 25_000;
const SEEN_US: u64 = 1_000_000;
const APART: f64 = 0.08;

static STOOD: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq)]
enum Of {
    Sky,
    Ground,
    Post,
    Body,
}

struct Drawn {
    looks: Picture,
    depth: Vec<u32>,
    of: Vec<Of>,
}

fn dot(a: V3, b: V3) -> f64 {
    (0..3).map(|n| a[n] * b[n]).sum()
}

fn pillar(eye: V3, ray: V3, foot: V3, radius: f64, tall: [f64; 2]) -> Option<f64> {
    let from = [eye[0] - foot[0], eye[1] - foot[1]];
    let a = ray[0] * ray[0] + ray[1] * ray[1];
    let b = from[0] * ray[0] + from[1] * ray[1];
    let c = from[0] * from[0] + from[1] * from[1] - radius * radius;
    let at = (-b - (b * b - a * c).max(0.0).sqrt()) / a;
    let up = eye[2] + at * ray[2] - foot[2];
    (b * b > a * c && at > 0.0 && (tall[0]..tall[1]).contains(&up)).then_some(at)
}

fn drawn_from(view: &View) -> Drawn {
    let axis = |n: usize| -> V3 { from_fn(|i| view.to_world[n][i]) };
    let (right, up, back, eye) = (axis(0), axis(1), axis(2), axis(3));
    let mut drawn = Drawn { looks: Vec::new(), depth: Vec::new(), of: Vec::new() };
    for n in 0..WIDE * HIGH {
        let x = (((n % WIDE) as f64 + 0.5) / WIDE as f64 * 2.0 - 1.0) / view.to_clip[0][0];
        let y = (1.0 - ((n / WIDE) as f64 + 0.5) / HIGH as f64 * 2.0) / view.to_clip[1][1];
        let ray: V3 = from_fn(|i| x * right[i] + y * up[i] - back[i]);
        let long = dot(ray, ray).sqrt();
        let waves = |a: f64, b: f64| [0.5 + 0.35 * a.sin(), 0.5 + 0.35 * b.sin(), 0.5 + 0.35 * (a + b).cos()];
        let mut nearest = (f64::INFINITY, Of::Sky, waves(11.0 * ray[0].atan2(ray[1]), 9.0 * ray[2] / long));
        let mut meets = |at: f64, of: Of, looks: V3| {
            if at < nearest.0 {
                nearest = (at, of, looks);
            }
        };
        let down = (BODY[2] - 1.0 - eye[2]) / ray[2];
        if down > 0.0 && down < 60.0 {
            let [east, north] = [0, 1].map(|i| eye[i] + down * ray[i]);
            let near = (2.0 - down / 8.0).clamp(0.0, 1.0);
            meets(down, Of::Ground, waves(1.7 * east, 1.3 * north).map(|looks| 0.5 + near * (looks - 0.5)));
        }
        for east in [-6.0, -2.0, 2.0, 6.0] {
            if let Some(at) = pillar(eye, ray, [BODY[0] + east, BODY[1] + 9.0, BODY[2]], 0.15, [-1.0, 4.0]) {
                meets(at, Of::Post, POST_LOOKS);
            }
        }
        if let Some(at) = pillar(eye, ray, BODY, 0.3, [-1.0, 0.8]) {
            meets(at, Of::Body, BODY_LOOKS);
        }
        let (at, of, looks) = nearest;
        drawn.looks.push(looks);
        drawn.depth.push(if at.is_finite() { (-view.to_clip[2][2] + view.to_clip[3][2] / at) as f32 } else { 0.0 }.to_bits());
        drawn.of.push(of);
    }
    drawn
}

fn turned_as_the_title_turns(from: &View, by: &Prediction) -> View {
    let looks = |view: &View| f64::atan2(-view.to_world[2][1], -view.to_world[2][0]) - std::f64::consts::FRAC_PI_2;
    let axes = |view: &View| -> [V3; 3] { from_fn(|n| from_fn(|i| view.to_world[n][i])) };
    let (was, now) = (axes(from), axes(&yaw_view(looks(from) + by.yaw_deg.to_radians())));
    with_basis(*from, now, from_fn(|i| from.to_world[3][i] + (0..3).map(|n| ARM[n] * (now[n][i] - was[n][i])).sum::<f64>()))
}

struct Case {
    name: &'static str,
    yaws: [f64; 2],
    fraction: f64,
    middle: Option<f64>,
    its_own: bool,
}

fn shown(host: &Host, case: &Case, round: bool) -> (Picture, Drawn, Drawn, Prediction) {
    let stamp = |yaw: f64, image: u64, mouse_at: u64| {
        let time_us = SEEN_US + STEP_US * image;
        Stamp { view: round_a_body([yaw, 0.0], BODY), input: input::Input { time_us, ..mouse(mouse_at, [0; 2]) } }
    };
    let last = SEEN_US + STEP_US;
    let mut motion = Motion::new(stamp(case.yaws[0], 0, SEEN_US), stamp(case.yaws[1], 1, last), &mut [0.0; 2], false);
    motion.round = round.then_some(ARM);
    let mut by_depth = drawn_from(&motion.current.view);
    if let Some(yaw) = case.middle {
        let halfway = stamp(yaw, 1, last + STEP_US / 2);
        motion = motion.to_the_middle(Stamp { input: input::Input { time_us: last + STEP_US / 2, ..halfway.input }, ..halfway }).alike(false).of_its_own_depth(case.its_own);
        if case.its_own {
            by_depth = drawn_from(&motion.current.view);
        }
    }
    STOOD.store(motion.current.input.time_us + 12_000, Relaxed);
    let (a, b) = (motion.earlier.view, motion.current.view);
    let of = |n: usize| -> V3 { from_fn(|i| a.to_world[n][i] + case.fraction * (b.to_world[n][i] - a.to_world[n][i])) };
    let source = if case.fraction == 1.0 {
        b
    } else {
        let [from, to] = case.middle.map_or(case.yaws, |middle| [case.yaws[1], middle]);
        let looks = from + case.fraction * (to - from);
        let turned = yaw_view(looks);
        with_basis(b, from_fn(|n| from_fn(|i| turned.to_world[n][i])), of(3))
    };
    let (title, as_drawn) = (drawn_from(&b), drawn_from(&source));

    let mut bench = Bench::new(host);
    let [captured, given] = [&title, &as_drawn].map(|drawn| bench.picture(&packed(&drawn.looks, FORMAT), FORMAT));
    let depth = bench.picture(&by_depth.depth, DXGI_FORMAT_R32_FLOAT);
    let mut context = Context::new(host, SIZE, FORMAT, DXGI_FORMAT_R32_FLOAT, false, WAITING).expect("Frame Warp on this card");
    let prepare = Prepare {
        captured: &captured,
        captured_rest: Some(READ),
        shown: &captured,
        depth: &depth,
        render: SIZE,
        motion: &motion,
        inverted: true,
    };
    let frame = context.prepare(host, &bench.list, &prepare);
    let [aside, _, up] = BODY;
    let of_the_next = bench.picture(&drawn_from(&round_a_body([case.yaws[1], 0.0], [aside + 0.8, BODY[1], up])).depth, DXGI_FORMAT_R32_FLOAT);
    let copied = [(&depth, D3D12_RESOURCE_STATE_COPY_DEST), (&of_the_next, D3D12_RESOURCE_STATE_COPY_SOURCE)];
    unsafe {
        bench.list.ResourceBarrier(&copied.map(|(of, state)| transition(of, READ, state)));
        bench.list.CopyResource(&depth, &of_the_next);
        bench.list.ResourceBarrier(&copied.map(|(of, state)| transition(of, state, READ)));
    }
    let record = Record {
        frame,
        shown: &captured,
        rest: None,
        generated: (case.fraction != 1.0).then_some(&given),
        depth: &depth,
        render: SIZE,
        motion: &motion,
        fraction: case.fraction,
        inverted: true,
        stretch: true,
    };
    let list = bench.list.clone();
    let Outcome::Warped(done) = context.record(host, &list, &record) else { panic!("{}: not turned", case.name) };
    let rows = bench.buffer(D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
    bench.copy((&rows, true), (&done.output, false), FORMAT);
    bench.done();
    let words = unsafe {
        let mut data = std::ptr::null_mut();
        rows.Map(0, None, Some(&mut data)).expect("mapped");
        std::slice::from_raw_parts(data.cast::<u32>(), WIDE * HIGH).to_vec()
    };
    let truth = drawn_from(&turned_as_the_title_turns(&source, &done.prediction));
    (unpacked(&words, FORMAT), truth, as_drawn, done.prediction)
}

fn kept(name: &str, pictures: &[&Picture]) {
    let Some(folder) = std::env::var_os("COROQ_TEST_WARP_PICTURES").map(PathBuf::from) else { return };
    let mut file = format!("P6\n{} {}\n255\n", WIDE, HIGH * pictures.len()).into_bytes();
    file.extend(pictures.iter().flat_map(|picture| picture.iter()).flat_map(|texel| texel.map(|v| (v * 255.0).round() as u8)));
    std::fs::write(folder.join(format!("{}.ppm", name.replace([' ', ','], "-"))), file).expect("written");
}

fn looks_like(texel: &V3, looks: V3) -> bool {
    (0..3).all(|c| (texel[c] - looks[c]).abs() < 0.12)
}

#[derive(Debug)]
struct Off {
    everywhere: usize,
    body: usize,
    posts: usize,
}

fn off(seen: &Picture, truth: &Drawn) -> Off {
    let inside = |n: &usize| (12..WIDE - 12).contains(&(n % WIDE));
    let apart = |n: usize| (0..3).map(|c| (seen[n][c] - truth.looks[n][c]).abs()).fold(0.0, f64::max);
    let misplaced = |of: Of, looks: V3| {
        (0..seen.len()).filter(inside).filter(|&n| looks_like(&seen[n], looks) != (truth.of[n] == of) && apart(n) > APART).count()
    };
    Off {
        everywhere: (0..seen.len()).filter(inside).filter(|&n| apart(n) > APART).count(),
        body: misplaced(Of::Body, BODY_LOOKS),
        posts: misplaced(Of::Post, POST_LOOKS),
    }
}

fn turns_round_the_body(host: &Host) {
    let cases = [
        Case { name: "an image of the title", yaws: [0.0, 0.03], fraction: 1.0, middle: None, its_own: false },
        Case { name: "turned back", yaws: [0.03, 0.0], fraction: 1.0, middle: None, its_own: false },
        Case { name: "a generated image", yaws: [0.0, 0.03], fraction: 0.5, middle: None, its_own: false },
        Case { name: "the extra image, by the depth of the one before", yaws: [0.0, 0.03], fraction: 1.0, middle: Some(0.045), its_own: false },
        Case { name: "the extra image, by its own depth", yaws: [0.0, 0.03], fraction: 1.0, middle: Some(0.045), its_own: true },
        Case { name: "an image generated before it, by its depth", yaws: [0.0, 0.03], fraction: 0.5, middle: Some(0.045), its_own: true },
    ];
    for case in &cases {
        let [round, about] = [true, false].map(|round| {
            let (seen, truth, as_drawn, prediction) = shown(host, case, round);
            assert_eq!(prediction.around.is_some(), round);
            let untouched = off(&as_drawn.looks, &truth);
            let off = off(&seen, &truth);
            println!("{}, {}: {:.2} degrees more, {off:?}, left as drawn {untouched:?}", case.name, if round { "round" } else { "about the eye" }, prediction.degrees);
            kept(&format!("{} {}", case.name, if round { "round" } else { "about" }), &[&as_drawn.looks, &seen, &truth.looks]);
            off
        });
        assert!(about.body > 500, "{}: about the eye the body goes elsewhere, {about:?}", case.name);
        assert!(round.body * 12 < about.body, "{}: {round:?}, {about:?}", case.name);
        assert!(round.everywhere * 3 < about.everywhere, "{}: {round:?}, {about:?}", case.name);
    }
}

#[test]
fn turned_round_the_body_a_picture_is_the_one_the_title_would_draw() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "turned_round_the_body_a_picture_is_the_one_the_title_would_draw", true);
    }
    crate::host::install_warp();
    input::set_input_source(|| mouse(STOOD.load(Relaxed), MOVED));
    turns_round_the_body(crate::host::host().expect("the software card"));
}
