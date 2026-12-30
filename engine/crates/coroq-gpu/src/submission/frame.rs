// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::device::object::{HRESULT, S_FALSE, S_OK, This};
use crate::diag::frame_chain::Kind;

mod deadline;
mod displayed;
mod flip_pace;
pub(crate) mod turn;
pub use displayed::enabled as displayed_cap_enabled;
pub use displayed::{
    choice_offered as cap_frames_offered, forced as cap_frames_forced, pictures_now,
    set_setting as set_cap_frames, setting as cap_frames_setting,
};
pub(crate) use displayed::{
    cap_beside_the_middle, displayed_cap, least_refresh, limit_holds, on_a_slow_screen, refresh_holds,
    screen_holds, title_rate_allowed,
};
pub(crate) use flip_pace::note_vsync;

const WAIT_EXPIRED: HRESULT = S_FALSE;
const EVENT_ORIGIN: u32 = 0;
const EVENT_FLIP: u32 = 2;
const WAIT_FLAG_TOKEN_ON_TIMEOUT: u32 = 2;
const BASE_INTERVAL: Duration = Duration::from_micros(16_667);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Clock {
    start: Instant,
    first: u64,
}

struct Pacer {
    clocks: [Clock; 3],
    guest_interval: Duration,
    cap: Option<Duration>,
    displayed: Option<displayed::Limit>,
    drawn: Duration,
    asked: Option<displayed::Asked>,
    live: Option<live::Live>,
    vrr: Option<u32>,
    screen: Option<displayed::Limit>,
    synced: Option<Duration>,
    flip_interval: Duration,
    flip: Option<Arc<Mutex<flip_pace::Pacer>>>,
}

impl Pacer {
    fn unsynced(&self) -> Duration {
        test_interval().or(self.cap).unwrap_or(self.guest_interval)
    }

    fn paced(&self) -> Duration {
        let paced = self.unsynced();
        self.synced.map_or(paced, |least| paced.max(least))
    }

    fn base(&self) -> Duration {
        in_background(self.paced())
    }

    fn flip_period(&mut self, last: u64, hold_ns: u64) -> Duration {
        let period = in_background(held_by(self.paced(), hold_ns));
        if period != self.flip_interval {
            let c = &mut self.clocks[index_of(EVENT_FLIP)];
            if let Ok(ticks) = u32::try_from(last.saturating_sub(c.first))
                && let Some(span) = self.flip_interval.checked_mul(ticks)
                && let Some(at) = c.start.checked_add(span)
            {
                c.start = at;
                c.first = c.first.max(last);
            }
            self.flip_interval = period;
        }
        period
    }

    fn rebase_ticks(&mut self) {
        let first = LAST_TICK.iter().map(|t| t.load(Ordering::Relaxed)).max().unwrap_or(0);
        self.clocks = [Clock { start: Instant::now(), first }; 3];
        self.flip = None;
        flip_pace::ADAPTIVE_HOLDING.store(false, Ordering::Relaxed);
    }

    fn flip_pacer(&mut self, plan: &Plan, adaptive: bool, generating: bool) -> Option<Arc<Mutex<flip_pace::Pacer>>> {
        if generating {
            self.flip = None;
            return None;
        }
        if plan.poll || plan.hr != S_OK {
            return None;
        }
        if !adaptive {
            self.flip = None;
            return None;
        }
        Some(Arc::clone(self.flip.get_or_insert_with(Default::default)))
    }

    fn publish_holding(&self, owner: &Arc<Mutex<flip_pace::Pacer>>, holding: bool) -> bool {
        let current = self.flip.as_ref().is_some_and(|flip| Arc::ptr_eq(flip, owner));
        if current {
            flip_pace::ADAPTIVE_HOLDING.store(holding, Ordering::Relaxed);
        }
        current
    }

    fn take_title_interval(&mut self, interval: Duration, anchored: bool) {
        let before = self.paced();
        self.guest_interval = interval;
        if !anchored || self.paced() != before {
            self.rebase_ticks();
        }
    }
}

fn anchor_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FRAME_INTERVAL_ANCHOR").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "frame interval: a title's request that leaves the paced interval as it was {} \
             (COROQ_FRAME_INTERVAL_ANCHOR{})",
            if on { "keeps the clock's phase" } else { "restarts the clock" },
            if on { "=0: restarts it" } else { "=0" }
        );
        on
    })
}

impl Clock {
    fn finish_hold(&mut self, plan: &Plan, arrival: Instant) {
        if !plan.extra.is_zero()
            && self.first == plan.tick
            && self.start == arrival
            && let Some(release) = arrival.checked_add(plan.extra)
        {
            self.start = release;
        }
    }

    fn plan_with_rebase(&mut self, now: Instant, interval: Duration, last: u64, limit: Duration, pacing: Pacing) -> Option<Plan> {
        let elapsed = now.saturating_duration_since(self.start);
        let p = plan(elapsed, interval, self.first, last, limit, pacing.catch_up)?;
        if pacing.rebase && !interval.is_zero() && !p.poll && p.hr == S_OK && p.planned.is_zero() {
            self.start = now;
            self.first = p.tick;
        }
        Some(p)
    }
}

#[derive(Clone, Copy, Debug)]
struct Pacing {
    rebase: bool,
    catch_up: bool,
    adaptive: bool,
}

fn rebase_by(value: Option<&str>) -> bool {
    !value.is_some_and(|v| {
        let v = v.trim();
        v == "0" || v.eq_ignore_ascii_case("off") || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("no")
    })
}

fn flip_rebase() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = rebase_by(std::env::var("COROQ_FLIP_REBASE").ok().as_deref());
        tracing::info!(
            on,
            "frame interval: a blocking wait that missed its tick starts that event's clock again from now, so the \
             next one is a whole interval away (COROQ_FLIP_REBASE, =0 keeps the fixed grid)"
        );
        on
    })
}

fn catch_up_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn catch_up() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = catch_up_by(std::env::var("COROQ_FRAME_CATCH_UP").ok().as_deref());
        if on {
            tracing::info!("frame interval: short waits can take the latest missed tick (COROQ_FRAME_CATCH_UP=1)");
        }
        on
    })
}

static INTERVAL_US: AtomicU32 = AtomicU32::new(0);

pub(crate) fn interval_us() -> u32 {
    INTERVAL_US.load(Ordering::Relaxed)
}

pub(crate) fn limit_us() -> u32 {
    flip_pace::limit_us(Duration::from_micros(u64::from(interval_us())))
}

pub(crate) fn slowed_unseen() -> bool {
    let of_an_image = paced_interval() / pictures_now();
    in_background(of_an_image) > of_an_image + Duration::from_micros(1)
}

#[cfg(test)]
pub(crate) fn slowed_unseen_for_test(slowed: bool) {
    UNSEEN_NS.store(if slowed { 1_000_000_000 } else { 0 }, Ordering::Release);
}

fn test_interval() -> Option<Duration> {
    static TEST: LazyLock<Option<Duration>> = LazyLock::new(|| {
        let hz = std::env::var("COROQ_FRAME_HZ").ok()?.trim().parse::<u32>().ok().filter(|hz| (5..=120).contains(hz))?;
        tracing::info!(hz, "frame interval: the clock held at a test rate (COROQ_FRAME_HZ)");
        Some(Duration::from_micros(1_000_000 / u64::from(hz)))
    });
    *TEST
}

static PACER: LazyLock<Mutex<Pacer>> = LazyLock::new(|| {
    Mutex::new(Pacer {
        clocks: [Clock { start: Instant::now(), first: 0 }; 3],
        guest_interval: BASE_INTERVAL,
        cap: None,
        displayed: None,
        drawn: Duration::ZERO,
        asked: None,
        live: None,
        vrr: None,
        screen: None,
        synced: None,
        flip_interval: BASE_INTERVAL,
        flip: None,
    })
});
static FRAMES_BEGUN: AtomicU64 = AtomicU64::new(0);
static VBLANK_HOLD_NS: AtomicU64 = AtomicU64::new(0);

const MOST_HOLD_SHORTENING_PER_CENT: u128 = 1;

fn stale_hold_ignored() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_VBLANK_HOLD_STALE").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "frame interval: a vblank hold more than 1 % shorter than the paced interval is {} \
             (COROQ_VBLANK_HOLD_STALE)",
            if on { "left out until the next present sets it again" } else { "applied" }
        );
        on
    })
}

#[cfg(test)]
pub(crate) fn begun_for_test(frames: u64) {
    FRAMES_BEGUN.fetch_add(frames, Ordering::Relaxed);
}

#[cfg(test)]
fn held_to_vblanks(interval: Duration) -> Duration {
    held_by(interval, VBLANK_HOLD_NS.load(Ordering::Acquire))
}

fn held_by(interval: Duration, hold_ns: u64) -> Duration {
    match hold_ns {
        0 => interval,
        ns if stale_hold_ignored()
            && u128::from(ns) * 100 < interval.as_nanos() * (100 - MOST_HOLD_SHORTENING_PER_CENT) =>
        {
            interval
        }
        ns => interval.min(Duration::from_nanos(ns)),
    }
}

pub(crate) fn hold_to_vblanks(period: Option<Duration>) {
    let ns = period.map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX).max(1));
    if VBLANK_HOLD_NS.load(Ordering::Acquire) == ns {
        return;
    }
    if VBLANK_HOLD_NS.swap(ns, Ordering::AcqRel) != ns {
        static SAID_NS: AtomicU64 = AtomicU64::new(0);
        if ns == 0 {
            tracing::debug!("frame interval: the blocking flip no longer held to the display's vblanks");
        } else if SAID_NS.swap(ns, Ordering::Relaxed) != ns {
            tracing::info!(hold_ns = ns, "frame interval: the blocking flip held just under the display's vblanks");
        } else {
            tracing::debug!(hold_ns = ns, "frame interval: the blocking flip held just under the display's vblanks again");
        }
    }
}

pub(crate) fn adaptive_holding() -> bool {
    flip_pace::ADAPTIVE_HOLDING.load(Ordering::Relaxed)
}

pub fn set_frame_pacing(on: bool) {
    flip_pace::set(on);
}

pub fn frame_pacing() -> bool {
    flip_pace::enabled()
}

pub fn frame_pacing_setting() -> bool {
    flip_pace::setting()
}

pub fn frame_pacing_forced() -> Option<bool> {
    flip_pace::forced()
}

static BACKGROUND_NS: AtomicU64 = AtomicU64::new(0);
static FOCUSED: AtomicBool = AtomicBool::new(true);

fn in_background(interval: Duration) -> Duration {
    let interval = background_interval(interval, FOCUSED.load(Ordering::Acquire), BACKGROUND_NS.load(Ordering::Acquire));
    background_interval(interval, false, UNSEEN_NS.load(Ordering::Acquire))
}

fn background_interval(interval: Duration, focused: bool, limit_ns: u64) -> Duration {
    if focused || limit_ns == 0 { interval } else { interval.max(Duration::from_nanos(limit_ns)) }
}

pub fn set_background_cap(fps: Option<u32>) {
    let ns = fps.filter(|&f| (1..=1000).contains(&f)).map_or(0, |f| 1_000_000_000_u64.div_ceil(u64::from(f)));
    if BACKGROUND_NS.swap(ns, Ordering::AcqRel) == ns {
        return;
    }
    tracing::info!(fps = fps.unwrap_or(0), "frame interval: the limit while the window is in the background (0: none)");
    if !FOCUSED.load(Ordering::Acquire) {
        lock_pacer().rebase_ticks();
    }
}

const UNSEEN_FPS: u64 = 120;
static UNSEEN_NS: AtomicU64 = AtomicU64::new(0);

fn unseen_ns(unseen: bool, on: bool) -> u64 {
    if unseen && on { 1_000_000_000_u64.div_ceil(UNSEEN_FPS) } else { 0 }
}

pub(crate) fn behind_launch_window(behind: bool) {
    static ON: OnceLock<bool> = OnceLock::new();
    let on = *ON.get_or_init(|| {
        let on = std::env::var("COROQ_LAUNCH_PACE").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            fps = UNSEEN_FPS,
            "frame interval: the title's pictures behind the launch window, which nobody sees, {} (COROQ_LAUNCH_PACE{})",
            if on { "are held to this rate" } else { "come as fast as they can" },
            if on { "=0: as fast as they can" } else { "=0" }
        );
        on
    });
    let ns = unseen_ns(behind, on);
    if UNSEEN_NS.swap(ns, Ordering::AcqRel) != ns {
        lock_pacer().rebase_ticks();
    }
}

pub fn background_cap() -> u32 {
    match BACKGROUND_NS.load(Ordering::Acquire) {
        0 => 0,
        ns => ((1_000_000_000 + ns / 2) / ns) as u32,
    }
}

pub(crate) fn set_focused(focused: bool) {
    if FOCUSED.swap(focused, Ordering::AcqRel) == focused || BACKGROUND_NS.load(Ordering::Acquire) == 0 {
        return;
    }
    tracing::debug!(focused, "frame interval: the window's focus changed under a background limit");
    lock_pacer().rebase_ticks();
}

static VRR: AtomicBool = AtomicBool::new(false);

pub fn vrr_asked() -> bool {
    VRR.load(Ordering::Acquire)
}

pub fn set_vrr(on: bool) {
    if VRR.swap(on, Ordering::AcqRel) == on {
        return;
    }
    tracing::info!(on, "frame limit: the variable-refresh limit (just under the screen's refresh)");
    if !on {
        let enabled = counts_displayed();
        let mut c = lock_pacer();
        c.vrr = None;
        c.reselect(enabled);
    }
}

pub(crate) fn vrr_refresh(refresh: Option<(u32, u32)>) {
    if !vrr_asked() || test_interval().is_some() {
        return;
    }
    let limit = refresh.and_then(|(num, den)| displayed::vrr_limit(num, den));
    let enabled = counts_displayed();
    let mut c = lock_pacer();
    if c.vrr == limit {
        return;
    }
    c.vrr = limit;
    tracing::info!(
        refresh = ?refresh,
        limit_fps = limit.map_or(0.0, |m| f64::from(m) / 1000.0),
        "frame limit: the variable-refresh limit from the screen's refresh"
    );
    c.reselect(enabled);
}

pub(crate) fn screen_waited_for(refresh: Option<(u32, u32)>, follows: bool, most_pictures: Option<u32>) {
    let screen = displayed::let_through(refresh, follows, most_pictures).filter(|_| displayed::keeps_under_the_screen());
    let mut c = lock_pacer();
    c.screen = screen;
    c.refresh_generation();
    UNDER_THE_SCREEN.store(c.synced.is_some(), Ordering::Relaxed);
}

static UNDER_THE_SCREEN: AtomicBool = AtomicBool::new(false);

pub(crate) fn under_the_screen() -> bool {
    UNDER_THE_SCREEN.load(Ordering::Relaxed)
}

pub(crate) fn paced_interval() -> Duration {
    lock_pacer().paced()
}

#[cfg(test)]
pub(crate) fn counts_what_is_shown_for_test() {
    lock_pacer().refresh_generation();
}

fn lock_pacer() -> std::sync::MutexGuard<'static, Pacer> {
    PACER.lock().unwrap_or_else(|e| e.into_inner())
}

mod live;

pub fn live_rate(fps: Option<u32>) {
    if !live::on() {
        return;
    }
    let mut c = lock_pacer();
    let Some(interval) = fps.and_then(live::interval_of) else {
        c.live = None;
        return;
    };
    c.live = Some(live::Live { interval, until: current() + live::WINDOW_FRAMES });
    if c.guest_interval != interval {
        tracing::info!(?interval, before = ?c.guest_interval, "frame interval: given by the settings menu, run at once");
        c.guest_interval = interval;
        c.rebase_ticks();
    }
}

fn hold_40() -> bool {
    static HOLD: LazyLock<bool> = LazyLock::new(|| {
        std::env::var("COROQ_CAP_40")
            .ok()
            .is_none_or(|v| v.trim() != "0")
    });
    *HOLD
}

fn counts_displayed() -> bool {
    displayed_cap_enabled() && test_interval().is_none()
}

pub fn set_rate(rate: Option<f64>, forced: bool) {
    lock_pacer().select_rate(rate, forced, hold_40(), counts_displayed());
}

fn reselect() {
    let enabled = counts_displayed();
    lock_pacer().reselect(enabled);
}

const HELD_BY_US: [u32; 6] = [20, 75, 80, 90, 120, 144];

pub fn held_by_us(rate: f64) -> Option<Duration> {
    HELD_BY_US.iter().find(|&&fps| rate == f64::from(fps)).map(|&fps| Duration::from_nanos(1_000_000_000 / u64::from(fps)))
}

fn clock_cap(rate: Option<f64>, forced: bool, hold: bool) -> Option<Duration> {
    match rate? {
        40.0 if hold => Some(Duration::from_millis(25)),
        1000.0 if !forced => Some(Duration::ZERO),
        rate => held_by_us(rate),
    }
}

pub fn set_cap(cap: Option<Duration>) {
    let mut c = lock_pacer();
    c.displayed = None;
    c.drawn = Duration::ZERO;
    c.asked = None;
    c.change_cap(cap);
}

pub(crate) extern "system" fn set_interval(
    _: This,
    _output: This,
    length: u32,
    _period: u32,
    _flags: u32,
) -> HRESULT {
    let asked = match length {
        0 => BASE_INTERVAL,
        us => Duration::from_micros(u64::from(us)),
    };
    let anchored = anchor_on();
    let mut c = lock_pacer();
    let (interval, open) = live::answered(asked, c.live, current());
    if !open {
        c.live = None;
    }
    if let Some(cap) = c.cap.filter(|&cap| !cap.is_zero() && cap != asked) {
        tracing::info!(?asked, ?cap, "frame interval: keeping the selected clock");
    } else if interval == asked {
        tracing::info!(?interval, "frame interval: asked by the title");
    } else {
        tracing::info!(?asked, ?interval, "frame interval: asked by the title as its settings change, the new rate kept");
    }
    c.take_title_interval(interval, anchored);
    S_OK
}

pub(crate) extern "system" fn schedule(
    _: This,
    _kind: u32,
    _offset: u32,
    _list: *const u8,
    _flags: u32,
) -> HRESULT {
    S_OK
}

pub fn current() -> u64 {
    FRAMES_BEGUN.load(Ordering::Relaxed)
}

#[cfg(test)]
pub(crate) fn pass_for_test(frames: u64) {
    FRAMES_BEGUN.fetch_add(frames, Ordering::Relaxed);
}

static LAST_TICK: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn index_of(kind: u32) -> usize {
    (kind as usize).min(LAST_TICK.len() - 1)
}

#[derive(Debug, PartialEq, Eq)]
struct Plan {
    tick: u64,
    poll: bool,
    hr: HRESULT,
    target: Duration,
    planned: Duration,
    extra: Duration,
}

impl Plan {
    fn cap_wait_us(&self, blocked: Duration, late: Duration) -> u64 {
        let native = if self.extra.is_zero() { blocked } else { blocked.saturating_sub(late).saturating_sub(self.extra) };
        native.as_micros() as u64
    }

    #[cfg(test)]
    fn wait_parts_us(&self, blocked: Duration, late: Duration) -> (u64, u64) {
        let native = self.cap_wait_us(blocked, late);
        (native, (blocked.as_micros() as u64).saturating_sub(native))
    }

    fn sample<'a>(
        &mut self,
        pacer: Option<&'a Mutex<flip_pace::Pacer>>,
        now: Instant,
        limit_us: u32,
        limit: Duration,
    ) -> Option<std::sync::MutexGuard<'a, flip_pace::Pacer>> {
        let mut pacer = pacer?.try_lock().ok()?;
        if let Some(hold) = pacer.arrived(now, limit_us) {
            self.hold(hold, limit);
        }
        Some(pacer)
    }

    fn hold(&mut self, requested: Duration, limit: Duration) {
        let extra = requested.min(limit).saturating_sub(self.planned);
        if let Some(target) = self.target.checked_add(extra) {
            self.target = target;
            self.planned += extra;
            self.extra += extra;
        }
    }
}

fn plan(elapsed: Duration, interval: Duration, first: u64, last: u64, limit: Duration, catch_up: bool) -> Option<Plan> {
    let after = last.checked_add(1)?;
    if interval.is_zero() {
        return Some(Plan { tick: after, poll: false, hr: S_OK, target: elapsed, planned: Duration::ZERO, extra: Duration::ZERO });
    }
    let period = interval.as_nanos();
    let poll = limit < interval;
    let next = first.checked_add(u64::try_from(elapsed.as_nanos() / period).ok()?)?.checked_add(1)?.max(after);
    let at = u128::from(next - first).checked_mul(period)?;
    let remaining = at.saturating_sub(elapsed.as_nanos());
    let (tick, hr, planned) = if next > after && (catch_up || limit.as_nanos() >= remaining) {
        (next - 1, S_OK, Duration::ZERO)
    } else if remaining > limit.as_nanos() {
        (next, WAIT_EXPIRED, limit)
    } else {
        (next, S_OK, Duration::from_nanos(u64::try_from(remaining).ok()?))
    };
    Some(Plan { tick, poll, hr, target: elapsed.checked_add(planned)?, planned, extra: Duration::ZERO })
}

fn issues_token(kind: u32, hr: HRESULT, flags: u32) -> bool {
    kind == EVENT_ORIGIN && (hr == S_OK || flags & WAIT_FLAG_TOKEN_ON_TIMEOUT != 0)
}

fn begun() -> u64 {
    let frame = FRAMES_BEGUN.fetch_add(1, Ordering::Relaxed) + 1;
    super::draw::record_census::boundary(frame - 1);
    coroq_telemetry::frame_mark_named!("title frame (origin event)");
    crate::host::tick();
    crate::textures::resource::reap_evicted_held();
    crate::diag::stall::start();
    crate::raytracing::absent::told::image();
    crate::presentation::reflex::submit_begin();
    frame
}

pub(crate) fn replayed(kind: u32, hr: HRESULT, flags: u32) {
    if issues_token(kind, hr, flags) {
        begun();
    }
}

pub(crate) extern "system" fn wait(
    _: This,
    kind: u32,
    timeout_ms: u32,
    _list: *const u8,
    flags: u32,
    token: *mut u64,
) -> HRESULT {
    coroq_telemetry::title_thread_name("title: waits for frame events");
    let _zones = crate::diag::submit_zones::enter_zone(crate::diag::submit_zones::SubmitZone::FrameWait);
    let limit = Duration::from_millis(u64::from(timeout_ms));
    let index = index_of(kind);
    let flip = kind == EVENT_FLIP;
    let pacing = Pacing { rebase: flip_rebase(), catch_up: catch_up(), adaptive: flip && flip_pace::enabled() };
    let (start, now, mut plan, pacer, limit_us, turn) = {
        let mut c = lock_pacer();
        c.refresh_generation();
        let base = c.base();
        INTERVAL_US.store(base.as_micros().min(u128::from(u32::MAX)) as u32, Ordering::Relaxed);
        let previous = LAST_TICK[index].load(Ordering::Relaxed);
        let generating = flip && displayed::adding();
        let interval = if flip {
            let hold_ns = if generating || adaptive_holding() { 0 } else { VBLANK_HOLD_NS.load(Ordering::Acquire) };
            c.flip_period(previous, hold_ns)
        } else {
            base
        };
        let limit_us = flip_pace::limit_us(base);
        let now = Instant::now();
        let clock = &mut c.clocks[index];
        let start = clock.start;
        let turn = (flip && !interval.is_zero() && crate::presentation::lead::follows_a_limit())
            .then(|| turn::due(start, clock.first, previous, interval))
            .flatten();
        let plan = clock.plan_with_rebase(now, interval, previous, limit, pacing).unwrap_or(Plan {
            tick: previous,
            poll: true,
            hr: WAIT_EXPIRED,
            target: Duration::ZERO,
            planned: Duration::ZERO,
            extra: Duration::ZERO,
        });
        let pacer = if flip { c.flip_pacer(&plan, pacing.adaptive && limit_us != 0, generating) } else { None };
        if flip && c.flip.is_none() {
            flip_pace::ADAPTIVE_HOLDING.store(false, Ordering::Relaxed);
        }
        (start, now, plan, pacer, limit_us, turn.map(|due| (interval, due)))
    };
    let sample = plan.sample(pacer.as_deref(), now, limit_us, limit);
    if let (Some(sample), Some(owner)) = (&sample, &pacer)
        && sample.holding() != adaptive_holding()
    {
        lock_pacer().publish_holding(owner, sample.holding());
    }
    let (tick, poll, target, planned) = (plan.tick, plan.poll, plan.target, plan.planned);
    let mut hr = plan.hr;
    let _timed = crate::diag::frame_waits::time_guest_call(if poll {
        crate::diag::frame_waits::GuestCall::EventPoll
    } else {
        crate::diag::frame_waits::GuestCall::EventWait
    });
    let (blocked, late) = if planned.is_zero() {
        (Duration::ZERO, Duration::ZERO)
    } else if let Some(deadline) = start.checked_add(target) {
        if kind != EVENT_ORIGIN && !poll {
            crate::presentation::reflex::submit_end_before_pace();
        }
        let paced = crate::diag::frame_chain::mark();
        let waited = deadline::wait_until(deadline);
        let evened = plan.extra > planned / 2;
        crate::diag::frame_chain::passed(paced, if evened { Kind::Evened } else { Kind::Pace });
        waited
    } else {
        hr = WAIT_EXPIRED;
        (Duration::ZERO, Duration::ZERO)
    };
    if let Some(mut sample) = sample
        && hr == S_OK
    {
        sample.released(Instant::now());
    }
    if hr == S_OK {
        if let Some((interval, due)) = turn.filter(|_| !poll) {
            turn::note(interval, due, now);
        }
        LAST_TICK[index].fetch_max(tick, Ordering::Relaxed);
        if !plan.extra.is_zero() {
            lock_pacer().clocks[index].finish_hold(&plan, now);
        }
    }
    if flip && !poll {
        crate::host::turn_waited(blocked);
    }
    let wait_us = blocked.as_micros() as u64;
    crate::diag::frame_waits::slept(wait_us);
    crate::overlay::perf::held(wait_us);
    crate::presentation::reflex::note_paced(plan.cap_wait_us(blocked, late));
    #[cfg(feature = "diagnostics")]
    {
        use crate::diag::copy_counts::{C, add};
        add(C::PaceWaits, 1);
        add(C::PaceUs, wait_us);
    }
    if issues_token(kind, hr, flags) {
        let frame = begun();
        if !token.is_null() {
            unsafe { token.write(frame) };
        }
    }
    #[cfg(feature = "diagnostics")]
    tracing::trace!(
        kind,
        timeout_ms,
        flags,
        hr,
        tick,
        planned_us = planned.as_micros() as u64,
        held_us = plan.extra.as_micros() as u64,
        blocked_us = wait_us,
        late_us = late.as_micros() as u64,
        frame = current(),
        "frame wait: returned"
    );
    hr
}

pub(crate) extern "system" fn statistics(
    _: This,
    _token: u64,
    _kinds: u32,
    count: *mut u32,
    _out: *mut u8,
) -> HRESULT {
    if !count.is_null() {
        unsafe { count.write(0) };
    }
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polls_catch_up_and_tokens() {
        let ms = Duration::from_millis;
        let check = |t, last, limit| {
            let p = plan(ms(t), ms(10), 0, last, ms(limit), false).unwrap();
            (p.tick, p.hr, p.poll, p.planned)
        };
        assert_eq!(check(19, 0, 1), (1, S_OK, true, ms(0)));
        assert_eq!(check(19, 0, 0), (2, WAIT_EXPIRED, true, ms(0)));
        assert_eq!(check(97, 0, 10), (9, S_OK, false, ms(0)));
        assert_eq!(check(1, 2, 10), (3, WAIT_EXPIRED, false, ms(10)));
        assert_eq!(check(1, 2, 29), (3, S_OK, false, ms(29)));
        assert!(issues_token(EVENT_ORIGIN, S_OK, 0));
        assert!(!issues_token(EVENT_ORIGIN, WAIT_EXPIRED, 0));
        assert!(issues_token(EVENT_ORIGIN, WAIT_EXPIRED, WAIT_FLAG_TOKEN_ON_TIMEOUT));
        assert!(!issues_token(1, S_OK, WAIT_FLAG_TOKEN_ON_TIMEOUT));
        assert!(plan(ms(1), ms(1), u64::MAX, 0, ms(1), false).is_none());
        assert!(plan(ms(1), ms(1), 0, u64::MAX, ms(1), false).is_none());
    }

    const PACED: Pacing = Pacing { rebase: true, catch_up: false, adaptive: false };
    const ADAPTIVE: Pacing = Pacing { adaptive: true, ..PACED };
    const SIXTIETH: Duration = BASE_INTERVAL;

    fn pacer_at(start: Instant, interval: Duration) -> Pacer {
        Pacer {
            clocks: [Clock { start, first: 0 }; 3],
            guest_interval: interval,
            cap: None,
            displayed: None,
            drawn: Duration::ZERO,
            asked: None,
            live: None,
            vrr: None,
            screen: None,
            synced: None,
            flip_interval: interval,
            flip: None,
        }
    }

    fn flip(c: &mut Pacer, now: Instant, last: u64, limit: Duration, pacing: Pacing, generating: bool) -> Plan {
        let interval = c.flip_period(last, 0);
        let clock = &mut c.clocks[index_of(EVENT_FLIP)];
        let start = clock.start;
        let mut p = clock.plan_with_rebase(now, interval, last, limit, pacing).unwrap();
        let pacer = c.flip_pacer(&p, pacing.adaptive, generating);
        let limit_us = interval.as_micros() as u32;
        if let Some(mut sample) = p.sample(pacer.as_deref(), now, limit_us, limit) {
            let release = start + p.target;
            assert_eq!(release, now + p.planned);
            assert!(release <= now + limit);
            sample.released(release);
        }
        c.clocks[index_of(EVENT_FLIP)].finish_hold(&p, now);
        p
    }

    #[test]
    fn missed_ticks_on_short_waits_need_the_opt_in() {
        let ms = Duration::from_millis;
        for (value, on) in [(None, false), (Some("0"), false), (Some("true"), false), (Some("1"), true), (Some(" 1 "), true)] {
            for (t, limit) in [(19, 0), (12, 5)] {
                let p = plan(ms(t), ms(10), 0, 0, ms(limit), catch_up_by(value)).unwrap();
                assert!(p.poll);
                if on {
                    assert_eq!((p.tick, p.hr, p.planned), (1, S_OK, ms(0)));
                } else {
                    assert_eq!((p.tick, p.hr, p.planned), (2, WAIT_EXPIRED, ms(limit)));
                }
            }
        }
    }

    #[test]
    fn the_rebase_is_on_unless_turned_off() {
        assert!(rebase_by(None));
        for value in ["1", "on", "true", "", "unknown"] {
            assert!(rebase_by(Some(value)), "{value:?}");
        }
        for value in ["0", "off", "OFF", "false", "no", " off "] {
            assert!(!rebase_by(Some(value)), "{value:?}");
        }
    }

    #[test]
    fn a_missed_blocking_wait_starts_its_clock_again_without_a_short_frame() {
        let start = Instant::now();
        let interval = Duration::from_micros(33_333);
        let mut c = Clock { start, first: 0 };
        let late = start + Duration::from_millis(77);
        let p = c.plan_with_rebase(late, interval, 0, interval, PACED).unwrap();
        assert_eq!((p.tick, p.hr, p.planned), (2, S_OK, Duration::ZERO));
        assert_eq!((c.start, c.first), (late, 2));
        let p = c.plan_with_rebase(late + Duration::from_millis(10), interval, p.tick, interval, PACED).unwrap();
        assert_eq!((p.tick, p.hr, p.planned), (3, S_OK, Duration::from_micros(23_333)));
        assert_eq!(c.start + p.target, late + interval);
    }

    #[test]
    fn polls_and_time_outs_never_start_a_clock_again() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let mut c = Clock { start, first: 5 };
        for (elapsed, last, limit) in [(19, 5, 1), (19, 5, 0), (1, 7, 10)] {
            c.plan_with_rebase(start + ms(elapsed), ms(10), last, ms(limit), PACED).unwrap();
            assert_eq!((c.start, c.first), (start, 5));
        }
        let mut c = Clock { start, first: 0 };
        let fixed = Pacing { rebase: false, ..PACED };
        let p = c.plan_with_rebase(start + ms(77), ms(10), 0, ms(10), fixed).unwrap();
        assert_eq!((p.tick, p.hr), (7, S_OK));
        assert_eq!((c.start, c.first), (start, 0));
    }

    #[test]
    fn caps_stay_on_the_original_phase() {
        for hz in [30, 40, 60, 120, 240] {
            let interval = Duration::from_micros((1_000_000 + hz / 2) / hz);
            for i in 0..500 {
                let p = plan(interval * i + Duration::from_micros(300), interval, 12, 12 + u64::from(i), interval, false).unwrap();
                assert_eq!((p.hr, p.target, p.tick), (S_OK, interval * (i + 1), 13 + u64::from(i)));
            }
        }
    }

    #[test]
    fn a_title_interval_that_changes_nothing_keeps_the_clock_phase() {
        let start = Instant::now() - Duration::from_secs(1);
        let mut c = Pacer { clocks: [Clock { start, first: 12 }; 3], ..pacer_at(start, Duration::from_millis(25)) };
        let phase = |c: &Pacer| c.clocks.map(|k| (k.start, k.first));
        c.take_title_interval(Duration::from_millis(25), true);
        assert_eq!(phase(&c), [(start, 12); 3]);
        c.cap = Some(Duration::from_millis(25));
        c.take_title_interval(Duration::from_micros(16_667), true);
        assert_eq!(phase(&c), [(start, 12); 3]);
        assert_eq!(c.guest_interval, Duration::from_micros(16_667));
        c.cap = None;
        c.take_title_interval(Duration::from_micros(33_333), true);
        assert!(c.clocks.iter().all(|k| k.start > start));
        assert_eq!(c.paced(), Duration::from_micros(33_333));
        let anchored = phase(&c);
        c.take_title_interval(Duration::from_micros(33_333), true);
        assert_eq!(phase(&c), anchored);
        c.clocks = [Clock { start, first: 12 }; 3];
        c.take_title_interval(Duration::from_micros(33_333), false);
        assert!(c.clocks.iter().all(|k| k.start > start));
    }

    #[test]
    fn the_rate_a_limit_leaves_the_title_counts_its_generated_pictures() {
        let mut c = pacer_at(Instant::now(), Duration::from_micros(33_333));
        let allowed = |c: &Pacer| [0, 1, 2].map(|generated| c.allows(generated).map(|rate| rate.round() as u32));
        assert_eq!(allowed(&c), [Some(30); 3]);
        c.select_rate(Some(60.0), false, true, true);
        assert_eq!(allowed(&c), [Some(60), Some(30), Some(20)]);
        c.select_rate(Some(40.0), false, true, false);
        assert_eq!(allowed(&c), [Some(40); 3]);
        c.select_rate(Some(1000.0), false, true, true);
        assert_eq!(allowed(&c), [None; 3]);
        c.screen = displayed::screen_limit(60, 1, false);
        assert_eq!(allowed(&c), [Some(60), Some(30), Some(20)]);
    }

    #[test]
    fn each_limit_of_the_menu_is_kept_whatever_the_title_asks_for() {
        for fps in [20_u32, 30, 40, 60, 75, 80, 90, 120, 144] {
            let asked = Duration::from_micros(1_000_000 / u64::from(fps.clamp(30, 60)));
            for displayed in [true, false] {
                let mut c = pacer_at(Instant::now(), asked);
                c.select_rate(Some(f64::from(fps)), false, true, displayed);
                let kept = c.allows(0).unwrap();
                assert!((kept - f64::from(fps)).abs() < 0.01, "{fps} counted as displayed {displayed}: {kept}");
            }
        }
    }

    fn tenths(c: &Pacer) -> (f64, bool) {
        ((1e10 / c.paced().as_nanos() as f64).round() / 10.0, c.held_under_the_refresh())
    }

    #[test]
    fn the_lower_of_the_player_s_limit_and_the_variable_refresh_one_is_kept() {
        let kept = |fps: f64, displayed: bool| {
            let mut c = Pacer { vrr: displayed::vrr_limit(144, 1), ..pacer_at(Instant::now(), Duration::from_micros(33_333)) };
            c.select_rate(Some(fps), false, true, displayed);
            [0, 1, 3].map(|generated| {
                c.series(generated);
                assert!((tenths(&c).0 - c.allows(generated).unwrap()).abs() < 0.1, "{fps}, {generated} generated");
                tenths(&c)
            })
        };
        let (own, refresh) = (|fps: f64| (fps, false), |fps: f64| (fps, true));
        let alone = [138.2, 69.1, 34.6].map(refresh);
        for (fps, rendered, displayed) in [
            (30.0, [30.0; 3].map(own), [30.0, 15.0, 7.5].map(own)),
            (60.0, [own(60.0), own(60.0), refresh(34.6)], [60.0, 30.0, 15.0].map(own)),
            (120.0, [own(120.0), refresh(69.1), refresh(34.6)], [120.0, 60.0, 30.0].map(own)),
            (144.0, alone, alone),
            (1000.0, alone, alone),
        ] {
            assert_eq!(kept(fps, false), rendered, "{fps} rendered");
            assert_eq!(kept(fps, true), displayed, "{fps} displayed");
        }
    }

    #[test]
    fn a_limit_changed_in_play_leaves_the_lower_one_in_force() {
        let mut c = pacer_at(Instant::now(), Duration::from_micros(33_333));
        let mut now = |vrr: bool, fps: f64, displayed: bool, generated: u32| {
            c.vrr = displayed::vrr_limit(144, 1).filter(|_| vrr);
            c.select_rate(Some(fps), false, true, displayed);
            c.reselect(displayed);
            c.series(generated);
            tenths(&c)
        };
        assert_eq!(now(false, 30.0, false, 1), (30.0, false));
        assert_eq!(now(true, 30.0, false, 1), (30.0, false), "the variable refresh limit turned on");
        assert_eq!(now(true, 60.0, false, 3), (34.6, true), "a higher limit");
        assert_eq!(now(true, 60.0, true, 3), (15.0, false), "the images shown counted instead");
        assert_eq!(now(true, 1000.0, true, 1), (69.1, true), "no limit of the player's");
        assert_eq!(now(true, 30.0, true, 1), (15.0, false));
        assert_eq!(now(false, 30.0, true, 1), (15.0, false), "the variable refresh limit turned off");
    }

    #[test]
    fn a_synced_screen_only_slows_the_title_that_generates_more_than_it_shows() {
        let mut c = pacer_at(Instant::now(), Duration::from_micros(16_667));
        let paced = |c: &Pacer| (1e10 / c.paced().as_nanos().max(1) as f64).round() / 10.0;
        c.screen = displayed::screen_limit(144, 1, false);
        c.select_rate(Some(1000.0), false, true, true);
        for (generated, rate) in [(1, 71.9), (2, 47.9), (3, 35.9)] {
            c.keep_under_the_screen(generated);
            assert_eq!((c.synced.is_some(), paced(&c)), (true, rate), "{generated}");
        }
        c.screen = displayed::screen_limit(144, 1, true);
        for (generated, rate) in [(1, 69.1), (2, 46.1), (3, 34.6)] {
            c.keep_under_the_screen(generated);
            assert_eq!(paced(&c), rate, "a screen that follows the game, {generated}");
        }
        c.screen = displayed::screen_limit(144, 1, false);
        c.keep_under_the_screen(0);
        assert_eq!((c.synced, c.paced()), (None, Duration::ZERO));
        c.select_rate(Some(60.0), false, true, false);
        c.keep_under_the_screen(1);
        assert_eq!(paced(&c), 60.0, "the title's own limit is lower");
        c.keep_under_the_screen(3);
        assert_eq!(paced(&c), 35.9);
        c.screen = None;
        c.keep_under_the_screen(3);
        assert_eq!(paced(&c), 60.0);
    }

    #[test]
    fn beside_the_image_in_the_middle_dynamic_comes_down_to_what_a_synced_screen_holds() {
        let mut c = pacer_at(Instant::now(), Duration::ZERO);
        let most = |c: &Pacer| c.cap_beside_the_middle().map(|cap| cap.most_generated(5));
        assert_eq!(most(&c), None, "no limit and no screen waited for");
        for (refresh, each, paced) in [(240, 3, 29.9), (144, 1, 35.9), (360, 5, 29.9)] {
            c.screen = displayed::screen_limit(refresh, 1, false);
            c.keep_under_the_screen(if refresh == 360 { 0 } else { 11 });
            assert_eq!((c.synced, most(&c)), (None, Some(each)), "{refresh} Hz, not held under the screen yet");
            c.keep_under_the_screen(2 * each + 1);
            assert_eq!((1e10 / c.paced().as_nanos().max(1) as f64).round() / 10.0, paced, "{refresh} Hz");
            assert_eq!(most(&c), Some(each), "{refresh} Hz, held");
        }
        c.select_rate(Some(120.0), false, true, true);
        assert_eq!(most(&c), Some(1), "a limit of the pictures shown under the screen's");
    }

    #[test]
    fn a_slow_screen_holds_the_title_at_half_its_refresh_only_with_the_image_in_the_middle() {
        use displayed::{LEAST_CALCULATED, LEAST_ON_A_SLOW_SCREEN};
        let mut c = pacer_at(Instant::now(), Duration::ZERO);
        c.screen = displayed::screen_limit(50, 1, false);
        let mut held = |generated: u32, least: u32| {
            c.keep_under_it(generated, least);
            c.synced.map(|step| (1e10 / step.as_nanos() as f64).round() / 10.0)
        };
        assert_eq!(held(1, LEAST_CALCULATED), None, "a generator alone");
        assert_eq!(held(1, LEAST_ON_A_SLOW_SCREEN), Some(24.9), "no picture queues in front of the screen");
        assert_eq!([0, 3].map(|generated| held(generated, LEAST_ON_A_SLOW_SCREEN)), [None; 2]);
    }

    #[test]
    fn a_synced_screen_never_takes_the_title_under_the_console_s_rate() {
        let mut c = pacer_at(Instant::now(), Duration::ZERO);
        let mut held = |refresh: u32, follows: bool| {
            c.screen = displayed::screen_limit(refresh, 1, follows);
            [1, 2, 3].map(|generated| {
                c.keep_under_the_screen(generated);
                c.synced.is_some()
            })
        };
        assert_eq!(held(60, false), [true, false, false]);
        assert_eq!(held(75, false), [true, false, false]);
        assert_eq!(held(120, false), [true; 3]);
        assert_eq!(held(120, true), [true; 3]);
        assert_eq!(held(144, true), [true; 3]);
    }

    #[test]
    fn an_uncapped_clock_hands_the_next_tick_at_once() {
        let p = plan(Duration::from_millis(5), Duration::ZERO, 0, 41, Duration::from_millis(16), false).unwrap();
        assert_eq!((p.tick, p.hr, p.planned), (42, S_OK, Duration::ZERO));
    }

    #[test]
    fn a_background_limit_only_lengthens_the_interval_out_of_focus() {
        let sixtieth = Duration::from_micros(16_667);
        let thirtieth_ns = 33_333_334;
        assert_eq!(background_interval(sixtieth, true, thirtieth_ns), sixtieth);
        assert_eq!(background_interval(sixtieth, false, 0), sixtieth);
        assert_eq!(background_interval(sixtieth, false, thirtieth_ns), Duration::from_nanos(thirtieth_ns));
        assert_eq!(background_interval(Duration::ZERO, false, thirtieth_ns), Duration::from_nanos(thirtieth_ns));
        assert_eq!(background_interval(Duration::from_millis(50), false, thirtieth_ns), Duration::from_millis(50));
    }

    #[test]
    fn pictures_nobody_sees_are_held_to_a_rate_and_to_no_other_once_seen() {
        let held = |interval, ns| background_interval(interval, false, ns);
        let unseen = unseen_ns(true, true);
        assert_eq!(unseen, 8_333_334, "120 pictures a second at most");
        assert_eq!(held(Duration::ZERO, unseen), Duration::from_nanos(unseen), "no limit asked for");
        assert_eq!(held(BASE_INTERVAL, unseen), BASE_INTERVAL, "a slower limit stays");
        for ns in [unseen_ns(false, true), unseen_ns(true, false), unseen_ns(false, false)] {
            assert_eq!(held(Duration::ZERO, ns), Duration::ZERO);
        }
    }

    #[test]
    fn a_vblank_hold_runs_the_clock_just_under_the_cap() {
        let cap = Duration::from_micros(33_333);
        assert_eq!(held_to_vblanks(cap), cap);
        VBLANK_HOLD_NS.store(33_300_000, Ordering::Release);
        assert_eq!(held_to_vblanks(cap), Duration::from_nanos(33_300_000));
        assert_eq!(held_to_vblanks(Duration::from_millis(10)), Duration::from_millis(10));
        VBLANK_HOLD_NS.store(0, Ordering::Release);
        assert_eq!(held_to_vblanks(cap), cap);
    }

    #[test]
    fn vblanks_shorten_only_the_flip_without_restarting_it_or_its_regulator() {
        let start = Instant::now();
        let cap = Duration::from_micros(33_333);
        let held = Duration::from_micros(33_300);
        let mut c = pacer_at(start, cap);
        c.cap = Some(cap);
        let owner = Arc::new(Mutex::new(flip_pace::Pacer::default()));
        c.flip = Some(owner.clone());
        let ns = held.as_nanos() as u64;
        assert_eq!(c.base(), cap);
        assert_eq!(c.flip_period(0, ns), held);
        assert_eq!(c.flip_period(90_000, 0), cap);
        assert_eq!(c.clocks[index_of(EVENT_FLIP)].start, start + held * 90_000);
        assert_eq!(c.clocks[index_of(EVENT_ORIGIN)].start, start);
        assert_eq!(c.flip_period(90_000, u64::MAX), cap);
        assert_eq!(c.base(), cap);
        assert!(Arc::ptr_eq(c.flip.as_ref().unwrap(), &owner));
    }

    #[test]
    fn without_the_regulator_the_flip_keeps_the_event_clock() {
        let ms = Duration::from_millis;
        let start = Instant::now();
        for rebase in [true, false] {
            let mut c = pacer_at(start, SIXTIETH);
            let mut original = Clock { start, first: 0 };
            let mut last = 0;
            for i in 1..=200u64 {
                let now = start + ms(i * 27 + (i % 2) * 9);
                let limit = ms([0, 5, 17, 100][i as usize % 4]);
                let base = Pacing { rebase, catch_up: i % 3 == 0, adaptive: false };
                let p = flip(&mut c, now, last, limit, base, false);
                let expected = original.plan_with_rebase(now, SIXTIETH, last, limit, base).unwrap();
                assert_eq!(p, expected);
                let k = c.clocks[index_of(EVENT_FLIP)];
                assert_eq!((k.start, k.first), (original.start, original.first));
                assert!(c.flip.is_none());
                if p.hr == S_OK {
                    last = p.tick;
                }
            }
        }
    }

    #[test]
    fn only_successful_blocking_flips_sample_the_regulator() {
        let ms = Duration::from_millis;
        let mut c = pacer_at(Instant::now(), ms(10));
        for (elapsed, last, limit, catch_up) in [(19, 0, 0, true), (19, 0, 1, false), (1, 2, 10, false)] {
            let p = plan(ms(elapsed), ms(10), 0, last, ms(limit), catch_up).unwrap();
            assert!(c.flip_pacer(&p, true, false).is_none());
            assert!(c.flip.is_none());
        }
        for t in [1, 19] {
            let p = plan(ms(t), ms(10), 0, 0, ms(10), false).unwrap();
            assert!(c.flip_pacer(&p, true, false).is_some());
            assert!(c.flip_pacer(&p, true, true).is_none());
            assert!(c.flip.is_none());
            assert!(c.flip_pacer(&p, false, false).is_none());
        }
    }

    #[test]
    fn turning_the_regulator_off_and_on_starts_it_unheld() {
        let mut now = Instant::now();
        let mut c = pacer_at(now, SIXTIETH);
        let mut last = 0;
        let mut frames = |c: &mut Pacer, pacing, count| {
            let mut wait = Duration::ZERO;
            for _ in 0..count {
                now += Duration::from_millis(31);
                let p = flip(c, now, last, Duration::from_millis(50), pacing, false);
                last = p.tick;
                wait = p.planned;
                now += wait;
            }
            wait
        };
        assert_eq!(frames(&mut c, ADAPTIVE, 20), Duration::ZERO);
        assert_eq!(frames(&mut c, ADAPTIVE, 20), Duration::from_micros(930));
        let old = c.flip.clone().unwrap();
        let mut old_sample = old.lock().unwrap();
        assert_eq!(frames(&mut c, ADAPTIVE, 1), Duration::ZERO);
        assert_eq!(frames(&mut c, PACED, 1), Duration::ZERO);
        assert!(c.flip.is_none());
        assert_eq!(frames(&mut c, ADAPTIVE, 20), Duration::ZERO);
        assert!(!Arc::ptr_eq(&old, c.flip.as_ref().unwrap()));
        old_sample.released(c.clocks[index_of(EVENT_FLIP)].start);
        assert_eq!(frames(&mut c, ADAPTIVE, 20), Duration::from_micros(930));
    }

    #[test]
    fn frame_generation_suspends_only_the_regulator_and_it_learns_again() {
        let mut now = Instant::now();
        let mut c = pacer_at(now, SIXTIETH);
        let mut last = 0;
        let ms = Duration::from_millis;
        let mut step = |c: &mut Pacer, gap, generating| {
            now += ms(gap);
            let p = flip(c, now, last, ms(60), ADAPTIVE, generating);
            last = p.tick;
            now += p.planned;
            p
        };
        for _ in 0..40 {
            step(&mut c, 31, false);
        }
        assert!(!step(&mut c, 31, false).extra.is_zero());
        let old = c.flip.clone().unwrap();
        assert_eq!(step(&mut c, 31, true).planned, Duration::ZERO);
        assert!(c.flip.is_none());
        let native = step(&mut c, 2, true);
        assert!(native.planned > Duration::ZERO && native.extra.is_zero());
        for _ in 0..30 {
            assert!(step(&mut c, 20, false).extra.is_zero());
        }
        assert!(!Arc::ptr_eq(&old, c.flip.as_ref().unwrap()));
        for _ in 0..5 {
            step(&mut c, 20, false);
        }
        assert_eq!(step(&mut c, 20, false).extra, Duration::from_micros(600));
    }

    #[test]
    fn the_image_in_the_middle_counts_in_a_limit_while_it_is_shown() {
        use crate::presentation::middle_image;
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "the_image_in_the_middle_counts_in_a_limit_while_it_is_shown", false);
        }
        let now = || {
            lock_pacer().refresh_generation();
            (pictures_now(), displayed::adding(), paced_interval())
        };
        let (one, two) = (Duration::from_nanos(16_666_667), Duration::from_nanos(33_333_334));
        set_rate(Some(60.0), false);
        assert_eq!(now(), (1, false, one));
        middle_image::may_follow(true);
        assert_eq!(now(), (1, false, one), "none is drawn yet");
        middle_image::drawn(11.0);
        assert_eq!(now(), (2, true, two));
        assert_eq!([0, 1].map(title_rate_allowed).map(|rate| rate.map(f64::round)), [Some(60.0), Some(30.0)]);
        middle_image::may_follow(false);
        assert_eq!(now(), (1, false, one));
        middle_image::may_follow(true);
        set_cap_frames(false);
        set_rate(Some(120.0), false);
        assert_eq!(now().2, held_by_us(120.0).unwrap(), "the player's limit is on the game's own images");
        middle_image::may_follow(false);
        set_rate(Some(1000.0), false);
        let waits_for_a_screen = || screen_waited_for(Some((60, 1)), false, None);
        waits_for_a_screen();
        assert_eq!((now(), under_the_screen()), ((1, false, Duration::ZERO), false), "the screen alone holds the game");
        middle_image::may_follow(true);
        waits_for_a_screen();
        let two_refreshes_and_a_hair = Duration::from_nanos(33_400_134);
        assert_eq!((now(), under_the_screen()), ((2, true, two_refreshes_and_a_hair), true));
    }

    #[test]
    fn a_synced_screen_lets_the_title_alone_show_every_refresh_while_the_image_in_the_middle_is_shown() {
        use crate::presentation::middle_image;
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            let name = "a_synced_screen_lets_the_title_alone_show_every_refresh_while_the_image_in_the_middle_is_shown";
            return in_a_process_of_its_own(module_path!(), name, false);
        }
        set_rate(Some(1000.0), false);
        middle_image::may_follow(true);
        middle_image::drawn(11.0);
        screen_waited_for(Some((60, 1)), false, None);
        assert_eq!([0, 1].map(title_rate_allowed).map(|rate| rate.map(f64::round)), [Some(60.0), Some(30.0)]);
    }

    #[test]
    fn both_images_of_a_step_count_under_the_limit_nobody_sees_the_images_of() {
        use crate::presentation::middle_image;
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            let name = "both_images_of_a_step_count_under_the_limit_nobody_sees_the_images_of";
            return in_a_process_of_its_own(module_path!(), name, false);
        }
        set_rate(Some(60.0), false);
        middle_image::may_follow(true);
        middle_image::drawn(11.0);
        lock_pacer().refresh_generation();
        set_focused(false);
        for (fps, slowed) in [(30, true), (45, true), (60, false), (90, false)] {
            set_background_cap(Some(fps));
            assert_eq!(slowed_unseen(), slowed, "{fps}: a step of {:?}", lock_pacer().paced());
        }
    }

    #[test]
    fn a_limit_nobody_sees_the_images_of_keeps_the_image_in_the_middle_out() {
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "a_limit_nobody_sees_the_images_of_keeps_the_image_in_the_middle_out", false);
        }
        assert!(!slowed_unseen());
        set_rate(Some(1000.0), false);
        set_background_cap(Some(30));
        assert!(!slowed_unseen(), "the window is in front");
        set_focused(false);
        assert!(slowed_unseen());
        set_background_cap(None);
        behind_launch_window(true);
        assert!(slowed_unseen());
    }

    #[test]
    fn only_an_effective_interval_change_discards_the_regulator() {
        let start = Instant::now();
        let mut c = pacer_at(start, SIXTIETH);
        let mut now = start;
        let mut tick = 0;
        for _ in 0..40 {
            now += Duration::from_millis(31);
            let p = flip(&mut c, now, tick, SIXTIETH, ADAPTIVE, false);
            tick = p.tick;
            now += p.planned;
        }
        let old = c.flip.clone().unwrap();
        assert!(c.publish_holding(&old, false));
        c.take_title_interval(SIXTIETH, true);
        assert!(Arc::ptr_eq(&old, c.flip.as_ref().unwrap()));
        c.take_title_interval(Duration::from_micros(33_333), true);
        assert!(c.flip.is_none());
        assert!(!c.publish_holding(&old, true));
    }

    #[test]
    fn a_held_flip_is_not_a_frame_limit_for_reflex() {
        let ms = Duration::from_millis;
        let mut missed = plan(ms(29), ms(10), 0, 0, ms(12), false).unwrap();
        assert_eq!((missed.hr, missed.planned), (S_OK, Duration::ZERO));
        missed.hold(ms(4), ms(12));
        assert_eq!(missed.planned, ms(4));
        assert_eq!(missed.wait_parts_us(ms(5), ms(1)), (0, 5_000));
        let mut early = plan(ms(7), ms(10), 0, 0, ms(12), false).unwrap();
        assert_eq!(early.wait_parts_us(ms(4), ms(1)), (4_000, 0));
        early.hold(ms(8), ms(12));
        assert_eq!(early.wait_parts_us(ms(8), ms(1)), (2_000, 6_000));
    }
}
