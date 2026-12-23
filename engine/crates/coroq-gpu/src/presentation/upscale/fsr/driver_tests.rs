// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::Write;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::*;

const RENDER: [u32; 2] = [854, 480];
const OUTPUT: [u32; 2] = [1280, 720];
const FRAMES: u32 = 16;
const TITLE_FLAGS: u32 = 0x29;
const COLOR: usize = INPUT_SLOTS[0];
const DEPTH: usize = INPUT_SLOTS[1];
const VECTORS: usize = INPUT_SLOTS[2];
const EVERY: [bool; 3] = [true; 3];

#[derive(Clone, Copy, Debug)]
enum Beyond {
    Broken,
    Bright,
}

#[derive(Clone, Copy, Debug)]
struct Case {
    name: &'static str,
    larger: [bool; 3],
    by: [u32; 2],
    beyond: Beyond,
}

const EXACT: Case = Case { name: "exact", larger: [false; 3], by: [0; 2], beyond: Beyond::Bright };

const CASES: [Case; 8] = [
    EXACT,
    Case { name: "all-2x1-broken", larger: EVERY, by: [2, 1], beyond: Beyond::Broken },
    Case { name: "all-160x90-broken", larger: EVERY, by: [160, 90], beyond: Beyond::Broken },
    Case { name: "all-160x90-bright", larger: EVERY, by: [160, 90], beyond: Beyond::Bright },
    Case { name: "color-160x90-broken", larger: [true, false, false], by: [160, 90], beyond: Beyond::Broken },
    Case { name: "depth-160x90-broken", larger: [false, true, false], by: [160, 90], beyond: Beyond::Broken },
    Case { name: "depth-160x90-bright", larger: [false, true, false], by: [160, 90], beyond: Beyond::Bright },
    Case { name: "vectors-160x90-broken", larger: [false, false, true], by: [160, 90], beyond: Beyond::Broken },
];

#[derive(Debug)]
struct Seen {
    mean: f64,
    wrong: f64,
    not_numbers: u64,
    card_ms: f64,
}

fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = (bits >> 16 & 0x8000) as u16;
    let magnitude = bits & 0x7fff_ffff;
    match magnitude {
        0x7f80_0001.. => sign | 0x7e00,
        0x4780_0000.. => sign | 0x7c00,
        0x3880_0000.. => sign | ((magnitude - 0x3800_0000) >> 13) as u16,
        _ => sign,
    }
}

fn number(half: u16) -> f32 {
    let (exponent, fraction) = (half >> 10 & 31, f32::from(half & 0x3ff));
    let magnitude = match exponent {
        0 => fraction * 2f32.powi(-24),
        31 if fraction == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + fraction / 1024.0) * 2f32.powi(i32::from(exponent) - 15),
    };
    if half & 0x8000 != 0 { -magnitude } else { magnitude }
}

fn scene(u: f32, v: f32) -> [f32; 3] {
    let stripe = if (u * 61.0 + v * 23.0).sin() > 0.0 { 1.0 } else { 0.0 };
    let disc = if (u - 0.7).powi(2) + ((v - 0.4) * 9.0 / 16.0).powi(2) < 0.01 { 1.0 } else { 0.0 };
    [0.1 + 0.4 * u + 0.5 * stripe, 0.1 + 0.4 * v + 0.3 * stripe + 3.0 * disc, 0.5 - 0.3 * u + 3.0 * disc]
}

fn halton(index: u32, base: u32) -> f32 {
    let (mut left, mut scale, mut sum) = (index, 1.0, 0.0);
    while left > 0 {
        scale /= base as f32;
        sum += scale * (left % base) as f32;
        left /= base;
    }
    sum
}

struct Texture {
    texture: ID3D12Resource,
    near: ID3D12Resource,
    size: [u32; 2],
    texel: usize,
    pitch: usize,
}

fn heap(kind: D3D12_HEAP_TYPE) -> D3D12_HEAP_PROPERTIES {
    D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() }
}

fn made(device: &ID3D12Device, kind: D3D12_HEAP_TYPE, desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap(kind), D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }.expect("a resource");
    made.expect("a resource")
}

fn buffer(device: &ID3D12Device, kind: D3D12_HEAP_TYPE, bytes: usize) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes as u64,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let up = kind == D3D12_HEAP_TYPE_UPLOAD;
    made(device, kind, &desc, if up { D3D12_RESOURCE_STATE_GENERIC_READ } else { D3D12_RESOURCE_STATE_COPY_DEST })
}

impl Texture {
    fn new(device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT, texel: usize, output: bool) -> Self {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(size[0]),
            Height: size[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let rest = if output { D3D12_RESOURCE_STATE_UNORDERED_ACCESS } else { D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE };
        let pitch = (size[0] as usize * texel).next_multiple_of(256);
        let near = if output { D3D12_HEAP_TYPE_READBACK } else { D3D12_HEAP_TYPE_UPLOAD };
        Self {
            texture: made(device, D3D12_HEAP_TYPE_DEFAULT, &desc, rest),
            near: buffer(device, near, pitch * size[1] as usize),
            size,
            texel,
            pitch,
        }
    }

    fn fill(&self, texel: impl Fn(u32, u32, &mut [u8])) {
        unsafe {
            let mut to = std::ptr::null_mut();
            self.near.Map(0, None, Some(&mut to)).expect("mapped");
            let all = std::slice::from_raw_parts_mut(to.cast::<u8>(), self.pitch * self.size[1] as usize);
            for (y, row) in all.chunks_exact_mut(self.pitch).enumerate() {
                for (x, bytes) in row.chunks_exact_mut(self.texel).take(self.size[0] as usize).enumerate() {
                    texel(x as u32, y as u32, bytes);
                }
            }
            self.near.Unmap(0, None);
        }
    }

    fn copy(&self, list: &ID3D12GraphicsCommandList, back: bool) {
        let place = D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(&self.near) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: unsafe { self.texture.GetDesc() }.Format,
                        Width: self.size[0],
                        Height: self.size[1],
                        Depth: 1,
                        RowPitch: self.pitch as u32,
                    },
                },
            },
        };
        let whole = D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(&self.texture) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        let (rest, copied) = if back {
            (D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)
        } else {
            (D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_DEST)
        };
        let (to, from) = if back { (&place, &whole) } else { (&whole, &place) };
        unsafe {
            list.ResourceBarrier(&[crate::host::transition(&self.texture, rest, copied)]);
            list.CopyTextureRegion(to, 0, 0, 0, from, None);
            list.ResourceBarrier(&[crate::host::transition(&self.texture, copied, rest)]);
        }
    }
}

struct Card {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    done: std::cell::Cell<u64>,
    stamps: ID3D12QueryHeap,
    times: ID3D12Resource,
    a_ms: f64,
}

impl Card {
    fn new(device: &ID3D12Device) -> Self {
        unsafe {
            let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 };
            let mut stamps: Option<ID3D12QueryHeap> = None;
            device.CreateQueryHeap(&desc, &mut stamps).expect("timestamps");
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue");
            Self {
                a_ms: queue.GetTimestampFrequency().expect("its clock") as f64 / 1e3,
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence"),
                done: Default::default(),
                stamps: stamps.expect("timestamps"),
                times: buffer(device, D3D12_HEAP_TYPE_READBACK, 16),
                device: device.clone(),
                queue,
            }
        }
    }

    fn run(&self, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> f64 {
        unsafe {
            let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList = self.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            record(&list);
            list.ResolveQueryData(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &self.times, 0);
            list.Close().expect("closed");
            self.queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            self.done.set(self.done.get() + 1);
            self.queue.Signal(&self.fence, self.done.get()).expect("signalled");
            self.fence.SetEventOnCompletion(self.done.get(), Default::default()).expect("done");
            self.device.GetDeviceRemovedReason().expect("the card is still there");
            let mut from = std::ptr::null_mut();
            self.times.Map(0, None, Some(&mut from)).expect("mapped");
            let [start, end] = from.cast::<[u64; 2]>().read();
            self.times.Unmap(0, None);
            (end - start) as f64 / self.a_ms
        }
    }

    fn stamp(&self, list: &ID3D12GraphicsCommandList, at: u32) {
        unsafe { list.EndQuery(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, at) };
    }
}

fn beyond(case: &Case, x: u32, y: u32) -> Option<f32> {
    (x >= RENDER[0] || y >= RENDER[1]).then_some(match case.beyond {
        Beyond::Broken if (x + y) % 2 == 0 => f32::NAN,
        Beyond::Broken => f32::INFINITY,
        Beyond::Bright => 40.0,
    })
}

fn play(card: &Card, version: &ffx::Offered, case: &Case) -> Result<Seen, u32> {
    let api = ffx::api().expect("the runtime");
    let size = |slot: usize| std::array::from_fn(|i| RENDER[i] + if case.larger[slot] { case.by[i] } else { 0 });
    let input = |slot: usize, format, texel| Texture::new(&card.device, size(slot), format, texel, false);
    let textures = [
        input(COLOR, DXGI_FORMAT_R16G16B16A16_FLOAT, 8),
        input(DEPTH, DXGI_FORMAT_R32_FLOAT, 4),
        input(VECTORS, DXGI_FORMAT_R16G16_FLOAT, 4),
    ];
    let output = Texture::new(&card.device, OUTPUT, DXGI_FORMAT_R16G16B16A16_FLOAT, 8, true);
    let mut asked = OverrideVersion { header: Header::new(ffx::OVERRIDE_VERSION), version_id: version.id };
    let mut backend = ffx::backend().expect("a device");
    backend.header.next = &mut asked.header;
    let create = CreateUpscale {
        header: Header { kind: ffx::CREATE_UPSCALE, next: &mut backend.header },
        flags: TITLE_FLAGS,
        max_render: RENDER,
        max_upscale: OUTPUT,
        message: Some(log_runtime_message as Message),
    };
    let mut context: ffx::Context = std::ptr::null_mut();
    let result = unsafe { (api.create)(&mut context, &create.header as *const _ as *mut _, std::ptr::null()) };
    if result != ffx::OK {
        return Err(result);
    }
    let mut card_ms = Vec::new();
    for frame in 0..FRAMES {
        let jitter = [halton(frame % 18 + 1, 2) - 0.5, halton(frame % 18 + 1, 3) - 0.5];
        let at = |x: u32, y: u32| {
            let place = [x, y].map(|p| p as f32 + 0.5);
            scene((place[0] - jitter[0]) / RENDER[0] as f32, (place[1] - jitter[1]) / RENDER[1] as f32)
        };
        textures[COLOR].fill(|x, y, to| {
            let rgb = beyond(case, x, y).map_or_else(|| at(x, y), |v| [v; 3]);
            for (to, v) in to.chunks_exact_mut(2).zip([rgb[0], rgb[1], rgb[2], 1.0]) {
                to.copy_from_slice(&half(v).to_le_bytes());
            }
        });
        textures[DEPTH].fill(|x, y, to| to.copy_from_slice(&beyond(case, x, y).unwrap_or(0.01).to_le_bytes()));
        textures[VECTORS].fill(|x, y, to| {
            let v = half(beyond(case, x, y).unwrap_or(0.0)).to_le_bytes();
            to.copy_from_slice(&[v[0], v[1], v[0], v[1]]);
        });
        let mut code = ffx::ERROR;
        let ms = card.run(|list| {
            textures.iter().for_each(|t| t.copy(list, false));
            let mut resources = [ffx::Resource::NONE; 7];
            for (slot, texture) in INPUT_SLOTS.into_iter().zip(&textures) {
                resources[slot] = ffx::resource(&texture.texture, ffx::STATE_COMPUTE_READ);
            }
            resources[OUTPUT_SLOT] = ffx::resource(&output.texture, ffx::STATE_UNORDERED_ACCESS);
            let dispatch = DispatchUpscale {
                header: Header::new(ffx::DISPATCH_UPSCALE),
                command_list: list.as_raw(),
                resources,
                jitter,
                vectors_scale: [1.0; 2],
                render: RENDER,
                upscale: OUTPUT,
                sharpen: 0,
                sharpness: 0.0,
                frame_ms: 16.7,
                pre_exposure: 1.0,
                reset: u8::from(frame == 0),
                planes: [0.1, 10_000.0],
                fov: 1.0,
                meters: 1.0,
                flags: 0,
            };
            card.stamp(list, 0);
            code = unsafe { (api.dispatch)(&mut context, &dispatch.header) };
            card.stamp(list, 1);
            if frame + 1 == FRAMES {
                output.copy(list, true);
            }
        });
        if code != ffx::OK {
            return Err(code);
        }
        if frame >= FRAMES / 2 {
            card_ms.push(ms);
        }
    }
    assert_eq!(unsafe { (api.destroy)(&mut context, std::ptr::null()) }, ffx::OK);
    card_ms.sort_by(f64::total_cmp);
    Ok(judged(&output, card_ms[card_ms.len() / 2], &format!("{}-{}", version.label(), case.name)))
}

fn judged(output: &Texture, card_ms: f64, name: &str) -> Seen {
    let (mut sum, mut expected, mut wrong, mut not_numbers) = (0.0, 0.0, 0u64, 0u64);
    let mut picture = format!("P6 {} {} 255\n", OUTPUT[0], OUTPUT[1]).into_bytes();
    unsafe {
        let mut from = std::ptr::null_mut();
        output.near.Map(0, None, Some(&mut from)).expect("mapped");
        let all = std::slice::from_raw_parts(from.cast::<u8>(), output.pitch * OUTPUT[1] as usize);
        for (y, row) in all.chunks_exact(output.pitch).enumerate() {
            for (x, texel) in row.chunks_exact(8).take(OUTPUT[0] as usize).enumerate() {
                let should = scene((x as f32 + 0.5) / OUTPUT[0] as f32, (y as f32 + 0.5) / OUTPUT[1] as f32);
                let mut off = false;
                for (bytes, should) in texel.chunks_exact(2).zip(should) {
                    let v = number(u16::from_le_bytes([bytes[0], bytes[1]]));
                    not_numbers += u64::from(!v.is_finite());
                    let v = if v.is_finite() { v } else { 0.0 };
                    sum += f64::from(v);
                    expected += f64::from(should);
                    off |= (v - should).abs() > 0.05 + 0.25 * should;
                    picture.push((255.0 * (v.max(0.0) / (1.0 + v.max(0.0))).powf(0.45)) as u8);
                }
                wrong += u64::from(off);
            }
        }
        output.near.Unmap(0, None);
    }
    if let Some(folder) = std::env::var_os("COROQ_TEST_OUT") {
        let path = std::path::Path::new(&folder).join(format!("{name}.ppm"));
        std::fs::write(path, picture).expect("the picture");
    }
    Seen { mean: sum / expected, wrong: wrong as f64 * 100.0 / f64::from(OUTPUT[0] * OUTPUT[1]), not_numbers, card_ms }
}

#[test]
fn halves_go_there_and_back() {
    for v in [0.0, 1.0, -1.0, 0.5, 0.099_975_586, 40.0, 65_504.0, f32::INFINITY] {
        assert_eq!(number(half(v)), v);
    }
    assert!(number(half(f32::NAN)).is_nan());
}

#[test]
#[ignore = "draws with each FSR version of the driver of the card named by COROQ_PREFERRED_PCI"]
fn each_version_offered_draws_the_scene() {
    let say = |line: String| {
        println!("{line}");
        let _ = std::io::stdout().flush();
    };
    let host = crate::host::host().expect("a card");
    say(ffx::prepare().expect("the runtime"));
    let offered = ffx::versions(ffx::CREATE_UPSCALE);
    let names: Vec<String> = offered.iter().map(|o| format!("{} ({:#x})", o.name.trim_end(), o.id)).collect();
    say(format!("offered: {}", names.join(", ")));
    say(format!("frame generation: {:?}", ffx::versions(ffx::CREATE_FRAMEGENERATION).iter().map(|o| o.name.clone()).collect::<Vec<_>>()));
    say(format!("by default: {:?}, {:?}", preferred(&offered).map(|o| o.label()), fsr4()));
    let asked = std::env::var("COROQ_TEST_FSR").unwrap_or_default();
    let case = std::env::var("COROQ_TEST_CASE").unwrap_or_default();
    let card = Card::new(&host.device);
    for version in offered.iter().filter(|o| o.label().starts_with(&asked)) {
        for case in CASES.iter().filter(|c| c.name.starts_with(&case)) {
            say(format!("{} {} started", version.name.trim_end(), case.name));
            match play(&card, version, case) {
                Ok(Seen { mean, wrong, not_numbers, card_ms }) => say(format!(
                    "{} {:22} mean {mean:.3} of the scene's, {wrong:5.2} % of the pixels off, {not_numbers} not numbers, {card_ms:.2} ms of the card",
                    version.name.trim_end(),
                    case.name
                )),
                Err(code) => say(format!("{} {} refused: {code}", version.name.trim_end(), case.name)),
            }
        }
    }
}
