// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

fn enabled(value: Option<&str>, total_mb: u64) -> bool {
    match value.map(str::trim) {
        Some("1") => true,
        Some("auto") => total_mb > 0 && total_mb < 24 * 1024,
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

pub(crate) fn geometry_aside() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read("COROQ_GEOMETRY_ASIDE"))
}

pub(crate) fn heap_after_loading() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read("COROQ_HEAP_BACK_AFTER_LOADING"))
}

pub(crate) fn trim_textures() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read("COROQ_TRIM_PLACED_TEXTURES"))
}
