// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(crate) mod batch_take;
mod describe;
mod fallback;
mod first_chance;
pub(crate) mod frame_watch;
mod handler;
mod heap_report;
mod journal;
mod last_words;
pub(crate) mod pool_wait;
pub(crate) mod registry_release;
mod title_faults;
mod unwind;

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::EXCEPTION_STACK_OVERFLOW;
use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS;

pub use describe::locate;
pub use registry_release::refused_releases;
pub(crate) use describe::{describe_memory, describe_throw, dump_instruction_bytes, format_module_offset, module_of};
pub(crate) use unwind::{AlignedContext, MAX_FRAMES, diagnostic_bytes, walk_stack_into};
#[cfg(feature = "diagnostics")]
pub(crate) use unwind::this_thread_stack;

const HEAP_CORRUPTION: i32 = 0xC000_0374_u32 as i32;
pub(crate) const MSVC_THROW_CODE: i32 = 0xE06D_7363_u32 as i32;
pub(crate) const MSVC_THROW_MAGIC: usize = 0x1993_0520;

pub fn log_crashes_to(file: PathBuf) {
    journal::set_file(file);
}

pub fn log_crash(text: &str) {
    coroq_base::logging::flush();
    let record = journal::with_title_tail(text);
    let _ = std::io::stderr().lock().write_all(record.as_bytes());
    journal::append(&record);
}

pub fn note_title_output(line: &str) {
    if line.is_empty() {
        return;
    }
    crate::report::note_title_line(line);
    journal::keep_title_line(line);
}

pub fn report_crashes() {
    handler::install();
    #[cfg(feature = "diagnostics")]
    crate::tls_watch::install();
}

pub unsafe fn report_unhandled(info: *const EXCEPTION_POINTERS) -> bool {
    let code = unsafe { (*(*info).ExceptionRecord).ExceptionCode };
    if code == HEAP_CORRUPTION {
        unsafe { heap_report::report(info) };
        return false;
    }
    if heap_report::started() {
        return false;
    }
    if code != EXCEPTION_STACK_OVERFLOW {
        unsafe { handler::print(info, "unhandled exception", true) };
    }
    unsafe { crate::report::unhandled(info) };
    true
}

pub(crate) unsafe extern "system" fn unhandled_filter(info: *const EXCEPTION_POINTERS) -> i32 {
    if !unsafe { report_unhandled(info) } {
        return windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_CONTINUE_SEARCH;
    }
    crate::report::end()
}

pub(crate) fn note_panic(info: &std::panic::PanicHookInfo<'_>) {
    if !journal::has_file() {
        return;
    }
    let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    let name = crate::report::lookup_thread_name(id);
    journal::append(&journal::with_title_tail(&format!("Coroq: panic on thread {name:?}: {info}")));
}

pub(crate) fn crash_instruction_on() -> bool {
    static SHOWN: OnceLock<bool> = OnceLock::new();
    *SHOWN.get_or_init(|| std::env::var_os("COROQ_CRASH_INSN").is_some_and(|v| v == "1"))
}
