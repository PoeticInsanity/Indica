// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod adapter;
pub mod badge;
pub mod advisor;
pub(crate) mod bench;
pub(crate) mod curtain;
pub use curtain::{opaque as hides_the_world, prep_override, set_prep_fullscreen};
pub(crate) mod design;
mod figures;
pub mod gauge;
pub(crate) mod glass;
mod kit;
pub(crate) mod latency;
pub mod limiter;
pub(crate) mod live;
mod memory;
pub mod menu;
pub mod notice;
pub(crate) mod panel;
pub use panel::extra::{ExtraImage, Named, set_extra_image};
pub mod perf;
pub(crate) mod presents;
#[cfg(feature = "overlay-shot")]
pub mod shot;
pub(crate) mod signs;
pub(crate) mod upscaling;
pub use crate::presentation::display::{fullscreen, toggle_fullscreen};
pub use crate::host::menu_pointer;

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

static WHEEL: AtomicI32 = AtomicI32::new(0);

pub fn menu_visible() -> bool {
    SHOWN[Place::Middle as usize].load(Ordering::Acquire)
}

pub fn screen_up() -> bool {
    menu_visible() || curtain::covers() || crate::presentation::splash::showing()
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

static SIMPLE_RATE: AtomicBool = AtomicBool::new(false);

pub fn set_simple_rate(alone: bool) {
    SIMPLE_RATE.store(alone, Ordering::Relaxed);
}

fn rate_alone() -> bool {
    !bench_runs() && SIMPLE_RATE.load(Ordering::Relaxed)
}

static LARGE_RENDERED: AtomicBool = AtomicBool::new(false);

pub fn panel_stands_low() -> bool {
    let band = SIMPLE_TOP_CENTER.load(Ordering::Relaxed) && !perf::advanced();
    !band && panel::ui::Place::of(CORNER.load(Ordering::Relaxed)).low()
}

pub fn set_large_figure(rendered: bool) {
    LARGE_RENDERED.store(rendered, Ordering::Relaxed);
}

static FLOW_SHOWN: AtomicBool = AtomicBool::new(false);

pub fn set_flow_shown(shown: bool) {
    if FLOW_SHOWN.swap(shown, Ordering::Relaxed) != shown {
        bench::lay_again();
    }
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

fn panel_small_beside_menu() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = std::env::var("COROQ_PANEL_SMALL_BESIDE_MENU").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(on, "overlay: a performance panel without room beside the settings menu stands there in its simple view (COROQ_PANEL_SMALL_BESIDE_MENU, =0 it gives way)");
        on
    });
    *ON
}

fn now() -> Instant {
    #[cfg(feature = "overlay-shot")]
    if let Some(at) = shot::clock() {
        return at;
    }
    Instant::now()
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

#[cfg(test)]
pub(crate) fn opens_the_menu_undrawn() {
    *SHEET.lock().unwrap_or_else(|e| e.into_inner()) = None;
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

fn panel_tells() -> bool {
    corner_shown() && tells_more_than_the_rate(perf::advanced(), rate_alone())
}

fn tells_more_than_the_rate(advanced: bool, rate_alone: bool) -> bool {
    advanced || !rate_alone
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

pub(crate) fn sent(kept: Kept) {
    let kept = bench::drain::boxed(bench::drain::Work::Panel, kept);
    if memory::ring() { crate::host::retire_sent(kept) } else { crate::host::retire(kept) }
}

const REST: &str = "the rest";

#[derive(Clone, Copy)]
struct Steps {
    since: Option<Instant>,
    now: &'static str,
    longest: (Duration, &'static str),
}

impl Steps {
    const NONE: Steps = Steps { since: None, now: REST, longest: (Duration::ZERO, REST) };

    fn turn(mut self, now: Instant, to: &'static str) -> Steps {
        let took = self.since.map_or(Duration::ZERO, |since| now.duration_since(since));
        if took > self.longest.0 {
            self.longest = (took, self.now);
        }
        (self.since, self.now) = (Some(now), to);
        self
    }
}

thread_local! {
    static STEPS: Cell<Steps> = const { Cell::new(Steps::NONE) };
}

struct Step(&'static str);

fn step(name: &'static str) -> Step {
    let steps = STEPS.get();
    STEPS.set(steps.turn(Instant::now(), name));
    Step(steps.now)
}

impl Drop for Step {
    fn drop(&mut self) {
        STEPS.set(STEPS.get().turn(Instant::now(), self.0));
    }
}

struct Cost {
    since: Option<Instant>,
    said: Option<Instant>,
    presents: u32,
    total_ns: u64,
    most_ns: u64,
    laps: Laps,
    places: u8,
}

impl Cost {
    const fn from(since: Option<Instant>, said: Option<Instant>) -> Cost {
        Cost { since, said, presents: 0, total_ns: 0, most_ns: 0, laps: Laps::NONE, places: 0 }
    }
}

static COST: Mutex<Cost> = Mutex::new(Cost::from(None, None));
const COST_EVERY: Duration = Duration::from_secs(10);
const HELD_FROM: u64 = 20_000_000;
const HELD_SAID_EVERY: Duration = Duration::from_secs(1);

fn cost(ns: u64, laps: Laps, places: u8) {
    let mut c = COST.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let since = *c.since.get_or_insert(now);
    let ms = |ns: u64| ns as f64 / 1e6;
    c.presents += 1;
    c.total_ns += ns;
    if ns > c.most_ns {
        (c.most_ns, c.laps) = (ns, laps);
    }
    c.places |= places;
    if ns >= HELD_FROM && c.said.is_none_or(|said| now.duration_since(said) >= HELD_SAID_EVERY) {
        c.said = Some(now);
        tracing::info!(
            "overlay: a drawing held the presenting thread {:.1} ms, {:.1} ms of it in one go in: {}, {} (said from {:.0} ms on, \
             once a second at most)",
            ms(ns),
            laps.step.0.as_secs_f64() * 1e3,
            laps.step.1,
            laps.step.2,
            ms(HELD_FROM)
        );
    }
    if now.duration_since(since) >= COST_EVERY {
        let shown: Vec<&str> = PLACES.iter().enumerate().filter(|(i, _)| c.places & (1 << i) != 0).map(|(_, n)| *n).collect();
        let [made, made_ns, longest_ns] = panel::gpu::made_since();
        let [back, back_ns, slowest_back_ns] = memory::back_since();
        let [sets, set_bytes] = glass::held();
        let [read, read_ns, slowest_ns] = panel::system::read_since();
        tracing::info!(
            presents = c.presents,
            shown = %shown.join("+"),
            "overlay: the layer's drawing took {:.1} us of the presenting thread a present on average, {:.1} us at most, over {:.0} s \
             (the longest mostly in: {}; its longest step: {}, {}, {:.1} us); memory made while drawing {made} times in {:.1} ms, the \
             longest {:.1} ms, and given back {back} times in {:.1} ms, the longest {:.1} ms; the glass holds {sets} pictures' \
             memory, {:.1} MB of the card; the panel's figures read {read} times on their own thread in {:.1} ms, the longest {:.1} ms",
            c.total_ns as f64 / 1000.0 / f64::from(c.presents.max(1)),
            c.most_ns as f64 / 1000.0,
            now.duration_since(since).as_secs_f64(),
            c.laps.most.1,
            c.laps.step.1,
            c.laps.step.2,
            c.laps.step.0.as_secs_f64() * 1e6,
            ms(made_ns),
            ms(longest_ns),
            ms(back_ns),
            ms(slowest_back_ns),
            set_bytes as f64 / f64::from(1 << 20),
            ms(read_ns),
            ms(slowest_ns)
        );
        *c = Cost::from(Some(now), c.said);
    }
}

pub(crate) fn record(
    host: &crate::host::Host,
    list: &windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList,
    back: &windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT,
    width: u32,
    height: u32,
    own_queue: bool,
) -> Option<Kept> {
    let began = Instant::now();
    let places = SHOWN.iter().enumerate().fold(0u8, |m, (i, s)| if s.load(Ordering::Acquire) { m | (1 << i) } else { m });
    STEPS.set(Steps { since: Some(began), ..Steps::NONE });
    let timed = step("the card's clock");
    crate::diag::card_time::split_engine_list_timing(list, "layer: the overlay");
    drop(timed);
    glass::drawn_on(own_queue);
    let mut laps = Laps { last: Some(began), ..Laps::NONE };
    let kept = drawn(host, list, back, format, width, height, &mut laps);
    cost(began.elapsed().as_nanos() as u64, laps, places);
    kept
}

#[derive(Clone, Copy)]
struct Laps {
    last: Option<Instant>,
    most: (Duration, &'static str),
    step: (Duration, &'static str, &'static str),
}

impl Laps {
    const NONE: Laps = Laps { last: None, most: (Duration::ZERO, "none"), step: (Duration::ZERO, "none", REST) };

    fn end(&mut self, place: Place) {
        let now = Instant::now();
        let place = PLACES[place as usize];
        let took = self.last.map_or(Duration::ZERO, |last| now.duration_since(last));
        if took > self.most.0 {
            self.most = (took, place);
        }
        self.last = Some(now);
        let steps = STEPS.get().turn(now, REST);
        if steps.longest.0 > self.step.0 {
            self.step = (steps.longest.0, place, steps.longest.1);
        }
        STEPS.set(Steps { since: Some(now), ..Steps::NONE });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longest_step_of_a_drawing_is_the_one_named() {
        let glass = step("the memory of its glass");
        let back = step("memory given back");
        assert_eq!(STEPS.get().now, "memory given back");
        drop(back);
        assert_eq!(STEPS.get().now, "the memory of its glass");
        drop(glass);
        assert_eq!(STEPS.get().now, REST);
        let began = Instant::now();
        let (glass, back) = ("the memory of its glass", "memory given back");
        let turns = [(2, "its layout"), (5, REST), (6, glass), (7, back), (460, glass), (461, REST)];
        let steps = turns.into_iter().fold(Steps { since: Some(began), ..Steps::NONE }, |steps, (ms, to)| {
            steps.turn(began + Duration::from_millis(ms), to)
        });
        assert_eq!(steps.longest, (Duration::from_millis(453), back));
    }
}
