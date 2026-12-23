// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

const SMALL_UNDER_MB: u64 = 24 * 1024;

fn enabled(value: Option<&str>, total_mb: u64) -> bool {
    match value.map(str::trim) {
        Some("1") => true,
        Some("auto") => total_mb > 0 && total_mb < SMALL_UNDER_MB,
        _ => false,
    }
}

fn read(name: &str) -> bool {
    let value = std::env::var(name).ok();
    let total_mb = super::room().total_mb;
    let on = enabled(value.as_deref(), total_mb);
    tracing::info!(total_mb, on, "physical memory policy: {name}");
    on
}

pub(crate) fn small_heaps() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read("COROQ_PC_HEAP_GRAIN"))
}

pub(crate) fn small_result_heaps() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read("COROQ_READBACK_HEAPS_SMALL"))
}

pub(crate) fn tails_back() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read("COROQ_PAGER_TAILS_BACK"))
}

pub(crate) fn scratch_back() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read("COROQ_PC_SCRATCH_BACK"))
}

pub(crate) fn geometry_aside() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read("COROQ_GEOMETRY_ASIDE"))
}

pub(crate) fn heap_after_loading() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read("COROQ_HEAP_BACK_AFTER_LOADING"))
}

pub(crate) fn ram_after_loading() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read("COROQ_RAM_BACK_AFTER_LOADING"))
}

pub(crate) fn ram_while_loading() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read("COROQ_RAM_BACK_WHILE_LOADING"))
}

pub(crate) fn read_buffers_back() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read("COROQ_MIP_STAGING_BACK"))
}

pub(crate) fn reads_forget_old() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read("COROQ_READS_FORGET_OLD"))
}

pub(crate) fn trim_textures() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read("COROQ_TRIM_PLACED_TEXTURES"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_is_for_a_pc_of_less_than_24_gb() {
        for (total_mb, small) in [(0, false), (15_900, true), (24_300, true), (24_576, false), (62_884, false)] {
            assert_eq!(enabled(Some("auto"), total_mb), small, "{total_mb} MB");
            assert!(enabled(Some("1"), total_mb) && !enabled(Some(" 0 "), total_mb) && !enabled(None, total_mb));
        }
    }
}
