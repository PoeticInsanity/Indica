// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) mod even;
mod first;
pub(crate) mod gate;
mod stand_ins;
mod wake;

pub(super) use first::ahead::sent;
pub(crate) use first::ahead::Place;
pub(super) use stand_ins::StandIns;

use std::sync::atomic::AtomicU64;

use super::*;
use crate::overlay::bench::drain;

pub(crate) struct PresentQueue {
    pub(crate) queue: ID3D12CommandQueue,
    pub(crate) fence: ID3D12Fence,
    graphics: ID3D12CommandQueue,
    sent: Mutex<u64>,
    waits: Mutex<Vec<(ID3D12Fence, u64)>>,
    first: OnceLock<windows::core::Result<std::sync::Arc<first::First>>>,
    wake: OnceLock<windows::core::Result<std::sync::Arc<wake::Wake>>>,
}

unsafe impl Send for PresentQueue {}
unsafe impl Sync for PresentQueue {}

static QUEUE: OnceLock<Option<PresentQueue>> = OnceLock::new();

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Asked {
    Off,
    Auto,
    On,
}

fn asked() -> Asked {
    asked_by(std::env::var("COROQ_FG_PRESENT_QUEUE").ok().as_deref())
}

fn asked_by(value: Option<&str>) -> Asked {
    match value.map(str::trim) {
        Some("0") => Asked::Off,
        Some("1") => Asked::On,
        _ => Asked::Auto,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::host) enum Holder {
    Nobody,
    FsrSwapChain,
}

fn takes(asked: Asked, holder: Holder, display_elsewhere: bool) -> bool {
    holder == Holder::Nobody
        && match asked {
            Asked::Off => false,
            Asked::On => true,
            Asked::Auto => !display_elsewhere,
        }
}

pub(super) fn make(
    device: &ID3D12Device,
    graphics: &ID3D12CommandQueue,
    holder: Holder,
    display_elsewhere: bool,
) -> Option<&'static PresentQueue> {
    QUEUE
        .get_or_init(|| {
            if crate::presentation::antilag::same_queue() {
                tracing::info!("AMD presentation compatibility: using the graphics queue");
                return None;
            }
            if !takes(asked(), holder, display_elsewhere) {
                if asked() != Asked::Off && holder != Holder::Nobody {
                    tracing::info!(
                        target: "coroq_gpu::host",
                        holder = ?holder,
                        "present queue: not made, another route presents the swap chain's pictures (COROQ_FG_PRESENT_QUEUE)"
                    );
                } else if asked() == Asked::Auto && display_elsewhere {
                    tracing::info!(
                        target: "coroq_gpu::host",
                        "present queue: not made, the window's display is on another card and Windows copies the \
                         pictures there; the swap chain presents from the graphics queue (COROQ_FG_PRESENT_QUEUE=1 \
                         makes it anyway)"
                    );
                }
                return None;
            }
            match PresentQueue::new(device, graphics) {
                Ok(queue) => {
                    tracing::info!(target: "coroq_gpu::host", "present queue: the swap chain presents from a queue of its own (COROQ_FG_PRESENT_QUEUE)");
                    Some(queue)
                }
                Err(e) => {
                    tracing::warn!(
                        target: "coroq_gpu::host",
                        error = %e,
                        "present queue: not made; the swap chain presents from the graphics queue (COROQ_FG_PRESENT_QUEUE)"
                    );
                    None
                }
            }
        })
        .as_ref()
}

pub(crate) fn swap_chain_queue() -> Option<&'static PresentQueue> {
    QUEUE.get().and_then(Option::as_ref)
}

pub(super) fn drained() -> bool {
    swap_chain_queue().is_none_or(PresentQueue::drained)
}

static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(super) fn plain_presented() {
    if swap_chain_queue().is_some() {
        COUNTS[0].fetch_add(1, Ordering::Relaxed);
    }
}

pub(crate) fn wrote_buffer(own: bool) {
    if swap_chain_queue().is_some() {
        COUNTS[1].fetch_add(1, Ordering::Relaxed);
        if !own {
            COUNTS[2].fetch_add(1, Ordering::Relaxed);
        }
    }
}

pub(super) fn line() {
    crate::presentation::framegen::dlssfg::line();
    if swap_chain_queue().is_none() {
        return;
    }
    first::line();
    wake::line();
    even::line();
    crate::presentation::reflex::flip_config::line();
    let [plain, writes, outside] = COUNTS.each_ref().map(|c| c.swap(0, Ordering::Relaxed));
    if outside == 0 {
        tracing::info!(
            target: "coroq_gpu::host",
            plain,
            writes,
            outside,
            "present queue: plain presents, lists that wrote a swap chain buffer, and those outside the swap chain's own queue"
        );
    } else {
        tracing::warn!(
            target: "coroq_gpu::host",
            plain,
            writes,
            outside,
            "present queue: lists wrote a swap chain buffer outside the swap chain's own queue"
        );
    }
}

impl PresentQueue {
    #[cfg(test)]
    pub(crate) fn for_test(host: &Host) -> &'static PresentQueue {
        make(&host.device, host.graphics().0, Holder::Nobody, false).expect("the swap chain's own queue")
    }

    pub(crate) fn new(device: &ID3D12Device, graphics: &ID3D12CommandQueue) -> windows::core::Result<PresentQueue> {
        unsafe {
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                Priority: D3D12_COMMAND_QUEUE_PRIORITY_HIGH.0,
                ..Default::default()
            })?;
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            Ok(PresentQueue {
                queue,
                fence,
                graphics: graphics.clone(),
                sent: Mutex::new(0),
                waits: Mutex::default(),
                first: OnceLock::new(),
                wake: OnceLock::new(),
            })
        }
    }

    fn sent(&self) -> std::sync::MutexGuard<'_, u64> {
        self.sent.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn completed(&self) -> u64 {
        unsafe { self.fence.GetCompletedValue() }
    }

    pub(crate) fn run(
        &self,
        after: &[(&ID3D12Fence, u64)],
        list: &ID3D12GraphicsCommandList,
        also: Option<(&ID3D12Fence, u64)>,
    ) -> windows::core::Result<u64> {
        self.send(after, list, also, false)
    }

    pub(crate) fn run_generated(
        &self,
        after: &[(&ID3D12Fence, u64)],
        list: &ID3D12GraphicsCommandList,
        also: Option<(&ID3D12Fence, u64)>,
    ) -> windows::core::Result<u64> {
        let sent = self.send(after, list, also, true)?;
        self.sees_it_leave(sent);
        Ok(sent)
    }

    fn send(
        &self,
        after: &[(&ID3D12Fence, u64)],
        list: &ID3D12GraphicsCommandList,
        also: Option<(&ID3D12Fence, u64)>,
        generated: bool,
    ) -> windows::core::Result<u64> {
        let list: ID3D12CommandList = list.cast()?;
        let mut sent = self.sent();
        unsafe {
            for &(fence, value) in after {
                if fence.GetCompletedValue() < value {
                    self.queue.Wait(fence, value)?;
                    queue_trail::wait(&self.queue, fence, value);
                    self.note_wait(fence, value);
                }
            }
            crate::host::queue_lock::serial_apart(generated, || self.queue.ExecuteCommandLists(&[Some(list)]));
            if let Some((fence, value)) = also {
                self.queue.Signal(fence, value)?;
            }
            self.queue.Signal(&self.fence, *sent + 1)?;
        }
        *sent += 1;
        queue_trail::signal(&self.queue, &self.fence, *sent);
        drain::signalled(drain::Queue::Present, &self.fence, *sent);
        Ok(*sent)
    }

    pub(crate) fn wait_for(&self, fence: &ID3D12Fence, value: u64) -> windows::core::Result<()> {
        let _sent = self.sent();
        unsafe {
            if fence.GetCompletedValue() < value {
                self.queue.Wait(fence, value)?;
                queue_trail::wait(&self.queue, fence, value);
                self.note_wait(fence, value);
            }
        }
        Ok(())
    }

    pub(crate) fn signal(&self, fence: &ID3D12Fence, value: u64) -> windows::core::Result<()> {
        let _sent = self.sent();
        unsafe { self.queue.Signal(fence, value) }
    }

    pub(crate) fn graphics_after(&self, fence: &ID3D12Fence, value: u64) -> windows::core::Result<()> {
        super::issue::drain(super::issue::Why::Present);
        unsafe {
            if fence.GetCompletedValue() < value {
                self.graphics.Wait(fence, value)?;
                queue_trail::wait(&self.graphics, fence, value);
            }
        }
        Ok(())
    }

    pub(crate) fn graphics_after_pictures(&self, value: u64, read_at: u64) -> windows::core::Result<()> {
        super::card_held::writes_over_pictures(value, read_at);
        self.graphics_after(&self.fence, value)
    }

    pub(crate) fn idle(&self) {
        let value = {
            let mut sent = self.sent();
            if unsafe { self.queue.Signal(&self.fence, *sent + 1) }.is_err() {
                return;
            }
            *sent += 1;
            *sent
        };
        let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while self.completed() < value && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
    }

    fn drained(&self) -> bool {
        let mut sent = self.sent();
        unsafe {
            if self.queue.Signal(&self.fence, *sent + 1).is_err() {
                return false;
            }
            *sent += 1;
            self.fence.SetEventOnCompletion(*sent, HANDLE::default()).is_ok()
        }
    }
}

#[cfg(test)]
mod policy_tests {
    use super::*;

    #[test]
    fn the_queue_is_left_out_where_the_display_is_on_another_card_unless_asked() {
        assert_eq!(asked_by(None), Asked::Auto);
        assert_eq!(asked_by(Some(" 0 ")), Asked::Off);
        assert_eq!(asked_by(Some("1")), Asked::On);
        assert!(takes(Asked::Auto, Holder::Nobody, false));
        assert!(!takes(Asked::Auto, Holder::Nobody, true));
        assert!(takes(Asked::On, Holder::Nobody, true));
        assert!(!takes(Asked::Off, Holder::Nobody, false));
        assert!(!takes(Asked::On, Holder::FsrSwapChain, false));
    }
}
