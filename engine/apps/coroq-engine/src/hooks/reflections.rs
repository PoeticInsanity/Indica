// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_game::hooks::{ReflectionSites, find_build_hooks};
use coroq_hle::device::console;
use coroq_hle::reflections::{Direct, Grid, detach_borrowed};
use coroq_loader::DetourError;
use coroq_loader::callhook::{self, Regs};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

static TEARDOWN: AtomicUsize = AtomicUsize::new(0);
static LISTS: OnceLock<[[usize; 2]; 2]> = OnceLock::new();

unsafe fn detach_lists([first, second]: [[usize; 2]; 2]) {
    for layer in 0..3 {
        unsafe {
            let slots = first.map(|a| (a as *mut usize).add(layer));
            let original = slots.map(|p| p.read());
            let mut pair = original;
            detach_borrowed(
                &mut pair,
                second.map(|a| (a as *const usize).add(layer).read()),
            );
            if pair != original {
                for (p, value) in slots.into_iter().zip(pair) {
                    p.write(value);
                }
            }
        }
    }
}

extern "system" fn teardown() -> usize {
    unsafe {
        if let Some(lists) = LISTS.get() {
            detach_lists(*lists);
        }
        let original: extern "system" fn() -> usize =
            std::mem::transmute(TEARDOWN.load(Ordering::Acquire));
        original()
    }
}

fn selector(sites: &ReflectionSites, value: u8) -> Option<[u8; 7]> {
    let (at, [0x0F, 0x97, 0x05, a, b, c, d]) = sites.update else {
        return None;
    };
    let disp = i32::from_le_bytes([a, b, c, d]);
    let target = (at + 7).checked_add_signed(disp as isize)?;
    (target == sites.upscale).then_some([0xC6, 0x05, a, b, c, d, value])
}

unsafe fn detach_at_teardown(base: usize, sites: &ReflectionSites) -> Result<(), DetourError> {
    LISTS.get_or_init(|| sites.lists.map(|row| row.map(|rva| base + rva)));
    let f = sites.teardown;
    unsafe { coroq_loader::detour(base + f.rva, f.entry, f.rip_relative, teardown as *const () as usize, &TEARDOWN) }
}

unsafe fn place(
    base: usize,
    sites: &ReflectionSites,
    model: console::Console,
    mode: Direct,
) -> Result<(), &'static str> {
    let shifts = sites.shifts.map(|rva| (base + rva) as *mut [u32; 3]);
    let upscale = (base + sites.upscale) as *mut u8;
    let current = unsafe {
        Grid {
            shifts: shifts.map(|p| p.read()),
            upscale: upscale.read(),
        }
    };
    let grid = current
        .direct(model, mode)
        .ok_or("unsupported console or grid")?;
    let (at, old) = sites.update;
    let new = selector(sites, grid.upscale).ok_or("unknown selector store")?;
    if unsafe { ((base + at) as *const [u8; 7]).read() } != old {
        return Err("selector store changed");
    }
    unsafe {
        coroq_loader::patch(base + at, &old, &new).map_err(|_| "selector unavailable")?;
        if grid.shifts != current.shifts {
            for (dst, row) in shifts.into_iter().zip(grid.shifts) {
                dst.write(row);
            }
        }
        upscale.write(grid.upscale);
    }
    Ok(())
}

unsafe extern "C" fn reset_entered(_: *mut Regs) {
    coroq_hle::reflections::keep_finite_now();
    coroq_hle::rt_tuning::at_reset();
}

fn keep_roughness_finite(sites: &ReflectionSites, base: usize, at_reset: bool) {
    let roughness = sites.roughness.map(|rva| base + rva);
    let remap = sites.remap.map(|rva| base + rva);
    let Some(written) = (unsafe { coroq_hle::reflections::keep_finite(&roughness, &remap) }) else {
        tracing::info!("reflections: the title's roughness vectors left as they are (COROQ_RT_ROUGHNESS_GUARD=0)");
        return;
    };
    tracing::info!(written, at_reset, "reflections: degenerate roughness vectors kept finite (COROQ_RT_ROUGHNESS_GUARD)");
}

fn hook_reset(sites: &ReflectionSites, base: usize) -> bool {
    let reset = unsafe { callhook::hook_entry(base + sites.reset.rva, sites.reset.entry, reset_entered) };
    if let Err(e) = &reset {
        tracing::warn!(
            "reflections: no hook at the reflections' reset ({e}); the roughness vectors are kept finite once a frame and \
             the Ultra row is left as the title has it"
        );
    }
    reset.is_ok()
}

fn hair_tile_shadows_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off"))
}

fn hair_tile_shadows(sites: &ReflectionSites, base: usize) {
    if !hair_tile_shadows_on(std::env::var("COROQ_HAIR_TILE_SHADOWS").ok().as_deref()) {
        tracing::info!("title patch: hair tile shadows as the title has them (COROQ_HAIR_TILE_SHADOWS=0)");
        return;
    }
    let p = sites.hair_shadows;
    let at = base + p.rva;
    if unsafe { std::slice::from_raw_parts(at as *const u8, p.expected.len()) } != p.expected {
        tracing::warn!("title patch: hair tile shadows left out, the title's code at title+{:#x} is not the one expected", p.rva);
        return;
    }
    match unsafe { coroq_loader::patch(at, &p.expected[..p.patched.len()], p.patched) } {
        Ok(()) => tracing::info!(
            "title patch: hair in the sun's tiled shadows whatever rt_local_shadows is (COROQ_HAIR_TILE_SHADOWS)"
        ),
        Err(e) => tracing::warn!("title patch: hair tile shadows at title+{:#x} not placed: {e}", p.rva),
    }
}

fn tune_each_frame() {
    if !coroq_hle::rt_tuning::watched() || coroq_hle::settings::asked_each_frame() {
        return;
    }
    let started = std::thread::Builder::new().name("coroq-rt-look".to_owned()).spawn(|| loop {
        coroq_hle::rt_tuning::frame();
        std::thread::sleep(std::time::Duration::from_millis(250));
    });
    match started {
        Ok(_) => tracing::info!("ray tracing look: written every quarter of a second (the settings' update is not hooked)"),
        Err(e) => tracing::warn!("ray tracing look: no thread to write it ({e}); the live values are left as the title has them"),
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    let mut at_reset = false;
    if let Some(sites) = find_build_hooks(blake3_hex).and_then(|h| h.reflections.as_ref()) {
        at_reset = hook_reset(sites, base);
        keep_roughness_finite(sites, base, at_reset);
        unsafe { coroq_hle::reflections::follow_tier(base + sites.gi_tier) };
        hair_tile_shadows(sites, base);
    }
    let traced = coroq_hle::reflections::traced();
    let asked = std::env::var("COROQ_RT_SPECULAR_FULL").ok();
    let full = asked.as_deref().filter(|_| traced);
    let fix = std::env::var("COROQ_SPEC_LATTICE_FIX").ok();
    let mode = Direct::for_start(
        full,
        fix.as_deref(),
        coroq_hle::settings::fixed_ultra_gi(),
    );
    let sites = find_build_hooks(blake3_hex).and_then(|h| h.reflections.as_ref());
    let detached = sites.filter(|_| mode.is_some() || coroq_hle::rt_tuning::gi_ultra_free()).is_some_and(|sites| {
        let placed = unsafe { detach_at_teardown(base, sites) };
        if let Err(e) = &placed {
            tracing::warn!("reflections: the teardown of the tile lists at title+{:#x} not hooked: {e}", sites.teardown.rva);
        }
        placed.is_ok()
    });
    let ultra = at_reset && detached && sites.is_some_and(|sites| coroq_hle::rt_tuning::ultra_row_known(base, sites));
    let active = mode.filter(|&mode| mode == Direct::AllLevels || ultra).and_then(|mode| {
        let result = sites
            .ok_or("unsupported build")
            .and_then(|sites| if detached { Ok(sites) } else { Err("tile list teardown unavailable") })
            .and_then(|sites| unsafe { place(base, sites, console::current(), mode) });
        match result {
            Ok(()) => Some(mode),
            Err(why) => {
                tracing::warn!(why, "reflections: keeping the title's grid");
                None
            }
        }
    });
    coroq_hle::reflections::full_at_every_tier(active == Some(Direct::AllLevels));
    if let Some(sites) = sites {
        coroq_hle::rt_tuning::install(base, sites, at_reset, detached, active.is_some());
        tune_each_frame();
    }
    let state = if active == Some(Direct::AllLevels) {
        "on, direct resolve at render size"
    } else if asked.is_some() && !traced {
        "left out, ray tracing is off"
    } else {
        "off"
    };
    tracing::info!("reflections: COROQ_RT_SPECULAR_FULL {state}");
    tracing::info!(
        active = active == Some(Direct::FixedUltra),
        "reflections: COROQ_SPEC_LATTICE_FIX"
    );
}

#[cfg(test)]
mod tests {
    use super::hair_tile_shadows_on;

    #[test]
    fn the_hair_tile_shadows_are_on_unless_turned_off() {
        assert!(hair_tile_shadows_on(None) && hair_tile_shadows_on(Some("1")) && hair_tile_shadows_on(Some("on")));
        assert!(!hair_tile_shadows_on(Some("0")) && !hair_tile_shadows_on(Some(" OFF ")));
    }
}
