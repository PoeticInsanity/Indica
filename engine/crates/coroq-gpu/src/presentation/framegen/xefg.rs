// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod abi;
mod behind;
mod frame_time;
pub(crate) mod low_latency;
mod middle;
mod numbers;
#[cfg(test)]
pub(crate) mod on_card;
mod said;

use std::any::Any;
use std::collections::VecDeque;
use std::ffi::{c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue;
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_PRESENT_ALLOW_TEARING, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING, IDXGIFactory2,
    IDXGISwapChain3,
};
use windows::core::Interface;

use crate::presentation::framegen::dlssfg;
use behind::Place;
pub(crate) use behind::paces;
#[cfg(test)]
pub(crate) use middle::{GENERATES_FOR_TEST, REFUSES_ONE_FOR_TEST};
pub(crate) use middle::{
    auto_does_without, before_present_middle, follows_the_middle, generated_with_the_middle, goes_with_the_middle,
    may_take_the_middle, serves_the_middle, takes_the_middle,
};

struct Runtime {
    fg: abi::Fg,
    xell: abi::Xell,
    fg_handle: usize,
    xell_handle: usize,
    versions: String,
}

unsafe impl Send for Runtime {}
unsafe impl Sync for Runtime {}

static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
static PROXIED: AtomicBool = AtomicBool::new(false);
static GAVE_UP: AtomicBool = AtomicBool::new(false);
static FELL_BACK: AtomicBool = AtomicBool::new(false);

fn terminal() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_XEFG_TERMINAL").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "XeSS frame generation: a refused swap chain proxy {} (COROQ_XEFG_TERMINAL)",
            if on { "is not asked again for the run" } else { "is asked again at the next swap chain" }
        );
        on
    })
}
static WHY_NOT: OnceLock<String> = OnceLock::new();
static MOST: AtomicU32 = AtomicU32::new(0);
static GENERATION: Mutex<Generation> = Mutex::new(Generation::new());

const STRIKES: u32 = 8;

struct Generation {
    on: bool,
    count: u32,
    strikes: u32,
    kept: VecDeque<Arc<dyn Any + Send + Sync>>,
    frames: u64,
    handed: u64,
    without_inputs: u64,
    other_flags: u64,
    shown: u64,
    result: i32,
    owed: u32,
    requested: u32,
    seen: Seen,
    confirmed: super::confirmed::Tally,
    frame_time: frame_time::FrameTime,
    middle: middle::Middle,
    again: Again,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Pause {
    None,
    NoInputs,
    Mismatch,
    Tagging,
    Generating,
    Off,
    Menu,
    Loading,
}

impl Pause {
    const ALL: [Pause; 8] = [
        Pause::None,
        Pause::NoInputs,
        Pause::Mismatch,
        Pause::Tagging,
        Pause::Generating,
        Pause::Off,
        Pause::Menu,
        Pause::Loading,
    ];

    fn of(v: u8) -> Pause {
        Pause::ALL.get(usize::from(v)).copied().unwrap_or(Pause::None)
    }

    fn words(self) -> &'static str {
        match self {
            Pause::None => "a change of its multiplier or of the window",
            Pause::NoInputs => "a frame that came without its inputs",
            Pause::Mismatch => "a frame whose inputs are of another kind",
            Pause::Tagging => "a frame whose inputs it refused",
            Pause::Generating => "a frame it could not generate",
            Pause::Off => "the setting was off",
            Pause::Menu => "a menu of the title",
            Pause::Loading => "a loading screen",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Again {
    turned_off: bool,
    times: u32,
    why: Option<&'static str>,
}

impl Again {
    fn off(&mut self) {
        self.turned_off = true;
    }

    fn on(&mut self, why: Pause) {
        if std::mem::take(&mut self.turned_off) {
            self.times += 1;
            self.why = Some(why.words());
        }
    }

    fn told(&mut self) -> String {
        let (times, why) = (std::mem::take(&mut self.times), self.why.take());
        match why {
            Some(why) => format!("turned on again: {times}, the last one after {why}"),
            None => "never turned on again".to_owned(),
        }
    }
}

fn in_force(on: bool, hundredths: Option<u32>) -> String {
    match hundredths {
        _ if !on => "off".to_owned(),
        None | Some(0) => "nothing generated".to_owned(),
        Some(n) if (n + 5) % 100 <= 10 => format!("{}x", (n + 50) / 100 + 1),
        Some(n) => format!("{:.2}x", f64::from(n + 100) / 100.0),
    }
}

static PAUSED: AtomicU8 = AtomicU8::new(Pause::None as u8);
static SHOWN_EACH: AtomicU32 = AtomicU32::new(0);

fn pause(why: Pause) {
    PAUSED.store(why as u8, Relaxed);
}

fn shown_each(enabled: bool, read: i32, status: &abi::PresentStatus) -> u32 {
    if enabled && abi::succeeded(read) && abi::succeeded(status.result) && status.presented > 1 {
        status.presented
    } else {
        0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Seen {
    generated: u64,
    hidden: u64,
    failed: u64,
    disabled: u64,
    alone: u64,
    no_id: u64,
    refused: u64,
}

impl Seen {
    fn confirm(&mut self, shown: bool, read: i32, status: abi::PresentStatus, most: u32) -> u32 {
        let extra = status.presented.saturating_sub(1);
        if !shown {
            self.hidden += 1;
        } else if !abi::succeeded(read) || !abi::succeeded(status.result) || extra > most {
            self.failed += 1;
        } else if status.enabled == 0 {
            self.disabled += 1;
        } else if extra == 0 {
            self.alone += 1;
        } else {
            self.generated += u64::from(extra);
            return extra;
        }
        0
    }
}

fn confirm_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_XEFG_PRESENT_STATUS").as_deref() != Ok("0"))
}

impl Generation {
    const fn new() -> Self {
        Generation {
            on: false,
            count: 0,
            strikes: 0,
            kept: VecDeque::new(),
            frames: 0,
            handed: 0,
            without_inputs: 0,
            other_flags: 0,
            shown: 0,
            result: 0,
            owed: 0,
            requested: 0,
            seen: Seen {
                generated: 0,
                hidden: 0,
                failed: 0,
                disabled: 0,
                alone: 0,
                no_id: 0,
                refused: 0,
            },
            confirmed: super::confirmed::Tally::new(),
            frame_time: frame_time::FrameTime::new(),
            middle: middle::Middle::NONE,
            again: Again { turned_off: false, times: 0, why: None },
        }
    }
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

static CHOSEN: AtomicBool = AtomicBool::new(false);

pub fn choose(xess: bool) {
    CHOSEN.store(xess, Relaxed);
    super::losses::picked(super::swap_maker::picked_now());
}

pub fn chosen() -> bool {
    chosen_by(std::env::var("COROQ_FRAME_GENERATOR").ok().as_deref(), CHOSEN.load(Relaxed))
}

pub fn asked() -> bool {
    super::swap_maker::takes_xess()
}

pub fn first() -> Option<dlssfg::Generator> {
    (asked() && unavailable().is_none()).then_some(dlssfg::Generator::Xess)
}

fn chosen_by(value: Option<&str>, chosen: bool) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("3" | "xess") => true,
        Some("1" | "2" | "dlss" | "fsr") => false,
        _ => chosen,
    }
}

const FILES: [&str; 2] = [abi::FRAME_GENERATION, abi::LOW_LATENCY];

pub(super) fn folder_with(files: &[&str]) -> Result<PathBuf, String> {
    let program = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let named = crate::presentation::upscale::xess::folder().ok();
    let mut candidates: Vec<PathBuf> = Vec::new();
    for dir in named.into_iter().chain(program.iter().flat_map(|p| [p.join("xess"), p.clone()])) {
        if !candidates.contains(&dir) {
            candidates.push(dir);
        }
    }
    pick_dir(&candidates, files, |dir| files.iter().all(|f| dir.join(f).is_file()))
}

fn pick_dir(candidates: &[PathBuf], files: &[&str], holds: impl Fn(&Path) -> bool) -> Result<PathBuf, String> {
    candidates.iter().find(|dir| holds(dir)).cloned().ok_or_else(|| {
        let looked: Vec<String> = candidates.iter().map(|d| d.display().to_string()).collect();
        format!(
            "{} not found together in {} (put them in the xess folder beside the program, or name their folder in \
             COROQ_XESS_PATH)",
            files.join(" and "),
            if looked.is_empty() { "no folder".to_owned() } else { looked.join(", ") }
        )
    })
}

pub(crate) fn tears() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = tears_by(std::env::var("COROQ_XESS_ALLOW_TEARING").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "XeSS frame generation: presents without V-Sync {} (COROQ_XESS_ALLOW_TEARING)",
            if on { "tear (ALLOW_TEARING)" } else { "flip at a refresh, without tearing" }
        );
        on
    })
}

fn tears_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
}

pub(crate) fn present_flags(tearing: DXGI_PRESENT) -> DXGI_PRESENT {
    unsynced_flags(tearing, tears)
}

fn unsynced_flags(tearing: DXGI_PRESENT, xess_tears: impl FnOnce() -> bool) -> DXGI_PRESENT {
    if tearing.contains(DXGI_PRESENT_ALLOW_TEARING) && !xess_tears() {
        DXGI_PRESENT(tearing.0 & !DXGI_PRESENT_ALLOW_TEARING.0)
    } else {
        tearing
    }
}

pub(crate) fn live() -> bool {
    PROXIED.load(Relaxed) && !GAVE_UP.load(Relaxed)
}

pub(crate) fn on() -> bool {
    live() && held(&GENERATION).on
}

pub(crate) fn lacks_buffers() -> bool {
    live() && behind::lacks_buffers()
}

pub(crate) fn asks_for_buffers<R>(lacked: bool, resizes: impl FnOnce() -> R) -> R {
    behind::asks_for_buffers(lacked, resizes)
}

pub(crate) fn generates() -> bool {
    live() && asked_count() > 0
}

pub(crate) fn makes_frames() -> bool {
    live() && dlssfg::running() == Some(dlssfg::Generator::Xess)
}

fn asked_count() -> u32 {
    within_most(dlssfg::asked_for_streamline().1, MOST.load(Relaxed))
}

fn within_most(asked: u32, most: u32) -> u32 {
    asked.min(most)
}

fn held_within(reported: u32, bound: Option<u32>) -> u32 {
    bound.map_or(reported, |b| reported.min(b))
}

fn offered_of(reported: u32) -> u32 {
    reported.clamp(1, super::xefg_mfg::MOST_GENERATED)
}

pub fn offered() -> Option<u32> {
    live().then(|| MOST.load(Relaxed))
}

pub fn unavailable() -> Option<&'static str> {
    WHY_NOT.get().map(String::as_str)
}

pub fn status() -> String {
    let (on, count, requested) = {
        let g = held(&GENERATION);
        (g.on, g.count, g.requested)
    };
    let stand_in = dlssfg::running().filter(|g| *g != dlssfg::Generator::Xess).map(dlssfg::Generator::name);
    status_of(&Facts {
        why: unavailable(),
        live: live(),
        on,
        count,
        requested,
        most: MOST.load(Relaxed),
        shown: SHOWN_EACH.load(Relaxed),
        pause: Pause::of(PAUSED.load(Relaxed)),
        stand_in,
    })
}

struct Facts<'a> {
    why: Option<&'a str>,
    live: bool,
    on: bool,
    count: u32,
    requested: u32,
    most: u32,
    shown: u32,
    pause: Pause,
    stand_in: Option<&'static str>,
}

fn status_of(f: &Facts<'_>) -> String {
    if let Some(why) = f.why {
        let then = match f.stand_in {
            Some(name) => format!("{name} frame generation stands in until the next start."),
            None => "Frames are shown without generation until the next start.".to_owned(),
        };
        return format!("XeSS: not there: {why}. {then}");
    }
    if !f.live {
        return "XeSS: taken at the next start.".to_owned();
    }
    let held = if f.most > 0 && f.requested > f.most {
        format!(" {}x asked; its most on this card is {}x.", f.requested + 1, f.most + 1)
    } else {
        String::new()
    };
    match f.pause {
        _ if f.on && f.count > 0 && f.shown > 1 => {
            format!("XeSS generates {} to each frame ({}x).{held}", f.count, f.count + 1)
        }
        Pause::Off => "XeSS: paused (frame generation off).".to_owned(),
        Pause::Menu => "XeSS: paused while a menu of the title is open.".to_owned(),
        Pause::Loading => "XeSS: paused after a loading screen, for as long as COROQ_GENERATOR_WORLD_S says.".to_owned(),
        Pause::Mismatch => {
            "XeSS: paused, the frame's depth or motion vectors are of another kind than its swap chain takes.".to_owned()
        }
        Pause::Tagging => "XeSS: paused, the runtime refused the frame's inputs.".to_owned(),
        Pause::Generating => "XeSS: the runtime could not generate the last frame; asked again at the next.".to_owned(),
        Pause::NoInputs => format!(
            "XeSS: on, waiting for frames: it generates from the layer's upscaler (DLSS, FSR or XeSS).{held}"
        ),
        Pause::None if f.on => format!("XeSS: on, waiting for its first generated picture.{held}"),
        Pause::None => "XeSS: taken at the title's next present.".to_owned(),
    }
}

fn published(on: bool, count: u32) -> u32 {
    if on { count } else { 0 }
}

pub fn version() -> Option<String> {
    RUNTIME.get()?.as_ref().ok().map(|r| r.versions.clone())
}

fn not_taken(why: String) {
    tracing::warn!("XeSS frame generation: not taken: {why}");
    let _ = WHY_NOT.set(why);
}

unsafe extern "C" fn fg_log(message: *const c_char, level: i32, _user: *mut c_void) {
    static SAID: Mutex<said::Said> = Mutex::new(said::Said::new());
    log_line("XeSS frame generation", &SAID, message, level);
}

unsafe extern "C" fn xell_log(message: *const c_char, level: i32) {
    static SAID: Mutex<said::Said> = Mutex::new(said::Said::new());
    log_line("Xe Low Latency", &SAID, message, level);
}

fn log_line(who: &str, said: &Mutex<said::Said>, message: *const c_char, level: i32) {
    if message.is_null() {
        return;
    }
    let text = unsafe { std::ffi::CStr::from_ptr(message) }.to_string_lossy();
    let times = held(said).count(&text);
    if times.is_power_of_two() {
        let kind = if level >= 3 { "error" } else { "warning" };
        tracing::warn!(kind, times, "{who}: the runtime says: {}", text.trim_end());
    }
}

fn runtime() -> Option<&'static Runtime> {
    if !asked() {
        return None;
    }
    RUNTIME
        .get_or_init(|| {
            let made = make_runtime();
            if let Err(why) = &made {
                not_taken(why.clone());
            }
            made
        })
        .as_ref()
        .ok()
}

fn make_runtime() -> Result<Runtime, String> {
    let host = crate::host::host().ok_or("no host D3D12 device")?;
    let folder = folder_with(&FILES)?;
    let xell = abi::load_xell(&folder).map_err(|e| format!("{}: {e}", abi::LOW_LATENCY))?;
    let fg = abi::load_fg(&folder).map_err(|e| format!("{}: {e}", abi::FRAME_GENERATION))?;
    super::xefg_mfg::prepare(fg.module).map_err(|e| format!("{}: {e}", abi::FRAME_GENERATION))?;
    let device = host.device.as_raw();
    let mut xell_handle: abi::Handle = std::ptr::null_mut();
    let made = unsafe { (xell.create)(device, &mut xell_handle) };
    if !abi::succeeded(made) || xell_handle.is_null() {
        return Err(format!("Xe Low Latency refused the card ({made})"));
    }
    let mut fg_handle: abi::Handle = std::ptr::null_mut();
    let made = unsafe { (fg.create)(device, &mut fg_handle) };
    if !abi::succeeded(made) || fg_handle.is_null() {
        unsafe { (xell.destroy)(xell_handle) };
        return Err(format!("{} ({made})", abi::fg_words(made)));
    }
    let (mut fg_version, mut xell_version) = (abi::Version::default(), abi::Version::default());
    let (linked, slept) = unsafe {
        (fg.version)(&mut fg_version);
        (xell.version)(&mut xell_version);
        (fg.logging)(fg_handle, abi::LOG_WARNING, fg_log, std::ptr::null_mut());
        (xell.logging)(xell_handle, abi::LOG_WARNING, xell_log);
        let slept = (xell.sleep_mode)(xell_handle, &abi::sleep_params(1));
        ((fg.latency)(fg_handle, xell_handle), slept)
    };
    if !abi::succeeded(slept) {
        tracing::warn!(result = slept, "XeSS frame generation: Xe Low Latency refused its sleep mode; frame generation goes on without it");
    }
    if !abi::succeeded(linked) {
        unsafe {
            (fg.destroy)(fg_handle);
            (xell.destroy)(xell_handle);
        }
        return Err(format!(
            "Xe Low Latency not linked to frame generation: {} ({linked})",
            abi::fg_words(linked)
        ));
    }
    let versions = format!(
        "frame generation {}, low latency {}",
        abi::version_text(fg_version).as_deref().unwrap_or("?"),
        abi::version_text(xell_version).as_deref().unwrap_or("?")
    );
    tracing::info!(folder = %folder.display(), "XeSS frame generation: {versions} loaded; the card accepted");
    Ok(Runtime {
        fg,
        xell,
        fg_handle: fg_handle as usize,
        xell_handle: xell_handle as usize,
        versions,
    })
}

pub(crate) fn swap_chain(
    factory: &IDXGIFactory2,
    queue: &ID3D12CommandQueue,
    hwnd: HWND,
    desc: &DXGI_SWAP_CHAIN_DESC1,
) -> Option<IDXGISwapChain3> {
    if PROXIED.load(Relaxed) {
        behind::ends();
        give_up("the swap chain was made again".to_owned());
        return None;
    }
    if FELL_BACK.load(Relaxed) {
        return None;
    }
    let rt = runtime()?;
    let params = abi::InitParams {
        swap_chain: std::ptr::null_mut(),
        flags: init_flags(),
        most_interpolated: abi::MOST_SUPPORTED,
        creation_node_mask: 1,
        visible_node_mask: 1,
        buffer_heap: std::ptr::null_mut(),
        buffer_heap_offset: 0,
        texture_heap: std::ptr::null_mut(),
        texture_heap_offset: 0,
        pipeline_library: std::ptr::null_mut(),
        ui_mode: abi::UI_AUTO,
    };
    let handle = rt.fg_handle as abi::Handle;
    let began = std::time::Instant::now();
    let way = match super::xefg_mfg::pace() {
        Some(super::xefg_mfg::Pace::Screen) => behind::Way::ByScreen,
        Some(super::xefg_mfg::Pace::Card) => behind::Way::ByCard,
        None if middle::paced_by_us() => behind::Way::WithTheMiddle,
        _ => behind::Way::Watches,
    };
    let paced = way != behind::Way::Watches;
    let under = (paced || crate::diag::present_times::asked()).then(|| behind::under(factory, queue, way));
    let made = unsafe {
        (rt.fg.init_from_desc)(
            handle,
            hwnd.0,
            std::ptr::from_ref(desc).cast(),
            std::ptr::null(),
            queue.as_raw(),
            factory.as_raw(),
            &params,
        )
    };
    let made_ms = began.elapsed().as_secs_f64() * 1e3;
    let unpaced = paced && !behind::there();
    drop(under);
    if !abi::succeeded(made) {
        behind::ends();
        not_taken(format!(
            "the proxy of the swap chain was not made: {} ({made})",
            abi::fg_words(made)
        ));
        if terminal() {
            FELL_BACK.store(true, Relaxed);
        }
        return None;
    }
    let mut given = params;
    let mut proxy: *mut c_void = std::ptr::null_mut();
    let (read, got) = unsafe {
        (
            (rt.fg.init_params)(handle, &mut given),
            (rt.fg.swap_chain_ptr)(handle, &IDXGISwapChain3::IID, &mut proxy),
        )
    };
    if !abi::succeeded(got) || proxy.is_null() {
        behind::ends();
        not_taken(format!(
            "the runtime gave no proxy of the swap chain: {} ({got})",
            abi::fg_words(got)
        ));
        return None;
    }
    let reported = if abi::succeeded(read) {
        given.most_interpolated
    } else {
        1
    };
    let most = held_within(offered_of(reported), if unpaced { Some(1) } else { super::xefg_mfg::ceiling() });
    if super::xefg_mfg::unlocked() && reported < super::xefg_mfg::MOST_GENERATED {
        tracing::warn!(
            reported,
            "XeSS frame generation: the unlocked runtime reports fewer generated frames than unlocked"
        );
    }
    MOST.store(most, Relaxed);
    PROXIED.store(true, Relaxed);
    tracing::info!(
        most_generated = most,
        reported,
        unlocked = super::xefg_mfg::unlocked(),
        flags = format_args!("{:#x}", params.flags),
        tearing = desc.Flags & DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32 != 0,
        buffers = desc.BufferCount,
        made_ms = format_args!("{made_ms:.0}"),
        "XeSS frame generation: the swap chain is the runtime's proxy; at most {}x",
        most + 1
    );
    Some(unsafe { IDXGISwapChain3::from_raw(proxy) })
}

fn init_flags() -> u32 {
    abi::INVERTED_DEPTH
}

fn fits(flags: u32, depth_inverted: bool, vectors_jittered: bool) -> bool {
    (flags & abi::INVERTED_DEPTH != 0) == depth_inverted
        && (flags & abi::JITTERED_MV != 0) == vectors_jittered
}

fn constants(f: &dlssfg::Handed, frame_ms: f32) -> abi::FrameConstants {
    frame_constants(
        &f.world_to_view,
        &f.view_to_clip,
        f.jitter,
        f.vectors_scale,
        f.vectors_size,
        f.reset,
        frame_ms,
    )
}

fn frame_constants(
    view: &[[f32; 4]; 4],
    projection: &[[f32; 4]; 4],
    jitter: [f32; 2],
    fraction: [f32; 2],
    vectors: [u32; 2],
    reset: bool,
    frame_ms: f32,
) -> abi::FrameConstants {
    abi::FrameConstants {
        view: abi::rows(view),
        projection: abi::rows(projection),
        jitter,
        vectors_scale: [0, 1].map(|i| fraction[i] * vectors[i] as f32),
        reset_history: u32::from(reset),
        frame_ms,
    }
}

pub(crate) struct Shown {
    pub(crate) back: *mut c_void,
    pub(crate) buffers: [u32; 2],
    pub(crate) rect: [u32; 4],
    pub(crate) hudless: Option<Arc<super::hudless::Picture>>,
}

fn tags_of(
    depth: [u32; 2],
    vectors: [u32; 2],
    rect: [u32; 4],
    buffers: [u32; 2],
    hudless: bool,
) -> super::frame_tags::FrameTags<(u32, [u32; 4])> {
    let mut tags = super::frame_tags::FrameTags::from([
        (abi::RES_DEPTH, [0, 0, depth[0], depth[1]]),
        (abi::RES_MOTION_VECTORS, [0, 0, vectors[0], vectors[1]]),
    ]);
    let whole = rect == [0, 0, buffers[0], buffers[1]];
    if hudless && whole {
        tags.push((abi::RES_HUDLESS, rect));
    }
    if !whole {
        tags.push((abi::RES_BACKBUFFER, rect));
    }
    tags
}

pub(crate) fn before_present(frame: u64, trace: &mut super::trace::Frame, shown: Shown) {
    if !live() {
        return;
    }
    super::runtime_middle::one_comes_after_the_title(trace.around.one_after);
    hands_over(frame, trace, shown);
    let (generated, place) = {
        let g = held(&GENERATION);
        (published(g.on, g.count), if g.middle.follows() { Place::First } else { Place::Alone })
    };
    behind::begins(generated, place);
    middle::presenting(false);
}

fn hands_over(frame: u64, trace: &mut super::trace::Frame, shown: Shown) {
    let Some(rt) = RUNTIME.get().and_then(|r| r.as_ref().ok()) else {
        return;
    };
    let _zone = coroq_telemetry::zone!("XeSS frame generation: the frame handed over");
    let mut g = held(&GENERATION);
    g.frames += 1;
    let now = std::time::Instant::now();
    let after_one = g.middle.title_comes(now);
    let interval_ms = g.frame_time.tick(now);
    let frame_ms = if after_one { interval_ms / 2.0 } else { interval_ms };
    g.requested = dlssfg::asked_for_streamline().1;
    let title_menu = super::title_menu_paused();
    let count = if title_menu { 0 } else { within_most(g.requested, MOST.load(Relaxed)) };
    if g.on && count != 0 && count != g.count {
        turn(rt, &mut g, 0);
        forget_confirmed(&mut g);
    }
    let taken = dlssfg::handed(!g.on);
    trace.proxy("XeSS", &taken);
    let id = held(&NUMBERS).of(frame).unwrap_or(frame as u32);
    let handle = rt.fg_handle as abi::Handle;
    if id != 0 {
        let set = unsafe { (rt.fg.present_id)(handle, id) };
        if !abi::succeeded(set) {
            g.seen.refused += 1;
        }
    } else {
        g.seen.no_id += 1;
    }
    if id == 0 || count == 0 || crate::presentation::reflex::xell_held_the_ticks() {
        let (why, said) = match count {
            0 if title_menu && super::waits_after_loading() => (super::pause_of_the_title().0, Pause::Loading),
            0 if title_menu => ("paused_menu", Pause::Menu),
            0 => ("bypass", Pause::Off),
            _ => ("no_frame_id", Pause::NoInputs),
        };
        trace.note(|d| d.decision = why);
        pause(said);
        switch(rt, &mut g, 0);
        return;
    }
    let inputs = match taken {
        Ok(f) if !trace.read_now => Some(f),
        _ => None,
    };
    let Some(f) = inputs else {
        g.without_inputs += 1;
        pause(Pause::NoInputs);
        switch(rt, &mut g, 0);
        return;
    };
    if !fits(init_flags(), f.depth_inverted, f.vectors_jittered) {
        trace.note(|d| d.decision = "flags");
        g.other_flags += 1;
        pause(Pause::Mismatch);
        switch(rt, &mut g, 0);
        return;
    }
    let mut f = f;
    f.reset = f.reset || super::runtime_middle::begins_anew(trace.around, after_one);
    if let Some(result) = tags(rt, id, &f, &shown, frame_ms, trace) {
        trace.note(|d| d.decision = "tags_refused");
        g.seen.refused += 1;
        g.strikes += 1;
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) < 8 {
            tracing::warn!(
                frame,
                result,
                "XeSS frame generation: a frame's tags or constants refused ({}): off for this present",
                abi::fg_words(result)
            );
        }
        pause(Pause::Tagging);
        switch(rt, &mut g, 0);
        if g.strikes >= STRIKES {
            drop(g);
            give_up(format!(
                "{STRIKES} frames' tags or constants refused in a row"
            ));
        }
        return;
    }
    g.strikes = 0;
    switch(rt, &mut g, count);
    pause(if g.on { Pause::None } else { Pause::Tagging });
    trace.note(|d| d.decision = if g.on { "handed" } else { "enable_failed" });
    g.handed += 1;
    if g.on {
        super::world_first::given("XeSS", g.count, f.reset);
        crate::host::middle::given_to_the_generator();
    }
    keeps(&mut g, Arc::new((f.keep.clone(), shown.hudless.clone())));
    if trace.around.one_after && g.on {
        let number = held(&NUMBERS).after(id);
        g.middle.goes_on_from(number.map(|number| middle::GoesOn { handed: f, hudless: shown.hudless, number, interval_ms }));
    }
}

fn keeps(g: &mut Generation, keep: Arc<dyn Any + Send + Sync>) {
    g.kept.push_back(keep);
    while g.kept.len() > KEPT {
        if let Some(old) = g.kept.pop_front() {
            crate::host::retire(old);
        }
    }
}

fn tags(rt: &Runtime, id: u32, f: &dlssfg::Handed, shown: &Shown, frame_ms: f32, trace: &mut super::trace::Frame) -> Option<i32> {
    let handle = rt.fg_handle as abi::Handle;
    let hudless = shown.hudless.as_ref().map(|p| p.texture.as_raw());
    let mut refused = None;
    for (kind, [left, top, width, height]) in tags_of(
        f.depth_size,
        f.vectors_size,
        shown.rect,
        shown.buffers,
        hudless.is_some(),
    ) {
        let (resource, state) = match kind {
            abi::RES_DEPTH => (f.depth.as_raw(), f.state),
            abi::RES_MOTION_VECTORS => (f.vectors.as_raw(), f.state),
            abi::RES_HUDLESS => {
                trace.note(|d| d.hudless = true);
                (hudless.unwrap_or(std::ptr::null_mut()), super::hudless::REST.0 as u32)
            }
            _ => (shown.back, 0),
        };
        let data = abi::ResourceData {
            kind,
            validity: abi::UNTIL_NEXT_PRESENT,
            base: abi::Size { x: left, y: top },
            size: abi::Size {
                x: width,
                y: height,
            },
            resource,
            state,
        };
        let result = unsafe { (rt.fg.tag)(handle, std::ptr::null_mut(), id, &data) };
        if !abi::succeeded(result) {
            refused.get_or_insert(result);
        }
    }
    let constants = constants(f, frame_ms);
    let set = unsafe { (rt.fg.constants)(handle, id, &constants) };
    if !abi::succeeded(set) {
        refused.get_or_insert(set);
    }
    refused
}

pub(super) const KEPT: usize = 6;

fn switch(rt: &Runtime, g: &mut Generation, count: u32) {
    let was = (g.on, g.count);
    turn(rt, g, count);
    if was != (g.on, g.count) {
        forget_confirmed(g);
    }
    dlssfg::through_xess(published(g.on, g.count));
}

fn forget_confirmed(g: &mut Generation) {
    g.confirmed.clear();
    super::confirmed::publish(None);
}

fn turn(rt: &Runtime, g: &mut Generation, count: u32) {
    let handle = rt.fg_handle as abi::Handle;
    if count == 0 {
        if g.on {
            unsafe { (rt.fg.enabled)(handle, 0) };
            g.on = false;
            g.owed = 0;
            g.again.off();
        }
        return;
    }
    if g.count != count {
        let set = unsafe { (rt.fg.interpolated)(handle, count) };
        if abi::succeeded(set) {
            g.count = count;
        } else {
            g.seen.refused += 1;
            refused_once(count, set, "the count");
            if count > 1 {
                MOST.store(g.count.clamp(1, count - 1), Relaxed);
            }
        }
    }
    if !g.on {
        let set = unsafe { (rt.fg.enabled)(handle, 1) };
        g.on = abi::succeeded(set);
        if g.on {
            super::world_first::made("XeSS");
            g.again.on(Pause::of(PAUSED.load(Relaxed)));
        } else {
            g.seen.refused += 1;
            refused_once(count, set, "turning it on");
        }
        static SAID: AtomicBool = AtomicBool::new(false);
        if g.on && !SAID.swap(true, Relaxed) {
            tracing::info!(
                count,
                "XeSS frame generation: on for the first time, {}x",
                count + 1
            );
        }
    }
}

fn refused_once(count: u32, result: i32, what: &str) {
    static SAID: AtomicU32 = AtomicU32::new(0);
    let bit = 1u32 << count.min(31);
    if SAID.fetch_or(bit, Relaxed) & bit == 0 {
        tracing::warn!(
            count,
            result,
            unlocked = super::xefg_mfg::unlocked(),
            "XeSS frame generation: the runtime refused {what} at {}x ({}): the count before stays",
            count + 1,
            abi::fg_words(result)
        );
    }
}

fn give_up(why: String) {
    if GAVE_UP.swap(true, Relaxed) {
        return;
    }
    if let Some(rt) = RUNTIME.get().and_then(|r| r.as_ref().ok()) {
        switch(rt, &mut held(&GENERATION), 0);
    }
    dlssfg::reserve_nothing();
    not_taken(format!("given up: {why}"));
}

pub(crate) fn after_present(shown: bool, trace: &mut super::trace::Frame) {
    if !live() {
        return;
    }
    middle::returned();
    let Some(rt) = RUNTIME.get().and_then(|r| r.as_ref().ok()) else {
        return;
    };
    let mut g = held(&GENERATION);
    if !g.on {
        SHOWN_EACH.store(0, Relaxed);
        return;
    }
    let mut status = abi::PresentStatus::default();
    let read = unsafe { (rt.fg.status)(rt.fg_handle as abi::Handle, &mut status) };
    SHOWN_EACH.store(shown_each(g.on, read, &status), Relaxed);
    let count = g.count;
    let extra = g.seen.confirm(shown, read, status, count);
    if shown {
        g.middle.made(extra);
        g.confirmed.push(extra);
        super::confirmed::publish(Some(&g.confirmed));
    }
    if !abi::succeeded(read) {
        return;
    }
    trace.note(|d| d.provider = Some((i64::from(status.result), status.presented)));
    if !abi::succeeded(status.result) {
        pause(Pause::Generating);
    }
    g.shown += u64::from(status.presented);
    crate::overlay::presents::provider(status.presented);
    if shown {
        let more = if confirm_on() { extra } else { super::streamline::shown_more(&mut g.owed, status.presented) };
        if more > 0 {
            crate::overlay::presents::generated(more);
        }
    }
    if status.result != g.result {
        g.result = status.result;
        tracing::info!(
            result = status.result,
            "XeSS frame generation: {}",
            abi::fg_words(status.result)
        );
    }
}

pub(crate) fn leaving() {
    behind::ends();
}

pub(crate) fn watched() -> bool {
    behind::there()
}

pub(crate) fn swap_chain_changing() {
    if !live() {
        return;
    }
    let mut g = held(&GENERATION);
    if let Some(rt) = RUNTIME.get().and_then(|r| r.as_ref().ok()) {
        switch(rt, &mut g, 0);
    }
    for old in g.kept.drain(..) {
        crate::host::retire(old);
    }
    g.middle = middle::Middle::NONE;
    g.frame_time.forget();
    SHOWN_EACH.store(0, Relaxed);
}

pub(crate) fn line() {
    if !asked() {
        return;
    }
    let mut g = held(&GENERATION);
    if !live() {
        return;
    }
    let shown = if g.handed > 0 {
        g.shown as f64 / g.handed as f64
    } else {
        0.0
    };
    tracing::info!(
        on = g.on,
        count = g.count,
        frames = g.frames,
        handed = g.handed,
        without_inputs = g.without_inputs,
        other_flags = g.other_flags,
        shown_per_frame = format_args!("{shown:.2}"),
        "XeSS frame generation: the last 5 s (frames handed over; pictures shown per frame handed over)"
    );
    let (seen, confirmed) = (g.seen, g.confirmed.hundredths());
    let (force, again) = (in_force(g.on, confirmed), g.again.told());
    tracing::info!(
        requested = g.requested,
        most = MOST.load(Relaxed),
        set = g.count,
        confirmed = format_args!("{:.2}", confirmed.map_or(0.0, |n| f64::from(n) / 100.0)),
        generated = seen.generated,
        hidden = seen.hidden,
        failed = seen.failed,
        disabled = seen.disabled,
        alone = seen.alone,
        no_id = seen.no_id,
        refused = seen.refused,
        unlocked = super::xefg_mfg::unlocked(),
        "XeSS frame generation: {force} in force, {}x asked, {}x at most; {again}. The counts are of generated pictures: asked, \
         most, set and confirmed for each of the title's; the runtime's word on the last 5 s",
        g.requested + 1,
        MOST.load(Relaxed) + 1
    );
    (g.frames, g.handed, g.without_inputs, g.other_flags, g.shown) = (0, 0, 0, 0, 0);
    g.seen = Seen::default();
    middle::line();
    if let Some(told) = behind::told() {
        tracing::info!("XeSS frame generation: its pictures, the last 5 s: {told}");
    }
}

pub(crate) fn xell_ready() -> bool {
    runtime().is_some()
}

fn xell_context() -> Option<(&'static abi::Xell, abi::Handle)> {
    if let Some(rt) = runtime() {
        return Some((&rt.xell, rt.xell_handle as abi::Handle));
    }
    low_latency::context()
}

const CARD_WORK_MOST: Duration = Duration::from_millis(250);

fn mode_waits_for_the_card(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn landed(sent: u64, finished: impl Fn() -> u64, most: Duration) -> bool {
    let began = Instant::now();
    while finished() < sent {
        if began.elapsed() >= most {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

pub(crate) fn xell_mode(mode: u32) -> bool {
    let Some((xell, handle)) = xell_context() else { return false };
    if mode_waits_for_the_card(std::env::var("COROQ_XELL_MODE_WAIT").ok().as_deref()) {
        let began = Instant::now();
        let free = landed(crate::host::started(), crate::host::finished, CARD_WORK_MOST);
        tracing::debug!(
            mode,
            free,
            waited_ms = format_args!("{:.1}", began.elapsed().as_secs_f64() * 1e3),
            "Xe Low Latency: its mode changes once the card has finished what it was sent (COROQ_XELL_MODE_WAIT)"
        );
    }
    abi::succeeded(unsafe { (xell.sleep_mode)(handle, &abi::sleep_params(mode)) })
}

static NUMBERS: Mutex<numbers::Numbers> = Mutex::new(numbers::Numbers::new());

#[cfg(test)]
pub(crate) static XELL_SLEEPS_MS_FOR_TEST: AtomicU64 = AtomicU64::new(0);

pub(crate) fn xell_sleep(frame: u64) -> bool {
    #[cfg(test)]
    if let ms @ 1.. = XELL_SLEEPS_MS_FOR_TEST.load(Relaxed) {
        std::thread::sleep(Duration::from_millis(ms));
        return true;
    }
    let Some((xell, handle)) = xell_context() else { return false };
    let sleeps = |id: u32| unsafe { (xell.sleep)(handle, id) };
    let (left_to_the_middle, id) = held(&NUMBERS).next();
    left_to_the_middle.map(sleeps);
    let result = sleeps(id);
    let slept = abi::succeeded(result);
    if slept {
        held(&NUMBERS).slept(frame, id, middle::may_come());
    } else {
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) < 8 {
            tracing::warn!(frame, id, result, "Xe Low Latency: its sleep failed (said 8 times at most)");
        }
    }
    slept
}

pub(crate) fn xell_marker(frame: u64, kind: u32) -> bool {
    let Some((xell, handle)) = xell_context() else { return false };
    let Some(id) = held(&NUMBERS).of(frame) else { return true };
    abi::succeeded(unsafe { (xell.marker)(handle, id, kind) })
}

pub(crate) fn xell_renumbered(frame: u64, to: u64) {
    held(&NUMBERS).renumbered(frame, to);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_latency_changes_its_mode_once_the_card_is_free() {
        let asked = AtomicU64::new(0);
        let finished = || asked.fetch_add(1, Relaxed);
        assert!(landed(3, finished, CARD_WORK_MOST));
        assert_eq!(asked.load(Relaxed), 4, "asked until the last list landed, and no more");
        assert!(landed(0, || 0, Duration::ZERO), "nothing was sent: nothing to wait for");
        assert!(!landed(9, || 8, Duration::from_millis(3)), "a card that never answers holds the game no longer than said");
        assert!(mode_waits_for_the_card(None) && mode_waits_for_the_card(Some("1")) && !mode_waits_for_the_card(Some("0")));
    }

    #[test]
    fn a_driver_too_old_is_told_from_a_card_that_cannot() {
        use crate::presentation::upscale::refusal::{CARD, DRIVER, FAILED, id_of};
        assert_eq!([-1, -2, 2, -11, -999].map(|result| id_of(abi::fg_words(result))), [CARD, DRIVER, DRIVER, FAILED, FAILED]);
    }

    #[test]
    fn the_generator_switch_takes_xess_by_name_and_number() {
        for (value, chosen, asked) in [
            (None, false, false),
            (None, true, true),
            (Some("xess"), false, true),
            (Some(" XeSS "), false, true),
            (Some("3"), false, true),
            (Some("1"), true, false),
            (Some("fsr"), true, false),
            (Some("intel"), true, true),
            (Some(""), false, false),
        ] {
            assert_eq!(chosen_by(value, chosen), asked, "{value:?} {chosen}");
        }
    }

    #[test]
    fn the_libraries_folder_falls_back_past_one_without_them() {
        let named = PathBuf::from(r"C:\sdk\xess-sr");
        let sub = PathBuf::from(r"C:\game\xess");
        let own = PathBuf::from(r"C:\game");
        let all = [named.clone(), sub.clone(), own.clone()];
        assert_eq!(pick_dir(&all, &FILES, |d: &Path| d == named), Ok(named.clone()));
        assert_eq!(pick_dir(&all, &FILES, |d: &Path| d == sub), Ok(sub.clone()));
        assert_eq!(pick_dir(&all, &FILES, |d: &Path| d == own), Ok(own.clone()));
        let why = pick_dir(&all, &FILES, |_: &Path| false).unwrap_err();
        assert!(why.contains("libxess_fg.dll and libxell.dll"), "{why}");
        assert!(why.contains(r"C:\game\xess") && why.contains("COROQ_XESS_PATH"), "{why}");
        assert!(pick_dir(&[], &FILES, |_: &Path| true).unwrap_err().contains("no folder"));
    }

    #[test]
    fn xess_presents_without_tearing_unless_asked() {
        let tear = DXGI_PRESENT_ALLOW_TEARING;
        assert_eq!(unsynced_flags(tear, || false), DXGI_PRESENT(0));
        assert_eq!(unsynced_flags(tear, || true), tear);
        assert_eq!(unsynced_flags(DXGI_PRESENT(0), || unreachable!()), DXGI_PRESENT(0));
        assert!(!tears_by(None) && !tears_by(Some("0")) && !tears_by(Some("off")));
        assert!(tears_by(Some("1")) && tears_by(Some(" On ")) && tears_by(Some("TRUE")));
    }

    #[test]
    fn a_card_that_says_none_still_gets_one_generated_frame() {
        assert_eq!(offered_of(0), 1);
        assert_eq!(offered_of(1), 1);
        assert_eq!(offered_of(3), 3);
        assert_eq!(offered_of(u32::MAX), super::super::xefg_mfg::MOST_GENERATED);
    }

    #[test]
    fn the_multiplier_shown_is_the_last_present_s_and_clears_on_a_plain_or_failed_one() {
        let status = |presented, result| abi::PresentStatus { presented, result, ..Default::default() };
        assert_eq!(shown_each(true, 0, &status(2, 0)), 2);
        for (enabled, read, presented, result) in [(true, 0, 1, 0), (true, 0, 0, 0), (true, -1, 2, 0), (true, 0, 2, -1), (false, 0, 2, 0)] {
            assert_eq!(shown_each(enabled, read, &status(presented, result)), 0, "{enabled} {read} {presented} {result}");
        }
        assert_eq!(shown_each(true, 0, &status(4, 0)), 4);
        for pause in Pause::ALL {
            assert_eq!(Pause::of(pause as u8), pause);
        }
        assert_eq!(Pause::of(200), Pause::None);
    }

    #[test]
    fn the_log_says_the_multiplier_in_force_and_why_it_was_turned_on_again() {
        for (on, hundredths, words) in [
            (false, Some(200), "off"),
            (true, None, "nothing generated"),
            (true, Some(0), "nothing generated"),
            (true, Some(100), "2x"),
            (true, Some(200), "3x"),
            (true, Some(198), "3x"),
            (true, Some(300), "4x"),
            (true, Some(150), "2.50x"),
        ] {
            assert_eq!(in_force(on, hundredths), words, "{on} {hundredths:?}");
        }
        let mut again = Again::default();
        again.on(Pause::None);
        assert_eq!(again.told(), "never turned on again", "the first time is not another time");
        for why in [Pause::NoInputs, Pause::Menu] {
            again.off();
            again.on(why);
        }
        again.on(Pause::Off);
        assert_eq!(again.told(), "turned on again: 2, the last one after a menu of the title");
        assert_eq!(again.told(), "never turned on again", "each 5 seconds stand alone");
    }

    #[test]
    fn the_status_says_what_xess_does_and_what_stands_in() {
        let running = |shown, pause| Facts {
            why: None,
            live: true,
            on: true,
            count: 1,
            requested: 1,
            most: 1,
            shown,
            pause,
            stand_in: None,
        };
        assert!(status_of(&running(2, Pause::None)).starts_with("XeSS generates 1 to each frame (2x)."));
        let held = status_of(&Facts { requested: 3, ..running(2, Pause::None) });
        assert!(held.contains("4x asked") && held.contains("2x"), "{held}");
        let waiting = status_of(&running(0, Pause::NoInputs));
        assert!(waiting.contains("waiting for frames") && !waiting.contains("generates 1"), "{waiting}");
        assert!(status_of(&Facts { on: false, ..running(0, Pause::Off) }).contains("paused"));
        assert!(status_of(&Facts { on: false, ..running(0, Pause::Menu) }).contains("a menu of the title is open"));
        assert!(status_of(&Facts { on: false, ..running(0, Pause::Loading) }).contains("after a loading screen"));
        assert!(Pause::ALL.iter().enumerate().all(|(at, &pause)| pause as usize == at && Pause::of(at as u8) == pause));
        assert!(status_of(&running(1, Pause::Mismatch)).contains("motion vectors"));
        assert!(status_of(&running(1, Pause::Tagging)).contains("refused"));
        assert!(status_of(&running(1, Pause::Generating)).contains("asked again"));
        let failed = Facts { why: Some("the proxy of the swap chain was not made"), live: false, ..running(0, Pause::None) };
        let line = status_of(&failed);
        assert!(line.starts_with("XeSS: not there: the proxy") && line.contains("without generation"), "{line}");
        let line = status_of(&Facts { stand_in: Some("FSR"), ..failed });
        assert!(line.contains("FSR frame generation stands in"), "{line}");
        assert_eq!(status_of(&Facts { live: false, ..running(0, Pause::None) }), "XeSS: taken at the next start.");
    }
}
