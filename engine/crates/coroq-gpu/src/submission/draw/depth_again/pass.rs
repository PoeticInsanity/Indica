// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R32_FLOAT, DXGI_SAMPLE_DESC};
use windows::core::{Interface, Result, s};

use crate::host::compute_queue::first_bind;
use crate::host::{compile, root_param_constants, root_signature_from_params};
use crate::memory::host_pools;
use crate::submission::barriers::{
    ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS, GlobalBarrier, LAYOUT_DEPTH_STENCIL_WRITE, LAYOUT_UNORDERED_ACCESS,
    SYNC_ALL_SHADING, SYNC_COMPUTE_SHADING, TextureBarrier, WHOLE, record_global, record_groups,
};

const GROUP: u32 = 8;
const AT_ONCE: u32 = 4;
pub(super) const MOST_LEVELS: u32 = 12;
const BEFORE: u32 = 1;
const VIEWS: u32 = BEFORE + 1 + MOST_LEVELS;
pub(super) const SETS: u32 = 32;
const WORDS: usize = 7;
pub(super) const MADE_IN: u32 = D3D12_BARRIER_LAYOUT_GENERIC_READ.0 as u32;

const ORDER: GlobalBarrier = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS; 2] };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sizes {
    pub(super) depth: [u32; 2],
    pub(super) map: [u32; 2],
    pub(super) taps: [u32; 2],
    pub(super) levels: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Launch {
    pub(super) from: u32,
    pub(super) words: [u32; WORDS],
    pub(super) groups: [u32; 2],
}

impl Sizes {
    pub(super) fn level(&self, level: u32) -> [u32; 2] {
        self.map.map(|side| (side >> level).max(1))
    }

    pub(super) fn launches(self) -> impl Iterator<Item = Launch> {
        (0..self.levels).step_by(AT_ONCE as usize).map(move |from| {
            let read = if from == 0 { self.depth } else { self.level(from - 1) };
            let written = self.level(from);
            let levels = (self.levels - from).min(AT_ONCE);
            Launch {
                from,
                words: [read[0], read[1], written[0], written[1], self.taps[0], self.taps[1], levels],
                groups: written.map(|side| side.div_ceil(GROUP)),
            }
        })
    }
}

pub(super) struct Pass {
    device: ID3D12Device,
    root: ID3D12RootSignature,
    of_the_depth: ID3D12PipelineState,
    of_the_level_before: ID3D12PipelineState,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

fn range(kind: D3D12_DESCRIPTOR_RANGE_TYPE, count: u32) -> D3D12_DESCRIPTOR_RANGE {
    D3D12_DESCRIPTOR_RANGE { RangeType: kind, NumDescriptors: count, ..Default::default() }
}

fn table(range: &D3D12_DESCRIPTOR_RANGE) -> D3D12_ROOT_PARAMETER {
    D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: range },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}

impl Pass {
    pub(super) fn new(device: &ID3D12Device) -> Result<Pass> {
        let (read, written) = (range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 1), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 1 + AT_ONCE));
        let root = root_signature_from_params(device, &[root_param_constants(0, WORDS as u32), table(&read), table(&written)])?;
        let program = |part: &str| -> Result<ID3D12PipelineState> {
            let code = compile(&format!("{part}\n{}", include_str!("pass.hlsl")), s!("main"), s!("cs_5_1"))?;
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: unsafe { std::mem::transmute_copy(&root) },
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            unsafe { device.CreateComputePipelineState(&desc) }.map(first_bind::born)
        };
        let [of_the_depth, of_the_level_before] = [program("#define OF_THE_DEPTH 1")?, program("")?];
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let views: ID3D12DescriptorHeap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: SETS * VIEWS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }?;
        host_pools::descriptor_heap(device, &views);
        let (cpu, gpu) = unsafe { (views.GetCPUDescriptorHandleForHeapStart().ptr, views.GetGPUDescriptorHandleForHeapStart().ptr) };
        let step = unsafe { device.GetDescriptorHandleIncrementSize(kind) };
        Ok(Pass { device: device.clone(), root, of_the_depth, of_the_level_before, views, cpu, gpu, step, next: AtomicU32::new(0) })
    }

    pub(super) fn next_set(&self) -> u32 {
        self.next.load(Ordering::Relaxed) % SETS
    }

    pub(super) fn keeps_that_set(&self) {
        self.next.fetch_add(1, Ordering::Relaxed);
    }

    fn at(&self, set: u32, at: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        D3D12_CPU_DESCRIPTOR_HANDLE { ptr: self.cpu + ((set * VIEWS + at) * self.step) as usize }
    }

    pub(super) fn sees(
        &self, set: u32, depth: impl FnOnce(D3D12_CPU_DESCRIPTOR_HANDLE) -> Option<ID3D12Resource>, map: &ID3D12Resource, levels: u32,
    ) -> Option<ID3D12Resource> {
        let read = depth(self.at(set, 0))?;
        for at in BEFORE..VIEWS {
            let level = (at - BEFORE).checked_sub(1).filter(|&level| level < levels);
            let view = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: DXGI_FORMAT_R32_FLOAT,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_UAV { MipSlice: level.unwrap_or(0), PlaneSlice: 0 },
                },
            };
            let of = level.map(|_| map);
            unsafe { self.device.CreateUnorderedAccessView(of, None::<&ID3D12Resource>, Some(&view), self.at(set, at)) };
        }
        Some(read)
    }

    pub(super) fn record(&self, list: &ID3D12GraphicsCommandList7, set: u32, sizes: Sizes, around: &Around) {
        let table = |at: u32| D3D12_GPU_DESCRIPTOR_HANDLE { ptr: self.gpu + u64::from((set * VIEWS + at) * self.step) };
        let [there, back] = around.barriers();
        record_groups(list, &[], &there);
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetComputeRootDescriptorTable(1, table(0));
        }
        for Launch { from, words, groups: [across, down] } in sizes.launches() {
            if from > 0 {
                record_global(list, ORDER);
            }
            first_bind::set(list, if from == 0 { &self.of_the_depth } else { &self.of_the_level_before });
            unsafe {
                list.SetComputeRoot32BitConstants(0, WORDS as u32, words.as_ptr().cast(), 0);
                list.SetComputeRootDescriptorTable(2, table(BEFORE + from));
                list.Dispatch(across, down, 1);
            }
        }
        record_groups(list, &[], &back);
    }
}

pub(super) fn plain_map(desc: &D3D12_RESOURCE_DESC) -> bool {
    desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && desc.Format == DXGI_FORMAT_R32_FLOAT
        && desc.DepthOrArraySize == 1
        && desc.SampleDesc == DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }
        && desc.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
}

pub(super) struct Around {
    pub(super) depth: ID3D12Resource,
    pub(super) map: ID3D12Resource,
}

impl Around {
    pub(super) fn barriers(&self) -> [[TextureBarrier; 2]; 2] {
        const DRAWN: [u32; 3] =
            [D3D12_BARRIER_SYNC_DEPTH_STENCIL.0 as u32, D3D12_BARRIER_ACCESS_DEPTH_STENCIL_WRITE.0 as u32, LAYOUT_DEPTH_STENCIL_WRITE];
        const SAMPLED: [u32; 3] = [SYNC_COMPUTE_SHADING, ACCESS_SHADER_RESOURCE, MADE_IN];
        const MADE: [u32; 3] = [SYNC_COMPUTE_SHADING, ACCESS_UNORDERED_ACCESS, LAYOUT_UNORDERED_ACCESS];
        const READ: [u32; 3] = [SYNC_ALL_SHADING, ACCESS_SHADER_RESOURCE, MADE_IN];
        let turned = |texture: &ID3D12Resource, from: [u32; 3], to: [u32; 3]| TextureBarrier {
            sync: [from[0], to[0]],
            access: [from[1], to[1]],
            layout: [from[2], to[2]],
            resource: texture.as_raw(),
            sub: WHOLE,
            flags: 0,
        };
        let there = [turned(&self.depth, DRAWN, SAMPLED), turned(&self.map, READ, MADE)];
        [there, [turned(&self.map, MADE, READ), turned(&self.depth, SAMPLED, DRAWN)]]
    }
}
