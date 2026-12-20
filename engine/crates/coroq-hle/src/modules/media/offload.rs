// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use super::{realtime, realtime_host};
use crate::modules::system::placement;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn switch_on(own: Option<&str>, all: Option<&str>) -> bool {
    let off = |v: Option<&str>| v.is_some_and(|v| v.trim() == "0");
    !off(own) && !off(all)
}

pub fn read_switch(own: &str) -> bool {
    switch_on(
        std::env::var(own).ok().as_deref(),
        std::env::var("COROQ_AUDIO_OFFLOAD").ok().as_deref(),
    )
}

pub fn threads_for(logical: usize, per: usize, most: usize) -> usize {
    (logical / per.max(1)).clamp(1, most.max(1))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Basis {
    FrameThreads,
    Convolver,
}

pub fn convolver_threads(frame: usize, physical: usize, per: usize, most: usize, by_physical: bool) -> (usize, usize) {
    if by_physical {
        (physical, threads_for(physical, 8, most))
    } else if physical < 8 {
        (physical, 1)
    } else {
        (frame, threads_for(frame, per, most))
    }
}

fn convolver_by_physical() -> bool {
    static BY_PHYSICAL: OnceLock<bool> = OnceLock::new();
    *BY_PHYSICAL.get_or_init(|| {
        let by_physical = std::env::var("COROQ_DSP_POOL").is_ok_and(|v| v.trim().eq_ignore_ascii_case("physical"));
        tracing::info!(
            by_physical,
            "audio offload: DSP convolver threads from the frame threads / 4 on 8 or more physical cores, else one \
             (COROQ_DSP_POOL=physical: physical cores / 8)"
        );
        by_physical
    })
}

impl Basis {
    fn threads(self, per: usize, most: usize) -> (usize, usize) {
        let counted = match self {
            Basis::FrameThreads => placement::audio_frame_threads(),
            Basis::Convolver => {
                return convolver_threads(
                    placement::audio_frame_threads(),
                    placement::audio_physical_cores(),
                    per,
                    most,
                    convolver_by_physical(),
                );
            }
        };
        (counted, threads_for(counted, per, most))
    }
}

pub trait Lane: Send + Sync + 'static {
    fn run_one(&self) -> bool;
}

pub struct Jobs<J> {
    state: Mutex<JobsState<J>>,
    done: Condvar,
}

struct JobsState<J> {
    waiting: VecDeque<J>,
    in_flight: usize,
    scheduled: bool,
}

impl<J> Default for Jobs<J> {
    fn default() -> Self {
        Self {
            state: Mutex::new(JobsState {
                waiting: VecDeque::new(),
                in_flight: 0,
                scheduled: false,
            }),
            done: Condvar::new(),
        }
    }
}

impl<J> Jobs<J> {
    pub fn push(&self, job: J) -> bool {
        let mut s = lock(&self.state);
        s.waiting.push_back(job);
        s.in_flight += 1;
        !std::mem::replace(&mut s.scheduled, true)
    }

    pub fn pop(&self) -> Option<J> {
        lock(&self.state).waiting.pop_front()
    }

    pub fn finish(&self) -> bool {
        let mut s = lock(&self.state);
        s.in_flight = s.in_flight.saturating_sub(1);
        let more = !s.waiting.is_empty();
        s.scheduled = more;
        drop(s);
        self.done.notify_all();
        more
    }

    #[cfg(test)]
    pub fn in_flight(&self) -> usize {
        lock(&self.state).in_flight
    }

    pub fn idle(&self) -> bool {
        lock(&self.state).in_flight == 0
    }

    pub fn wait_below(&self, most: usize, what: &str) -> bool {
        let mut s = lock(&self.state);
        let full = |s: &JobsState<J>| {
            if most == 0 {
                s.in_flight > 0
            } else {
                s.in_flight >= most
            }
        };
        if !full(&s) {
            return false;
        }
        let begun = Instant::now();
        let mut warned = false;
        while full(&s) {
            s = self
                .done
                .wait_timeout(s, Duration::from_millis(500))
                .unwrap_or_else(|e| e.into_inner())
                .0;
            if !warned && begun.elapsed() >= Duration::from_secs(5) {
                warned = true;
                tracing::error!(
                    in_flight = s.in_flight,
                    "audio offload: {what} still waits after 5 s"
                );
            }
        }
        true
    }
}

pub struct Pool {
    name: &'static str,
    basis: Basis,
    per: usize,
    most: usize,
    ready: Mutex<VecDeque<Arc<dyn Lane>>>,
    wake: Condvar,
    started: OnceLock<usize>,
}

impl Pool {
    pub const fn new(name: &'static str, basis: Basis, per: usize, most: usize) -> Self {
        Self {
            name,
            basis,
            per,
            most,
            ready: Mutex::new(VecDeque::new()),
            wake: Condvar::new(),
            started: OnceLock::new(),
        }
    }

    pub fn schedule(&'static self, lane: Arc<dyn Lane>) {
        self.start();
        lock(&self.ready).push_back(lane);
        self.wake.notify_one();
    }

    fn start(&'static self) -> usize {
        *self.started.get_or_init(|| {
            let (counted, threads) = self.basis.threads(self.per, self.most);
            let realtime = realtime_host::on();
            let mmcss = realtime && placement::audio_mmcss();
            let priority = realtime::worker_priority(
                realtime,
                mmcss,
                std::env::var("COROQ_OFFLOAD_PRIORITY").ok().as_deref(),
            );
            tracing::info!(
                pool = self.name,
                threads,
                basis = ?self.basis,
                counted,
                priority,
                realtime,
                mmcss,
                "audio offload: threads started (COROQ_OFFLOAD_PRIORITY, COROQ_AUDIO_MMCSS)"
            );
            let mut started = 0;
            for i in 0..threads {
                let spawned = std::thread::Builder::new()
                    .name(format!("coroq {} {i}", self.name))
                    .spawn(move || self.work(priority, mmcss));
                match spawned {
                    Ok(_) => started += 1,
                    Err(e) => tracing::warn!(
                        pool = self.name,
                        "audio offload: a thread not started ({e})"
                    ),
                }
            }
            if started == 0 {
                tracing::error!(
                    pool = self.name,
                    "audio offload: no thread; its lanes would never run"
                );
            }
            started
        })
    }

    fn work(&'static self, priority: i32, mmcss: bool) {
        placement::audio_worker(self.name, priority > 0);
        let mut task = realtime_host::decoder(self.name, priority, mmcss);
        loop {
            let lane = {
                let mut ready = lock(&self.ready);
                loop {
                    if let Some(lane) = ready.pop_front() {
                        break lane;
                    }
                    ready = self.wake.wait(ready).unwrap_or_else(|e| e.into_inner());
                }
            };
            task.retry();
            if lane.run_one() {
                lock(&self.ready).push_back(lane);
                self.wake.notify_one();
            }
        }
    }

    #[cfg(test)]
    pub fn threads(&self) -> usize {
        self.started.get().copied().unwrap_or(0)
    }
}
