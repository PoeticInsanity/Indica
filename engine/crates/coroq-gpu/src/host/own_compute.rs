// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::overlay::bench::drain;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Priority {
    Normal,
    High,
}

impl Priority {
    fn native(self) -> D3D12_COMMAND_QUEUE_PRIORITY {
        match self {
            Priority::Normal => D3D12_COMMAND_QUEUE_PRIORITY_NORMAL,
            Priority::High => D3D12_COMMAND_QUEUE_PRIORITY_HIGH,
        }
    }
}

pub(crate) struct OwnCompute {
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    ended: Mutex<u64>,
}

unsafe impl Send for OwnCompute {}
unsafe impl Sync for OwnCompute {}

static QUEUE: OnceLock<Option<OwnCompute>> = OnceLock::new();

pub(crate) fn own_compute(host: &Host, priority: Priority) -> Option<&'static OwnCompute> {
    QUEUE
        .get_or_init(|| match OwnCompute::new(&host.device, priority) {
            Ok(own) => {
                name(&own.queue, || "the layer's own compute queue".into());
                tracing::info!(target: "coroq_gpu::host", ?priority, "own compute queue: made, for work of the layer beside the title's");
                Some(own)
            }
            Err(e) => {
                tracing::warn!(target: "coroq_gpu::host", error = %e, "own compute queue: not made; its work stays on the graphics queue");
                None
            }
        })
        .as_ref()
}

#[cfg(test)]
pub(crate) fn made() -> Option<&'static OwnCompute> {
    QUEUE.get().and_then(Option::as_ref)
}

pub(super) fn drained() -> bool {
    QUEUE.get().and_then(Option::as_ref).is_none_or(OwnCompute::drained)
}

impl OwnCompute {
    pub(crate) fn new(device: &ID3D12Device, priority: Priority) -> windows::core::Result<OwnCompute> {
        unsafe {
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_COMPUTE,
                Priority: priority.native().0,
                ..Default::default()
            })?;
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            Ok(OwnCompute { queue, fence, ended: Mutex::new(0) })
        }
    }

    pub(crate) fn ticks_per_ms(&self) -> Option<f64> {
        unsafe { self.queue.GetTimestampFrequency() }.ok().filter(|&hz| hz > 0).map(|hz| hz as f64 / 1e3)
    }

    pub(crate) fn run(&self, list: &ID3D12GraphicsCommandList, fence: &ID3D12Fence, after: u64, then: u64) -> windows::core::Result<()> {
        let one = [Some(list.cast::<ID3D12CommandList>()?)];
        {
            let _turn = self.ended.lock().unwrap_or_else(|e| e.into_inner());
            unsafe {
                if fence.GetCompletedValue() < after {
                    self.queue.Wait(fence, after)?;
                    queue_trail::wait(&self.queue, fence, after);
                }
                queue_lock::serial_apart(true, || self.queue.ExecuteCommandLists(&one));
                self.queue.Signal(fence, then)?;
            }
            queue_trail::signal(&self.queue, fence, then);
        }
        drain::signalled(drain::Queue::Compute, fence, then);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn holds_until(&self, fence: &ID3D12Fence, value: u64) {
        unsafe { self.queue.Wait(fence, value) }.expect("a wait");
    }

    fn drained(&self) -> bool {
        let mut ended = self.ended.lock().unwrap_or_else(|e| e.into_inner());
        *ended += 1;
        unsafe { self.queue.Signal(&self.fence, *ended).is_ok() && self.fence.SetEventOnCompletion(*ended, HANDLE::default()).is_ok() }
    }
}
