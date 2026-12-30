// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::{FILL, LIGHT_AT_REST, LOOKS_SHARED, LOOKS_SHARED_AT_REST, alone, named};
use crate::host::{root_param_constants, transition};
use crate::presentation::upscale::rr::bench::Bench;

mod two_orders;

const SIZE: [u32; 2] = [256, 32];
const CUT_BY_THE_EDGE: [u32; 2] = [253, 30];
const SETTLING: u32 = 24;
const WATCHED: u32 = 40;
const MOST_IMAGES: u32 = 16;
const WALL: f32 = 10.0;
const POST: f32 = 2.0;
const ACROSS: [f32; 2] = [1.0, 0.125];
pub(super) const TONE: f32 = 0.05;

pub(super) const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
pub(super) const WRITTEN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
pub(super) const FOUR: DXGI_FORMAT = DXGI_FORMAT_R32G32B32A32_FLOAT;
pub(super) const READS: u32 = 20;
pub(super) const WRITES: u32 = 11;

const LIGHT: usize = 0;
const REFLECTION: usize = 1;
const UNDER_A_LAYER: usize = 2;

pub(super) const NOT_TRACED: u8 = 4;
const LAYERED: u8 = 8;

pub(super) type Texels = Vec<[f32; 4]>;

fn behind_a_post(x: u32) -> bool {
    (13..18).contains(&(x % 32))
}

pub(super) fn one_ray(layer: u32, image: u32, x: u32, y: u32) -> f32 {
    let place = u64::from(((image * 3 + layer) * SIZE[1] + y) * SIZE[0] + x + 1);
    let mixed = place.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mixed = (mixed ^ mixed >> 32).wrapping_mul(0xD6E8_FEB8_6659_FD93);
    if (mixed ^ mixed >> 32).is_multiple_of(5) { 4.6 } else { 0.1 }
}

pub(super) fn words(bench: &Bench, given: &[(usize, &[f32])]) -> ID3D12Resource {
    let (made, at) = bench.upload(65_536);
    for (first, values) in given {
        unsafe { at.cast::<f32>().add(*first).copy_from_nonoverlapping(values.as_ptr(), values.len()) };
    }
    made
}

pub(super) fn layout(device: &ID3D12Device) -> ID3D12RootSignature {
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
    let parameters = [
        root_param_constants(0, 8),
        view(D3D12_ROOT_PARAMETER_TYPE_CBV, 128),
        view(D3D12_ROOT_PARAMETER_TYPE_CBV, 129),
        view(D3D12_ROOT_PARAMETER_TYPE_CBV, 130),
        view(D3D12_ROOT_PARAMETER_TYPE_CBV, 131),
        view(D3D12_ROOT_PARAMETER_TYPE_SRV, 128),
        view(D3D12_ROOT_PARAMETER_TYPE_SRV, 129),
        view(D3D12_ROOT_PARAMETER_TYPE_SRV, 130),
        table,
    ];
    let samplers = [D3D12_FILTER_MIN_MAG_MIP_POINT, D3D12_FILTER_MIN_MAG_MIP_LINEAR];
    let samplers = [0, 1].map(|register| D3D12_STATIC_SAMPLER_DESC {
        Filter: samplers[register as usize],
        AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        ShaderRegister: register,
        ..Default::default()
    });
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: parameters.len() as u32,
        pParameters: parameters.as_ptr(),
        NumStaticSamplers: samplers.len() as u32,
        pStaticSamplers: samplers.as_ptr(),
        Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
    };
    unsafe {
        let mut blob = None;
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).expect("a root signature");
        let blob = blob.expect("a root signature");
        let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        device.CreateRootSignature(0, bytes).expect("a root signature")
    }
}

fn kept(bench: &mut Bench) -> [ID3D12Resource; 6] {
    let light = [(); 3].map(|()| bench.picture(FOUR, SIZE, |_, _| [0f32; 4]));
    let [first, second, third] = light;
    [
        first,
        second,
        third,
        bench.picture(DXGI_FORMAT_R32_FLOAT, SIZE, |_, _| 0f32),
        bench.picture(DXGI_FORMAT_R32G32_FLOAT, SIZE, |_, _| [0f32; 2]),
        bench.picture(DXGI_FORMAT_R8_UINT, SIZE, |_, _| 0u8),
    ]
}

fn watched([whole, at_rest]: [&[u8]; 2], screen: [u32; 2], marks: fn(u32) -> u8) -> Vec<[Texels; 3]> {
    let device = crate::host::host().expect("the software card").device.clone();
    let images = SETTLING + 1 + WATCHED;
    let mut bench = Bench::on(device.clone());
    let count = f32::from_bits;
    let [width, height] = screen.map(|side| side as f32);
    let [x, y] = ACROSS;
    let buffers = [
        words(&bench, &[
            (4, &[width, height, 1.0 / width, 1.0 / height]),
            (8, &[count(1)]),
            (31, &[12.0]),
            (33, &[count(MOST_IMAGES), count(MOST_IMAGES), 0.9]),
            (66, &[4.0]),
            (84, &[x]),
            (89, &[y]),
            (94, &[1.0]),
            (122, &[1.0]),
        ]),
        words(&bench, &[(36, &[1.0])]),
        words(&bench, &[]),
        words(&bench, &[(104, &[1.0 / x]), (109, &[1.0 / y]), (115, &[1.0])]),
        words(&bench, &[(2, &[1.0, 0.0, x, 0.0, 0.0, 0.0, y, 0.0, 0.0, 0.0, 1.0]), (19, &[1.0, 1.0])]),
        words(&bench, &[(0, &[1.0, 1.0])]),
    ];
    let [rules, scene, camera, past, view, exposure] = buffers.each_ref().map(|buffer| unsafe { buffer.GetGPUVirtualAddress() });
    let layout = layout(&device);
    let programs = [whole, at_rest].map(|code| unsafe {
        let program = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&layout),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        device.CreateComputePipelineState::<ID3D12PipelineState>(&program).expect("the program")
    });
    let views: ID3D12DescriptorHeap = unsafe {
        let views = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: images * (READS + WRITES),
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        };
        device.CreateDescriptorHeap(&views).expect("a heap")
    };
    let (step, first, first_seen) = unsafe {
        let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        (step, views.GetCPUDescriptorHandleForHeapStart().ptr, views.GetGPUDescriptorHandleForHeapStart().ptr)
    };

    let marks = bench.picture(DXGI_FORMAT_R8G8_UINT, SIZE, |x, _| [0, marks(x)]);
    let open = bench.picture(DXGI_FORMAT_R8_UINT, SIZE, |_, _| 127u8);
    let facing = bench.picture(DXGI_FORMAT_R8G8B8A8_UNORM, SIZE, |_, _| [255u8; 4]);
    let tone = bench.picture(DXGI_FORMAT_R32_FLOAT, [1, 1], |_, _| TONE);
    let none = bench.picture(DXGI_FORMAT_R32_FLOAT, [1, 1], |_, _| 0f32);
    let no_number = bench.picture(DXGI_FORMAT_R32_UINT, [1, 1], |_, _| 0u32);
    let unread = bench.picture(DXGI_FORMAT_R32_FLOAT, [1, 1], |_, _| 0f32);
    unsafe { bench.list.ResourceBarrier(&[transition(&unread, READ, WRITTEN)]) };

    let mut all = vec![kept(&mut bench)];
    for image in 0..images {
        let hidden = |x: u32| image == SETTLING && behind_a_post(x);
        let rays = [0, 1, 2].map(|layer| {
            bench.picture(FOUR, SIZE, |x, y| [if hidden(x) { 0.1 } else { one_ray(layer, image, x, y) }; 4])
        });
        let depth = bench.picture(DXGI_FORMAT_R32_FLOAT, SIZE, |x, _| 1.0 - 1.0 / if hidden(x) { POST } else { WALL });
        let now = kept(&mut bench);
        let before = &all[image as usize];
        let read = [
            &before[REFLECTION],
            &before[LIGHT],
            &before[UNDER_A_LAYER],
            &tone,
            &none,
            &before[4],
            &no_number,
            &no_number,
            &none,
            &depth,
            &before[3],
            &facing,
            &rays[UNDER_A_LAYER],
            &before[5],
            &open,
            &marks,
            &no_number,
            &rays[REFLECTION],
            &no_number,
            &rays[LIGHT],
        ];
        let written = [
            &unread,
            &now[UNDER_A_LAYER],
            &now[3],
            &now[4],
            &now[5],
            &unread,
            &unread,
            &now[REFLECTION],
            &now[LIGHT],
            &unread,
            &unread,
        ];
        let slots = image * (READS + WRITES);
        let slot = |at: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + (slots as usize + at) * step as usize };
        let list = &bench.list;
        unsafe {
            for (at, picture) in read.into_iter().enumerate() {
                device.CreateShaderResourceView(picture, None, slot(at));
            }
            for (at, picture) in written.into_iter().enumerate() {
                device.CreateUnorderedAccessView(picture, None, None, slot(READS as usize + at));
            }
            list.ResourceBarrier(&now.each_ref().map(|picture| transition(picture, READ, WRITTEN)));
            list.SetDescriptorHeaps(&[Some(views.clone())]);
            list.SetComputeRootSignature(&layout);
            list.SetPipelineState(&programs[usize::from(SETTLING < image && (image - SETTLING) % 2 == 1)]);
            list.SetComputeRoot32BitConstants(0, 8, [0u32; 8].as_ptr().cast(), 0);
            for (parameter, buffer) in [(1, rules), (2, scene), (3, camera), (4, past)] {
                list.SetComputeRootConstantBufferView(parameter, buffer);
            }
            for (parameter, buffer) in [(5, view), (6, exposure), (7, exposure)] {
                list.SetComputeRootShaderResourceView(parameter, buffer);
            }
            let table = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: first_seen + u64::from(slots * step) };
            list.SetComputeRootDescriptorTable(8, table);
            list.Dispatch(SIZE[0] / 8, SIZE[1] / 4, 1);
            list.ResourceBarrier(&now.each_ref().map(|picture| transition(picture, WRITTEN, READ)));
        }
        all.push(now);
    }
    let asked: Vec<_> = all[SETTLING as usize + 2..].iter().flat_map(|image| &image[..3]).collect();
    let texels: Vec<Texels> = bench.read(&asked);
    let mut texels = texels.into_iter();
    (0..WATCHED).map(|_| [(); 3].map(|()| texels.next().expect("a picture"))).collect()
}

fn places(texels: &Texels, behind: bool) -> Vec<f32> {
    let inside = |x: u32, y: u32| (2..SIZE[0] - 2).contains(&x) && (2..SIZE[1] - 2).contains(&y);
    let all = texels.iter().enumerate().map(|(at, texel)| (at as u32 % SIZE[0], at as u32 / SIZE[0], texel[0]));
    all.filter(|&(x, y, _)| inside(x, y) && behind_a_post(x) == behind).map(|(.., texel)| texel).collect()
}

fn has_specks(texels: &Texels) -> bool {
    let [come, wall] = [true, false].map(|behind| places(texels, behind));
    let middle = wall.iter().sum::<f32>() / wall.len() as f32;
    let dark = |places: &[f32]| {
        places.iter().filter(|&&texel| texel < middle / 2.0).count() as f32 / places.len() as f32
    };
    dark(&wall) + 0.1 < dark(&come)
}

fn images_with_specks(images: &[[Texels; 3]], layer: usize) -> usize {
    images.iter().rposition(|image| has_specks(&image[layer])).map_or(0, |last| last + 1)
}

fn ours_and_the_title_s(marks: fn(u32) -> u8) -> [Vec<[Texels; 3]>; 2] {
    let program = named("34fb51b8a0312e82");
    let cut = program.cuts.iter().find(|cut| cut.switch == FILL).expect("a form without the change");
    [program.code, cut.code].map(|code| watched([code; 2], SIZE, marks))
}

#[test]
fn a_place_that_comes_into_view_has_no_specks() {
    if !alone("into_view::a_place_that_comes_into_view_has_no_specks", &[]) {
        return;
    }
    let [ours, titles] = ours_and_the_title_s(|_| NOT_TRACED | LAYERED)
        .map(|images| [LIGHT, REFLECTION, UNDER_A_LAYER].map(|layer| images_with_specks(&images, layer)));
    println!("images with specks, of the light, the reflection and the one under a layer: ours {ours:?}, the title's {titles:?}");
    assert_eq!(ours, [0; 3]);
    assert!(titles.iter().all(|&images| 8 <= images), "{titles:?}");
}

#[test]
fn the_light_is_the_same_without_the_precise_marks_on_the_software_card() {
    if !alone("into_view::the_light_is_the_same_without_the_precise_marks_on_the_software_card", &[]) {
        return;
    }
    let forms = named("34fb51b8a0312e82").cuts;
    let of = |switch: &str| forms.iter().find(|cut| cut.switch == switch).expect("a form").code;
    let light = |code: &'static [u8]| watched([code; 2], SIZE, |_| NOT_TRACED | LAYERED);
    let [free, marked] = ["COROQ_GI_DISOCCLUSION_FILL+COROQ_BY_HAND_PRECISE", FILL].map(|switch| light(of(switch)));
    assert!(free == marked, "another light");
    assert!(marked.iter().any(|image| image[LIGHT].iter().any(|texel| 0.0 < texel[0])), "nothing drawn");
}

#[test]
fn a_reflection_under_a_layer_with_none_around_starts_as_the_title_s() {
    if !alone("into_view::a_reflection_under_a_layer_with_none_around_starts_as_the_title_s", &[]) {
        return;
    }
    let [ours, titles] = ours_and_the_title_s(|x| if behind_a_post(x) { NOT_TRACED | LAYERED } else { NOT_TRACED });
    for (image, both) in ours.iter().zip(&titles).enumerate() {
        let [ours, titles] = <[_; 2]>::from(both).map(|image| places(&image[UNDER_A_LAYER], true));
        assert!(ours.iter().all(|&texel| 0.0 < texel), "image {image}: nothing drawn");
        assert!(ours == titles, "image {image}");
    }
    assert_eq!(images_with_specks(&ours, LIGHT), 0);
}

#[test]
fn looks_shared_by_a_group_light_a_place_that_comes_into_view_the_same() {
    if !alone("into_view::looks_shared_by_a_group_light_a_place_that_comes_into_view_the_same", &[]) {
        return;
    }
    let marks: [fn(u32) -> u8; 2] =
        [|_| NOT_TRACED | LAYERED, |x| if behind_a_post(x) { NOT_TRACED | LAYERED } else { NOT_TRACED }];
    let every_image = [LOOKS_SHARED.code; 2];
    let half_of_them = [LOOKS_SHARED.code, LOOKS_SHARED_AT_REST.code];
    let each_alone = named(LOOKS_SHARED.hash).code;
    let whole_images = (every_image, [each_alone; 2]);
    let with_rests = (half_of_them, [each_alone, LIGHT_AT_REST.program.code]);
    for screen in [SIZE, CUT_BY_THE_EDGE] {
        for (scene, marks) in marks.into_iter().enumerate() {
            for (rests, programs) in [whole_images, with_rests].into_iter().enumerate() {
                let [shared, each] = <[_; 2]>::from(programs).map(|programs| watched(programs, screen, marks));
                the_same_and_nothing_beyond(&shared, &each, screen, &format!("{screen:?}, scene {scene}, rests {rests}"));
            }
        }
    }
}

fn the_same_and_nothing_beyond(shared: &[[Texels; 3]], each: &[[Texels; 3]], screen: [u32; 2], case: &str) {
    let shows = |layer: &Texels| layer.iter().any(|texel| 0.0 < texel[0]);
    let bits = |layer: &Texels| layer.iter().map(|texel| texel.map(f32::to_bits)).collect::<Vec<_>>();
    let beyond = |at: usize| screen[0] <= at as u32 % SIZE[0] || screen[1] <= at as u32 / SIZE[0];
    for layer in [LIGHT, REFLECTION, UNDER_A_LAYER] {
        assert!(each.iter().any(|image| shows(&image[layer])), "{case}, picture {layer}: nothing in any image");
    }
    for (image, (shared, each)) in shared.iter().zip(each).enumerate() {
        assert!(shows(&each[LIGHT]), "{case}, image {image}: no light");
        for (layer, (shared, each)) in shared.iter().zip(each).enumerate() {
            let [shared, each] = [shared, each].map(bits);
            assert!(shared == each, "{case}, image {image}, picture {layer}");
            let drawn_beyond = shared.iter().enumerate().any(|(at, texel)| beyond(at) && *texel != [0; 4]);
            assert!(!drawn_beyond, "{case}, image {image}, picture {layer}: drawn beyond the edge");
        }
    }
}
