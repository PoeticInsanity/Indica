// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use coroq_shader::HwStage;
use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use crate::host::HostList;
use crate::pipeline::host::HostPipeline;
use crate::host::vendor_profile::{self, Lever};
use crate::submission::barriers::{
    ACCESS_INDIRECT_ARGUMENT, ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS, GlobalBarrier,
    SYNC_COMPUTE_SHADING, SYNC_EXECUTE_INDIRECT,
};

const DISPATCH: u32 = 2;

const MESH: u32 = 10;

pub(crate) const BEFORE: GlobalBarrier = GlobalBarrier {
    sync: [
        SYNC_COMPUTE_SHADING,
        SYNC_COMPUTE_SHADING | SYNC_EXECUTE_INDIRECT,
    ],
    access: [
        ACCESS_UNORDERED_ACCESS,
        ACCESS_SHADER_RESOURCE | ACCESS_INDIRECT_ARGUMENT,
    ],
};

pub(crate) static OFF: AtomicBool = AtomicBool::new(false);

static ON: OnceLock<bool> = OnceLock::new();

#[cfg(test)]
pub(crate) static CARD_FOR_TESTS: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

#[cfg(test)]
pub(crate) static CALLS: [std::sync::atomic::AtomicU32; 2] =
    [const { std::sync::atomic::AtomicU32::new(0) }; 2];

pub(crate) fn wanted(value: Option<&str>, vendor: u32) -> bool {
    vendor_profile::state(Lever::IndirectGuard, value, vendor) == Some(true)
}

pub(crate) fn decided() -> bool {
    if let Some(&on) = ON.get() {
        return on;
    }
    let value = std::env::var("COROQ_INDIRECT_GUARD").ok();
    let Some(vendor) = crate::host::made_profile_vendor() else {
        return wanted(value.as_deref(), 0);
    };
    #[cfg(test)]
    let vendor = match CARD_FOR_TESTS.load(Relaxed) {
        0 => vendor,
        other => other,
    };
    *ON.get_or_init(|| {
        let on = wanted(value.as_deref(), vendor);
        OFF.store(!on, Relaxed);
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            vendor = %format!("{vendor:#06x}"),
            "indirect guard: {} ({})",
            if on {
                "a barrier ahead of compute and counted executions, dispatch records bounded"
            } else {
                "off"
            },
            if vendor_profile::asked(value.as_deref()).is_some() {
                "COROQ_INDIRECT_GUARD set"
            } else {
                "auto: off on every card; COROQ_INDIRECT_GUARD=1 turns it on"
            }
        );
        on
    })
}

static MESH_ON: OnceLock<bool> = OnceLock::new();

pub(crate) fn mesh_decided() -> bool {
    *MESH_ON.get_or_init(|| {
        let value = std::env::var(Lever::IndirectMeshGuard.switch()).ok();
        let vendor = crate::host::made_profile_vendor().unwrap_or(0);
        let on = vendor_profile::state(Lever::IndirectMeshGuard, value.as_deref(), vendor) == Some(true);
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "indirect mesh guard: {} (COROQ_INDIRECT_MESH_GUARD: off on every card, 1 on)",
            if on {
                "indirect mesh records bounded: a record over 65,535 groups runs empty, y and z cut to 1, the list's \
                 budget bounds the rest"
            } else {
                "off"
            }
        );
        on
    })
}

static ONE_D_ON: OnceLock<bool> = OnceLock::new();

fn one_d_wanted(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim(), "1" | "on"))
}

fn one_d_decided() -> bool {
    *ONE_D_ON.get_or_init(|| {
        let value = std::env::var("COROQ_INDIRECT_MESH_1D").ok();
        let on = one_d_wanted(value.as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "indirect mesh records: {} (COROQ_INDIRECT_MESH_1D: off by default, 1 on; on, its bounding pass costs a large share of the card's time)",
            if on {
                "a single record (x, 0, 0) of a one-dimensional translated mesh program without amplification runs \
                 as (x, 1, 1)"
            } else {
                "a record (x, 0, 0) runs no groups"
            }
        );
        on
    })
}

fn one_dimensional(p: &HostPipeline) -> bool {
    p.mesh
        && !p.compute
        && p.stages.first().is_some_and(|stage| {
            let t = stage.translated();
            t.host.stage == HwStage::Ms && !t.replaced
        })
}

pub(crate) fn one_d(p: &HostPipeline, kind: u32, max: u32, counted: bool) -> bool {
    kind == MESH && max == 1 && !counted && one_d_decided() && one_dimensional(p)
}

pub(crate) fn skipped(kind: u32, one_d: bool, watched: Option<u32>) -> bool {
    watched.is_none() && OFF.load(Relaxed) && !(kind == MESH && (one_d || mesh_decided()))
}

pub(crate) fn order_mesh(list: &HostList) {
    #[cfg(feature = "diagnostics")]
    list.note_op(|| format!("wait (ours, indirect mesh records): global {}", BEFORE.text()));
    list.list7.global_barrier(BEFORE);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn guard(
    list: &HostList,
    (kind, stride, max): (u32, u32, u32),
    records: (&ID3D12Resource, u64),
    count: Option<(&ID3D12Resource, u64)>,
    by_the_next_pass: bool,
    ordered: bool,
    one_d: bool,
    watched: Option<u32>,
) -> Option<(ID3D12Resource, u64)> {
    #[cfg(test)]
    CALLS[0].fetch_add(1, Relaxed);
    let place = watched.unwrap_or(0) << super::WATCHED_BIT;
    if kind == MESH && !by_the_next_pass && (one_d || watched.is_some() || mesh_decided()) {
        if !ordered && (one_d || mesh_decided()) {
            order_mesh(list);
        }
        let how = mesh_flags(watched.is_some() || mesh_decided(), one_d) | place;
        return mesh(list, (kind, stride, max), records, count, how);
    }
    let on = decided();
    if !on && watched.is_none() {
        return None;
    }
    if on && !ordered && (kind == DISPATCH || count.is_some()) {
        #[cfg(feature = "diagnostics")]
        list.note_op(|| format!("wait (ours, indirect guard): global {}", BEFORE.text()));
        list.list7.global_barrier(BEFORE);
        #[cfg(test)]
        CALLS[1].fetch_add(1, Relaxed);
    }
    if by_the_next_pass || (kind != DISPATCH && watched.is_none()) {
        return None;
    }
    let spec = (kind, stride, max);
    let bytes = super::check_record_layout(spec, records.1, count.map(|(_, at)| at))?;
    let (clamp, budget) = (super::clamp()?, list.budget()?);
    let (scratch, at) = list.indirect_slot(bytes)?;
    let how = if kind == DISPATCH { super::FLAG_GUARDED } else { 0 } | place;
    super::clamp_with_barrier(
        list,
        clamp,
        (&scratch, at),
        budget,
        records,
        count,
        spec,
        how,
    )
    .then_some((scratch, at))
}

fn mesh_flags(guarded: bool, one_d: bool) -> u32 {
    match (guarded, one_d) {
        (true, false) => 0,
        (true, true) => super::FLAG_ONE_D,
        (false, _) => super::FLAG_GUARDED | super::FLAG_ONE_D | super::FLAG_AS_MADE,
    }
}

fn mesh(
    list: &HostList,
    spec: (u32, u32, u32),
    records: (&ID3D12Resource, u64),
    count: Option<(&ID3D12Resource, u64)>,
    how: u32,
) -> Option<(ID3D12Resource, u64)> {
    let made = (|| {
        let bytes = super::check_record_layout(spec, records.1, count.map(|(_, at)| at))?;
        let (clamp, budget) = (super::clamp()?, list.budget()?);
        let (scratch, at) = list.indirect_slot(bytes)?;
        super::clamp_with_barrier(list, clamp, (&scratch, at), budget, records, count, spec, how)
            .then_some((scratch, at))
    })();
    if made.is_none() {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                target: "coroq_gpu::host",
                stride = spec.1,
                max = spec.2,
                how,
                "indirect mesh records: a record set could not be bounded; it runs as the title made it (said once)"
            );
        });
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_dimensional_form_is_off_unless_turned_on() {
        assert!(!one_d_wanted(None));
        assert!(one_d_wanted(Some("1")));
        assert!(!one_d_wanted(Some("0")));
        assert!(!one_d_wanted(Some(" off ")));
    }

    #[test]
    fn mesh_records_keep_their_guard_and_gain_the_one_dimensional_form() {
        assert_eq!(mesh_flags(true, false), 0);
        assert_eq!(mesh_flags(true, true), super::super::FLAG_ONE_D);
        let alone = mesh_flags(false, true);
        assert_ne!(alone & super::super::FLAG_GUARDED, 0);
        assert_ne!(alone & super::super::FLAG_ONE_D, 0);
        assert_ne!(alone & super::super::FLAG_AS_MADE, 0);
    }
}
