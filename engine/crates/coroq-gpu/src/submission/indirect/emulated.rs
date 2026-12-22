// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::{ClampPipeline, check_record_layout, compile_clamp, encode_clamp_dispatches};
use crate::host::{HostList, host};
use crate::submission::barriers::{Wait, wait};

pub(crate) const DRAW: u32 = 0;
pub(crate) const DRAW_STRIDE: u32 = 16;

const HLSL: &str = r#"
cbuffer Records : register(b0) {
    uint corners;
    uint stride;
    uint records;
    uint first;
    uint2 unused;
};
StructuredBuffer<uint> groups : register(t0);
RWStructuredBuffer<uint> draws : register(u0);

[numthreads(64, 1, 1)]
void main(uint record : SV_DispatchThreadID) {
    if (record < records) {
        draws[record * 4] = corners;
        draws[record * 4 + 1] = min(groups[(first + record * stride) / 4], 65535);
        draws[record * 4 + 2] = 0;
        draws[record * 4 + 3] = 0;
    }
}
"#;

fn pipeline() -> Option<&'static ClampPipeline> {
    static MADE: OnceLock<Option<ClampPipeline>> = OnceLock::new();
    MADE.get_or_init(|| {
        compile_clamp(&host()?.device, HLSL)
            .inspect_err(|e| tracing::warn!(error = %e, "indirect mesh records: nothing turns them into draws, they are dropped"))
            .ok()
    })
    .as_ref()
}

pub(crate) fn draws_of(
    list: &HostList,
    corners: u32,
    (kind, stride, records): (u32, u32, u32),
    (from, at): (&ID3D12Resource, u64),
) -> Option<(ID3D12Resource, u64)> {
    let bytes = check_record_layout((kind, stride, records), at, None)?;
    let made = pipeline()?;
    let (to, to_at) = list.indirect_slot(u64::from(records) * u64::from(DRAW_STRIDE))?;
    let (base, first) = match at.checked_add(bytes).filter(|&end| end <= u64::from(u32::MAX)) {
        Some(_) => (0, at as u32),
        None => (at, 0),
    };
    let (source, target) = unsafe { (from.GetGPUVirtualAddress() + base, to.GetGPUVirtualAddress() + to_at) };
    let budget = list.budget()?;
    let constants = [corners, stride, records, first, 0, 0];
    encode_clamp_dispatches(made, list, budget, &[(source, source, target, constants, records)]);
    wait(list, Wait::ClampAfter);
    Some((to, to_at))
}
