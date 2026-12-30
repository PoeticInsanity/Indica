// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod ahead;
#[cfg(test)]
mod driver_tests;

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::core::Interface;

use ahead::{Coming, Ready};

use crate::host::middle::{Because, not_made};
use crate::presentation::middle_image::{FSR4, FSR4_LIGHT, takes_regeneration};
use crate::presentation::upscale::ffx::models::{self, Model, Refusal};
use crate::presentation::upscale::ffx::{self, Header};
use crate::device::object::This;

#[repr(C)]
#[derive(Clone, Copy)]
struct CreateUpscale {
    header: Header,
    flags: u32,
    max_render: [u32; 2],
    max_upscale: [u32; 2],
    message: Option<Message>,
}

#[repr(C)]
struct UpscaleVersion {
    header: Header,
    version: u32,
}

#[repr(C)]
struct OverrideVersion {
    header: Header,
    version_id: u64,
}

type Message = unsafe extern "C" fn(kind: u32, text: *const u16);

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct DispatchUpscale {
    header: Header,
    pub(super) command_list: *mut c_void,
    pub(super) resources: [ffx::Resource; 7],
    pub(super) jitter: [f32; 2],
    vectors_scale: [f32; 2],
    pub(super) render: [u32; 2],
    pub(super) upscale: [u32; 2],
    sharpen: u8,
    sharpness: f32,
    frame_ms: f32,
    pre_exposure: f32,
    pub(super) reset: u8,
    planes: [f32; 2],
    fov: f32,
    meters: f32,
    flags: u32,
}

const _: () = {
    assert!(std::mem::size_of::<ffx::Resource>() == 0x30);
    assert!(std::mem::size_of::<CreateUpscale>() == 0x30);
    assert!(std::mem::offset_of!(DispatchUpscale, jitter) == 0x168);
    assert!(std::mem::offset_of!(DispatchUpscale, sharpness) == 0x18C);
    assert!(std::mem::offset_of!(DispatchUpscale, reset) == 0x198);
    assert!(std::mem::size_of::<DispatchUpscale>() == 0x1B0);
};

const DEPTH_SLOT: usize = 1;
const VECTORS_SLOT: usize = 2;
const EXPOSURE_SLOT: usize = 3;
pub(super) const OUTPUT_SLOT: usize = 6;
const INPUT_SLOTS: [usize; 3] = [0, 1, 2];

const DISPLAY_RESOLUTION_MV: u32 = 1 << 1;
const MV_JITTERED: u32 = 1 << 2;
const DEPTH_INVERTED: u32 = 1 << 3;

static PREPARE_OUTCOME: OnceLock<Result<String, String>> = OnceLock::new();

pub fn prepare() -> Result<String, String> {
    PREPARE_OUTCOME
        .get_or_init(|| {
            let line = ffx::prepare()?;
            if ffx::versions(ffx::CREATE_UPSCALE).is_empty() {
                return Err(format!("{} ({line})", super::refusal::FSR_NOT_HERE));
            }
            super::regeneration::prepare();
            Ok(line)
        })
        .clone()
}

pub fn ready() -> bool {
    PREPARE_OUTCOME.get().is_some_and(Result::is_ok)
}

#[derive(Clone)]
struct Running {
    provider: ffx::Offered,
    light: bool,
}

impl Running {
    fn named(&self) -> &'static str {
        match self.provider.is_fsr4() {
            true if self.light => FSR4_LIGHT,
            true => FSR4,
            false => "fsr",
        }
    }
}

pub fn named_by(version: Option<&str>) -> Option<&'static str> {
    Some(match ffx::asked_version(version)?.model() {
        Some(Model::Light) => FSR4_LIGHT,
        Some(Model::Full) => FSR4,
        None => "fsr",
    })
}

static LAST_PROVIDER: Mutex<Option<Running>> = Mutex::new(None);
static FSR4_REFUSED: AtomicBool = AtomicBool::new(false);

fn last_provider() -> std::sync::MutexGuard<'static, Option<Running>> {
    LAST_PROVIDER.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn drawn_by() -> &'static str {
    last_provider().as_ref().map_or("fsr", Running::named)
}

pub(super) fn asked_version() -> Option<&'static ffx::Asked> {
    static ASKED: OnceLock<Option<ffx::Asked>> = OnceLock::new();
    ASKED
        .get_or_init(|| {
            let asked = ffx::asked_version(std::env::var("COROQ_FSR_VERSION").ok().as_deref());
            if let Some(version) = &asked {
                tracing::info!(?version, "FSR: upscaler version asked for (COROQ_FSR_VERSION)");
            }
            asked
        })
        .as_ref()
}

fn fsr4_by_default() -> bool {
    crate::pipeline::is_rdna4(crate::host::vendor(), crate::host::device_id())
}

pub(crate) fn preferred(offered: &[ffx::Offered]) -> Option<&ffx::Offered> {
    if FSR4_REFUSED.load(Relaxed) {
        return ffx::preferred(offered, false, None);
    }
    ffx::preferred(offered, fsr4_by_default(), asked_version())
}

pub fn served() -> Option<ffx::Served> {
    match last_provider().clone() {
        Some(Running { provider, light }) => Some(ffx::Served { light, ..provider.served(true) }),
        None if ready() => preferred(&ffx::versions(ffx::CREATE_UPSCALE)).map(|offered| offered.served(false)),
        None => None,
    }
}

pub fn version() -> Option<String> {
    served().map(|s| s.version)
}

pub fn makes_fsr4_ready() -> bool {
    ahead::making()
}

pub fn fsr4() -> ffx::Fsr4 {
    static OFFERED: OnceLock<Vec<ffx::Offered>> = OnceLock::new();
    if OFFERED.get().is_none() && ffx::api().is_some() {
        let asked = ffx::versions(ffx::CREATE_UPSCALE);
        if !asked.is_empty() {
            let _ = OFFERED.set(asked);
        }
    }
    let running = last_provider().clone().map(|running| running.provider);
    let offered = OFFERED.get().map(Vec::as_slice).unwrap_or_default();
    let card = if offered.is_empty() { ffx::OnCard::default() } else { models::on_this_card() };
    ffx::fsr4(offered, running.as_ref(), preferred(offered), card, FSR4_REFUSED.load(Relaxed))
}

struct SharedContext {
    context: Mutex<Live>,
    dispatches: AtomicU64,
    asked_again: AtomicBool,
    continuity: super::continuity::Continuity,
}

struct Live {
    drawing: Drawing,
    regeneration: Option<super::regeneration::Stage>,
}

struct Asked(DispatchUpscale);

unsafe impl Send for Asked {}

impl SharedContext {
    fn called_again(
        self: &Arc<SharedContext>,
        api: &'static ffx::Api,
        answer: u64,
        asked: DispatchUpscale,
        seen: Option<super::middle_motion::Seen>,
        regenerated: Option<super::regeneration::Again>,
    ) -> crate::host::middle::Call {
        let (runtime, first) = (self.clone(), Asked(asked));
        Box::new(move |list, asked| {
            let first = &first;
            let mut d = first.0;
            let Some(mut context) = super::lock_if_free(&runtime.context) else { return not_made(Because::Held) };
            if runtime.dispatches.load(Relaxed) != answer {
                return not_made(Because::Answered);
            }
            if ffx::device_removed() {
                return false;
            }
            d.command_list = list.as_raw();
            let exact = seen.as_ref().and_then(|seen| seen.exact(list, asked.share, &asked.camera));
            if let Some(again) = &regenerated {
                let stage = context.regeneration.as_mut();
                let Some(filtered) = stage.and_then(|stage| stage.called_again(list, again, exact.as_ref(), asked)) else {
                    return false;
                };
                d.resources[0] = filtered;
            }
            match exact {
                Some(vectors) => d.resources[VECTORS_SLOT] = ffx::resource(&vectors, ffx::STATE_COMPUTE_READ),
                None => d.vectors_scale = d.vectors_scale.map(|scale| scale * asked.share),
            }
            d.frame_ms *= asked.by;
            d.reset = 0;
            let ok = unsafe { (api.dispatch)(&mut context.drawing.handle.0, &d.header) == ffx::OK };
            if let Some(stage) = context.regeneration.as_mut().filter(|_| !ok) {
                stage.skip();
            }
            runtime.asked_again.store(ok, Relaxed);
            ok
        })
    }
}

struct Drawing {
    handle: Handle,
    terms: Terms,
    coming: Coming,
}

unsafe impl Send for SharedContext {}
unsafe impl Sync for SharedContext {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Terms {
    flags: u32,
    max_render: [u32; 2],
    max_upscale: [u32; 2],
    headers: Option<u32>,
}

struct Handle(ffx::Context);

unsafe impl Send for Handle {}

impl Handle {
    const NONE: Handle = Handle(std::ptr::null_mut());
}

impl Drop for Handle {
    fn drop(&mut self) {
        let Some(api) = ffx::api().filter(|_| !self.0.is_null()) else { return };
        let result = unsafe { (api.destroy)(&mut self.0, std::ptr::null()) };
        if result != ffx::OK {
            tracing::warn!(result, "FSR: a context could not be destroyed");
        }
        CONTEXTS_DROPPED.fetch_add(1, Relaxed);
    }
}

pub(crate) struct Context {
    runtime: Option<Arc<SharedContext>>,
}

static CONTEXTS_MADE: AtomicU64 = AtomicU64::new(0);
static CONTEXTS_DROPPED: AtomicU64 = AtomicU64::new(0);
static CONTEXTS_REFUSED: AtomicU64 = AtomicU64::new(0);
static DISPATCHES_DONE: AtomicU64 = AtomicU64::new(0);
static DISPATCHES_FAILED: AtomicU64 = AtomicU64::new(0);
static DISPATCHES_EMPTY: AtomicU64 = AtomicU64::new(0);

pub(crate) fn contexts_alive() -> u64 {
    CONTEXTS_MADE.load(Relaxed).saturating_sub(CONTEXTS_DROPPED.load(Relaxed))
}

pub(crate) fn evaluated() -> u64 {
    DISPATCHES_DONE.load(Relaxed)
}

unsafe extern "C" fn log_runtime_message(kind: u32, text: *const u16) {
    static MESSAGES_LOGGED: AtomicU64 = AtomicU64::new(0);
    if text.is_null() || MESSAGES_LOGGED.fetch_add(1, Relaxed) >= 50 {
        return;
    }
    let mut len = 0;
    while unsafe { text.add(len).read() } != 0 {
        len += 1;
    }
    let text = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) });
    let kind = if kind == 0 { "error" } else { "warning" };
    tracing::warn!(kind, "FSR: the runtime says: {}", text.trim_end());
}

fn read_header_version(desc: *const u8) -> Option<u32> {
    let mut next = unsafe { desc.cast::<Header>().read_unaligned() }.next;
    for _ in 0..8 {
        if next.is_null() {
            return None;
        }
        let header = unsafe { next.read_unaligned() };
        if header.kind == ffx::CREATE_UPSCALE_VERSION {
            return Some(unsafe { next.cast::<UpscaleVersion>().read_unaligned() }.version);
        }
        next = header.next;
    }
    None
}

fn make(api: &ffx::Api, terms: &Terms, offered: &[ffx::Offered], attempts: Vec<Option<u64>>) -> Result<Handle, u32> {
    let mut backend = ffx::backend().ok_or(ffx::ERROR)?;
    let mut version_desc =
        UpscaleVersion { header: Header::new(ffx::CREATE_UPSCALE_VERSION), version: terms.headers.unwrap_or(0) };
    let mut result = ffx::ERROR;
    for attempt in attempts {
        let mut over = OverrideVersion { header: Header::new(ffx::OVERRIDE_VERSION), version_id: attempt.unwrap_or(0) };
        let mut after: *mut Header = if attempt.is_some() { &mut over.header } else { std::ptr::null_mut() };
        if terms.headers.is_some() {
            version_desc.header.next = after;
            after = &mut version_desc.header;
        }
        backend.header.next = after;
        let mut create = CreateUpscale {
            header: Header { kind: ffx::CREATE_UPSCALE, next: &mut backend.header },
            flags: terms.flags,
            max_render: terms.max_render,
            max_upscale: terms.max_upscale,
            message: Some(log_runtime_message as Message),
        };
        let mut context: ffx::Context = std::ptr::null_mut();
        result = unsafe { (api.create)(&mut context, &mut create.header, std::ptr::null()) };
        if result == ffx::OK && !context.is_null() {
            CONTEXTS_MADE.fetch_add(1, Relaxed);
            return Ok(Handle(context));
        }
        let named = attempt
            .and_then(|id| offered.iter().find(|o| o.id == id))
            .map_or_else(|| "the runtime's own".to_owned(), ffx::Offered::label);
        tracing::warn!(result, version = %named, "FSR: the runtime refused this upscaler version");
    }
    Err(result)
}

fn runs(handle: &mut Handle) -> Option<Running> {
    let provider = ffx::provider(&mut handle.0)?;
    let watched = provider.is_fsr4() && !fsr4_by_default();
    let light = watched && models::watch(handle.0) == Some(Model::Light);
    Some(Running { provider, light })
}

fn refused_by_the_driver(code: i32) {
    FSR4_REFUSED.store(true, Relaxed);
    crate::presentation::splash::launcher_state("fsr4", "refused");
    tracing::warn!(
        code = format_args!("{code:#x}"),
        "FSR 4: the driver refused one of its programs; nothing of it was sent to the card, FSR 3.1 draws until the end of \
         the session. A newer driver may accept it"
    );
}

fn before_fsr4(api: &ffx::Api, terms: &Terms) -> Ready {
    let offered = ffx::versions(ffx::CREATE_UPSCALE);
    let mut handle = make(api, terms, &offered, ffx::before_fsr4(&offered)).unwrap_or(Handle::NONE);
    let running = if handle.0.is_null() { None } else { runs(&mut handle) };
    Ready { handle, running }
}

impl Drawing {
    fn goes_to(&mut self, Ready { handle, running }: Ready) -> Ready {
        let running = std::mem::replace(&mut *last_provider(), running);
        Ready { handle: std::mem::replace(&mut self.handle, handle), running }
    }

    fn record(&mut self, api: &ffx::Api, d: &mut DispatchUpscale) -> (u32, Vec<Handle>) {
        if self.handle.0.is_null() {
            return (ffx::ERROR, Vec::new());
        }
        let given = d.reset;
        let former = self.coming.taken().map(|ready| self.goes_to(ready));
        if former.is_some() {
            d.reset = 1;
        }
        let dispatch = |handle: &mut Handle, d: &DispatchUpscale| unsafe { (api.dispatch)(&mut handle.0, &d.header) };
        let (result, refused) = models::watched(self.coming.turn(), || dispatch(&mut self.handle, d));
        let Some(why) = refused else { return (result, former.map(|former| former.handle).into_iter().collect()) };
        if let Refusal::ByDriver(code) = why {
            refused_by_the_driver(code);
        }
        d.reset = if former.is_some() { given } else { 1 };
        let instead = former.unwrap_or_else(|| before_fsr4(api, &self.terms));
        let refused = self.goes_to(instead).handle;
        if why == Refusal::NotReady {
            tracing::info!(
                render = format_args!("{}x{}", d.render[0], d.render[1]),
                upscale = format_args!("{}x{}", d.upscale[0], d.upscale[1]),
                runs = last_provider().as_ref().map_or_else(|| "nothing".to_owned(), |r| r.provider.label()),
                "FSR 4: this mode needs programs that are not made yet; this version draws until they are"
            );
            self.coming.begin(&self.terms, Some(d));
        }
        let result = if self.handle.0.is_null() { ffx::ERROR } else { dispatch(&mut self.handle, d) };
        (result, vec![refused])
    }
}

pub(crate) fn create(desc: *const u8) -> (Context, u32) {
    let _zone = coroq_telemetry::zone!("upscaler: FSR context");
    let title = unsafe { desc.cast::<CreateUpscale>().read_unaligned() };
    let refused = |why: &str, result: u32| {
        CONTEXTS_REFUSED.fetch_add(1, Relaxed);
        tracing::error!(result, "FSR: the title's upscaler context was not made: {why}");
        (Context { runtime: None }, if result == ffx::OK { ffx::ERROR } else { result })
    };
    let Some(api) = ffx::api() else { return refused("no FidelityFX runtime", ffx::ERROR) };
    if ffx::device_removed() {
        return refused("the host device is removed", ffx::ERROR);
    }
    if crate::host::host().is_none() {
        return refused("no host device", ffx::ERROR);
    }
    let terms = Terms {
        flags: title.flags,
        max_render: title.max_render,
        max_upscale: title.max_upscale,
        headers: read_header_version(desc),
    };
    let offered = ffx::versions(ffx::CREATE_UPSCALE);
    let pick = preferred(&offered);
    let runtime_pick = ffx::selected(&offered);
    let first = if asked_version().is_none() && (fsr4_by_default() || pick == runtime_pick) {
        None
    } else {
        pick.map(|o| o.id)
    };
    let refused_before = FSR4_REFUSED.load(Relaxed);
    let older = ffx::before_fsr4(&offered);
    let made_apart = |pick: &&ffx::Offered| {
        pick.is_fsr4() && !older.is_empty() && !refused_before && !fsr4_by_default() && ahead::used()
    };
    let wanted = pick.filter(made_apart).map(|pick| pick.id);
    let waits = wanted.is_some_and(|wanted| !Coming::is_ready_for(wanted, &terms));
    let attempts = if refused_before || waits { older } else { ffx::attempts(&offered, first) };
    let memory = |when| {
        if let Some(host) = crate::host::host() {
            host.log_video_memory(when);
        }
    };
    memory("right before the FSR context is made");
    let began = std::time::Instant::now();
    let made = make(api, &terms, &offered, attempts);
    let made_ms = began.elapsed().as_secs_f64() * 1e3;
    memory("right after the FSR context is made");
    let mut handle = match made {
        Ok(handle) => handle,
        Err(result) => return refused("the runtime refused it", result),
    };
    let running = runs(&mut handle);
    tracing::info!(
        flags = format_args!("{:#x}", title.flags),
        max_render = format_args!("{}x{}", title.max_render[0], title.max_render[1]),
        max_upscale = format_args!("{}x{}", title.max_upscale[0], title.max_upscale[1]),
        headers = terms.headers.map_or("none".to_owned(), |v| format!("{}.{}.{}", v >> 22, (v >> 12) & 0x3FF, v & 0xFFF)),
        runs = running.as_ref().map_or_else(|| "?".to_owned(), |r| r.provider.label()),
        light = running.as_ref().is_some_and(|r| r.light),
        preferred = pick.map_or_else(|| "the runtime's own".to_owned(), ffx::Offered::label),
        by = if refused_before {
            "the driver refused FSR 4 earlier in this session"
        } else if waits {
            "COROQ_FSR_VERSION, until FSR 4 is ready (COROQ_FSR4_AHEAD)"
        } else if asked_version().is_some() {
            "COROQ_FSR_VERSION"
        } else if fsr4_by_default() {
            "the runtime, on RDNA 4"
        } else {
            "FSR 3.1 off RDNA 4 (COROQ_FSR_VERSION=4 asks for FSR 4, 4-light for its light model)"
        },
        from_driver = running.as_ref().is_some_and(|r| r.provider.from_driver()),
        made_ms = format_args!("{made_ms:.0}"),
        "FSR: the title's upscaler context made"
    );
    if running.as_ref().is_some_and(|r| r.provider.is_fsr4()) && !fsr4_by_default() {
        crate::presentation::splash::launcher_state("fsr4", "early");
    }
    *last_provider() = running;
    let mut coming = Coming::of(wanted);
    if waits {
        coming.begin(&terms, None);
    }
    let live = Live { drawing: Drawing { handle, terms, coming }, regeneration: Default::default() };
    let runtime = SharedContext {
        context: Mutex::new(live),
        dispatches: AtomicU64::new(0),
        asked_again: AtomicBool::new(false),
        continuity: super::continuity::Continuity::new(),
    };
    (Context { runtime: Some(Arc::new(runtime)) }, ffx::OK)
}

pub(crate) fn query(ctx: &Context, desc: *mut u8) -> Option<u32> {
    let runtime = ctx.runtime.as_ref()?;
    let api = ffx::api()?;
    let kind = unsafe { desc.cast::<Header>().read_unaligned() }.kind;
    let size = match kind {
        ffx::QUERY_UPSCALE_JITTER_PHASE_COUNT => 0x20,
        ffx::QUERY_UPSCALE_JITTER_OFFSET => 0x28,
        ffx::QUERY_UPSCALE_GPU_MEMORY => 0x18,
        _ => return None,
    };
    let mut copy = [0u64; 5];
    unsafe { std::ptr::copy_nonoverlapping(desc.cast_const(), copy.as_mut_ptr().cast::<u8>(), size) };
    copy[1] = 0;
    let mut context = runtime.context.lock().unwrap_or_else(|e| e.into_inner());
    let handle = &mut context.drawing.handle;
    if handle.0.is_null() {
        return None;
    }
    Some(unsafe { (api.query)(&mut handle.0, copy.as_mut_ptr().cast()) })
}

fn to_legacy_state(state: u32) -> u32 {
    const MAP: [(u32, u32); 9] = [
        (ffx::STATE_UNORDERED_ACCESS, 0x8),
        (ffx::STATE_COMPUTE_READ, 0x40),
        (1 << 3, 0x80),
        (1 << 4, 0x800),
        (1 << 5, 0x400),
        (1 << 6, 0x200),
        (1 << 8, 0x4),
        (1 << 9, 0x10),
        (1 << 0, 0),
    ];
    MAP.iter().filter(|(bit, _)| state & bit != 0).fold(0, |s, (_, legacy)| s | legacy)
}

fn count_failure(what: &str, result: u32) {
    DISPATCHES_FAILED.fetch_add(1, Relaxed);
    static FAILURE_LOGGED: AtomicBool = AtomicBool::new(false);
    if !FAILURE_LOGGED.swap(true, Relaxed) {
        tracing::error!(
            what,
            result,
            "FSR: a call failed (said once; counted)"
        );
    }
}

fn with_dispatch_resources<T, R>(
    original: [u32; 7],
    resolve: impl FnMut(usize) -> Option<T>,
    tracked: impl Fn(usize) -> bool,
    mut transition: impl FnMut(usize, u32, u32),
    record: impl FnOnce([Option<T>; 7], [u32; 7]) -> R,
) -> R {
    let host: [_; 7] = std::array::from_fn(resolve);
    let mut stated = original;
    for i in 0..7 {
        let need = if i == OUTPUT_SLOT { ffx::STATE_UNORDERED_ACCESS } else { ffx::STATE_COMPUTE_READ };
        if host[i].is_some() && original[i] & need == 0 && tracked(i) {
            transition(i, to_legacy_state(original[i]), to_legacy_state(need));
            stated[i] = need;
        }
    }
    let result = record(host, stated);
    for i in (0..7).rev() {
        if stated[i] != original[i] {
            transition(i, to_legacy_state(stated[i]), to_legacy_state(original[i]));
        }
    }
    result
}

fn fsr_sharpening<T>(nis: bool, strength: f32, prepare: impl FnOnce() -> Option<T>) -> (f32, Option<T>) {
    if nis
        && strength > 0.0
        && let Some(target) = prepare()
    {
        return (0.0, Some(target));
    }
    (strength, None)
}

fn exposure_guard() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FSR_EXPOSURE_GUARD").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "FSR: a pre-exposure that is not finite or not above 0 is given as 1 (COROQ_FSR_EXPOSURE_GUARD: on unless 0)"
        );
        on
    })
}

fn guarded_exposure(value: f32, guard: bool) -> f32 {
    if guard && !(value.is_finite() && value > 0.0) { 1.0 } else { value }
}

pub(crate) fn dispatch(ctx: &Context, ctx_flags: u32, desc: *const u8, title_list: This) -> u32 {
    let _zone = coroq_telemetry::zone!("upscaler: FSR dispatch");
    let title = unsafe { desc.cast::<DispatchUpscale>().read_unaligned() };
    let Some(api) = ffx::api().filter(|_| !ffx::device_removed()) else { return ffx::ERROR };
    let Some(runtime) = ctx.runtime.clone() else {
        DISPATCHES_EMPTY.fetch_add(1, Relaxed);
        crate::presentation::framegen::dlssfg::missed_upscale(title_list);
        return ffx::ERROR;
    };
    let dispatch = runtime.dispatches.fetch_add(1, Relaxed) + 1;
    let mut code = ffx::ERROR;
    let mut ran = false;
    let mut let_go = Vec::new();
    let asked_again = crate::host::middle::upscaled_too(drawn_by());
    let between = asked_again.then(|| crate::submission::list::room_between(title_list)).flatten();
    crate::submission::list::with_state(title_list, |list, state| {
        ran = true;
        let _external = list.list.external_section();
        let _apart = between.as_ref().map(|between| between.apart().list.external_section());
        let on = std::cell::Cell::new(list);
        let named = title.resources.map(|r| r.resource as This);
        let now = super::continuity::now_us();
        let reset = title.reset != 0 || runtime.continuity.lost(dispatch, now);
        let result = with_dispatch_resources(
            title.resources.map(|r| r.state),
            |i| match i {
                OUTPUT_SLOT => crate::presentation::upscale::dlss::output_resource(list, named[i]),
                _ => crate::presentation::upscale::dlss::input_resource(list, named[i]),
            },
            |i| !named[i].is_null() && crate::textures::resource::host_side(named[i]).is_some(),
            |i, from, to| crate::submission::barriers::title_transition(on.get(), named[i] as usize, u32::MAX, from, to),
            |host, stated| {
                let missing: Vec<usize> =
                    INPUT_SLOTS.into_iter().chain([OUTPUT_SLOT]).filter(|&i| host[i].is_none()).collect();
                if !missing.is_empty() {
                    DISPATCHES_EMPTY.fetch_add(1, Relaxed);
                    static MISSING_LOGGED: AtomicBool = AtomicBool::new(false);
                    if !MISSING_LOGGED.swap(true, Relaxed) {
                        tracing::warn!(
                            missing = ?missing,
                            "FSR: a dispatch recorded nothing; a resource the title named (by its place: colour 0, depth 1, \
                             motion vectors 2, output 6) has no host copy (said once; counted)"
                        );
                    }
                    return None;
                }
                crate::diag::card_time::own(list, "layer: FSR upscaling");
                let marker = crate::diag::gpu_markers::enter_in(list, "FSR upscaling");
                let mut d = title;
                d.header.next = std::ptr::null_mut();
                d.frame_ms *= crate::host::middle::time_since(runtime.asked_again.swap(false, Relaxed));
                d.command_list = match &between {
                    Some(between) => {
                        crate::diag::card_time::own(between.apart(), "layer: FSR upscaling");
                        between.apart().list.as_raw()
                    }
                    None => list.list.as_raw(),
                };
                for (i, resource) in d.resources.iter_mut().enumerate() {
                    *resource = match host[i] {
                        Some(h) => ffx::resource(h, stated[i]),
                        None => ffx::Resource::NONE,
                    };
                }
                let vector_area = if ctx_flags & DISPLAY_RESOLUTION_MV != 0 { title.upscale } else { title.render };
                let cleaned = match (super::dlss::fsr_sanitize(), host[0], host[2]) {
                    (true, Some(color), Some(vectors)) => {
                        let inputs = [(color, title.render), (vectors, vector_area)];
                        super::dlss::sanitize_inputs(list, state, inputs, super::dlss::fsr_fit())
                    }
                    _ => (None, None),
                };
                if let Some(clean) = &cleaned.0 {
                    d.resources[0] = ffx::resource(clean, ffx::STATE_PIXEL_COMPUTE_READ);
                }
                if let Some(clean) = &cleaned.1 {
                    d.resources[2] = ffx::resource(clean, ffx::STATE_PIXEL_COMPUTE_READ);
                }
                let output = d.resources[OUTPUT_SLOT].resource;
                let hdr = ctx_flags & super::dlss::FFX_HDR != 0;
                let (sharpness, external) = fsr_sharpening(
                    crate::presentation::upscale::sharpen::fsr_takes_nis(),
                    crate::presentation::upscale::sharpen::strength(),
                    || crate::presentation::upscale::sharpen::prepare_for_fsr(output, hdr),
                );
                d.sharpen = u8::from(sharpness > 0.0);
                d.sharpness = sharpness;
                d.pre_exposure = guarded_exposure(d.pre_exposure, exposure_guard());
                d.reset = u8::from(reset);
                let mut context = runtime.context.lock().unwrap_or_else(|e| e.into_inner());
                let Live { drawing, regeneration } = &mut *context;
                let mut stage =
                    super::regeneration::Stage::select(regeneration, super::regeneration::watching());
                let mut applied = false;
                if let Some(stage) = stage.as_deref_mut()
                    && title.vectors_scale == [1.0; 2]
                    && title.pre_exposure == 1.0
                    && title.flags == 0 && title.reset <= 1
                    && named[EXPOSURE_SLOT].is_null()
                {
                    let inputs = super::regeneration::Inputs {
                        textures: [
                            cleaned.0.as_ref().or(host[0]).expect("resolved FSR input"),
                            host[1].expect("resolved FSR input"),
                            cleaned.1.as_ref().or(host[2]).expect("resolved FSR input"),
                        ],
                        dispatch: super::rr::Dispatch {
                            depth: named[1], vectors: named[2], render: title.render, output: title.upscale,
                            planes: title.planes, fov: title.fov,
                            depth_inverted: ctx_flags & DEPTH_INVERTED != 0,
                            hdr, running: false, kept: false,
                        },
                        flags: ctx_flags, reset, jitter: title.jitter,
                    };
                    let goes_on = between.as_ref().filter(|_| takes_regeneration()).map_or(list, |between| between.apart());
                    if let Some(filtered) = stage.record([list, goes_on], state, inputs) {
                        d.resources[0] = filtered;
                        applied = true;
                    }
                } else if let Some(stage) = stage.as_deref_mut() {
                    stage.skip();
                }
                let result;
                (result, let_go) = drawing.record(api, &mut d);
                let mut regenerated = None;
                if let Some(stage) = stage {
                    stage.complete(result == ffx::OK, applied);
                    regenerated = stage.goes_again();
                }
                drop(context);
                let once = result != ffx::OK || !let_go.is_empty() || regenerated.is_some() && !takes_regeneration();
                let seen = || {
                    let inputs = [host[DEPTH_SLOT]?, cleaned.1.as_ref().or(host[VECTORS_SLOT])?];
                    super::middle_motion::Seen::of(inputs, title.render, title.vectors_scale, ctx_flags & DEPTH_INVERTED != 0)
                        .filter(|_| ctx_flags & DISPLAY_RESOLUTION_MV == 0)
                };
                match between.as_ref().filter(|_| !once) {
                    Some(between) => between.apart().note_called_again(runtime.called_again(
                        api,
                        dispatch,
                        DispatchUpscale { frame_ms: title.frame_ms, ..d },
                        seen(),
                        regenerated,
                    )),
                    None => list.note_goes_only_once(),
                }
                if let Some(between) = &between {
                    crate::diag::gpu_markers::exit_in(list, marker);
                    on.set(between.goes_on(list, state));
                }
                if result == ffx::OK
                    && let Some(ready) = external
                {
                    crate::presentation::upscale::sharpen::record_ready(on.get(), state, ready);
                }
                if between.is_none() {
                    crate::diag::gpu_markers::exit_in(list, marker);
                }
                Some(result)
            },
        );
        let Some(result) = result else { return };
        let list = on.get();
        runtime.continuity.evaluated(dispatch, now, result == ffx::OK);
        state.after_foreign(list);
        list.hold(Box::new(runtime.clone()));
        for former in std::mem::take(&mut let_go) {
            list.hold(Box::new(former));
        }
        if result != ffx::OK {
            count_failure("dispatching", result);
            return;
        }
        DISPATCHES_DONE.fetch_add(1, Relaxed);
        code = ffx::OK;
        crate::memory::copy_back::origin::dispatched(list.id(), named[0], named[OUTPUT_SLOT]);
        crate::presentation::framegen::dlssfg::dispatched(
            list,
            title_list,
            &crate::presentation::framegen::dlssfg::Dispatched {
                depth: named[1],
                vectors: named[2],
                render: title.render,
                upscale: title.upscale,
                vectors_scale: title.vectors_scale,
                jitter: title.jitter,
                reset,
                planes: title.planes,
                fov: title.fov,
                depth_inverted: ctx_flags & DEPTH_INVERTED != 0,
                vectors_jittered: ctx_flags & MV_JITTERED != 0,
                vectors_at_output: ctx_flags & DISPLAY_RESOLUTION_MV != 0,
            },
        );
    });
    if let Some(between) = between {
        crate::submission::list::goes_between(title_list, between);
    }
    if !ran {
        DISPATCHES_EMPTY.fetch_add(1, Relaxed);
    }
    if code != ffx::OK {
        crate::presentation::framegen::dlssfg::missed_upscale(title_list);
    }
    code
}

#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) -> String {
    static REPORTED_DISPATCHES: AtomicU64 = AtomicU64::new(0);
    let per = |v: &AtomicU64| v.swap(0, Relaxed) as f64 / frames;
    format!(
        "FSR {:.2} dispatched, {:.2} failed, {:.2} with nothing recorded (no host list, resource or context); since \
         the start {} contexts made, {} destroyed, {} refused",
        super::counts::rate(&DISPATCHES_DONE, &REPORTED_DISPATCHES, frames),
        per(&DISPATCHES_FAILED),
        per(&DISPATCHES_EMPTY),
        CONTEXTS_MADE.load(Relaxed),
        CONTEXTS_DROPPED.load(Relaxed),
        CONTEXTS_REFUSED.load(Relaxed),
    )
}

#[cfg(test)]
mod exposure_tests {
    use super::guarded_exposure;

    #[test]
    fn a_pre_exposure_not_finite_or_not_positive_becomes_one() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -0.0, -2.5] {
            assert_eq!(guarded_exposure(bad, true), 1.0, "{bad}");
        }
        assert_eq!(guarded_exposure(0.75, true), 0.75);
        assert_eq!(guarded_exposure(4.0, true), 4.0);
        assert!(guarded_exposure(f32::NAN, false).is_nan());
        assert_eq!(guarded_exposure(0.0, false), 0.0);
    }
}
