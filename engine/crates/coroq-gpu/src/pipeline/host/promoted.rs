// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::{HostShader, PROMOTED_CBV_BASE, PROMOTED_SRV_BASE, PROMOTED_TABLE_SRV_SPACE, sites};
use windows::Win32::Graphics::Direct3D12::*;

use super::{BundlePlan, Stage};

pub(crate) const PROMOTED_STAGE_MAX_TABLES: usize = 4;

pub(crate) fn table_srv_range_flags(
    shapes: impl IntoIterator<Item = u8>,
    any_stage_stores: bool,
) -> D3D12_DESCRIPTOR_RANGE_FLAGS {
    let data = if any_stage_stores {
        D3D12_DESCRIPTOR_RANGE_FLAG_DATA_VOLATILE
    } else {
        D3D12_DESCRIPTOR_RANGE_FLAG_DATA_STATIC_WHILE_SET_AT_EXECUTE
    };
    if shapes.into_iter().any(|shape| matches!(shape & 0x7f, 10 | 11)) {
        data | D3D12_DESCRIPTOR_RANGE_FLAG_DESCRIPTORS_STATIC_KEEPING_BUFFER_BOUNDS_CHECKS
    } else {
        data
    }
}

pub(super) fn root_view(
    t: &HostShader,
    kind: D3D12_ROOT_PARAMETER_TYPE,
    slot: u8,
    param: u32,
    any_stage_stores: bool,
    (cbvs, ends): (&mut Vec<(u8, u32, u32)>, &mut Vec<u32>),
    srvs: &mut Vec<(u8, u8, u32, u32, u32)>,
) -> Option<D3D12_ROOT_DESCRIPTOR_FLAGS> {
    if kind == D3D12_ROOT_PARAMETER_TYPE_CBV
        && slot >= PROMOTED_CBV_BASE
        && let Some(&(_, table, entry)) = t.promoted_cbvs.iter().find(|c| c.0 == slot)
    {
        cbvs.push((table, entry, param));
        ends.push(fixed_read_end(t, table, entry));
        return Some(D3D12_ROOT_DESCRIPTOR_FLAG_DATA_STATIC_WHILE_SET_AT_EXECUTE);
    }
    if kind == D3D12_ROOT_PARAMETER_TYPE_SRV
        && (PROMOTED_SRV_BASE..sites::SLOT_RTAS).contains(&slot)
        && let Some(&(_, table, entry, max_bytes)) = t.promoted_srvs.iter().find(|s| s.0 == slot)
    {
        srvs.push((slot - PROMOTED_SRV_BASE, table, entry, max_bytes, param));
        return Some(if any_stage_stores {
            D3D12_ROOT_DESCRIPTOR_FLAG_DATA_VOLATILE
        } else {
            D3D12_ROOT_DESCRIPTOR_FLAG_DATA_STATIC_WHILE_SET_AT_EXECUTE
        });
    }
    None
}

fn fixed_read_end(t: &HostShader, slot: u8, entry: u32) -> u32 {
    entry
        .checked_mul(8)
        .and_then(|dword| t.constant_reads.iter().find(|r| (r.0, r.1) == (slot, dword)))
        .map_or(0, |r| r.2)
}

pub(super) fn tables(
    t: &HostShader,
    visibility: D3D12_SHADER_VISIBILITY,
    any_stage_stores: bool,
    params: &mut Vec<D3D12_ROOT_PARAMETER1>,
    ranges: &mut Vec<Box<D3D12_DESCRIPTOR_RANGE1>>,
    stage: &mut Stage,
) -> Option<()> {
    let mut table = |kind: D3D12_DESCRIPTOR_RANGE_TYPE, first: u8, count: u8, flags: D3D12_DESCRIPTOR_RANGE_FLAGS| {
        ranges.push(Box::new(D3D12_DESCRIPTOR_RANGE1 {
            RangeType: kind,
            NumDescriptors: u32::from(count),
            BaseShaderRegister: u32::from(first),
            RegisterSpace: PROMOTED_TABLE_SRV_SPACE,
            Flags: flags,
            OffsetInDescriptorsFromTableStart: 0,
        }));
        let range: *const D3D12_DESCRIPTOR_RANGE1 = &**ranges.last().expect("a range was just added");
        let param = params.len() as u32;
        params.push(D3D12_ROOT_PARAMETER1 {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER1_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE1 {
                    NumDescriptorRanges: 1,
                    pDescriptorRanges: range,
                },
            },
            ShaderVisibility: visibility,
        });
        param
    };
    let srv_shift = |shape: u8, reg: u8| if shape == 11 { 15u8.saturating_sub(reg) } else { 0xff };
    let (own, bundled) = t.table_srv_split();
    for &(reg, slot, entry, shape) in own {
        let param = table(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, reg, 1, table_srv_range_flags([shape], any_stage_stores));
        stage.promoted_table_srvs.push((srv_shift(shape, reg), slot, entry, shape, param));
    }
    if let Some((first, count)) = t.bundle_range() {
        let flags = table_srv_range_flags(bundled.iter().map(|e| e.3), any_stage_stores);
        let param = table(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, first, count, flags);
        let mut entries = Vec::with_capacity(bundled.len());
        for &(reg, slot, entry, shape) in bundled {
            entries.push((reg.checked_sub(first)?, srv_shift(shape, reg), slot, entry, shape));
        }
        stage.promoted_bundle = Some(BundlePlan::new(param, count, entries));
    }
    for &(reg, slot, first, count) in &t.promoted_samplers {
        let param = table(D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER, reg, count, D3D12_DESCRIPTOR_RANGE_FLAG_DESCRIPTORS_VOLATILE);
        stage.promoted_samplers.push((slot, first, count, param));
    }
    let uav_flags = |buffers: bool| {
        if buffers {
            D3D12_DESCRIPTOR_RANGE_FLAG_DATA_VOLATILE
                | D3D12_DESCRIPTOR_RANGE_FLAG_DESCRIPTORS_STATIC_KEEPING_BUFFER_BOUNDS_CHECKS
        } else {
            D3D12_DESCRIPTOR_RANGE_FLAG_DATA_VOLATILE
        }
    };
    let buffer = |shape: u8| matches!(shape & 0x3f, 10 | 11);
    let uav_shift = |shape: u8, reg: u8| {
        if shape & 0x3f == 11 { 15u8.saturating_sub(t.raw_uav_shift_base).saturating_sub(reg) } else { 0xff }
    };
    match t.promoted_table_uavs.as_slice() {
        [] => {}
        &[(reg, slot, entry, shape)] => {
            let param = table(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, reg, 1, uav_flags(buffer(shape)));
            stage.promoted_table_uavs.push((uav_shift(shape, reg), slot, entry, shape, param));
        }
        uavs => {
            let first = uavs.iter().map(|e| e.0).min()?;
            let last = uavs.iter().map(|e| e.0).max()?;
            let count = last.checked_sub(first)?.checked_add(1)?;
            let flags = uav_flags(uavs.iter().any(|e| buffer(e.3)));
            let param = table(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, first, count, flags);
            let entries = uavs
                .iter()
                .map(|&(reg, slot, entry, shape)| (reg - first, uav_shift(shape, reg), slot, entry, shape))
                .collect();
            stage.promoted_uav_bundle = Some(BundlePlan::new(param, count, entries));
        }
    }
    Some(())
}

pub(super) fn promoted_slots(stage: &Stage) -> Option<([u8; PROMOTED_STAGE_MAX_TABLES], u8)> {
    let mut slots = [0u8; PROMOTED_STAGE_MAX_TABLES];
    let mut n = 0;
    let bundled = stage.promoted_bundle.iter().flat_map(|b| b.entries.iter().map(|e| e.2));
    for slot in stage
        .promoted_srvs
        .iter()
        .map(|v| v.1)
        .chain(stage.promoted_table_srvs.iter().map(|v| v.1))
        .chain(bundled)
        .chain(stage.promoted_cbvs.iter().map(|v| v.0))
    {
        if !slots[..n].contains(&slot) {
            if n == PROMOTED_STAGE_MAX_TABLES {
                return None;
            }
            slots[n] = slot;
            n += 1;
        }
    }
    Some((slots, n as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_srv_range_flags_keep_buffer_bounds_checks() {
        let fixed = D3D12_DESCRIPTOR_RANGE_FLAG_DATA_STATIC_WHILE_SET_AT_EXECUTE;
        let volatile = D3D12_DESCRIPTOR_RANGE_FLAG_DATA_VOLATILE;
        let bounds = D3D12_DESCRIPTOR_RANGE_FLAG_DESCRIPTORS_STATIC_KEEPING_BUFFER_BOUNDS_CHECKS;
        for (shapes, stores, want) in [
            (&[2u8][..], false, fixed),
            (&[2][..], true, volatile),
            (&[0x82, 7, 4][..], false, fixed),
            (&[11][..], false, fixed | bounds),
            (&[10][..], true, volatile | bounds),
            (&[0x8a][..], false, fixed | bounds),
            (&[2, 5, 0x8a, 7][..], true, volatile | bounds),
            (&[][..], false, fixed),
        ] {
            assert_eq!(table_srv_range_flags(shapes.iter().copied(), stores), want, "{shapes:?} {stores}");
        }
        let all = table_srv_range_flags([2, 10, 11], true) | table_srv_range_flags([2, 10, 11], false);
        assert_eq!(all & D3D12_DESCRIPTOR_RANGE_FLAG_DESCRIPTORS_VOLATILE, D3D12_DESCRIPTOR_RANGE_FLAG_NONE);
        assert_eq!(all & D3D12_DESCRIPTOR_RANGE_FLAG_DATA_STATIC, D3D12_DESCRIPTOR_RANGE_FLAG_NONE);
    }
}
