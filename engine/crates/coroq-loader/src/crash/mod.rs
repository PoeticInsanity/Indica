// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(crate) mod batch_take;
#[cfg(test)]
mod child;
mod describe;
pub(crate) mod ended_by;
#[cfg(test)]
mod ending_tests;
mod fallback;
mod first_chance;
pub(crate) mod frame_watch;
mod handler;
mod heap_calls;
mod heap_checks;
mod heap_report;
mod journal;
mod last_words;
pub(crate) mod pool_wait;
pub(crate) mod registry_release;
pub(crate) mod script_vm;
mod title_faults;
mod unwind;

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, EXCEPTION_STACK_OVERFLOW};
use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

pub use describe::locate;
pub use ended_by::{a_check_failed, is_named as ends_are_named};
pub use pool_wait::{FRAME_POOL_WAIT, wait_for_frame_pool};
pub use registry_release::refused_releases;
pub use script_vm::count_pictures_with;
pub(crate) use describe::{
    describe_memory, describe_throw, dump_instruction_bytes, format_module_offset, jumped_to_data, module_of,
};
pub(crate) use unwind::{AlignedContext, MAX_FRAMES, Stack, diagnostic_bytes, diagnostic_read, frame_fits, frames_while};

const HEAP_CORRUPTION: i32 = 0xC000_0374_u32 as i32;
pub(crate) const MSVC_THROW_CODE: i32 = 0xE06D_7363_u32 as i32;
pub(crate) const MSVC_THROW_MAGIC: usize = 0x1993_0520;

pub fn log_crashes_to(file: PathBuf) {
    journal::set_file(file);
}

pub(crate) fn prepare_heap_report() {
    let wanted = std::env::var_os("COROQ_CRASH_HEAP").is_none_or(|value| value != "0");
    if let Some(folder) = coroq_base::logging::log_dir().filter(|_| wanted) {
        heap_report::prepare(folder);
        heap_calls::prepare();
    }
}

pub fn clean_exit() {
    heap_checks::the_run_ends_well();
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
    let first = code == EXCEPTION_ACCESS_VIOLATION && crate::report::stopping().is_none();
    if first && unsafe { heap_calls::failed(info) } {
        unsafe { heap_report::report(info) };
        crate::report::claim_stop(unsafe { GetCurrentThreadId() }, crate::report::Cause::Crash.exit_code());
        coroq_base::logging::wait_drained_lockfree(150);
        return true;
    }
    unsafe { handler::unhandled(info, code != EXCEPTION_STACK_OVERFLOW) };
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
    let id = unsafe { GetCurrentThreadId() };
    let name = crate::report::lookup_thread_name(id);
    journal::append(&journal::with_title_tail(&format!("Indica: panic on thread {name:?}: {info}")));
}

pub(crate) fn note_the_end(text: &str) {
    journal::append(text);
    coroq_base::logging::append(&coroq_base::logging::plain(tracing::Level::WARN, text));
}

pub(crate) fn debugger_attached() -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::CheckRemoteDebuggerPresent;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut there = 0;
    unsafe { CheckRemoteDebuggerPresent(GetCurrentProcess(), &mut there) != 0 && there != 0 }
}

pub(crate) fn crash_instruction_on() -> bool {
    static SHOWN: OnceLock<bool> = OnceLock::new();
    *SHOWN.get_or_init(|| std::env::var_os("COROQ_CRASH_INSN").is_some_and(|v| v == "1"))
}
