// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::host::promoted::{null_srv, null_uav, view_shape};
use super::super::host::{TextureUse, is_texture_view, view_address, write_address, write_shift};
use super::*;

const NULL_SHAPE: u8 = 2;
const NULLS: u32 = 2;

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = !matches!(
            std::env::var("COROQ_BUNDLE_FROM_STAGED").ok().as_deref().map(str::trim),
            Some("0" | "off" | "false")
        );
        tracing::info!(
            on,
            "promoted table views: the staged views every list shares are {} (COROQ_BUNDLE_FROM_STAGED{})",
            if on { "what a bundle's slots are copied from" } else { "not used by a bundle, whose list makes its own" },
            if on { "=0: each list makes its own" } else { "" }
        );
        on
    })
}

pub(super) struct Twin {
    _heap: ID3D12DescriptorHeap,
    cpu: usize,
    step: usize,
    slots: u32,
}

impl Twin {
    pub(super) fn new(slots: u32, step: u32) -> Option<Self> {
        if !enabled() {
            return None;
        }
        let host = crate::host::host()?;
        let heap: ID3D12DescriptorHeap = unsafe {
            host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: slots + NULLS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                NodeMask: 0,
            })
        }
        .inspect_err(|e| tracing::warn!(error = %e, slots, "staged views: no heap to copy them from, each list makes its bundles' views"))
        .ok()?;
        let cpu = unsafe { heap.GetCPUDescriptorHandleForHeapStart() }.ptr;
        let twin = Twin { _heap: heap, cpu, step: step as usize, slots };
        null_srv(NULL_SHAPE, twin.null(false));
        null_uav(NULL_SHAPE, twin.null(true));
        Some(twin)
    }

    pub(super) fn at(&self, slot: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        D3D12_CPU_DESCRIPTOR_HANDLE { ptr: self.cpu + slot as usize * self.step }
    }

    fn null(&self, unordered: bool) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        self.at(self.slots + u32::from(unordered))
    }
}

impl Heap {
    pub(super) fn making(&self, slot: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        self.twin.as_ref().map_or_else(|| cpu(self, slot), |twin| twin.at(slot))
    }

    pub(super) fn show(&self, slot: u32, resource: Option<&ID3D12Resource>) {
        let Some(twin) = &self.twin else { return };
        let Some(host) = crate::host::host() else { return };
        let (to, from) = (cpu(self, slot), twin.at(slot));
        unsafe { host.device.CopyDescriptorsSimple(1, to, from, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) };
        crate::diag::view_targets::record_descriptor_write(to, resource, "as a staged view");
        crate::diag::view_targets::record_descriptor_write(from, None, "as a staged view");
    }

    pub(super) fn write_look(&self, slot: u32, look: Look) {
        write_shift(self.shifts(), self.base + slot, look.shift);
        write_address(self.addresses(), self.base + slot, look.address);
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Look {
    pub(crate) shift: u32,
    pub(crate) address: u64,
    pub(crate) shape: u8,
    pub(crate) texture: bool,
    pub(crate) plain: bool,
    pub(crate) names: Names,
}

const _: () = assert!(size_of::<Look>() == 16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Names {
    Memory,
    Nothing,
    Streamed,
}

impl Names {
    pub(crate) fn of(view: &View) -> Self {
        if of_nothing(view) {
            Names::Nothing
        } else if crate::textures::events::shows_handle(view) {
            Names::Streamed
        } else {
            Names::Memory
        }
    }
}

impl Look {
    pub(super) fn of(view: &View, texture: Option<&TextureUse>, shift: u32) -> Self {
        let shows_texture = is_texture_view(view);
        Look {
            shift,
            address: view_address(view),
            shape: view_shape(view),
            texture: shows_texture,
            plain: !shows_texture || of_nothing(view) || texture.is_some_and(|t| t.placed.is_none()),
            names: Names::of(view),
        }
    }
}

impl Taken {
    pub(crate) fn look(&self) -> Look {
        match &self.shows {
            Shows::Kept(k) => live_ref(*k).look,
            Shows::Framed(f) => live_ref(*f).look,
        }
    }

    pub(crate) fn source(&self) -> Option<D3D12_CPU_DESCRIPTOR_HANDLE> {
        let slot = match &self.shows {
            Shows::Kept(k) => live_ref(*k).staged.slot,
            Shows::Framed(f) => live_ref(*f).slot,
        };
        Some(heap()?.twin.as_ref()?.at(slot))
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn null_source(unordered: bool) -> Option<D3D12_CPU_DESCRIPTOR_HANDLE> {
    #[cfg(test)]
    if TEST_OFF.get() {
        return None;
    }
    Some(heap()?.twin.as_ref()?.null(unordered))
}

pub(crate) fn has_entry(r: &Record) -> bool {
    match r.generation >> KIND_SHIFT {
        0 => true,
        PLACED | MIP => carried_entry(r).is_some(),
        _ => false,
    }
}

pub(crate) fn shown(r: &Record, live: &Live) -> Option<Taken> {
    debug_assert!(live.serial() != 0, "a staged view shown by a list not live");
    let (e, generation, words) = match r.generation >> KIND_SHIFT {
        0 => (entry_made(r.i)?, r.generation, None),
        kind @ (PLACED | MIP) => {
            if kind == PLACED
                && let Some(c) = carried(r)
            {
                return take_carried(&c);
            }
            let (i, generation) = carried_entry(r)?;
            (PLACED_TABLE.made(i)?, generation, Some(u64::from(r.generation) << 32 | u64::from(r.i)))
        }
        _ => return None,
    };
    let kept = kept_answering(e, e.key.load(Acquire), generation, words)?;
    touch(&e.used, now());
    Some(Taken { shows: Shows::Kept(kept), found: Found::Table, made: false })
}
