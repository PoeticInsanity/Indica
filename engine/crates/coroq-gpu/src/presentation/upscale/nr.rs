// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod pressure;
mod runtime;
mod timing;

use std::any::Any;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::core::Interface;

use crate::host::{Host, transition};
use crate::memory::card_budget::features::{self, Feature as CardFeature};
use crate::presentation::framegen::dlssfg::NrInputs;
use crate::presentation::framegen::offer::{self, Tier};
use crate::presentation::upscale::dlss::{Map, succeeded};
use crate::textures::resource::HostTexture;

const NGX_FEATURE_NEURAL_RENDERING: i32 = 18;
const DLL_NAME: &str = "nvngx_dlssnr.dll";
const BUILD: &str = "standard";

fn feature_id() -> i32 {
    static ID: OnceLock<i32> = OnceLock::new();
    *ID.get_or_init(|| {
        std::env::var("COROQ_DLSS_NR_FEATURE")
            .ok()
            .and_then(|v| v.trim().parse::<i32>().ok())
            .filter(|&id| id > 0)
            .unwrap_or(NGX_FEATURE_NEURAL_RENDERING)
    })
}

fn upscaling() -> bool {
    crate::presentation::upscale::dlss::on()
}

const PROXY_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const OUTPUT_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

const PROXY_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

const MAX_RATIO: f32 = 2.0;

const GIVE_UP_AFTER: u32 = 8;

const PENDING: u64 = 1;
static ASKED_SCALE: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
static EPOCH: AtomicU64 = AtomicU64::new(0);
static NEEDS_CLEANUP: AtomicBool = AtomicBool::new(false);
static GIVEN_UP: OnceLock<String> = OnceLock::new();
static ACTIVE_SCALE: AtomicU32 = AtomicU32::new(0);
static UNREAD: AtomicBool = AtomicBool::new(false);
static TUNING: Mutex<Tuning> = Mutex::new(Tuning::DEFAULT);
static BUSY: AtomicU64 = AtomicU64::new(0);
static EVALUATED: AtomicU64 = AtomicU64::new(0);
static NO_INPUTS: AtomicU64 = AtomicU64::new(0);
static NOT_THIS_PICTURE: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);
static FEATURES: AtomicU64 = AtomicU64::new(0);
static NO_ROOM: AtomicBool = AtomicBool::new(false);
static ROOM_SAID: AtomicBool = AtomicBool::new(false);
static SHORT: AtomicU64 = AtomicU64::new(0);
static PAUSED: AtomicBool = AtomicBool::new(false);
static CLOSED: AtomicBool = AtomicBool::new(false);

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn ask(on: Option<bool>) {
    if on.unwrap_or(false) {
        let _ = EPOCH.compare_exchange(0, PENDING, Relaxed, Relaxed);
    } else {
        EPOCH.store(0, Relaxed);
        ACTIVE_SCALE.store(0, Relaxed);
        UNREAD.store(false, Relaxed);
        NO_ROOM.store(false, Relaxed);
    }
}

pub fn asked() -> bool {
    EPOCH.load(Relaxed) != 0
}

pub(crate) fn expected() -> bool {
    asked() && GIVEN_UP.get().is_none() && upscaling()
}

pub(crate) fn epoch() -> u64 {
    match EPOCH.load(Relaxed) {
        0 | PENDING => 0,
        active => active,
    }
}

pub fn ask_scale(scale: Option<f64>) {
    let bits = scale
        .filter(|v| v.is_finite())
        .map_or(1.0, |v| nearest_scale(v as f32))
        .to_bits();
    ASKED_SCALE.store(bits, Relaxed);
}

pub const SCALES: [f32; 4] = [1.0, 0.75, 0.5, 0.25];

fn nearest_scale(v: f32) -> f32 {
    let mut best = SCALES[0];
    for s in SCALES {
        if (s - v).abs() < (best - v).abs() {
            best = s;
        }
    }
    best
}

pub fn scale() -> f32 {
    f32::from_bits(ASKED_SCALE.load(Relaxed))
}

struct Settled<T> {
    applied: T,
    pending: Option<(T, Instant)>,
}

impl<T: Copy + PartialEq> Settled<T> {
    fn new(applied: T) -> Self {
        Self {
            applied,
            pending: None,
        }
    }

    fn update(&mut self, requested: T, now: Instant) -> T {
        const DEBOUNCE: Duration = Duration::from_millis(250);
        match self.pending {
            _ if requested == self.applied => self.pending = None,
            Some((value, since)) if value == requested => {
                if now.duration_since(since) >= DEBOUNCE {
                    self.applied = value;
                    self.pending = None;
                }
            }
            _ => self.pending = Some((requested, now)),
        }
        self.applied
    }
}

fn work_size(size: [u32; 2], scale: f32) -> [u32; 2] {
    if scale >= 1.0 {
        return size;
    }
    let side = |v: u32| (((v as f32 * scale).round() as u32) & !1).clamp(64.min(v), v);
    [side(size[0]), side(size[1])]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    pub preset: u32,
    pub style: u32,
    pub intensity: f32,
    pub local_structure: f32,
    pub local_tone: f32,
    pub skin_structure: f32,
    pub auto_mask: bool,
}

impl Tuning {
    pub const DEFAULT: Tuning = Tuning {
        preset: 0,
        style: 0,
        intensity: 1.0,
        local_structure: 1.0,
        local_tone: 0.0,
        skin_structure: -1.0,
        auto_mask: true,
    };

    pub fn clamped(self) -> Tuning {
        let within = |value: f32, least: f32, most: f32, default: f32| {
            if value.is_finite() {
                value.clamp(least, most)
            } else {
                default
            }
        };
        let default = Tuning::DEFAULT;
        Tuning {
            preset: self.preset.min(2),
            style: self.style.min(2),
            intensity: within(self.intensity, 0.0, 2.0, default.intensity),
            local_structure: within(self.local_structure, 0.0, 2.0, default.local_structure),
            local_tone: within(self.local_tone, 0.0, 2.0, default.local_tone),
            skin_structure: within(self.skin_structure, -1.0, 2.0, default.skin_structure),
            auto_mask: self.auto_mask,
        }
    }

    fn set(&self, map: &Map) {
        map.set_f32(c"DLSSNR.Intensity", self.intensity);
        map.set_u32(c"DLSSNR.Style", self.style);
        map.set_f32(c"DLSSNR.LocalStructureStrength", self.local_structure);
        map.set_f32(c"DLSSNR.LocalToneStrength", self.local_tone);
        map.set_f32(c"DLSSNR.SkinStructureStrength", self.skin_structure);
        map.set_u32(c"DLSSNR.UseAutoMask", u32::from(self.auto_mask));
    }
}

pub fn set_tuning(tuning: Tuning) {
    *held(&TUNING) = tuning.clamped();
}

pub fn tuning() -> Tuning {
    *held(&TUNING)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Start {
    enabled: bool,
    scale: f32,
    tuning: Tuning,
}

fn parse_enabled(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
}

fn parse_preset(value: Option<&str>) -> u32 {
    match value.unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "a" | "1" => 1,
        "b" | "2" => 2,
        _ => 0,
    }
}

fn parse_style(value: Option<&str>) -> u32 {
    match value.unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "a" | "0" => 0,
        "b" | "1" => 1,
        "c" | "2" => 2,
        other => other.parse::<u32>().map_or(0, |v| v.min(2)),
    }
}

fn parse_auto_mask(value: Option<&str>) -> bool {
    match value.unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "0" | "off" | "false" | "no" => false,
        "1" | "on" | "true" | "yes" | "" => true,
        other => !matches!(other.parse::<i32>(), Ok(0)),
    }
}

fn parse_scale(value: Option<&str>) -> f32 {
    let Some(v) = value.map(|v| v.trim().trim_end_matches('%').trim()).filter(|v| !v.is_empty()) else { return 1.0 };
    match v.parse::<f32>() {
        Ok(n) if n.is_finite() && n > 1.0 => nearest_scale(n / 100.0),
        Ok(n) if n.is_finite() => nearest_scale(n),
        _ => 1.0,
    }
}

fn parse_strength(value: Option<&str>, default: f32) -> f32 {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("default"))
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}

fn start_from(var: impl Fn(&str) -> Option<String>) -> Start {
    let default = Tuning::DEFAULT;
    let preset = var("COROQ_DLSS_NR_PRESET").filter(|v| !v.trim().is_empty()).or_else(|| var("COROQ_DLSS_NR_NETWORK"));
    Start {
        enabled: parse_enabled(var("COROQ_DLSS_NR").as_deref()),
        scale: parse_scale(var("COROQ_DLSS_NR_SCALE").as_deref()),
        tuning: Tuning {
            preset: parse_preset(preset.as_deref()),
            style: parse_style(var("COROQ_DLSS_NR_MODEL").as_deref()),
            intensity: parse_strength(var("COROQ_DLSS_NR_INTENSITY").as_deref(), default.intensity),
            local_structure: parse_strength(var("COROQ_DLSS_NR_STRUCTURE").as_deref(), default.local_structure),
            local_tone: parse_strength(var("COROQ_DLSS_NR_TONE").as_deref(), default.local_tone),
            skin_structure: parse_strength(var("COROQ_DLSS_NR_SKIN").as_deref(), default.skin_structure),
            auto_mask: parse_auto_mask(var("COROQ_DLSS_NR_AUTOMASK").as_deref()),
        }
        .clamped(),
    }
}

fn start() -> &'static Start {
    static START: OnceLock<Start> = OnceLock::new();
    START.get_or_init(|| {
        let s = start_from(|name| std::env::var(name).ok());
        if !s.enabled {
            tracing::info!(target: "coroq_gpu::host", "DLSS 5 neural rendering (experimental): off (COROQ_DLSS_NR=1 asks for it)");
            return s;
        }
        set_tuning(s.tuning);
        ask_scale(Some(f64::from(s.scale)));
        ask(Some(true));
        tracing::info!(
            scale = s.scale,
            tuning = ?s.tuning,
            feature = feature_id(),
            "DLSS 5 neural rendering (experimental): asked (COROQ_DLSS_NR); NVIDIA's signed model on an RTX 50 only, \
             run on the finished picture before frame generation, with the upscaler's depth and motion vectors"
        );
        s
    })
}

pub fn wanted() -> bool {
    start().enabled
}

pub(crate) fn on() -> bool {
    start().enabled && GIVEN_UP.get().is_none()
}

fn rtx50() -> bool {
    offer::tier() == Tier::Rtx50
}

fn find_dll_dir(
    explicit: Option<&Path>,
    dlss_path: Option<&Path>,
    exe_dir: Option<&Path>,
    builds: &[&str],
) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(p) = explicit.filter(|p| !p.as_os_str().is_empty()) {
        if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(DLL_NAME)) {
            if let Some(parent) = p.parent() {
                dirs.push(parent.to_path_buf());
            }
        } else {
            dirs.push(p.to_path_buf());
        }
    }
    if let Some(dir) = exe_dir {
        for build in builds {
            dirs.push(dir.join("dlssnr").join(build));
        }
        dirs.push(dir.join("dlssnr"));
    }
    if let Some(p) = dlss_path.filter(|p| !p.as_os_str().is_empty()) {
        dirs.push(p.to_path_buf());
    }
    if let Some(dir) = exe_dir {
        dirs.push(dir.join("dlss"));
        dirs.push(dir.to_path_buf());
    }
    dirs.into_iter().find(|dir| dir.join(DLL_NAME).is_file())
}

fn explicit_dir(path: Option<std::ffi::OsString>, dir: Option<std::ffi::OsString>) -> Option<PathBuf> {
    [path, dir].into_iter().flatten().find(|v| !v.is_empty()).map(PathBuf::from)
}

pub(crate) fn ngx_dir() -> Option<&'static PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    if !start().enabled {
        return None;
    }
    DIR.get_or_init(|| {
        if !rtx50() {
            give_up("Requires a GeForce RTX 50 series card".to_owned());
            return None;
        }
        let explicit = explicit_dir(std::env::var_os("COROQ_DLSS_NR_PATH"), std::env::var_os("COROQ_DLSS_NR_DIR"));
        let dlss_path = std::env::var("COROQ_DLSS_PATH").ok().map(PathBuf::from);
        let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
        let found = find_dll_dir(explicit.as_deref(), dlss_path.as_deref(), exe_dir.as_deref(), &[BUILD])?;
        match runtime::verify_copy(&found) {
            Ok(Some(_)) => {
                tracing::info!(dir = %found.display(), "DLSS 5 neural rendering: model folder (signed by NVIDIA Corporation)");
                Some(found)
            }
            Ok(None) => None,
            Err(why) => {
                tracing::warn!(dir = %found.display(), "DLSS 5 neural rendering: {why}");
                give_up(why.to_owned());
                None
            }
        }
    })
    .as_ref()
}

pub(crate) fn clear() {
    if let Some(s) = held(&STATE).as_mut() {
        s.retire_made();
    }
}

static RUN: OnceLock<Mutex<Run>> = OnceLock::new();

struct Run {
    _owner: File,
    marker: PathBuf,
    build: &'static str,
    admitted: bool,
    armed: bool,
}

fn ordinary(metadata: &fs::Metadata) -> io::Result<()> {
    const REPARSE_POINT: u32 = 0x400;
    if metadata.file_attributes() & REPARSE_POINT != 0 {
        return Err(io::Error::other("redirected neural rendering session path"));
    }
    Ok(())
}

impl Run {
    fn acquire(marker: PathBuf, build: &'static str) -> io::Result<Self> {
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        let owner = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(marker.with_extension("owner"))?;
        ordinary(&owner.metadata()?)?;
        Ok(Self { _owner: owner, marker, build, admitted: false, armed: false })
    }

    fn start(&mut self) -> io::Result<bool> {
        match fs::symlink_metadata(&self.marker) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.admitted = true;
                Ok(true)
            }
            Err(e) => Err(e),
            Ok(meta) => {
                ordinary(&meta)?;
                fs::remove_file(&self.marker)?;
                Ok(false)
            }
        }
    }

    fn arm(&mut self, evidence: &str) -> io::Result<()> {
        if !self.admitted || self.armed {
            return Err(io::Error::other("neural rendering session closed"));
        }
        let mut file = OpenOptions::new().write(true).create_new(true).share_mode(0).open(&self.marker)?;
        let build = self.build;
        writeln!(file, "build={build:.128}\n{evidence:.512}")?;
        file.sync_all()?;
        self.armed = true;
        Ok(())
    }

    fn disarm(&mut self) -> io::Result<()> {
        if self.armed {
            ordinary(&fs::symlink_metadata(&self.marker)?)?;
            fs::remove_file(&self.marker)?;
            self.armed = false;
        }
        Ok(())
    }

    fn exit(&mut self, code: u32) -> io::Result<()> {
        if code == 0 {
            self.admitted = false;
            self.disarm()?;
        }
        Ok(())
    }
}

fn session_error(reason: &str, e: io::Error) {
    let detail = e.raw_os_error().map_or_else(|| e.to_string(), |code| format!("error {code}"));
    give_up(format!("{reason} ({detail})"));
}

pub fn begin_run(marker: PathBuf, build: &'static str) {
    let enabled = start().enabled;
    match Run::acquire(marker, build) {
        Ok(mut run) => {
            match run.start() {
                Ok(true) => {}
                Ok(false) if enabled => give_up("the previous run ended while it was live".into()),
                Ok(false) => {
                    tracing::info!("DLSS 5 neural rendering: the previous run ended while it was live");
                }
                Err(e) => session_error("its session marker could not be checked", e),
            }
            let _ = RUN.set(Mutex::new(run));
        }
        Err(e) if enabled => session_error("its session lock could not be owned", e),
        Err(_) => {}
    }
}

pub fn clean_exit(code: u32) {
    if code == 0 {
        CLOSED.store(true, Relaxed);
        if let Some(run) = RUN.get()
            && let Err(e) = held(run).exit(code)
        {
            session_error("its session marker could not be removed", e);
        }
    }
}

fn arm_session() -> bool {
    let Some(run) = RUN.get() else {
        give_up("its session lock is not owned".into());
        return false;
    };
    let mut run = held(run);
    if run.armed {
        return true;
    }
    match run.arm("signed NGX feature") {
        Ok(()) => true,
        Err(e) => {
            drop(run);
            session_error("its session marker could not be written", e);
            false
        }
    }
}

fn disarm_session() {
    if let Some(run) = RUN.get()
        && let Err(e) = held(run).disarm()
    {
        session_error("its session marker could not be removed", e);
    }
}

fn texture_bytes([size, work]: [[u32; 2]; 2]) -> u64 {
    let pixels = |[w, h]: [u32; 2]| u64::from(w) * u64::from(h);
    pixels(size).saturating_mul(4).saturating_add(pixels(work).saturating_mul(8))
}

fn fits_budget(memory: Option<crate::memory::card_budget::Figures>, sizes: [[u32; 2]; 2]) -> bool {
    memory.is_some_and(|f| f.budget.saturating_sub(f.used) >= texture_bytes(sizes))
}

const MODEL_MOST: u64 = 2 << 30;

fn feature_creation_error(result: u32) -> String {
    format!("NR {result:#x}. Check the driver and nvngx_dlssnr.dll")
}

fn failure_status(why: &str) -> String {
    let message = format!("{why}. Restart to retry.");
    if message.chars().count() <= 74 {
        message
    } else {
        "Unavailable. See local log for details. Restart to retry.".into()
    }
}

const NO_UPSCALER: &str = "Enable DLSS, FSR or XeSS upscaling to use Neural Rendering.";
const NO_GUIDES: &str = "Waiting for depth and motion vectors from DLSS, FSR or XeSS.";
const NOT_READ: &str = "This picture is not one Neural Rendering reads (8- or 10-bit SDR, or HDR10).";
const NO_ROOM_TEXT: &str = "Waiting: too little memory to commit. Set the page file to system managed.";
const PAUSED_TEXT: &str = "Paused while the card is short of memory.";

#[derive(Clone, Copy)]
struct Now<'a> {
    asked: bool,
    given_up: Option<&'a str>,
    upscaling: bool,
    applied: f32,
    requested: f32,
    unread: bool,
    no_room: bool,
    paused: bool,
}

fn latest<R>(read: impl FnOnce(&Now) -> R) -> R {
    read(&Now {
        asked: asked(),
        given_up: GIVEN_UP.get().map(String::as_str),
        upscaling: upscaling(),
        applied: f32::from_bits(ACTIVE_SCALE.load(Relaxed)),
        requested: scale(),
        unread: UNREAD.load(Relaxed),
        no_room: NO_ROOM.load(Relaxed),
        paused: PAUSED.load(Relaxed),
    })
}

fn status_of(now: &Now) -> String {
    if !now.asked {
        return String::new();
    }
    if let Some(why) = now.given_up {
        return failure_status(why);
    }
    if !now.upscaling {
        return NO_UPSCALER.into();
    }
    if now.applied == 0.0 {
        return if now.paused {
            PAUSED_TEXT
        } else if now.no_room {
            NO_ROOM_TEXT
        } else {
            NO_GUIDES
        }
        .into();
    }
    let mut text = format!("Active at {}.", scale_name(now.applied));
    if now.requested != now.applied {
        text.push_str(&format!(" Pending {}.", scale_name(now.requested)));
    }
    text
}

pub fn status() -> String {
    start();
    latest(status_of)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Off,
    Active,
    Ended,
    NoUpscaler,
    Paused,
    NoRoom,
    NotRead,
    NoGuides,
}

fn standing_of(now: &Now) -> Standing {
    if !now.asked {
        Standing::Off
    } else if now.given_up.is_some() {
        Standing::Ended
    } else if !now.upscaling {
        Standing::NoUpscaler
    } else if now.applied != 0.0 {
        Standing::Active
    } else if now.paused {
        Standing::Paused
    } else if now.no_room {
        Standing::NoRoom
    } else if now.unread {
        Standing::NotRead
    } else {
        Standing::NoGuides
    }
}

pub fn standing() -> Standing {
    start();
    latest(standing_of)
}

fn scale_name(scale: f32) -> String {
    format!("{:.0}% resolution", scale.min(1.0) * 100.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub asked: bool,
    pub active: bool,
    pub scale: f32,
    pub reason: Option<String>,
    pub runtime: Option<bool>,
}

fn report_of(now: &Now, runtime: Option<bool>) -> Report {
    let reason = if !now.asked {
        None
    } else if let Some(why) = now.given_up {
        Some(format!("{why}. Restart to retry."))
    } else if !now.upscaling {
        Some(NO_UPSCALER.to_owned())
    } else if now.applied != 0.0 {
        None
    } else if now.paused {
        Some(PAUSED_TEXT.to_owned())
    } else if now.no_room {
        Some(NO_ROOM_TEXT.to_owned())
    } else if now.unread {
        Some(NOT_READ.to_owned())
    } else {
        Some(NO_GUIDES.to_owned())
    };
    let active = now.asked && reason.is_none();
    Report {
        asked: now.asked,
        active,
        scale: if active { now.applied } else { now.requested },
        reason,
        runtime,
    }
}

pub fn report() -> Report {
    start();
    latest(|now| report_of(now, runtime::checked()))
}

fn suspend() {
    let _ = EPOCH.fetch_update(Relaxed, Relaxed, |current| {
        (current > PENDING).then_some(PENDING)
    });
    ACTIVE_SCALE.store(0, Relaxed);
    UNREAD.store(false, Relaxed);
    NO_ROOM.store(false, Relaxed);
    PAUSED.store(false, Relaxed);
}

fn give_up(why: String) {
    suspend();
    if GIVEN_UP.set(why.clone()).is_ok() {
        tracing::warn!("DLSS 5 neural rendering: off for the rest of the run: {why}");
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Picture {
    hdr: bool,
    view: DXGI_FORMAT,
    srgb_view: bool,
    store: DXGI_FORMAT,
}

fn scene_hdr10(space: u32) -> Option<bool> {
    use crate::presentation::hdr::space::{G22_P709, G2084_P2020};
    match space {
        G22_P709 => Some(false),
        G2084_P2020 => Some(true),
        _ => None,
    }
}

fn picture(resource: DXGI_FORMAT, hdr: bool) -> Option<Picture> {
    let (view, srgb_view) = match resource.0 {
        27 | 28 => (28, false),
        29 => (29, true),
        87 | 90 => (87, false),
        91 => (91, true),
        23 | 24 => (24, false),
        _ => return None,
    };
    if hdr && view != 24 {
        return None;
    }
    let store = match view {
        29 => 28,
        91 => 87,
        v => v,
    };
    Some(Picture {
        hdr,
        view: DXGI_FORMAT(view),
        srgb_view,
        store: DXGI_FORMAT(store),
    })
}

fn valid_surface(
    desc: &D3D12_RESOURCE_DESC,
    size: [u32; 2],
    format: DXGI_FORMAT,
    kind: Picture,
) -> bool {
    desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && desc.Width == u64::from(size[0])
        && desc.Height == size[1]
        && size.into_iter().all(|side| side >= 64)
        && desc.MipLevels == 1
        && desc.DepthOrArraySize == 1
        && desc.SampleDesc.Count == 1
        && desc.SampleDesc.Quality == 0
        && desc.Flags.0 & D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE.0 == 0
        && format == kind.store
}

fn usable(device: &ID3D12Device, format: DXGI_FORMAT, store: bool, sample: bool) -> bool {
    let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT {
        Format: format,
        ..Default::default()
    };
    let asked = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_FORMAT_SUPPORT,
            (&raw mut support).cast(),
            size_of_val(&support) as u32,
        )
    };
    asked.is_ok()
        && support.Support1.0 & D3D12_FORMAT_SUPPORT1_SHADER_LOAD.0 != 0
        && (!sample || support.Support1.0 & D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE.0 != 0)
        && (!store
            || (support.Support1.0 & D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0 != 0
                && support.Support2.0 & D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE.0 != 0))
}

const COMMIT_FLOOR_MB: u64 = 4096;

fn commit_allows(margin_mb: u64) -> bool {
    margin_mb >= COMMIT_FLOOR_MB
}

fn commit_refusal(margin_mb: u64, limit_mb: u64) -> String {
    format!(
        "the PC can commit only {margin_mb} MB more of its limit of {limit_mb} MB, and the model is not loaded \
         under {COMMIT_FLOOR_MB} MB (a system-managed page file raises the limit); the frames are shown as \
         they are until it can"
    )
}

fn room_to_make() -> Result<u64, (u64, u64)> {
    let room = crate::memory::commit::room();
    let room = if commit_allows(room.margin_mb) { crate::memory::commit::room_now() } else { room };
    if commit_allows(room.margin_mb) { Ok(room.margin_mb) } else { Err((room.margin_mb, room.limit_mb)) }
}

fn fresh_dispatch(serial: u64, last: u64) -> bool {
    serial != 0 && serial != last
}

fn slot_available(next: u64, finished: u64) -> bool {
    next.saturating_sub(u64::from(VIEW_RING)) <= finished
}

fn scale_or_one(v: f32) -> f32 {
    if v == 0.0 { 1.0 } else { v }
}

fn guide_region(used: [u32; 2], texture: [u32; 2]) -> [u32; 2] {
    [
        if used[0] == 0 {
            texture[0]
        } else {
            used[0].min(texture[0])
        },
        if used[1] == 0 {
            texture[1]
        } else {
            used[1].min(texture[1])
        },
    ]
}

struct Feature {
    inner: Arc<runtime::Feature>,
    made_at: u64,
    fresh: bool,
    _memory: features::Held,
}

struct Textures {
    proxy: ID3D12Resource,
    model: ID3D12Resource,
    resolved: Arc<HostTexture>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Made {
    size: [u32; 2],
    work: [u32; 2],
    picture: Picture,
    preset: u32,
}

#[derive(Clone)]
struct Pass {
    device: ID3D12Device,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
}

const SHADER: &str = include_str!("nr/shader.hlsl");

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Constants {
    mode: u32,
    hdr: u32,
    src_srgb: u32,
    same_size: u32,
    src: [u32; 2],
    work: [u32; 2],
    white: f32,
    max_ratio: f32,
    pad: [f32; 2],
}

const CONSTANT_WORDS: u32 = (size_of::<Constants>() / 4) as u32;
const _: () = assert!(CONSTANT_WORDS == 12);

const VIEWS_PER_FRAME: u32 = 8;
const VIEW_RING: u32 = 16;

impl Pass {
    fn new(device: &ID3D12Device) -> Result<Pass, String> {
        let ranges = [
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                NumDescriptors: 3,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 0,
            },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: 1,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 3,
            },
        ];
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS {
                        ShaderRegister: 0,
                        RegisterSpace: 0,
                        Num32BitValues: CONSTANT_WORDS,
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxLOD: f32::MAX,
            ShaderRegister: 0,
            RegisterSpace: 0,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            ..Default::default()
        };
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        let code = crate::host::compile(
            SHADER,
            windows::core::s!("main"),
            windows::core::s!("cs_5_1"),
        )
        .map_err(|e| format!("its shader did not compile ({e})"))?;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)
                .map_err(|e| format!("its root signature was refused ({e})"))?;
            let blob = blob.ok_or("no root signature blob")?;
            let bytes = std::slice::from_raw_parts(
                blob.GetBufferPointer().cast::<u8>(),
                blob.GetBufferSize(),
            );
            let root: ID3D12RootSignature = device
                .CreateRootSignature(0, bytes)
                .map_err(|e| format!("its root signature was not made ({e})"))?;
            let pipeline: ID3D12PipelineState = device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: code.as_ptr().cast(),
                        BytecodeLength: code.len(),
                    },
                    ..Default::default()
                })
                .map_err(|e| format!("its pipeline was not made ({e})"))?;
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: VIEWS_PER_FRAME * VIEW_RING,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .map_err(|e| format!("its descriptor heap was not made ({e})"))?;
            crate::memory::host_pools::descriptor_heap(device, &views);
            Ok(Pass {
                device: device.clone(),
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                root,
                pipeline,
                views,
            })
        }
    }

    unsafe fn dispatch(
        &self,
        list: &ID3D12GraphicsCommandList,
        slot: u32,
        read: [Option<(&ID3D12Resource, DXGI_FORMAT)>; 3],
        target: (&ID3D12Resource, DXGI_FORMAT),
        constants: &Constants,
        groups_of: [u32; 2],
    ) {
        let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: self.cpu + ((slot + at) * self.step) as usize,
        };
        let srv = |format: DXGI_FORMAT| D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                    ..Default::default()
                },
            },
        };
        unsafe {
            for (at, view) in read.iter().enumerate() {
                let at = cpu(at as u32);
                match view {
                    Some((resource, format)) => {
                        self.device
                            .CreateShaderResourceView(*resource, Some(&srv(*format)), at)
                    }
                    None => self.device.CreateShaderResourceView(
                        None::<&ID3D12Resource>,
                        Some(&srv(PROXY_FORMAT)),
                        at,
                    ),
                }
            }
            let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: target.1,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_UAV {
                        MipSlice: 0,
                        PlaneSlice: 0,
                    },
                },
            };
            self.device.CreateUnorderedAccessView(
                target.0,
                None::<&ID3D12Resource>,
                Some(&uav),
                cpu(3),
            );
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pipeline);
            list.SetComputeRoot32BitConstants(0, CONSTANT_WORDS, (&raw const *constants).cast(), 0);
            list.SetComputeRootDescriptorTable(
                1,
                D3D12_GPU_DESCRIPTOR_HANDLE {
                    ptr: self.gpu + u64::from(slot * self.step),
                },
            );
            list.Dispatch(groups_of[0].div_ceil(8), groups_of[1].div_ceil(8), 1);
        }
    }
}

struct Held(Option<ID3D12Resource>);

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(texture) = self.0.take() {
            crate::host::retire(texture);
        }
    }
}

struct OwnList {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    sent: u64,
}

struct State {
    fence: ID3D12Fence,
    sent: u64,
    lists: Vec<OwnList>,
    made_for: Option<Made>,
    pass: Option<Pass>,
    textures: Option<Textures>,
    feature: Option<Feature>,
    retiring: Vec<(u64, Box<dyn Any + Send>)>,
    last_serial: u64,
    epoch: u64,
    settled: Settled<(f32, u32)>,
    timer: Option<timing::Timer>,
    gap: bool,
    failures: u32,
}

unsafe impl Send for State {}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn reap_completed<T>(finished: u64, retiring: &mut Vec<(u64, T)>) -> Option<u64> {
    if finished == u64::MAX {
        return None;
    }
    retiring.retain(|(value, _)| *value > finished);
    Some(finished)
}

impl State {
    fn new(host: &Host) -> Option<State> {
        let fence = unsafe {
            host.device
                .CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE)
        }
        .ok()?;
        Some(State {
            fence,
            sent: 0,
            lists: Vec::new(),
            made_for: None,
            pass: None,
            textures: None,
            feature: None,
            retiring: Vec::new(),
            last_serial: 0,
            epoch: epoch(),
            settled: Settled::new((scale(), tuning().preset)),
            timer: timing::Timer::new(host),
            gap: true,
            failures: 0,
        })
    }

    fn reap(&mut self) -> u64 {
        let finished = unsafe { self.fence.GetCompletedValue() };
        let Some(finished) = reap_completed(finished, &mut self.retiring) else {
            crate::host::fail_hr(windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED, format_args!(
                "DLSS 5 neural rendering: device removed while checking the submission fence"
            ));
        };
        if let Some(timer) = &mut self.timer {
            timer.reap(finished);
        }
        finished
    }

    fn retire(&mut self, thing: Box<dyn Any + Send>) {
        self.retiring.push((self.sent, thing));
    }

    fn retire_made(&mut self) {
        if let Some(feature) = self.feature.take() {
            self.retire(Box::new(feature));
        }
        if let Some(textures) = self.textures.take() {
            self.retire(Box::new(textures));
        }
        self.made_for = None;
        self.gap = true;
        disarm_session();
    }

    fn run(&mut self, host: &Host, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> bool {
        let finished = self.reap();
        let index = match self.lists.iter().position(|l| l.sent <= finished) {
            Some(i) => i,
            None => {
                let made = unsafe {
                    (|| -> windows::core::Result<OwnList> {
                        let allocator: ID3D12CommandAllocator = host
                            .device
                            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
                        let list: ID3D12GraphicsCommandList = host.device.CreateCommandList(
                            0,
                            D3D12_COMMAND_LIST_TYPE_DIRECT,
                            &allocator,
                            None,
                        )?;
                        list.Close()?;
                        Ok(OwnList {
                            allocator,
                            list,
                            sent: 0,
                        })
                    })()
                };
                match made {
                    Ok(list) => {
                        self.lists.push(list);
                        self.lists.len() - 1
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "DLSS 5 neural rendering: no host list");
                        return false;
                    }
                }
            }
        };
        let own = &mut self.lists[index];
        let recorded = unsafe {
            (|| -> windows::core::Result<()> {
                own.allocator.Reset()?;
                own.list.Reset(&own.allocator, None)?;
                record(&own.list);
                own.list.Close()
            })()
        };
        if let Err(error) = recorded {
            tracing::warn!(%error, "DLSS 5 neural rendering: a list of ours did not record");
            return false;
        }
        if let Err(error) = host.run_own_over_picture(&own.list, &self.fence, self.sent + 1) {
            crate::host::fail_hr(error.code(), format_args!(
                "DLSS 5 neural rendering: a submitted list could not be tracked ({error})"
            ));
        }
        self.sent += 1;
        own.sent = self.sent;
        true
    }
}

fn texture(
    host: &Host,
    [width, height]: [u32; 2],
    format: DXGI_FORMAT,
    flags: D3D12_RESOURCE_FLAGS,
    state: D3D12_RESOURCE_STATES,
) -> Result<ID3D12Resource, String> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Flags: flags,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    unsafe {
        host.device.CreateCommittedResource(
            &heap,
            D3D12_HEAP_FLAG_NONE,
            &desc,
            state,
            None,
            &mut made,
        )
    }
    .map_err(|e| {
        format!(
            "a {width}x{height} texture of format {} could not be made ({e})",
            format.0
        )
    })?;
    made.inspect(|t| {
        crate::memory::host_pools::committed(crate::memory::host_pools::Pool::FrameGen, &heap, t)
    })
    .ok_or_else(|| "a texture was not made".to_owned())
}

fn configure_creation(map: &Map, [width, height]: [u32; 2], tuning: &Tuning) {
    map.set_u32(c"DLSSNR.Enabled", 1);
    map.set_u32(c"DLSSNR.Width", width);
    map.set_u32(c"DLSSNR.Height", height);
    map.set_u32(c"CreationNodeMask", 1);
    map.set_u32(c"VisibilityNodeMask", 1);
    map.set_u32(c"DLSSNR.Hint.Render.Preset", tuning.preset);
    tuning.set(map);
    map.set_u32(c"DLSSNR.UICorrection", 1);
    for name in [
        c"DLSSNR.ControlMask",
        c"DLSSNR.UI",
        c"DLSSNR.UIAlpha",
        c"DLSSNR.Backbuffer",
    ] {
        map.set_resource(name, std::ptr::null_mut());
    }
    for name in [
        c"DLSSNR.UISubrectBaseX",
        c"DLSSNR.UISubrectBaseY",
        c"DLSSNR.UISubrectWidth",
        c"DLSSNR.UISubrectHeight",
        c"DLSSNR.UIAlphaSubrectBaseX",
        c"DLSSNR.UIAlphaSubrectBaseY",
        c"DLSSNR.UIAlphaSubrectWidth",
        c"DLSSNR.UIAlphaSubrectHeight",
        c"DLSSNR.BackbufferSubrectBaseX",
        c"DLSSNR.BackbufferSubrectBaseY",
        c"DLSSNR.BackbufferSubrectWidth",
        c"DLSSNR.BackbufferSubrectHeight",
    ] {
        map.set_u32(name, 0);
    }
}

struct Frame<'a> {
    textures: &'a Textures,
    inputs: &'a NrInputs,
    size: [u32; 2],
    reset: bool,
}

fn set_evaluation(map: &Map, frame: &Frame, tuning: &Tuning) {
    let Frame {
        textures,
        inputs,
        size,
        reset,
    } = frame;
    map.set_resource(c"DLSSNR.Color", textures.proxy.as_raw());
    map.set_resource(c"DLSSNR.Depth", inputs.depth.as_raw());
    map.set_resource(c"DLSSNR.MVec", inputs.vectors.as_raw());
    map.set_resource(c"DLSSNR.Output", textures.model.as_raw());
    map.set_u32(c"DLSSNR.Enabled", 1);
    map.set_u32(c"DLSSNR.Width", size[0]);
    map.set_u32(c"DLSSNR.Height", size[1]);
    map.set_u32(c"DLSSNR.DepthInverted", u32::from(inputs.depth_inverted));
    map.set_u32(c"DLSSNR.Reset", u32::from(*reset));
    let extent = |texture: &ID3D12Resource| {
        let desc = unsafe { texture.GetDesc() };
        [desc.Width as u32, desc.Height]
    };
    let depth = guide_region(inputs.render, extent(&inputs.depth));
    let vectors = guide_region(inputs.vectors_size, extent(&inputs.vectors));
    for (base_x, base_y, width, height, region) in [
        (
            c"DLSSNR.ColorSubrectBaseX",
            c"DLSSNR.ColorSubrectBaseY",
            c"DLSSNR.ColorSubrectWidth",
            c"DLSSNR.ColorSubrectHeight",
            *size,
        ),
        (
            c"DLSSNR.OutputSubrectBaseX",
            c"DLSSNR.OutputSubrectBaseY",
            c"DLSSNR.OutputSubrectWidth",
            c"DLSSNR.OutputSubrectHeight",
            *size,
        ),
        (
            c"DLSSNR.DepthSubrectBaseX",
            c"DLSSNR.DepthSubrectBaseY",
            c"DLSSNR.DepthSubrectWidth",
            c"DLSSNR.DepthSubrectHeight",
            depth,
        ),
        (
            c"DLSSNR.MVecSubrectBaseX",
            c"DLSSNR.MVecSubrectBaseY",
            c"DLSSNR.MVecSubrectWidth",
            c"DLSSNR.MVecSubrectHeight",
            vectors,
        ),
    ] {
        map.set_u32(base_x, 0);
        map.set_u32(base_y, 0);
        map.set_u32(width, region[0]);
        map.set_u32(height, region[1]);
    }
    map.set_f32(c"DLSSNR.MVecScaleX", scale_or_one(inputs.vectors_scale[0]));
    map.set_f32(c"DLSSNR.MVecScaleY", scale_or_one(inputs.vectors_scale[1]));
    tuning.set(map);
}

fn release(state: &mut Option<State>) {
    let Some(s) = state.as_mut() else { return };
    s.retire_made();
    if s.reap() >= s.sent {
        *state = None;
        tracing::info!("DLSS 5 neural rendering: off; its feature and textures are released");
    }
}

pub(crate) fn present(
    host: &Host,
    shown: &HostTexture,
    size: [u32; 2],
    format: DXGI_FORMAT,
) -> Option<Arc<HostTexture>> {
    start();
    if !asked() || GIVEN_UP.get().is_some() || CLOSED.load(Relaxed) || !upscaling() {
        if epoch() != 0 {
            suspend();
        }
        if NEEDS_CLEANUP.load(Relaxed) {
            let mut state = held(&STATE);
            release(&mut state);
            if state.is_none() {
                crate::presentation::framegen::dlssfg::release_nr_inputs();
                NEEDS_CLEANUP.store(false, Relaxed);
            }
        }
        return None;
    }
    if epoch() == 0 {
        if let Err(reason) = runtime::check(host) {
            give_up(reason.to_owned());
            return None;
        }
        static NEXT: AtomicU64 = AtomicU64::new(PENDING + 1);
        EPOCH
            .compare_exchange(PENDING, NEXT.fetch_add(1, Relaxed), Relaxed, Relaxed)
            .ok()?;
    }
    let _zone = coroq_telemetry::zone!("neural rendering: present");
    let mut guard = held(&STATE);
    let mut enhanced = None;
    let begun = Instant::now();
    evaluate(host, shown, size, format, &mut guard, &mut enhanced);
    NEEDS_CLEANUP.store(true, Relaxed);
    let applied = if enhanced.is_some() {
        guard.as_ref().map_or(0, |s| s.settled.applied.0.to_bits())
    } else {
        0
    };
    ACTIVE_SCALE.store(applied, Relaxed);
    if !asked() {
        enhanced = None;
        ACTIVE_SCALE.store(0, Relaxed);
    }
    if let Some(s) = guard.as_ref() {
        let count = EVALUATED.load(Relaxed);
        if enhanced.is_some() && (count == 1 || count.is_multiple_of(300)) {
            tracing::debug!(
                serial = s.last_serial,
                evaluated = count,
                no_guides = NO_INPUTS.load(Relaxed),
                unsupported = NOT_THIS_PICTURE.load(Relaxed),
                busy = BUSY.load(Relaxed),
                no_room = SHORT.load(Relaxed),
                failures = FAILED.load(Relaxed),
                features = FEATURES.load(Relaxed),
                cpu_submit_us = begun.elapsed().as_micros() as u64,
                "DLSS 5 neural rendering: local submission statistics"
            );
        }
    }
    enhanced
}

fn evaluate(
    host: &Host,
    shown: &HostTexture,
    size: [u32; 2],
    format: DXGI_FORMAT,
    guard: &mut Option<State>,
    enhanced: &mut Option<Arc<HostTexture>>,
) {
    let current = epoch();
    if current == 0 {
        return;
    }
    UNREAD.store(false, Relaxed);
    NO_ROOM.store(false, Relaxed);
    let inputs = crate::presentation::framegen::dlssfg::take_for_nr(current);
    if guard.is_none() && inputs.is_none() {
        NO_INPUTS.fetch_add(1, Relaxed);
        return;
    }
    if guard.is_none() {
        *guard = State::new(host);
    }
    let Some(s) = guard.as_mut() else {
        give_up("no fence could be made".to_owned());
        return;
    };
    s.reap();
    if s.epoch != current {
        s.epoch = current;
        s.gap = true;
    }
    let wanted = tuning();
    let (applied, preset) = s.settled.update((scale(), wanted.preset), Instant::now());
    let tuning = Tuning { preset, ..wanted };
    let aside = |s: &mut State, counter: &AtomicU64| {
        counter.fetch_add(1, Relaxed);
        s.gap = true;
    };
    let Some(inputs) = inputs.filter(|i| fresh_dispatch(i.serial, s.last_serial)) else {
        return aside(s, &NO_INPUTS);
    };
    s.last_serial = inputs.serial;
    let desc = unsafe { shown.texture.GetDesc() };
    let (space, _) = crate::presentation::hdr::frame();
    let kind = scene_hdr10(space)
        .and_then(|hdr| picture(desc.Format, hdr))
        .filter(|p| valid_surface(&desc, size, format, *p));
    let Some(kind) = kind.filter(|p| {
        s.made_for.is_some_and(|m| m.picture == *p)
            || (usable(&host.device, p.view, false, false)
                && usable(&host.device, p.store, true, false)
                && usable(&host.device, PROXY_FORMAT, true, true))
    }) else {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::info!(
                format = desc.Format.0,
                space,
                mips = desc.MipLevels,
                samples = desc.SampleDesc.Count,
                "DLSS 5 neural rendering: not applied to a picture of this kind (not one plain 8- or 10-bit \
                 image, or in a colour space other than SDR's and HDR10's); such frames are shown as they are \
                 (said once; counted)"
            );
        }
        UNREAD.store(true, Relaxed);
        return aside(s, &NOT_THIS_PICTURE);
    };
    if s.pass.is_none() {
        match Pass::new(&host.device) {
            Ok(pass) => s.pass = Some(pass),
            Err(why) => return give_up(why),
        }
    }
    let work = work_size(size, applied);
    {
        let live = s.feature.is_some();
        let rules = pressure::rules();
        let mut watch = held(&pressure::PRESSURE);
        let blocked = watch.blocked(
            rules,
            live,
            crate::submission::frame::current(),
            crate::memory::card_budget::pressure::level(),
            crate::memory::card_budget::figures(),
            [size, work],
        );
        let waits = watch.waits_for(rules).unwrap_or_default();
        drop(watch);
        if blocked {
            if !PAUSED.swap(true, Relaxed) || live {
                tracing::warn!(resumes_after_frames = waits, "DLSS 5 neural rendering: paused for card memory pressure");
            }
            if live {
                s.retire_made();
            }
            return aside(s, &SHORT);
        }
        PAUSED.store(false, Relaxed);
    }
    let made = Made {
        size,
        work,
        picture: kind,
        preset,
    };
    if s.made_for != Some(made) || s.feature.is_none() {
        match room_to_make() {
            Ok(margin_mb) => {
                if ROOM_SAID.swap(false, Relaxed) {
                    tracing::info!("DLSS 5 neural rendering: the PC can commit {margin_mb} MB more: the model is loaded");
                }
            }
            Err((margin_mb, limit_mb)) => {
                NO_ROOM.store(true, Relaxed);
                if !ROOM_SAID.swap(true, Relaxed) {
                    tracing::warn!("DLSS 5 neural rendering: waits: {}", commit_refusal(margin_mb, limit_mb));
                }
                return aside(s, &SHORT);
            }
        }
    }
    if s.made_for != Some(made) {
        s.retire_made();
        s.reap();
        let uav = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        let textures = (|| {
            Ok::<_, String>(Textures {
                proxy: texture(host, work, PROXY_FORMAT, uav, PROXY_REST)?,
                model: texture(host, work, PROXY_FORMAT, uav, OUTPUT_REST)?,
                resolved: Arc::new(HostTexture::own(
                    texture(host, size, kind.store, uav, D3D12_RESOURCE_STATE_COMMON)?,
                    D3D12_RESOURCE_STATE_COMMON.0 as u32,
                )),
            })
        })();
        match textures {
            Ok(textures) => {
                s.textures = Some(textures);
                s.made_for = Some(made);
            }
            Err(why) => return give_up(why),
        }
    }
    if s.feature.is_none() {
        if !arm_session() {
            return;
        }
        let mut inner = match runtime::Feature::prepare(host, |map| {
            configure_creation(map, work, &tuning)
        }) {
            Ok(feature) => feature,
            Err(why) => {
                disarm_session();
                return give_up(why.into());
            }
        };
        host.log_video_memory("right before the DLSS 5 neural rendering feature is made");
        let mut result = 0;
        let (ran, model) = features::grown_by(host, || s.run(host, |list| result = inner.create(list)));
        let model = model.min(MODEL_MOST);
        host.log_video_memory("right after the DLSS 5 neural rendering feature is made");
        let feature = Feature {
            inner: Arc::new(inner),
            made_at: s.sent,
            fresh: true,
            _memory: features::Held::new(CardFeature::Neural, texture_bytes([size, work]).saturating_add(model)),
        };
        if !ran || !succeeded(result) || !feature.inner.created() {
            s.retire(Box::new(feature));
            disarm_session();
            return give_up(if result == runtime::OUT_OF_DATE {
                runtime::UPDATE.into()
            } else if ran {
                feature_creation_error(result)
            } else {
                "the list that makes the feature did not run".to_owned()
            });
        }
        FEATURES.fetch_add(1, Relaxed);
        held(&pressure::PRESSURE).measured(work, model);
        tracing::info!(
            picture = format_args!("{}x{} format {}", size[0], size[1], format.0),
            model = format_args!("{}x{}", work[0], work[1]),
            model_mb = model >> 20,
            textures_mb = texture_bytes([size, work]) >> 20,
            hdr10 = kind.hdr,
            ?tuning,
            "DLSS 5 neural rendering: feature made (experimental; evaluated from the next frame with depth and motion \
             vectors on)"
        );
        s.feature = Some(feature);
        s.gap = true;
        return;
    }
    let finished = s.reap();
    let next = s.sent + 1;
    if !slot_available(next, finished) {
        return aside(s, &BUSY);
    }
    let (Some(feature), Some(textures)) = (s.feature.as_ref(), s.textures.as_ref()) else {
        return;
    };
    if feature.made_at > finished {
        s.gap = true;
        return;
    }
    let textures = Textures {
        proxy: textures.proxy.clone(),
        model: textures.model.clone(),
        resolved: textures.resolved.clone(),
    };
    let Some(pass) = s.pass.clone() else {
        return;
    };
    let inner = feature.inner.clone();
    let frame = Frame {
        textures: &textures,
        inputs: &inputs,
        size: work,
        reset: inputs.reset || feature.fresh || s.gap,
    };
    let constants = Constants {
        mode: 0,
        hdr: u32::from(kind.hdr),
        src_srgb: u32::from(kind.srgb_view),
        same_size: u32::from(work == size),
        src: size,
        work,
        white: crate::presentation::hdr::ui_white(),
        max_ratio: MAX_RATIO,
        pad: [0.0; 2],
    };
    let slot = (next % u64::from(VIEW_RING)) as u32 * VIEWS_PER_FRAME;
    let (proxy, model, resolved) = (&textures.proxy, &textures.model, &textures.resolved.texture);
    let picture_view = Some((&shown.texture, kind.view));
    let mut result = None;
    let mut timer = s.timer.take();
    let sample = timer
        .as_ref()
        .filter(|t| t.idle() && EVALUATED.load(Relaxed).is_multiple_of(300));
    let ran = s.run(host, |list| {
        if let Some(t) = sample {
            t.mark(list, 0);
        }
        let (read, unread) = crate::submission::barriers::bracket(
            shown,
            crate::submission::barriers::ACCESS_SHADER_RESOURCE,
        );
        crate::submission::barriers::record_textures(list, &read);
        unsafe {
            list.ResourceBarrier(&[transition(
                proxy,
                PROXY_REST,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )]);
            pass.dispatch(
                list,
                slot,
                [picture_view, None, None],
                (proxy, PROXY_FORMAT),
                &constants,
                work,
            );
            list.ResourceBarrier(&[transition(
                proxy,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                PROXY_REST,
            )]);
        }
        if let Some(t) = sample {
            t.mark(list, 1);
        }
        let evaluated = inner.evaluate(list, |map| set_evaluation(map, &frame, &tuning));
        if let Some(t) = sample {
            t.mark(list, 2);
        }
        result = Some(evaluated);
        if succeeded(evaluated) {
            let read_back = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
            unsafe {
                list.ResourceBarrier(&[
                    transition(model, OUTPUT_REST, read_back),
                    transition(resolved, D3D12_RESOURCE_STATE_COMMON, OUTPUT_REST),
                ]);
                pass.dispatch(
                    list,
                    slot + 4,
                    [
                        picture_view,
                        Some((proxy, PROXY_FORMAT)),
                        Some((model, PROXY_FORMAT)),
                    ],
                    (resolved, kind.store),
                    &Constants {
                        mode: 1,
                        ..constants
                    },
                    size,
                );
                list.ResourceBarrier(&[
                    transition(model, read_back, OUTPUT_REST),
                    transition(resolved, OUTPUT_REST, D3D12_RESOURCE_STATE_COMMON),
                ]);
            }
        }
        crate::submission::barriers::record_textures(list, &unread);
        if let Some(t) = sample {
            t.mark(list, 3);
        }
    });
    if ran
        && sample.is_some()
        && let Some(t) = &mut timer
    {
        t.submitted(s.sent, inputs.serial);
    }
    s.timer = timer;
    match result {
        Some(code) if ran && succeeded(code) => {
            *enhanced = Some(textures.resolved.clone());
            EVALUATED.fetch_add(1, Relaxed);
            s.failures = 0;
            s.gap = false;
            if let Some(feature) = s.feature.as_mut() {
                feature.fresh = false;
            }
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::info!(
                    picture = format_args!("{}x{} format {}", size[0], size[1], format.0),
                    depth = ?frame_region(&frame, false),
                    motion_vectors = ?frame_region(&frame, true),
                    "DLSS 5 neural rendering: the first frame was evaluated"
                );
            }
        }
        refused => {
            FAILED.fetch_add(1, Relaxed);
            s.failures += 1;
            s.gap = true;
            if let Some(code) = refused.filter(|_| s.failures == 1) {
                tracing::warn!(
                    result = format_args!("{code:#x}"),
                    "DLSS 5 neural rendering: NGX refused an evaluation; the frame is shown as it is"
                );
            }
            if refused == Some(runtime::OUT_OF_DATE) {
                give_up(runtime::UPDATE.into());
            } else if s.failures >= GIVE_UP_AFTER {
                give_up(match refused {
                    Some(code) => {
                        format!("NGX refused {GIVE_UP_AFTER} evaluations in a row (last {code:#x})")
                    }
                    None => format!("{GIVE_UP_AFTER} lists in a row did not run"),
                });
            }
        }
    }
    s.retire(Box::new((
        inputs.hold,
        inputs.depth,
        inputs.vectors,
        textures,
        Held(Some(shown.texture.clone())),
    )));
}

fn frame_region(frame: &Frame, vectors: bool) -> [u32; 2] {
    let (used, texture) = if vectors {
        (frame.inputs.vectors_size, &frame.inputs.vectors)
    } else {
        (frame.inputs.render, &frame.inputs.depth)
    };
    let desc = unsafe { texture.GetDesc() };
    guide_region(used, [desc.Width as u32, desc.Height])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn figures(budget: u64, used: u64) -> Option<crate::memory::card_budget::Figures> {
        Some(crate::memory::card_budget::Figures { budget, system: budget, used, shared: 0 })
    }

    #[test]
    fn the_start_settings_are_off_by_default_and_the_model_s_own_when_unset() {
        let none = start_from(|_| None);
        assert!(!none.enabled);
        assert_eq!(none.scale, 1.0);
        assert_eq!(none.tuning, Tuning::DEFAULT);
        let vars = |name: &str| {
            Some(
                match name {
                    "COROQ_DLSS_NR" => "on",
                    "COROQ_DLSS_NR_SCALE" => "75",
                    "COROQ_DLSS_NR_PRESET" => "",
                    "COROQ_DLSS_NR_NETWORK" => "b",
                    "COROQ_DLSS_NR_MODEL" => "9",
                    "COROQ_DLSS_NR_INTENSITY" => "0.5",
                    "COROQ_DLSS_NR_STRUCTURE" => "3",
                    "COROQ_DLSS_NR_TONE" => "default",
                    "COROQ_DLSS_NR_SKIN" => "-4",
                    "COROQ_DLSS_NR_AUTOMASK" => "off",
                    _ => return None,
                }
                .to_owned(),
            )
        };
        let asked = start_from(vars);
        assert!(asked.enabled);
        assert_eq!(asked.scale, 0.75);
        assert_eq!(
            asked.tuning,
            Tuning {
                preset: 2,
                style: 2,
                intensity: 0.5,
                local_structure: 2.0,
                local_tone: 0.0,
                skin_structure: -1.0,
                auto_mask: false,
            }
        );
        for (word, on) in [("1", true), ("ON", true), ("yes", true), ("", false), ("0", false), ("off", false)] {
            assert_eq!(parse_enabled(Some(word)), on, "{word}");
        }
        assert!(!parse_enabled(None));
        assert_eq!((parse_preset(None), parse_preset(Some("A")), parse_preset(Some("2")), parse_preset(Some("auto"))), (0, 1, 2, 0));
        assert_eq!((parse_style(None), parse_style(Some("b")), parse_style(Some("c"))), (0, 1, 2));
        assert!(parse_auto_mask(None) && parse_auto_mask(Some("1")) && !parse_auto_mask(Some("0")));
        for (word, scale) in [("100", 1.0), ("50%", 0.5), ("0.25", 0.25), ("25", 0.25), ("", 1.0), ("x", 1.0)] {
            assert_eq!(parse_scale(Some(word)), scale, "{word}");
        }
        assert_eq!(parse_strength(Some("0.1"), 1.0), 0.1);
        assert_eq!(parse_strength(Some("NaN"), 1.0), 1.0);
    }

    #[test]
    fn only_the_standard_folder_of_the_signed_build_is_searched() {
        let root = std::env::temp_dir().join(format!("cq-nr-build-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fp16 = root.join("dlssnr").join("fp16");
        std::fs::create_dir_all(&fp16).unwrap();
        std::fs::write(fp16.join(DLL_NAME), b"stub").unwrap();
        assert_eq!(find_dll_dir(None, None, Some(&root), &[BUILD]), None);
        let standard = root.join("dlssnr").join("standard");
        std::fs::create_dir_all(&standard).unwrap();
        std::fs::write(standard.join(DLL_NAME), b"stub").unwrap();
        assert_eq!(find_dll_dir(None, None, Some(&root), &[BUILD]), Some(standard.clone()));
        assert!(runtime::verify_copy(&standard).is_err(), "an unsigned copy is refused");
        let os = |v: &str| Some(std::ffi::OsString::from(v));
        assert_eq!(explicit_dir(os("a"), os("b")), Some(PathBuf::from("a")));
        assert_eq!(explicit_dir(os(""), os("b")), Some(PathBuf::from("b")));
        assert_eq!(explicit_dir(None, os("")), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_feature_is_the_one_reserved_for_neural_rendering_unless_named() {
        assert_eq!(NGX_FEATURE_NEURAL_RENDERING, 18);
        if std::env::var_os("COROQ_DLSS_NR_FEATURE").is_none() {
            assert_eq!(feature_id(), 18);
        }
    }

    #[test]
    fn repeated_presents_cannot_evaluate_the_same_guides() {
        assert!(!fresh_dispatch(0, 1));
        assert!(!fresh_dispatch(7, 7));
        assert!(fresh_dispatch(8, 7));
    }

    #[test]
    fn removed_device_never_retires_work_or_returns_a_reusable_fence() {
        let mut retiring = vec![(1, "feature"), (2, "textures")];
        assert_eq!(reap_completed(u64::MAX, &mut retiring), None);
        assert_eq!(retiring, [(1, "feature"), (2, "textures")]);
        assert_eq!(reap_completed(1, &mut retiring), Some(1));
        assert_eq!(retiring, [(2, "textures")]);
        assert_eq!(
            reap_completed(u64::MAX - 1, &mut retiring),
            Some(u64::MAX - 1)
        );
        assert!(retiring.is_empty());
    }

    #[test]
    fn descriptor_reuse_waits_for_the_actual_fence() {
        let n = u64::from(VIEW_RING);
        assert!(slot_available(n, 0));
        assert!(!slot_available(n + 1, 0));
        assert!(slot_available(n + 1, 1));
        assert!(!slot_available(2 * n + 1, n));
    }

    #[test]
    fn bad_surfaces_and_insufficient_budget_bypass_the_model() {
        let size = [1920, 1080];
        let kind = picture(PROXY_FORMAT, false).unwrap();
        let mut desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 1920,
            Height: 1080,
            MipLevels: 1,
            DepthOrArraySize: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Format: PROXY_FORMAT,
            ..Default::default()
        };
        assert!(valid_surface(&desc, size, PROXY_FORMAT, kind));
        assert!(!valid_surface(&desc, [1280, 720], PROXY_FORMAT, kind));
        assert!(!valid_surface(&desc, size, DXGI_FORMAT(24), kind));
        for height in [0, 1, 63] {
            let tiny = D3D12_RESOURCE_DESC { Height: height, ..desc };
            assert!(!valid_surface(&tiny, [1920, height], PROXY_FORMAT, kind));
        }
        desc.Flags = D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE;
        assert!(!valid_surface(&desc, size, PROXY_FORMAT, kind));
        assert!(!fits_budget(None, [size, size]));
        assert!(!fits_budget(figures(4, 8), [size, size]));
        assert!(fits_budget(figures(1 << 30, 0), [size, size]));
    }

    #[test]
    fn the_model_is_not_loaded_on_a_pc_that_can_commit_no_more() {
        for margin in [0, 8, 66, 207, COMMIT_FLOOR_MB - 1] {
            assert!(!commit_allows(margin), "{margin} MB");
        }
        for margin in [COMMIT_FLOOR_MB, 10_000, u64::MAX >> 20] {
            assert!(commit_allows(margin), "{margin} MB");
        }
        assert!(commit_allows(crate::memory::commit::Room::UNKNOWN.margin_mb));
        let why = commit_refusal(8, 48_818);
        assert!(why.contains("8 MB more") && why.contains("48818 MB") && why.contains("page file"), "{why}");
        let waiting = Now {
            asked: true,
            given_up: None,
            upscaling: true,
            applied: 0.0,
            requested: 1.0,
            unread: false,
            no_room: true,
            paused: false,
        };
        assert_eq!(status_of(&waiting), NO_ROOM_TEXT);
        assert!(NO_ROOM_TEXT.chars().count() <= 74);
        let report = report_of(&waiting, Some(true));
        assert!(report.asked && !report.active && report.reason.as_deref() == Some(NO_ROOM_TEXT));
        let running = Now { applied: 1.0, ..waiting };
        assert_eq!(status_of(&running), "Active at 100% resolution.");
        assert_eq!(report_of(&running, Some(true)).reason, None);
    }

    #[test]
    fn pictures_are_taken_in_8_or_10_bits_and_hdr10_in_10() {
        use windows::Win32::Graphics::Dxgi::Common::{
            DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
            DXGI_FORMAT_R8G8B8A8_TYPELESS, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
            DXGI_FORMAT_R10G10B10A2_TYPELESS, DXGI_FORMAT_R10G10B10A2_UNORM,
            DXGI_FORMAT_R16G16B16A16_FLOAT,
        };
        for format in [
            DXGI_FORMAT_R8G8B8A8_UNORM,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            DXGI_FORMAT_R10G10B10A2_UNORM,
        ] {
            let kind = picture(format, false).expect("an SDR picture");
            assert_eq!(
                (kind.view, kind.store, kind.srgb_view, kind.hdr),
                (format, format, false, false)
            );
        }
        let kind = picture(DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, false).unwrap();
        assert_eq!(
            (kind.view, kind.store, kind.srgb_view),
            (
                DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
                DXGI_FORMAT_R8G8B8A8_UNORM,
                true
            )
        );
        let kind = picture(DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, false).unwrap();
        assert_eq!(kind.store, DXGI_FORMAT_B8G8R8A8_UNORM);
        assert_eq!(
            picture(DXGI_FORMAT_R8G8B8A8_TYPELESS, false).unwrap().view,
            DXGI_FORMAT_R8G8B8A8_UNORM
        );
        let kind = picture(DXGI_FORMAT_R10G10B10A2_TYPELESS, true).expect("an HDR10 picture");
        assert_eq!((kind.view, kind.hdr), (DXGI_FORMAT_R10G10B10A2_UNORM, true));
        assert_eq!(picture(DXGI_FORMAT_R8G8B8A8_UNORM, true), None);
        assert_eq!(picture(DXGI_FORMAT_R16G16B16A16_FLOAT, false), None);
        assert_eq!(
            picture(DXGI_FORMAT_R16G16B16A16_FLOAT, true),
            None,
            "scRGB is shown as it is"
        );
    }

    #[test]
    fn the_scene_is_read_as_sdr_or_hdr10_and_nothing_else() {
        use crate::presentation::hdr::space;
        assert_eq!(scene_hdr10(space::G22_P709), Some(false));
        assert_eq!(scene_hdr10(space::G2084_P2020), Some(true));
        for other in [
            space::G10_P709,
            space::G10_P2020,
            space::G10_P3,
            space::G2084_P3,
            space::G2084_P709,
            7,
        ] {
            assert_eq!(scene_hdr10(other), None, "{other:#x}");
        }
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R10G10B10A2_UNORM;
        let kind = scene_hdr10(space::G2084_P2020).and_then(|hdr| picture(DXGI_FORMAT(23), hdr));
        assert_eq!(kind.map(|k| k.store), Some(DXGI_FORMAT_R10G10B10A2_UNORM));
        assert_eq!(scene_hdr10(space::G10_P709).and_then(|hdr| picture(DXGI_FORMAT(24), hdr)), None);
    }

    #[test]
    fn the_working_size_is_even_and_never_tiny() {
        assert_eq!(work_size([3840, 2160], 1.0), [3840, 2160]);
        assert_eq!(work_size([3840, 2160], 0.75), [2880, 1620]);
        assert_eq!(work_size([3840, 2160], 0.5), [1920, 1080]);
        assert_eq!(work_size([2560, 1440], 0.75), [1920, 1080]);
        assert_eq!(work_size([1366, 768], 0.75), [1024, 576]);
        assert_eq!(
            work_size([1365, 767], 1.0),
            [1365, 767],
            "the whole size as it is"
        );
        assert_eq!(work_size([1365, 767], 0.5), [682, 384]);
        assert_eq!(
            work_size([100, 40], 0.5),
            [64, 40],
            "64 a side, or the picture's own if smaller"
        );
    }

    #[test]
    fn quarter_scale_keeps_even_dimensions_and_the_model_minimum() {
        assert_eq!(nearest_scale(0.25), 0.25);
        assert_eq!(nearest_scale(0.375), 0.5);
        assert_eq!(work_size([1920, 1080], 0.25), [480, 270]);
        assert_eq!(work_size([1366, 768], 0.25), [342, 192]);
        assert_eq!(work_size([320, 180], 0.25), [80, 64]);
        assert_eq!(work_size([64, 64], 0.25), [64, 64]);
    }

    #[test]
    fn the_scale_asked_is_the_nearest_one_offered() {
        for (asked, taken) in [
            (1.0, 1.0),
            (0.9, 1.0),
            (0.875, 1.0),
            (0.8, 0.75),
            (0.7, 0.75),
            (0.625, 0.75),
            (0.6, 0.5),
            (0.3, 0.25),
            (0.0, 0.25),
            (-1.0, 0.25),
            (4.0, 1.0),
        ] {
            assert_eq!(nearest_scale(asked), taken, "{asked}");
        }
        for offered in SCALES {
            assert_eq!(nearest_scale(offered), offered);
        }
    }

    #[test]
    fn scale_edits_coalesce_and_cancel() {
        let t = Instant::now();
        let mut r = Settled::new(1.0);
        let mut set = |ms, v| r.update(v, t + Duration::from_millis(ms));
        assert_eq!(set(0, 0.75), 1.0);
        assert_eq!(set(100, 0.5), 1.0);
        assert_eq!(set(349, 0.5), 1.0);
        assert_eq!(set(350, 0.5), 0.5);
        assert_eq!(set(400, 1.0), 0.5);
        assert_eq!(set(500, 0.5), 0.5);
        assert_eq!(set(800, 1.0), 0.5);
    }

    #[test]
    fn a_preset_edit_settles_with_the_scale_and_makes_the_feature_again_once() {
        let t = Instant::now();
        let mut made = Settled::new((1.0_f32, 0_u32));
        let mut set = |ms, v| made.update(v, t + Duration::from_millis(ms));
        assert_eq!(set(0, (1.0, 1)), (1.0, 0));
        assert_eq!(set(100, (0.5, 1)), (1.0, 0), "an edit of either waits anew");
        assert_eq!(set(349, (0.5, 1)), (1.0, 0));
        assert_eq!(set(350, (0.5, 1)), (0.5, 1), "both are taken at once");
        assert_eq!(set(400, (0.5, 2)), (0.5, 1));
        assert_eq!(set(500, (0.5, 1)), (0.5, 1), "an edit taken back makes nothing again");
        assert_eq!(set(600, (0.5, 2)), (0.5, 1));
        assert_eq!(set(850, (0.5, 2)), (0.5, 2));
        let kind = picture(PROXY_FORMAT, false).unwrap();
        let made = |preset| Made {
            size: [1920, 1080],
            work: [960, 540],
            picture: kind,
            preset,
        };
        assert_eq!(made(1), made(1));
        assert_ne!(made(1), made(2));
    }

    #[test]
    fn tuning_is_held_to_what_the_model_takes() {
        assert_eq!(
            Tuning::DEFAULT,
            Tuning {
                preset: 0,
                style: 0,
                intensity: 1.0,
                local_structure: 1.0,
                local_tone: 0.0,
                skin_structure: -1.0,
                auto_mask: true,
            }
        );
        assert_eq!(Tuning::DEFAULT.clamped(), Tuning::DEFAULT);
        let wild = Tuning {
            preset: 9,
            style: u32::MAX,
            intensity: 7.5,
            local_structure: -3.0,
            local_tone: 2.5,
            skin_structure: -4.0,
            auto_mask: false,
        };
        assert_eq!(
            wild.clamped(),
            Tuning {
                preset: 2,
                style: 2,
                intensity: 2.0,
                local_structure: 0.0,
                local_tone: 2.0,
                skin_structure: -1.0,
                auto_mask: false,
            }
        );
        let within = Tuning {
            preset: 1,
            style: 2,
            intensity: 0.35,
            local_structure: 1.75,
            local_tone: 0.5,
            skin_structure: 0.0,
            auto_mask: false,
        };
        assert_eq!(within.clamped(), within);
        let ends = Tuning {
            preset: 2,
            style: 0,
            intensity: 0.0,
            local_structure: 2.0,
            local_tone: 2.0,
            skin_structure: 2.0,
            auto_mask: true,
        };
        assert_eq!(ends.clamped(), ends);
        assert_eq!(
            Tuning {
                intensity: -0.25,
                skin_structure: 2.5,
                ..within
            }
            .clamped(),
            Tuning {
                intensity: 0.0,
                skin_structure: 2.0,
                ..within
            }
        );
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let broken = Tuning {
                intensity: bad,
                local_structure: bad,
                local_tone: bad,
                skin_structure: bad,
                ..within
            };
            assert_eq!(
                broken.clamped(),
                Tuning {
                    intensity: 1.0,
                    local_structure: 1.0,
                    local_tone: 0.0,
                    skin_structure: -1.0,
                    ..within
                },
                "{bad}"
            );
        }
    }

    #[test]
    fn the_tuning_asked_is_the_tuning_read_held_to_its_ranges() {
        assert_eq!(tuning(), Tuning::DEFAULT);
        let asked = Tuning {
            preset: 2,
            style: 1,
            intensity: 0.5,
            local_structure: 3.0,
            local_tone: 0.25,
            skin_structure: f32::NAN,
            auto_mask: false,
        };
        set_tuning(asked);
        assert_eq!(
            tuning(),
            Tuning {
                local_structure: 2.0,
                skin_structure: -1.0,
                ..asked
            }
        );
        set_tuning(Tuning::DEFAULT);
        assert_eq!(tuning(), Tuning::DEFAULT);
    }

    #[test]
    fn feature_rejection_keeps_the_code_and_guidance_in_one_status_row() {
        let message = failure_status(&feature_creation_error(0xbad00001));
        assert_eq!(
            message,
            "NR 0xbad00001. Check the driver and nvngx_dlssnr.dll. Restart to retry."
        );
        assert!(message.chars().count() <= 74);
        assert!(failure_status(&"x".repeat(56)).contains("local log"));
        let refused = format!("NGX refused {GIVE_UP_AFTER} evaluations in a row (last {:#x})", 0xbad0_0001_u32);
        let not_run = format!("{GIVE_UP_AFTER} lists in a row did not run");
        for why in [
            "Insufficient local GPU memory for Neural Rendering",
            "the list that makes the feature did not run",
            "no fence could be made",
            refused.as_str(),
            not_run.as_str(),
        ] {
            assert!(failure_status(why).starts_with(why), "{why}");
        }
    }

    #[test]
    fn the_status_names_the_model_resolution() {
        assert_eq!(scale_name(1.0), "100% resolution");
        assert_eq!(scale_name(0.75), "75% resolution");
        assert_eq!(scale_name(0.5), "50% resolution");
        assert_eq!(scale_name(0.25), "25% resolution");
    }

    #[test]
    fn the_status_and_the_report_follow_the_latest_present() {
        let off = Now {
            asked: false,
            given_up: None,
            upscaling: true,
            applied: 0.0,
            requested: 0.75,
            unread: false,
            no_room: false,
            paused: false,
        };
        assert_eq!(status_of(&off), "");
        assert_eq!(
            report_of(&off, None),
            Report {
                asked: false,
                active: false,
                scale: 0.75,
                reason: None,
                runtime: None,
            }
        );
        let ended = Now {
            given_up: Some("Update the NVIDIA driver to 610.88 or newer"),
            ..off
        };
        assert_eq!(status_of(&ended), "");
        assert_eq!(report_of(&ended, Some(false)).reason, None);
        assert_eq!(report_of(&ended, Some(false)).runtime, Some(false));

        let waiting = Now { asked: true, ..off };
        assert_eq!(status_of(&waiting), NO_GUIDES);
        assert_eq!(
            report_of(&waiting, Some(true)),
            Report {
                asked: true,
                active: false,
                scale: 0.75,
                reason: Some(NO_GUIDES.to_owned()),
                runtime: Some(true),
            }
        );
        let unread = Now {
            unread: true,
            ..waiting
        };
        assert_eq!(status_of(&unread), NO_GUIDES);
        assert_eq!(report_of(&unread, Some(true)).reason.as_deref(), Some(NOT_READ));

        let no_upscaler = Now {
            upscaling: false,
            applied: 0.5,
            ..waiting
        };
        assert_eq!(status_of(&no_upscaler), NO_UPSCALER);
        let report = report_of(&no_upscaler, None);
        assert!(!report.active);
        assert_eq!(report.reason.as_deref(), Some(NO_UPSCALER));
        assert_eq!(report.scale, 0.75);

        let active = Now {
            applied: 0.75,
            ..waiting
        };
        assert_eq!(status_of(&active), "Active at 75% resolution.");
        assert_eq!(
            report_of(&active, Some(true)),
            Report {
                asked: true,
                active: true,
                scale: 0.75,
                reason: None,
                runtime: Some(true),
            }
        );
        let settling = Now {
            applied: 1.0,
            requested: 0.5,
            ..waiting
        };
        assert_eq!(
            status_of(&settling),
            "Active at 100% resolution. Pending 50% resolution."
        );
        let report = report_of(&settling, Some(true));
        assert!(report.active);
        assert_eq!(report.scale, 1.0, "the scale in use, not the one waited for");
        assert_eq!(report_of(&Now { unread: true, ..active }, Some(true)).reason, None);

        let short = Now {
            given_up: Some("Update the NVIDIA driver to 610.88 or newer"),
            applied: 0.75,
            ..waiting
        };
        assert_eq!(
            status_of(&short),
            "Update the NVIDIA driver to 610.88 or newer. Restart to retry."
        );
        assert_eq!(
            report_of(&short, Some(false)),
            Report {
                asked: true,
                active: false,
                scale: 0.75,
                reason: Some("Update the NVIDIA driver to 610.88 or newer. Restart to retry.".to_owned()),
                runtime: Some(false),
            }
        );
        let long = "its pipeline was not made (the device said a great many words about why it could not)";
        let long = Now {
            given_up: Some(long),
            ..waiting
        };
        assert_eq!(
            status_of(&long),
            "Unavailable. See local log for details. Restart to retry."
        );
        let reason = report_of(&long, Some(true)).reason.unwrap();
        assert!(reason.starts_with("its pipeline was not made (the device said"));
        assert!(reason.ends_with(". Restart to retry."));
        let paused = Now { paused: true, ..waiting };
        assert_eq!(status_of(&paused), PAUSED_TEXT);
        assert_eq!(standing_of(&paused), Standing::Paused);
        assert_eq!(report_of(&paused, Some(true)).reason.as_deref(), Some(PAUSED_TEXT));
        for row in [NO_UPSCALER, NO_GUIDES, NO_ROOM_TEXT, PAUSED_TEXT] {
            assert!(row.chars().count() <= 74, "{row}");
        }
    }

    #[test]
    fn the_passes_compile() {
        let code = crate::host::compile(
            SHADER,
            windows::core::s!("main"),
            windows::core::s!("cs_5_1"),
        )
        .unwrap_or_else(|e| panic!("neural rendering's shader failed to compile: {e}"));
        assert!(code.len() > 64, "bytecode unexpectedly tiny");
    }

    #[test]
    fn guide_regions_stay_inside_their_textures() {
        assert_eq!(guide_region([1280, 720], [2560, 1440]), [1280, 720]);
        assert_eq!(
            guide_region([0, 0], [2560, 1440]),
            [2560, 1440],
            "a frame that did not say uses the whole"
        );
        assert_eq!(guide_region([4000, 720], [2560, 1440]), [2560, 720]);
    }

    #[test]
    fn a_motion_vector_scale_of_none_is_one() {
        assert_eq!(scale_or_one(0.0), 1.0);
        assert_eq!(scale_or_one(-0.5), -0.5);
        assert_eq!(scale_or_one(1920.0), 1920.0);
    }

    #[test]
    fn disabled_by_default_and_reset_does_not_request_guides() {
        assert!(!asked());
        assert_eq!(scale(), 1.0);
        assert_eq!(epoch(), 0);
        ask(Some(false));
        assert!(!asked());
        ask(Some(true));
        assert!(asked());
        assert_eq!(epoch(), 0, "no probe has passed");
        EPOCH.store(PENDING + 1, Relaxed);
        ACTIVE_SCALE.store(0.75_f32.to_bits(), Relaxed);
        ask(Some(true));
        assert_eq!(epoch(), PENDING + 1, "asking again keeps the activation");
        suspend();
        assert!(asked(), "disabling the upscaler preserves the preference");
        assert_eq!(epoch(), 0, "stale guides cannot be reused");
        assert_eq!(ACTIVE_SCALE.load(Relaxed), 0);
        ask(None);
        assert!(!asked());
        assert_eq!(epoch(), 0);
        ask_scale(Some(0.7));
        assert_eq!(scale(), 0.75);
        ask_scale(Some(f64::NAN));
        assert_eq!(scale(), 1.0, "what is no number is the whole picture");
        ask_scale(Some(0.5));
        assert_eq!(scale(), 0.5);
        ask_scale(None);
        assert_eq!(scale(), 1.0);
    }
}
