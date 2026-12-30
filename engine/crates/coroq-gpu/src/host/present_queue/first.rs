// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(crate) mod ahead;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::System::Threading::{SetEvent, WaitForMultipleObjects};

use super::*;
use crate::diag::turns::Turns;

const SWITCH: &str = "COROQ_PRESENT_QUEUE_FIRST";
const MOST: Duration = Duration::from_millis(2);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Asked {
    Off,
    Behind,
    Ahead,
}

pub(super) fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = asked_by(std::env::var(SWITCH).ok().as_deref());
        if asked != Asked::Off {
            tracing::info!(
                target: "coroq_gpu::host",
                "present queue: the graphics queue waits for each picture of frame generation sent to the screen, {} ms at \
                 most, {} ({SWITCH})",
                MOST.as_millis(),
                if asked == Asked::Ahead {
                    "at the place in the next frame's work where the card stands once the picture is sent"
                } else {
                    "behind the work already sent"
                }
            );
        }
        asked
    })
}

fn asked_by(value: Option<&str>) -> Asked {
    match value.map(str::trim) {
        Some("1" | "on" | "true") => Asked::Behind,
        Some("2") => Asked::Ahead,
        _ => Asked::Off,
    }
}

fn on(wanted: Asked) -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    asked() == wanted && TURNS.on()
}

pub(super) struct First {
    graphics: ID3D12CommandQueue,
    reached: ID3D12Fence,
    passed: ID3D12Fence,
    marks: Mutex<u64>,
    put: AtomicU64,
    sent: AtomicU64,
    ahead: Mutex<ahead::Plan>,
    just_sent: Mutex<std::collections::VecDeque<(ahead::Place, Instant)>>,
    most: Duration,
    marked: HANDLE,
    stands: HANDLE,
    goes: HANDLE,
}

unsafe impl Send for First {}
unsafe impl Sync for First {}

static MARKS: AtomicU64 = AtomicU64::new(0);
static LEFT_OUT: AtomicU64 = AtomicU64::new(0);
static STOOD: AtomicU64 = AtomicU64::new(0);
static STOOD_NS: AtomicU64 = AtomicU64::new(0);
static LONGEST_NS: AtomicU64 = AtomicU64::new(0);
static LET_GO: AtomicU64 = AtomicU64::new(0);

impl First {
    fn start(queue: &PresentQueue, most: Duration) -> windows::core::Result<Arc<First>> {
        let mut device = None::<ID3D12Device>;
        let first = unsafe {
            queue.queue.GetDevice(&mut device)?;
            let device = device.ok_or_else(windows::core::Error::empty)?;
            Arc::new(First {
                graphics: queue.graphics.clone(),
                reached: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                passed: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                marks: Mutex::new(0),
                put: AtomicU64::new(0),
                sent: AtomicU64::new(0),
                ahead: Mutex::default(),
                just_sent: Mutex::default(),
                most,
                marked: CreateEventW(None, false, false, None)?,
                stands: CreateEventW(None, false, false, None)?,
                goes: CreateEventW(None, false, false, None)?,
            })
        };
        let watching = Arc::clone(&first);
        std::thread::Builder::new().name("coroq-present-first".into()).spawn(move || {
            let watched = if asked() == Asked::Ahead { watching.watch_ahead() } else { watching.watch() };
            if let Err(e) = watched {
                not_first(&e);
            }
        })?;
        Ok(first)
    }

    fn marks(&self) -> std::sync::MutexGuard<'_, u64> {
        self.marks.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn mark(&self, queue: &PresentQueue) -> windows::core::Result<()> {
        let mut marks = self.marks();
        queue.signal(&self.passed, *marks + 1)?;
        *marks += 1;
        unsafe { SetEvent(self.marked) }
    }

    fn passed(&self) -> u64 {
        unsafe { self.passed.GetCompletedValue() }
    }

    fn wait_behind(&self, mark: u64) -> windows::core::Result<()> {
        unsafe {
            self.reached.SetEventOnCompletion(mark, self.stands)?;
            self.graphics.Signal(&self.reached, mark)?;
            self.graphics.Wait(&self.passed, mark)?;
        }
        queue_trail::wait(&self.graphics, &self.passed, mark);
        Ok(())
    }

    fn watch(&self) -> windows::core::Result<()> {
        highest();
        let mut seen = 0;
        loop {
            unsafe { WaitForMultipleObjects(&[self.marked, self.stands], false, INFINITE) };
            let mark = *self.marks();
            if mark > self.put.load(Relaxed) {
                if self.passed() < mark {
                    self.wait_behind(mark)?;
                }
                self.put.store(mark, Relaxed);
            }
            let reached = unsafe { self.reached.GetCompletedValue() };
            if reached == u64::MAX {
                return Ok(());
            }
            if reached > seen {
                seen = reached;
                self.stand(reached)?;
            }
        }
    }

    fn stand(&self, mark: u64) -> windows::core::Result<bool> {
        if self.passed() >= mark {
            return Ok(true);
        }
        let started = Instant::now();
        unsafe { self.passed.SetEventOnCompletion(mark, self.goes)? };
        let mut passed = true;
        while self.passed() < mark {
            let left = self.most.saturating_sub(started.elapsed());
            if left.is_zero() {
                LET_GO.fetch_add(1, Relaxed);
                unsafe { self.passed.Signal(mark)? };
                passed = false;
                break;
            }
            unsafe { WaitForSingleObject(self.goes, left.as_millis().max(1) as u32) };
        }
        let stood = started.elapsed().as_nanos() as u64;
        STOOD.fetch_add(1, Relaxed);
        STOOD_NS.fetch_add(stood, Relaxed);
        LONGEST_NS.fetch_max(stood, Relaxed);
        Ok(passed)
    }
}

pub(super) fn highest() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
}

fn not_first(e: &windows::core::Error) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::warn!(target: "coroq_gpu::host", error = %e, "present queue: the graphics queue does not wait for it ({SWITCH}; said once)");
    }
}

impl PresentQueue {
    pub(super) fn note_wait(&self, fence: &ID3D12Fence, value: u64) {
        if asked() == Asked::Behind || crate::host::stuck::on() {
            self.unmet_waits().push((fence.clone(), value));
        }
    }

    fn unmet_waits(&self) -> std::sync::MutexGuard<'_, Vec<(ID3D12Fence, u64)>> {
        let mut waits = self.waits.lock().unwrap_or_else(|e| e.into_inner());
        waits.retain(|(fence, value)| unsafe { fence.GetCompletedValue() } < *value);
        waits
    }

    pub(in crate::host) fn waits_now(&self) -> Vec<(ID3D12Fence, u64)> {
        self.unmet_waits().clone()
    }

    pub(crate) fn goes_first(&self) {
        if !on(Asked::Behind) {
            return;
        }
        if !self.unmet_waits().is_empty() {
            LEFT_OUT.fetch_add(1, Relaxed);
            return;
        }
        let marked = match self.first.get_or_init(|| First::start(self, MOST)) {
            Ok(first) => first.mark(self),
            Err(e) => Err(e.clone()),
        };
        match marked {
            Ok(()) => _ = MARKS.fetch_add(1, Relaxed),
            Err(e) => not_first(&e),
        }
    }
}

pub(super) fn line() {
    if asked() == Asked::Ahead {
        return ahead::line();
    }
    let [marks, left_out, stood, stood_ns, longest_ns, let_go] =
        [&MARKS, &LEFT_OUT, &STOOD, &STOOD_NS, &LONGEST_NS, &LET_GO].map(|n| n.swap(0, Relaxed));
    if marks + left_out == 0 {
        return;
    }
    tracing::info!(
        target: "coroq_gpu::host",
        "present queue, first ({SWITCH}): {marks} pictures waited for by the graphics queue, {left_out} not yet drawn when sent \
         and left out; the graphics queue stood for {stood} of them, {:.2} ms on average, {:.2} at most; {let_go} times it went on \
         without the picture after {} ms",
        stood_ns as f64 / 1e6 / stood.max(1) as f64,
        longest_ns as f64 / 1e6,
        MOST.as_millis()
    );
}

#[cfg(test)]
mod tests;
