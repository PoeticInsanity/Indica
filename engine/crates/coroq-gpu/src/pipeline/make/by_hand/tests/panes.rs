// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::PANES_FILTER;
use crate::host::{root_param_constants, transition};
use crate::presentation::upscale::rr::bench::Bench;

const SMALL: [u32; 2] = [64, 32];
const FULL: [u32; 2] = [128, 64];
const TILE: u32 = 16;
const TILES: u32 = FULL[0] / TILE * (FULL[1] / TILE);

const PANE: f32 = 2.0;
const NEAR: f32 = 2.0;
const NOTHING: f32 = -1.0;

const READS: u32 = 10;
const WRITES: u32 = 2;
const FOUR: DXGI_FORMAT = DXGI_FORMAT_R32G32B32A32_FLOAT;
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITTEN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

type Colour = [f32; 4];

fn light([red, green, blue, _]: Colour) -> f32 {
    0.2125 * red + 0.7154 * green + 0.0721 * blue
}

fn words(bench: &Bench, given: &[(usize, &[f32])]) -> ID3D12Resource {
    let (made, at) = bench.upload(65_536);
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
    let buffers = [128, 129, 130, 131, 132].map(|register| view(D3D12_ROOT_PARAMETER_TYPE_SRV, register));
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

fn filtered(
    near_moved_by: f32, hit: impl Fn(u32) -> f32, now: impl Fn(u32) -> Colour, before: impl Fn(u32) -> Colour,
) -> Vec<Colour> {
    filtered_by(PANES_FILTER.code, near_moved_by, hit, now, before)
}

fn filtered_by(
    code: &[u8], near_moved_by: f32, hit: impl Fn(u32) -> f32, now: impl Fn(u32) -> Colour, before: impl Fn(u32) -> Colour,
) -> Vec<Colour> {
    let mut bench = Bench::new();
    let device = bench.device.clone();
    let [[small_width, small_height], [width, height]] = [SMALL, FULL].map(|size| size.map(|side| side as f32));
    let aside = near_moved_by * 2.0 / width * (PANE + NEAR);
    let pass = words(&bench, &[
        (4, &[small_width, small_height]),
        (16, &[width, height, 1.0 / width, 1.0 / height]),
        (24, &[1.0, 1.0]),
        (36, &[1.0]),
        (157, &[f32::from_bits(1)]),
    ]);
    let past = words(&bench, &[(104, &[1.0]), (109, &[1.0]), (115, &[1.0]), (116, &[aside])]);
    let rest = words(&bench, &[
        (0, &[1.0, 1.0]),
        (2, &[1.0, 0.0]),
        (4, &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]),
        (328, &[1.0, 0.0, 0.0, 1.0]),
        (468, &[0.0, 1.0, 1.0, 0.0]),
    ]);
    let corners: Vec<f32> = (0..TILES)
        .map(|tile| [tile % (FULL[0] / TILE), tile / (FULL[0] / TILE)].map(|at| at * TILE))
        .map(|[x, y]| f32::from_bits(x | y << 16))
        .collect();
    let tiles = words(&bench, &[(0, &corners)]);

    let corner = |x: u32, y: u32| [y & 1, (x + y) & 1];
    let column = |x: u32, y: u32| 2 * x + corner(x, y)[0];
    let read = [
        bench.picture(FOUR, SMALL, |x, y| now(column(x, y))),
        bench.picture(DXGI_FORMAT_R32_UINT, SMALL, |x, y| corner(x, y)[0] << 24 | corner(x, y)[1] << 25 | 1 << 31),
        bench.picture(DXGI_FORMAT_R32G32_FLOAT, [1, 1], |_, _| [0.0, 1.0 - 1.0 / PANE]),
        bench.picture(DXGI_FORMAT_R32_FLOAT, [1, 1], |_, _| 1f32),
        bench.picture(FOUR, FULL, |x, _| before(x)),
        bench.picture(DXGI_FORMAT_R32_FLOAT, SMALL, |x, y| hit(column(x, y))),
        bench.picture(DXGI_FORMAT_R32_UINT, [1, 1], |_, _| u32::MAX),
        bench.picture(DXGI_FORMAT_R32G32_FLOAT, [1, 1], |_, _| [0f32; 2]),
        bench.picture(DXGI_FORMAT_R32_FLOAT, [1, 1], |_, _| 0f32),
    ];
    let written = [
        bench.picture(DXGI_FORMAT_R32_UINT, [1, 1], |_, _| 0u32),
        bench.picture(FOUR, FULL, |_, _| [f32::NAN; 4]),
    ];

    let layout = layout(&device);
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
            Format: DXGI_FORMAT_R32_UINT,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV { NumElements: TILES, ..Default::default() },
            },
        };
        device.CreateShaderResourceView(&tiles, Some(&of_the_tiles), slot(0));
        for (at, picture) in read.iter().enumerate() {
            device.CreateShaderResourceView(picture, None, slot(1 + at));
        }
        for (at, picture) in written.iter().enumerate() {
            device.CreateUnorderedAccessView(picture, None, None, slot(READS as usize + at));
        }
        list.ResourceBarrier(&written.each_ref().map(|picture| transition(picture, READ, WRITTEN)));
        list.SetDescriptorHeaps(&[Some(views.clone())]);
        list.SetComputeRootSignature(&layout);
        list.SetPipelineState(&program);
        list.SetComputeRoot32BitConstants(0, 12, [0u32; 12].as_ptr().cast(), 0);
        list.SetComputeRootDescriptorTable(1, views.GetGPUDescriptorHandleForHeapStart());
        list.SetComputeRootConstantBufferView(2, pass.GetGPUVirtualAddress());
        list.SetComputeRootConstantBufferView(3, past.GetGPUVirtualAddress());
        (4..9).for_each(|parameter| list.SetComputeRootShaderResourceView(parameter, rest.GetGPUVirtualAddress()));
        list.Dispatch(4 * TILES, 1, 1);
        list.ResourceBarrier(&written.each_ref().map(|picture| transition(picture, WRITTEN, READ)));
    }
    let [_, plain] = &written;
    bench.read(&[plain]).remove(0)
}

fn columns_where(texels: &[Colour], asked: impl Fn(u32) -> bool, wrong: impl Fn(f32) -> bool) -> Vec<u32> {
    let columns = texels.iter().enumerate().map(|(at, &texel)| (at as u32 % FULL[0], light(texel)));
    let mut columns: Vec<u32> = columns.filter(|&(x, light)| asked(x) && wrong(light)).map(|(x, _)| x).collect();
    columns.sort_unstable();
    columns.dedup();
    columns
}

#[test]
fn between_two_lamps_that_touch_a_pane_is_no_brighter_than_the_lamps() {
    for exposed in [6.0, 20.0] {
        let lamp = |hue: Colour| hue.map(|part| part * exposed / light(hue));
        let shown = |x: u32| match x % 12 {
            3 => lamp([1.0, 0.02, 0.01, 0.0]),
            4 => lamp([0.02, 1.0, 0.1, 0.0]),
            _ => [0.05; 4],
        };
        let texels = filtered(0.25, |_| NEAR, shown, shown);
        let wrong = columns_where(&texels, |_| true, |light| !(0.01..1.01 * exposed).contains(&light));
        assert!(wrong.is_empty(), "lamps {exposed} times as bright as white: columns {wrong:?}");
        let lit = columns_where(&texels, |x| (3..5).contains(&(x % 12)), |light| light > exposed / 2.0);
        assert!(!lit.is_empty(), "the lamps are gone");
    }
}

#[test]
fn a_near_leaf_keeps_its_own_past_where_the_rays_beside_it_meet_nothing() {
    const MOVED_BY: u32 = 16;
    let leaf = |x: u32| (13..18).contains(&(x % 32));
    let beside = |x: u32| !leaf(x) && (10..21).contains(&(x % 32));
    let shown = |leaf: bool| if leaf { [1.0; 4] } else { [0.1; 4] };
    let texels = filtered(
        MOVED_BY as f32,
        |x| if leaf(x) { NEAR } else { NOTHING },
        |x| shown(leaf(x)),
        |x| shown(leaf(x + MOVED_BY)),
    );
    let came_from_the_picture = |x: u32| x + MOVED_BY + 4 < FULL[0];
    let faded = columns_where(&texels, |x| leaf(x) && came_from_the_picture(x), |light| light.is_nan() || light <= 0.9);
    let smeared = columns_where(&texels, |x| beside(x) && came_from_the_picture(x), |light| light.is_nan() || light > 0.12);
    assert!(faded.is_empty(), "the leaf is dark at columns {faded:?}");
    assert!(smeared.is_empty(), "what is beside the leaf is bright at columns {smeared:?}");
}

fn dark_at(spans: &[(u32, u32)]) -> impl Fn(u32) -> Colour {
    move |x| if spans.iter().any(|&(first, count)| (first..first + count).contains(&x)) { [0.02; 4] } else { [0.5; 4] }
}

fn with_and_without_leftovers(now: &[(u32, u32)], before: &[(u32, u32)]) -> [Vec<Colour>; 2] {
    let [cut] = PANES_FILTER.cuts else { panic!("one switch") };
    [cut.code, PANES_FILTER.code].map(|code| filtered_by(code, 0.0, |_| NEAR, dark_at(now), dark_at(before)))
}

#[test]
fn a_line_left_behind_by_what_moves_in_a_pane_goes() {
    let [with, without] = with_and_without_leftovers(&[(51, 5)], &[(40, 1), (43, 5)]);
    let dark = |texels: &[Colour]| columns_where(texels, |x| (36..48).contains(&x), |light| light.is_nan() || light < 0.45);
    assert!(dark(&with).contains(&40), "the former program keeps the line");
    assert!(dark(&without).is_empty(), "dark at columns {:?}", dark(&without));
}

#[test]
fn a_still_pane_is_the_same_to_the_bit_whether_leftovers_go_or_not() {
    let spans = [(40, 1), (43, 5), (70, 2)];
    let [with, without] = with_and_without_leftovers(&spans, &spans);
    let bits = |texels: Vec<Colour>| texels.into_iter().map(|texel| texel.map(f32::to_bits)).collect::<Vec<_>>();
    assert!(bits(with) == bits(without));
}
