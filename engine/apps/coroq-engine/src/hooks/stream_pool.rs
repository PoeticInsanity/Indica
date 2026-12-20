// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering};

static MIP_JOB_ALLOC: AtomicUsize = AtomicUsize::new(0);

extern "system" fn mip_job_alloc_clamped(free_bytes: u64, rdx: u64, r8: u64, r9: u64) -> usize {
    let bytes = if coroq_hle::memory::pager::stream_pool_unlock_applied() {
        coroq_hle::memory::pager::clamp_mip_job_free_bytes(free_bytes as i64)
    } else {
        free_bytes
    };
    let original: extern "system" fn(u64, u64, u64, u64) -> usize =
        unsafe { std::mem::transmute(MIP_JOB_ALLOC.load(Ordering::Acquire)) };
    original(bytes, rdx, r8, r9)
}

pub(super) fn mip_job_clamp(base: usize, f: coroq_game::hooks::GuestFunction) {
    if !coroq_hle::memory::pager::stream_pool_unlock_allowed() {
        return;
    }
    let matches = unsafe { std::slice::from_raw_parts((base + f.rva) as *const u8, f.entry.len()) } == f.entry;
    if !matches {
        tracing::error!(
            "hook: mip_job_alloc at title+{:#x} is not the code the table names; the streaming pool keeps the \
             title's budget (COROQ_STREAM_POOL_12G)",
            f.rva
        );
        coroq_hle::memory::pager::set_mip_job_clamp_installed(false);
        return;
    }
    match unsafe {
        coroq_loader::detour(
            base + f.rva,
            f.entry,
            f.rip_relative,
            mip_job_alloc_clamped as *const () as usize,
            &MIP_JOB_ALLOC,
        )
    } {
        Ok(()) => {
            coroq_hle::memory::pager::set_mip_job_clamp_installed(true);
            tracing::info!(
                "hook: mip_job_alloc at title+{:#x} detoured: the title's free pages clamped to {:#x} once the \
                 streaming pool is raised (COROQ_STREAM_POOL_12G)",
                f.rva,
                coroq_hle::memory::pager::MIP_JOB_FREE_PAGES_MAX
            );
        }
        Err(e) => {
            tracing::error!(
                "hook: mip_job_alloc at title+{:#x} not placed: {e}; the streaming pool keeps the title's budget \
                 (COROQ_STREAM_POOL_12G)",
                f.rva
            );
            coroq_hle::memory::pager::set_mip_job_clamp_installed(false);
        }
    }
}
