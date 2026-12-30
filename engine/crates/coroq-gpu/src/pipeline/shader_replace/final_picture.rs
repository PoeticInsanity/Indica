// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use crate::host::transition;
use crate::presentation::upscale::rr::bench::Bench;

const PROGRAM: &str = include_str!("../../../../../shaders/replace/7c649c422f6208e4.pixel.hlsl");
const SIDE: u32 = 33;
const SMOOTH_BEFORE: usize = 0;
const SMOOTH_NOW: usize = 1;
const NEAREST_NOW: usize = 2;
const SCENE: usize = 3;
const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(0x40);

const PROBE: &str = r#"
Texture3D<float4> table : register(t0);
Texture2D<uint> given : register(t1);
RWTexture2D<uint4> seen : register(u0);
SamplerState mixed : register(s0);
SamplerState nearest : register(s1);

float before(float x)
{
    float l = grade_log2(0.00310505204834043979644775390625f + (finite_bits(x) ? x : 0.0f));
    return mad(0.069264076650142669677734375f, l, 0.5922052860260009765625f);
}

[RootSignature("DescriptorTable(SRV(t0, numDescriptors = 2), UAV(u0)),"
    "StaticSampler(s0, filter = FILTER_MIN_MAG_LINEAR_MIP_POINT, addressU = TEXTURE_ADDRESS_CLAMP,"
    " addressV = TEXTURE_ADDRESS_CLAMP, addressW = TEXTURE_ADDRESS_CLAMP),"
    "StaticSampler(s1, filter = FILTER_MIN_MAG_MIP_POINT, addressU = TEXTURE_ADDRESS_BORDER,"
    " addressV = TEXTURE_ADDRESS_BORDER, addressW = TEXTURE_ADDRESS_BORDER,"
    " borderColor = STATIC_BORDER_COLOR_TRANSPARENT_BLACK)")]
[numthreads(1, 1, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    float r = asfloat(given[uint2(id.x, 0)]);
    float g = asfloat(given[uint2(id.x, 1)]);
    float b = asfloat(given[uint2(id.x, 2)]);
    float3 now = float3(grade_at(grade_in(r)), grade_at(grade_in(g)), grade_at(grade_in(b)));
    seen[uint2(id.x, 0)] = asuint(table.SampleLevel(mixed, float3(before(r), before(g), before(b)), 0.0f));
    seen[uint2(id.x, 1)] = asuint(table.SampleLevel(mixed, now, 0.0f));
    seen[uint2(id.x, 2)] = asuint(table.SampleLevel(nearest, now, 0.0f));
    seen[uint2(id.x, 3)] = asuint(float4(scene_held(r), scene_held(g), scene_held(b), 0.0f));
}
"#;

fn functions() -> &'static str {
    let from = PROGRAM.find("bool finite_bits(").expect("its functions");
    let to = PROGRAM.find("static float4 gl_FragCoord").expect("its inputs");
    &PROGRAM[from..to]
}

fn lights() -> Vec<[f32; 3]> {
    let sweep = (-192..=256).map(|n| (n as f32 / 16.0).exp2());
    let named = [0.0, -0.001, -0.0031, -1.0, 58.0, 59.0, 60.0, 65504.0, 65505.0, 131_008.0, f32::MAX];
    let every: Vec<f32> = named.into_iter().chain(sweep).collect();
    let beside = |n: usize, by: usize| every[n * by % every.len()];
    (0..every.len()).map(|n| [every[n], beside(n, 7), beside(n, 13)]).collect()
}

fn colour([x, y, z]: [u32; 3]) -> [f32; 4] {
    let part = |n: u32| 0.125 + (n.wrapping_mul(2_654_435_761) >> 16) as f32 / 131_072.0;
    let at = x + SIDE * (y + SIDE * z);
    [part(at), part(at + 40_000), part(at + 80_000), 1.0]
}

fn seen(lights: &[[f32; 3]]) -> Vec<[u32; 4]> {
    let mut bench = Bench::new();
    let across = lights.len() as u32;
    let table = bench.volume(DXGI_FORMAT_R32G32B32A32_FLOAT, [SIDE; 3], colour);
    let given = bench.picture(DXGI_FORMAT_R32_UINT, [across, 3], |x, y| lights[x as usize][y as usize].to_bits());
    let seen = bench.picture(DXGI_FORMAT_R32G32B32A32_UINT, [across, 4], |_, _| [0u32; 4]);
    let program = format!("{}{PROBE}", functions());
    let code = crate::host::compile(&program, s!("main"), s!("cs_5_1")).expect("the probe");
    let device = &bench.device;
    unsafe {
        let root: ID3D12RootSignature = device.CreateRootSignature(0, &code).expect("its root signature");
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        let pipeline: ID3D12PipelineState = device.CreateComputePipelineState(&desc).expect("the pipeline");
        let views: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 3,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
            .expect("a heap");
        let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
        let place = |n: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: views.GetCPUDescriptorHandleForHeapStart().ptr + n * step };
        device.CreateShaderResourceView(&table, None, place(0));
        device.CreateShaderResourceView(&given, None, place(1));
        device.CreateUnorderedAccessView(&seen, None::<&ID3D12Resource>, None, place(2));
        let list = &bench.list;
        list.ResourceBarrier(&[transition(&seen, REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
        list.SetDescriptorHeaps(&[Some(views.clone())]);
        list.SetComputeRootSignature(&root);
        list.SetComputeRootDescriptorTable(0, views.GetGPUDescriptorHandleForHeapStart());
        list.SetPipelineState(&pipeline);
        list.Dispatch(across, 1, 1);
        list.ResourceBarrier(&[transition(&seen, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, REST)]);
        let read = bench.read(&[&seen]).remove(0);
        drop((pipeline, root, views));
        read
    }
}

#[test]
fn the_colour_table_gives_what_it_gave_and_never_its_border() {
    let lights = lights();
    let across = lights.len();
    let seen = seen(&lights);
    for (n, light) in lights.iter().enumerate() {
        assert_eq!(seen[SMOOTH_NOW * across + n], seen[SMOOTH_BEFORE * across + n], "{light:?}");
        let nearest = seen[NEAREST_NOW * across + n].map(f32::from_bits);
        assert!(nearest.iter().all(|&v| v >= 0.125), "{light:?}: {nearest:?}");
        let scene = light.map(|v| v.clamp(0.0, 65504.0));
        assert_eq!(seen[SCENE * across + n].map(f32::from_bits)[..3], scene, "{light:?}");
    }
    assert_eq!(PROGRAM.matches("grade_at(_20").count(), 3, "the final picture reads its table there");
}

#[test]
fn a_light_past_what_a_picture_holds_is_the_brightest_of_the_table() {
    let (most, over) = (65504.0f32, f32::INFINITY);
    let lights = [[most; 3], [over; 3], [over, most, over], [0.0; 3], [f32::NAN; 3], [f32::NEG_INFINITY; 3]];
    let seen = seen(&lights);
    let row = |row: usize| seen[row * lights.len()..][..lights.len()].iter().map(|v| v.map(f32::from_bits)).collect::<Vec<_>>();
    for read in [SMOOTH_NOW, NEAREST_NOW].map(row) {
        let ([white, black], last) = ([read[0], read[3]], SIDE - 1);
        assert_eq!((white, black), (colour([last; 3]), colour([0; 3])));
        assert_eq!(read, [white, white, white, black, black, black]);
    }
    let scene: Vec<[f32; 3]> = row(SCENE).iter().map(|&[r, g, b, _]| [r, g, b]).collect();
    assert_eq!(scene, [[most; 3], [most; 3], [most; 3], [0.0; 3], [0.0; 3], [0.0; 3]]);
}
