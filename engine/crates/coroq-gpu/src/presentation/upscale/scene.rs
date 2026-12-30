// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::hash::Hasher as _;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

pub(super) const RENDER: [u32; 2] = [854, 480];
pub(super) const OUTPUT: [u32; 2] = [1280, 720];
pub(super) const TITLE_FLAGS: u32 = 0x29;
pub(super) const COLOR: usize = 0;
pub(super) const DEPTH: usize = 1;
pub(super) const VECTORS: usize = 2;
pub(super) const FRAMES: u32 = 16;
const EVERY: [bool; 3] = [true; 3];

#[derive(Clone, Copy, Debug)]
enum Beyond {
    Broken,
    Bright,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Case {
    pub(super) name: &'static str,
    larger: [bool; 3],
    by: [u32; 2],
    beyond: Beyond,
    halfway: [u32; 2],
    cut: bool,
    noisy: bool,
}

pub(super) const EXACT: Case =
    Case { name: "exact", larger: [false; 3], by: [0; 2], beyond: Beyond::Bright, halfway: RENDER, cut: false, noisy: false };
pub(super) const SMALLER: Case =
    Case { name: "smaller-halfway", beyond: Beyond::Broken, halfway: [OUTPUT[0] / 2, OUTPUT[1] / 2], ..EXACT };
pub(super) const NOISY: Case = Case { name: "noisy", noisy: true, ..EXACT };

pub(super) const CASES: [Case; 10] = [
    EXACT,
    SMALLER,
    Case { name: "cut-halfway", cut: true, ..EXACT },
    Case { name: "all-2x1-broken", larger: EVERY, by: [2, 1], beyond: Beyond::Broken, ..EXACT },
    Case { name: "all-160x90-broken", larger: EVERY, by: [160, 90], beyond: Beyond::Broken, ..EXACT },
    Case { name: "all-160x90-bright", larger: EVERY, by: [160, 90], beyond: Beyond::Bright, ..EXACT },
    Case { name: "color-160x90-broken", larger: [true, false, false], by: [160, 90], beyond: Beyond::Broken, ..EXACT },
    Case { name: "depth-160x90-broken", larger: [false, true, false], by: [160, 90], beyond: Beyond::Broken, ..EXACT },
    Case { name: "depth-160x90-bright", larger: [false, true, false], by: [160, 90], beyond: Beyond::Bright, ..EXACT },
    Case { name: "vectors-160x90-broken", larger: [false, false, true], by: [160, 90], beyond: Beyond::Broken, ..EXACT },
];

pub(super) struct Seen {
    pub(super) mean: f64,
    pub(super) wrong: f64,
    pub(super) not_numbers: u64,
    pub(super) card_ms: f64,
    pub(super) picture: u64,
    pub(super) colors: Vec<[f32; 3]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Apart {
    pixels: f64,
    most: f32,
}

impl Seen {
    pub(super) fn apart(&self, other: &Seen) -> Apart {
        let off = |(a, b): (&[f32; 3], &[f32; 3])| a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        let apart: Vec<f32> = self.colors.iter().zip(&other.colors).map(off).filter(|&off| off > 0.0).collect();
        let pixels = apart.len() as f64 * 100.0 / self.colors.len() as f64;
        Apart { pixels, most: apart.into_iter().fold(0.0, f32::max) }
    }

    pub(super) fn decibels(&self, other: &Seen) -> f64 {
        let on_screen = |&v: &f32| f64::from(shown(v));
        let pairs = self.colors.iter().flatten().zip(other.colors.iter().flatten());
        let squares: f64 = pairs.map(|(a, b)| (on_screen(a) - on_screen(b)).powi(2)).sum();
        -10.0 * (squares / (3 * self.colors.len()) as f64).log10()
    }
}

pub(super) fn shown(v: f32) -> f32 {
    (v.max(0.0) / (1.0 + v.max(0.0))).powf(0.45)
}

impl Apart {
    pub(super) fn within(&self, usual: &Apart) -> bool {
        self.pixels <= usual.pixels * 1.25 && self.most <= usual.most * 2.0
    }
}

impl std::fmt::Display for Apart {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(to, "{:.2} % of the pixels apart, by {:.4} at most", self.pixels, self.most)
    }
}

impl std::fmt::Display for Seen {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Seen { mean, wrong, not_numbers, card_ms, .. } = self;
        write!(
            to,
            "mean {mean:.3} of the scene's, {wrong:5.2} % of the pixels off, {not_numbers} not numbers, {card_ms:.2} ms of the card"
        )
    }
}

pub(super) fn half(v: f32) -> u16 {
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

pub(super) fn scene(u: f32, v: f32) -> [f32; 3] {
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

pub(super) struct Texture {
    pub(super) texture: ID3D12Resource,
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

pub(super) struct Card {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    done: std::cell::Cell<u64>,
    stamps: ID3D12QueryHeap,
    times: ID3D12Resource,
    a_ms: f64,
}

impl Card {
    pub(super) fn new(device: &ID3D12Device) -> Self {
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

    pub(super) fn timed(&self, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> f64 {
        self.run(|list| {
            self.stamp(list, 0);
            record(list);
            self.stamp(list, 1);
        })
    }

    pub(super) fn picture(&self, format: DXGI_FORMAT, texel: usize, fill: impl Fn(u32, u32, &mut [u8])) -> Texture {
        let picture = Texture::new(&self.device, RENDER, format, texel, false);
        picture.fill(fill);
        self.timed(|list| picture.copy(list, false));
        picture
    }

    pub(super) fn read(&self, from: &ID3D12Resource, bytes: usize) -> Vec<u8> {
        let near = buffer(&self.device, D3D12_HEAP_TYPE_READBACK, bytes);
        self.timed(|list| unsafe { list.CopyBufferRegion(&near, 0, from, 0, bytes as u64) });
        unsafe {
            let mut read = std::ptr::null_mut();
            near.Map(0, None, Some(&mut read)).expect("mapped");
            let bytes = std::slice::from_raw_parts(read.cast::<u8>(), bytes).to_vec();
            near.Unmap(0, None);
            bytes
        }
    }

    fn sent(&self, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> (ID3D12CommandAllocator, ID3D12GraphicsCommandList) {
        unsafe {
            let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList = self.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            record(&list);
            list.Close().expect("closed");
            self.queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            self.done.set(self.done.get() + 1);
            self.queue.Signal(&self.fence, self.done.get()).expect("signalled");
            (allocator, list)
        }
    }

    fn ends(&self) {
        unsafe {
            self.fence.SetEventOnCompletion(self.done.get(), Default::default()).expect("done");
            self.device.GetDeviceRemovedReason().expect("the card is still there");
        }
    }

    fn run(&self, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> f64 {
        let _kept = self.sent(|list| {
            record(list);
            unsafe { list.ResolveQueryData(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &self.times, 0) };
        });
        self.ends();
        unsafe {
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

fn beyond(case: &Case, render: [u32; 2], x: u32, y: u32) -> Option<f32> {
    (x >= render[0] || y >= render[1]).then_some(match case.beyond {
        Beyond::Broken if (x + y) % 2 == 0 => f32::NAN,
        Beyond::Broken => f32::INFINITY,
        Beyond::Bright => 40.0,
    })
}

fn grain(x: u32, y: u32, frame: u32) -> f32 {
    let mixed = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ frame.wrapping_mul(0x27D4_EB2F);
    let mixed = (mixed ^ mixed >> 15).wrapping_mul(0xC2B2_AE3D);
    if (mixed ^ mixed >> 13).is_multiple_of(4) { 2.5 } else { 0.5 }
}

pub(super) struct Frame<'a> {
    pub(super) list: &'a ID3D12GraphicsCommandList,
    pub(super) inputs: &'a [Texture; 3],
    pub(super) output: &'a Texture,
    pub(super) render: [u32; 2],
    pub(super) jitter: [f32; 2],
    pub(super) reset: bool,
}

pub(super) fn play<E>(card: &Card, case: &Case, name: &str, mut upscale: impl FnMut(&Frame) -> Result<(), E>) -> Result<Seen, E> {
    let inputs = |render: [u32; 2]| {
        let input = |slot: usize, format, texel| {
            let size = std::array::from_fn(|i| render[i] + if case.larger[slot] { case.by[i] } else { 0 });
            Texture::new(&card.device, size, format, texel, false)
        };
        [
            input(COLOR, DXGI_FORMAT_R16G16B16A16_FLOAT, 8),
            input(DEPTH, DXGI_FORMAT_R32_FLOAT, 4),
            input(VECTORS, DXGI_FORMAT_R16G16_FLOAT, 4),
        ]
    };
    let [first, halfway] = [RENDER, case.halfway].map(|render| (render, inputs(render)));
    let output = Texture::new(&card.device, OUTPUT, DXGI_FORMAT_R16G16B16A16_FLOAT, 8, true);
    let mut card_ms = Vec::new();
    for frame in 0..FRAMES {
        let later = frame >= FRAMES / 2;
        let (render, inputs) = if later { &halfway } else { &first };
        let render = *render;
        let jitter = [halton(frame % 18 + 1, 2) - 0.5, halton(frame % 18 + 1, 3) - 0.5];
        let at = |x: u32, y: u32| {
            let place = [x, y].map(|p| p as f32 + 0.5);
            let [u, v] = std::array::from_fn(|i| (place[i] - jitter[i]) / render[i] as f32);
            scene(if case.cut && !later { 1.0 - u } else { u }, v)
        };
        let light = |x: u32, y: u32| if case.noisy { grain(x, y, frame) } else { 1.0 };
        inputs[COLOR].fill(|x, y, to| {
            let rgb = beyond(case, render, x, y).map_or_else(|| at(x, y).map(|v| v * light(x, y)), |v| [v; 3]);
            for (to, v) in to.chunks_exact_mut(2).zip([rgb[0], rgb[1], rgb[2], 1.0]) {
                to.copy_from_slice(&half(v).to_le_bytes());
            }
        });
        inputs[DEPTH].fill(|x, y, to| to.copy_from_slice(&beyond(case, render, x, y).unwrap_or(0.01).to_le_bytes()));
        inputs[VECTORS].fill(|x, y, to| {
            let v = half(beyond(case, render, x, y).unwrap_or(0.0)).to_le_bytes();
            to.copy_from_slice(&[v[0], v[1], v[0], v[1]]);
        });
        let mut done = Ok(());
        let ms = card.run(|list| {
            inputs.iter().for_each(|t| t.copy(list, false));
            card.stamp(list, 0);
            let reset = frame == 0 || case.cut && frame == FRAMES / 2;
            done = upscale(&Frame { list, inputs, output: &output, render, jitter, reset });
            card.stamp(list, 1);
            if frame + 1 == FRAMES {
                output.copy(list, true);
            }
        });
        done?;
        if frame >= FRAMES / 2 {
            card_ms.push(ms);
        }
    }
    card_ms.sort_by(f64::total_cmp);
    Ok(judged(&output, card_ms[card_ms.len() / 2], &format!("{name}-{}", case.name)))
}

pub(super) fn answered<E>(
    card: &Card, answers: u32, held: bool, mut upscale: impl FnMut(u32, &Frame) -> Result<(), E>,
) -> Result<Vec<u64>, E> {
    let texture = |size, format, texel, output| Texture::new(&card.device, size, format, texel, output);
    let pictures: Vec<([Texture; 3], Texture)> = (0..answers)
        .map(|n| {
            let inputs = [
                texture(RENDER, DXGI_FORMAT_R16G16B16A16_FLOAT, 8, false),
                texture(RENDER, DXGI_FORMAT_R32_FLOAT, 4, false),
                texture(RENDER, DXGI_FORMAT_R16G16_FLOAT, 4, false),
            ];
            let at = |x: u32, y: u32| scene((x as f32 + 5.0 * n as f32) / RENDER[0] as f32, (y as f32 + 0.5) / RENDER[1] as f32);
            inputs[COLOR].fill(|x, y, to| {
                let [r, g, b] = at(x, y);
                to.chunks_exact_mut(2).zip([r, g, b, 1.0]).for_each(|(to, v)| to.copy_from_slice(&half(v).to_le_bytes()));
            });
            inputs[DEPTH].fill(|x, _, to| to.copy_from_slice(&(0.01 + 0.0001 * (x + n) as f32).to_le_bytes()));
            let way = [5.0 + 0.25 * n as f32, -0.5 * n as f32].map(half);
            inputs[VECTORS].fill(|_, _, to| to.chunks_exact_mut(2).zip(way).for_each(|(to, v)| to.copy_from_slice(&v.to_le_bytes())));
            card.run(|list| inputs.iter().for_each(|input| input.copy(list, false)));
            (inputs, texture(OUTPUT, DXGI_FORMAT_R16G16B16A16_FLOAT, 8, true))
        })
        .collect();
    let gate: ID3D12Fence = unsafe { card.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    if held {
        unsafe { card.queue.Wait(&gate, 1) }.expect("held");
    }
    let mut kept = Vec::new();
    let mut done = Ok(());
    for (n, (inputs, output)) in (0..).zip(&pictures) {
        let jitter = [halton(n % 18 + 1, 2) - 0.5, halton(n % 18 + 1, 3) - 0.5];
        kept.push(card.sent(|list| {
            if done.is_ok() {
                done = upscale(n, &Frame { list, inputs, output, render: RENDER, jitter, reset: n == 0 });
            }
            output.copy(list, true);
        }));
        if !held {
            card.ends();
        }
    }
    unsafe { gate.Signal(1) }.expect("let go");
    card.ends();
    done.map(|()| pictures.iter().map(|(_, output)| judged(output, 0.0, "answered").picture).collect())
}

fn judged(output: &Texture, card_ms: f64, name: &str) -> Seen {
    let (mut sum, mut expected, mut wrong, mut not_numbers) = (0.0, 0.0, 0u64, 0u64);
    let mut picture = format!("P6 {} {} 255\n", OUTPUT[0], OUTPUT[1]).into_bytes();
    let mut colors = Vec::with_capacity((OUTPUT[0] * OUTPUT[1]) as usize);
    let mut texels = std::hash::DefaultHasher::new();
    unsafe {
        let mut from = std::ptr::null_mut();
        output.near.Map(0, None, Some(&mut from)).expect("mapped");
        let all = std::slice::from_raw_parts(from.cast::<u8>(), output.pitch * OUTPUT[1] as usize);
        for (y, row) in all.chunks_exact(output.pitch).enumerate() {
            texels.write(&row[..OUTPUT[0] as usize * 8]);
            for (x, texel) in row.chunks_exact(8).take(OUTPUT[0] as usize).enumerate() {
                let should = scene((x as f32 + 0.5) / OUTPUT[0] as f32, (y as f32 + 0.5) / OUTPUT[1] as f32);
                let mut off = false;
                colors.push(std::array::from_fn(|i| number(u16::from_le_bytes([texel[2 * i], texel[2 * i + 1]]))));
                for (bytes, should) in texel.chunks_exact(2).zip(should) {
                    let v = number(u16::from_le_bytes([bytes[0], bytes[1]]));
                    not_numbers += u64::from(!v.is_finite());
                    let v = if v.is_finite() { v } else { 0.0 };
                    sum += f64::from(v);
                    expected += f64::from(should);
                    off |= (v - should).abs() > 0.05 + 0.25 * should;
                    picture.push((255.0 * shown(v)) as u8);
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
    let wrong = wrong as f64 * 100.0 / f64::from(OUTPUT[0] * OUTPUT[1]);
    Seen { mean: sum / expected, wrong, not_numbers, card_ms, picture: texels.finish(), colors }
}

#[test]
fn halves_go_there_and_back() {
    for v in [0.0, 1.0, -1.0, 0.5, 0.099_975_586, 40.0, 65_504.0, f32::INFINITY] {
        assert_eq!(number(half(v)), v);
    }
    assert!(number(half(f32::NAN)).is_nan());
}

#[test]
fn a_known_difference_is_measured_in_decibels() {
    let one_of = |v: f32| Seen { mean: 1.0, wrong: 0.0, not_numbers: 0, card_ms: 0.0, picture: 0, colors: vec![[v; 3]; 8] };
    let back = |shown: f32| shown.powf(1.0 / 0.45) / (1.0 - shown.powf(1.0 / 0.45));
    let (a, b, c) = (one_of(back(0.5)), one_of(back(0.51)), one_of(back(0.6)));
    assert!((a.decibels(&b) - 40.0).abs() < 0.01 && (b.decibels(&a) - 40.0).abs() < 0.01);
    assert!((a.decibels(&c) - 20.0).abs() < 0.01);
    assert_eq!(a.decibels(&a), f64::INFINITY);
}

#[test]
fn the_noise_leaves_the_light_as_it_is_on_average() {
    let all = (0..RENDER[1]).flat_map(|y| (0..RENDER[0]).map(move |x| f64::from(grain(x, y, 3))));
    let mean = all.sum::<f64>() / f64::from(RENDER[0] * RENDER[1]);
    assert!((mean - 1.0).abs() < 0.01, "{mean}");
    assert!((0..64).any(|x| grain(x, 5, 1) != grain(x, 5, 2)));
}
