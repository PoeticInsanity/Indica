// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::s;

use super::{Asked, Bins, LEAST_GAIN, PLACES, told};
use crate::host::HostList;
use crate::host::compute_queue::first_bind;
use crate::submission::barriers::{
    ACCESS_INDIRECT_ARGUMENT, ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS, GlobalBarrier, SYNC_COMPUTE_SHADING,
    SYNC_EXECUTE_INDIRECT, record_global, stages,
};

const SOURCE: &str = include_str!("packed.hlsl");
const SAID: &str = "layer: the materials the rays hit, cut into pieces";
const BUFFERS: usize = 4;
const WORDS: usize = 8 + PLACES;
const WRITES: u32 = 1;

const TITLE_SYNC: u32 = SYNC_COMPUTE_SHADING | SYNC_EXECUTE_INDIRECT;
const TITLE_ACCESS: u32 = ACCESS_UNORDERED_ACCESS | ACCESS_SHADER_RESOURCE | ACCESS_INDIRECT_ARGUMENT;
pub(super) const BEFORE: GlobalBarrier =
    GlobalBarrier { sync: [TITLE_SYNC, SYNC_COMPUTE_SHADING], access: [TITLE_ACCESS, ACCESS_UNORDERED_ACCESS] };
pub(super) const AFTER: GlobalBarrier =
    GlobalBarrier { sync: [SYNC_COMPUTE_SHADING, TITLE_SYNC], access: [ACCESS_UNORDERED_ACCESS, TITLE_ACCESS] };

pub(super) struct Pass {
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

pub(super) fn made(device: &ID3D12Device) -> windows::core::Result<Pass> {
    let buffer = |register| crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, register);
    let params = [crate::host::root_param_constants(0, WORDS as u32), buffer(0), buffer(1), buffer(2), buffer(3), buffer(4)];
    let root = crate::host::root_signature_from_params(device, &params)?;
    let code = crate::host::compile(SOURCE, s!("main"), s!("cs_5_1"))?;
    let pipeline = unsafe {
        device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        })?
    };
    Ok(Pass { root, pipeline: first_bind::born(pipeline) })
}

pub(super) fn pass() -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| {
        made(&crate::host::host()?.device)
            .inspect_err(|e| tracing::warn!(error = %e, "materials the rays hit: no pass to cut them"))
            .ok()
    })
    .as_ref()
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Launch {
    pub(super) words: [u32; WORDS],
    pub(super) buffers: [u64; BUFFERS],
    pub(super) told: u64,
}

pub(super) fn words(bins: &Bins, may_be_cut: [u32; PLACES], packs: bool, [header, details]: [u32; 2]) -> [u32; WORDS] {
    let how = if packs { WRITES } else { 0 };
    let first = [bins.cases, bins.programs, bins.points, how, LEAST_GAIN, bins.cases, header, details];
    std::array::from_fn(|n| if n < first.len() { first[n] } else { may_be_cut[n - first.len()] })
}

pub(super) fn encode(list: &ID3D12GraphicsCommandList, pass: &Pass, launches: &[Launch]) {
    unsafe {
        list.SetComputeRootSignature(&pass.root);
        first_bind::set(list, &pass.pipeline);
        for launch in launches {
            list.SetComputeRoot32BitConstants(0, WORDS as u32, launch.words.as_ptr().cast(), 0);
            for (n, &buffer) in launch.buffers.iter().chain([&launch.told]).enumerate() {
                list.SetComputeRootUnorderedAccessView(1 + n as u32, buffer);
            }
            list.Dispatch(1, 1, 1);
        }
    }
}

pub(crate) fn record(list: &HostList, asked: &[(Asked, [u64; BUFFERS])]) -> bool {
    let Some(pass) = pass() else { return false };
    let launches: Vec<Launch> = asked
        .iter()
        .filter_map(|(asked, buffers)| {
            let (told, at) = told::room(asked)?;
            Some(Launch { words: words(&asked.bins, asked.may_be_cut, asked.packs, at), buffers: *buffers, told })
        })
        .collect();
    if launches.is_empty() {
        return false;
    }
    #[cfg(feature = "diagnostics")]
    list.note_op(|| format!("dispatch (ours, {} sets of the materials the rays hit cut into pieces)", launches.len()));
    crate::diag::card_time::own(list, SAID);
    list.list.notes().next_call(stages::DISPATCHED);
    list.list.call(move |list| {
        record_global(list, BEFORE);
        encode(list, pass, &launches);
        record_global(list, AFTER);
    });
    true
}
