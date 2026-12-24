// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

const SMALL_UNDER_MB: u64 = 24 * 1024;

fn enabled(value: Option<&str>, usual: &str, total_mb: u64) -> bool {
    match value.unwrap_or(usual).trim() {
        "1" => true,
        "auto" => total_mb > 0 && total_mb < SMALL_UNDER_MB,
        _ => false,
    }
}

fn read_or(name: &str, usual: &str) -> bool {
    let value = std::env::var(name).ok();
    let total_mb = super::room().total_mb;
    let on = enabled(value.as_deref(), usual, total_mb);
    tracing::info!(total_mb, on, "physical memory policy: {name}");
    on
}

fn read(name: &str) -> bool {
    read_or(name, "0")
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
    *ON.get_or_init(|| read_or("COROQ_RAM_BACK_WHILE_LOADING", "1"))
}

pub(crate) fn page_disk_asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read_or("COROQ_RAM_BACK_ASKS_DISK", "1"))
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
    fn the_game_leaves_the_ram_once_while_it_loads_unless_told_otherwise() {
        assert_eq!(std::env::var_os("COROQ_RAM_BACK_WHILE_LOADING"), None);
        assert!(ram_while_loading());
    }

    #[test]
    fn auto_is_for_a_pc_of_less_than_24_gb_and_what_is_usual_stands_unless_told_otherwise() {
        for (total_mb, small) in [(0, false), (15_900, true), (24_300, true), (24_576, false), (62_884, false)] {
            assert_eq!(enabled(Some("auto"), "0", total_mb), small, "{total_mb} MB");
            assert_eq!(enabled(None, "auto", total_mb), small, "{total_mb} MB, not asked for");
            assert!(enabled(Some("1"), "0", total_mb) && !enabled(Some(" 0 "), "1", total_mb));
            assert!(enabled(None, "1", total_mb) && !enabled(None, "0", total_mb));
        }
    }
}
