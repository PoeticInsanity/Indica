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

const AFTER: Duration = Duration::from_micros(2_500);
const LONG: Duration = Duration::from_millis(10);
const LOOK_AGAIN: Duration = Duration::from_millis(200);

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let lever = Lever::PresentQueueWake;
        let value = std::env::var(lever.switch()).ok();
        let on = vendor_profile::state(lever, value.as_deref(), vendor_profile::vendor()) == Some(true);
        if on {
            tracing::info!(
                target: "coroq_gpu::host",
                "present queue: when a picture of frame generation has not left {:.1} ms after it was sent, two other queues of the \
                 same priority are given one small work, which wakes the card's scheduler ({}, 0 off)",
                millis(AFTER.as_nanos() as u64),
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
    told: HANDLE,
    leaves: HANDLE,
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
}

impl Side {
    const fn new() -> Side {
        const NONE: AtomicU64 = AtomicU64::new(0);
        Side { pictures: NONE, late: NONE, late_ns: NONE, longest_ns: NONE, long: NONE, woken: NONE }
    }

    fn all(&self) -> [&AtomicU64; 6] {
        [&self.pictures, &self.late, &self.late_ns, &self.longest_ns, &self.long, &self.woken]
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

impl Wake {
    fn start(queue: &PresentQueue, after: Duration, works: Works) -> windows::core::Result<Arc<Wake>> {
        let mut device = None::<ID3D12Device>;
        let (told, leaves) = unsafe {
            queue.queue.GetDevice(&mut device)?;
            (CreateEventW(None, false, false, None)?, CreateEventW(None, false, false, None)?)
        };
        let device = device.ok_or_else(windows::core::Error::empty)?;
        let fence = queue.fence.clone();
        let wake = Arc::new(Wake { fence, sent: AtomicU64::new(0), after, told, leaves, over: AtomicBool::new(false) });
        let watching = Arc::clone(&wake);
        std::thread::Builder::new().name("coroq-present-wake".into()).spawn(move || {
            if let Err(e) = works(&device).and_then(|mut works| watching.watch(&mut works)) {
                not_woken(&e);
            }
            watching.over.store(true, Relaxed);
        })?;
        Ok(wake)
    }

    fn tell(&self, picture: u64) -> windows::core::Result<()> {
        if self.over.load(Relaxed) {
            return Ok(());
        }
        self.sent.fetch_max(picture, Relaxed);
        unsafe { SetEvent(self.told) }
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
                let wakes = wakes();
                let stood = self.follow(picture, wakes, &timer, works)?;
                SIDES[usize::from(wakes)].note(pictures, stood, self.after);
                seen = Some(picture);
            }
        }
    }

    fn follow(&self, picture: u64, wakes: bool, timer: &Timer, works: &mut Beside) -> windows::core::Result<Duration> {
        let started = Instant::now();
        if self.left(picture) {
            return Ok(Duration::ZERO);
        }
        unsafe { self.fence.SetEventOnCompletion(picture, self.leaves)? };
        let mut looked = false;
        loop {
            let stood = started.elapsed();
            if self.left(picture) {
                return Ok(stood);
            }
            if stood < self.after {
                timer.wait(self.leaves, self.after - stood);
                continue;
            }
            if !looked && wakes {
                works.pass(now_us());
                SIDES[1].woken.fetch_add(u64::from(works.send(now_us())), Relaxed);
            }
            looked = true;
            timer.wait(self.leaves, LOOK_AGAIN);
        }
    }
}

struct Timer(Option<HANDLE>);

impl Timer {
    fn new() -> Timer {
        let timer = unsafe {
            CreateWaitableTimerExW(None, PCWSTR::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)
        };
        Timer(timer.ok())
    }

    fn wait(&self, event: HANDLE, most: Duration) {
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

fn not_woken(e: &windows::core::Error) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::warn!(target: "coroq_gpu::host", error = %e, "present queue: a picture that does not leave is not looked after (COROQ_PRESENT_QUEUE_WAKE; said once)");
    }
}

impl PresentQueue {
    pub(super) fn sees_it_leave(&self, picture: u64) {
        if dlssfg::generated_each() == 0 || !on() || crate::host::vsynced() {
            return;
        }
        let told = match self.wake.get_or_init(|| Wake::start(self, AFTER, Beside::new)) {
            Ok(wake) => wake.tell(picture),
            Err(e) => Err(e.clone()),
        };
        if let Err(e) = told {
            not_woken(&e);
        }
    }
}

fn millis(ns: u64) -> f64 {
    ns as f64 / 1e6
}

pub(super) fn line() {
    for (side, given) in SIDES.iter().zip([false, true]) {
        let [pictures, late, late_ns, longest_ns, long, woken] = side.all().map(|n| n.swap(0, Relaxed));
        if pictures == 0 {
            continue;
        }
        tracing::info!(
            target: "coroq_gpu::host",
            "present queue, {} (COROQ_PRESENT_QUEUE_WAKE): {pictures} pictures sent while frames are generated, {late} still there \
             after {:.1} ms; those left after {:.1} ms on average, {:.1} at most, {long} of them after {} ms or more; {woken} given a \
             small work beside",
            if given { "woken" } else { "left to itself" },
            millis(AFTER.as_nanos() as u64),
            millis(late_ns) / late.max(1) as f64,
            millis(longest_ns),
            LONG.as_millis()
        );
    }
}

#[cfg(test)]
mod tests;
