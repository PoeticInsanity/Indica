// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};

use super::DRAWS;

pub(super) const SHORT: &str = "draws: runs too short to time one by one, together";
const NO_PIXELS: &str = "draws without a pixel program";

const FIRST_TIMED: u64 = 8;
const ONE_IN: u64 = 16;
const LONG_US: f64 = 10.0;
const SHOWN: usize = 120;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Runs {
    seen: u64,
    timed: u64,
    calls: u64,
    ticks: u64,
    long: bool,
}

impl Runs {
    fn next(&mut self) -> bool {
        let timed = self.long || self.seen < FIRST_TIMED || self.seen % ONE_IN == 0;
        self.seen += 1;
        timed
    }

    fn read(&mut self, ticks: u64, calls: u32, long: u64) {
        self.timed += 1;
        self.calls += u64::from(calls);
        self.ticks += ticks;
        self.long = self.timed < FIRST_TIMED || self.ticks >= long * self.timed;
    }

    fn ticks(&self) -> f64 {
        self.ticks as f64 / self.timed.max(1) as f64 * self.seen as f64
    }
}

#[derive(Default)]
struct Programs {
    by_pipeline: HashMap<u64, &'static str>,
    by_text: HashMap<&'static str, &'static str>,
    runs: HashMap<(usize, usize), (&'static str, &'static str, Runs)>,
}

static PROGRAMS: Mutex<Option<Programs>> = Mutex::new(None);

fn programs() -> MutexGuard<'static, Option<Programs>> {
    PROGRAMS.lock().unwrap_or_else(|e| e.into_inner())
}

fn of_pixels(pipeline: &str) -> &str {
    let last = pipeline.strip_prefix(DRAWS).unwrap_or(pipeline).rsplit(" + ").next().unwrap_or(pipeline);
    if last.starts_with("pixel ") || last.contains("[pixel ") { last } else { NO_PIXELS }
}

impl Programs {
    fn program(&mut self, pipeline: u64, name: impl FnOnce() -> Cow<'static, str>) -> &'static str {
        if let Some(&program) = self.by_pipeline.get(&pipeline) {
            return program;
        }
        let name = name();
        let text = of_pixels(&name);
        let program = match self.by_text.get(text) {
            Some(&program) => program,
            None => {
                let program: &'static str = Box::leak(text.to_owned().into_boxed_str());
                self.by_text.insert(program, program);
                program
            }
        };
        self.by_pipeline.insert(pipeline, program);
        program
    }

    fn runs(&mut self, pass: &'static str, program: &'static str) -> &mut Runs {
        &mut self.runs.entry((pass.as_ptr() as usize, program.as_ptr() as usize)).or_insert((pass, program, Runs::default())).2
    }

    fn take(&mut self) -> Vec<(&'static str, &'static str, Runs)> {
        self.by_pipeline.clear();
        self.runs.drain().map(|(_, runs)| runs).collect()
    }
}

pub(super) fn program(pipeline: u64, name: impl FnOnce() -> Cow<'static, str>) -> &'static str {
    programs().get_or_insert_with(Default::default).program(pipeline, name)
}

pub(super) fn timed(pass: &'static str, program: &'static str) -> bool {
    programs().get_or_insert_with(Default::default).runs(pass, program).next()
}

fn long_us() -> f64 {
    static US: OnceLock<f64> = OnceLock::new();
    *US.get_or_init(|| {
        let asked = std::env::var("COROQ_GPU_PROFILE_US").ok().and_then(|v| v.trim().parse::<f64>().ok());
        asked.filter(|us| us.is_finite() && *us >= 0.0).unwrap_or(LONG_US)
    })
}

pub(super) fn read(runs: impl Iterator<Item = (&'static str, &'static str, u32, u64)>, hz: u64) {
    let long = (long_us() * hz as f64 / 1e6) as u64;
    let mut programs = programs();
    let programs = programs.get_or_insert_with(Default::default);
    for (pass, program, calls, ticks) in runs {
        programs.runs(pass, program).read(ticks, calls, long);
    }
}

fn text(mut runs: Vec<(&'static str, &'static str, Runs)>, hz: u64, frames: f64) -> String {
    let ms = |ticks: f64| ticks * 1e3 / hz.max(1) as f64;
    let sum = |of: &dyn Fn(&Runs) -> f64| runs.iter().map(|(_, _, r)| of(r)).sum::<f64>();
    let head = format!(
        "{:.3} ms in {:.1} runs of draws, of them {:.3} ms in {:.1} timed",
        ms(sum(&Runs::ticks)) / frames,
        sum(&|r| r.seen as f64) / frames,
        ms(sum(&|r| r.ticks as f64)) / frames,
        sum(&|r| r.timed as f64) / frames,
    );
    runs.sort_by(|a, b| b.2.ticks().total_cmp(&a.2.ticks()).then_with(|| (a.1, a.0).cmp(&(b.1, b.0))));
    let left = runs.iter().skip(SHOWN).fold(0.0, |left, run| left + run.2.ticks());
    let rows: Vec<String> = runs
        .iter()
        .take(SHOWN)
        .map(|(pass, program, r)| {
            let timed = r.timed.max(1) as f64;
            format!(
                "{:.3} ms ({:.1} runs, {:.1} draws in one, {:.1} us each, {:.0} % timed) {program} in {pass}",
                ms(r.ticks()) / frames,
                r.seen as f64 / frames,
                r.calls as f64 / timed,
                ms(r.ticks as f64) * 1e3 / timed,
                r.timed as f64 * 100.0 / r.seen.max(1) as f64,
            )
        })
        .collect();
    format!("{head} => {}; {:.3} ms in {} more", rows.join(" | "), ms(left) / frames, runs.len().saturating_sub(SHOWN))
}

pub(super) fn line(hz: u64, frames: f64) -> String {
    text(programs().as_mut().map(Programs::take).unwrap_or_default(), hz, frames)
}

pub(super) fn rule() -> String {
    format!(
        "draws marked where their pixel program, their targets or the title's phase change, each run of draws timed when the runs \
         of its program last {} us or more on average (COROQ_GPU_PROFILE_US), else one in {ONE_IN} and the others together; \
         dispatches where their program changes",
        long_us()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_run_is_always_timed_and_a_short_one_now_and_then() {
        for (ticks, expected) in [(50, 160), (9, 8 + 9)] {
            let mut runs = Runs::default();
            for _ in 0..160 {
                if runs.next() {
                    runs.read(ticks, 3, 10);
                }
            }
            assert_eq!((runs.seen, runs.timed, runs.calls), (160, expected, 3 * expected), "{ticks} ticks a run");
            assert_eq!(runs.ticks(), 160.0 * ticks as f64);
        }
    }

    #[test]
    fn a_program_is_the_pixel_program_of_its_pipelines() {
        let mut programs = Programs::default();
        let mut of = |pipeline, name: &'static str| programs.program(pipeline, || Cow::Borrowed(name));
        let first = of(1, "draws: vertex 00aa + pixel 00bb");
        assert_eq!(first, "pixel 00bb");
        assert_eq!(first.as_ptr(), of(2, "draws: MS_Any [mesh 00cc] + pixel 00bb").as_ptr());
        assert_eq!(first.as_ptr(), of(1, "draws: vertex 00aa + pixel 00ff").as_ptr(), "a pipeline keeps its first name");
        assert_eq!(of(3, "draws: vertex 00aa + deferred:PS_Any [pixel 00dd]"), "deferred:PS_Any [pixel 00dd]");
        assert_eq!(of(4, "draws: vertex 00aa"), NO_PIXELS);
        assert_eq!(of(5, "draws"), NO_PIXELS);
    }

    #[test]
    fn a_line_gives_each_program_the_time_of_all_its_runs() {
        let runs = |seen, timed, calls, ticks| Runs { seen, timed, calls, ticks, long: false };
        let made = vec![("depth", "ps 01", runs(32, 2, 6, 400)), ("lit", "ps 02", runs(4, 4, 40, 8_000))];
        assert_eq!(
            text(made, 1_000_000, 2.0),
            "7.200 ms in 18.0 runs of draws, of them 4.200 ms in 3.0 timed => 4.000 ms (2.0 runs, 10.0 draws in one, 2000.0 us \
             each, 100 % timed) ps 02 in lit | 3.200 ms (16.0 runs, 3.0 draws in one, 200.0 us each, 6 % timed) ps 01 in depth; \
             0.000 ms in 0 more"
        );
    }
}
