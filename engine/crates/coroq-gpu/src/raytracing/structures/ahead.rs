// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_WRITEBUFFERIMMEDIATE_PARAMETER, ID3D12Device, ID3D12GraphicsCommandList, ID3D12GraphicsCommandList2, ID3D12Resource,
};
use windows::core::Interface;

use super::{CountsMemory, INSTANCES, INSTANCES_LAYOUT, Kernel, KernelLayout, compile_kernel, make_counts, peek_rt_state};
use crate::host::HostList;
use crate::memory::host_pools::{self, Pool};
use crate::presentation::between::rays::{HEAD, MOST, PIECE};

const WHAT: &str = "ray tracing instances half a step on";
const LAYOUT: KernelLayout = KernelLayout { srvs: INSTANCES_LAYOUT.srvs + 1, uavs: INSTANCES_LAYOUT.uavs + 1, ..INSTANCES_LAYOUT };
const TOLD: u32 = 1 + INSTANCES_LAYOUT.srvs;
const INTO: u32 = TOLD + 1;
const MET: u32 = INTO + INSTANCES_LAYOUT.uavs;
const TOLD_BYTES: u64 = (HEAD + MOST * PIECE) as u64;
const MET_BYTES: u64 = size_of::<Met>() as u64;

pub(crate) const AS_THE_TITLE_BUILDS: [u8; HEAD] = [0; HEAD];

type Met = [u32; 3];

pub(super) struct Ahead {
    told: ID3D12Resource,
    met: ID3D12Resource,
    count: usize,
}

fn pass(device: &ID3D12Device) -> Option<Kernel> {
    compile_kernel(device, WHAT, &format!("#define AHEAD\n{INSTANCES}"), &LAYOUT)
}

pub(super) fn made(device: &ID3D12Device) -> Option<(Kernel, Ahead)> {
    let ahead = Ahead::new(device)
        .inspect_err(|e| tracing::warn!(error = %e, "host ray tracing: the structures stay as they are in the image in the middle"))
        .ok()?;
    for (memory, buffer, bytes) in [(CountsMemory::Card, &ahead.told, TOLD_BYTES), (CountsMemory::Shared, &ahead.met, MET_BYTES)] {
        host_pools::committed(Pool::RayTracing, &memory.heap(), buffer);
        crate::host::note_buffer(WHAT, buffer, bytes);
        crate::host::name(buffer, || format!("host ray tracing: {WHAT}"));
    }
    Some((pass(device)?, ahead))
}

impl Ahead {
    fn new(device: &ID3D12Device) -> windows::core::Result<Ahead> {
        let (told, _) = make_counts(device, CountsMemory::Card, TOLD_BYTES)?;
        let (met, count) = make_counts(device, CountsMemory::Shared, MET_BYTES)?;
        Ok(Ahead { told, met, count: count as usize })
    }

    pub(super) fn bind(&self, l: &HostList) -> u32 {
        self.bind_on(&l.list)
    }

    fn bind_on(&self, list: &ID3D12GraphicsCommandList) -> u32 {
        unsafe {
            list.SetComputeRootShaderResourceView(TOLD, self.told.GetGPUVirtualAddress());
            list.SetComputeRootUnorderedAccessView(MET, self.met.GetGPUVirtualAddress());
        }
        INTO
    }

    fn met(&self) -> Met {
        unsafe { (self.count as *const Met).read_volatile() }
    }
}

fn held() -> Option<&'static Ahead> {
    peek_rt_state()?.copies.ahead.as_ref()
}

pub(crate) fn told() -> Option<&'static ID3D12Resource> {
    held().map(|ahead| &ahead.told)
}

fn says(told: &ID3D12Resource, list: &ID3D12GraphicsCommandList, again: bool) {
    if let Ok(list) = list.cast::<ID3D12GraphicsCommandList2>() {
        let head = D3D12_WRITEBUFFERIMMEDIATE_PARAMETER { Dest: unsafe { told.GetGPUVirtualAddress() }, Value: u32::from(again) };
        unsafe { list.WriteBufferImmediate(1, &head, None) };
    }
}

pub(crate) fn builds_again(list: &ID3D12GraphicsCommandList, again: bool) {
    if let Some(told) = told() {
        says(told, list, again);
    }
}

pub(crate) fn met_since() -> Option<Met> {
    static LAST: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
    let now = held()?.met();
    Some(std::array::from_fn(|n| now[n].wrapping_sub(LAST[n].swap(now[n], Ordering::Relaxed))))
}
