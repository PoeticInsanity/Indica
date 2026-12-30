// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::Interface;

use crate::device::object::This;
use crate::host::middle::{Because, not_made};

mod ahead;
#[cfg(test)]
mod driver_tests;
mod runtime;

pub(crate) use ahead::making;

use crate::presentation::asked_again::Rest;
use crate::presentation::upscale::ahead::Ahead;
use crate::presentation::upscale::dlss::{
    FFX_AUTO_EXPOSURE, FFX_DEPTH_INVERTED, FFX_DISPLAY_RESOLUTION_MV, FFX_HDR, FFX_MV_JITTERED,
};
use runtime::{
    Api, ENABLE_AUTOEXPOSURE, EXPOSURE_SCALE_TEXTURE, ExecuteParams, HIGH_RES_MV, Handle,
    INVERTED_DEPTH, InitParams, JITTERED_MV, LDR_INPUT_COLOR, LIBRARY, LOG_WARNING, PRESETS,
    RESPONSIVE_PIXEL_MASK, Size, Version, WIDEST, library_path, load, result_words, succeeded,
    version_text,
};

static API: OnceLock<Api> = OnceLock::new();
static PREPARED: OnceLock<Result<String, String>> = OnceLock::new();
static VERSION: OnceLock<Option<String>> = OnceLock::new();

static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
pub(crate) fn held_for_test() -> std::sync::MutexGuard<'static, ()> {
    lock()
}

pub const LEAST_SCALE: f32 = 0.334;

const ROOM: u32 = 8;

pub fn prepare() -> Result<String, String> {
    PREPARED
        .get_or_init(|| {
            let host = crate::host::host().ok_or("no host D3D12 device")?;
            let beside = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|dir| dir.join("xess")))
                .filter(|dir| dir.join(LIBRARY).is_file());
            let path = library_path(std::env::var("COROQ_XESS_PATH").ok().as_deref(), beside)?;
            let api = load(&path)?;
            let mut raw = Version::default();
            unsafe { (api.get_version)(&mut raw) };
            let version = version_text(raw);
            let began = std::time::Instant::now();
            let mut handle: Handle = std::ptr::null_mut();
            let made = crate::diag::start_memory::watch(
                crate::diag::start_memory::Made::Own,
                || "XeSS's probe context".to_owned(),
                || unsafe { (api.create)(host.device.as_raw(), &mut handle) },
            );
            let runtime = format!(
                "libxess {} at {}",
                version.as_deref().unwrap_or("?"),
                path.display()
            );
            if !succeeded(made) || handle.is_null() {
                return Err(format!("{} ({made}; {runtime})", result_words(made)));
            }
            let driver = unsafe {
                let driver = (api.optimal_driver)(handle);
                (api.destroy)(handle);
                driver
            };
            let _ = VERSION.set(version);
            let _ = API.set(api);
            Ok(format!(
                "{runtime}; the card accepted ({:.0} ms){}",
                began.elapsed().as_secs_f64() * 1e3,
                if driver == 2 {
                    "; the driver is older than XeSS wants: quality or speed may suffer"
                } else {
                    ""
                }
            ))
        })
        .clone()
}

pub(crate) fn folder() -> Result<std::path::PathBuf, String> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("xess")))
        .filter(|dir| dir.is_dir());
    let path = library_path(std::env::var("COROQ_XESS_PATH").ok().as_deref(), beside)?;
    Ok(path.parent().map(std::path::Path::to_path_buf).unwrap_or_default())
}

pub fn ready() -> bool {
    PREPARED.get().is_some_and(Result::is_ok)
}

pub fn unavailable() -> Option<&'static str> {
    match PREPARED.get() {
        Some(Ok(_)) => None,
        Some(Err(why)) => Some(why),
        None => Some("XeSS was not readied in this run"),
    }
}

pub fn version() -> Option<String> {
    VERSION.get().cloned().flatten()
}

unsafe extern "C" fn log_message(message: *const std::ffi::c_char, level: i32) {
    static SAID: AtomicU64 = AtomicU64::new(0);
    if message.is_null() || SAID.fetch_add(1, Relaxed) >= 50 {
        return;
    }
    let text = unsafe { std::ffi::CStr::from_ptr(message) }.to_string_lossy();
    let kind = if level >= 3 { "error" } else { "warning" };
    tracing::warn!(kind, "XeSS: the runtime says: {}", text.trim_end());
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Inputs {
    pub title_list: This,
    pub color: This,
    pub depth: This,
    pub vectors: This,
    pub exposure: This,
    pub reactive: This,
    pub output: This,
    pub jitter: [f32; 2],
    pub vectors_scale: [f32; 2],
    pub render: [u32; 2],
    pub upscale: [u32; 2],
    pub pre_exposure: f32,
    pub reset: bool,
    pub planes: [f32; 2],
    pub fov: f32,
}

impl Inputs {
    pub(crate) fn read(desc: *const u8) -> Self {
        fn at<T: Copy>(desc: *const u8, offset: usize) -> T {
            unsafe { desc.add(offset).cast::<T>().read_unaligned() }
        }
        let resource = |offset| at::<usize>(desc, offset) as This;
        Inputs {
            title_list: resource(0x10),
            color: resource(0x18),
            depth: resource(0x48),
            vectors: resource(0x78),
            exposure: resource(0xA8),
            reactive: resource(0xD8),
            output: resource(0x138),
            jitter: [at(desc, 0x168), at(desc, 0x16C)],
            vectors_scale: [at(desc, 0x170), at(desc, 0x174)],
            render: [at(desc, 0x178), at(desc, 0x17C)],
            upscale: [at(desc, 0x180), at(desc, 0x184)],
            pre_exposure: at(desc, 0x194),
            reset: at::<u8>(desc, 0x198) != 0,
            planes: [at(desc, 0x19C), at(desc, 0x1A0)],
            fov: at(desc, 0x1A4),
        }
    }
}

fn init_flags(ffx: u32, auto_exposure: bool, mask: bool) -> u32 {
    let mut flags = if auto_exposure {
        ENABLE_AUTOEXPOSURE
    } else {
        EXPOSURE_SCALE_TEXTURE
    };
    if mask {
        flags |= RESPONSIVE_PIXEL_MASK;
    }
    for (from, to) in [
        (FFX_DISPLAY_RESOLUTION_MV, HIGH_RES_MV),
        (FFX_DEPTH_INVERTED, INVERTED_DEPTH),
        (FFX_MV_JITTERED, JITTERED_MV),
    ] {
        if ffx & from != 0 {
            flags |= to;
        }
    }
    if ffx & FFX_HDR == 0 {
        flags |= LDR_INPUT_COLOR;
    }
    flags
}

fn flags_ahead(ctx_flags: u32, mask: bool) -> u32 {
    init_flags(ctx_flags, ctx_flags & FFX_AUTO_EXPOSURE != 0, mask)
}

fn mask_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = mask_by(std::env::var("COROQ_XESS_MASK").ok().as_deref());
        tracing::info!(on, "XeSS: the title's reactive mask as its responsive pixel mask (COROQ_XESS_MASK: on unless 0)");
        on
    })
}

fn mask_by(value: Option<&str>) -> bool {
    !value.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no"
        )
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Responsive {
    #[default]
    Never,
    Given,
    Lost,
}

impl Responsive {
    fn next(self, given: bool) -> Self {
        match (self, given) {
            (Self::Lost, _) | (Self::Given, false) => Self::Lost,
            (_, true) => Self::Given,
            (Self::Never, false) => Self::Never,
        }
    }
}

fn velocity_scale(scale: [f32; 2]) -> [f32; 2] {
    scale.map(|v| if v == 0.0 { 1.0 } else { v })
}

fn first_reset_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = first_reset_by(std::env::var("COROQ_XESS_FIRST_RESET").ok().as_deref());
        tracing::info!(
            on,
            "XeSS: an execution that does not follow the last one, a new context's first included, resets its history \
             (COROQ_XESS_FIRST_RESET)"
        );
        on
    })
}

fn first_reset_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn history_reset(asked: bool, lost: bool, on: bool) -> bool {
    asked || (lost && on)
}

fn exposure_multiplier(pre_exposure: f32) -> f32 {
    if pre_exposure.is_finite() && pre_exposure > 0.0 {
        1.0 / pre_exposure
    } else {
        1.0
    }
}

fn preset_from(render: [u32; 2], output: [u32; 2]) -> usize {
    let reaches = |most: f32| (0..2).all(|i| (render[i] as f32 + 1.0) * most >= output[i] as f32);
    PRESETS
        .iter()
        .position(|&(_, most, _)| reaches(most))
        .unwrap_or(WIDEST)
}

fn execute_params(inputs: &Inputs, resources: [*mut c_void; 6]) -> ExecuteParams {
    let [
        color,
        velocity,
        depth,
        exposure_scale_texture,
        responsive_mask,
        output,
    ] = resources;
    ExecuteParams {
        color,
        velocity,
        depth,
        exposure_scale_texture,
        responsive_mask,
        output,
        jitter: inputs.jitter,
        exposure_scale: 1.0,
        reset_history: u32::from(inputs.reset),
        input: Size {
            x: inputs.render[0],
            y: inputs.render[1],
        },
        color_base: Size::default(),
        velocity_base: Size::default(),
        depth_base: Size::default(),
        responsive_mask_base: Size::default(),
        reserved: Size::default(),
        output_base: Size::default(),
        descriptor_heap: std::ptr::null_mut(),
        descriptor_heap_offset: 0,
    }
}

struct Made {
    handle: usize,
    output: [u32; 2],
    flags: u32,
    range: [Size; 2],
    continuity: super::continuity::Continuity,
    answers: AtomicU64,
    waiting: Arc<Waiting>,
}

unsafe impl Send for Made {}
unsafe impl Sync for Made {}

struct Asked {
    params: ExecuteParams,
    velocity_scale: [f32; 2],
    exposure_multiplier: f32,
}

unsafe impl Send for Asked {}

#[derive(Default)]
struct Waiting {
    now: AtomicU32,
    most: AtomicU32,
}

struct Waits(Arc<Waiting>);

impl Waiting {
    fn one_more(self: &Arc<Waiting>) -> Waits {
        let waiting = self.now.fetch_add(1, Relaxed) + 1;
        if self.most.fetch_max(waiting, Relaxed) < waiting {
            tracing::info!(waiting, room = ROOM, "XeSS: the most of its answers that waited for the card at once so far");
        }
        Waits(self.clone())
    }

    fn has_room_for_one_between(&self) -> bool {
        const IT_AND_THE_TITLES_NEXT: u32 = 2;
        self.now.load(Relaxed) + IT_AND_THE_TITLES_NEXT <= ROOM
    }
}

impl Drop for Waits {
    fn drop(&mut self) {
        self.0.now.fetch_sub(1, Relaxed);
    }
}

impl Made {
    fn executes(&self, api: &Api, list: *mut c_void, asked: &Asked) -> Result<(), (&'static str, i32)> {
        let handle = self.handle as Handle;
        let [x, y] = asked.velocity_scale;
        let result = unsafe {
            evaluate(
                super::recovery::enabled(),
                (api.velocity_scale)(handle, x, y),
                (api.exposure_multiplier)(handle, asked.exposure_multiplier),
                || (api.execute)(handle, list, &asked.params),
            )
        };
        self.answers.fetch_add(1, Relaxed);
        result
    }

    fn called_again(
        self: &Arc<Made>,
        api: &'static Api,
        answer: u64,
        first: Asked,
        seen: Option<super::middle_motion::Seen>,
    ) -> crate::host::middle::Call {
        let made = self.clone();
        Box::new(move |list, asked| {
            let first = &first;
            let Some(_held) = super::lock_if_free(&LOCK) else { return not_made(Because::Held) };
            if made.answers.load(Relaxed) != answer {
                return not_made(Because::Answered);
            }
            if !made.waiting.has_room_for_one_between() {
                return false;
            }
            let mut params = ExecuteParams { reset_history: 0, ..first.params };
            let exact = seen.as_ref().and_then(|seen| seen.exact(list, asked.share, &asked.camera));
            let share = if exact.is_some() { 1.0 } else { asked.share };
            exact.iter().for_each(|vectors| params.velocity = vectors.as_raw());
            let velocity_scale = first.velocity_scale.map(|scale| scale * share);
            crate::host::retire_sent(made.waiting.one_more());
            made.executes(api, list.as_raw(), &Asked { params, velocity_scale, ..*first }).is_ok()
        })
    }

    fn serves(&self, output: [u32; 2], flags: u32, render: [u32; 2]) -> bool {
        let exposure = ENABLE_AUTOEXPOSURE | EXPOSURE_SCALE_TEXTURE;
        self.output == output
            && self.flags & !exposure == flags & !exposure
            && (self.flags & ENABLE_AUTOEXPOSURE != 0 || flags & ENABLE_AUTOEXPOSURE == 0)
            && self.holds(render)
    }

    fn holds(&self, render: [u32; 2]) -> bool {
        holds(self.range, render)
    }
}

fn holds([least, most]: [Size; 2], [w, h]: [u32; 2]) -> bool {
    (least.x..=most.x).contains(&w) && (least.y..=most.y).contains(&h)
}

struct Refusal {
    output: [u32; 2],
    flags: u32,
    retry: Vec<[Size; 2]>,
}

impl Refusal {
    fn blocks(&self, output: [u32; 2], flags: u32, render: [u32; 2]) -> bool {
        self.output == output
            && self.flags == flags
            && !self.retry.iter().any(|&r| holds(r, render))
    }

    fn select(
        &mut self,
        first: usize,
        render: [u32; 2],
        recover: bool,
        mut query: impl FnMut(usize) -> Option<[Size; 2]>,
    ) -> Option<(usize, [Size; 2])> {
        let end = if recover { first } else { 0 };
        for i in (first..PRESETS.len()).chain(0..end) {
            let Some(range) = query(i) else { continue };
            if holds(range, render) {
                self.retry.clear();
                return Some((i, range));
            }
            if recover {
                self.retry.push(range);
            }
        }
        None
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        let Some(api) = API.get() else { return };
        let _held = lock();
        let result = unsafe { (api.destroy)(self.handle as Handle) };
        if !succeeded(result) {
            tracing::warn!(result, "XeSS: a context could not be destroyed");
        }
        DROPPED.fetch_add(1, Relaxed);
    }
}

fn created(api: &Api, host: &crate::host::Host) -> Result<Handle, String> {
    let mut handle: Handle = std::ptr::null_mut();
    let result = unsafe { (api.create)(host.device.as_raw(), &mut handle) };
    if !succeeded(result) || handle.is_null() {
        return Err(format!("no context: {} ({result})", result_words(result)));
    }
    unsafe { (api.logging)(handle, LOG_WARNING, log_message) };
    Ok(handle)
}

fn make(
    api: &Api,
    built: Option<ahead::Built>,
    request: &mut Refusal,
    render: [u32; 2],
    first: usize,
) -> Result<Made, String> {
    let (output, flags) = (request.output, request.flags);
    let _zone = coroq_telemetry::zone!("upscaler: make the XeSS context");
    let host = crate::host::host().ok_or("no host D3D12 device")?;
    let _held = lock();
    let built_ahead = built.is_some();
    let handle = match built {
        Some(built) => built.taken(),
        None => created(api, host)?,
    };
    let destroyed = |why: String| -> Result<Made, String> {
        unsafe { (api.destroy)(handle) };
        Err(why)
    };
    let size = Size {
        x: output[0],
        y: output[1],
    };
    let fits = |preset: usize| {
        let (mut optimal, mut least, mut most) =
            (Size::default(), Size::default(), Size::default());
        let result = unsafe {
            (api.optimal)(
                handle,
                &size,
                PRESETS[preset].0,
                &mut optimal,
                &mut least,
                &mut most,
            )
        };
        succeeded(result).then_some([least, most])
    };
    let Some((preset, range)) = request.select(first, render, super::recovery::enabled(), fits)
    else {
        return destroyed(format!(
            "no preset takes a render of {}x{} to {}x{}",
            render[0], render[1], output[0], output[1]
        ));
    };
    let params = InitParams {
        output: size,
        quality: PRESETS[preset].0,
        flags,
        creation_node_mask: 1,
        visible_node_mask: 1,
        buffer_heap: std::ptr::null_mut(),
        buffer_heap_offset: 0,
        texture_heap: std::ptr::null_mut(),
        texture_heap_offset: 0,
        pipeline_library: std::ptr::null_mut(),
    };
    host.log_video_memory("right before the XeSS context is initialised");
    let began = std::time::Instant::now();
    let result = unsafe { (api.init)(handle, &params) };
    let init_ms = began.elapsed().as_secs_f64() * 1e3;
    host.log_video_memory("right after the XeSS context is initialised");
    if !succeeded(result) {
        return destroyed(format!(
            "not initialised: {} ({result})",
            result_words(result)
        ));
    }
    let mut xefx = Version::default();
    unsafe { (api.xefx_version)(handle, &mut xefx) };
    MADE.fetch_add(1, Relaxed);
    tracing::info!(
        render = format_args!("{}x{}", render[0], render[1]),
        output = format_args!("{}x{}", output[0], output[1]),
        preset = PRESETS[preset].2,
        takes = format_args!(
            "{}x{} to {}x{}",
            range[0].x, range[0].y, range[1].x, range[1].y
        ),
        flags = format_args!("{flags:#x}"),
        intel_xefx = version_text(xefx).as_deref().unwrap_or("none"),
        built_ahead,
        init_ms = format_args!("{init_ms:.0}"),
        "XeSS: context made"
    );
    Ok(Made {
        handle: handle as usize,
        output,
        flags,
        range,
        continuity: super::continuity::Continuity::new(),
        answers: AtomicU64::new(0),
        waiting: Default::default(),
    })
}

pub(crate) struct Context {
    ahead: Ahead<ahead::Built>,
    made: Mutex<Option<Arc<Made>>>,
    refused: Mutex<Option<(Refusal, Rest)>>,
    responsive: Mutex<Responsive>,
    dispatches: AtomicU64,
}

impl Context {
    #[cfg(test)]
    pub(crate) fn made_within(&self, patience: std::time::Duration) -> bool {
        self.ahead.ends_within(patience)
    }

    pub(crate) fn new() -> Self {
        Context {
            ahead: Ahead::of("XeSS"),
            made: Mutex::new(None),
            refused: Mutex::new(None),
            responsive: Mutex::new(Responsive::default()),
            dispatches: AtomicU64::new(0),
        }
    }

    pub(super) fn begin(&self, ctx_flags: u32) {
        let builds = API.get().is_some_and(|api| api.build.is_some());
        if !builds || !ahead::used() {
            return;
        }
        let (flags, told) = (flags_ahead(ctx_flags, mask_on()), ahead::announce());
        self.ahead.begin(move |context| {
            let built = ahead::build(flags, context).into_iter().collect();
            drop(told);
            super::recovery::prepare();
            built
        });
    }

    pub(super) fn goes_on_without(&self, patience: Duration, show: impl FnOnce() -> bool) -> bool {
        let shown = ahead::used() && !self.ahead.ends_within(patience) && show();
        if shown {
            self.ahead.went_on_without();
        }
        shown
    }

    fn responsive(&self) -> std::sync::MutexGuard<'_, Responsive> {
        self.responsive.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn takes_mask(&self) -> bool {
        mask_on() && *self.responsive() != Responsive::Lost
    }

    fn mask_given(&self, given: bool) -> bool {
        let mut held = self.responsive();
        let next = held.next(given);
        if next != *held {
            tracing::info!(
                "XeSS: {}",
                if next == Responsive::Given {
                    "the title's reactive mask is given as the responsive pixel mask"
                } else {
                    "the title's reactive mask is no longer there or not one XeSS reads; its context goes on without it"
                }
            );
        }
        *held = next;
        next == Responsive::Given
    }

    fn leave_mask(&self, why: &str) {
        *self.responsive() = Responsive::Lost;
        tracing::warn!(
            "XeSS: {why} with the title's reactive mask; its context goes on without it"
        );
    }

    fn for_dispatch(
        &self,
        api: &Api,
        output: [u32; 2],
        flags: u32,
        render: [u32; 2],
    ) -> Option<Arc<Made>> {
        let mut slot = self.made.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(made) = slot.as_ref().filter(|m| m.serves(output, flags, render)) {
            return Some(made.clone());
        }
        let mut refused = self.refused.lock().unwrap_or_else(|e| e.into_inner());
        if refused
            .as_ref()
            .is_some_and(|(r, rest)| r.blocks(output, flags, render) && !rest.over(Instant::now()))
        {
            return None;
        }
        let first = match slot.as_ref() {
            Some(m) if m.output == output && !m.holds(render) => WIDEST,
            _ => preset_from(render, output),
        };
        let mut request = Refusal {
            output,
            flags,
            retry: Vec::new(),
        };
        let built = self.ahead.take().pop().filter(|built| built.flags == flags);
        let built_ahead = built.is_some();
        let mut made = make(api, built, &mut request, render, first);
        if built_ahead && let Err(why) = &made {
            tracing::warn!("XeSS: {why}, with the programs built ahead; its context is made from nothing");
            request.retry.clear();
            made = make(api, None, &mut request, render, first);
        }
        let before = refused.take().filter(|(r, _)| r.output == output && r.flags == flags).map(|(_, rest)| rest);
        match made {
            Ok(made) => {
                let made = Arc::new(made);
                *slot = Some(made.clone());
                Some(made)
            }
            Err(why) => {
                *refused = Some((request, Rest::after(before, Instant::now())));
                REFUSED.fetch_add(1, Relaxed);
                tracing::error!("XeSS: {why}; the runtime refused the context");
                None
            }
        }
    }
}

static MADE: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);
static DONE: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);
static EMPTY: AtomicU64 = AtomicU64::new(0);

pub(crate) fn contexts_alive() -> u64 {
    MADE.load(Relaxed).saturating_sub(DROPPED.load(Relaxed))
}

pub(crate) fn evaluated() -> u64 {
    DONE.load(Relaxed)
}

pub(super) fn evaluate(
    guard: bool,
    velocity: i32,
    exposure: i32,
    execute: impl FnOnce() -> i32,
) -> Result<(), (&'static str, i32)> {
    if guard && !succeeded(velocity) {
        return Err(("velocity", velocity));
    }
    if guard && !succeeded(exposure) {
        return Err(("exposure", exposure));
    }
    let result = execute();
    if succeeded(result) {
        Ok(())
    } else {
        Err(("execute", result))
    }
}

pub(crate) fn dispatch(ctx: &Context, ctx_flags: u32, desc: *const u8) -> u32 {
    let _zone = coroq_telemetry::zone!("upscaler: XeSS dispatch");
    const FFX_OK: u32 = 0;
    const FFX_ERROR: u32 = 1;
    let Some(api) = API.get() else {
        return FFX_ERROR;
    };
    let inputs = Inputs::read(desc);
    let dispatch = ctx.dispatches.fetch_add(1, Relaxed) + 1;
    let mut code = FFX_ERROR;
    let mut ran = false;
    let between = crate::host::middle::upscaled_too("xess").then(|| crate::submission::list::room_between(inputs.title_list)).flatten();
    crate::submission::list::with_state(inputs.title_list, |list, state| {
        use crate::presentation::upscale::dlss::{input_resource, output_resource};
        ran = true;
        let _external = list.list.external_section();
        let _apart = between.as_ref().map(|between| between.apart().list.external_section());
        let raw = |r: Option<&windows::Win32::Graphics::Direct3D12::ID3D12Resource>| {
            r.map(|r| r.as_raw())
        };
        let found = (
            input_resource(list, inputs.color),
            raw(input_resource(list, inputs.depth)),
            input_resource(list, inputs.vectors),
            output_resource(list, inputs.output),
        );
        let (Some(color), Some(depth), Some(vectors), Some(out)) = found else {
            EMPTY.fetch_add(1, Relaxed);
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!(
                    colour = found.0.is_some(),
                    depth = found.1.is_some(),
                    motion_vectors = found.2.is_some(),
                    output = found.3.is_some(),
                    "XeSS: a dispatch lacks a host resource (false; said once; counted)"
                );
            }
            return;
        };
        let exposure = raw(input_resource(list, inputs.exposure));
        let auto_exposure = ctx_flags & FFX_AUTO_EXPOSURE != 0 || exposure.is_none();
        let lent = ctx
            .takes_mask()
            .then(|| super::dlss::mask::lend(list, inputs.reactive, inputs.render));
        let mut mask = raw(lent.as_ref().and_then(|l| l.texture));
        if lent.is_some() && !ctx.mask_given(mask.is_some()) {
            mask = None;
        }
        let made_for = |mask: bool| {
            ctx.for_dispatch(
                api,
                inputs.upscale,
                init_flags(ctx_flags, auto_exposure, mask),
                inputs.render,
            )
        };
        let mut made = made_for(mask.is_some());
        if made.is_none() && mask.take().is_some() {
            ctx.leave_mask("no context could be made");
            made = made_for(false);
        }
        let Some(made) = made else {
            EMPTY.fetch_add(1, Relaxed);
            return;
        };
        let texture = if made.flags & EXPOSURE_SCALE_TEXTURE != 0 {
            exposure.unwrap_or(std::ptr::null_mut())
        } else {
            std::ptr::null_mut()
        };
        let vector_area = if ctx_flags & super::dlss::FFX_DISPLAY_RESOLUTION_MV != 0 { inputs.upscale } else { inputs.render };
        let cleaned = if super::dlss::xess_sanitize() {
            let inputs = [(color, inputs.render), (vectors, vector_area)];
            super::dlss::sanitize_inputs(list, state, inputs, super::dlss::Fit::Source)
        } else {
            (None, None)
        };
        let color = cleaned.0.as_ref().unwrap_or(color);
        let vectors = cleaned.1.as_ref().unwrap_or(vectors);
        let mut params = execute_params(
            &inputs,
            [
                color.as_raw(),
                vectors.as_raw(),
                depth,
                texture,
                mask.unwrap_or(std::ptr::null_mut()),
                out.as_raw(),
            ],
        );
        let now = super::continuity::now_us();
        params.reset_history = u32::from(history_reset(
            inputs.reset,
            made.continuity.lost(dispatch, now),
            first_reset_on(),
        ));
        let asked = Asked {
            params,
            velocity_scale: velocity_scale(inputs.vectors_scale),
            exposure_multiplier: exposure_multiplier(inputs.pre_exposure),
        };
        crate::diag::card_time::own(list, "layer: XeSS upscaling");
        let marker = crate::diag::gpu_markers::enter_in(list, "XeSS upscaling");
        let called_on = between.as_ref().map_or(list, |between| {
            crate::diag::card_time::own(between.apart(), "layer: XeSS upscaling");
            between.apart()
        });
        let (result, answer) = {
            let _held = lock();
            (made.executes(api, called_on.list.as_raw(), &asked), made.answers.load(Relaxed))
        };
        made.continuity.evaluated(dispatch, now, result.is_ok());
        if result.is_err() && mask.is_some() {
            ctx.leave_mask("a dispatch failed");
        }
        match between.as_ref().filter(|_| result.is_ok()) {
            Some(between) => {
                let (inverted, render) = (ctx_flags & FFX_DEPTH_INVERTED != 0, inputs.render);
                let seen = input_resource(list, inputs.depth)
                    .filter(|_| ctx_flags & FFX_DISPLAY_RESOLUTION_MV == 0)
                    .and_then(|depth| super::middle_motion::Seen::of([depth, vectors], render, asked.velocity_scale, inverted));
                between.apart().note_called_again(made.called_again(api, answer, asked, seen));
            }
            None => list.note_goes_only_once(),
        }
        state.after_foreign(list);
        crate::diag::gpu_markers::exit_in(list, marker);
        let list = between.as_ref().map_or(list, |between| between.goes_on(list, state));
        lent.into_iter().for_each(|lent| lent.given_back_on(list));
        let output = made.output;
        list.hold(Box::new((made.waiting.one_more(), made)));
        if let Err((stage, result)) = result {
            FAILED.fetch_add(1, Relaxed);
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::error!(
                    stage,
                    result,
                    "XeSS: a dispatch failed ({}) (said once; counted)",
                    result_words(result)
                );
            }
            return;
        }
        DONE.fetch_add(1, Relaxed);
        code = FFX_OK;
        crate::diag::arc_rect::reconstructed(
            color,
            out,
            [params.input.x, params.input.y],
            output,
            [params.color_base.x, params.color_base.y],
            [params.output_base.x, params.output_base.y],
        );
        crate::presentation::upscale::sharpen::record(
            list,
            state,
            out.as_raw(),
            ctx_flags & FFX_HDR != 0,
            crate::presentation::upscale::dlss::XESS,
        );
        crate::presentation::framegen::dlssfg::dispatched(
            list,
            inputs.title_list,
            &crate::presentation::framegen::dlssfg::Dispatched {
                depth: inputs.depth,
                vectors: inputs.vectors,
                render: inputs.render,
                upscale: inputs.upscale,
                vectors_scale: inputs.vectors_scale,
                jitter: inputs.jitter,
                reset: params.reset_history != 0,
                planes: inputs.planes,
                fov: inputs.fov,
                depth_inverted: ctx_flags & FFX_DEPTH_INVERTED != 0,
                vectors_jittered: ctx_flags & FFX_MV_JITTERED != 0,
                vectors_at_output: ctx_flags & FFX_DISPLAY_RESOLUTION_MV != 0,
            },
        );
    });
    if let Some(between) = between {
        crate::submission::list::goes_between(inputs.title_list, between);
    }
    if !ran {
        EMPTY.fetch_add(1, Relaxed);
    }
    if code != FFX_OK {
        crate::presentation::framegen::dlssfg::missed_upscale(inputs.title_list);
    }
    code
}

#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) -> String {
    static REPORTED_DONE: AtomicU64 = AtomicU64::new(0);
    let per = |v: &AtomicU64| v.swap(0, Relaxed) as f64 / frames;
    format!(
        "XeSS {:.2} dispatched, {:.2} failed, {:.2} with nothing recorded; since the start {} contexts made, {} \
         destroyed, {} refused",
        super::counts::rate(&DONE, &REPORTED_DONE, frames),
        per(&FAILED),
        per(&EMPTY),
        MADE.load(Relaxed),
        DROPPED.load(Relaxed),
        REFUSED.load(Relaxed),
    )
}

#[cfg(test)]
mod mask_tests {
    use super::*;
    use crate::presentation::upscale::ahead::PATIENCE;

    #[test]
    fn a_driver_too_old_is_told_from_a_card_that_cannot() {
        use crate::presentation::upscale::refusal::{CARD, DRIVER, FAILED, id_of};
        assert_eq!([-1, -2, 2, -11, -999].map(|result| id_of(result_words(result))), [CARD, DRIVER, DRIVER, FAILED, FAILED]);
    }

    #[test]
    fn the_mask_is_given_unless_told_otherwise() {
        for on in [None, Some(""), Some("1"), Some("on")] {
            assert!(mask_by(on), "{on:?}");
        }
        for off in ["0", " Off ", "false", "no"] {
            assert!(!mask_by(Some(off)), "{off}");
        }
    }

    #[test]
    fn a_context_takes_the_mask_up_once_and_never_again_after_losing_it() {
        use Responsive::{Given, Lost, Never};
        let after = |given: &[bool]| {
            given
                .iter()
                .fold(Responsive::default(), |state, &g| state.next(g))
        };
        assert_eq!(after(&[]), Never);
        assert_eq!(after(&[false, false]), Never);
        assert_eq!(after(&[false, true]), Given);
        assert_eq!(after(&[true, true, true]), Given);
        assert_eq!(after(&[true, false]), Lost);
        assert_eq!(after(&[true, false, true, true]), Lost);
    }

    #[test]
    fn the_mask_goes_with_its_flag_and_only_with_it() {
        const EACH: u32 =
            FFX_HDR | FFX_DEPTH_INVERTED | FFX_MV_JITTERED | FFX_DISPLAY_RESOLUTION_MV;
        for ffx in [0, FFX_HDR, EACH] {
            for auto_exposure in [false, true] {
                let without = init_flags(ffx, auto_exposure, false);
                assert_eq!(without & RESPONSIVE_PIXEL_MASK, 0);
                assert_eq!(
                    init_flags(ffx, auto_exposure, true),
                    without | RESPONSIVE_PIXEL_MASK
                );
            }
        }
    }

    #[test]
    fn what_is_built_ahead_has_the_flags_of_the_titles_pictures() {
        for mask in [false, true] {
            for ctx_flags in [FFX_HDR, FFX_HDR | FFX_DEPTH_INVERTED, FFX_HDR | FFX_DISPLAY_RESOLUTION_MV, FFX_MV_JITTERED] {
                let exposed = |given: bool| init_flags(ctx_flags, !given, mask);
                assert_eq!(flags_ahead(ctx_flags, mask), exposed(true), "with its own exposure");
                assert_ne!(flags_ahead(ctx_flags, mask), exposed(false), "one that gives none has a context of its own");
                let auto = ctx_flags | FFX_AUTO_EXPOSURE;
                assert_eq!(flags_ahead(auto, mask), init_flags(auto, true, mask));
            }
        }
        assert_ne!(flags_ahead(FFX_HDR, true), flags_ahead(FFX_HDR, false));
    }

    #[test]
    fn pictures_go_on_while_the_programs_are_built_and_then_use_them() {
        let (end, ended) = std::sync::mpsc::channel::<()>();
        let ctx = Context::new();
        assert!(!ctx.goes_on_without(PATIENCE, || panic!("nothing is being built")));
        assert!(!making());
        let told = ahead::announce();
        assert!(making(), "whoever looks from here on sees it coming");
        ctx.ahead.begin(move |_| {
            let _told = told;
            let _ = ended.recv();
            Vec::new()
        });
        assert!(ctx.goes_on_without(PATIENCE, || true), "past its first half second");
        assert!(!ctx.goes_on_without(PATIENCE, || false), "one that cannot be shown without waits");
        end.send(()).unwrap();
        while making() || !ctx.ahead.ends_within(PATIENCE) {
            std::thread::yield_now();
        }
        assert!(!ctx.goes_on_without(PATIENCE, || panic!("the programs are there")));
    }

    #[test]
    fn an_image_in_the_middle_leaves_room_for_the_titles_next() {
        let waiting = Arc::new(Waiting::default());
        let mut waits: Vec<Waits> = (2..ROOM).map(|_| waiting.one_more()).collect();
        assert!(waiting.has_room_for_one_between(), "it and the title's next fill what is left");
        waits.push(waiting.one_more());
        assert!(!waiting.has_room_for_one_between());
        waits.remove(0);
        assert!(waiting.has_room_for_one_between(), "the card is done with one");
        drop(waits);
        assert_eq!((waiting.now.load(Relaxed), waiting.most.load(Relaxed)), (0, ROOM - 1));
    }

    #[test]
    fn a_context_made_with_the_mask_never_serves_a_dispatch_without_it() {
        let range = [Size { x: 960, y: 540 }, Size { x: 1920, y: 1080 }];
        let (output, render) = ([1920, 1080], [1280, 720]);
        let made = |mask| Made {
            handle: 0,
            output,
            flags: init_flags(FFX_HDR, true, mask),
            range,
            continuity: crate::presentation::upscale::continuity::Continuity::new(),
            answers: AtomicU64::new(0),
            waiting: Default::default(),
        };
        for (has, asks) in [(true, true), (false, false), (true, false), (false, true)] {
            assert_eq!(
                made(has).serves(output, init_flags(FFX_HDR, true, asks), render),
                has == asks
            );
        }
    }

    #[test]
    fn the_mask_is_read_from_its_own_field_and_handed_to_the_runtime() {
        let mut desc = [0u8; 0x1B0];
        for (offset, value) in [
            (0x10, 1usize),
            (0x18, 2),
            (0x48, 3),
            (0x78, 4),
            (0xA8, 5),
            (0xD8, 6),
            (0x108, 7),
            (0x138, 8),
        ] {
            desc[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        }
        let inputs = Inputs::read(desc.as_ptr());
        assert_eq!(
            [inputs.exposure, inputs.reactive, inputs.output].map(|r| r as usize),
            [5, 6, 8]
        );
        let params = execute_params(&inputs, [2, 4, 3, 5, 6, 8].map(|r: usize| r as *mut c_void));
        assert_eq!(params.responsive_mask as usize, 6);
        assert_eq!(
            [params.exposure_scale_texture, params.output].map(|r| r as usize),
            [5, 8]
        );
        assert_eq!(params.responsive_mask_base, Size::default());
    }
}
