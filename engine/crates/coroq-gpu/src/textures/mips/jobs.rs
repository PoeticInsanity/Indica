// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Job {
    pub textures: u32,
    pub dropped: u32,
    pub dropping: Duration,
    pub whole: Duration,
}

#[derive(Default)]
struct Jobs {
    jobs: u64,
    textures: u64,
    dropped: u64,
    dropping: Duration,
    whole: Duration,
    longest: Job,
}

impl Jobs {
    fn add(&mut self, job: Job) {
        self.jobs += 1;
        self.textures += u64::from(job.textures);
        self.dropped += u64::from(job.dropped);
        self.dropping += job.dropping;
        self.whole += job.whole;
        if job.whole > self.longest.whole {
            self.longest = job;
        }
    }

    fn line(&self) -> String {
        let ms = |time: Duration| time.as_secs_f64() * 1e3;
        format!(
            "texture jobs of the title since the last line: {}, {} textures ({} give levels back), {:.1} ms on its thread \
             ({:.1} of it for the levels given back), the longest {:.1} ms with {} textures ({} give levels back: {:.1} ms)",
            self.jobs,
            self.textures,
            self.dropped,
            ms(self.whole),
            ms(self.dropping),
            ms(self.longest.whole),
            self.longest.textures,
            self.longest.dropped,
            ms(self.longest.dropping)
        )
    }
}

static JOBS: Mutex<Option<(Instant, Jobs)>> = Mutex::new(None);

pub fn job(job: Job) {
    let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
    jobs.get_or_insert_with(|| (Instant::now(), Jobs::default())).1.add(job);
}

pub(super) fn report() {
    let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
    let due = jobs.take_if(|(since, jobs)| jobs.textures != 0 && since.elapsed() >= Duration::from_secs(30));
    drop(jobs);
    if let Some((_, jobs)) = due {
        tracing::info!("{}", jobs.line());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_adds_the_jobs_up_and_shows_the_longest() {
        let job = |textures, dropped, dropping, whole| Job {
            textures,
            dropped,
            dropping: Duration::from_micros(dropping),
            whole: Duration::from_micros(whole),
        };
        let mut jobs = Jobs::default();
        [job(56, 20, 100, 400), job(512, 384, 5_200, 9_800), job(0, 0, 0, 0)].into_iter().for_each(|job| jobs.add(job));
        assert_eq!(
            jobs.line(),
            "texture jobs of the title since the last line: 3, 568 textures (404 give levels back), 10.2 ms on its thread \
             (5.3 of it for the levels given back), the longest 9.8 ms with 512 textures (384 give levels back: 5.2 ms)"
        );
    }
}
