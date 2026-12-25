// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Once;
use std::sync::atomic::AtomicUsize;

use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, EXCEPTION_IN_PAGE_ERROR};
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
};

use super::*;

pub(super) const TOLD_LATE: Duration = Duration::from_millis(500);

static WRITTEN_BY_THE_TITLE: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];

pub(in crate::host) fn card_memory_mapped(at: usize, len: usize) {
    if !on() {
        return;
    }
    let [from, to] = &WRITTEN_BY_THE_TITLE;
    from.store(at, Ordering::Release);
    to.store(at + len, Ordering::Release);
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        AddVectoredExceptionHandler(0, Some(on_fault));
    });
}

unsafe extern "system" fn on_fault(info: *mut EXCEPTION_POINTERS) -> i32 {
    let record = unsafe { &*(*info).ExceptionRecord };
    let failed = [EXCEPTION_ACCESS_VIOLATION, EXCEPTION_IN_PAGE_ERROR].contains(&record.ExceptionCode);
    if failed && record.NumberParameters >= 2 && REPORTER.load(Ordering::Acquire) != thread_id() {
        let [from, to] = WRITTEN_BY_THE_TITLE.each_ref().map(|end| end.load(Ordering::Acquire));
        if lost() || (from..to).contains(&record.ExceptionInformation[1]) && gone_within(TOLD_LATE) {
            ends_with_the_card();
        }
    }
    EXCEPTION_CONTINUE_SEARCH
}

#[cold]
fn gone_within(most: Duration) -> bool {
    let Some(host) = made() else { return false };
    let until = Instant::now() + most;
    while removed_reason(&host.device).is_none() {
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

#[cold]
fn ends_with_the_card() -> ! {
    static FOUND: AtomicBool = AtomicBool::new(false);
    MET.fetch_add(1, Ordering::Relaxed);
    if !FOUND.swap(true, Ordering::AcqRel) {
        let told = std::thread::Builder::new().name("coroq-card-gone".into()).spawn(tells);
        if told.is_err() {
            tells();
        }
    }
    loop {
        std::thread::park();
    }
}

fn tells() {
    if let Some(host) = made() {
        let reason = removed_reason(&host.device);
        report(host, format_args!("host GPU device removed, found as the processor reached the card's memory"), reason);
    }
}
