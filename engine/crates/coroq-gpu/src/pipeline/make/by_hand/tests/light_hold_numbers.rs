// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::into_view::{FOUR, READ, READS, TONE, Texels, WRITES, WRITTEN, layout, words};
use super::{LIGHT_HOLD, alone, named};
use crate::host::transition;
use crate::presentation::upscale::rr::bench::Bench;

const SIZE: [u32; 2] = [64, 32];
const ACROSS: [f32; 2] = [1.0, 0.5];
const WALL: f32 = 10.0;
const LEVEL: f32 = 0.2;
const CALM: u8 = 10;
const COAT_AND_GLOSS: u8 = 12;
const PACKED: [usize; 3] = [0, 5, 9];
const COAT_KEPT: usize = 6;

struct Shown {
    packed: [Vec<[f32; 3]>; 3],
    coat: Texels,
}

fn unpacked(word: u32) -> [f32; 3] {
    let scale = 2f32.powi((word >> 27) as i32 - 24);
    [0, 9, 18].map(|at| (word >> at & 511) as f32 * scale)
}

fn spoilt(x: u32, y: u32, by: f32) -> [f32; 4] {
    [if [x % 8, y % 8] == [4, 4] { by } else { LEVEL }; 4]
}

fn shown(code: &[u8], [before, now]: [f32; 2], goes: f32) -> Shown {
    let device = crate::host::host().expect("the software card").device.clone();
    let mut bench = Bench::on(device.clone());
    let count = f32::from_bits;
    let [width, height] = SIZE.map(|side| side as f32);
    let [x, y] = ACROSS;
    let aside = 2.0 * goes / width;
    let rules: &[(usize, &[f32])] = &[
        (4, &[width, height, 1.0 / width, 1.0 / height]),
        (8, &[count(1), 0.0, 0.0, count(1)]),
        (31, &[12.0]),
        (33, &[count(16), count(16), 0.9]),
        (66, &[4.0]),
        (84, &[x]),
        (89, &[y]),
        (94, &[1.0]),
        (122, &[1.0]),
    ];
    let buffers = [
        words(&bench, rules),
        words(&bench, &[(36, &[1.0]), (168, &[count(1)])]),
        words(&bench, &[]),
        words(&bench, &[(104, &[1.0 / x]), (109, &[1.0 / y]), (115, &[1.0]), (116, &[aside * WALL])]),
        words(&bench, &[(2, &[1.0, 0.0, x, 0.0, 0.0, 0.0, y, 0.0, 0.0, 0.0, 1.0]), (19, &[1.0, 1.0])]),
        words(&bench, &[(0, &[1.0, 1.0])]),
    ];
    let [rules, given, camera, past, view, exposure] = buffers.each_ref().map(|buffer| unsafe { buffer.GetGPUVirtualAddress() });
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
    let (step, first, first_seen) = unsafe {
        let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        (step, views.GetCPUDescriptorHandleForHeapStart().ptr, views.GetGPUDescriptorHandleForHeapStart().ptr)
    };

    let kept = bench.picture(FOUR, SIZE, |x, y| spoilt(x, y, before));
    let light = bench.picture(FOUR, SIZE, |x, y| spoilt(x, y, now));
    let kept_depth = bench.picture(DXGI_FORMAT_R32_FLOAT, SIZE, |_, _| -WALL);
    let kept_facing = bench.picture(DXGI_FORMAT_R32G32_FLOAT, SIZE, |_, _| [1f32; 2]);
    let kept_notes = bench.picture(DXGI_FORMAT_R8_UINT, SIZE, |_, _| CALM);
    let depth = bench.picture(DXGI_FORMAT_R32_FLOAT, SIZE, |_, _| 1.0 - 1.0 / WALL);
    let motion = bench.picture(DXGI_FORMAT_R32G32_FLOAT, SIZE, |_, _| [goes / width, 0.0]);
    let marks = bench.picture(DXGI_FORMAT_R8G8_UINT, SIZE, |_, _| [0, COAT_AND_GLOSS]);
    let open = bench.picture(DXGI_FORMAT_R8_UINT, SIZE, |_, _| 0x22u8);
    let facing = bench.picture(DXGI_FORMAT_R8G8B8A8_UNORM, SIZE, |_, _| [255u8; 4]);
    let tone = bench.picture(DXGI_FORMAT_R32_FLOAT, [1, 1], |_, _| TONE);
    let none = bench.picture(DXGI_FORMAT_R32_FLOAT, [1, 1], |_, _| 0f32);
    let no_number = bench.picture(DXGI_FORMAT_R32_UINT, [1, 1], |_, _| 0u32);
    let read = [
        &kept, &kept, &kept, &tone, &none, &kept_facing, &no_number, &no_number, &motion, &depth, &kept_depth, &facing, &light,
        &kept_notes, &open, &marks, &no_number, &light, &no_number, &light,
    ];
    let written: [ID3D12Resource; WRITES as usize] = std::array::from_fn(|at| {
        if at == COAT_KEPT {
            bench.picture(FOUR, SIZE, |_, _| [f32::NAN; 4])
        } else if at == 4 {
            bench.picture(DXGI_FORMAT_R8_UINT, SIZE, |_, _| 0u8)
        } else if at == 3 {
            bench.picture(DXGI_FORMAT_R32G32_FLOAT, SIZE, |_, _| [0f32; 2])
        } else {
            bench.picture(DXGI_FORMAT_R32_FLOAT, SIZE, |_, _| f32::NAN)
        }
    });
    let slot = |at: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + at * step as usize };
    let list = &bench.list;
    unsafe {
        for (at, picture) in read.into_iter().enumerate() {
            device.CreateShaderResourceView(picture, None, slot(at));
        }
        for (at, picture) in written.iter().enumerate() {
            device.CreateUnorderedAccessView(picture, None, None, slot(READS as usize + at));
        }
        list.ResourceBarrier(&written.each_ref().map(|picture| transition(picture, READ, WRITTEN)));
        list.SetDescriptorHeaps(&[Some(views.clone())]);
        list.SetComputeRootSignature(&layout);
        list.SetPipelineState(&program);
        list.SetComputeRoot32BitConstants(0, 8, [0u32; 8].as_ptr().cast(), 0);
        for (parameter, buffer) in [(1, rules), (2, given), (3, camera), (4, past)] {
            list.SetComputeRootConstantBufferView(parameter, buffer);
        }
        for (parameter, buffer) in [(5, view), (6, exposure), (7, exposure)] {
            list.SetComputeRootShaderResourceView(parameter, buffer);
        }
        list.SetComputeRootDescriptorTable(8, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: first_seen });
        list.Dispatch(SIZE[0] / 8, SIZE[1] / 4, 1);
        list.ResourceBarrier(&written.each_ref().map(|picture| transition(picture, WRITTEN, READ)));
    }
    let asked = [(&written[PACKED[0]], 4), (&written[PACKED[1]], 4), (&written[PACKED[2]], 4), (&written[COAT_KEPT], 16)];
    let read = bench.read_bytes(&asked);
    let word = |at: &[u8]| u32::from_le_bytes(at.try_into().expect("four bytes"));
    let packed = [0, 1, 2].map(|at| read[at].chunks_exact(4).map(|at| unpacked(word(at))).collect());
    let coat = read[3].chunks_exact(16).map(|texel| std::array::from_fn(|n| f32::from_bits(word(&texel[4 * n..4 * n + 4])))).collect();
    Shown { packed, coat }
}

#[test]
fn what_is_no_number_in_the_light_does_not_get_out() {
    if !alone("light_hold_numbers::what_is_no_number_in_the_light_does_not_get_out", &[]) {
        return;
    }
    let spoils = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
    let lights = std::iter::once([LEVEL; 2]).chain(spoils.into_iter().flat_map(|by| [[by, LEVEL], [LEVEL, by]]));
    for (goes, light) in [0.0, 2.7].into_iter().flat_map(|goes| lights.clone().map(move |light| (goes, light))) {
        let told = [named("34fb51b8a0312e82").code, LIGHT_HOLD.code].map(|code| {
            let Shown { packed, coat } = shown(code, light, goes);
            let inside = |at: &usize| (8..SIZE[0] as usize - 8).contains(&(at % SIZE[0] as usize));
            let no_number = coat.iter().filter(|texel| !texel.iter().all(|part| part.is_finite())).count();
            let far_off = packed.each_ref().map(|texels| {
                let level = |at: usize| texels[at].iter().copied().fold(0.0, f32::max);
                let levels = || (0..texels.len()).filter(inside).map(level);
                [levels().filter(|level| *level < 0.5 * LEVEL).count(), levels().filter(|level| 2.0 * LEVEL < *level).count()]
            });
            (no_number, far_off)
        });
        println!("{goes} pixels an image, {light:?} kept and new: no number in the coat kept, too dark and too bright in gloss, coat, light");
        println!("    today {:?}, held {:?}", told[0], told[1]);
        assert!(told[1].0 <= told[0].0, "{goes}, {light:?}: {told:?}");
        if light == [LEVEL; 2] {
            assert_eq!(told[1], (0, [[0; 2]; 3]), "{goes}: the level stays");
        }
    }
}
