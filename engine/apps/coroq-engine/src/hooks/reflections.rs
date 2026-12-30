// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_game::hooks::{ReflectionSites, find_build_hooks};
use coroq_hle::reflections::{Direct, Grid, detach_borrowed};
use coroq_hle::rr_beer as beer;
use coroq_loader::DetourError;
use coroq_loader::callhook::{self, Regs};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

static TEARDOWN: AtomicUsize = AtomicUsize::new(0);
static LISTS: OnceLock<[[usize; 2]; 2]> = OnceLock::new();
static LISTS_APART: AtomicBool = AtomicBool::new(false);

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

fn detach_borrowed_lists() {
    if let Some(lists) = LISTS.get() {
        unsafe { detach_lists(*lists) };
    }
}

fn lists_told_apart() -> bool {
    let lists_apart = LISTS_APART.load(Ordering::Relaxed);
    if lists_apart {
        detach_borrowed_lists();
    }
    lists_apart
}

extern "system" fn teardown() -> usize {
    detach_borrowed_lists();
    let original: extern "system" fn() -> usize = unsafe { std::mem::transmute(TEARDOWN.load(Ordering::Acquire)) };
    original()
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
    let grid = current.direct(mode).ok_or("not the title's own grid")?;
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

const HALVED: [u8; 12] = [1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0];
const WHOLE: [u8; 12] = [0; 12];

unsafe fn place_beer(base: usize, sites: &ReflectionSites) -> Result<(), String> {
    unsafe { super::title_has(base, &sites.read_as_known) }?;
    let upscale = (base + sites.upscale) as *mut u8;
    let shifts = sites.shifts.map(|rva| unsafe { ((base + rva) as *const [u32; 3]).read() });
    let current = Grid { shifts, upscale: unsafe { upscale.read() } };
    if current.direct(Direct::AllLevels).is_none() {
        return Err("the grid of the reflections is not the title's own".to_owned());
    }
    let code = sites.beer.iter().map(|p| (base + p.rva, p.expected, p.patched));
    let rows = sites.shifts[..3].iter().map(|rva| (base + rva, &HALVED[..], &WHOLE[..]));
    let edits: Vec<_> = code.chain(rows).collect();
    unsafe {
        coroq_loader::patch_all(&edits).map_err(|e| format!("the title's code is not changed: {e}"))?;
        upscale.write(0);
    }
    tracing::info!(edits = edits.len(), "title patch: beer's reflections: every piece found as expected, all of them changed");
    Ok(())
}

fn beer_may_come() -> bool {
    if !beer::asked() {
        return false;
    }
    let may = beer::may_arm();
    if let Err(why) = may {
        beer::leave_out(why);
    }
    may.is_ok()
}

unsafe extern "C" fn reset_entered(_: *mut Regs) {
    coroq_hle::reflections::keep_finite_now();
    super::title_levels::reflections_made_again(lists_told_apart());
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
    let wants_beer = beer_may_come();
    let every_kind = wants_beer || mode.is_some() || coroq_hle::rt_tuning::gi_ultra_free();
    let lists_apart = sites.filter(|_| every_kind || coroq_hle::settings::levels::on()).is_some_and(|sites| {
        let placed = unsafe { detach_at_teardown(base, sites) };
        if let Err(e) = &placed {
            tracing::warn!("reflections: the teardown of the tile lists at title+{:#x} not hooked: {e}", sites.teardown.rva);
        }
        placed.is_ok()
    });
    LISTS_APART.store(lists_apart, Ordering::Relaxed);
    let detached = lists_apart && every_kind;
    let ultra = at_reset && detached && sites.is_some_and(|sites| coroq_hle::rt_tuning::ultra_row_known(base, sites));
    if wants_beer {
        beer::arm(match sites {
            None => Err("unsupported build".to_owned()),
            Some(_) if !detached => Err("the teardown of the tile lists is not hooked".to_owned()),
            Some(_) if !coroq_hle::rt_tuning::images_begin_hooked() => Err("the start of each image is not hooked".to_owned()),
            Some(sites) => unsafe { place_beer(base, sites) },
        });
    }
    let by_beer = beer::armed().then_some(Direct::AllLevels);
    let active = by_beer.or_else(|| mode.filter(|&mode| mode == Direct::AllLevels || ultra).and_then(|mode| {
        let result = sites
            .ok_or("unsupported build")
            .and_then(|sites| if detached { Ok(sites) } else { Err("tile list teardown unavailable") })
            .and_then(|sites| unsafe { place(base, sites, mode) });
        match result {
            Ok(()) => Some(mode),
            Err(why) => {
                tracing::warn!(why, "reflections: keeping the title's grid");
                None
            }
        }
    }));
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
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::super::title_image;
    use super::{LISTS, LISTS_APART, Ordering, find_build_hooks, hair_tile_shadows_on, lists_told_apart};

    const MAKES_THE_LISTS: std::ops::Range<usize> = 0x1EE_CB79..0x1EE_CE9B;
    const MAKES_ONE: usize = 0x1D4_7DA0;
    const MAKES_ITS_VIEW: usize = 0x6E_B740;
    const WATER: usize = 2;

    #[derive(Default)]
    struct Kept {
        free: Vec<usize>,
        made: usize,
        seen_through: HashMap<usize, usize>,
    }

    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

    extern "system" fn list_made(_: usize, _: u32, _: u32, _: u8, _: u32, _: u8, former: usize) -> usize {
        let mut kept = KEPT.lock().unwrap();
        let kept = kept.get_or_insert_default();
        kept.free.extend((former != 0).then_some(former));
        kept.free.pop().unwrap_or_else(|| {
            kept.made += 1;
            kept.made
        })
    }

    extern "system" fn view_made(list: usize, _: usize, former: usize) -> usize {
        let mut kept = KEPT.lock().unwrap();
        let kept = kept.get_or_insert_default();
        let view = if former == 0 { 0x100 + kept.seen_through.len() } else { former };
        kept.seen_through.insert(view, list);
        view
    }

    #[test]
    fn the_lists_of_tiles_are_two_again_after_the_water_was_at_full_size() {
        let sites = find_build_hooks(title_image::BUILD).and_then(|hooks| hooks.reflections).unwrap();
        let code = [(MAKES_THE_LISTS.start, MAKES_THE_LISTS.len())];
        let Some(base) = title_image::with_code(&code, &[MAKES_ONE, MAKES_ITS_VIEW, sites.lists[0][0]]) else { return };
        for (at, ours) in [(MAKES_ONE, list_made as *const ()), (MAKES_ITS_VIEW, view_made as *const ())] {
            title_image::jump(base + at, ours as usize);
        }
        const SAVES: [u8; 16] =
            [0x53, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57, 0x48, 0x83, 0xEC, 8];
        const RBP_IS_THE_FRAME_AND_R13_THE_ROW: [u8; 9] = [0x48, 0x89, 0xCD, 0x49, 0x89, 0xD5, 0x45, 0x31, 0xF6];
        const RETURNS: [u8; 17] =
            [0x48, 0x83, 0xC4, 8, 0x41, 0x5F, 0x41, 0x5E, 0x41, 0x5D, 0x41, 0x5C, 0x5F, 0x5E, 0x5D, 0x5B, 0xC3];
        let enters = base + MAKES_THE_LISTS.start - SAVES.len() - RBP_IS_THE_FRAME_AND_R13_THE_ROW.len();
        title_image::write(enters, &SAVES);
        title_image::write(enters + SAVES.len(), &RBP_IS_THE_FRAME_AND_R13_THE_ROW);
        title_image::write(base + MAKES_THE_LISTS.end, &RETURNS);
        let makes: extern "system" fn(*mut u32, usize) = unsafe { std::mem::transmute(enters) };
        let made_at = |size: u32| {
            let mut frame = [0u32; 0x80];
            (frame[0xB8 / 4], frame[0x140 / 4]) = (size, 2560);
            makes(frame.as_mut_ptr(), WATER * size_of::<usize>());
            let of = |row: [usize; 2]| row.map(|at| unsafe { ((base + at) as *const usize).add(WATER).read() });
            let [[halved, through_halved], [whole, through_whole]] = sites.lists.map(of);
            let kept = KEPT.lock().unwrap();
            let seen = &kept.as_ref().unwrap().seen_through;
            assert_eq!([seen[&through_halved], seen[&through_whole]], [halved, whole], "each view shows its own list");
            [halved, whole]
        };
        let one_list = |[halved, whole]: [usize; 2]| halved == whole;
        assert!(!one_list(made_at(1280)), "the title's own size");
        assert!(one_list(made_at(2560)), "the title borrows the other at full size");
        assert!(one_list(made_at(1280)), "the title alone gives the same list back twice");
        assert!(one_list(made_at(1280)), "and never tells them apart again");

        LISTS.set(sites.lists.map(|row| row.map(|at| base + at))).unwrap();
        assert!(!lists_told_apart() && one_list(made_at(1280)), "left as the title has them with the levels off");
        LISTS_APART.store(true, Ordering::Relaxed);
        for size in [1280, 2560, 2560, 1280, 1280, 2560, 1280] {
            assert!(lists_told_apart());
            assert_eq!(one_list(made_at(size)), size == 2560, "{size}");
        }
    }

    #[test]
    fn the_rows_of_the_title_hold_the_shares_the_levels_were_made_from() {
        let sites = find_build_hooks(title_image::BUILD).and_then(|hooks| hooks.reflections).unwrap();
        for (below_ultra, angles) in [[0.75f32, 1.0], [0.0, 0.25], [0.75, 1.0], [0.5, 1.0]].into_iter().enumerate() {
            let bytes: Vec<u8> = angles.iter().flat_map(|angle| angle.to_le_bytes()).collect();
            for kind in [0x80, 0x90, 0xA0] {
                title_image::assert_holds(sites.tuning.rows[1] - below_ultra * 0x100 + kind, &bytes);
            }
        }
    }

    #[test]
    fn beer_finds_the_code_and_the_rows_it_changes_in_the_title() {
        let sites = find_build_hooks(title_image::BUILD).and_then(|hooks| hooks.reflections).unwrap();
        for (rva, bytes) in sites.beer.map(|p| (p.rva, p.expected)).into_iter().chain(sites.read_as_known) {
            title_image::assert_holds(rva, bytes);
        }
        for rva in &sites.shifts[..3] {
            title_image::assert_holds(*rva, &super::HALVED);
        }
        title_image::assert_holds(sites.shifts[3], &super::WHOLE);
    }

    #[test]
    fn beer_changes_all_of_the_title_or_nothing() {
        let sites = find_build_hooks(title_image::BUILD).and_then(|hooks| hooks.reflections).unwrap();
        let known = sites.read_as_known.map(|(rva, _)| rva);
        let last = sites.beer.iter().map(|p| p.rva).chain(sites.shifts).chain(known).chain([sites.upscale]).max().unwrap();
        let mut title = vec![0u8; last + 0x1000];
        let base = title.as_mut_ptr() as usize;
        let changed = |title: &[u8]| sites.beer.iter().filter(|p| title[p.rva..].starts_with(p.patched)).count();
        for (rva, bytes) in sites.beer.map(|p| (p.rva, p.expected)).into_iter().chain(sites.read_as_known) {
            title[rva..rva + bytes.len()].copy_from_slice(bytes);
        }
        sites.shifts[..3].iter().for_each(|&rva| title[rva..rva + 12].copy_from_slice(&super::HALVED));
        title[sites.upscale] = 1;
        for other in [sites.beer[1].rva + 2, sites.read_as_known[4].0 + 9] {
            title[other] ^= 1;
            assert!(unsafe { super::place_beer(base, &sites) }.is_err());
            assert_eq!((changed(&title), title[sites.upscale]), (0, 1), "one byte differs, nothing is changed");
            title[other] ^= 1;
        }
        assert_eq!(unsafe { super::place_beer(base, &sites) }, Ok(()));
        assert_eq!((changed(&title), title[sites.upscale]), (sites.beer.len(), 0));
        assert!(sites.shifts.iter().all(|&rva| title[rva..rva + 12] == super::WHOLE));
        assert!(unsafe { super::place_beer(base, &sites) }.is_err(), "not a second time");
    }

    #[test]
    fn the_title_refuses_its_history_in_the_one_image_it_is_told_to_and_blurs_nothing_at_the_size_that_marks_beer() {
        use super::beer::BLUR_OF_ITS_IMAGES;
        const EACH_IMAGE: (usize, usize) = (0x22_AEE0, 0x15B);
        const BLURS: (usize, usize) = (0x52D_22F0, 0x11);
        const TRUSTED: usize = 0x876_E1D0;
        const YES: [usize; 3] = [0x22_9B60, 0x522_0E10, 0x22_9B80];
        const NO: [usize; 3] = [0x202_E660, 0x356_5E20, 0x520_53D0];
        const VALUES: [usize; 6] = [0x5F4_3778, 0x5FC_6ED8, 0x98C_1460, 0xAB4_8E98, 0x876_E190, 0x6B4_E004];
        let sites = find_build_hooks(title_image::BUILD).and_then(|hooks| hooks.reflections).unwrap();
        let [denoises, blurred] = [sites.tuning.reflection[3], sites.tuning.reflection[7]];
        let data = [&YES[..], &NO, &VALUES, &[TRUSTED, sites.refused, denoises, blurred]].concat();
        let Some(base) = title_image::with_code(&[EACH_IMAGE, BLURS], &data) else { return };
        let answers = YES.map(|at| (at, 1)).into_iter().chain(NO.map(|at| (at, 0)));
        answers.for_each(|(at, answer)| title_image::write(base + at, &[0xB0, answer, 0xC3]));
        [VALUES[1], VALUES[3], VALUES[5]].into_iter().for_each(|at| title_image::write(base + at, &1f32.to_le_bytes()));
        let each_image: extern "system" fn() = unsafe { std::mem::transmute(base + EACH_IMAGE.0) };
        let trusts = |refused: bool| {
            if refused {
                title_image::write(base + sites.refused, &[1]);
            }
            each_image();
            unsafe { ((base + TRUSTED) as *const u8).read() != 0 }
        };
        assert_eq!([false, true, true, false, false, true].map(trusts), [true, false, false, true, true, false]);

        let blurs: extern "system" fn() -> u8 = unsafe { std::mem::transmute(base + BLURS.0) };
        let at = |on: u8, size: i32| {
            title_image::write(base + denoises, &[on]);
            title_image::write(base + blurred, &size.to_le_bytes());
            blurs() != 0
        };
        assert_eq!([at(1, 16), at(1, 1), at(1, 0), at(1, BLUR_OF_ITS_IMAGES), at(0, 16)], [true, true, false, false, false]);
    }

    #[test]
    fn the_hair_tile_shadows_are_on_unless_turned_off() {
        assert!(hair_tile_shadows_on(None) && hair_tile_shadows_on(Some("1")) && hair_tile_shadows_on(Some("on")));
        assert!(!hair_tile_shadows_on(Some("0")) && !hair_tile_shadows_on(Some(" OFF ")));
    }
}
