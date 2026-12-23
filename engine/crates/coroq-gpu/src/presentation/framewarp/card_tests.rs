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
use super::warp::{Context, Outcome, Prepare, READ, Record, texture};
use crate::host::{Host, transition};
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const WIDE: usize = 640;
const HIGH: usize = 360;
const SIZE: [u32; 2] = [WIDE as u32, HIGH as u32];
const PITCH: u32 = 4 * SIZE[0];
const SIGN: [Range<usize>; 2] = [40..200, 60..120];
const LEAST_PIXELS: f64 = 3.0;
const MOVED: [i32; 2] = [9, 3];

type Picture = Vec<[f64; 3]>;

fn drawn(at: f64) -> Picture {
    let wave = |x: usize, y: usize, c: f64| 0.45 + 0.4 * (at + x as f64 * 0.13 * (c + 1.0) + y as f64 * 0.07 * (3.0 - c)).sin();
    (0..WIDE * HIGH).map(|n| std::array::from_fn(|c| wave(n % WIDE, n / WIDE, c as f64))).collect()
}

fn in_the_sign(n: usize) -> bool {
    SIGN[0].contains(&(n % WIDE)) && SIGN[1].contains(&(n / WIDE))
}

fn bits(format: DXGI_FORMAT) -> u32 {
    if format == DXGI_FORMAT_R10G10B10A2_UNORM { 10 } else { 8 }
}

fn packed(picture: &Picture, format: DXGI_FORMAT) -> Vec<u32> {
    let bits = bits(format);
    let most = f64::from((1u32 << bits) - 1);
    picture
        .iter()
        .map(|texel| texel.iter().enumerate().fold(!0 << (3 * bits), |word, (c, v)| word | ((v * most).round() as u32) << (c as u32 * bits)))
        .collect()
}

fn unpacked(words: &[u32], format: DXGI_FORMAT) -> Picture {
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

struct Bench<'a> {
    host: &'a Host,
    queue: ID3D12CommandQueue,
    list: ID3D12GraphicsCommandList,
    held: Vec<ID3D12Resource>,
}

impl<'a> Bench<'a> {
    fn new(host: &'a Host) -> Self {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        unsafe {
            let queue = host.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() }).expect("a queue");
            let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(kind).expect("an allocator");
            let list = host.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            Self { host, queue, list, held: Vec::new() }
        }
    }

    fn buffer(&mut self, kind: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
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

    fn copy(&self, to: (&ID3D12Resource, bool), from: (&ID3D12Resource, bool), format: DXGI_FORMAT) {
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

    fn picture(&mut self, words: &[u32], format: DXGI_FORMAT) -> ID3D12Resource {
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

    fn done(&self) {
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

fn mouse(time_us: u64, mouse: [i32; 2]) -> Input {
    let anchor = MouseAnchor { time_us, counts: [0; 2], epoch: 1, gain: [0.002; 2] };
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
    let mut context = Context::new(host, SIZE, format, DXGI_FORMAT_R32_FLOAT, false).expect("Frame Warp on this card");

    input::set_input_source(|| mouse(input::now_us(), MOVED));
    input::now_us();
    std::thread::sleep(Duration::from_millis(40));
    let now = input::now_us();
    let stamp = |yaw: f64, time_us: u64| Stamp { view: yaw_view(yaw), input: mouse(time_us, [0; 2]) };
    let motion = Motion { earlier: stamp(0.0, now - 16_000), current: stamp(0.03, now), omega: [0.0; 2], cut: false };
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
        let (mut compared, mut furthest) = (0, 0.0f64);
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
                continue;
            }
            compared += 1;
            furthest = furthest.max(((from[0] - uv[0]) * WIDE as f64).hypot((from[1] - uv[1]) * HIGH as f64));
            let wanted = between(&source, from);
            let apart = texel.iter().zip(wanted).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            assert!(apart <= most, "{}, {}: {texel:?}, not {wanted:?} of {from:?}", n % WIDE, n / WIDE);
        }
        println!("{:.2} degrees, {furthest:.1} pixels at most, {compared} pixels compared", prediction.degrees);
        assert!(furthest > LEAST_PIXELS && compared > WIDE * HIGH * 3 / 4, "{furthest:.1} pixels, {compared} compared");
    }
}

static STOOD: AtomicU64 = AtomicU64::new(0);

fn shown_around_the_next(host: &Host, next_first: bool) -> Vec<Vec<u32>> {
    let format = DXGI_FORMAT_R8G8B8A8_UNORM;
    let mut bench = Bench::new(host);
    let words: Vec<Vec<u32>> = (0..6).map(|n| packed(&drawn(f64::from(n) * 0.7), format)).collect();
    let pictures: Vec<ID3D12Resource> = words.iter().map(|words| bench.picture(words, format)).collect();
    let depth = texture(SIZE, DXGI_FORMAT_R32_FLOAT, false, READ).expect("a depth");
    let mut context = Context::new(host, SIZE, format, DXGI_FORMAT_R32_FLOAT, false).expect("Frame Warp on this card");
    let start = STOOD.load(Relaxed);
    let at = |frame: u64| Stamp { view: yaw_view(0.01 * frame as f64), input: mouse(start + 25_000 * frame, [2 * frame as i32, 0]) };
    let motion = |frame: u64| Motion { earlier: at(frame - 1), current: at(frame), omega: [0.0; 2], cut: false };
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
    prepare(&mut context, 1);
    for frame in 1..3 {
        if next_first {
            prepare(&mut context, frame + 1);
        }
        show(&mut context, &mut bench, frame);
        if !next_first {
            prepare(&mut context, frame + 1);
        }
    }
    show(&mut context, &mut bench, 3);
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
fn the_pictures_of_an_image_are_the_same_once_the_next_is_prepared() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_pictures_of_an_image_are_the_same_once_the_next_is_prepared", true);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    input::set_input_source(|| mouse(STOOD.load(Relaxed), [11, 2]));
    STOOD.store(1_000_000, Relaxed);
    let [before, after] = [false, true].map(|next_first| shown_around_the_next(host, next_first));
    assert_eq!(before.len(), 6);
    for (n, (before, after)) in before.iter().zip(&after).enumerate() {
        let apart = before.iter().zip(after).filter(|(a, b)| a != b).count();
        assert_eq!(apart, 0, "picture {n}: {apart} pixels are not the same");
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
