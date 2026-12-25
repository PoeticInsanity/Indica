// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

pub(super) fn floor_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_unless_zero(std::env::var("COROQ_PIPELINE_MEMORY_FLOOR").ok().as_deref());
        tracing::info!(
            on,
            "host pipeline workers: under {FLOOR_LOW_MB} MB of available memory or of commit margin, those past the \
             least wait before taking a pipeline until both are at {FLOOR_RESUME_MB} MB again \
             (COROQ_PIPELINE_MEMORY_FLOOR, =0 off)"
        );
        on
    })
}

pub(super) fn world_exit_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_unless_zero(std::env::var("COROQ_PIPELINE_WORLD_EXIT").ok().as_deref());
        tracing::info!(
            on,
            "host pipeline workers: past three quarters of the logical processors, they end once the title's render \
             phases are built (COROQ_PIPELINE_WORLD_EXIT, =0 off)"
        );
        on
    })
}

pub(super) fn take_recheck_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_unless_zero(std::env::var("COROQ_PIPELINE_TAKE_RECHECK").ok().as_deref());
        tracing::info!(
            on,
            "host pipeline workers: a worker woken for work checks again that it may work before it takes a \
             pipeline, and the commit margin's bound rises only {COMMIT_RISE_MB} MB past a worker's share \
             (COROQ_PIPELINE_TAKE_RECHECK, =0 off)"
        );
        on
    })
}

pub(super) fn recovery_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_unless_zero(std::env::var("COROQ_PIPELINE_RECOVERY").ok().as_deref());
        tracing::info!(
            on,
            "host pipeline workers: until the title's render phases are built, those the memory held back work again \
             as soon as a trim of the driver's shader cache has given it back; under {CRITICAL_MB} MB one works and a \
             trim is asked at once (COROQ_PIPELINE_RECOVERY, =0 off)"
        );
        on
    })
}

pub(super) fn small_pc_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_unless_zero(std::env::var("COROQ_PIPELINE_SMALL_PC").ok().as_deref());
        tracing::info!(
            on,
            "host pipeline workers: on a PC of 16 GB or less {SMALL_PC_WORKERS} work until the render phases are built, \
             two under {} MB of free RAM (until {}), one under {} MB; the commit margin keeps its lines \
             (COROQ_PIPELINE_SMALL_PC, =0 off)",
            FLOOR_LOW_MB / SMALL_PC_WEIGHT,
            FLOOR_RESUME_MB / SMALL_PC_WEIGHT,
            CRITICAL_MB / SMALL_PC_WEIGHT,
        );
        on
    })
}

fn on_unless_zero(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(super) const LEAST_WORKERS: usize = 2;
pub(super) const SMALL_PC_WORKERS: usize = 4;
const SMALL_PC_WEIGHT: u64 = 2;

pub(super) fn ram_weight(small_pc: bool) -> u64 {
    if small_pc { SMALL_PC_WEIGHT } else { 1 }
}

pub(super) fn least_at_work(small_pc: bool, starting: bool) -> usize {
    if small_pc && starting { SMALL_PC_WORKERS } else { LEAST_WORKERS }
}

pub(super) fn least_budget_mb(small_pc: bool, starting: bool, available_mb: u64) -> u64 {
    if small_pc && available_mb >= CRITICAL_MB / SMALL_PC_WEIGHT {
        least_at_work(small_pc, starting) as u64 * crate::memory::commit::MB_PER_WORKER + COMMIT_RISE_MB
    } else {
        0
    }
}

pub(super) const CRITICAL_MB: u64 = 1024;
pub(super) const FLOOR_LOW_MB: u64 = 2048;
pub(super) const FLOOR_RESUME_MB: u64 = 3072;

pub(super) fn floor_holds(held: bool, ram_mb: u64, margin_mb: u64) -> bool {
    let bar = if held { FLOOR_RESUME_MB } else { FLOOR_LOW_MB };
    ram_mb < bar || margin_mb < bar
}

pub(super) const COMMIT_RISE_MB: u64 = 256;

pub(super) fn commit_bound(before: usize, plain: usize, margin_mb: u64, per_mb: u64) -> usize {
    if before == 0 || plain <= before {
        return plain;
    }
    let risen = usize::try_from(margin_mb.saturating_sub(COMMIT_RISE_MB) / per_mb.max(1)).unwrap_or(usize::MAX);
    risen.clamp(before, plain)
}

pub(super) fn under_floor(allowed: usize, most: usize) -> usize {
    allowed.min(LEAST_WORKERS).min(most.max(1)).max(1)
}

pub(super) fn held_at_work(small_pc: bool, allowed: usize, most: usize) -> usize {
    under_floor(if small_pc { allowed.max(LEAST_WORKERS) } else { allowed }, most)
}

pub(super) fn steady(logical: usize, most: usize) -> usize {
    (logical * 3 / 4).max(2).min(most.max(1))
}

pub(super) fn setting_in_play() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| on_unless_zero(std::env::var("COROQ_PIPELINE_SETTING_IN_PLAY").ok().as_deref()))
}
