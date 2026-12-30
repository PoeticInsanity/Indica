// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(not(test))]
#[allow(unused_macros)]
macro_rules! println {
    () => {
        ::coroq_base::out::stdout(format_args!(""))
    };
    ($($line:tt)*) => {
        ::coroq_base::out::stdout(format_args!($($line)*))
    };
}
#[cfg(not(test))]
#[allow(unused_macros)]
macro_rules! eprintln {
    () => {
        ::coroq_base::out::stderr(format_args!(""))
    };
    ($($line:tt)*) => {
        ::coroq_base::out::stderr(format_args!($($line)*))
    };
}
#[cfg(not(test))]
#[allow(unused_macros)]
macro_rules! eprint {
    ($($text:tt)*) => {
        ::coroq_base::out::stderr_text(format_args!($($text)*))
    };
}

pub mod callhook;
mod code_scan;
mod console_insn;
mod console_rewrite;
mod cpu_sampler;
mod crash;
pub mod data_watch;
mod detour;
mod hooks;
pub mod hook_stop;
pub mod prepare;
mod after;
mod relocate;
mod replay;
mod shares;
pub mod report;
pub mod resolve;
mod short_jump;
mod stale_job;
mod stacks;
mod thread_halt;
mod threads;
mod thunks;
mod tls;
#[cfg(feature = "diagnostics")]
mod tls_watch;
mod windows;

pub use code_scan::{SEARCHED_BY_A_THREAD, Targets, possible_references, possible_references_in};
pub use cpu_sampler::{Standing, TitleThreads, cpu_sampler_flush, start_cpu_sampler};
pub use crash::{
    FRAME_POOL_WAIT, a_check_failed, clean_exit, count_pictures_with, locate, log_crash, log_crashes_to,
    ends_are_named, note_title_output, refused_releases, report_crashes, report_unhandled, wait_for_frame_pool,
};
pub use after::call_after;
pub use detour::{
    DetourError, call_site, call_stub, detour, jmp_site, near_data, patch, patch_all, replace, replace_behind,
};
pub use prepare::{PrepareError, PreparedImage, prepare};
pub use relocate::{MoveError, Moved, Sites, function_ends, move_data};
pub use replay::{MAX_ADDED, detour_found, replay_bytes, replay_dirty, replay_for, replay_install, replayed};
pub use hooks::watchdog_heartbeat;
pub use resolve::{ImportResolver, Provenance, Resolution};
pub use shares::{in_shares, shares};
pub use short_jump::{JMP_REL8, JNE_REL8, set_short_jump};
pub use stacks::{dump_stacks_on_schedule, stack_of, stacks_of, stacks_report};
pub use stale_job::stale_job_guard;
pub use threads::{disable_thread_calls, set_before_detach};
pub use thunks::UnimplementedPolicy;
pub use tls::{title_tls_block, title_tls_index};
#[cfg(feature = "diagnostics")]
pub use tls_watch::{TlsWatchCounts, tls_watch_counts};
pub use windows::{
    BindReport, LoadedImage, MissingImport, StoredImage, WithTitleDlls, load, load_title_dll, load_title_dlls, store,
};

pub const DLL_PROCESS_ATTACH: u32 = 1;
pub const DLL_PROCESS_DETACH: u32 = 0;
