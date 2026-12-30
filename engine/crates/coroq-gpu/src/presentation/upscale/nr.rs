// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective port of Candy v1.5.1 wiring for IndicaFX and frame-generation
// detail (source stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy is the upstream
// project; existing Coroq attribution and Indica changes are retained.

mod auto;
mod beside;
pub mod candy;
mod blacks;
mod chain;
mod choices;
mod lights;
mod maker;
mod middle;
#[cfg(test)]
pub(crate) mod on_card;
mod pace;
mod passes;
mod pressure;
mod quiet;
mod room;
mod runtime;
mod timing;
pub(super) mod unlock;

pub use choices::{Choices, Mode, Tuning};

use std::any::Any;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::core::Interface;

use crate::host::frame_time::Origin;
use crate::host::middle::Around;
use crate::host::own_queue::Mark;
use crate::host::{Host, transition};
use crate::memory::card_budget::features::{self, Feature as CardFeature};
use crate::presentation::framegen::dlssfg::NrInputs;
use crate::presentation::upscale::dlss::{self, Map, succeeded};
use crate::presentation::upscale::ngx_lock;
use crate::textures::resource::HostTexture;
use beside::Side;
pub(crate) use beside::answer_read_by;
#[cfg(test)]
pub(crate) use beside::serves;
pub(crate) use middle::{follows_the_middle, present_middle};
use maker::{Order, Part, Piece};
use room::{Lack, Short};
#[cfg(test)]
pub(crate) use runtime::offered_for_test;
use unlock::Way;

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
    dlss::on()
}

const PROXY_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const OUTPUT_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

const PROXY_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

const MAX_RATIO: f32 = 2.0;

const GIVE_UP_AFTER: u32 = 8;

const PENDING: u64 = 1;
static CHOICES: Mutex<Choices> = Mutex::new(Choices::DEFAULT);
static EPOCH: AtomicU64 = AtomicU64::new(0);
static NEEDS_CLEANUP: AtomicBool = AtomicBool::new(false);
static GIVEN_UP: OnceLock<String> = OnceLock::new();
static ACTIVE_SCALE: AtomicU32 = AtomicU32::new(0);
static ACTIVE_PASSES: AtomicU32 = AtomicU32::new(0);
static UNREAD: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicU64 = AtomicU64::new(0);
static EVALUATED: AtomicU64 = AtomicU64::new(0);
static NO_INPUTS: AtomicU64 = AtomicU64::new(0);
static NOT_THIS_PICTURE: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);
static FEATURES: AtomicU64 = AtomicU64::new(0);
static NO_ROOM: AtomicBool = AtomicBool::new(false);
static MISSING_MB: AtomicU64 = AtomicU64::new(0);
static SHORT: AtomicU64 = AtomicU64::new(0);
static PAUSED: Mutex<Option<Short>> = Mutex::new(None);
static CLOSED: AtomicBool = AtomicBool::new(false);

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn ask(on: bool) {
    if on {
        let _ = EPOCH.compare_exchange(0, PENDING, Relaxed, Relaxed);
    } else {
        EPOCH.store(0, Relaxed);
        ACTIVE_SCALE.store(0, Relaxed);
        UNREAD.store(false, Relaxed);
        NO_ROOM.store(false, Relaxed);
        *held(&PAUSED) = None;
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

fn take(choices: Choices) -> bool {
    let before = std::mem::replace(&mut *held(&CHOICES), choices);
    ask(choices.mode != Mode::Off);
    before != choices
}

fn start() {
    static START: Once = Once::new();
    START.call_once(|| {
        let choices = Choices::read(|name| std::env::var(name).ok());
        take(choices);
        if choices.mode == Mode::Off {
            tracing::info!(
                target: "coroq_gpu::host",
                "DLSS 5 neural rendering (experimental): off (COROQ_DLSS_NR=1 asks for it, auto also lets it lower its \
                 working size when the card falls short)"
            );
            return;
        }
        tracing::info!(
            mode = choices.mode.word(),
            scale = choices.scale,
            passes = choices.passes,
            strength = choices.strength,
            tuning = ?choices.tuning,
            feature = feature_id(),
            "DLSS 5 neural rendering (experimental): asked (COROQ_DLSS_NR); NVIDIA's signed model on an RTX 50, unlocked in \
             memory on an RTX 40, run on the finished picture before frame generation, with the upscaler's depth and motion vectors"
        );
    });
}

pub fn choose(choices: Choices) {
    start();
    if take(choices) {
        tracing::info!(
            mode = choices.mode.word(),
            scale = choices.scale,
            passes = choices.passes,
            strength = choices.strength,
            tuning = ?choices.tuning,
            "DLSS 5 neural rendering: chosen in the settings"
        );
    }
}

pub fn choices() -> Choices {
    start();
    *held(&CHOICES)
}

pub(crate) fn in_use() -> (f32, u32) {
    let choices = choices();
    match f32::from_bits(ACTIVE_SCALE.load(Relaxed)) {
        0.0 => (choices.scale, choices.passes),
        scale => (scale, ACTIVE_PASSES.load(Relaxed)),
    }
}

pub(crate) fn passes_at_the_start() -> u32 {
    passes::most_on_card(crate::memory::ballast::effective_size(), choices().passes)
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

pub fn wanted() -> bool {
    start();
    asked()
}

pub(crate) fn on() -> bool {
    wanted() && GIVEN_UP.get().is_none()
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

fn model_dir() -> Option<PathBuf> {
    let explicit = explicit_dir(std::env::var_os("COROQ_DLSS_NR_PATH"), std::env::var_os("COROQ_DLSS_NR_DIR"));
    let dlss_path = std::env::var("COROQ_DLSS_PATH").ok().map(PathBuf::from);
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    find_dll_dir(explicit.as_deref(), dlss_path.as_deref(), exe_dir.as_deref(), &[BUILD])
}

pub(crate) fn ngx_dir(model: Option<&str>) -> Option<&'static PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let asked = wanted();
        let way = unlock::way();
        let found = model_dir();
        match way {
            Way::Native => {}
            Way::Closed => {
                if asked {
                    give_up(unlock::closed_reason().to_owned());
                }
                return None;
            }
            _ if on() => {}
            _ => {
                if found.is_some() {
                    unlock::left_for_the_next_start();
                }
                return None;
            }
        }
        let found = found?;
        if !asked && model.is_some_and(|model| found == Path::new(model)) {
            return None;
        }
        match runtime::verify_copy(&found) {
            Ok(Some(_unchanged)) => {
                tracing::info!(dir = %found.display(), "DLSS 5 neural rendering: model folder (signed by NVIDIA Corporation)");
                if way != Way::Native {
                    unlock::prepare(&found.join(DLL_NAME));
                }
                Some(found)
            }
            Ok(None) => None,
            Err(why) => {
                tracing::warn!(dir = %found.display(), "DLSS 5 neural rendering: {why}");
                if asked {
                    give_up(why.to_owned());
                }
                None
            }
        }
    })
    .as_ref()
}

const ANOTHER_CONTEXT_WITHIN: Duration = Duration::from_secs(2);

pub(crate) fn context_gone(another_comes: bool) {
    if let Some(s) = held(&STATE).as_mut() {
        s.context_gone(another_comes, Instant::now());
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

fn session_reason(reason: &str, e: io::Error) -> String {
    let detail = e.raw_os_error().map_or_else(|| e.to_string(), |code| format!("error {code}"));
    format!("{reason} ({detail})")
}

fn session_error(reason: &str, e: io::Error) {
    give_up(session_reason(reason, e));
}

pub fn begin_run(marker: PathBuf, build: &'static str) {
    let enabled = wanted();
    match Run::acquire(marker, build) {
        Ok(mut run) => {
            match run.start() {
                Ok(true) => {}
                Ok(false) if enabled => give_up("the previous run ended while it was live".into()),
                Ok(false) => {
                    run.admitted = true;
                    tracing::info!("DLSS 5 neural rendering: the previous run ended while it was live; it is off in this one");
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

fn arm_session() -> Result<(), String> {
    let mut run = held(RUN.get().ok_or("its session lock is not owned")?);
    if run.armed {
        return Ok(());
    }
    run.arm("signed NGX feature").map_err(|e| session_reason("its session marker could not be written", e))
}

fn disarm_session() {
    if let Some(run) = RUN.get()
        && let Err(e) = held(run).disarm()
    {
        session_error("its session marker could not be removed", e);
    }
}

fn texture_bytes([size, work]: [[u32; 2]; 2]) -> u64 {
    passes::surface_bytes(size).saturating_add(passes::surface_bytes(work).saturating_mul(2))
}

fn fits_budget(memory: Option<crate::memory::card_budget::Figures>, sizes: [[u32; 2]; 2]) -> bool {
    memory.is_some_and(|f| f.budget.saturating_sub(f.used) >= texture_bytes(sizes))
}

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

fn short_text(short: Short, missing_mb: u64) -> String {
    match (short, missing_mb) {
        (Short::Card, _) => "Paused while the card is short of memory.".to_owned(),
        (Short::Others, _) => "Paused while other programs fill the card's memory.".to_owned(),
        (Short::Slowed, _) => "Paused: the card is slowed down, by another program or on battery.".to_owned(),
        (Short::Windows, 0) => "Paused while Windows is short of memory.".to_owned(),
        (Short::Windows, mb) => format!("Waiting: Windows is short of memory ({mb} MB more needed)."),
    }
}

#[derive(Clone, Copy)]
struct Now<'a> {
    asked: bool,
    given_up: Option<&'a str>,
    upscaling: bool,
    applied: f32,
    requested: f32,
    passes: u32,
    automatic: bool,
    unread: bool,
    short: Option<Short>,
    missing_mb: u64,
}

fn latest<R>(read: impl FnOnce(&Now) -> R) -> R {
    let choices = choices();
    read(&Now {
        asked: asked(),
        given_up: GIVEN_UP.get().map(String::as_str),
        upscaling: upscaling(),
        applied: f32::from_bits(ACTIVE_SCALE.load(Relaxed)),
        requested: choices.scale,
        passes: ACTIVE_PASSES.load(Relaxed),
        automatic: choices.mode == Mode::Auto,
        unread: UNREAD.load(Relaxed),
        short: held(&PAUSED).or(NO_ROOM.load(Relaxed).then_some(Short::Windows)),
        missing_mb: MISSING_MB.load(Relaxed),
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
        return now.short.map_or_else(|| NO_GUIDES.into(), |short| short_text(short, now.missing_mb));
    }
    let passes = if now.passes > 1 { format!(", {} passes", now.passes) } else { String::new() };
    let mut text = format!("Active at {}{passes}.", scale_name(now.applied));
    if now.requested != now.applied {
        text.push_str(&if now.automatic {
            format!(" Lowered from {:.0}%.", now.requested * 100.0)
        } else {
            format!(" Pending {}.", scale_name(now.requested))
        });
    }
    text
}

pub fn status() -> String {
    latest(status_of)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Off,
    Active,
    Ended,
    NoUpscaler,
    Paused,
    Shared,
    Slowed,
    NoRoom,
    NotRead,
    NoGuides,
    Preparing,
    NextStart,
    NoRuntime,
    Unsigned,
    OtherFile,
    OldDriver,
    NotForDriver,
}

impl Standing {
    pub fn word(self) -> &'static str {
        match self {
            Standing::Off => "off",
            Standing::Active => "active",
            Standing::Ended => "ended",
            Standing::NoUpscaler => "no_upscaler",
            Standing::Paused => "paused",
            Standing::Shared => "shared",
            Standing::Slowed => "slowed",
            Standing::NoRoom => "no_room",
            Standing::NotRead => "not_read",
            Standing::NoGuides => "no_guides",
            Standing::Preparing => "preparing",
            Standing::NextStart => "next_start",
            Standing::NoRuntime => "no_runtime",
            Standing::Unsigned => "unsigned",
            Standing::OtherFile => "other_file",
            Standing::OldDriver => "old_driver",
            Standing::NotForDriver => "not_for_driver",
        }
    }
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
    } else {
        match now.short {
            Some(Short::Card) => Standing::Paused,
            Some(Short::Others) => Standing::Shared,
            Some(Short::Slowed) => Standing::Slowed,
            Some(Short::Windows) => Standing::NoRoom,
            None if now.unread => Standing::NotRead,
            None => Standing::NoGuides,
        }
    }
}

pub fn standing() -> Standing {
    unlock::standing(latest(standing_of), GIVEN_UP.get().map(String::as_str))
}

pub fn unofficial() -> Option<bool> {
    unlock::unofficial()
}

pub fn at_the_next_start() -> bool {
    unlock::at_the_next_start()
}

pub fn open_to_rtx40() -> bool {
    unlock::open_to_rtx40()
}

pub fn unlock_report() -> String {
    unlock::report_line()
}

fn scale_name(scale: f32) -> String {
    format!("{:.0}% resolution", scale.min(1.0) * 100.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub asked: bool,
    pub automatic: bool,
    pub active: bool,
    pub scale: f32,
    pub passes: u32,
    pub gpu_ms: Option<f32>,
    pub reason: Option<String>,
    pub missing_mb: Option<u64>,
    pub runtime: Option<bool>,
}

fn report_of(now: &Now, runtime: Option<bool>, gpu_ms: Option<f32>) -> Report {
    let reason = if !now.asked {
        None
    } else if let Some(why) = now.given_up {
        Some(format!("{why}. Restart to retry."))
    } else if !now.upscaling {
        Some(NO_UPSCALER.to_owned())
    } else if now.applied != 0.0 {
        None
    } else if let Some(short) = now.short {
        Some(short_text(short, now.missing_mb))
    } else if now.unread {
        Some(NOT_READ.to_owned())
    } else {
        Some(NO_GUIDES.to_owned())
    };
    let active = now.asked && reason.is_none();
    Report {
        asked: now.asked,
        automatic: now.automatic,
        active,
        scale: if active { now.applied } else { now.requested },
        passes: if active { now.passes } else { 0 },
        gpu_ms: gpu_ms.filter(|_| active),
        reason,
        missing_mb: Some(now.missing_mb).filter(|&mb| mb != 0 && standing_of(now) == Standing::NoRoom),
        runtime,
    }
}

pub fn report() -> Report {
    let on_graphics = crate::host::frame_time::recent::mean().map(|ms| ms.neural).filter(|&ms| ms > 0.0);
    let gpu_ms = on_graphics.or_else(beside::card_ms);
    latest(|now| report_of(now, runtime::checked(), gpu_ms))
}

fn suspend() {
    let _ = EPOCH.fetch_update(Relaxed, Relaxed, |current| {
        (current > PENDING).then_some(PENDING)
    });
    ACTIVE_SCALE.store(0, Relaxed);
    UNREAD.store(false, Relaxed);
    NO_ROOM.store(false, Relaxed);
    *held(&PAUSED) = None;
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

fn slow_model(away: pace::Away, now: Short) -> Short {
    let missing = crate::memory::resident::missing_now();
    let short = Short::of_a_slow_model(missing, now);
    let why = match (short, missing) {
        (Short::Slowed, _) => "its memory is on the card, which another program or a low clock slows down".to_owned(),
        (_, Some(bytes)) => format!("Windows has moved {} MB of the process's memory off the card", bytes >> 20),
        (_, None) => "Windows has likely moved its memory off the card".to_owned(),
    };
    tracing::info!(
        "DLSS 5 neural rendering: {:.0} ms of the card for a frame instead of {:.0}: {why}",
        away.took_ms,
        away.usual_ms
    );
    short
}

fn room_for_both(wanted: room::Wanted) -> bool {
    room::to_make(wanted, None).is_ok()
        && passes::fits_beside(crate::memory::card_budget::figures_now(), wanted.work, wanted.passes)
}

fn tight() -> bool {
    use crate::memory::card_budget::{figures, pressure as card};
    card::level() != card::CALM
        || !figures().is_some_and(|f| f.used <= f.optional_target())
        || crate::memory::commit::margin::kept_give_way()
}

fn room_ahead(wanted: room::Wanted) -> bool {
    use crate::memory::card_budget::{figures_now, held_for_windows};
    let takes = passes::set_bytes(wanted.work, wanted.passes);
    figures_now().is_some_and(|f| f.used.saturating_add(takes) <= f.optional_target())
        && !held_for_windows()
        && room::to_make(wanted, None).is_ok()
}

fn keeps(automatic: &Option<auto::Automatic>, kept: &Made, asked: &Made) -> bool {
    kept.differs_in_size_only(asked) && automatic.as_ref().is_some_and(|automatic| automatic.serves(kept.scale))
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
    fresh: bool,
    memory: features::Held,
}

#[derive(Clone)]
struct Textures {
    proxy: ID3D12Resource,
    model: ID3D12Resource,
    ping: Option<ID3D12Resource>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Made {
    size: [u32; 2],
    work: [u32; 2],
    scale: f32,
    preset: u32,
    structure: f32,
    side: Side,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Ask {
    scale: f32,
    passes: u32,
    preset: u32,
    structure: f32,
}

impl Ask {
    fn of(choices: &Choices) -> Ask {
        Ask {
            scale: choices.scale,
            passes: choices.passes,
            preset: choices.tuning.preset,
            structure: choices.tuning.local_structure,
        }
    }
}

impl Made {
    fn wanted(&self, passes: u32) -> room::Wanted {
        room::Wanted { work: self.work, model: [self.preset, self.structure.to_bits()], passes }
    }

    fn tuning(&self, chosen: &Tuning) -> Tuning {
        Tuning { preset: self.preset, local_structure: self.structure, ..*chosen }
    }

    fn differs_in_size_only(&self, other: &Made) -> bool {
        Made { work: other.work, scale: other.scale, ..*self } == *other
    }
}

struct Lacking {
    made: Made,
    have: u32,
    ping: bool,
}

struct Set {
    made: Made,
    used: bool,
    textures: Textures,
    features: Vec<Feature>,
    memory: features::Held,
}

impl Set {
    fn new(host: &Host, made: Made) -> Result<Set, String> {
        let uav = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        let textures = Textures {
            proxy: texture(host, made.work, PROXY_FORMAT, uav, PROXY_REST)?,
            model: texture(host, made.work, PROXY_FORMAT, uav, OUTPUT_REST)?,
            ping: None,
        };
        let memory = features::Held::new(CardFeature::Neural, passes::surface_bytes(made.work).saturating_mul(2));
        Ok(Set { made, used: false, textures, features: Vec::new(), memory })
    }

    fn leaves_no_room(&mut self) {
        self.memory.is_spare();
        self.features.iter_mut().for_each(|feature| feature.memory.is_spare());
    }

    fn passes(&self) -> u32 {
        self.features.len() as u32
    }

    fn lacks(&self, passes: u32) -> Option<Lacking> {
        let (made, have) = (self.made, self.passes());
        (have < passes).then(|| Lacking { made, have, ping: self.textures.ping.is_none() })
    }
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
    reads: u32,
    writes: u32,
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
    strength: f32,
    lights: f32,
    blacks: f32,
}

const CONSTANT_WORDS: u32 = (size_of::<Constants>() / 4) as u32;
const _: () = assert!(CONSTANT_WORDS == 13);

const VIEWS_PER_FRAME: u32 = 8;
const VIEW_RING: u32 = 16;

impl Pass {
    fn new(device: &ID3D12Device) -> Result<Pass, String> {
        Pass::of(device, SHADER, 3, CONSTANT_WORDS, VIEWS_PER_FRAME)
    }

    fn of(device: &ID3D12Device, shader: &str, reads: u32, words: u32, views_per_frame: u32) -> Result<Pass, String> {
        Self::with_outputs(device, shader, reads, words, views_per_frame, 1)
    }

    fn with_outputs(device: &ID3D12Device, shader: &str, reads: u32, words: u32, views_per_frame: u32, writes: u32) -> Result<Pass, String> {
        assert!(reads + writes <= views_per_frame);
        let ranges = [
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                NumDescriptors: reads,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 0,
            },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: writes,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: reads,
            },
        ];
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS {
                        ShaderRegister: 0,
                        RegisterSpace: 0,
                        Num32BitValues: words,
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
            shader,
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
                    NumDescriptors: views_per_frame * VIEW_RING,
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
                reads,
                writes,
                root,
                pipeline,
                views,
            })
        }
    }

    unsafe fn dispatch<C: Copy, const N: usize>(
        &self,
        list: &ID3D12GraphicsCommandList,
        slot: u32,
        read: [Option<(&ID3D12Resource, DXGI_FORMAT)>; N],
        target: (&ID3D12Resource, DXGI_FORMAT),
        constants: &C,
        groups_of: [u32; 2],
    ) {
        unsafe { self.dispatch_to(list, slot, read, &[target], constants, groups_of) }
    }

    unsafe fn dispatch_to<C: Copy, const N: usize>(
        &self,
        list: &ID3D12GraphicsCommandList,
        slot: u32,
        read: [Option<(&ID3D12Resource, DXGI_FORMAT)>; N],
        targets: &[(&ID3D12Resource, DXGI_FORMAT)],
        constants: &C,
        groups_of: [u32; 2],
    ) {
        assert_eq!(N, self.reads as usize);
        assert_eq!(targets.len(), self.writes as usize);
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
            for (index, target) in targets.iter().enumerate() {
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
                    cpu(self.reads + index as u32),
                );
            }
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pipeline);
            list.SetComputeRoot32BitConstants(0, (size_of::<C>() / 4) as u32, (&raw const *constants).cast(), 0);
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

struct Resolved {
    size: [u32; 2],
    store: DXGI_FORMAT,
    texture: Arc<HostTexture>,
    _memory: features::Held,
}

#[derive(Clone, Copy)]
struct Gone {
    scale: f32,
    bytes: u64,
}

struct Making {
    order: Order,
    worker: maker::Making,
    wanted: bool,
    kept: bool,
    ahead: bool,
}

struct State {
    fence: ID3D12Fence,
    sent: u64,
    lists: Vec<OwnList>,
    beside: beside::Own,
    pass: Option<Pass>,
    picture: Option<Picture>,
    resolved: Option<Resolved>,
    live: Option<Set>,
    next: Option<Set>,
    kept: Vec<Set>,
    refused: Option<Made>,
    gone: Option<Gone>,
    making: Option<Making>,
    wait: Option<room::Wait>,
    budget: passes::Budget,
    automatic: Option<auto::Automatic>,
    retiring: Vec<(u64, Box<dyn Any + Send>)>,
    last_serial: u64,
    middle: middle::Middle,
    epoch: u64,
    settled: Settled<Ask>,
    quiet: quiet::Quiet,
    timer: Option<timing::Timer>,
    gap: bool,
    failures: u32,
    alone: Option<Instant>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Stay,
    Return,
    Begin,
    Wait,
    Grow,
    Show,
}

fn next_step(
    asked: Made,
    passes: u32,
    [live, refused]: [Option<Made>; 2],
    kept: bool,
    next: Option<(Made, u32)>,
    making: bool,
) -> Step {
    if live == Some(asked) || (live.is_some() && refused == Some(asked)) {
        return Step::Stay;
    }
    if kept {
        return Step::Return;
    }
    match next.filter(|(made, _)| *made == asked) {
        Some((_, have)) if have >= passes => Step::Show,
        _ if making => Step::Wait,
        Some(_) => Step::Grow,
        None => Step::Begin,
    }
}

impl State {
    fn new(host: &Host) -> Option<State> {
        let fence = unsafe {
            host.device
                .CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE)
        }
        .ok()?;
        Some(State::with(fence, timing::Timer::new(host)))
    }

    fn with(fence: ID3D12Fence, timer: Option<timing::Timer>) -> State {
        State {
            fence,
            sent: 0,
            lists: Vec::new(),
            beside: beside::Own::default(),
            pass: None,
            picture: None,
            resolved: None,
            live: None,
            next: None,
            kept: Vec::new(),
            refused: None,
            gone: None,
            making: None,
            wait: None,
            budget: passes::Budget::default(),
            automatic: None,
            retiring: Vec::new(),
            last_serial: 0,
            middle: middle::Middle::default(),
            epoch: epoch(),
            settled: Settled::new(Ask::of(&choices())),
            quiet: quiet::Quiet::default(),
            timer,
            gap: true,
            failures: 0,
            alone: None,
        }
    }

    fn context_gone(&mut self, another_comes: bool, now: Instant) {
        if another_comes {
            (self.gap, self.alone) = (true, Some(now));
        } else {
            self.retire_all();
        }
    }

    fn no_context_came(&mut self, context: bool, now: Instant) {
        let since = if context { None } else { self.alone };
        self.alone = since.filter(|&since| now.duration_since(since) < ANOTHER_CONTEXT_WITHIN);
        if since.is_some() && self.alone.is_none() {
            self.retire_all();
        }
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

    fn read(&mut self, host: &Host, shown: &HostTexture, size: [u32; 2], format: DXGI_FORMAT) -> Option<Picture> {
        let desc = unsafe { shown.texture.GetDesc() };
        let (space, _) = crate::presentation::hdr::frame();
        let kind = scene_hdr10(space)
            .and_then(|hdr| picture(desc.Format, hdr))
            .filter(|p| valid_surface(&desc, size, format, *p))
            .filter(|p| {
                self.picture == Some(*p)
                    || (usable(&host.device, p.view, false, false)
                        && usable(&host.device, p.store, true, false)
                        && usable(&host.device, PROXY_FORMAT, true, true))
            })?;
        if self.picture.replace(kind) != Some(kind) {
            self.gap = true;
        }
        Some(kind)
    }

    fn retire(&mut self, thing: Box<dyn Any + Send>) {
        self.retiring.push((self.sent, thing));
    }

    fn let_go(&mut self, set: Option<Set>) {
        if let Some(mut set) = set {
            if self.live.is_some() {
                set.leaves_no_room();
            }
            self.retire(Box::new(set));
        }
    }

    fn retire_all(&mut self) {
        let next = self.next.take();
        self.let_go(next);
        self.let_kept_go();
        let live = self.live.take();
        self.let_go(live);
        if let Some(resolved) = self.resolved.take() {
            self.retire(Box::new(resolved));
        }
        self.leave_taken();
        (self.refused, self.gone) = (None, None);
        self.gap = true;
        self.abandon();
        if !self.holds_a_model() {
            disarm_session();
        }
    }

    fn holds_a_model(&self) -> bool {
        self.live.is_some() || self.next.is_some() || !self.kept.is_empty() || self.making.is_some()
    }

    fn abandon(&mut self) {
        if let Some(making) = &mut self.making {
            making.wanted = false;
        }
    }

    fn is_wanted(&self) -> bool {
        self.making.as_ref().is_some_and(|making| making.wanted)
    }

    fn asked(&mut self, host: &Host, size: [u32; 2], mode: Mode, ask: Ask) -> (Made, u32) {
        let (scale, side) = (self.scale(mode, ask.scale), beside::side(host, mode));
        let made = Made { size, work: work_size(size, scale), scale, preset: ask.preset, structure: ask.structure, side };
        (made, passes::most_on_card(crate::memory::ballast::effective_size(), ask.passes))
    }

    fn load_ahead(&mut self, now: Instant, made: Made, asked: u32, tuning: &Tuning) {
        let waits = self.wait.is_some() || held(&pressure::PRESSURE).waits_for(pressure::rules()).is_some();
        if tight() {
            if self.let_unused_go() {
                self.quiet.gave_way(now);
                tracing::info!(
                    "DLSS 5 neural rendering: what was loaded ahead gives its memory back, the card or Windows is \
                     getting short of it"
                );
            }
        } else if !waits && self.quiet.may_load(now) {
            let passes = self.budget.allowed(asked);
            let whole = self.live.as_ref().is_some_and(|live| live.made == made && live.passes() >= passes);
            if whole || room_ahead(made.wanted(passes)) {
                self.make(made, passes, asked, tuning);
            }
            if whole && self.making.is_none() {
                self.keep_another(made, tuning);
            }
        }
        if self.making.is_none() && !self.live.as_ref().is_some_and(|live| live.used) {
            disarm_session();
        }
    }

    fn keep_another(&mut self, made: Made, tuning: &Tuning) {
        let Some(automatic) = &self.automatic else { return };
        let there = |scale: f32| self.kept.iter().any(|kept| kept.made.scale == scale);
        let Some(scale) = automatic.others().into_iter().find(|&scale| !there(scale)) else { return };
        let other = Made { scale, work: work_size(made.size, scale), ..made };
        if room_ahead(other.wanted(1)) {
            self.start(other, tuning, Part::Set, true);
        }
    }

    fn let_unused_go(&mut self) -> bool {
        let unused = [self.live.take_if(|live| !live.used), self.next.take()];
        let any = self.let_kept_go() || self.is_wanted() || unused.iter().any(Option::is_some);
        for set in unused {
            self.let_go(set);
        }
        self.abandon();
        any
    }

    fn let_kept_go(&mut self) -> bool {
        let making = self.making.as_mut().filter(|making| making.wanted && making.kept);
        let any = making.is_some() || !self.kept.is_empty();
        if let Some(making) = making {
            making.wanted = false;
        }
        for mut set in std::mem::take(&mut self.kept) {
            set.leaves_no_room();
            self.let_go(Some(set));
        }
        any
    }

    fn scale(&mut self, mode: Mode, chosen: f32) -> f32 {
        if mode != Mode::Auto {
            self.automatic = None;
            return chosen;
        }
        self.automatic.get_or_insert_with(|| auto::Automatic::new(chosen)).scale(chosen)
    }

    fn follow(&mut self, size: [u32; 2], evaluated: bool) {
        let Some(mut automatic) = self.automatic.take() else { return };
        let live = self.live.as_ref().map(|live| (live.made, live.passes()));
        let running = live.map(|(made, _)| made.scale);
        let mut crowded = false;
        automatic.presented([u32::from(evaluated), self.middle.taken_since()], running, |scale| {
            let beside = || {
                live.is_some_and(|(made, passes)| {
                    room_for_both(Made { work: work_size(size, scale), scale, ..made }.wanted(passes))
                })
            };
            let kept: Vec<f32> = self.kept.iter().map(|kept| kept.made.scale).collect();
            let way = auto::way(scale, running, &kept, beside);
            crowded = way == auto::Way::KeptSizeFirst;
            way == auto::Way::Open
        });
        if crowded {
            self.let_kept_go();
        }
        self.automatic = Some(automatic);
    }

    fn short_of_memory(&mut self, made: &Made, asked: u32) -> bool {
        use crate::memory::card_budget::{figures, pressure as card};
        let sizes = [made.size, made.work];
        let finished = self.reap();
        let frame = crate::submission::frame::current();
        let (level, memory) = (card::level(), figures());
        if tight() && self.let_kept_go() {
            tracing::info!(
                "DLSS 5 neural rendering (automatic): the sizes kept beside the running one give their memory back, the \
                 card or Windows is getting short of it"
            );
        }
        let level = if self.budget.settling(frame, finished) { card::CALM } else { level };
        let running = self.live.is_some() || self.next.is_some() || self.gone.is_some() || self.is_wanted();
        let rules = pressure::rules();
        let mut watch = held(&pressure::PRESSURE);
        let shown = self.live.as_ref().filter(|live| live.used).map(|live| (live.made.work, live.passes()));
        let away = watch.timed(rules, shown, crate::host::frame_time::recent::last_neural());
        if !watch.blocked(rules, running, frame, level, memory, sizes) {
            *held(&PAUSED) = None;
            return false;
        }
        let now = away.map_or_else(Short::now, |away| slow_model(away, Short::now()));
        let beside = self.next.is_some() || self.is_wanted();
        if self.live.as_ref().is_some_and(|live| live.passes() > 1 || beside) {
            watch.relent();
            drop(watch);
            tracing::warn!("DLSS 5 neural rendering: down to one pass: {}", now.why());
            let next = self.next.take();
            self.let_go(next);
            self.abandon();
            self.keep_passes(1);
            self.budget.shed(asked, self.sent);
            return false;
        }
        let (waits, calm) = (watch.waits_for(rules).unwrap_or_default(), watch.calm());
        drop(watch);
        if running {
            tracing::warn!(
                calm_frames_asked = waits,
                "DLSS 5 neural rendering: paused, {}: its model is taken off, and loaded again once there is room",
                now.why()
            );
            self.retire_all();
            let mut wait = room::Wait::new(now);
            wait.tells(now, false);
            self.wait = Some(wait);
            self.stand(now, None);
            return true;
        }
        let given_back = self.retiring.is_empty() && self.making.is_none();
        let wanted = made.wanted(self.budget.allowed(asked));
        let lack = given_back.then(|| room::to_make(wanted, None).err()).flatten();
        let before = self.wait.as_ref().map(|wait| wait.short);
        self.wait_for(Short::waiting(now, lack, calm, before), lack);
        true
    }

    fn stand(&self, short: Short, lack: Option<Lack>) {
        *held(&PAUSED) = Some(short).filter(|&short| short != Short::Windows);
        MISSING_MB.store(lack.map_or(0, |lack| lack.missing_mb()), Relaxed);
        NO_ROOM.store(short == Short::Windows, Relaxed);
    }

    fn wait_for(&mut self, short: Short, lack: Option<Lack>) {
        self.stand(short, lack);
        if !self.wait.get_or_insert_with(|| room::Wait::new(short)).tells(short, lack.is_some()) {
            return;
        }
        let (what, meanwhile) = if self.live.is_some() {
            ("the model asked for waits", "the running one goes on")
        } else {
            ("its model is not loaded", "the frames are shown as they are until it is")
        };
        let figures = lack.map_or_else(String::new, |lack| {
            format!(": {}", lack.said(crate::pipeline::page_file_growth_mb()))
        });
        tracing::warn!("DLSS 5 neural rendering: {what}, {}{figures}; {meanwhile}", short.why());
    }

    fn keep_passes(&mut self, passes: u32) {
        let Some(live) = self.live.as_mut().filter(|live| live.passes() > passes) else { return };
        let extra = live.features.split_off(passes as usize);
        let ping = if passes == 1 { live.textures.ping.take() } else { None };
        self.retire(Box::new((extra, ping)));
        self.gap = true;
    }

    fn make(&mut self, made: Made, passes: u32, asked: u32, tuning: &Tuning) {
        if self.live.as_ref().is_some_and(|live| live.made.size != made.size) {
            self.retire_all();
        }
        let stale: Vec<Set> = self.kept.extract_if(.., |kept| !keeps(&self.automatic, &kept.made, &made)).collect();
        for set in stale {
            self.let_go(Some(set));
        }
        self.refused = self.refused.filter(|refused| *refused == made);
        if let Some(making) = self.making.as_mut().filter(|making| making.order.part == Part::Set) {
            let asked = making.order.made == made;
            making.kept &= !asked;
            making.wanted &= asked || (making.kept && keeps(&self.automatic, &making.order.made, &made));
        }
        let known = [self.live.as_ref().map(|live| live.made), self.refused];
        let kept = self.kept.iter().position(|kept| kept.made == made);
        let next = self.next.as_ref().map(|next| (next.made, next.passes()));
        match next_step(made, passes, known, kept.is_some(), next, self.making.is_some()) {
            Step::Stay => {
                self.wait = None;
                let next = self.next.take();
                self.let_go(next);
                self.keep_passes(passes);
                let lacking = self.live.as_ref().and_then(|live| live.lacks(passes));
                if let Some(lacking) = lacking.filter(|_| self.making.is_none()) {
                    self.grow(lacking, passes, asked, tuning);
                }
            }
            Step::Return => {
                if let Some(at) = kept {
                    let kept = self.kept.swap_remove(at);
                    self.show(kept);
                }
            }
            Step::Wait => {}
            Step::Show => {
                if let Some(next) = self.next.take() {
                    self.show(next);
                }
            }
            Step::Begin => {
                let next = self.next.take();
                self.let_go(next);
                self.begin(made, passes, tuning);
            }
            Step::Grow => {
                if let Some(lacking) = self.next.as_ref().and_then(|next| next.lacks(passes)) {
                    self.grow(lacking, passes, asked, tuning);
                }
            }
        }
    }

    fn begin(&mut self, made: Made, passes: u32, tuning: &Tuning) {
        if self.live.is_none() && !self.retiring.is_empty() {
            return;
        }
        let wanted = made.wanted(passes);
        if self.live.is_none() && self.gone.is_none() && crate::memory::card_budget::held_for_windows() {
            return self.wait_for(Short::Windows, room::to_make(wanted, None).err());
        }
        let takes = passes::set_bytes(made.work, passes);
        let room = room::to_make(wanted, self.gone.map(|gone| gone.bytes));
        let running = self
            .live
            .as_ref()
            .map(|live| Gone { scale: live.made.scale, bytes: passes::set_bytes(live.made.work, live.passes()) });
        let fits_beside = || passes::fits_beside(crate::memory::card_budget::figures_now(), made.work, passes);
        if running.is_some_and(|run| passes::running_goes_first(takes, run.bytes, room.is_ok(), fits_beside)) {
            tracing::info!(
                model = format_args!("{}x{}", made.work[0], made.work[1]),
                may_commit = room.is_ok(),
                "DLSS 5 neural rendering: no room for this size beside the running one, which goes first: the frames \
                 are shown as they are until the other is made"
            );
            let live = self.live.take();
            self.let_go(live);
            self.let_kept_go();
            (self.gone, self.gap) = (running, true);
            return;
        }
        let margin_mb = match room {
            Ok(margin_mb) => margin_mb,
            Err(lack) => return self.wait_for(Short::Windows, Some(lack)),
        };
        if let Some(wait) = self.wait.take() {
            tracing::info!(
                "DLSS 5 neural rendering: there is room, Windows can commit {margin_mb} MB more: its model is being \
                 loaded after a wait of {:.1} s",
                wait.since.elapsed().as_secs_f32()
            );
        }
        self.start(made, tuning, Part::Set, false);
    }

    fn grow(&mut self, Lacking { made, have, ping }: Lacking, passes: u32, asked: u32, tuning: &Tuning) {
        let memory = crate::memory::card_budget::figures_now();
        let affordable = passes::affordable(memory, made.work, have, passes, ping);
        if affordable < passes {
            tracing::warn!(asked, passes = affordable, "DLSS 5 neural rendering: fewer passes for want of card memory");
            self.budget.limit(asked, affordable);
        }
        if affordable > have {
            self.start(made, tuning, Part::Pass { nth: have + 1, asked, ping }, false);
        }
    }

    fn start(&mut self, made: Made, tuning: &Tuning, part: Part, kept: bool) {
        let order = Order { made, tuning: made.tuning(tuning), part, shader: self.pass.is_none() };
        let ahead = self.quiet.lasts();
        self.making = Some(Making { order, worker: maker::start(order), wanted: true, kept, ahead });
    }

    fn collect(&mut self) {
        let Some(ended) = self.making.take_if(|making| making.worker.ended()) else { return };
        let Making { order, worker, wanted, kept, ahead } = ended;
        let done = worker.take().unwrap_or_else(|| Err("its loading ended in an error".to_owned()));
        if !wanted {
            drop(done);
            if !self.holds_a_model() {
                disarm_session();
            }
            return;
        }
        match (done, order.part) {
            (Ok(done), _) => self.receive(order, done, kept),
            (Err(why), Part::Set) if kept => {
                tracing::info!(
                    model = format_args!("{}x{}", order.made.work[0], order.made.work[1]),
                    "DLSS 5 neural rendering (automatic): this size is not kept beside the running one: {why}"
                );
                self.quiet.gave_way(Instant::now());
            }
            (Err(why), Part::Set) => self.refuse(order.made, why, ahead),
            (Err(why), Part::Pass { nth, asked, .. }) if why != runtime::UPDATE => {
                tracing::warn!(passes = nth - 1, "DLSS 5 neural rendering: a further pass was not made: {why}");
                self.budget.limit(asked, nth - 1);
            }
            (Err(why), Part::Pass { .. }) => give_up(why),
        }
    }

    fn receive(&mut self, order: Order, done: maker::Done, kept: bool) {
        let maker::Done { shader, piece, took } = done;
        self.pass = shader.or(self.pass.take());
        FEATURES.fetch_add(1, Relaxed);
        let pass = match order.part {
            Part::Set => 1,
            Part::Pass { nth, .. } => nth,
        };
        match piece {
            Piece::Set(set) => {
                held(&pressure::PRESSURE).measured(order.made.work, took.model);
                room::loaded(order.made.wanted(1), took.committed);
                if kept {
                    self.kept.push(set);
                } else {
                    let before = self.next.replace(set);
                    self.let_go(before);
                }
            }
            Piece::Pass(feature, ping) => {
                let of = |set: &Option<Set>| set.as_ref().is_some_and(|set| set.made == order.made);
                let set = if of(&self.live) { &mut self.live } else { &mut self.next };
                match set.as_mut().filter(|set| set.made == order.made && set.passes() + 1 == pass) {
                    Some(set) => {
                        set.textures.ping = ping.or(set.textures.ping.take());
                        set.features.push(feature);
                    }
                    None => return self.retire(Box::new((feature, ping))),
                }
            }
        }
        tracing::info!(
            model = format_args!("{}x{}", order.made.work[0], order.made.work[1]),
            pass,
            model_mb = took.model >> 20,
            commit_mb = took.committed >> 20,
            made_ms = took.made.as_millis() as u64,
            card_ms = took.card.as_millis() as u64,
            others_waited_ms = ngx_lock::longest_wait().as_millis() as u64,
            ahead = self.quiet.lasts(),
            planned_mb = passes::feature_bytes(order.made.work) >> 20,
            "DLSS 5 neural rendering: a pass is made"
        );
    }

    fn refuse(&mut self, made: Made, why: String, ahead: bool) {
        let next = self.next.take();
        self.let_go(next);
        if why != runtime::UPDATE && beside::refused(made.side, &why) {
            return;
        }
        let running = self.live.as_ref().map(|live| live.made.scale);
        let Some(ran) = running.or(self.gone.take().map(|gone| gone.scale)).filter(|_| why != runtime::UPDATE) else {
            if ahead && why != runtime::UPDATE {
                tracing::warn!(
                    "DLSS 5 neural rendering: its model was not loaded ahead: {why}; the first picture of the world \
                     tries again"
                );
                return self.quiet.failed();
            }
            if why == runtime::UPDATE || !room::forget() {
                return give_up(why);
            }
            tracing::warn!(
                "DLSS 5 neural rendering: its model was not loaded again: {why}; one more try once Windows can commit {} MB",
                room::FIRST_MB
            );
            return self.retire_all();
        };
        tracing::warn!(
            model = format_args!("{}x{}", made.work[0], made.work[1]),
            "DLSS 5 neural rendering: the feature was not made {}: {why}",
            if running.is_some() { "beside the running one" } else { "after the one that ran; one more is tried" }
        );
        if let Some(automatic) = &mut self.automatic {
            automatic.refused(ran);
            self.refused = Some(made);
        } else {
            let live = self.live.take();
            self.let_go(live);
            self.gap = true;
        }
    }

    fn show(&mut self, mut set: Set) {
        for feature in &mut set.features {
            feature.fresh = true;
        }
        let (made, kind) = (set.made, self.picture);
        tracing::info!(
            picture = format_args!("{}x{} format {}", made.size[0], made.size[1], kind.map_or(0, |kind| kind.store.0)),
            model = format_args!("{}x{}", made.work[0], made.work[1]),
            passes = set.passes(),
            preset = made.preset,
            local_structure = made.structure,
            hdr10 = kind.is_some_and(|kind| kind.hdr),
            "DLSS 5 neural rendering: feature in use (experimental; evaluated on every new picture with its depth and \
             motion vectors)"
        );
        self.gone = None;
        let before = self.live.replace(set);
        if before.as_ref().is_some_and(|before| keeps(&self.automatic, &before.made, &made)) {
            self.kept.extend(before);
        } else {
            self.let_go(before);
        }
        self.gap = true;
    }

    fn resolved(&mut self, host: &Host, size: [u32; 2], store: DXGI_FORMAT) -> Result<Arc<HostTexture>, String> {
        if let Some(resolved) = self.resolved.as_ref().filter(|r| r.size == size && r.store == store) {
            return Ok(resolved.texture.clone());
        }
        let common = D3D12_RESOURCE_STATE_COMMON;
        let made = texture(host, size, store, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, common)?;
        let texture = Arc::new(HostTexture::own(made, common.0 as u32));
        let _memory = features::Held::new(CardFeature::Neural, passes::surface_bytes(size));
        if let Some(before) = self.resolved.replace(Resolved { size, store, texture: texture.clone(), _memory }) {
            self.retire(Box::new(before));
        }
        Ok(texture)
    }

    #[cfg(test)]
    fn run(&mut self, host: &Host, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> bool {
        self.run_as(host, Origin::Neural, record)
    }

    fn run_as(&mut self, host: &Host, origin: Origin, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> bool {
        self.graphics_after_compute(host);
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
        if let Err(error) = host.run_over_picture(origin, &own.list, &self.fence, self.sent + 1) {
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
    color: &'a ID3D12Resource,
    output: &'a ID3D12Resource,
    inputs: &'a NrInputs,
    size: [u32; 2],
    reset: bool,
}

fn set_evaluation(map: &Map, frame: &Frame, tuning: &Tuning) {
    let Frame {
        color,
        output,
        inputs,
        size,
        reset,
    } = frame;
    map.set_resource(c"DLSSNR.Color", color.as_raw());
    map.set_resource(c"DLSSNR.Depth", inputs.depth.as_raw());
    map.set_resource(c"DLSSNR.MVec", inputs.vectors.as_raw());
    map.set_resource(c"DLSSNR.Output", output.as_raw());
    map.set_u32(c"DLSSNR.Enabled", 1);
    map.set_u32(c"DLSSNR.Width", size[0]);
    map.set_u32(c"DLSSNR.Height", size[1]);
    map.set_u32(c"DLSSNR.DepthInverted", u32::from(inputs.depth_inverted));
    map.set_u32(c"DLSSNR.Reset", u32::from(*reset));
    let depth = guide_size(&inputs.depth, inputs.render);
    let vectors = guide_size(&inputs.vectors, inputs.vectors_size);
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
    s.retire_all();
    s.collect();
    if s.reap() >= s.sent && s.making.is_none() {
        *state = None;
        held(&pressure::PRESSURE).turned_off(pressure::rules());
        tracing::info!("DLSS 5 neural rendering: off; its feature and textures are released");
    }
}

pub(crate) struct Enhanced {
    pub(crate) picture: Arc<HostTexture>,
    pub(crate) after: Option<Mark>,
    /// What the model was given with the picture, for IndicaFX after it.
    guides: Option<NrInputs>,
}

#[cfg(test)]
pub(crate) fn present(host: &Host, shown: &HostTexture, size: [u32; 2], format: DXGI_FORMAT) -> Option<Enhanced> {
    present_among(host, shown, (size, format), Around::default())
}

pub(crate) fn present_among(host: &Host, shown: &HostTexture, of: ([u32; 2], DXGI_FORMAT), around: Around) -> Option<Enhanced> {
    let enhanced = present_title(host, shown, of, around);
    middle::title_was(enhanced.is_some());
    enhanced
}

fn present_title(host: &Host, shown: &HostTexture, (size, format): ([u32; 2], DXGI_FORMAT), around: Around) -> Option<Enhanced> {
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
        if let Err(reason) = runtime::check(host)? {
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
    let begun = Instant::now();
    let mut guides = None;
    let mut enhanced = evaluate(host, shown, (size, format), around, &mut guard, &mut guides);
    NEEDS_CLEANUP.store(true, Relaxed);
    if !asked() {
        enhanced = None;
    }
    let live = guard.as_ref().and_then(|s| s.live.as_ref()).filter(|_| enhanced.is_some());
    ACTIVE_SCALE.store(live.map_or(0, |live| live.made.scale.to_bits()), Relaxed);
    if let Some(s) = guard.as_mut() {
        s.follow(size, enhanced.is_some());
        static HUNDREDS: AtomicU64 = AtomicU64::new(0);
        let count = EVALUATED.load(Relaxed);
        if enhanced.is_some() && (HUNDREDS.swap(count / 300, Relaxed) != count / 300 || count == 1) {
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
    let after = guard.as_mut().and_then(State::comes_after);
    enhanced.map(|picture| Enhanced { picture, after, guides })
}

fn evaluate(
    host: &Host,
    shown: &HostTexture,
    (size, format): ([u32; 2], DXGI_FORMAT),
    around: Around,
    guard: &mut Option<State>,
    guides: &mut Option<NrInputs>,
) -> Option<Arc<HostTexture>> {
    let current = epoch();
    if current == 0 {
        return None;
    }
    UNREAD.store(false, Relaxed);
    NO_ROOM.store(false, Relaxed);
    let inputs = crate::presentation::framegen::dlssfg::take_for_nr(current);
    let ahead = quiet::used() && dlss::context_upscale() == Some(size);
    if guard.is_none() && inputs.is_none() && !ahead {
        NO_INPUTS.fetch_add(1, Relaxed);
        return None;
    }
    if guard.is_none() {
        *guard = State::new(host);
    }
    let Some(s) = guard.as_mut() else {
        give_up("no fence could be made".to_owned());
        return None;
    };
    s.reap();
    s.collect();
    if GIVEN_UP.get().is_some() {
        return None;
    }
    s.no_context_came(dlss::context_upscale().is_some(), Instant::now());
    if s.epoch != current {
        s.epoch = current;
        s.gap = true;
    }
    s.gap |= s.middle.title_comes(around);
    let chosen = choices();
    let ask = s.settled.update(Ask::of(&chosen), Instant::now());
    let Some(inputs) = inputs.filter(|i| fresh_dispatch(i.serial, s.last_serial)) else {
        let now = Instant::now();
        if ahead && s.quiet.looks(now) && s.read(host, shown, size, format).is_some() {
            let (made, asked) = s.asked(host, size, chosen.mode, ask);
            s.load_ahead(now, made, asked, &chosen.tuning);
        }
        return s.aside(&NO_INPUTS);
    };
    s.quiet.ends();
    s.last_serial = inputs.serial;
    let Some(kind) = s.read(host, shown, size, format) else {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            let desc = unsafe { shown.texture.GetDesc() };
            tracing::info!(
                format = desc.Format.0,
                space = crate::presentation::hdr::frame().0,
                mips = desc.MipLevels,
                samples = desc.SampleDesc.Count,
                "DLSS 5 neural rendering: not applied to a picture of this kind (not one plain 8- or 10-bit \
                 image, or in a colour space other than SDR's and HDR10's); such frames are shown as they are \
                 (said once; counted)"
            );
        }
        UNREAD.store(true, Relaxed);
        s.let_unused_go();
        return s.aside(&NOT_THIS_PICTURE);
    };
    let (made, asked) = s.asked(host, size, chosen.mode, ask);
    if s.short_of_memory(&made, asked) {
        return s.aside(&SHORT);
    }
    let passes = s.budget.allowed(asked);
    s.make(made, passes, asked, &chosen.tuning);
    let kept_guides = inputs.clone();
    let goes_on = around.one_after.then(|| inputs.clone());
    let enhanced = s.enhances(host, (shown, size, format, kind), inputs, &chosen, asked, Origin::Neural);
    if enhanced.is_some() {
        *guides = Some(kept_guides);
    }
    if let Some(inputs) = goes_on.filter(|_| enhanced.is_some()) {
        s.middle.goes_on_from(inputs, (size, format), asked);
    }
    enhanced
}

fn gives_up<T>(why: String) -> Option<T> {
    give_up(why);
    None
}

impl State {
    fn aside(&mut self, counter: &AtomicU64) -> Option<Arc<HostTexture>> {
        counter.fetch_add(1, Relaxed);
        self.gap = true;
        None
    }

    fn enhances(
        &mut self,
        host: &Host,
        (shown, size, format, kind): (&HostTexture, [u32; 2], DXGI_FORMAT, Picture),
        inputs: NrInputs,
        chosen: &Choices,
        asked: u32,
        origin: Origin,
    ) -> Option<Arc<HostTexture>> {
        let finished = self.reap();
        let side = self.live.as_ref().map(|live| live.made.side).filter(|_| GIVEN_UP.get().is_none());
        let Some(side) = side else {
            self.gap = true;
            return None;
        };
        let queue = beside::queue(host, side);
        let next = self.sent + if queue.is_some() { 2 } else { 1 };
        let mut through = (dlss::upscaler() == dlss::DLSS).then(dlss::passes);
        let held_up = through.as_ref().map_or_else(ngx_lock::making, Option::is_none);
        if held_up || !slot_available(next, finished) {
            return self.aside(&BUSY);
        }
        let resolved = match self.resolved(host, size, kind.store) {
            Ok(resolved) => resolved,
            Err(why) => return gives_up(why),
        };
        if queue.is_none() {
            self.leave_taken();
        }
        let taken = match queue.map(|_| self.taken(host, shown, size)).transpose() {
            Ok(taken) => taken,
            Err(why) => return gives_up(why),
        };
        let (Some(live), Some(pass)) = (self.live.as_ref(), self.pass.clone()) else {
            return None;
        };
        let most = if live.textures.ping.is_some() { live.features.len() } else { 1 };
        let features: Vec<(Arc<runtime::Feature>, bool)> = live
            .features
            .iter()
            .take(most)
            .map(|feature| (feature.inner.clone(), inputs.reset || feature.fresh || self.gap))
            .collect();
        let (textures, tuning, work) = (live.textures.clone(), live.made.tuning(&chosen.tuning), live.made.work);
        let constants = Constants {
            mode: 0,
            hdr: u32::from(kind.hdr),
            src_srgb: u32::from(kind.srgb_view),
            same_size: u32::from(work == size),
            src: size,
            work,
            white: crate::presentation::hdr::ui_white(),
            max_ratio: MAX_RATIO,
            strength: chosen.strength,
            lights: lights::kept(crate::submission::queue::presented()),
            blacks: blacks::held(kind.hdr, crate::submission::queue::presented()),
        };
        if let Err(why) = arm_session() {
            return gives_up(why);
        }
        let slot = (next % u64::from(VIEW_RING)) as u32 * VIEWS_PER_FRAME;
        let surfaces = chain::Surfaces {
            proxy: &textures.proxy,
            model: &textures.model,
            ping: textures.ping.as_ref(),
        };
        let (proxy, shown_as) = (surfaces.proxy, &resolved.texture);
        let picture_view = Some((taken.as_ref().unwrap_or(&shown.texture), kind.view));
        let (mut enhanced, mut result) = (None, None);
        let mut done = 0;
        let mut timer = self.timer.take();
        let sample = timer
            .as_ref()
            .filter(|t| queue.is_none() && t.idle() && EVALUATED.load(Relaxed).is_multiple_of(timing::one_in()));
        let record = |list: &ID3D12GraphicsCommandList| {
            if let Some(t) = sample {
                t.mark(list, 0);
            }
            let unread = queue.is_none().then(|| {
                let (read, unread) = crate::submission::barriers::bracket(
                    shown,
                    crate::submission::barriers::ACCESS_SHADER_RESOURCE,
                );
                crate::submission::barriers::record_textures(list, &read);
                unread
            });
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
            let mut order = chain::Chain::new();
            let mut model = surfaces.model;
            for (nth, (feature, reset)) in features.iter().enumerate() {
                let (read, written, changes) = order.pass(nth);
                surfaces.change(list, changes);
                model = surfaces.of(written);
                let frame = Frame {
                    color: surfaces.of(read),
                    output: model,
                    inputs: &inputs,
                    size: work,
                    reset: *reset,
                };
                let evaluated = feature.evaluate(list, |map| set_evaluation(map, &frame, &tuning));
                result = Some(evaluated);
                if !succeeded(evaluated) {
                    break;
                }
                done += 1;
            }
            drop(through.take());
            if let Some(t) = sample {
                t.mark(list, 2);
            }
            if done == features.len() {
                let read_back = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
                unsafe {
                    list.ResourceBarrier(&[
                        transition(model, OUTPUT_REST, read_back),
                        transition(shown_as, D3D12_RESOURCE_STATE_COMMON, OUTPUT_REST),
                    ]);
                    pass.dispatch(
                        list,
                        slot + 4,
                        [
                            picture_view,
                            Some((proxy, PROXY_FORMAT)),
                            Some((model, PROXY_FORMAT)),
                        ],
                        (shown_as, kind.store),
                        &Constants {
                            mode: 1,
                            ..constants
                        },
                        size,
                    );
                    list.ResourceBarrier(&[
                        transition(model, read_back, OUTPUT_REST),
                        transition(shown_as, OUTPUT_REST, D3D12_RESOURCE_STATE_COMMON),
                    ]);
                }
            }
            surfaces.change(list, order.rest());
            if let Some(unread) = unread {
                crate::submission::barriers::record_textures(list, &unread);
            }
            if let Some(t) = sample {
                t.mark(list, 3);
            }
        };
        let ran = match (queue, &taken) {
            (Some(queue), Some(taken)) => self.run_beside(host, queue, (shown, taken), &inputs, record),
            _ => {
                beside::graphics_after_readers(host);
                self.run_as(host, origin, record)
            }
        };
        if ran
            && sample.is_some()
            && let Some(t) = &mut timer
        {
            t.submitted(self.sent, inputs.serial, constants.lights > 0.0);
        }
        self.timer = timer;
        match result {
            Some(code) if ran && succeeded(code) => {
                enhanced = Some(resolved.clone());
                EVALUATED.fetch_add(1, Relaxed);
                ACTIVE_PASSES.store(done as u32, Relaxed);
                self.failures = 0;
                self.gap = false;
                if let Some(live) = self.live.as_mut() {
                    live.used = true;
                    live.features.iter_mut().take(done).for_each(|feature| feature.fresh = false);
                }
                static SAID: AtomicBool = AtomicBool::new(false);
                if !SAID.swap(true, Relaxed) {
                    tracing::info!(
                        picture = format_args!("{}x{} format {}", size[0], size[1], format.0),
                        depth = ?guide_size(&inputs.depth, inputs.render),
                        motion_vectors = ?guide_size(&inputs.vectors, inputs.vectors_size),
                        "DLSS 5 neural rendering: the first frame was evaluated"
                    );
                }
            }
            refused => {
                FAILED.fetch_add(1, Relaxed);
                self.failures += 1;
                self.gap = true;
                if let Some(code) = refused.filter(|_| self.failures == 1) {
                    tracing::warn!(
                        result = format_args!("{code:#x}"),
                        pass = done + 1,
                        "DLSS 5 neural rendering: NGX refused an evaluation; the frame is shown as it is"
                    );
                }
                let said = || refused.map_or_else(|| "a list did not run".to_owned(), |code| format!("NGX answered {code:#x}"));
                if refused == Some(runtime::OUT_OF_DATE) {
                    give_up(runtime::UPDATE.into());
                } else if beside::refused(side, &said()) {
                    self.failures = 0;
                    let live = self.live.take();
                    self.let_go(live);
                } else if ran && done > 0 {
                    self.keep_passes(1);
                    self.budget.limit(asked, 1);
                    self.failures = 0;
                } else if self.failures >= GIVE_UP_AFTER {
                    give_up(match refused {
                        Some(code) => {
                            format!("NGX refused {GIVE_UP_AFTER} evaluations in a row (last {code:#x})")
                        }
                        None => format!("{GIVE_UP_AFTER} lists in a row did not run"),
                    });
                }
            }
        }
        self.retire(Box::new((
            inputs.hold,
            inputs.depth,
            inputs.vectors,
            textures,
            resolved,
            Held(Some(shown.texture.clone())),
        )));
        enhanced
    }
}

fn guide_size(guide: &ID3D12Resource, used: [u32; 2]) -> [u32; 2] {
    let desc = unsafe { guide.GetDesc() };
    guide_region(used, [desc.Width as u32, desc.Height])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn figures(budget: u64, used: u64) -> Option<crate::memory::card_budget::Figures> {
        Some(crate::memory::card_budget::Figures { budget, system: budget, used, shared: 0 })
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
    fn a_wait_for_windows_says_how_much_is_missing() {
        let waiting = Now {
            asked: true,
            given_up: None,
            upscaling: true,
            applied: 0.0,
            requested: 1.0,
            passes: 1,
            automatic: false,
            unread: false,
            short: Some(Short::Windows),
            missing_mb: 1193,
        };
        let text = "Waiting: Windows is short of memory (1193 MB more needed).";
        assert_eq!(status_of(&waiting), text);
        let report = report_of(&waiting, Some(true), None);
        assert!(report.asked && !report.active && report.reason.as_deref() == Some(text));
        assert_eq!(report.missing_mb, Some(1193));
        let held_down = Now { missing_mb: 0, ..waiting };
        assert_eq!(status_of(&held_down), "Paused while Windows is short of memory.");
        assert_eq!((standing_of(&held_down), report_of(&held_down, None, None).missing_mb), (Standing::NoRoom, None));
        let full = Now { short: Some(Short::Card), ..waiting };
        for other in [Now { applied: 1.0, ..waiting }, full, Now { asked: false, ..waiting }] {
            assert_eq!(report_of(&other, Some(true), None).missing_mb, None);
        }
        let running = Now { applied: 1.0, ..waiting };
        assert_eq!(status_of(&running), "Active at 100% resolution.");
        assert_eq!(report_of(&running, Some(true), None).reason, None);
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
        assert_eq!(work_size([1920, 1080], 0.25), [480, 270]);
        assert_eq!(work_size([1366, 768], 0.25), [342, 192]);
        assert_eq!(work_size([320, 180], 0.25), [80, 64]);
        assert_eq!(work_size([64, 64], 0.25), [64, 64]);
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
    fn what_needs_the_feature_again_settles_together() {
        let t = Instant::now();
        let ask = |scale, preset, passes| Ask { scale, passes, preset, structure: 1.0 };
        let mut made = Settled::new(ask(1.0, 0, 1));
        let mut set = |ms, v| made.update(v, t + Duration::from_millis(ms));
        assert_eq!(set(0, ask(1.0, 1, 1)), ask(1.0, 0, 1));
        assert_eq!(set(100, ask(0.5, 1, 1)), ask(1.0, 0, 1), "an edit of either waits anew");
        assert_eq!(set(349, ask(0.5, 1, 1)), ask(1.0, 0, 1));
        assert_eq!(set(350, ask(0.5, 1, 1)), ask(0.5, 1, 1), "both are taken at once");
        assert_eq!(set(400, ask(0.5, 2, 1)), ask(0.5, 1, 1));
        assert_eq!(set(500, ask(0.5, 1, 1)), ask(0.5, 1, 1), "an edit taken back makes nothing again");
        assert_eq!(set(600, ask(0.5, 1, 3)), ask(0.5, 1, 1));
        assert_eq!(set(850, ask(0.5, 1, 3)), ask(0.5, 1, 3));

        let choices = Choices { scale: 0.75, passes: 2, ..Choices::DEFAULT };
        let style = Tuning { style: 2, local_tone: 0.5, skin_structure: 0.0, auto_mask: false, ..choices.tuning };
        let live = Choices { strength: 0.2, tuning: style, ..choices };
        assert_eq!(Ask::of(&choices), Ask::of(&live), "the rest is given at every evaluation");
    }

    fn made(scale: f32) -> Made {
        let size = [2560, 1440];
        Made { size, work: work_size(size, scale), scale, preset: 0, structure: 1.0, side: Side::Graphics }
    }

    #[test]
    fn the_running_feature_stays_until_the_next_one_is_whole() {
        let (full, half) = (Some(made(1.0)), Some(made(0.5)));
        let next = |passes| Some((made(0.5), passes));
        let step = |next, making| next_step(made(0.5), 2, [full, None], false, next, making);
        assert_eq!(step(None, false), Step::Begin);
        assert_eq!(step(None, true), Step::Wait);
        assert_eq!(step(next(1), false), Step::Grow);
        assert_eq!(step(next(1), true), Step::Wait);
        assert_eq!(step(next(2), false), Step::Show);
        assert_eq!(step(next(2), true), Step::Show, "whatever is still being loaded");
        let other = |making| next_step(made(0.75), 2, [full, None], false, next(2), making);
        assert_eq!(other(false), Step::Begin, "another size was asked since");
        assert_eq!(other(true), Step::Wait, "one is loaded at a time");
        assert_eq!(next_step(made(1.0), 2, [full, None], false, next(2), true), Step::Stay);
        assert_eq!(next_step(made(0.5), 1, [None, None], false, next(1), false), Step::Show);
        assert_eq!(next_step(made(0.5), 1, [full, None], true, None, true), Step::Return);
        assert_eq!(next_step(made(0.5), 1, [full, half], false, None, false), Step::Stay, "it was refused beside this one");
        assert_eq!(next_step(made(0.5), 1, [None, half], false, None, false), Step::Begin);
    }

    struct Rig {
        state: Option<State>,
        gate: Option<std::sync::mpsc::Sender<()>>,
        device: crate::host::SoftwareDevice,
    }

    impl Rig {
        fn new() -> Rig {
            let device = crate::host::software_device();
            let fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("fence");
            let state = Some(State::with(fence, None));
            Rig { state, gate: None, device }
        }

        fn state(&mut self) -> &mut State {
            self.state.as_mut().expect("the state is still there")
        }

        fn surface(&self) -> ID3D12Resource {
            let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: 64,
                Height: 64,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: PROXY_FORMAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            let (flags, state) = (D3D12_HEAP_FLAG_NONE, D3D12_RESOURCE_STATE_COMMON);
            let mut made = None;
            unsafe { self.device.CreateCommittedResource(&heap, flags, &desc, state, None, &mut made) }.expect("texture");
            made.expect("texture")
        }

        fn set(&self, made: Made, id: usize) -> Set {
            let textures = Textures { proxy: self.surface(), model: self.surface(), ping: None };
            let memory = features::Held::new(CardFeature::Neural, 0);
            Set { made, used: true, textures, features: vec![feature(id)], memory }
        }

        fn runs(&mut self, made: Made, id: usize) {
            let set = self.set(made, id);
            self.state().live = Some(set);
        }

        fn done(piece: Piece) -> Result<maker::Done, String> {
            Ok(maker::Done { shader: None, piece, took: maker::Took::default() })
        }

        fn ended(&mut self, made: Made, part: Part, done: Result<maker::Done, String>) {
            let order = Order { made, tuning: Tuning::DEFAULT, part, shader: false };
            self.state().making = Some(Making { order, worker: maker::Worker::Here(done), wanted: true, kept: false, ahead: false });
        }

        fn loading(&mut self, made: Made, id: usize) {
            let (open, gate) = std::sync::mpsc::channel();
            let done = Self::done(Piece::Set(self.set(made, id)));
            let thread = std::thread::spawn(move || {
                gate.recv().unwrap();
                done
            });
            let order = Order { made, tuning: Tuning::DEFAULT, part: Part::Set, shader: false };
            self.gate = Some(open);
            self.state().making = Some(Making { order, worker: maker::Worker::Apart(thread), wanted: true, kept: false, ahead: false });
        }

        fn loaded(&mut self) {
            self.gate.take().expect("a loading").send(()).unwrap();
            while !self.state().making.as_ref().is_some_and(|making| making.worker.ended()) {
                std::thread::yield_now();
            }
        }

        fn card_reaches(&mut self, value: u64) {
            unsafe { self.state().fence.Signal(value) }.expect("signal");
            self.state().reap();
        }

        fn ask(&mut self, made: Made, passes: u32) {
            self.state().collect();
            self.state().make(made, passes, passes, &Tuning::DEFAULT);
        }

        fn running(&self) -> Option<(f32, u32)> {
            self.state.as_ref()?.live.as_ref().map(|live| (live.made.scale, live.passes()))
        }

        fn to_keep(&mut self) {
            self.state().making.as_mut().expect("a loading").kept = true;
        }

        fn kept(&self) -> Vec<f32> {
            self.state.iter().flat_map(|state| &state.kept).map(|kept| kept.made.scale).collect()
        }

        fn leaving(&self) -> Vec<(f32, bool)> {
            let things = self.state.iter().flat_map(|state| &state.retiring);
            let sets = things.filter_map(|(_, thing)| thing.downcast_ref::<Set>());
            sets.map(|set| (set.made.scale, set.memory.spare() && set.features.iter().all(|f| f.memory.spare()))).collect()
        }
    }

    fn feature(id: usize) -> Feature {
        let memory = features::Held::new(CardFeature::Neural, 0);
        Feature { inner: Arc::new(runtime::stand_in::feature(id)), fresh: true, memory }
    }

    #[test]
    fn a_model_loaded_apart_takes_over_once_whole_and_the_one_before_waits_for_the_card() {
        use runtime::stand_in::released;
        let mut rig = Rig::new();
        rig.runs(made(1.0), 1);
        rig.state().sent = 7;
        rig.loading(made(0.5), 2);
        for _ in 0..3 {
            rig.ask(made(0.5), 1);
            assert_eq!(rig.running(), Some((1.0, 1)), "the pictures go on with the running one");
        }
        rig.loaded();
        rig.ask(made(0.5), 1);
        assert_eq!(rig.running(), Some((0.5, 1)));
        rig.card_reaches(6);
        assert_eq!(released(), [], "the card may still run a list that names it");
        rig.card_reaches(7);
        assert_eq!(released(), [1]);
    }

    #[test]
    fn a_model_that_replaces_another_is_made_once_the_card_has_given_that_one_back() {
        use runtime::stand_in::released;
        let other_picture = Made { size: [1920, 1080], work: [1920, 1080], ..made(1.0) };
        for (asked, no_room_for_both) in [(other_picture, false), (made(0.5), true)] {
            let mut rig = Rig::new();
            rig.runs(made(1.0), 1);
            rig.state().sent = 7;
            if no_room_for_both {
                let live = rig.state().live.take();
                rig.state().let_go(live);
                rig.state().gone = Some(Gone { scale: 1.0, bytes: 0 });
            }
            for finished in [5, 6] {
                rig.card_reaches(finished);
                rig.ask(asked, 1);
                assert_eq!((rig.running(), released()), (None, vec![]));
                assert!(rig.state().making.is_none(), "two models at once on a card with room for one");
            }
            rig.card_reaches(7);
            assert_eq!(released(), [1]);
            assert!(rig.state().retiring.is_empty());
        }
    }

    #[test]
    fn a_model_no_longer_wanted_is_let_go_when_its_loading_ends_and_keeps_the_rest_till_then() {
        use runtime::stand_in::released;
        let mut rig = Rig::new();
        rig.runs(made(1.0), 1);
        rig.state().sent = 3;
        rig.loading(made(0.5), 2);
        assert!(rig.state().is_wanted());
        release(&mut rig.state);
        assert!(!rig.state().is_wanted() && rig.state().holds_a_model(), "the session's marker stays for it");
        rig.card_reaches(3);
        assert_eq!(released(), [1]);
        release(&mut rig.state);
        assert!(rig.state.is_some(), "the fence and the lists outlive the loading");
        rig.loaded();
        release(&mut rig.state);
        assert_eq!(released(), [2]);
        assert!(rig.state.is_none());
    }

    #[test]
    fn a_model_outlives_the_title_s_reset_but_not_the_title_s_upscaler() {
        use runtime::stand_in::released;
        let now = Instant::now();
        let later = |ms| now + Duration::from_millis(ms);
        let mut rig = Rig::new();
        rig.runs(made(1.0), 1);
        rig.state().gap = false;
        rig.state().context_gone(true, now);
        assert!(rig.state().gap, "its history starts anew");
        rig.state().no_context_came(false, later(1_999));
        rig.state().no_context_came(true, later(2_500));
        rig.state().no_context_came(false, later(60_000));
        assert_eq!(rig.running(), Some((1.0, 1)), "another context took it up");

        rig.state().context_gone(true, now);
        rig.state().no_context_came(false, later(2_000));
        assert_eq!(rig.running(), None, "none came");
        rig.card_reaches(1);
        assert_eq!(released(), [1]);

        rig.runs(made(1.0), 2);
        rig.state().context_gone(false, now);
        assert_eq!(rig.running(), None, "the title left its upscaler");
    }

    #[test]
    fn a_size_taken_back_while_it_loads_never_reaches_the_picture() {
        use runtime::stand_in::released;
        let mut rig = Rig::new();
        rig.runs(made(1.0), 1);
        rig.loading(made(0.5), 2);
        rig.ask(made(0.5), 1);
        rig.ask(made(1.0), 1);
        rig.loaded();
        rig.ask(made(1.0), 1);
        assert_eq!((rig.running(), released()), (Some((1.0, 1)), vec![2]));

        rig.ended(made(0.5), Part::Set, Err("no".to_owned()));
        rig.state().abandon();
        rig.ask(made(1.0), 1);
        assert_eq!(rig.running(), Some((1.0, 1)), "nor does its failure touch the running one");
    }

    #[test]
    fn what_was_loaded_ahead_gives_way_and_what_the_pictures_used_stays() {
        use runtime::stand_in::released;
        let mut rig = Rig::new();
        assert!(!rig.state().let_unused_go(), "nothing is there to give");

        rig.runs(made(1.0), 1);
        rig.state().next = Some(rig.set(made(0.5), 2));
        assert!(rig.state().let_unused_go());
        assert_eq!(rig.running(), Some((1.0, 1)));
        rig.card_reaches(1);
        assert_eq!(released(), [2]);

        rig.state().live.as_mut().unwrap().used = false;
        rig.loading(made(0.5), 3);
        assert!(rig.state().let_unused_go());
        assert_eq!((rig.running(), rig.state().is_wanted()), (None, false));
        rig.card_reaches(2);
        rig.loaded();
        rig.state().collect();
        assert_eq!(released(), [1, 3]);
    }

    #[test]
    fn auto_goes_to_a_size_loaded_ahead_and_back_without_loading_one() {
        use runtime::stand_in::released;
        let mut rig = Rig::new();
        rig.runs(made(1.0), 1);
        rig.state().automatic = Some(auto::Automatic::new(1.0));
        for (scale, id) in [(0.75, 2), (0.5, 3)] {
            rig.ended(made(scale), Part::Set, Rig::done(Piece::Set(rig.set(made(scale), id))));
            rig.to_keep();
            rig.ask(made(1.0), 1);
        }
        assert_eq!((rig.running(), rig.kept()), (Some((1.0, 1)), vec![0.75, 0.5]));
        for (scale, beside) in [(0.75, [0.5, 1.0]), (0.5, [1.0, 0.75]), (0.75, [1.0, 0.5]), (1.0, [0.5, 0.75])] {
            rig.ask(made(scale), 1);
            assert_eq!((rig.running(), rig.kept()), (Some((scale, 1)), beside.to_vec()));
            assert!(rig.state().making.is_none());
        }
        rig.card_reaches(1);
        assert_eq!(released(), []);

        assert!(rig.state().let_kept_go() && !rig.state().let_kept_go());
        assert_eq!((rig.running(), rig.kept()), (Some((1.0, 1)), vec![]));
        rig.card_reaches(2);
        assert_eq!(released(), [3, 2]);
    }

    #[test]
    fn a_pause_keeps_the_room_of_the_running_size_and_of_no_other() {
        let mut rig = Rig::new();
        rig.runs(made(1.0), 1);
        rig.state().automatic = Some(auto::Automatic::new(1.0));
        rig.ended(made(0.75), Part::Set, Rig::done(Piece::Set(rig.set(made(0.75), 2))));
        rig.to_keep();
        rig.ask(made(1.0), 1);
        rig.state().next = Some(rig.set(made(0.5), 3));
        assert_eq!((rig.running(), rig.kept()), (Some((1.0, 1)), vec![0.75]));
        rig.state().retire_all();
        assert_eq!(rig.leaving(), [(0.5, true), (0.75, true), (1.0, false)]);

        let mut rig = Rig::new();
        rig.runs(made(1.0), 1);
        rig.state().next = Some(rig.set(made(0.5), 2));
        rig.ask(made(0.5), 1);
        assert_eq!((rig.running(), rig.leaving()), (Some((0.5, 1)), vec![(1.0, true)]), "the other took its place");
    }

    #[test]
    fn a_size_loaded_to_be_kept_never_touches_the_running_one_unless_it_is_asked_for() {
        use runtime::stand_in::released;
        let mut rig = Rig::new();
        rig.runs(made(1.0), 1);
        rig.state().automatic = Some(auto::Automatic::new(1.0));
        rig.ended(made(0.5), Part::Set, Err("no".to_owned()));
        rig.to_keep();
        rig.ask(made(1.0), 1);
        assert_eq!((rig.running(), rig.state().refused), (Some((1.0, 1)), None));
        assert!(!rig.state().quiet.may_load(Instant::now()), "nor is it tried again at the next look");

        rig.loading(made(0.5), 2);
        rig.to_keep();
        rig.ask(made(1.0), 1);
        assert!(rig.state().let_kept_go() && !rig.state().is_wanted());
        rig.loaded();
        rig.ask(made(1.0), 1);
        assert_eq!((rig.kept(), released()), (vec![], vec![2]), "its memory was needed elsewhere meanwhile");

        rig.loading(made(0.75), 3);
        rig.to_keep();
        rig.ask(made(0.75), 1);
        assert!(!rig.state().let_kept_go() && rig.state().is_wanted(), "asked for, it is no longer one to be kept");
        rig.loaded();
        rig.ask(made(0.75), 1);
        assert_eq!((rig.running(), rig.kept()), (Some((0.75, 1)), vec![1.0]));

        rig.state().automatic = None;
        rig.ask(made(0.75), 1);
        rig.card_reaches(1);
        assert_eq!((rig.kept(), released()), (vec![], vec![1]), "only Auto keeps others");
    }

    #[test]
    fn auto_keeps_the_sizes_it_may_go_to_of_the_model_that_runs() {
        let full = made(1.0);
        let auto = |chosen| Some(auto::Automatic::new(chosen));
        assert!(keeps(&auto(1.0), &made(0.5), &full) && keeps(&auto(1.0), &full, &made(0.5)));
        assert!(!keeps(&None, &made(0.5), &full));
        assert!(!keeps(&auto(0.5), &full, &made(0.5)), "over the player's choice");
        assert!(!keeps(&auto(1.0), &made(0.25), &full), "under half");
        assert!(!keeps(&auto(1.0), &Made { preset: 2, ..made(0.5) }, &full), "another model");
    }

    #[test]
    fn a_further_pass_joins_the_set_it_was_made_for_or_none() {
        use runtime::stand_in::released;
        let pass = |nth| Part::Pass { nth, asked: 3, ping: nth == 2 };
        let mut rig = Rig::new();
        rig.runs(made(1.0), 1);
        let ping = Some(rig.surface());
        rig.ended(made(1.0), pass(2), Rig::done(Piece::Pass(feature(2), ping)));
        rig.state().collect();
        assert_eq!(rig.running(), Some((1.0, 2)));
        assert!(rig.state().live.as_ref().is_some_and(|live| live.textures.ping.is_some()));

        for (made, nth, id) in [(made(0.5), 3, 3), (made(1.0), 4, 4)] {
            rig.ended(made, pass(nth), Rig::done(Piece::Pass(feature(id), None)));
            rig.state().collect();
            assert_eq!(rig.running(), Some((1.0, 2)));
        }
        rig.card_reaches(1);
        assert_eq!(released(), [3, 4]);

        rig.ended(made(1.0), pass(3), Err("no".to_owned()));
        rig.state().collect();
        assert_eq!((rig.running(), rig.state().budget.allowed(3)), (Some((1.0, 2)), 2), "it goes on with those it has");
    }

    #[test]
    fn a_size_that_could_not_be_loaded_leaves_the_running_one_in_auto_and_is_tried_alone_otherwise() {
        let mut rig = Rig::new();
        rig.runs(made(1.0), 1);
        rig.state().automatic = Some(auto::Automatic::new(1.0));
        rig.ended(made(0.5), Part::Set, Err("no".to_owned()));
        rig.ask(made(0.5), 1);
        assert_eq!((rig.running(), rig.state().refused), (Some((1.0, 1)), Some(made(0.5))));
        assert!(rig.state().making.is_none(), "nor is it tried again by itself");

        rig.state().automatic = None;
        rig.ended(made(0.5), Part::Set, Err("no".to_owned()));
        rig.state().collect();
        assert_eq!(rig.running(), None);
    }

    #[test]
    fn a_model_that_failed_ahead_of_the_world_is_left_to_its_first_picture() {
        let mut rig = Rig::new();
        rig.ended(made(1.0), Part::Set, Err("no".to_owned()));
        rig.state().making.as_mut().unwrap().ahead = true;
        rig.state().collect();
        assert!(GIVEN_UP.get().is_none(), "the world has a try of its own");
        assert!(!rig.state().quiet.may_load(Instant::now()));
        let known = [None, rig.state().refused];
        assert_eq!(next_step(made(1.0), 1, known, false, None, rig.state().making.is_some()), Step::Begin);

        rig.runs(made(1.0), 1);
        rig.ended(made(0.5), Part::Set, Err("no".to_owned()));
        rig.state().making.as_mut().unwrap().ahead = true;
        rig.state().collect();
        assert_eq!(rig.running(), None, "beside a running one, its room is what the next try needs");
    }

    #[test]
    fn only_a_size_of_the_same_model_and_picture_is_kept_for_later() {
        let full = made(1.0);
        assert!(full.differs_in_size_only(&made(0.5)));
        for other in [
            Made { preset: 2, ..made(0.5) },
            Made { structure: 0.5, ..made(0.5) },
            Made { size: [1920, 1080], ..made(0.5) },
        ] {
            assert!(!full.differs_in_size_only(&other), "{other:?}");
        }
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
            passes: 1,
            automatic: false,
            unread: false,
            short: None,
            missing_mb: 0,
        };
        assert_eq!(status_of(&off), "");
        assert_eq!(
            report_of(&off, None, Some(3.5)),
            Report {
                asked: false,
                automatic: false,
                active: false,
                scale: 0.75,
                passes: 0,
                gpu_ms: None,
                reason: None,
                missing_mb: None,
                runtime: None,
            }
        );
        let ended = Now {
            given_up: Some("Update the NVIDIA driver to 610.88 or newer"),
            ..off
        };
        assert_eq!(status_of(&ended), "");
        assert_eq!(report_of(&ended, Some(false), None).reason, None);
        assert_eq!(report_of(&ended, Some(false), None).runtime, Some(false));

        let waiting = Now { asked: true, ..off };
        assert_eq!(status_of(&waiting), NO_GUIDES);
        assert_eq!(
            report_of(&waiting, Some(true), None),
            Report {
                asked: true,
                automatic: false,
                active: false,
                scale: 0.75,
                passes: 0,
                gpu_ms: None,
                reason: Some(NO_GUIDES.to_owned()),
                missing_mb: None,
                runtime: Some(true),
            }
        );
        let unread = Now {
            unread: true,
            ..waiting
        };
        assert_eq!(status_of(&unread), NO_GUIDES);
        assert_eq!(report_of(&unread, Some(true), None).reason.as_deref(), Some(NOT_READ));

        let no_upscaler = Now {
            upscaling: false,
            applied: 0.5,
            ..waiting
        };
        assert_eq!(status_of(&no_upscaler), NO_UPSCALER);
        let report = report_of(&no_upscaler, None, None);
        assert!(!report.active);
        assert_eq!(report.reason.as_deref(), Some(NO_UPSCALER));
        assert_eq!(report.scale, 0.75);

        let active = Now {
            applied: 0.75,
            ..waiting
        };
        assert_eq!(status_of(&active), "Active at 75% resolution.");
        assert_eq!(
            report_of(&active, Some(true), Some(3.5)),
            Report {
                asked: true,
                automatic: false,
                active: true,
                scale: 0.75,
                passes: 1,
                gpu_ms: Some(3.5),
                reason: None,
                missing_mb: None,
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
        let report = report_of(&settling, Some(true), None);
        assert!(report.active);
        assert_eq!(report.scale, 1.0, "the scale in use, not the one waited for");
        let lowered = Now { automatic: true, applied: 0.5, requested: 1.0, passes: 2, ..waiting };
        assert_eq!(status_of(&lowered), "Active at 50% resolution, 2 passes. Lowered from 100%.");
        let report = report_of(&lowered, Some(true), None);
        assert!(report.automatic && report.active);
        assert_eq!((report.scale, report.passes), (0.5, 2));
        let settled = Now { requested: 0.5, passes: 1, ..lowered };
        assert_eq!(status_of(&settled), "Active at 50% resolution.");
        assert_eq!(report_of(&Now { unread: true, ..active }, Some(true), None).reason, None);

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
            report_of(&short, Some(false), None),
            Report {
                asked: true,
                automatic: false,
                active: false,
                scale: 0.75,
                passes: 0,
                gpu_ms: None,
                reason: Some("Update the NVIDIA driver to 610.88 or newer. Restart to retry.".to_owned()),
                missing_mb: None,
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
        let reason = report_of(&long, Some(true), None).reason.unwrap();
        assert!(reason.starts_with("its pipeline was not made (the device said"));
        assert!(reason.ends_with(". Restart to retry."));
        let pauses = [
            (Short::Card, Standing::Paused, "short of memory"),
            (Short::Others, Standing::Shared, "other programs"),
            (Short::Slowed, Standing::Slowed, "slowed down"),
        ];
        for (short, standing, said) in pauses {
            let paused = Now { short: Some(short), unread: true, ..waiting };
            assert_eq!(standing_of(&paused), standing);
            assert!(status_of(&paused).contains(said), "{}", status_of(&paused));
            assert_eq!(report_of(&paused, Some(true), None).reason, Some(status_of(&paused)));
        }
        let shorts = [(Short::Card, 0), (Short::Others, 0), (Short::Slowed, 0), (Short::Windows, 0), (Short::Windows, 4096)];
        for row in shorts.map(|(short, mb)| short_text(short, mb)).iter().map(String::as_str).chain([NO_UPSCALER, NO_GUIDES]) {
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
    fn off_by_default_and_a_choice_taken_back_does_not_request_guides() {
        assert!(!wanted());
        assert_eq!(choices(), Choices::DEFAULT);
        assert_eq!(epoch(), 0);
        let of = |mode| Choices { mode, scale: 0.75, ..Choices::DEFAULT };
        choose(of(Mode::Off));
        assert!(!asked());
        assert_eq!(choices(), of(Mode::Off), "kept for the time it is turned on");
        choose(of(Mode::On));
        assert!(asked());
        assert_eq!(epoch(), 0, "no probe has passed");
        assert_eq!(in_use(), (0.75, 1));
        EPOCH.store(PENDING + 1, Relaxed);
        ACTIVE_SCALE.store(0.5_f32.to_bits(), Relaxed);
        ACTIVE_PASSES.store(2, Relaxed);
        choose(of(Mode::Auto));
        assert_eq!(epoch(), PENDING + 1, "asking again keeps the activation");
        assert_eq!(in_use(), (0.5, 2));
        suspend();
        assert!(asked(), "disabling the upscaler preserves the preference");
        assert_eq!(epoch(), 0, "stale guides cannot be reused");
        assert_eq!(in_use(), (0.75, 1));
        choose(Choices::DEFAULT);
        assert!(!asked());
        assert_eq!(epoch(), 0);
    }
}
