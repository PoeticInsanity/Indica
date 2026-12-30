// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Foundation::HANDLE;
use windows::core::Interface;

use super::super::{Camera, copies_for_test, inputs_for_test, texture};
use super::*;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

pub(in crate::presentation::framegen::dlssfg) const WIDE: usize = 256;
pub(in crate::presentation::framegen::dlssfg) const HIGH: usize = 144;
pub(in crate::presentation::framegen::dlssfg) const SIZE: [u32; 2] = [WIDE as u32, HIGH as u32];
const PITCH: usize = 4 * WIDE;
const BLOCK: usize = 16;
const OF_AN_OBJECT: [f64; 2] = [7.0, -3.0];

pub(in crate::presentation::framegen::dlssfg) type Vectors = Vec<[f64; 2]>;

pub(in crate::presentation::framegen::dlssfg) fn half(v: f64) -> u16 {
    let bits = (v as f32).to_bits();
    let sign = (bits >> 16) as u16 & 0x8000;
    let power = (bits >> 23 & 0xff) as i32 - 112;
    match power {
        143 => sign | 0x7c00 | u16::from(v.is_nan()) << 9,
        31.. => sign | 0x7c00,
        ..1 => sign,
        _ => sign | (power as u16) << 10 | (bits >> 13 & 0x3ff) as u16,
    }
}

fn whole(h: u16) -> f64 {
    let (power, rest) = (i32::from(h >> 10 & 31), f64::from(h & 0x3ff));
    let size = match power {
        0 => rest * f64::from(-24).exp2(),
        31 => if rest == 0.0 { f64::INFINITY } else { f64::NAN },
        _ => (1024.0 + rest) * f64::from(power - 25).exp2(),
    };
    if h & 0x8000 == 0 { size } else { -size }
}

pub(in crate::presentation::framegen::dlssfg) fn camera(yaw: f64, x: f64) -> Camera {
    let (sin, cos) = (yaw.to_radians().sin() as f32, yaw.to_radians().cos() as f32);
    Camera {
        matrix: [[cos, 0.0, -sin, 0.0], [0.0, 1.0, 0.0, 0.0], [sin, 0.0, cos, 0.0], [x as f32, 0.0, 0.0, 1.0]],
        near: 0.1,
        far: 1000.0,
        fov_degrees: 1f32.to_degrees(),
        aspect: WIDE as f32 / HIGH as f32,
    }
}

pub(in crate::presentation::framegen::dlssfg) fn depth_at(n: usize) -> f64 {
    5.0 + (n % WIDE) as f64 * 0.1 + (n / WIDE) as f64 * 0.05
}

pub(in crate::presentation::framegen::dlssfg) struct Bench {
    host: &'static Host,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    sent: u64,
}

impl Bench {
    pub(in crate::presentation::framegen::dlssfg) fn run(&mut self, record: impl FnOnce(&ID3D12GraphicsCommandList)) {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        unsafe {
            let allocator: ID3D12CommandAllocator = self.host.device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList = self.host.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            record(&list);
            list.Close().expect("closed");
            self.queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            self.sent += 1;
            self.queue.Signal(&self.fence, self.sent).expect("a signal");
            self.fence.SetEventOnCompletion(self.sent, HANDLE::default()).expect("done");
            self.host.device.GetDeviceRemovedReason().expect("the card still there");
        }
    }

    fn rows(&self, kind: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: (PITCH * HIGH) as u64,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        unsafe { self.host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }
            .expect("a buffer");
        made.expect("a buffer")
    }

    fn copy(&mut self, to: (&ID3D12Resource, bool), from: (&ID3D12Resource, bool), format: DXGI_FORMAT) {
        let place = |(resource, in_rows): (&ID3D12Resource, bool)| D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(resource) },
            Type: if in_rows { D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT } else { D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX },
            Anonymous: if in_rows {
                let footprint =
                    D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: SIZE[0], Height: SIZE[1], Depth: 1, RowPitch: PITCH as u32 };
                D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: 0, Footprint: footprint } }
            } else {
                D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 }
            },
        };
        let (texture, state) = if to.1 { (from.0, D3D12_RESOURCE_STATE_COPY_SOURCE) } else { (to.0, D3D12_RESOURCE_STATE_COPY_DEST) };
        self.run(|list| unsafe {
            list.ResourceBarrier(&[transition(texture, INPUT_REST, state)]);
            list.CopyTextureRegion(&place(to), 0, 0, 0, &place(from), None);
            list.ResourceBarrier(&[transition(texture, state, INPUT_REST)]);
        });
    }

    pub(in crate::presentation::framegen::dlssfg) fn written(&mut self, texture: &ID3D12Resource, format: DXGI_FORMAT, words: &[u32]) {
        let rows = self.rows(D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ);
        unsafe {
            let mut data = std::ptr::null_mut();
            rows.Map(0, None, Some(&mut data)).expect("mapped");
            std::slice::from_raw_parts_mut(data.cast::<u32>(), words.len()).copy_from_slice(words);
            rows.Unmap(0, None);
        }
        self.copy((texture, false), (&rows, true), format);
    }

    pub(in crate::presentation::framegen::dlssfg) fn read(&mut self, texture: &ID3D12Resource, format: DXGI_FORMAT) -> Vec<u32> {
        let rows = self.rows(D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
        self.copy((&rows, true), (texture, false), format);
        unsafe {
            let mut data = std::ptr::null_mut();
            rows.Map(0, None, Some(&mut data)).expect("mapped");
            let words = std::slice::from_raw_parts(data.cast::<u32>(), WIDE * HIGH).to_vec();
            rows.Unmap(0, None);
            words
        }
    }
}

pub(in crate::presentation::framegen::dlssfg) fn still_world(now: &View, before: &View) -> Vectors {
    still_at(now, before, depth_at)
}

pub(in crate::presentation::framegen::dlssfg) fn still_at(now: &View, before: &View, far: impl Fn(usize) -> f64) -> Vectors {
    let m = now.clip_to_clip_of(before);
    (0..WIDE * HIGH)
        .map(|n| {
            let p = [(n % WIDE) as f64 + 0.5, (n / WIDE) as f64 + 0.5];
            let [w, h] = [WIDE as f64, HIGH as f64];
            let deep = now.to_clip[3][2] / far(n) - now.to_clip[2][2];
            let clip = [2.0 * p[0] / w - 1.0, 1.0 - 2.0 * p[1] / h, deep, 1.0];
            let [x, y, _, over] = std::array::from_fn(|j| (0..4).map(|i| clip[i] * m[i][j]).sum::<f64>());
            [(x / over * 0.5 + 0.5) * w - p[0], (0.5 - y / over * 0.5) * h - p[1]]
        })
        .collect()
}

pub(in crate::presentation::framegen::dlssfg) fn made(format: DXGI_FORMAT) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: WIDE as u64,
        Height: SIZE[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    texture(&desc, INPUT_REST).expect("a texture")
}

fn repaired(bench: &mut Bench, given: &Vectors, now: Camera, before: Camera) -> (Vec<u32>, Vec<u32>, [u32; COUNTED]) {
    let guides = [DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16_FLOAT].map(made);
    let inputs = inputs_for_test(copies_for_test(1, guides), SIZE, 1);
    let [now, before] = [now, before].map(|camera| View::of(&camera, &inputs).expect("a view"));
    let deep: Vec<u32> = (0..WIDE * HIGH)
        .map(|n| ((now.to_clip[3][2] / depth_at(n) - now.to_clip[2][2]) as f32).to_bits())
        .collect();
    let words: Vec<u32> = given.iter().map(|&[x, y]| u32::from(half(x)) | u32::from(half(y)) << 16).collect();
    bench.written(&inputs.copies.depth, DXGI_FORMAT_R32_FLOAT, &deep);
    bench.written(&inputs.copies.vectors, DXGI_FORMAT_R16G16_FLOAT, &words);
    let mut out = None;
    bench.run(|list| out = record_direct(list, &inputs, now, before));
    let out = bench.read(&out.expect("the vectors are repaired"), DXGI_FORMAT_R16G16_FLOAT);
    let counts = inputs.copies.repair.get().and_then(Option::as_ref).and_then(|scratch| scratch.counts.last_told());
    (words, out, counts.expect("the counts"))
}

fn pixels(word: u32) -> [f64; 2] {
    [whole(word as u16), whole((word >> 16) as u16)]
}

fn apart(word: u32, from: [f64; 2]) -> f64 {
    let [x, y] = pixels(word);
    (x - from[0]).hypot(y - from[1])
}

pub(in crate::presentation::framegen::dlssfg) fn bench() -> Bench {
    crate::host::install_warp();
    let host = crate::host::host().expect("the host");
    let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() };
    let queue = unsafe { host.device.CreateCommandQueue(&desc) }.expect("a queue");
    let fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    Bench { host, queue, fence, sent: 0 }
}

#[test]
fn what_the_model_is_given_is_written_as_it_is() {
    let name = "what_the_model_is_given_is_written_as_it_is";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let mut bench = bench();
    let formats = [DXGI_FORMAT_R16G16_FLOAT, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R8G8B8A8_UNORM];
    let words = [3u32, 5, 7].map(|k| (0..WIDE * HIGH).map(|n| (n as u32).wrapping_mul(k)).collect::<Vec<_>>());
    let textures = formats.map(|format| made(format));
    for ((texture, format), words) in textures.iter().zip(formats).zip(&words) {
        bench.written(texture, format, words);
    }
    let [vectors, depth, picture] = &textures;
    let given = [("vectors", vectors, INPUT_REST), ("depth", depth, INPUT_REST), ("picture", picture, INPUT_REST)];
    let device = bench.host.device.clone();
    let mut taken = None;
    bench.run(|list| taken = crate::diag::generation_snaps::record(&device, list, &given, "each=1".into()));
    let folder = std::env::temp_dir().join(format!("coroq-generation-snaps-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let line = crate::diag::generation_snaps::save(&taken.expect("taken"), 1, &folder);
    let mut said = line.split(' ');
    let name = said.next().expect("a name").to_owned();
    let read = |part: &str| std::fs::read(folder.join(format!("{name}-{part}")));
    let bytes = |words: &[u32]| words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<_>>();
    let found = [read("vectors.raw"), read("depth.raw"), read("picture.png")];
    std::fs::remove_dir_all(&folder).expect("the folder gone");
    let [got_vectors, got_depth, png] = found.map(|f| f.expect("a file"));
    assert_eq!(got_vectors, bytes(&words[0]));
    assert_eq!(got_depth, bytes(&words[1]));
    assert_eq!(&png[1..4], b"PNG");
    let facts: Vec<&str> = said.skip(1).collect();
    assert_eq!(facts, ["vectors=256x144,34,1024", "depth=256x144,41,1024", "picture=256x144,28,1024", "each=1"]);
}

#[test]
fn vectors_of_no_use_become_the_cameras_and_the_others_stay() {
    let name = "vectors_of_no_use_become_the_cameras_and_the_others_stay";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let mut bench = bench();
    assert!(build(bench.host), "the pipelines on the software card");

    let (before, now) = (camera(0.0, 0.0), camera(1.5, 0.3));
    let probe = inputs_for_test(copies_for_test(0, [DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16_FLOAT].map(made)), SIZE, 0);
    let view = |camera: Camera| View::of(&camera, &probe).expect("a view");
    let still = still_world(&view(now), &view(before));
    let block = |n: usize| if n / WIDE < BLOCK { n % WIDE / BLOCK } else { usize::MAX };
    let given: Vectors = still
        .iter()
        .enumerate()
        .map(|(n, &[x, y])| match block(n) {
            0 => [f64::NAN, y],
            1 => [x, f64::INFINITY],
            2 => [3.0 * WIDE as f64, y],
            3 => [x, -3.0 * HIGH as f64],
            4 => [x + OF_AN_OBJECT[0], y + OF_AN_OBJECT[1]],
            _ => [x, y],
        })
        .collect();
    let (words, out, counts) = repaired(&mut bench, &given, now, before);
    for n in 0..WIDE * HIGH {
        if block(n) < 4 {
            assert!(apart(out[n], still[n]) < 0.05, "texel {n}: {:?} for {:?}", pixels(out[n]), still[n]);
        } else {
            assert_eq!(out[n], words[n], "texel {n}: {:?} given", pixels(words[n]));
        }
    }
    let of_a_block = (BLOCK * BLOCK) as u32;
    assert_eq!(counts, [1, 2 * of_a_block, 2 * of_a_block, 0]);

    let (before, part, now) = (camera(0.0, 0.0), camera(12.0, 0.0), camera(20.0, 0.0));
    let [with_part, whole_turn] = [part, before].map(|earlier| still_world(&view(now), &view(earlier)));
    let (_, out, counts) = repaired(&mut bench, &with_part, now, before);
    let wrong = (0..WIDE * HIGH).filter(|&n| apart(out[n], whole_turn[n]) > 0.5).count();
    assert_eq!(wrong, 0, "a turn the vectors carried in part only");
    assert_eq!(counts, [1, 0, 0, (WIDE * HIGH) as u32]);
}
