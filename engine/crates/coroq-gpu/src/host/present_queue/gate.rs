// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::System::Threading::SetEvent;

use super::wake::Timer;
use super::*;

const SPUN: Duration = Duration::from_micros(750);
const LOOK_AGAIN_MS: u32 = 50;
const GOES_ON_WITHIN_MS: u32 = 5;
const OPEN_FOR_GOOD: u64 = u64::MAX - 1;

type When = Box<dyn FnOnce(Instant) -> Option<Instant> + Send>;

struct Picture {
    nth: u64,
    drawn: (ID3D12Fence, u64),
    seen_drawn: Option<Instant>,
    gate: Option<u64>,
    when: Option<When>,
}

impl Picture {
    fn drawn(&self) -> bool {
        let (fence, value) = &self.drawn;
        unsafe { fence.GetCompletedValue() >= *value }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Told {
    pub(crate) late: u32,
    pub(crate) opened: u32,
    pub(crate) went_on: Duration,
    pub(crate) longest: Duration,
    pub(crate) stayed: u32,
}

#[derive(Default)]
struct Line {
    pictures: VecDeque<Picture>,
    nth: u64,
    gates: u64,
    opened: u64,
    told: Told,
    over: bool,
}

pub(crate) struct Gate {
    fence: ID3D12Fence,
    behind: ID3D12Fence,
    held_at_most: Duration,
    line: Mutex<Line>,
    told: HANDLE,
    drawn: HANDLE,
}

unsafe impl Send for Gate {}
unsafe impl Sync for Gate {}

impl Line {
    fn open(&mut self, fence: &ID3D12Fence, gate: Option<u64>) {
        if let Some(gate) = gate.filter(|&gate| gate > self.opened) {
            self.opened = gate;
            let _ = unsafe { fence.Signal(gate) };
        }
    }

    fn lets_the_late_go(&mut self, fence: &ID3D12Fence, held_at_most: Duration) {
        let now = Instant::now();
        let late = |picture: &mut Picture| picture.seen_drawn.is_some_and(|seen| now >= seen + held_at_most);
        while let Some(late) = self.pictures.pop_front_if(late) {
            self.told.late += u32::from(late.gate.is_some());
            self.open(fence, late.gate);
        }
        for picture in &mut self.pictures {
            picture.seen_drawn = picture.seen_drawn.or_else(|| picture.drawn().then_some(now));
        }
    }
}

struct OpenForGood<'a>(&'a Gate);

impl Drop for OpenForGood<'_> {
    fn drop(&mut self) {
        let mut line = self.0.line();
        line.over = true;
        line.pictures.clear();
        line.open(&self.0.fence, Some(OPEN_FOR_GOOD));
    }
}

impl Gate {
    pub(crate) fn start(queue: &PresentQueue, held_at_most: Duration) -> windows::core::Result<Arc<Gate>> {
        let mut device = None::<ID3D12Device>;
        let gate = unsafe {
            queue.queue.GetDevice(&mut device)?;
            let device = device.ok_or_else(windows::core::Error::empty)?;
            Gate {
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                behind: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                held_at_most,
                line: Mutex::default(),
                told: CreateEventW(None, false, false, None)?,
                drawn: CreateEventW(None, false, false, None)?,
            }
        };
        let gate = Arc::new(gate);
        let kept = Arc::clone(&gate);
        std::thread::Builder::new().name("coroq-present-gate".into()).spawn(move || kept.keep())?;
        Ok(gate)
    }

    fn line(&self) -> std::sync::MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn hold(
        &self,
        queue: &PresentQueue,
        drawn: (&ID3D12Fence, u64),
        when: impl FnOnce(Instant) -> Option<Instant> + Send + 'static,
    ) -> windows::core::Result<()> {
        self.add(Some(queue), drawn, Box::new(when))
    }

    pub(crate) fn watch(
        &self,
        drawn: (&ID3D12Fence, u64),
        seen: impl FnOnce(Instant) + Send + 'static,
    ) -> windows::core::Result<()> {
        let when = move |at| {
            seen(at);
            None
        };
        self.add(None, drawn, Box::new(when))
    }

    fn add(&self, held_on: Option<&PresentQueue>, drawn: (&ID3D12Fence, u64), when: When) -> windows::core::Result<()> {
        let mut line = self.line();
        line.lets_the_late_go(&self.fence, self.held_at_most);
        if line.over {
            return Ok(());
        }
        let gate = match held_on {
            Some(queue) => {
                queue.wait_for(&self.fence, line.gates + 1)?;
                line.gates += 1;
                let _ = queue.signal(&self.behind, line.gates);
                Some(line.gates)
            }
            None => None,
        };
        line.nth += 1;
        let (nth, drawn) = (line.nth, (drawn.0.clone(), drawn.1));
        line.pictures.push_back(Picture { nth, drawn, seen_drawn: None, gate, when: Some(when) });
        drop(line);
        unsafe { SetEvent(self.told) }
    }

    pub(crate) fn take_told(&self) -> Told {
        std::mem::take(&mut self.line().told)
    }

    fn next(&self) -> Option<(u64, (ID3D12Fence, u64))> {
        self.line().pictures.front().map(|picture| (picture.nth, picture.drawn.clone()))
    }

    fn when(&self, nth: u64) -> Option<When> {
        self.line().pictures.front_mut().filter(|picture| picture.nth == nth)?.when.take()
    }

    fn done(&self, nth: u64) -> Option<u64> {
        let mut line = self.line();
        let gate = line.pictures.pop_front_if(|picture| picture.nth == nth)?.gate;
        line.open(&self.fence, gate);
        gate
    }

    fn sees_the_queue_go_on(&self, gate: u64) {
        let opened = Instant::now();
        let went_on = || unsafe { self.behind.GetCompletedValue() } >= gate;
        if !went_on() && unsafe { self.behind.SetEventOnCompletion(gate, self.drawn) }.is_ok() {
            unsafe { WaitForSingleObject(self.drawn, GOES_ON_WITHIN_MS) };
        }
        let (took, went_on) = (opened.elapsed(), went_on());
        let told = &mut self.line().told;
        told.opened += 1;
        told.went_on += took;
        told.longest = told.longest.max(took);
        told.stayed += u32::from(!went_on);
    }

    fn sees_drawn(&self, (fence, value): &(ID3D12Fence, u64)) -> windows::core::Result<Instant> {
        while unsafe { fence.GetCompletedValue() } < *value {
            unsafe {
                fence.SetEventOnCompletion(*value, self.drawn)?;
                WaitForSingleObject(self.drawn, LOOK_AGAIN_MS);
            }
        }
        Ok(Instant::now())
    }

    fn keep(&self) {
        let _open_for_good = OpenForGood(self);
        first::highest();
        let timer = Timer::new();
        loop {
            let Some((nth, drawn)) = self.next() else {
                unsafe { WaitForSingleObject(self.told, INFINITE) };
                continue;
            };
            let at = match self.sees_drawn(&drawn) {
                Ok(at) => at,
                Err(e) => {
                    tracing::warn!(
                        target: "coroq_gpu::host",
                        error = %e,
                        "present queue: no picture is held any more, the card does not say when one is drawn"
                    );
                    return;
                }
            };
            if let Some(until) = self.when(nth).and_then(|when| when(at)) {
                self.waits(&timer, until);
            }
            if let Some(gate) = self.done(nth) {
                self.sees_the_queue_go_on(gate);
            }
        }
    }

    fn waits(&self, timer: &Timer, until: Instant) {
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left <= SPUN {
                break;
            }
            timer.wait(self.told, left - SPUN);
        }
        while Instant::now() < until {
            std::hint::spin_loop();
        }
    }
}

#[cfg(test)]
mod tests;
