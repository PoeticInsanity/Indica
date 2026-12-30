// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod ahead;
pub(crate) use ahead::{making, passes, unclaimed, used as makes_ahead};
mod history;
mod spare;
pub mod start;
pub(super) mod lighting;
pub(super) mod mask;
mod road_moire;
mod sanitize;
pub(super) use sanitize::{
    Fit, float_view, fsr_enabled as fsr_sanitize, fsr_fit, record_inputs as sanitize_inputs, xess_enabled as xess_sanitize,
};

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

use crate::device::console::Console;
use crate::device::object::This;
use crate::host::middle::{Because, not_made};
use crate::presentation::asked_again::{self, Rest};
use crate::presentation::framegen::offer::{self, Tier};
use crate::presentation::upscale::refusal;
pub use crate::presentation::upscale::reset::quick as quick_reset;

pub mod title_sizes;
pub mod chain;
mod inputs;
mod series_s;
pub mod steps;
#[cfg(test)]
mod meanwhile_tests;
#[cfg(test)]
mod refused_tests;

pub fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let native = unhooked_native(
            LAUNCHER_PRESET.get().is_some(),
            ASKED_UPSCALER.load(Relaxed),
            crate::presentation::framegen::dlssfg::requested(),
            series_s::stands_in(),
        );
        NATIVE_AT_START.store(native, Relaxed);
        let off = std::env::var("COROQ_UPSCALER").is_ok_and(|v| v.trim().eq_ignore_ascii_case("off"));
        !native && (!off || series_s::stands_in())
    })
}

fn unhooked_native(launcher: bool, asked: u32, frame_generation: bool, stands_in: bool) -> bool {
    launcher && asked == OWN && !frame_generation && !stands_in
}

static NATIVE_AT_START: AtomicBool = AtomicBool::new(false);

pub fn native_at_start() -> bool {
    NATIVE_AT_START.load(Relaxed)
}

pub const OWN: u32 = 0;
pub const DLSS: u32 = 1;
pub const FSR: u32 = 2;
pub const XESS: u32 = 3;
const DEFAULT: u32 = u32::MAX;
const NIS: u32 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SeriesSFallback {
    Temporal,
    Spatial,
    Taau,
    Console,
}

pub fn series_s_fallback() -> SeriesSFallback {
    static FALLBACK: OnceLock<SeriesSFallback> = OnceLock::new();
    *FALLBACK.get_or_init(|| {
        let asked = std::env::var("COROQ_S_FALLBACK").ok();
        series_s::fallback_named(asked.as_deref()).unwrap_or_else(|| {
            tracing::warn!(
                "upscaler: COROQ_S_FALLBACK={} is none of fsr, nis, taau, console: fsr is taken",
                asked.as_deref().unwrap_or_default()
            );
            SeriesSFallback::Temporal
        })
    })
}

static SPATIAL: AtomicBool = AtomicBool::new(false);

pub fn answer_with_spatial() {
    SPATIAL.store(true, Relaxed);
}

static ASKED_UPSCALER: AtomicU32 = AtomicU32::new(DEFAULT);
pub const DEFAULT_SCALE: f64 = 2.0 / 3.0;
static ASKED_SCALE: AtomicU32 = AtomicU32::new((DEFAULT_SCALE as f32).to_bits());

static CUSTOM: AtomicBool = AtomicBool::new(false);
static CUSTOM_SCALE: AtomicU32 = AtomicU32::new(0x3F40_0000);

static TAKEN: AtomicU64 = AtomicU64::new(NOT_TAKEN);
const NOT_TAKEN: u64 = u64::MAX;
const UPSCALER_SHIFT: u32 = 32;

static MISSING: [OnceLock<String>; 3] = [const { OnceLock::new() }; 3];

static RESET_REQUEST: AtomicUsize = AtomicUsize::new(0);
static ANOTHER_ASKS: AtomicBool = AtomicBool::new(false);

static RENDER_THREAD: AtomicBool = AtomicBool::new(false);

static NOT_USED: OnceLock<String> = OnceLock::new();

const GRID: i32 = 16;

fn grid() -> i32 {
    static ON: OnceLock<i32> = OnceLock::new();
    *ON.get_or_init(|| {
        let grid = grid_of(std::env::var("COROQ_RENDER_GRID").ok().as_deref());
        if grid > 1 {
            tracing::info!("upscaler: a scaled render size's sides are put on a grid of {grid}, native sizes kept (COROQ_RENDER_GRID, =1 off)");
        } else {
            tracing::info!("upscaler: the render size's sides are not put on a grid (COROQ_RENDER_GRID=1)");
        }
        grid
    })
}

fn grid_of(value: Option<&str>) -> i32 {
    match value.map(str::trim) {
        Some(v) if v == "0" || v == "1" || v.eq_ignore_ascii_case("off") => 1,
        _ => GRID,
    }
}

fn ready(upscaler: u32) -> bool {
    match upscaler {
        DLSS => NGX.get().is_some() || start::expected(),
        FSR => crate::presentation::upscale::fsr::ready(),
        XESS => crate::presentation::upscale::xess::ready(),
        _ => true,
    }
}

pub fn unavailable(upscaler: u32) -> Option<&'static str> {
    if let Some(why) = NOT_USED.get() { return Some(why); }
    if ready(upscaler) { return None; }
    upscaler.checked_sub(1).and_then(|n| MISSING.get(n as usize))
        .map(|slot| slot.get().map_or("Upscaler runtime unavailable", String::as_str))
}

fn name(upscaler: u32) -> &'static str {
    match upscaler {
        DLSS => "DLSS",
        FSR => "FSR",
        XESS => "XeSS",
        NIS => "NVIDIA Image Scaling",
        _ => "the title's own",
    }
}

fn pack_choice(choice: u32, scale: u32) -> u64 {
    u64::from(scale) | u64::from(choice) << UPSCALER_SHIFT
}

fn selection(taken: u64) -> u32 {
    (taken >> UPSCALER_SHIFT) as u32
}

fn upscaler_of(taken: u64) -> u32 {
    match selection(taken) {
        series_s::TAA | title_sizes::TRACKED => OWN,
        upscaler => upscaler,
    }
}

pub fn xess_first() -> bool {
    static ARC: OnceLock<bool> = OnceLock::new();
    if let Some(&arc) = ARC.get() {
        return arc;
    }
    let Some((vendor, device, name)) = crate::host::made_adapter() else { return false };
    *ARC.get_or_init(|| {
        let on = std::env::var("COROQ_ARC_XESS_FIRST").ok().is_none_or(|v| v.trim() != "0");
        let arc = crate::host::arc::is_arc(vendor, device, &name);
        if arc {
            tracing::info!(
                on,
                device = format_args!("{device:#06x}"),
                name = name.as_str(),
                "upscaler: on Intel Arc, Auto takes XeSS before FSR (COROQ_ARC_XESS_FIRST: on unless 0)"
            );
        }
        on && arc
    })
}

fn chain(arc: bool) -> &'static [u32] {
    if arc { &[DLSS, XESS, FSR] } else { &[DLSS, FSR] }
}

#[derive(Clone, Copy)]
struct Ready {
    dlss: bool,
    fsr: bool,
    xess: bool,
}

impl Ready {
    fn now() -> Ready {
        Ready { dlss: ready(DLSS), fsr: ready(FSR), xess: ready(XESS) }
    }

    fn has(self, upscaler: u32) -> bool {
        match upscaler {
            DLSS => self.dlss,
            FSR => self.fsr,
            XESS => self.xess,
            _ => true,
        }
    }
}

fn answer(asked: u32, ready: Ready, generating: bool, arc: bool, stands_in: bool) -> (u32, bool) {
    let first = chain(arc).iter().copied().find(|&u| ready.has(u));
    let stand_in = if stands_in { series_s::stand_in(|u| ready.has(u)) } else { None };
    match (asked, first) {
        (DEFAULT, _) => (first.or(stand_in).unwrap_or(OWN), false),
        (OWN, Some(u)) if generating => (u, true),
        (OWN, _) => stand_in.map_or((OWN, false), |u| (u, true)),
        (u, _) if ready.has(u) => (u, false),
        _ => (stand_in.unwrap_or(OWN), false),
    }
}

pub fn automatic_now() -> Option<&'static str> {
    let ready = Ready::now();
    chain(xess_first()).iter().copied().find(|&u| ready.has(u)).map(word)
}

#[cfg(test)]
pub(crate) fn automatic(dlss: bool) -> &'static str {
    name(answer(DEFAULT, Ready { dlss, fsr: true, xess: true }, false, xess_first(), false).0)
}

fn answered() -> (u32, bool) {
    let (upscaler, in_place) = answer(
        ASKED_UPSCALER.load(Relaxed),
        Ready::now(),
        crate::presentation::framegen::dlssfg::will_generate(),
        xess_first(),
        series_s::stands_in(),
    );
    if title_aa_keeps(upscaler) {
        return (title_sizes::choice(), false);
    }
    (series_s::requested(upscaler), in_place)
}

fn generating() -> bool {
    crate::presentation::framegen::dlssfg::will_generate()
        || crate::presentation::framegen::xefg::asked()
}

fn pick_told(
    console: Console,
    picked: u32,
    upscaler: u32,
    part: f32,
    own_part: f32,
    generating: bool,
    switch: TitleAa,
) -> u32 {
    if picked == 6
        && upscaler != OWN
        && !keeps_title_aa(console, upscaler, part, own_part, generating, switch)
    {
        7
    } else {
        picked
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TitleAa {
    Off,
    Auto,
    On,
}

impl TitleAa {
    fn word(self) -> &'static str {
        match self {
            TitleAa::Off => "0",
            TitleAa::Auto => "auto",
            TitleAa::On => "1",
        }
    }
}

fn keeps_title_aa(
    console: Console,
    upscaler: u32,
    part: f32,
    own_part: f32,
    generating: bool,
    switch: TitleAa,
) -> bool {
    let replaced = match switch {
        TitleAa::Off => false,
        TitleAa::Auto => upscaler == DLSS,
        TitleAa::On => matches!(upscaler, DLSS | FSR | XESS),
    };
    replaced && console == Console::SeriesX && part >= 1.0 && own_part >= 1.0 && !generating
}

fn parse_title_aa(value: Option<&str>) -> Option<TitleAa> {
    match value.map(str::trim) {
        None | Some("") => Some(TitleAa::Auto),
        Some(v) if v.eq_ignore_ascii_case("auto") => Some(TitleAa::Auto),
        Some("1") => Some(TitleAa::On),
        Some("0") => Some(TitleAa::Off),
        Some(_) => None,
    }
}

fn title_aa_policy(value: Option<&str>, respect_dlaa: bool) -> Option<TitleAa> {
    if respect_dlaa && value.is_none_or(|v| v.trim().is_empty()) {
        return Some(TitleAa::Off);
    }
    parse_title_aa(value)
}

fn title_aa_switch() -> TitleAa {
    static SWITCH: OnceLock<TitleAa> = OnceLock::new();
    *SWITCH.get_or_init(|| {
        let value = std::env::var("COROQ_X_TITLE_AA").ok();
        let respect = std::env::var("COROQ_RESPECT_DLAA")
            .ok()
            .is_none_or(|v| v.trim() != "0");
        title_aa_policy(value.as_deref(), respect).unwrap_or_else(|| {
            tracing::warn!(
                "upscaler: COROQ_X_TITLE_AA={} is neither auto, 1 nor 0: auto",
                value.as_deref().unwrap_or_default()
            );
            TitleAa::Auto
        })
    })
}

fn say_title_aa(replaced: u32) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if SAID.swap(true, Relaxed) {
        return;
    }
    if selection(in_force()) == series_s::TAA {
        tracing::info!("upscaler: Series S DLAA replaced by the title's temporal fallback at 1/1");
        return;
    }
    if title_sizes::enabled() {
        tracing::info!(
            upscaler = name(replaced),
            "upscaler: the title's own temporal anti-aliasing selected, sizes follow at frame setup"
        );
        return;
    }
    let mode = if replaced == DLSS { "DLAA" } else { "native AA" };
    tracing::info!(
        upscaler = name(replaced),
        switch = title_aa_switch().word(),
        "upscaler: {mode} asked on a Series X without frame generation: the title's own temporal anti-aliasing, \
         the console's, runs in its place at the output's size (COROQ_X_TITLE_AA=0 gives {mode} back; said once)"
    );
}

fn title_aa_in_force() -> bool {
    title_aa_in_place_of().is_some()
}

fn title_aa_asked_in_place_of() -> Option<u32> {
    let asked = ASKED_UPSCALER.load(Relaxed);
    let (upscaler, _) = answer(
        asked,
        Ready::now(),
        crate::presentation::framegen::dlssfg::will_generate(),
        xess_first(),
        series_s::stands_in(),
    );
    title_aa_keeps(upscaler).then_some(upscaler)
}

pub fn title_aa_in_place_of() -> Option<u32> {
    if NOT_USED.get().is_some() {
        return None;
    }
    match selection(in_force()) {
        series_s::TAA => Some(DLSS),
        OWN | title_sizes::TRACKED => title_aa_asked_in_place_of(),
        _ => None,
    }
}

pub fn title_aa_asked_now() -> bool {
    title_aa_asked_in_place_of().is_some()
        || (series_s::enabled() && asked_upscaler() == series_s::TAA)
}

fn title_aa_keeps(upscaler: u32) -> bool {
    upscaler != OWN
        && pick_told(
            crate::device::console::current(),
            6,
            upscaler,
            f32::from_bits(ASKED_SCALE.load(Relaxed)),
            title_own_scale(),
            generating(),
            title_aa_switch(),
        ) == 6
}

const TITLE_AA_WORDS: &str = "The console's temporal anti-aliasing runs in place of the upscaler at the output's size \
                              (Series X, no frame generation).";

fn asked_upscaler() -> u32 {
    answered().0
}

pub fn request() -> (&'static str, f32) {
    let provider = match ASKED_UPSCALER.load(Relaxed) {
        OWN => "off",
        DLSS => "dlss",
        FSR => "fsr",
        XESS => "xess",
        _ => "auto",
    };
    (provider, f32::from_bits(ASKED_SCALE.load(Relaxed)))
}

const TITLE_OWN_SCALE: u32 = 0x3F2A_AAAB;

static TITLE_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(TITLE_OWN_SCALE);

pub fn title_own_scale() -> f32 {
    f32::from_bits(TITLE_SCALE.load(Relaxed))
}

fn precedence_from(value: Option<&str>) -> bool {
    !value.map(str::trim).is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("off"))
}

pub fn precedence() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = precedence_from(std::env::var("COROQ_SCALING_PRECEDENCE").ok().as_deref());
        tracing::info!(
            on,
            "scaling: one system decides the render size: the upscaler when it answers, the title's own scale \
             otherwise; a dormant upscaler mode sizes nothing (COROQ_SCALING_PRECEDENCE=0: as before)"
        );
        on
    })
}

static OWN_PLACED: AtomicBool = AtomicBool::new(false);

pub fn own_sizes_placed() {
    OWN_PLACED.store(true, Relaxed);
}

pub fn own_part() -> f32 {
    match player_ratio() {
        Some((n, d)) => n as f32 / d as f32,
        None => f32::from_bits(TITLE_OWN_SCALE),
    }
}

pub(crate) fn player_ratio() -> Option<(u32, u32)> {
    let packed = OWN_SCALE.load(Relaxed);
    (packed != 0).then(|| ((packed >> 32) as u32, packed as u32))
}

pub(crate) fn own_ratio() -> Option<(u32, u32)> {
    player_ratio().filter(|_| OWN_PLACED.load(Relaxed))
}

static OWN_SEEN: AtomicU64 = AtomicU64::new(0);

fn pack_sides(render: [u32; 2], output: [u32; 2]) -> u64 {
    let side = |v: u32| u64::from(v.min(0xFFFF));
    side(render[0]) << 48 | side(render[1]) << 32 | side(output[0]) << 16 | side(output[1])
}

fn unpack_sides(packed: u64) -> Option<([u32; 2], [u32; 2])> {
    let side = |shift: u32| ((packed >> shift) & 0xFFFF) as u32;
    let (render, output) = ([side(48), side(32)], [side(16), side(0)]);
    (render.iter().chain(&output).all(|&v| v > 0)).then_some((render, output))
}

pub fn own_rendered(render: [i32; 2], output: [i32; 2]) {
    if render.iter().chain(&output).all(|&v| v > 0) {
        OWN_SEEN.store(pack_sides(render.map(|v| v as u32), output.map(|v| v as u32)), Relaxed);
    }
}

pub(crate) fn own_render_for(output: [u32; 2]) -> [u32; 2] {
    if let Some(native) = title_sizes::render(Some(output)) {
        return native;
    }
    if let Some((render, seen)) = unpack_sides(OWN_SEEN.load(Relaxed))
        && seen == output
    {
        return render;
    }
    own_render_at(output, own_ratio(), if OWN_PLACED.load(Relaxed) { own_grid() } else { 1 })
}

pub fn own_render_of(output: [u32; 2], ratio: (u32, u32)) -> [u32; 2] {
    own_render_at(output, Some(ratio), if precedence() { own_grid() } else { 1 })
}

fn own_render_at(output: [u32; 2], ratio: Option<(u32, u32)>, grid: i32) -> [u32; 2] {
    output.map(|side| {
        let asked = match ratio {
            Some((n, d)) => ((u64::from(n) * u64::from(side)) / u64::from(d.max(1))).clamp(1, u64::from(side.max(1))) as u32,
            None => ((side as f32 * f32::from_bits(TITLE_OWN_SCALE)) as u32).max(1),
        };
        own_side_on(asked as i32, side as i32, grid) as u32
    })
}

pub fn own_render_now(output: Option<[u32; 2]>) -> Option<[u32; 2]> {
    if precedence() { output.map(own_render_for) } else { title_sizes::render(output) }
}

pub fn render_now() -> ([u32; 2], [u32; 2]) {
    let [w, h] = output_size();
    if on() {
        let (rw, rh) = render_size_for(w as i32, h as i32, f32::from_bits(in_force() as u32));
        return ([w, h], [rw.max(1) as u32, rh.max(1) as u32]);
    }
    if precedence() {
        return ([w, h], own_render_for([w, h]));
    }
    let scale = title_own_scale();
    ([w, h], [((w as f32 * scale) as u32).max(1), ((h as f32 * scale) as u32).max(1)])
}

pub fn render_by_mode() -> [[u32; 2]; 5] {
    let [w, h] = output_size();
    [1.0f32, 2.0 / 3.0, 0.58, 0.5, 1.0 / 3.0].map(|scale| {
        let (rw, rh) = render_size_for(w as i32, h as i32, scale);
        [rw.max(1) as u32, rh.max(1) as u32]
    })
}

pub fn set_title_scale(scale: f32) {
    if scale.is_finite() && (0.3..=1.0).contains(&scale) {
        TITLE_SCALE.store(scale.to_bits(), Relaxed);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Most {
    Tiles(i64),
    Size([i32; 2]),
    Off,
}

fn most_tiles() -> i64 {
    i64::from(crate::submission::indirect::most_tiles())
}

fn most_render() -> Most {
    static MOST: OnceLock<Most> = OnceLock::new();
    *MOST.get_or_init(|| {
        let asked = std::env::var("COROQ_RENDER_SIZE_MOST").ok();
        let Some(asked) = asked.as_deref().map(str::trim) else {
            return Most::Tiles(most_tiles());
        };
        if asked.eq_ignore_ascii_case("off") {
            tracing::warn!("upscaler: the render size is not held (COROQ_RENDER_SIZE_MOST=off)");
            return Most::Off;
        }
        let size = asked
            .split_once(['x', 'X'])
            .and_then(|(w, h)| Some([w.trim().parse::<i32>().ok()?, h.trim().parse::<i32>().ok()?]))
            .filter(|s| s.iter().all(|&v| (16..=16384).contains(&v)));
        match size {
            Some(s) => {
                tracing::info!("upscaler: the render size is held at {}x{} (COROQ_RENDER_SIZE_MOST)", s[0], s[1]);
                Most::Size(s)
            }
            None => {
                tracing::warn!("upscaler: COROQ_RENDER_SIZE_MOST={asked} is not a size (<w>x<h>) or off, not used");
                Most::Tiles(most_tiles())
            }
        }
    })
}

fn tiles(w: i32, h: i32) -> i64 {
    i64::from((w + 15) / 16) * i64::from((h + 15) / 16)
}

fn most_of(most: Most, width: i32, height: i32, grid: i32) -> f32 {
    if width <= 0 || height <= 0 {
        return 1.0;
    }
    match most {
        Most::Off => 1.0,
        Most::Size([w, h]) => (w as f32 / width as f32).min(h as f32 / height as f32).min(1.0),
        Most::Tiles(most) => {
            let fits = |s: f32| {
                let (w, h) = sized(width, height, s, grid);
                tiles(w, h) <= most
            };
            if fits(1.0) {
                return 1.0;
            }
            let mut s = ((most * 256) as f64 / (f64::from(width) * f64::from(height)))
                .sqrt()
                .min(1.0) as f32;
            while s > 0.01 && !fits(s) {
                s -= 1.0 / 1024.0;
            }
            s
        }
    }
}

pub fn most_scale_for(width: i32, height: i32) -> f32 {
    most_of(most_render(), width, height, grid())
}

pub fn most_scale() -> f32 {
    let [w, h] = output_size();
    most_scale_for(w as i32, h as i32)
}

fn scale_for(asked: u32, in_place: bool) -> u32 {
    match (in_place, precedence()) {
        (false, _) => asked,
        (true, true) => own_part().to_bits(),
        (true, false) => TITLE_SCALE.load(Relaxed),
    }
}

fn scale_of_choice(choice: u32, scale: u32, precedence: bool) -> u32 {
    if precedence && choice == OWN { 0 } else { scale }
}

pub fn dlaa_held() -> bool {
    f32::from_bits(ASKED_SCALE.load(Relaxed)) > most_scale()
}

pub(crate) fn changing() -> bool {
    super::change::under_way()
        || should_raise_reset_request(RESET_REQUEST.load(Relaxed), TAKEN.load(Relaxed), asked_for(), live())
}

fn asked_for() -> u64 {
    let (upscaler, in_place) = answered();
    let scale = scale_for(ASKED_SCALE.load(Relaxed), in_place);
    pack_choice(upscaler, scale_of_choice(upscaler, scale, precedence()))
}

pub fn for_frame_generation() -> bool {
    ASKED_UPSCALER.load(Relaxed) == OWN && upscaler() != OWN && !in_the_consoles_place()
}

pub fn in_the_consoles_place() -> bool {
    series_s::stands_in()
        && ASKED_UPSCALER.load(Relaxed) == OWN
        && upscaler() != OWN
        && !crate::presentation::framegen::dlssfg::will_generate()
}

pub fn in_the_titles_place() -> bool {
    own_asked() && upscaler() != OWN
}

pub fn asks_for_frame_generation() -> bool {
    answered().1
}

pub fn own_asked() -> bool {
    ASKED_UPSCALER.load(Relaxed) == OWN
}

pub fn ask_upscaler(which: Option<u32>) {
    let which = if xess_from_environment() { Some(XESS) } else { which };
    let which = which.filter(|w| matches!(*w, OWN | DLSS | FSR | XESS)).unwrap_or(DEFAULT);
    ASKED_UPSCALER.store(which, Relaxed);
}

fn xess_from_environment() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_UPSCALER").is_ok_and(|v| v.trim().eq_ignore_ascii_case("xess")))
}

pub fn not_offered(upscaler: u32) -> Option<&'static str> {
    offered(native_at_start(), unavailable(upscaler))
}

fn offered(native_at_start: bool, unavailable: Option<&'static str>) -> Option<&'static str> {
    if native_at_start { None } else { unavailable }
}

pub fn missing(upscaler: u32, why: &str) {
    if let Some(slot) = upscaler.checked_sub(1).and_then(|i| MISSING.get(i as usize)) {
        let _ = slot.set(why.to_owned());
    }
}

pub fn ask_scale(scale: f64) {
    let custom = scale <= 0.0;
    CUSTOM.store(custom, Relaxed);
    ASKED_SCALE.store(if custom { CUSTOM_SCALE.load(Relaxed) } else { (scale as f32).to_bits() }, Relaxed);
}

pub const CUSTOM_LEAST: f64 = 0.33;

pub fn custom_part(scale: f64) -> f32 {
    scale.clamp(CUSTOM_LEAST, 1.0) as f32
}

pub fn ask_custom(scale: f64) {
    let bits = custom_part(scale).to_bits();
    CUSTOM_SCALE.store(bits, Relaxed);
    if CUSTOM.load(Relaxed) {
        ASKED_SCALE.store(bits, Relaxed);
    }
}

pub fn output_size() -> [u32; 2] {
    output_on(
        crate::device::console::current(),
        last_sizes().map(|(s, _)| [s[2], s[3]]),
        crate::presentation::display::title_output(),
    )
}

fn output_on(console: Console, drawn: Option<[u32; 2]>, given: Option<[u32; 2]>) -> [u32; 2] {
    drawn.or(given).unwrap_or(console.output())
}

pub fn reset_hooked(request: usize) {
    RESET_REQUEST.store(request, Relaxed);
}

pub fn ask_reset() {
    ANOTHER_ASKS.store(true, Relaxed);
}

pub fn render_thread_hooked() {
    RENDER_THREAD.store(true, Relaxed);
}

pub fn not_used(why: &str) {
    let _ = NOT_USED.set(why.to_owned());
}

#[cfg(feature = "overlay-shot")]
pub fn show_live() {
    RESET_REQUEST.store(1, Relaxed);
    RENDER_THREAD.store(true, Relaxed);
}

pub fn live() -> bool {
    NOT_USED.get().is_none() && RESET_REQUEST.load(Relaxed) != 0 && RENDER_THREAD.load(Relaxed)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub answers: Option<(u32, Option<String>)>,
    pub for_frame_generation: bool,
    pub for_console: bool,
    pub waits: Option<bool>,
    pub held: Option<([i32; 2], f32)>,
}

impl Standing {
    fn english(&self) -> String {
        let mut said = Vec::new();
        if let Some(live) = self.waits {
            said.push(if live { "Waits for the title's frame reset." } else { "Taken at the next start." }.to_owned());
        }
        if let Some((upscaler, version)) = &self.answers {
            said.push(match (*upscaler, self.for_frame_generation) {
                (u, _) if self.for_console => for_console_words(name(u), version.as_deref()),
                (DLSS, true) => FOR_FRAME_GENERATION_DLSS.to_owned(),
                (_, true) => FOR_FRAME_GENERATION_FSR.to_owned(),
                (DLSS, false) => "DLSS answers.".to_owned(),
                (u, false) => answers_words(name(u), version.as_deref()),
            });
        }
        if let Some(([rw, rh], most)) = self.held {
            said.push(format!(
                "The render size is held at {rw}x{rh} ({:.0} % of the output): larger ones break up in the title's tiled passes.",
                most * 100.0
            ));
        }
        said.join(" ")
    }
}

pub fn model_version() -> Option<String> {
    static VERSION: OnceLock<Option<String>> = OnceLock::new();
    VERSION
        .get_or_init(|| {
            let folder = std::env::var("COROQ_DLSS_PATH").ok().filter(|p| !p.trim().is_empty());
            let path = match folder {
                Some(folder) => format!(r"{}\nvngx_dlss.dll", folder.trim_end_matches('\\')),
                None => std::env::current_exe().ok()?.with_file_name("nvngx_dlss.dll").to_string_lossy().into_owned(),
            };
            crate::diag::overlays::file_version(&path).map(|v| short_version(&v))
        })
        .clone()
}

fn short_version(full: &str) -> String {
    full.strip_suffix(".0").unwrap_or(full).to_owned()
}

pub fn standing() -> Option<Standing> {
    if NOT_USED.get().is_some() {
        return None;
    }
    let asked = ASKED_UPSCALER.load(Relaxed);
    if matches!(asked, DLSS | FSR | XESS) && !ready(asked) && !on() {
        return None;
    }
    if title_aa_in_force() {
        return None;
    }
    let mut st = Standing { answers: None, for_frame_generation: false, for_console: false, waits: None, held: None };
    match TAKEN.load(Relaxed) {
        taken if taken != NOT_TAKEN && taken != asked_for() => st.waits = Some(live()),
        taken => {
            let upscaler = upscaler_of(if taken == NOT_TAKEN { asked_for() } else { taken });
            if matches!(upscaler, DLSS | FSR | XESS) {
                let version = version_of(upscaler);
                st.answers = Some((upscaler, version));
                st.for_console = in_the_consoles_place();
                st.for_frame_generation = asked == OWN && !st.for_console;
            }
        }
    }
    if dlaa_held() && asked != OWN {
        let [w, h] = output_size();
        let (rw, rh) = render_size_for(w as i32, h as i32, 1.0);
        st.held = Some(([rw, rh], most_scale()));
    }
    Some(st)
}

pub fn status() -> String {
    if title_aa_in_force() {
        if selection(in_force()) == series_s::TAA {
            return "Series S: the title's temporal fallback replaces DLAA at native size.".to_owned();
        }
        if title_sizes::enabled() {
            return "The console's temporal anti-aliasing runs in place of the upscaler.".to_owned();
        }
        return TITLE_AA_WORDS.to_owned();
    }
    if let Some(st) = standing() {
        return st.english();
    }
    if let Some(why) = NOT_USED.get() {
        let asked = ASKED_UPSCALER.load(Relaxed);
        if native_at_start() && matches!(asked, DLSS | FSR | XESS) {
            return format!("{} at the next start: this run started with the title's own upscaler.", name(asked));
        }
        let lacked = match asked {
            DLSS | FSR | XESS => MISSING[asked as usize - 1].get().map_or(String::new(), |m| format!(" {} not there: {m}.", name(asked))),
            _ => String::new(),
        };
        if SPATIAL.load(Relaxed) {
            return match crate::presentation::upscale::spatial::given_up() {
                Some(failed) => format!("Not there: {why}.{lacked} NVIDIA Image Scaling (Series S fallback) failed: {failed}."),
                None => format!("Not there: {why}.{lacked} NVIDIA Image Scaling upscales the picture (Series S fallback)."),
            };
        }
        return format!("Not there: {why}.{lacked}");
    }
    let mut said = Vec::new();
    let asked = ASKED_UPSCALER.load(Relaxed);
    if matches!(asked, DLSS | FSR | XESS) && !ready(asked) {
        let why = MISSING[asked as usize - 1].get().map_or("not readied", String::as_str);
        said.push(format!("{} not there: {why}.", name(asked)));
    }
    match TAKEN.load(Relaxed) {
        taken if taken != NOT_TAKEN && taken != asked_for() => {
            said.push(if live() { "Waits for the title's frame reset." } else { "Taken at the next start." }.to_owned());
        }
        taken => match upscaler_of(if taken == NOT_TAKEN { asked_for() } else { taken }) {
            u @ (DLSS | FSR | XESS) if in_the_consoles_place() => said.push(for_console_words(name(u), version_of(u).as_deref())),
            DLSS if asked == OWN => said.push(FOR_FRAME_GENERATION_DLSS.to_owned()),
            FSR if asked == OWN => said.push(FOR_FRAME_GENERATION_FSR.to_owned()),
            DLSS => said.push("DLSS answers.".to_owned()),
            u @ (FSR | XESS) => said.push(answers_words(name(u), version_of(u).as_deref())),
            _ => {}
        },
    }
    if dlaa_held() && asked != OWN {
        said.push(held_words());
    }
    said.join(" ")
}

fn version_of(upscaler: u32) -> Option<String> {
    match upscaler {
        DLSS => model_version(),
        FSR => crate::presentation::upscale::fsr::version(),
        XESS => crate::presentation::upscale::xess::version(),
        _ => None,
    }
}

fn answers_words(name: &str, version: Option<&str>) -> String {
    version.map_or(format!("{name} answers."), |v| format!("{name} {v} answers."))
}

fn for_console_words(name: &str, version: Option<&str>) -> String {
    let named = version.map_or_else(|| name.to_owned(), |v| format!("{name} {v}"));
    format!("Upscaler off on Series S: {named} answers in the console's FidelityFX upscaler's place, at the title's own render size.")
}

fn held_words() -> String {
    let [w, h] = output_size();
    let (rw, rh) = render_size_for(w as i32, h as i32, 1.0);
    format!(
        "The render size is held at {rw}x{rh} ({:.0} % of the output): larger ones break up in the title's tiled passes.",
        most_scale() * 100.0
    )
}

const FOR_FRAME_GENERATION_DLSS: &str = "Upscaler off with frame generation on: DLSS answers at the title's own render size \
                                         (two thirds of the output, DLSS Quality), whose pass gives frame generation the \
                                         frame's depth and motion vectors.";
const FOR_FRAME_GENERATION_FSR: &str = "Upscaler off with frame generation on: FSR answers at the title's own render size \
                                        (two thirds of the output, FSR Quality), whose pass gives frame generation the \
                                        frame's depth and motion vectors.";

fn taken() -> u64 {
    let asked = asked_for();
    match TAKEN.compare_exchange(NOT_TAKEN, asked, Relaxed, Relaxed) {
        Ok(_) => asked,
        Err(taken) => taken,
    }
}

fn choose_again() {
    let _ = TAKEN.fetch_update(Relaxed, Relaxed, taken_by_dlss_let_go);
}

fn taken_by_dlss_let_go(taken: u64) -> Option<u64> {
    (taken != NOT_TAKEN && upscaler_of(taken) == DLSS).then_some(NOT_TAKEN)
}

fn should_raise_reset_request(request: usize, taken: u64, asked: u64, phases_ready: bool) -> bool {
    phases_ready && request != 0 && taken != NOT_TAKEN && taken != asked
}

fn draws_the_same(taken: u64, asked: u64, output: [u32; 2]) -> bool {
    let [width, height] = output.map(|side| side.clamp(1, i32::MAX as u32) as i32);
    let drawn = |choice: u64| {
        let scale = f32::from_bits(choice as u32);
        (selection(choice), perf_quality(scale), render_size_by(upscaler_of(choice), width, height, scale))
    };
    matches!(selection(asked), DLSS | FSR | XESS) && drawn(taken) == drawn(asked)
}

fn same_size_no_reset() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_SAME_SIZE_NO_RESET").ok().is_none_or(|v| v.trim() != "0"))
}

fn take_what_draws_the_same(taken: u64, asked: u64) -> u64 {
    if taken == asked || !draws_the_same(taken, asked, output_size()) || !same_size_no_reset() {
        return taken;
    }
    TAKEN.store(asked, Relaxed);
    tracing::info!(
        upscaler = name(upscaler_of(asked)),
        scale_before = f32::from_bits(taken as u32),
        scale = f32::from_bits(asked as u32),
        "upscaler: the settings' choice draws the size in use: taken at once, without the title's frame reset \
         (COROQ_SAME_SIZE_NO_RESET=0: with it)"
    );
    asked
}

static OWN_SCALE: AtomicU64 = AtomicU64::new(0);
static OWN_TAKEN: AtomicU64 = AtomicU64::new(0);

pub fn ask_own_scale(ratio: Option<(u32, u32)>) {
    let packed = match ratio {
        Some((n, d)) if n > 0 && d > 0 && n <= d => (u64::from(n) << 32) | u64::from(d),
        _ => 0,
    };
    OWN_SCALE.store(packed, Relaxed);
}

pub fn own_sizes(width: i32, height: i32) -> Option<((i32, i32), (i32, i32))> {
    own_sizes_at(OWN_SCALE.load(Relaxed), width, height)
}

fn own_grid() -> i32 {
    static ON: OnceLock<i32> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_OWN_RENDER_GRID").ok().is_none_or(|v| v.trim() != "0");
        let grid = if on { grid() } else { 1 };
        tracing::info!(
            grid,
            "upscaler: the title's own upscaler's render and largest sizes put on the grid of {grid}, never past the \
             output (COROQ_OWN_RENDER_GRID=0: its own sizes, as before)"
        );
        grid
    })
}

fn own_side_on(asked: i32, output: i32, grid: i32) -> i32 {
    if grid <= 1 || asked <= 0 || output <= 0 {
        return asked;
    }
    let up = asked.saturating_add(grid - 1) / grid * grid;
    up.min(output).max(asked)
}

pub fn own_side(asked: i32, output: i32) -> i32 {
    own_side_on(asked, output, own_grid())
}

fn own_sizes_at(packed: u64, width: i32, height: i32) -> Option<((i32, i32), (i32, i32))> {
    if packed == 0 || width <= 0 || height <= 0 {
        return None;
    }
    let (n, d) = (i64::from((packed >> 32) as u32), i64::from(packed as u32));
    let side = |output: i32| ((n * i64::from(output)) / d).clamp(1, i64::from(output)) as i32;
    Some(((side(width), side(height)), (width, height)))
}

fn own_scale_waits(upscaler: u32, scale: u64, taken: u64) -> bool {
    upscaler == OWN && scale != taken
}

#[cfg(test)]
mod own_scale_tests {
    use super::{DLSS, GRID, OWN, own_render_at, own_scale_waits, own_side_on, own_sizes_at};

    #[test]
    fn the_titles_own_render_size_is_whole_tiles() {
        let asked = |output: i32| (output as f32 * f32::from_bits(0x3F2A_AAAB)) as i32;
        assert_eq!((asked(2560), own_side_on(asked(2560), 2560, GRID)), (1706, 1712));
        assert_eq!((asked(3440), own_side_on(asked(3440), 3440, GRID)), (2293, 2304));
        for (output, side) in [(3840, 2560), (2160, 1440), (1440, 960), (1920, 1280), (1080, 720)] {
            assert_eq!((asked(output), own_side_on(asked(output), output, GRID)), (side, side));
        }
        for output in 640..=7680 {
            let (a, side) = (asked(output), own_side_on(asked(output), output, GRID));
            assert!(side >= a && side < a + GRID && side <= output, "{output}: {a} to {side}");
            assert_eq!(side % GRID, 0, "{output}");
            assert_eq!(own_side_on(output, output, GRID), output);
        }
        assert_eq!(own_side_on(1706, 2560, 1), 1706);
    }

    #[test]
    fn the_size_told_before_a_game_draws_is_the_one_it_takes() {
        assert_eq!(own_render_at([2560, 1440], None, GRID), [1712, 960]);
        assert_eq!(own_render_at([3440, 1440], None, GRID), [2304, 960]);
        assert_eq!(own_render_at([2560, 1440], Some((3, 4)), GRID), [1920, 1088]);
        assert_eq!(own_render_at([3440, 1440], Some((1, 1)), GRID), [3440, 1440]);
        assert_eq!(own_render_at([3440, 1440], None, 1), [2293, 960]);
        assert_eq!(own_render_at([0, 0], None, GRID), [1, 1]);
    }

    fn packed(n: u64, d: u64) -> u64 {
        (n << 32) | d
    }

    #[test]
    fn the_titles_own_sizes_are_kept_while_nothing_is_set() {
        assert_eq!(own_sizes_at(0, 2560, 1440), None);
    }

    #[test]
    fn a_part_is_of_the_output() {
        assert_eq!(own_sizes_at(packed(1, 1), 2560, 1440), Some(((2560, 1440), (2560, 1440))));
        assert_eq!(own_sizes_at(packed(2, 3), 2560, 1440), Some(((1706, 960), (2560, 1440))));
        assert_eq!(own_sizes_at(packed(29, 30), 3840, 2160), Some(((3712, 2088), (3840, 2160))));
    }

    #[test]
    fn a_scale_change_the_block_does_not_show_still_resets_the_frame() {
        assert!(own_scale_waits(OWN, 0, packed(1, 1)));
        assert!(own_scale_waits(OWN, packed(1, 1), 0));
        assert!(!own_scale_waits(OWN, packed(1, 1), packed(1, 1)));
        assert!(!own_scale_waits(DLSS, packed(1, 1), 0));
    }
}

pub fn render_frame_begins() {
    super::reset::advance(crate::submission::frame::current());
    let request = RESET_REQUEST.load(Relaxed);
    let phases_ready = crate::pipeline::render_phases_ready();
    let (asked, own_scale) = (asked_for(), OWN_SCALE.load(Relaxed));
    let taken = take_what_draws_the_same(TAKEN.load(Relaxed), asked);
    let own_waits = phases_ready
        && request != 0
        && taken != NOT_TAKEN
        && taken == asked
        && own_scale_waits(upscaler_of(taken), own_scale, OWN_TAKEN.load(Relaxed));
    let waits = should_raise_reset_request(request, taken, asked, phases_ready);
    if !(own_waits || waits) {
        ROOM_AT.store(0, Relaxed);
        super::settle::idle();
        if phases_ready && request != 0 && ANOTHER_ASKS.swap(false, Relaxed) {
            unsafe { (request as *mut u8).write_volatile(1) };
        }
        return;
    }
    let added = added_by_the_change(taken, asked);
    let room = || crate::memory::card_budget::room_for_new_targets(added);
    if ROOM_AT.load(Relaxed) == 0 && !super::settle::due([asked, own_scale], room) {
        return;
    }
    if own_waits {
        ROOM_AT.store(0, Relaxed);
        unsafe { (request as *mut u8).write_volatile(1) };
        return;
    }
    let frame = crate::submission::frame::current();
    let roomed = ROOM_AT.load(Relaxed);
    let fits = added.is_some() && room();
    if roomed == 0 && !fits {
        let bytes = crate::textures::mips::drop_kept_all();
        crate::memory::card_budget::pressure::make_room(ROOM_FOR);
        ROOM_AT.store(frame.max(1), Relaxed);
        tracing::info!(
            kept_let_go_mb = bytes >> 20,
            "upscaler: a change waits: the kept mip textures let go and none kept for {} s; the title's reset asked in {ROOM_FRAMES} frames",
            ROOM_FOR.as_secs()
        );
        return;
    }
    if roomed != 0 && frame < roomed + ROOM_FRAMES {
        return;
    }
    unsafe { (request as *mut u8).write_volatile(1) };
}

#[cfg(test)]
mod another_asks_tests {
    use std::sync::atomic::AtomicU8;

    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    #[test]
    fn a_reset_asked_by_another_is_raised_once_unless_one_came_before() {
        if !is_the_child() {
            const NAME: &str = "a_reset_asked_by_another_is_raised_once_unless_one_came_before";
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        static REQUEST: AtomicU8 = AtomicU8::new(0);
        let raised = || {
            render_frame_begins();
            REQUEST.swap(0, Relaxed)
        };
        ask_reset();
        assert_eq!(raised(), 0, "the title's request is not known");
        reset_hooked(REQUEST.as_ptr() as usize);
        assert_eq!([raised(), raised()], [1, 0]);
        ask_reset();
        resetting();
        assert_eq!([raised(), raised()], [0, 0]);
    }
}

const ADDED_A_PIXEL: u64 = 256;
const ANOTHER_UPSCALER: u64 = 256 << 20;

fn render_size_before_reset() -> [u32; 2] {
    let [width, height] = output_size().map(|side| side.clamp(1, i32::MAX as u32) as i32);
    let (w, h) = render_size_asked(width, height);
    [w.max(1) as u32, h.max(1) as u32]
}

fn added_by_the_change(taken: u64, asked: u64) -> Option<u64> {
    super::reset::old_targets_go_first().then(|| {
        let same_upscaler = taken == NOT_TAKEN || upscaler_of(taken) == upscaler_of(asked);
        added_to_the_targets(render_size_before_reset(), render_size_after_reset(), same_upscaler)
    })
}

fn added_to_the_targets(now: [u32; 2], after: [u32; 2], same_upscaler: bool) -> u64 {
    let pixels = |[width, height]: [u32; 2]| u64::from(width) * u64::from(height);
    let targets = pixels(after).saturating_sub(pixels(now)) * ADDED_A_PIXEL;
    if same_upscaler { targets } else { targets + ANOTHER_UPSCALER }
}

#[test]
fn a_change_adds_what_its_larger_targets_and_another_upscaler_take() {
    let [performance, quality, native] = [[848, 480], [1712, 960], [2560, 1440]];
    assert_eq!(added_to_the_targets(quality, performance, true), 0);
    assert_eq!(added_to_the_targets(quality, quality, true), 0);
    assert_eq!(added_to_the_targets(quality, native, true) >> 20, 498);
    assert_eq!(added_to_the_targets(performance, quality, false) >> 20, 301 + 256);
}

static ROOM_AT: AtomicU64 = AtomicU64::new(0);
const ROOM_FRAMES: u64 = 3;
const ROOM_FOR: std::time::Duration = std::time::Duration::from_secs(8);

pub(crate) fn upscaler() -> u32 {
    upscaler_of(in_force())
}

fn in_force() -> u64 {
    match TAKEN.load(Relaxed) {
        NOT_TAKEN => asked_for(),
        taken => taken,
    }
}

#[cfg(test)]
pub(crate) fn taken_for_test(upscaler: u32) {
    TAKEN.store(pack_choice(upscaler, 0), Relaxed);
}

pub(crate) fn on() -> bool {
    upscaler() != OWN
}

pub fn guard_native_resets() -> bool {
    NOT_USED.get().is_some() && RENDER_THREAD.load(Relaxed) && super::reset::title_aa_guard()
}

fn forget_sizes_at_reset() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_SIZES_FORGET_AT_RESET").ok().is_none_or(|v| v.trim() != "0"))
}

pub fn resetting() {
    ANOTHER_ASKS.store(false, Relaxed);
    let sizes = (render_size_before_reset(), render_size_after_reset());
    if forget_sizes_at_reset() {
        title_sizes::reset_observation();
    }
    let own_scale = OWN_SCALE.load(Relaxed);
    if ![0, own_scale].contains(&OWN_TAKEN.swap(own_scale, Relaxed)) {
        super::first_picture::begins(sizes.0, sizes.1);
    }
    super::settle::rebuilt();
    if guard_native_resets() {
        super::reset::begin(false, true);
        return;
    }
    let asked = asked_for();
    let added = added_by_the_change(TAKEN.load(Relaxed), asked);
    let was = TAKEN.swap(asked, Relaxed);
    super::reset::begin(was != asked, RENDER_THREAD.load(Relaxed));
    crate::submission::slotfree::frame_reset();
    crate::presentation::upscale::rr::forget();
    if was != asked {
        let scale = if selection(asked) == OWN && precedence() { own_part() } else { f32::from_bits(asked as u32) };
        tracing::info!(
            upscaler = name(upscaler_of(asked)),
            scale,
            "upscaler: the settings' choice taken at the title's frame reset"
        );
        if was != NOT_TAKEN {
            super::change::begins();
            super::first_picture::begins(sizes.0, sizes.1);
            crate::memory::copy_back::buffers::made_again();
            ahead::begin_at_the_reset(sizes.1);
        }
        crate::memory::card_budget::upscaler_changed(added);
        memory_around_change();
    }
}

const AFTER_CHANGE: std::time::Duration = std::time::Duration::from_secs(5);

fn memory_around_change() {
    fn used_mb() -> Option<u64> {
        crate::host::made().and_then(|h| h.video_memory()).map(|[_, used, ..]| used >> 20)
    }
    fn alive() -> [u64; 4] {
        [
            CREATED.load(Relaxed).saturating_sub(RELEASED.load(Relaxed)),
            crate::presentation::upscale::fsr::contexts_alive(),
            crate::presentation::upscale::xess::contexts_alive(),
            crate::presentation::framegen::dlssfg::features_alive(),
        ]
    }
    let before = used_mb();
    let [dlss, fsr, xess, fg] = alive();
    let (started, finished) = crate::host::submissions();
    let generation = crate::presentation::framegen::dlssfg::lists_in_flight();
    tracing::info!(
        used_mb = ?before,
        dlss_features = dlss,
        fsr_contexts = fsr,
        xess_contexts = xess,
        fg_features = fg,
        submissions_in_flight = started.saturating_sub(finished),
        waiting_for_a_submission = crate::host::retired_waiting(),
        generation_lists_in_flight = ?generation.map(|g| g.0),
        held_for_generation_lists = ?generation.map(|g| g.1),
        "upscaler: card memory at the change (this process's, before the title makes its targets anew)"
    );
    let later = std::thread::Builder::new().name("coroq-upscaler-memory".into()).spawn(move || {
        std::thread::sleep(AFTER_CHANGE);
        let after = used_mb();
        let [dlss, fsr, xess, fg] = alive();
        let change = before.zip(after).map(|(b, a)| a as i64 - b as i64);
        tracing::info!(
            before_mb = ?before,
            after_mb = ?after,
            change_mb = ?change,
            dlss_features = dlss,
            fsr_contexts = fsr,
            xess_contexts = xess,
            fg_features = fg,
            "upscaler: card memory {} s after the change",
            AFTER_CHANGE.as_secs()
        );
    });
    if let Err(e) = later {
        tracing::warn!(error = %e, "upscaler: the card memory after the change is not said");
    }
}

pub fn answers() -> bool {
    if precedence() && NOT_USED.get().is_some() {
        return false;
    }
    upscaler_of(taken()) != OWN
}

pub fn title_sizes_its_render() -> bool {
    precedence() && (NOT_USED.get().is_some() || selection(taken()) == OWN)
}

fn mode_for(picked: u32, caps: u8, taken: u64) -> u32 {
    match picked {
        7 if selection(taken) == series_s::TAA => 6,
        6 if caps & 0x40 != 0 && upscaler_of(taken) != OWN => 7,
        _ => picked,
    }
}

pub fn answer_mode(picked: u32, caps: u8) -> u32 {
    if (picked == 6 && caps & 0x40 != 0) || (picked == 7 && series_s::enabled()) {
        mode_for(picked, caps, taken())
    } else {
        picked
    }
}

static START_LINE: std::sync::Once = std::sync::Once::new();

fn report_off(reason: impl FnOnce() -> String) {
    START_LINE.call_once(|| {
        let requested = ASKED_UPSCALER.load(Relaxed);
        if let Some(replaced) = title_aa_in_place_of() {
            say_title_aa(replaced);
            println!("dlss           super resolution off: the title's own temporal anti-aliasing");
            return;
        }
        if matches!(requested, DLSS | FSR | XESS) {
            tracing::warn!("graphics: upscaler={} not applied: {}", name(requested), reason());
        }
        println!("dlss           super resolution off");
    });
}

pub fn report_start() {
    road_moire::start();
    precedence();
    tracing::info!(
        "upscaler: COROQ_S_TITLE_AA={}",
        u8::from(series_s::enabled())
    );
    let active = NOT_USED.get().is_none() && on();
    let asked = ASKED_UPSCALER.load(Relaxed);
    if active && matches!(asked, DLSS | FSR | XESS) && !ready(asked) {
        tracing::warn!(
            "graphics: upscaler={} not applied: {}; {} answers in its place, as Series S has no other",
            name(asked),
            unavailable(asked).unwrap_or("not readied"),
            name(upscaler())
        );
    }
    if !active {
        report_off(status);
    } else if in_the_consoles_place() {
        let by = name(upscaler());
        println!(
            "dlss           upscaler off on Series S: {by} answers in the console's FidelityFX upscaler's place, at the \
             title's own render scale (COROQ_S_FALLBACK=nis: NVIDIA Image Scaling, without anti-aliasing)"
        );
        tracing::info!("graphics: upscaler=off on Series S: {by} answers in the console's FidelityFX upscaler's place");
    } else if for_frame_generation() {
        let by = if upscaler() == FSR {
            "FSR at the title's own render scale"
        } else {
            "DLSS at the title's own render scale"
        };
        println!("dlss           upscaler off with frame generation on: {by} answers the title's upscaler for frame generation's depth and motion vectors");
        tracing::info!("graphics: upscaler=off with frame_generation: {by} answers in place of the title's own upscaler");
    } else if dlaa_held() {
        let most = most_scale() * 100.0;
        println!("dlss           render size held at {most:.0} % of the output");
        tracing::warn!(
            asked = f32::from_bits(ASKED_SCALE.load(Relaxed)),
            "graphics: upscaler_mode not applied as asked: the render size is held at {most:.0} % of the output, past \
             which the title's tiled passes break up"
        );
    }
    start::then(|_| crate::presentation::framegen::dlssfg::report_start(NOT_USED.get().is_none() && on()));
}

pub fn render_size(width: i32, height: i32) -> (i32, i32) {
    if width > 0 && height > 0 {
        crate::submission::indirect::note_output([width as u32, height as u32]);
    }
    let taken = taken();
    let (w, h) = sized(width, height, held(f32::from_bits(taken as u32), width, height, upscaler_of(taken)), grid());
    if width > 0 && height > 0 && on() {
        START_LINE.call_once(|| {
            let mode = mode_word(perf_quality(w as f32 / width as f32));
            let backend = match upscaler() {
                FSR => "fsr",
                XESS => "xess",
                _ => "dlss",
            };
            println!("{backend:<15}super resolution on ({mode}), render {w}x{h}, output {width}x{height}");
        });
    }
    (w, h)
}

fn sized(width: i32, height: i32, scale: f32, grid: i32) -> (i32, i32) {
    let side = |output: i32| {
        if grid <= 1 || scale >= 1.0 {
            return ((scale * output as f32) as i32).clamp(1, output.max(1));
        }
        let lines = (f64::from(output) * f64::from(scale) / f64::from(grid) + 0.5).floor() as i32;
        lines.min(output / grid).max(1) * grid
    };
    (side(width), side(height))
}

pub fn render_size_asked(width: i32, height: i32) -> (i32, i32) {
    let packed = match TAKEN.load(Relaxed) {
        NOT_TAKEN => asked_for(),
        taken => taken,
    };
    if precedence() && upscaler_of(packed) == OWN && width > 0 && height > 0 {
        let [w, h] = own_render_for([width as u32, height as u32]);
        return (w as i32, h as i32);
    }
    sized(width, height, held(f32::from_bits(packed as u32), width, height, upscaler_of(packed)), grid())
}

pub fn render_size_after_reset() -> [u32; 2] {
    let [width, height] = output_size().map(|side| side.clamp(1, i32::MAX as u32) as i32);
    let packed = if guard_native_resets() { in_force() } else { asked_for() };
    if precedence() && upscaler_of(packed) == OWN {
        return own_render_for([width as u32, height as u32]).map(|side| side.max(1));
    }
    let scale = held(f32::from_bits(packed as u32), width, height, upscaler_of(packed));
    let (w, h) = sized(width, height, scale, grid());
    [w.max(1) as u32, h.max(1) as u32]
}

pub(crate) fn render_size_chosen() -> [u32; 2] {
    let output = output_size();
    if own_asked() {
        return own_render_for(output).map(|side| side.max(1));
    }
    let [width, height] = output.map(|side| side.clamp(1, i32::MAX as u32) as i32);
    let scale = held(f32::from_bits(ASKED_SCALE.load(Relaxed)), width, height, ASKED_UPSCALER.load(Relaxed));
    let (w, h) = sized(width, height, scale, grid());
    [w.max(1) as u32, h.max(1) as u32]
}

pub fn render_size_for(width: i32, height: i32, scale: f32) -> (i32, i32) {
    render_size_by(upscaler(), width, height, scale)
}

pub fn render_size_by(upscaler: u32, width: i32, height: i32, scale: f32) -> (i32, i32) {
    sized(width, height, held(scale, width, height, upscaler), grid())
}

fn held(scale: f32, width: i32, height: i32, upscaler: u32) -> f32 {
    let least = if upscaler == XESS { crate::presentation::upscale::xess::LEAST_SCALE } else { 0.0 };
    scale.min(most_scale_for(width, height)).max(least)
}

const FFX_OK: u32 = 0;
const FFX_ERROR: u32 = 1;
const FFX_UNKNOWN_DESCTYPE: u32 = 2;
const FFX_PARAMETER: u32 = 6;
const CREATE_UPSCALE: u64 = 0x0001_0000;
const DISPATCH_UPSCALE: u64 = 0x0001_0001;
const QUERY_PHASE_COUNT: u64 = 0x0001_0004;
const QUERY_JITTER_OFFSET: u64 = 0x0001_0005;
const QUERY_GPU_MEMORY: u64 = 0x0001_0008;
pub(super) const FFX_HDR: u32 = 1 << 0;
pub(super) const FFX_DISPLAY_RESOLUTION_MV: u32 = 1 << 1;
pub(super) const FFX_MV_JITTERED: u32 = 1 << 2;
pub(super) const FFX_DEPTH_INVERTED: u32 = 1 << 3;
pub(super) const FFX_AUTO_EXPOSURE: u32 = 1 << 5;

const NGX_VERSION_API: u32 = 0x15;
const NGX_ENGINE_CUSTOM: i32 = 0;
const NGX_FEATURE_SUPER_SAMPLING: i32 = 1;
const DLSS_IS_HDR: i32 = 1 << 0;
const DLSS_MV_LOW_RES: i32 = 1 << 1;
const DLSS_MV_JITTERED: i32 = 1 << 2;
const DLSS_DEPTH_INVERTED: i32 = 1 << 3;
const DLSS_AUTO_EXPOSURE: i32 = 1 << 6;
const PRESET_F: u32 = 6;
const PRESET_K: u32 = 11;
const PRESET_L: u32 = 12;
const PRESET_M: u32 = 13;
pub const PRESET_RECOMMENDED: u32 = u32::MAX;

pub(crate) fn succeeded(result: u32) -> bool {
    result & 0xFFF0_0000 != 0xBAD0_0000
}

type InitProjectId = unsafe extern "C" fn(
    project: *const u8,
    engine: i32,
    engine_version: *const u8,
    data_path: *const u16,
    device: *mut c_void,
    version: u32,
    info: *const CommonInfo,
) -> u32;
pub(crate) type GetParams = unsafe extern "C" fn(out: *mut *mut Params) -> u32;
pub(crate) type DestroyParams = unsafe extern "C" fn(params: *mut Params) -> u32;
pub(crate) type CreateFeature =
    unsafe extern "C" fn(list: *mut c_void, feature: i32, params: *mut Params, handle: *mut *mut c_void) -> u32;
pub(crate) type EvaluateFeature =
    unsafe extern "C" fn(list: *mut c_void, handle: *const c_void, params: *const Params, progress: *const c_void) -> u32;
pub(crate) type ReleaseFeature = unsafe extern "C" fn(handle: *mut c_void) -> u32;
type LogCallback = unsafe extern "C" fn(message: *const u8, level: u32, feature: i32);

#[repr(C)]
struct CommonInfo {
    paths: *const *const u16,
    path_count: u32,
    internal: *mut c_void,
    log: Option<LogCallback>,
    log_level: u32,
    other_sinks_off: bool,
}

#[repr(C)]
pub(crate) struct Params {
    vtable: *const usize,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Layout {
    set_u32: usize,
    set_i32: usize,
    set_f32: usize,
    set_d3d12: usize,
    set_pointer: usize,
    get_pointer: usize,
    get_u32: usize,
    get_i32: usize,
    get_f32: usize,
    name: &'static str,
}

pub(crate) const LAYOUTS: [Layout; 2] = [
    Layout {
        set_u32: 4,
        set_i32: 3,
        set_f32: 6,
        set_d3d12: 1,
        set_pointer: 0,
        get_pointer: 8,
        get_u32: 12,
        get_i32: 11,
        get_f32: 14,
        name: "overloads in reverse order",
    },
    Layout {
        set_u32: 3,
        set_i32: 4,
        set_f32: 1,
        set_d3d12: 6,
        set_pointer: 7,
        get_pointer: 15,
        get_u32: 11,
        get_i32: 12,
        get_f32: 9,
        name: "overloads in declared order",
    },
];

#[derive(Clone, Copy)]
pub(crate) struct Map {
    pub(crate) params: *mut Params,
    pub(crate) layout: Layout,
}

impl Map {
    fn slot(&self, index: usize) -> usize {
        unsafe { (*self.params).vtable.add(index).read() }
    }

    pub(crate) fn set_u32(&self, name: &std::ffi::CStr, value: u32) {
        let f: unsafe extern "C" fn(*mut Params, *const u8, u32) =
            unsafe { std::mem::transmute(self.slot(self.layout.set_u32)) };
        unsafe { f(self.params, name.as_ptr().cast(), value) };
    }

    pub(crate) fn set_i32(&self, name: &std::ffi::CStr, value: i32) {
        let f: unsafe extern "C" fn(*mut Params, *const u8, i32) =
            unsafe { std::mem::transmute(self.slot(self.layout.set_i32)) };
        unsafe { f(self.params, name.as_ptr().cast(), value) };
    }

    pub(crate) fn set_f32(&self, name: &std::ffi::CStr, value: f32) {
        let f: unsafe extern "C" fn(*mut Params, *const u8, f32) =
            unsafe { std::mem::transmute(self.slot(self.layout.set_f32)) };
        unsafe { f(self.params, name.as_ptr().cast(), value) };
    }

    pub(crate) fn set_resource(&self, name: &std::ffi::CStr, value: *mut c_void) {
        let f: unsafe extern "C" fn(*mut Params, *const u8, *mut c_void) =
            unsafe { std::mem::transmute(self.slot(self.layout.set_d3d12)) };
        unsafe { f(self.params, name.as_ptr().cast(), value) };
    }

    pub(crate) fn set_pointer(&self, name: &std::ffi::CStr, value: *const c_void) {
        let f: unsafe extern "C" fn(*mut Params, *const u8, *const c_void) =
            unsafe { std::mem::transmute(self.slot(self.layout.set_pointer)) };
        unsafe { f(self.params, name.as_ptr().cast(), value) };
    }

    fn get(&self, index: usize, name: &std::ffi::CStr) -> Option<u64> {
        let mut out = 0u64;
        let f: unsafe extern "C" fn(*const Params, *const u8, *mut u64) -> u32 =
            unsafe { std::mem::transmute(self.slot(index)) };
        let result = unsafe { f(self.params, name.as_ptr().cast(), &mut out) };
        succeeded(result).then_some(out)
    }

    pub(crate) fn get_i32(&self, name: &std::ffi::CStr) -> Option<i32> {
        self.get(self.layout.get_i32, name).map(|v| v as u32 as i32)
    }

    pub(crate) fn get_u32(&self, name: &std::ffi::CStr) -> Option<u32> {
        self.get(self.layout.get_u32, name).map(|v| v as u32)
    }

    pub(crate) fn get_pointer(&self, name: &std::ffi::CStr) -> Option<usize> {
        self.get(self.layout.get_pointer, name).map(|v| v as usize).filter(|&v| v != 0)
    }
}

pub(crate) struct Ngx {
    pub(crate) capability: GetParams,
    pub(crate) allocate: GetParams,
    pub(crate) destroy: DestroyParams,
    pub(crate) create: CreateFeature,
    pub(crate) evaluate: EvaluateFeature,
    pub(crate) release: ReleaseFeature,
    pub(crate) layout: Layout,
    pub(crate) searched: Vec<String>,
    preset: u32,
    negate_jitter: bool,
}

unsafe impl Send for Ngx {}
unsafe impl Sync for Ngx {}

static NGX: OnceLock<Ngx> = OnceLock::new();

pub(crate) fn ngx() -> Option<&'static Ngx> {
    start::settle();
    NGX.get()
}

#[cfg(test)]
impl Ngx {
    pub(crate) fn for_test(
        [capability, allocate]: [GetParams; 2],
        destroy: DestroyParams,
        create: CreateFeature,
        evaluate: EvaluateFeature,
        release: ReleaseFeature,
    ) -> &'static Ngx {
        NGX.get_or_init(|| Ngx {
            capability,
            allocate,
            destroy,
            create,
            evaluate,
            release,
            layout: LAYOUTS[0],
            searched: Vec::new(),
            preset: 0,
            negate_jitter: false,
        })
    }
}

pub(crate) use super::ngx_lock::lock;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub(crate) fn core_folders() -> Vec<String> {
    [
        (r"SYSTEM\CurrentControlSet\Services\nvlddmkm\Parameters\NGXCore", "NGXPath"),
        (r"SYSTEM\CurrentControlSet\Services\nvlddmkm\NGXCore", "NGXPath"),
        (r"SOFTWARE\NVIDIA Corporation\Global\NGXCore", "FullPath"),
    ]
    .into_iter()
    .filter_map(|(key, value)| registry_text(key, value))
    .collect()
}

pub(crate) fn registry_text(key: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let key = wide(key);
    let value = wide(value);
    let mut buffer = vec![0u16; 1024];
    let mut bytes = (buffer.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..len]))
}

fn load_core() -> Result<(usize, String), String> {
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
    let mut tried = Vec::new();
    let named = core_folders().into_iter().map(|folder| format!(r"{}\_nvngx.dll", folder.trim_end_matches('\\')));
    for path in named.chain(["_nvngx.dll".to_owned(), "nvngx.dll".to_owned()]) {
        let w = wide(&path);
        let module = unsafe { LoadLibraryW(w.as_ptr()) };
        if !module.is_null() {
            return Ok((module as usize, path));
        }
        tried.push(path);
    }
    Err(format!("no NGX core ({})", tried.join(", ")))
}

fn export(module: usize, name: &std::ffi::CStr) -> Result<usize, String> {
    use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
    match unsafe { GetProcAddress(module as _, name.as_ptr().cast()) } {
        Some(f) => Ok(f as usize),
        None => Err(format!("the NGX core has no {}", name.to_string_lossy())),
    }
}

unsafe extern "C" fn ngx_log(message: *const u8, _level: u32, _feature: i32) {
    if message.is_null() {
        return;
    }
    let text = unsafe { std::ffi::CStr::from_ptr(message.cast()) };
    tracing::debug!("NGX: the library says: {}", text.to_string_lossy().trim_end());
}

fn probe(allocate: GetParams, destroy: DestroyParams) -> Option<Layout> {
    for layout in LAYOUTS {
        let mut params = std::ptr::null_mut();
        if !succeeded(unsafe { allocate(&mut params) }) || params.is_null() {
            return None;
        }
        let map = Map { params, layout };
        map.set_u32(c"coroq.probe.u32", 0x1234_5678);
        map.set_f32(c"coroq.probe.f32", 2.5);
        let whole = map.get_u32(c"coroq.probe.u32") == Some(0x1234_5678)
            && map.get(layout.get_f32, c"coroq.probe.f32").map(|v| v as u32) == Some(2.5f32.to_bits());
        unsafe { destroy(params) };
        if whole {
            return Some(layout);
        }
    }
    None
}

static LAUNCHER_PRESET: OnceLock<u32> = OnceLock::new();

pub fn configure_launcher(preset: Option<u32>) {
    if preset.is_some() && std::env::var_os("COROQ_DLSS_PRESET").is_some() {
        tracing::warn!("graphics: dlss_preset not applied: overridden by COROQ_DLSS_PRESET");
    }
    let _ = LAUNCHER_PRESET.set(preset.unwrap_or(0));
}

pub(crate) fn launcher_preset_word() -> &'static str {
    match LAUNCHER_PRESET.get().copied().unwrap_or(0) {
        PRESET_RECOMMENDED => "recommended",
        10 => "j",
        11 => "k",
        12 => "l",
        13 => "m",
        _ => "default",
    }
}

pub fn launcher_backend_missing() -> bool {
    LAUNCHER_PRESET.get().is_some() && matches!(ASKED_UPSCALER.load(Relaxed), DLSS | FSR | XESS) && asked_upscaler() == OWN
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    Environment,
    Launcher,
    Card(Tier),
    Table,
    Engine,
}

impl Why {
    fn said(self) -> String {
        match self {
            Why::Environment => "set by COROQ_DLSS_PRESET".to_owned(),
            Why::Launcher => "the launcher's choice".to_owned(),
            Why::Card(tier) => format!(
                "the default on this card ({}): K in every mode, as M costs an RTX 20 or 30 (no FP8) \
                 about a fifth of its frames",
                tier.word()
            ),
            Why::Table => {
                "the launcher's default: NVIDIA's table for the mode (K in DLAA, Quality and Balanced, M in Performance, \
                 L in Ultra Performance)"
                    .to_owned()
            }
            Why::Engine => {
                "no launcher file: the table by mode (K in DLAA, Quality and Balanced, M in Performance, L in Ultra \
                 Performance)"
                    .to_owned()
            }
        }
    }
}

fn choose(environment: Option<&str>, launcher: Option<u32>, card: impl FnOnce() -> Tier) -> (u32, Why) {
    if let Some(v) = environment {
        let v = v.trim();
        let preset = match v.parse::<u32>() {
            Ok(n) => n,
            Err(_) => match v.to_ascii_uppercase().as_bytes() {
                [c @ b'A'..=b'O'] => u32::from(c - b'A') + 1,
                _ => PRESET_M,
            },
        };
        return (preset, Why::Environment);
    }
    if launcher == Some(PRESET_RECOMMENDED) {
        return (0, Why::Table);
    }
    if let Some(n) = launcher.filter(|&n| n != 0) {
        return (n, Why::Launcher);
    }
    match card() {
        tier @ (Tier::Rtx20 | Tier::Rtx30) => (PRESET_K, Why::Card(tier)),
        _ if launcher.is_some() => (0, Why::Table),
        _ => (0, Why::Engine),
    }
}

fn sr_preset_hints(preset: u32) -> [(&'static std::ffi::CStr, u32); 6] {
    let (high, performance, ultra_performance) = if preset == 0 { (PRESET_K, PRESET_M, PRESET_L) } else { (preset, preset, preset) };
    [
        (c"DLSS.Hint.Render.Preset.DLAA", high),
        (c"DLSS.Hint.Render.Preset.UltraQuality", high),
        (c"DLSS.Hint.Render.Preset.Quality", high),
        (c"DLSS.Hint.Render.Preset.Balanced", high),
        (c"DLSS.Hint.Render.Preset.Performance", performance),
        (c"DLSS.Hint.Render.Preset.UltraPerformance", ultra_performance),
    ]
}

fn card() -> Tier {
    if crate::host::made().is_some() { offer::tier() } else { Tier::Unknown }
}

fn chosen() -> (u32, Why) {
    choose(std::env::var("COROQ_DLSS_PRESET").ok().as_deref(), LAUNCHER_PRESET.get().copied(), card)
}

pub(super) fn may_ask_for_the_model(letter: u8) -> bool {
    let (preset, _) = chosen();
    preset == 0 || preset_name(preset).as_bytes() == [letter]
}

pub fn expected_default_preset() -> Option<char> {
    let (preset, why) = chosen();
    expected(preset, why, chosen_mode())
}

pub(crate) fn preset_letter() -> Option<String> {
    if upscaler_of(taken()) != DLSS {
        return None;
    }
    let (preset, why) = chosen();
    match expected(preset, why, chosen_mode()) {
        Some(letter) => Some(letter.to_string()),
        None if preset == 0 => None,
        None => Some(preset_name(preset)),
    }
}

fn expected(preset: u32, why: Why, mode: usize) -> Option<char> {
    match why {
        Why::Card(_) => Some('K'),
        _ if preset == 0 => expected_for_mode(mode),
        _ => None,
    }
}

fn expected_for_mode(mode: usize) -> Option<char> {
    match mode {
        0..=2 => Some('K'),
        3 => Some('M'),
        4 => Some('L'),
        _ => None,
    }
}

fn preset_name(preset: u32) -> String {
    match preset {
        1..=15 => char::from(b'A' + (preset - 1) as u8).to_string(),
        n => n.to_string(),
    }
}

pub(crate) const PROJECT_ID: &std::ffi::CStr = c"6e0c1f52-5b0a-4c1e-9d63-2f1a7c9b4d10";

pub fn prepare() -> Result<String, String> {
    let _zone = coroq_telemetry::zone!("upscaler: prepare");
    let host = crate::host::host().ok_or("no host D3D12 device")?;
    start_ngx(host).inspect_err(|why| crate::presentation::upscale::rr::dlss_refused(why))
}

fn start_ngx(host: &crate::host::Host) -> Result<String, String> {
    let (module, core) = load_core()?;
    let init = export(module, c"NVSDK_NGX_D3D12_Init_ProjectID")?;
    let get_capability = export(module, c"NVSDK_NGX_D3D12_GetCapabilityParameters")?;
    let allocate = export(module, c"NVSDK_NGX_D3D12_AllocateParameters")?;
    let destroy = export(module, c"NVSDK_NGX_D3D12_DestroyParameters")?;
    let create = export(module, c"NVSDK_NGX_D3D12_CreateFeature")?;
    let evaluate = export(module, c"NVSDK_NGX_D3D12_EvaluateFeature")?;
    let release = export(module, c"NVSDK_NGX_D3D12_ReleaseFeature")?;
    let (init, get_capability, allocate, destroy, create, evaluate, release): (
        InitProjectId,
        GetParams,
        GetParams,
        DestroyParams,
        CreateFeature,
        EvaluateFeature,
        ReleaseFeature,
    ) = unsafe {
        (
            std::mem::transmute::<usize, InitProjectId>(init),
            std::mem::transmute::<usize, GetParams>(get_capability),
            std::mem::transmute::<usize, GetParams>(allocate),
            std::mem::transmute::<usize, DestroyParams>(destroy),
            std::mem::transmute::<usize, CreateFeature>(create),
            std::mem::transmute::<usize, EvaluateFeature>(evaluate),
            std::mem::transmute::<usize, ReleaseFeature>(release),
        )
    };
    let model = std::env::var("COROQ_DLSS_PATH").ok().filter(|p| !p.trim().is_empty());
    let searched = search_dirs(model.as_deref());
    super::int8::before_ngx(model.as_deref());
    let paths: &'static [*const u16] = Box::leak(
        searched.iter().map(|p| Box::leak(wide(p).into_boxed_slice()).as_ptr()).collect(),
    );
    let log = std::env::var_os("COROQ_DLSS_LOG").is_some_and(|v| v == "1");
    let info: &'static CommonInfo = Box::leak(Box::new(CommonInfo {
        paths: if paths.is_empty() { std::ptr::null() } else { paths.as_ptr() },
        path_count: paths.len() as u32,
        internal: std::ptr::null_mut(),
        log: log.then_some(ngx_log as LogCallback),
        log_level: u32::from(log),
        other_sinks_off: false,
    }));
    let data = wide(&std::env::temp_dir().to_string_lossy());
    let result = crate::diag::start_memory::watch(
        crate::diag::start_memory::Made::Own,
        || "NGX's start (DLSS and its frame generation)".to_owned(),
        || unsafe {
            init(
                PROJECT_ID.as_ptr().cast(),
                NGX_ENGINE_CUSTOM,
                c"1.0".as_ptr().cast(),
                data.as_ptr(),
                host.device.as_raw(),
                NGX_VERSION_API,
                info,
            )
        },
    );
    if !succeeded(result) {
        return Err(format!("NGX init refused ({result:#x}; core {core})"));
    }
    let layout = probe(allocate, destroy).ok_or("NGX's parameter maps have neither known layout")?;
    let mut caps = std::ptr::null_mut();
    let result = unsafe { get_capability(&mut caps) };
    if !succeeded(result) || caps.is_null() {
        return Err(format!("NGX gave no capability parameters ({result:#x})"));
    }
    let map = Map { params: caps, layout };
    let available = map.get_i32(c"SuperSampling.Available");
    let old_driver = map.get_i32(c"SuperSampling.NeedsUpdatedDriver");
    let init_result = map.get_i32(c"SuperSampling.FeatureInitResult");
    let rr_probe = crate::presentation::upscale::rr::Probe {
        available: map.get_i32(c"SuperSamplingDenoising.Available"),
        needs_driver: map.get_i32(c"SuperSamplingDenoising.NeedsUpdatedDriver"),
        min_driver: [
            map.get_i32(c"SuperSamplingDenoising.MinDriverVersionMajor"),
            map.get_i32(c"SuperSamplingDenoising.MinDriverVersionMinor"),
        ],
        init_result: map.get_i32(c"SuperSamplingDenoising.FeatureInitResult"),
        model: crate::presentation::upscale::rr::model_there(),
    };
    unsafe { destroy(caps) };
    if old_driver.is_some_and(|v| v != 0) {
        return Err(refusal::DLSS_OLD_DRIVER.to_owned());
    }
    if available != Some(1) {
        return Err(format!(
            "{} (SuperSampling.Available {available:?}, FeatureInitResult {init_result:?}; model folder {})",
            refusal::DLSS_NOT_HERE,
            model.as_deref().unwrap_or("none: COROQ_DLSS_PATH unset")
        ));
    }
    let (preset, why) = chosen();
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(preset = %preset_name(preset), why = %why.said(), "DLSS: the preset asked for every mode");
    }
    let negate_jitter = std::env::var("COROQ_DLSS_JITTER").as_deref() == Ok("negate");
    let reconstruction = crate::presentation::upscale::rr::probed(&rr_probe);
    tracing::info!("{reconstruction}");
    let _ = NGX.set(Ngx {
        capability: get_capability,
        allocate,
        destroy,
        create,
        evaluate,
        release,
        layout,
        searched: searched.clone(),
        preset,
        negate_jitter,
    });
    Ok(format!(
        "NGX core {core}, model folder {}, preset {}, parameter maps with {}{}",
        model.as_deref().unwrap_or("none (the program's own)"),
        preset_name(preset),
        layout.name,
        if negate_jitter { ", jitter negated (COROQ_DLSS_JITTER=negate)" } else { "" }
    ))
}

fn search_dirs(model: Option<&str>) -> Vec<String> {
    let mut dirs: Vec<String> = model.map(str::to_owned).into_iter().collect();
    let mut add = |dir: Option<std::path::PathBuf>, what: &str| {
        let Some(dir) = dir.map(|d| d.to_string_lossy().into_owned()) else { return };
        if !dirs.iter().any(|d| d.eq_ignore_ascii_case(&dir)) {
            tracing::info!(folder = %dir, "DLSS: NGX also looks for {what} here");
            dirs.push(dir);
        }
    };
    add(
        crate::presentation::framewarp::runtime::runtime().ok().and_then(|r| r.path.parent().map(std::path::Path::to_path_buf)),
        "Frame Warp's runtime",
    );
    add(super::nr::ngx_dir(model).cloned(), "DLSS 5 neural rendering's model");
    dirs
}

const PROBE_RENDER: [u32; 2] = [960, 540];
const PROBE_OUTPUT: [u32; 2] = [1920, 1080];

const PROBE_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

pub fn probe_feature() -> Result<String, String> {
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_FENCE_FLAG_NONE, ID3D12CommandAllocator, ID3D12Fence, ID3D12GraphicsCommandList,
    };
    let _zone = coroq_telemetry::zone!("upscaler: probe DLSS");
    let ngx = ngx().ok_or("NGX is not ready")?;
    let host = crate::host::host().ok_or("no host D3D12 device")?;
    let began = std::time::Instant::now();
    let _held = lock();
    unsafe {
        let allocator: ID3D12CommandAllocator =
            host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).map_err(|e| format!("no allocator ({e})"))?;
        let list: ID3D12GraphicsCommandList = host
            .device
            .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
            .map_err(|e| format!("no list ({e})"))?;
        let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(|e| format!("no fence ({e})"))?;
        let mut params = std::ptr::null_mut();
        let result = (ngx.allocate)(&mut params);
        if !succeeded(result) || params.is_null() {
            let _ = list.Close();
            return Err(format!("NGX gave no parameter map ({result:#x})"));
        }
        let map = Map { params, layout: ngx.layout };
        map.set_u32(c"CreationNodeMask", 1);
        map.set_u32(c"VisibilityNodeMask", 1);
        map.set_u32(c"Width", PROBE_RENDER[0]);
        map.set_u32(c"Height", PROBE_RENDER[1]);
        map.set_u32(c"OutWidth", PROBE_OUTPUT[0]);
        map.set_u32(c"OutHeight", PROBE_OUTPUT[1]);
        map.set_i32(c"PerfQualityValue", perf_quality(PROBE_RENDER[0] as f32 / PROBE_OUTPUT[0] as f32));
        map.set_i32(c"DLSS.Feature.Create.Flags", DLSS_MV_LOW_RES);
        map.set_i32(c"DLSS.Enable.Output.Subrects", 0);
        map.set_i32(c"FreeMemOnReleaseFeature", 1);
        let mut handle = std::ptr::null_mut();
        let made = (ngx.create)(list.as_raw(), NGX_FEATURE_SUPER_SAMPLING, params, &mut handle);
        let closed = list.Close();
        let ran = closed.and_then(|()| host.run_own(&list, &fence, 1));
        let finished = ran.is_ok() && {
            while fence.GetCompletedValue() < 1 && began.elapsed() < PROBE_WAIT {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            fence.GetCompletedValue() >= 1
        };
        if !finished {
            std::mem::forget((allocator, list, fence));
            return Err(format!("its list did not finish on the card in {PROBE_WAIT:?} (made: {made:#x})"));
        }
        if succeeded(made) && !handle.is_null() {
            (ngx.release)(handle);
        }
        (ngx.destroy)(params);
        if let Err(e) = ran {
            return Err(format!("its list did not run ({e})"));
        }
        if !succeeded(made) || handle.is_null() {
            return Err(format!("NGX did not make the feature ({made:#x})"));
        }
    }
    Ok(format!(
        "a feature of {}x{} to {}x{} made, run and let go in {:.0} ms",
        PROBE_RENDER[0],
        PROBE_RENDER[1],
        PROBE_OUTPUT[0],
        PROBE_OUTPUT[1],
        began.elapsed().as_secs_f64() * 1e3
    ))
}

#[derive(Default)]
pub(crate) struct TitleAaPick(AtomicBool);

impl TitleAaPick {
    pub(crate) fn record(
        &self,
        answered: u32,
        replacement: impl FnOnce() -> Option<u32>,
    ) -> Option<u32> {
        let replaced = if answered == 6 { replacement() } else { None };
        self.0.store(replaced.is_some(), Relaxed);
        replaced
    }

    pub(crate) fn active(&self) -> bool {
        self.0.load(Relaxed)
    }
}

pub(crate) static TITLE_AA_PICK: TitleAaPick = TitleAaPick(AtomicBool::new(false));

pub fn mode_picked(picked: u32, answered: u32) {
    if answered != 7 {
        report_off(|| format!("the title selected mode {answered}"));
    }
    if let Some(replaced) = TITLE_AA_PICK.record(answered, title_aa_in_place_of) {
        say_title_aa(replaced);
        if replaced == DLSS {
            road_moire::title_aa();
        }
    }
    static SAID: AtomicBool = AtomicBool::new(false);
    if picked != answered && !SAID.swap(true, Relaxed) {
        if answered == 6 {
            tracing::info!(picked, answered, "upscaler: Series S temporal fallback selected");
        } else {
            tracing::debug!(picked, answered, "upscaler: the title's mode pick changed");
        }
    }
    FORCED.fetch_add(u64::from(picked != answered), Relaxed);
}

struct Feature {
    handle: usize,
    params: usize,
    kind: Kind,
    render: [u32; 2],
    output: [u32; 2],
    quality: i32,
    model: u32,
    auto_exposure: bool,
    ahead: bool,
    history: history::History,
    lighting: lighting::Filter,
    continuity: super::continuity::Continuity,
    answers: AtomicU64,
    asked_again: AtomicBool,
}

impl Feature {
    fn called_again(
        self: &Arc<Feature>,
        ngx: &'static Ngx,
        answer: u64,
        motion_scale: [f32; 2],
        frame_delta: f32,
        matrices: Option<crate::presentation::upscale::rr::Matrices>,
        seen: Option<super::middle_motion::Seen>,
    ) -> crate::host::middle::Call {
        let feature = self.clone();
        Box::new(move |list, asked| {
            let Some(_held) = super::ngx_lock::lock_if_free() else { return not_made(Because::Held) };
            if feature.answers.load(Relaxed) != answer {
                return not_made(Because::Answered);
            }
            let map = Map { params: feature.params as *mut Params, layout: ngx.layout };
            let exact = seen.as_ref().and_then(|seen| seen.exact(list, asked.share, &asked.camera));
            if let Some(vectors) = &exact {
                map.set_resource(c"MotionVectors", vectors.as_raw());
            }
            let share = if exact.is_some() { 1.0 } else { asked.share };
            map.set_f32(c"MV.Scale.X", motion_scale[0] * share);
            map.set_f32(c"MV.Scale.Y", motion_scale[1] * share);
            map.set_f32(c"FrameTimeDeltaInMsec", frame_delta * asked.by);
            map.set_i32(c"Reset", 0);
            let seen = matrices.as_ref().map(|of| (of.world_to_view_after(&asked.camera), of.view_to_clip_after(&asked.camera)));
            if let Some((world_to_view, view_to_clip)) = &seen {
                map.set_pointer(c"WorldToViewMatrix", world_to_view.as_ptr().cast());
                map.set_pointer(c"ViewToClipMatrix", view_to_clip.as_ptr().cast());
            }
            let result = unsafe { (ngx.evaluate)(list.as_raw(), feature.handle as *const c_void, map.params, std::ptr::null()) };
            feature.answers.fetch_add(1, Relaxed);
            feature.asked_again.store(succeeded(result), Relaxed);
            succeeded(result)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Super,
    Reconstruction,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Super => "Super Resolution",
            Kind::Reconstruction => "Ray Reconstruction",
        }
    }

    fn asked_again(self) -> bool {
        crate::host::middle::upscaled_too(match self {
            Kind::Super => "dlss",
            Kind::Reconstruction => "dlss-rr",
        })
    }
}

impl Drop for Feature {
    fn drop(&mut self) {
        let Some(ngx) = NGX.get() else { return };
        let (handle, params) = (self.handle, self.params);
        super::ngx_lock::release(move || {
            unsafe {
                let result = (ngx.release)(handle as *mut c_void);
                if !succeeded(result) {
                    tracing::warn!(result = format_args!("{result:#x}"), "DLSS: a feature could not be released");
                }
                (ngx.destroy)(params as *mut Params);
            }
            RELEASED.fetch_add(1, Relaxed);
        });
    }
}

type AskedOf = ([u32; 2], [u32; 2], bool, Kind);

struct Context {
    recovery: super::recovery::Recovery,
    flags: u32,
    max_render: [u32; 2],
    max_upscale: [u32; 2],
    feature: Mutex<Option<Arc<Feature>>>,
    spare: Mutex<Option<Arc<Feature>>>,
    ahead: super::ahead::Ahead<Feature>,
    refused: Mutex<Option<(AskedOf, Rest)>>,
    dispatches: AtomicU64,
    idle: Mutex<spare::Idle>,
    remake: Mutex<spare::Remake>,
    fsr: Option<crate::presentation::upscale::fsr::Context>,
    xess: Option<crate::presentation::upscale::xess::Context>,
    spatial: bool,
}

impl Context {
    fn answered_by(&self) -> &'static str {
        match (self.spatial, &self.fsr, &self.xess) {
            (true, ..) => "NIS",
            (_, Some(_), _) => "FSR",
            (_, _, Some(_)) => "XeSS",
            _ => "DLSS",
        }
    }

    fn by_dlss(&self) -> bool {
        self.fsr.is_none() && self.xess.is_none() && !self.spatial
    }
}

static CREATED: AtomicU64 = AtomicU64::new(0);
static DLSS_CONTEXTS: AtomicU64 = AtomicU64::new(0);
static RELEASED: AtomicU64 = AtomicU64::new(0);
static FORCED: AtomicU64 = AtomicU64::new(0);
static EVALUATED: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);
static RESETS: AtomicU64 = AtomicU64::new(0);
static SKIPPED: AtomicU64 = AtomicU64::new(0);
static NO_EXPOSURE: AtomicU64 = AtomicU64::new(0);
static QUERIES: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static SIZES: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
static RENDER_WIDTHS: [AtomicU32; 2] = [AtomicU32::new(u32::MAX), AtomicU32::new(0)];

pub(crate) fn evaluated() -> u64 {
    EVALUATED.load(Relaxed)
}

pub(crate) fn chosen_mode() -> usize {
    if chosen_custom().is_some() {
        return 5;
    }
    match perf_quality(f32::from_bits(in_force() as u32)) {
        5 => 0,
        2 => 1,
        1 => 2,
        0 => 3,
        _ => 4,
    }
}

pub(crate) fn chosen_custom() -> Option<u32> {
    CUSTOM.load(Relaxed).then(|| (f32::from_bits(in_force() as u32) * 100.0).round() as u32)
}

pub(crate) fn last_sizes() -> Option<([u32; 4], bool)> {
    let sizes = SIZES.each_ref().map(|v| v.load(Relaxed));
    let [least, most] = RENDER_WIDTHS.each_ref().map(|v| v.load(Relaxed));
    (sizes[0] > 0 && sizes[2] > 0).then_some((sizes, least < most))
}
static REACTIVE_GIVEN: AtomicU64 = AtomicU64::new(0);

const JITTER_WINDOW: u32 = 600;

const RESET_RUNS_SAID: u32 = 64;

#[derive(Clone, Copy, Debug, PartialEq)]
struct JitterSpan {
    range: [f32; 4],
    dispatches: u32,
    still: u32,
    resets: u32,
    reset_runs: u32,
    longest_run: u32,
    run: u32,
}

impl JitterSpan {
    const fn new() -> Self {
        Self {
            range: [f32::MAX, f32::MIN, f32::MAX, f32::MIN],
            dispatches: 0,
            still: 0,
            resets: 0,
            reset_runs: 0,
            longest_run: 0,
            run: 0,
        }
    }

    fn add(&mut self, jitter: [f32; 2], reset: bool) -> (Option<u32>, Option<JitterSpan>) {
        let r = &mut self.range;
        *r = [r[0].min(jitter[0]), r[1].max(jitter[0]), r[2].min(jitter[1]), r[3].max(jitter[1])];
        self.dispatches += 1;
        self.still += u32::from(jitter == [0.0, 0.0]);
        let mut ended = None;
        if reset {
            self.resets += 1;
            self.reset_runs += u32::from(self.run == 0);
            self.run += 1;
            self.longest_run = self.longest_run.max(self.run);
        } else if self.run > 0 {
            ended = Some(self.run);
            self.run = 0;
        }
        if self.dispatches < JITTER_WINDOW {
            return (ended, None);
        }
        let full = *self;
        *self = Self { run: self.run, ..Self::new() };
        (ended, Some(full))
    }
}

fn jitter_line(jitter: [f32; 2], reset: bool) {
    static SPAN: Mutex<JitterSpan> = Mutex::new(JitterSpan::new());
    static RUNS_SAID: AtomicU32 = AtomicU32::new(0);
    let (ended, full) = SPAN.lock().unwrap_or_else(|e| e.into_inner()).add(jitter, reset);
    if let Some(run) = ended
        && RUNS_SAID.fetch_add(1, Relaxed) < RESET_RUNS_SAID
    {
        tracing::info!(
            frame = crate::submission::frame::current(),
            dispatches = run,
            "upscaler: a run of history resets the title asked has ended (dispatches: those in the run, in a row; \
             frame: the one whose dispatch asked none again; the first {RESET_RUNS_SAID} runs are said, the others \
             are counted in the jitter line)"
        );
    }
    if let Some(s) = full {
        tracing::info!(
            x = format_args!("{:.3}..{:.3}", s.range[0], s.range[1]),
            y = format_args!("{:.3}..{:.3}", s.range[2], s.range[3]),
            none = s.still,
            dispatches = s.dispatches,
            resets = s.resets,
            reset_runs = s.reset_runs,
            longest_reset_run = s.longest_run,
            frame = crate::submission::frame::current(),
            reactive_masks = REACTIVE_GIVEN.swap(0, Relaxed),
            "upscaler: the jitter the title passed over its last dispatches (none: those that passed 0 0; resets: \
             those that asked a history reset, in reset_runs runs in a row begun here; reactive masks: those whose \
             reactive mask went to DLSS)"
        );
    }
}

static JITTER: Mutex<Option<[f32; 4]>> = Mutex::new(None);
#[cfg(feature = "diagnostics")]
static PRE_EXPOSURE: Mutex<Option<([f32; 2], u64)>> = Mutex::new(None);

#[cfg(feature = "diagnostics")]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Asked {
    resources: [usize; 5],
    sizes: [u32; 4],
    reset: bool,
    sound: [bool; 2],
}

#[cfg(feature = "diagnostics")]
fn asked(now: Asked, pre_exposure: f32, frame_ms: f32) {
    static LAST: Mutex<Option<Asked>> = Mutex::new(None);
    static SAID: AtomicU64 = AtomicU64::new(0);
    {
        let mut p = PRE_EXPOSURE.lock().unwrap_or_else(|e| e.into_inner());
        let p = p.get_or_insert(([f32::MAX, f32::MIN], 0));
        if pre_exposure.is_finite() {
            p.0 = [p.0[0].min(pre_exposure), p.0[1].max(pre_exposure)];
        } else {
            p.1 += 1;
        }
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if *last == Some(now) {
        return;
    }
    let first = last.is_none();
    *last = Some(now);
    drop(last);
    if first || SAID.fetch_add(1, Relaxed) >= 200 {
        return;
    }
    let [colour, depth, vectors, exposure, output] = now.resources;
    tracing::debug!(
        frame = crate::submission::frame::current(),
        colour = format_args!("{colour:#x}"),
        depth = format_args!("{depth:#x}"),
        motion_vectors = format_args!("{vectors:#x}"),
        exposure = format_args!("{exposure:#x}"),
        output = format_args!("{output:#x}"),
        render = format_args!("{}x{}", now.sizes[0], now.sizes[1]),
        upscale = format_args!("{}x{}", now.sizes[2], now.sizes[3]),
        reset = now.reset,
        pre_exposure,
        frame_ms,
        "upscaler: a dispatch asks other than the one before it"
    );
}

fn header_type(desc: *const u8) -> u64 {
    unsafe { desc.cast::<u64>().read_unaligned() }
}

fn read<T: Copy>(desc: *const u8, offset: usize) -> T {
    unsafe { desc.add(offset).cast::<T>().read_unaligned() }
}

#[cfg(test)]
pub(crate) fn made_within(ctx: *mut c_void, patience: std::time::Duration) -> bool {
    let ctx = unsafe { &*ctx.cast::<Context>() };
    ctx.ahead.ends_within(patience) && ctx.xess.as_ref().is_none_or(|xess| xess.made_within(patience)) && !making()
}

pub extern "system" fn create_context(context: *mut *mut c_void, desc: *const u8, _alloc: *const c_void) -> u32 {
    let _zone = coroq_telemetry::zone!("upscaler: create context");
    if context.is_null() || desc.is_null() {
        return FFX_PARAMETER;
    }
    if header_type(desc) != CREATE_UPSCALE {
        once_unknown("create", header_type(desc));
        return FFX_UNKNOWN_DESCTYPE;
    }
    match upscaler_of(taken()) {
        DLSS if start::goes_on_meanwhile() => {}
        OWN | DLSS => start::settle(),
        _ => {}
    }
    let upscaler = match upscaler_of(taken()) {
        _ if SPATIAL.load(Relaxed) => NIS,
        OWN => if xess_first() { [DLSS, XESS, FSR] } else { [DLSS, FSR, XESS] }.into_iter().find(|&u| ready(u)).unwrap_or(DLSS),
        u => u,
    };
    let (fsr, code) = match upscaler {
        FSR => {
            let (fsr, code) = crate::presentation::upscale::fsr::create(desc);
            (Some(fsr), code)
        }
        _ => (None, FFX_OK),
    };
    let xess = (upscaler == XESS).then(crate::presentation::upscale::xess::Context::new);
    DLSS_CONTEXTS.fetch_add(1, Relaxed);
    let mut ctx = Context {
        recovery: super::recovery::Recovery::default(),
        flags: read(desc, 0x10),
        max_render: [read(desc, 0x14), read(desc, 0x18)],
        max_upscale: [read(desc, 0x1C), read(desc, 0x20)],
        feature: Mutex::new(None),
        spare: Mutex::new(None),
        ahead: super::ahead::Ahead::of("DLSS"),
        refused: Mutex::new(None),
        dispatches: AtomicU64::new(0),
        idle: Mutex::new(spare::Idle::default()),
        remake: Mutex::new(spare::Remake::default()),
        fsr,
        xess,
        spatial: upscaler == NIS,
    };
    tracing::info!(
        upscaler = name(upscaler),
        flags = format_args!("{:#x}", ctx.flags),
        hdr = ctx.flags & FFX_HDR != 0,
        depth_inverted = ctx.flags & FFX_DEPTH_INVERTED != 0,
        auto_exposure = ctx.flags & FFX_AUTO_EXPOSURE != 0,
        max_render = format_args!("{}x{}", ctx.max_render[0], ctx.max_render[1]),
        max_upscale = format_args!("{}x{}", ctx.max_upscale[0], ctx.max_upscale[1]),
        "upscaler: the title made its FidelityFX context"
    );
    RENDER_WIDTHS[0].store(u32::MAX, Relaxed);
    RENDER_WIDTHS[1].store(0, Relaxed);
    MASKS_READ.store(true, Relaxed);
    if !ctx.spatial {
        CONTEXT_FLAGS.store(ctx.flags, Relaxed);
        CONTEXT_RENDER.store(both(ctx.max_render), Relaxed);
        CONTEXT_UPSCALE.store(both(ctx.max_upscale), Relaxed);
    }
    crate::presentation::upscale::sharpen::prewarm_in_background(upscaler, ctx.flags & FFX_HDR != 0);
    if let Some(xess) = &ctx.xess {
        xess.begin(ctx.flags);
    }
    let generation_follows = ctx.by_dlss() && ahead::begin(&mut ctx);
    if !generation_follows && !ctx.spatial {
        crate::presentation::framegen::dlssfg::make_for_apart(ctx.max_render);
    }
    unsafe { context.write(Box::into_raw(Box::new(ctx)).cast()) };
    code
}

static CONTEXT_FLAGS: AtomicU32 = AtomicU32::new(0);
static CONTEXT_RENDER: AtomicU64 = AtomicU64::new(0);
static CONTEXT_UPSCALE: AtomicU64 = AtomicU64::new(0);

fn both([width, height]: [u32; 2]) -> u64 {
    (u64::from(width) << 32) | u64::from(height)
}

fn sides(both: &AtomicU64) -> Option<[u32; 2]> {
    let v = both.load(Relaxed);
    (v != 0).then_some([(v >> 32) as u32, v as u32])
}

pub(crate) fn context_render() -> Option<[u32; 2]> {
    sides(&CONTEXT_RENDER)
}

pub(crate) fn context_upscale() -> Option<[u32; 2]> {
    sides(&CONTEXT_UPSCALE)
}

pub extern "system" fn destroy_context(context: *mut *mut c_void, _alloc: *const c_void) -> u32 {
    if context.is_null() {
        return FFX_PARAMETER;
    }
    let ctx = unsafe { context.read() };
    if ctx.is_null() {
        return FFX_PARAMETER;
    }
    drop(unsafe { Box::from_raw(ctx.cast::<Context>()) });
    sanitize::clear();
    super::middle_motion::clear();
    mask::clear();
    crate::presentation::upscale::rr::forget();
    if DLSS_CONTEXTS.fetch_sub(1, Relaxed) <= 1 {
        DLSS_CONTEXTS.store(0, Relaxed);
        CONTEXT_UPSCALE.store(0, Relaxed);
        super::nr::context_gone(super::reset::under_way());
    }
    unsafe { context.write(std::ptr::null_mut()) };
    tracing::debug!("upscaler: the title destroyed its FidelityFX context");
    FFX_OK
}

fn halton(index: i32, base: i32) -> f32 {
    let (mut f, mut result) = (1.0f32, 0.0f32);
    let mut current = index;
    while current > 0 {
        f /= base as f32;
        result += f * (current % base) as f32;
        current = (current as f32 / base as f32).floor() as i32;
    }
    result
}

pub extern "system" fn query(context: *mut *mut c_void, desc: *mut u8) -> u32 {
    if desc.is_null() {
        return FFX_PARAMETER;
    }
    let ctx = if context.is_null() { std::ptr::null_mut() } else { unsafe { context.read() } };
    let mut spatial = ctx.is_null() && SPATIAL.load(Relaxed);
    let mut dlss = ctx.is_null() && upscaler() == DLSS;
    if !ctx.is_null() {
        let ctx = unsafe { &*ctx.cast::<Context>() };
        spatial = ctx.spatial;
        dlss = ctx.by_dlss();
        if let Some(fsr) = &ctx.fsr
            && let Some(code) = crate::presentation::upscale::fsr::query(fsr, desc)
        {
            let i = match header_type(desc) {
                QUERY_PHASE_COUNT => 0,
                QUERY_JITTER_OFFSET => 1,
                _ => 2,
            };
            QUERIES[i].fetch_add(1, Relaxed);
            return code;
        }
    }
    let desc = desc.cast_const();
    match header_type(desc) {
        QUERY_PHASE_COUNT => {
            QUERIES[0].fetch_add(1, Relaxed);
            let render: u32 = read(desc, 0x10);
            let display: u32 = read(desc, 0x14);
            let out: *mut i32 = read(desc, 0x18);
            if render == 0 || out.is_null() {
                return FFX_PARAMETER;
            }
            let count = inputs::phases(render, display, spatial, dlss, || {
                use crate::presentation::upscale::rr;
                (rr::watching() || rr::offered_with_ngx()) && rr::locked().is_none()
            });
            unsafe { out.write(count) };
            FFX_OK
        }
        QUERY_JITTER_OFFSET => {
            QUERIES[1].fetch_add(1, Relaxed);
            let index: i32 = read(desc, 0x10);
            let count: i32 = read(desc, 0x14);
            let (x, y): (*mut f32, *mut f32) = (read(desc, 0x18), read(desc, 0x20));
            if count <= 0 || x.is_null() || y.is_null() {
                return FFX_PARAMETER;
            }
            let offset = inputs::offset(index, count, spatial);
            unsafe {
                x.write(offset[0]);
                y.write(offset[1]);
            }
            FFX_OK
        }
        QUERY_GPU_MEMORY => {
            QUERIES[2].fetch_add(1, Relaxed);
            let out: *mut u64 = read(desc, 0x10);
            if out.is_null() {
                return FFX_PARAMETER;
            }
            unsafe {
                out.write_unaligned(0);
                out.add(1).write_unaligned(0);
            }
            FFX_OK
        }
        other => {
            QUERIES[3].fetch_add(1, Relaxed);
            once_unknown("query", other);
            FFX_UNKNOWN_DESCTYPE
        }
    }
}

fn once_unknown(call: &str, kind: u64) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::warn!(call, kind = format_args!("{kind:#x}"), "DLSS: a FidelityFX description of a kind not answered (said once)");
    }
}

fn once_failed(what: &str, result: u32) {
    FAILED.fetch_add(1, Relaxed);
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::error!(
            what,
            result = format_args!("{result:#x}"),
            "DLSS: a call failed (said once; counted)"
        );
    }
}

fn perf_quality(ratio: f32) -> i32 {
    match ratio {
        r if r >= 0.98 => 5,
        r if r >= 0.65 => 2,
        r if r >= 0.57 => 1,
        r if r >= 0.49 => 0,
        _ => 3,
    }
}

const PERF_QUALITY_DLAA: i32 = 5;
const PERF_QUALITY_MAX_QUALITY: i32 = 2;

fn exact_dlaa() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_DLAA_EXACT").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "DLSS: DLAA only for a render exactly the output's size, and a DLAA feature never used for a smaller one \
             (NGX leaves the rest of the picture unwritten); a smaller render takes the quality mode \
             (COROQ_DLAA_EXACT: on unless 0)"
        );
        on
    })
}

fn feature_quality(render: [u32; 2], output: [u32; 2]) -> i32 {
    quality_of(render, output, exact_dlaa())
}

fn quality_of(render: [u32; 2], output: [u32; 2], exact: bool) -> i32 {
    if !exact {
        return perf_quality(render[0] as f32 / output[0].max(1) as f32);
    }
    if output[0] > 0 && output[1] > 0 && render == output {
        return PERF_QUALITY_DLAA;
    }
    let along = |i: usize| render[i] as f32 / output[i].max(1) as f32;
    match perf_quality(along(0).min(along(1))) {
        PERF_QUALITY_DLAA => PERF_QUALITY_MAX_QUALITY,
        quality => quality,
    }
}

type Shape = (Kind, [u32; 2], [u32; 2]);

fn size_serves((kind, render, output): Shape, (asked, asked_render, asked_output): Shape) -> bool {
    kind == asked && output == asked_output && asked_render[0] <= render[0] && asked_render[1] <= render[1]
}

fn goes_on(kept: Shape, answers: u64, asked: Shape) -> bool {
    answers != 0 && size_serves(kept, asked)
}

fn quality_serves(made: i32, made_render: [u32; 2], render: [u32; 2], exact: bool) -> bool {
    !exact || made != PERF_QUALITY_DLAA || made_render == render
}

fn reconstruction_model(quality: i32) -> u32 {
    crate::presentation::upscale::rr::preset_for(matches!(mode_word(quality), "performance" | "ultra_performance"))
}

fn word(upscaler: u32) -> &'static str {
    match upscaler {
        DLSS => "dlss",
        FSR => "fsr",
        XESS => "xess",
        NIS => "nis",
        _ => "off",
    }
}

pub fn applied() -> (&'static str, &'static str, Option<[u32; 2]>) {
    let sizes = last_sizes().map(|(s, _)| s);
    let mode = match sizes {
        Some([rw, _, ow, _]) if ow > 0 => mode_word(perf_quality(rw as f32 / ow as f32)),
        _ => mode_word(perf_quality(f32::from_bits(in_force() as u32))),
    };
    (word(upscaler()), mode, sizes.map(|[rw, rh, _, _]| [rw, rh]))
}

static MADE_RENDER: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

pub fn made_render() -> Option<[u32; 2]> {
    let made = MADE_RENDER.each_ref().map(|v| v.load(Relaxed));
    (made[0] > 0 && made[1] > 0).then_some(made)
}

pub fn custom_percent() -> Option<u32> {
    CUSTOM.load(Relaxed).then(|| (f32::from_bits(CUSTOM_SCALE.load(Relaxed)) * 100.0).round() as u32)
}

pub fn scale_in_force() -> f32 {
    f32::from_bits(in_force() as u32)
}

fn mode_word(quality: i32) -> &'static str {
    match quality {
        5 => "dlaa",
        2 => "quality",
        1 => "balanced",
        0 => "performance",
        _ => "ultra_performance",
    }
}

#[derive(Clone, Copy)]
struct Order {
    kind: Kind,
    given: u32,
    render: [u32; 2],
    output: [u32; 2],
    quality: i32,
    auto_exposure: bool,
    ahead: bool,
    compiled_only: bool,
}

fn make_feature(ngx: &Ngx, list: *mut c_void, order: Order) -> Option<Feature> {
    let Order { kind, given, render, output, quality, auto_exposure, ahead, compiled_only } = order;
    let _zone = coroq_telemetry::zone!("upscaler: make the feature");
    let mut params = std::ptr::null_mut();
    let result = unsafe { (ngx.allocate)(&mut params) };
    if !succeeded(result) || params.is_null() {
        once_failed("allocating a parameter map", result);
        return None;
    }
    let map = Map { params, layout: ngx.layout };
    let auto_exposure = auto_exposure && (kind == Kind::Super || crate::presentation::upscale::rr::auto_exposure_on());
    let flags = inputs::feature_flags(given, auto_exposure);
    map.set_u32(c"CreationNodeMask", 1);
    map.set_u32(c"VisibilityNodeMask", 1);
    map.set_u32(c"Width", render[0]);
    map.set_u32(c"Height", render[1]);
    map.set_u32(c"OutWidth", output[0]);
    map.set_u32(c"OutHeight", output[1]);
    map.set_i32(c"PerfQualityValue", quality);
    map.set_i32(c"DLSS.Feature.Create.Flags", flags);
    map.set_i32(c"DLSS.Enable.Output.Subrects", 0);
    map.set_i32(c"FreeMemOnReleaseFeature", 1);
    super::ngx_memory::give(
        &map,
        match kind {
            Kind::Super => crate::memory::card_budget::features::Feature::SuperResolution,
            Kind::Reconstruction => crate::memory::card_budget::features::Feature::Reconstruction,
        },
    );
    let feature = match kind {
        Kind::Super => {
            for (hint, preset) in sr_preset_hints(ngx.preset) {
                map.set_u32(hint, preset);
            }
            NGX_FEATURE_SUPER_SAMPLING
        }
        Kind::Reconstruction => {
            use crate::presentation::upscale::rr;
            map.set_i32(c"DLSS.Denoise.Mode", rr::DENOISE_MODE_UNIFIED);
            map.set_u32(c"DLSS.Roughness.Mode", rr::ROUGHNESS_PACKED);
            map.set_u32(c"DLSS.Use.HW.Depth", rr::DEPTH_HARDWARE);
            for (hint, performance) in [
                (c"RayReconstruction.Hint.Render.Preset.DLAA", false),
                (c"RayReconstruction.Hint.Render.Preset.Quality", false),
                (c"RayReconstruction.Hint.Render.Preset.Balanced", false),
                (c"RayReconstruction.Hint.Render.Preset.Performance", true),
                (c"RayReconstruction.Hint.Render.Preset.UltraPerformance", true),
                (c"RayReconstruction.Hint.Render.Preset.UltraQuality", false),
            ] {
                map.set_u32(hint, rr::preset_for(performance));
            }
            rr::FEATURE
        }
    };
    let mut handle = std::ptr::null_mut();
    let memory = |when| {
        if let Some(host) = crate::host::host() {
            host.log_video_memory(when);
        }
    };
    memory("right before the DLSS feature is made");
    let began = std::time::Instant::now();
    let result = unsafe { (ngx.create)(list, feature, params, &mut handle) };
    let made_ms = began.elapsed().as_secs_f64() * 1e3;
    memory("right after the DLSS feature is made");
    if !succeeded(result) || handle.is_null() {
        unsafe { (ngx.destroy)(params) };
        match kind {
            _ if compiled_only => tracing::info!(
                kind = kind.name(),
                result = format_args!("{result:#x}"),
                "DLSS: a feature the driver was to compile ahead was not made"
            ),
            Kind::Super => once_failed("creating the feature", result),
            Kind::Reconstruction => crate::presentation::upscale::rr::refused(result),
        }
        return None;
    }
    CREATED.fetch_add(1, Relaxed);
    crate::diag::hitch::note_us(crate::diag::hitch::Activity::DlssFeatures, (made_ms * 1e3) as u64);
    if !compiled_only {
        MADE_RENDER[0].store(render[0], Relaxed);
        MADE_RENDER[1].store(render[1], Relaxed);
    }
    tracing::info!(
        kind = kind.name(),
        render = format_args!("{}x{}", render[0], render[1]),
        output = format_args!("{}x{}", output[0], output[1]),
        perf_quality = quality,
        preset = match kind {
            Kind::Super => preset_name(ngx.preset),
            Kind::Reconstruction => crate::presentation::upscale::rr::preset_label().to_owned(),
        },
        flags = format_args!("{flags:#x}"),
        made_ms = format_args!("{made_ms:.0}"),
        ahead,
        "DLSS: feature made"
    );
    let history = history::History::new(kind, given, ngx.negate_jitter);
    Some(Feature {
        handle: handle as usize,
        params: params as usize,
        kind,
        render,
        output,
        quality,
        model: if kind == Kind::Super { ngx.preset } else { reconstruction_model(quality) },
        auto_exposure,
        ahead,
        history,
        lighting: lighting::Filter::new(kind, given, ngx.negate_jitter),
        continuity: super::continuity::Continuity::new(),
        answers: AtomicU64::new(0),
        asked_again: AtomicBool::new(false),
    })
}

struct Taken {
    feature: Option<Arc<Feature>>,
    swapped: bool,
    made_here: bool,
    gone: Vec<Arc<Feature>>,
}

fn super_bytes(output: [u32; 2]) -> u64 {
    u64::from(output[0]) * u64::from(output[1]) * 48
}

#[allow(clippy::too_many_arguments)]
fn take_feature(
    ngx: &Ngx,
    ctx: &Context,
    list: *mut c_void,
    kind: Kind,
    render: [u32; 2],
    wanted_render: [u32; 2],
    upscale: [u32; 2],
    auto_exposure: bool,
) -> Taken {
    use crate::presentation::upscale::rr::keeps_spare;
    let exact = exact_dlaa();
    let quality = feature_quality(if wanted_render == upscale { render } else { wanted_render }, upscale);
    let fits = |f: &Feature, kind: Kind| {
        size_serves((f.kind, f.render, f.output), (kind, render, upscale))
            && quality_serves(f.quality, f.render, render, exact)
            && (kind == Kind::Super || f.model == reconstruction_model(f.quality))
            && ((kind == Kind::Reconstruction && !crate::presentation::upscale::rr::auto_exposure_on())
                || f.auto_exposure
                || !auto_exposure)
    };
    let mut taken = Taken { feature: None, swapped: false, made_here: false, gone: Vec::new() };
    let mut slot = ctx.feature.lock().unwrap_or_else(|e| e.into_inner());
    let mut spare = ctx.spare.lock().unwrap_or_else(|e| e.into_inner());
    for made in ctx.ahead.take() {
        let place = if slot.as_ref().is_none_or(|f| f.kind == made.kind) { &mut *slot } else { &mut *spare };
        let made = Arc::new(made);
        taken.gone.extend(if fits(&made, made.kind) { place.replace(made) } else { Some(made) });
    }
    let now = Instant::now();
    if slot.as_ref().is_some_and(|f| fits(f, kind)) {
        if kind == Kind::Super
            && spare.as_ref().is_some_and(|f| f.kind == Kind::Reconstruction)
            && crate::presentation::upscale::rr::ended_for_the_run()
        {
            taken.gone.extend(spare.take());
        }
        let mut idle = ctx.idle.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(gone) = spare::release_idle(&mut idle, &mut spare, kind, now) {
            taken.gone.push(gone);
        }
        taken.feature = slot.clone();
        return taken;
    }
    if spare.as_ref().is_some_and(|f| fits(f, kind)) {
        std::mem::swap(&mut *slot, &mut *spare);
        SWAPPED.fetch_add(1, Relaxed);
        ctx.idle.lock().unwrap_or_else(|e| e.into_inner()).swapped();
        taken.gone.extend(spare.take_if(|f| {
            f.ahead && kind == Kind::Reconstruction && (spare::hands_over_tightly(kind) || !keeps_spare(0))
        }));
        taken.swapped = true;
        taken.feature = slot.clone();
        return taken;
    }
    let asked = (wanted_render, upscale, auto_exposure, kind);
    let mut refused = ctx.refused.lock().unwrap_or_else(|e| e.into_inner());
    let kept = |f: &Feature| asked_again::on() && kind == Kind::Reconstruction && f.kind == Kind::Super;
    if refused.is_some_and(|(what, rest)| what == asked && !rest.over(now)) {
        taken.gone.extend(slot.take_if(|f| !kept(f)));
        return taken;
    }
    let replacing = slot.as_ref().is_some_and(|f| f.kind == kind);
    {
        let mut remake = ctx.remake.lock().unwrap_or_else(|e| e.into_inner());
        let old = if replacing { slot.take() } else { None };
        let step = remake.step((wanted_render, upscale, auto_exposure, kind), old.as_ref(), now);
        taken.gone.extend(old);
        if step != spare::RemakeStep::Make {
            return taken;
        }
    }
    let tight = spare::hands_over_tightly(kind);
    taken.made_here = true;
    let make = |kind| {
        let _held = lock();
        let (given, render, output) = (ctx.flags, wanted_render, upscale);
        let order = Order { kind, given, render, output, quality, auto_exposure, ahead: false, compiled_only: false };
        make_feature(ngx, list, order)
    };
    let made = make(kind);
    let before = refused.take().filter(|(what, _)| *what == asked).map(|(_, rest)| rest);
    let Some(made) = made.map(Arc::new) else {
        let rest = Rest::after(before, Instant::now());
        if asked_again::on() {
            tracing::warn!(kind = kind.name(), refusals = rest.times(), "DLSS: a feature could not be made, it is asked for again later");
        }
        *refused = Some((asked, rest));
        taken.gone.extend(slot.take_if(|f| !kept(f)));
        return taken;
    };
    if let Some(rest) = before {
        tracing::info!(kind = kind.name(), refusals = rest.times(), "DLSS: a feature refused before is made");
    }
    ctx.idle.lock().unwrap_or_else(|e| e.into_inner()).made(kind, now);
    match slot.replace(made.clone()) {
        Some(old) if old.kind != kind && !tight && keeps_spare(0) => taken.gone.extend(spare.replace(old)),
        Some(old) => taken.gone.push(old),
        None => {}
    }
    if kind == Kind::Reconstruction
        && !tight
        && !spare.as_ref().is_some_and(|f| fits(f, Kind::Super))
        && !ctx.idle.lock().unwrap_or_else(|e| e.into_inner()).released_within(Kind::Super, now)
        && keeps_spare(super_bytes(upscale))
        && let Some(beside) = make(Kind::Super)
    {
        tracing::info!("DLSS: Super Resolution's feature made beside Ray Reconstruction's, for a hand-over without a hitch");
        taken.gone.extend(spare.replace(Arc::new(beside)));
    }
    taken.feature = Some(made);
    taken
}

static SWAPPED: AtomicU64 = AtomicU64::new(0);

static MASKS_READ: AtomicBool = AtomicBool::new(true);

pub fn masks_read() -> bool {
    MASKS_READ.load(Relaxed)
}

fn read_masks(ctx: &Context, read: bool) {
    if MASKS_READ.swap(read, Relaxed) != read {
        tracing::info!(
            upscaler = ctx.answered_by(),
            read,
            "upscaler: whether it reads the title's reactive and transparency masks; the title makes them only if so"
        );
    }
}

fn masks_line(given: This, mapped: bool, transparency: bool, flags: u32) {
    static DISPATCHES: AtomicU64 = AtomicU64::new(0);
    static WITH_REACTIVE: AtomicU64 = AtomicU64::new(0);
    static MAPPED: AtomicU64 = AtomicU64::new(0);
    static WITH_TRANSPARENCY: AtomicU64 = AtomicU64::new(0);
    let n = DISPATCHES.fetch_add(1, Relaxed) + 1;
    WITH_REACTIVE.fetch_add(u64::from(!given.is_null()), Relaxed);
    MAPPED.fetch_add(u64::from(mapped), Relaxed);
    WITH_TRANSPARENCY.fetch_add(u64::from(transparency), Relaxed);
    if n == 1 || n.is_multiple_of(3000) {
        tracing::info!(
            dispatches = n,
            reactive_passed = WITH_REACTIVE.load(Relaxed),
            reactive_to_dlss = MAPPED.load(Relaxed),
            transparency_passed = WITH_TRANSPARENCY.load(Relaxed),
            flags = format_args!("{flags:#x}"),
            "upscaler: the masks the title passes with its dispatches (since the start: its reactive mask passed, \
             passed on to DLSS; its transparency and composition mask passed)"
        );
    }
}

fn input(list: &crate::host::HostList, resource: This) -> Option<*mut c_void> {
    input_resource(list, resource).map(ID3D12Resource::as_raw)
}

pub(crate) fn input_resource<'a>(list: &crate::host::HostList, resource: This) -> Option<&'a ID3D12Resource> {
    resolved_input(list, resource).map(|(texture, _)| texture)
}

fn resolved_input<'a>(list: &crate::host::HostList, resource: This) -> Option<(&'a ID3D12Resource, bool)> {
    const NON_PIXEL_SHADER_RESOURCE: u32 = 0x40;
    if resource.is_null() {
        return None;
    }
    let aliased = crate::textures::resource::alias_of(resource).is_some_and(|source| crate::textures::host_copies::alias(list, resource, source));
    #[cfg(feature = "diagnostics")]
    if !aliased
        && let Some(t) = crate::textures::resource::host_resource(resource)
        && crate::textures::host_copies::title_written(t)
    {
        crate::textures::host_copies::used(resource);
    }
    crate::submission::list::uses(list, resource, NON_PIXEL_SHADER_RESOURCE);
    crate::textures::resource::host_resource(resource).map(|texture| (texture, aliased))
}

fn output(list: &crate::host::HostList, resource: This) -> Option<*mut c_void> {
    output_resource(list, resource).map(ID3D12Resource::as_raw)
}

pub(crate) fn output_resource<'a>(list: &crate::host::HostList, resource: This) -> Option<&'a ID3D12Resource> {
    const UNORDERED_ACCESS: u32 = 0x8;
    if resource.is_null() {
        return None;
    }
    crate::submission::list::uses(list, resource, UNORDERED_ACCESS);
    let host = crate::textures::resource::host_resource(resource);
    host.inspect(|r| crate::submission::sensitive::upscaler_output(r))
}

fn spatial_dispatch(ctx: &Context, title_list: This, color: This, out: This, render: [u32; 2], upscale: [u32; 2]) -> u32 {
    let mut recorded = false;
    crate::submission::list::with_state(title_list, |list, state| {
        let (Some(color), Some(out)) = (input_resource(list, color), output_resource(list, out)) else {
            SKIPPED.fetch_add(1, Relaxed);
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!(
                    "upscaler: a dispatch NIS answers recorded nothing; the colour or the output has no host copy, and \
                     the output keeps what it had (said once; counted)"
                );
            }
            return;
        };
        recorded =
            crate::presentation::upscale::spatial::record(list, state, color, out, render, upscale, ctx.flags & FFX_HDR != 0);
    });
    if recorded { FFX_OK } else { FFX_ERROR }
}

pub extern "system" fn dispatch(context: *mut *mut c_void, desc: *const u8) -> u32 {
    let _zone = coroq_telemetry::zone!("upscaler: evaluate");
    if context.is_null() || desc.is_null() {
        return FFX_PARAMETER;
    }
    if header_type(desc) != DISPATCH_UPSCALE {
        once_unknown("dispatch", header_type(desc));
        return FFX_UNKNOWN_DESCTYPE;
    }
    let ctx = unsafe { context.read() };
    if ctx.is_null() {
        return FFX_PARAMETER;
    }
    let ctx = unsafe { &*ctx.cast::<Context>() };
    crate::host::middle::upscaler_called_in_turn();
    steps::of_the_next_image();
    if super::rr::reads_what_lists_keep() {
        crate::submission::list::all_done();
    }
    crate::submission::list::direct_part(read::<usize>(desc, 0x10) as This, crate::submission::list::Direct::Upscaler);
    let Some(_through) = ahead::goes(ctx, desc) else { return FFX_OK };
    ctx.recovery.dispatch(
        super::recovery::enabled(),
        ctx.answered_by(),
        desc,
        |frame, restart| dispatch_upscale(ctx, frame, restart),
        || ctx.recovery.native(desc),
    )
}

fn dispatch_upscale(ctx: &Context, desc: *const u8, restart: bool) -> u32 {
    let title_list = read::<usize>(desc, 0x10) as This;
    let resource = |offset: usize| read::<usize>(desc, offset) as This;
    let (color, depth, vectors, exposure, out) =
        (resource(0x18), resource(0x48), resource(0x78), resource(0xA8), resource(0x138));
    let reactive = resource(0xD8);
    let jitter = inputs::jitter(
        [read(desc, 0x168), read(desc, 0x16C)],
        ctx.fsr.is_none() && ctx.xess.is_none() && NGX.get().is_some_and(|ngx| ngx.negate_jitter),
    );
    let scale: [f32; 2] = [read(desc, 0x170), read(desc, 0x174)];
    let render: [u32; 2] = [read(desc, 0x178), read(desc, 0x17C)];
    let upscale: [u32; 2] = [read(desc, 0x180), read(desc, 0x184)];
    let frame_ms: f32 = read(desc, 0x190);
    let frame_delta = inputs::frame_delta(frame_ms);
    let pre_exposure: f32 = read(desc, 0x194);
    let reset_value = read::<u8>(desc, 0x198);
    let reset = reset_value != 0;
    let dispatch_flags: u32 = read(desc, 0x1AC);
    if dispatch_flags != 0 && ctx.fsr.is_none() && ctx.xess.is_none() {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(flags = format_args!("{dispatch_flags:#x}"), "DLSS: a dispatch has FidelityFX flags DLSS has no input for (said once)");
        }
    }
    for (i, v) in render.iter().chain(&upscale).enumerate() {
        SIZES[i].store(*v, Relaxed);
    }
    let least = RENDER_WIDTHS[0].fetch_min(render[0], Relaxed);
    let most = RENDER_WIDTHS[1].fetch_max(render[0], Relaxed);
    if least == most && render[0] != least && !ctx.spatial {
        tracing::info!(
            upscaler = ctx.answered_by(),
            mode = mode_word(perf_quality(f32::from_bits(in_force() as u32))),
            render = format_args!("{}x{}", render[0], render[1]),
            render_width_before = least,
            max_render = format_args!("{}x{}", ctx.max_render[0], ctx.max_render[1]),
            output = format_args!("{}x{}", upscale[0], upscale[1]),
            "upscaler: the title's render size moves from one dispatch to another (its dynamic resolution); the mode \
             stays the settings' choice (said once a context)"
        );
    }
    {
        let mut j = JITTER.lock().unwrap_or_else(|e| e.into_inner());
        let j = j.get_or_insert([f32::MAX, f32::MIN, f32::MAX, f32::MIN]);
        *j = [j[0].min(jitter[0]), j[1].max(jitter[0]), j[2].min(jitter[1]), j[3].max(jitter[1])];
    }
    jitter_line(jitter, reset);
    {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::debug!(
                render = format_args!("{}x{}", render[0], render[1]),
                upscale = format_args!("{}x{}", upscale[0], upscale[1]),
                jitter = format_args!("{} {}", jitter[0], jitter[1]),
                motion_scale = format_args!("{} {}", scale[0], scale[1]),
                frame_ms,
                pre_exposure,
                reset,
                exposure_given = !exposure.is_null(),
                masks_given = !reactive.is_null() && !resource(0x108).is_null(),
                upscaler = ctx.answered_by(),
                "upscaler: the title's first upscaler dispatch"
            );
        }
    }
    #[cfg(feature = "diagnostics")]
    asked(
        Asked {
            resources: [color, depth, vectors, exposure, out].map(|r| r as usize),
            sizes: [render[0], render[1], upscale[0], upscale[1]],
            reset,
            sound: [pre_exposure.is_finite() && pre_exposure > 0.0, frame_ms.is_finite() && frame_ms > 0.0],
        },
        pre_exposure,
        frame_ms,
    );
    if ctx.spatial {
        read_masks(ctx, false);
        return spatial_dispatch(ctx, title_list, color, out, render, upscale);
    }
    if let Some(fsr) = &ctx.fsr {
        read_masks(ctx, true);
        return crate::presentation::upscale::fsr::dispatch(fsr, ctx.flags, desc, title_list);
    }
    if let Some(xess) = &ctx.xess {
        read_masks(ctx, xess.takes_mask());
        return crate::presentation::upscale::xess::dispatch(xess, ctx.flags, desc);
    }
    use road_moire::Outcome;
    let Some(ngx) = NGX.get() else {
        road_moire::record(render, upscale, Outcome::Skipped("no_ngx"));
        return FFX_ERROR;
    };
    if reset {
        crate::presentation::upscale::rr::cut(depth as usize, render);
    }
    let dispatch = ctx.dispatches.fetch_add(1, Relaxed) + 1;
    let mut outcome = Outcome::Skipped("no_list");
    let mut code = FFX_ERROR;
    let mut ran = false;
    let frame = crate::presentation::framegen::dlssfg::Dispatched {
        depth,
        vectors,
        render,
        upscale,
        vectors_scale: scale,
        jitter,
        reset,
        planes: [read(desc, 0x19C), read(desc, 0x1A0)],
        fov: read(desc, 0x1A4),
        depth_inverted: ctx.flags & FFX_DEPTH_INVERTED != 0,
        vectors_jittered: ctx.flags & FFX_MV_JITTERED != 0,
        vectors_at_output: ctx.flags & FFX_DISPLAY_RESOLUTION_MV != 0,
    };
    let running = ctx.feature.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|f| f.kind == Kind::Reconstruction);
    let kept = !running && {
        let spare = ctx.spare.lock().unwrap_or_else(|e| e.into_inner());
        let asked = (Kind::Reconstruction, render, upscale);
        spare.as_ref().is_some_and(|f| goes_on((f.kind, f.render, f.output), f.answers.load(Relaxed), asked))
    };
    let last = if running { Kind::Reconstruction } else { Kind::Super };
    let between = last.asked_again().then(|| crate::submission::list::room_between(title_list)).flatten();
    crate::submission::list::with_state(title_list, |list, state| {
        ran = true;
        let _external = list.list.external_section();
        let _apart = between.as_ref().map(|between| between.apart().list.external_section());
        let found = (
            input_resource(list, color),
            input_resource(list, depth),
            input_resource(list, vectors),
            output(list, out),
        );
        let (Some(color), Some(depth), Some(vectors), Some(out)) = found else {
            outcome = Outcome::Skipped("missing_resource");
            crate::presentation::framegen::dlssfg::missed_upscale(title_list);
            SKIPPED.fetch_add(1, Relaxed);
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!(
                    colour = found.0.is_some(),
                    depth = found.1.is_some(),
                    motion_vectors = found.2.is_some(),
                    output = found.3.is_some(),
                    "DLSS: a dispatch lacks a host resource (false; said once; counted)"
                );
            }
            return;
        };
        let title = [color, depth, vectors].map(ID3D12Resource::as_raw);
        let exposure_given = !exposure.is_null();
        let exposure = input(list, exposure);
        if exposure.is_none() {
            NO_EXPOSURE.fetch_add(1, Relaxed);
        }
        let given = reactive;
        let transparency_given = resource(0x108);
        let transparency = !transparency_given.is_null();
        let guides = crate::presentation::upscale::rr::ready(
            list,
            state,
            &crate::presentation::upscale::rr::Dispatch {
                depth: frame.depth,
                vectors: frame.vectors,
                render,
                output: upscale,
                planes: frame.planes,
                fov: frame.fov,
                depth_inverted: frame.depth_inverted,
                hdr: ctx.flags & FFX_HDR != 0,
                running,
                kept,
            },
        );
        let vector_area = if ctx.flags & FFX_DISPLAY_RESOLUTION_MV != 0 { upscale } else { render };
        let cleaned_once = guides.is_ok() && mask::rr_cleans_color() && sanitize::takes(color, render);
        let (clean, clean_vectors) = if cleaned_once {
            (sanitize::Color::as_given(color, render), sanitize::record_vectors(list, state, vectors, vector_area))
        } else {
            let (clean, vectors) = sanitize::record_pair(list, state, color, render, vectors, vector_area);
            (sanitize::Color::cleaned(color, render, clean), vectors)
        };
        let vectors = clean_vectors.as_ref().unwrap_or(vectors);
        let rr_wanted = crate::presentation::upscale::rr::denoise::wanted(&guides);
        let by_beer = {
            use crate::presentation::upscale::rr::{beer, without_beer};
            let by_beer = guides.is_ok() && beer::on(beer::Part::Guides);
            if !by_beer && beer::rests(list, without_beer(&guides)) {
                state.after_foreign(list);
            }
            by_beer
        };
        let hit = guides.as_ref().ok().and_then(|g| {
            use crate::presentation::upscale::rr::{beer, hit, water};
            let f = hit::Frame { render, depth, planes: frame.planes, depth_inverted: frame.depth_inverted };
            if by_beer {
                let made = beer::evaluated(list, g, &f, [read(desc, 0x168), read(desc, 0x16C)]);
                state.after_foreign(list);
                return made;
            }
            let water = water::give(list, state, g, &f);
            let made = hit::decode(list, g.normals, &f, water.as_ref());
            if made.is_some() {
                state.after_foreign(list);
            }
            made
        });
        let wanted_render = [ctx.max_render[0].max(render[0]), ctx.max_render[1].max(render[1])];
        let bias = mask::super_mask().binds(|| chosen().0 == PRESET_F);
        read_masks(ctx, mask::reads_the_title_s(bias, crate::presentation::upscale::rr::asked()));
        let color = if cleaned_once { color } else { clean.clean(list, state) };
        let mask = mask::prepare(
            list,
            state,
            &mask::Asked {
                reactive: given,
                transparency: transparency_given,
                color,
                as_given: cleaned_once,
                render,
                alloc: wanted_render,
                sr: bias,
                rr: guides.is_ok(),
                roughness: guides
                    .as_ref()
                    .ok()
                    .filter(|_| crate::presentation::upscale::rr::beer::raw_now())
                    .and_then(|g| unsafe { ID3D12Resource::from_raw_borrowed(&g.normals) }),
            },
        );
        if mask.bound() {
            REACTIVE_GIVEN.fetch_add(1, Relaxed);
        }
        masks_line(given, mask.bound(), transparency, dispatch_flags);
        let read_by = |kind: Kind, state: &mut crate::submission::draw::State| {
            let limited = mask.rr_color.as_ref().filter(|_| kind == Kind::Reconstruction);
            [limited.unwrap_or_else(|| clean.clean(list, state)), depth, vectors]
        };
        let mut kind = if guides.is_ok() { Kind::Reconstruction } else { Kind::Super };
        let mut textures = read_by(kind, state);
        crate::diag::card_time::own(list, "layer: DLSS upscaling");
        let marker = crate::diag::gpu_markers::enter_in(list, "DLSS upscaling");
        let raw = list.list.as_raw();
        let auto_exposure = ctx.flags & FFX_AUTO_EXPOSURE != 0 || exposure.is_none();
        let availability = guides.as_ref().map(|g| g.step).map_err(|&reason| reason);
        let mut taken = take_feature(ngx, ctx, raw, kind, render, wanted_render, upscale, auto_exposure);
        if taken.feature.is_none() && kind == Kind::Reconstruction {
            kind = Kind::Super;
            textures = read_by(kind, state);
            crate::diag::card_time::own(list, "layer: DLSS upscaling");
            let again = take_feature(ngx, ctx, raw, kind, render, wanted_render, upscale, auto_exposure);
            taken = Taken { made_here: taken.made_here || again.made_here, gone: [taken.gone, again.gone].concat(), ..again };
        }
        drop(std::mem::take(&mut taken.gone));
        let Some(feature) = taken.feature else {
            list.note_goes_only_once();
            outcome = Outcome::CreateFailed(availability);
            crate::presentation::framegen::dlssfg::missed_upscale(title_list);
            if taken.made_here {
                state.after_foreign(list);
            }
            return;
        };
        let motion_scale = inputs::motion_scale(scale);
        let (filtered, answers) = (std::cell::Cell::new(false), std::cell::Cell::new(0));
        let called_on = between.as_ref().map_or(raw, |between| {
            crate::diag::card_time::own(between.apart(), "layer: DLSS upscaling");
            between.apart().list.as_raw()
        });
        let run = |feature: &Feature, forced: bool, textures: [&ID3D12Resource; 3]| -> (u32, bool) {
            let map = Map { params: feature.params as *mut Params, layout: ngx.layout };
            let mut reset_history = false;
            let _held = lock();
            map.set_resource(c"Output", out);
            map.set_resource(c"Depth", depth.as_raw());
            map.set_resource(c"MotionVectors", vectors.as_raw());
            map.set_resource(c"ExposureTexture", exposure.unwrap_or(std::ptr::null_mut()));
            match feature.kind {
                Kind::Super => map.set_resource(c"DLSS.Input.Bias.Current.Color.Mask", mask.super_bias()),
                Kind::Reconstruction => {
                    let (bias, responsivity) = mask.reconstruction();
                    map.set_resource(c"DLSS.Input.Bias.Current.Color.Mask", bias);
                    map.set_resource(c"DLSSD.ResponsivityMask", responsivity);
                }
            }
            map.set_f32(c"Jitter.Offset.X", jitter[0]);
            map.set_f32(c"Jitter.Offset.Y", jitter[1]);
            map.set_f32(c"MV.Scale.X", motion_scale[0]);
            map.set_f32(c"MV.Scale.Y", motion_scale[1]);
            if let (Kind::Reconstruction, Ok(g)) = (feature.kind, guides.as_ref()) {
                map.set_resource(c"DLSS.Input.DiffuseAlbedo", g.diffuse);
                map.set_resource(c"DLSS.Input.SpecularAlbedo", g.specular);
                map.set_resource(c"GBuffer.Normals", g.normals);
                map.set_resource(c"GBuffer.Roughness", std::ptr::null_mut());
                map.set_resource(c"DLSSD.SpecularHitDistance", hit.unwrap_or(std::ptr::null_mut()));
                map.set_pointer(c"WorldToViewMatrix", g.matrices.world_to_view.as_ptr().cast());
                map.set_pointer(c"ViewToClipMatrix", g.matrices.view_to_clip.as_ptr().cast());
            }
            map.set_f32(c"Sharpness", 0.0);
            map.set_u32(c"DLSS.Render.Subrect.Dimensions.Width", render[0]);
            map.set_u32(c"DLSS.Render.Subrect.Dimensions.Height", render[1]);
            map.set_f32(
                c"DLSS.Pre.Exposure",
                inputs::pre_exposure(pre_exposure, inputs::exposure_guard_on()),
            );
            map.set_f32(c"DLSS.Exposure.Scale", 1.0);
            let since = crate::host::middle::time_since(feature.asked_again.swap(false, Relaxed));
            map.set_f32(c"FrameTimeDeltaInMsec", frame_delta * since);
            let masked = mask.read_by(feature.kind);
            let optional = [exposure_given, masked];
            let view = std::cell::OnceCell::new();
            let sample = || {
                view.get_or_init(|| {
                    history::Sample::new(
                        crate::submission::frame::current(),
                        [title[0], title[1], title[2], out].map(|r| r as usize),
                        &frame,
                        frame_ms,
                        crate::presentation::framegen::dlssfg::camera_now()?,
                    )
                })
                .clone()
            };
            let inputs = lighting::Inputs {
                textures,
                dispatch: &frame,
                flags: dispatch_flags,
                reset: reset_value,
                swapped: forced,
                optional,
                pre_exposure,
            };
            let result = feature.history.evaluate(
                reset,
                forced,
                || {
                    if !history::eligible(
                        dispatch_flags,
                        reset_value,
                        pre_exposure,
                        optional,
                        crate::presentation::framegen::dlssfg::requested(),
                    ) {
                        return None;
                    }
                    sample()
                },
                |discard| {
                    reset_history = discard;
                    feature.lighting.evaluate(
                        list,
                        &inputs,
                        discard,
                        sample,
                        |source, reprojected| {
                            filtered.set(filtered.get() || source != textures[0].as_raw());
                            map.set_resource(c"Color", source);
                            map.set_i32(c"Reset", i32::from(discard));
                            let result = unsafe {
                                (ngx.evaluate)(
                                    called_on,
                                    feature.handle as *const c_void,
                                    map.params,
                                    std::ptr::null(),
                                )
                            };
                            answers.set(feature.answers.fetch_add(1, Relaxed) + 1);
                            inputs.trace(
                                feature.kind,
                                discard,
                                masked,
                                reprojected,
                                result,
                            );
                            result
                        },
                    )
                },
            );
            (result, reset_history)
        };
        let now = super::continuity::now_us();
        let lost = feature.continuity.lost(dispatch, now);
        let (mut result, mut reset_history) = run(&*feature, restart || lost, textures);
        feature.continuity.evaluated(dispatch, now, succeeded(result));
        let once = taken.made_here || filtered.get() || !succeeded(result) || !feature.kind.asked_again();
        match between.as_ref().filter(|_| !once) {
            Some(between) => {
                let guided = guides.as_ref().ok().filter(|_| feature.kind == Kind::Reconstruction);
                let matrices = guided.map(|guides| *guides.matrices);
                let seen = super::middle_motion::Seen::of([depth, vectors], render, motion_scale, frame.depth_inverted);
                let seen = seen.filter(|_| !frame.vectors_at_output);
                between.apart().note_called_again(feature.called_again(ngx, answers.get(), motion_scale, frame_delta, matrices, seen));
            }
            None => list.note_goes_only_once(),
        }
        let mut feature = feature;
        if feature.kind == Kind::Reconstruction {
            crate::presentation::upscale::rr::evaluated(succeeded(result), result);
            if !succeeded(result) {
                let refused = ctx.feature.lock().unwrap_or_else(|e| e.into_inner()).take_if(|f| f.kind == Kind::Reconstruction);
                let mut again = take_feature(ngx, ctx, raw, Kind::Super, render, wanted_render, upscale, auto_exposure);
                if let Some(rr) = refused.filter(|_| !crate::presentation::upscale::rr::ended_for_the_run()) {
                    again.gone.extend(ctx.spare.lock().unwrap_or_else(|e| e.into_inner()).replace(rr));
                }
                drop(std::mem::take(&mut again.gone));
                if let Some(answer) = again.feature {
                    let textures = read_by(Kind::Super, state);
                    crate::diag::card_time::own(list, "layer: DLSS upscaling");
                    let lost = answer.continuity.lost(dispatch, now);
                    let (answered, reset) = run(&*answer, restart || lost, textures);
                    answer.continuity.evaluated(dispatch, now, succeeded(answered));
                    crate::presentation::upscale::rr::answered_by_super(succeeded(answered));
                    list.hold(Box::new(std::mem::replace(&mut feature, answer)));
                    (result, reset_history) = (answered, reset);
                }
            }
        }
        state.after_foreign(list);
        crate::diag::gpu_markers::exit_in(list, marker);
        let list = between.as_ref().map_or(list, |between| between.goes_on(list, state));
        mask.given_back_on(list);
        let reconstructed = feature.kind == Kind::Reconstruction;
        let stale = guides.as_ref().is_ok_and(|g| g.step == crate::presentation::upscale::rr::Step::Stale);
        crate::presentation::upscale::rr::denoise::evaluated(rr_wanted, succeeded(result).then_some(reconstructed), stale);
        outcome = Outcome::Evaluated {
            guides: availability,
            kind: feature.kind,
            feature_render: feature.render,
            result,
            jitter,
            motion_scale,
            reset: reset_history,
        };
        list.hold(Box::new(feature));
        if succeeded(result) {
            EVALUATED.fetch_add(1, Relaxed);
            RESETS.fetch_add(u64::from(reset), Relaxed);
            code = FFX_OK;
            crate::presentation::upscale::sharpen::record(
                list,
                state,
                out,
                ctx.flags & FFX_HDR != 0,
                DLSS,
            );
            if reconstructed {
                crate::presentation::upscale::rr::show(list, state, out, render, upscale);
            }
            crate::presentation::framegen::dlssfg::dispatched(list, title_list, &frame);
        } else {
            once_failed("evaluating", result);
            crate::presentation::framegen::dlssfg::missed_upscale(title_list);
        }
    });
    if let Some(between) = between {
        crate::submission::list::goes_between(title_list, between);
    }
    if !ran {
        SKIPPED.fetch_add(1, Relaxed);
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(
                list = format_args!("{:#x}", title_list as usize),
                "DLSS: a dispatch recorded nothing; the list the title named has no host list, and the output keeps \
                 what it had (said once; counted)"
            );
        }
    }
    road_moire::record(render, upscale, outcome);
    code
}

unsafe impl Send for Feature {}
unsafe impl Sync for Feature {}

#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) {
    static REPORTED_EVALUATED: AtomicU64 = AtomicU64::new(0);
    if NGX.get().is_none() && !crate::presentation::upscale::fsr::ready() && !crate::presentation::upscale::xess::ready() {
        return;
    }
    let per = |v: &AtomicU64| v.swap(0, Relaxed) as f64 / frames;
    let jitter = JITTER.lock().unwrap_or_else(|e| e.into_inner()).take();
    let jitter = jitter.map_or("none".to_owned(), |j| format!("x {:.3}..{:.3}, y {:.3}..{:.3}", j[0], j[1], j[2], j[3]));
    let s: Vec<u32> = SIZES.iter().map(|v| v.load(Relaxed)).collect();
    let pre = PRE_EXPOSURE.lock().unwrap_or_else(|e| e.into_inner()).take();
    let pre = pre.map_or("none".to_owned(), |(p, bad)| format!("{}..{}, {bad} not finite", p[0], p[1]));
    let fsr = crate::presentation::upscale::fsr::report(frames);
    let xess = crate::presentation::upscale::xess::report(frames);
    tracing::debug!(
        "  upscaler (COROQ_UPSCALER) per frame: DLSS {:.2} evaluated, {:.2} failed, {:.2} resets, {:.2} dispatches \
         with nothing recorded (no host list or resource), {:.2} without an exposure texture; {fsr}; {xess}; queries {:.2} \
         phase counts, {:.2} jitters, {:.2} memory, {:.2} other; jitter passed {jitter}; pre-exposure passed {pre}; \
         last render {}x{}, output {}x{}; since the start {} DLSS features made, {} released, {} mode picks changed",
        super::counts::rate(&EVALUATED, &REPORTED_EVALUATED, frames),
        per(&FAILED),
        per(&RESETS),
        per(&SKIPPED),
        per(&NO_EXPOSURE),
        per(&QUERIES[0]),
        per(&QUERIES[1]),
        per(&QUERIES[2]),
        per(&QUERIES[3]),
        s[0],
        s[1],
        s[2],
        s[3],
        CREATED.load(Relaxed),
        RELEASED.load(Relaxed),
        FORCED.load(Relaxed),
    );
}

#[cfg(test)]
mod size_and_preset_tests {
    use super::*;

    #[test]
    fn a_kept_reconstruction_spares_the_question_of_room_at_its_own_size_only() {
        let kept = (Kind::Reconstruction, [1280, 720], [1920, 1080]);
        assert!(goes_on(kept, 600, kept));
        assert!(goes_on(kept, 1, (Kind::Reconstruction, [960, 544], [1920, 1080])), "a smaller render fits in it");
        assert!(!goes_on(kept, 600, (Kind::Reconstruction, [2560, 1440], [3840, 2160])), "another output: made again");
        assert!(!goes_on(kept, 600, (Kind::Reconstruction, [1920, 1080], [1920, 1080])), "a larger render: made again");
        assert!(!goes_on((Kind::Super, kept.1, kept.2), 600, kept), "Super Resolution holds none of its memory");
        assert!(!goes_on(kept, 0, kept), "made ahead and never used: its first start leaves the reserve free");
    }

    #[test]
    fn the_grid_is_on_unless_turned_off() {
        assert_eq!(grid_of(None), 16);
        assert_eq!(grid_of(Some("16")), 16);
        assert_eq!(grid_of(Some("1")), 1);
        assert_eq!(grid_of(Some(" 0 ")), 1);
        assert_eq!(grid_of(Some("OFF")), 1);
    }

    #[test]
    fn scaled_sizes_sit_on_whole_tiles_and_native_sizes_stay_exact() {
        for (scale, expected) in
            [(1.0, (1920, 1080)), (0.77, (1472, 832)), (2.0 / 3.0, (1280, 720)), (0.58, (1120, 624)), (0.5, (960, 544)), (1.0 / 3.0, (640, 368))]
        {
            assert_eq!(sized(1920, 1080, scale, GRID), expected, "{scale}");
        }
        assert_eq!(sized(3440, 1440, 0.58, GRID), (2000, 832));
        assert_eq!(sized(2560, 1440, 0.58, GRID), (1488, 832));
        assert_eq!(sized(3440, 1440, 0.6003, GRID), (2064, 864));
        for (width, height) in [(1920, 1080), (2560, 1440), (3440, 1440), (3840, 2160)] {
            for scale in [0.77, 2.0 / 3.0, 0.58, 0.5, 1.0 / 3.0] {
                let (w, h) = sized(width, height, scale, GRID);
                assert_eq!((w % 16, h % 16), (0, 0));
                assert!(w <= width && h <= height);
            }
            assert_eq!(sized(width, height, 1.0, GRID), (width, height));
        }
        assert_eq!(sized(1920, 1080, 0.58, 1), (1113, 626));
    }

    #[test]
    fn a_choice_that_took_dlss_is_made_again_once_dlss_is_refused() {
        assert_eq!(taken_by_dlss_let_go(pack_choice(DLSS, TITLE_OWN_SCALE)), Some(NOT_TAKEN));
        for kept in [pack_choice(FSR, TITLE_OWN_SCALE), pack_choice(XESS, 0), pack_choice(OWN, 0), NOT_TAKEN] {
            assert_eq!(taken_by_dlss_let_go(kept), None, "{kept:#x}");
        }
    }

    #[test]
    fn a_choice_that_draws_the_same_size_asks_for_no_frame_reset() {
        let quad = [2560, 1440];
        let of = |upscaler: u32, scale: f64| pack_choice(upscaler, (scale as f32).to_bits());
        let quality = of(DLSS, 2.0 / 3.0);
        assert_eq!(pack_choice(DLSS, TITLE_OWN_SCALE), quality, "upscaling off with frame generation on");
        assert!(draws_the_same(quality, of(DLSS, 0.67), quad));
        assert!(draws_the_same(of(FSR, 1.0 / 3.0), of(FSR, 0.33), quad));
        for (taken, asked, output) in [
            (quality, of(FSR, 2.0 / 3.0), quad),
            (quality, of(DLSS, 0.67), [3840, 2160]),
            (quality, of(DLSS, 0.66), quad),
            (of(DLSS, 1.0 / 3.0), quality, quad),
            (quality, pack_choice(OWN, 0), quad),
            (pack_choice(OWN, TITLE_OWN_SCALE), pack_choice(OWN, 0), quad),
            (NOT_TAKEN, quality, quad),
        ] {
            assert!(!draws_the_same(taken, asked, output), "{taken:#x} to {asked:#x} at {output:?}");
        }
    }

    #[test]
    fn each_console_counts_from_its_own_output_until_a_size_is_known() {
        for (console, own) in [(Console::SeriesX, [3840, 2160]), (Console::SeriesS, [1920, 1080])] {
            assert_eq!(output_on(console, None, None), own);
            assert_eq!(coroq_game::output::console_output(console == Console::SeriesS), own);
            assert_eq!(output_on(console, None, Some([2560, 1440])), [2560, 1440]);
            assert_eq!(output_on(console, Some([1280, 720]), Some([2560, 1440])), [1280, 720]);
        }
    }

    #[test]
    fn the_default_preset_follows_the_mode() {
        assert_eq!(choose(None, None, || Tier::Rtx40), (0, Why::Engine));
        assert_eq!(choose(None, Some(PRESET_RECOMMENDED), || Tier::Rtx50), (0, Why::Table));
        assert_eq!(choose(None, None, || Tier::Rtx30), (PRESET_K, Why::Card(Tier::Rtx30)));
        assert_eq!(choose(Some("k"), None, || Tier::Rtx40), (PRESET_K, Why::Environment));
        let table: Vec<u32> = sr_preset_hints(0).iter().map(|h| h.1).collect();
        assert_eq!(table, [PRESET_K, PRESET_K, PRESET_K, PRESET_K, PRESET_M, PRESET_L]);
        assert!(sr_preset_hints(PRESET_M).iter().all(|h| h.1 == PRESET_M));
        assert_eq!(expected(0, Why::Engine, 3), Some('M'));
        assert_eq!(expected(0, Why::Engine, 4), Some('L'));
    }
}

#[cfg(test)]
mod exact_dlaa_tests {
    use super::{PERF_QUALITY_DLAA, PERF_QUALITY_MAX_QUALITY, quality_of, quality_serves};

    #[test]
    fn dlaa_needs_an_exact_match_and_serves_no_smaller_render() {
        for dims in [[1920, 1080], [2560, 1440], [3440, 1440], [3840, 2160]] {
            assert_eq!(quality_of(dims, dims, true), PERF_QUALITY_DLAA, "{dims:?}");
        }
        for (render, output) in [([1920, 1072], [1920, 1080]), ([3840, 2144], [3840, 2160]), ([3776, 2128], [3840, 2160])] {
            assert_eq!(quality_of(render, output, true), PERF_QUALITY_MAX_QUALITY, "{render:?}");
            assert_eq!(quality_of(render, output, false), PERF_QUALITY_DLAA, "{render:?} as before");
        }
        assert_eq!(quality_of([2560, 1440], [3840, 2160], true), 2);
        assert_eq!(quality_of([2224, 1248], [3840, 2160], true), 1);
        assert_eq!(quality_of([1920, 1080], [3840, 2160], true), 0);
        assert_eq!(quality_of([1280, 720], [3840, 2160], true), 3);
        assert!(quality_serves(PERF_QUALITY_DLAA, [3840, 2160], [3840, 2160], true));
        assert!(!quality_serves(PERF_QUALITY_DLAA, [3840, 2160], [3456, 1944], true));
        assert!(quality_serves(PERF_QUALITY_DLAA, [3840, 2160], [3456, 1944], false));
        assert!(quality_serves(PERF_QUALITY_MAX_QUALITY, [3840, 2160], [3840, 2160], true));
        assert!(quality_serves(PERF_QUALITY_MAX_QUALITY, [3840, 2160], [3456, 1944], true));
    }
}

#[cfg(test)]
mod arc_chain_tests {
    use super::{DEFAULT, DLSS, FSR, OWN, Ready, XESS, answer};
    use crate::host::arc::is_arc;

    #[test]
    fn arc_takes_xess_before_fsr_in_auto() {
        assert!(is_arc(0x8086, 0xE20B, "Intel(R) Arc(TM) B580 Graphics"));
        assert!(is_arc(0x8086, 0x64A0, "Intel(R) Arc(TM) 140V GPU (16GB)"));
        assert!(is_arc(0x8086, 0xE20B, "Intel(R) Graphics"));
        assert!(!is_arc(0x8086, 0xA780, "Intel(R) UHD Graphics 770"));
        assert!(!is_arc(0x1002, 0x747E, "AMD Radeon RX 7800 XT"));
        let both = Ready { dlss: false, fsr: true, xess: true };
        assert_eq!(answer(DEFAULT, both, false, true, false), (XESS, false));
        assert_eq!(answer(DEFAULT, both, false, false, false), (FSR, false));
        assert_eq!(answer(DEFAULT, Ready { xess: false, ..both }, false, true, false), (FSR, false));
        assert_eq!(answer(DEFAULT, Ready { dlss: true, ..both }, false, true, false), (DLSS, false));
        assert_eq!(answer(OWN, both, true, true, false), (XESS, true));
        assert_eq!(answer(OWN, both, true, false, false), (FSR, true));
        assert_eq!(answer(FSR, both, false, true, false), (FSR, false));
    }
}
