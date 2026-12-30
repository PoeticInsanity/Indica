// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::diag::long_send::{self, Call};
use crate::overlay::bench::drain;

mod clock;
mod lane;

use clock::Clock;
pub(crate) use lane::Lane;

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

pub(crate) type Mark = (ID3D12Fence, u64);

pub(crate) struct OwnQueue {
    queue: ID3D12CommandQueue,
    kind: D3D12_COMMAND_LIST_TYPE,
    fence: ID3D12Fence,
    ended: Mutex<u64>,
}

unsafe impl Send for OwnQueue {}
unsafe impl Sync for OwnQueue {}

static COMPUTE: OnceLock<Option<OwnQueue>> = OnceLock::new();
static GRAPHICS: OnceLock<Option<OwnQueue>> = OnceLock::new();
static COPY: OnceLock<Option<OwnQueue>> = OnceLock::new();

pub(crate) fn own_compute(host: &Host, priority: Priority) -> Option<&'static OwnQueue> {
    COMPUTE.get_or_init(|| OwnQueue::made(host, D3D12_COMMAND_LIST_TYPE_COMPUTE, priority)).as_ref()
}

pub(crate) fn own_graphics(host: &Host) -> Option<&'static OwnQueue> {
    GRAPHICS.get_or_init(|| OwnQueue::made(host, D3D12_COMMAND_LIST_TYPE_DIRECT, Priority::High)).as_ref()
}

pub(crate) fn own_copy(host: &Host) -> Option<&'static OwnQueue> {
    COPY.get_or_init(|| OwnQueue::made(host, D3D12_COMMAND_LIST_TYPE_COPY, Priority::Normal)).as_ref()
}

#[cfg(test)]
pub(crate) fn compute_made() -> Option<&'static OwnQueue> {
    COMPUTE.get().and_then(Option::as_ref)
}

pub(super) fn drained() -> bool {
    [&COMPUTE, &GRAPHICS, &COPY].into_iter().filter_map(|own| own.get()?.as_ref()).all(OwnQueue::drained)
}

impl Host {
    pub(crate) fn queue_after(&self, queue: usize, fence: &ID3D12Fence, value: u64) -> bool {
        let waits = unsafe { fence.GetCompletedValue() } < value;
        if waits {
            issue::wait(self, &self.queues[queue], fence, value, "a host queue could not be told to wait for a queue of the layer's own");
        }
        waits
    }
}

impl OwnQueue {
    fn made(host: &Host, kind: D3D12_COMMAND_LIST_TYPE, priority: Priority) -> Option<OwnQueue> {
        match OwnQueue::new(&host.device, kind, priority) {
            Ok(own) => {
                name(&own.queue, || format!("the layer's own {} queue", own.word()));
                tracing::info!(
                    target: "coroq_gpu::host",
                    ?priority,
                    "own {} queue: made, for work of the layer beside the title's",
                    own.word()
                );
                Some(own)
            }
            Err(e) => {
                tracing::warn!(
                    target: "coroq_gpu::host",
                    error = %e,
                    "own queue: the card gives none of kind {}; its work stays on the title's graphics queue",
                    kind.0
                );
                None
            }
        }
    }

    fn new(device: &ID3D12Device, kind: D3D12_COMMAND_LIST_TYPE, priority: Priority) -> windows::core::Result<OwnQueue> {
        unsafe {
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: kind,
                Priority: priority.native().0,
                ..Default::default()
            })?;
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            Ok(OwnQueue { queue, kind, fence, ended: Mutex::new(0) })
        }
    }

    fn word(&self) -> &'static str {
        match self.kind {
            D3D12_COMMAND_LIST_TYPE_COMPUTE => "compute",
            D3D12_COMMAND_LIST_TYPE_COPY => "copy",
            _ => "graphics",
        }
    }

    fn place(&self) -> usize {
        if self.kind == D3D12_COMMAND_LIST_TYPE_COMPUTE { 2 } else { 3 }
    }

    pub(crate) fn ticks_per_ms(&self) -> Option<f64> {
        unsafe { self.queue.GetTimestampFrequency() }.ok().filter(|&hz| hz > 0).map(|hz| hz as f64 / 1e3)
    }

    fn calibration(&self) -> Option<frame_time::Calibration> {
        let (mut card, mut cpu) = (0, 0);
        unsafe {
            self.queue.GetClockCalibration(&mut card, &mut cpu).ok()?;
            let hz = self.queue.GetTimestampFrequency().ok()?;
            frame_time::Calibration::new(card, cpu as i64, hz, crate::diag::frame_chain::frequency())
        }
    }

    pub(crate) fn run(
        &self,
        list: &ID3D12GraphicsCommandList,
        after: &[(&ID3D12Fence, u64)],
        (fence, then): (&ID3D12Fence, u64),
    ) -> windows::core::Result<()> {
        let one = [Some(list.cast::<ID3D12CommandList>()?)];
        {
            let _turn = self.ended.lock().unwrap_or_else(|e| e.into_inner());
            unsafe {
                for &(fence, value) in after {
                    if fence.GetCompletedValue() < value {
                        self.queue.Wait(fence, value)?;
                        queue_trail::wait(&self.queue, fence, value);
                    }
                }
                queue_lock::serial_apart(true, || {
                    let _long = long_send::inside(Call::Execute, "beside", "ours", 1);
                    self.queue.ExecuteCommandLists(&one);
                });
                let _long = long_send::inside(Call::Signal, "beside", "ours", 0);
                self.queue.Signal(fence, then)?;
            }
            queue_trail::signal(&self.queue, fence, then);
        }
        let queue = if self.kind == D3D12_COMMAND_LIST_TYPE_DIRECT { drain::Queue::Graphics } else { drain::Queue::Compute };
        drain::signalled(queue, fence, then);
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
