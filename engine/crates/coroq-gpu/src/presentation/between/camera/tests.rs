// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashSet};

use super::super::room::nothing_twice_for_test;
use super::super::{self as between, Block, ByHand, Table, blur};
use super::*;

mod held;
pub(in crate::presentation::between) mod recorded;

pub(in crate::presentation::between) type Memory = BTreeMap<u64, Vec<u8>>;

pub(in crate::presentation::between) fn view<T>(memory: &Memory, tables: &[Table], look: impl FnOnce(&Image<'_>) -> T) -> T {
    let read = |at: u64, into: &mut [u8]| {
        let Some((from, bytes)) = memory.range(..=at).next_back() else { return false };
        let start = (at - from) as usize;
        let Some(part) = bytes.get(start..start + into.len()) else { return false };
        into.copy_from_slice(part);
        true
    };
    let read_all = |parts: &[(u64, usize)], mut into: &mut [u8]| {
        parts.iter().all(|&(at, len)| {
            let (part, rest) = std::mem::take(&mut into).split_at_mut(len);
            into = rest;
            read(at, part)
        })
    };
    look(&Image { tables, blocks: &[], read_tables: &read_all, read_all: &read_all, lends: None })
}

pub(crate) fn followed_among(blocks: &[Block], read_all: &dyn Fn(&[(u64, usize)], &mut [u8]) -> bool) -> Option<Vec<u64>> {
    let (image, seen) = (Image { tables: &[], blocks, read_tables: &|_, _| false, read_all, lends: None }, Seen::default());
    let found = read(&image, given(&image, &seen)).ok()?;
    Some(found.iter().map(|block| block.at).collect())
}

pub(in crate::presentation::between) fn apply(memory: &mut Memory, patches: &[Patch]) {
    for patch in patches {
        let (from, bytes) = memory.range_mut(..=patch.at).next_back().expect("a block that is there");
        let start = (patch.at - from) as usize;
        assert_eq!(bytes[start..start + patch.was.len()], patch.was[..]);
        bytes[start..start + patch.now.len()].copy_from_slice(&patch.now);
    }
}

const LENSES: [[[f32; 4]; 4]; 3] = [
    [[1.25, 0.0, 0.0, 0.0], [0.0, 2.25, 0.0, 0.0], [0.0007, -0.0011, 2e-5, -1.0], [0.0, 0.0, 0.2, 0.0]],
    [[1.25, 0.0, 0.0, 0.0], [0.0, 2.25, 0.0, 0.0], [0.0, 0.0, 0.0, -1.0], [0.0, 0.0, 0.2, 0.0]],
    [[1.25, 0.0, 0.0, 0.0], [0.0, 2.25, 0.0, 0.0], [0.0, 0.0, -1.00002, -1.0], [0.0, 0.0, -0.2, 0.0]],
];
const SUNLIGHT: [Wide; 3] = [[0.8, 0.0, 0.6], [0.36, 0.8, -0.48], [-0.48, 0.6, 0.64]];
const CORNER: Wide = [640.0, -1_280.0, 0.0];

#[derive(Clone, Copy)]
struct Pose {
    turn: Spin,
    place: Wide,
    zoom: f64,
}

fn pose(angle: f64, along: f64) -> Pose {
    let axis = [2.0 / 7.0, 3.0 / 7.0, 6.0 / 7.0];
    let ([x, y, z], w) = (axis.map(|n: f64| n * (0.5 * angle).sin()), (0.5 * angle).cos());
    let part = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    let start: Spin = [[0.6, 0.0, 0.8], [-0.8, 0.0, 0.6], [0.0, -1.0, 0.0]];
    let turn = from_fn(|i| from_fn(|j| (0..3).map(|k| part[i][k] * start[k][j]).sum()));
    Pose { turn, place: from_fn(|n| [652.25, -1_270.5, 31.75][n] + along * [0.48, 0.6, -0.64][n]), zoom: 1.0 }
}

fn write(bytes: &mut [u8], at: usize, values: &[f64]) {
    for (n, value) in values.iter().enumerate() {
        put(bytes, at + 4 * n, &[*value as f32]);
    }
}

fn matrix(bytes: &mut [u8], at: usize, rows: &[[f32; 4]; 4]) {
    for (n, row) in rows.iter().enumerate() {
        put(bytes, at + 16 * n, row);
    }
}

impl Pose {
    fn axis(&self, n: usize) -> Wide {
        from_fn(|i| self.turn[i][n])
    }

    fn seen(&self, v: Wide) -> Wide {
        from_fn(|n| dot(v, self.axis(n)))
    }

    fn lens(&self) -> ([f64; 2], f64) {
        let [across, down] = scales(self.zoom);
        ([across, down], 2.0 * down.recip().atan().to_degrees())
    }

    fn through(&self) -> Spin {
        self.turn.map(|[right, up, back]| [right / self.zoom, up / self.zoom, back])
    }

    fn camera(&self, former: &Pose, lens: &[[f32; 4]; 4]) -> Vec<u8> {
        let mut bytes = vec![0u8; END];
        for n in 0..3 {
            write(&mut bytes, VIEW + 16 * n, &self.turn[n]);
            write(&mut bytes, AXES + 16 * n, &self.axis(n));
            write(&mut bytes, FORMER + 16 * n, &former.turn[n]);
        }
        for at in [VIEW + 60, AXES + 60, MINUS + 12, MOVED + 12] {
            write(&mut bytes, at, &[1.0]);
        }
        write(&mut bytes, MINUS, &self.place.map(|x| -x));
        write(&mut bytes, TILE, &from_fn::<_, 3, _>(|n| self.place[n] - CORNER[n]));
        put(&mut bytes, TILE + 12, &[f32::NAN]);
        write(&mut bytes, MOVED, &former.seen(from_fn(|n| self.place[n] - former.place[n])));
        for (at, by) in [(PROJECTION, self.zoom), (FORMER_PROJECTION, former.zoom)] {
            matrix(&mut bytes, at, lens);
            zoom_in(&mut bytes, at, [by; 2]);
        }
        multiply(&mut bytes, VIEW, PROJECTION, PRODUCT, 0..4);
        multiply(&mut bytes, FORMER, FORMER_PROJECTION, FORMER_PRODUCT, 0..4);
        bytes
    }

    fn product(&self, lens: usize) -> Vec<u8> {
        self.camera(self, &LENSES[lens])[PRODUCT..PRODUCT + 64].to_vec()
    }

    fn sides(&self, world: bool) -> Vec<u8> {
        let mut bytes = vec![0u8; 0x60];
        let inside = [[0.78, 0.0, -0.625], [-0.78, 0.0, -0.625], [0.0, -0.91, -0.41], [0.0, 0.91, -0.41], [0.0, 0.0, -1.0], [0.0, 0.0, 1.0]];
        for (n, (view, apart)) in inside.into_iter().zip([0.0, 0.0, 0.0, 0.0, -0.2, 9_000.0]).enumerate() {
            let zoomed = [self.zoom * view[0], self.zoom * view[1], view[2]];
            let by = turn::length(view) / turn::length(zoomed);
            let normal: Wide = from_fn(|i| by * dot(self.turn[i], zoomed) * (1.0 - 1e-7));
            write(&mut bytes, 16 * n, &normal);
            write(&mut bytes, 16 * n + 12, &[apart - if world { dot(normal, self.place) } else { 0.0 }]);
        }
        bytes
    }

    fn rays(&self) -> Vec<u8> {
        let mut bytes = vec![0u8; 64];
        for (n, [right, up, back]) in self.through().into_iter().enumerate() {
            write(&mut bytes, 16 * n, &[0.8 * right, 0.45 * up, 0.001 * right - back, 0.25 + n as f64]);
        }
        bytes
    }
}

fn directions(eye: &Pose, [across, down]: [f64; 2]) -> Vec<u8> {
    let mut bytes = vec![0x55u8; 0x120];
    write(&mut bytes, 0x00, &eye.lens().0.map(f64::recip));
    for n in 0..3 {
        let [right, up, back] = eye.through()[n];
        write(&mut bytes, 0x10 + 12 * n, &[0.8 * right, 0.45 * up, across * right + down * up - back]);
    }
    bytes
}

struct Scene {
    memory: Memory,
    seen: Seen,
}

const MAIN: u64 = 0x10_0000;

fn scene(now: &Pose, former: &Pose) -> Scene {
    scene_after(now, former, former)
}

fn scene_after(now: &Pose, former: &Pose, last: &Pose) -> Scene {
    let mut scene = Scene { memory: Memory::new(), seen: Seen::default() };
    let mut give = |name: u32, beside: u64, bytes: Vec<u8>| {
        let block = Block { at: MAIN + 0x1000 * scene.memory.len() as u64, len: bytes.len() as u32 };
        scene.memory.insert(block.at, bytes);
        if VIEWS.contains(&name) { &mut scene.seen.views } else { &mut scene.seen.constants }.push((name, block, beside));
    };
    for lens in &LENSES {
        give(BLOCK, MAIN, now.camera(former, lens));
    }
    let mirror = Pose { place: [651.0, -1_269.0, 30.0], ..pose(2.0, 0.0) };
    give(BLOCK, MAIN + 0x3000, mirror.camera(&mirror, &LENSES[0]));
    let mut shadow = pose(1.0, 90.0).camera(&pose(1.0, 90.0), &LENSES[0]);
    matrix(&mut shadow, PROJECTION, &[[0.02, 0.0, 0.0, 0.0], [0.0, 0.02, 0.0, 0.0], [0.0, 0.0, 0.001, 0.0], [0.0, 0.0, 0.5, 1.0]]);
    give(BLOCK, MAIN + 0x4000, shadow);

    let mut sun = vec![0u8; 656];
    for n in 0..3 {
        write(&mut sun, 16 * n, &SUNLIGHT[n]);
    }
    let lit: Wide = from_fn(|n| (0..3).map(|i| (now.place[i] - CORNER[i]) * SUNLIGHT[i][n]).sum());
    for cascade in 0..4 {
        let scale = [0.03, 0.03, 0.002].map(|x| x / f64::from(1 << cascade));
        write(&mut sun, 0x90 + 16 * cascade, &scale);
        write(&mut sun, 0xD0 + 16 * cascade, &from_fn::<_, 3, _>(|n| lit[n] * scale[n] + 0.125));
        let row: Wide = from_fn(|n| 0.0005 * (1.0 + (n + cascade) as f64));
        if cascade < 3 {
            write(&mut sun, 0x210 + 16 * cascade, &row);
            write(&mut sun, 0x21C + 16 * cascade, &[dot(row, now.place) + 0.5]);
        }
    }
    sun[0x250..0x290].copy_from_slice(&now.product(2));
    give(SUN, MAIN, sun.clone());
    give(SUN, 0, sun);

    let ([across, down], opening) = now.lens();
    let inverses = [across, down].map(f64::recip);
    let mut lens = vec![0u8; 560];
    for (n, beside) in [inverses[0], inverses[1], 2.7].into_iter().enumerate() {
        write(&mut lens, 16 * n, &now.axis(n));
        write(&mut lens, 16 * n + 12, &[beside]);
    }
    [0x80, 0xDC].into_iter().for_each(|at| write(&mut lens, at, &[opening]));
    lens[0x1F0..0x230].copy_from_slice(&now.product(1));
    give(LENS, MAIN, lens);

    let place = |len: usize, at: usize, n: usize| {
        let mut bytes = vec![0x11u8; len];
        write(&mut bytes, at, &now.place[..n]);
        bytes
    };
    let mut sprites = place(384, 0x150, 3);
    sprites[0xF0..0x130].copy_from_slice(&now.rays());
    write(&mut sprites, 0x120, &inverses);
    write(&mut sprites, 0x160, &[across, 0.0, down]);
    give(SPRITES, MAIN, sprites);
    give(WATERLINE, MAIN, now.rays());
    let mut one = place(32, 0x00, 3);
    write(&mut one, 0x10, &now.axis(2).map(|x| -x));
    give(86, 0, one);
    give(168, MAIN, place(416, 0xD0, 2));
    give(252, MAIN, place(240, 0x30, 3));
    give(8, 0, place(80, 0x00, 3));
    let mut water = place(256, 0x30, 3);
    write(&mut water, 0x20, &now.place.map(|x| -x));
    write(&mut water, 0xF4, &now.axis(2).map(|x| -x));
    give(196, MAIN, water.clone());
    water[0x20..0x80].copy_from_slice(&now.sides(false));
    give(196, MAIN, water);

    let mut haze = vec![0x22u8; 256];
    write(&mut haze, 0x40, &from_fn::<_, 3, _>(|n| now.place[n] - former.place[n]));
    haze[0x50..0x90].copy_from_slice(&former.product(2));
    write(&mut haze, 0x1C, &[opening]);
    write(&mut haze, 0x90, &inverses);
    give(HAZE, MAIN, haze);

    for (eye, product) in [(now, 0x160), (now, 0x1A0), (&mirror, 0x160)] {
        let camera = eye.camera(if product == 0x1A0 { last } else { eye }, &LENSES[0]);
        let mut cull = vec![0x33u8; 456];
        cull[0x0C..0x8C].copy_from_slice(&camera[..0x80]);
        cull[0x8C..0xCC].copy_from_slice(&camera[product..product + 64]);
        cull[0xCC..0xD8].copy_from_slice(&camera[TILE..TILE + 12]);
        write(&mut cull, 0xDC, &eye.axis(2));
        give(CULL, 0, cull);
    }
    for name in [711, 854] {
        let mut bytes = place(384, 0x60, 3);
        bytes[..0x60].copy_from_slice(&now.sides(true));
        give(name, 0, bytes);
    }
    let from_above = Pose { turn: at(0.0).turn.map(|[right, up, back]| [right, back, -up]), ..at(0.0) };
    for (eye, within) in [(now, [-0.0005, 0.0003]), (now, [0.0001, 0.001]), (&mirror, [0.0; 2]), (&from_above, [0.0; 2])] {
        give(DIRECTIONS, MAIN, directions(eye, within));
    }
    let mut volumes = vec![0x44u8; 3 * VOLUME + 8];
    for (n, volume) in volumes.chunks_exact_mut(VOLUME).enumerate() {
        let apart: Wide = if n == 2 { [5.0, 6.0, 7.0] } else { from_fn(|k| [660.0, -1_250.0, 28.0][k] + 9.0 * n as f64 - now.place[k]) };
        let deep = if n == 2 { 100.0 } else { -dot(apart, now.axis(2)) };
        write(volume, 0x00, &apart);
        for (k, x) in apart.into_iter().enumerate() {
            write(volume, 0x3C + 16 * k, &[if n == 1 { 0.0 } else { x }]);
        }
        write(volume, 0x80, &[deep - 4.0, deep + 4.0]);
    }
    give(VOLUMES, 0, volumes);

    let mut lamps = vec![0u8; 6 * LAMP];
    for (n, lamp) in lamps.chunks_exact_mut(LAMP).enumerate().filter(|(n, _)| *n != 3) {
        let (first, kind): (Wide, u32) = match n {
            0 => ([0.411, -0.521, 0.556], 0x2002_BBF1),
            _ => (from_fn(|k| [655.0, -1_262.0, 36.0][k] + 7.0 * n as f64 - now.place[k]), 0x4021_28B0),
        };
        write(lamp, 0x00, &first);
        lamp[LAMP_KIND..LAMP_KIND + 4].copy_from_slice(&kind.to_le_bytes());
        write(lamp, 0x1F0, &[750.25, 749.375, -12.1875]);
    }
    give(LAMPS, 0, lamps);

    let mut shadows = vec![0u8; 5 * SHADOW + 0x40];
    for (n, shadow) in shadows.chunks_exact_mut(SHADOW).enumerate().filter(|(n, _)| *n != 1) {
        let lamp = [655.0, -1_262.0, 36.0].map(|x| x + 7.0 * n as f64);
        for (at, axis) in [(0x10, [1.7, 0.0, 0.0]), (0x1C, [0.0, 1.7, 0.0]), (SHADOW_DEPTH, [0.0, 0.0, -1.0])] {
            write(shadow, at, &axis);
        }
        write(shadow, SHADOW_FROM, &from_fn::<_, 3, _>(|k| now.place[k] - lamp[k]));
        write(shadow, 0x5C, &[0.0625, 0.0, 0.5]);
    }
    give(SHADOWS, 0, shadows);

    let copy = |len: u32| vec![0x66u8; len as usize];
    let other = |len: u32| vec![0u8; len as usize];
    let moved: Wide = from_fn(|n| now.place[n] - former.place[n]);
    let looks = |bytes: &mut [u8], at: usize| {
        for (n, [right, up, back]) in now.through().into_iter().enumerate() {
            write(bytes, at + 16 * n, &[0.8 * right, 0.45 * up, 0.001 * right - 0.0004 * up - back, 0.8 * right]);
        }
        write(bytes, at + 48, &moved);
    };
    let own = |lens: usize, at: usize| now.camera(former, &LENSES[lens])[at..at + 64].to_vec();
    let (mut reflections, mut diffuse, mut far, mut fog) = (copy(0x340), copy(0x220), copy(0xF0), copy(0xD60));
    looks(&mut reflections, 0x1B0);
    looks(&mut diffuse, 0x150);
    looks(&mut far, 0x00);
    far[0x40..0x80].copy_from_slice(&own(0, PRODUCT));
    fog[0x650..0x690].copy_from_slice(&own(1, FORMER_PRODUCT));
    for at in [0x000, 0xB00] {
        write(&mut fog, at, &now.place);
    }
    let (mut probes, mut decals, mut history) = (copy(0x230), other(0xD0), copy(0xD0));
    probes[0x70..0xB0].copy_from_slice(&own(2, FORMER_PRODUCT));
    for (at, axis) in [(0x40, now.axis(0)), (0x50, now.axis(1)), (0x60, now.axis(2).map(|x| -x))] {
        write(&mut decals, at, &axis);
    }
    for (at, [wide, high]) in [(0x00, [1712.0, 960.0]), (0x10, [2560.0, 1440.0])] {
        write(&mut history, at, &[wide, high, 1.0 / wide, 1.0 / high]);
    }
    write(&mut history, 0x30, &moved);
    for bytes in [reflections, diffuse, other(0x220), far, other(0xF0), fog, probes, decals, history] {
        give(COPIED + bytes.len() as u32, 0, bytes);
    }
    let numbers: [(u32, usize, usize, &[f64]); 9] = [
        (79, 224, 0x30, &inverses),
        (80, 240, 0xC0, &inverses),
        (112, 256, 0x00, &inverses),
        (112, 256, 0x00, &[0.62, 1.1]),
        (135, 112, 0x40, &inverses),
        (226, 160, 0x60, &inverses),
        (230, 48, 0x20, &inverses[1..]),
        (240, 144, 0x2C, &inverses[..1]),
        (274, 1392, 0x00, &inverses),
    ];
    for (name, len, at, seen) in numbers {
        let mut bytes = vec![0x77u8; len];
        write(&mut bytes, at, seen);
        give(name, if name == 80 { 0 } else { MAIN }, bytes);
    }
    for (n, (name, bytes)) in traced::tests::blocks(now.place).into_iter().enumerate() {
        let block = Block { at: 2 * MAIN + MAIN * n as u64, len: 0 };
        scene.memory.insert(block.at, bytes);
        scene.seen.views.push((name, sized(name, block), 0));
    }
    scene
}

impl Scene {
    fn patches(&self, ahead: f32, real: Option<&Camera>) -> Result<(Vec<Patch>, Camera), Why> {
        let mut out = Vec::new();
        let camera = view(&self.memory, &[], |image| patches(image, &self.seen, ahead, real, None, None, &mut out))?;
        Ok((out, camera))
    }

    fn slowing(&self, slows: &mut Slows) -> Result<Camera, Why> {
        view(&self.memory, &[], |image| patches(image, &self.seen, 0.5, None, Some(slows), None, &mut Vec::new()))
    }

    fn goes_to(&self, next: Option<&Next>, slows: Option<&mut Slows>) -> Result<(Vec<Patch>, Camera), Why> {
        let mut out = Vec::new();
        let camera = view(&self.memory, &[], |image| patches(image, &self.seen, 0.5, None, slows, next, &mut out))?;
        Ok((out, camera))
    }

    fn before(&self, drawn: &Camera) -> Result<(Vec<Patch>, Camera), Why> {
        self.group(drawn, None, |_, _| true)
    }

    fn group(&self, drawn: &Camera, own: Option<&Camera>, with: impl Fn(u32, u64) -> bool) -> Result<(Vec<Patch>, Camera), Why> {
        let part = |given: &[Given]| given.iter().copied().filter(|&(name, block, _)| with(name, block.at)).collect();
        let seen = Seen { constants: part(&self.seen.constants), views: part(&self.seen.views), ..Seen::default() };
        let mut out = Vec::new();
        let camera = view(&self.memory, &[], |image| before(image, &seen, drawn, own, &mut out))?;
        Ok((out, camera))
    }

    fn assert_is(&self, other: &Scene) {
        for ((name, block, _), (at, bytes)) in self.seen.constants.iter().chain(&self.seen.views).map(|given| (given, (given.1.at, &self.memory[&given.1.at]))) {
            for from in (0..block.len as usize).step_by(4) {
                let (made, wanted) = (float(bytes, from), float(&other.memory[&at], from));
                let from_afar = matches!(name, 711 | 854) && from < 0x60 && from % 16 == 12;
                let within = if from_afar { 2e-4 } else { 1e-5 } + 3e-7 * wanted.abs();
                let same = made.to_bits() == wanted.to_bits() || (made - wanted).abs() <= within;
                assert!(same, "number {name} at {from:#x}: {made} where {wanted} was wanted");
            }
        }
    }
}

const STEPS: [(f64, f64); 2] = [(0.31, 4.0), (0.4, 7.0)];

fn at(ahead: f64) -> Pose {
    let [(a, x), (b, y)] = STEPS;
    pose(b + ahead * (b - a), y + ahead * (y - x))
}

fn aside(along: f64, by: f64) -> Pose {
    let there = pose(STEPS[1].0, STEPS[1].1 + along);
    Pose { place: from_fn(|n| there.place[n] + by * [0.8, 0.0, 0.6][n]), ..there }
}

#[test]
fn nothing_ahead_changes_the_camera_of_the_depth_alone() {
    let mut made = scene(&at(0.0), &at(-1.0));
    let (out, camera) = made.patches(0.0, None).unwrap();
    assert_eq!(out.len(), 1);
    apply(&mut made.memory, &out);
    made.assert_is(&scene_after(&at(0.0), &at(-1.0), &at(0.0)));
    assert!(scene(&at(0.0), &at(0.0)).patches(0.5, None).unwrap().0.is_empty());
    assert_eq!(camera.shift, [0.0; 3]);
    assert_eq!(camera.blocks, FastSet::from_iter([MAIN, MAIN + 0x1000, MAIN + 0x2000]));
    assert!(close(camera.moved, [1.44, 1.8, -1.92], 1e-5));
}

#[test]
fn every_block_is_the_one_of_the_camera_part_way() {
    for ahead in [-1.0, -0.5, 0.25, 0.5, 1.0] {
        let mut made = scene(&at(0.0), &at(-1.0));
        let (out, camera) = made.patches(ahead as f32, None).unwrap();
        let written = |block: &Block| out.iter().any(|patch| (block.at..block.at + u64::from(block.len)).contains(&patch.at));
        let given = made.seen.constants.iter().chain(&made.seen.views);
        let names: HashSet<u32> = given.filter(|(_, block, _)| written(block)).map(|(name, ..)| *name).collect();
        let copied = [REFLECTIONS, DIFFUSE, FAR_SHADOWS, FOG, PROBES, DECALS];
        let over = traced::crossed(narrow(at(0.0).place), narrow(at(ahead).place));
        assert_eq!(over, (ahead > 0.25).then_some([1, 0]));
        let all = NAMES.iter().chain(VIEWS).copied().chain(copied);
        assert_eq!(names, all.filter(|name| *name != traced::CELLS || over.is_some()).collect());
        apply(&mut made.memory, &out);
        made.assert_is(&scene_after(&at(ahead), &at(-1.0), &at(0.0)));
        assert!(close(camera.moved, [1.44, 1.8, -1.92], 1e-5));
        assert!(close(camera.shift, camera.moved.map(|x| x * ahead as f32), 1e-6));
    }
}

impl Scene {
    fn at(&self, name: u32) -> u64 {
        let given = self.seen.constants.iter().chain(&self.seen.views);
        given.clone().find(|(known, ..)| *known == name).map(|(_, block, _)| block.at).expect("a block of that name")
    }

    fn bytes_of(&mut self, name: u32) -> &mut Vec<u8> {
        let at = self.at(name);
        self.memory.get_mut(&at).expect("its bytes")
    }

    fn half_way(mut self) -> Scene {
        let (out, _) = self.patches(0.5, None).unwrap();
        apply(&mut self.memory, &out);
        self
    }
}

fn shaken(eye: &Pose, by: [f32; 2]) -> Vec<u8> {
    let mut lens = LENSES[1];
    (lens[2][0], lens[2][1]) = (by[0], by[1]);
    eye.camera(eye, &lens)[PRODUCT..PRODUCT + 64].to_vec()
}

#[test]
fn a_lens_turns_with_its_camera_though_no_camera_has_its_product() {
    let (now, then) = (at(0.0), at(0.5));
    for by in [[0.0, 0.0], [7.8e-4, -1.4e-3], [-3.1e-3, 2.8e-3]] {
        let mut made = scene(&now, &at(-1.0));
        made.bytes_of(LENS)[LENS_PRODUCT..].copy_from_slice(&shaken(&now, by));
        let mut made = made.half_way();
        let lens = made.bytes_of(LENS);
        assert!(alike(&lens[LENS_PRODUCT..], &shaken(&then, by), 1e-5), "{by:?}: it looks where the title's camera did");
        assert!(close(row(lens, 0x00), narrow(then.axis(0)), 1e-5));
    }
}

#[test]
fn a_camera_that_stood_still_since_the_image_before_leaves_the_others_theirs() {
    let (now, then) = (at(0.0), at(0.5));
    for last in [false, true] {
        let mut made = scene(&now, &at(-1.0));
        let block = Block { at: 9 * MAIN, len: END as u32 };
        made.memory.insert(block.at, now.camera(&now, &LENSES[1]));
        let to = if last { made.seen.constants.len() } else { 0 };
        made.seen.constants.insert(to, (BLOCK, block, MAIN));
        made.bytes_of(FAR_SHADOWS)[0x40..0x80].copy_from_slice(&now.product(1));
        let mut made = made.half_way();
        for (name, at) in [(LENS, LENS_PRODUCT), (FAR_SHADOWS, 0x40)] {
            assert!(alike(&square(made.bytes_of(name), at), &then.product(1), 1e-5), "number {name}, last: {last}");
        }
    }
}

#[test]
fn the_numbers_of_the_air_as_long_as_the_far_shadows_stay_the_titles() {
    let (now, former) = (at(0.0), at(-1.0));
    let mut made = scene(&now, &former);
    let moved: Wide = from_fn(|n| now.place[n] - former.place[n]);
    let mut air = vec![0u8; 0xF0];
    write(&mut air, 0x00, &[1.0, 1.0, 1.475, 0.3]);
    write(&mut air, 0x20, &[6_330.7, 100.0, 0.0, 0.0]);
    write(&mut air, 0x30, &moved);
    air[0x40..0x80].copy_from_slice(&now.product(0));
    let block = Block { at: 9 * MAIN, len: air.len() as u32 };
    made.memory.insert(block.at, air.clone());
    made.seen.constants.push((FAR_SHADOWS, block, 0));
    let made = made.half_way();
    assert_eq!(made.memory[&block.at], air, "the sky would be made of another air");
    let far = &made.memory[&made.at(FAR_SHADOWS)];
    let wanted = scene_after(&at(0.5), &former, &now);
    assert!(close(row(far, 0x30), row(&wanted.memory[&wanted.at(FAR_SHADOWS)], 0x30), 1e-5), "the far shadows go on");
}

#[test]
fn a_lens_and_directions_worked_out_apart_from_the_camera_turn_with_it() {
    let (now, then) = (at(0.0), at(0.5));
    let mut made = scene(&now, &at(-1.0));
    for (n, at) in [0x00, 0x10, 0x20].into_iter().enumerate() {
        let lens = made.bytes_of(LENS);
        let row: V = row(lens, at);
        put(lens, at, &from_fn::<_, 3, _>(|k| row[k] + [4e-7, -3e-7, 5e-7][(n + k) % 3]));
    }
    let steps = made.bytes_of(DIRECTIONS);
    for (n, off) in [3e-4, -2e-4, 2.5e-4, -3e-4, 2e-4, 1e-4].into_iter().enumerate() {
        let at = 0x10 + CLOSE_ROW * (n % 3) + 4 * (n / 3);
        let step = float(steps, at);
        put(steps, at, &[step + [0.8, 0.45][n / 3] * off]);
    }
    assert!(!looks(steps, 0x10, CLOSE_ROW, &now.turn.map(narrow)));
    let (mut made, wanted) = (made.half_way(), scene(&then, &at(-1.0)));
    for (n, at) in [0x00, 0x10, 0x20].into_iter().enumerate() {
        assert!(close(row(made.bytes_of(LENS), at), narrow(then.axis(n)), 1e-5), "row {n} of the lens");
    }
    let steps = made.bytes_of(DIRECTIONS);
    let there = &wanted.memory[&wanted.at(DIRECTIONS)];
    assert!((0x10..0x34).step_by(4).all(|at| (float(steps, at) - float(there, at)).abs() < 1e-3), "the directions stayed behind");
}

#[test]
fn a_lens_that_looks_another_way_than_its_own_rows_is_counted_and_the_image_goes() {
    let (elsewhere, then) = (pose(2.0, 0.0), at(0.5));
    let mut made = scene(&at(0.0), &at(-1.0));
    made.bytes_of(LENS)[LENS_PRODUCT..].copy_from_slice(&elsewhere.product(0));
    let before = ASTRAY.load(Relaxed);
    let mut made = made.half_way();
    assert!(ASTRAY.load(Relaxed) > before, "nobody would hear of it");
    let lens = made.bytes_of(LENS);
    assert_eq!(lens[LENS_PRODUCT..], elsewhere.product(0)[..], "a product that is not the camera's stays as it was");
    assert!(close(row(lens, 0x00), narrow(then.axis(0)), 1e-5));
}

#[test]
fn a_lens_without_a_product_or_of_another_camera_stays_as_it_was() {
    let mut made = scene(&at(0.0), &at(-1.0));
    made.bytes_of(LENS)[LENS_PRODUCT..].fill(0);
    let mut made = made.half_way();
    assert!(made.bytes_of(LENS)[LENS_PRODUCT..].iter().all(|&byte| byte == 0));
    let (mut made, mirror) = (scene(&at(0.0), &at(-1.0)), pose(2.0, 0.0));
    for n in 0..3 {
        write(made.bytes_of(LENS), 16 * n, &mirror.axis(n));
    }
    made.bytes_of(LENS)[LENS_PRODUCT..].copy_from_slice(&mirror.product(0));
    let was = made.bytes_of(LENS).clone();
    assert_eq!(made.half_way().bytes_of(LENS)[..], was[..], "another camera's lens is its own affair");
}

#[test]
fn what_the_depth_of_the_game_hides_is_looked_for_where_the_game_drew_it() {
    let turning = |steps: f64| pose(9.0_f64.to_radians() * steps, 0.8 * steps);
    let (now, former) = (turning(0.0), turning(-1.0));
    let point: Wide = from_fn(|n| 0.3 * now.axis(0)[n] + 0.2 * now.axis(1)[n] - 2.5 * now.axis(2)[n]);
    let seen = |through: &[u8], point: Wide| -> Wide {
        let cell = |n: usize, k: usize| f64::from(float(through, 16 * n + 4 * k));
        let along = |k: usize| cell(3, k) + (0..3).map(|n| point[n] * cell(n, k)).sum::<f64>();
        from_fn(|k| along(k) / along(3))
    };
    let through = |made: &Scene| {
        let (_, block, _) = made.seen.views.iter().filter(|(name, ..)| *name == CULL).nth(1).expect("what is hidden");
        square(&made.memory[&block.at], 0x8C)
    };
    let apart = |a: Wide, b: Wide| turn::length(from_fn(|n| a[n] - b[n]));
    let drawn = seen(&now.product(0), point);
    let mut made = scene(&now, &former);
    assert!(apart(seen(&through(&made), point), drawn) > 0.05);
    let given = std::mem::take(&mut made.memory);
    for ahead in [0.0, 0.25, 0.5, 1.0] {
        made.memory.clone_from(&given);
        let (out, camera) = made.patches(ahead, None).unwrap();
        apply(&mut made.memory, &out);
        let looked_for = seen(&through(&made), from_fn(|n| point[n] - f64::from(camera.shift[n])));
        assert!(apart(looked_for, drawn) < 1e-5, "{ahead}: {looked_for:?} where {drawn:?} was drawn");
    }
}

#[test]
fn an_arm_that_goes_away_is_culled_where_the_middle_draws_it() {
    let turning = |steps: f64| pose(9.4_f64.to_radians() * steps, 0.5 * steps);
    let (now, former) = (turning(0.0), turning(-1.0));
    let arm: Wide = from_fn(|n| 0.3 * now.axis(0)[n] - 0.1 * now.axis(1)[n] - 3.0 * now.axis(2)[n]);
    let through = |matrix: &[u8], point: Wide| -> Wide {
        let cell = |n: usize, k: usize| f64::from(float(matrix, 16 * n + 4 * k));
        let along = |k: usize| cell(3, k) + (0..3).map(|n| point[n] * cell(n, k)).sum::<f64>();
        from_fn(|k| along(k) / along(3))
    };
    let apart = |a: Wide, b: Wide| turn::length(from_fn(|n| a[n] - b[n]));
    let mut made = scene(&now, &former);
    let given = std::mem::take(&mut made.memory);
    let culls: Vec<u64> = made.seen.views.iter().filter(|(name, ..)| *name == CULL).map(|(_, block, _)| block.at).collect();
    let mut missed = Vec::new();
    for heap in [0..0, 0..u64::MAX] {
        made.seen.lies_in(heap.clone());
        for ahead in [0.25, 0.5, 1.0] {
            made.memory.clone_from(&given);
            let (out, camera) = made.patches(ahead, None).unwrap();
            apply(&mut made.memory, &out);
            let from_there: Wide = from_fn(|n| arm[n] - f64::from(camera.shift[n]));
            let drawn = through(&square(&made.memory[&MAIN], PRODUCT), from_there);
            let [present, before] = [culls[0], culls[1]].map(|at| &made.memory[&at]);
            let seen = |cull: &[u8]| {
                let mut both = [0u8; 192];
                both[..128].copy_from_slice(&cull[CULL_VIEW..CULL_PRODUCT]);
                multiply(&mut both, 0, 64, 128, 0..4);
                through(&square(&both, 128), arm)
            };
            let off = [seen(present), through(&square(present, CULL_PRODUCT), arm), seen(before)].map(|there| apart(there, drawn));
            if heap.is_empty() {
                missed.push(off[0]);
                continue;
            }
            assert!(off.into_iter().all(|off| off < 1e-5), "{ahead}: {off:?} away from where it is drawn");
            let of_the_depth = through(&square(before, CULL_PRODUCT), arm);
            assert!(apart(of_the_depth, through(&now.product(0), arm)) < 1e-5, "the depth of the game is looked at from its camera");
            let was = &given[&culls[0]];
            assert!(row::<3>(present, CULL_TILE) == row::<3>(was, CULL_TILE), "what lies in a tile is counted from the same place");
            let eye: V = from_fn(|n| float(present, CULL_EYE + 4 * n) - float(was, CULL_EYE + 4 * n));
            assert!(close(eye, camera.shift, 1e-6));
        }
    }
    assert!(missed.iter().all(|&off| off > 0.02), "{missed:?}: it was looked for beside itself");
}

#[test]
fn a_lamp_and_its_shadow_are_written_at_their_place_alone_and_the_sun_nowhere() {
    let made = scene(&at(0.0), &at(-1.0));
    let (out, _) = made.patches(0.5, None).unwrap();
    let written = |of: u32| -> Vec<(u64, usize)> {
        let (_, table, _) = *made.seen.views.iter().find(|(name, ..)| *name == of).expect("a table");
        let within = |patch: &Patch| Some((patch.at.checked_sub(table.at)?, patch.now.len())).filter(|(from, _)| *from < table.len.into());
        out.iter().filter_map(within).collect()
    };
    assert_eq!(written(LAMPS), [(0x200, 12), (0x400, 12), (0x800, 12), (0xA00, 12)]);
    assert_eq!(written(SHADOWS), [0, 2, 3, 4].map(|n| (0x88 * n + 0x34, 12)));

    let sized = |name: u32, len: u32| sized(name, Block { at: MAIN, len }).len;
    assert_eq!([sized(LAMPS, 0), sized(LAMPS, 0x1_F000), sized(711, 0)], [0x3_0000, 0x1_F000, 0]);
    assert_eq!([sized(SHADOWS, 0), sized(SHADOWS, 0x880)], [0x3740, 0x880]);
    let whole = Some(0..0x3_0000);
    assert_eq!([0, 0x1FF, 0x47F, 0x3_0000, 0x5_0000].map(|len| span(LAMPS, len)), [None, None, Some(0..0x400), whole.clone(), whole]);
    assert_eq!([0x87, 0x3740, 0x3780].map(|len| span(SHADOWS, len)), [None, Some(0..0x3740), Some(0..0x3740)]);
    let rays = [(traced::DOORS, 0x5DC0), (traced::LAMPS, 0x2_E000), (traced::CELLS, 0x4_1EB0)];
    for (name, whole) in rays {
        assert_eq!([sized(name, 0), sized(name, 0x40)], [whole, 0x40]);
        assert_eq!([whole - 1, whole, whole + 0x40].map(|len| span(name, len)), [None, Some(0..whole as usize), Some(0..whole as usize)]);
    }
    assert_eq!(written(traced::DOORS), [(0x00, 12), (0x14, 12)]);
    assert_eq!(written(traced::LAMPS), [0, 1, 2, 3, 4].map(|n| (0x5C * n, 12)));
    assert!(written(traced::CELLS).iter().all(|&(at, len)| at % 0x14 + len as u64 <= 0x14));
}

#[test]
fn the_places_written_alone_are_the_very_ones_of_whole_blocks() {
    let through = |next: f64| next_through(1.0, next, &pose(0.49, 8.0));
    let made = scene(&at(0.0), &pose(0.31, 6.0));
    let mut places = Vec::new();
    for next in [None, Some(through(1.0)), Some(through(1.03))] {
        let [whole, alone] = [false, true].map(|on| nothing_twice_for_test(on, || made.goes_to(next.as_ref(), None).unwrap()));
        assert!(whole.0 == alone.0, "{next:?}");
        places.push(whole.0.len());
        let [whole, alone] = [(false, whole.1), (true, alone.1)].map(|(on, drawn)| {
            nothing_twice_for_test(on, || {
                let mut after = scene(&pose(0.49, 8.0), &at(0.0));
                let (told, own) = after.before(&drawn).unwrap();
                apply(&mut after.memory, &told);
                (after.patches(0.5, Some(&own)).unwrap().0, told)
            })
        });
        assert!(whole == alone, "{next:?}");
        places.push(whole.0.len());
    }
    assert!(places.iter().all(|&places| places > 40), "{places:?}");
}

#[test]
fn what_the_title_copies_to_the_card_is_known_by_its_length() {
    let made = scene(&at(0.0), &at(-1.0));
    let (copies, others): (Vec<Given>, Vec<Given>) = made.seen.constants.iter().partition(|(name, ..)| *name > COPIED);
    let blocks: Vec<Block> = copies.iter().map(|&(_, block, _)| block).chain([Block { at: MAIN, len: 0x7E30 }]).collect();
    let seen = Seen { constants: others, views: made.seen.views.clone(), ..Seen::default() };
    let mut out = Vec::new();
    view(&made.memory, &[], |image| patches(&Image { blocks: &blocks, ..*image }, &seen, 0.5, None, None, None, &mut out)).unwrap();
    let (wanted, _) = made.patches(0.5, None).unwrap();
    let sorted = |mut all: Vec<Patch>| {
        all.sort_by_key(|patch| patch.at);
        all
    };
    assert_eq!(sorted(out), sorted(wanted));
    for (len, followed) in [(0x340, true), (0xD60, true), (0xD0, true), (0x1E0, false), (0x120, false), (1 << 40, false)] {
        assert_eq!(is_followed(len), followed, "{len:#x}");
    }
}

#[test]
fn the_blur_of_the_middle_is_as_long_as_the_way_from_the_picture_before() {
    let blurred = |now: f64, former: f64| {
        let mut scene = scene(&at(now), &at(former));
        let (mut bytes, block) = (vec![0x11u8; 0x100], Block { at: MAIN - 0x1000, len: 0x100 });
        put(&mut bytes, blur::LENGTH, &[1.5]);
        scene.memory.insert(block.at, bytes);
        scene.seen.constants.push((blur::BLOCK, block, 0));
        scene
    };
    let length = |scene: &Scene| float(&scene.memory[&(MAIN - 0x1000)], blur::LENGTH);
    for moves in [1.0, 0.0] {
        let (mut title, mut after) = (blurred(0.0, -moves), blurred(moves, 0.0));
        let (out, mut drawn) = view(&title.memory, &[], |image| between::patches(image, &title.seen, 0.5, (None, None), None, None, Some(1.0))).unwrap();
        apply(&mut title.memory, &out);
        assert_eq!(length(&title), 0.5, "its movement is the one of a step and a half");
        let mut own = None;
        let told = view(&after.memory, &[], |image| between::before(image, &after.seen, &mut drawn, &mut own)).unwrap();
        apply(&mut after.memory, &told);
        assert_eq!(length(&after), 1.5, "the title's own image keeps its blur");
        let (out, _) = view(&after.memory, &[], |image| between::patches(image, &after.seen, 0.5, (own.as_ref(), None), None, None, Some(0.5))).unwrap();
        apply(&mut after.memory, &out);
        assert_eq!(length(&after), 0.75, "its movement is the one of a whole step");
        let (none, _) = view(&title.memory, &[], |image| between::patches(image, &title.seen, 0.0, (None, None), None, None, Some(1.0))).unwrap();
        assert!(none.is_empty());
    }
}

#[test]
fn a_whole_step_back_has_the_very_bits_of_the_former_turn() {
    let mut made = scene(&at(0.0), &at(-1.0));
    let (out, _) = made.patches(-1.0, None).unwrap();
    let former = made.memory[&MAIN][FORMER..FORMER + 48].to_vec();
    apply(&mut made.memory, &out);
    assert_eq!(made.memory[&MAIN][VIEW..VIEW + 48], former);
    assert_eq!(made.memory[&MAIN][FORMER..FORMER + 48], former);
}

#[test]
fn half_a_step_is_half_the_way_and_half_the_angle() {
    let (_, camera) = scene(&at(0.0), &at(-1.0)).patches(0.5, None).unwrap();
    assert!((turn::angle(&camera.former, &camera.from) - 0.09).abs() < 1e-6);
    assert!((turn::angle(&camera.from, &camera.now) - 0.045).abs() < 1e-6);
    assert!((turn::angle(&camera.former, &camera.now) - 0.135).abs() < 1e-6);
    assert!((turn::length(wide(camera.shift)) - 1.5).abs() < 1e-5);
}

#[test]
fn the_step_of_the_middle_is_told_as_it_was_drawn() {
    let (_, camera) = scene(&at(0.0), &at(-1.0)).patches(0.5, None).unwrap();
    let (step, there) = (camera.step(), at(0.5));
    for n in 0..3 {
        let axis = turn::spun(&step.turned, at(0.0).axis(n));
        assert!(turn::length(from_fn(|i| axis[i] - there.axis(n)[i])) < 1e-6, "{axis:?} {:?}", there.axis(n));
    }
    assert!(turn::length(from_fn(|n| at(0.0).place[n] + step.by[n] - there.place[n])) < 1e-4, "{:?}", step.by);
}

#[test]
fn a_straight_move_keeps_the_bits_of_the_turn() {
    let (now, former) = (pose(0.4, 7.0), pose(0.4, 4.0));
    let mut made = scene(&now, &former);
    let (out, _) = made.patches(0.5, None).unwrap();
    let touched = |n: u64| out.iter().any(|patch| (MAIN + 0x1000 * n..MAIN + 0x1000 * (n + 1)).contains(&patch.at));
    assert!(out.iter().any(|patch| patch.at == MAIN + MINUS as u64));
    assert!(touched(8) && touched(20) && ![3, 4, 7, 9, 15].into_iter().any(touched));
    apply(&mut made.memory, &out);
    made.assert_is(&scene_after(&pose(0.4, 8.5), &former, &now));
}

#[test]
fn the_place_is_the_one_an_object_counts_from() {
    let given = scene(&at(0.0), &at(-1.0));
    let (out, camera) = given.patches(0.5, None).unwrap();
    let was: V = row(&given.memory[&MAIN], MINUS);
    let mut made = given.memory.clone();
    apply(&mut made, &out);
    assert_eq!(row::<3>(&made[&MAIN], MINUS), from_fn(|n| was[n] - camera.shift[n]));
}

#[test]
fn a_jump_a_flick_or_a_zoom_gives_no_second_image() {
    let cut = |now: &Pose, former: &Pose| matches!(scene(now, former).patches(0.5, None), Err(Why::Cut));
    assert!(!cut(&pose(0.4, 7.0), &pose(0.06, -2.9)));
    assert!(cut(&pose(0.4, 7.0), &pose(0.4, -3.1)));
    assert!(cut(&pose(0.4, 7.0), &pose(-0.4, 7.0)));
    let mut zoomed = scene(&at(0.0), &at(-1.0));
    let mut camera = at(0.0).camera(&at(-1.0), &LENSES[0]);
    let mut wider = LENSES[0];
    (wider[0][0], wider[1][1]) = (1.1, 1.98);
    matrix(&mut camera, FORMER_PROJECTION, &wider);
    multiply(&mut camera, FORMER, FORMER_PROJECTION, FORMER_PRODUCT, 0..4);
    zoomed.memory.insert(MAIN, camera);
    assert!(matches!(zoomed.patches(0.5, None), Err(Why::Cut)));
}

#[test]
fn the_middle_of_a_longer_step_is_further_on() {
    let next = scene(&at(1.5), &at(0.0));
    let drawn = |ahead: f32| scene(&at(0.0), &at(-1.0)).patches(ahead, None).unwrap().1;
    let off = |drawn: &Camera| next.before(drawn).unwrap().1.off(drawn).unwrap();
    let ([told, half], [as_half, _]) = (off(&drawn(0.75)), off(&drawn(0.5)));
    assert!(told.metres < 1e-5 && told.degrees < 1e-4, "{told:?}");
    assert!((half.metres - 0.75).abs() < 1e-5 && (half.degrees - 0.0225_f64.to_degrees()).abs() < 1e-4, "{half:?}");
    assert!((half.metres - as_half.metres).abs() < 1e-6 && (half.degrees - as_half.degrees).abs() < 1e-6);
    let still = scene(&at(0.0), &at(0.0)).patches(0.5, None).unwrap().1;
    assert_eq!(scene(&at(0.0), &at(0.0)).before(&still).unwrap().1.off(&still), None);
}

#[test]
fn a_camera_that_slows_down_goes_on_by_what_is_left_of_its_step() {
    let mut slows = Slows::NONE;
    let mut step = |from: f64, to: f64| scene(&pose(to, 7.0), &pose(from, 4.0)).slowing(&mut slows);
    let near = |camera: &Camera, ahead: f32| {
        let turned = turn::angle(&camera.from, &camera.now) / turn::angle(&camera.former, &camera.from);
        let gone = turn::length(wide(camera.shift)) / turn::length(wide(camera.moved));
        [f64::from(camera.ahead), turned, gone].into_iter().all(|part| (part - f64::from(ahead)).abs() < 1e-4)
    };
    assert!(near(&step(0.2, 0.3).unwrap(), 0.5));
    assert!(near(&step(0.3, 0.375).unwrap(), 1.0 / 3.0));
    assert!(near(&step(0.375, 0.435).unwrap(), 0.375));
    assert!(matches!(step(0.435, 0.46), Err(Why::Stops)));
    assert!(step(0.46, 0.46).unwrap().ahead == 0.5);
    assert!(near(&step(0.46, 0.5).unwrap(), 0.5));
}

fn stance(pose: &Pose) -> Stance {
    Stance { turn: pose.turn.map(narrow), place: narrow(pose.place) }
}

fn is_half_way(next: &Next, slows: Option<&mut Slows>, middle: &Pose) -> bool {
    is_half_way_from(&pose(0.31, 6.0), next, slows, middle)
}

fn is_half_way_from(former: &Pose, next: &Next, slows: Option<&mut Slows>, middle: &Pose) -> bool {
    let mut made = scene(&at(0.0), former);
    let (out, camera) = made.goes_to(Some(next), slows).unwrap();
    assert_eq!((camera.goes, camera.ahead), (Goes::ToTheNext, 0.5));
    let place = from_fn(|n| at(0.0).place[n] + f64::from(camera.shift[n]));
    assert!(turn::length(from_fn(|n| place[n] - middle.place[n])) < 2e-4, "{place:?} {:?}", middle.place);
    let seen = camera.stance();
    let apart = turn::length(from_fn(|n| f64::from(seen.place[n]) - middle.place[n]));
    assert!(apart < 2e-3 && turn::angle(&seen.turn, &middle.turn.map(narrow)) < 1e-3, "{seen:?}");
    apply(&mut made.memory, &out);
    made.assert_is(&scene_after(&Pose { place, ..*middle }, former, &at(0.0)));
    out.iter().any(|patch| (MAIN..MAIN + 0x1000).contains(&patch.at))
}

const ARMS: [Wide; 2] = [[0.0; 3], [0.4, -0.05, 2.7]];

fn by_the_hand(pose: &Pose, by_hand: [f64; 2], arm: Wide) -> Pose {
    let turn = stance(pose).turned(by_hand, arm).turn;
    let swung = turn::swing(arm, &pose.turn.map(narrow), &turn);
    Pose { turn: turn.map(wide), place: from_fn(|n| pose.place[n] + swung[n]), ..*pose }
}

fn stood(made: &mut Scene, by_hand: ([f64; 2], Wide), known: Option<Standing>, part: impl Fn(usize) -> bool) -> Result<Standing, Why> {
    let written = made.memory.clone();
    stood_as_written(made, &written, by_hand, known, part)
}

fn stood_as_written(
    made: &mut Scene, written: &Memory, (by_hand, arm): ([f64; 2], Wide), known: Option<Standing>, part: impl Fn(usize) -> bool,
) -> Result<Standing, Why> {
    let here = stance(&at(0.0));
    let next = Next { drawn: here, next: here, scales: None, by_hand: ByHand { half_way: by_hand, arm, ..ByHand::NONE }, lasts: 1.0 };
    let given = |given: &[Given]| given.iter().copied().enumerate().filter(|(n, _)| part(*n)).map(|(_, given)| given).collect();
    let seen = Seen { constants: given(&made.seen.constants), views: given(&made.seen.views), ..Seen::default() };
    let mut out = Vec::new();
    let standing = view(written, &[], |image| stands(image, &seen, known, None, &next, &mut out))?;
    let mut laid = written.clone();
    apply(&mut laid, &out);
    made.memory.extend(laid.into_iter().filter(|(at, bytes)| *bytes != written[at]));
    Ok(standing)
}

#[test]
fn the_title_s_own_image_is_the_one_of_a_camera_turned_by_the_hand() {
    for (by_hand, arm) in [[0.03, 0.0], [-0.02, 0.015], [0.0, -0.05]].into_iter().flat_map(|by_hand| ARMS.map(|arm| (by_hand, arm))) {
        let turned = by_the_hand(&at(0.0), by_hand, arm);
        let mut made = scene(&at(0.0), &at(-1.0));
        let standing = stood(&mut made, (by_hand, arm), None, |_| true).unwrap();
        let gone = turn::length(wide(standing.camera.shift));
        assert!(standing.camera.ahead == 0.0 && (gone > 0.05) == (arm != ARMS[0]) && gone < 0.15, "{by_hand:?} {arm:?}: {gone}");
        assert!(turn::angle(&standing.camera.stance().turn, &turned.turn.map(narrow)) < 1e-3);
        made.assert_is(&scene(&turned, &at(-1.0)));
        assert_eq!(standing.camera.half_the_way().map(|n| n.abs() < 1e-6), [true; 3], "it is not on its way anywhere");
    }
}

#[test]
fn whoever_reads_the_title_s_camera_is_told_the_turn_the_hand_added() {
    for (by_hand, arm) in [[0.03, 0.0], [-0.02, 0.015], [0.0, -0.05]].into_iter().flat_map(|by_hand| ARMS.map(|arm| (by_hand, arm))) {
        let (title, turned) = (at(0.0), by_the_hand(&at(0.0), by_hand, arm));
        let step = stood(&mut scene(&title, &at(-1.0)), (by_hand, arm), None, |_| true).unwrap().camera.step();
        let off = turn::length(from_fn(|n| title.place[n] + step.by[n] - turned.place[n]));
        assert!(off < 1e-6 && step.zoom == [1.0; 2], "{off}");
        for n in 0..3 {
            let there: [f64; 3] = step.turned.map(|row| (0..3).map(|k| row[k] * title.axis(n)[k]).sum());
            assert!((0..3).all(|k| (there[k] - turned.axis(n)[k]).abs() < 1e-6), "{by_hand:?}, axis {n}: {there:?}");
        }
    }
}

#[test]
fn what_the_title_sends_later_is_turned_as_what_it_sent_first() {
    for arm in ARMS {
        let by_hand = [0.03, -0.01];
        let mut made = scene(&at(0.0), &at(-1.0));
        let first = stood(&mut made, (by_hand, arm), None, |n| n < 4).unwrap();
        let (shift, swung) = (first.camera.shift, first.camera.swung);
        let standing = stood(&mut made, (by_hand, arm), Some(first), |n| n >= 4).unwrap();
        made.assert_is(&scene(&by_the_hand(&at(0.0), by_hand, arm), &at(-1.0)));
        assert!(standing.camera.blocks.contains(&MAIN));
        assert_eq!((standing.camera.shift, standing.camera.swung), (shift, swung));
    }
}

#[test]
fn what_the_title_sends_again_is_not_turned_twice() {
    for arm in ARMS {
        let by_hand = ([0.03, -0.01], arm);
        let mut made = scene(&at(0.0), &at(-1.0));
        let written = made.memory.clone();
        let mut known = None;
        let turned = scene(&by_the_hand(&at(0.0), by_hand.0, arm), &at(-1.0));
        for sent in 0..4 {
            known = Some(stood_as_written(&mut made, &written, by_hand, known, |n| sent != 1 || n % 2 == 1).unwrap());
            made.assert_is(&turned);
        }
    }
}

#[test]
fn the_middle_leaves_from_the_image_the_hand_turned() {
    for arm in ARMS {
        let (here, first, by_hand) = (stance(&at(0.0)), [0.03, -0.01], [0.02, 0.01]);
        let next = Next {
            drawn: here,
            next: stance(&pose(0.49, 8.0)),
            scales: None,
            by_hand: ByHand { drawn: first, half_way: by_hand, arm, ..ByHand::NONE },
            lasts: 1.0,
        };
        let former = pose(0.31, 6.0);
        let mut made = scene(&at(0.0), &former);
        let (out, camera) = made.goes_to(Some(&next), None).unwrap();
        apply(&mut made.memory, &out);
        let place = from_fn(|n| at(0.0).place[n] + f64::from(camera.shift[n]));
        let (turned, drawn) = (by_the_hand(&pose(0.445, 7.5), by_hand, arm), by_the_hand(&at(0.0), first, arm));
        assert!(turn::length(from_fn(|n| place[n] - turned.place[n])) < 1e-3, "{place:?} {:?}", turned.place);
        made.assert_is(&scene_after(&Pose { place, ..turned }, &former, &drawn));
        let sight = camera.step().sight.expect("a lens");
        assert!((0..3).all(|n| (0..3).all(|k| (sight.axes[n][k] - drawn.axis(n)[k]).abs() < 1e-6)), "{:?}", sight.axes);
        let since = drawn.seen(from_fn(|n| place[n] - drawn.place[n]));
        assert!(turn::length(from_fn(|n| sight.to_title.moved[n] - since[n])) < 1e-5, "{:?} {since:?}", sight.to_title.moved);
        assert_eq!(camera.before_the_hand().now, turn::turned_by(&here.turn, &next.next.turn, 0.5, &camera.from));
        let half_the_way = turn::length(from_fn(|n| at(0.0).place[n] + camera.half_the_way()[n] - pose(0.445, 7.5).place[n]));
        assert!(half_the_way < 1e-3, "what moves goes half the way whatever the hand does: {half_the_way}");
    }
}

#[test]
fn an_eye_that_stays_is_where_the_last_image_was_seen_from() {
    let hands = [([0.03, -0.01], [0.05, 0.01]), ([0.0; 2], [0.05, 0.0]), ([0.03, 0.0], [0.0; 2])];
    for (arm, (first, by_hand)) in ARMS.into_iter().flat_map(|arm| hands.map(|hand| (arm, hand))) {
        let here = stance(&at(0.0));
        let next = Next {
            drawn: here,
            next: Stance { place: here.place, ..stance(&pose(0.49, 8.0)) },
            scales: None,
            by_hand: ByHand { drawn: first, half_way: by_hand, arm, stays: true, ..ByHand::NONE },
            lasts: 1.0,
        };
        let made = scene(&at(0.0), &pose(0.31, 6.0));
        let (_, camera) = made.goes_to(Some(&next), None).unwrap();
        assert_eq!(camera.goes, Goes::ToTheNext);
        let drawn = by_the_hand(&at(0.0), first, arm);
        let place: Wide = from_fn(|n| at(0.0).place[n] + f64::from(camera.shift[n]));
        assert!(turn::length(from_fn(|n| place[n] - drawn.place[n])) < 1e-5, "{place:?} {:?}", drawn.place);
        assert!(turn::length(camera.half_the_way()) < 1e-5 && camera.nears == 0.0);
        let half = turn::turned_by(&here.turn, &next.next.turn, 0.5, &camera.from);
        assert!(turn::angle(&camera.now, &turn::turned_by_hand(&half, by_hand)) < 1e-6, "it still looks where the hand looks");
        let leapt = Camera { lurches: true, moved: [3.0, 0.0, 0.0], ..camera };
        assert!(leapt.way_to(&next).is_some());
        assert!(leapt.way_to(&Next { by_hand: ByHand::NONE, ..next }).is_none());
        let too_far = Next { next: Stance { place: here.place, ..stance(&pose(2.0, 8.0)) }, ..next };
        let (_, camera) = scene(&at(0.0), &pose(0.31, 6.0)).goes_to(Some(&too_far), None).unwrap();
        assert_eq!((camera.goes, camera.shift), (Goes::AsItWent, [0.0; 3]), "it does not go on by itself either");
    }
}

fn scales(zoom: f64) -> [f64; 2] {
    [1.25 * zoom, 2.25 * zoom]
}

fn next_through(drawn: f64, next: f64, pose: &Pose) -> Next {
    Next { drawn: stance(&at(0.0)), next: stance(pose), scales: Some([drawn, next].map(scales)), by_hand: ByHand::NONE, lasts: 1.0 }
}

#[test]
fn the_middle_is_seen_through_a_lens_half_way_to_the_title_s_next_one() {
    for (before, next) in [(1.0, 0.98), (1.0, 1.03), (1.02, 0.96), (0.97, 1.0)] {
        let former = Pose { zoom: before, ..pose(0.31, 6.0) };
        let half_way = |middle: Pose| Pose { zoom: 0.5 + 0.5 * next, ..middle };
        let turns = next_through(1.0, next, &pose(0.49, 8.0));
        assert!(is_half_way_from(&former, &turns, None, &half_way(pose(0.445, 7.5))), "{before} {next}");
        let stands = next_through(1.0, next, &at(0.0));
        assert_eq!(is_half_way_from(&former, &stands, None, &half_way(at(0.0))), next != 1.0, "{before} {next}");
    }
}

#[test]
fn a_lens_that_is_not_the_one_drawn_through_or_that_leaps_goes_as_it_went() {
    let former = Pose { zoom: 0.98, ..pose(0.31, 6.0) };
    let as_it_went = Pose { zoom: 1.01, ..pose(0.445, 7.5) };
    let as_it_stood = Pose { zoom: 1.0, ..as_it_went };
    let other = next_through(1.01, 1.03, &pose(0.49, 8.0));
    let unknown = Next { scales: None, ..other };
    let leaps = next_through(1.0, 1.2, &pose(0.49, 8.0));
    for (next, middle) in [(other, as_it_went), (unknown, as_it_went), (leaps, as_it_stood)] {
        assert!(is_half_way_from(&former, &next, None, &middle), "{next:?}");
    }
}

#[test]
fn the_image_after_starts_from_the_lens_that_was_drawn_through() {
    let through = |zoom: f64, pose: Pose| Pose { zoom, ..pose };
    let title = scene(&at(0.0), &at(-1.0));
    let (_, drawn) = title.goes_to(Some(&next_through(1.0, 0.96, &pose(0.49, 10.0))), None).unwrap();
    let place = from_fn(|n| at(0.0).place[n] + f64::from(drawn.shift[n]));
    let (now, middle) = (through(0.96, pose(0.49, 10.0)), Pose { place, ..through(0.98, pose(0.445, 8.5)) });
    let mut next = scene(&now, &at(0.0));
    let (out, real) = next.before(&drawn).unwrap();
    apply(&mut next.memory, &out);
    next.assert_is(&scene(&now, &middle));
    assert_eq!(real.lenses.map(|lens| lens.scale[0] as f32), [1.2, 1.25]);

    let (out, camera) = next.patches(0.5, Some(&real)).unwrap();
    let title = next.memory[&MAIN].clone();
    apply(&mut next.memory, &out);
    next.assert_is(&scene_after(&through(0.94, pose(0.535, 11.5)), &middle, &now));
    let off = apart_from_the_titles_matrices(&camera, [title, next.memory[&MAIN].clone()]);
    assert!(off < 1e-5, "{off}");
}

#[test]
fn the_middle_is_half_way_to_the_camera_the_title_chose_next() {
    let next = |angle: f64, along: f64| next_through(1.0, 1.0, &pose(angle, along));
    for (angle, along) in [(0.49, 8.0), (0.4, 9.0), (0.7, 7.0), (0.3, 6.95), (0.41, 7.25)] {
        assert!(is_half_way(&next(angle, along), None, &pose(0.5 * (0.4 + angle), 0.5 * (7.0 + along))));
    }
    assert!(!is_half_way(&next(0.4, 7.0), None, &at(0.0)), "a camera that stops is where it was drawn");
    assert!(is_half_way_from(&pose(0.31, 1.0), &next(0.4, 7.2), None, &pose(0.4, 7.1)), "even at once");
    let turn = |angle: f64| pose(angle, 0.0).turn.map(narrow);
    let mut slows = Slows::NONE;
    slows.part(&turn(0.06), &turn(0.31));
    assert!(matches!(scene(&at(0.0), &at(-1.0)).goes_to(None, Some(&mut slows.clone())), Err(Why::Stops)));
    assert!(is_half_way(&next(0.42, 7.5), Some(&mut slows), &pose(0.41, 7.25)), "nothing is left to guess");
}

#[test]
fn a_camera_that_whirls_round_is_shown_only_on_its_way_to_the_next_one() {
    for (angle, whirls) in [(0.06, false), (0.04, true), (-0.28, true)] {
        let former = pose(angle, 6.0);
        let (_, guessed) = scene(&at(0.0), &former).patches(0.5, None).unwrap();
        assert_eq!(guessed.only_guesses(), whirls, "from {angle}");
        assert!(is_half_way_from(&former, &next_through(1.0, 1.0, &pose(0.84, 8.0)), None, &pose(0.62, 7.5)));
    }
}

#[test]
fn a_camera_that_whirls_round_all_at_once_or_back_is_not_followed() {
    for (former, next, whirls) in [(0.31, 1.09, false), (0.22, 0.81, false), (-0.12, 0.04, true), (-0.12, 1.11, true), (-0.28, -0.2, true)] {
        let given = scene(&at(0.0), &pose(former, 6.0));
        let (_, camera) = given.goes_to(Some(&next_through(1.0, 1.0, &pose(next, 8.0))), None).unwrap();
        assert_eq!((camera.goes, camera.only_guesses()), (Goes::AsItWent, whirls), "{former} then {next}");
    }
    assert!(is_half_way_from(&pose(-0.12, 6.0), &next_through(1.0, 1.0, &pose(1.06, 8.0)), None, &pose(0.73, 7.5)));
    assert!(is_half_way_from(&pose(-0.28, 6.0), &next_through(1.0, 1.0, &pose(0.7, 8.0)), None, &pose(0.55, 7.5)), "it slows down");
}

#[test]
fn a_camera_that_whirls_round_much_faster_next_goes_as_far_as_the_title_sorted() {
    let edges = |camera: &Camera| camera.reach(&camera.from);
    for (before, turns) in [(0.21_f64, 0.36_f64), (0.27, 0.38), (0.31, 0.43), (0.36, 0.6), (0.4, 0.69)] {
        let former = pose(0.4 - before, 6.0);
        let mut made = scene(&at(0.0), &former);
        let (out, camera) = made.goes_to(Some(&next_through(1.0, 1.0, &pose(0.4 + turns, 8.0))), None).unwrap();
        let Goes::ShortOfTheNext { part, left } = camera.goes else { panic!("{before} then {turns}: {:?}", camera.goes) };
        let (sorted, spare) = (SORTED_AHEAD * before / turns, SORTED_SPARE.to_radians() / turns);
        assert!((sorted - 1e-3..sorted + 3.0 * spare).contains(&part) && part < 0.5, "{before} then {turns}: {part} of the way, {sorted}");
        assert!((left - ((0.5 - part) * turns).to_degrees()).abs() < 1e-3 && !camera.only_guesses());
        assert!((f64::from(camera.ahead) - part).abs() < 1e-6, "all that moves goes as far");
        let [ends, seen] = [&turn::carried(&camera.former, &camera.from, SORTED_AHEAD as f32), &camera.now].map(|turn| camera.reach(turn));
        let spare = SORTED_SPARE.to_radians() + 1e-6;
        let within = |side: usize| seen[side] <= ends[side].max(edges(&camera)[side]) + spare;
        assert!((0..4).all(within), "{before} then {turns}: nothing is seen beyond what was sorted");
        let place = from_fn(|n| at(0.0).place[n] + f64::from(camera.shift[n]));
        let middle = Pose { place, ..pose(0.4 + part * turns, 0.0) };
        assert!(turn::length(from_fn(|n| place[n] - pose(0.0, 7.0 + part).place[n])) < 2e-4);
        apply(&mut made.memory, &out);
        made.assert_is(&scene_after(&middle, &former, &at(0.0)));
    }
}

#[test]
fn the_image_in_the_middle_never_shows_what_the_title_did_not_look_for() {
    let goes = |by_hand: ByHand, to: f64| {
        let next = next_through(1.0, 1.0, &pose(to, 8.0));
        scene(&at(0.0), &pose(0.36, 6.0)).goes_to(Some(&Next { by_hand, ..next }), None).unwrap().1
    };
    let arm = [0.4, 0.3, 3.0];
    for (drawn, half_way, to) in [(0.10, 0.12, 0.44), (-0.10, -0.15, 0.36), (0.0, 0.25, 0.4), (0.16, 0.2, 0.4), (0.0, 0.0, 0.7)] {
        let by_hand = ByHand { drawn: [drawn, 0.0], half_way: [half_way, 0.01], arm, ..ByHand::NONE };
        let wanted = goes(by_hand, to);
        let ends = |looked: [f64; 4]| {
            let edges = wanted.reach(&wanted.from);
            let shown = wanted.reach(&turn::turned_by_hand(&wanted.from, by_hand.drawn));
            from_fn::<_, 4, _>(|side| (edges[side] + looked[side]).max(shown[side]) + 2e-3)
        };
        for looked in [[0.0; 4], [0.12; 4], [0.12, 0.0, 0.04, 0.04], [0.5; 4]] {
            let camera = goes(ByHand { looked: Some(looked), ..by_hand }, to);
            let seen = camera.reach(&camera.now);
            assert!((0..4).all(|side| seen[side] <= ends(looked)[side]), "{drawn} {half_way} {to} {looked:?}: {seen:?}");
            let off = turn::angle(&camera.now, &wanted.now).to_degrees();
            assert!((camera.short_by - off).abs() < 0.02, "{} is told, {off} it is", camera.short_by);
            let stands: Wide = from_fn(|n| f64::from(camera.shift[n]) - f64::from(wanted.shift[n]));
            let swung = turn::swing(arm, &wanted.now, &camera.now);
            assert!((0..3).all(|n| (stands[n] - swung[n]).abs() < 1e-5), "its eye goes round with it: {stands:?} {swung:?}");
            if looked == [0.5; 4] {
                assert_eq!((camera.short_by, camera.now, camera.shift), (0.0, wanted.now, wanted.shift), "all of it was looked for");
            } else if looked == [0.0; 4] {
                assert!(camera.short_by > 0.4, "{drawn} {half_way} {to}: {}", camera.short_by);
            }
        }
    }
}

const FROM_REST: f64 = 0.035;
const AT_ONCE: f64 = 0.454;

fn starts(turns: f64, along: f64, by_hand: ByHand) -> Camera {
    let to = next_through(1.0, 1.0, &pose(0.4 + turns, along));
    scene(&at(0.0), &pose(0.4 - FROM_REST, 6.0)).goes_to(Some(&Next { by_hand, ..to }), None).unwrap().1
}

#[test]
fn a_camera_the_hand_turns_much_faster_at_once_is_followed_as_far_as_the_title_looked() {
    let led = |looked: f64| ByHand { led: true, looked: Some([looked; 4]), ..ByHand::NONE };
    let whole = starts(AT_ONCE, 8.0, led(0.5));
    assert_eq!((whole.goes, whole.only_guesses(), whole.short_by, whole.led), (Goes::ToTheNext, false, 0.0, true));
    let middle = pose(0.4 + 0.5 * AT_ONCE, 0.0).turn.map(narrow);
    assert!(turn::angle(&whole.now, &middle) < 1e-3, "half way: {:?}", whole.now);
    assert!((turn::length(wide(whole.shift)) - 0.5).abs() < 1e-3, "{:?}", whole.shift);

    let looked = 0.1;
    let short = starts(AT_ONCE, 8.0, led(looked));
    let (edges, seen) = (short.reach(&short.from), short.reach(&short.now));
    assert!((0..4).all(|side| seen[side] <= edges[side] + looked + 2e-3), "{edges:?} {seen:?}");
    let turned = turn::angle(&short.from, &short.now);
    assert!(short.goes == Goes::ToTheNext && !short.only_guesses());
    assert!((0.9 * looked..=looked + 2e-3).contains(&turned), "up to the edge of what the title looked for: {turned}");
    assert!((short.short_by - (0.5 * AT_ONCE - turned).to_degrees()).abs() < 0.05, "{} is told", short.short_by);

    let arm = [0.4, 0.3, 3.0];
    let by_the_mouse = ByHand { drawn: [0.05, 0.0], half_way: [-0.04, 0.0], arm, ..led(looked) };
    let shown = starts(AT_ONCE, 8.0, by_the_mouse);
    let turned = turn::angle(&shown.from, &shown.now);
    assert!((0.9 * looked..=looked + 2e-3).contains(&turned), "the same edge once the mouse turned what was drawn: {turned}");
}

#[test]
fn a_camera_that_turns_much_faster_at_once_is_not_followed_where_no_hand_accounts_for_it() {
    let looked = Some([0.5; 4]);
    let by = |led: bool, looked: Option<[f64; 4]>| ByHand { led, looked, ..ByHand::NONE };
    for (why, turns, along, by_hand) in [
        ("no hand does", AT_ONCE, 8.0, by(false, looked)),
        ("what the title looked for is not known", AT_ONCE, 8.0, by(true, None)),
        ("another place", AT_ONCE, 18.0, by(true, looked)),
        ("another shot", 1.75, 8.0, by(true, looked)),
    ] {
        let camera = starts(turns, along, by_hand);
        assert_eq!((camera.goes, camera.led), (Goes::AsItWent, false), "{why}");
    }
    let known = starts(0.3, 8.0, by(true, looked));
    assert_eq!((known.goes, known.led), (Goes::ToTheNext, false), "followed as before, whoever turns it");
}

#[test]
fn the_hand_goes_on_from_where_a_whirl_stops_short() {
    let to = next_through(1.0, 1.0, &pose(0.76, 8.0));
    let goes = |by_hand: ByHand| scene(&at(0.0), &pose(0.19, 6.0)).goes_to(Some(&Next { by_hand, ..to }), None).unwrap().1;
    let by_hand = ByHand { half_way: [1.0; 2], sorted: [0.15, 0.01], by_next: [0.36, 0.0], ..ByHand::NONE };
    let [alone, with] = [ByHand::NONE, by_hand].map(goes);
    let Goes::ShortOfTheNext { part, .. } = with.goes else { panic!("{:?}", with.goes) };
    assert_eq!(with.now, turn::turned_by_hand(&alone.now, [0.15 - part * 0.36, 0.01]));
    assert_eq!(with.before_the_hand().now, alone.now);
}

#[test]
fn a_camera_that_whirls_round_a_little_aside_sees_nothing_the_title_did_not_sort() {
    let given = scene(&at(0.0), &pose(0.13, 6.0));
    let to = |aside: f64| {
        let turn = turn::turned_by_hand(&pose(0.8, 0.0).turn.map(narrow), [0.0, aside]);
        let next = Next {
            drawn: stance(&at(0.0)),
            next: Stance { turn, ..stance(&pose(0.4, 8.0)) },
            scales: None,
            by_hand: ByHand::NONE,
            lasts: 1.0,
        };
        given.goes_to(Some(&next), None).unwrap().1
    };
    let mut parts = Vec::new();
    for aside in [0.0, 0.01, -0.01, 0.03, -0.03, 0.06, -0.06, 0.12, -0.12, 0.5, -0.5] {
        let camera = to(aside);
        let Goes::ShortOfTheNext { part, .. } = camera.goes else {
            assert!(camera.goes == Goes::AsItWent && aside != 0.0, "{aside}: {:?}", camera.goes);
            continue;
        };
        let [edges, ends, seen] =
            [&camera.from, &turn::carried(&camera.former, &camera.from, SORTED_AHEAD as f32), &camera.now].map(|turn| camera.reach(turn));
        let beyond = |side: usize| if ends[side] > edges[side] { ends[side] + SORTED_SPARE.to_radians() } else { edges[side] };
        assert!((0..4).all(|side| seen[side] <= beyond(side) + 1e-6), "{aside}: {seen:?} {ends:?}");
        parts.push(part);
    }
    assert!(parts.len() > 2 && parts.len() < 11 && parts[1..].iter().any(|part| *part < parts[0] - 1e-3), "{parts:?}");
}

#[test]
fn a_camera_always_a_little_off_the_one_chosen_goes_as_far_as_that_one() {
    let next =
        Next { drawn: stance(&pose(0.402, 7.02)), next: stance(&pose(0.502, 9.02)), scales: None, by_hand: ByHand::NONE, lasts: 1.0 };
    assert!(is_half_way(&next, None, &pose(0.45, 8.0)));
}

#[test]
fn a_choice_that_does_not_follow_the_camera_drawn_is_left_aside() {
    let (here, there) = (stance(&at(0.0)), stance(&pose(0.42, 8.0)));
    let given = scene(&at(0.0), &at(-1.0));
    let as_it_went = given.patches(0.5, None).unwrap().0;
    for (drawn, next, leaps) in [
        (stance(&pose(0.4, 7.1)), there, false),
        (stance(&pose(0.41, 7.0)), there, false),
        (here, stance(&pose(0.4, 17.1)), false),
        (here, stance(&pose(0.4, 12.4)), false),
        (here, stance(&pose(0.4, 3.9)), false),
        (here, stance(&pose(0.76, 7.0)), false),
        (here, stance(&aside(2.0, 2.6)), true),
        (here, stance(&aside(2.0, 4.0)), false),
        (here, Stance { place: [f32::NAN; 3], ..here }, false),
    ] {
        let (out, camera) = given.goes_to(Some(&Next { drawn, next, scales: None, by_hand: ByHand::NONE, lasts: 1.0 }), None).unwrap();
        assert!(camera.goes == Goes::AsItWent && out == as_it_went, "{drawn:?} {next:?}");
        assert_eq!(camera.only_guesses(), leaps, "it ends as it went where another shot comes next, {drawn:?} {next:?}");
    }
}

#[test]
fn a_camera_that_leaps_past_what_stands_in_its_way_is_not_shown_on_its_way_there() {
    let places = |was: Wide, now: Wide, next: Wide| {
        let turn = pose(0.4, 0.0).turn.map(narrow);
        let [moved, minus] = [from_fn(|n| now[n] - was[n]), now.map(|n| -n)].map(narrow);
        let camera = Camera { moved, minus, former: turn, from: turn, now: turn, ..Camera::default() };
        let [drawn, next] = [now, next].map(|place| Stance { turn, place: narrow(place) });
        camera.leaps_to(&Next { drawn, next, scales: None, by_hand: ByHand::NONE, lasts: 1.0 })
    };
    for (was, now, next) in [
        ([-2149.481, -5240.276, 5.028], [-2149.497, -5240.852, 5.017], [-2150.371, -5241.258, 5.010]),
        ([-2150.696, -5242.289, 4.810], [-2150.271, -5242.182, 4.817], [-2150.235, -5241.261, 4.918]),
    ] {
        assert!(places(was, now, next), "{now:?} to {next:?}");
    }
    for (was, now, next) in [
        ([0.0, -0.06, 0.0], [0.0; 3], [0.6, 0.4, 0.0]),
        ([0.0, 0.06, 0.0], [0.0; 3], [0.4, 0.4, 0.0]),
        ([0.0, -1.2, 0.0], [0.0; 3], [0.0, 2.5, 0.0]),
        ([0.0, -1.2, 0.0], [0.0; 3], [0.05, 2.5, 0.02]),
    ] {
        assert!(!places(was, now, next), "it sets off, or its step lasts twice as long: on its way, {now:?} to {next:?}");
    }
    for (was, now, next) in [
        ([-2149.560, -5239.719, 5.038], [-2149.481, -5240.276, 5.028], [-2149.497, -5240.852, 5.017]),
        ([-2149.497, -5240.852, 5.017], [-2150.371, -5241.258, 5.010], [-2150.563, -5241.679, 4.999]),
        ([-2151.114, -5242.380, 4.800], [-2150.696, -5242.289, 4.810], [-2150.271, -5242.182, 4.817]),
    ] {
        assert!(!places(was, now, next), "{now:?} to {next:?}");
    }
}

fn facing(yaw: f64, pitch: f64) -> [[f32; 3]; 3] {
    let [(s, c), (up, on)] = [yaw, pitch].map(|angle| angle.to_radians().sin_cos());
    let axes = [[s, -c, 0.0], [-c * up, -s * up, on], [-c * on, -s * on, -up]];
    from_fn(|row| from_fn(|n| axes[n][row] as f32))
}

fn on_its_way(steps: &[(f64, Wide)]) -> (Camera, Next) {
    let stances: Vec<_> = steps.iter().map(|&(yaw, place)| Stance { turn: facing(yaw, -3.0), place: narrow(place) }).collect();
    let camera = |was: usize, now: usize| {
        let ([was, now], [from, at]) = ([was, now].map(|n| stances[n]), [was, now].map(|n| steps[n].1));
        let [moved, minus] = [from_fn(|n| at[n] - from[n]), at.map(|n| -n)].map(narrow);
        Camera { moved, minus, former: was.turn, from: now.turn, now: now.turn, ..Camera::default() }
    };
    let mut last = camera(0, 1);
    for now in 2..steps.len() - 1 {
        let mut camera = camera(now - 1, now);
        camera.goes_along_after(&last);
        last = camera;
    }
    let [drawn, next] = [steps.len() - 2, steps.len() - 1].map(|n| stances[n]);
    (last, Next { drawn, next, scales: None, by_hand: ByHand::NONE, lasts: 1.0 })
}

fn behind(walked: f64, yaw: f64, far: f64) -> (f64, Wide) {
    let ahead = looks_to(&facing(yaw, -3.0));
    (yaw, from_fn(|n| [walked, 0.0, 1.6][n] - far * ahead[n]))
}

fn from_who_it_follows(camera: &Camera, next: &Next, walked: f64) -> (f64, f64) {
    let (_, _, (shift, turn, nears)) = camera.way_to(next).expect("it goes to the next");
    let place: Wide = from_fn(|n| f64::from(next.drawn.place[n]) + f64::from(shift[n]) - [walked, 0.0, 1.6][n]);
    assert!(turn::angle(&turn, &next.drawn.turn) > 0.0);
    (turn::length(place), nears)
}

#[test]
fn a_camera_drawn_nearer_at_once_is_as_near_half_way() {
    let real = [
        (-134.59144, [-2152.1223, -5241.9541, 4.8453]),
        (-151.09266, [-2151.7395, -5242.2607, 4.8576]),
        (-166.04685, [-2151.9102, -5242.8325, 4.8824]),
    ];
    let (camera, next) = on_its_way(&real);
    let (goes, part, (shift, turn, nears)) = camera.way_to(&next).expect("it goes to the next");
    assert!(goes == Goes::ToTheNext && part == 0.5 && (0.2..0.3).contains(&nears), "{nears}");
    let ahead = looks_to(&turn);
    let beyond: Wide = from_fn(|n| f64::from(shift[n]) - 0.5 * next.step()[n] - nears * ahead[n]);
    assert!(turn::length(beyond) < 1e-5, "straight ahead of half the way, {beyond:?}");

    let far = |far: [f64; 4]| on_its_way(&from_fn::<_, 4, _>(|n| behind(0.08 * n as f64, 20.0 + 14.0 * n as f64, far[n])));
    for (distances, wanted) in [
        ([3.0, 3.0, 3.0, 2.5], 2.5),
        ([3.0, 3.0, 2.6, 2.1], 2.1),
        ([3.0, 3.0, 3.0, 2.95], 2.975),
        ([3.0, 3.0, 2.5, 2.5], 2.5),
        ([2.5, 2.5, 2.5, 3.0], 2.75),
    ] {
        let (camera, next) = far(distances);
        let (stands, nears) = from_who_it_follows(&camera, &next, 0.2);
        assert!((stands - wanted).abs() < 0.07, "{stands} from who walks and not {wanted}, {distances:?}");
        assert_eq!(nears > 0.0, distances[2] - distances[3] >= 0.5, "{distances:?}");
    }
}

#[test]
fn a_camera_that_goes_straight_on_is_half_way_however_long_its_steps_last() {
    let along = |places: &[f64]| on_its_way(&places.iter().map(|&at| behind(at, 0.01 * at, 5.0)).collect::<Vec<_>>());
    for places in [&[0.0, 0.4, 0.8, 1.5][..], &[0.0, 0.7, 1.1, 1.8], &[0.0, 0.0, 0.3, 0.6, 0.9, 1.2], &[0.0, 0.1, 0.2, 0.35]] {
        let (camera, next) = along(places);
        let (.., (shift, _, nears)) = camera.way_to(&next).expect("it goes to the next");
        assert_eq!((nears, shift), (0.0, narrow(next.step().map(|n| 0.5 * n))), "{places:?}");
    }
    let nears = |places: &[f64], lasts: f64| {
        let (camera, next) = along(places);
        camera.way_to(&Next { lasts, ..next }).expect("it goes to the next").2.2
    };
    assert!(nears(&[0.0, 0.0, 0.3, 0.6], 1.0) > 0.0, "one step alone may be a leap forward");
    assert!(nears(&[0.0, 0.5, 1.0, 2.2], 1.0) > 0.0);
    assert_eq!(nears(&[0.0, 0.5, 1.0, 2.2], 2.4), 0.0, "a step that lasts longer goes further");
    assert_eq!(nears(&[0.0, -0.8, -1.6, -1.6], 1.0), 0.0, "it stops as it went back");
}

#[test]
fn after_an_image_left_out_for_a_leap_the_next_does_not_go_on_by_the_leap() {
    let (here, there) = (at(0.0), aside(2.0, 2.6));
    let leap = Next { drawn: stance(&here), next: stance(&there), scales: None, by_hand: ByHand::NONE, lasts: 1.0 };
    let (_, left_out) = scene(&here, &at(-1.0)).goes_to(Some(&leap), None).unwrap();
    assert!(left_out.only_guesses() && left_out.shift != [0.0; 3]);
    let title = left_out.as_the_title_left_it();
    assert_eq!((title.ahead, title.stance()), (0.0, stance(&here)));
    for (next, leaps) in [(&there, true), (&at(1.0), false)] {
        let next = scene(next, &here);
        let (told, real) = next.before(&title).unwrap();
        assert!(told.is_empty(), "nothing was shown half a step on: the title's own steps hold");
        let (_, guessed) = next.patches(0.5, Some(&real)).unwrap();
        assert_eq!(guessed.only_guesses(), leaps);
        assert!(!next.patches(0.5, None).unwrap().1.only_guesses(), "alone, nothing tells it from a step");
    }
}

#[test]
fn a_step_unlike_the_one_before_it_gives_no_second_image_unless_the_next_camera_is_known() {
    let (_, drawn) = scene(&at(0.0), &at(-1.0)).patches(0.5, None).unwrap();
    let after = |angle: f64, along: f64| {
        let next = scene(&pose(0.4 + angle, 7.0 + along), &at(0.0));
        let (_, real) = next.before(&drawn).unwrap();
        assert!(next.patches(0.5, None).is_ok(), "alone, nothing tells it from a step");
        let (_, guessed) = next.patches(0.5, Some(&real)).unwrap();
        let there = Next {
            drawn: stance(&pose(0.4 + angle, 7.0 + along)),
            next: stance(&pose(0.42 + angle, 7.0 + 2.0 * along)),
            scales: None,
            by_hand: ByHand::NONE,
            lasts: 1.0,
        };
        let to_the_next = |real: Option<&Camera>| {
            let mut out = Vec::new();
            let image = |image: &Image<'_>| patches(image, &next.seen, 0.5, real, None, Some(&there), &mut out);
            view(&next.memory, &[], image).map(|camera| (camera.goes, camera.shift, camera.now, camera.only_guesses()))
        };
        let alone = Camera { along: None, ..real.clone() };
        assert_eq!(to_the_next(Some(&alone)), to_the_next(None), "half way to the next, whatever it did before");
        let known = to_the_next(Some(&real)).unwrap();
        assert!(known.0 == Goes::ToTheNext && !known.3);
        if guessed.only_guesses() { Err(Why::Cut) } else { Ok(()) }
    };
    for (angle, along, ends) in [
        (0.09, 3.0, Ok(())),
        (0.09, 0.8, Ok(())),
        (0.0, 5.2, Ok(())),
        (0.25, 3.0, Ok(())),
        (0.09, 0.6, Err(Why::Cut)),
        (0.09, 5.4, Err(Why::Cut)),
        (0.09, -0.9, Err(Why::Cut)),
        (0.28, 3.0, Err(Why::Cut)),
        (-0.1, 3.0, Err(Why::Cut)),
    ] {
        assert_eq!(after(angle, along), ends, "{angle} and {along} behind 0.09 and 3");
    }
    for along in [-1.2, 7.2] {
        assert!(matches!(scene(&pose(0.49, 7.0 + along), &at(0.0)).before(&drawn), Err(Why::Cut)), "{along}: another shot, however near");
    }
}

fn put_by(bytes: &[u8], at: usize, point: Wide) -> [f64; 2] {
    let rows: [[f32; 4]; 4] = from_fn(|n| row(bytes, at + 16 * n));
    let of = |k: usize| (0..3).map(|n| point[n] * f64::from(rows[n][k])).sum::<f64>() + f64::from(rows[3][k]);
    [0, 1].map(|k| of(k) / of(3))
}

fn apart_from_the_titles_matrices(camera: &Camera, [title, middle]: [Vec<u8>; 2]) -> f64 {
    let sight = camera.step().sight.expect("a lens");
    let seen = |point: Wide, scale: [f64; 2]| [0, 1].map(|n| scale[n] * point[n] / -point[2] - sight.lens.off[n]);
    let from_the_middle = |way: &Way, point: Wide| -> Wide { from_fn(|n| dot(way.turned[n], point) + way.moved[n]) };
    let mut most = 0.0_f64;
    for point in [[0.3, -0.2, -1.0], [-6.0, 2.5, -9.0], [40.0, 8.0, -75.0], [-900.0, 300.0, -2_000.0]] {
        let from_it = into_world(point, &camera.now);
        let from_the_titles: Wide = from_fn(|n| from_it[n] + f64::from(camera.shift[n]));
        for (by_the_title, ours) in [
            (put_by(&middle, PRODUCT, from_it), seen(point, sight.lens.scale)),
            (put_by(&middle, FORMER_PRODUCT, from_it), seen(from_the_middle(&sight.to_former, point), sight.former_scale)),
            (put_by(&title, PRODUCT, from_the_titles), seen(from_the_middle(&sight.to_title, point), sight.title_scale)),
        ] {
            most = most.max((by_the_title[0] - ours[0]).hypot(by_the_title[1] - ours[1]));
        }
    }
    most
}

fn is_seen_from(camera: &Camera, middle: &Pose, [title, former]: [&Pose; 2]) {
    let sight = camera.step().sight.expect("a lens");
    assert_eq!(sight.lens, lens(&LENSES[0].as_flattened().iter().flat_map(|cell| cell.to_le_bytes()).collect::<Vec<u8>>(), 0));
    assert_eq!([sight.title_scale, sight.former_scale], [sight.lens.scale; 2]);
    for (way, to) in [(sight.to_title, title), (sight.to_former, former)] {
        for point in [[0.3, -0.2, -1.0], [40.0, 8.0, -75.0]] {
            let there: Wide = from_fn(|n| middle.place[n] + dot(middle.turn[n], point) - to.place[n]);
            let (made, wanted): (Wide, Wide) = (from_fn(|n| dot(way.turned[n], point) + way.moved[n]), to.seen(there));
            assert!(turn::length(from_fn(|n| made[n] - wanted[n])) < 3e-4, "{made:?} {wanted:?}");
        }
    }
}

#[test]
fn the_middle_is_seen_from_the_title_s_image_and_from_where_its_vectors_lead() {
    let mut made = scene(&at(0.0), &at(-1.0));
    let (out, camera) = made.patches(0.5, None).unwrap();
    is_seen_from(&camera, &at(0.5), [&at(0.0), &at(-1.0)]);
    let title = made.memory[&MAIN].clone();
    apply(&mut made.memory, &out);
    let off = apart_from_the_titles_matrices(&camera, [title, made.memory[&MAIN].clone()]);
    assert!(off < 1e-5, "{off}");
    let still = scene(&at(0.0), &at(0.0)).patches(0.5, None).unwrap().1.step().sight.unwrap();
    assert!([still.to_title, still.to_former].iter().all(|way| *way == Way { turned: UNTURNED, moved: [0.0; 3] }));
}

#[test]
fn an_unknown_layout_or_an_unread_block_gives_no_second_image() {
    let mut other = scene(&at(0.0), &at(-1.0));
    put(other.memory.get_mut(&MAIN).unwrap(), PRODUCT + 20, &[0.5]);
    assert!(matches!(other.patches(0.5, None), Err(Why::NoCamera)));
    let mut gone = scene(&at(0.0), &at(-1.0));
    gone.memory.remove(&(MAIN + 0x7000));
    assert!(matches!(gone.patches(0.5, None), Err(Why::Unread)));
    let none = Scene { memory: Memory::new(), seen: Seen::default() };
    assert!(matches!(none.patches(0.5, None), Err(Why::NoCamera)));
}

#[test]
fn the_image_after_starts_from_the_camera_that_was_drawn() {
    let (now, middle) = (pose(0.46, 9.75), at(0.5));
    let (_, drawn) = scene(&at(0.0), &at(-1.0)).patches(0.5, None).unwrap();
    let mut next = scene(&now, &at(0.0));
    let (out, real) = next.before(&drawn).unwrap();
    apply(&mut next.memory, &out);
    next.assert_is(&scene(&now, &middle));
    assert!(close(real.moved, [1.32, 1.65, -1.76], 1e-5));

    let (out, camera) = next.patches(0.5, Some(&real)).unwrap();
    apply(&mut next.memory, &out);
    next.assert_is(&scene_after(&pose(0.49, 11.125), &middle, &now));
    is_seen_from(&camera, &pose(0.49, 11.125), [&now, &middle]);
    assert!(close(camera.moved, real.moved, 0.0));
    assert!(matches!(scene(&at(0.0), &at(-1.0)).patches(0.5, Some(&real)), Err(Why::NoCamera)));
}

#[test]
fn only_what_holds_the_camera_before_is_read_for_the_image_after() {
    let (_, drawn) = scene(&at(0.0), &at(-1.0)).patches(0.5, None).unwrap();
    let mut next = scene(&pose(0.46, 9.75), &at(0.0));
    let (wanted, camera) = next.before(&drawn).unwrap();
    assert!(wanted.len() > 5);
    let holds = |name: u32| [BLOCK, CULL, HAZE].contains(&name) || name > COPIED;
    for (_, block, _) in next.seen.constants.iter().chain(&next.seen.views).filter(|(name, ..)| !holds(*name)) {
        next.memory.remove(&block.at);
    }
    let (out, without) = next.before(&drawn).unwrap();
    assert_eq!((out, without.blocks), (wanted, camera.blocks));
}

#[test]
fn groups_sent_one_after_the_other_make_the_same_image() {
    let (now, middle) = (pose(0.36, 8.0), at(0.5));
    let (_, drawn) = scene(&at(0.0), &at(-1.0)).patches(0.5, None).unwrap();
    let mut next = scene(&now, &at(0.0));
    let mirror = |at: u64| (MAIN + 0x3000..MAIN + 0x5000).contains(&at);
    assert!(matches!(next.group(&drawn, None, |_, at| mirror(at)), Err(Why::NoCamera)));
    let (first, one) = next.group(&drawn, None, |_, at| at == MAIN || mirror(at)).unwrap();
    assert_eq!(one.blocks, FastSet::from_iter([MAIN]));
    apply(&mut next.memory, &first);
    let (second, mut all) = next.group(&drawn, Some(&one), |_, _| true).unwrap();
    assert!(second.iter().all(|patch| !(MAIN..MAIN + 0x1000).contains(&patch.at)));
    assert!(all.blocks.is_superset(&FastSet::from_iter([MAIN, MAIN + 0x1000, MAIN + 0x2000])));
    apply(&mut next.memory, &second);
    next.assert_is(&scene(&now, &middle));
    all.blocks.extend(one.blocks);
    let (third, last) = next.group(&drawn, Some(&all), |_, _| true).unwrap();
    assert!(third.is_empty());
    assert_eq!(last.blocks, all.blocks);
    assert!(close(last.moved, [0.48, 0.6, -0.64], 1e-5));
}

#[test]
fn nothing_written_beside_a_camera_that_stopped_is_taken_for_its_move() {
    let (_, drawn) = scene(&at(0.0), &at(-1.0)).patches(0.5, None).unwrap();
    let mut next = scene(&at(0.0), &at(0.0));
    let (out, camera) = next.before(&drawn).unwrap();
    assert_eq!(camera.moved, [0.0; 3]);
    apply(&mut next.memory, &out);
    next.seen.views.clear();
    next.seen.constants.retain(|(name, ..)| *name > COPIED);
    assert_eq!(next.seen.constants.len(), 9);
    next.assert_is(&scene(&at(0.0), &at(0.5)));
}

#[test]
fn an_image_drawn_as_the_game_wrote_it_changes_nothing_after() {
    let (_, drawn) = scene(&at(0.0), &at(-1.0)).patches(0.0, None).unwrap();
    let (out, _) = scene(&pose(0.36, 8.0), &at(0.0)).before(&drawn).unwrap();
    assert!(out.is_empty());
}

#[test]
fn a_camera_from_another_image_is_not_the_one_before() {
    let (_, drawn) = scene(&at(0.0), &at(-1.0)).patches(0.5, None).unwrap();
    assert!(matches!(scene(&pose(0.36, 8.0), &pose(0.39, 7.0)).before(&drawn), Err(Why::NoCamera)));
    assert!(matches!(scene(&pose(0.36, 8.0), &pose(0.4, 7.5)).before(&drawn), Err(Why::NoCamera)));
    assert!(matches!(scene(&pose(0.4, 18.0), &at(0.0)).before(&drawn), Err(Why::Cut)));
}
