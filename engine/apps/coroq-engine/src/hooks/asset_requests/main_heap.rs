// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_game::hooks::TitleHeaps;

use super::on;

pub(super) const MORE: u64 = 512 << 20;

pub(in crate::hooks) fn larger(value: Option<&str>, farther: bool) -> bool {
    match value.map(str::trim) {
        Some("1") => true,
        value => farther && on(value),
    }
}

pub(super) unsafe fn place(base: usize, heaps: &TitleHeaps) -> Result<(), String> {
    let sizes = heaps.main_sizes.map(|(rva, size)| (base + rva, size.to_le_bytes(), (size + MORE).to_le_bytes()));
    let rows = sizes.each_ref().map(|(at, old, new)| (*at, &old[..], &new[..]));
    unsafe { coroq_loader::patch_all(&rows) }.map_err(|e| e.to_string())
}

pub(super) fn install(base: usize, heaps: &TitleHeaps) {
    let value = std::env::var("COROQ_MAIN_HEAP_ROOM").ok();
    let farther = coroq_hle::settings::world_asked_farther();
    if !larger(value.as_deref(), farther.is_some()) {
        return;
    }
    match unsafe { place(base, heaps) } {
        Ok(()) => tracing::info!(
            more_mb = MORE >> 20,
            distance = farther.unwrap_or(1.0),
            "asset requests: the title's main heap made larger, for the world is asked for farther than on the console \
             (COROQ_MAIN_HEAP_ROOM=0: the title's size, =1: larger at any distance)"
        ),
        Err(why) => tracing::warn!("asset requests: the title's main heap keeps its size: {why}"),
    }
}
