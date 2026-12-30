// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::LocalKey;

use coroq_game::hooks::{
    DESIGN, GuestFunction, NO_BORDER, SHOW_ALL, STRETCH, USE_SCISSOR, WideUiSites, WorldHints,
};
use coroq_loader::callhook::{self, Regs};

const SAME_SHAPE: f64 = 0.01;
const SAFE_MARGINS_AT_MOST: f64 = 1.25;

pub(crate) fn stage_scissor(viewport: [i32; 4]) -> Option<[i32; 4]> {
    let [left, top, width, height] = viewport;
    if width <= 0 || height <= 0 {
        return None;
    }
    let stage = (f64::from(height) * 16.0 / 9.0).round();
    if f64::from(width) <= stage * (1.0 + SAME_SHAPE) {
        return None;
    }
    let stage = stage as i32;
    Some([left + (width - stage) / 2, top, stage, height])
}

pub(crate) fn intersect(a: [i32; 4], b: [i32; 4]) -> [i32; 4] {
    let left = a[0].max(b[0]);
    let top = a[1].max(b[1]);
    let right = (a[0] + a[2]).min(b[0] + b[2]);
    let bottom = (a[1] + a[3]).min(b[1] + b[3]);
    [left, top, (right - left).max(0), (bottom - top).max(0)]
}

pub(crate) fn interface_size(stage: Option<[u32; 2]>, output: Option<[u32; 2]>) -> Option<[u32; 2]> {
    stage.or(output)
}

pub(crate) fn widened_design(design: [f32; 2], view: [f32; 2], interface: Option<[u32; 2]>) -> Option<f32> {
    let [width, height] = interface?.map(f64::from);
    if design != DESIGN
        || !(view[0].is_finite() && view[1].is_finite())
        || view[0] <= 0.0
        || view[1] <= 0.0
    {
        return None;
    }
    let shape = f64::from(view[0]) / f64::from(view[1]);
    if shape <= 16.0 / 9.0 * (1.0 + SAME_SHAPE) || shape * height > width * SAFE_MARGINS_AT_MOST {
        return None;
    }
    Some((f64::from(design[1]) * shape) as f32)
}

pub(crate) fn heightened_design(design: [f32; 2], view: [f32; 2], stage: Option<[u32; 2]>) -> Option<f32> {
    let [width, height] = stage.filter(|&stage| coroq_hle::display::taller(stage))?.map(f64::from);
    let shape = f64::from(view[0]) / f64::from(view[1]);
    if design != DESIGN || !shape.is_finite() || (shape * height / width - 1.0).abs() > SAME_SHAPE {
        return None;
    }
    Some((f64::from(design[0]) / shape) as f32)
}

pub(super) fn switch(name: &str) -> bool {
    std::env::var_os(name).is_none_or(|v| v != "0")
}

struct Placed {
    base: usize,
    sites: WideUiSites,
    view_returned: usize,
}

static PLACED: OnceLock<Placed> = OnceLock::new();
static HINTS: OnceLock<WorldHints> = OnceLock::new();
static HINTS_PLACED: AtomicBool = AtomicBool::new(false);

const FRAME_WORDS: usize = 0x3F;
const WHOLE_SCREEN: [f32; 2] = [1.0, 1.0];

thread_local! {
    static FRAME: Cell<[u64; FRAME_WORDS]> = const { Cell::new([0; FRAME_WORDS]) };
    static LAYER_SIZE: Cell<[f32; 2]> = const { Cell::new([0.0; 2]) };
    static LAYER_AREA: Cell<[f32; 4]> = const { Cell::new([0.0; 4]) };
    static LAYER_AREA_AT: Cell<u64> = const { Cell::new(0) };
    static VIEW_CALLS: RefCell<Vec<(u64, u64)>> = const { RefCell::new(Vec::new()) };
    static LAYOUT: RefCell<Option<(u64, u64)>> = const { RefCell::new(None) };
}

unsafe fn get<T: Copy>(at: u64) -> T {
    unsafe { (at as *const T).read_unaligned() }
}

unsafe fn put<T>(at: u64, v: T) {
    unsafe { (at as *mut T).write_unaligned(v) }
}

unsafe extern "C" fn view_update_entered(regs: *mut Regs) {
    let Some(placed) = PLACED.get() else { return };
    let regs = unsafe { &mut *regs };
    let movie = regs.rcx;
    if movie == 0 {
        return;
    }
    let s = &placed.sites;
    unsafe {
        if get::<u32>(movie + s.scale_mode_at as u64) != NO_BORDER {
            return;
        }
        let viewport: [i32; 4] = get(movie + s.viewport_at as u64);
        let Some(stage) = stage_scissor(viewport) else {
            return;
        };
        let flags: u32 = get(movie + s.viewport_flags_at as u64);
        let scissor = if flags & USE_SCISSOR != 0 {
            intersect(get(movie + s.scissor_at as u64), stage)
        } else {
            stage
        };
        put(movie + s.scissor_at as u64, scissor);
        put(movie + s.viewport_flags_at as u64, flags | USE_SCISSOR);
        put(movie + s.scale_mode_at as u64, SHOW_ALL);
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::info!(
                "hook: wide interface: a loading screen's art shown whole on its 16:9 stage {scissor:?} of a {}x{} \
                 viewport (COROQ_LOAD_ART_STAGE=0: zoomed to cover it, as the title has it)",
                viewport[2],
                viewport[3]
            );
        }
    }
    VIEW_CALLS.with(|c| c.borrow_mut().push((regs.ret, movie)));
    regs.ret = placed.view_returned as u64;
}

unsafe extern "C" fn view_update_returned(_rax: u64, slot: *mut u64) {
    let Some((ret, movie)) = VIEW_CALLS.with(|c| c.borrow_mut().pop()) else {
        coroq_loader::hook_stop::lost_return("wide interface: the view of a film");
    };
    unsafe { *slot = ret };
    let Some(placed) = PLACED.get() else { return };
    let at = movie + placed.sites.scale_mode_at as u64;
    unsafe {
        if get::<u32>(at) == SHOW_ALL {
            put(at, NO_BORDER);
        }
    }
}

unsafe extern "C" fn canvas_entered(regs: *mut Regs) {
    let regs = unsafe { &*regs };
    LAYOUT.with(|l| *l.borrow_mut() = Some((regs.rcx, regs.rdx)));
}

unsafe extern "C" fn design_before(regs: *mut Regs) {
    let Some(placed) = PLACED.get() else { return };
    let canvas = unsafe { (*regs).rcx };
    let Some((owner, view)) = LAYOUT.with(|l| l.borrow_mut().take()) else {
        return;
    };
    if canvas == 0 || owner == 0 || view == 0 {
        return;
    }
    let s = &placed.sites;
    unsafe {
        if get::<u8>(canvas + s.own_design_at as u64) == 0 {
            return;
        }
        let fit = get::<u64>(owner + s.fit_at as u64);
        if fit == 0 {
            return;
        }
        let cast: unsafe extern "C" fn(u64) -> u64 =
            std::mem::transmute(placed.base + s.fit_cast.rva);
        let fit = cast(fit);
        if fit == 0 || get::<u32>(fit + s.fit_mode_at as u64) != STRETCH {
            return;
        }
        let at = canvas + s.design_at as u64;
        let design: [f32; 2] = get(at);
        let view: [f32; 2] = get(view);
        let interface = interface_size(coroq_hle::display::title_stage(), coroq_hle::display::title_output());
        let wider = widened_design(design, view, interface).map(|width| [width, design[1]]);
        let taller = || heightened_design(design, view, interface).map(|height| [design[0], height]);
        let Some(fitted) = wider.or_else(taller) else {
            return;
        };
        put(at, fitted);
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::info!(
                "hook: wide interface: a full-screen canvas fitted by stretching laid out {}x{} for a {}x{} viewport \
                 (COROQ_UI_FIT=0: stretched from 3840x2160)",
                fitted[0],
                fitted[1],
                view[0],
                view[1]
            );
        }
    }
}

fn inside([x, y, width, height]: [f32; 4], zone: [f32; 2]) -> [f32; 4] {
    let margins = [width * (1.0 - zone[0]), height * (1.0 - zone[1])];
    [
        x + 0.5 * margins[0],
        y + 0.5 * margins[1],
        width - margins[0],
        height - margins[1],
    ]
}

pub(super) fn kept<T: Copy>(cell: &'static LocalKey<Cell<T>>, value: T) -> u64 {
    cell.set(value);
    cell.with(Cell::as_ptr) as u64
}

fn placed_hints() -> Option<&'static WorldHints> {
    HINTS.get().filter(|_| HINTS_PLACED.load(Ordering::Acquire))
}

unsafe fn is_named(h: &WorldHints, widget: u64, name: u32) -> bool {
    widget != 0 && unsafe { get::<u32>(widget + h.name_at as u64) } == name
}

unsafe fn zone_of_layer(h: &WorldHints, layer: u64) -> Option<[f32; 2]> {
    unsafe {
        if layer == 0 || is_named(h, layer, h.choices) {
            return None;
        }
        let layers = get::<u64>(layer + h.parent_at as u64);
        if layers == 0 {
            return None;
        }
        let frame = get::<u64>(layers + h.parent_at as u64);
        is_named(h, frame, h.frame).then(|| get(frame + h.zone_at as u64))
    }
}

unsafe extern "C" fn hints_laid_out(regs: *mut Regs) {
    let Some(h) = placed_hints() else { return };
    let regs = unsafe { &mut *regs };
    if !unsafe { is_named(h, regs.rcx, h.frame) } {
        return;
    }
    let frame = kept(&FRAME, unsafe { get(regs.rcx) });
    let zone_at = frame + h.zone_at as u64;
    let zone: [f32; 2] = unsafe { get(zone_at) };
    unsafe { put(zone_at, WHOLE_SCREEN) };
    regs.rcx = frame;
    static SAID: AtomicBool = AtomicBool::new(false);
    if zone != WHOLE_SCREEN && !SAID.swap(true, Ordering::Relaxed) {
        tracing::info!(
            "hook: wide interface: the choices beside an object laid out on the whole screen, the prompts in the safe \
             zone {zone:?} (COROQ_UI_FIT=0: both in the safe zone, which cuts the choices)"
        );
    }
}

unsafe extern "C" fn layer_measured(regs: *mut Regs) {
    let Some(h) = placed_hints() else { return };
    let regs = unsafe { &mut *regs };
    let Some(zone) = (unsafe { zone_of_layer(h, regs.rcx) }) else {
        return;
    };
    let [width, height]: [f32; 2] = unsafe { get(regs.rdx) };
    let [_, _, width, height] = inside([0.0, 0.0, width, height], zone);
    regs.rdx = kept(&LAYER_SIZE, [width, height]);
}

unsafe extern "C" fn layer_arranged(regs: *mut Regs) {
    let Some(h) = placed_hints() else { return };
    let regs = unsafe { &mut *regs };
    let Some(zone) = (unsafe { zone_of_layer(h, regs.rdx) }) else {
        return;
    };
    let area: [f32; 4] = unsafe { get(get::<u64>(regs.rcx)) };
    let area = kept(&LAYER_AREA, inside(area, zone));
    regs.rcx = kept(&LAYER_AREA_AT, area);
}

unsafe fn place_hints(base: usize, sites: &WorldHints) -> anyhow::Result<()> {
    let h = HINTS.get_or_init(|| *sites);
    unsafe {
        for site in h.measure_sites {
            callhook::redirect_call(base + site, base + h.measure, layer_measured)?;
        }
        callhook::hook_entry(base + h.arrange_child.rva, h.arrange_child.entry, layer_arranged)?;
        callhook::hook_entry(base + h.lay_out.rva, h.lay_out.entry, hints_laid_out)?;
    }
    HINTS_PLACED.store(true, Ordering::Release);
    Ok(())
}

pub(super) fn same(base: usize, f: &GuestFunction) -> bool {
    unsafe { std::slice::from_raw_parts((base + f.rva) as *const u8, f.entry.len()) == f.entry }
}

pub fn install(blake3_hex: &str, base: usize, wide: bool) {
    let tall = coroq_hle::display::title_stage().is_some_and(coroq_hle::display::taller);
    let (art, fit) = (!tall && switch("COROQ_LOAD_ART_STAGE"), switch("COROQ_UI_FIT"));
    if !wide {
        return;
    }
    if !art && !fit {
        tracing::info!(
            "hook: wide interface: loading art and canvases as the title has them (both switches 0)"
        );
        return;
    }
    let Some(sites) = coroq_game::hooks::find_build_hooks(blake3_hex).and_then(|h| h.wide_ui)
    else {
        tracing::info!(
            "hook: none for this build (wide interface): its loading art is zoomed on a wide output"
        );
        return;
    };
    let s = &sites;
    let (read, read_bytes) = s.scale_mode_read;
    let read_ok = unsafe {
        std::slice::from_raw_parts((base + read) as *const u8, read_bytes.len()) == read_bytes
    };
    let design_ok = callhook::is_call_to(
        unsafe { std::slice::from_raw_parts((base + s.design_site) as *const u8, 5) },
        base + s.design_site,
        base + s.design_getter,
    );
    if !read_ok
        || !design_ok
        || ![&s.view_update, &s.canvas_layout, &s.fit_cast]
            .into_iter()
            .all(|f| same(base, f))
    {
        tracing::warn!(
            "hook: wide interface: the code is not as expected; loading art and canvases as the title has them"
        );
        return;
    }
    let view_returned = match callhook::after_stub(view_update_returned) {
        Ok(stub) => stub,
        Err(e) => {
            tracing::warn!("hook: wide interface: no return stub ({e})");
            return;
        }
    };
    if PLACED
        .set(Placed {
            base,
            sites,
            view_returned,
        })
        .is_err()
    {
        return;
    }
    if art {
        match unsafe {
            callhook::hook_entry(
                base + s.view_update.rva,
                s.view_update.entry,
                view_update_entered,
            )
        } {
            Ok(()) => tracing::info!(
                "hook: wide interface: loading art shown whole on its 16:9 stage (COROQ_LOAD_ART_STAGE=0: zoomed)"
            ),
            Err(e) => tracing::warn!("hook: wide interface: loading art as the title has it ({e})"),
        }
    }
    if fit {
        let placed = unsafe {
            callhook::redirect_call(base + s.design_site, base + s.design_getter, design_before)
        }
        .and_then(|()| unsafe {
            callhook::hook_entry(
                base + s.canvas_layout.rva,
                s.canvas_layout.entry,
                canvas_entered,
            )
        });
        match placed {
            Ok(()) => tracing::info!(
                "hook: wide interface: full-screen canvases fitted at their shape (COROQ_UI_FIT=0: stretched)"
            ),
            Err(e) => tracing::warn!(
                "hook: wide interface: canvases stretched as the title has them ({e})"
            ),
        }
        if tall {
            return;
        }
        match unsafe { place_hints(base, &s.hints) } {
            Ok(()) => tracing::info!(
                "hook: wide interface: the choices beside an object get the whole screen, the prompts keep the safe zone \
                 (COROQ_UI_FIT=0: both in the safe zone)"
            ),
            Err(e) => tracing::warn!(
                "hook: wide interface: the choices beside an object stay in the safe zone, as the title has them ({e})"
            ),
        }
    }
}

#[cfg(test)]
mod fit_tests {
    use coroq_game::output::plan_wide_pool;
    use coroq_hle::display::stage_sizes;

    use super::*;

    #[test]
    fn a_canvas_is_laid_out_taller_only_for_a_16_by_10_stage() {
        let tall = Some([3840, 2400]);
        for view in [[3840.0, 2400.0], [2560.0, 1600.0], [1920.0, 1200.0]] {
            assert_eq!(heightened_design(DESIGN, view, tall), Some(2400.0), "{view:?}");
            assert_eq!(widened_design(DESIGN, view, tall), None, "{view:?}");
        }
        for stage in [None, Some([5160, 2160]), Some([3840, 2160])] {
            assert_eq!(heightened_design(DESIGN, [2560.0, 1600.0], stage), None, "{stage:?}");
        }
        for view in [[3840.0, 2160.0], [1024.0, 1024.0], [0.0, 0.0], [2560.0, 0.0], [f32::NAN, 1600.0]] {
            assert_eq!(heightened_design(DESIGN, view, tall), None, "{view:?}");
        }
        assert_eq!(heightened_design([1920.0, 1080.0], [3840.0, 2400.0], tall), None);
    }

    #[test]
    fn a_canvas_is_laid_out_wider_only_in_a_zone_of_the_screen_s_shape() {
        for (stage, scene) in [([5160, 2160], [3440.0, 1440.0]), ([7680, 2160], [5120.0, 1440.0])] {
            let whole = stage.map(|side| side as f32);
            let widened = |view| widened_design(DESIGN, view, Some(stage));
            for view in [whole, scene] {
                assert_eq!(widened(view), Some(whole[0]), "{view:?}");
            }
            for [across, down] in [[0.9, 0.9], [1.0, 0.95], [0.9, 1.0], [1.0, 0.85]] {
                let zone = [whole[0] * across, whole[1] * down];
                let shape = f64::from(zone[0]) / f64::from(zone[1]);
                assert_eq!(widened(zone), Some((2160.0 * shape) as f32), "{zone:?}");
            }
            for height in [1.0, 24.0, 200.0, 540.0, 1080.0, 1600.0] {
                assert_eq!(widened([whole[0], height]), None, "{height}");
            }
            for view in [[3840.0, 2160.0], [1024.0, 1024.0], [0.0, 0.0], [whole[0], 0.0], [f32::NAN, 2160.0]] {
                assert_eq!(widened(view), None, "{view:?}");
            }
            assert_eq!(widened_design([1920.0, 1080.0], whole, Some(stage)), None);
        }
    }

    #[test]
    fn a_canvas_is_laid_out_wider_at_every_size_the_player_may_choose() {
        for (full, screen) in [
            ([5120, 2160], [2560, 1080]),
            ([5160, 2160], [3440, 1440]),
            ([5184, 2160], [3840, 1600]),
            ([5120, 2160], [5120, 2160]),
            ([7680, 2160], [3840, 1080]),
            ([7680, 2160], [5120, 1440]),
            ([7680, 2160], [7680, 2160]),
        ] {
            for (lines, output) in stage_sizes(full, Some(screen)).into_iter().chain([(full[1], full)]) {
                let stage = plan_wide_pool(full, output).stage;
                assert_eq!(stage.is_none(), lines == full[1], "{output:?}");
                for zone in [full, output] {
                    let fitted = widened_design(DESIGN, zone.map(|side| side as f32), interface_size(stage, Some(output)));
                    let across = fitted.map(|width| width / full[0] as f32);
                    assert!(across.is_some_and(|across| (across - 1.0).abs() < 0.01), "{output:?}: {fitted:?}");
                }
            }
        }
    }
}

#[cfg(test)]
mod hint_tests {
    use std::cell::UnsafeCell;

    use super::super::title_image::{self, aims_at};
    use super::*;

    const MEASURE_STORES_THE_SIZE: [u8; 11] = [0x48, 0x8B, 0x02, 0x48, 0x89, 0x81, 0x98, 0x00, 0x00, 0x00, 0xC3];
    const ARRANGE_STORES_THE_AREA: [u8; 22] = [
        0x48, 0x8B, 0x02, 0x48, 0x89, 0x81, 0xA0, 0x00, 0x00, 0x00, 0x48, 0x8B, 0x42, 0x08, 0x48, 0x89, 0x81, 0xA8, 0x00,
        0x00, 0x00, 0xC3,
    ];
    const STORES_THE_ZONE_IT_READS: [u8; 17] =
        [0x41, 0x5D, 0x41, 0x5E, 0x41, 0x5F, 0x48, 0x8B, 0x81, 0xF0, 0x01, 0x00, 0x00, 0x48, 0x89, 0x02, 0xC3];
    const MEASURE: usize = 0x7B_D2F0;
    const ARRANGE: usize = 0xB4_6740;
    const ENTER: [u8; 4] = [0x48, 0x83, 0xEC, 0x28];
    const LEAVE: [u8; 5] = [0x48, 0x83, 0xC4, 0x28, 0xC3];
    const LAYERS: u32 = 0x3C71_9729;
    const PROMPTS: u32 = 0x70C1_A3A0;

    #[repr(C, align(16))]
    struct Widget(UnsafeCell<[u32; 0x100]>);

    impl Widget {
        fn new(name: u32, parent: Option<&Widget>) -> Widget {
            let mut widget = Widget(UnsafeCell::new([0; 0x100]));
            widget.words()[0x134 / 4] = name;
            let parent = parent.map_or(0, |parent| std::ptr::from_ref(parent) as u64);
            (widget.words()[0x70 / 4], widget.words()[0x74 / 4]) = (parent as u32, (parent >> 32) as u32);
            widget
        }

        fn words(&mut self) -> &mut [u32; 0x100] {
            self.0.get_mut()
        }

        fn floats<const N: usize>(&self, at: usize) -> [f32; N] {
            let words = unsafe { self.0.get().read() };
            std::array::from_fn(|i| f32::from_bits(words[at / 4 + i]))
        }

        fn with_zone(mut self, zone: [f32; 2]) -> Widget {
            (self.words()[0x1F0 / 4], self.words()[0x1F4 / 4]) = (zone[0].to_bits(), zone[1].to_bits());
            self
        }
    }

    fn sites() -> WorldHints {
        coroq_game::hooks::find_build_hooks(title_image::BUILD).and_then(|h| h.wide_ui).expect("the build's sites").hints
    }

    fn call_to(site: usize, target: usize, opcode: u8) -> [u8; 5] {
        let [a, b, c, d] = ((target as i64 - site as i64 - 5) as i32).to_le_bytes();
        [opcode, a, b, c, d]
    }

    #[test]
    fn the_choices_get_the_whole_screen_and_the_prompts_their_safe_zone() {
        let h = sites();
        let pages: Vec<_> = [h.lay_out.rva, MEASURE, ARRANGE, h.measure_sites[0], h.arrange_child.rva]
            .map(|rva| rva & !0xFFF..(rva & !0xFFF) + 0x1000)
            .into();
        let base = title_image::with_pages(pages[4].end, &pages);
        let write = |rva: usize, bytes: &[u8]| title_image::write(base + rva, bytes);
        write(h.lay_out.rva, h.lay_out.entry);
        write(h.lay_out.rva + h.lay_out.entry.len(), &STORES_THE_ZONE_IT_READS);
        write(MEASURE, &MEASURE_STORES_THE_SIZE);
        write(ARRANGE, &ARRANGE_STORES_THE_AREA);
        for site in h.measure_sites {
            write(site - ENTER.len(), &ENTER);
            write(site, &call_to(site, MEASURE, 0xE8));
            write(site + 5, &LEAVE);
        }
        write(h.arrange_child.rva, h.arrange_child.entry);
        let leaves = h.arrange_child.rva + h.arrange_child.entry.len();
        write(leaves, &call_to(leaves, ARRANGE, 0xE9));
        unsafe { place_hints(base, &h) }.expect("placed");

        let zone = [0.75, 0.875];
        let read_by_the_layout = |frame: &Widget| -> [f32; 2] {
            let mut read = [0.0; 2];
            let lay_out: extern "system" fn(*const Widget, *mut [f32; 2]) = unsafe { std::mem::transmute(base + h.lay_out.rva) };
            lay_out(frame, &mut read);
            read
        };
        let given = |layer: &Widget| -> ([f32; 2], [f32; 4]) {
            let (size, area) = ([5120.0f32, 2048.0], [8.0f32, 16.0, 5120.0, 2048.0]);
            let sizes = h.measure_sites.map(|site| {
                let measure: extern "system" fn(*const Widget, *const [f32; 2]) =
                    unsafe { std::mem::transmute(base + site - ENTER.len()) };
                measure(layer, &size);
                layer.floats::<2>(0x98)
            });
            assert_eq!(sizes[0], sizes[1]);
            let arrange: extern "system" fn(*const *const [f32; 4], *const Widget) =
                unsafe { std::mem::transmute(base + h.arrange_child.rva) };
            arrange(&std::ptr::from_ref(&area), layer);
            assert_eq!((size, area), ([5120.0, 2048.0], [8.0, 16.0, 5120.0, 2048.0]));
            (sizes[0], layer.floats(0xA0))
        };
        let whole = ([5120.0, 2048.0], [8.0, 16.0, 5120.0, 2048.0]);
        let safe = ([3840.0, 1792.0], [648.0, 144.0, 3840.0, 1792.0]);

        let frame = Widget::new(h.frame, None).with_zone(zone);
        assert_eq!(read_by_the_layout(&frame), WHOLE_SCREEN);
        assert_eq!(frame.floats(0x1F0), zone);
        for layers in [LAYERS, LAYERS ^ 1].map(|name| Widget::new(name, Some(&frame))) {
            for name in [h.choices, PROMPTS, h.choices, 1] {
                let expected = if name == h.choices { whole } else { safe };
                assert_eq!(given(&Widget::new(name, Some(&layers))), expected, "{name:#x}");
            }
        }

        let other = Widget::new(h.frame ^ 1, None).with_zone(zone);
        assert_eq!(read_by_the_layout(&other), zone);
        let under_another = Widget::new(LAYERS, Some(&other));
        let alone = Widget::new(LAYERS, None);
        for parent in [Some(&under_another), Some(&alone), Some(&frame), None] {
            assert_eq!(given(&Widget::new(PROMPTS, parent)), whole);
        }
    }

    #[test]
    fn the_sites_are_those_of_the_title_image() {
        let h = sites();
        assert_eq!(h.frame, 0x110B_B575);
        assert_eq!(h.measure, MEASURE);
        assert_eq!(h.zone_at + 8, FRAME_WORDS * 8);
        title_image::assert_holds(h.lay_out.rva, h.lay_out.entry);
        let margins_read = [0xC5, 0xFA, 0x5C, 0x8F, 0xF0, 0x01, 0x00, 0x00, 0xC5, 0xFA, 0x5C, 0x87, 0xF4, 0x01, 0x00, 0x00];
        title_image::assert_holds(0x5C_6269, &margins_read);
        for site in h.measure_sites {
            let call = call_to(site, h.measure, 0xE8);
            assert_eq!(aims_at(site, &call, 1, 0), h.measure);
            title_image::assert_holds(site, &call);
        }
        title_image::assert_holds(h.arrange_child.rva, h.arrange_child.entry);
        let leaves = h.arrange_child.rva + h.arrange_child.entry.len();
        title_image::assert_holds(leaves, &call_to(leaves, ARRANGE, 0xE9));
    }

    const STAGE: [u32; 2] = [5160, 2160];
    const VISIBLE: u32 = 0x100;
    const NOT_LAID_OUT: u32 = 0xF01;
    const FILLS_ITS_PARENT: [u32; 4] = [1, 1, 3, 3];

    extern "system" fn stage_width() -> u32 {
        STAGE[0]
    }

    extern "system" fn stage_height() -> u32 {
        STAGE[1]
    }

    fn of_the_title(base: usize, class: usize, name: u32, parent: Option<&Widget>) -> Box<Widget> {
        let mut widget = Box::new(Widget::new(name, parent));
        let class = (base + class) as u64;
        (widget.words()[0], widget.words()[1]) = (class as u32, (class >> 32) as u32);
        widget.words()[0x40 / 4..0x48 / 4].fill((-1.0f32).to_bits());
        widget.words()[0x58 / 4..0x68 / 4].copy_from_slice(&FILLS_ITS_PARENT);
        widget.words()[0x148 / 4] = NOT_LAID_OUT;
        widget.words()[0x154 / 4] = VISIBLE;
        widget
    }

    fn hold(parent: &mut Widget, children: &[u64]) {
        let list = children.as_ptr() as u64;
        parent.words()[0x16C / 4] = children.len() as u32;
        (parent.words()[0x170 / 4], parent.words()[0x174 / 4]) = (list as u32, (list >> 32) as u32);
    }

    #[test]
    #[ignore = "runs the title's own layout code, from the cached image"]
    fn the_title_s_own_layout_gives_each_layer_its_place() {
        let Some((base, _turn)) = title_image::mapped_without_running() else { return };
        let (stage_of, queues_a_drawing) = (0x4F2_1CC0, 0x76_BE50);
        let answers: [usize; 6] = [0, 0, 0, 0, stage_width as *const () as usize, stage_height as *const () as usize];
        let stage = answers.as_ptr() as usize;
        let mut gives_ours = vec![0x48, 0xB8];
        gives_ours.extend((&raw const stage as usize).to_le_bytes());
        gives_ours.push(0xC3);
        let h = sites();
        let code_at = |rva: usize, len: usize| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, len) }.to_vec();
        let as_it_was = [
            (stage_of, gives_ours.len()),
            (queues_a_drawing, 1),
            (h.measure_sites[0], 5),
            (h.measure_sites[1], 5),
            (h.arrange_child.rva, h.arrange_child.entry.len()),
            (h.lay_out.rva, h.lay_out.entry.len()),
        ]
        .map(|(rva, len)| (rva, code_at(rva, len)));
        for (rva, code) in [(stage_of, &gives_ours[..]), (queues_a_drawing, &[0xC3])] {
            unsafe { coroq_loader::patch(base + rva, &code_at(rva, code.len()), code) }.expect("a stand-in");
        }
        unsafe { place_hints(base, &h) }.expect("placed");
        let measure: extern "system" fn(*const Widget, *const [f32; 2]) = unsafe { std::mem::transmute(base + MEASURE) };
        let arrange: extern "system" fn(*const Widget, *const [f32; 4]) = unsafe { std::mem::transmute(base + ARRANGE) };
        let (frames, containers, prompts, choices) = (0x61A_16D0, 0x619_F590, 0x61A_72B0, 0x61A_1AC0);
        let [width, height] = STAGE.map(|side| side as f32);
        let whole = [0.0, 0.0, width, height];
        for (zone, asks_who_is_visible) in [([1.0, 1.0], false), ([1.0, 0.95], true), ([0.9, 0.9], false), ([0.7, 0.8], true)] {
            for name in [h.frame, h.frame ^ 1] {
                let mut frame = of_the_title(base, frames, name, None);
                (frame.words()[0x1F0 / 4], frame.words()[0x1F4 / 4]) = (f32::to_bits(zone[0]), f32::to_bits(zone[1]));
                let mut layers = of_the_title(base, containers, LAYERS, Some(&frame));
                layers.words()[0x1B8 / 4] = u32::from(!asks_who_is_visible);
                let children = [(prompts, PROMPTS), (choices, h.choices), (choices, 1)]
                    .map(|(class, name)| of_the_title(base, class, name, Some(&layers)));
                let held = children.each_ref().map(|child| std::ptr::from_ref(&**child) as u64);
                hold(&mut layers, &held);
                let inner = [std::ptr::from_ref(&*layers) as u64];
                hold(&mut frame, &inner);
                measure(&*frame, &[width, height]);
                arrange(&*frame, &whole);
                let place = |widget: &Widget| widget.floats::<4>(0xA8);
                let safe = inside(whole, zone);
                let got = (place(&frame), place(&layers), children.each_ref().map(|child| place(child)));
                let expected = if name == h.frame {
                    (whole, whole, [safe, whole, safe])
                } else {
                    (whole, safe, [[0.0, 0.0, safe[2], safe[3]]; 3])
                };
                assert_eq!(got, expected, "{zone:?} {name:#x}");
            }
        }
        for (rva, had) in as_it_was {
            unsafe { coroq_loader::patch(base + rva, &code_at(rva, had.len()), &had) }.expect("put back");
        }
    }
}

#[cfg(test)]
mod lost_return_tests {
    use super::super::lost_returns;
    use super::*;

    #[test]
    fn a_view_without_its_return_is_named_before_the_process_stops() {
        lost_returns::are_named(&[(view_update_returned, "wide interface: the view of a film")]);
    }
}
