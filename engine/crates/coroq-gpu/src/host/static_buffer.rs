// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{Error, Interface, Result};

use super::Host;
use crate::memory::host_pools::Pool;

struct Filler {
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    sent: u64,
}

unsafe impl Send for Filler {}

static FILLER: Mutex<Option<Filler>> = Mutex::new(None);

impl Filler {
    fn new(device: &ID3D12Device) -> Result<Self> {
        let copy = D3D12_COMMAND_LIST_TYPE_COPY;
        unsafe {
            let queue: ID3D12CommandQueue =
                device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: copy, ..Default::default() })?;
            super::name(&queue, || "static buffers' copy queue".into());
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(copy)?;
            let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, copy, &allocator, None)?;
            list.Close()?;
            Ok(Self { queue, allocator, list, fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?, sent: 0 })
        }
    }

    fn copy(&mut self, to: &ID3D12Resource, from: &ID3D12Resource, bytes: u64) -> Result<()> {
        unsafe {
            self.allocator.Reset()?;
            self.list.Reset(&self.allocator, None)?;
            self.list.CopyBufferRegion(to, 0, from, 0, bytes);
            self.list.Close()?;
            let lists = [Some(self.list.cast::<ID3D12CommandList>()?)];
            self.sent += 1;
            super::queue_lock::serial(|| {
                self.queue.ExecuteCommandLists(&lists);
                self.queue.Signal(&self.fence, self.sent)
            })?;
            self.fence.SetEventOnCompletion(self.sent, HANDLE::default())?;
            match self.fence.GetCompletedValue() {
                u64::MAX => Err(Error::empty()),
                _ => Ok(()),
            }
        }
    }
}

impl Host {
    pub(crate) fn static_buffer(&self, pool: Pool, words: &[u32], what: &str) -> Option<ID3D12Resource> {
        let bytes = size_of_val(words) as u64;
        let (from, data) = self.upload_buffer(pool, bytes)?;
        unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), data.cast::<u32>(), words.len()) };
        let to = self.uav_buffer(pool, bytes)?;
        let mut filler = FILLER.lock().unwrap_or_else(|e| e.into_inner());
        let filled = match &mut *filler {
            Some(filler) => filler.copy(&to, &from, bytes),
            none => Filler::new(&self.device).and_then(|made| none.insert(made).copy(&to, &from, bytes)),
        };
        if let Err(e) = filled {
            tracing::warn!(target: "coroq_gpu::host", error = %e, bytes, what, "host buffers: a static buffer was not filled");
            std::mem::forget((to, from, filler.take()));
            return None;
        }
        super::name(&to, || what.into());
        Some(to)
    }
}
