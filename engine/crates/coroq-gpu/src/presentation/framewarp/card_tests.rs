// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::input::{self, Input, MouseAnchor};
use super::pose::tests::yaw_view;
use super::pose::{Motion, Stamp};
use super::warp::{Context, Outcome, Prepare, READ, Record, WAITING, WAITING_WITH_THE_MIDDLE, texture};
use crate::host::{Host, transition};
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

pub(super) const WIDE: usize = 640;
pub(super) const HIGH: usize = 360;
pub(super) const SIZE: [u32; 2] = [WIDE as u32, HIGH as u32];
const PITCH: u32 = 4 * SIZE[0];
const SIGN: [Range<usize>; 2] = [40..200, 60..120];
const LEAST_PIXELS: f64 = 3.0;
const MOVED: [i32; 2] = [9, 3];

pub(super) type Picture = Vec<[f64; 3]>;

fn drawn(at: f64) -> Picture {
    let wave = |x: usize, y: usize, c: f64| 0.45 + 0.4 * (at + x as f64 * 0.13 * (c + 1.0) + y as f64 * 0.07 * (3.0 - c)).sin();
    (0..WIDE * HIGH).map(|n| std::array::from_fn(|c| wave(n % WIDE, n / WIDE, c as f64))).collect()
}

pub(super) fn in_the_sign(n: usize) -> bool {
    SIGN[0].contains(&(n % WIDE)) && SIGN[1].contains(&(n / WIDE))
}

fn bits(format: DXGI_FORMAT) -> u32 {
    if format == DXGI_FORMAT_R10G10B10A2_UNORM { 10 } else { 8 }
}

pub(super) fn packed(picture: &Picture, format: DXGI_FORMAT) -> Vec<u32> {
    let bits = bits(format);
    let most = f64::from((1u32 << bits) - 1);
    picture
        .iter()
        .map(|texel| texel.iter().enumerate().fold(!0 << (3 * bits), |word, (c, v)| word | ((v * most).round() as u32) << (c as u32 * bits)))
        .collect()
}

pub(super) fn unpacked(words: &[u32], format: DXGI_FORMAT) -> Picture {
    let bits = bits(format);
    let most = (1u32 << bits) - 1;
    words.iter().map(|word| std::array::from_fn(|c| f64::from(word >> (c as u32 * bits) & most) / f64::from(most))).collect()
}

fn between(picture: &Picture, [u, v]: [f64; 2]) -> [f64; 3] {
    let (x, y) = ((u * WIDE as f64 - 0.5).max(0.0), (v * HIGH as f64 - 0.5).max(0.0));
    let (left, top) = ((x as usize).min(WIDE - 1), (y as usize).min(HIGH - 1));
    let (right, below) = ((left + 1).min(WIDE - 1), (top + 1).min(HIGH - 1));
    let (fx, fy) = (x.fract(), y.fract());
    let texel = |x: usize, y: usize, c: usize| picture[y * WIDE + x][c];
    std::array::from_fn(|c| {
        (texel(left, top, c) * (1.0 - fx) + texel(right, top, c) * fx) * (1.0 - fy)
            + (texel(left, below, c) * (1.0 - fx) + texel(right, below, c) * fx) * fy
    })
}

fn mirrored(picture: &Picture, from: [f64; 2]) -> [f64; 3] {
    let beyond = from.iter().map(|v| (v - v.clamp(0.0, 1.0)).abs()).fold(0.0, f64::max);
    let reach = (beyond * 0.65 * HIGH as f64).min(64.0);
    let back = |v: f64| if v < 0.0 { -v } else if v > 1.0 { 2.0 - v } else { v };
    let mut mean = [0.0; 3];
    for (y, x) in (-1..=1).flat_map(|y| (-1..=1).map(move |x| (y, x))) {
        let at = [back(from[0]) + f64::from(x) * reach / WIDE as f64, back(from[1]) + f64::from(y) * reach / HIGH as f64];
        let weight = f64::from((2 - i32::abs(x)) * (2 - i32::abs(y))) / 16.0;
        let texel = between(picture, at.map(back));
        (0..3).for_each(|c| mean[c] += weight * texel[c]);
    }
    mean
}

pub(super) struct Bench<'a> {
    host: &'a Host,
    queue: ID3D12CommandQueue,
    pub(super) list: ID3D12GraphicsCommandList,
    held: Vec<ID3D12Resource>,
}

impl<'a> Bench<'a> {
    pub(super) fn new(host: &'a Host) -> Self {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        unsafe {
            let queue = host.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() }).expect("a queue");
            let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(kind).expect("an allocator");
            let list = host.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            Self { host, queue, list, held: Vec::new() }
        }
    }

    pub(super) fn holds(&mut self, picture: &ID3D12Resource) {
        self.held.push(picture.clone());
    }

    pub(super) fn buffer(&mut self, kind: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: u64::from(PITCH) * u64::from(SIZE[1]),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        unsafe { self.host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.expect("a buffer");
        let made = made.expect("a buffer");
        self.held.push(made.clone());
        made
    }

    pub(super) fn copy(&self, to: (&ID3D12Resource, bool), from: (&ID3D12Resource, bool), format: DXGI_FORMAT) {
        let place = |(resource, in_rows): (&ID3D12Resource, bool)| D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(resource) },
            Type: if in_rows { D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT } else { D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX },
            Anonymous: if in_rows {
                D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: SIZE[0], Height: SIZE[1], Depth: 1, RowPitch: PITCH },
                    },
                }
            } else {
                D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 }
            },
        };
        unsafe { self.list.CopyTextureRegion(&place(to), 0, 0, 0, &place(from), None) };
    }

    pub(super) fn picture(&mut self, words: &[u32], format: DXGI_FORMAT) -> ID3D12Resource {
        let rows = self.buffer(D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ);
        let made = texture(SIZE, format, false, D3D12_RESOURCE_STATE_COPY_DEST).expect("a picture");
        unsafe {
            let mut data = std::ptr::null_mut();
            rows.Map(0, None, Some(&mut data)).expect("mapped");
            std::slice::from_raw_parts_mut(data.cast::<u32>(), words.len()).copy_from_slice(words);
            rows.Unmap(0, None);
        }
        self.copy((&made, false), (&rows, true), format);
        unsafe { self.list.ResourceBarrier(&[transition(&made, D3D12_RESOURCE_STATE_COPY_DEST, READ)]) };
        self.held.push(made.clone());
        made
    }

    pub(super) fn done(&self) {
        unsafe {
            self.list.Close().expect("closed");
            let fence: ID3D12Fence = self.host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            self.queue.ExecuteCommandLists(&[Some(self.list.cast::<ID3D12CommandList>().expect("a list"))]);
            self.queue.Signal(&fence, 1).expect("a signal");
            fence.SetEventOnCompletion(1, HANDLE::default()).expect("done");
            self.host.device.GetDeviceRemovedReason().expect("the card still there");
        }
    }
}

pub(super) fn mouse(time_us: u64, mouse: [i32; 2]) -> Input {
    let anchor = MouseAnchor { time_us, counts: [0; 2], epoch: 1, gain: [0.002; 2], ..MouseAnchor::default() };
    Input { time_us, mouse_us: time_us, mouse, anchor, gameplay: true, ..Input::default() }
}

fn turns_a_picture(host: &Host, format: DXGI_FORMAT) {
    let mut bench = Bench::new(host);
    let bare = drawn(0.0);
    let half = drawn(1.0);
    let signed: Picture = bare.iter().enumerate().map(|(n, &texel)| if in_the_sign(n) { [1.0; 3] } else { texel }).collect();
    let [bare, half, signed] = [bare, half, signed].map(|picture| packed(&picture, format));
    let [captured, generated, shown] = [&bare, &half, &signed].map(|words| bench.picture(words, format));
    let depth = texture(SIZE, DXGI_FORMAT_R32_FLOAT, false, READ).expect("a depth");
    let mut context = Context::new(host, SIZE, format, DXGI_FORMAT_R32_FLOAT, false, WAITING).expect("Frame Warp on this card");

    input::set_input_source(|| mouse(input::now_us(), MOVED));
    input::now_us();
    std::thread::sleep(Duration::from_millis(40));
    let now = input::now_us();
    let stamp = |yaw: f64, time_us: u64| Stamp { view: yaw_view(yaw), input: mouse(time_us, [0; 2]) };
    let motion = Motion::new(stamp(0.0, now - 16_000), stamp(0.03, now), &mut [0.0; 2], false);
    std::thread::sleep(Duration::from_millis(8));
    let prepare = Prepare {
        captured: &captured,
        captured_rest: Some(READ),
        shown: &shown,
        depth: &depth,
        render: SIZE,
        motion: &motion,
        inverted: true,
    };
    let frame = context.prepare(host, &bench.list, &prepare);
    let mut read = Vec::new();
    for (generated, fraction, source) in [(None, 1.0, &bare), (Some(&generated), 0.5, &half)] {
        let record = Record {
            frame,
            shown: &shown,
            rest: None,
            generated,
            depth: &depth,
            render: SIZE,
            motion: &motion,
            fraction,
            inverted: true,
            stretch: false,
        };
        let list = bench.list.clone();
        let Outcome::Warped(done) = context.record(host, &list, &record) else {
            panic!("the picture is not turned");
        };
        assert_eq!(done.format, format, "a card that samples and stores the picture's own format");
        let rows = bench.buffer(D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
        bench.copy((&rows, true), (&done.output, false), format);
        read.push((rows, done.prediction, source));
    }
    bench.done();

    for (rows, prediction, source) in read {
        let words = unsafe {
            let mut data = std::ptr::null_mut();
            rows.Map(0, None, Some(&mut data)).expect("mapped");
            std::slice::from_raw_parts(data.cast::<u32>(), WIDE * HIGH).to_vec()
        };
        let (seen, source) = (unpacked(&words, format), unpacked(source, format));
        let most = 2.5 / f64::from((1u32 << bits(format)) - 1) + 0.002;
        let m = prediction.matrices[0];
        let (mut compared, mut beyond, mut furthest) = (0, 0, 0.0f64);
        for (n, texel) in seen.iter().enumerate() {
            if in_the_sign(n) {
                assert_eq!(words[n], signed[n], "the interface at {}, {}", n % WIDE, n / WIDE);
                continue;
            }
            let uv = [(n % WIDE) as f64 + 0.5, (n / WIDE) as f64 + 0.5];
            let uv = [uv[0] / WIDE as f64, uv[1] / HIGH as f64];
            let clip: [f64; 4] = std::array::from_fn(|j| (uv[0] * 2.0 - 1.0) * f64::from(m[0][j]) + (1.0 - uv[1] * 2.0) * f64::from(m[1][j]) + f64::from(m[3][j]));
            let from = [clip[0] / clip[3] * 0.5 + 0.5, 0.5 - clip[1] / clip[3] * 0.5];
            if from.iter().any(|v| !(0.0..=1.0).contains(v)) {
                beyond += 1;
                let wanted = mirrored(&source, from);
                let apart = texel.iter().zip(wanted).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
                assert!(apart <= most, "past the edge, {}, {}: {texel:?}, not {wanted:?} of {from:?}", n % WIDE, n / WIDE);
                continue;
            }
            compared += 1;
            furthest = furthest.max(((from[0] - uv[0]) * WIDE as f64).hypot((from[1] - uv[1]) * HIGH as f64));
            let wanted = between(&source, from);
            let apart = texel.iter().zip(wanted).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            assert!(apart <= most, "{}, {}: {texel:?}, not {wanted:?} of {from:?}", n % WIDE, n / WIDE);
        }
        println!("{:.2} degrees, {furthest:.1} pixels at most, {compared} pixels compared, {beyond} past the edge", prediction.degrees);
        assert!(furthest > LEAST_PIXELS && compared > WIDE * HIGH * 3 / 4, "{furthest:.1} pixels, {compared} compared");
        assert!(beyond > 2 * HIGH, "{beyond} past the edge");
    }
}

static STOOD: AtomicU64 = AtomicU64::new(0);

fn shown_after_the_next(host: &Host, alike: bool, waiting: usize, already: u64) -> Vec<Vec<u32>> {
    const IMAGES: u64 = 5;
    let format = DXGI_FORMAT_R8G8B8A8_UNORM;
    let mut bench = Bench::new(host);
    let words: Vec<Vec<u32>> = (0..2 * IMAGES).map(|n| packed(&drawn(n as f64 * 0.7), format)).collect();
    let pictures: Vec<ID3D12Resource> = words.iter().map(|words| bench.picture(words, format)).collect();
    let depth = texture(SIZE, DXGI_FORMAT_R32_FLOAT, false, READ).expect("a depth");
    let mut context = Context::new(host, SIZE, format, DXGI_FORMAT_R32_FLOAT, false, waiting).expect("Frame Warp on this card");
    let start = STOOD.load(Relaxed);
    let at = |frame: u64| Stamp { view: yaw_view(0.01 * frame as f64), input: mouse(start + 25_000 * frame, [2 * frame as i32, 0]) };
    let motion = |frame: u64| Motion::new(at(frame - 1), at(frame), &mut [0.0; 2], false).alike(alike);
    let list = bench.list.clone();
    let prepare = |context: &mut Context, frame: u64| {
        let of = pictures.get(2 * frame as usize - 2..).expect("the pictures of an image");
        let prepare = Prepare {
            captured: &of[0],
            captured_rest: Some(READ),
            shown: &of[0],
            depth: &depth,
            render: SIZE,
            motion: &motion(frame),
            inverted: true,
        };
        assert_eq!(context.prepare(host, &list, &prepare), frame);
    };
    let mut read = Vec::new();
    let mut show = |context: &mut Context, bench: &mut Bench, frame: u64| {
        let of = pictures.get(2 * frame as usize - 2..).expect("the pictures of an image");
        for (nth, (generated, fraction)) in [(Some(&of[1]), 0.5), (None, 1.0)].into_iter().enumerate() {
            STOOD.store(start + 25_000 * (frame + 1) + 12_000 * nth as u64, Relaxed);
            let record = Record {
                frame,
                shown: &of[0],
                rest: None,
                generated,
                depth: &depth,
                render: SIZE,
                motion: &motion(frame),
                fraction,
                inverted: true,
                stretch: false,
            };
            let Outcome::Warped(done) = context.record(host, &list, &record) else {
                panic!("picture {nth} of image {frame} is not turned");
            };
            let rows = bench.buffer(D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
            bench.copy((&rows, true), (&done.output, false), format);
            read.push(rows);
        }
    };
    let mut prepared = 0;
    for frame in 1..=IMAGES {
        while prepared < (frame + already).min(IMAGES) {
            prepared += 1;
            prepare(&mut context, prepared);
        }
        show(&mut context, &mut bench, frame);
    }
    bench.done();
    STOOD.store(start, Relaxed);
    read.iter()
        .map(|rows| unsafe {
            let mut data = std::ptr::null_mut();
            rows.Map(0, None, Some(&mut data)).expect("mapped");
            std::slice::from_raw_parts(data.cast::<u32>(), WIDE * HIGH).to_vec()
        })
        .collect()
}

#[test]
fn the_pictures_of_an_image_are_the_same_once_the_next_ones_are_prepared() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_pictures_of_an_image_are_the_same_once_the_next_ones_are_prepared", true);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    input::set_input_source(|| mouse(STOOD.load(Relaxed), [11, 2]));
    STOOD.store(1_000_000, Relaxed);
    for alike in [true, false] {
        let before = shown_after_the_next(host, alike, WAITING, 0);
        assert_eq!(before.len(), 10);
        for waiting in [WAITING, WAITING_WITH_THE_MIDDLE] {
            let after = shown_after_the_next(host, alike, waiting, waiting as u64 - 1);
            for (n, (before, after)) in before.iter().zip(&after).enumerate() {
                let apart = before.iter().zip(after).filter(|(a, b)| a != b).count();
                assert_eq!(apart, 0, "picture {n}: {apart} pixels are not the same, alike: {alike}, {waiting} waiting");
            }
        }
    }
}

const COUNT: f64 = 0.000_02;
const DECOR_FROM: f64 = -0.9;
const DECOR_ACROSS: f64 = 2.6;
const FINER_BY: f64 = 16.0;
const CLEAR_OF_A_FOLD: Range<f64> = 0.15..0.85;
pub(super) const TURNED_AT: u64 = 2_000_000;

pub(super) static HAND: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
struct Turn {
    alike: bool,
    every_us: u64,
    pictures: u64,
    degrees_a_second: f64,
    first_shown_us: u64,
}

pub(super) fn taken_at(time_us: u64) -> f64 {
    f64::from(hand(0, time_us).anchor.counts[0]) * COUNT
}

pub(super) fn hand(time_us: u64, taken_us: u64) -> Input {
    let at = |us: u64| (us.saturating_sub(TURNED_AT) as f64 / 1e6 * f64::from_bits(HAND.load(Relaxed)) / COUNT) as i32;
    let anchor = MouseAnchor { time_us: taken_us, counts: [at(taken_us), 0], epoch: 1, gain: [COUNT; 2], ..MouseAnchor::default() };
    Input { time_us, mouse_us: time_us, mouse: [at(time_us), 0], anchor, gameplay: true, ..Input::default() }
}

fn across(x: usize) -> f64 {
    ((x as f64 + 0.5) / WIDE as f64 * 2.0 - 1.0) * (16.0 / 9.0) * 30.0_f64.to_radians().tan()
}

fn of_the_row(y: usize) -> f64 {
    (y as f64 - HIGH as f64 / 2.0) * 0.000_1
}

pub(super) fn decor(yaw: f64) -> Picture {
    let at = |n: usize| (yaw - across(n % WIDE).atan() + of_the_row(n / WIDE) - DECOR_FROM) / DECOR_ACROSS;
    (0..WIDE * HIGH).map(|n| [at(n), folded(at(n) * FINER_BY), 0.25]).collect()
}

fn folded(at: f64) -> f64 {
    let into = at.rem_euclid(2.0);
    if into > 1.0 { 2.0 - into } else { into }
}

fn finer([coarse, fine, _]: [f64; 3]) -> Option<f64> {
    let fold = (coarse * FINER_BY).floor();
    let into = if fold.rem_euclid(2.0) == 1.0 { 1.0 - fine } else { fine };
    CLEAR_OF_A_FOLD.contains(&fine).then_some((fold + into) / FINER_BY)
}

pub(super) fn looked_at(picture: &Picture) -> (f64, usize) {
    let rows = HIGH / 2 - 60..HIGH / 2 + 60;
    let yaw_of = |at: f64, x: usize, y: usize| at * DECOR_ACROSS + DECOR_FROM + across(x).atan() - of_the_row(y);
    let coarse = |x: usize, y: usize| yaw_of(picture[y * WIDE + x][0], x, y);
    let yaws: Vec<f64> = (0..WIDE).map(|x| rows.clone().map(|y| coarse(x, y)).sum::<f64>() / rows.len() as f64).collect();
    let texels = rows.flat_map(|y| (WIDE / 4..WIDE * 3 / 4).map(move |x| (x, y)));
    let read: Vec<f64> = texels.filter_map(|(x, y)| Some(yaw_of(finer(picture[y * WIDE + x])?, x, y))).collect();
    let yaw = read.iter().sum::<f64>() / read.len() as f64;
    (yaw.to_degrees(), yaws.iter().filter(|other| (*other - yaw).abs().to_degrees() > 0.2).count())
}

#[test]
fn the_decor_tells_the_turn_to_a_thousandth_of_a_degree() {
    let format = DXGI_FORMAT_R10G10B10A2_UNORM;
    let kept = |picture: &Picture| unpacked(&packed(picture, format), format);
    for degrees in (0..60).map(|n| f64::from(n) * 0.217 - 3.0) {
        let picture = kept(&decor(degrees.to_radians()));
        let dimmed = kept(&picture.iter().map(|texel| texel.map(|part| part * 0.75)).collect());
        let lit_again = dimmed.iter().map(|texel| texel.map(|part| part / 0.75)).collect();
        for (picture, which) in [(&picture, "as drawn"), (&lit_again, "dimmed, then read")] {
            let (read, without_decor) = looked_at(picture);
            assert!((read - degrees).abs() < 0.001 && without_decor == 0, "{degrees} {which}: {read}, {without_decor} columns");
        }
    }
}

fn turned_pictures(host: &Host, turn: Turn, images: u64) -> Vec<(f64, usize)> {
    let format = DXGI_FORMAT_R10G10B10A2_UNORM;
    HAND.store(turn.degrees_a_second.to_radians().to_bits(), Relaxed);
    let depth = texture(SIZE, DXGI_FORMAT_R32_FLOAT, false, READ).expect("a depth");
    let mut context = Context::new(host, SIZE, format, DXGI_FORMAT_R32_FLOAT, false, WAITING).expect("Frame Warp on this card");
    let mut omega = [0.0; 2];
    let recorded = |n: u64| TURNED_AT + 100_000 + n * turn.every_us;
    let yaw = |n: u64| taken_at(recorded(n) - 6_000);
    let stamp = |n: u64| Stamp { view: yaw_view(yaw(n)), input: hand(recorded(n), recorded(n) - 6_000) };
    let mut seen = Vec::new();
    for n in 1..=images {
        let mut bench = Bench::new(host);
        let motion = Motion::new(stamp(n - 1), stamp(n), &mut omega, n == 1).alike(turn.alike);
        let own = |nth: u64| yaw(n - 1) + (yaw(n) - yaw(n - 1)) * nth as f64 / turn.pictures as f64;
        let drawn: Vec<ID3D12Resource> = (1..=turn.pictures).map(|nth| bench.picture(&packed(&decor(own(nth)), format), format)).collect();
        let title = drawn.last().expect("the title's picture");
        let prepare = Prepare {
            captured: title,
            captured_rest: Some(READ),
            shown: title,
            depth: &depth,
            render: SIZE,
            motion: &motion,
            inverted: true,
        };
        let frame = context.prepare(host, &bench.list, &prepare);
        let mut read = Vec::new();
        for nth in 1..=turn.pictures {
            STOOD.store(recorded(n) + turn.first_shown_us + (nth - 1) * turn.every_us / turn.pictures, Relaxed);
            let kept = nth == turn.pictures;
            let record = Record {
                frame,
                shown: title,
                rest: None,
                generated: (!kept).then(|| &drawn[nth as usize - 1]),
                depth: &depth,
                render: SIZE,
                motion: &motion,
                fraction: nth as f64 / turn.pictures as f64,
                inverted: true,
                stretch: false,
            };
            let list = bench.list.clone();
            let shown = match context.record(host, &list, &record) {
                Outcome::Warped(done) => done.output,
                Outcome::Still => title.clone(),
                Outcome::Missed => panic!("picture {nth} of image {n} is missed"),
            };
            let rows = bench.buffer(D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
            bench.copy((&rows, true), (&shown, false), format);
            read.push(rows);
        }
        bench.done();
        for rows in read {
            let words = unsafe {
                let mut data = std::ptr::null_mut();
                rows.Map(0, None, Some(&mut data)).expect("mapped");
                std::slice::from_raw_parts(data.cast::<u32>(), WIDE * HIGH).to_vec()
            };
            seen.push(looked_at(&unpacked(&words, format)));
        }
    }
    seen
}

#[test]
fn a_turning_camera_moves_the_decor_the_same_way_at_every_picture_shown() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_turning_camera_moves_the_decor_the_same_way_at_every_picture_shown", true);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    input::set_input_source(|| hand(STOOD.load(Relaxed), STOOD.load(Relaxed).saturating_sub(9_000)));
    for (every_us, pictures, degrees_a_second, first_shown_us, was_uneven) in [
        (33_333, 2, 10.0, 115_000, true),
        (33_333, 2, 60.0, 60_000, true),
        (33_333, 4, 120.0, 60_000, true),
        (16_667, 3, 60.0, 60_000, false),
    ] {
        let turn = Turn { alike: true, every_us, pictures, degrees_a_second, first_shown_us };
        let even = degrees_a_second * every_us as f64 / 1e6 / pictures as f64;
        let [now, before] = [true, false].map(|alike| {
            let seen = turned_pictures(host, Turn { alike, ..turn }, 10);
            let settled = &seen[5 * pictures as usize..];
            let steps: Vec<f64> = settled.windows(2).map(|two| (two[1].0 - two[0].0) / even).collect();
            let uncovered: Vec<usize> = settled.iter().map(|one| one.1).collect();
            println!(
                "{pictures}x, {degrees_a_second:.0} degrees a second, first shown after {} ms, {}: steps {:.2?}, columns without decor {:?}",
                first_shown_us / 1000,
                if alike { "alike" } else { "as before" },
                &steps[..2 * pictures as usize],
                &uncovered[..2 * pictures as usize],
            );
            (steps, uncovered)
        });
        assert!(now.0.iter().all(|step| (0.5..=2.0).contains(step)), "{:.2?}", now.0);
        assert!(!was_uneven || before.0.iter().any(|step| !(0.5..=2.0).contains(step)), "{:.2?}", before.0);
        let widest = |of: &[usize]| of.iter().copied().max().unwrap_or(0);
        assert!(widest(&now.1) <= widest(&before.1) + 2, "{:?}, {:?} before", now.1, before.1);
    }
}

fn on(host: &Host) {
    for format in [DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R10G10B10A2_UNORM] {
        turns_a_picture(host, format);
    }
}

#[test]
fn a_late_turn_moves_the_picture_and_leaves_the_interface_in_place() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_late_turn_moves_the_picture_and_leaves_the_interface_in_place", true);
    }
    crate::host::install_warp();
    on(crate::host::host().expect("the software card"));
}

#[test]
#[ignore = "opens a card of this PC, the one of COROQ_PREFERRED_PCI=vendor:device"]
fn a_late_turn_moves_the_picture_on_a_card_of_this_pc() {
    on(crate::host::host().expect("a card"));
}
