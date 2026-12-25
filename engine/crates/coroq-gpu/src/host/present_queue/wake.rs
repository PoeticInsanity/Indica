// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SetEvent, SetWaitableTimer, TIMER_ALL_ACCESS,
    WaitForMultipleObjects,
};
use windows::core::PCWSTR;

use super::*;
use crate::diag::turns::Turns;
use crate::host::card_held::beside::Beside;
use crate::host::vendor_profile::{self, Lever};
use crate::presentation::framegen::dlssfg;

const AFTER: Duration = Duration::from_millis(5);
const LONG: Duration = Duration::from_millis(10);
const AGAIN: Duration = Duration::from_millis(200);
const NO_LONGER: Duration = Duration::from_secs(1);
const REST: Duration = Duration::from_secs(60);

fn rest() -> Option<Duration> {
    static REST_FOR: OnceLock<Option<Duration>> = OnceLock::new();
    *REST_FOR.get_or_init(|| rest_by(std::env::var("COROQ_PRESENT_QUEUE_WAKE_REST_S").ok().as_deref()))
}

fn rest_by(value: Option<&str>) -> Option<Duration> {
    let seconds = value.and_then(|v| v.trim().parse().ok()).unwrap_or(REST.as_secs());
    (seconds > 0).then(|| Duration::from_secs(seconds))
}

fn none_given(rest: Option<Duration>) -> String {
    rest.map_or_else(
        || "until the game is started again".to_owned(),
        |rest| format!("for {} s (COROQ_PRESENT_QUEUE_WAKE_REST_S)", rest.as_secs()),
    )
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let lever = Lever::PresentQueueWake;
        let value = std::env::var(lever.switch()).ok();
        let on = vendor_profile::state(lever, value.as_deref(), vendor_profile::vendor()) == Some(true);
        if on {
            tracing::info!(
                target: "coroq_gpu::host",
                "present queue: when a picture of frame generation has not left {:.1} ms after it was sent, and one refresh more where \
                 it waits for the screen, two other queues of the same priority are given one small work, which wakes the card's \
                 scheduler, and one more every {} ms while it stays; once a picture stayed {} ms, none is given {} ({}, 0 off)",
                millis(AFTER),
                AGAIN.as_millis(),
                NO_LONGER.as_millis(),
                none_given(rest()),
                lever.switch()
            );
        }
        on
    })
}

fn wakes() -> bool {
    static TURNS: Turns = Turns::of("COROQ_PRESENT_QUEUE_WAKE");
    TURNS.on()
}

type Works = fn(&ID3D12Device) -> windows::core::Result<Beside>;

pub(super) struct Wake {
    fence: ID3D12Fence,
    sent: AtomicU64,
    after: Duration,
    refresh_ns: AtomicU64,
    told: HANDLE,
    leaves: HANDLE,
    given_up: AtomicBool,
    given_up_at_us: AtomicU64,
    over: AtomicBool,
}

unsafe impl Send for Wake {}
unsafe impl Sync for Wake {}

struct Side {
    pictures: AtomicU64,
    late: AtomicU64,
    late_ns: AtomicU64,
    longest_ns: AtomicU64,
    long: AtomicU64,
    woken: AtomicU64,
    again: AtomicU64,
}

impl Side {
    const fn new() -> Side {
        const NONE: AtomicU64 = AtomicU64::new(0);
        Side { pictures: NONE, late: NONE, late_ns: NONE, longest_ns: NONE, long: NONE, woken: NONE, again: NONE }
    }

    fn all(&self) -> [&AtomicU64; 7] {
        [&self.pictures, &self.late, &self.late_ns, &self.longest_ns, &self.long, &self.woken, &self.again]
    }

    fn note(&self, pictures: u64, stood: Duration, after: Duration) {
        self.pictures.fetch_add(pictures, Relaxed);
        if stood >= after {
            let ns = stood.as_nanos() as u64;
            self.late.fetch_add(1, Relaxed);
            self.late_ns.fetch_add(ns, Relaxed);
            self.longest_ns.fetch_max(ns, Relaxed);
            self.long.fetch_add(u64::from(stood >= LONG), Relaxed);
        }
    }
}

static SIDES: [Side; 2] = [Side::new(), Side::new()];
static LATE_FROM_NS: AtomicU64 = AtomicU64::new(AFTER.as_nanos() as u64);

impl Wake {
    fn start(queue: &PresentQueue, after: Duration, works: Works) -> windows::core::Result<Arc<Wake>> {
        let mut device = None::<ID3D12Device>;
        let (told, leaves) = unsafe {
            queue.queue.GetDevice(&mut device)?;
            (CreateEventW(None, false, false, None)?, CreateEventW(None, false, false, None)?)
        };
        let device = device.ok_or_else(windows::core::Error::empty)?;
        let fence = queue.fence.clone();
        let [given_up, over] = [const { AtomicBool::new(false) }; 2];
        let [sent, refresh_ns, given_up_at_us] = [const { AtomicU64::new(0) }; 3];
        let wake = Arc::new(Wake { fence, sent, after, refresh_ns, told, leaves, given_up, given_up_at_us, over });
        let watching = Arc::clone(&wake);
        std::thread::Builder::new().name("coroq-present-wake".into()).spawn(move || {
            if let Err(e) = works(&device).and_then(|mut works| watching.watch(&mut works)) {
                not_woken(&e);
            }
            watching.over.store(true, Relaxed);
        })?;
        Ok(wake)
    }

    fn tell(&self, picture: u64, refresh: Duration) -> windows::core::Result<()> {
        if self.over.load(Relaxed) {
            return Ok(());
        }
        self.refresh_ns.store(refresh.as_nanos() as u64, Relaxed);
        self.sent.fetch_max(picture, Relaxed);
        unsafe { SetEvent(self.told) }
    }

    fn after(&self) -> Duration {
        self.after + Duration::from_nanos(self.refresh_ns.load(Relaxed))
    }

    fn gives(&self, rest: Option<Duration>) -> bool {
        if !self.given_up.load(Relaxed) {
            return true;
        }
        let since = Duration::from_micros(now_us().saturating_sub(self.given_up_at_us.load(Relaxed)));
        let again = rest.is_some_and(|rest| since >= rest);
        if again {
            self.given_up.store(false, Relaxed);
        }
        again
    }

    fn left(&self, picture: u64) -> bool {
        unsafe { self.fence.GetCompletedValue() >= picture }
    }

    fn watch(&self, works: &mut Beside) -> windows::core::Result<()> {
        first::highest();
        let timer = Timer::new();
        let mut seen = None;
        loop {
            unsafe { WaitForSingleObject(self.told, INFINITE) };
            if self.left(u64::MAX) {
                return Ok(());
            }
            let picture = self.sent.load(Relaxed);
            let pictures = seen.map_or(1, |seen| picture - seen);
            if pictures > 0 {
                let wakes = wakes() && self.gives(rest());
                let after = self.after();
                let stood = self.follow(picture, wakes, &timer, works)?;
                LATE_FROM_NS.store(after.as_nanos() as u64, Relaxed);
                SIDES[usize::from(wakes)].note(pictures, stood, after);
                seen = Some(picture);
            }
        }
    }

    fn follow(&self, picture: u64, mut wakes: bool, timer: &Timer, works: &mut Beside) -> windows::core::Result<Duration> {
        let started = Instant::now();
        if self.left(picture) {
            return Ok(Duration::ZERO);
        }
        unsafe { self.fence.SetEventOnCompletion(picture, self.leaves)? };
        let (mut look, mut given, mut last) = (self.after(), 0, Duration::ZERO);
        loop {
            let stood = started.elapsed();
            if self.left(picture) {
                if given > 1 {
                    tracing::info!(target: "coroq_gpu::host", "{}", left_at_last(stood, given, stood - last));
                }
                return Ok(stood);
            }
            if stood < look {
                timer.wait(self.leaves, look - stood);
                continue;
            }
            look = stood + AGAIN;
            if !wakes {
                continue;
            }
            works.pass(now_us());
            if given > 0 && stood >= NO_LONGER {
                wakes = false;
                self.given_up_at_us.store(now_us(), Relaxed);
                self.given_up.store(true, Relaxed);
                tracing::warn!(target: "coroq_gpu::host", "{}", no_more(stood, given, !works.any()));
            } else if works.send(now_us()) {
                (given, last) = (given + 1, stood);
                let side = &SIDES[1];
                if given == 1 { &side.woken } else { &side.again }.fetch_add(1, Relaxed);
            }
        }
    }
}

pub(super) struct Timer(Option<HANDLE>);

impl Timer {
    pub(super) fn new() -> Timer {
        let timer = unsafe {
            CreateWaitableTimerExW(None, PCWSTR::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)
        };
        Timer(timer.ok())
    }

    pub(super) fn wait(&self, event: HANDLE, most: Duration) {
        let ticks = -((most.as_nanos() / 100).max(1) as i64);
        match self.0 {
            Some(timer) if unsafe { SetWaitableTimer(timer, &ticks, 0, None, None, false) }.is_ok() => {
                unsafe { WaitForMultipleObjects(&[event, timer], false, INFINITE) };
            }
            _ => {
                unsafe { WaitForSingleObject(event, most.as_millis().max(1) as u32) };
            }
        }
    }
}

fn left_at_last(stood: Duration, given: u64, since: Duration) -> String {
    format!(
        "present queue: a picture left {:.1} ms after it was sent, {:.1} ms after the last of {given} small works given beside \
         (COROQ_PRESENT_QUEUE_WAKE)",
        millis(stood),
        millis(since)
    )
}

fn no_more(stood: Duration, given: u64, done: bool) -> String {
    format!(
        "present queue: a picture has not left {:.1} ms after it was sent; small works given beside meanwhile: {given}, the last \
         {}; no more are given {} (COROQ_PRESENT_QUEUE_WAKE)",
        millis(stood),
        if done { "done" } else { "not done either" },
        none_given(rest())
    )
}

fn not_woken(e: &windows::core::Error) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::warn!(target: "coroq_gpu::host", error = %e, "present queue: a picture that does not leave is not looked after (COROQ_PRESENT_QUEUE_WAKE; said once)");
    }
}

impl PresentQueue {
    pub(super) fn sees_it_leave(&self, picture: u64) {
        if dlssfg::generated_each() == 0 || !on() {
            return;
        }
        let Some(refresh) = crate::host::refresh_waited_for() else { return };
        let told = match self.wake.get_or_init(|| Wake::start(self, AFTER, Beside::new)) {
            Ok(wake) => wake.tell(picture, refresh),
            Err(e) => Err(e.clone()),
        };
        if let Err(e) = told {
            not_woken(&e);
        }
    }
}

fn millis(time: Duration) -> f64 {
    time.as_secs_f64() * 1e3
}

pub(super) fn line() {
    for (side, given) in SIDES.iter().zip([false, true]) {
        let [pictures, late, late_ns, longest_ns, long, woken, again] = side.all().map(|n| n.swap(0, Relaxed));
        if pictures == 0 {
            continue;
        }
        tracing::info!(
            target: "coroq_gpu::host",
            "present queue, {} (COROQ_PRESENT_QUEUE_WAKE): {pictures} pictures sent while frames are generated, {late} still there \
             after {:.1} ms; those left after {:.1} ms on average, {:.1} at most, {long} of them after {} ms or more; {woken} given a \
             small work beside, and {again} more works to those that stayed {} ms longer",
            if given { "woken" } else { "left to itself" },
            millis(Duration::from_nanos(LATE_FROM_NS.load(Relaxed))),
            millis(Duration::from_nanos(late_ns)) / late.max(1) as f64,
            millis(Duration::from_nanos(longest_ns)),
            LONG.as_millis(),
            AGAIN.as_millis()
        );
    }
}

#[cfg(test)]
mod tests;
