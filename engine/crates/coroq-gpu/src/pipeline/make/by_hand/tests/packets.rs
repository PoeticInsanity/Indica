// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::WIDE_PACKETS;
use crate::host::{root_param_constants, transition};
use crate::presentation::upscale::rr::bench::Bench;

const BINS: u32 = 8;
const TILES: u32 = 64;
const RAYS: u32 = 32;
const MOST: u32 = 4096;
const FIRST_RAY: u32 = (1 << 27) - 1;
const LEFT: u32 = 0xDEAD_BEEF;
const SPARE: usize = 40;

const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITTEN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
const COPIED: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_SOURCE;

struct Case {
    tiles: u32,
    group: u32,
    groups: u32,
    counter: u32,
    before: u32,
    rays: fn(u32) -> u32,
}

struct Title {
    hash: &'static str,
    words: fn(&Case) -> [u32; 12],
    constants: fn(&Case) -> Vec<(usize, u32)>,
    first_ray: fn(u32) -> u32,
}

const REFLECTIONS: Title = Title {
    hash: "9d1d228b02e56a96",
    words: |case| [0, 0, 0, 0, 0, 0, 5, 0, 0, 0, case.group, case.counter << 30 | 0x0123_4567],
    constants: |case| vec![(4 * 11 + 1, 90), (4 * (5 + 49) + 2, case.tiles)],
    first_ray: |tile| tile * 90 * 90,
};

const LIGHT: Title = Title {
    hash: "2809db6c31de483d",
    words: |case| [0, 0, 0, 0, 0, 0, case.group, case.counter << 30 | 0x0123_4567, 0, 0, 0, 0],
    constants: |case| vec![(4 * 9, case.tiles), (4 * 9 + 1, 1), (4 * 31 + 1, 3)],
    first_ray: |tile| (tile * 3) << 15,
};

struct Listed {
    counters: Vec<u32>,
    starts: Vec<u32>,
    packets: Vec<u32>,
}

fn wanted(title: &Title, case: &Case) -> (Vec<u32>, Vec<Vec<u32>>) {
    let mut starts = vec![LEFT; (TILES * (case.group + case.groups) * BINS) as usize];
    let blocks = (case.group..case.group + case.groups).map(|group| {
        let tiles = (TILES * group..TILES * (group + 1)).filter(|&tile| tile < case.tiles);
        let mut block = Vec::new();
        for bin in 0..BINS {
            for tile in tiles.clone() {
                let start: u32 = (0..bin).map(|before| (case.rays)(tile * BINS + before)).sum();
                starts[(tile * BINS + bin) as usize] = start;
                let rays = (case.rays)(tile * BINS + bin);
                let packets = rays.div_ceil(RAYS);
                block.extend((0..packets).map(|packet| {
                    let first = (title.first_ray)(tile) + start + packet * RAYS;
                    let rest = if packet + 1 == packets { rays % RAYS } else { 0 };
                    if packet < MOST { first & FIRST_RAY | rest << 27 } else { LEFT }
                }));
            }
        }
        block
    });
    let blocks = blocks.collect();
    (starts, blocks)
}

fn layout(device: &ID3D12Device) -> ID3D12RootSignature {
    let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: count,
        BaseShaderRegister: 0,
        RegisterSpace: 4,
        OffsetInDescriptorsFromTableStart: at,
    };
    let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 1, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 3, 1)];
    let constants = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_CBV,
        Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 128, RegisterSpace: 1 } },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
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
    let parameters = [root_param_constants(0, 12), constants, table];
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

fn holding(bench: &Bench, words: &[u32]) -> ID3D12Resource {
    let (made, at) = bench.upload(4 * words.len() as u64);
    unsafe { at.cast::<u32>().copy_from_nonoverlapping(words.as_ptr(), words.len()) };
    made
}

fn listed(title: &Title, case: &Case, packets: usize) -> Listed {
    let bench = Bench::new();
    let device = bench.device.clone();
    let places = (TILES * (case.group + case.groups) * BINS) as usize;
    let mut constants = vec![0x3F80_0000; 16_384];
    (title.constants)(case).into_iter().for_each(|(at, word)| constants[at] = word);
    let constants = holding(&bench, &constants);
    let rays: Vec<u32> = (0..places as u32).map(case.rays).collect();
    let mut counters = vec![LEFT; 4];
    counters[case.counter as usize] = case.before;
    let texts = [rays, counters, vec![LEFT; packets], vec![LEFT; places]];
    let given = texts.each_ref().map(|words| holding(&bench, words));
    let held = texts.each_ref().map(|words| bench.room(4 * words.len() as u64));
    let code = WIDE_PACKETS.iter().find(|wide| wide.hash == title.hash).expect("a program of ours").code;
    let layout = layout(&device);
    let (program, views): (ID3D12PipelineState, ID3D12DescriptorHeap) = unsafe {
        let program = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&layout),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        let views = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: held.len() as u32,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        };
        (device.CreateComputePipelineState(&program).expect("the program"), device.CreateDescriptorHeap(&views).expect("a heap"))
    };
    let back = texts.each_ref().map(|words| to_read(&device, 4 * words.len() as u64));
    let list = &bench.list;
    unsafe {
        let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
        let first = views.GetCPUDescriptorHandleForHeapStart().ptr;
        let slot = |at: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + at * step };
        let read = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_UINT,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV { NumElements: places as u32, ..Default::default() },
            },
        };
        device.CreateShaderResourceView(&held[0], Some(&read), slot(0));
        for at in 1..held.len() {
            let (format, flags) = match at {
                1 => (DXGI_FORMAT_R32_TYPELESS, D3D12_BUFFER_UAV_FLAG_RAW),
                _ => (DXGI_FORMAT_R32_UINT, D3D12_BUFFER_UAV_FLAG_NONE),
            };
            let written = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_UAV { NumElements: texts[at].len() as u32, Flags: flags, ..Default::default() },
                },
            };
            device.CreateUnorderedAccessView(&held[at], None, Some(&written), slot(at));
        }
        for ((given, held), words) in given.iter().zip(&held).zip(&texts) {
            list.CopyBufferRegion(held, 0, given, 0, 4 * words.len() as u64);
        }
        let used = |at: usize| if at == 0 { READ } else { WRITTEN };
        let filled = [0, 1, 2, 3].map(|at| transition(&held[at], D3D12_RESOURCE_STATE_COPY_DEST, used(at)));
        list.ResourceBarrier(&filled);
        list.SetDescriptorHeaps(&[Some(views.clone())]);
        list.SetComputeRootSignature(&layout);
        list.SetPipelineState(&program);
        list.SetComputeRoot32BitConstants(0, 12, (title.words)(case).as_ptr().cast(), 0);
        list.SetComputeRootConstantBufferView(1, constants.GetGPUVirtualAddress());
        list.SetComputeRootDescriptorTable(2, views.GetGPUDescriptorHandleForHeapStart());
        list.Dispatch(case.groups, 1, 1);
        list.ResourceBarrier(&[0, 1, 2, 3].map(|at| transition(&held[at], used(at), COPIED)));
        for ((back, held), words) in back.iter().zip(&held).zip(&texts) {
            list.CopyBufferRegion(back, 0, held, 0, 4 * words.len() as u64);
        }
    }
    bench.read_bytes(&[]);
    let [_, counters, packets, starts] = [0, 1, 2, 3].map(|at| {
        let mut from = std::ptr::null_mut();
        unsafe { back[at].Map(0, None, Some(&mut from)) }.expect("mapped");
        unsafe { std::slice::from_raw_parts(from.cast::<u32>(), texts[at].len()) }.to_vec()
    });
    Listed { counters, starts, packets }
}

fn to_read(device: &ID3D12Device, bytes: u64) -> ID3D12Resource {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    let state = D3D12_RESOURCE_STATE_COPY_DEST;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.expect("a buffer");
    made.expect("a buffer")
}

#[test]
fn the_packets_of_rays_hold_the_places_and_the_order_of_the_title() {
    let some = |at: u32| at * 7919 % 130;
    let edges = |at: u32| [0, 1, 31, 32, 33, 64, 65, 2049][(at * 5 % 8) as usize];
    let limits = |at: u32| [3, MOST * RAYS - 5, MOST * RAYS, MOST * RAYS + 1][(at % 4) as usize];
    let cases = [
        Case { tiles: 0, group: 0, groups: 1, counter: 0, before: 7, rays: some },
        Case { tiles: 1, group: 0, groups: 1, counter: 0, before: 0, rays: some },
        Case { tiles: 8, group: 0, groups: 1, counter: 1, before: 0, rays: |at| 4000 + at * 7919 % 900 },
        Case { tiles: 8, group: 0, groups: 1, counter: 0, before: 3, rays: |_| 0 },
        Case { tiles: 63, group: 0, groups: 1, counter: 2, before: 1000, rays: edges },
        Case { tiles: 64, group: 0, groups: 1, counter: 3, before: 5, rays: |at| u32::from(at == 511) },
        Case { tiles: 130, group: 0, groups: 3, counter: 0, before: 9, rays: edges },
        Case { tiles: 130, group: 1, groups: 2, counter: 1, before: 0, rays: some },
        Case { tiles: 6, group: 0, groups: 1, counter: 0, before: 2, rays: |at| if at == 19 { MOST * RAYS + 700 } else { at } },
        Case { tiles: 2, group: 0, groups: 1, counter: 2, before: 1, rays: limits },
    ];
    for (title, case) in [REFLECTIONS, LIGHT].iter().flat_map(|title| cases.iter().map(move |case| (title, case))) {
        let what = format!("{}, {} tiles from group {} on", title.hash, case.tiles, case.group);
        let (starts, mut blocks) = wanted(title, case);
        let all: usize = blocks.iter().map(Vec::len).sum();
        let before = case.before as usize;
        let seen = listed(title, case, before + all + SPARE);
        let counters = [0, 1, 2, 3].map(|at| if at == case.counter { case.before + all as u32 } else { LEFT });
        assert_eq!(seen.counters, counters, "{what}");
        assert_eq!(seen.starts, starts, "{what}");
        let (untouched, mut packets) = seen.packets.split_at(before);
        blocks.retain(|block| !block.is_empty());
        while !blocks.is_empty() {
            let next = blocks.iter().position(|block| packets.starts_with(block));
            let next = next.unwrap_or_else(|| panic!("{what}: packets of no group, or not in its order"));
            packets = &packets[blocks.swap_remove(next).len()..];
        }
        assert_eq!(packets, [LEFT; SPARE], "{what}: after the last one");
        assert!(untouched.iter().all(|&word| word == LEFT), "{what}: before the first one");
    }
}
