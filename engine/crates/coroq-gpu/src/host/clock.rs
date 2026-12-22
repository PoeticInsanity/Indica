// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

pub(crate) fn now_ms() -> u64 {
    static EPOCH: OnceLock<std::time::Instant> = OnceLock::new();
    EPOCH.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

static TICK_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn tick() {
    TICK_MS.fetch_max(now_ms(), Ordering::Relaxed);
}

pub(crate) fn moment() -> u64 {
    let ms = match TICK_MS.load(Ordering::Relaxed) {
        0 => now_ms(),
        ms => ms,
    };
    (crate::submission::frame::current() << 32) | ((ms / 100) & 0xffff_ffff)
}

pub(crate) fn note_used(used: &std::sync::atomic::AtomicU64) {
    let now = moment();
    if used.load(Ordering::Relaxed) != now {
        used.store(now, Ordering::Relaxed);
    }
}

pub(crate) fn long_ago(moment: u64, ms: u64, frames: u64) -> bool {
    let now = self::moment();
    let tenths = (now & 0xffff_ffff).saturating_sub(moment & 0xffff_ffff);
    (now >> 32).saturating_sub(moment >> 32) >= frames && tenths * 100 >= ms
}

pub(crate) fn now_us() -> u64 {
    static EPOCH: OnceLock<std::time::Instant> = OnceLock::new();
    EPOCH.get_or_init(std::time::Instant::now).elapsed().as_micros() as u64
}

static GPU_CLOCK_US: [std::sync::atomic::AtomicU64; 6] = [const { std::sync::atomic::AtomicU64::new(0) }; 6];

static SUBMITTER_WORK: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

pub(super) fn working(on: bool) -> bool {
    let now = now_us() + 1;
    let since = SUBMITTER_WORK[1].swap(if on { now } else { 0 }, Ordering::Relaxed);
    if since != 0 {
        SUBMITTER_WORK[0].fetch_add(now.saturating_sub(since), Ordering::Relaxed);
    }
    since != 0
}

fn worked() -> u64 {
    let since = SUBMITTER_WORK[1].load(Ordering::Relaxed);
    let now = if since != 0 { (now_us() + 1).saturating_sub(since) } else { 0 };
    SUBMITTER_WORK[0].load(Ordering::Relaxed) + now
}

pub(super) fn stood(since: std::time::Instant) {
    GPU_CLOCK_US[2].fetch_add(since.elapsed().as_micros() as u64, Ordering::Relaxed);
}

pub(super) struct GpuClock {
    host: [ID3D12Fence; 2],
    pub(super) state: Mutex<GpuClockState>,
    sent: [std::sync::Condvar; 2],
    pub(super) waits: [std::sync::Condvar; 2],
}

#[derive(Clone, PartialEq)]
pub(super) enum ClockMark {
    Host(u64),
    Private(ID3D12Fence, u64),
}

impl ClockMark {
    fn resolve<'a>(&'a self, host: &'a ID3D12Fence) -> (&'a ID3D12Fence, u64) {
        match self {
            Self::Host(value) => (host, *value),
            Self::Private(fence, value) => (fence, *value),
        }
    }
}

pub(super) struct GpuClockState {
    pub(super) sent: [ClockMark; 2],
    idle: [Option<std::time::Instant>; 2],
    none: Option<(std::time::Instant, u64)>,
    pub(super) waits: [std::collections::VecDeque<(ClockMark, u64)>; 2],
    held: [Option<std::time::Instant>; 2],
    both: Option<std::time::Instant>,
}

impl GpuClockState {
    fn new() -> Self {
        Self {
            sent: [const { ClockMark::Host(0) }; 2],
            idle: [Some(std::time::Instant::now()); 2],
            none: None,
            waits: Default::default(),
            held: [None; 2],
            both: None,
        }
    }

    fn sent_at(&mut self, queue: usize, mark: ClockMark) {
        self.sent[queue] = mark;
        if self.idle[queue].take().is_some() {
            if let Some((since, worked_then)) = self.none.take() {
                GPU_CLOCK_US[0].fetch_add(since.elapsed().as_micros() as u64, Ordering::Relaxed);
                GPU_CLOCK_US[1].fetch_add(worked().saturating_sub(worked_then), Ordering::Relaxed);
            }
            update_both_busy(self);
        }
    }

    fn restart(&mut self) {
        let now = std::time::Instant::now();
        for queue in 0..2 {
            if self.idle[queue].is_some() {
                self.idle[queue] = Some(now);
            }
            if self.held[queue].is_some() {
                self.held[queue] = Some(now);
            }
        }
        if self.both.is_some() {
            self.both = Some(now);
        }
        self.none = self.idle.iter().all(Option::is_some).then(|| (now, worked()));
    }
}

fn update_both_busy(state: &mut GpuClockState) {
    let on = (0..2).all(|q| state.idle[q].is_none() && state.held[q].is_none());
    if on {
        state.both.get_or_insert_with(std::time::Instant::now);
    } else if let Some(since) = state.both.take() {
        GPU_CLOCK_US[3].fetch_add(since.elapsed().as_micros() as u64, Ordering::Relaxed);
    }
}

fn run_wait_timer(clock: &'static GpuClock, queue: usize) {
    let Ok(event) = (unsafe { CreateEventW(None, false, false, None) }) else {
        return;
    };
    let reached = |fence: &ID3D12Fence, value: u64| {
        unsafe {
            if fence.GetCompletedValue() < value && fence.SetEventOnCompletion(value, event).is_ok() {
                WaitForSingleObject(event, INFINITE);
            }
        }
    };
    let other = crate::submission::queue::host_queues::other(queue);
    loop {
        let (before, value) = {
            let mut state = clock.state.lock().unwrap_or_else(|e| e.into_inner());
            let _noted = crate::diag::stall::doing(crate::diag::stall::Doing::Idle, 0);
            loop {
                if let Some(wait) = state.waits[queue].pop_front() {
                    break wait;
                }
                state = clock.waits[queue].wait(state).unwrap_or_else(|e| e.into_inner());
            }
        };
        let (fence, mark) = before.resolve(&clock.host[queue]);
        reached(fence, mark);
        if unsafe { clock.host[other].GetCompletedValue() } >= value {
            continue;
        }
        {
            let mut state = clock.state.lock().unwrap_or_else(|e| e.into_inner());
            state.held[queue] = Some(std::time::Instant::now());
            update_both_busy(&mut state);
        }
        reached(&clock.host[other], value);
        let mut state = clock.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(since) = state.held[queue].take() {
            GPU_CLOCK_US[4 + queue].fetch_add(since.elapsed().as_micros() as u64, Ordering::Relaxed);
        }
        update_both_busy(&mut state);
    }
}

unsafe impl Send for GpuClock {}
unsafe impl Sync for GpuClock {}

fn run_idle_timer(clock: &'static GpuClock, queue: usize) {
    let Ok(event) = (unsafe { CreateEventW(None, false, false, None) }) else {
        return;
    };
    let other = crate::submission::queue::host_queues::other(queue);
    let mut seen = ClockMark::Host(0);
    loop {
        let target = {
            let mut state = clock.state.lock().unwrap_or_else(|e| e.into_inner());
            let _noted = crate::diag::stall::doing(crate::diag::stall::Doing::Idle, 0);
            while state.sent[queue] == seen {
                state = clock.sent[queue].wait(state).unwrap_or_else(|e| e.into_inner());
            }
            state.sent[queue].clone()
        };
        let (fence, value) = target.resolve(&clock.host[queue]);
        unsafe {
            if fence.SetEventOnCompletion(value, event).is_ok() {
                WaitForSingleObject(event, INFINITE);
            }
        }
        seen = target;
        let mut state = clock.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.sent[queue] == seen && state.idle[queue].is_none() {
            let now = std::time::Instant::now();
            state.idle[queue] = Some(now);
            update_both_busy(&mut state);
            if state.idle[other].is_some() {
                state.none = Some((now, worked()));
            }
        }
    }
}

fn card_clock_enabled() -> bool {
    static ALWAYS: OnceLock<bool> = OnceLock::new();
    cfg!(feature = "diagnostics")
        || *ALWAYS.get_or_init(|| {
            let always = std::env::var("COROQ_CARD_CLOCK").is_ok_and(|v| v.trim() == "1");
            tracing::info!(
                target: "coroq_gpu::host",
                always,
                "the card's clock: runs on the queues' own fence points, only while the overlay's panel or the frame \
                 limiter's hint reads it (COROQ_CARD_CLOCK=1: always)"
            );
            always
        })
        || crate::overlay::corner_shown()
        || crate::overlay::perf::visible()
        || crate::overlay::limiter::reads_card_clock()
}

static CLOCK_RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static CLOCK_STARTED_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(super) fn card_clock_line(frames: f64, ms: f64) -> f64 {
    let [idle, behind, stood, both, graphics, compute] =
        GPU_CLOCK_US.each_ref().map(|c| c.swap(0, Ordering::Relaxed) as f64 / 1000.0 / frames);
    let started = CLOCK_STARTED_US.swap(0, Ordering::Relaxed);
    if !card_clock_enabled() || !CLOCK_RUNNING.load(Ordering::Relaxed) {
        return f64::NAN;
    }
    let mut window = ms * frames;
    if started != 0 {
        window = window.min(now_us().saturating_sub(started) as f64 / 1000.0);
        if window < 100.0 {
            return f64::NAN;
        }
    }
    let busy = if window > 0.0 { (100.0 * (1.0 - idle * frames / window)).clamp(0.0, 100.0) } else { 0.0 };
    tracing::debug!(
        target: "coroq_gpu::host",
        "the card's clock per frame: nothing of ours queued {idle:.1} ms (the card about {:.0}% busy by this count), \
         {behind:.1} ms of that while the submitting thread was working (the card idle behind us), the rest while the title \
         had not submitted; the submitting thread stood waiting for the card {stood:.1} ms; both host queues had \
         something of ours to run, neither standing at a wait for the other, {both:.1} ms; standing at a wait for \
         the other queue: the graphics queue {graphics:.1} ms, the compute queue {compute:.1} ms",
        busy
    );
    busy
}

impl Host {
    pub(super) fn ensure_gpu_clock(&self) -> Option<&'static GpuClock> {
        static GPU_CLOCK: OnceLock<GpuClock> = OnceLock::new();
        static CLOCK_THREADS: std::sync::Once = std::sync::Once::new();
        if !card_clock_enabled() {
            CLOCK_RUNNING.store(false, Ordering::Relaxed);
            return None;
        }
        let clock = GPU_CLOCK.get_or_init(|| GpuClock {
            host: self.fences.clone(),
            state: Mutex::new(GpuClockState::new()),
            sent: [std::sync::Condvar::new(), std::sync::Condvar::new()],
            waits: [std::sync::Condvar::new(), std::sync::Condvar::new()],
        });
        CLOCK_THREADS.call_once(|| {
            for queue in [crate::submission::queue::host_queues::GRAPHICS, crate::submission::queue::host_queues::COMPUTE] {
                let name = format!("coroq-card-clock-{}", crate::submission::queue::host_queues::name(queue));
                if let Err(e) = std::thread::Builder::new().name(name).spawn(move || run_idle_timer(clock, queue)) {
                    tracing::warn!(target: "coroq_gpu::host", error = %e, "card's clock: no thread; its idle times stay 0");
                }
                let name = format!("coroq-card-clock-{}-held", crate::submission::queue::host_queues::name(queue));
                if let Err(e) = std::thread::Builder::new().name(name).spawn(move || run_wait_timer(clock, queue)) {
                    tracing::warn!(target: "coroq_gpu::host", error = %e, "card's clock: no thread; its held times stay 0");
                }
            }
        });
        if !CLOCK_RUNNING.swap(true, Ordering::Relaxed) {
            clock.state.lock().unwrap_or_else(|e| e.into_inner()).restart();
            for (i, c) in GPU_CLOCK_US.iter().enumerate() {
                if i != 2 {
                    c.store(0, Ordering::Relaxed);
                }
            }
            CLOCK_STARTED_US.store(now_us().max(1), Ordering::Relaxed);
        }
        Some(clock)
    }

    pub(super) fn card_sent_at(&self, queue: usize, value: u64) {
        self.card_mark(queue, ClockMark::Host(value));
    }

    pub(super) fn card_mark(&self, queue: usize, mark: ClockMark) {
        if !card_clock_enabled() {
            CLOCK_RUNNING.store(false, Ordering::Relaxed);
            return;
        }
        super::issue::put(self, super::issue::Call::CardSent(queue, mark));
    }

    pub(super) fn card_mark_now(&self, queue: usize, mark: ClockMark) {
        let Some(clock) = self.ensure_gpu_clock() else {
            return;
        };
        let _host = crate::diag::submit_zones::enter_inner_zone(crate::diag::submit_zones::Kind::Host);
        let mut state = clock.state.lock().unwrap_or_else(|e| e.into_inner());
        state.sent_at(queue, mark);
        drop(state);
        clock.sent[queue].notify_one();
    }

    pub(crate) fn queue_clock(&self, queue: usize) -> Option<(u64, u64)> {
        self.queue_calibration(queue).map(|c| (c.card, c.hz))
    }

    pub(crate) fn queue_calibration(&self, queue: usize) -> Option<Calibration> {
        let (mut card, mut processor) = (0, 0);
        unsafe {
            self.queues[queue].GetClockCalibration(&mut card, &mut processor).ok()?;
            Some(Calibration { card, processor, hz: self.queues[queue].GetTimestampFrequency().ok()? })
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Calibration {
    pub(crate) card: u64,
    pub(crate) processor: u64,
    pub(crate) hz: u64,
}

impl Calibration {
    pub(crate) fn onto(&self, other: &Calibration, tick: u64, processor_hz: u64) -> u64 {
        let [hz, other_hz, processor_hz] = [self.hz, other.hz, processor_hz].map(|hz| i128::from(hz.max(1)));
        let since = (i128::from(tick) - i128::from(self.card)) * other_hz / hz;
        let apart = (i128::from(self.processor) - i128::from(other.processor)) * other_hz / processor_hz;
        u64::try_from(i128::from(other.card) + since + apart).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests;
