// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::sync::{LazyLock, Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::device::object::{HRESULT, S_FALSE, S_OK, This};

mod deadline;
mod displayed;
pub use displayed::enabled as displayed_cap_enabled;
pub use displayed::{
    choice_offered as cap_frames_offered, forced as cap_frames_forced, pictures_now,
    set_setting as set_cap_frames, setting as cap_frames_setting,
};
pub(crate) use displayed::displayed_cap;

const WAIT_EXPIRED: HRESULT = S_FALSE;
const EVENT_ORIGIN: u32 = 0;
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
    asked: Option<displayed::Asked>,
    live: Option<live::Live>,
    vrr: Option<u32>,
}

impl Pacer {
    fn paced(&self) -> Duration {
        test_interval().or(self.cap).unwrap_or(self.guest_interval)
    }

    fn interval(&self) -> Duration {
        in_background(held_to_vblanks(self.paced()))
    }

    fn rebase_ticks(&mut self) {
        let first = LAST_TICK.iter().map(|t| t.load(Ordering::Relaxed)).max().unwrap_or(0);
        self.clocks = [Clock { start: Instant::now(), first }; 3];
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
            "frame interval: a blocking wait that missed its tick starts that event's clock again from now, so the next              one is a whole interval away (COROQ_FLIP_REBASE, =0 keeps the fixed grid)"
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
        asked: None,
        live: None,
        vrr: None,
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

fn held_to_vblanks(interval: Duration) -> Duration {
    match VBLANK_HOLD_NS.load(Ordering::Acquire) {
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
    let mut c = lock_pacer();
    if VBLANK_HOLD_NS.swap(ns, Ordering::AcqRel) != ns {
        c.rebase_ticks();
        tracing::info!(hold_ns = ns, "frame interval: held just under the display's vblanks");
    }
}

static BACKGROUND_NS: AtomicU64 = AtomicU64::new(0);
static FOCUSED: AtomicBool = AtomicBool::new(true);

fn in_background(interval: Duration) -> Duration {
    background_interval(interval, FOCUSED.load(Ordering::Acquire), BACKGROUND_NS.load(Ordering::Acquire))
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

pub(crate) fn paced_interval() -> Duration {
    lock_pacer().paced()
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

fn clock_cap(rate: Option<f64>, forced: bool, hold: bool) -> Option<Duration> {
    match rate {
        Some(20.0) => Some(Duration::from_millis(50)),
        Some(40.0) if hold => Some(Duration::from_millis(25)),
        Some(120.0) => Some(Duration::from_nanos(1_000_000_000 / 120)),
        Some(1000.0) if !forced => Some(Duration::ZERO),
        _ => None,
    }
}

pub fn set_cap(cap: Option<Duration>) {
    let mut c = lock_pacer();
    c.displayed = None;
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
}

fn plan(elapsed: Duration, interval: Duration, first: u64, last: u64, limit: Duration, catch_up: bool) -> Option<Plan> {
    let after = last.checked_add(1)?;
    if interval.is_zero() {
        return Some(Plan { tick: after, poll: false, hr: S_OK, target: elapsed, planned: Duration::ZERO });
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
    Some(Plan { tick, poll, hr, target: elapsed.checked_add(planned)?, planned })
}

fn issues_token(kind: u32, hr: HRESULT, flags: u32) -> bool {
    kind == EVENT_ORIGIN && (hr == S_OK || flags & WAIT_FLAG_TOKEN_ON_TIMEOUT != 0)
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
    let pacing = Pacing { rebase: flip_rebase(), catch_up: catch_up() };
    let (start, previous, planned) = {
        let mut c = lock_pacer();
        c.refresh_generation();
        let interval = c.interval();
        INTERVAL_US.store(interval.as_micros().min(u128::from(u32::MAX)) as u32, Ordering::Relaxed);
        let previous = LAST_TICK[index].load(Ordering::Relaxed);
        let clock = &mut c.clocks[index];
        let start = clock.start;
        (start, previous, clock.plan_with_rebase(Instant::now(), interval, previous, limit, pacing))
    };
    let Plan { tick, poll, mut hr, target, planned } = planned.unwrap_or(Plan {
        tick: previous,
        poll: true,
        hr: WAIT_EXPIRED,
        target: Duration::ZERO,
        planned: Duration::ZERO,
    });
    let _timed = crate::diag::frame_waits::time_guest_call(if poll {
        crate::diag::frame_waits::GuestCall::EventPoll
    } else {
        crate::diag::frame_waits::GuestCall::EventWait
    });
    let (blocked, _late) = if planned.is_zero() {
        (Duration::ZERO, Duration::ZERO)
    } else if let Some(deadline) = start.checked_add(target) {
        if kind != EVENT_ORIGIN && !poll {
            crate::presentation::reflex::submit_end_before_pace();
        }
        deadline::wait_until(deadline)
    } else {
        hr = WAIT_EXPIRED;
        (Duration::ZERO, Duration::ZERO)
    };
    if hr == S_OK {
        LAST_TICK[index].fetch_max(tick, Ordering::Relaxed);
    }
    let wait_us = blocked.as_micros() as u64;
    crate::diag::frame_waits::slept(wait_us);
    crate::presentation::reflex::note_paced(wait_us);
    #[cfg(feature = "diagnostics")]
    {
        use crate::diag::copy_counts::{C, add};
        add(C::PaceWaits, 1);
        add(C::PaceUs, wait_us);
    }
    if issues_token(kind, hr, flags) {
        let frame = FRAMES_BEGUN.fetch_add(1, Ordering::Relaxed) + 1;
        super::draw::record_census::boundary(frame - 1);
        coroq_telemetry::frame_mark_named!("title frame (origin event)");
        crate::host::tick();
        crate::textures::resource::reap_evicted_held();
        crate::diag::stall::start();
        crate::presentation::reflex::submit_begin();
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
        blocked_us = wait_us,
        late_us = _late.as_micros() as u64,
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

    const PACED: Pacing = Pacing { rebase: true, catch_up: false };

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
        let mut c = Pacer {
            clocks: [Clock { start, first: 12 }; 3],
            guest_interval: Duration::from_millis(25),
            cap: None,
            displayed: None,
            asked: None,
            live: None,
            vrr: None,
        };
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
    fn a_vblank_hold_runs_the_clock_just_under_the_cap() {
        let cap = Duration::from_micros(33_333);
        assert_eq!(held_to_vblanks(cap), cap);
        VBLANK_HOLD_NS.store(33_300_000, Ordering::Release);
        assert_eq!(held_to_vblanks(cap), Duration::from_nanos(33_300_000));
        assert_eq!(held_to_vblanks(Duration::from_millis(10)), Duration::from_millis(10));
        VBLANK_HOLD_NS.store(0, Ordering::Release);
        assert_eq!(held_to_vblanks(cap), cap);
    }
}
