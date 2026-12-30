// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod apart;
mod middle;
mod rules;

#[cfg(test)]
pub(crate) use middle::REFUSES_ONE_FOR_TEST;
pub(crate) use middle::{
    follows_the_middle, generated_with_the_middle, goes_with_the_middle, hands_over_the_middle, may_take_the_middle, serves_the_middle,
    takes_the_middle,
};

use std::any::Any;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{ID3D12CommandQueue, ID3D12GraphicsCommandList};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::Win32::Graphics::Dxgi::{IDXGISwapChain3, IDXGISwapChain4};
use windows::core::Interface;

use crate::host::middle::Around;
use crate::presentation::asked_again::{self, Rest};
use crate::presentation::framegen::{dlssfg, fsrfg, hudless, runtime_middle};
use crate::presentation::upscale::ffx::{self, Header};

const CREATE_WRAP: u64 = 0x0003_0001;
const CREATE_WRAP_VERSION: u64 = 0x0003_000B;
const HEADERS_VERSION: u32 = 4 << 22;

#[repr(C)]
struct Wrap {
    header: Header,
    swap_chain: *mut *mut c_void,
    queue: *mut c_void,
}

#[repr(C)]
struct WrapVersion {
    header: Header,
    version: u32,
}

const _: () = {
    assert!(size_of::<Wrap>() == 32);
    assert!(size_of::<WrapVersion>() == 24);
};

const HELD_FRAMES: usize = 4;

pub(crate) fn asked() -> bool {
    super::swap_maker::takes_amd()
}

pub(super) fn card_generates_fsr4() -> bool {
    static FOUND: OnceLock<bool> = OnceLock::new();
    if crate::host::host().is_none() {
        return false;
    }
    *FOUND.get_or_init(|| {
        crate::host::vendor() == 0x1002
            && ffx::prepare().is_ok()
            && ffx::versions(ffx::CREATE_FRAMEGENERATION).iter().any(|o| o.number().is_some_and(|[major, ..]| major >= 4))
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Made {
    buffers: [u32; 2],
    format: i32,
    render: [u32; 2],
    flags: u32,
}

struct Route {
    proxy: IDXGISwapChain4,
    context: Option<(fsrfg::Context, Made)>,
    apart: apart::Apart<Made, Making>,
    refused: Option<(Made, Rest)>,
    on: bool,
    held: VecDeque<Arc<dyn Any + Send + Sync>>,
    last: Option<Instant>,
    middle: middle::Middle,
}

struct Given {
    hudless: Option<Arc<hudless::Picture>>,
    rect: [i32; 4],
    buffers: [u32; 2],
    frame_ms: f32,
}

unsafe impl Send for Route {}

static ROUTE: Mutex<Option<Route>> = Mutex::new(None);

static TAKEN: AtomicBool = AtomicBool::new(false);

static HANDED: AtomicU64 = AtomicU64::new(0);
static NOT_ASKED: AtomicU64 = AtomicU64::new(0);
static IN_MENU: AtomicU64 = AtomicU64::new(0);
static READ_NOW: AtomicU64 = AtomicU64::new(0);
static PLACED: AtomicU64 = AtomicU64::new(0);
static NO_FRAME: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn taken() -> bool {
    TAKEN.load(Relaxed)
}

#[cfg(test)]
pub(crate) fn takes_for_test() {
    TAKEN.store(true, Relaxed);
}

pub(crate) fn on() -> bool {
    taken() && held(&ROUTE).as_ref().is_some_and(|r| r.on)
}

pub(crate) fn generates() -> bool {
    taken() && dlssfg::fsr_asked()
}

pub(crate) fn wrap(made: IDXGISwapChain3, queue: &ID3D12CommandQueue) -> IDXGISwapChain3 {
    if !asked() {
        return made;
    }
    match wrapped(&made, queue) {
        Ok((proxy, line)) => {
            tracing::info!("FSR frame generation on AMD's swap chain: {line}");
            proxy
        }
        Err(why) => {
            tracing::warn!(
                "FSR frame generation on AMD's swap chain not taken: {why}; the layer presents its own way"
            );
            made
        }
    }
}

fn wrapped(
    made: &IDXGISwapChain3,
    queue: &ID3D12CommandQueue,
) -> Result<(IDXGISwapChain3, String), String> {
    use crate::presentation::framegen::streamline;
    if streamline::handed() || streamline::live() {
        return Err("DLSS frame generation through Streamline holds the swap chain".to_owned());
    }
    ffx::prepare().map_err(|why| format!("no FidelityFX runtime ({why})"))?;
    let api = ffx::api().ok_or("no FidelityFX runtime")?;
    if ffx::device_removed() {
        return Err("the host device is removed".to_owned());
    }
    let offered = ffx::versions(CREATE_WRAP);
    let given: IDXGISwapChain4 = made
        .cast()
        .map_err(|e| format!("the swap chain is not an IDXGISwapChain4 ({e})"))?;
    let mut swap_chain = given.into_raw();
    let mut version = WrapVersion {
        header: Header::new(CREATE_WRAP_VERSION),
        version: HEADERS_VERSION,
    };
    let mut wrap = Wrap {
        header: Header {
            kind: CREATE_WRAP,
            next: &mut version.header,
        },
        swap_chain: &mut swap_chain,
        queue: queue.as_raw(),
    };
    let mut context: ffx::Context = std::ptr::null_mut();
    let result = unsafe { (api.create)(&mut context, &mut wrap.header, std::ptr::null()) };
    if result != ffx::OK || context.is_null() || swap_chain.is_null() {
        return Err(format!(
            "the runtime did not wrap the swap chain (FidelityFX {result})"
        ));
    }
    let proxy = unsafe { IDXGISwapChain4::from_raw(swap_chain) };
    take_waitable(&proxy);
    let running = ffx::provider(&mut context).map_or_else(|| "?".to_owned(), |o| o.label());
    let names: Vec<&str> = offered.iter().map(|o| o.name.as_str()).collect();
    let names = if names.is_empty() {
        "none listed".to_owned()
    } else {
        names.join(", ")
    };
    let presenting = IDXGISwapChain3::clone(&proxy);
    *held(&ROUTE) = Some(Route {
        proxy,
        context: None,
        apart: apart::Apart::default(),
        refused: None,
        on: false,
        held: VecDeque::new(),
        last: None,
        middle: middle::Middle::NONE,
    });
    TAKEN.store(true, Relaxed);
    Ok((
        presenting,
        format!(
            "the swap chain is AMD's proxy, version {running} (offered {names}); it generates and paces \
             FSR's frames, the layer's own presenting of them is off"
        ),
    ))
}

pub(crate) struct Shown {
    pub(crate) buffers: [u32; 2],
    pub(crate) format: DXGI_FORMAT,
    pub(crate) rect: [u32; 4],
    pub(crate) own: [u32; 2],
    pub(crate) hudless: Option<Arc<hudless::Picture>>,
    pub(crate) read_now: bool,
    pub(crate) around: Around,
}

pub(crate) fn before_present(list: &ID3D12GraphicsCommandList, shown: Shown) {
    if !taken() {
        return;
    }
    let _zone = coroq_telemetry::zone!("frame generation: hand a frame to AMD's swap chain");
    let mut route = held(&ROUTE);
    let Some(r) = route.as_mut() else { return };
    let now = Instant::now();
    let after_one = r.middle.title_comes(now);
    let anew = runtime_middle::begins_anew(shown.around, after_one);
    let rect = match rules::plan(
        dlssfg::fsr_asked(),
        super::title_menu_paused(),
        shown.read_now,
        shown.rect,
        shown.own,
        shown.buffers,
    ) {
        Ok(rect) => rect,
        Err(why) => {
            if matches!(why, rules::Plain::NotAsked) && asked_again::on() {
                r.refused = None;
            }
            match why {
                rules::Plain::NotAsked => &NOT_ASKED,
                rules::Plain::Menu => &IN_MENU,
                rules::Plain::ReadNow => &READ_NOW,
                rules::Plain::Placed => &PLACED,
            }
            .fetch_add(1, Relaxed);
            r.off(match why {
                rules::Plain::Menu => super::pause_of_the_title().1,
                _ => "FSR frame generation not asked for, or this frame not to be generated",
            });
            return;
        }
    };
    let Ok(frame) = dlssfg::handed(!r.on) else {
        NO_FRAME.fetch_add(1, Relaxed);
        r.off("a frame without the upscaler's inputs or camera");
        return;
    };
    let made = Made {
        buffers: shown.buffers,
        format: shown.format.0,
        render: frame.depth_size,
        flags: fsrfg::flags(
            frame.depth_inverted,
            frame.vectors_jittered,
            frame.vectors_at_output,
            shown.format,
        ),
    };
    if !r.context_for(made) {
        r.off("no frame generation context");
        return;
    }
    let hudless = shown
        .hudless
        .filter(|_| rules::hudless_fits(shown.own, shown.buffers));
    let step_ms = r.last.replace(now).map_or(0.0, |last| now.duration_since(last).as_secs_f32() * 1000.0);
    let reset = frame.reset || !r.on || anew;
    let given = Given { hudless, rect, buffers: shown.buffers, frame_ms: if after_one { step_ms / 2.0 } else { step_ms } };
    match r.gives(list, &frame, &given, reset) {
        Ok(()) => {
            GENERATES.store(true, Relaxed);
            super::world_first::given("AMD's swap chain", 1, reset);
            r.held.push_back(Arc::new((frame.keep.clone(), given.hudless.clone())));
            while r.held.len() > HELD_FRAMES {
                if let Some(old) = r.held.pop_front() {
                    crate::host::retire(old);
                }
            }
            if !r.on {
                r.on = true;
                dlssfg::generated_by_swap_chain(1);
                tracing::info!(
                    buffers = format_args!("{}x{}", shown.buffers[0], shown.buffers[1]),
                    rect = ?rect,
                    hudless = given.hudless.is_some(),
                    "FSR frame generation on AMD's swap chain: on"
                );
            }
            crate::host::middle::given_to_the_generator();
            if shown.around.one_after {
                r.middle.goes_on_from(Some(middle::GoesOn { handed: frame, given: Given { frame_ms: step_ms / 2.0, ..given } }));
            }
        }
        Err(why) => {
            r.refuses(&why);
            r.on = true;
            r.off("a hand-over failed");
        }
    }
}

static WAITABLE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static DRAINED: AtomicU64 = AtomicU64::new(0);
const DRAIN_MOST: u32 = 8;

fn drain_on(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim), Some("0" | "off" | "false"))
}

fn take_waitable(proxy: &IDXGISwapChain4) {
    if !drain_on(std::env::var("COROQ_FSR_WAITABLE_DRAIN").ok().as_deref()) {
        tracing::info!("FSR frame generation: AMD's swap chain's waitable object is not taken (COROQ_FSR_WAITABLE_DRAIN=0)");
        return;
    }
    let handle = unsafe { proxy.GetFrameLatencyWaitableObject() };
    if handle.is_invalid() || handle.0.is_null() {
        return;
    }
    let old = WAITABLE.swap(handle.0 as usize, Relaxed);
    if old != 0 {
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(windows::Win32::Foundation::HANDLE(old as *mut c_void)) };
    }
    tracing::info!(
        "FSR frame generation: AMD's swap chain's waitable object is taken after every present without waiting, so \
         its signal thread does not spin a core (COROQ_FSR_WAITABLE_DRAIN=0 turns it off)"
    );
}

fn drain_handle(handle: usize, most: u32) -> u32 {
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::WaitForSingleObject;
    let mut taken = 0;
    while taken < most && unsafe { WaitForSingleObject(HANDLE(handle as *mut c_void), 0) } == WAIT_OBJECT_0 {
        taken += 1;
    }
    taken
}

static GENERATES: AtomicBool = AtomicBool::new(false);

pub(crate) fn presented(shown: bool) {
    if !taken() {
        return;
    }
    if GENERATES.swap(false, Relaxed) && shown {
        crate::overlay::presents::generated(1);
    }
    let handle = WAITABLE.load(Relaxed);
    if handle == 0 {
        return;
    }
    let taken = drain_handle(handle, DRAIN_MOST);
    DRAINED.fetch_add(u64::from(taken), Relaxed);
}

pub(crate) fn submitted() {
    if taken()
        && crate::presentation::antilag::proxy_pending()
        && let Some(r) = held(&ROUTE).as_ref()
    {
        crate::presentation::antilag::give_to_swap_chain(&r.proxy, r.on);
    }
}

pub(crate) fn present_plain() {
    if !taken() {
        return;
    }
    if let Some(r) = held(&ROUTE).as_mut() {
        r.off("a present of the layer's own");
        crate::presentation::antilag::give_to_swap_chain(&r.proxy, false);
    }
}

fn off_the_presenting_thread() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_FSR_CONTEXT_APART").ok().is_none_or(|v| v.trim() != "0"))
}

struct Making {
    context: Result<fsrfg::Context, String>,
    took: Duration,
}

fn make(made: Made) -> Making {
    let began = Instant::now();
    let context = fsrfg::Context::make(made.buffers, DXGI_FORMAT(made.format), made.render, made.flags, None);
    Making { context, took: began.elapsed() }
}

impl Route {
    fn gives(&mut self, list: &ID3D12GraphicsCommandList, frame: &dlssfg::Handed, given: &Given, reset: bool) -> Result<(), String> {
        let [right, up, forward, position] = frame.axes;
        let (context, _) = self.context.as_ref().ok_or("no frame generation context")?;
        let before = if context.is_fsr3() { frame.depth_before(list) } else { None };
        let handed = fsrfg::Handed {
            depth: before.unwrap_or(&frame.depth),
            vectors: &frame.vectors,
            render: frame.depth_size,
            jitter: frame.jitter,
            vectors_scale: frame.given_vectors_scale,
            planes: frame.given_planes,
            fov: frame.given_fov,
            frame_ms: given.frame_ms,
            reset,
            position,
            up,
            right,
            forward,
            rect: given.rect,
            hudless: given.hudless.as_ref().map(|h| &h.texture),
        };
        context.hand_over(list, self.proxy.as_raw(), &handed)?;
        HANDED.fetch_add(1, Relaxed);
        Ok(())
    }

    fn refuses(&self, why: &str) {
        FAILED.fetch_add(1, Relaxed);
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::error!(
                "FSR frame generation on AMD's swap chain: {why}; the frame is shown as it is (said once; counted)"
            );
        }
    }

    fn context_for(&mut self, made: Made) -> bool {
        if self.context.as_ref().is_some_and(|(_, m)| *m == made) {
            return true;
        }
        let before = self.refused.filter(|(what, _)| *what == made).map(|(_, rest)| rest);
        if before.is_some_and(|rest| !rest.over(Instant::now())) {
            return false;
        }
        self.off("a frame generation context for other pictures");
        if let Some((old, _)) = self.context.take() {
            crate::host::retire(old);
        }
        let Making { context, took } = if off_the_presenting_thread() {
            let unfit = |old: Making| drop(old.context.map(crate::host::retire));
            match self.apart.take("coroq-fsr-swap", made, move || make(made), unfit) {
                Some(making) => making,
                None => return false,
            }
        } else {
            make(made)
        };
        match context {
            Ok(context) => {
                tracing::info!(
                    buffers = format_args!("{}x{} format {}", made.buffers[0], made.buffers[1], made.format),
                    render = format_args!("{}x{}", made.render[0], made.render[1]),
                    flags = format_args!("{:#x}", made.flags),
                    version = %context.provider.label(),
                    from_driver = context.provider.from_driver(),
                    card_memory_mb = context.memory / (1 << 20),
                    made_ms = took.as_millis(),
                    "FSR frame generation on AMD's swap chain: context made"
                );
                self.context = Some((context, made));
                self.refused = None;
                super::world_first::made("AMD's swap chain");
                true
            }
            Err(why) => {
                let rest = Rest::after(before, Instant::now());
                tracing::error!(
                    refusals = rest.times(),
                    buffers = format_args!(
                        "{}x{} format {}",
                        made.buffers[0], made.buffers[1], made.format
                    ),
                    render = format_args!("{}x{}", made.render[0], made.render[1]),
                    "FSR frame generation on AMD's swap chain: {why}; {} for these pictures",
                    if asked_again::on() { "asked for again later" } else { "not asked again" }
                );
                dlssfg::reserve_nothing();
                self.refused = Some((made, rest));
                false
            }
        }
    }

    fn off(&mut self, why: &str) {
        if !self.on {
            return;
        }
        self.on = false;
        self.last = None;
        dlssfg::generated_by_swap_chain(0);
        if let Some((context, _)) = self.context.as_ref()
            && let Err(e) = context.hand_nothing(self.proxy.as_raw())
        {
            tracing::warn!("FSR frame generation on AMD's swap chain: {e}");
        }
        tracing::info!("FSR frame generation on AMD's swap chain: off ({why})");
    }
}

pub(crate) fn status(version: &str) -> String {
    if held(&ROUTE).as_ref().is_some_and(|r| r.on) {
        format!("FSR generates 1 to each frame (2x), by {version}, on AMD's swap chain.")
    } else {
        "FSR on AMD's swap chain: from the next frame of play.".to_owned()
    }
}

pub(crate) fn line() {
    let drained = DRAINED.swap(0, Relaxed);
    if drained != 0 {
        tracing::info!(drained, "FSR frame generation: signals of AMD's swap chain's waitable object taken (COROQ_FSR_WAITABLE_DRAIN)");
    }
    if !taken() {
        return;
    }
    middle::line();
    let take = |v: &AtomicU64| v.swap(0, Relaxed);
    let handed = take(&HANDED);
    let (not_asked, in_menu, read_now, placed, no_frame, failed) = (
        take(&NOT_ASKED),
        take(&IN_MENU),
        take(&READ_NOW),
        take(&PLACED),
        take(&NO_FRAME),
        take(&FAILED),
    );
    if handed + not_asked + in_menu + read_now + placed + no_frame + failed == 0 {
        return;
    }
    tracing::debug!(
        "FSR frame generation on AMD's swap chain since the last line: {handed} frames handed over; shown as they are: \
         {not_asked} not asked for, {in_menu} under a title menu or after a loading screen, {read_now} read back at once, \
         {placed} not at their own size in the buffer, {no_frame} without the upscaler's inputs or camera, {failed} refused by the runtime"
    );
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R10G10B10A2_UNORM;

    use super::*;

    #[test]
    #[ignore = "makes FSR's generator on a card of this PC, seconds"]
    fn no_picture_waits_for_the_generator() {
        crate::host::host().expect("a Direct3D 12 device");
        ffx::prepare().expect("FSR");
        let mut apart = apart::Apart::default();
        for render in [[1712, 960], [2560, 1440], [1712, 960]] {
            let format = DXGI_FORMAT_R10G10B10A2_UNORM;
            let made = Made { buffers: [2560, 1440], format: format.0, render, flags: fsrfg::flags(true, false, false, format) };
            let (mut pictures, mut longest) = (0, Duration::ZERO);
            let making = loop {
                let asked = Instant::now();
                let there = apart.take("coroq-fsr-swap", made, move || make(made), |_| {});
                longest = longest.max(asked.elapsed());
                match there {
                    Some(making) => break making,
                    None => pictures += 1,
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            let context = making.context.expect("FSR's generator");
            println!(
                "{}x{}: {} made in {:.1} ms, {pictures} pictures without it, held {:.2} ms at most",
                render[0],
                render[1],
                context.provider.label(),
                making.took.as_secs_f64() * 1e3,
                longest.as_secs_f64() * 1e3
            );
            assert!(pictures > 0 && longest < making.took);
        }
    }
}
