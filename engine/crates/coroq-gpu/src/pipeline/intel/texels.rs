// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::{HostShader, IntelProfile, with_intel_profile};
use coroq_shader::native::{ComputeIo, StageIo};
use coroq_shader::{Container, FourCC, HwStage, ResourceType, RootParam, RootType, UsedResource};
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::host::card_as;

use super::super::amd::pictures::{CLEARED, Pictures, Resources, SIDE, Targets, bytecode, made_with, part, state};

const STARTED: [u32; 4] = [0x8000_0000, 7, 0, 0];
const THREADS: u32 = 32;
const MIXED: u32 = 0x9E37_79B1;

const STRANDS: [u32; 16] = [
    0xBE81_0380, 0xF40C_0100, 0xFA00_0000, 0xBE83_03FF, MIXED, 0x2C08_0083, 0x7E0A_0202, 0x340C_0A85, 0x4A0C_0D00,
    0xD569_0002, 0x0000_0706, 0x2C06_049D, 0x3404_0483, 0xF05C_1308, 0x0001_0204, 0xBF81_0000,
];

const LAYER: [u32; 12] = [
    0xBE81_0380, 0xF40C_0100, 0xFA00_0000, 0x7E00_1100, 0x7E02_1101, 0x2C06_0494, 0x3404_048C, 0xF05C_1308, 0x0001_0200,
    0xF800_180F, 0x0202_0202, 0xBF81_0000,
];

const LAYER_READ: [u32; 14] = [
    0xBE81_0380, 0xF40C_0100, 0xFA00_0000, 0x7E00_1100, 0x7E02_1101, 0x2C06_0494, 0x3404_048C, 0xF05C_3308, 0x0001_0200,
    0x7E04_0D02, 0x7E06_0D03, 0xF800_180F, 0x0302_0302, 0xBF81_0000,
];

fn texels() -> Resources {
    let root = RootType::ResourceHeap;
    let param = RootParam { root, table_offset_dwords: 0, sgprs: 1, base_register: 0, user_data: 0, slot: 0 };
    let view = UsedResource {
        kind: ResourceType::Uav,
        root,
        table_offset_dwords: 0,
        lower_bound: 0,
        stride: 0,
        dwords: 8,
        user_data: 0,
        slot: 0,
    };
    (vec![param], vec![view])
}

fn program(rewritten: bool, stage: HwStage, io: StageIo, code: &[u32], ends: [Vec<u8>; 2]) -> HostShader {
    let profile = IntelProfile::of(&[(IntelProfile::TEXEL_MAX, rewritten)]);
    with_intel_profile(profile, || made_with(texels(), stage, io, code, ends, false))
}

fn strands(rewritten: bool) -> HostShader {
    let io = StageIo::Cs(ComputeIo { rsrc2: 2 << 1 | 1 << 7, threads: [THREADS, 1, 1] });
    program(rewritten, HwStage::Cs, io, &STRANDS, [part(&[]), part(&[])])
}

fn layer(rewritten: bool, code: &[u32]) -> HostShader {
    let io = StageIo::Ps { inputs: Vec::new(), input_addr: 0b1111 << 8, db_shader_control: 0, patches: Vec::new() };
    let ends = [part(&[("SV_Position", 0, 1, 15)]), part(&[("SV_Target", 0, 64, 15)])];
    program(rewritten, HwStage::Ps, io, code, ends)
}

fn asks(shader: &HostShader, features: u64) -> bool {
    let c = Container::parse(&shader.dxil).expect("a container");
    let asked = c.part(FourCC::SFI0).expect("features").data;
    u64::from_le_bytes(asked.try_into().expect("8 bytes")) & features != 0
}

const ATOMICS_64: u64 = 0x1040_0000;
const IN_ORDER: u64 = 0x1000;

type Texels = Vec<[u32; 2]>;

struct Table<'a> {
    pictures: &'a Pictures,
    root: ID3D12RootSignature,
}

impl<'a> Table<'a> {
    fn new(pictures: &'a Pictures) -> Self {
        let first_group = D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 4 },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: 1,
            pParameters: &first_group,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED,
            ..Default::default()
        };
        let mut blob: Option<ID3DBlob> = None;
        let root = unsafe {
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).expect("a signature");
            let blob = blob.expect("a signature");
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            pictures.device.CreateRootSignature(0, bytes).expect("a root signature")
        };
        Self { pictures, root }
    }

    fn after(&self, pipeline: &ID3D12PipelineState, run: impl FnOnce(&ID3D12GraphicsCommandList)) -> (Texels, Texels) {
        let device = &self.pictures.device;
        let (kind, writes) = (D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        let texels = self.pictures.texture(DXGI_FORMAT_R32G32_UINT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, writes);
        let (_aside, aside, _) = self.pictures.heap(kind, 1);
        let aside = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: aside };
        let seen = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: kind,
            NumDescriptors: 1,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            ..Default::default()
        };
        let Targets { pictures: targets, views, .. } = &self.pictures.targets();
        let (_allocator, list) = self.pictures.list(pipeline);
        let [words, colours] = unsafe {
            let seen: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&seen).expect("a heap");
            for place in [aside, seen.GetCPUDescriptorHandleForHeapStart()] {
                device.CreateUnorderedAccessView(&texels, None, None, place);
            }
            list.SetDescriptorHeaps(&[Some(seen.clone())]);
            list.ClearUnorderedAccessViewUint(seen.GetGPUDescriptorHandleForHeapStart(), aside, &texels, &STARTED, &[]);
            list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: std::mem::transmute_copy(&texels) }),
                },
                ..Default::default()
            }]);
            for &view in views {
                list.ClearRenderTargetView(view, &[CLEARED; 4], None);
            }
            list.OMSetRenderTargets(2, Some(views.as_ptr()), false, None);
            run(&list);
            let colour = D3D12_RESOURCE_STATE_RENDER_TARGET;
            let copies = [(&texels, writes), (&targets[0], colour)];
            self.pictures.finished(&list, copies.map(|(from, state)| self.pictures.copied(&list, from, 0, state)))
        };
        let pairs = |words: Vec<u32>, each: usize| words.chunks_exact(each).map(|t| [t[0], t[1]]).collect();
        (pairs(words, 2), pairs(colours, 4))
    }

    fn dispatched(&self, shader: &HostShader) -> Texels {
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&self.root) },
            CS: bytecode(shader),
            ..Default::default()
        };
        let pipeline: ID3D12PipelineState = unsafe { self.pictures.device.CreateComputePipelineState(&desc) }.expect("a pipeline");
        self.after(&pipeline, |list| unsafe {
            list.SetComputeRootSignature(&self.root);
            list.SetComputeRoot32BitConstants(0, 4, [0u32; 4].as_ptr().cast(), 0);
            list.Dispatch(SIDE, 1, 1);
        })
        .0
    }

    fn drawn(&self, shader: &HostShader, layers: &[(f32, f32)]) -> (Texels, Texels) {
        let off = state(D3D12_COMPARISON_FUNC_ALWAYS, D3D12_STENCIL_OP_KEEP);
        let off = D3D12_DEPTH_STENCIL_DESC { DepthEnable: false.into(), StencilEnable: false.into(), ..off };
        let pipeline = self.pictures.pipeline(&self.root, shader, off);
        self.after(&pipeline, |list| unsafe {
            list.SetGraphicsRootSignature(&self.root);
            for &(near, far) in layers {
                Pictures::whole(list, near, far);
                list.DrawInstanced(3, 1, 0, 0);
            }
        })
    }
}

fn larger(a: [u32; 2], b: [u32; 2]) -> [u32; 2] {
    if (b[1], b[0]) > (a[1], a[0]) { b } else { a }
}

#[test]
fn a_rewritten_texel_maximum_keeps_what_the_atomic_keeps() {
    let _alone = crate::host::software_device_alone();
    let pictures = Pictures::new();
    let table = Table::new(&pictures);
    let native = card_as::sheet().is_none_or(card_as::tests::has_typed_atomics);

    let [atomic, rewritten] = [false, true].map(strands);
    assert!(asks(&atomic, ATOMICS_64) && !asks(&rewritten, ATOMICS_64 | IN_ORDER));
    let got = table.dispatched(&rewritten);
    if native {
        assert_eq!(table.dispatched(&atomic), got);
    }
    let started = [STARTED[0], STARTED[1]];
    let mut kept = 0;
    for (at, &texel) in got.iter().enumerate() {
        let (x, group) = (at as u32 % SIDE, at as u32 / SIDE);
        let threads = (0..THREADS).filter(|t| t >> 3 == x).map(|t| (t + THREADS * group).wrapping_mul(MIXED));
        let most = threads.map(|v| [v << 3, v >> 29]).fold(started, larger);
        kept += u32::from(x < THREADS >> 3 && most == started);
        assert_eq!(texel, most, "column {x} of group {group}");
    }
    assert!(kept > 0 && kept < 4 * SIDE, "{kept} texels keep what was there");

    let [atomic, rewritten] = [false, true].map(|rewritten| layer(rewritten, &LAYER));
    assert!(asks(&atomic, ATOMICS_64) && !asks(&atomic, IN_ORDER));
    assert!(!asks(&rewritten, ATOMICS_64) && asks(&rewritten, IN_ORDER));
    let mut layers: Vec<(f32, f32)> = (0..24u32).map(|n| (n * 7 % 24) as f32 / 1e6).map(|d| (0.25 - 5.0 * d, 0.75 + 7.0 * d)).collect();
    let got = table.drawn(&rewritten, &layers).0;
    if native {
        assert_eq!(table.drawn(&atomic, &layers).0, got);
    }
    assert_ne!(got, table.drawn(&rewritten, &layers[23..]).0, "the last layer alone");
    layers.reverse();
    assert_eq!(got, table.drawn(&rewritten, &layers).0, "the order of the layers");

    let [atomic, rewritten] = [false, true].map(|rewritten| layer(rewritten, &LAYER_READ));
    assert!(asks(&atomic, ATOMICS_64) && !asks(&rewritten, ATOMICS_64) && asks(&rewritten, IN_ORDER));
    let shown = |texel: [u32; 2]| texel.map(|v| (v as f32).to_bits());
    for shader in [&rewritten, &atomic].into_iter().take(1 + usize::from(native)) {
        assert!(table.drawn(shader, &layers[..1]).1.iter().all(|&seen| seen == shown(started)));
    }
    let (all, seen) = table.drawn(&rewritten, &layers);
    assert_eq!(all, got);
    let before = table.drawn(&rewritten, &layers[..23]).0;
    assert_eq!(seen, before.into_iter().map(shown).collect::<Texels>(), "what the last layer found");
}
