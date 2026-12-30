// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::low_latency;
use crate::diag::capture::world_drawn_for;
use crate::host::SwapChain;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, Once, OnceLock, PoisonError};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue;
use windows::core::Interface;

pub(crate) mod apart;
mod choice;
mod cpu_bound;
pub(crate) mod driver_settings;
#[cfg(test)]
mod driver_tests;
pub(crate) mod flip_times;
#[cfg(test)]
mod left_to_ours_tests;
#[cfg(test)]
mod stuck_sleep_tests;
pub(crate) mod flip_config;
mod frames;
mod min_queue;
mod nvapi;
pub(crate) use nvapi::{functions as nvapi_functions, load_nvapi};
mod refusals;
mod screen_again;
pub(crate) mod screen_sync;
mod sl_policy;
mod sleep_cost;
mod sleep_guard;
mod worth;

use choice::{Paths, Plan, Role, driving, intel};
use cpu_bound::{Change, Course, Load, Watch, cpu_sleep_policy, follows_cpu_bound};
use frames::frames;
use refusals::{Call, Refusals};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Driver {
    None,
    Reflex,
    Xell,
    AntiLag,
}

#[repr(C)]
struct SleepMode {
    version: u32,
    low_latency: u8,
    boost: u8,
    minimum_interval_us: u32,
    use_markers: u8,
    use_min_queue_time: u8,
    reserved: [u8; 30],
}

#[repr(C)]
struct Marker {
    version: u32,
    frame: u64,
    kind: u32,
    reserved0: u64,
    reserved: [u8; 56],
}

const _: () = assert!(size_of::<SleepMode>() == 44 && size_of::<Marker>() == 88);

const fn make_version<T>() -> u32 {
    size_of::<T>() as u32 | 1 << 16
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum Kind {
    SimulationStart = 0,
    SimulationEnd = 1,
    SubmitStart = 2,
    SubmitEnd = 3,
    PresentStart = 4,
    PresentEnd = 5,
}

struct Api {
    device: usize,
    calls: Calls,
}

enum Calls {
    Nvapi {
        set_sleep_mode: unsafe extern "C" fn(*mut c_void, *mut SleepMode) -> i32,
        sleep: unsafe extern "C" fn(*mut c_void) -> i32,
        marker: unsafe extern "C" fn(*mut c_void, *mut Marker) -> i32,
        latency: Option<unsafe extern "C" fn(*mut c_void, *mut LatencyResult) -> i32>,
    },
    Streamline,
    Xell,
}

impl Api {
    fn name(&self) -> &'static str {
        match self.calls {
            Calls::Nvapi { .. } => "NVAPI",
            Calls::Streamline => "Streamline",
            Calls::Xell => XELL,
        }
    }

    fn is_xell(&self) -> bool {
        matches!(self.calls, Calls::Xell)
    }

    fn refusals(&self) -> &'static Refusals {
        if self.is_xell() { &XELL_REFUSED } else { &REFUSED }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Mode {
    Off = 0,
    On = 1,
    Boost = 2,
}

static API: OnceLock<Result<Api, String>> = OnceLock::new();
static MODE_SETTING: AtomicU8 = AtomicU8::new(Mode::On as u8);
static LAST_SLEEP_MODE: AtomicU8 = AtomicU8::new(UNSET);
static GIVEN_LIMIT: AtomicU32 = AtomicU32::new(u32::MAX);
static LOW_LATENCY_ON: AtomicBool = AtomicBool::new(false);
static XELL_ROLE: AtomicU8 = AtomicU8::new(Role::Unused as u8);
const UNSET: u8 = u8::MAX;

pub fn set(mode: Mode) {
    MODE_SETTING.store(mode as u8, Relaxed);
}

pub fn requested() -> Mode {
    match MODE_SETTING.load(Relaxed) {
        0 => Mode::Off,
        2 => Mode::Boost,
        _ => Mode::On,
    }
}

fn resolve_mode(xell: Role) -> u8 {
    let asked = MODE_SETTING.load(Relaxed);
    if sleep_guard::rearm(asked, crate::presentation::framegen::dlssfg::requested()) {
        tracing::info!(
            "latency: the driver's sleep before the game tick is given a new chance, the low latency mode or frame \
             generation was changed (COROQ_TICK_SLEEP_GUARD_REARM)"
        );
    }
    resolved(asked, guard(xell).tripped(), generating)
}

fn guard(xell: Role) -> &'static sleep_guard::Guard {
    if xell == Role::Drives || intel() { &sleep_guard::XELL } else { &sleep_guard::CARD }
}

fn resolved(asked: u8, tripped: bool, generating: impl FnOnce() -> bool) -> u8 {
    if tripped {
        Mode::Off as u8
    } else if asked == Mode::Off as u8 && generating() {
        Mode::On as u8
    } else {
        asked
    }
}

fn generating() -> bool {
    generating_beside(crate::presentation::framegen::dlssfg::generated_each())
}

fn generating_beside(layer_each: u32) -> bool {
    use crate::presentation::framegen::{fsrswap, streamline};
    generating_of(
        layer_each,
        streamline::generates(),
        choice::xess_wants_low_latency(),
        fsr_swap_chain_counts() && fsrswap::generates(),
    )
}

pub fn generating_of(layer_each: u32, streamline: bool, xess: bool, fsr_swap_chain: bool) -> bool {
    layer_each > 0 || streamline || xess || fsr_swap_chain
}

pub fn fg_latency() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = fg_latency_by(std::env::var("COROQ_FG_LATENCY").ok().as_deref());
        if !on {
            tracing::info!("latency: frame generation's former low latency rules (COROQ_FG_LATENCY=0)");
        }
        on
    })
}

pub fn fg_latency_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn fsr_swap_chain_counts() -> bool {
    fg_latency()
}

pub fn held_by_frame_generation() -> bool {
    MODE_SETTING.load(Relaxed) == Mode::Off as u8 && generating()
}

fn sleep_held() -> bool {
    use crate::presentation::framegen::dlssfg;
    let layer = dlssfg::generated_each() > 0 || dlssfg::will_generate_now();
    GIVEN_LIMIT.load(Relaxed) != 0 || generating_beside(0) || layer && !low_latency::own_alone_with_frames()
}

pub fn offered_on(nvidia: bool) -> bool {
    nvidia && unavailable().is_none()
}

pub(crate) fn in_effect() -> Option<Mode> {
    use crate::overlay::adapter;
    if *adapter::ENABLED && !offered_on(adapter::current().is_some_and(adapter::nvidia)) {
        return None;
    }
    driving().filter(|api| !api.is_xell()).map(|_| if RESTING.load(Relaxed) { Mode::Off } else { given_mode() })
}

fn given_mode() -> Mode {
    match LAST_SLEEP_MODE.load(Relaxed) {
        _ if !LOW_LATENCY_ON.load(Relaxed) => Mode::Off,
        given if given == Mode::Boost as u8 => Mode::Boost,
        given if given == Mode::On as u8 => Mode::On,
        _ => Mode::Off,
    }
}

pub(crate) fn xell_in_effect() -> Option<Mode> {
    driving().filter(|api| api.is_xell()).map(|_| given_mode())
}

#[cfg(test)]
pub(crate) fn without_a_driver_for_test() {
    assert!(API.set(Err("a test".to_owned())).is_ok());
}

#[cfg(test)]
pub(super) fn hold_through_xell_for_test(on: bool) {
    XELL_ROLE.store(if on { Role::Drives } else { Role::Unused } as u8, Relaxed);
    LOW_LATENCY_ON.store(on, Relaxed);
}

pub(crate) fn sleeps_through_xell() -> bool {
    Paths::given().driver.is_some_and(Api::is_xell)
}

pub fn xell_takes_over_with_xess() -> bool {
    Role::given() != Role::Unused
}

pub(crate) fn xell_held_the_ticks() -> bool {
    sleep_guard::XELL.tripped()
}

pub(crate) fn pacer(anti_lag: bool) -> Driver {
    tick_driver(anti_lag, Paths::given().driver)
}

fn tick_driver(anti_lag: bool, api: Option<&Api>) -> Driver {
    match api.map(|a| &a.calls) {
        Some(Calls::Xell) => Driver::Xell,
        Some(_) => Driver::Reflex,
        None if anti_lag => Driver::AntiLag,
        None => Driver::None,
    }
}

pub fn unavailable() -> Option<&'static str> { API.get()?.as_ref().err().map(String::as_str) }

pub fn status() -> String {
    let Plan { mode: wanted, xell, .. } = Plan::now();
    if LAST_SLEEP_MODE.load(Relaxed) != wanted {
        return "Given to the driver at the title's next frame.".to_owned();
    }
    match API.get().filter(|_| xell != Role::Drives) {
        Some(Err(why)) if wanted != Mode::Off as u8 => format!("Not there: {why}."),
        _ if wanted != Mode::Off as u8 && !LOW_LATENCY_ON.load(Relaxed) => "The driver refused the mode.".to_owned(),
        _ if guard(xell).tripped() => "Off: the driver's sleep held the frames.".to_owned(),
        _ if xell == Role::Drives => "Through Xe Low Latency while XeSS makes frames.".to_owned(),
        _ if held_by_frame_generation() => "On while frame generation makes frames.".to_owned(),
        _ => String::new(),
    }
}

fn through_streamline() -> bool {
    matches!(API.get(), Some(Ok(Api { calls: Calls::Streamline, .. })))
}

fn nvapi() -> Option<&'static Api> {
    driving().filter(|api| matches!(api.calls, Calls::Nvapi { .. }))
}

fn paths() -> Paths {
    if Plan::given() != Plan::now() {
        apply_plan();
    }
    Paths::given()
}

fn nvapi_mode(api: &Api, low_latency: bool, boost: bool) -> i32 {
    min_queue::give(low_latency, |every_list| give_mode(api, low_latency, boost, every_list))
}

fn give_mode(api: &Api, low_latency: bool, boost: bool, every_list: bool) -> i32 {
    let Calls::Nvapi { set_sleep_mode, .. } = api.calls else { return -1 };
    let mut mode = SleepMode {
        version: make_version::<SleepMode>(),
        low_latency: u8::from(low_latency),
        boost: u8::from(boost),
        minimum_interval_us: 0,
        use_markers: 1,
        use_min_queue_time: u8::from(every_list),
        reserved: [0; 30],
    };
    unsafe { set_sleep_mode(api.device as *mut c_void, &mut mode) }
}

#[cold]
fn apply_plan() {
    static SLEEP_MODE_LOCK: Mutex<()> = Mutex::new(());
    let _one = SLEEP_MODE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let (given, wanted) = (Plan::given(), Plan::now());
    if given == wanted {
        return;
    }
    let on = wanted.mode != Mode::Off as u8;
    let (drove, drives) = (given.xell == Role::Drives, wanted.xell == Role::Drives);
    let card = if on && !drives { Some(API.get_or_init(load_api)) } else { API.get() };
    let mut frames = frames();
    let mut active = LOW_LATENCY_ON.load(Relaxed);
    if !wanted.same_driver(given) {
        if let Some(mode) = wanted.for_the_card(given, active) {
            active = give_card(card, mode, wanted.limit_us, drives == drove);
        }
        if drives {
            active = on;
        }
        if drives != drove {
            hand_over_line(drives);
        }
        frames.given(FRAME_COUNTER.load(Relaxed));
    }
    frames.change(active || wanted.xell == Role::Told);
    LOW_LATENCY_ON.store(active, Relaxed);
    GIVEN_LIMIT.store(wanted.limit_us, Relaxed);
    XELL_ROLE.store(wanted.xell as u8, Relaxed);
    LAST_SLEEP_MODE.store(wanted.mode, Relaxed);
}

fn hand_over_line(to_xell: bool) {
    static TIMES: AtomicU64 = AtomicU64::new(0);
    let times = TIMES.fetch_add(1, Relaxed) + 1;
    if times.is_power_of_two() {
        let now = if to_xell {
            "XeSS makes frames, Xe Low Latency takes the place of the card's own"
        } else {
            "XeSS makes no frame, the card's own takes its place back"
        };
        tracing::info!(times, "low latency: {now}");
    }
}

fn give_card(card: Option<&'static Result<Api, String>>, mode: u8, limit: u32, say: bool) -> bool {
    let on = mode != Mode::Off as u8;
    let api = match card {
        None => return false,
        Some(Err(why)) => {
            if on {
                static SAID: Once = Once::new();
                SAID.call_once(|| tracing::warn!("graphics: reflex not applied: {why}"));
            }
            return false;
        }
        Some(Ok(api)) => api,
    };
    let boost = mode == Mode::Boost as u8;
    let taken = match api.calls {
        Calls::Nvapi { .. } => {
            let status = nvapi_mode(api, on, boost);
            if status != 0 {
                tracing::warn!(status, "graphics: reflex not applied: NvAPI_D3D_SetSleepMode refused the low latency mode");
            }
            status == 0
        }
        Calls::Streamline => crate::presentation::framegen::streamline::reflex_mode(u32::from(mode), limit),
        Calls::Xell => {
            let taken = crate::presentation::framegen::xefg::xell_mode(u32::from(mode));
            if !taken {
                tracing::warn!(mode, "{XELL}: not applied: it refused the low latency mode, no game tick sleeps");
            }
            taken
        }
    };
    let who = spoken_for(Some(api));
    if !taken || !say {
        return taken && on;
    }
    if !on {
        tracing::info!("{who}: low latency mode off; no sleep and no markers");
    } else if matches!(api.calls, Calls::Streamline) {
        let unlocker = crate::presentation::framegen::unlocker::loaded();
        let sleep = sl_policy::sl_sleep_policy();
        tracing::info!(
            boost,
            limit_us = limit,
            ?sleep,
            unlocker,
            sleep_with_frame_generation =
                sl_policy::should_sl_sleep(sleep, true, unlocker, sl_policy::sleep_under_unlocker(), limit != 0),
            markers_opt = crate::presentation::framegen::streamline::markers_to_optimize(),
            "Reflex: low latency mode on through Streamline (COROQ_SL_REFLEX_SLEEP, COROQ_SL_REFLEX_LIMIT, \
             COROQ_SL_REFLEX_MARKERS_OPT)"
        );
    } else {
        tracing::info!(
            boost,
            "{who}: low latency mode on; the update thread sleeps before each game tick for as long as the driver says"
        );
    }
    on
}

fn load_api() -> Result<Api, String> {
    let host = crate::host::host().ok_or("no host device")?;
    if intel() && crate::presentation::framegen::xefg::xell_ready() {
        tracing::info!("{XELL}: this Intel card's low latency, the one of XeSS frame generation");
        return Ok(Api { device: host.device.as_raw() as usize, calls: Calls::Xell });
    }
    if crate::presentation::framegen::streamline::reflex_ready() {
        tracing::info!("Reflex: through Streamline's Reflex and PC Latency (DLSS frame generation through Streamline)");
        return Ok(Api { device: host.device.as_raw() as usize, calls: Calls::Streamline });
    }
    if crate::presentation::framegen::xefg::low_latency::wanted() {
        crate::presentation::framegen::xefg::low_latency::open()?;
        tracing::info!("{XELL}: this Intel card's low latency, on its own");
        return Ok(Api { device: host.device.as_raw() as usize, calls: Calls::Xell });
    }
    nvapi::load(host)
}

static FRAME_COUNTER: AtomicU64 = AtomicU64::new(0);

fn issue_frame_number() -> u64 {
    issue_frame_numbers(1)
}

fn issue_frame_numbers(count: u64) -> u64 {
    FRAME_COUNTER.fetch_add(count, Relaxed) + 1
}

static SLEEP_COUNT: AtomicU64 = AtomicU64::new(0);
static SLEEP_TOTAL_US: AtomicU64 = AtomicU64::new(0);
static SLEEP_MAX_US: AtomicU64 = AtomicU64::new(0);
static TICK_NUMBERED: AtomicU64 = AtomicU64::new(0);
static SELF_NUMBERED: AtomicU64 = AtomicU64::new(0);
static SKIPPED_BY_RENDER: AtomicU64 = AtomicU64::new(0);
static SKIPPED_BY_SUBMIT: AtomicU64 = AtomicU64::new(0);
static REFUSED: Refusals = Refusals::new();
static XELL_REFUSED: Refusals = Refusals::new();
static UNSLEPT: AtomicU64 = AtomicU64::new(0);

fn set_marker(api: &Api, frame: u64, kind: Kind) {
    let taken = match api.calls {
        Calls::Nvapi { marker, .. } => {
            let mut params = Marker { version: make_version::<Marker>(), frame, kind: kind as u32, reserved0: 0, reserved: [0; 56] };
            unsafe { marker(api.device as *mut c_void, &mut params) == 0 }
        }
        Calls::Streamline => crate::presentation::framegen::streamline::latency_marker(frame, kind as u32),
        Calls::Xell => crate::presentation::framegen::xefg::xell_marker(frame, kind as u32),
    };
    if !taken {
        api.refusals().note(Call::Marker(kind));
    }
}

fn marker(paths: Paths) -> impl FnMut(u64, Kind) {
    move |frame, kind| {
        for api in [paths.driver, paths.told].into_iter().flatten() {
            set_marker(api, frame, kind);
        }
    }
}

static WATCH: Mutex<Watch> = Mutex::new(Watch::new());
static CPU_BOUND: AtomicU64 = AtomicU64::new(0);
static RESTING: AtomicBool = AtomicBool::new(false);

pub(super) fn resting() -> bool {
    RESTING.load(Relaxed)
}

pub(super) fn leaves_the_wait() -> bool {
    Paths::given().driver.is_none() || reads_the_screen()
}

fn follows_cpu_bound_now() -> bool {
    follows_cpu_bound(LOW_LATENCY_ON.load(Relaxed), nvapi().is_some(), cpu_sleep_policy())
}

fn pace_now(api: &'static Api, measuring: bool) -> (Option<u64>, bool) {
    let held = sleep_held();
    let mut frames = frames();
    let boost = LAST_SLEEP_MODE.load(Relaxed) == Mode::Boost as u8;
    let give = |on: bool| {
        let taken = nvapi_mode(api, on, boost && (on || low_latency::own_takes_over())) == 0;
        if !taken {
            REFUSED.note(Call::Mode);
        }
        taken
    };
    let sleeps = frames.pace(give, cpu_sleep_policy(), CPU_BOUND.load(Relaxed), held);
    RESTING.store(!sleeps, Relaxed);
    (frames.tick_activation(measuring), sleeps)
}

fn sl_sleep_now() -> bool {
    sl_policy::should_sl_sleep(
        sl_policy::sl_sleep_policy(),
        crate::presentation::framegen::streamline::on(),
        crate::presentation::framegen::unlocker::loaded(),
        sl_policy::sleep_under_unlocker(),
        GIVEN_LIMIT.load(Relaxed) != 0,
    )
}

static GPU_WAIT_US: AtomicU64 = AtomicU64::new(0);
static PRESENT_US: AtomicU64 = AtomicU64::new(0);
static PACED_US: AtomicU64 = AtomicU64::new(0);
static SLEPT_US: AtomicU64 = AtomicU64::new(0);
static QUEUED: AtomicU64 = AtomicU64::new(UNREAD);
const UNREAD: u64 = u64::MAX;

pub(crate) fn reads_the_screen() -> bool {
    RESTING.load(Relaxed) && low_latency::own_takes_over()
}

fn between() -> bool {
    screen_again::knows_the_middle() && super::middle_image::running().is_some()
}

pub(crate) fn note_queued(queued: u32) {
    QUEUED.store(super::lead::waiting_for_the_screen(queued, between()), Relaxed);
}

pub(crate) fn note_gpu_wait(us: u64) {
    crate::overlay::perf::held(us);
    if us > 0 {
        GPU_WAIT_US.fetch_add(us, Relaxed);
    }
}

pub(crate) fn note_present(us: u64) {
    crate::overlay::perf::held(us);
    if us > 0 {
        PRESENT_US.fetch_add(us, Relaxed);
    }
}

pub(crate) fn note_paced(us: u64) {
    if us > 0 {
        PACED_US.fetch_add(us, Relaxed);
    }
}

pub(crate) fn frame_presented(frame_us: u32) {
    frame_load(Load {
        gpu_wait_us: GPU_WAIT_US.swap(0, Relaxed),
        present_us: PRESENT_US.swap(0, Relaxed),
        paced_us: PACED_US.swap(0, Relaxed),
        capped: true,
        useful_us: 0,
        frame_us: u64::from(frame_us),
        limit_us: u64::from(crate::submission::frame::limit_us()),
        slept_us: SLEPT_US.swap(0, Relaxed),
        queued: Some(QUEUED.swap(UNREAD, Relaxed)).filter(|&queued| queued != UNREAD),
        between: between(),
    });
}

fn frame_load(load: Load) {
    let mut watch = WATCH.lock().unwrap_or_else(PoisonError::into_inner);
    let api = if follows_cpu_bound_now() { nvapi() } else { None };
    let Some(api) = api else {
        CPU_BOUND.store(0, Relaxed);
        watch.reset(0, FRAME_COUNTER.load(Relaxed));
        return;
    };
    let own = low_latency::own_takes_over();
    if watch.leave_it(own) {
        CPU_BOUND.store(0, Relaxed);
    }
    watch.bound.world(world_drawn_for().is_some() || !screen_again::on());
    let load = if worth::on() {
        Load { capped: watch.rate.reaches(load.frame_us, load.limit_us), useful_us: load.slept_us, ..load }
    } else {
        load
    };
    let load = if sleep_cost::on() { load } else { Load { frame_us: 0, ..load } };
    let Some(change) = watch.frame(api, load, sleep_held(), || frames().stamp) else { return };
    CPU_BOUND.store(if matches!(change, Change::Ends(_)) { 0 } else { watch.generation }, Relaxed);
    let (_, sleeps) = pace_now(api, SwapChain::measuring_latency());
    let reading = watch.reading;
    let present_us = watch.bound.present_us();
    let need = watch.bound.need;
    let images = watch.bound.cost.left();
    drop(watch);
    match (change, sleeps) {
        (Change::Begins, false) if own => tracing::info!(
            ?reading,
            present_us,
            "Reflex: no frame limit holds the images; low latency mode paused, the engine's own wait takes the place of the \
             driver's sleep (COROQ_TICK_PACE=frames: only while frames are generated; COROQ_FG_WAIT_ALONE=0: both then)"
        ),
        (Change::Begins, false) => tracing::info!(
            ?reading,
            present_us,
            "Reflex: the processor limits the frame rate; low latency mode paused, game ticks go without the driver's \
             sleep (COROQ_REFLEX_CPU_SLEEP=always keeps it)"
        ),
        (Change::Rests(cost_us), false) => tracing::info!(
            ?reading,
            present_us,
            cost_us,
            images,
            "Reflex: the driver's sleep leaves the card without work for a tenth of the time; low latency mode paused \
             for a while (COROQ_REFLEX_SLEEP_COST=0 keeps it)"
        ),
        (Change::Ends(why), true) => tracing::info!(
            ?why,
            ?reading,
            present_us,
            gpu_wait_us = load.gpu_wait_us,
            paced_us = load.paced_us,
            queued = ?load.queued,
            next = need,
            "Reflex: low latency mode resumed, the driver's sleep is back before each game tick"
        ),
        _ => tracing::warn!(
            ?change,
            sleeps,
            ?reading,
            present_us,
            "Reflex: the driver refused the low latency mode's change, asked again at the next tick"
        ),
    }
}

fn auto_line(unslept: u64) {
    if !follows_cpu_bound_now() {
        return;
    }
    let mut watch = WATCH.lock().unwrap_or_else(PoisonError::into_inner);
    let [pacing, unread, busy, wait, present, cap, worth, screen] = std::mem::take(&mut watch.bound.kept);
    let readings = std::mem::take(&mut watch.readings);
    let usable = std::mem::take(&mut watch.usable);
    let load = load_words(std::mem::take(&mut watch.busy_sum), usable);
    let read_us = std::mem::take(&mut watch.read_us) / readings.max(1);
    let longest_us = std::mem::take(&mut watch.read_longest_us);
    let rests = std::mem::take(&mut watch.bound.cost.rests);
    let [with, without] = std::mem::take(&mut watch.courses).map(Course::said);
    tracing::info!(
        last = ?watch.reading,
        next = watch.bound.need,
        "Reflex auto since the last line: the GPU {load} by the driver's reports ({usable} of {readings} readings \
         usable, {read_us} us each, the longest {longest_us} us); ticks without a sleep {unslept}; frames that kept the \
         sleep: frame generation or a limit {pacing}, no reading {unread}, a busy GPU {busy}, waits for the GPU {wait}, \
         a blocked present {present}, the frame cap {cap}, a sleep worth its time {worth}, a screen that kept finished \
         images waiting {screen}; pauses for what the sleep cost {rests}; from an update's start to the end of its image \
         on the card, with the sleep {with}, without it {without}"
    );
}

fn load_words(busy_sum: u64, usable: u64) -> String {
    match usable {
        0 => "load unavailable".to_owned(),
        n => format!("{}% busy", busy_sum / n),
    }
}

static SIMULATING: AtomicU64 = AtomicU64::new(u64::MAX);
static SIMULATED: AtomicU64 = AtomicU64::new(0);

pub fn simulation_tick() -> Option<u64> {
    let tick = SIMULATING.load(Relaxed);
    (tick != u64::MAX).then_some(tick)
}

pub fn tick_begin() {
    begin_tick();
    SIMULATING.store(SIMULATED.fetch_add(1, Relaxed), Relaxed);
}

fn measuring() -> bool {
    SwapChain::measuring_latency() || crate::overlay::latency::on() || crate::host::middle::asked()
}

fn begin_tick() {
    crate::diag::stall::game_tick(true);
    let paths = paths();
    let anti_lag = super::antilag::take_input_sleep();
    SwapChain::pace_tick(tick_driver(anti_lag, paths.driver));
    let measuring = measuring();
    if !paths.any() && !measuring {
        super::lead::the_maker_has_slept();
        return;
    }
    let (activation, sleeps) = match paths.driver {
        Some(nv) if matches!(nv.calls, Calls::Nvapi { .. }) => pace_now(nv, measuring),
        Some(sl) if matches!(sl.calls, Calls::Streamline) => (frames().tick_activation(measuring), sl_sleep_now()),
        Some(_) => (frames().tick_activation(measuring), true),
        None => (frames().tick_activation(measuring), false),
    };
    let Some(activation) = activation else {
        super::lead::the_maker_has_slept();
        return;
    };
    let frame = issue_frame_number();
    if let Some(api) = paths.driver {
        if sleeps {
            let slept = sleep_before_tick(api, frame);
            crate::overlay::perf::tick_held(slept);
            SLEEP_COUNT.fetch_add(1, Relaxed);
            SLEEP_TOTAL_US.fetch_add(slept, Relaxed);
            SLEPT_US.fetch_add(slept, Relaxed);
            SLEEP_MAX_US.fetch_max(slept, Relaxed);
        } else {
            UNSLEPT.fetch_add(1, Relaxed);
        }
    }
    if let Some(api) = paths.told {
        sleep_before_tick(api, frame);
    }
    super::lead::the_maker_has_slept();
    remember_tick(frame);
    super::lead::began();
    frames().tick_begun(activation, frame, &mut marker(paths));
}

fn sleep_before_tick(api: &Api, frame: u64) -> u64 {
    let _zone = coroq_telemetry::zone!("Reflex: the driver's sleep before the game tick");
    let before = Instant::now();
    let taken = match api.calls {
        Calls::Nvapi { sleep, .. } => unsafe { sleep(api.device as *mut c_void) == 0 },
        Calls::Streamline => crate::presentation::framegen::streamline::reflex_sleep(frame),
        Calls::Xell => crate::presentation::framegen::xefg::xell_sleep(frame),
    };
    if !taken {
        api.refusals().note(Call::Sleep);
    }
    let slept = before.elapsed().as_micros() as u64;
    let guard = if api.is_xell() { &sleep_guard::XELL } else { &sleep_guard::CARD };
    if guard.note(slept) {
        tracing::warn!(
            route = api.name(),
            slept_ms = slept / 1_000,
            "latency: the driver's sleep before the game tick lasted over {} ms {} times in a \
             row; the low latency mode is off {} \
             (COROQ_TICK_SLEEP_GUARD=0 keeps it)",
            sleep_guard::LONG_US / 1_000,
            sleep_guard::LIMIT,
            if sleep_guard::rearms() {
                "until it or frame generation is changed"
            } else {
                "for the rest of the session"
            },
        );
    }
    slept
}

pub fn tick_end() {
    SIMULATING.store(u64::MAX, Relaxed);
    crate::diag::stall::game_tick(false);
    crate::diag::dark_entry::tick_finished();
    let paths = paths();
    if !paths.any() && !measuring() {
        return;
    }
    frames().tick_ended(&mut marker(paths));
}

pub fn frame_built() {
    let measuring = measuring();
    if !Paths::given().any() && !measuring {
        return;
    }
    let paths = paths();
    if !paths.any() && !measuring {
        return;
    }
    let built = frames().built(&mut marker(paths));
    built.into_iter().for_each(crate::host::middle::image_built);
}

pub fn frame_posted(token: u64) {
    crate::diag::dark_entry::posted(token);
    let measuring = measuring();
    if Paths::given().any() || measuring {
        frames().posted(token, measuring, issue_frame_number);
    }
}

pub(crate) fn submit_begin() {
    crate::platform::thread_policy::phase::submit_begin();
    let paths = paths();
    let measuring = measuring();
    if !paths.any() && !measuring {
        return;
    }
    frames().submit_begun(measuring, issue_frame_number, &mut marker(paths));
}

pub(crate) fn submit_end_before_pace() {
    let paths = paths();
    if !paths.any() && !measuring() {
        return;
    }
    frames().submit_end_before_pace(&mut marker(paths));
}

pub(crate) fn present_prepare() -> u64 {
    let paths = paths();
    let measuring = measuring();
    if !paths.any() && !measuring {
        PRESENTING.store(0, Relaxed);
        return 0;
    }
    let in_order = |frame| {
        crate::host::middle::image_presented(frame);
        present_in_order(frame)
    };
    let frame = frames().present_prepare(measuring, issue_frame_number, in_order, &mut marker(paths));
    PRESENTING.store(if paths.any() { frame } else { 0 }, Relaxed);
    frame
}

pub(crate) fn present_call_begin(frame: u64) {
    if frame != 0 {
        let paths = paths();
        frames().present_call_begin(frame, &mut marker(paths));
    }
}

pub(crate) fn present_call_end(frame: u64) {
    if frame != 0 {
        let paths = paths();
        frames().present_call_end(frame, &mut marker(paths));
    }
}

pub(crate) fn present_handed_on(queue: Option<&ID3D12CommandQueue>) -> u64 {
    let (frame, paths) = (presenting(), Paths::given());
    if frame == 0 || !paths.any() {
        return 0;
    }
    let by_nvapi = paths.driver.is_some_and(|api| matches!(api.calls, Calls::Nvapi { .. }));
    let declared = by_nvapi && queue.is_some_and(apart::declared);
    frames().present_handed_on(frame, declared, &mut marker(paths));
    if declared { frame } else { 0 }
}

pub(crate) fn present_finish(frame: u64) {
    PRESENTING.store(0, Relaxed);
    if frame == 0 {
        return;
    }
    let paths = paths();
    frames().present_finish(frame, &mut marker(paths));
    presented_since_tick(frame);
}

static PRESENTING: AtomicU64 = AtomicU64::new(0);

const RENUMBER_ROOM: u64 = 16;
const _: () = assert!(RENUMBER_ROOM > 2 * frames::QUEUE_CAP as u64 && RENUMBER_ROOM < cpu_bound::STALE);

struct PresentOrder {
    last: u64,
    room_end: u64,
}

impl PresentOrder {
    const fn new() -> Self {
        Self { last: 0, room_end: 0 }
    }

    fn id(&mut self, frame: u64, issue: impl FnOnce(u64) -> u64) -> u64 {
        if frame > self.last {
            self.last = frame;
        } else if self.last < self.room_end {
            self.last += 1;
        } else {
            self.last = issue(RENUMBER_ROOM);
            self.room_end = self.last + RENUMBER_ROOM - 1;
        }
        self.last
    }
}

fn present_in_order(frame: u64) -> u64 {
    static ORDER: Mutex<PresentOrder> = Mutex::new(PresentOrder::new());
    static REPAIRS: AtomicU64 = AtomicU64::new(0);
    let mut order = ORDER.lock().unwrap_or_else(PoisonError::into_inner);
    let last = order.last;
    let id = order.id(frame, issue_frame_numbers);
    if id != frame {
        crate::presentation::framegen::xefg::xell_renumbered(frame, id);
        let repairs = REPAIRS.fetch_add(1, Relaxed) + 1;
        if repairs.is_power_of_two() {
            tracing::info!(frame, last, id, repairs, "low latency: a present renumbered to keep the numbers in order");
        }
    }
    id
}

pub(crate) fn presenting() -> u64 {
    PRESENTING.load(Relaxed)
}

static TICK_STARTS: Mutex<VecDeque<(u64, Instant)>> = Mutex::new(VecDeque::new());
const TICKS_KEPT: usize = 8;
static TIMED: AtomicU64 = AtomicU64::new(0);
static TIMED_TOTAL_US: AtomicU64 = AtomicU64::new(0);
static TIMED_MAX_US: AtomicU64 = AtomicU64::new(0);

fn remember_tick(frame: u64) {
    let mut ticks = TICK_STARTS.lock().unwrap_or_else(PoisonError::into_inner);
    if ticks.len() == TICKS_KEPT {
        ticks.pop_front();
    }
    ticks.push_back((frame, Instant::now()));
}

fn tick_start(frame: u64) -> Option<Instant> {
    TICK_STARTS.lock().unwrap_or_else(PoisonError::into_inner).iter().find(|(f, _)| *f == frame).map(|(_, at)| *at)
}

pub(crate) fn present_tick() -> Option<Instant> {
    let frame = frames().presenting?;
    tick_start(frame)
}

fn presented_since_tick(frame: u64) {
    if let Some(at) = tick_start(frame) {
        let us = at.elapsed().as_micros() as u64;
        SwapChain::simulation_presented(us);
        TIMED.fetch_add(1, Relaxed);
        TIMED_TOTAL_US.fetch_add(us, Relaxed);
        TIMED_MAX_US.fetch_max(us, Relaxed);
    }
}

#[repr(C)]
pub struct LatencyResult {
    version: u32,
    pub frames: [FrameReport; 64],
    reserved: [u8; 32],
}

impl LatencyResult {
    const ZERO: LatencyResult = LatencyResult { version: 0, frames: [FrameReport::ZERO; 64], reserved: [0; 32] };
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FrameReport {
    pub frame: u64,
    pub input_sample: u64,
    pub simulation_start: u64,
    pub simulation_end: u64,
    pub submit_start: u64,
    pub submit_end: u64,
    pub present_start: u64,
    pub present_end: u64,
    pub driver_start: u64,
    pub driver_end: u64,
    pub os_queue_start: u64,
    pub os_queue_end: u64,
    pub gpu_start: u64,
    pub gpu_end: u64,
    pub gpu_active_us: u32,
    pub gpu_frame_us: u32,
    pub camera_constructed: u64,
    pub cross_adapter_copy_us: u32,
    pub generated_frame_us: u32,
    reserved: [u8; 104],
}

const _: () = assert!(size_of::<FrameReport>() == 240 && size_of::<LatencyResult>() == 15_400);
const _: () = {
    use std::mem::offset_of;
    assert!(offset_of!(FrameReport, gpu_start) == 96);
    assert!(offset_of!(FrameReport, gpu_end) == 104);
    assert!(offset_of!(FrameReport, gpu_active_us) == 112);
    assert!(offset_of!(FrameReport, gpu_frame_us) == 116);
    assert!(offset_of!(LatencyResult, frames) == 8);
    assert!(make_version::<LatencyResult>() == 0x1_3C28);
};

impl FrameReport {
    const ZERO: FrameReport = FrameReport {
        frame: 0,
        input_sample: 0,
        simulation_start: 0,
        simulation_end: 0,
        submit_start: 0,
        submit_end: 0,
        present_start: 0,
        present_end: 0,
        driver_start: 0,
        driver_end: 0,
        os_queue_start: 0,
        os_queue_end: 0,
        gpu_start: 0,
        gpu_end: 0,
        gpu_active_us: 0,
        gpu_frame_us: 0,
        camera_constructed: 0,
        cross_adapter_copy_us: 0,
        generated_frame_us: 0,
        reserved: [0; 104],
    };
}

impl Default for FrameReport {
    fn default() -> FrameReport {
        FrameReport::ZERO
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    pub frames: u32,
    pub to_present_ms: f64,
    pub to_card_end_ms: f64,
    pub to_the_later_ms: f64,
    pub card_active_ms: f64,
    pub generated_ms: f64,
    pub newest: u64,
}

pub fn report_of(frames: &[FrameReport], after: u64) -> Report {
    let mut r = Report { newest: after, ..Report::default() };
    let (mut present, mut card, mut later, mut active, mut generated, mut generated_n) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    for f in frames.iter().filter(|f| f.frame > after) {
        r.newest = r.newest.max(f.frame);
        if f.simulation_start == 0 || f.present_end < f.simulation_start || f.gpu_end < f.simulation_start {
            continue;
        }
        r.frames += 1;
        present += f.present_end - f.simulation_start;
        card += f.gpu_end - f.simulation_start;
        later += f.present_end.max(f.gpu_end) - f.simulation_start;
        active += u64::from(f.gpu_active_us);
        if f.generated_frame_us != 0 {
            generated += u64::from(f.generated_frame_us);
            generated_n += 1;
        }
    }
    if r.frames > 0 {
        let n = f64::from(r.frames) * 1e3;
        (r.to_present_ms, r.to_card_end_ms, r.card_active_ms) = (present as f64 / n, card as f64 / n, active as f64 / n);
        r.to_the_later_ms = later as f64 / n;
    }
    if generated_n > 0 {
        r.generated_ms = generated as f64 / 1e3 / generated_n as f64;
    }
    r
}

fn driver_report() -> Option<Report> {
    static NEWEST: AtomicU64 = AtomicU64::new(0);
    let api = nvapi()?;
    let Calls::Nvapi { latency: Some(latency), .. } = api.calls else { return None };
    let mut result: Box<LatencyResult> = Box::new(LatencyResult::ZERO);
    result.version = make_version::<LatencyResult>();
    if unsafe { latency(api.device as *mut c_void, &mut *result) } != 0 {
        return None;
    }
    let report = report_of(&result.frames, NEWEST.load(Relaxed));
    NEWEST.store(report.newest, Relaxed);
    Some(report)
}

const XELL: &str = "Xe Low Latency";

fn spoken_for(driver: Option<&Api>) -> &'static str {
    if driver.is_some_and(Api::is_xell) { XELL } else { "Reflex" }
}

fn worth_a_line(driver: Option<&Api>, (sleeps, avg_ms, longest_ms): (u64, f64, f64), amiss: u64) -> bool {
    driver.is_some_and(Api::is_xell) || amiss > 0 || sleeps > 0 && (avg_ms >= 3.0 || longest_ms >= 10.0)
}

pub(crate) fn line() {
    let paths = Paths::given();
    if !paths.any() && !SwapChain::measuring_latency() {
        for count in [&TICK_NUMBERED, &SELF_NUMBERED, &SKIPPED_BY_RENDER, &SKIPPED_BY_SUBMIT, &TIMED, &TIMED_TOTAL_US, &TIMED_MAX_US] {
            count.store(0, Relaxed);
        }
        return;
    }
    let driver = paths.driver.is_some();
    let through = paths.driver.map_or("none", Api::name);
    let sleeps = SLEEP_COUNT.swap(0, Relaxed);
    let avg_ms = SLEEP_TOTAL_US.swap(0, Relaxed) as f64 / 1e3 / sleeps.max(1) as f64;
    let longest_ms = SLEEP_MAX_US.swap(0, Relaxed) as f64 / 1e3;
    let ticked = TICK_NUMBERED.swap(0, Relaxed);
    let own = SELF_NUMBERED.swap(0, Relaxed);
    let not_begun = SKIPPED_BY_RENDER.swap(0, Relaxed);
    let not_run = SKIPPED_BY_SUBMIT.swap(0, Relaxed);
    let (by_card, card_calls) = REFUSED.take(API.get().and_then(|api| api.as_ref().ok()).map_or("", Api::name));
    let (by_xell, xell_calls) = XELL_REFUSED.take(XELL);
    let (refused, refused_calls) = (by_card + by_xell, card_calls + &xell_calls);
    let unslept = UNSLEPT.swap(0, Relaxed);
    let limit_us = GIVEN_LIMIT.load(Relaxed);
    let who = spoken_for(paths.driver);
    if paths.any() && worth_a_line(paths.driver, (sleeps, avg_ms, longest_ms), not_begun + not_run + refused) {
        tracing::info!(
            through,
            limit_us,
            "{who} since the last line: {sleeps} sleeps before a game tick, {avg_ms:.1} ms on average, the longest {longest_ms:.1} ms; \
             presents with a tick's frame number {ticked} and with one of their own {own}; built frames the render thread did not \
             begin {not_begun} and posted ones the submit thread did not {not_run}; calls refused {refused}{refused_calls}; ticks without a sleep {unslept}"
        );
    } else {
        tracing::debug!(
            through,
            limit_us,
            "{who} since the last line: {sleeps} sleeps before a game tick, {avg_ms:.1} ms on average, the longest {longest_ms:.1} ms; \
             presents with a tick's frame number {ticked} and with one of their own {own}; built frames the render thread did not \
             begin {not_begun} and posted ones the submit thread did not {not_run}; calls refused {refused}{refused_calls}; ticks without a sleep {unslept}"
        );
    }
    let timed = TIMED.swap(0, Relaxed);
    let total_us = TIMED_TOTAL_US.swap(0, Relaxed);
    let max_us = TIMED_MAX_US.swap(0, Relaxed);
    let report = if driver { driver_report() } else { None };
    let said = || {
        format!(
            "from a tick's start to its frame's present {:.1} ms on average, {:.1} ms the longest ({timed} presents); the \
             performance panel: {}; the driver's report: {}",
            total_us as f64 / 1e3 / timed.max(1) as f64,
            max_us as f64 / 1e3,
            crate::overlay::perf::timing().latency.map_or_else(|| "no latency".to_owned(), |latency| {
                format!("{:.1} ms{}", latency.ms, if latency.estimated { ", estimated" } else { "" })
            }),
            match report {
                Some(r) if r.frames > 0 => format!(
                    "{:.1} ms from the simulation to the later of the present, {:.1} ms, and of the card's end, {:.1} ms, over {} \
                     frames; card active {:.1} ms, frame generation {:.2} ms",
                    r.to_the_later_ms, r.to_present_ms, r.to_card_end_ms, r.frames, r.card_active_ms, r.generated_ms
                ),
                Some(_) => "no frame".to_owned(),
                None => "none on this way".to_owned(),
            },
        )
    };
    if SwapChain::measuring_latency() {
        tracing::info!("{who} latency since the last line: {}", said());
    } else {
        tracing::debug!("{who} latency since the last line: {}", said());
    }
    apart::line();
    auto_line(unslept);
}

#[cfg(test)]
mod report_tests {
    use super::{Api, Calls, FrameReport, Report, report_of, spoken_for, worth_a_line};

    #[test]
    fn xe_low_latency_is_named_and_told_even_when_it_holds_nothing() {
        let by = |calls| Api { device: 0, calls };
        let (xell, streamline) = (by(Calls::Xell), by(Calls::Streamline));
        assert_eq!([Some(&xell), Some(&streamline), None].map(spoken_for), ["Xe Low Latency", "Reflex", "Reflex"]);
        let quiet = (240, 0.4, 2.0);
        assert!(worth_a_line(Some(&xell), quiet, 0) && worth_a_line(Some(&xell), (0, 0.0, 0.0), 0));
        assert!(!worth_a_line(Some(&streamline), quiet, 0) && !worth_a_line(None, (0, 0.0, 0.0), 0));
        for (held, amiss) in [((240, 3.0, 4.0), 0), ((240, 0.4, 10.0), 0), (quiet, 1)] {
            assert!(worth_a_line(Some(&streamline), held, amiss), "{held:?}, {amiss}");
        }
    }

    #[test]
    fn a_frame_lasts_until_the_later_of_its_present_and_the_card_s_end() {
        let frame = |frame, present_end, gpu_end| FrameReport {
            frame,
            simulation_start: 1_000,
            present_end,
            gpu_end,
            gpu_active_us: 9_000,
            ..FrameReport::default()
        };
        let frames = [frame(4, 31_000, 41_000), frame(5, 31_000, 41_000), frame(6, 51_000, 21_000), frame(7, 0, 41_000)];
        let report = report_of(&frames, 4);
        let told = Report {
            frames: 2,
            to_present_ms: 40.0,
            to_card_end_ms: 30.0,
            to_the_later_ms: 45.0,
            card_active_ms: 9.0,
            newest: 7,
            ..Report::default()
        };
        assert_eq!(report, told, "one seen before, two that count, one without a present");
    }
}

#[cfg(test)]
mod auto_line_tests {
    use super::load_words;

    #[test]
    fn a_load_nobody_read_is_unavailable_and_not_zero() {
        assert_eq!(load_words(0, 0), "load unavailable");
        assert_eq!(load_words(0, 3), "0% busy");
        assert_eq!(load_words(180, 2), "90% busy");
    }
}

#[cfg(test)]
mod present_order_tests {
    use super::PresentOrder;
    use std::collections::VecDeque;

    fn issue(issued: &mut u64, count: u64) -> u64 {
        let first = *issued + 1;
        *issued += count;
        first
    }

    #[test]
    fn presents_keep_their_numbers_in_order_through_repeats_and_late_ticks() {
        let mut order = PresentOrder::new();
        let mut issued = 9;
        for (frame, expected) in [(0, 10), (8, 11), (9, 12), (26, 26), (26, 27), (24, 28), (43, 43)] {
            issued = issued.max(frame);
            let last = order.last;
            let id = order.id(frame, |count| issue(&mut issued, count));
            assert_eq!(id, expected);
            assert!(id > last);
        }
    }

    #[test]
    fn a_tick_presented_late_renumbers_only_the_frames_already_on_their_way() {
        for ahead in 0..=2 * super::frames::QUEUE_CAP {
            let mut order = PresentOrder::new();
            let mut issued = 0;
            let mut ticks = VecDeque::from([issue(&mut issued, 1)]);
            for _ in 0..240 {
                let own = issue(&mut issued, 1);
                assert_eq!(order.id(own, |_| unreachable!()), own);
            }
            ticks.extend((0..ahead).map(|_| issue(&mut issued, 1)));
            let (mut renumbered, mut rooms) = (Vec::new(), 0);
            for shown in 0..1_000 {
                let frame = ticks.pop_front().unwrap_or_else(|| issue(&mut issued, 1));
                let last = order.last;
                let id = order.id(frame, |count| {
                    rooms += 1;
                    issue(&mut issued, count)
                });
                assert!(id > last);
                if id != frame {
                    renumbered.push(shown);
                }
                if ahead > 0 {
                    ticks.push_back(issue(&mut issued, 1));
                }
            }
            assert_eq!(renumbered, (0..=ahead).collect::<Vec<_>>(), "{ahead} ticks begun ahead of the present");
            assert_eq!(rooms, 1, "{ahead}");
        }
    }
}
