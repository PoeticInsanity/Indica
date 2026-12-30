// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::UNBIASED_SAMPLERS;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use crate::device::object::This;
use crate::host::{Host, compile, host, install_warp, root_param_constants, root_signature_from_params};
use crate::memory::alias_pool::tiles::tests::Card;
use crate::submission::descriptor as title;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
use crate::textures::resource::PAGEABLE_IIDS;
use crate::textures::sharpness::{self, Sharpness};

const NOTHING: This = std::ptr::null();
const SAMPLERS: u32 = 1;
const SLOTS: u32 = 128;
const RELIEF: u32 = 75;
const LEVELS: u16 = 7;
const SIZE: u32 = 1 << (LEVELS - 1);
const FOOTPRINTS: u32 = 3;
const FIRST_LEVEL: f32 = 2.0;
const NEAR: f32 = 0.02;
const CHANGES_AT_ONCE: std::time::Duration = std::time::Duration::from_secs(1);

const READ: &str = "
cbuffer Asked : register(b0) { uint row; };
Texture2D<float> levels : register(t0);
SamplerState asked : register(s0);
RWTexture2D<float> told : register(u0);
[numthreads(1, 1, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    float across = exp2(id.x + 2.0) / 64.0;
    told[uint2(id.x, row)] = levels.SampleGrad(asked, 0.5, float2(across, 0.0), float2(0.0, across));
}";

fn heap(visible: bool) -> &'static title::Heap {
    let words = [SAMPLERS, SLOTS, u32::from(visible), 0];
    let mut made = NOTHING;
    assert_eq!(title::create_heap(NOTHING, words.as_ptr().cast(), &PAGEABLE_IIDS[0], &mut made), 0);
    title::heap(made)
}

fn console(first: f32, second: f32) -> [u32; 27] {
    let mut words = [0; 27];
    words[1..=3].copy_from_slice(&[3, 3, 2]);
    words[6..=8].fill(1);
    words[10..=12].copy_from_slice(&[12.0, first, second].map(f32::to_bits));
    words[13] = 4;
    words
}

fn plain(bias: f32) -> [u32; 13] {
    let mut words = [0; 13];
    words[..4].copy_from_slice(&[D3D12_FILTER_MIN_MAG_MIP_LINEAR.0 as u32, 1, 1, 1]);
    (words[4], words[5], words[12]) = (bias.to_bits(), 1, 12.0f32.to_bits());
    words
}

fn table(ranges: &[D3D12_DESCRIPTOR_RANGE]) -> D3D12_ROOT_PARAMETER {
    D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                NumDescriptorRanges: ranges.len() as u32,
                pDescriptorRanges: ranges.as_ptr(),
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}

fn texture(host: &Host, [width, height]: [u32; 2], levels: u16, written: bool) -> ID3D12Resource {
    let (flags, state) = if written {
        (D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)
    } else {
        (D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width.into(),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: levels,
        Format: DXGI_FORMAT_R32_FLOAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: flags,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.expect("made");
    made.expect("made")
}

struct Reader {
    host: &'static Host,
    card: Card,
    views: ID3D12DescriptorHeap,
    _levels: ID3D12Resource,
    told: ID3D12Resource,
    layout: ID3D12RootSignature,
    program: ID3D12PipelineState,
}

impl Reader {
    fn new(host: &'static Host) -> Self {
        let card = Card::new(host);
        let levels = texture(host, [SIZE; 2], LEVELS, false);
        for level in 0..LEVELS {
            let state = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
            card.filled_in(host, (&levels, level.into()), state, f32::from(level).to_bits());
        }
        let told = texture(host, [FOOTPRINTS, 2], 1, true);
        let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE {
            RangeType: kind,
            NumDescriptors: count,
            OffsetInDescriptorsFromTableStart: at,
            ..Default::default()
        };
        let textures = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 1, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 1, 1)];
        let samplers = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER, 1, 0)];
        let device = &host.device;
        let parameters = [root_param_constants(0, 1), table(&textures), table(&samplers)];
        let layout = root_signature_from_params(device, &parameters).expect("a root signature");
        let code = compile(READ, s!("main"), s!("cs_5_1")).expect("the reading program");
        unsafe {
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: 2,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .expect("a heap");
            let at = views.GetCPUDescriptorHandleForHeapStart();
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
            device.CreateShaderResourceView(&levels, None, at);
            device.CreateUnorderedAccessView(&told, None, None, D3D12_CPU_DESCRIPTOR_HANDLE { ptr: at.ptr + step });
            let program = device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&layout),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                })
                .expect("the reading program");
            Self { host, card, views, _levels: levels, told, layout, program }
        }
    }

    fn reads(&self, list: &ID3D12GraphicsCommandList, samplers: &title::Heap, slot: u32) {
        let samplers = &samplers.host().expect("the card's samplers").heap;
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.views.clone()), Some(samplers.clone())]);
            list.SetComputeRootSignature(&self.layout);
            list.SetPipelineState(&self.program);
            list.SetComputeRootDescriptorTable(1, self.views.GetGPUDescriptorHandleForHeapStart());
            let start = samplers.GetGPUDescriptorHandleForHeapStart().ptr;
            let step = self.host.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER);
            for (row, slot) in [(0, slot), (1, slot + UNBIASED_SAMPLERS)] {
                list.SetComputeRoot32BitConstant(0, row, 0);
                list.SetComputeRootDescriptorTable(2, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: start + u64::from(slot * step) });
                list.Dispatch(FOOTPRINTS, 1, 1);
            }
        }
    }

    fn told(&self) -> [Vec<f32>; 2] {
        let rows = self.card.read_in(self.host, (&self.told, 0), D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        [0, 1].map(|row: usize| rows[row].iter().map(|&word| f32::from_bits(word)).collect())
    }

    fn slot_and_twin(&self, samplers: &title::Heap, slot: u32) -> [Vec<f32>; 2] {
        self.card.run(self.host, |list| self.reads(list, samplers, slot));
        self.told()
    }
}

fn is_near(read: &[f32], bias: f32, of: &str) {
    assert_eq!(read.len(), FOOTPRINTS as usize);
    for (level, read) in read.iter().enumerate() {
        let level = (FIRST_LEVEL + level as f32 + bias).clamp(0.0, f32::from(LEVELS - 1));
        assert!((read - level).abs() < NEAR, "{of}: level {read}, not {level}");
    }
}

#[test]
fn a_twin_reads_the_level_of_its_footprint_at_any_sharpness_on_warp() {
    if !is_the_child() {
        let name = "a_twin_reads_the_level_of_its_footprint_at_any_sharpness_on_warp";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    install_warp();
    let reader = Reader::new(host().expect("the software card"));
    let samplers = heap(true);
    let slot = samplers.handle(RELIEF).expect("a slot");
    let beside = heap(false).handle(0).expect("a slot");
    for (first, second) in [(0.0, 0.0), (0.0, -1.0), (0.0, -1.585), (0.5, -1.585), (-0.25, -2.0)] {
        title::create_sampler_x(NOTHING, &console(first, second), beside);
        title::copy_simple(NOTHING, 1, slot, beside, SAMPLERS);
        for sharpness in Sharpness::ALL {
            sharpness::set(sharpness);
            sharpness::presented();
            let [told, twin] = reader.slot_and_twin(samplers, RELIEF);
            let of = format!("{sharpness:?}, {first} and {second}");
            is_near(&told, first + sharpness.bias(second), &format!("the title's sampler, {of}"));
            is_near(&twin, first, &format!("its twin, {of}"));
        }
    }
    title::create_sampler(NOTHING, &plain(1.0), slot);
    let [told, twin] = reader.slot_and_twin(samplers, RELIEF);
    is_near(&told, 1.0, "a sampler with one bias");
    is_near(&twin, 1.0, "the twin of a sampler with one bias");
}

#[test]
fn an_image_on_its_way_keeps_its_samplers_when_the_sharpness_changes_on_warp() {
    if !is_the_child() {
        let name = "an_image_on_its_way_keeps_its_samplers_when_the_sharpness_changes_on_warp";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    install_warp();
    let host = host().expect("the software card");
    let reader = Reader::new(host);
    let samplers = heap(true);
    title::create_sampler_x(NOTHING, &console(0.0, -1.0), samplers.handle(RELIEF).expect("a slot"));
    let [told, _] = reader.slot_and_twin(samplers, RELIEF);
    is_near(&told, -1.0, "as the game asks");

    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a gate");
    let list = host.new_list().expect("a list");
    reader.reads(&list.list, samplers, RELIEF);
    list.close();
    unsafe { host.graphics().0.Wait(&gate, 1) }.expect("the card stands");
    let (sent, _) = host.execute_own(&list);
    assert_ne!(sent, 0);
    sharpness::set(Sharpness::Off);
    let changes = std::thread::spawn(sharpness::presented);
    let since = std::time::Instant::now();
    while !changes.is_finished() && since.elapsed() < CHANGES_AT_ONCE {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    unsafe { gate.Signal(1) }.expect("the card goes on");
    changes.join().expect("changed");
    while crate::host::finished() < sent {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let [told, _] = reader.told();
    is_near(&told, -1.0, "the image on its way when it changed");
    let [told, _] = reader.slot_and_twin(samplers, RELIEF);
    is_near(&told, 0.0, "the next one");
}
