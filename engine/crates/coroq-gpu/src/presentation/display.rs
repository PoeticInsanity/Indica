// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 F11 hook port (source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

mod selection;
pub use selection::{
    Output, Planned, offered, output_for, output_of, planned, size_chosen, stage_sizes, supported, wide_lines,
};

mod modes;
pub use modes::screen_sizes;

pub mod tearing;

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709, DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_COLOR_SPACE_TYPE, DXGI_FORMAT,
    DXGI_FORMAT_R16G16B16A16_FLOAT,
};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, HDC, HMONITOR,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Borderless,
    Windowed,
}

impl Mode {
    pub const fn word(self) -> &'static str {
        match self {
            Mode::Borderless => "borderless",
            Mode::Windowed => "windowed",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Aspect {
    #[default]
    Wide,
    Pillarbox,
    Stretch,
    Screen,
}

impl Aspect {
    pub const ALL: [Aspect; 4] = [Aspect::Wide, Aspect::Pillarbox, Aspect::Stretch, Aspect::Screen];

    pub const fn word(self) -> &'static str {
        match self {
            Aspect::Wide => "wide",
            Aspect::Pillarbox => "pillarbox",
            Aspect::Stretch => "stretch",
            Aspect::Screen => "screen",
        }
    }

    pub fn of_word(word: &str) -> Option<Aspect> {
        Aspect::ALL.into_iter().find(|a| a.word().eq_ignore_ascii_case(word.trim()))
    }

    pub fn index(self) -> usize {
        Aspect::ALL.iter().position(|a| *a == self).unwrap_or(0)
    }

    pub fn step(self, by: i32) -> Aspect {
        let n = Aspect::ALL.len() as i32;
        Aspect::ALL[(self.index() as i32 + by).rem_euclid(n) as usize]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Own,
    Screen,
    Tall,
    Wide21,
    Wide32,
}

impl Shape {
    pub const ALL: [Shape; 5] = [Shape::Own, Shape::Screen, Shape::Tall, Shape::Wide21, Shape::Wide32];

    pub const fn word(self) -> &'static str {
        match self {
            Shape::Own => "16:9",
            Shape::Screen => "screen",
            Shape::Tall => "16:10",
            Shape::Wide21 => "21:9",
            Shape::Wide32 => "32:9",
        }
    }

    pub fn of_word(word: &str) -> Option<Shape> {
        Shape::ALL.into_iter().find(|s| s.word().eq_ignore_ascii_case(word.trim()))
    }

    pub fn index(self) -> usize {
        Shape::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    pub const fn ratio(self) -> Option<[u32; 2]> {
        match self {
            Shape::Wide21 => Some([21, 9]),
            Shape::Wide32 => Some([32, 9]),
            Shape::Own | Shape::Screen | Shape::Tall => None,
        }
    }

    pub fn verified(self) -> bool {
        self.verified_on(crate::device::console::current() == crate::device::console::Console::SeriesS)
    }

    pub fn verified_on(self, series_s: bool) -> bool {
        VERIFIED_SHAPES.contains(&(series_s, self))
    }

    pub fn of_config(config: &Config) -> Shape {
        config.shape.unwrap_or(if config.aspect == Aspect::Screen { Shape::Screen } else { Shape::Own })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WideUi {
    #[default]
    Edges,
    Centred,
}

impl WideUi {
    pub const ALL: [WideUi; 2] = [WideUi::Edges, WideUi::Centred];

    pub const fn word(self) -> &'static str {
        match self {
            WideUi::Edges => "edges",
            WideUi::Centred => "centered",
        }
    }

    pub fn of_word(word: &str) -> Option<WideUi> {
        let word = word.trim();
        WideUi::ALL
            .into_iter()
            .find(|c| c.word().eq_ignore_ascii_case(word))
            .or_else(|| {
                (word.eq_ignore_ascii_case("centred") || word == "16:9").then_some(WideUi::Centred)
            })
    }

    pub fn index(self) -> usize {
        WideUi::ALL.iter().position(|c| *c == self).unwrap_or(0)
    }
}

pub fn wide_ui_from(var: Option<&str>, config: Option<WideUi>) -> WideUi {
    var.and_then(WideUi::of_word).or(config).unwrap_or_default()
}

pub fn on_another_card() -> Option<bool> {
    crate::host::adapter::screen::window_elsewhere()
}

pub fn wide_ui() -> WideUi {
    static CHOICE: OnceLock<WideUi> = OnceLock::new();
    *CHOICE.get_or_init(|| {
        wide_ui_from(
            std::env::var("COROQ_WIDE_UI").ok().as_deref(),
            config().wide_ui,
        )
    })
}

static NEXT_WIDE_UI: AtomicU8 = AtomicU8::new(0);

pub fn next_wide_ui() -> WideUi {
    match NEXT_WIDE_UI.load(Ordering::Relaxed) {
        0 => wide_ui(),
        n => WideUi::ALL
            .get(usize::from(n) - 1)
            .copied()
            .unwrap_or_default(),
    }
}

pub fn set_next_wide_ui(choice: WideUi) {
    NEXT_WIDE_UI.store(choice.index() as u8 + 1, Ordering::Relaxed);
}

static INTERFACE_CENTRED: AtomicBool = AtomicBool::new(false);

pub fn set_interface_centred() {
    INTERFACE_CENTRED.store(true, Ordering::Relaxed);
}

pub fn interface_centred() -> bool {
    INTERFACE_CENTRED.load(Ordering::Relaxed)
}

static INTERFACE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn set_interface_place(place: [u32; 4], picture: [u32; 4]) {
    let [px, py, pw, ph] = picture.map(|v| v as f32);
    let [x, y, w, h] = place.map(|v| v as f32);
    let shares = if place == picture || pw <= 0.0 || ph <= 0.0 {
        0
    } else {
        pack_shares([(x - px) / pw, (y - py) / ph, w / pw, h / ph])
    };
    INTERFACE.store(shares, Ordering::Relaxed);
}

fn within(outer: [f32; 4], inner: [f32; 4]) -> [f32; 4] {
    [
        outer[0] + outer[2] * inner[0],
        outer[1] + outer[3] * inner[1],
        outer[2] * inner[2],
        outer[3] * inner[3],
    ]
}

pub fn interface_in_window() -> [f32; 4] {
    let picture = picture_in_window();
    match unpack_shares(INTERFACE.load(Ordering::Relaxed)) {
        Some(inner) => within(picture, inner),
        None => picture,
    }
}

pub const VERIFIED_SHAPES: &[(bool, Shape)] = &[
    (false, Shape::Own),
    (false, Shape::Screen),
    (false, Shape::Tall),
    (false, Shape::Wide21),
    (false, Shape::Wide32),
    (true, Shape::Own),
    (true, Shape::Screen),
    (true, Shape::Tall),
    (true, Shape::Wide21),
    (true, Shape::Wide32),
];

pub const SHAPES_SERIES_S: &str = "COROQ_SHAPES_SERIES_S";

pub fn shapes_given() -> bool {
    shapes_given_on(crate::device::console::current(), std::env::var(SHAPES_SERIES_S).ok().as_deref())
}

fn shapes_given_on(console: crate::device::console::Console, series_s: Option<&str>) -> bool {
    console != crate::device::console::Console::SeriesS || series_s.map(str::trim) != Some("0")
}

#[cfg(test)]
mod shape_tests {
    use super::{Shape, shapes_given_on};
    use crate::device::console::Console::{SeriesS, SeriesX};

    #[test]
    fn both_consoles_give_every_shape() {
        for (console, series_s) in [(SeriesX, false), (SeriesS, true)] {
            assert!(Shape::ALL.into_iter().all(|shape| shape.verified_on(series_s)), "{console:?}");
            assert!(shapes_given_on(console, None) && shapes_given_on(console, Some("1")), "{console:?}");
        }
        assert!(!shapes_given_on(SeriesS, Some(" 0 ")));
        assert!(shapes_given_on(SeriesX, Some("0")));
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub tearing: Option<bool>,
    pub mode: Mode,
    pub monitor: Option<String>,
    pub monitor_id: Option<String>,
    pub size: Option<[u32; 2]>,
    pub refresh: Option<u32>,
    pub aspect: Aspect,
    pub shape: Option<Shape>,
    pub lines: Option<u32>,
    pub listed: Option<[u32; 2]>,
    pub wide_ui: Option<WideUi>,
    pub hdr: Option<super::hdr::Mode>,
    pub hdr_peak: Option<u32>,
    pub hdr_paper_white: Option<u32>,
    pub hdr_black: Option<u32>,
    pub hdr_look: Option<super::hdr::Look>,
    pub color_filter: Option<u32>,
}

mod identity;
mod native_x;

static LAUNCH_CHOICES: Mutex<Option<Config>> = Mutex::new(None);
static ASPECT: AtomicU8 = AtomicU8::new(0);
static OUTPUT_SIZE: AtomicU64 = AtomicU64::new(0);
static CHOSEN_SIZE: AtomicU64 = AtomicU64::new(0);

pub fn configure(config: Config) {
    let chosen = selection::explicit(&config).or_else(|| {
        native_x::scene(&config, Shape::of_config(&config), None)
    });
    CHOSEN_SIZE.store(chosen.map_or(0, pack), Ordering::Relaxed);
    tracing::info!(
        enabled = selection::enabled(),
        size = ?chosen,
        "display: COROQ_CHOSEN_SIZE"
    );
    let hdr = config.hdr.unwrap_or(super::hdr::DEFAULT_MODE);
    let hdr_peak = config.hdr_peak.unwrap_or(0);
    let hdr_paper_white = config.hdr_paper_white.unwrap_or(super::hdr::DEFAULT_PAPER);
    let hdr_black = config.hdr_black.unwrap_or(0);
    let hdr_look = config.hdr_look.unwrap_or_default();
    let color_filter = config.color_filter.unwrap_or(0);
    tracing::info!(
        mode = config.mode.word(),
        monitor = config.monitor.as_deref().unwrap_or("the primary"),
        model = config.monitor_id.as_deref().and_then(identity::model).unwrap_or("unknown"),
        size = ?config.size,
        refresh = ?config.refresh,
        tearing = config.tearing.unwrap_or(true),
        aspect = config.aspect.word(),
        hdr = hdr.word(),
        hdr_peak,
        hdr_paper_white,
        hdr_black,
        hdr_look = hdr_look.word(),
        color_filter,
        "display: the launcher's choices"
    );
    super::hdr::configure(hdr, hdr_peak);
    super::hdr::dolby::start();
    super::hdr::configure_tone(hdr_paper_white, hdr_black);
    super::hdr::set_look(hdr_look);
    super::color_filter::set(color_filter);
    tearing::set_next(config.tearing.unwrap_or(true));
    set_aspect(config.aspect);
    OUTPUT_SIZE.store(config.size.map_or(0, pack), Ordering::Relaxed);
    set_next(config.clone());
    *LAUNCH_CHOICES.lock().unwrap_or_else(|e| e.into_inner()) = Some(config);
}

static NEXT_CHOICES: Mutex<Option<Config>> = Mutex::new(None);

pub fn next() -> Config {
    NEXT_CHOICES.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

pub fn set_next(config: Config) {
    modes::read(identity::Asked::of(&config));
    *NEXT_CHOICES.lock().unwrap_or_else(|e| e.into_inner()) = Some(config);
}

pub fn at_start() -> Config {
    config()
}

pub fn shape() -> Shape {
    Shape::of_config(&config())
}

pub fn next_shape() -> Shape {
    let next = NEXT_CHOICES.lock().unwrap_or_else(|e| e.into_inner());
    next.as_ref().map(Shape::of_config).unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputSpace {
    Sdr,
    Hdr10,
    ScRgb,
}

impl OutputSpace {
    pub fn of(format: DXGI_FORMAT, set: Option<DXGI_COLOR_SPACE_TYPE>) -> OutputSpace {
        match set {
            Some(DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020) => OutputSpace::Hdr10,
            Some(DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709) => OutputSpace::ScRgb,
            Some(_) => OutputSpace::Sdr,
            None if format == DXGI_FORMAT_R16G16B16A16_FLOAT => OutputSpace::ScRgb,
            None => OutputSpace::Sdr,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            OutputSpace::Sdr => "SDR",
            OutputSpace::Hdr10 => "HDR10",
            OutputSpace::ScRgb => "scRGB",
        }
    }
}

static OUTPUT_SPACE: AtomicU8 = AtomicU8::new(0);

pub fn output_space() -> Option<OutputSpace> {
    match OUTPUT_SPACE.load(Ordering::Relaxed) {
        1 => Some(OutputSpace::Sdr),
        2 => Some(OutputSpace::Hdr10),
        3 => Some(OutputSpace::ScRgb),
        _ => None,
    }
}

pub(crate) fn set_output_space(space: OutputSpace) {
    let index = match space {
        OutputSpace::Sdr => 1,
        OutputSpace::Hdr10 => 2,
        OutputSpace::ScRgb => 3,
    };
    if OUTPUT_SPACE.swap(index, Ordering::Relaxed) != index {
        tracing::info!(space = space.word(), "swap chain: its colour space (what the screen is given)");
    }
}

fn config() -> Config {
    LAUNCH_CHOICES.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

pub fn set_aspect(aspect: Aspect) {
    ASPECT.store(aspect.index() as u8, Ordering::Relaxed);
}

pub fn aspect() -> Aspect {
    Aspect::ALL[usize::from(ASPECT.load(Ordering::Relaxed)) % Aspect::ALL.len()]
}

const SCREEN_LINES: u32 = 2160;
const SCREEN_WIDTH_MAX: u32 = 7680;

const TALL: [u32; 2] = [16, 10];
const TALL_STAGE: [u32; 2] = [3840, 2400];
const TALL_LINES_LEAST: u32 = 800;

pub const DEFAULT_LINES: u32 = 1440;
const DEFAULT_TALL_LINES: u32 = 1600;

pub const fn default_lines(screen_lines: Option<u32>) -> u32 {
    match screen_lines {
        Some(h) if h > 0 && h < 720 => 720,
        Some(h) if h > 0 && h < DEFAULT_LINES => h,
        _ => DEFAULT_LINES,
    }
}

pub const fn default_bounds(screen: [u32; 2]) -> [u32; 2] {
    [screen[0], if screen[1] > DEFAULT_LINES { DEFAULT_LINES } else { screen[1] }]
}

fn default_lines_from(value: Option<&str>) -> bool {
    !value.map(str::trim).is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("console"))
}

pub fn default_lines_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = default_lines_from(std::env::var("COROQ_DEFAULT_LINES").ok().as_deref());
        tracing::info!(
            on,
            "display: with no size and no lines chosen, the output takes the screen's lines, at most {DEFAULT_LINES} \
             (COROQ_DEFAULT_LINES=console: the console's own)"
        );
        on
    })
}

pub fn unchosen_lines(screen_lines: Option<u32>) -> Option<u32> {
    default_lines_on().then(|| default_lines(screen_lines))
}

pub fn unchosen_bounds(screen: [u32; 2]) -> [u32; 2] {
    if default_lines_on() { default_bounds(screen) } else { screen }
}

fn tall_from(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

fn tall_wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = tall_from(std::env::var("COROQ_SHAPE_TALL").ok().as_deref());
        tracing::info!(on, "display: a 16:10 screen is filled at its shape (COROQ_SHAPE_TALL=0: 16:9 with black bars)");
        on
    })
}

pub fn taller(size: [u32; 2]) -> bool {
    let [w, h] = size.map(u64::from);
    w > 0 && w * 9 < h * 16 && !shapes_match(size, [16, 9])
}

fn tall_stage(size: [u32; 2]) -> Option<[u32; 2]> {
    (shapes_match(size, TALL) && tall_wanted()).then_some(TALL_STAGE)
}

fn default_tall_lines(monitor: Option<[u32; 2]>) -> u32 {
    let shown = monitor.map(|[w, h]| h.min(w / TALL[0] * TALL[1])).filter(|&lines| lines > 0);
    shown.unwrap_or(DEFAULT_TALL_LINES).clamp(TALL_LINES_LEAST, DEFAULT_TALL_LINES)
}

pub fn screen_output_size(monitor: [u32; 2]) -> Option<[u32; 2]> {
    let [w, h] = monitor.map(u64::from);
    if w == 0 || h == 0 || shapes_match(monitor, [16, 9]) {
        return None;
    }
    if w * 9 < h * 16 {
        return tall_stage(monitor);
    }
    let lines = u64::from(SCREEN_LINES);
    let width = ((lines * w + 4 * h) / (8 * h) * 8).min(u64::from(SCREEN_WIDTH_MAX)) as u32;
    Some([width, SCREEN_LINES])
}

pub fn shape_output_size(ratio: [u32; 2]) -> [u32; 2] {
    let [w, h] = ratio.map(|v| u64::from(v.max(1)));
    let lines = u64::from(SCREEN_LINES);
    let width = ((lines * w + 4 * h) / (8 * h) * 8).min(u64::from(SCREEN_WIDTH_MAX)) as u32;
    [width, SCREEN_LINES]
}

const SNAP_TOLERANCE: f64 = 0.03;

pub fn imposed_output(ratio: [u32; 2], monitor: Option<[u32; 2]>, snap: bool) -> [u32; 2] {
    let near = monitor.filter(|&m| snap && shapes_within(m, ratio, SNAP_TOLERANCE));
    near.and_then(screen_output_size).unwrap_or_else(|| shape_output_size(ratio))
}

fn snap_wanted() -> bool {
    std::env::var_os("COROQ_SHAPE_SNAP").is_none_or(|v| v != "0")
}

fn parse_size(text: &str) -> Option<[u32; 2]> {
    let (w, h) = text.trim().split_once(['x', 'X'])?;
    let size = [w.trim().parse().ok()?, h.trim().parse().ok()?];
    (size[0] > 0 && size[1] > 0).then_some(size)
}

fn given_monitor() -> Option<[u32; 2]> {
    std::env::var("COROQ_SHAPE_MONITOR").ok().as_deref().and_then(parse_size)
}

fn monitor_of(config: &Config) -> Option<[u32; 2]> {
    if let Some(size) = given_monitor() {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::info!(monitor = ?size, "display: the output's shape is chosen as for this monitor (COROQ_SHAPE_MONITOR)");
        }
        return Some(size);
    }
    area_of(&pick_screen(&identity::Asked::of(config))?)
}

pub fn next_monitor() -> Option<[u32; 2]> {
    static SEEN: Mutex<Option<(Instant, identity::Asked, Option<[u32; 2]>)>> = Mutex::new(None);
    let config = next();
    let asked = identity::Asked::of(&config);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    match &*seen {
        Some((at, monitor, size)) if at.elapsed() < Duration::from_secs(1) && *monitor == asked => *size,
        _ => {
            let size = monitor_of(&config);
            *seen = Some((Instant::now(), asked, size));
            size
        }
    }
}

pub fn screen_wide() -> bool {
    next_monitor().and_then(screen_output_size).is_some_and(|stage| !taller(stage))
}

pub fn screen_output() -> Output {
    let shape = shape();
    let output = output_for(shape);
    tracing::info!(
        shape = shape.word(),
        output = ?output,
        snap = snap_wanted(),
        lines = ?config().lines,
        default_lines = default_lines_on(),
        "display: the title's mode and interface stage"
    );
    output
}

pub fn chosen_size() -> Option<[u32; 2]> {
    unpack(CHOSEN_SIZE.load(Ordering::Relaxed))
}

static TITLE_OUTPUT: AtomicU64 = AtomicU64::new(0);

pub fn set_title_output(size: [u32; 2]) {
    TITLE_OUTPUT.store(pack(size), Ordering::Relaxed);
    crate::submission::indirect::note_output(size);
}

pub fn title_output() -> Option<[u32; 2]> {
    unpack(TITLE_OUTPUT.load(Ordering::Relaxed))
}

fn wide_lines_on() -> bool {
    std::env::var_os("COROQ_WIDE_LINES").is_none_or(|v| v != "0")
}

fn lines_output(full: [u32; 2], lines: Option<u32>, on: bool) -> [u32; 2] {
    let lines = lines.filter(|&n| on && n > 0);
    let lines = if taller(full) {
        Some(lines.unwrap_or(SCREEN_LINES).clamp(TALL_LINES_LEAST, SCREEN_LINES))
    } else {
        lines.filter(|&n| n < full[1])
    };
    match lines {
        Some(n) => {
            let (w, h, n) = (u64::from(full[0]), u64::from(full[1]), u64::from(n));
            [((w * n + 4 * h) / (8 * h) * 8) as u32, n as u32]
        }
        None => full,
    }
}

static TITLE_STAGE: AtomicU64 = AtomicU64::new(0);

pub fn set_title_stage(size: [u32; 2]) {
    TITLE_STAGE.store(pack(size), Ordering::Relaxed);
}

pub fn title_stage() -> Option<[u32; 2]> {
    unpack(TITLE_STAGE.load(Ordering::Relaxed))
}

pub(crate) fn recorded() -> [u64; 3] {
    let [output, stage] = [&TITLE_OUTPUT, &TITLE_STAGE].map(|size| size.load(Ordering::Relaxed));
    [output, stage, interface_centred().into()]
}

pub(crate) fn stand([output, stage, centred]: [u64; 3]) {
    if let Some(size) = unpack(output) {
        set_title_output(size);
    }
    if let Some(size) = unpack(stage) {
        set_title_stage(size);
    }
    if centred != 0 {
        set_interface_centred();
    }
}

pub(crate) fn windowed_size() -> Option<[u32; 2]> {
    let config = config();
    (config.mode == Mode::Windowed).then_some(config.size).flatten()
}

static ON_SWITCH: OnceLock<fn(Mode)> = OnceLock::new();

pub fn on_switch(report: fn(Mode)) {
    let _ = ON_SWITCH.set(report);
}

static ON_F11: OnceLock<fn()> = OnceLock::new();

/// F11 turns DLSS 5 on and off; Alt+Enter keeps the window's mode.
pub fn on_f11(act: fn()) {
    let _ = ON_F11.set(act);
}

fn pack([width, height]: [u32; 2]) -> u64 {
    u64::from(width) << 32 | u64::from(height)
}

fn unpack(packed: u64) -> Option<[u32; 2]> {
    let size = [(packed >> 32) as u32, packed as u32];
    (size[0] != 0 && size[1] != 0).then_some(size)
}

const SHAPE_TOLERANCE: f64 = 0.01;

fn shapes_match(a: [u32; 2], b: [u32; 2]) -> bool {
    shapes_within(a, b, SHAPE_TOLERANCE)
}

fn shapes_within(a: [u32; 2], b: [u32; 2], tolerance: f64) -> bool {
    let (x, y) = (f64::from(a[0]) * f64::from(b[1]), f64::from(b[0]) * f64::from(a[1]));
    (x - y).abs() <= tolerance * y
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    pub(crate) buffers: [u32; 2],
    pub(crate) picture: [u32; 4],
}

impl Layout {
    pub(crate) fn whole(size: [u32; 2]) -> Layout {
        Layout { buffers: size, picture: [0, 0, size[0], size[1]] }
    }

    pub(crate) fn fills(&self) -> bool {
        self.picture == [0, 0, self.buffers[0], self.buffers[1]]
    }

    pub(crate) fn copies(&self, size: [u32; 2]) -> bool {
        self.fills() && self.buffers == size
    }

    pub(crate) fn bars(&self) -> ([RECT; 4], usize) {
        let [bw, bh] = self.buffers.map(|v| v as i32);
        let [x, y, w, h] = self.picture.map(|v| v as i32);
        let all = [
            RECT { left: 0, top: 0, right: bw, bottom: y },
            RECT { left: 0, top: y + h, right: bw, bottom: bh },
            RECT { left: 0, top: y, right: x, bottom: y + h },
            RECT { left: x + w, top: y, right: bw, bottom: y + h },
        ];
        let mut bars = [RECT::default(); 4];
        let mut n = 0;
        for r in all.into_iter().filter(|r| r.right > r.left && r.bottom > r.top) {
            bars[n] = r;
            n += 1;
        }
        (bars, n)
    }

    pub(crate) fn shares(&self) -> [f32; 4] {
        if self.fills() || self.buffers[0] == 0 || self.buffers[1] == 0 {
            return [0.0, 0.0, 1.0, 1.0];
        }
        let [bw, bh] = self.buffers.map(|v| v as f32);
        let [x, y, w, h] = self.picture.map(|v| v as f32);
        [x / bw, y / bh, w / bw, h / bh]
    }
}

static SHOWN: AtomicU64 = AtomicU64::new(0);

fn pack_shares(shares: [f32; 4]) -> u64 {
    shares.iter().fold(0, |packed, &s| packed << 16 | u64::from((s.clamp(0.0, 1.0) * 65535.0).round() as u16))
}

fn unpack_shares(packed: u64) -> Option<[f32; 4]> {
    (packed != 0).then(|| [48, 32, 16, 0].map(|at| f32::from((packed >> at) as u16) / 65535.0))
}

pub fn picture_in_window() -> [f32; 4] {
    unpack_shares(SHOWN.load(Ordering::Relaxed)).unwrap_or([0.0, 0.0, 1.0, 1.0])
}

fn fit(picture: [u32; 2], into: [u32; 2]) -> [u32; 4] {
    let scale = (f64::from(into[0]) / f64::from(picture[0])).min(f64::from(into[1]) / f64::from(picture[1]));
    let w = ((f64::from(picture[0]) * scale).round() as u32).clamp(1, into[0]);
    let h = ((f64::from(picture[1]) * scale).round() as u32).clamp(1, into[1]);
    [(into[0] - w) / 2, (into[1] - h) / 2, w, h]
}

fn fullscreen_buffers_fit() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let picture = |name: &str| std::env::var(name).is_ok_and(|v| v.trim().eq_ignore_ascii_case("picture"));
        let on = !picture("COROQ_FULLSCREEN_BUFFERS") && !picture("COROQ_SWAP_CHAIN_SIZE");
        tracing::info!(
            on,
            "display: a window gets buffers no larger than itself, the picture scaled down by the layer \
             (COROQ_FULLSCREEN_BUFFERS=picture or COROQ_SWAP_CHAIN_SIZE=picture: buffers of the picture's size, \
             scaled by the system)"
        );
        on
    })
}

pub(crate) fn layout(picture: [u32; 2]) -> Layout {
    let placed = place(picture);
    SHOWN.store(pack_shares(placed.shares()), Ordering::Relaxed);
    say_shown(picture, &placed);
    placed
}

const SIZES_SAID: u32 = 32;

fn shown_at(placed: &Layout, window: Option<[u32; 2]>) -> [u32; 2] {
    let [_, _, width, height] = placed.shares();
    let [across, down] = window.unwrap_or(placed.buffers);
    [(width * across as f32).round() as u32, (height * down as f32).round() as u32]
}

fn say_shown(picture: [u32; 2], placed: &Layout) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    static SAID: AtomicU32 = AtomicU32::new(0);
    let window = window_size();
    let shown = shown_at(placed, window);
    if LAST.swap(pack(shown), Ordering::Relaxed) == pack(shown) || SAID.fetch_add(1, Ordering::Relaxed) >= SIZES_SAID {
        return;
    }
    tracing::info!(
        ?shown,
        ?picture,
        ?window,
        "display: the size the picture is seen at in the window, whatever size it is calculated at (its first {SIZES_SAID} \
         changes are said)"
    );
}

fn place(picture: [u32; 2]) -> Layout {
    let whole = Layout::whole(picture);
    let Some(client) = client() else { return whole };
    if picture[0] == 0 || picture[1] == 0 {
        return whole;
    }
    if let Some(size) = chosen_size() {
        return selection::place(picture, size, client, aspect(), fullscreen_buffers_fit());
    }
    if shapes_match(picture, client) {
        return fit_on_screen(picture, client, fullscreen_buffers_fit());
    }
    let aspect = match aspect() {
        Aspect::Wide => {
            static WIDE_LOGGED: AtomicBool = AtomicBool::new(false);
            if !WIDE_LOGGED.swap(true, Ordering::Relaxed) {
                tracing::info!(
                    picture = ?picture,
                    window = ?client,
                    "display: \"wide\" asked, but the title renders only its own 16:9 sizes (a fixed list); the \
                     picture is centred with black bars, as \"pillarbox\" (said once)"
                );
            }
            Aspect::Pillarbox
        }
        Aspect::Screen => {
            static SCREEN_LOGGED: AtomicBool = AtomicBool::new(false);
            if !SCREEN_LOGGED.swap(true, Ordering::Relaxed) {
                tracing::info!(
                    picture = ?picture,
                    window = ?client,
                    given = ?title_output(),
                    "display: \"screen\" asked, but the picture has another shape than the window (the title's \
                     output is chosen at the start, on a 16:10 or a wider screen); the picture is centred with \
                     black bars, as \"pillarbox\" (said once)"
                );
            }
            Aspect::Pillarbox
        }
        other => other,
    };
    let output = unpack(OUTPUT_SIZE.load(Ordering::Relaxed)).filter(|_| fullscreen()).filter(|&size| {
        let fits = shapes_match(size, client);
        static SHAPE_MISMATCH_LOGGED: AtomicBool = AtomicBool::new(false);
        if !fits && !SHAPE_MISMATCH_LOGGED.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                output = ?size,
                window = ?client,
                "display: the output size has another shape than the screen; the screen's own size is used (said once)"
            );
        }
        fits
    });
    let buffers = output.filter(|&o| !fullscreen_buffers_fit() || !larger(o, client)).unwrap_or(client);
    let placed = match aspect {
        Aspect::Stretch => [0, 0, buffers[0], buffers[1]],
        _ => fit(picture, buffers),
    };
    Layout { buffers, picture: placed }
}

fn larger(a: [u32; 2], b: [u32; 2]) -> bool {
    a[0] > b[0] || a[1] > b[1]
}

fn fit_on_screen(picture: [u32; 2], client: [u32; 2], fitted: bool) -> Layout {
    if fitted && larger(picture, client) {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::info!(
                picture = ?picture,
                window = ?client,
                "display: the picture is larger than its window: drawn scaled into buffers of the window's size \
                 (said once)"
            );
        }
        return Layout::whole(client);
    }
    Layout::whole(picture)
}

static CLIENT: AtomicU64 = AtomicU64::new(0);
static STALE: AtomicBool = AtomicBool::new(true);

pub(crate) fn window_changed() {
    STALE.store(true, Ordering::Release);
}

#[cfg(test)]
pub(crate) fn window_is_for_test(size: [u32; 2]) {
    CLIENT.store(pack(size), Ordering::Release);
}

pub fn window_size() -> Option<[u32; 2]> {
    unpack(CLIENT.load(Ordering::Acquire))
}

fn client() -> Option<[u32; 2]> {
    if STALE.swap(false, Ordering::AcqRel)
        && let Some(size) = crate::host::shown_window().and_then(client_of)
    {
        CLIENT.store(pack(size), Ordering::Release);
    }
    unpack(CLIENT.load(Ordering::Acquire))
}

fn client_of(hwnd: HWND) -> Option<[u32; 2]> {
    let mut r = RECT::default();
    let got = unsafe {
        let was = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let got = GetClientRect(hwnd, &mut r);
        if !was.0.is_null() {
            SetThreadDpiAwarenessContext(was);
        }
        got
    };
    got.ok()?;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    (w > 0 && h > 0).then_some([w as u32, h as u32])
}

struct Screen {
    handle: HMONITOR,
    name: String,
    area: RECT,
    work: RECT,
    primary: bool,
}

fn screens() -> Vec<Screen> {
    extern "system" fn collect_monitor(monitor: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> windows::core::BOOL {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        unsafe {
            if GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()).as_bool() {
                let end = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
                (*(found.0 as *mut Vec<Screen>)).push(Screen {
                    handle: monitor,
                    name: String::from_utf16_lossy(&info.szDevice[..end]),
                    area: info.monitorInfo.rcMonitor,
                    work: info.monitorInfo.rcWork,
                    primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                });
            }
        }
        true.into()
    }
    let mut found: Vec<Screen> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(collect_monitor), LPARAM(&raw mut found as isize)) };
    found
}

pub fn screen_size() -> Option<[u32; 2]> {
    area_of(&chosen_screen()?)
}

fn area_of(screen: &Screen) -> Option<[u32; 2]> {
    let (w, h) = (screen.area.right - screen.area.left, screen.area.bottom - screen.area.top);
    (w > 0 && h > 0).then_some([w as u32, h as u32])
}

fn chosen_screen() -> Option<Screen> {
    pick_screen(&identity::Asked::of(&config()))
}

fn pick_screen(asked: &identity::Asked) -> Option<Screen> {
    let mut screens = screens();
    let known: Vec<identity::Known> = screens.iter().map(|s| asked.known(&s.name, s.primary)).collect();
    let found = asked.find(&known);
    asked.say(&known, found);
    if screens.is_empty() {
        return None;
    }
    let at = found.or_else(|| screens.iter().position(|s| s.primary)).unwrap_or(0);
    Some(screens.swap_remove(at))
}

pub(crate) fn asked_screen(config: &Config) -> Option<(HMONITOR, [i32; 4])> {
    let Screen { handle, area, .. } = pick_screen(&identity::Asked::of(config))?;
    Some((handle, [area.left, area.top, area.right - area.left, area.bottom - area.top]))
}

pub(crate) fn model_of(number: &str) -> Option<String> {
    identity::model(&identity::interface(number)).map(str::to_owned)
}

pub(crate) fn home_name() -> Option<String> {
    chosen_screen().map(|s| s.name)
}

fn monitor_dpi(monitor: HMONITOR) -> Option<u32> {
    let (mut x, mut y) = (0u32, 0u32);
    unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) }.ok()?;
    (y > 0).then_some(y)
}

fn refresh_of(name: &str) -> Option<u32> {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    let got = unsafe { EnumDisplaySettingsW(PCWSTR(wide.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode) };
    (got.as_bool() && mode.dmDisplayFrequency > 1).then_some(mode.dmDisplayFrequency)
}

pub(crate) fn home() -> Option<(RECT, u32)> {
    let screen = chosen_screen()?;
    let dpi = monitor_dpi(screen.handle).unwrap_or(96);
    static MONITOR_LOGGED: AtomicBool = AtomicBool::new(false);
    if !MONITOR_LOGGED.swap(true, Ordering::Relaxed) {
        let config = config();
        let native = [(screen.area.right - screen.area.left) as u32, (screen.area.bottom - screen.area.top) as u32];
        let refresh = refresh_of(&screen.name);
        tracing::info!(
            monitor = %screen.name,
            width = native[0],
            height = native[1],
            refresh = ?refresh,
            dpi,
            primary = screen.primary,
            mode = config.mode.word(),
            "display: the monitor the window opens on"
        );
        if let (Some(asked), Some(hz)) = (config.refresh, refresh)
            && asked != hz
        {
            tracing::warn!(
                asked,
                monitor = hz,
                "display: the monitor runs at another refresh rate than asked; a borderless window keeps the \
                 desktop's mode (Windows' display settings change it)"
            );
        }
        if config.mode == Mode::Borderless
            && let Some(size) = config.size
            && size != native
        {
            tracing::info!(
                output = ?size,
                monitor = ?native,
                "display: the chosen output differs from the monitor, which keeps its desktop mode"
            );
        }
    }
    Some((screen.work, dpi))
}

struct SavedFrame {
    hwnd: usize,
    style: isize,
    ex_style: isize,
    placement: WINDOWPLACEMENT,
}

unsafe impl Send for SavedFrame {}

static SAVED_FRAME: Mutex<Option<SavedFrame>> = Mutex::new(None);

pub fn fullscreen() -> bool {
    SAVED_FRAME.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

fn borderless(hwnd: HWND) -> bool {
    SAVED_FRAME.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|w| w.hwnd == hwnd.0 as usize)
}

pub fn toggle_fullscreen() -> std::io::Result<()> {
    let Some(hwnd) = crate::host::shown_window() else {
        return Err(std::io::Error::other("No output window"));
    };
    unsafe { PostMessageW(Some(hwnd), WM_SYSKEYDOWN, WPARAM(0x0d), LPARAM(1 << 29)) }.map_err(std::io::Error::other)
}

pub(crate) fn adopt(hwnd: HWND) {
    if config().mode == Mode::Borderless && !fullscreen() {
        go_borderless(hwnd);
    }
}

fn refit_message() -> u32 {
    static MESSAGE: AtomicU32 = AtomicU32::new(0);
    let known = MESSAGE.load(Ordering::Relaxed);
    if known != 0 {
        return known;
    }
    let message = unsafe { RegisterWindowMessageW(w!("coroq.display.refit")) };
    MESSAGE.store(message, Ordering::Relaxed);
    message
}

static REFIT_POSTED: AtomicBool = AtomicBool::new(false);
static REFIT_TO: Mutex<Option<RECT>> = Mutex::new(None);

fn post_refit(hwnd: HWND) {
    let message = refit_message();
    if message != 0 && !REFIT_POSTED.swap(true, Ordering::AcqRel) {
        if unsafe { PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(0)) }.is_err() {
            REFIT_POSTED.store(false, Ordering::Release);
        }
    }
}

fn monitor_rect(hwnd: HWND) -> Option<RECT> {
    let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut monitor) }
        .as_bool()
        .then_some(monitor.rcMonitor)
}

fn off_its_monitor(hwnd: HWND) -> bool {
    let mut r = RECT::default();
    let placed = unsafe { !IsIconic(hwnd).as_bool() && GetWindowRect(hwnd, &mut r).is_ok() };
    placed && monitor_rect(hwnd).is_some_and(|m| m != r)
}

fn refit(hwnd: HWND) {
    REFIT_POSTED.store(false, Ordering::Release);
    if !fullscreen() || !off_its_monitor(hwnd) {
        return;
    }
    let Some(m) = monitor_rect(hwnd) else { return };
    if REFIT_TO.lock().unwrap_or_else(|e| e.into_inner()).replace(m) == Some(m) {
        tracing::warn!("display: the borderless window does not take its monitor's size; it stays as it is");
        return;
    }
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            None,
            m.left,
            m.top,
            m.right - m.left,
            m.bottom - m.top,
            SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
        )
    };
    tracing::info!(
        left = m.left,
        top = m.top,
        width = m.right - m.left,
        height = m.bottom - m.top,
        "display: the borderless window covers its monitor again"
    );
}

fn picture_window(hwnd: HWND) -> bool {
    crate::host::shown_window() == Some(hwnd) || crate::presentation::window::game() == Some(hwnd)
}

fn handle_size_message(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
    if message == refit_message() && message != 0 {
        refit(hwnd);
        return true;
    }
    if !matches!(message, WM_SIZE | WM_WINDOWPOSCHANGED | WM_EXITSIZEMOVE | WM_DISPLAYCHANGE | WM_DPICHANGED)
        || !picture_window(hwnd)
    {
        return false;
    }
    STALE.store(true, Ordering::Release);
    match message {
        WM_DISPLAYCHANGE if fullscreen() => post_refit(hwnd),
        WM_WINDOWPOSCHANGED if fullscreen() => {
            if off_its_monitor(hwnd) {
                post_refit(hwnd);
            } else {
                *REFIT_TO.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        }
        WM_WINDOWPOSCHANGED if crate::presentation::window::game() == Some(hwnd) => {
            crate::presentation::window::place::moved(hwnd);
        }
        WM_DPICHANGED => {
            if fullscreen() {
                post_refit(hwnd);
            } else if lparam.0 != 0 {
                let r = unsafe { *(lparam.0 as *const RECT) };
                let _ = unsafe {
                    SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE)
                };
            }
            tracing::debug!(dpi = wparam.0 & 0xffff, "display: the window's monitor has another scale");
            return true;
        }
        _ => {}
    }
    false
}

pub fn alt_enter(hwnd: *mut std::ffi::c_void, message: u32, wparam: usize, lparam: isize) -> bool {
    let window = HWND(hwnd);
    let shown = crate::host::shown_window() == Some(window);
    if shown {
        crate::host::exclusive_window_event(message);
        if message == WM_ACTIVATE {
            let active = (wparam & 0xFFFF) as u32 != WA_INACTIVE;
            crate::presentation::framegen::streamline::on_focus_changed(active);
            crate::submission::frame::set_focused(active);
        }
    }
    if message == WM_MOUSEWHEEL && shown {
        return crate::overlay::wheel((wparam >> 16) as i16 as i32);
    }
    if handle_size_message(window, message, WPARAM(wparam), LPARAM(lparam)) {
        return true;
    }
    const ALT: isize = 1 << 29;
    const AUTO_REPEAT: isize = 1 << 30;
    const VK_RETURN: usize = 0x0D;
    const VK_F11: usize = 0x7A;
    let key = match message {
        WM_SYSKEYDOWN => wparam == VK_RETURN && lparam & ALT != 0,
        WM_SYSCHAR => wparam == usize::from(b'\r') && lparam & ALT != 0,
        WM_KEYDOWN => wparam == VK_F11,
        _ => false,
    };
    if !key || !shown {
        return false;
    }
    if message == WM_KEYDOWN
        && let Some(act) = ON_F11.get()
    {
        if lparam & AUTO_REPEAT == 0 {
            crate::overlay::advisor::dismiss_alert();
            act();
        }
        return true;
    }
    if message == WM_KEYDOWN && lparam & AUTO_REPEAT == 0 && crate::overlay::advisor::hotkey() {
        return true;
    }
    if matches!(message, WM_SYSKEYDOWN | WM_KEYDOWN) && lparam & AUTO_REPEAT == 0 {
        tracing::info!(
            key = if message == WM_KEYDOWN { "F11" } else { "Alt+Enter" },
            lparam = format_args!("{lparam:#x}"),
            "display: the mode switch asked"
        );
        toggle_mode(window);
    }
    true
}

fn toggle_mode(hwnd: HWND) {
    let mode = if borderless(hwnd) {
        go_windowed(hwnd);
        Mode::Windowed
    } else {
        go_borderless(hwnd);
        Mode::Borderless
    };
    if borderless(hwnd) == (mode == Mode::Borderless)
        && let Some(report) = ON_SWITCH.get()
    {
        report(mode);
    }
}

fn go_windowed(hwnd: HWND) {
    let was = SAVED_FRAME.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some(was) = was.filter(|w| w.hwnd == hwnd.0 as usize) else { return };
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_STYLE, was.style);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, was.ex_style);
        let _ = SetWindowPlacement(hwnd, &was.placement);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
        );
    }
    crate::presentation::window::reframe(hwnd);
    tracing::info!("display: the window is framed again, as it was");
}

fn go_borderless(hwnd: HWND) {
    let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    let placed = unsafe { GetWindowPlacement(hwnd, &mut placement) }.is_ok();
    let Some(m) = monitor_rect(hwnd).filter(|_| placed) else {
        tracing::warn!("display: the window's place or its monitor is not known; the window stays as it is");
        return;
    };
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let frame = WS_OVERLAPPEDWINDOW.0 as isize;
        let edges = (WS_EX_DLGMODALFRAME | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_STATICEDGE).0 as isize;
        SetWindowLongPtrW(hwnd, GWL_STYLE, style & !frame);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style & !edges);
        let (front, order) = if IsWindowVisible(hwnd).as_bool() {
            (Some(HWND_TOP), SWP_NOOWNERZORDER)
        } else {
            (None, SWP_NOZORDER | SWP_NOACTIVATE)
        };
        let _ = SetWindowPos(hwnd, front, m.left, m.top, m.right - m.left, m.bottom - m.top, order | SWP_FRAMECHANGED);
        *SAVED_FRAME.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(SavedFrame { hwnd: hwnd.0 as usize, style, ex_style, placement });
        *REFIT_TO.lock().unwrap_or_else(|e| e.into_inner()) = None;
        crate::presentation::window::reframe(hwnd);
        tracing::info!(
            left = m.left,
            top = m.top,
            width = m.right - m.left,
            height = m.bottom - m.top,
            "display: the window covers its monitor, without a frame"
        );
    }
}
