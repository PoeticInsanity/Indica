// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, CONTEXT_CONTROL_AMD64, GetThreadContext};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThreadId, GetThreadId, ResumeThread, SuspendThread, THREAD_GET_CONTEXT, THREAD_QUERY_LIMITED_INFORMATION,
    THREAD_SUSPEND_RESUME,
};

const ASKED: u32 = THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_LIMITED_INFORMATION;
const FAILED: u32 = u32::MAX;

#[repr(align(16))]
struct Place(CONTEXT);

struct Others(Vec<HANDLE>);

impl Others {
    fn found() -> Others {
        let mut others = Others(Vec::with_capacity(256));
        let Some(next) = crate::platform::own_threads::next() else { return others };
        let (process, mine, mut last) = unsafe { (GetCurrentProcess(), GetCurrentThreadId(), std::ptr::null_mut()) };
        let mut own = std::ptr::null_mut();
        loop {
            let mut thread = std::ptr::null_mut();
            if unsafe { next(process, last, ASKED, 0, 0, &mut thread) } != 0 {
                break;
            }
            last = thread;
            match unsafe { GetThreadId(thread) } == mine {
                true => own = thread,
                false => others.0.push(thread),
            }
        }
        if !own.is_null() {
            unsafe { CloseHandle(own) };
        }
        others
    }

    fn stopped(&mut self) {
        for thread in &mut self.0 {
            if unsafe { SuspendThread(*thread) } == FAILED {
                unsafe { CloseHandle(*thread) };
                *thread = std::ptr::null_mut();
            }
        }
        let mut place = Place(CONTEXT { ContextFlags: CONTEXT_CONTROL_AMD64, ..Default::default() });
        for thread in self.0.iter().filter(|thread| !thread.is_null()) {
            unsafe { GetThreadContext(*thread, &mut place.0) };
        }
    }
}

impl Drop for Others {
    fn drop(&mut self) {
        for thread in self.0.iter().filter(|thread| !thread.is_null()) {
            unsafe {
                ResumeThread(*thread);
                CloseHandle(*thread);
            }
        }
    }
}

pub(super) fn with_the_others_stopped<T>(work: impl FnOnce() -> T) -> T {
    let mut others = Others::found();
    others.stopped();
    work()
}
