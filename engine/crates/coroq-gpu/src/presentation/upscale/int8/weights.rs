// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_FENCE_FLAG_NONE, ID3D12CommandAllocator, ID3D12Fence, ID3D12GraphicsCommandList,
    ID3D12Resource,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

use crate::host::Host;
use crate::memory::host_pools::Pool;

const APART: usize = 4096;
const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Default)]
pub(super) struct Laid {
    bytes: Vec<u8>,
}

impl Laid {
    pub(super) fn add(&mut self, weights: &[u8]) -> u64 {
        let at = self.bytes.len().next_multiple_of(APART);
        self.bytes.resize(at, 0);
        self.bytes.extend_from_slice(weights);
        at as u64
    }

    pub(super) fn len(&self) -> usize {
        self.bytes.len()
    }

    pub(super) fn to_the_card(&self, host: &Host) -> Result<ID3D12Resource, String> {
        let size = self.bytes.len() as u64;
        let there = host.uav_buffer(Pool::Sharpen, size).ok_or("the card has no room for its weights")?;
        let (from, mapped) = host.upload_buffer(Pool::Upload, size).ok_or("there is no room to send its weights from")?;
        unsafe { std::ptr::copy_nonoverlapping(self.bytes.as_ptr(), mapped, self.bytes.len()) };
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let own = unsafe {
            (|| -> windows::core::Result<_> {
                let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(kind)?;
                let list: ID3D12GraphicsCommandList = host.device.CreateCommandList(0, kind, &allocator, None)?;
                let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
                list.CopyBufferRegion(&there, 0, &from, 0, size);
                list.Close()?;
                Ok((allocator, list, fence))
            })()
        };
        let own = own.map_err(|e| format!("there is no list to send its weights with ({e})"))?;
        let (_, list, fence) = &own;
        let sent = host.run_own(list, fence, 1).map_err(|e| format!("the list of its weights did not run ({e})"));
        let there_now = sent.and_then(|()| reached(fence));
        if there_now.is_err() {
            std::mem::forget((own, from, there.clone()));
        }
        there_now.map(|()| there)
    }
}

fn reached(fence: &ID3D12Fence) -> Result<(), String> {
    let done = unsafe {
        let event = CreateEventW(None, false, false, None).map_err(|e| format!("no event ({e})"))?;
        let waits = fence.SetEventOnCompletion(1, event);
        let done = waits.is_ok() && WaitForSingleObject(event, PATIENCE.as_millis() as u32) == WAIT_OBJECT_0;
        let _ = CloseHandle(event);
        done
    };
    if done { Ok(()) } else { Err(format!("the card did not take its weights in {PATIENCE:?}")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_are_laid_a_page_apart() {
        let mut laid = Laid::default();
        assert_eq!([laid.add(&[1; 5000]), laid.add(&[2; 1]), laid.add(&[3; 4096]), laid.add(&[4; 1])], [0, 8192, 12288, 16384]);
        assert_eq!(laid.len(), 16385);
        assert_eq!([4999, 5000, 8191, 8192, 8193, 12288].map(|at| laid.bytes[at]), [1, 0, 0, 2, 0, 3]);
    }
}
