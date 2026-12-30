// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
pub(crate) mod bench;
pub mod beer;
mod camera;
pub(crate) mod denoise;
mod guides;
pub(crate) mod hit;
pub(crate) mod water;

pub(super) use camera::cut;
pub(super) use guides::depth_read;

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use crate::device::object::This;
use crate::presentation::asked_again::{self, Rest};
use crate::presentation::between::CameraStep;
use crate::presentation::framegen::dlssfg::Camera;
use crate::presentation::upscale::refusal;

pub(crate) const FEATURE: i32 = 13;
pub(crate) const DENOISE_MODE_UNIFIED: i32 = 1;
pub(crate) const ROUGHNESS_PACKED: u32 = 1;
pub(crate) const DEPTH_HARDWARE: u32 = 1;
const PRESET_DEFAULT: u32 = 0;
const PRESET_E: u32 = 5;
const PRESET_F: u32 = 6;
const PRESET_LETTERS: [&str; 15] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Auto,
    On,
    Off,
}

impl Switch {
    pub fn word(self) -> &'static str {
        match self {
            Switch::Auto => "auto",
            Switch::On => "on",
            Switch::Off => "off",
        }
    }
}

pub(crate) fn parse_switch(value: Option<&str>) -> Option<Switch> {
    match value.map(str::trim) {
        None | Some("") => Some(Switch::Auto),
        Some("1") => Some(Switch::On),
        Some("0") => Some(Switch::Off),
        Some(v) if v.eq_ignore_ascii_case("auto") => Some(Switch::Auto),
        Some(_) => None,
    }
}

pub fn switch() -> Switch {
    static READ: OnceLock<Switch> = OnceLock::new();
    *READ.get_or_init(|| {
        let value = std::env::var("COROQ_DLSS_RR").ok();
        let switch = parse_switch(value.as_deref()).unwrap_or_else(|| {
            tracing::warn!(
                value = value.as_deref().unwrap_or_default(),
                "DLSS Ray Reconstruction: COROQ_DLSS_RR is neither 0, 1 nor auto: auto (the player's choice)"
            );
            Switch::Auto
        });
        if switch != Switch::Auto {
            tracing::info!(switch = switch.word(), "DLSS Ray Reconstruction: set by COROQ_DLSS_RR over the player's choice");
        }
        switch
    })
}

pub fn forced() -> Option<bool> {
    match switch() {
        Switch::Auto => None,
        Switch::On => Some(true),
        Switch::Off => Some(false),
    }
}

static SETTING: AtomicBool = AtomicBool::new(false);

pub fn set_setting(on: bool) {
    let was = SETTING.swap(on, Relaxed);
    if was != on {
        tracing::info!(on, "DLSS Ray Reconstruction: the player's choice (graphics.json dlss_rr)");
        if on {
            FOLLOW.lock().unwrap_or_else(|e| e.into_inner()).forgive();
            RESTING.lock().unwrap_or_else(|e| e.into_inner()).take();
        }
    }
    watch_update();
}

pub fn setting() -> bool {
    SETTING.load(Relaxed)
}

pub fn denoising() -> bool {
    denoise::denoising()
}

pub(crate) fn bias_mask() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = bias_mask_by(std::env::var("COROQ_RR_BIAS_MASK").ok().as_deref());
        tracing::info!(on, "DLSS Ray Reconstruction: the title's reactive mask as the current-colour bias (COROQ_RR_BIAS_MASK)");
        on
    })
}

fn bias_mask_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
}

pub fn asked() -> bool {
    asked_by(switch(), setting())
}

fn asked_by(switch: Switch, setting: bool) -> bool {
    match switch {
        Switch::On => true,
        Switch::Off => false,
        Switch::Auto => setting,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    On,
    Waiting,
    OffByPlayer,
    OffByEnv,
    NotAsked,
    NoDlss,
    DriverOld,
    ModelMissing,
    NotAvailable,
    UpscalerNotDlss,
    RtOff,
    NotHdr,
    CardMemory,
    NoCamera,
    GuidesMissing,
    GuidesFailed,
    CreateFailed,
    EvaluateFailed,
    AskedAgain,
}

impl Reason {
    pub const ALL: [Reason; 19] = [
        Reason::On,
        Reason::Waiting,
        Reason::OffByPlayer,
        Reason::OffByEnv,
        Reason::NotAsked,
        Reason::NoDlss,
        Reason::DriverOld,
        Reason::ModelMissing,
        Reason::NotAvailable,
        Reason::UpscalerNotDlss,
        Reason::RtOff,
        Reason::NotHdr,
        Reason::CardMemory,
        Reason::NoCamera,
        Reason::GuidesMissing,
        Reason::GuidesFailed,
        Reason::CreateFailed,
        Reason::EvaluateFailed,
        Reason::AskedAgain,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Reason::On => "on",
            Reason::Waiting => "waiting",
            Reason::OffByPlayer => "off_by_player",
            Reason::OffByEnv => "off_by_env",
            Reason::NotAsked => "not_asked",
            Reason::NoDlss => "no_dlss",
            Reason::DriverOld => "driver_old",
            Reason::ModelMissing => "model_missing",
            Reason::NotAvailable => "not_available",
            Reason::UpscalerNotDlss => "upscaler_not_dlss",
            Reason::RtOff => "rt_off",
            Reason::NotHdr => "not_hdr",
            Reason::CardMemory => "card_memory",
            Reason::NoCamera => "no_camera",
            Reason::GuidesMissing => "guides_missing",
            Reason::GuidesFailed => "guides_failed",
            Reason::CreateFailed => "create_failed",
            Reason::EvaluateFailed => "evaluate_failed",
            Reason::AskedAgain => "asked_again",
        }
    }

    pub fn english(self) -> &'static str {
        match self {
            Reason::On => "DLSS Ray Reconstruction evaluates the title's dispatches.",
            Reason::Waiting => "Asked for: it starts at the title's next upscaler dispatch.",
            Reason::OffByPlayer => "Off: the player's choice.",
            Reason::OffByEnv => "Off: COROQ_DLSS_RR=0.",
            Reason::NotAsked => "NGX has not answered in this run: what it offers is not known.",
            Reason::NoDlss => "DLSS is not there on this card.",
            Reason::DriverOld => "NVIDIA's driver is too old for it.",
            Reason::ModelMissing => "NVIDIA's model nvngx_dlssd.dll is not beside DLSS's.",
            Reason::NotAvailable => "NGX does not offer it on this card or driver.",
            Reason::UpscalerNotDlss => "Another upscaler than DLSS answers the title.",
            Reason::RtOff => "Host ray tracing is off.",
            Reason::NotHdr => "The title's upscaler context is not HDR.",
            Reason::CardMemory => "The card's memory is short: the title's G-buffer shares its pages with later passes.",
            Reason::NoCamera => "The title's camera is not read: Super Resolution runs meanwhile.",
            Reason::GuidesMissing => "The title's G-buffer is not found readable: Super Resolution runs meanwhile.",
            Reason::GuidesFailed => "The guides' pass could not be made.",
            Reason::CreateFailed => "NGX refused to make the feature.",
            Reason::EvaluateFailed => "NGX refused an evaluation.",
            Reason::AskedAgain => "It could not be made and is asked for again later: Super Resolution runs meanwhile.",
        }
    }

    fn for_the_run(self) -> bool {
        matches!(self, Reason::GuidesFailed | Reason::CreateFailed | Reason::EvaluateFailed)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Probe {
    pub(crate) available: Option<i32>,
    pub(crate) needs_driver: Option<i32>,
    pub(crate) min_driver: [Option<i32>; 2],
    pub(crate) init_result: Option<i32>,
    pub(crate) model: bool,
}

pub(crate) fn support_of(probe: &Probe) -> Result<(), Reason> {
    if probe.needs_driver.is_some_and(|v| v != 0) {
        return Err(Reason::DriverOld);
    }
    if probe.available == Some(1) {
        return Ok(());
    }
    Err(if probe.model { Reason::NotAvailable } else { Reason::ModelMissing })
}

static SUPPORT: OnceLock<Result<(), Reason>> = OnceLock::new();

pub(crate) fn probed(probe: &Probe) -> String {
    let support = support_of(probe);
    let _ = SUPPORT.set(support);
    watch_update();
    let version = version();
    format!(
        "DLSS Ray Reconstruction: {} (SuperSamplingDenoising.Available {:?}, NeedsUpdatedDriver {:?}, MinDriverVersion {:?}.{:?}, \
         FeatureInitResult {:?}; model {}{})",
        match support {
            Ok(()) => "offered by NGX",
            Err(reason) => reason.english(),
        },
        probe.available,
        probe.needs_driver,
        probe.min_driver[0],
        probe.min_driver[1],
        probe.init_result,
        model_path(),
        version.map_or_else(|| " not there".to_owned(), |v| format!(" {v}")),
    )
}

pub(crate) fn dlss_refused(why: &str) {
    let _ = SUPPORT.set(Err(refused_with_dlss(why)));
}

fn refused_with_dlss(why: &str) -> Reason {
    if refusal::id_of(why) == refusal::DRIVER { Reason::DriverOld } else { Reason::NoDlss }
}

fn support() -> Result<(), Reason> {
    SUPPORT.get().copied().unwrap_or(Err(Reason::NotAsked))
}

pub(crate) fn offered_with_ngx() -> bool {
    crate::presentation::upscale::dlss::start::expected()
        && model_there()
        && decide(&once_ngx_answers(conditions(true, HDR.load(Relaxed) != 1, false))).is_ok()
}

fn once_ngx_answers(now: Conditions) -> Conditions {
    Conditions { support: Ok(()), ..now }
}

pub(crate) fn model_path() -> String {
    match std::env::var("COROQ_DLSS_PATH").ok().filter(|p| !p.trim().is_empty()) {
        Some(folder) => format!(r"{}\nvngx_dlssd.dll", folder.trim_end_matches('\\')),
        None => std::env::current_exe()
            .map(|exe| exe.with_file_name("nvngx_dlssd.dll").to_string_lossy().into_owned())
            .unwrap_or_else(|_| "nvngx_dlssd.dll".to_owned()),
    }
}

pub(crate) fn model_there() -> bool {
    std::path::Path::new(&model_path()).is_file()
}

pub fn version() -> Option<String> {
    static VERSION: OnceLock<Option<String>> = OnceLock::new();
    VERSION
        .get_or_init(|| crate::diag::overlays::file_version(&model_path()).map(|v| v.strip_suffix(".0").unwrap_or(&v).to_owned()))
        .clone()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Conditions {
    pub(crate) switch: Switch,
    pub(crate) setting: bool,
    pub(crate) support: Result<(), Reason>,
    pub(crate) dlss: bool,
    pub(crate) rt: bool,
    pub(crate) hdr: bool,
    pub(crate) shared_pool: bool,
    pub(crate) early_guides: bool,
    pub(crate) stopped: Option<Reason>,
}

pub(crate) fn decide(c: &Conditions) -> Result<(), Reason> {
    match c.switch {
        Switch::Off => return Err(Reason::OffByEnv),
        Switch::Auto if !c.setting => return Err(Reason::OffByPlayer),
        _ => {}
    }
    c.support?;
    if !c.dlss {
        return Err(Reason::UpscalerNotDlss);
    }
    if !c.rt {
        return Err(Reason::RtOff);
    }
    if c.shared_pool && !c.early_guides {
        return Err(Reason::CardMemory);
    }
    if !c.hdr {
        return Err(Reason::NotHdr);
    }
    c.stopped.map_or(Ok(()), Err)
}

const MODEL_BYTES_PER_PIXEL: u64 = 70;
const RESERVE: u64 = 512 << 20;

pub(crate) fn footprint(render: [u32; 2], output: [u32; 2]) -> u64 {
    let pixels = |s: [u32; 2]| u64::from(s[0]) * u64::from(s[1]);
    pixels(render) * 8 * (3 + u64::from(water::on())) + pixels(output) * MODEL_BYTES_PER_PIXEL
}

pub(crate) fn has_room(figures: Option<(u64, u64)>, need: u64) -> bool {
    figures.is_none_or(|(budget, used)| budget.saturating_sub(used) >= need.saturating_add(RESERVE))
}

fn short_of_room(there: bool, figures: impl FnOnce() -> Option<(u64, u64)>, need: u64) -> bool {
    !there && !has_room(figures(), need)
}

fn card_figures() -> Option<(u64, u64)> {
    crate::memory::card_budget::figures().map(|f| (f.budget, f.used))
}

fn figures_without_the_one_made() -> Option<(u64, u64)> {
    use crate::memory::card_budget::features;
    let made = if crate::presentation::upscale::dlss::makes_ahead() { features::held(features::Feature::Reconstruction) } else { 0 };
    card_figures().map(|(budget, used)| (budget, used.saturating_sub(made)))
}

pub(super) fn asked_ahead(hdr: bool) -> bool {
    decide(&conditions(true, hdr, false)).is_ok()
}

pub(super) fn can_be_made(render: [u32; 2], output: [u32; 2]) -> bool {
    support().is_ok() && has_room(card_figures(), footprint(render, output))
}

pub(super) fn can_be_compiled(output: [u32; 2]) -> bool {
    support().is_ok() && card_figures().is_none_or(|(budget, used)| budget.saturating_sub(used) >= footprint(output, output))
}

pub(crate) fn keeps_spare(bytes: u64) -> bool {
    has_room(card_figures(), bytes)
}

static SHORT_AT: AtomicU64 = AtomicU64::new(0);

static HDR: AtomicU8 = AtomicU8::new(0);

static ENDED: Mutex<Option<(Reason, String)>> = Mutex::new(None);
static RESTING: Mutex<Option<Rest>> = Mutex::new(None);

pub(crate) fn end_for_the_run(reason: Reason, detail: &str) {
    debug_assert!(reason.for_the_run());
    let mut ended = ENDED.lock().unwrap_or_else(|e| e.into_inner());
    if ended.is_none() {
        tracing::warn!(reason = reason.word(), detail, "DLSS Ray Reconstruction: {} Off for this run: DLSS Super Resolution answers.", reason.english());
        *ended = Some((reason, detail.to_owned()));
    }
    drop(ended);
    watch_update();
}

fn could_not_be_made(reason: Reason, detail: &str) {
    if !asked_again::on() {
        return end_for_the_run(reason, detail);
    }
    let rest = {
        let mut resting = RESTING.lock().unwrap_or_else(|e| e.into_inner());
        let rest = Rest::after(*resting, Instant::now());
        *resting = Some(rest);
        rest
    };
    tracing::warn!(
        reason = reason.word(),
        detail,
        refusals = rest.times(),
        "DLSS Ray Reconstruction: {} It is asked for again later: DLSS Super Resolution answers meanwhile.",
        reason.english()
    );
    watch_update();
}

fn made_at_last() {
    if let Some(rest) = RESTING.lock().unwrap_or_else(|e| e.into_inner()).take() {
        tracing::info!(refusals = rest.times(), "DLSS Ray Reconstruction: made after it was refused, it answers again");
    }
}

pub(crate) fn ended_for_the_run() -> bool {
    ended().is_some()
}

fn ended() -> Option<Reason> {
    let ended = ENDED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(r, _)| *r);
    let resting = || RESTING.lock().unwrap_or_else(|e| e.into_inner()).filter(|rest| !rest.over(Instant::now()));
    ended.or_else(|| resting().map(|_| Reason::AskedAgain))
}

fn conditions(dlss: bool, hdr: bool, paused: bool) -> Conditions {
    let follow = if paused { FOLLOW.lock().unwrap_or_else(|e| e.into_inner()).paused(crate::submission::frame::current()) } else { None };
    Conditions {
        switch: switch(),
        setting: setting(),
        support: support(),
        dlss,
        rt: matches!(crate::raytracing::structures::standing(), crate::raytracing::structures::Standing::On),
        hdr,
        shared_pool: crate::memory::card_budget::share_pool(),
        early_guides: early_guides_on(),
        stopped: ended().or(follow),
    }
}

static WATCH: AtomicBool = AtomicBool::new(false);

fn watch_update() {
    WATCH.store(asked() && support().is_ok() && ended().is_none(), Relaxed);
}

pub(crate) fn expected() -> bool {
    WATCH.load(Relaxed)
        && crate::presentation::upscale::dlss::upscaler() == crate::presentation::upscale::dlss::DLSS
        && matches!(crate::raytracing::structures::standing(), crate::raytracing::structures::Standing::On)
}

pub fn relied_on() -> bool {
    expected() && !idle()
}

pub(crate) fn early_guides_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse_early(std::env::var("COROQ_RR_EARLY_GUIDES").ok().as_deref());
        tracing::info!(
            "DLSS Ray Reconstruction: COROQ_RR_EARLY_GUIDES={} (guides made before a shared alias pool hands the G-buffer's \
             pages on)",
            u8::from(on)
        );
        on
    })
}

pub(crate) fn parse_early(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

pub(crate) fn auto_exposure_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse_early(std::env::var("COROQ_RR_AUTO_EXPOSURE").ok().as_deref());
        tracing::info!(
            "DLSS Ray Reconstruction: COROQ_RR_AUTO_EXPOSURE={} (DLSS's own exposure when the title asks for automatic \
             exposure or gives no exposure texture)",
            u8::from(on)
        );
        on
    })
}

pub(crate) fn guides_ahead_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse_ahead(std::env::var("COROQ_RR_GUIDES_AHEAD").ok().as_deref());
        tracing::info!(
            "DLSS Ray Reconstruction: COROQ_RR_GUIDES_AHEAD={} (guides made at the submission of the dispatch's list, from \
             the G-buffer's layouts there)",
            u8::from(on)
        );
        on
    })
}

pub(crate) fn parse_ahead(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

static UNBOUND_AHEAD: AtomicU64 = AtomicU64::new(0);

fn unbound_ahead_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse_ahead(std::env::var("COROQ_RR_UNBOUND_AHEAD").ok().as_deref());
        tracing::info!(
            "DLSS Ray Reconstruction: COROQ_RR_UNBOUND_AHEAD={} (fresh guides made at the submission when the G-buffer was \
             bound in this frame or the one before but not again since the dispatch before, in the order the lists were \
             recorded)",
            u8::from(on)
        );
        on
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Where {
    Here,
    Ahead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AtDispatch {
    pub(crate) named: Option<u32>,
    pub(crate) submitted: u32,
    pub(crate) written: bool,
}

pub(crate) fn read_of(targets: &[AtDispatch; 3], ahead: bool) -> Option<Where> {
    if ahead && targets.iter().all(|t| t.named.is_none() && !t.written) {
        return Some(Where::Ahead);
    }
    let readable = |t: &AtDispatch| {
        crate::submission::barriers::layout_permits(t.named.unwrap_or(t.submitted), crate::submission::barriers::ACCESS_SHADER_RESOURCE)
    };
    targets.iter().all(readable).then_some(Where::Here)
}

fn first_layout(copy: &crate::textures::resource::HostTexture) -> u32 {
    let shape = copy.shape();
    copy.layouts()
        .into_iter()
        .find(|&(sub, _)| crate::host::range_names(sub, shape, 0))
        .map_or(crate::submission::barriers::LAYOUT_COMMON, |(_, layout)| layout)
}

fn at_dispatch(list: &crate::host::HostList, copy: &Arc<crate::textures::resource::HostTexture>) -> AtDispatch {
    let shape = copy.shape();
    let named = list.stated_of(copy).into_iter().rev().find(|&(sub, _)| crate::host::range_names(sub, shape, 0)).map(|(_, layout)| layout);
    AtDispatch { named, submitted: first_layout(copy), written: list.written(copy) }
}

fn readable(list: &crate::host::HostList, copy: &Arc<crate::textures::resource::HostTexture>) -> bool {
    let t = at_dispatch(list, copy);
    crate::submission::barriers::layout_permits(t.named.unwrap_or(t.submitted), crate::submission::barriers::ACCESS_SHADER_RESOURCE)
}

pub(crate) struct Ahead {
    list: u64,
    sources: guides::Sources,
    render: [u32; 2],
    matrices: Matrices,
    guides: [windows::Win32::Graphics::Direct3D12::ID3D12Resource; 3],
    depth: Option<guides::Depth>,
}

unsafe impl Send for Ahead {}

static ASKED_AHEAD: Mutex<Vec<Ahead>> = Mutex::new(Vec::new());
const AHEAD_MOST: usize = 8;
static AHEAD_ANY: AtomicBool = AtomicBool::new(false);

fn ask_ahead(ahead: Ahead) {
    let mut asked = ASKED_AHEAD.lock().unwrap_or_else(|e| e.into_inner());
    asked.retain(|a| a.list != ahead.list);
    if asked.len() >= AHEAD_MOST {
        asked.remove(0);
    }
    asked.push(ahead);
    AHEAD_ANY.store(true, Relaxed);
}

pub(crate) fn ahead_of(list: u64) -> Option<Ahead> {
    if !AHEAD_ANY.load(Relaxed) {
        return None;
    }
    let mut asked = ASKED_AHEAD.lock().unwrap_or_else(|e| e.into_inner());
    let at = asked.iter().position(|a| a.list == list)?;
    let ahead = asked.remove(at);
    AHEAD_ANY.store(!asked.is_empty(), Relaxed);
    Some(ahead)
}

pub(crate) fn record_ahead(l: &windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList, ahead: &Ahead) -> bool {
    use crate::submission::barriers::{ACCESS_SHADER_RESOURCE, LAYOUT_UNDEFINED, bracket, record_textures};
    if ahead.sources.textures.iter().any(|copy| first_layout(copy) == LAYOUT_UNDEFINED) {
        COUNTS[AHEAD_MISSED].fetch_add(1, Relaxed);
        return false;
    }
    let depth = ahead.depth.as_ref().filter(|d| first_layout(&d.copy) != LAYOUT_UNDEFINED);
    let (mut there, mut back) = (Vec::new(), Vec::new());
    for copy in ahead.sources.textures.iter().chain(depth.map(|d| &d.copy)) {
        let (to, from) = bracket(copy, ACCESS_SHADER_RESOURCE);
        there.extend(to);
        back.extend(from);
    }
    record_textures(l, &there);
    let made = guides::record_on(l, &ahead.sources, depth, ahead.render, &ahead.matrices, false, &ahead.guides);
    record_textures(l, &back);
    if let Err(why) = &made {
        COUNTS[AHEAD_MISSED].fetch_add(1, Relaxed);
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(why = why.as_str(), "DLSS Ray Reconstruction: the guides' pass at the submission could not be recorded (said once)");
        }
    }
    made.is_ok()
}

pub(crate) fn reads_what_lists_keep() -> bool {
    hit::asked() || water::asked()
}

pub(crate) fn early_armed() -> bool {
    WATCH.load(Relaxed) && early_guides_on() && crate::memory::card_budget::share_pool()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Geometry {
    pub(crate) depth: usize,
    pub(crate) pair: Pair,
    pub(crate) render: [u32; 2],
    pub(crate) planes: [f32; 2],
    pub(crate) fov: f32,
    pub(crate) depth_inverted: bool,
}

static LAST_GEOMETRY: Mutex<Option<Geometry>> = Mutex::new(None);

fn last_render() -> Option<[u32; 2]> {
    LAST_GEOMETRY.lock().unwrap_or_else(|e| e.into_inner()).map(|g| g.render)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Early {
    pub(crate) bound: u64,
    pub(crate) render: [u32; 2],
    pub(crate) matrices: Matrices,
}

static EARLY_MADE: Mutex<Option<Early>> = Mutex::new(None);

pub(crate) fn early_serves(early: &Early, bound: u64, render: [u32; 2], at_dispatch: u64) -> bool {
    early.bound == bound && early.render == render && fresh(bound, at_dispatch)
}

pub(crate) fn hands_on_gbuffer(discarded: &[usize], targets: &[usize; 3], bound: u64, at_dispatch: u64, made: Option<u64>) -> bool {
    fresh(bound, at_dispatch) && made != Some(bound) && discarded.iter().any(|d| targets.contains(d))
}

pub(crate) fn before_discard(list: &crate::host::HostList, state: &mut crate::submission::draw::State, count: u32, groups: *const u8) {
    const NON_PIXEL_SHADER_RESOURCE: u32 = 0x40;
    let mut discarded = Vec::new();
    crate::submission::barriers::undefined_entries(count, groups, &mut discarded);
    if discarded.is_empty() || guides::still_making() {
        return;
    }
    let Some(geometry) = *LAST_GEOMETRY.lock().unwrap_or_else(|e| e.into_inner()) else { return };
    let made = (*EARLY_MADE.lock().unwrap_or_else(|e| e.into_inner())).map(|e| e.bound);
    let seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let candidates: Vec<Candidate> = seen.iter().map(|s| s.candidate).collect();
    let now = crate::submission::frame::current();
    let Some(at) = pick(&candidates, geometry.depth, geometry.pair, geometry.render, now, EPOCH.load(Relaxed)) else { return };
    let s = &seen[at];
    if !hands_on_gbuffer(&discarded, &s.targets, s.bound, BOUND_AT_DISPATCH.load(Relaxed), made) {
        return;
    }
    for copy in &s.copies {
        let layout = list.layout_here(copy, 0);
        if !crate::submission::barriers::layout_permits(layout, crate::submission::barriers::ACCESS_SHADER_RESOURCE) {
            COUNTS[NOT_READABLE].fetch_add(1, Relaxed);
            return;
        }
    }
    let camera = crate::presentation::framegen::dlssfg::camera_now()
        .and_then(|c| matrices(&c, geometry.planes, geometry.fov, geometry.depth_inverted));
    let Some(m) = camera else {
        COUNTS[NO_CAMERA].fetch_add(1, Relaxed);
        return;
    };
    for (target, copy) in s.targets.iter().zip(&s.copies) {
        list.uses(*target as This, copy, NON_PIXEL_SHADER_RESOURCE);
    }
    let sources = guides::Sources { textures: s.copies.clone() };
    let bound = s.bound;
    drop(seen);
    match guides::record(list, state, &sources, None, geometry.render, &m, false) {
        Ok(_) => {
            *EARLY_MADE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Early { bound, render: geometry.render, matrices: m });
            COUNTS[EARLY].fetch_add(1, Relaxed);
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::info!(
                    size = format_args!("{}x{}", geometry.render[0], geometry.render[1]),
                    "DLSS Ray Reconstruction: guides made before the shared alias pool hands the G-buffer's pages on (said once)"
                );
            }
        }
        Err(why) => could_not_be_made(Reason::GuidesFailed, &why),
    }
}

fn early_for(d: &Dispatch, pair: Pair) -> Option<Early> {
    let early = (*EARLY_MADE.lock().unwrap_or_else(|e| e.into_inner()))?;
    let seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let candidates: Vec<Candidate> = seen.iter().map(|s| s.candidate).collect();
    let now = crate::submission::frame::current();
    let at = pick(&candidates, d.depth as usize, pair, d.render, now, EPOCH.load(Relaxed))?;
    early_serves(&early, seen[at].bound, d.render, BOUND_AT_DISPATCH.load(Relaxed)).then_some(early)
}

pub(crate) const GBUFFER_FORMATS: [u32; 6] = [29, 28, 28, 28, 34, 28];

pub(crate) fn is_gbuffer(formats: &[u32], depth: bool) -> bool {
    depth && formats == GBUFFER_FORMATS
}

const RECENT: u64 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pair {
    pub(crate) depth: usize,
    pub(crate) vectors: usize,
}

impl Pair {
    fn owns(&self, named: &Pair) -> bool {
        self.depth != 0 && self.vectors != 0 && self == named
    }
}

fn same_target(this: This) -> usize {
    if this.is_null() {
        return 0;
    }
    if !crate::textures::resource::is_resource(this) {
        return this as usize;
    }
    crate::textures::resource::alias_of(this).map_or(this as usize, |target| target as usize)
}

pub(crate) fn pair_of(depth: This, vectors: This) -> Pair {
    if !gbuffer_pairs_on() {
        return Pair::default();
    }
    Pair { depth: same_target(depth), vectors: same_target(vectors) }
}

fn gbuffer_pairs_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse_ahead(std::env::var("COROQ_RR_GBUFFER_PAIRS").ok().as_deref());
        tracing::info!(
            "DLSS Ray Reconstruction: COROQ_RR_GBUFFER_PAIRS={} (the guides from the G-buffer pass that drew the dispatch's \
             motion vectors and depth; the freshest, largest pass only when none did)",
            u8::from(on)
        );
        on
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub(crate) depth: usize,
    pub(crate) pair: Pair,
    pub(crate) size: [u32; 2],
    pub(crate) frame: u64,
    pub(crate) epoch: u64,
}

pub(crate) fn pick(candidates: &[Candidate], depth: usize, pair: Pair, render: [u32; 2], now: u64, epoch: u64) -> Option<usize> {
    pick_by(candidates, depth, pair, gbuffer_pairs_on(), render, now, epoch)
}

fn pick_by(candidates: &[Candidate], depth: usize, pair: Pair, paired: bool, render: [u32; 2], now: u64, epoch: u64) -> Option<usize> {
    let fits = |c: &Candidate| {
        c.epoch == epoch && now.saturating_sub(c.frame) <= RECENT && c.size[0] >= render[0] && c.size[1] >= render[1]
    };
    let area = |c: &Candidate| u64::from(c.size[0]) * u64::from(c.size[1]);
    if !paired {
        let own = candidates.iter().enumerate().filter(|&(_, c)| fits(c) && c.depth == depth).max_by_key(|&(_, c)| c.frame);
        return own
            .or_else(|| candidates.iter().enumerate().filter(|&(_, c)| fits(c)).max_by_key(|&(_, c)| (area(c), c.frame)))
            .map(|(i, _)| i);
    }
    let age = |c: &Candidate| now.saturating_sub(c.frame);
    let own = candidates.iter().enumerate().filter(|&(_, c)| fits(c) && c.pair.owns(&pair)).min_by_key(|&(_, c)| (age(c), area(c)));
    if let Some((i, _)) = own {
        return Some(i);
    }
    if candidates.iter().any(|c| c.epoch == epoch && c.pair.owns(&pair)) {
        return None;
    }
    candidates
        .iter()
        .enumerate()
        .filter(|&(_, c)| fits(c))
        .min_by_key(|&(_, c)| (age(c), std::cmp::Reverse(area(c))))
        .map(|(i, _)| i)
}

struct Seen {
    candidate: Candidate,
    bound: u64,
    targets: [usize; 3],
    copies: [Arc<crate::textures::resource::HostTexture>; 3],
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
const SEEN_MOST: usize = 4;
const SEEN_MOST_PAIRED: usize = 8;
static EPOCH: AtomicU64 = AtomicU64::new(0);
static BOUND: AtomicU64 = AtomicU64::new(0);
static BOUND_AT_DISPATCH: AtomicU64 = AtomicU64::new(0);

pub(crate) fn fresh(bound: u64, at_dispatch: u64) -> bool {
    bound > at_dispatch
}

pub(crate) fn watching() -> bool {
    WATCH.load(Relaxed)
}

pub(crate) fn gbuffer_seen() -> Option<(u64, u64)> {
    let epoch = EPOCH.load(Relaxed);
    let seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let latest = seen.iter().filter(|s| s.candidate.epoch == epoch).map(|s| s.candidate.frame).max()?;
    Some((latest, RECENT))
}

pub(crate) fn targets_set(views: &[crate::submission::descriptor::RtvRecord], depth: Option<&crate::submission::descriptor::RtvRecord>) {
    if views.len() != GBUFFER_FORMATS.len() || !(WATCH.load(Relaxed) || super::regeneration::watching()) {
        return;
    }
    let Some(depth) = depth else { return };
    let formats: Vec<u32> = views.iter().map(|v| v.desc().map_or(0, |d| d.Format.0 as u32)).collect();
    if !is_gbuffer(&formats, true) {
        return;
    }
    let targets = [views[0].resource, views[1].resource, views[2].resource];
    let copies = targets.map(crate::textures::resource::host_copy_made);
    let [Some(c0), Some(c1), Some(c2)] = copies else { return };
    let desc = unsafe { c0.texture.GetDesc() };
    let candidate = Candidate {
        depth: depth.resource as usize,
        pair: pair_of(depth.resource, views[4].resource),
        size: [desc.Width as u32, desc.Height],
        frame: crate::submission::frame::current(),
        epoch: EPOCH.load(Relaxed),
    };
    let targets = targets.map(|t| t as usize);
    let bound = BOUND.fetch_add(1, Relaxed) + 1;
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = seen.iter_mut().find(|s| s.targets == targets && s.candidate.depth == candidate.depth) {
        s.candidate = candidate;
        s.bound = bound;
        return;
    }
    if gbuffer_pairs_on() {
        let area = |c: &Candidate| u64::from(c.size[0]) * u64::from(c.size[1]);
        if seen.len() >= SEEN_MOST_PAIRED
            && let Some((at, evicted)) = seen.iter().enumerate().min_by_key(|(_, s)| (s.candidate.frame, area(&s.candidate)))
        {
            if evicted.candidate.frame == candidate.frame && area(&evicted.candidate) > area(&candidate) {
                return;
            }
            seen.swap_remove(at);
        }
    } else if seen.len() >= SEEN_MOST
        && let Some(oldest) = seen.iter().enumerate().min_by_key(|(_, s)| s.candidate.frame).map(|(i, _)| i)
    {
        seen.swap_remove(oldest);
    }
    let first = seen.is_empty();
    seen.push(Seen { candidate, bound, targets, copies: [c0, c1, c2] });
    if first {
        tracing::info!(
            size = format_args!("{}x{}", candidate.size[0], candidate.size[1]),
            "DLSS Ray Reconstruction: the title's G-buffer is bound (six targets and a depth target)"
        );
    }
}

pub(crate) fn forget() {
    release_unused_targets("the title's frame reset");
    denoise::forget();
    EPOCH.fetch_add(1, Relaxed);
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).clear();
    *EARLY_MADE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    camera::clear_history();
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Matrices {
    pub(crate) world_to_view: [[f32; 4]; 4],
    pub(crate) view_to_clip: [[f32; 4]; 4],
    pub(crate) right: [f32; 3],
    pub(crate) up: [f32; 3],
    pub(crate) forward: [f32; 3],
}

impl Matrices {
    pub(crate) fn view_to_clip_after(&self, step: &CameraStep) -> [[f32; 4]; 4] {
        let mut seen = self.view_to_clip;
        for (n, by) in step.zoom.into_iter().enumerate() {
            seen[n][n] = (f64::from(seen[n][n]) * by) as f32;
        }
        seen
    }

    pub(crate) fn world_to_view_after(&self, step: &CameraStep) -> [[f32; 4]; 4] {
        use std::array::from_fn;
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let was = self.world_to_view.map(|row| row.map(f64::from));
        let axes: [[f64; 3]; 3] = from_fn(|k| from_fn(|n| was[n][k]));
        let at: [f64; 3] = from_fn(|n| step.by[n] - (0..3).map(|k| was[3][k] * axes[k][n]).sum::<f64>());
        let axes = axes.map(|axis| step.turned.map(|row| dot(row, axis)));
        from_fn(|n| {
            from_fn(|k| match (n, k) {
                (3, 3) => 1.0,
                (_, 3) => 0.0,
                (3, _) => -dot(at, axes[k]) as f32,
                _ => axes[k][n] as f32,
            })
        })
    }
}

pub(crate) fn matrices(camera: &Camera, planes: [f32; 2], fov: f32, inverted: bool) -> Option<Matrices> {
    let m = camera.matrix;
    let axis = |i: usize| [f64::from(m[i][0]), f64::from(m[i][1]), f64::from(m[i][2])];
    let (right, up, back, at) = (axis(0), axis(1), axis(2), axis(3));
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    if ![right, up, back, at].iter().flatten().all(|v| v.is_finite()) {
        return None;
    }
    let unit = |a: [f64; 3]| (dot(a, a) - 1.0).abs() < 0.02;
    let square = |a: [f64; 3], b: [f64; 3]| dot(a, b).abs() < 0.02;
    if !(unit(right) && unit(up) && unit(back) && square(right, up) && square(up, back) && square(back, right)) {
        return None;
    }
    let (near, far) = (f64::from(camera.near.min(camera.far)), f64::from(camera.near.max(camera.far)));
    let vertical = f64::from(camera.fov_degrees).to_radians();
    let aspect = f64::from(camera.aspect);
    if !(near > 0.0 && far > near && far.is_finite() && vertical > 0.01 && vertical < 3.1 && aspect > 0.1 && aspect < 10.0) {
        return None;
    }
    let (least, most) = (f64::from(planes[0].min(planes[1])), f64::from(planes[0].max(planes[1])));
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-3 * a.abs().max(b.abs());
    if !(close(near, least) && close(far, most) && close(vertical, f64::from(fov))) {
        return None;
    }
    let world_to_view = [
        [right[0], up[0], back[0], 0.0],
        [right[1], up[1], back[1], 0.0],
        [right[2], up[2], back[2], 0.0],
        [-dot(at, right), -dot(at, up), -dot(at, back), 1.0],
    ];
    let half = (vertical / 2.0).tan();
    let (sx, sy) = (1.0 / (half * aspect), 1.0 / half);
    let (a, b) =
        if inverted { (near / (far - near), near * far / (far - near)) } else { (far / (near - far), near * far / (near - far)) };
    let view_to_clip = [[sx, 0.0, 0.0, 0.0], [0.0, sy, 0.0, 0.0], [0.0, 0.0, a, -1.0], [0.0, 0.0, b, 0.0]];
    let single = |m: [[f64; 4]; 4]| m.map(|row| row.map(|v| v as f32));
    let scaled = |v: [f64; 3], s: f64| v.map(|c| (c * s) as f32);
    Some(Matrices {
        world_to_view: single(world_to_view),
        view_to_clip: single(view_to_clip),
        right: scaled(right, half * aspect),
        up: scaled(up, half),
        forward: scaled(back, -1.0),
    })
}

const STALE_MOST: u32 = 8;
const PAUSE_FRAMES: u64 = 240;
const HAND_OVERS_MOST: u32 = 20;
const ONE_BACK_AFTER: u32 = 3600;
const LONG_PAUSE_FRAMES: u64 = 18_000;

fn hand_overs_come_back() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_RR_HAND_OVERS_BACK").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "DLSS Ray Reconstruction: after {HAND_OVERS_MOST} hand-overs to Super Resolution it {} (COROQ_RR_HAND_OVERS_BACK)",
            if on {
                "rests for a few minutes, and each minute or two without one takes one off the count"
            } else {
                "stays off for the run"
            }
        );
        on
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Fresh,
    Stale,
    Super,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Follow {
    missing: u32,
    cause: Option<Reason>,
    until: u64,
    hand_overs: u32,
    fresh: u32,
}

impl Follow {
    pub(crate) fn step(&mut self, found: bool, cause: Reason, running: bool, kept: bool, now: u64, come_back: bool) -> Step {
        if self.waits(now) {
            return Step::Super;
        }
        if found {
            self.missing = 0;
            self.cause = None;
            self.fresh = self.fresh.saturating_add(1);
            if come_back && self.fresh >= ONE_BACK_AFTER {
                self.fresh = 0;
                self.hand_overs = self.hand_overs.saturating_sub(1);
            }
            return Step::Fresh;
        }
        self.missing = self.missing.saturating_add(1);
        self.cause = Some(cause);
        if running && kept && self.missing <= STALE_MOST {
            return Step::Stale;
        }
        self.fresh = 0;
        if running {
            self.hand_overs += 1;
            self.until = now + PAUSE_FRAMES;
            if come_back && self.hand_overs > HAND_OVERS_MOST {
                self.hand_overs = HAND_OVERS_MOST;
                self.until = now + LONG_PAUSE_FRAMES;
            }
        }
        Step::Super
    }

    pub(crate) fn waits(&self, now: u64) -> bool {
        self.hand_overs > HAND_OVERS_MOST || now < self.until
    }

    pub(crate) fn paused(&self, now: u64) -> Option<Reason> {
        (self.waits(now) || self.missing > STALE_MOST).then(|| self.cause.unwrap_or(Reason::GuidesMissing))
    }

    fn forgive(&mut self) {
        *self = Follow::default();
    }
}

static FOLLOW: Mutex<Follow> = Mutex::new(Follow {
    missing: 0,
    cause: None,
    until: 0,
    hand_overs: 0,
    fresh: 0,
});

pub(crate) struct Ready {
    pub(crate) step: Step,
    pub(crate) diffuse: *mut std::ffi::c_void,
    pub(crate) specular: *mut std::ffi::c_void,
    pub(crate) normals: *mut std::ffi::c_void,
    pub(crate) matrices: Box<Matrices>,
    pub(crate) calm_water: bool,
}

pub(crate) fn without_beer(guides: &Result<Ready, Reason>) -> Option<&'static str> {
    match guides {
        Err(reason) => Some(reason.word()),
        Ok(_) if beer::raw_now() => None,
        Ok(ready) if ready.step == Step::Stale => Some("the last guides stand in"),
        Ok(_) => Some("Ray Reconstruction has not settled yet"),
    }
}

pub(crate) struct Dispatch {
    pub(crate) depth: This,
    pub(crate) vectors: This,
    pub(crate) render: [u32; 2],
    pub(crate) output: [u32; 2],
    pub(crate) planes: [f32; 2],
    pub(crate) fov: f32,
    pub(crate) depth_inverted: bool,
    pub(crate) hdr: bool,
    pub(crate) running: bool,
    pub(crate) kept: bool,
}

static LAST_MATRICES: Mutex<Option<Matrices>> = Mutex::new(None);

static COUNTS: [AtomicU64; 10] = [const { AtomicU64::new(0) }; 10];
const FRESH: usize = 0;
const STALE: usize = 1;
const SUPER: usize = 2;
const NO_CAMERA: usize = 3;
const NO_GBUFFER: usize = 4;
const NOT_READABLE: usize = 5;
const NOT_REBOUND: usize = 6;
const EARLY: usize = 7;
const AHEAD: usize = 8;
const AHEAD_MISSED: usize = 9;
static EVALUATED: AtomicU64 = AtomicU64::new(0);
static LAST_EVALUATED: AtomicU64 = AtomicU64::new(0);

const IDLE_GUIDES_AFTER: u64 = 90;

static WITHOUT_GUIDES: AtomicU64 = AtomicU64::new(0);
static IDLE: AtomicBool = AtomicBool::new(false);

fn idle() -> bool {
    IDLE.load(Relaxed)
}

const fn idle_guides_due(run: u64) -> bool {
    run != 0 && run.is_multiple_of(IDLE_GUIDES_AFTER)
}

fn lets_go_at_once(reason: Reason) -> bool {
    matches!(
        reason,
        Reason::OffByPlayer
            | Reason::OffByEnv
            | Reason::NotAsked
            | Reason::NoDlss
            | Reason::DriverOld
            | Reason::ModelMissing
            | Reason::NotAvailable
            | Reason::UpscalerNotDlss
            | Reason::RtOff
            | Reason::NotHdr
    )
}

fn release_unused_targets(why: &str) {
    IDLE.store(true, Relaxed);
    let guides = guides::release();
    hit::release();
    water::release();
    if let Some(size) = guides {
        tracing::info!(
            why,
            size = format_args!("{}x{}", size[0], size[1]),
            "DLSS Ray Reconstruction: guide targets released; made again at the next frame with guides"
        );
    }
}

pub(crate) fn ready(
    list: &crate::host::HostList,
    state: &mut crate::submission::draw::State,
    d: &Dispatch,
) -> Result<Ready, Reason> {
    let made = ready_now(list, state, d);
    match &made {
        Ok(_) => {
            WITHOUT_GUIDES.store(0, Relaxed);
            IDLE.store(false, Relaxed);
        }
        Err(reason) => {
            let run = WITHOUT_GUIDES.fetch_add(1, Relaxed) + 1;
            if lets_go_at_once(*reason) || ended_for_the_run() {
                release_unused_targets(reason.word());
            } else if idle_guides_due(run) {
                release_unused_targets("no guides for 90 dispatches in a row");
            }
        }
    }
    made
}

fn ready_now(
    list: &crate::host::HostList,
    state: &mut crate::submission::draw::State,
    d: &Dispatch,
) -> Result<Ready, Reason> {
    HDR.store(if d.hdr { 2 } else { 1 }, Relaxed);
    if !WATCH.load(Relaxed) {
        watch_update();
    }
    decide(&conditions(true, d.hdr, false))?;
    let now = crate::submission::frame::current();
    let follow = *FOLLOW.lock().unwrap_or_else(|e| e.into_inner());
    if follow.waits(now) {
        COUNTS[SUPER].fetch_add(1, Relaxed);
        count_line();
        return Err(follow.cause.unwrap_or(Reason::GuidesMissing));
    }
    if short_of_room(d.running || d.kept, figures_without_the_one_made, footprint(d.render, d.output)) {
        if SHORT_AT.swap(now.max(1), Relaxed) == 0 {
            tracing::info!(
                need_mb = footprint(d.render, d.output) >> 20,
                reserve_mb = RESERVE >> 20,
                "DLSS Ray Reconstruction: held back, the card has not the room for it and the reserve (said once)"
            );
        }
        return Err(Reason::CardMemory);
    }
    if guides::still_making() {
        COUNTS[SUPER].fetch_add(1, Relaxed);
        count_line();
        return Err(Reason::Waiting);
    }
    let pair = pair_of(d.depth, d.vectors);
    *LAST_GEOMETRY.lock().unwrap_or_else(|e| e.into_inner()) = Some(Geometry {
        depth: d.depth as usize,
        pair,
        render: d.render,
        planes: d.planes,
        fov: d.fov,
        depth_inverted: d.depth_inverted,
    });
    let early = if early_guides_on() { early_for(d, pair) } else { None };
    let camera = if early.is_some() {
        None
    } else {
        crate::presentation::framegen::dlssfg::camera_now().and_then(|c| matrices(&c, d.planes, d.fov, d.depth_inverted))
    };
    if early.is_none() && camera.is_none() {
        COUNTS[NO_CAMERA].fetch_add(1, Relaxed);
    }
    let found = camera.and_then(|m| sources(list, d, pair, false).map(|s| (m, s)));
    BOUND_AT_DISPATCH.store(BOUND.load(Relaxed), Relaxed);
    let cause = if early.is_none() && camera.is_none() { Reason::NoCamera } else { Reason::GuidesMissing };
    let kept = guides::kept(d.render);
    let continuing = camera::continuing(d.running);
    let step = FOLLOW.lock().unwrap_or_else(|e| e.into_inner()).step(
        found.is_some() || early.is_some(),
        cause,
        continuing,
        kept,
        now,
        hand_overs_come_back(),
    );
    let mut calm_water = false;
    let made = match (step, early, found) {
        (Step::Fresh, Some(early), _) => {
            *LAST_MATRICES.lock().unwrap_or_else(|e| e.into_inner()) = Some(early.matrices);
            guides::last(list, d.render).map(|made| (made, early.matrices))
        }
        (Step::Fresh, None, Some((matrices, (sources, depth, Where::Here)))) => match guides::record(list, state, &sources, depth.as_ref(), d.render, &matrices, false) {
            Ok(made) => {
                *LAST_MATRICES.lock().unwrap_or_else(|e| e.into_inner()) = Some(matrices);
                Some((made.each_ref().map(windows::core::Interface::as_raw), matrices))
            }
            Err(why) => {
                could_not_be_made(Reason::GuidesFailed, &why);
                None
            }
        },
        (Step::Fresh, None, Some((matrices, (sources, depth, Where::Ahead)))) => match guides::reserve(list, d.render) {
            Ok(made) => {
                *LAST_MATRICES.lock().unwrap_or_else(|e| e.into_inner()) = Some(matrices);
                COUNTS[AHEAD].fetch_add(1, Relaxed);
                let raw = made.each_ref().map(windows::core::Interface::as_raw);
                calm_water = depth.as_ref().is_some_and(|depth| list.written(&depth.copy) && readable(list, &depth.copy));
                ask_ahead(Ahead { list: list.id(), sources, render: d.render, matrices, guides: made, depth });
                Some((raw, matrices))
            }
            Err(why) => {
                could_not_be_made(Reason::GuidesFailed, &why);
                None
            }
        },
        (Step::Stale, _, _) => {
            let last = *LAST_MATRICES.lock().unwrap_or_else(|e| e.into_inner());
            guides::last(list, d.render).zip(last)
        }
        _ => None,
    };
    COUNTS[match (step, made.is_some()) {
        (Step::Fresh, true) => FRESH,
        (Step::Stale, true) => STALE,
        _ => SUPER,
    }]
    .fetch_add(1, Relaxed);
    count_line();
    let (made, matrices) = made.ok_or(if step == Step::Fresh { Reason::GuidesFailed } else { cause })?;
    Ok(Ready {
        step,
        diffuse: made[0],
        specular: made[1],
        normals: made[2],
        matrices: Box::new(matrices),
        calm_water,
    })
}

pub(super) fn prepare_regeneration_guides(size: [u32; 2]) -> Result<(), String> {
    guides::prepare(size)
}

fn current_surface(c: &Candidate, d: &Dispatch, now: u64) -> bool {
    c.depth == d.depth as usize && c.frame == now && c.size == d.render
}

pub(super) fn has_regeneration_sources(d: &Dispatch) -> bool {
    let now = crate::submission::frame::current();
    let seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    seen.iter().any(|s| current_surface(&s.candidate, d, now) && s.candidate.epoch == EPOCH.load(Relaxed))
}

pub(super) fn regeneration_guides(
    list: &crate::host::HostList,
    state: &mut crate::submission::draw::State,
    d: &Dispatch,
    matrices: &Matrices,
) -> Option<[windows::Win32::Graphics::Direct3D12::ID3D12Resource; 3]> {
    let (sources, _, _) = sources(list, d, pair_of(d.depth, d.vectors), true)?;
    BOUND_AT_DISPATCH.store(BOUND.load(Relaxed), Relaxed);
    guides::record(list, state, &sources, None, d.render, matrices, true).ok()
}

fn sources(list: &crate::host::HostList, d: &Dispatch, pair: Pair, exact: bool) -> Option<(guides::Sources, Option<guides::Depth>, Where)> {
    const NON_PIXEL_SHADER_RESOURCE: u32 = 0x40;
    let seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let candidates: Vec<Candidate> = seen.iter().map(|s| s.candidate).collect();
    let now = crate::submission::frame::current();
    let Some(at) = pick(&candidates, d.depth as usize, pair, d.render, now, EPOCH.load(Relaxed)) else {
        COUNTS[NO_GBUFFER].fetch_add(1, Relaxed);
        return None;
    };
    let s = &seen[at];
    if exact && !current_surface(&s.candidate, d, now) {
        return None;
    }
    let rebound = fresh(s.bound, BOUND_AT_DISPATCH.load(Relaxed));
    if !rebound && (exact || !unbound_ahead_on() || now.saturating_sub(s.candidate.frame) > 1) {
        COUNTS[NOT_REBOUND].fetch_add(1, Relaxed);
        return None;
    }
    let at = s.copies.each_ref().map(|copy| at_dispatch(list, copy));
    let ahead = !exact && guides_ahead_on() && s.copies.iter().all(|copy| copy.rest().is_none());
    let read = read_of(&at, ahead);
    if !rebound && !matches!(read, Some(Where::Ahead)) {
        COUNTS[NOT_REBOUND].fetch_add(1, Relaxed);
        return None;
    }
    if !rebound {
        UNBOUND_AHEAD.fetch_add(1, Relaxed);
    }
    let Some(place) = read else {
        COUNTS[NOT_READABLE].fetch_add(1, Relaxed);
        static SAID: AtomicBool = AtomicBool::new(false);
        if !exact && !SAID.swap(true, Relaxed) {
            let layout = at
                .iter()
                .map(|t| t.named.unwrap_or(t.submitted))
                .find(|&l| !crate::submission::barriers::layout_permits(l, crate::submission::barriers::ACCESS_SHADER_RESOURCE))
                .unwrap_or_default();
            tracing::info!(
                layout,
                named_by_the_list = at.iter().any(|t| t.named.is_some()),
                written_by_the_list = at.iter().any(|t| t.written),
                "DLSS Ray Reconstruction: a G-buffer target is not readable at the dispatch (its layout there); the last \
                 guides stand in, then Super Resolution (said once)"
            );
        }
        return None;
    };
    let matched = match (gbuffer_pairs_on(), s.candidate.pair.owns(&pair), s.candidate.depth == d.depth as usize) {
        (true, true, _) => "the dispatch's motion vectors and depth target",
        (true, false, _) => "the freshest, largest pass",
        (false, _, true) => "the dispatch's depth target",
        (false, _, false) => "its size alone",
    };
    if gbuffer_pairs_on() && !s.candidate.pair.owns(&pair) {
        static TAKEN: AtomicU64 = AtomicU64::new(0);
        let taken = TAKEN.fetch_add(1, Relaxed);
        if taken < 8 || taken % 4096 == 0 {
            tracing::warn!(
                seen_vectors = format_args!("{:#x}", s.candidate.pair.vectors),
                seen_depth = format_args!("{:#x}", s.candidate.pair.depth),
                dispatch_vectors = format_args!("{:#x}", pair.vectors),
                dispatch_depth = format_args!("{:#x}", pair.depth),
                size = format_args!("{}x{}", s.candidate.size[0], s.candidate.size[1]),
                taken = taken + 1,
                "DLSS Ray Reconstruction: no G-buffer pass drew the dispatch's motion vectors and depth; the freshest, \
                 largest pass is taken"
            );
        }
    }
    static MATCHED: AtomicBool = AtomicBool::new(false);
    if !MATCHED.swap(true, Relaxed) {
        tracing::info!(matched, "Reconstruction guides: G-buffer identified");
    }
    for (target, copy) in s.targets.iter().zip(&s.copies) {
        list.uses(*target as This, copy, NON_PIXEL_SHADER_RESOURCE);
    }
    let mut depth = None;
    if !exact && guides::sky_depth_on() {
        let usable = |copy: &Arc<crate::textures::resource::HostTexture>| match place {
            Where::Ahead => copy.rest().is_none(),
            Where::Here => readable(list, copy),
        };
        let resource = s.candidate.depth as This;
        if crate::textures::resource::is_resource(resource)
            && let Some(copy) = crate::textures::resource::host_copy_made(resource)
            && guides::depth_read(&copy.texture, d.render).is_some()
            && usable(&copy)
        {
            list.uses(resource, &copy, NON_PIXEL_SHADER_RESOURCE);
            depth = Some(guides::Depth { copy, inverted: d.depth_inverted });
        }
    }
    Some((guides::Sources { textures: s.copies.clone() }, depth, place))
}

const GIVE_UP_AFTER: u32 = 30;

static REFUSED_IN_A_ROW: AtomicU32 = AtomicU32::new(0);
static ANSWERED_BY_SUPER: AtomicU64 = AtomicU64::new(0);

fn give_up_after() -> u32 {
    static AFTER: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *AFTER.get_or_init(|| {
        let after = give_up_after_of(std::env::var("COROQ_RR_GIVE_UP_AFTER").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            after,
            "DLSS Ray Reconstruction: ended for the run after {after} refused evaluations in a row; Super Resolution \
             answers each refused one (COROQ_RR_GIVE_UP_AFTER)"
        );
        after
    })
}

fn give_up_after_of(value: Option<&str>) -> u32 {
    value.and_then(|v| v.trim().parse::<u32>().ok()).filter(|&n| n > 0).unwrap_or(GIVE_UP_AFTER)
}

fn gives_up(refused_in_a_row: u32, after: u32) -> bool {
    refused_in_a_row >= after
}

pub(crate) fn evaluated(ok: bool, result: u32) {
    if ok {
        REFUSED_IN_A_ROW.store(0, Relaxed);
        EVALUATED.fetch_add(1, Relaxed);
        made_at_last();
        LAST_EVALUATED.store(crate::submission::frame::current().max(1), Relaxed);
        return;
    }
    let refused = REFUSED_IN_A_ROW.fetch_add(1, Relaxed) + 1;
    if gives_up(refused, give_up_after()) {
        end_for_the_run(Reason::EvaluateFailed, &format!("NGX's result {result:#x}, {refused} refusals in a row"));
    } else {
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) < 8 {
            tracing::warn!(
                result = format_args!("{result:#x}"),
                refused,
                "DLSS Ray Reconstruction: an evaluation refused; Super Resolution answers this frame (said 8 times at most)"
            );
        }
    }
}

#[cfg(test)]
pub(crate) fn dispatches_for_test() -> [u64; 3] {
    [FRESH, STALE, SUPER].map(|of| COUNTS[of].load(Relaxed))
}

pub(crate) fn answered_by_super(ok: bool) {
    if ok {
        ANSWERED_BY_SUPER.fetch_add(1, Relaxed);
    }
}

pub(crate) fn refused(result: u32) {
    let why = format!("NGX's result {result:#x}");
    if for_good(result) {
        end_for_the_run(Reason::CreateFailed, &why);
    } else {
        could_not_be_made(Reason::CreateFailed, &why);
    }
}

fn for_good(result: u32) -> bool {
    const NOT_SUPPORTED: u32 = 0xBAD0_0001;
    const NOT_FOUND: u32 = 0xBAD0_0004;
    const OUT_OF_DATE: u32 = 0xBAD0_000C;
    const DENIED: u32 = 0xBAD0_0011;
    const NOT_IMPLEMENTED: u32 = 0xBAD0_0012;
    matches!(result, NOT_SUPPORTED | NOT_FOUND | OUT_OF_DATE | DENIED | NOT_IMPLEMENTED)
}

pub(crate) fn preset() -> Option<u32> {
    static PRESET: OnceLock<Option<u32>> = OnceLock::new();
    *PRESET.get_or_init(|| {
        let preset = preset_of(std::env::var("COROQ_RR_PRESET").ok().as_deref());
        tracing::info!(
            preset = preset_label_of(preset),
            "DLSS Ray Reconstruction: model preset (COROQ_RR_PRESET: e in the quality modes and f in the performance \
             modes when not set, a letter for every mode, default for NGX's own)"
        );
        preset
    })
}

fn preset_of(value: Option<&str>) -> Option<u32> {
    let word = value.map(str::trim).filter(|v| !v.is_empty())?;
    if word.eq_ignore_ascii_case("default") || word == "0" {
        return Some(PRESET_DEFAULT);
    }
    PRESET_LETTERS.iter().position(|l| l.eq_ignore_ascii_case(word)).map(|at| at as u32 + 1)
}

pub(crate) fn preset_for(performance: bool) -> u32 {
    let chosen = preset_for_with(preset(), performance || super::int8::asks_for_the_model_f());
    let driver = nvidia_driver_number();
    let preset = preset_for_driver(chosen, driver, preset_f_guard());
    if preset != chosen {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            let drv = driver.unwrap_or(0);
            tracing::warn!(
                driver = format_args!("{}.{:02}", drv / 100, drv % 100),
                "DLSS Ray Reconstruction: preset F needs NVIDIA driver 580.00 or later; preset E in its place \
                 (COROQ_RR_PRESET_F_GUARD=0 keeps F)"
            );
        }
    }
    preset
}

pub(super) fn may_run_the_model_f() -> bool {
    matches!(preset(), None | Some(PRESET_F)) && preset_for_driver(PRESET_F, nvidia_driver_number(), preset_f_guard()) == PRESET_F
}

const PRESET_F_MIN_DRIVER: u32 = 580_00;

fn preset_f_guard() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("COROQ_RR_PRESET_F_GUARD")
            .ok()
            .is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
    })
}

fn nvidia_driver_number() -> Option<u32> {
    if crate::host::vendor() != 0x10de {
        return None;
    }
    crate::host::driver_version().filter(|&v| v != 0).map(driver_number)
}

fn driver_number(version: u64) -> u32 {
    (((version >> 16) & 0xffff) % 10 * 10_000 + (version & 0xffff)) as u32
}

fn preset_for_driver(preset: u32, driver: Option<u32>, guard: bool) -> u32 {
    match driver {
        Some(v) if guard && preset == PRESET_F && v > 0 && v < PRESET_F_MIN_DRIVER => PRESET_E,
        _ => preset,
    }
}

fn preset_for_with(asked: Option<u32>, performance: bool) -> u32 {
    asked.unwrap_or(if performance { PRESET_F } else { PRESET_E })
}

pub(crate) fn preset_label() -> &'static str {
    preset_label_of(preset())
}

fn preset_label_of(preset: Option<u32>) -> &'static str {
    match preset {
        None if super::int8::asks_for_the_model_f() => preset_name(PRESET_F),
        None => "e/f",
        Some(p) => preset_name(p),
    }
}

fn preset_name(preset: u32) -> &'static str {
    preset.checked_sub(1).and_then(|at| PRESET_LETTERS.get(at as usize)).copied().unwrap_or("default")
}

pub(crate) fn show(list: &crate::host::HostList, state: &mut crate::submission::draw::State, output: *mut std::ffi::c_void, render: [u32; 2], upscale: [u32; 2]) {
    guides::show(list, state, output, render, upscale);
}

fn count_line() {
    static SINCE: AtomicU64 = AtomicU64::new(0);
    if SINCE.fetch_add(1, Relaxed) + 1 < 600 {
        return;
    }
    SINCE.store(0, Relaxed);
    if let Some(line) = super::int8::line() {
        tracing::info!("{line}");
    }
    let [fresh, stale, sr, camera, gbuffer, layout, rebound, early, ahead, ahead_missed] = COUNTS.each_ref().map(|c| c.swap(0, Relaxed));
    let [sky_by_depth, passes] = guides::made_counts();
    let [water_kept, water_given, calm_water] = water::counts();
    let [distances, distances_ahead, no_distance, water_distances, distances_in_the_middle] = hit::counts();
    tracing::info!(
        passes,
        sky_by_depth,
        water_kept,
        water_given,
        calm_water,
        distances,
        distances_ahead,
        no_distance,
        water_distances,
        distances_in_the_middle,
        "DLSS Ray Reconstruction: its last guides' passes (those with the sky found by its depth; the water surfaces \
         kept where the title traces its reflections, the dispatches given one, and those with the calm water's rule \
         alone; the dispatches given the reflections' hit distance recorded before them, after them, and none; the \
         dispatches given the hit distance of the water's reflections; the lists that take the reflections' hit distance \
         to where the image in the middle sees them)"
    );
    tracing::info!(
        fresh,
        stale,
        super_resolution = sr,
        no_camera = camera,
        no_gbuffer = gbuffer,
        not_readable = layout,
        not_drawn_again = rebound,
        made_before_the_pages_went = early,
        made_at_the_submission = ahead,
        not_made_at_the_submission = ahead_missed,
        not_drawn_again_made_at_the_submission = UNBOUND_AHEAD.swap(0, Relaxed),
        evaluated = EVALUATED.load(Relaxed),
        "DLSS Ray Reconstruction: its last dispatches (fresh guides, the last guides, handed to Super Resolution; guides \
         missing for the camera, no G-buffer bound, a G-buffer target not readable, the surfaces not drawn again since the \
         dispatch before; guides made before the shared alias pool handed the G-buffer's pages on; fresh guides made right \
         before the dispatch's list at its submission, and those its submission could not make; of those, the surfaces not \
         drawn again in the order the lists were recorded; evaluations since the start)"
    );
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub setting: bool,
    pub switch: Switch,
    pub available: Option<bool>,
    pub running: bool,
    pub reason: Reason,
    pub version: Option<String>,
    pub preset: &'static str,
}

const RUNNING_FRAMES: u64 = 120;

pub(crate) fn running() -> bool {
    let last = LAST_EVALUATED.load(Relaxed);
    last != 0 && crate::submission::frame::current().saturating_sub(last) <= RUNNING_FRAMES
}

pub fn report() -> Report {
    let running = running();
    let dlss = crate::presentation::upscale::dlss::upscaler() == crate::presentation::upscale::dlss::DLSS;
    let hdr = HDR.load(Relaxed) != 1;
    let short = SHORT_AT.load(Relaxed);
    let held_back = short != 0 && crate::submission::frame::current().saturating_sub(short) <= RUNNING_FRAMES;
    let reason = match decide(&conditions(dlss, hdr, true)) {
        _ if running => Reason::On,
        Ok(()) if held_back => Reason::CardMemory,
        Ok(()) => Reason::Waiting,
        Err(reason) => reason,
    };
    Report {
        setting: setting(),
        switch: switch(),
        available: known(support()),
        running,
        reason,
        version: version(),
        preset: preset_label(),
    }
}

pub fn locked() -> Option<Reason> {
    let dlss = crate::presentation::upscale::dlss::upscaler() == crate::presentation::upscale::dlss::DLSS;
    let c = Conditions { switch: Switch::On, ..conditions(dlss, HDR.load(Relaxed) != 1, false) };
    decide(&c).err().filter(|&reason| locks(reason))
}

fn known(support: Result<(), Reason>) -> Option<bool> {
    (support != Err(Reason::NotAsked)).then_some(support.is_ok())
}

fn locks(reason: Reason) -> bool {
    !matches!(reason, Reason::NotAsked | Reason::NoCamera | Reason::GuidesMissing | Reason::AskedAgain)
}

#[cfg(test)]
mod hand_over_tests {
    use super::*;

    const MINUTE: u64 = 3600;

    fn frames_reconstructed(minutes: u64, between: u64, gap: u64, come_back: bool) -> (u64, u32) {
        let (mut follow, mut fresh, mut handed, mut running) = (Follow::default(), 0, 0, false);
        for now in 0..minutes * MINUTE {
            let found = now % between < between - gap;
            let before = follow.until;
            let step = follow.step(found, Reason::GuidesMissing, running, true, now, come_back);
            running = step != Step::Super;
            fresh += u64::from(step == Step::Fresh);
            handed += u32::from(follow.until != before);
        }
        (fresh * 100 / (minutes * MINUTE), handed)
    }

    #[test]
    fn only_a_refusal_that_time_cannot_change_ends_it_for_the_run() {
        for (result, ends) in [
            (0xBAD0_0001, true),
            (0xBAD0_0002, false),
            (0xBAD0_000B, false),
            (0xBAD0_000C, true),
            (0xBAD0_000D, false),
            (0xBAD0_0011, true),
        ] {
            assert_eq!(for_good(result), ends, "{result:#x}");
        }
        assert!(locks(Reason::CreateFailed) && !locks(Reason::AskedAgain));
    }

    #[test]
    fn a_long_session_with_a_menu_now_and_then_keeps_ray_reconstruction() {
        let (kept, handed) = frames_reconstructed(180, 4 * MINUTE, 600, true);
        assert_eq!(handed, 45, "one a menu");
        assert!(kept >= 90, "{kept} %");
        let (kept, handed) = frames_reconstructed(180, 4 * MINUTE, 600, false);
        assert_eq!(handed, HAND_OVERS_MOST + 1);
        assert!(kept < 50, "off for the run after {handed}: {kept} %");
    }

    #[test]
    fn guides_that_come_and_go_without_end_do_not_switch_it_all_the_time() {
        let (_, handed) = frames_reconstructed(180, 300, 60, true);
        let most = HAND_OVERS_MOST + (180 * MINUTE / LONG_PAUSE_FRAMES) as u32 + 1;
        assert!((HAND_OVERS_MOST..=most).contains(&handed), "{handed}, {most} at most");
    }
}

#[cfg(test)]
mod support_tests {
    use super::*;

    #[test]
    fn only_what_ngx_said_locks_ray_reconstruction() {
        assert!(!locks(Reason::NotAsked));
        assert_eq!([Err(Reason::NotAsked), Err(Reason::NoDlss), Ok(())].map(known), [None, Some(false), Some(true)]);
        for (why, reason) in [
            (refusal::DLSS_OLD_DRIVER, Reason::DriverOld),
            (refusal::DLSS_NOT_HERE, Reason::NoDlss),
            ("no NGX core (_nvngx.dll, nvngx.dll)", Reason::NoDlss),
        ] {
            assert_eq!(refused_with_dlss(why), reason, "{why}");
            assert!(locks(reason) && lets_go_at_once(reason));
        }
    }

    #[test]
    fn while_ngx_starts_everything_else_still_decides() {
        let starting = Conditions {
            switch: Switch::Auto,
            setting: true,
            support: Err(Reason::NotAsked),
            dlss: true,
            rt: true,
            hdr: true,
            shared_pool: false,
            early_guides: true,
            stopped: None,
        };
        let then = |now: Conditions| decide(&once_ngx_answers(now));
        assert_eq!(decide(&starting), Err(Reason::NotAsked));
        assert_eq!(then(starting), Ok(()));
        assert_eq!(then(Conditions { rt: false, ..starting }), Err(Reason::RtOff));
        assert_eq!(then(Conditions { setting: false, ..starting }), Err(Reason::OffByPlayer));
        assert_eq!(then(Conditions { hdr: false, ..starting }), Err(Reason::NotHdr));
    }
}

#[cfg(test)]
mod step_tests {
    use super::*;

    fn turned(angle: f64) -> [[f64; 3]; 3] {
        let (s, c) = angle.sin_cos();
        [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
    }

    fn seen_from(at: [f64; 3], turn: [[f64; 3]; 3]) -> Matrices {
        let axes: [[f64; 3]; 3] = std::array::from_fn(|k| std::array::from_fn(|n| turn[n][k]));
        let row = |v: [f64; 3], w: f32| [v[0] as f32, v[1] as f32, v[2] as f32, w];
        let matrix = [row(axes[0], 0.0), row(axes[1], 0.0), row(axes[2], 0.0), row(at, 1.0)];
        let camera = Camera { matrix, near: 0.05, far: 2000.0, fov_degrees: 50.0, aspect: 16.0 / 9.0 };
        matrices(&camera, [2000.0, 0.05], 50f32.to_radians(), true).expect("a camera")
    }

    #[test]
    fn half_a_step_on_it_looks_from_where_the_image_in_the_middle_does() {
        let (at, by) = ([1200.5, -340.25, 78.0], [0.45, -0.1, 0.02]);
        let (was, now) = (seen_from(at, turned(0.7)), seen_from(std::array::from_fn(|n| at[n] + by[n]), turned(0.73)));
        let step = CameraStep { by, turned: turned(0.03), ..CameraStep::NONE };
        let near = |a: [[f32; 4]; 4], b: [[f32; 4]; 4]| a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-3);
        assert!(near(was.world_to_view_after(&step), now.world_to_view), "{:?} {:?}", was.world_to_view_after(&step), now.world_to_view);
        assert!(near(was.world_to_view_after(&CameraStep::NONE), was.world_to_view));
        assert!(!near(was.world_to_view, now.world_to_view));
        let closer = was.view_to_clip_after(&CameraStep { zoom: [1.02, 1.03], ..step });
        assert_eq!([closer[0][0], closer[1][1]], [1.02 * was.view_to_clip[0][0], 1.03 * was.view_to_clip[1][1]]);
        assert_eq!(was.view_to_clip_after(&step), was.view_to_clip);
    }
}

#[cfg(test)]
mod refusal_tests {
    use super::{give_up_after_of, gives_up};

    #[test]
    fn ray_reconstruction_ends_only_after_thirty_refusals_in_a_row() {
        assert_eq!(give_up_after_of(None), 30);
        assert_eq!(give_up_after_of(Some(" 5 ")), 5);
        assert_eq!(give_up_after_of(Some("0")), 30);
        assert_eq!(give_up_after_of(Some("x")), 30);
        assert!(!gives_up(1, 30));
        assert!(!gives_up(29, 30));
        assert!(gives_up(30, 30));
    }
}

#[cfg(test)]
mod preset_tests {
    use super::{PRESET_DEFAULT, PRESET_E, PRESET_F, driver_number, preset_for_driver, preset_for_with, preset_of};

    #[test]
    fn the_quality_modes_get_e_and_the_performance_modes_f_when_not_set() {
        assert_eq!(preset_of(None), None);
        assert_eq!(preset_for_driver(PRESET_F, Some(579_99), true), PRESET_E);
        assert_eq!(preset_for_driver(PRESET_F, Some(580_00), true), PRESET_F);
        assert_eq!(preset_for_driver(PRESET_F, Some(566_36), false), PRESET_F);
        assert_eq!(preset_for_driver(PRESET_F, None, true), PRESET_F);
        assert_eq!(preset_for_driver(PRESET_E, Some(566_36), true), PRESET_E);
        assert_eq!(driver_number(0x0020_0000_000F_2034), 58_244);
        assert_eq!(preset_for_with(None, false), PRESET_E);
        assert_eq!(preset_for_with(None, true), PRESET_F);
        assert_eq!(preset_of(Some(" F ")), Some(PRESET_F));
        assert_eq!(preset_for_with(preset_of(Some("f")), false), PRESET_F);
        assert_eq!(preset_of(Some("default")), Some(PRESET_DEFAULT));
        assert_eq!(preset_of(Some("zz")), None);
    }
}

#[cfg(test)]
mod room_tests {
    use super::*;

    const FULL: fn() -> Option<(u64, u64)> = || Some((7209 << 20, 6700 << 20));
    const NEED: u64 = 166 << 20;

    #[test]
    fn the_room_is_asked_for_only_while_its_memory_is_not_there() {
        assert!(short_of_room(false, FULL, NEED), "a first start waits for its room and the reserve");
        assert!(!short_of_room(true, || unreachable!("asked although it is there"), NEED));
        assert!(!short_of_room(false, || Some((7209 << 20, 6500 << 20)), NEED), "room for it and the reserve");
        assert!(!short_of_room(false, || None, NEED), "no figures: nothing is held back");
    }
}

#[cfg(test)]
mod idle_guide_tests {
    use super::{IDLE_GUIDES_AFTER, Reason, idle_guides_due, lets_go_at_once};

    #[test]
    fn idle_guides_go_after_a_long_drop_and_never_on_a_short_one() {
        let due: Vec<u64> = (1..=IDLE_GUIDES_AFTER * 3).filter(|&run| idle_guides_due(run)).collect();
        assert_eq!(due, [IDLE_GUIDES_AFTER, IDLE_GUIDES_AFTER * 2, IDLE_GUIDES_AFTER * 3]);
        assert!(!idle_guides_due(0));
        const { assert!(IDLE_GUIDES_AFTER >= 30) };
    }

    #[test]
    fn guides_go_at_once_only_when_reconstruction_cannot_run() {
        for reason in [Reason::OffByPlayer, Reason::OffByEnv, Reason::RtOff, Reason::NotHdr, Reason::ModelMissing] {
            assert!(lets_go_at_once(reason), "{reason:?}");
        }
        for reason in [Reason::NoCamera, Reason::GuidesMissing, Reason::CardMemory, Reason::GuidesFailed] {
            assert!(!lets_go_at_once(reason), "{reason:?}");
        }
    }
}

#[cfg(test)]
mod pick_tests {
    use super::{Candidate, Pair, pick_by};

    fn at(frame: u64, size: [u32; 2], pair: Pair) -> Candidate {
        Candidate { depth: pair.depth, pair, size, frame, epoch: 0 }
    }

    #[test]
    fn a_dispatch_takes_the_pass_of_its_own_vectors_and_depth_first() {
        let render = [1707, 960];
        let own = Pair { depth: 0x80, vectors: 0x40 };
        let other = Pair { depth: 0x81, vectors: 0x41 };
        let mirror = at(100, [2560, 1440], other);
        let scene = at(100, [2560, 1440], own);
        assert_eq!(pick_by(&[mirror, scene], own.depth, own, true, render, 100, 0), Some(1));
        assert_eq!(pick_by(&[at(100, [3840, 2160], other), at(99, [1707, 960], own)], own.depth, own, true, render, 100, 0), Some(1));
        assert_eq!(pick_by(&[at(100, [2560, 1440], own), at(100, [1707, 960], own)], own.depth, own, true, render, 100, 0), Some(1));
        assert_eq!(pick_by(&[mirror, at(100, [1280, 720], own)], own.depth, own, true, render, 100, 0), None);
        assert_eq!(pick_by(&[at(100, [512, 512], other), mirror, at(99, [3840, 2160], other)], own.depth, own, true, render, 100, 0), Some(1));
        assert_eq!(pick_by(&[at(100, [512, 512], other)], own.depth, own, true, render, 100, 0), None);
        assert!(!Pair::default().owns(&Pair::default()));
        assert_eq!(pick_by(&[mirror, scene], own.depth, Pair::default(), false, render, 100, 0), Some(1));
    }
}
