// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE as AT_REST};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use super::*;
use crate::host::middle::{CAMERA_FOR_TEST, MOVES_FOR_TEST, kept_for_test, light, stands_for_the_title_s_for_test};
use crate::presentation::between::{CameraStep, Lens, Sight, UNTURNED, Way};
use crate::presentation::upscale::dlss;
use crate::presentation::upscale::rr::bench::{Bench, half};
use crate::presentation::upscale::rr::{self, hit};

pub(super) const KEEPS: &str = "COROQ_MIDDLE_IMAGE_KEEPS";
const REACH: &str = "COROQ_MIDDLE_IMAGE_RR_HIT";

const TRACED_AGAIN: &str = "draw an image in the middle after each, its light traced again";
pub(super) const CARRIED: &str = "draw an image in the middle after each, its light carried over";
pub(super) const TRACED_TWICE: &str = "draw an image in the middle after each, its light carried over, traced twice in some";
const NOT_FOLLOWED: &str = "draw an image in the middle after each, its light carried over, one of its views gone in some";
const TOLD_APART: &str = "draw an image in the middle after each, its light carried over, nothing known of the camera";
const TAKEN_BACK: &str = "draw an image in the middle after each, its light carried over, its textures taken back, their memory shared in some";
const AT_EVERY_POINT: &str = "draw an image in the middle after each, its light carried over, its mirrors traced at every point";
const SIDE_BY_SIDE: &str = "draw an image in the middle after each, its light carried over, what is kept of a point side by side";
const RECONSTRUCTED: &str = "draw an image in the middle after each, how far what its mirrors show is carried over for Ray Reconstruction";
const AS_THE_TITLE_SAW: &str = "draw an image in the middle after each, how far what its mirrors show is left for Ray Reconstruction";

pub(super) const WIDE: u32 = 64;
const LOW: u32 = 32;
pub(super) const LEFT_OF_IT: u32 = 3;
pub(super) const FAR: f32 = 10.0;
pub(super) const NEAR: f32 = 0.15;
const EYE_AT: u64 = 0x400;
pub(super) const EYE_BYTES: u64 = 288;
const TOLD_AT: u64 = 0x600;
const TOLD_BYTES: u64 = 832;
const WANTED_AT: u64 = 0xa00;
const GIVEN_AT: u64 = 0x4_0000;
pub(super) const ROW: u64 = 256;
const PATTERNS_AT: u64 = 0x8_0000;
const PLANE: u64 = ROW * WIDE as u64;
const PATTERNS: u64 = 4;
pub(super) const TABLE_OF_ALL: u64 = 160;
pub(super) const VIEWS_OF_ONE: u64 = 192;
const COUNTED_BY: [u64; 2] = [OWN, OWN + 0x100];
pub(super) const APART_IN: std::ops::Range<u64> = 4..7;

pub(super) const R16G16B16A16_FLOAT: u32 = 10;
pub(super) const R16G16_FLOAT: u32 = 34;
pub(super) const R32_FLOAT: u32 = 41;
pub(super) const R32_UINT: u32 = 42;
const R8G8_UNORM: u32 = 49;
const R8G8_UINT: u32 = 50;
const R16_FLOAT: u32 = 54;
const R16_UINT: u32 = 57;
const R8_UINT: u32 = 62;
pub(super) const RAW: u64 = 39;

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    child.env_remove(REACH);
    if reconstructs(role) {
        child.env("COROQ_MIDDLE_IMAGE_RR", "1");
    }
    if role == AT_EVERY_POINT {
        child.env("COROQ_MIDDLE_IMAGE_EVERY_MIRROR", "1");
    }
    if role == AS_THE_TITLE_SAW {
        child.env(REACH, "0");
    }
    if role == SIDE_BY_SIDE {
        child.env("COROQ_MIDDLE_IMAGE_SIDE_BY_SIDE", "1");
    }
    let carries = [CARRIED, TRACED_TWICE, NOT_FOLLOWED, TOLD_APART, TAKEN_BACK, AT_EVERY_POINT, SIDE_BY_SIDE];
    if carries.contains(&role) || reconstructs(role) {
        child.env(SWITCH, "moved").env(KEEPS, "light");
    } else if role == TRACED_AGAIN {
        child.env(SWITCH, "moved").env(KEEPS, "");
    }
}

pub(super) fn half_bits(value: f32) -> u16 {
    (0..0x7c00u16).min_by(|a, b| (half(*a) - value.abs()).abs().total_cmp(&(half(*b) - value.abs()).abs())).expect("a half")
        | u16::from(value < 0.0) << 15
}

const ASIDE: f64 = 2.0 * FAR as f64 * LEFT_OF_IT as f64 / WIDE as f64;
const TO_THE_WALL: f64 = 12.0;

fn to_the_wall(x: u32, y: u32, aside: f64) -> f64 {
    let [across, down] = [x, y].map(|at| 2.0 * (f64::from(2 * at) + 0.5) / f64::from(WIDE) - 1.0);
    let long = (across * across + down * down + 1.0).sqrt();
    if across < 0.0 { (TO_THE_WALL + f64::from(FAR) * across + aside) * long / -across } else { 0.0 }
}

fn reconstructs(role: &str) -> bool {
    [RECONSTRUCTED, AS_THE_TITLE_SAW].contains(&role)
}

pub(super) fn a_step_aside() -> CameraStep {
    let way = |by: f64| Way { turned: UNTURNED, moved: [by * ASIDE, 0.0, 0.0] };
    let lens = Lens { scale: [1.0; 2], off: [0.0; 2], depth: [0.0, NEAR.into()] };
    let sight = Sight { lens, to_title: way(1.0), to_former: way(2.0), title_scale: [1.0; 2], former_scale: [1.0; 2], axes: UNTURNED };
    CameraStep { sight: Some(sight), ..CameraStep::NONE }
}

pub(super) fn counting_by(by: u32) -> Vec<u8> {
    let code = [
        s_mov(8, 0),
        s_mov(9, number(0)),
        s_load4(12, 8, 0),
        v_mov(2, number(0)),
        v_mov(3, number(by)),
        buffer_atomic_add(3, 12, 2),
        vec![END],
    ]
    .concat();
    let stage = Stage {
        at: COMPUTE,
        parameters: &[Parameter { kind: TABLE, registers: 1, at: 0, slot: 0 }, Parameter { kind: TABLE, registers: 1, at: 1, slot: 1 }],
        used: &[Used { resource: UAV, root: TABLE, offset: 0, stride: 4, words: 4, at: 0, slot: 0 }],
        data: &[
            (0x24, &(2u32 << 1 | 1 << 7).to_le_bytes()),
            (0x28, &LANES_IN_A_GROUP.to_le_bytes()),
            (0x2c, &1u32.to_le_bytes()),
            (0x30, &1u32.to_le_bytes()),
        ],
        code: &code,
    };
    program::container(&[stage], &[], &[])
}

pub(super) fn eye() -> [f32; EYE_BYTES as usize / 4] {
    let mut eye = [0f32; EYE_BYTES as usize / 4];
    (eye[2], eye[3], eye[4], eye[8], eye[12]) = (-NEAR, -1.0, 1.0, 1.0, -1.0);
    (eye[14], eye[17], eye[18], eye[19], eye[20]) = (9_000.0, WIDE as f32, WIDE as f32, 1.0, 1.0);
    eye
}

struct Texture {
    is: This,
    format: u32,
    side: u32,
}

pub(super) struct Lit {
    pub(super) images: Images,
    views: This,
    launches: [This; 2],
    dispatches: This,
    all: Vec<Texture>,
    mirrors: usize,
}

const LIGHT: usize = 0;
const GLOSS: usize = 1;
const NOTE: usize = 3;
const MIRROR: usize = 6;
const WRITTEN: usize = 8;
const HITS: usize = 13;
const SAID: usize = 7;
const KNOWN: usize = 1;
const AT_EVERY_POINT_AND_NOTHING_NOTED: usize = 6;
const TOLD_FULL: u64 = 48;
const LAUNCHES: usize = 3;
const WITHOUT_A_NOTE: usize = 2;

fn pattern(of: usize, image: u64, x: u32, y: u32) -> u32 {
    let each = [256 + x, 256 + y, 256 + 40 * (image % PATTERNS) as u32 + of as u32];
    let [r, g, b] = if of == MIRROR { [each[1], each[2], each[0]] } else { each };
    r | g << 9 | b << 18 | 16 << 27
}

fn traced_there(x: u32) -> bool {
    x < WIDE / 2
}

impl Lit {
    pub(super) fn new() -> Lit {
        let is = |of: &str| role().is_some_and(|(role, _)| role == of);
        let images = if is(TAKEN_BACK) {
            a_card();
            newer_device();
            Images::made()
        } else {
            Images::new()
        };
        let texture =
            |format: u32, side: u32, flags: u32| Texture { is: committed(&shaped([side, side, 1], 1, format, flags)), format, side };
        let written = [R32_UINT, R32_UINT, R16_FLOAT, R8_UINT, R8G8_UNORM].map(|format| texture(format, WIDE, STORES));
        let spread = texture(R16_UINT, LOW, STORES);
        let mirrored = [R32_UINT, R16_UINT].map(|format| texture(format, WIDE, STORES));
        let read = [R32_FLOAT, R8G8_UINT, R16G16_FLOAT, RGBA8, R8G8_UINT].map(|format| texture(format, WIDE, 0));
        let (mirrors, hit) = match is(AT_EVERY_POINT) {
            true => (AT_EVERY_POINT_AND_NOTHING_NOTED, texture(R16_FLOAT, WIDE, 0)),
            false => (KNOWN, texture(R16G16B16A16_FLOAT, LOW, 0)),
        };
        let lit = Lit {
            images,
            views: descriptor_heap(0, (LAUNCHES as u64 * VIEWS_OF_ONE) as u32, true),
            launches: [1, 2].map(|by| compute_pipeline(&counting_by(by))),
            dispatches: command_signature(2, 3),
            all: written.into_iter().chain([spread]).chain(mirrored).chain(read).chain([hit]).collect(),
            mirrors,
        };
        assert!(lit.all.len() as u64 * PLANE <= PATTERNS_AT - GIVEN_AT);
        (0..LAUNCHES).for_each(|n| lit.described(n));
        lit.given();
        lit
    }

    fn table(&self, launch: usize, slot: usize) -> u64 {
        slots(self.views) + (launch as u64 * VIEWS_OF_ONE + slot as u64 * TABLE_OF_ALL) * VIEW
    }

    fn of(&self, n: usize) -> usize {
        if n % 2 == 1 { self.mirrors } else { 0 }
    }

    fn described(&self, n: usize) {
        let launch = light::for_test::launches().nth(self.of(n)).expect("a launch");
        let buffer = self.images.buffer as u64;
        let place_of = |(slot, entry): (usize, u64)| self.table(n, slot) + entry * VIEW;
        let writes = if n == 1 { &self.all[MIRROR..WRITTEN] } else { &self.all[..MIRROR] };
        for (at_entry, (&place, texture)) in launch.places.writes.iter().zip(writes).enumerate() {
            if n != WITHOUT_A_NOTE || at_entry != NOTE {
                stored_view(texture.is, place_of(place));
            }
        }
        launch.places.reads.iter().zip(&self.all[WRITTEN..]).for_each(|(&place, texture)| shown_view(texture.is, place_of(place)));
        let eye = [RAW | 1 << 32, 0x1688, EYE_AT / 4, EYE_BYTES / 4, 1];
        call(device(), 18, [buffer, at(&eye), place_of(launch.places.seen[0].0)]);
        if let Some(traced) = launch.traced {
            call(device(), 17, [at(&[START as u64 + TOLD_AT, TOLD_BYTES]), place_of(traced.told)]);
        }
        let counted = [1 << 32, COUNTED_BY[n % 2] / 4, 1 | 4 << 32, 0, 0];
        call(device(), 19, [buffer, 0, at(&counted), self.table(n, 0)]);
    }

    fn given(&self) {
        let memory = START as u64;
        let meets = role().is_some_and(|(role, _)| reconstructs(&role));
        write(memory + EYE_AT, &eye());
        write(memory + TOLD_AT, &[LOW as f32, LOW as f32]);
        write(memory + TOLD_AT + TOLD_FULL, &[WIDE as f32, WIDE as f32]);
        write(memory + WANTED_AT, &[1u32, 1, 1]);
        let lines = |at_plane: u64, side: u32, line: &dyn Fn(u32) -> Vec<u8>| {
            (0..side).for_each(|y| write(memory + at_plane + u64::from(y) * ROW, &line(y)));
        };
        for of in [LIGHT, GLOSS, MIRROR] {
            for image in 0..PATTERNS {
                let line = |y| (0..WIDE).flat_map(|x| pattern(of, image, x, y).to_le_bytes()).collect();
                lines(self.pattern_at(of, image), WIDE, &line);
            }
        }
        for (n, texture) in self.all.iter().enumerate().filter(|(n, _)| ![LIGHT, GLOSS, MIRROR].contains(n)) {
            let texel = |x: u32, y: u32| -> Vec<u8> {
                let marked = if traced_there(x) { 1 | 8 } else { 4 | 8 };
                let far = if traced_there(x) { FAR } else { -FAR };
                match n {
                    2 => half_bits(far).to_le_bytes().into(),
                    3 => vec![1 << 6 | 15],
                    4 => vec![128, 128],
                    5 => ((x + LOW * y) as u16).to_le_bytes().into(),
                    7 => (1u16 << 13 | 7 << 10 | x as u16).to_le_bytes().into(),
                    8 => (NEAR / FAR).to_le_bytes().into(),
                    9 => vec![0, 1],
                    10 => [half_bits(2.0 * LEFT_OF_IT as f32 / WIDE as f32), 0].map(u16::to_le_bytes).concat(),
                    11 => vec![0, 8, 128, 40],
                    12 => vec![0, marked],
                    HITS if meets => half_bits(to_the_wall(x, y, 0.0) as f32).to_le_bytes().into_iter().chain([0; 6]).collect(),
                    _ => vec![0; if texture.format == R16_FLOAT { 2 } else { 8 }],
                }
            };
            lines(self.given_at(n), texture.side, &|y| (0..texture.side).flat_map(|x| texel(x, y)).collect());
        }
        fed_heap::written(START, LEN, Event::WriteBack);
    }

    fn given_at(&self, n: usize) -> u64 {
        GIVEN_AT + n as u64 * PLANE
    }

    fn pattern_at(&self, of: usize, image: u64) -> u64 {
        let of = [LIGHT, GLOSS, MIRROR].iter().position(|known| *known == of).expect("one of the three");
        PATTERNS_AT + (of as u64 * PATTERNS + image % PATTERNS) * PLANE
    }

    fn filled(&self, list: This, n: usize, from: u64) {
        let Texture { is, format, side } = self.all[n];
        let from = [self.images.buffer as u64, 1, from, u64::from(format) | u64::from(side) << 32, u64::from(side) | 1 << 32, ROW];
        call(list, 16, [at(&[is as u64, 0, 0, 0, 0, 0]), 0, 0, 0, at(&from), 0]);
    }

    fn from_of(&self, n: usize, image: u64) -> u64 {
        if [LIGHT, GLOSS, MIRROR].contains(&n) { self.pattern_at(n, image) } else { self.given_at(n) }
    }

    pub(super) fn known(&self) {
        for (n, launch) in self.launches.into_iter().enumerate() {
            let program = crate::pipeline::program_hashes(launch).next().expect("a program").to_owned();
            match self.mirrors {
                KNOWN => kept_for_test(&program, "light"),
                _ => stands_for_the_title_s_for_test(&program, light::for_test::programs().nth(self.of(n)).expect("a launch")),
            }
            light::for_test::lit(&program, self.of(n));
        }
    }

    fn resolves(&self) {
        hit::for_test::resolves(crate::pipeline::program_hashes(self.launches[1]).next().expect("a program"));
        rr::set_setting(true);
        dlss::taken_for_test(dlss::DLSS);
    }

    pub(super) fn begun(&self) {
        let list = self.images.opened(0);
        for (n, texture) in self.all.iter().enumerate() {
            turned(list, texture.is, COMMON, COPIED_INTO);
            self.filled(list, n, self.from_of(n, 0));
            turned(list, texture.is, COPIED_INTO, if n < WRITTEN { STORED } else { READ });
        }
        self.images.sent(list, 0);
        self.images.shown();
    }

    fn runs(&self, list: This, n: usize) {
        call(list, 25, [self.launches[n % 2] as u64]);
        crate::submission::tablefill::filled(self.table(n, 0), at(&ONE_STORED));
        (0..2).for_each(|slot| _ = call(list, 35, [slot as u64, self.table(n, slot)]));
        if n == 1 {
            listed(list, 59, [self.dispatches as u64, 1, self.images.buffer as u64, WANTED_AT, 0, 0]);
        } else {
            call(list, 14, [1, 1, 1]);
        }
        passed(list, [SHADERS, SHADERS, STORING, STORING]);
    }

    pub(super) fn recorded(&self, list: This, image: u64, role: &str) {
        let apart = |of: &str| role == of && APART_IN.contains(&image);
        SHARED_FOR_TEST.store(apart(TAKEN_BACK), Ordering::Relaxed);
        for n in 0..WRITTEN {
            turned(list, self.all[n].is, if role == TAKEN_BACK { GONE } else { STORED }, COPIED_INTO);
            self.filled(list, n, self.from_of(n, image));
            turned(list, self.all[n].is, COPIED_INTO, STORED);
        }
        call(list, 32, [2, at(&[self.views, self.images.samplers])]);
        self.runs(list, if apart(NOT_FOLLOWED) { WITHOUT_A_NOTE } else { 0 });
        (0..if apart(TRACED_TWICE) { 2 } else { 1 }).for_each(|_| self.runs(list, 1));
    }

    fn left_as_given(&self, n: usize) -> bool {
        let row = |y: usize| START as u64 + self.given_at(n) + y as u64 * ROW;
        let wide = texels(self.all[n].is).len() / WIDE as usize;
        let given = |y: usize| unsafe { std::slice::from_raw_parts(row(y) as *const u8, wide) };
        texels(self.all[n].is).chunks_exact(wide).enumerate().all(|(y, line)| line == given(y))
    }

    fn aside(&self, of: usize, image: u64) -> Option<u32> {
        let words: Vec<u32> = texels(self.all[of].is).chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().expect("a word"))).collect();
        assert_eq!(words.len(), (WIDE * WIDE) as usize);
        let half = WIDE / 2 - LEFT_OF_IT;
        let compared = || (0..WIDE).flat_map(|y| (0..half).chain(WIDE / 2..WIDE / 2 + half).map(move |x| (x, y)));
        (0..=LEFT_OF_IT).find(|by| compared().all(|(x, y)| words[(y * WIDE + x) as usize] == pattern(of, image, x + by, y)))
    }
}

fn to_the_wall_as_kept(host: &crate::host::Host) -> [f64; 2] {
    let mut bench = Bench::on(host.device.clone());
    let kept = bench.picture(DXGI_FORMAT(R16_FLOAT as i32), [LOW; 2], |_, _| 0u16);
    let turned = |from, to| unsafe { bench.list.ResourceBarrier(&[crate::host::transition(&kept, from, to)]) };
    turned(AT_REST, D3D12_RESOURCE_STATE_COPY_DEST);
    hit::for_test::copies(&bench.list, &kept);
    turned(D3D12_RESOURCE_STATE_COPY_DEST, AT_REST);
    let bytes = bench.read_bytes(&[(&kept, 2)]).remove(0);
    let reaches: Vec<f64> = bytes.chunks_exact(2).map(|b| half(u16::from_le_bytes([b[0], b[1]])).into()).collect();
    let on_the_mirror = || (0..LOW).flat_map(|y| (0..LOW / 2 - 1).map(move |x| (x, y)));
    [0.0, ASIDE].map(|aside| {
        let off = |(x, y)| (reaches[(y * LOW + x) as usize] / to_the_wall(x, y, aside) - 1.0).abs();
        100.0 * on_the_mirror().map(off).sum::<f64>() / on_the_mirror().count() as f64
    })
}

fn lit(role: &str) {
    let scene = Lit::new();
    crate::pipeline::wait_until_all_made();
    scene.known();
    if reconstructs(role) {
        scene.resolves();
    }
    MOVES_FOR_TEST.set(|_, _| Vec::new()).expect("set once");
    if role != TOLD_APART {
        CAMERA_FOR_TEST.set(a_step_aside).expect("set once");
    }
    let host = crate::host::host().expect("a card");
    scene.begun();
    let (card, heap) = (Card::new(host), heap_of(START as u64, LEN));
    let said = |image: u64| {
        let aside = [LIGHT, GLOSS, MIRROR].map(|of| scene.aside(of, image).map_or("elsewhere".to_owned(), |by| by.to_string()));
        let word = |at: u64| read_back(host, &card, &heap.buffer, heap.offset_in(START as u64 + at).expect("inside"), 1)[0];
        let runs = [word(COUNTED_BY[0]) / LANES_IN_A_GROUP, word(COUNTED_BY[1]) / (2 * LANES_IN_A_GROUP)];
        println!("image {image} ends with sums {} after {} and {} launches", aside.join(" "), runs[0], runs[1]);
        assert!(role != AT_EVERY_POINT || scene.left_as_given(SAID), "a note is written where the title's launch writes none");
        if reconstructs(role) {
            let [title, middle] = to_the_wall_as_kept(host);
            println!("image {image} says how far: {title:.2} {middle:.2}");
        }
    };
    scene.images.all(|list, image| scene.recorded(list, image, role), said);
    host.log_messages();
}

#[test]
fn the_light_the_rays_bring_goes_with_the_camera_and_is_traced_once() {
    if let Some((role, _)) = role() {
        lit(&role);
        return;
    }
    let roles = [ONCE, TRACED_AGAIN, CARRIED, TRACED_TWICE, NOT_FOLLOWED, TOLD_APART, TAKEN_BACK, AT_EVERY_POINT, SIDE_BY_SIDE];
    let told = told_by("lit::the_light_the_rays_bring_goes_with_the_camera_and_is_traced_once", roles);
    let wanted = |carried: &dyn Fn(u64) -> bool, runs: &dyn Fn(u64) -> [u64; 2]| -> Vec<String> {
        let of = |image: u64| {
            let [ground, mirrors] = (1..=image).map(runs).fold([0; 2], |sum, runs| [sum[0] + runs[0], sum[1] + runs[1]]);
            let aside = if carried(image) { LEFT_OF_IT } else { 0 };
            format!("{aside} {aside} {aside} after {ground} and {mirrors} launches")
        };
        (1..=ONE_AT_A_TIME).chain([IMAGES]).map(of).collect()
    };
    let apart = |image: u64| APART_IN.contains(&image);
    let once_its_room_has_grown = |image: u64| image > 1;
    let each = [
        wanted(&|_| false, &|_| [1, 1]),
        wanted(&|_| false, &|_| [2, 2]),
        wanted(&|_| true, &|_| [1, 1]),
        wanted(&|image| !apart(image), &|image| if apart(image) { [2, 4] } else { [1, 1] }),
        wanted(&|image| !apart(image), &|image| if apart(image) { [2, 2] } else { [1, 1] }),
        wanted(&|_| false, &|_| [2, 2]),
        wanted(&|image| !apart(image), &|image| if apart(image) { [2, 2] } else { [1, 1] }),
        wanted(&once_its_room_has_grown, &|image| if once_its_room_has_grown(image) { [1, 1] } else { [2, 2] }),
        wanted(&|_| true, &|_| [1, 1]),
    ];
    for ((role, told), wanted) in roles.iter().zip(&told).zip(&each) {
        assert_eq!(&ends(told), wanted, "{role}");
        without_a_fault(told);
    }
    let again = IMAGES + 1;
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, again, again, again, again, again, again, again, again]);
    let counted = |told: &String| told.contains(" points an image that come into view lit as what is beside them");
    assert_eq!(told.each_ref().map(counted), [false, false, true, true, true, false, true, true, true]);
}

#[test]
fn how_far_what_the_mirrors_show_is_goes_with_them_for_ray_reconstruction() {
    if let Some((role, _)) = role() {
        lit(&role);
        return;
    }
    let test = "lit::how_far_what_the_mirrors_show_is_goes_with_them_for_ray_reconstruction";
    let told = told_by(test, [RECONSTRUCTED, AS_THE_TITLE_SAW]);
    let off = told.each_ref().map(|told| {
        let said = |line: &str| line.split_once(" says how far: ")?.1.split_once(' ').map(|(title, middle)| [title, middle].map(str::parse));
        told.lines().filter_map(said).map(|off| off.map(|off| off.expect("a number"))).collect::<Vec<[f64; 2]>>()
    });
    println!("== how far off, seen by the title's image and by the one in the middle: carried over {:?}, left {:?}", off[0], off[1]);
    for (told, off) in told.iter().zip(&off) {
        assert!(upscaled::faults(told).is_empty(), "{told}");
        assert_eq!((images_drawn_again(told), off.len()), (IMAGES + 1, ONE_AT_A_TIME as usize + 1));
    }
    let [moved, left] = off;
    assert!(left.iter().all(|&[title, middle]| title < 0.1 && middle > 10.0), "{left:?}");
    assert!(moved.iter().zip(&left).all(|([title, middle], left)| *title > 10.0 && *middle < 0.5 * left[1]), "{moved:?}");
}
