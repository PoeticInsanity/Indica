// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::Interface;

use super::{LARGEST, SlabHeap};
use crate::host::create_times;
use crate::memory::{card_budget, host_pools};

pub(super) fn buffer(bytes: u64) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    }
}

pub(super) fn place(device: &ID3D12Device, heap: &ID3D12Heap, at: u64, width: u64) -> Option<ID3D12Resource> {
    let mut desc = buffer(width);
    desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    let mut made = None;
    unsafe { device.CreatePlacedResource(heap, at, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made) }.ok()?;
    made
}

fn zeros(device: &ID3D12Device) -> Option<ID3D12Resource> {
    let props = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut resource = None;
    card_budget::required_heap(LARGEST);
    let start = Instant::now();
    let result = unsafe {
        device.CreateCommittedResource(
            &props,
            D3D12_HEAP_FLAG_NONE,
            &buffer(LARGEST),
            D3D12_RESOURCE_STATE_COMMON,
            None,
            &mut resource,
        )
    };
    create_times::note(create_times::Kind::CopiesBuffer, start);
    let Some(resource) = result.ok().and(resource).and_then(|r| crate::memory::heaps::zeroed(device, r, LARGEST)) else {
        card_budget::ungrow(LARGEST);
        return None;
    };
    host_pools::committed(host_pools::Pool::Copies, &props, &resource);
    crate::host::name(&resource, || "zeros for the small copies' clears".into());
    Some(resource)
}

pub(super) struct Queue {
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    zeros: ID3D12Resource,
    sent: u64,
}

fn complete(done: u64, sent: u64) -> bool {
    done != u64::MAX && done >= sent
}

impl Queue {
    pub(super) fn new(device: &ID3D12Device) -> Option<Self> {
        let copy = D3D12_COMMAND_LIST_TYPE_COPY;
        let zeros = zeros(device)?;
        unsafe {
            let queue: ID3D12CommandQueue =
                device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: copy, ..Default::default() }).ok()?;
            crate::host::name(&queue, || "small copies' clear queue".into());
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(copy).ok()?;
            let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, copy, &allocator, None).ok()?;
            list.Close().ok()?;
            Some(Self { queue, allocator, list, fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).ok()?, zeros, sent: 0 })
        }
    }

    pub(super) fn clear(&mut self, device: &ID3D12Device, ranges: &[(&SlabHeap, u64, u64)]) -> Option<()> {
        self.sent = self.sent.checked_add(1)?;
        let mut targets = Vec::with_capacity(ranges.len());
        unsafe {
            self.allocator.Reset().ok()?;
            self.list.Reset(&self.allocator, None).ok()?;
            for &(heap, at, len) in ranges {
                let len = len.min(LARGEST);
                let (target, at) = heap.cleared_through(device, at, len)?;
                self.list.CopyBufferRegion(&target, at, &self.zeros, 0, len);
                targets.push(target);
            }
            self.list.Close().ok()?;
            if !super::super::later::wait(&self.queue) {
                return None;
            }
            self.queue.ExecuteCommandLists(&[Some(self.list.cast().ok()?)]);
        }
        if !self.wait() {
            std::mem::forget(targets);
            return None;
        }
        drop(targets);
        Some(())
    }

    fn wait(&self) -> bool {
        unsafe {
            if self.queue.Signal(&self.fence, self.sent).is_err() {
                return false;
            }
            let done = self.fence.GetCompletedValue();
            if complete(done, self.sent) {
                return true;
            }
            done != u64::MAX
                && self.fence.SetEventOnCompletion(self.sent, HANDLE::default()).is_ok()
                && complete(self.fence.GetCompletedValue(), self.sent)
        }
    }
}

#[cfg(test)]
#[test]
fn the_clear_fence_must_have_landed_on_a_live_device() {
    assert!(!complete(4, 5));
    assert!(complete(5, 5));
    assert!(!complete(u64::MAX, 5));
}
