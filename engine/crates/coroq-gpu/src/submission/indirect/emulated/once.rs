// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{Result, s};

use super::{BODY, REACH};
use crate::host::compute_queue::first_bind;
use crate::host::{HostList, compile, host, root_param_descriptor, root_signature_from_params};
use crate::submission::barriers::stages;

const SWITCH: &str = "COROQ_EMULATED_COUNTS_ONCE";
pub(crate) const BUFFERS: u32 = 8;
pub(crate) const COUNTS: u32 = 1024;
const WINDOW: u64 = 2 * REACH;
const NUMBER_AT: u32 = 29;

pub(crate) static JOINED: AtomicU64 = AtomicU64::new(0);
pub(crate) static ALONE: AtomicU64 = AtomicU64::new(0);

const HEAD: &str = r#"
ByteAddressBuffer groups[8] : register(t1);
StructuredBuffer<uint> asked : register(t0);

uint record_word(uint at) {
    return groups[NonUniformResourceIndex(at >> 29)].Load((at & 0x1fffffff) << 2);
}
"#;

pub(crate) trait Views {
    fn heap(&self) -> usize;
    fn places(&mut self, list: &HostList, many: u32) -> Option<(u32, D3D12_GPU_DESCRIPTOR_HANDLE)>;
    fn shows(&mut self, place: u32, buffer: &ID3D12Resource, from: u64, bytes: u64) -> bool;
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            "mesh programs drawn as vertices: {} ({SWITCH}: off by default, 1 on)",
            if on {
                "one pass at the start of a run of draws reads the records of the whole run"
            } else {
                "a pass reads the records of one buffer, the next ones start in the middle of the run"
            }
        );
        on
    })
}

struct Pass {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

impl Pass {
    fn new(device: &ID3D12Device) -> Result<Pass> {
        let views = D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            NumDescriptors: BUFFERS,
            BaseShaderRegister: 1,
            ..Default::default()
        };
        let table = D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: &views },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let params = [
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 1),
            table,
        ];
        let root = root_signature_from_params(device, &params)?;
        let code = compile(&format!("{HEAD}{BODY}"), s!("main"), s!("cs_5_1"))?;
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        let pso = unsafe { device.CreateComputePipelineState(&desc) }.map(first_bind::born)?;
        Ok(Pass { root, pso })
    }
}

fn pass() -> Option<&'static Pass> {
    static MADE: OnceLock<Option<Pass>> = OnceLock::new();
    let device = &host()?.device;
    MADE.get_or_init(|| {
        Pass::new(device)
            .inspect_err(|e| tracing::warn!(error = %e, "indirect mesh records: no pass for a whole run, one pass for each buffer again"))
            .ok()
    })
    .as_ref()
}

pub(super) struct Table {
    heap: usize,
    first: u32,
    at: D3D12_GPU_DESCRIPTOR_HANDLE,
    sources: Vec<(u64, u64)>,
}

impl Table {
    pub(super) fn new(list: &HostList, views: &mut dyn Views) -> Option<Table> {
        pass()?;
        let (first, at) = views.places(list, BUFFERS)?;
        Some(Table { heap: views.heap(), first, at, sources: Vec::with_capacity(BUFFERS as usize) })
    }

    pub(super) fn number(&self, source: u64, end: u64) -> Option<u32> {
        self.sources.iter().position(|&(known, shown)| known == source && end <= shown).map(|n| n as u32)
    }

    pub(super) fn takes(
        &mut self,
        views: &mut dyn Views,
        (source, buffer, from): (u64, &ID3D12Resource, u64),
        end: u64,
    ) -> Option<u32> {
        let number = self.sources.len() as u32;
        let bytes = unsafe { buffer.GetDesc() }.Width.checked_sub(from)?.min(WINDOW);
        let holds = number < BUFFERS && self.heap == views.heap() && end <= bytes;
        if !holds || !views.shows(self.first + number, buffer, from, bytes) {
            return None;
        }
        self.sources.push((source, bytes));
        Some(number)
    }

    pub(super) fn runs(&self, list: &HostList, [asked, draws, told]: [u64; 3], most: u32) {
        let Some(pass) = pass() else { return };
        let (root, pso, table) = (pass.root.clone(), pass.pso.clone(), self.at);
        crate::diag::card_time::own(list, crate::diag::card_time::CLAMPS);
        list.list.notes().next_call(stages::DISPATCHED);
        list.list.call(move |l| unsafe {
            l.SetComputeRootSignature(&root);
            first_bind::set(l, &pso);
            l.SetComputeRootShaderResourceView(0, asked);
            l.SetComputeRootUnorderedAccessView(1, draws);
            l.SetComputeRootUnorderedAccessView(2, told);
            l.SetComputeRootDescriptorTable(3, table);
            l.Dispatch(most.div_ceil(64), 1, 1);
        });
    }
}

pub(super) fn named(number: u32, word: u32) -> u32 {
    word | number << NUMBER_AT
}

pub(super) fn joined() {
    JOINED.fetch_add(1, Relaxed);
}

pub(super) fn alone() {
    ALONE.fetch_add(u64::from(on()), Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_of_the_table_holds_the_buffer_and_the_last_place_a_view_shows() {
        let last = (WINDOW / 4 - 1) as u32;
        assert!(last >> NUMBER_AT == 0 && (BUFFERS - 1).leading_zeros() == NUMBER_AT);
        for number in 0..BUFFERS {
            let word = named(number, last);
            assert_eq!((word >> NUMBER_AT, word & ((1 << NUMBER_AT) - 1)), (number, last));
        }
        assert!(HEAD.contains(&format!("groups[{BUFFERS}]")) && HEAD.contains(&format!("at >> {NUMBER_AT}")));
    }

    #[test]
    fn it_is_off_until_asked() {
        for (value, on) in [(None, false), (Some(""), false), (Some("0"), false), (Some(" 1 "), true), (Some("On"), true)] {
            assert_eq!(asked(value), on, "{value:?}");
        }
    }
}
