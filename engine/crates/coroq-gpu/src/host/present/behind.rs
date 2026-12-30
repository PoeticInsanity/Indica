// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

use crate::host::present_queue::swap_chain_queue;

thread_local! {
    static FINISHED: Option<HANDLE> = unsafe { CreateEventW(None, false, false, None) }.ok();
}

pub(super) struct Behind {
    fence: ID3D12Fence,
    pub(super) marked: Mutex<u64>,
    behind_a_gate: AtomicU64,
}

unsafe impl Send for Behind {}
unsafe impl Sync for Behind {}

static BEHIND: OnceLock<Option<Behind>> = OnceLock::new();

pub(super) fn made() -> Option<&'static Behind> {
    BEHIND.get_or_init(Behind::of_the_host).as_ref()
}

pub(super) fn known() -> Option<&'static Behind> {
    BEHIND.get()?.as_ref()
}

impl Behind {
    fn of_the_host() -> Option<Behind> {
        let host = crate::host::made()?;
        let fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.ok()?;
        Some(Behind { fence, marked: Mutex::new(0), behind_a_gate: AtomicU64::new(0) })
    }

    fn marked(&self) -> std::sync::MutexGuard<'_, u64> {
        self.marked.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn mark(&self) -> Option<u64> {
        let graphics = crate::host::made()?.graphics().0;
        let shows = swap_chain_queue().map_or(graphics, |own| &own.queue);
        let mut marked = self.marked();
        unsafe { shows.Signal(&self.fence, *marked + 1) }.ok()?;
        *marked += 1;
        Some(*marked)
    }

    pub(super) fn stands_behind_a_gate(&self, mark: u64) {
        self.behind_a_gate.store(mark, Relaxed);
    }

    pub(super) fn last_behind_a_gate(&self) -> u64 {
        self.behind_a_gate.load(Relaxed)
    }

    pub(super) fn last(&self) -> u64 {
        *self.marked()
    }

    pub(super) fn reached(&self) -> u64 {
        unsafe { self.fence.GetCompletedValue() }
    }

    pub(super) fn reaches(&self, mark: u64, within: Duration) -> bool {
        let until = Instant::now() + within;
        FINISHED.with(|finished| {
            loop {
                if self.reached() >= mark {
                    return true;
                }
                let left = until.saturating_duration_since(Instant::now());
                let Some(finished) = finished.filter(|_| !left.is_zero()) else { return false };
                if unsafe { self.fence.SetEventOnCompletion(mark, finished) }.is_err() {
                    return false;
                }
                unsafe { WaitForSingleObject(finished, left.as_millis() as u32 + 1) };
            }
        })
    }
}
