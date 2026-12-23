// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::any::Any;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Instant;

use crate::diag::frame_chain;

pub(super) const LEAST: usize = 192;
pub(super) const CHUNK: usize = 32;

pub(super) fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_PARALLEL_HEAP_PASS")
            .map_or(true, |v| !["0", "off", "false", "no"].iter().any(|s| v.trim().eq_ignore_ascii_case(s)));
        tracing::info!(
            on,
            threads = if on { workers_for(available()) } else { 0 },
            "heap pass: the buffer views of a pass of {LEAST} slots or more are made on the pass's thread and a pool of \
             its own, {CHUNK} slots at a time, and taken in their order (COROQ_PARALLEL_HEAP_PASS=0: one thread)"
        );
        on
    })
}

fn available() -> usize {
    crate::platform::processors::on_this_pc().unwrap_or(4)
}

fn workers_for(processors: usize) -> usize {
    (processors / 3).clamp(3, 6)
}

fn full_speed() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadInformation, THREAD_POWER_THROTTLING_CURRENT_VERSION,
        THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE, ThreadPowerThrottling,
    };
    let state = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    let _ = unsafe {
        SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, (&raw const state).cast(), size_of_val(&state) as u32)
    };
}

#[derive(Clone, Copy)]
struct Job {
    call: unsafe fn(*const ()),
    data: *const (),
    workers: usize,
}

unsafe impl Send for Job {}

struct State {
    epoch: u64,
    job: Option<Job>,
    active: usize,
    panicked: Option<Box<dyn Any + Send>>,
}

pub(super) struct Pool {
    dispatch: Mutex<()>,
    state: Mutex<State>,
    work: Condvar,
    done: Condvar,
    workers: AtomicUsize,
}

struct Apart<T>(*mut T);

impl<T> Apart<T> {
    fn at(&self) -> *mut T {
        self.0
    }
}

unsafe impl<T: Send> Send for Apart<T> {}
unsafe impl<T: Send> Sync for Apart<T> {}

pub(super) fn pool() -> &'static Pool {
    static POOL: OnceLock<&'static Pool> = OnceLock::new();
    POOL.get_or_init(|| Pool::start(workers_for(available())))
}

impl Pool {
    fn start(asked: usize) -> &'static Pool {
        let pool: &'static Pool = Box::leak(Box::new(Pool {
            dispatch: Mutex::new(()),
            state: Mutex::new(State { epoch: 0, job: None, active: 0, panicked: None }),
            work: Condvar::new(),
            done: Condvar::new(),
            workers: AtomicUsize::new(0),
        }));
        let mut made = 0;
        for _ in 0..asked {
            let id = made;
            let spawned = std::thread::Builder::new()
                .name(format!("coroq-heap-pass-{id}"))
                .spawn(move || pool.serve(id));
            match spawned {
                Ok(_) => made += 1,
                Err(e) => tracing::warn!(error = %e, "heap pass: a pool thread was not started"),
            }
        }
        pool.workers.store(made, Ordering::Release);
        pool
    }

    fn serve(&self, id: usize) {
        crate::host::frame_thread();
        full_speed();
        let mut seen = 0u64;
        loop {
            let idle = frame_chain::mark();
            let (epoch, job) = {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                while state.epoch == seen || state.job.is_none() {
                    state = self.work.wait(state).unwrap_or_else(|e| e.into_inner());
                }
                (state.epoch, state.job.expect("a job was seen"))
            };
            frame_chain::waited(idle, frame_chain::key::HEAP_WORK);
            seen = epoch;
            if id >= job.workers {
                continue;
            }
            crate::platform::processors::apart::settle();
            let span = frame_chain::span(frame_chain::Kind::HeapPass);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe { (job.call)(job.data) }));
            drop(span);
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(payload) = result
                && state.panicked.is_none()
            {
                state.panicked = Some(payload);
            }
            state.active -= 1;
            if state.active == 0 {
                frame_chain::wakes(frame_chain::key::HEAP_HELPERS);
                self.done.notify_one();
            }
        }
    }

    pub(super) fn map<T: Send>(&self, out: &mut [T], work: impl Fn(usize) -> T + Sync) -> bool {
        let len = out.len();
        if len == 0 {
            return false;
        }
        let chunks = len.div_ceil(CHUNK);
        let helpers = self.workers.load(Ordering::Acquire).min(chunks.saturating_sub(1));
        if helpers == 0 {
            for (i, at) in out.iter_mut().enumerate() {
                *at = work(i);
            }
            return false;
        }
        let _one = self.dispatch.lock().unwrap_or_else(|e| e.into_inner());
        let next = AtomicUsize::new(0);
        let base = Apart(out.as_mut_ptr());
        let run = || {
            loop {
                let start = next.fetch_add(CHUNK, Ordering::Relaxed);
                if start >= len {
                    break;
                }
                let end = (start + CHUNK).min(len);
                let part = unsafe { std::slice::from_raw_parts_mut(base.at().add(start), end - start) };
                for (k, at) in part.iter_mut().enumerate() {
                    *at = work(start + k);
                }
            }
        };
        fn job_of<F: Fn() + Sync>(f: &F, workers: usize) -> Job {
            unsafe fn call<F: Fn() + Sync>(data: *const ()) {
                unsafe { (*data.cast::<F>())() };
            }
            Job { call: call::<F>, data: std::ptr::from_ref(f).cast::<()>(), workers }
        }
        struct Joined<'a>(&'a Pool);
        impl Drop for Joined<'_> {
            fn drop(&mut self) {
                let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
                while state.active > 0 {
                    state = self.0.done.wait(state).unwrap_or_else(|e| e.into_inner());
                }
                state.job = None;
            }
        }
        frame_chain::wakes(frame_chain::key::HEAP_WORK);
        let joined = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.panicked = None;
            state.active = helpers;
            state.job = Some(job_of(&run, helpers));
            state.epoch = state.epoch.wrapping_add(1);
            self.work.notify_all();
            Joined(self)
        };
        let own = std::panic::catch_unwind(std::panic::AssertUnwindSafe(&run));
        let (chained, waiting) = (frame_chain::mark(), Instant::now());
        drop(joined);
        frame_chain::waited(chained, frame_chain::key::HEAP_HELPERS);
        super::frame_gate::helpers_waited(waiting.elapsed());
        let theirs = self.state.lock().unwrap_or_else(|e| e.into_inner()).panicked.take();
        if let Err(payload) = own {
            std::panic::resume_unwind(payload);
        }
        if let Some(payload) = theirs {
            std::panic::resume_unwind(payload);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    #[test]
    fn every_index_is_made_once_and_lands_in_its_place() {
        let pool = Pool::start(3);
        for len in [0, 1, CHUNK, CHUNK + 1, 7 * CHUNK + 5, 4096] {
            let mut out = vec![usize::MAX; len];
            let seen = AtomicUsize::new(0);
            pool.map(&mut out, |i| {
                seen.fetch_add(1, Ordering::Relaxed);
                i * 3
            });
            assert_eq!(seen.load(Ordering::Relaxed), len);
            assert!(out.iter().enumerate().all(|(i, &v)| v == i * 3));
        }
    }

    #[test]
    fn the_chain_goes_back_from_a_helper_to_the_thread_that_gave_it_work() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "the_chain_goes_back_from_a_helper_to_the_thread_that_gave_it_work", false);
        }
        unsafe { std::env::set_var("COROQ_FRAME_CHAIN", "1") };
        let (pool, caller) = (Pool::start(1), std::thread::current().id());
        let scene = || {
            let helped = AtomicBool::new(false);
            let phase = frame_chain::phase(65, 0);
            std::thread::sleep(Duration::from_millis(30));
            let pass = frame_chain::span(frame_chain::Kind::HeapPass);
            pool.map(&mut [0; 2 * CHUNK], |_| {
                if std::thread::current().id() == caller {
                    while !helped.load(Ordering::Relaxed) {
                        std::thread::yield_now();
                    }
                } else if !helped.swap(true, Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                0
            });
            drop((pass, phase));
        };
        frame_chain::chain_for_test(scene, &[("phase 65", 29.0), ("the heap pass", 19.0)]);
    }

    #[test]
    fn the_pool_follows_the_processors() {
        assert_eq!(workers_for(4), 3);
        assert_eq!(workers_for(16), 5);
        assert_eq!(workers_for(32), 6);
    }
}
