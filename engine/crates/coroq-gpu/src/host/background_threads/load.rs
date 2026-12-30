// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::time::{Duration, Instant};

pub(super) fn enabled(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

pub(super) struct Times {
    created: u64,
    kernel: u64,
    user: u64,
}

impl Times {
    pub(super) fn ticks(&self) -> u64 {
        self.kernel.saturating_add(self.user)
    }

    fn delta(&self, before: &Self) -> Option<u64> {
        if self.created == 0 || self.created != before.created {
            return None;
        }
        self.kernel
            .checked_sub(before.kernel)?
            .checked_add(self.user.checked_sub(before.user)?)
    }
}

struct Load {
    ticks: u64,
    threads: usize,
    window: Duration,
}

#[derive(Default)]
pub(super) struct Sampler {
    at: Option<Instant>,
    previous: HashMap<u32, Times>,
}

impl Sampler {
    pub(super) fn report(&mut self, threads: &[u32], read: impl FnMut(u32) -> Option<Times>) {
        if let Some(load) = self.sample(Instant::now(), threads, read) {
            tracing::info!(
                target: "coroq_gpu::host",
                "driver background load: cpu_ms={:.4} threads={} window_ms={:.3}",
                load.ticks as f64 / 10_000.0,
                load.threads,
                load.window.as_secs_f64() * 1_000.0
            );
        }
    }

    fn sample(
        &mut self,
        now: Instant,
        threads: &[u32],
        mut read: impl FnMut(u32) -> Option<Times>,
    ) -> Option<Load> {
        if self
            .at
            .is_some_and(|at| now.saturating_duration_since(at) < super::PERIOD)
        {
            return None;
        }
        let current = threads
            .iter()
            .filter_map(|&id| read(id).map(|times| (id, times)))
            .collect();
        let before = std::mem::replace(&mut self.previous, current);
        let window = now.duration_since(self.at.replace(now)?);
        let mut load = Load {
            ticks: 0,
            threads: 0,
            window,
        };
        for (id, times) in &self.previous {
            if let Some(delta) = before.get(id).and_then(|old| times.delta(old)) {
                load.ticks = load.ticks.checked_add(delta)?;
                load.threads += 1;
            }
        }
        (load.threads > 0).then_some(load)
    }
}

pub(super) fn work_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

const WINDOW: Duration = Duration::from_secs(60);

pub(super) struct Minute {
    at: Instant,
    threads: HashMap<u32, Times>,
    work: crate::pipeline::DriverWork,
    ticks: u64,
    began: Instant,
}

impl Minute {
    pub(super) fn new() -> Self {
        let now = Instant::now();
        Self { at: now, threads: HashMap::new(), work: crate::pipeline::driver_work(), ticks: 0, began: now }
    }

    pub(super) fn due(&self) -> bool {
        self.at.elapsed() >= WINDOW
    }

    pub(super) fn pass(&mut self, threads: &[u32], read: impl FnMut(u32) -> Option<Times>, end: bool) {
        let now = Instant::now();
        let window = now.saturating_duration_since(self.at);
        if window < WINDOW && !end {
            return;
        }
        let (ticks, counted) = self.sample(threads, read);
        self.ticks = self.ticks.saturating_add(ticks);
        let work = crate::pipeline::driver_work();
        let minute = work.since(&self.work);
        self.work = work;
        self.at = now;
        if !super::preparing() {
            crate::presentation::splash::launcher_state(DRIVER_WORK, &told(&work));
        }
        let (held, _) = crate::memory::commit::driver_background_state();
        tracing::info!(
            target: "coroq_gpu::host",
            end,
            "{}",
            line(&Said {
                window,
                ticks,
                threads: counted,
                minute,
                longest_us: crate::pipeline::driver_work_longest_us(),
                held,
                total_ticks: self.ticks,
                total: work,
                since: now.saturating_duration_since(self.began),
            })
        );
    }

    fn sample(&mut self, threads: &[u32], mut read: impl FnMut(u32) -> Option<Times>) -> (u64, usize) {
        let current: HashMap<u32, Times> = threads.iter().filter_map(|&id| read(id).map(|t| (id, t))).collect();
        let before = std::mem::replace(&mut self.threads, current);
        let mut ticks = 0u64;
        for (id, times) in &self.threads {
            let whole = || times.kernel.checked_add(times.user);
            let spent = match before.get(id) {
                Some(old) => times.delta(old).or_else(whole),
                None => whole(),
            };
            ticks = ticks.saturating_add(spent.unwrap_or(0));
        }
        (ticks, self.threads.len())
    }
}

const DRIVER_WORK: &str = "driver-work";

fn told(work: &crate::pipeline::DriverWork) -> String {
    format!(
        "{} {} {} {} {} {}",
        work.loads,
        work.again,
        work.again_us / 1_000,
        work.again_most_us / 1_000,
        work.compiled,
        work.compiled_us / 1_000
    )
}

pub(super) struct Said {
    pub(super) window: Duration,
    pub(super) ticks: u64,
    pub(super) threads: usize,
    pub(super) minute: crate::pipeline::DriverWork,
    pub(super) longest_us: u64,
    pub(super) held: bool,
    pub(super) total_ticks: u64,
    pub(super) total: crate::pipeline::DriverWork,
    pub(super) since: Duration,
}

pub(super) fn line(s: &Said) -> String {
    let ms = |us: u64| us as f64 / 1e3;
    let cpu_ms = s.ticks as f64 / 10_000.0;
    let cores = cpu_ms / (s.window.as_secs_f64() * 1e3).max(1.0);
    let m = &s.minute;
    let t = &s.total;
    format!(
        "driver work over the last {:.0} s: the runtime's background threads (the driver's own compiles) {:.0} ms of \
         processor time, {:.2} cores, on {} threads, their hold {}; pipelines made from their blobs {} in {:.0} ms, \
         {} of them in 20 ms or more (the driver compiled despite the blob) in {:.0} ms; made without a blob {} in \
         {:.0} ms; the longest {:.1} ms; slow blob loads whose blob the driver now gives the same {}, another {}; \
         since the start ({:.0} s): background threads {:.1} s, from blobs {} ({} slow, {:.1} s), without a blob {} \
         ({:.1} s), quad mask variants queued with in-play creations {}, from blobs in {} ms or more of the driver's \
         own call {} ({:.1} s, the longest {:.1} s) (COROQ_DRIVER_WORK_LOG)",
        s.window.as_secs_f64(),
        cpu_ms,
        cores,
        s.threads,
        if s.held { "on" } else { "off" },
        m.loads,
        ms(m.load_us),
        m.slow,
        ms(m.slow_us),
        m.compiled,
        ms(m.compiled_us),
        ms(s.longest_us),
        m.same,
        m.differs,
        s.since.as_secs_f64(),
        s.total_ticks as f64 / 1e7,
        t.loads,
        t.slow,
        t.slow_us as f64 / 1e6,
        t.compiled,
        t.compiled_us as f64 / 1e6,
        crate::pipeline::quad_prewarm_counts()[1],
        crate::pipeline::DriverWork::AGAIN_US / 1_000,
        t.again,
        t.again_us as f64 / 1e6,
        t.again_most_us as f64 / 1e6,
    )
}

fn background_time(name: &str, query: impl FnOnce() -> Option<Times>) -> Option<Times> {
    if super::is_background(name) {
        query()
    } else {
        None
    }
}

pub(super) fn read(id: u32) -> Option<Times> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcessId, GetProcessIdOfThread, GetThreadTimes, OpenThread,
        THREAD_QUERY_LIMITED_INFORMATION,
    };

    let raw = unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, id) };
    if raw.is_null() {
        return None;
    }
    let thread = unsafe { OwnedHandle::from_raw_handle(raw) };
    let handle = thread.as_raw_handle();
    if unsafe { GetProcessIdOfThread(handle) != GetCurrentProcessId() } {
        return None;
    }
    let name = unsafe { super::name(handle) };
    background_time(&name, || {
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ok =
            unsafe { GetThreadTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) };
        let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
        (ok != 0).then(|| Times {
            created: ticks(created),
            kernel: ticks(kernel),
            user: ticks(user),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::{Said, line, told};
    use crate::pipeline::DriverWork;
    use std::time::Duration;

    fn radeon() -> DriverWork {
        DriverWork {
            loads: 5_948,
            load_us: 893_100_000,
            slow: 672,
            slow_us: 892_200_000,
            again: 640,
            again_us: 890_000_400,
            again_most_us: 43_217_400,
            compiled: 3_830,
            compiled_us: 608_000_900,
            same: 421,
            differs: 0,
        }
    }

    #[test]
    fn the_launcher_is_told_what_the_driver_made_again() {
        assert_eq!(told(&radeon()), "5948 640 890000 43217 3830 608000");
        assert_eq!(told(&DriverWork::default()), "0 0 0 0 0 0");
    }

    #[test]
    fn the_line_keeps_its_words_and_ends_with_the_drivers_own_calls() {
        let said = line(&Said {
            window: Duration::from_secs(36),
            ticks: 0,
            threads: 8,
            minute: DriverWork::default(),
            longest_us: 0,
            held: false,
            total_ticks: 0,
            total: radeon(),
            since: Duration::from_secs(556),
        });
        let since = said.split("; since the start ").nth(1).unwrap();
        assert!(since.starts_with(
            "(556 s): background threads 0.0 s, from blobs 5948 (672 slow, 892.2 s), without a blob 3830 (608.0 s), "
        ));
        assert!(since.ends_with(
            ", from blobs in 100 ms or more of the driver's own call 640 (890.0 s, the longest 43.2 s) \
             (COROQ_DRIVER_WORK_LOG)"
        ));
    }
}
