// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_game::hooks::StructureSizes;

static CHOOSES: AtomicUsize = AtomicUsize::new(0);
static ARENA_BYTES: AtomicUsize = AtomicUsize::new(0);

extern "system" fn chosen(quality: u32) -> u64 {
    let title: extern "system" fn(u32) -> u64 = unsafe { std::mem::transmute(CHOOSES.load(Ordering::Acquire)) };
    let answer = title(quality);
    let bytes = ARENA_BYTES.load(Ordering::Acquire) as *mut u64;
    unsafe { bytes.write(coroq_hle::bvh::structure_arena(bytes.read())) };
    answer
}

pub(super) fn install(sizes: &StructureSizes, base: usize) {
    let f = sizes.choose;
    ARENA_BYTES.store(base + sizes.arena, Ordering::Release);
    match unsafe { coroq_loader::detour(base + f.rva, f.entry, f.rip_relative, chosen as *const () as usize, &CHOOSES) } {
        Ok(()) => tracing::debug!("hook: the sizes of the structure memory at title+{:#x} (host ray tracing)", f.rva),
        Err(e) => tracing::warn!("hook: the sizes of the structure memory at title+{:#x} not placed: {e}", f.rva),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::title_image;

    const ASKS_THE_CONSOLE: usize = 0x7_5140;
    const FLAGS: usize = 0x840_D8E1;
    const FUNCTION_LEN: usize = 0xEF;

    #[test]
    fn series_s_gets_half_the_room_from_the_title_and_keeps_it_without_host_ray_tracing() {
        let sizes = coroq_game::hooks::find_build_hooks(title_image::BUILD).and_then(|h| h.bvh_sizes).unwrap();
        let Some(image) = title_image::record(title_image::BUILD) else { return };
        let page = |rva: usize| rva & !0xFFF..(rva & !0xFFF) + 0x1000;
        let base = title_image::with_pages(0x843_0000, &[sizes.choose.rva, ASKS_THE_CONSOLE, sizes.arena, FLAGS].map(page));
        title_image::write(base + sizes.choose.rva, image.at(sizes.choose.rva, FUNCTION_LEN).unwrap());
        let room_mb = |quality: u32, series_s: bool| {
            title_image::write(base + ASKS_THE_CONSOLE, &[0xB0, u8::from(series_s), 0xC3]);
            let choose: extern "system" fn(u32) -> u64 = unsafe { std::mem::transmute(base + sizes.choose.rva) };
            choose(quality);
            unsafe { ((base + sizes.arena) as *const u64).read() >> 20 }
        };
        let holds = |when: &str| {
            for (quality, on_s, on_x) in [(0, 250, 250), (1, 250, 500), (2, 250, 500), (3, 700, 700)] {
                assert_eq!(room_mb(quality, true), on_s, "Series S, quality {quality}, {when}");
                assert_eq!(room_mb(quality, false), on_x, "Series X, quality {quality}, {when}");
            }
        };
        holds("the title alone");
        install(&sizes, base);
        assert_ne!(CHOOSES.load(Ordering::Acquire), 0);
        holds("no structures built on the host");
    }
}
