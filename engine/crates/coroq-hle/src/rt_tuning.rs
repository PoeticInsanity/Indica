// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use coroq_game::hooks::ReflectionSites;
use coroq_gpu::diag::turns::Turns;
use coroq_gpu::presentation::upscale::rr::beer;
use coroq_gpu::raytracing::reflections::{PANES_SWITCH, panes_have_every_ray};

mod rays;

const GI_ROW: usize = 0x100;
const GI_TIERS: usize = 4;
const SPACING_STRIKES: u32 = 8;
const SPACING_LOOK_MS: u64 = 250;

const ROW_PROBE_SPACING: usize = 0x00;
const ROW_PROBE_MULT: usize = 0x04;
const ROW_PROBE_SCALE: usize = 0x0C;
const ROW_CAPS: [usize; 3] = [0x2C, 0x30, 0x38];
const ROW_SSR_STEPS: usize = 0x40;
const ROW_ROUGHNESS: usize = 0x70;
const ROW_ATLAS: usize = 0xF0;

const STOCK_BRIGHT_WEIGHT: f32 = 0.05;
const STOCK_REACH: [f32; 2] = [0.025, 0.05];
const STOCK_TRACE4: [f32; 4] = [75.0, 150.0, 75.0, 75.0];
const STOCK_LS: [f32; 3] = [1.0, 0.25, 0.75];
const SSR_STEPS: i32 = 32;
const ATLAS: i32 = 16;

const SHARP_SWITCH: &str = "COROQ_RR_SHARP_REFLECTIONS";
const TITLE_BLURS_FROM: f32 = 0.0;
const BLUR_NOTHING: f32 = 1.0e9;
const RAW_SWITCH: &str = "COROQ_RT_RAW_NEEDS_DENOISER";

const PANES: usize = 1;
const EVERY_RAY: [f32; 2] = rays::LEVELS[rays::ALL];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Tune {
    denoise: bool,
    spatial: i32,
    cap: i32,
    ramp: f32,
    bright_weight: f32,
    reach_scale: f32,
    trace_scale: f32,
    screen_hyst: f32,
    screen_weight: f32,
    hyst: [f32; 3],
    iters: i32,
    batch: u32,
    ls: [f32; 3],
}

const CRISP: Tune = Tune {
    denoise: true,
    spatial: 2,
    cap: 2,
    ramp: 3.0,
    bright_weight: 0.15,
    reach_scale: 2.0,
    trace_scale: 1.5,
    screen_hyst: 0.94,
    screen_weight: 5.0,
    hyst: [0.94, 0.90, 0.90],
    iters: 1,
    batch: 12,
    ls: STOCK_LS,
};

const MAX: Tune = Tune {
    denoise: true,
    spatial: 1,
    cap: 1,
    ramp: 2.0,
    bright_weight: 0.25,
    reach_scale: 3.0,
    trace_scale: 3.0,
    screen_hyst: 0.86,
    screen_weight: 3.5,
    hyst: [0.90, 0.82, 0.85],
    iters: 3,
    batch: 24,
    ls: [0.88, 0.35, 0.82],
};

const RAW: Tune = Tune {
    denoise: false,
    spatial: 0,
    cap: 1,
    ramp: 1.5,
    bright_weight: 0.30,
    reach_scale: 4.0,
    trace_scale: 1.5,
    screen_hyst: 0.94,
    screen_weight: 5.0,
    hyst: [0.94, 0.90, 0.90],
    iters: 1,
    batch: 12,
    ls: STOCK_LS,
};

const RR_LIGHT: Tune = Tune {
    denoise: true,
    spatial: 1,
    cap: 1,
    ramp: 2.0,
    bright_weight: 0.25,
    reach_scale: 3.0,
    trace_scale: 1.0,
    screen_hyst: 0.995,
    screen_weight: 8.0,
    hyst: [0.995, 0.95, 0.95],
    iters: 1,
    batch: 8,
    ls: STOCK_LS,
};

const OFF: u32 = 0;
const AUTO: u32 = 4;
const NAMES: [&str; 5] = ["off", "crisp", "max", "raw", "auto (crisp)"];
const WRITTEN: [&str; 6] = [
    "",
    "crisp",
    "max",
    "raw (reflection denoisers off)",
    "Ray Reconstruction light (the title's illumination, a short reflection history)",
    "crisp in place of raw, while neither Ray Reconstruction nor Ray Regeneration cleans the image (COROQ_RT_RAW_NEEDS_DENOISER)",
];

fn parse_mode(value: Option<&str>) -> (u32, bool) {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("" | "off" | "0" | "false") => (OFF, false),
        Some("auto") => (AUTO, true),
        Some("stock" | "keep") => (OFF, true),
        Some("crisp") => (1, true),
        Some("max") => (2, true),
        Some("raw" | "rr") => (3, true),
        Some(other) => {
            tracing::warn!("COROQ_RT_ULTRA={other}: expected auto, crisp, max, raw, stock or off; off");
            (OFF, false)
        }
    }
}

fn mode() -> (u32, bool) {
    static MODE: OnceLock<(u32, bool)> = OnceLock::new();
    *MODE.get_or_init(|| parse_mode(std::env::var("COROQ_RT_ULTRA").ok().as_deref()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RrDenoiser {
    Stock,
    Light,
    Raw,
}

fn parse_rr_denoiser(value: Option<&str>) -> RrDenoiser {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("light") => RrDenoiser::Light,
        Some("raw") => RrDenoiser::Raw,
        _ => RrDenoiser::Stock,
    }
}

fn parse_raw_needs_denoiser(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
}

fn raw_needs_denoiser() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| parse_raw_needs_denoiser(std::env::var(RAW_SWITCH).ok().as_deref()))
}

fn raw_fits() -> bool {
    use coroq_gpu::presentation::upscale::{regeneration, rr};
    rr::relied_on() || regeneration::relied_on() || !raw_needs_denoiser()
}

fn rr_denoiser() -> RrDenoiser {
    static ASKED: OnceLock<RrDenoiser> = OnceLock::new();
    *ASKED.get_or_init(|| parse_rr_denoiser(std::env::var("COROQ_RR_DENOISER").ok().as_deref()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sharp {
    Always,
    WithLookAtFullSize,
    Never,
}

fn parse_sharp(value: Option<&str>) -> Sharp {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true") => Sharp::Always,
        Some("0" | "off" | "false") => Sharp::Never,
        _ => Sharp::WithLookAtFullSize,
    }
}

fn sharp_asked() -> Sharp {
    static ASKED: OnceLock<Sharp> = OnceLock::new();
    *ASKED.get_or_init(|| parse_sharp(std::env::var(SHARP_SWITCH).ok().as_deref()))
}

fn sharp_wanted(asked: Sharp, look: bool, full_size: bool) -> bool {
    match asked {
        Sharp::Always => true,
        Sharp::WithLookAtFullSize => look && full_size,
        Sharp::Never => false,
    }
}

unsafe fn full_size(s: &Sites) -> bool {
    unsafe { read::<u8>(s.upscale) == FULL_SIZE }
}

fn sharp_now(s: &Sites) -> bool {
    static TURNS: Turns = Turns::of(SHARP_SWITCH);
    SHARP_READY.load(Relaxed)
        && sharp_wanted(sharp_asked(), TUNING.load(Relaxed), unsafe { full_size(s) })
        && coroq_gpu::presentation::upscale::rr::denoising()
        && TURNS.on()
}

fn sharp(t: Tune) -> Tune {
    Tune { cap: t.cap.min(1), ramp: 1.0, bright_weight: STOCK_BRIGHT_WEIGHT, reach_scale: 1.0, ..t }
}

fn side_row(side: u32) -> (i32, i32, f32) {
    match side {
        16 => (16, 2, 2.0),
        8 => (8, 1, 4.0),
        _ => (32, 4, 2.0),
    }
}

fn parse_q3_probes(value: Option<&str>) -> (i32, i32, f32) {
    match value.map(str::trim) {
        Some("16") => side_row(16),
        Some("8") => side_row(8),
        None | Some("" | "32") => side_row(32),
        Some(other) => {
            tracing::warn!("COROQ_RT_Q3_PROBES={other}: expected 32, 16 or 8; 32");
            (32, 4, 2.0)
        }
    }
}

fn q3_probes() -> (i32, i32, f32) {
    static P: OnceLock<(i32, i32, f32)> = OnceLock::new();
    *P.get_or_init(|| parse_q3_probes(std::env::var("COROQ_RT_Q3_PROBES").ok().as_deref()))
}

fn parse_experimental(value: Option<&str>) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true") => true,
        None | Some("" | "0" | "off" | "false" | "auto" | "default") => false,
        Some(other) => {
            tracing::warn!("COROQ_RT_EXPERIMENTAL={other}: expected on or off; off");
            false
        }
    }
}

fn experimental_asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| parse_experimental(std::env::var("COROQ_RT_EXPERIMENTAL").ok().as_deref()))
}

fn parse_gi_ultra(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
}

pub fn gi_ultra_free() -> bool {
    static FREE: OnceLock<bool> = OnceLock::new();
    *FREE.get_or_init(|| {
        let free = parse_gi_ultra(std::env::var("COROQ_RT_GI_ULTRA").ok().as_deref());
        tracing::info!(free, "ray tracing look: Ultra global illumination allowed (COROQ_RT_GI_ULTRA)");
        free
    })
}

pub fn gi_ultra_ready() -> bool {
    gi_ultra_free() && Q3_READY.load(Relaxed)
}

fn parse_probe_latch(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
}

fn probe_latch_asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| parse_probe_latch(std::env::var("COROQ_GI_PROBE_LATCH").ok().as_deref()))
}

fn parse_upscale_sync(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
}

fn upscale_sync_asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| parse_upscale_sync(std::env::var("COROQ_RT_UPSCALE_SYNC").ok().as_deref()))
}

fn upscale_for_tier(tier: i32, ultra_ready: bool) -> u8 {
    u8::from(tier != FULL_TIER || !ultra_ready)
}

const FULL_TIER: i32 = 3;
const RETAIL_UPSCALE: u8 = 1;
const FULL_SIZE: u8 = 0;

#[derive(Clone, Copy, Debug)]
struct Sites {
    high: usize,
    ultra: usize,
    gi_rows: usize,
    gi_tier: usize,
    upscale: usize,
    probe_clamp: usize,
    reflection: [usize; 8],
    illumination: [usize; 7],
    local_shadows: [usize; 3],
    blur_from: usize,
    refused: usize,
    ray_angles: [usize; rays::KINDS],
}

impl Sites {
    fn of(base: usize, sites: &ReflectionSites) -> Self {
        let t = &sites.tuning;
        let at = |rva: usize| base + rva;
        Sites {
            high: at(t.rows[0]),
            ultra: at(t.rows[1]),
            gi_rows: at(t.rows[1]) - (GI_TIERS - 1) * GI_ROW,
            gi_tier: at(sites.gi_tier),
            upscale: at(sites.upscale),
            probe_clamp: at(t.probe_clamp),
            reflection: t.reflection.map(at),
            illumination: t.illumination.map(at),
            local_shadows: t.local_shadows.map(at),
            blur_from: at(t.blur_from),
            refused: at(sites.refused),
            ray_angles: std::array::from_fn(|kind| at(sites.remap[rays::KINDS + kind])),
        }
    }

    fn reach(&self) -> usize {
        self.reflection[0]
    }
    fn caps(&self) -> [usize; 2] {
        [self.reflection[1], self.reflection[2]]
    }
    fn denoise(&self) -> usize {
        self.reflection[3]
    }
    fn bright_weight(&self) -> usize {
        self.reflection[4]
    }
    fn ramp(&self) -> usize {
        self.reflection[5]
    }
    fn trace4(&self) -> usize {
        self.reflection[6]
    }
    fn spatial(&self) -> usize {
        self.reflection[7]
    }
    fn screen_weight(&self) -> usize {
        self.illumination[0]
    }
    fn screen_hyst(&self) -> usize {
        self.illumination[1]
    }
    fn hyst(&self) -> [usize; 3] {
        [self.illumination[2], self.illumination[3], self.illumination[4]]
    }
    fn iters(&self) -> usize {
        self.illumination[5]
    }
    fn batch(&self) -> usize {
        self.illumination[6]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Stock {
    denoise: u8,
    spatial: i32,
    caps: [i32; 2],
    ramp: f32,
    bright_weight: f32,
    reach: [f32; 2],
    trace4: [f32; 4],
    screen_hyst: f32,
    screen_weight: f32,
    hyst: [f32; 3],
    iters: i32,
    batch: u32,
    ls: [f32; 3],
}

static SITES: OnceLock<Sites> = OnceLock::new();
static STOCK: OnceLock<Stock> = OnceLock::new();
static STOCK_OK: AtomicBool = AtomicBool::new(false);
static SHARP_READY: AtomicBool = AtomicBool::new(false);
static SHARP: AtomicBool = AtomicBool::new(false);
static TUNING: AtomicBool = AtomicBool::new(false);
static Q3_READY: AtomicBool = AtomicBool::new(false);
static GUARD_READY: AtomicBool = AtomicBool::new(false);
static WROTE: AtomicU32 = AtomicU32::new(0);
static LATCHED: AtomicBool = AtomicBool::new(false);
static SPACING_DRIFT: AtomicU32 = AtomicU32::new(0);
static SPACING_SAID: AtomicBool = AtomicBool::new(false);
static SPACING_NEXT: AtomicU64 = AtomicU64::new(0);
static RESET_HOOKED: AtomicBool = AtomicBool::new(false);
static RESET_SEEN: AtomicBool = AtomicBool::new(false);
static UPSCALE_SYNC: AtomicBool = AtomicBool::new(false);
static UPSCALE_WROTE: AtomicU32 = AtomicU32::new(u32::MAX);
static DENOISER: BetweenFrames = BetweenFrames::new();

unsafe fn read<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_volatile() }
}

unsafe fn write<T: Copy + PartialEq>(at: usize, v: T) {
    unsafe {
        let p = at as *mut T;
        if p.read_volatile() != v {
            p.write_volatile(v);
        }
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

unsafe fn stock_mismatches(s: &Sites) -> Vec<&'static str> {
    let mut bad = Vec::new();
    unsafe {
        let f = |at| read::<f32>(at);
        let i = |at| read::<i32>(at);
        if i(s.high + ROW_SSR_STEPS) != 24 {
            bad.push("High screen-space steps");
        }
        if i(s.high + ROW_ATLAS) != 16 {
            bad.push("High probe atlas");
        }
        if !near(f(s.high + ROW_ROUGHNESS), 0.5) || !near(f(s.high + ROW_ROUGHNESS + 4), 0.75) {
            bad.push("High roughness");
        }
        if !near(f(s.ramp()), 8.0) {
            bad.push("reflection ramp");
        }
        if !near(f(s.bright_weight()), STOCK_BRIGHT_WEIGHT) {
            bad.push("reflection weight of bright light");
        }
        if !near(f(s.reach()), 0.025) || !near(f(s.reach() + 4), 0.05) {
            bad.push("reflection reach");
        }
        if !near(f(s.trace4()), 75.0) || !near(f(s.trace4() + 4), 150.0) {
            bad.push("reflection trace distance");
        }
        if !near(f(s.screen_hyst()), 0.995) || !near(f(s.screen_weight()), 8.0) {
            bad.push("screen probes");
        }
        let [h1, h2, h3] = s.hyst();
        if !near(f(h1), 0.995) || !near(f(h2), 0.95) || !near(f(h3), 0.95) {
            bad.push("radiance cache");
        }
        if i(s.iters()) != 1 || i(s.batch()) != 8 {
            bad.push("radiance cache rate");
        }
        let [blend, base1, base2] = s.local_shadows;
        if !near(f(blend), STOCK_LS[0]) || !near(f(base1), STOCK_LS[1]) || !near(f(base2), STOCK_LS[2]) {
            bad.push("local shadows");
        }
    }
    bad
}

unsafe fn ultra_mismatches(s: &Sites) -> Vec<&'static str> {
    let mut bad = Vec::new();
    unsafe {
        let i = |at| read::<i32>(at);
        if i(s.ultra + ROW_PROBE_SPACING) != 8
            || i(s.ultra + ROW_PROBE_MULT) != 1
            || !near(read::<f32>(s.ultra + ROW_PROBE_SCALE), 4.0)
        {
            bad.push("Ultra screen probes");
        }
        if ROW_CAPS.iter().any(|&c| i(s.ultra + c) != 16) {
            bad.push("Ultra reflection passes");
        }
        if i(s.probe_clamp) != 32 {
            bad.push("probe spacing bound");
        }
    }
    bad
}

pub fn ultra_row_known(base: usize, sites: &ReflectionSites) -> bool {
    unsafe { ultra_mismatches(&Sites::of(base, sites)) }.is_empty()
}

unsafe fn read_stock(s: &Sites) -> Stock {
    unsafe {
        let [c1, c2] = s.caps();
        let [h1, h2, h3] = s.hyst();
        let [blend, base1, base2] = s.local_shadows;
        Stock {
            denoise: read(s.denoise()),
            spatial: read(s.spatial()),
            caps: [read(c1), read(c2)],
            ramp: read(s.ramp()),
            bright_weight: read(s.bright_weight()),
            reach: read(s.reach()),
            trace4: read(s.trace4()),
            screen_hyst: read(s.screen_hyst()),
            screen_weight: read(s.screen_weight()),
            hyst: [read(h1), read(h2), read(h3)],
            iters: read(s.iters()),
            batch: read(s.batch()),
            ls: [read(blend), read(base1), read(base2)],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Denoiser {
    on: u8,
    blurred: i32,
    once: bool,
}

unsafe fn write_denoiser(s: &Sites, d: Denoiser) {
    unsafe {
        if d.on == 0 {
            write(s.denoise(), d.on);
            write(s.spatial(), d.blurred);
        } else {
            write(s.spatial(), d.blurred);
            write(s.denoise(), d.on);
        }
    }
}

const OF_BEER: Denoiser = Denoiser { on: 1, blurred: beer::BLUR_OF_ITS_IMAGES, once: false };

unsafe fn read_denoiser(s: &Sites) -> Denoiser {
    unsafe { Denoiser { on: read(s.denoise()), blurred: read(s.spatial()), once: false } }
}

fn that_filters(d: Denoiser) -> Denoiser {
    if d.on != 0 && d.blurred > 0 { d } else { Denoiser { on: 1, blurred: CRISP.spatial, once: false } }
}

#[derive(Clone, Copy)]
struct Laid {
    over: Denoiser,
    titles: Denoiser,
}

struct BetweenFrames {
    hooked: AtomicBool,
    asked: Mutex<Option<Denoiser>>,
    laid: Mutex<Option<Laid>>,
}

impl BetweenFrames {
    const fn new() -> Self {
        Self { hooked: AtomicBool::new(false), asked: Mutex::new(None), laid: Mutex::new(None) }
    }

    unsafe fn give(&self, s: &Sites, d: Denoiser) {
        if self.hooked.load(Relaxed) {
            *self.asked.lock().unwrap_or_else(|e| e.into_inner()) = Some(d);
        } else {
            unsafe { write_denoiser(s, d) };
        }
    }

    unsafe fn frame_begins(&self, s: &Sites, raw: Option<bool>) {
        let mut asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
        let given = asked.map(|d| Denoiser { once: false, ..d });
        asked.take_if(|d| d.once);
        let Some(raw) = raw else {
            if let Some(d) = given {
                unsafe { write_denoiser(s, d) };
            }
            return;
        };
        let mut laid = self.laid.lock().unwrap_or_else(|e| e.into_inner());
        let seen = unsafe { read_denoiser(s) };
        let titles = given.or(laid.filter(|laid| laid.over == seen).map(|laid| laid.titles)).unwrap_or(seen);
        let over = if raw { OF_BEER } else { that_filters(titles) };
        *laid = Some(Laid { over, titles });
        unsafe {
            write_denoiser(s, over);
            if raw {
                write(s.refused, 1u8);
            }
        }
    }
}

unsafe fn apply_tune(s: &Sites, t: Tune) {
    let [c1, c2] = s.caps();
    let [h1, h2, h3] = s.hyst();
    let [blend, base1, base2] = s.local_shadows;
    unsafe {
        DENOISER.give(s, Denoiser { on: u8::from(t.denoise), blurred: if t.denoise { t.spatial } else { 0 }, once: false });
        write(c1, t.cap);
        write(c2, t.cap);
        write(s.ramp(), t.ramp);
        write(s.bright_weight(), t.bright_weight);
        write(s.reach(), STOCK_REACH.map(|a| (a * t.reach_scale).clamp(0.005, 0.5)));
        write(s.trace4(), STOCK_TRACE4.map(|d| (d * t.trace_scale).clamp(50.0, 600.0)));
        write(s.screen_hyst(), t.screen_hyst);
        write(s.screen_weight(), t.screen_weight);
        write(h1, t.hyst[0]);
        write(h2, t.hyst[1]);
        write(h3, t.hyst[2]);
        write(s.iters(), t.iters);
        write(s.batch(), t.batch);
        write(blend, t.ls[0]);
        write(base1, t.ls[1]);
        write(base2, t.ls[2]);
    }
}

unsafe fn restore(s: &Sites, k: &Stock) {
    let [c1, c2] = s.caps();
    let [h1, h2, h3] = s.hyst();
    let [blend, base1, base2] = s.local_shadows;
    unsafe {
        DENOISER.give(s, Denoiser { on: k.denoise, blurred: k.spatial, once: true });
        write(c1, k.caps[0]);
        write(c2, k.caps[1]);
        write(s.ramp(), k.ramp);
        write(s.bright_weight(), k.bright_weight);
        write(s.reach(), k.reach);
        write(s.trace4(), k.trace4);
        write(s.screen_hyst(), k.screen_hyst);
        write(s.screen_weight(), k.screen_weight);
        write(h1, k.hyst[0]);
        write(h2, k.hyst[1]);
        write(h3, k.hyst[2]);
        write(s.iters(), k.iters);
        write(s.batch(), k.batch);
        write(blend, k.ls[0]);
        write(base1, k.ls[1]);
        write(base2, k.ls[2]);
    }
}

unsafe fn hold_blur(s: &Sites, off: bool) {
    unsafe { write(s.blur_from, if off { BLUR_NOTHING } else { TITLE_BLURS_FROM }) };
    if SHARP.swap(off, Relaxed) != off {
        if off {
            tracing::info!("ray tracing look: the reflections reach Ray Reconstruction without the title's own blur ({SHARP_SWITCH})");
        } else {
            tracing::info!("ray tracing look: the title's own blur of the reflections is back ({SHARP_SWITCH})");
        }
    }
}

fn angles_to_write(seen: [f32; 2], every_ray: bool, kept: &mut [f32; 2]) -> [f32; 2] {
    let known = |angles: [f32; 2]| rays::known(angles) || rays::LEVELS.contains(&angles);
    if seen == EVERY_RAY {
        return if every_ray || !known(*kept) { EVERY_RAY } else { *kept };
    }
    *kept = seen;
    if every_ray && known(seen) { EVERY_RAY } else { seen }
}

unsafe fn hold_pane_rays(s: &Sites, every_ray: bool) {
    static KEPT: Mutex<[f32; 2]> = Mutex::new([0.0; 2]);
    static HELD: AtomicBool = AtomicBool::new(false);
    if !every_ray && !HELD.load(Relaxed) {
        return;
    }
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let angles = unsafe { angles_to_write(read(s.ray_angles[PANES]), every_ray, &mut kept) };
    unsafe { write(s.ray_angles[PANES], angles) };
    let held = angles == EVERY_RAY;
    if HELD.swap(held, Relaxed) != held {
        tracing::info!(
            held,
            titles = ?*kept,
            "reflections: {} ({PANES_SWITCH})",
            if held { "every piece of a window pane has its ray" } else { "the title shares out the rays of window panes" }
        );
    }
}

fn place_sharp(s: &Sites) {
    let asked = sharp_asked();
    if sharp_wanted(asked, mode().0 != OFF, true) {
        let from: f32 = unsafe { read(s.blur_from) };
        if from != TITLE_BLURS_FROM {
            tracing::warn!(from, "ray tracing look: the title's own blur does not begin where it was expected; it is left as it is");
            return;
        }
        SHARP_READY.store(true, Relaxed);
    }
    tracing::info!(
        when = match asked {
            Sharp::Always => "always",
            Sharp::WithLookAtFullSize => "with a look, for reflections of full size",
            Sharp::Never => "never",
        },
        "ray tracing look: while Ray Reconstruction denoises, no blur of the title's own on the reflections, and its own \
         weight for their bright light ({SHARP_SWITCH})"
    );
}

fn tune_for_mode(m: u32, raw_fits: bool) -> (u32, Tune) {
    match m {
        2 => (2, MAX),
        3 if raw_fits => (3, RAW),
        3 => (5, CRISP),
        _ => (1, CRISP),
    }
}

fn effective_tune(mode: u32, chosen: bool, rr: RrDenoiser, rr_active: bool, raw_fits: bool) -> Option<(u32, Tune)> {
    if mode != OFF {
        return Some(tune_for_mode(mode, raw_fits));
    }
    if chosen || !rr_active {
        return None;
    }
    match rr {
        RrDenoiser::Stock => None,
        RrDenoiser::Light => Some((4, RR_LIGHT)),
        RrDenoiser::Raw => Some((3, RAW)),
    }
}

fn tune_now() -> Option<(u32, Tune)> {
    let (m, chosen) = mode();
    effective_tune(m, chosen, rr_denoiser(), coroq_gpu::presentation::upscale::rr::denoising(), raw_fits())
}

fn held_side(asked: u32, what: &'static str) -> u32 {
    use coroq_gpu::raytracing::reflections as rays;
    let render = coroq_gpu::presentation::upscale::dlss::render_size_after_reset();
    let side = if rays::probes_guard_asked() { rays::probes_within(asked, render) } else { asked };
    if rays::set_probes_written(rays::ProbesWritten { asked, side, render }) {
        let [width, height] = render;
        let probes = rays::probe_count(side, render);
        if side != asked {
            tracing::info!(
                side,
                asked,
                probes,
                would_be = rays::probe_count(asked, render),
                "global illumination: {what}: screen probes of {side} pixels in place of {asked} at a render size of \
                 {width}x{height}: the title's ray-binning record names {} probes at most, and past it the lower part of \
                 the picture is lost ({}=0 leaves the side as asked)",
                rays::MOST_PROBES,
                rays::PROBES_GUARD_SWITCH
            );
        } else if probes > rays::MOST_PROBES {
            tracing::warn!(
                side,
                probes,
                "global illumination: {what}: screen probes of {side} pixels at a render size of {width}x{height} number \
                 more than the {} the title's ray-binning record names: the lower part of the picture is lost ({}=0 is set)",
                rays::MOST_PROBES,
                rays::PROBES_GUARD_SWITCH
            );
        } else {
            tracing::info!(side, probes, "global illumination: {what}: screen probes of {side} pixels at a render size of {width}x{height}");
        }
    }
    side
}

unsafe fn widen_retail_row(s: &Sites) {
    const RETAIL: i32 = 8;
    let side = held_side(RETAIL as u32, "the Ultra row") as i32;
    let (spacing, mult, scale) = if side == RETAIL { (RETAIL, 1, 4.0) } else { side_row(side as u32) };
    unsafe {
        write(s.ultra + ROW_PROBE_SPACING, spacing);
        write(s.ultra + ROW_PROBE_MULT, mult);
        write(s.ultra + ROW_PROBE_SCALE, scale);
        if !LATCHED.load(Relaxed) && side != RETAIL && read::<i32>(s.probe_clamp) < spacing {
            write(s.probe_clamp, spacing);
        }
    }
}

unsafe fn write_ultra_caps(s: &Sites) {
    let may_blur = beer::armed() || raw_needs_denoiser() || tune_now().is_none_or(|(_, t)| t.denoise);
    let (cap, passes) = if may_blur { (2, 2) } else { (1, 0) };
    unsafe {
        write(s.ultra + ROW_CAPS[0], cap);
        write(s.ultra + ROW_CAPS[1], cap);
        write(s.ultra + ROW_CAPS[2], passes);
    }
}

unsafe fn write_ultra_row(s: &Sites, reset_clamp: bool) {
    let (asked, ..) = q3_probes();
    let (spacing, mult, scale) = side_row(held_side(asked as u32, "the Ultra row of COROQ_RT_Q3_PROBES"));
    unsafe {
        write_ultra_caps(s);
        write(s.ultra + ROW_PROBE_SPACING, spacing);
        write(s.ultra + ROW_PROBE_MULT, mult);
        write(s.ultra + ROW_PROBE_SCALE, scale);
        write(s.ultra + ROW_ATLAS, ATLAS);
        if reset_clamp && !LATCHED.load(Relaxed) {
            write(s.probe_clamp, spacing.max(8));
        }
    }
}

unsafe fn rewrite_ultra_row(s: &Sites) {
    unsafe {
        if LATCHED.load(Relaxed) {
            write_ultra_caps(s);
        } else {
            write_ultra_row(s, false);
        }
    }
}

fn place_probe_latch(base: usize, sites: &ReflectionSites) {
    if !probe_latch_asked() {
        tracing::info!(
            "global illumination: the screen probes' reset keeps the smaller of its last spacing and the tier's row \
             (COROQ_GI_PROBE_LATCH=0)"
        );
        return;
    }
    let p = sites.probe_latch;
    let at = base + p.rva;
    if unsafe { std::slice::from_raw_parts(at as *const u8, p.expected.len()) } != p.expected {
        tracing::warn!(
            "global illumination: the screen probes' reset at title+{:#x} is not the code expected; it keeps the smaller \
             of its last spacing and the tier's row",
            p.rva
        );
        return;
    }
    match unsafe { coroq_loader::patch(at, p.expected, p.patched) } {
        Ok(()) => {
            LATCHED.store(true, Relaxed);
            tracing::info!(
                "global illumination: the screen probes take their spacing from the running tier's row at each reset \
                 (COROQ_GI_PROBE_LATCH)"
            );
        }
        Err(e) => tracing::warn!("global illumination: the screen probes' reset at title+{:#x} not patched: {e}", p.rva),
    }
}

fn place_upscale_sync(s: &Sites, grid_placed: bool) -> bool {
    if !upscale_sync_asked() {
        tracing::info!(
            "reflections: the reflections' upscale switch is left to the title at every GI tier (COROQ_RT_UPSCALE_SYNC=0)"
        );
        return true;
    }
    if grid_placed {
        tracing::info!(
            "reflections: the reflections' upscale switch follows the grid placed at the start, not the GI tier \
             (COROQ_RT_UPSCALE_SYNC)"
        );
        return true;
    }
    let retail: u8 = unsafe { read(s.upscale) };
    if retail != RETAIL_UPSCALE {
        tracing::warn!(
            upscale = retail,
            "reflections: the reflections' upscale switch is not the title's own 1; it is left as it is (COROQ_RT_UPSCALE_SYNC)"
        );
        return false;
    }
    UPSCALE_SYNC.store(true, Relaxed);
    tracing::info!(
        "reflections: the reflections' upscale switch follows the GI tier, off at Ultra's full-resolution reflections \
         and on below, at each reset and four times a second (COROQ_RT_UPSCALE_SYNC)"
    );
    true
}

fn place_ultra_guards(s: &Sites, at_reset: bool, lists_detached: bool, upscale_known: bool) {
    let bad = unsafe { ultra_mismatches(s) };
    if !bad.is_empty() {
        tracing::warn!("ray tracing look: the Ultra row is not the title's own ({}); High only", bad.join(", "));
        return;
    }
    if !(at_reset && lists_detached && upscale_known) {
        tracing::warn!(
            at_reset,
            lists_detached,
            upscale_known,
            "ray tracing look: Ultra global illumination needs the reflections' reset, their teardown and their upscale \
             switch; High only"
        );
        return;
    }
    unsafe { write_ultra_row(s, true) };
    Q3_READY.store(true, Relaxed);
    tracing::info!(
        probes = q3_probes().0,
        probe_atlas = ATLAS,
        "ray tracing look: the Ultra row has its guards: short reflection passes, High's probe atlas and the probes of \
         COROQ_RT_Q3_PROBES (COROQ_RT_GI_ULTRA, COROQ_RT_EXPERIMENTAL)"
    );
}

unsafe fn sync_upscale(s: &Sites) {
    if !UPSCALE_SYNC.load(Relaxed) {
        return;
    }
    let tier: i32 = unsafe { read(s.gi_tier) };
    let upscale = upscale_for_tier(tier, Q3_READY.load(Relaxed));
    unsafe { write(s.upscale, upscale) };
    if UPSCALE_WROTE.swap(u32::from(upscale), Relaxed) != u32::from(upscale) {
        tracing::info!(tier, upscale, "reflections: the reflections' upscale switch set for the running GI tier");
    }
}

fn spacing_drifted(row: i32, live: i32) -> bool {
    row > 0 && live > 0 && live != row
}

unsafe fn running_row(s: &Sites) -> Option<(i32, usize)> {
    let tier: i32 = unsafe { read(s.gi_tier) };
    let index = usize::try_from(tier).ok().filter(|&t| t < GI_TIERS)?;
    Some((tier, s.gi_rows + index * GI_ROW))
}

unsafe fn probe_spacing_drift(s: &Sites) -> Option<(i32, i32, i32)> {
    unsafe {
        let (tier, row) = running_row(s)?;
        let row: i32 = read(row + ROW_PROBE_SPACING);
        let live: i32 = read(s.probe_clamp);
        spacing_drifted(row, live).then_some((tier, row, live))
    }
}

fn spacing_strike(drifting: bool, strikes: &AtomicU32, said: &AtomicBool) -> bool {
    if !drifting {
        strikes.store(0, Relaxed);
        return false;
    }
    strikes.fetch_add(1, Relaxed) + 1 >= SPACING_STRIKES && !said.swap(true, Relaxed)
}

fn spacing_due(now: u64, next: &AtomicU64) -> bool {
    let due = next.load(Relaxed);
    now >= due && next.compare_exchange(due, now + SPACING_LOOK_MS, Relaxed, Relaxed).is_ok()
}

fn watch_spacing(s: &Sites) {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let now = EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if SPACING_SAID.load(Relaxed)
        || (RESET_HOOKED.load(Relaxed) && !RESET_SEEN.load(Relaxed))
        || !spacing_due(now, &SPACING_NEXT)
    {
        return;
    }
    let drift = unsafe { probe_spacing_drift(s) };
    if spacing_strike(drift.is_some(), &SPACING_DRIFT, &SPACING_SAID)
        && let Some((tier, row, live)) = drift
    {
        tracing::warn!(
            tier,
            row,
            live,
            latched = LATCHED.load(Relaxed),
            "global illumination: the screen probes' spacing differs from the GI tier's row; the probes can crawl as \
             moving light on foliage at night until the next start"
        );
    }
}

pub fn install(base: usize, sites: &ReflectionSites, at_reset: bool, lists_detached: bool, grid_placed: bool) {
    let s = Sites::of(base, sites);
    if SITES.set(s).is_err() {
        return;
    }
    RESET_HOOKED.store(at_reset, Relaxed);
    place_probe_latch(base, sites);
    let upscale_known = place_upscale_sync(&s, grid_placed);
    let (m, chosen) = mode();
    let q2plus = experimental_asked();
    if q2plus || gi_ultra_free() {
        place_ultra_guards(&s, at_reset, lists_detached, upscale_known);
    }
    unsafe { sync_upscale(&s) };
    place_sharp(&s);
    if !Q3_READY.load(Relaxed) && coroq_gpu::raytracing::reflections::probes_guard_asked() {
        let ultra_bad = unsafe { ultra_mismatches(&s) };
        if !at_reset {
            tracing::info!("global illumination: the screen probes' side is left as the Ultra row has it (no reset hook)");
        } else if !ultra_bad.is_empty() {
            tracing::warn!(
                "global illumination: the Ultra row is not the title's own ({}); its screen probes' side is left as it is",
                ultra_bad.join(", ")
            );
        } else {
            GUARD_READY.store(true, Relaxed);
            tracing::info!(
                "global illumination: the Ultra row's screen probes widen where the render size holds more than {} of them \
                 (COROQ_RT_PROBES_GUARD)",
                coroq_gpu::raytracing::reflections::MOST_PROBES
            );
        }
    }
    if m == OFF && (chosen || rr_denoiser() == RrDenoiser::Stock) && !q2plus {
        tracing::info!(
            "ray tracing look: the title's own (COROQ_RT_EXPERIMENTAL=0, COROQ_RT_ULTRA=off, COROQ_RR_DENOISER=stock)"
        );
        return;
    }
    let bad = unsafe { stock_mismatches(&s) };
    if !bad.is_empty() {
        tracing::warn!("ray tracing look: not the title's own values ({}); left as they are", bad.join(", "));
        return;
    }
    let _ = STOCK.set(unsafe { read_stock(&s) });
    STOCK_OK.store(true, Relaxed);
    if q2plus {
        unsafe { write(s.high + ROW_SSR_STEPS, SSR_STEPS) };
        tracing::info!("ray tracing look: {SSR_STEPS} screen-space steps at High (COROQ_RT_EXPERIMENTAL)");
    } else {
        tracing::info!("ray tracing look: the title's quality rows (COROQ_RT_EXPERIMENTAL=0)");
    }
    if m != OFF {
        TUNING.store(true, Relaxed);
        tracing::info!(preset = NAMES[m as usize], "ray tracing look: live reflection and illumination values (COROQ_RT_ULTRA)");
    } else {
        tracing::info!(
            rr_denoiser = ?rr_denoiser(),
            "ray tracing look: the title's live values; COROQ_RR_DENOISER acts while Ray Reconstruction denoises \
             (COROQ_RT_ULTRA=off)"
        );
    }
}

pub fn at_reset() {
    let Some(s) = SITES.get() else { return };
    RESET_SEEN.store(true, Relaxed);
    if Q3_READY.load(Relaxed) {
        unsafe { write_ultra_row(s, true) };
    } else if GUARD_READY.load(Relaxed) {
        unsafe { widen_retail_row(s) };
    }
    unsafe { sync_upscale(s) };
}

pub fn frame() {
    let Some(s) = SITES.get() else { return };
    watch_spacing(s);
    unsafe { sync_upscale(s) };
    let for_rr = sharp_now(s);
    if SHARP_READY.load(Relaxed) {
        unsafe { hold_blur(s, for_rr && !beer::armed()) };
    }
    if !beer::armed() {
        unsafe { rays::each_picture(s.ray_angles, running_row(s).map(|(_, row)| row)) };
        unsafe { hold_pane_rays(s, panes_have_every_ray() || rays::all_asked_for()) };
    }
    if !TUNING.load(Relaxed) && !STOCK_OK.load(Relaxed) {
        return;
    }
    match tune_now() {
        Some((which, t)) => {
            unsafe { apply_tune(s, if for_rr { sharp(t) } else { t }) };
            if WROTE.swap(which, Relaxed) != which {
                if Q3_READY.load(Relaxed) {
                    unsafe { rewrite_ultra_row(s) };
                }
                tracing::info!(preset = WRITTEN[which as usize], chosen = mode().1, "ray tracing look: live values written");
            }
        }
        None => {
            if WROTE.swap(0, Relaxed) != 0 {
                if let Some(k) = STOCK.get() {
                    unsafe { restore(s, k) };
                }
                if Q3_READY.load(Relaxed) {
                    unsafe { rewrite_ultra_row(s) };
                }
                tracing::info!("ray tracing look: the title's live values back (Ray Reconstruction does not denoise)");
            }
        }
    }
}

pub fn render_thread_hooked() {
    DENOISER.hooked.store(true, Relaxed);
}

pub fn images_begin_hooked() -> bool {
    DENOISER.hooked.load(Relaxed)
}

pub fn render_frame_begins() {
    let raw = beer::image_begins();
    if let Some(s) = SITES.get() {
        unsafe { DENOISER.frame_begins(s, raw) };
    }
}

pub fn armed() -> bool {
    TUNING.load(Relaxed) || STOCK_OK.load(Relaxed)
}

pub fn watched() -> bool {
    armed() || SITES.get().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_presets_keep_their_values_in_range() {
        for t in [CRISP, MAX, RAW, RR_LIGHT] {
            assert!(t.ramp >= 1.0 && t.bright_weight <= 0.5 && t.trace_scale <= 3.0);
            assert!(t.hyst.iter().all(|h| (0.5..1.0).contains(h)));
        }
        assert!(!RAW.denoise && RAW.spatial == 0);
        assert_eq!(RR_LIGHT.ls, STOCK_LS);
    }

    #[test]
    fn the_switches_default_to_the_title_look() {
        assert_eq!(parse_mode(None), (OFF, false));
        assert_eq!(parse_mode(Some("auto")), (AUTO, true));
        assert_eq!(parse_mode(Some(" crisp ")), (1, true));
        assert_eq!(parse_mode(Some("max")), (2, true));
        assert_eq!(parse_mode(Some("rr")), (3, true));
        assert_eq!(parse_mode(Some("off")), (OFF, false));
        assert_eq!(parse_mode(Some("stock")), (OFF, true));
        assert_eq!(tune_for_mode(AUTO, false), (1, CRISP));
        assert!(!parse_experimental(None) && parse_experimental(Some("1")) && parse_experimental(Some(" On ")));
        assert!(!parse_experimental(Some("0")) && !parse_experimental(Some(" off ")) && !parse_experimental(Some("auto")));
        assert_eq!(parse_q3_probes(None), (32, 4, 2.0));
        assert_eq!(parse_q3_probes(Some("8")), (8, 1, 4.0));
        assert_eq!(side_row(16), (16, 2, 2.0));
        assert_eq!(side_row(32), parse_q3_probes(Some("32")));
        assert!(!parse_gi_ultra(None) && !parse_gi_ultra(Some("0")) && parse_gi_ultra(Some("1")));
        assert_eq!(parse_rr_denoiser(None), RrDenoiser::Stock);
        assert_eq!(parse_rr_denoiser(Some(" Light ")), RrDenoiser::Light);
    }

    #[test]
    fn a_chosen_preset_wins_and_the_rr_denoiser_needs_off() {
        assert_eq!(effective_tune(1, true, RrDenoiser::Raw, true, true), Some((1, CRISP)));
        assert_eq!(effective_tune(OFF, true, RrDenoiser::Light, true, true), None);
        assert_eq!(effective_tune(OFF, false, RrDenoiser::Light, true, true), Some((4, RR_LIGHT)));
        assert_eq!(effective_tune(OFF, false, RrDenoiser::Light, false, false), None);
        assert_eq!(effective_tune(OFF, false, RrDenoiser::Raw, true, true), Some((3, RAW)));
        assert_eq!(effective_tune(OFF, false, RrDenoiser::Stock, true, true), None);
    }

    #[test]
    fn raw_is_crisp_where_no_ray_denoiser_is_on() {
        for rr in [RrDenoiser::Stock, RrDenoiser::Light, RrDenoiser::Raw] {
            let (which, alone) = effective_tune(3, true, rr, false, false).unwrap();
            assert!(alone.denoise && alone.spatial > 0, "nothing else cleans the reflections");
            assert_eq!((alone, WRITTEN[which as usize].starts_with("crisp in place of raw")), (CRISP, true));
            assert_eq!(effective_tune(3, true, rr, false, true), Some((3, RAW)));
            assert_eq!(effective_tune(3, true, rr, true, true), Some((3, RAW)));
            for (mode, tune) in [(1, CRISP), (2, MAX), (AUTO, CRISP)] {
                assert_eq!(effective_tune(mode, true, rr, false, false).unwrap().1, tune, "{mode}");
            }
        }
        for value in [None, Some(""), Some("1"), Some(" On ")] {
            assert!(parse_raw_needs_denoiser(value));
        }
        for value in [Some("0"), Some(" OFF "), Some("false")] {
            assert!(!parse_raw_needs_denoiser(value));
        }
    }

    fn reflections_at(reflection: [usize; 8]) -> Sites {
        Sites {
            high: 0,
            ultra: 0,
            gi_rows: 0,
            gi_tier: 0,
            upscale: 0,
            probe_clamp: 0,
            reflection,
            illumination: [0; 7],
            local_shadows: [0; 3],
            blur_from: 0,
            refused: 0,
            ray_angles: [0; rays::KINDS],
        }
    }

    #[test]
    fn the_blur_has_its_size_before_the_denoiser_goes_on_and_until_it_is_off() {
        let mut one_place = 0u32;
        let at = &raw mut one_place as usize;
        let s = reflections_at([at; 8]);
        let written_last = |on, blurred| unsafe {
            write_denoiser(&s, Denoiser { on, blurred, once: false });
            read::<u32>(at)
        };
        assert_eq!(written_last(1, 2), 1, "the denoiser goes on last");
        assert_eq!(written_last(0, 2), 2, "the blur's size changes last");
    }

    #[test]
    fn the_denoiser_changes_between_two_frames_and_never_while_one_is_recorded() {
        let mut memory = [0u32; 2];
        let base = memory.as_mut_ptr() as usize;
        let s = reflections_at([0, 0, 0, base, 0, 0, 0, base + 4]);
        let seen = || unsafe { (read::<u8>(s.denoise()), read::<i32>(s.spatial())) };
        let look = |on, blurred| Denoiser { on, blurred, once: false };
        let denoiser = BetweenFrames::new();
        unsafe {
            denoiser.give(&s, look(1, 2));
            assert_eq!(seen(), (1, 2), "no hook on the render thread: at once");
            denoiser.hooked.store(true, Relaxed);
            denoiser.give(&s, look(0, 0));
            assert_eq!(seen(), (1, 2), "a frame is being recorded");
            denoiser.frame_begins(&s, None);
            assert_eq!(seen(), (0, 0));
            write_denoiser(&s, look(1, 4));
            denoiser.frame_begins(&s, None);
            assert_eq!(seen(), (0, 0), "a look holds after the title's own reset");
            denoiser.give(&s, Denoiser { on: 1, blurred: 4, once: true });
            denoiser.frame_begins(&s, None);
            assert_eq!(seen(), (1, 4));
            write_denoiser(&s, look(1, 16));
            denoiser.frame_begins(&s, None);
            assert_eq!(seen(), (1, 16), "given back to the title, its values are its own");
        }
    }

    struct Title {
        memory: Box<[u32; 3]>,
        sites: Sites,
        denoiser: BetweenFrames,
    }

    impl Title {
        fn with(on: u8, blurred: i32) -> Title {
            let mut memory = Box::new([0u32; 3]);
            let base = memory.as_mut_ptr() as usize;
            let sites = Sites { refused: base + 8, ..reflections_at([0, 0, 0, base, 0, 0, 0, base + 4]) };
            unsafe { write_denoiser(&sites, Denoiser { on, blurred, once: false }) };
            let denoiser = BetweenFrames::new();
            denoiser.hooked.store(true, Relaxed);
            Title { memory, sites, denoiser }
        }

        fn image(&mut self, raw: bool) -> (u8, i32, bool) {
            self.memory[2] = 0;
            unsafe { self.denoiser.frame_begins(&self.sites, Some(raw)) };
            unsafe { (read(self.sites.denoise()), read(self.sites.spatial()), read::<u8>(self.sites.refused) != 0) }
        }
    }

    const RAW_IMAGE: (u8, i32, bool) = (1, beer::BLUR_OF_ITS_IMAGES, true);

    #[test]
    fn an_image_of_beer_has_no_blur_and_no_history_and_the_next_without_it_has_the_title_s_own() {
        let mut title = Title::with(1, 16);
        assert_eq!(title.image(false), (1, 16, false));
        for _ in 0..3 {
            assert_eq!([title.image(true), title.image(true)], [RAW_IMAGE; 2]);
            assert_eq!([title.image(false), title.image(false)], [(1, 16, false); 2]);
        }
    }

    #[test]
    fn what_the_title_or_a_look_writes_while_beer_draws_is_there_when_it_rests() {
        let mut title = Title::with(1, 16);
        assert_eq!(title.image(true), RAW_IMAGE);
        unsafe { write_denoiser(&title.sites, Denoiser { on: 1, blurred: 4, once: false }) };
        assert_eq!([title.image(true), title.image(false)], [RAW_IMAGE, (1, 4, false)], "the title was reset meanwhile");
        unsafe { title.denoiser.give(&title.sites, Denoiser { on: 1, blurred: 2, once: false }) };
        assert_eq!([title.image(true), title.image(false)], [RAW_IMAGE, (1, 2, false)], "a look");
        unsafe { title.denoiser.give(&title.sites, Denoiser { on: 1, blurred: 16, once: true }) };
        assert_eq!([title.image(true), title.image(false)], [RAW_IMAGE, (1, 16, false)], "the look given back");
    }

    #[test]
    fn a_look_without_filters_has_one_while_beer_rests() {
        for (on, blurred) in [(0, 0), (1, 0), (0, 4)] {
            let mut title = Title::with(1, 16);
            unsafe { title.denoiser.give(&title.sites, Denoiser { on, blurred, once: false }) };
            assert_eq!([title.image(false), title.image(true)], [(1, CRISP.spatial, false), RAW_IMAGE]);
            assert_eq!(title.image(false), (1, CRISP.spatial, false));
        }
    }

    #[test]
    fn a_look_keeps_its_rays_and_lighting_and_takes_the_title_s_filter_for_ray_reconstruction() {
        for t in [CRISP, MAX, RAW, RR_LIGHT] {
            let s = sharp(t);
            assert_eq!((s.cap, s.ramp, s.bright_weight, s.reach_scale), (1, 1.0, STOCK_BRIGHT_WEIGHT, 1.0));
            assert_eq!(Tune { cap: t.cap, ramp: t.ramp, bright_weight: t.bright_weight, reach_scale: t.reach_scale, ..s }, t);
            assert_eq!(s.denoise, s.spatial > 0, "the title's denoiser lists the blur's tiles in a buffer it binds only for a blur");
        }
    }

    #[test]
    fn ray_reconstruction_gets_sharp_reflections_with_a_look_at_full_size_or_when_asked() {
        for value in [None, Some(""), Some("auto")] {
            assert_eq!(parse_sharp(value), Sharp::WithLookAtFullSize);
        }
        assert_eq!([Some("0"), Some(" OFF ")].map(parse_sharp), [Sharp::Never; 2]);
        assert_eq!([Some("1"), Some(" On ")].map(parse_sharp), [Sharp::Always; 2]);
        for (look, full_size) in [(false, false), (false, true), (true, false), (true, true)] {
            assert!(sharp_wanted(Sharp::Always, look, full_size) && !sharp_wanted(Sharp::Never, look, full_size));
            assert_eq!(sharp_wanted(Sharp::WithLookAtFullSize, look, full_size), look && full_size);
        }
        assert_eq!(upscale_for_tier(FULL_TIER, true), FULL_SIZE);
        assert_eq!(upscale_for_tier(FULL_TIER - 1, true), RETAIL_UPSCALE);
    }

    #[test]
    fn the_blur_goes_and_comes_back_and_the_long_rays_stay() {
        let mut memory = [0u32; 23];
        let base = memory.as_mut_ptr() as usize;
        let at = |word: usize| base + 4 * word;
        let s = Sites {
            high: 0,
            ultra: 0,
            gi_rows: 0,
            gi_tier: 0,
            upscale: 0,
            probe_clamp: 0,
            reflection: [0, 2, 3, 4, 5, 6, 7, 11].map(at),
            illumination: [12, 13, 14, 15, 16, 17, 18].map(at),
            local_shadows: [19, 20, 21].map(at),
            blur_from: at(22),
            refused: 0,
            ray_angles: [0; rays::KINDS],
        };
        let seen = || unsafe {
            (read::<f32>(s.blur_from), read::<[f32; 2]>(s.reach()), read::<f32>(s.bright_weight()), read::<[f32; 4]>(s.trace4()))
        };
        let long = [225.0, 450.0, 225.0, 225.0];
        unsafe {
            apply_tune(&s, sharp(MAX));
            hold_blur(&s, true);
        }
        assert_eq!(seen(), (BLUR_NOTHING, STOCK_REACH, 0.05, long));
        assert_eq!(unsafe { (read::<u8>(s.denoise()), read::<i32>(s.spatial())) }, (1, 1));
        unsafe {
            apply_tune(&s, MAX);
            hold_blur(&s, false);
        }
        assert_eq!(seen(), (0.0, STOCK_REACH.map(|a| a * 3.0), 0.25, long));
    }

    #[test]
    fn the_rays_of_the_panes_are_all_asked_for_and_the_title_s_angles_come_back() {
        let (low, high) = ([0.5, 1.0], [0.0, 0.25]);
        let mut kept = [0.0; 2];
        let mut after = |seen, every_ray| angles_to_write(seen, every_ray, &mut kept);
        assert_eq!(after(EVERY_RAY, false), EVERY_RAY, "a level's, and none of the title's seen yet");
        assert_eq!(after(low, false), low);
        assert_eq!(after(low, true), EVERY_RAY);
        assert_eq!(after(EVERY_RAY, true), EVERY_RAY);
        assert_eq!(after(EVERY_RAY, false), low);
        assert_eq!(after(low, true), EVERY_RAY);
        assert_eq!(after(high, true), EVERY_RAY);
        assert_eq!(after(EVERY_RAY, false), high);
        for level in rays::LEVELS.into_iter().take(rays::ALL) {
            assert_eq!(after(level, true), EVERY_RAY, "a level leaves the panes every ray");
            assert_eq!(after(level, false), level);
        }
        for unknown in [[1.0, 1.0], [0.0; 2], [f32::NAN, 1.0], [0.5, 2.0], [1.0, 0.5]] {
            let written = after(unknown, true);
            assert_eq!(written.map(f32::to_bits), unknown.map(f32::to_bits), "{unknown:?}");
        }
        let share = |[from, to]: [f32; 2], bend: f32| ((bend - from) / (to - from)).clamp(0.0, 1.0);
        for bend in [0.0, 0.3, 0.5, 1.0] {
            assert_eq!(share(EVERY_RAY, bend), 1.0);
        }
        assert_eq!(share(low, 0.5), 0.0);
    }

    #[test]
    fn the_upscale_switch_follows_the_tier_unless_turned_off() {
        assert!(parse_upscale_sync(None) && parse_upscale_sync(Some("1")) && parse_upscale_sync(Some(" on ")));
        assert!(!parse_upscale_sync(Some("0")) && !parse_upscale_sync(Some(" OFF ")) && !parse_upscale_sync(Some("false")));
        assert_eq!(upscale_for_tier(FULL_TIER, true), 0);
        assert_eq!(upscale_for_tier(FULL_TIER, false), RETAIL_UPSCALE);
        for tier in [0, 1, 2, -1, 4] {
            assert_eq!(upscale_for_tier(tier, true), RETAIL_UPSCALE, "{tier}");
        }
    }

    #[test]
    fn the_probe_latch_is_on_unless_turned_off() {
        assert!(parse_probe_latch(None) && parse_probe_latch(Some("1")) && parse_probe_latch(Some(" on ")));
        assert!(!parse_probe_latch(Some("0")) && !parse_probe_latch(Some(" OFF ")) && !parse_probe_latch(Some("false")));
    }

    #[test]
    fn the_gi_rows_end_at_the_ultra_row() {
        let sites = coroq_game::hooks::find_build_hooks("b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93")
            .and_then(|h| h.reflections)
            .unwrap();
        let s = Sites::of(0, &sites);
        assert_eq!(s.gi_rows, 0x06B4_D760);
        assert_eq!(s.gi_rows + 2 * GI_ROW, s.high);
        assert_eq!(s.gi_rows + 3 * GI_ROW, s.ultra);
        assert_eq!(s.gi_tier, 0x06B4_DEF4);
        assert_eq!(s.blur_from, 0x0876_E1B4);
        assert_eq!(s.ray_angles, [0x0876_E160, 0x0876_E170, 0x0876_E180]);
    }

    #[test]
    fn a_spacing_drift_is_said_once_when_it_lasts() {
        assert!(spacing_drifted(32, 8));
        assert!(!spacing_drifted(32, 32));
        assert!(!spacing_drifted(0, 8));
        assert!(!spacing_drifted(32, 0));
        assert!(!spacing_drifted(-1, 8));
        let strikes = AtomicU32::new(0);
        let said = AtomicBool::new(false);
        for _ in 1..SPACING_STRIKES {
            assert!(!spacing_strike(true, &strikes, &said));
        }
        assert!(!spacing_strike(false, &strikes, &said));
        for _ in 1..SPACING_STRIKES {
            assert!(!spacing_strike(true, &strikes, &said));
        }
        assert!(spacing_strike(true, &strikes, &said));
        for _ in 0..3 * SPACING_STRIKES {
            assert!(!spacing_strike(true, &strikes, &said));
        }
    }

    #[test]
    fn the_spacing_is_looked_at_four_times_a_second() {
        let next = AtomicU64::new(0);
        assert!(spacing_due(0, &next));
        assert!(!spacing_due(100, &next));
        assert!(!spacing_due(249, &next));
        assert!(spacing_due(250, &next));
        assert!(!spacing_due(400, &next));
        assert!(spacing_due(900, &next));
        assert_eq!(next.load(Relaxed), 1150);
    }

    #[test]
    fn only_what_differs_is_written() {
        let mut mem = [0u128; 2];
        let at = mem.as_mut_ptr() as usize;
        unsafe {
            write(at, [1.0f32; 4]);
            assert_eq!(read::<[f32; 4]>(at), [1.0; 4]);
            write(at + 16, 7i32);
            assert_eq!(read::<i32>(at + 16), 7);
        }
    }
}
