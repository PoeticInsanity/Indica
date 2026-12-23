// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod adapter;
pub mod badge;
pub mod advisor;
pub(crate) mod bench;
pub(crate) mod curtain;
pub use curtain::{prep_override, set_prep_fullscreen};
pub(crate) mod design;
mod figures;
pub mod gauge;
pub(crate) mod glass;
mod kit;
pub mod limiter;
pub(crate) mod live;
pub mod menu;
pub mod notice;
pub(crate) mod panel;
pub mod perf;
pub(crate) mod presents;
#[cfg(feature = "overlay-shot")]
pub mod shot;
pub(crate) mod signs;
pub(crate) mod upscaling;
pub use crate::presentation::display::{fullscreen, toggle_fullscreen};
pub use crate::host::menu_pointer;

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

static WHEEL: AtomicI32 = AtomicI32::new(0);

pub fn menu_visible() -> bool {
    SHOWN[Place::Middle as usize].load(Ordering::Acquire)
}

pub fn menu_wheel() -> i32 {
    let delta = WHEEL.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| Some(v % 120)).unwrap_or_default();
    delta / 120
}

pub(crate) fn wheel(delta: i32) -> bool {
    if !menu_visible() {
        return false;
    }
    WHEEL.fetch_add(delta, Ordering::Relaxed);
    true
}

pub fn panel_cycle(now: Option<bool>, first: bool, simple_close: bool) -> Option<bool> {
    match now {
        None => Some(first),
        Some(view) if view == first && (first || !simple_close) => Some(!first),
        Some(_) => None,
    }
}

static SIMPLE_OPACITY: AtomicU8 = AtomicU8::new(88);
static OPACITY: AtomicU8 = AtomicU8::new(88);
static BLENDING: AtomicBool = AtomicBool::new(true);

fn background_levels(percent: u8, simple_background: bool) -> (u8, u8) {
    let simple = if simple_background {
        percent.min(100)
    } else {
        0
    };
    (simple, percent.clamp(40, 100))
}

pub fn set_background(percent: u8, simple_background: bool) {
    let (simple, other) = background_levels(percent, simple_background);
    SIMPLE_OPACITY.store(simple, Ordering::Relaxed);
    OPACITY.store(other, Ordering::Relaxed);
}

pub fn blends() -> bool {
    BLENDING.load(Ordering::Relaxed)
}

static CORNER: AtomicUsize = AtomicUsize::new(0);

pub fn set_corner(corner: usize) {
    CORNER.store(corner.min(3), Ordering::Relaxed);
}

static SIMPLE_TOP_CENTER: AtomicBool = AtomicBool::new(false);

pub fn set_simple_top_center(enabled: bool) {
    SIMPLE_TOP_CENTER.store(enabled, Ordering::Relaxed);
}

static LARGE_RENDERED: AtomicBool = AtomicBool::new(false);

pub fn panel_stands_low() -> bool {
    let band = SIMPLE_TOP_CENTER.load(Ordering::Relaxed) && !perf::advanced();
    !band && panel::ui::Place::of(CORNER.load(Ordering::Relaxed)).low()
}

pub fn set_large_figure(rendered: bool) {
    LARGE_RENDERED.store(rendered, Ordering::Relaxed);
}

static BENCH_PLACE: AtomicUsize = AtomicUsize::new(0);

pub fn set_bench_place(place: usize) {
    BENCH_PLACE.store(place.min(5), Ordering::Relaxed);
}

static PANEL_SCALE: AtomicU8 = AtomicU8::new(100);

pub fn set_panel_scale(percent: u8) {
    PANEL_SCALE.store(percent.clamp(50, 200), Ordering::Relaxed);
}

fn panel_scale() -> f32 {
    f32::from(PANEL_SCALE.load(Ordering::Relaxed)) / 100.0
}

pub fn bench_runs() -> bool {
    bench::enabled()
}

fn panel_beside_menu() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = std::env::var("COROQ_PANEL_BESIDE_MENU").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(on, "overlay: the performance panel stands beside the settings menu or gives way to it (COROQ_PANEL_BESIDE_MENU, =0 the menu is drawn over it)");
        on
    });
    *ON
}

fn now() -> std::time::Instant {
    #[cfg(feature = "overlay-shot")]
    if let Some(at) = shot::clock() {
        return at;
    }
    std::time::Instant::now()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Middle = 0,
    Corner = 1,
    Curtain = 2,
    Sign = 3,
    Bench = 4,
}

const PLACES: [&str; 5] = ["menu", "panel", "curtain", "sign", "bench"];

static SHOWN: [AtomicBool; PLACES.len()] = [const { AtomicBool::new(false) }; PLACES.len()];
static ANY: AtomicBool = AtomicBool::new(false);
static CHANGING: Mutex<()> = Mutex::new(());

fn set_shown(place: Place, on: bool) {
    let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    SHOWN[place as usize].store(on, Ordering::Release);
    ANY.store(SHOWN.iter().any(|s| s.load(Ordering::Acquire)), Ordering::Release);
}

static SHEET: Mutex<Option<(u64, menu::Sheet)>> = Mutex::new(None);
static NUMBER: AtomicU64 = AtomicU64::new(0);

pub fn show_menu(sheet: menu::Sheet) {
    let number = NUMBER.fetch_add(1, Ordering::Relaxed) + 1;
    *SHEET.lock().unwrap_or_else(|e| e.into_inner()) = Some((number, sheet));
    set_shown(Place::Middle, true);
}

pub fn hide() {
    set_shown(Place::Middle, false);
}

pub(crate) fn show_corner() {
    set_shown(Place::Corner, true);
}

pub(crate) fn hide_corner() {
    set_shown(Place::Corner, false);
}

pub(crate) fn corner_shown() -> bool {
    SHOWN[Place::Corner as usize].load(Ordering::Acquire)
}

pub(crate) fn shown() -> bool {
    let any = ANY.load(Ordering::Acquire);
    if !any {
        glass::rest();
    }
    any
}

pub(crate) struct Kept {
    _buffers: Vec<Arc<panel::gpu::Buffer>>,
}

struct Cost {
    since: Option<std::time::Instant>,
    presents: u32,
    total_ns: u64,
    most_ns: u64,
    most_in: &'static str,
    places: u8,
}

impl Cost {
    const fn from(since: Option<std::time::Instant>) -> Cost {
        Cost { since, presents: 0, total_ns: 0, most_ns: 0, most_in: "none", places: 0 }
    }
}

static COST: Mutex<Cost> = Mutex::new(Cost::from(None));
const COST_EVERY: std::time::Duration = std::time::Duration::from_secs(10);

fn cost(ns: u64, longest_in: &'static str, places: u8) {
    let mut c = COST.lock().unwrap_or_else(|e| e.into_inner());
    let now = std::time::Instant::now();
    let since = *c.since.get_or_insert(now);
    c.presents += 1;
    c.total_ns += ns;
    if ns > c.most_ns {
        (c.most_ns, c.most_in) = (ns, longest_in);
    }
    c.places |= places;
    if now.duration_since(since) >= COST_EVERY {
        let shown: Vec<&str> = PLACES.iter().enumerate().filter(|(i, _)| c.places & (1 << i) != 0).map(|(_, n)| *n).collect();
        let ms = |ns: u64| ns as f64 / 1e6;
        let [made, made_ns, longest_ns] = panel::gpu::made_since();
        let [read, read_ns, slowest_ns] = panel::system::read_since();
        tracing::info!(
            presents = c.presents,
            shown = %shown.join("+"),
            "overlay: the layer's drawing took {:.1} us of the presenting thread a present on average, {:.1} us at most, over {:.0} s \
             (the longest mostly in: {}); memory made while drawing {made} times in {:.1} ms, the longest {:.1} ms; the panel's \
             figures read {read} times on their own thread in {:.1} ms, the longest {:.1} ms",
            c.total_ns as f64 / 1000.0 / f64::from(c.presents.max(1)),
            c.most_ns as f64 / 1000.0,
            now.duration_since(since).as_secs_f64(),
            c.most_in,
            ms(made_ns),
            ms(longest_ns),
            ms(read_ns),
            ms(slowest_ns)
        );
        *c = Cost::from(Some(now));
    }
}

pub(crate) fn record(
    host: &crate::host::Host,
    list: &windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList,
    back: &windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT,
    width: u32,
    height: u32,
) -> Option<Kept> {
    let began = std::time::Instant::now();
    let places = SHOWN.iter().enumerate().fold(0u8, |m, (i, s)| if s.load(Ordering::Acquire) { m | (1 << i) } else { m });
    crate::diag::card_time::split_engine_list_timing(list, "layer: the overlay");
    let mut laps = Laps { last: began, most: (std::time::Duration::ZERO, "none") };
    let kept = drawn(host, list, back, format, width, height, &mut laps);
    cost(began.elapsed().as_nanos() as u64, laps.most.1, places);
    kept
}

struct Laps {
    last: std::time::Instant,
    most: (std::time::Duration, &'static str),
}

impl Laps {
    fn end(&mut self, place: Place) {
        let now = std::time::Instant::now();
        let took = now.duration_since(self.last);
        if took > self.most.0 {
            self.most = (took, PLACES[place as usize]);
        }
        self.last = now;
    }
}

fn drawn(
    host: &crate::host::Host,
    list: &windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList,
    back: &windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT,
    width: u32,
    height: u32,
    laps: &mut Laps,
) -> Option<Kept> {
    let mut kept = Vec::new();
    if curtain::drawn() {
        kept.extend(curtain::record_curtain(host, list, back, format, [width, height]).unwrap_or_default());
        laps.end(Place::Curtain);
    }
    let beside = menu_visible() && panel_beside_menu();
    if corner_shown() && !beside {
        kept.extend(panel::record(host, list, back, format, [width, height], None).unwrap_or_default());
        laps.end(Place::Corner);
    }
    if SHOWN[Place::Bench as usize].load(Ordering::Acquire) {
        kept.extend(bench::record(host, list, back, format, [width, height]).unwrap_or_default());
        laps.end(Place::Bench);
    }
    if SHOWN[Place::Sign as usize].load(Ordering::Acquire) {
        kept.extend(signs::record(host, list, back, format, [width, height]).unwrap_or_default());
        laps.end(Place::Sign);
    }
    let mut stand = None;
    if menu_visible() {
        if let Some(drawn) = menu::record(host, list, back, format, [width, height]) {
            kept.extend(drawn.kept);
            stand = Some(drawn.stand);
        }
        laps.end(Place::Middle);
    }
    if corner_shown() && beside {
        kept.extend(panel::record(host, list, back, format, [width, height], stand.as_ref()).unwrap_or_default());
        laps.end(Place::Corner);
    }
    (!kept.is_empty()).then_some(Kept { _buffers: kept })
}
