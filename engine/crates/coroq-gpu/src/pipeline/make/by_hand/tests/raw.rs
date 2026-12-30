// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::{EVERY_RAY, Program, RAW_REFLECTIONS, RESOLVE, named};
use crate::host::{root_param_constants, transition};
use crate::presentation::upscale::rr::bench::Bench;

const SMALL: [u32; 2] = [64, 32];
const FULL: [u32; 2] = [128, 64];
const LIST_TILE: u32 = 16;
const LISTED: u32 = FULL[0] / LIST_TILE * (FULL[1] / LIST_TILE);
const BLUR_TILES: u32 = FULL[0] / 8 * (FULL[1] / 8);

const FAR: f32 = 2.0;
const BEFORE: f32 = 8.0;
const NOISY: u32 = 127;
const PICTURES_BEFORE: u32 = 4;

const READS: u32 = 14;
const WRITES: u32 = 5;
const FOUR: DXGI_FORMAT = DXGI_FORMAT_R32G32B32A32_FLOAT;
const WORD: DXGI_FORMAT = DXGI_FORMAT_R32_UINT;
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITTEN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

#[derive(Clone, Copy)]
struct Surface {
    kind: u32,
    rough: f32,
    bent: f32,
    slid: f32,
    far: f32,
}

const ROAD: Surface = Surface { kind: 0, rough: 0.5, bent: 0.0, slid: 0.0, far: FAR };
const DOOR: Surface = Surface { kind: 2, rough: 0.05, ..ROAD };
const MOVING_DOOR: Surface = Surface { slid: 6.0, ..DOOR };
const ROOF: Surface = Surface { bent: 0.0025, ..DOOR };
const MOVING_ROOF: Surface = Surface { slid: 6.0, ..ROOF };
const COAT: Surface = Surface { kind: 1, ..ROAD };

struct Seen {
    light: Vec<f32>,
    pictures: Vec<u32>,
    blurred: u32,
}

fn words(bench: &Bench, given: &[(usize, &[f32])]) -> ID3D12Resource {
    let (made, at) = bench.upload(65_536);
    unsafe { at.write_bytes(0, 65_536) };
    for (first, values) in given {
        unsafe { at.cast::<f32>().add(*first).copy_from_nonoverlapping(values.as_ptr(), values.len()) };
    }
    made
}

fn layout(device: &ID3D12Device) -> ID3D12RootSignature {
    let view = |kind, register| D3D12_ROOT_PARAMETER {
        ParameterType: kind,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: register, RegisterSpace: 1 },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: count,
        BaseShaderRegister: 0,
        RegisterSpace: 4,
        OffsetInDescriptorsFromTableStart: at,
    };
    let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, READS, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, WRITES, READS)];
    let table = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                NumDescriptorRanges: ranges.len() as u32,
                pDescriptorRanges: ranges.as_ptr(),
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let constants = [128, 129].map(|register| view(D3D12_ROOT_PARAMETER_TYPE_CBV, register));
    let buffers = [128, 129, 130].map(|register| view(D3D12_ROOT_PARAMETER_TYPE_SRV, register));
    let parameters: Vec<_> = [root_param_constants(0, 12), table].into_iter().chain(constants).chain(buffers).collect();
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: parameters.len() as u32,
        pParameters: parameters.as_ptr(),
        ..Default::default()
    };
    unsafe {
        let mut blob = None;
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).expect("a root signature");
        let blob = blob.expect("a root signature");
        let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        device.CreateRootSignature(0, bytes).expect("a root signature")
    }
}

fn corner(x: u32, y: u32) -> [u32; 2] {
    const TIMES: u32 = 0x0019_660d;
    const MORE: u32 = 0x3c6e_f35f;
    let step = |value: u32| value.wrapping_mul(TIMES).wrapping_add(MORE);
    let folded = |value: u32| (value >> 16) ^ value;
    let mut down = step(2 * y);
    let mut across = step(down.wrapping_add(2 * x));
    down = folded(across.wrapping_mul(TIMES).wrapping_add(down));
    across = folded(across).wrapping_add(down.wrapping_mul(TIMES));
    down = across.wrapping_mul(TIMES).wrapping_add(down);
    [folded(across) & 1, folded(down) & 1]
}

fn has_its_ray(x: u32, y: u32) -> bool {
    corner(x / 2, y / 2) == [x & 1, y & 1]
}

fn every_pixel() -> impl Iterator<Item = (u32, u32, usize)> {
    (0..FULL[0] * FULL[1]).map(|at| (at % FULL[0], at / FULL[0], at as usize))
}

fn buffer(
    device: &ID3D12Device, heap: D3D12_HEAP_TYPE, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES,
) -> ID3D12Resource {
    let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: 4096,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: flags,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.expect("a buffer");
    made.expect("a buffer")
}

fn facing(across: f32) -> [f32; 3] {
    let (side, front) = across.sin_cos();
    let folded = side.abs() / (side.abs() + front);
    let first = if side > 0.0 { 4095 } else { 0 };
    let bits = first | ((folded * 2047.5).round() as u32) << 12;
    [bits, bits >> 8, bits >> 16].map(|byte| ((byte & 255) as f32 + 0.5) / 255.0)
}

fn smoothed(program: &Program, surface: Surface, now: impl Fn(u32, u32) -> f32, before: impl Fn(u32, u32) -> f32) -> Seen {
    smoothed_over(program, |_, _| surface, now, before)
}

fn smoothed_over(
    program: &Program, surface: impl Fn(u32, u32) -> Surface, now: impl Fn(u32, u32) -> f32,
    before: impl Fn(u32, u32) -> f32,
) -> Seen {
    let mut bench = Bench::new();
    let device = bench.device.clone();
    let [[small_width, small_height], [width, height]] = [SMALL, FULL].map(|size| size.map(|side| side as f32));
    let pass = words(&bench, &[
        (0, &[small_width, small_height]),
        (12, &[width, height, 1.0 / width, 1.0 / height]),
        (32, &[f32::from_bits(8)]),
        (34, &[1.0, 1.0]),
        (36, &[1.0]),
        (108, &[1.0]),
        (113, &[1.0]),
        (118, &[1.0]),
        (157, &[f32::from_bits(1)]),
        (162, &[f32::from_bits(1)]),
    ]);
    let past = words(&bench, &[(104, &[1.0]), (109, &[1.0]), (115, &[1.0])]);
    let rest = words(&bench, &[
        (0, &[1.0, 1.0]),
        (2, &[1.0, 0.0]),
        (4, &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]),
        (19, &[1.0, 1.0]),
    ]);
    let corners: Vec<f32> = (0..LISTED)
        .map(|tile| [tile % (FULL[0] / LIST_TILE), tile / (FULL[0] / LIST_TILE)].map(|at| at * LIST_TILE))
        .map(|[x, y]| f32::from_bits(x | y << 16))
        .collect();
    let tiles = words(&bench, &[(0, &corners)]);
    let none = words(&bench, &[]);
    let grey = |light: f32| [light, light, light, 0.0];
    let turned = |x: u32, y: u32| {
        let [first, second, third] = facing(surface(x, y).bent * (x as f32 - 0.5 * width));
        [first, second, third, surface(x, y).rough]
    };
    let read = [
        bench.picture(FOUR, FULL, |x, y| grey(now(x, y))),
        bench.picture(DXGI_FORMAT_R32_FLOAT, FULL, |x, y| 1.0 - 1.0 / surface(x, y).far),
        bench.picture(WORD, SMALL, |x, y| corner(x, y)[0] << 24 | corner(x, y)[1] << 25),
        bench.picture(DXGI_FORMAT_R32_FLOAT, FULL, |x, y| surface(x, y).far),
        bench.picture(FOUR, FULL, turned),
        bench.picture(DXGI_FORMAT_R32G32_UINT, FULL, |_, _| [0u32, 1]),
        bench.picture(DXGI_FORMAT_R32G32_FLOAT, FULL, |x, y| [surface(x, y).slid / width, 0.0]),
        bench.picture(DXGI_FORMAT_R32_FLOAT, [1, 1], |_, _| 1f32),
        bench.picture(FOUR, SMALL, |x, y| [surface(2 * x, 2 * y).far, 0.0, 0.0, 0.0]),
        bench.picture(DXGI_FORMAT_R32G32_UINT, FULL, |x, y| [0u32, surface(x, y).kind]),
        bench.picture(WORD, FULL, |x, y| surface(x, y).kind << 13 | PICTURES_BEFORE << 10 | NOISY),
        bench.picture(FOUR, FULL, |x, y| grey(before(x, y))),
        bench.picture(FOUR, FULL, turned),
    ];
    let written = [
        bench.picture(WORD, FULL, |_, _| 0u32),
        bench.picture(WORD, [1, 1], |_, _| 0u32),
        bench.picture(FOUR, FULL, |_, _| [f32::NAN; 4]),
    ];
    let counted = [(); 2].map(|()| {
        buffer(&device, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON)
    });
    let copy = buffer(&device, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);

    let layout = layout(&device);
    let code = program.code;
    let (program, views): (ID3D12PipelineState, ID3D12DescriptorHeap) = unsafe {
        let program = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&layout),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        let views = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: READS + WRITES,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        };
        (device.CreateComputePipelineState(&program).expect("the program"), device.CreateDescriptorHeap(&views).expect("a heap"))
    };
    let list = &bench.list;
    unsafe {
        let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
        let first = views.GetCPUDescriptorHandleForHeapStart().ptr;
        let slot = |at: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + at * step };
        let of_the_tiles = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: WORD,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV { NumElements: LISTED, ..Default::default() },
            },
        };
        for (at, picture) in read.iter().enumerate() {
            device.CreateShaderResourceView(picture, None, slot(if at < 8 { at } else { at + 1 }));
        }
        device.CreateShaderResourceView(&tiles, Some(&of_the_tiles), slot(8));
        let of_a_count = |format, flags| D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_UAV { NumElements: 1024, Flags: flags, ..Default::default() },
            },
        };
        let writes = READS as usize;
        let bytes = of_a_count(DXGI_FORMAT_R32_TYPELESS, D3D12_BUFFER_UAV_FLAG_RAW);
        let tiles = of_a_count(WORD, D3D12_BUFFER_UAV_FLAG_NONE);
        device.CreateUnorderedAccessView(&counted[0], None, Some(&bytes), slot(writes));
        device.CreateUnorderedAccessView(&counted[1], None, Some(&tiles), slot(writes + 1));
        for (at, picture) in written.iter().enumerate() {
            device.CreateUnorderedAccessView(picture, None, None, slot(writes + 2 + at));
        }
        list.ResourceBarrier(&written.each_ref().map(|picture| transition(picture, READ, WRITTEN)));
        counted.iter().for_each(|count| list.CopyBufferRegion(count, 0, &none, 0, 4096));
        list.ResourceBarrier(&counted.each_ref().map(|count| transition(count, D3D12_RESOURCE_STATE_COPY_DEST, WRITTEN)));
        list.SetDescriptorHeaps(&[Some(views.clone())]);
        list.SetComputeRootSignature(&layout);
        list.SetPipelineState(&program);
        list.SetComputeRoot32BitConstants(0, 12, [0u32; 12].as_ptr().cast(), 0);
        list.SetComputeRootDescriptorTable(1, views.GetGPUDescriptorHandleForHeapStart());
        list.SetComputeRootConstantBufferView(2, pass.GetGPUVirtualAddress());
        list.SetComputeRootConstantBufferView(3, past.GetGPUVirtualAddress());
        (4..7).for_each(|parameter| list.SetComputeRootShaderResourceView(parameter, rest.GetGPUVirtualAddress()));
        list.Dispatch(4 * LISTED, 1, 1);
        list.ResourceBarrier(&written.each_ref().map(|picture| transition(picture, WRITTEN, READ)));
        list.ResourceBarrier(&[transition(&counted[0], WRITTEN, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
        list.CopyBufferRegion(&copy, 0, &counted[0], 0, 4);
    }
    let [notes, _, plain] = &written;
    let texels = bench.read_bytes(&[(plain, 16), (notes, 4)]);
    let word = |bytes: &[u8]| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let mut at = std::ptr::null_mut();
    unsafe { copy.Map(0, None, Some(&mut at)) }.expect("mapped");
    Seen {
        light: texels[0].chunks_exact(16).map(|texel| f32::from_bits(word(&texel[4..]))).collect(),
        pictures: texels[1].chunks_exact(4).map(|note| word(note) >> 10 & 7).collect(),
        blurred: unsafe { at.cast::<u32>().read() },
    }
}

fn speckled(x: u32, y: u32) -> f32 {
    0.25 + 0.125 * ((x * 7 + y * 13) % 11) as f32
}

fn off(seen: f32, wanted: f32) -> f32 {
    (seen / wanted - 1.0).abs()
}

#[test]
fn raw_reflections_are_the_rays_of_this_picture_and_leave_the_last_blur_nothing() {
    let [raw, stock] = [&RAW_REFLECTIONS, named(RESOLVE)].map(|program| smoothed(program, ROAD, speckled, |_, _| BEFORE));
    let own: Vec<_> = every_pixel().filter(|&(x, y, _)| has_its_ray(x, y)).collect();
    assert_eq!(own.len(), (SMALL[0] * SMALL[1]) as usize);
    let least = own.iter().map(|&(x, y, at)| off(stock.light[at], speckled(x, y))).fold(f32::MAX, f32::min);
    assert!(least > 0.1, "the smoothing program leaves a ray as it is, off by {least}: this picture proves nothing");
    let worst = own.iter().map(|&(x, y, at)| off(raw.light[at], speckled(x, y))).fold(0.0, f32::max);
    assert!(worst < 0.01, "a ray of this picture is changed by {worst}");
    let between = raw.light.iter().all(|light| (0.24..1.51).contains(light));
    assert!(between, "a pixel without a ray of its own holds what no ray near it does");
    assert!(raw.pictures.iter().all(|&count| count == 1), "the title's program would take these rays for a mean of many");
    assert_eq!((stock.blurred, raw.blurred), (BLUR_TILES, 0), "tiles left to the title's last blur");
}

#[test]
fn where_no_ray_is_near_raw_reflections_hold_what_the_titles_would() {
    let hole = |x: u32| (48..96).contains(&x);
    let holed = |x: u32, y: u32| if hole(x) { 0.0 } else { speckled(x, y) };
    let programs = [&RAW_REFLECTIONS, named(RESOLVE)];
    for surface in [ROAD, ROOF, MOVING_ROOF, COAT] {
        let [raw, stock] = programs.map(|program| smoothed(program, surface, holed, |_, _| BEFORE));
        for (x, y, at) in every_pixel().filter(|&(x, ..)| (56..88).contains(&x)) {
            assert_eq!(raw.light[at].to_bits(), stock.light[at].to_bits(), "{x}, {y} of kind {}", surface.kind);
            assert!(raw.light[at] > 0.2, "{x}, {y}: a black spot, {}", raw.light[at]);
        }
        assert!(raw.light.iter().all(|light| light.is_finite() && *light > 0.0));
    }
}

const LAMP: f32 = 200.0;

fn dull(x: u32, y: u32) -> f32 {
    0.05 + 0.005 * ((x * 7 + y * 13) % 11) as f32
}

fn with_lamps(lamps: &[[u32; 2]], light: f32) -> impl Fn(u32, u32) -> f32 + '_ {
    move |x, y| if lamps.contains(&[x / 2, y / 2]) { light } else { dull(x, y) }
}

fn with_and_without(surface: Surface, now: impl Fn(u32, u32) -> f32) -> [Vec<f32>; 2] {
    with_and_without_over(|_, _| surface, now)
}

fn with_and_without_over(surface: impl Fn(u32, u32) -> Surface, now: impl Fn(u32, u32) -> f32) -> [Vec<f32>; 2] {
    [&RAW_REFLECTIONS, &EVERY_RAY].map(|program| smoothed_over(program, &surface, &now, dull).light)
}

fn the_same(spread: &[f32], every: &[f32]) -> bool {
    spread.iter().zip(every).all(|(a, b)| a.to_bits() == b.to_bits())
}

fn own_of([x, y]: [u32; 2]) -> usize {
    let [across, down] = corner(x, y);
    ((2 * y + down) * FULL[0] + 2 * x + across) as usize
}

fn brightest(light: &[f32]) -> f32 {
    light.iter().fold(0.0, |most, &light| most.max(light))
}

#[test]
fn a_light_that_one_ray_meets_is_spread_over_the_rays_around_it() {
    let ray = [20, 9];
    for surface in [ROOF, MOVING_ROOF, COAT] {
        let [spread, every] = with_and_without(surface, with_lamps(&[ray], LAMP));
        assert!(off(every[own_of(ray)], LAMP) < 0.01, "without it the ray flashes: {}", every[own_of(ray)]);
        assert!(brightest(&spread) < 0.2, "a pixel still shows {}", brightest(&spread));
        for (x, y, at) in every_pixel().filter(|&(x, y, _)| x.abs_diff(2 * ray[0]) > 7 || y.abs_diff(2 * ray[1]) > 7) {
            assert_eq!(spread[at].to_bits(), every[at].to_bits(), "{x}, {y}: far from the ray, nothing changes");
        }
    }
}

#[test]
fn a_small_lamp_in_a_flat_mirror_keeps_its_light() {
    for surface in [DOOR, MOVING_DOOR] {
        let [spread, every] = with_and_without(surface, with_lamps(&[[20, 9]], LAMP));
        assert!(the_same(&spread, &every));
        assert!(off(spread[own_of([20, 9])], LAMP) < 0.01, "{}", spread[own_of([20, 9])]);
    }
}

#[test]
fn a_ray_twice_as_bright_as_those_around_it_is_left_as_it_comes() {
    for surface in [ROOF, MOVING_ROOF, COAT] {
        let [spread, every] = with_and_without(surface, with_lamps(&[[20, 9]], 0.15));
        assert!(the_same(&spread, &every));
    }
}

#[test]
fn a_reflection_without_a_dot_is_left_as_it_comes_where_nothing_moves() {
    for surface in [ROOF, COAT] {
        let [spread, every] = with_and_without(surface, speckled);
        assert!(the_same(&spread, &every));
    }
}

#[test]
fn a_sign_keeps_its_corners_where_nothing_moves() {
    let sign = |x: u32, y: u32| if (x / 2).abs_diff(32) < 9 && (y / 2).abs_diff(16) < 6 { LAMP } else { dull(x, y) };
    for surface in [ROOF, COAT] {
        let [spread, every] = with_and_without(surface, sign);
        assert!(the_same(&spread, &every));
    }
}

#[test]
fn a_lamp_that_six_rays_meet_keeps_its_light_where_nothing_moves() {
    let lamp = [[20, 9], [21, 9], [22, 9], [20, 10], [21, 10], [22, 10]];
    for surface in [ROOF, COAT] {
        let [spread, every] = with_and_without(surface, with_lamps(&lamp, LAMP));
        for ray in lamp {
            assert_eq!(spread[own_of(ray)].to_bits(), every[own_of(ray)].to_bits(), "{ray:?}");
            assert!(off(spread[own_of(ray)], LAMP) < 0.01, "{ray:?}: {}", spread[own_of(ray)]);
        }
    }
}

#[test]
fn a_large_sign_keeps_its_edge_on_a_car_that_moves() {
    let signs: [fn(u32, u32) -> bool; 2] = [|across, _| across < 30, |_, down| down > 15];
    for sign in signs {
        let [spread, every] =
            with_and_without(MOVING_ROOF, |x, y| if sign(x / 2, y / 2) { LAMP } else { dull(x, y) });
        for (x, y, at) in every_pixel().filter(|&(x, y, _)| (8..120).contains(&x) && (8..56).contains(&y)) {
            assert_eq!(spread[at].to_bits(), every[at].to_bits(), "{x}, {y}");
        }
    }
}

#[test]
fn the_road_keeps_every_ray_of_headlights_and_of_lamps_far_away() {
    let from = |x: u32, y: u32| ((x as f32 - 64.0) / 44.0).hypot((y as f32 - 32.0) / 24.0);
    let wet = |x: u32, y: u32| {
        let shines = if from(x, y) < 1.0 { 400 } else { 40 };
        if met(shines, x / 2, y / 2) < shines { 20.0 } else { dull(x, y) }
    };
    let [spread, every] = with_and_without(ROAD, wet);
    let bright = every.iter().filter(|&&light| light > 10.0).count();
    assert!(bright > 200, "{bright} pixels shine: this picture proves nothing");
    assert!(the_same(&spread, &every));
    let [spread, every] = with_and_without(ROOF, wet);
    assert!(!the_same(&spread, &every), "the same picture on the roof of a car proves that the road is told from it");
}

#[test]
fn a_car_and_the_road_behind_it_share_no_light_within_a_square_of_eight() {
    let edge = 61;
    let behind = Surface { far: 1.5 * FAR, ..ROAD };
    let [on_the_car, on_the_road] = [29, 31].map(|x| [x, 9]);
    for roof in [ROOF, MOVING_ROOF, COAT] {
        let both = |x: u32, _: u32| if x < edge { roof } else { behind };
        let [spread, every] = with_and_without_over(both, with_lamps(&[on_the_road], LAMP));
        assert!(off(every[own_of(on_the_road)], LAMP) < 0.01, "{}", every[own_of(on_the_road)]);
        assert!(the_same(&spread, &every), "a lamp that the road alone sees changes the car, or the road");
        let [spread, every] = with_and_without_over(both, with_lamps(&[on_the_car], LAMP));
        assert!(off(every[own_of(on_the_car)], LAMP) < 0.01, "{}", every[own_of(on_the_car)]);
        assert!(spread[own_of(on_the_car)] < 0.1 * LAMP, "the car still shows {}", spread[own_of(on_the_car)]);
        for (x, y, at) in every_pixel().filter(|&(x, ..)| x >= edge) {
            assert_eq!(spread[at].to_bits(), every[at].to_bits(), "{x}, {y}: the road beside the car changes");
        }
    }
}

fn met(picture: u32, x: u32, y: u32) -> u32 {
    let mixed = x.wrapping_mul(0x9e37_79b9) ^ y.wrapping_mul(0x85eb_ca6b) ^ picture.wrapping_mul(0xc2b2_ae35);
    (mixed ^ mixed >> 15).wrapping_mul(0x27d4_eb2f) >> 16 & 1023
}

fn after_pictures(program: &Program, surface: Surface) -> Vec<f32> {
    let mut last: Vec<f32> = every_pixel().map(|(x, y, _)| dull(x, y)).collect();
    for picture in 0..12 {
        let now = |x: u32, y: u32| if met(picture, x / 2, y / 2) < 200 { 10.0 } else { dull(x, y) };
        let before = |x: u32, y: u32| last[(y * FULL[0] + x) as usize];
        last = smoothed(program, surface, now, before).light;
    }
    every_pixel().filter(|&(x, y, _)| (24..104).contains(&x) && (16..48).contains(&y)).map(|(.., at)| last[at]).collect()
}

#[test]
fn a_sign_that_one_ray_in_five_meets_does_not_sparkle_on_a_car_that_moves() {
    let [still, moving, every] =
        [(&RAW_REFLECTIONS, ROOF), (&RAW_REFLECTIONS, MOVING_ROOF), (&EVERY_RAY, MOVING_ROOF)].map(|(program, surface)| {
            let light = after_pictures(program, surface);
            brightest(&light) * light.len() as f32 / light.iter().sum::<f32>()
        });
    assert!(every > 4.0 && still > 4.0, "the brightest pixel over the mean: {every} without it, {still} on a car at rest");
    assert!(moving < 2.5, "the brightest pixel of the car is {moving} times the mean");
}
