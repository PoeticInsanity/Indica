// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::Ordering::{Acquire, Release, SeqCst};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Mutex, MutexGuard};

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[inline]
pub(crate) fn pack_owner(slot: usize, epoch: u64) -> u64 {
    if slot >= 255 {
        return 0;
    }
    ((slot as u64) + 1) | (epoch << 8)
}

#[inline]
pub(crate) fn unpack_owner(packed: u64) -> Option<(usize, u64)> {
    let tag = (packed & 0xff) as usize;
    if tag == 0 {
        return None;
    }
    Some((tag - 1, packed >> 8))
}

fn duplicate_current_thread_handle() -> usize {
    use windows_sys::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread, THREAD_SET_INFORMATION};
    let mut handle: HANDLE = std::ptr::null_mut();
    let ok = unsafe {
        let process = GetCurrentProcess();
        DuplicateHandle(process, GetCurrentThread(), process, &raw mut handle, THREAD_SET_INFORMATION, 0, 0)
    };
    if ok != 0 {
        return handle as usize;
    }
    let ok = unsafe {
        let process = GetCurrentProcess();
        DuplicateHandle(process, GetCurrentThread(), process, &raw mut handle, 0, 0, DUPLICATE_SAME_ACCESS)
    };
    if ok != 0 { handle as usize } else { 0 }
}

pub(crate) struct WorkerRegistration<'a>(&'a WorkerSlot);

impl Drop for WorkerRegistration<'_> {
    fn drop(&mut self) {
        let handle = std::mem::take(&mut held(&self.0.ctrl).handle);
        if handle != 0 {
            unsafe { windows_sys::Win32::Foundation::CloseHandle(handle as _) };
        }
    }
}

struct WorkerCtrl {
    handle: usize,
    boosted: bool,
}

#[repr(align(64))]
pub(crate) struct WorkerSlot {
    epoch: AtomicU64,
    boosted: AtomicBool,
    ctrl: Mutex<WorkerCtrl>,
}

impl WorkerSlot {
    pub(crate) const fn new() -> Self {
        Self {
            epoch: AtomicU64::new(0),
            boosted: AtomicBool::new(false),
            ctrl: Mutex::new(WorkerCtrl { handle: 0, boosted: false }),
        }
    }

    pub(crate) fn register_current_thread(&self) -> WorkerRegistration<'_> {
        let mut ctrl = held(&self.ctrl);
        debug_assert_eq!(ctrl.handle, 0);
        ctrl.handle = duplicate_current_thread_handle();
        WorkerRegistration(self)
    }

    #[inline]
    pub(crate) fn is_boosted(&self) -> bool {
        self.boosted.load(SeqCst)
    }

    pub(crate) fn if_unboosted(&self, run: impl FnOnce()) {
        let ctrl = held(&self.ctrl);
        if !ctrl.boosted {
            run();
        }
    }

    pub(crate) fn begin_recording(&self) -> u64 {
        self.epoch.fetch_add(1, SeqCst) + 1
    }

    pub(crate) fn end_recording(&self) {
        self.epoch.fetch_add(1, SeqCst);
    }

    pub(crate) fn boost_if_epoch_with(&self, ep: u64, is_self: bool, set_prio: impl FnOnce(usize, bool, bool) -> bool) -> bool {
        if ep & 1 == 0 || self.epoch.load(Acquire) != ep || self.boosted.load(Acquire) {
            return false;
        }
        let mut ctrl = held(&self.ctrl);
        if ctrl.boosted || self.epoch.load(SeqCst) != ep {
            return false;
        }
        self.boosted.store(true, SeqCst);
        if self.epoch.load(SeqCst) != ep {
            self.boosted.store(false, Release);
            return false;
        }
        if set_prio(ctrl.handle, is_self, true) {
            ctrl.boosted = true;
            true
        } else {
            self.boosted.store(false, Release);
            false
        }
    }

    pub(crate) fn ensure_normal_with(&self, mut set_prio: impl FnMut(usize, bool, bool) -> bool) -> bool {
        if !self.is_boosted() {
            return false;
        }
        let mut ctrl = held(&self.ctrl);
        if !ctrl.boosted {
            self.boosted.store(false, Release);
            return false;
        }
        let restored = set_prio(ctrl.handle, true, false) || (ctrl.handle != 0 && set_prio(0, true, false));
        if !restored {
            drop(ctrl);
            static WARNED: std::sync::Once = std::sync::Once::new();
            WARNED.call_once(|| tracing::warn!("could not restore worker priority"));
            return false;
        }
        ctrl.boosted = false;
        self.boosted.store(false, Release);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owners_pack_their_slot_and_epoch() {
        assert_eq!(unpack_owner(pack_owner(3, 7)), Some((3, 7)));
        assert_eq!(unpack_owner(0), None);
        assert_eq!(pack_owner(255, 1), 0);
    }

    #[test]
    fn only_the_current_odd_epoch_is_raised_and_the_worker_restores_itself() {
        let slot = WorkerSlot::new();
        let ep = slot.begin_recording();
        assert!(!slot.boost_if_epoch_with(ep + 1, false, |_, _, _| true));
        assert!(slot.boost_if_epoch_with(ep, false, |_, _, raise| raise));
        assert!(!slot.boost_if_epoch_with(ep, false, |_, _, _| true));
        slot.end_recording();
        assert!(!slot.boost_if_epoch_with(ep, false, |_, _, _| true));
        assert!(slot.ensure_normal_with(|_, own, raise| own && !raise));
        assert!(!slot.is_boosted());
    }
}
