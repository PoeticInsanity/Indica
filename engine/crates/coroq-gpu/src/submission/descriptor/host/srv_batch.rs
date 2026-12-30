// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, OnceCell};

use windows::Win32::Graphics::Direct3D12::*;

use super::kept_slots::KeptResource;

const BATCH_SRVS: u32 = 256;
const GONE_TOGETHER: usize = 256;

pub(super) type SrvKey = (usize, [u32; 10]);

pub(super) struct CachedSrv<O> {
    cpu: D3D12_CPU_DESCRIPTOR_HANDLE,
    _owner: O,
}

struct Scratch {
    _heap: ID3D12DescriptorHeap,
    start: usize,
    step: usize,
}

impl Scratch {
    fn at(&self, i: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        D3D12_CPU_DESCRIPTOR_HANDLE { ptr: self.start + i as usize * self.step }
    }
}

#[derive(Default)]
pub(super) struct SrvCache {
    scratch: OnceCell<Option<Scratch>>,
    pub(super) entries: crate::host::FastMap<SrvKey, CachedSrv<std::sync::Arc<crate::textures::events::Hosted>>>,
}

thread_local! {
    static SPARE_SRVS: Cell<SrvCache> = Cell::default();
}

pub(crate) struct RemakeBatch {
    pub(super) cache: Option<SrvCache>,
    gone: Vec<ID3D12Resource>,
    most_gone: usize,
}

impl RemakeBatch {
    pub(crate) fn new(count: usize) -> Self {
        Self::of(count, crate::textures::events::slots_by_place())
    }

    fn of(count: usize, groups: bool) -> Self {
        Self {
            cache: (count > 1).then(|| SPARE_SRVS.try_with(Cell::take).unwrap_or_default()),
            gone: Vec::new(),
            most_gone: if groups { count.min(GONE_TOGETHER) } else { 0 },
        }
    }

    pub(super) fn let_go(&mut self, old: Option<KeptResource>) {
        match old {
            Some(KeptResource { resource, direct_lease: None }) if self.cache.is_some() && self.most_gone != 0 => {
                if self.gone.is_empty() {
                    self.gone.reserve_exact(self.most_gone);
                }
                self.gone.push(resource);
                if self.gone.len() == self.most_gone {
                    self.retire();
                }
            }
            Some(alone) => alone.retire(),
            None => {}
        }
    }

    fn retire(&mut self) {
        if !self.gone.is_empty() {
            crate::host::retire(std::mem::take(&mut self.gone));
        }
    }
}

impl Drop for RemakeBatch {
    fn drop(&mut self) {
        self.retire();
        if let Some(mut cache) = self.cache.take() {
            cache.entries.clear();
            let _ = SPARE_SRVS.try_with(|spare| spare.set(cache));
        }
    }
}

impl SrvCache {
    pub(super) fn scratch_at(&self, device: &ID3D12Device, i: u32) -> Option<D3D12_CPU_DESCRIPTOR_HANDLE> {
        self.scratch.get_or_init(|| make_scratch(device)).as_ref().map(|s| s.at(i))
    }
}

fn make_scratch(device: &ID3D12Device) -> Option<Scratch> {
    let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
    unsafe {
        let heap: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: BATCH_SRVS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                NodeMask: 0,
            })
            .ok()?;
        let start = heap.GetCPUDescriptorHandleForHeapStart().ptr;
        let step = device.GetDescriptorHandleIncrementSize(kind) as usize;
        Some(Scratch { _heap: heap, start, step })
    }
}

pub(super) fn write_batch_srv<O: Clone>(
    entries: &mut crate::host::FastMap<SrvKey, CachedSrv<O>>,
    key: SrvKey,
    owner: &O,
    dst: D3D12_CPU_DESCRIPTOR_HANDLE,
    scratch: impl FnOnce(u32) -> Option<D3D12_CPU_DESCRIPTOR_HANDLE>,
    create: impl FnOnce(D3D12_CPU_DESCRIPTOR_HANDLE) -> Option<()>,
    copy: impl FnOnce(D3D12_CPU_DESCRIPTOR_HANDLE, D3D12_CPU_DESCRIPTOR_HANDLE, bool),
) -> Option<()> {
    let next = entries.len() as u32;
    let (cached, hit) = match entries.entry(key) {
        std::collections::hash_map::Entry::Occupied(e) => (e.into_mut(), true),
        std::collections::hash_map::Entry::Vacant(e) => {
            let Some(cpu) = (next < BATCH_SRVS).then(|| scratch(next)).flatten() else {
                return create(dst);
            };
            create(cpu)?;
            (e.insert(CachedSrv { cpu, _owner: owner.clone() }), false)
        }
    };
    copy(dst, cached.cpu, hit);
    Some(())
}

#[cfg(test)]
mod tests;
