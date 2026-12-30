// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::*;
use crate::host::middle::carried::{Pass, left_aside_words, told};
use crate::host::middle::light::tests::{
    Camera, World, along, at_rest, centre, eye, place_of, read_as, steps, turning, unpacked, uploaded,
};
use crate::host::transition;
use crate::presentation::upscale::middle_motion::tests::{PART, Pose, Step, V, dot, half_of};
use crate::presentation::upscale::rr::bench::{Bench, half};
use crate::raytracing::absent::rgb9e5;

mod prices;

const POINTS: [u32; 2] = [120, 69];
const PICTURE: [u32; 2] = [124, 72];
const CELLS: [u32; 3] = [20, 12, 68];
const FARTHEST: f64 = 10_000.0;
const SKY: f64 = 12_000_000.0;
const THINS_BY: [f64; 3] = [0.03, 0.04, 0.05];
const WINDOW: f64 = -5.0;
const NO_GLASS: f32 = -0.15;
const OLD_ENOUGH: u32 = 3;
const BAR: std::ops::Range<f64> = 0.2..0.65;
const AT_THE_BAR: f64 = 0.4;
const LIMIT: f64 = 9_000.0;
const FAST: f64 = 700.0;
const ROUND: f64 = 0.06;
const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(0x40);

type Fog = ([f64; 3], [f64; 3]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Behind {
    Sky,
    Sea,
    LightFog,
    ThickFog,
    LandInThickFog,
}

impl Behind {
    fn away(self) -> f64 {
        match self {
            Behind::LandInThickFog => 60.0,
            Behind::LightFog => 100.0,
            _ => 8.0,
        }
    }

    fn thins_by(self) -> [f64; 3] {
        match self {
            Behind::Sky | Behind::Sea => [1e-5, 2e-5, 4e-5],
            Behind::LightFog => [0.003, 0.0032, 0.0035],
            _ => THINS_BY,
        }
    }

    fn most_off(self) -> f64 {
        if self == Behind::LandInThickFog { 0.25 } else { 0.03 }
    }
}

#[derive(Clone, Copy)]
struct Ball {
    at: V,
    away: f64,
    behind: Behind,
}

impl Ball {
    fn enters(step: &Step, behind: Behind) -> Ball {
        let middle = Camera { pose: &step.middle, world: World::on(0.0) };
        let away = behind.away();
        let sides = [0.06, 0.94].map(|x| along(step.middle.at, middle.way([x, 0.35]), away));
        let unseen = |at: &V| !(-0.05..1.05).contains(&place_of(&step.title, *at)[0]);
        Ball { at: sides.into_iter().find(unseen).expect("a side the title's image does not show"), away, behind }
    }

    fn far(&self, from: V, way: V) -> f64 {
        let to: V = from_fn(|n| self.at[n] - from[n]);
        let (a, b) = (dot(way, way), dot(way, to));
        let hidden = b * b - a * (dot(to, to) - (ROUND * self.away).powi(2));
        if hidden > 0.0 && b > 0.0 {
            return (b - hidden.sqrt()) / a;
        }
        match self.behind {
            Behind::Sea if way[1] < 0.0 => 2.0 * LIMIT,
            Behind::LandInThickFog if way[1] < 0.0 => (-from[1] / way[1]).min(LIMIT),
            _ => SKY,
        }
    }

    fn fog(&self, length: f64) -> Fog {
        let veil = self.behind.thins_by().map(|by| (-by * length).exp());
        (veil, from_fn(|n| (1.0 - veil[n]) * [1.0, 1.3, 1.9][n]))
    }

    fn past_the_limit(&self, (veil, light): Fog, far: f64) -> Fog {
        let through = if far >= SKY { [0.6, 0.5, 0.4] } else { [0.0; 3] };
        (from_fn(|n| through[n] * veil[n]), from_fn(|n| light[n] + (1.0 - through[n]) * veil[n] * [0.8, 1.1, 1.4][n]))
    }
}

#[derive(Clone, Copy)]
struct How {
    passes: &'static Passes,
    reads: Reads,
    after: f64,
    lit: [f64; 2],
    hides: bool,
    comes: Option<Ball>,
}

const HALF_A_STEP_ON: How = How { passes: &PASSES, reads: Reads::OneByOne, after: PART, lit: [1.0; 2], hides: false, comes: None };
const AT_REST: How = How { passes: &rests::PASSES, reads: Reads::OneByOne, after: 2.0 * PART, lit: [1.0; 2], hides: false, comes: None };

fn a_whole_step(mut step: Step) -> Step {
    let twice = |title: f64, middle: f64| title + (middle - title) / PART;
    let (title, middle) = (&step.title, &step.middle);
    let at = from_fn(|n| twice(title.at[n], middle.at[n]));
    step.middle = Pose { right: twice(title.right, middle.right), up: twice(title.up, middle.up), at };
    step
}

fn seen_from(pose: &Pose) -> Vec<u8> {
    let there = pose.at.map(|v| (-v) as f32).map(f32::to_le_bytes);
    [vec![0; 0xc0], there.concat()].concat()
}

fn grid() -> Vec<u8> {
    let mut bytes = vec![0u8; 3424];
    let mut put = |at: usize, values: &[f64]| {
        for (value, at) in values.iter().zip((at..).step_by(4)) {
            bytes[at..at + 4].copy_from_slice(&(*value as f32).to_le_bytes());
        }
    };
    put(0x1b8, &POINTS.map(f64::from));
    put(0x1d0, &CELLS.map(f64::from));
    put(0x258, &[1023.0, 0.1]);
    put(0x404, &[10.0, 1.0 / 1023.0]);
    put(0x4b4, &[FARTHEST]);
    bytes
}

fn distance_of(slice: f64) -> f64 {
    FARTHEST / 1023.0 * ((10.0 * slice / f64::from(CELLS[2])).exp2() - 1.0)
}

fn slice_of(far: f64) -> f64 {
    0.1 * ((far / FARTHEST).min(1.0) * 1023.0 + 1.0).log2() * f64::from(CELLS[2])
}

struct Seen<'a>(Camera<'a>, f64, bool, Option<Ball>);

impl Seen<'_> {
    fn of(pose: &Pose, steps: f64, lit: f64, hides: bool, comes: Option<Ball>) -> Seen<'_> {
        Seen(Camera { pose, world: World::on(steps) }, lit, hides, comes)
    }

    fn both(step: &Step, how: How) -> [Seen<'_>; 2] {
        [Seen::of(&step.title, 0.0, how.lit[0], how.hides, how.comes), Seen::of(&step.middle, how.after, how.lit[1], false, how.comes)]
    }

    fn shows(&self, light: [f64; 3]) -> u32 {
        rgb9e5(light.map(|v| (self.1 * v) as f32))
    }

    fn far(&self, at: [f64; 2]) -> f64 {
        if let Some(ball) = &self.3 {
            return ball.far(self.0.pose.at, self.0.way(at));
        }
        let behind = || self.0.sees(at).map_or(SKY, |met| met.far);
        if self.2 && BAR.contains(&at[0]) { AT_THE_BAR } else { behind() }
    }

    fn glass(&self, at: [f64; 2]) -> Option<f64> {
        if self.3.is_some() {
            return None;
        }
        let (from, way) = (self.0.pose.at, self.0.way(at));
        let far = (WINDOW - from[2]) / way[2];
        let [x, y, _] = along(from, way, far);
        (far > 0.0 && far < self.far(at) && (-1.6..1.9).contains(&x) && (1.2..2.6).contains(&y)).then_some(far)
    }

    fn fog(&self, at: [f64; 2], far: f64) -> Fog {
        let way = self.0.way(at);
        if let Some(ball) = &self.3 {
            return ball.fog(far.min(LIMIT) * dot(way, way).sqrt());
        }
        let far = far.min(900.0);
        let length = far * dot(way, way).sqrt();
        let [x, y, z]: V = along(self.0.pose.at, way, far);
        let level = 1.0 + 0.4 * (0.21 * x + 0.13 * z).sin() + 0.2 * (0.3 * y).cos();
        let veil = THINS_BY.map(|by| (-by * length).exp());
        (veil, from_fn(|n| (1.0 - veil[n]) * level * [1.0, 1.3, 1.9][n]))
    }

    fn last_slice(&self, [x, y]: [u32; 2]) -> f64 {
        let within = |n: u32| (0..n).map(move |k| (f64::from(k) + 0.5) / f64::from(n));
        let side = |cell: u32, of: u32, part: f64| (f64::from(cell) + part) / f64::from(of);
        let far = within(6).flat_map(|b| within(6).map(move |a| (a, b)));
        slice_of(far.map(|(a, b)| self.far([side(x, CELLS[0], a), side(y, CELLS[1], b)])).fold(0.0, f64::max)) + 2.0
    }
}

fn tens(value: [f64; 3], count: u32) -> u32 {
    let [r, g, b] = value.map(|v| (v * 1023.0).round() as u32);
    r | g << 10 | b << 20 | count << 30
}

fn from_tens(bits: u32) -> [f64; 3] {
    [0, 10, 20].map(|by| f64::from(bits >> by & 1023) / 1023.0)
}

fn floats(value: [f64; 3]) -> u32 {
    let [r, g, b] = value.map(|v| u32::from(half_of(v as f32)));
    (r + 8) >> 4 | ((g + 8) >> 4) << 11 | ((b + 16) >> 5) << 22
}

fn from_floats(bits: u32) -> [f64; 3] {
    [(bits & 0x7ff) << 4, (bits >> 11 & 0x7ff) << 4, bits >> 22 << 5].map(|bits| half(bits as u16).into())
}

fn stored_as(texture: &ID3D12Resource, pass: &Pass, place: D3D12_CPU_DESCRIPTOR_HANDLE) {
    let desc = unsafe { texture.GetDesc() };
    let mut view =
        D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: desc.Format, ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D, ..Default::default() };
    if desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D {
        view.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE3D;
        view.Anonymous.Texture3D = D3D12_TEX3D_UAV { MipSlice: 0, FirstWSlice: 0, WSize: u32::MAX };
    }
    unsafe { pass.device.CreateUnorderedAccessView(texture, None::<&ID3D12Resource>, Some(&view), place) };
}

struct Carried {
    pictures: [Vec<u32>; 6],
    volumes: [Vec<u32>; 2],
}

fn inside([x, y]: [u32; 2]) -> bool {
    x < POINTS[0] && y < POINTS[1]
}

fn shown(seen: &Seen<'_>, at: [u32; 2]) -> [u32; 6] {
    if !inside(at) {
        return [0; 6];
    }
    let at = centre(at, POINTS);
    let far = seen.far(at);
    let (veil, light) = seen.fog(at, far);
    let whole = seen.3.filter(|_| far > LIMIT).map_or((veil, light), |ball| ball.past_the_limit((veil, light), far));
    let light = seen.shows(light);
    let to_glass = seen.glass(at).map(|far| seen.fog(at, far));
    let (veil_to_glass, light_to_glass) = to_glass.unwrap_or(([1.0; 3], [0.0; 3]));
    let veil = tens(veil, OLD_ENOUGH);
    let (whole_veil, whole_light) = (tens(whole.0, OLD_ENOUGH), seen.shows(whole.1));
    [veil, light, whole_veil, whole_light, tens(veil_to_glass, OLD_ENOUGH), seen.shows(light_to_glass)]
}

fn filled(seen: &Seen<'_>, [x, y, z]: [u32; 3]) -> Fog {
    seen.fog(centre([x, y], [CELLS[0], CELLS[1]]), distance_of(f64::from(z) + 0.5))
}

fn carried(step: &Step, how: How) -> Carried {
    let mut bench = Bench::new();
    let of_the_step = uploaded(&bench, &told(&step.sight(), step.share() as f32));
    let takes = |reads| [Reads::OneByOne, how.reads].contains(&reads);
    let pass = Pass::on(how.passes.shape(), takes, &bench.device, of_the_step).expect("the passes");
    let [title, middle] = Seen::both(step, how);
    let every = |size: [u32; 2]| (0..size[1]).flat_map(move |y| (0..size[0]).map(move |x| [x, y]));
    let left: Vec<[u32; 6]> = every(PICTURE).map(|at| shown(&title, at)).collect();
    let last: Vec<f64> = every([CELLS[0], CELLS[1]]).map(|at| title.last_slice(at)).collect();
    let formats = [DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R32_UINT].repeat(3);
    let pictures: Vec<ID3D12Resource> =
        (0..6).map(|n| bench.picture(formats[n], PICTURE, |x, y| left[(y * PICTURE[0] + x) as usize][n])).collect();
    let volume = |at: [u32; 3], glow: bool| {
        let there = f64::from(at[2]) <= last[(at[1] * CELLS[0] + at[0]) as usize];
        let (veil, light) = filled(&title, at);
        if !there {
            0
        } else if glow {
            floats(light)
        } else {
            tens(veil, OLD_ENOUGH)
        }
    };
    let volumes = [
        bench.volume(DXGI_FORMAT_R10G10B10A2_UNORM, CELLS, |at| volume(at, false)),
        bench.volume(DXGI_FORMAT_R11G11B10_FLOAT, CELLS, |at| volume(at, true)),
    ];
    let mut depths = |seen: &Seen<'_>| {
        let within = |x, y| Some([x, y]).filter(|&at| inside(at)).map(|at| centre(at, POINTS));
        [
            bench.picture(DXGI_FORMAT_R32_FLOAT, PICTURE, |x, y| within(x, y).map_or(0.0, |at| seen.far(at) as f32)),
            bench.picture(DXGI_FORMAT_R32_FLOAT, PICTURE, |x, y| within(x, y).and_then(|at| seen.glass(at)).map_or(NO_GLASS, |v| v as f32)),
        ]
    };
    let depths = [depths(&title), depths(&middle)];

    let sizes = [[CELLS[0], CELLS[1], CELLS[2]], [PICTURE[0], PICTURE[1], 1], [CELLS[0], CELLS[1], CELLS[2]]];
    let launches = [Of::Veil, Of::Picture, Of::Glow];
    let more = if how.passes.shape().seen > PASSES.shape().seen { rests::LOOKED_THROUGH } else { REACH };
    let more = if how.reads == Reads::SideBySide { more + left_aside_words(PICTURE) } else { more };
    let kept = [Of::Picture, Of::Veil].map(|of| words(of, sizes[of as usize]) + more);
    let rooms = kept.map(|words| (bench.room(4 * words), words));
    let list = &bench.list;
    let written = || pictures.iter().chain(&volumes);
    let turns = |from, to| written().map(|texture| transition(texture, from, to)).collect::<Vec<_>>();
    let ordered = || D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: std::mem::ManuallyDrop::new(None) }),
        },
        ..Default::default()
    };
    unsafe { list.ResourceBarrier(&turns(REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)) };
    for (only, pose, depths, lit) in
        [(IN_THE_TITLE_S, &step.title, &depths[0], how.lit[0]), (IN_THE_MIDDLE, &step.middle, &depths[1], how.lit[1])]
    {
        let brightened = [1.0, lit as f32].map(f32::to_le_bytes).concat();
        let through = [&eye(pose), &grid(), &brightened, &seen_from(pose)].map(|bytes| uploaded(&bench, bytes));
        for of in launches {
            let set = pass.next_set(of as u32);
            let (kept, words) = &rooms[of.room()];
            pass.sees_kept(set, kept, *words);
            pass.sees_the_other(set, of.other_room().map(|room| (&rooms[room].0, rooms[room].1)));
            let stores: Vec<&ID3D12Resource> = match of {
                Of::Veil => vec![&volumes[0]],
                Of::Glow => vec![&volumes[1]],
                Of::Picture => pictures.iter().collect(),
            };
            if of == Of::Picture {
                depths.iter().zip(0..).for_each(|(texture, at)| read_as(texture, DXGI_FORMAT_R32_FLOAT, &pass, pass.place(set, at)));
            }
            stores.iter().zip(READS..).for_each(|(texture, at)| stored_as(texture, &pass, pass.place(set, at)));
            let [width, height, deep] = sizes[of as usize];
            let seen = through.each_ref().map(|buffer| unsafe { buffer.GetGPUVirtualAddress() });
            pass.begins(list, set, &seen, each(sizes[of as usize], CELLS));
            for &(part, _) in of.parts(how.reads).iter().filter(|(_, op)| *op == only) {
                pass.runs(list, part, [width.div_ceil(GROUP), height.div_ceil(GROUP), deep]);
                unsafe { list.ResourceBarrier(&[ordered()]) };
            }
        }
        std::mem::forget(through);
    }
    unsafe { list.ResourceBarrier(&turns(D3D12_RESOURCE_STATE_UNORDERED_ACCESS, REST)) };
    let read: Vec<Vec<u32>> = bench.read(&pictures.iter().chain(&volumes).collect::<Vec<_>>());
    let mut read = read.into_iter();
    Carried { pictures: from_fn(|_| read.next().expect("a picture")), volumes: from_fn(|_| read.next().expect("a volume")) }
}

#[derive(Clone, Copy, Debug, Default)]
struct Off {
    mean: f64,
    wide: f64,
    count: f64,
}

impl Off {
    fn add(&mut self, made: [f64; 3], wanted: [f64; 3]) {
        let far = (0..3).map(|n| (made[n] - wanted[n]).abs() / wanted[n].max(0.05)).fold(0.0, f64::max);
        self.mean += far;
        self.wide += f64::from(u8::from(far > 0.1));
        self.count += 1.0;
    }

    fn told(self) -> Off {
        let part = 100.0 / self.count.max(1.0);
        Off { mean: part * self.mean, wide: part * self.wide, ..self }
    }
}

const NAMES: [&str; 4] = ["the veil", "the light", "the veil to the glass", "the light to the glass"];

fn read_every_way(name: &str, step: &Step, how: How) -> Carried {
    let one_by_one = carried(step, how);
    for reads in [Reads::AtOnce, Reads::SideBySide] {
        let other = carried(step, How { reads, ..how });
        let apart = |(one, other): (&Vec<u32>, &Vec<u32>)| one.iter().zip(other).filter(|(one, other)| one != other).count();
        let written = |of: &'_ Carried| of.pictures.iter().chain(&of.volumes).cloned().collect::<Vec<_>>();
        let apart: Vec<usize> = written(&one_by_one).iter().zip(&written(&other)).map(apart).collect();
        assert_eq!(apart, [0; 8], "{name}, {reads:?}: points that differ, a picture after the other");
    }
    one_by_one
}

fn off(name: &str, step: &Step, how: How, made: &Carried) -> ([[Off; 2]; 4], [[Off; 2]; 2]) {
    let [title, middle] = Seen::both(step, how);
    let mut pictures = [[Off::default(); 2]; 4];
    let read = |n: usize, bits: u32| if n.is_multiple_of(2) { from_tens(bits) } else { unpacked(bits) };
    for (x, y) in (0..POINTS[1]).flat_map(|y| (0..POINTS[0]).map(move |x| (x, y))) {
        let (left, wanted) = (shown(&title, [x, y]), shown(&middle, [x, y]));
        for (n, off) in pictures.iter_mut().enumerate() {
            if n >= 2 && middle.glass(centre([x, y], POINTS)).is_none() {
                continue;
            }
            let at = 2 + n;
            let wanted = read(n, wanted[at]);
            off[0].add(read(n, left[at]), wanted);
            off[1].add(read(n, made.pictures[at][(y * PICTURE[0] + x) as usize]), wanted);
        }
    }
    let mut volumes = [[Off::default(); 2]; 2];
    for (x, y) in (0..CELLS[1]).flat_map(|y| (0..CELLS[0]).map(move |x| (x, y))) {
        let far = slice_of(middle.far(centre([x, y], [CELLS[0], CELLS[1]]))) as u32;
        for z in 0..CELLS[2].min(far + 1) {
            let at = [x, y, z];
            let (left, wanted) = (filled(&title, at), filled(&middle, at));
            let n = ((z * CELLS[1] + y) * CELLS[0] + x) as usize;
            volumes[0][0].add(from_tens(tens(left.0, OLD_ENOUGH)), wanted.0);
            volumes[0][1].add(from_tens(made.volumes[0][n]), wanted.0);
            volumes[1][0].add(from_floats(floats(left.1)), wanted.1);
            volumes[1][1].add(from_floats(made.volumes[1][n]), wanted.1);
        }
    }
    let (pictures, volumes) = (pictures.map(|off| off.map(Off::told)), volumes.map(|off| off.map(Off::told)));
    let every = NAMES.iter().zip(&pictures).chain(["the veil's volume", "the light's volume"].iter().zip(&volumes));
    every.for_each(|(what, [left, made])| {
        println!(
            "== {name}: {what}: left in place {:.2} {:.2}, carried {:.2} {:.2}, over {}",
            left.mean, left.wide, made.mean, made.wide, made.count
        );
    });
    (pictures, volumes)
}

#[test]
fn the_fog_goes_with_the_camera() {
    let still = Step::of([at_rest(); 2], |last| last);
    for (name, step) in [("nothing but the card moves", still)].into_iter().chain(steps()) {
        let (pictures, volumes) = off(name, &step, HALF_A_STEP_ON, &carried(&step, HALF_A_STEP_ON));
        for (what, [left, made]) in NAMES.iter().zip(pictures) {
            assert!(made.mean < 2.5 && made.wide < 5.0, "{name}, {what}: {made:?}");
            assert!(made.mean <= left.mean.max(0.6), "{name}, {what}: {left:?} {made:?}");
        }
        for [left, made] in volumes {
            assert!(made.mean < 2.5 && made.wide < 4.0, "{name}, a volume: {made:?}");
            assert!(made.mean <= left.mean.max(1.5), "{name}, a volume: {left:?} {made:?}");
        }
    }
}

#[test]
fn a_fog_at_rest_goes_with_the_camera_from_the_image_it_was_kept_in() {
    let still = Step::of([at_rest(); 2], |last| last);
    for (name, step) in [("nothing but the card moves", still)].into_iter().chain(steps()) {
        let step = a_whole_step(step);
        for lit in [[1.0; 2], [1.2, 0.9]] {
            let how = How { lit, ..AT_REST };
            let (pictures, volumes) = off(&format!("{name}, lit {lit:?}"), &step, how, &carried(&step, how));
            for (what, [left, made]) in NAMES.iter().zip(pictures) {
                assert!(made.mean < 3.5 && made.wide < 8.0, "{name}, {what}: {made:?}");
                assert!(made.mean <= left.mean.max(0.8), "{name}, {what}: {left:?} {made:?}");
            }
            for [left, made] in volumes {
                assert!(made.mean < 3.5 && made.wide < 6.0, "{name}, a volume: {made:?}");
                assert!(made.mean <= left.mean.max(3.0), "{name}, a volume: {left:?} {made:?}");
            }
        }
    }
}

#[test]
fn where_the_camera_stands_still_the_fog_stays_as_the_title_left_it() {
    [HALF_A_STEP_ON, AT_REST].into_iter().for_each(stays_where_the_camera_stands_still);
}

fn stays_where_the_camera_stands_still(how: How) {
    let step = Step::of([at_rest(); 2], |last| last);
    let (made, [title, middle]) = (carried(&step, how), Seen::both(&step, how));
    let mut apart = [0u32; 6];
    for (x, y) in (0..PICTURE[1]).flat_map(|y| (0..PICTURE[0]).map(move |x| (x, y))) {
        let at = [x, y];
        let stays = !inside(at) || (title.far(centre(at, POINTS)) - middle.far(centre(at, POINTS))).abs() < 1e-6;
        if stays {
            let left = shown(&title, at);
            (0..6).for_each(|n| apart[n] += u32::from(made.pictures[n][(y * PICTURE[0] + x) as usize] != left[n]));
        }
    }
    let mut cells = [0u32; 3];
    for (n, at) in (0..CELLS[2]).flat_map(|z| (0..CELLS[1]).flat_map(move |y| (0..CELLS[0]).map(move |x| [x, y, z]))).enumerate() {
        let there = f64::from(at[2]) <= title.last_slice([at[0], at[1]]);
        let (veil, light) = filled(&title, at);
        cells[0] += u32::from(there && made.volumes[0][n] != tens(veil, OLD_ENOUGH));
        cells[1] += u32::from(there && made.volumes[1][n] != floats(light));
        cells[2] += u32::from(!there && (made.volumes[0][n] >> 30 != 0 || from_tens(made.volumes[0][n]) == [0.0; 3]));
    }
    println!("== not as the title left them: {apart:?} points, {cells:?} cells");
    let (points, all) = (PICTURE[0] * PICTURE[1], CELLS.iter().product::<u32>());
    assert!(apart.iter().all(|&apart| apart < points / 200), "{apart:?}");
    assert!(cells[..2].iter().all(|&apart| apart < all / 200), "{cells:?}");
    assert_eq!(cells[2], 0, "past what the title filled, the last it filled, and never counted as a history");
}

#[test]
fn however_it_is_read_the_fog_is_the_same() {
    let still = Step::of([at_rest(); 2], |last| last);
    let mut uncovered = 0;
    for (name, step) in [("nothing but the card moves", still)].into_iter().chain(steps()) {
        let seen = read_every_way(name, &step, HALF_A_STEP_ON);
        let points = seen.pictures[0].chunks_exact(PICTURE[0] as usize).take(POINTS[1] as usize);
        uncovered += points.flat_map(|row| &row[..POINTS[0] as usize]).filter(|&veil| veil >> 30 == 0).count();
    }
    assert!(uncovered > 20, "what had to be looked for around: {uncovered} points");
}

#[test]
fn behind_what_stood_against_the_lens_the_fog_is_the_one_seen_beside_it() {
    let still = Step::of([at_rest(); 2], |last| last);
    let mut all = Vec::new();
    for (name, step) in [("nothing but the card moves", still)].into_iter().chain(steps()) {
        let how = How { hides: true, ..HALF_A_STEP_ON };
        let (pictures, _) = off(&format!("{name}, behind a bar"), &step, how, &read_every_way(name, &step, how));
        all.extend(pictures.into_iter().zip(NAMES).take(2).map(|([left, made], what)| (name, what, left, made)));
    }
    for (name, what, left, made) in all {
        let most = if what == NAMES[0] { 0.25 } else { 0.5 };
        assert!(made.mean < most * left.mean, "{name}, {what}: {left:?} {made:?}");
    }
}

fn off_on_the_ball(name: &str, step: &Step, how: How, made: &Carried) -> [f64; 2] {
    let ([_, middle], away) = (Seen::both(step, how), how.comes.expect("a ball").away);
    let read = |n: usize, bits: u32| if n.is_multiple_of(2) { from_tens(bits) } else { unpacked(bits) };
    let most = |made: [f64; 3], wanted: [f64; 3]| (0..3).map(|n| (made[n] - wanted[n]).abs()).fold(0.0, f64::max);
    let (mut sums, mut count) = ([0.0; 4], 0.0);
    for at in (0..POINTS[1]).flat_map(|y| (0..POINTS[0]).map(move |x| [x, y])) {
        if (middle.far(centre(at, POINTS)) / away - 1.0).abs() > 2.0 * ROUND {
            continue;
        }
        let wanted = shown(&middle, at);
        let there = |n: usize| read(n, made.pictures[n][(at[1] * PICTURE[0] + at[0]) as usize]);
        sums = from_fn(|n| sums[n] + most(there(n), read(n, wanted[n])));
        count += 1.0;
    }
    let [veil, light, whole_veil, whole_light] = sums.map(|sum| sum / f64::max(count, 1.0));
    println!("== {name}: {count} points, the air alone {veil:.3} {light:.3}, with what is past it {whole_veil:.3} {whole_light:.3}");
    assert!(count > 40.0, "{name}: {count} points of the ball");
    [veil.max(whole_veil), light.max(whole_light)]
}

#[test]
fn what_comes_in_near_takes_the_fog_before_it_and_not_the_sky_s() {
    let turned = |by: f64| Step::of([at_rest(); 2], turning(by));
    let mut all = Vec::new();
    for behind in [Behind::Sky, Behind::Sea, Behind::LightFog, Behind::ThickFog, Behind::LandInThickFog] {
        for (rests, how) in [(false, HALF_A_STEP_ON), (true, AT_REST)] {
            let step = if rests { a_whole_step(turned(0.5 * FAST)) } else { turned(FAST) };
            let how = How { comes: Some(Ball::enters(&step, behind)), ..how };
            let name = format!("before {behind:?}, {}", if rests { "a fog at rest" } else { "the image in the middle" });
            let made = if rests { carried(&step, how) } else { read_every_way(&name, &step, how) };
            all.push((behind, off_on_the_ball(&name, &step, how, &made), name));
        }
    }
    for (behind, [veil, light], name) in all {
        assert!(veil < behind.most_off() && light < 2.0 * behind.most_off(), "{name}: {veil:.3} {light:.3}");
    }
}

#[test]
fn however_it_is_read_the_same_passes_run() {
    let parts = |of: Of| [Reads::OneByOne, Reads::AtOnce, Reads::SideBySide].map(|how| of.parts(how));
    let [one_by_one, at_once, side_by_side] = parts(Of::Picture);
    assert!(PASSES.shape().both_alike(one_by_one, at_once) && PASSES.shape().both_alike(one_by_one, &side_by_side[..2]));
    assert!(PASSES.shape().both_alike(&one_by_one[1..], &side_by_side[2..]), "the points left aside come last");
    for of in [Of::Veil, Of::Picture, Of::Glow] {
        assert!(PASSES.shape().all_read(of.parts(Reads::SideBySide), Reads::SideBySide), "{of:?}");
    }
    for of in [Of::Veil, Of::Glow] {
        let [one_by_one, at_once, side_by_side] = parts(of);
        assert_eq!(one_by_one, at_once, "{of:?}: the volumes are read as before");
        assert!(PASSES.shape().both_alike(one_by_one, side_by_side), "{of:?}");
    }
}

#[test]
fn only_a_grid_of_one_size_is_followed() {
    let [veil, picture, glow] = &LAUNCHES;
    let (volume, points) = ([107, 60, 68], [642, 360, 1]);
    for launch in [veil, glow] {
        assert_eq!(launch.written(&[], &[volume]), Some(volume));
        assert_eq!(launch.written(&[], &[points]), None);
        assert_eq!(launch.written(&[], &[[0, 60, 68]]), None);
    }
    assert_eq!(picture.written(&[points; 2], &[points; 6]), Some(points));
    assert_eq!(picture.written(&[[321, 180, 1], points], &[points; 6]), None);
    assert_eq!(picture.written(&[points; 2], &[points, points, points, points, points, [642, 361, 1]]), None);
    assert_eq!(picture.written(&[volume; 2], &[volume; 6]), None);
    for launch in &LAUNCHES {
        assert!(launch.places.reads.len() as u32 <= READS && launch.places.writes.len() as u32 <= WRITES);
        assert_eq!(launch.places.seen.len() as u32, PASSES.shape().seen);
    }
    assert_eq!(words(Of::Veil, volume), words(Of::Glow, volume), "the two volumes are kept in one room");
}

#[test]
fn a_fog_at_rest_is_the_one_of_the_middle_image_and_the_picture_is_told_two_things_more() {
    for (at_rest, goes) in rests::LAUNCHES.iter().zip(&LAUNCHES) {
        assert_eq!((at_rest.of, at_rest.program), (goes.of, goes.program));
        assert_eq!((at_rest.places.reads, at_rest.places.writes), (goes.places.reads, goes.places.writes));
        let (seen, before) = (at_rest.places.seen, goes.places.seen);
        assert_eq!(&seen[..before.len()], before);
        assert_eq!(seen.len() - before.len(), if goes.of == Of::Picture { 2 } else { 0 });
        assert!(seen.len() as u32 <= rests::PASSES.shape().seen);
    }
}
