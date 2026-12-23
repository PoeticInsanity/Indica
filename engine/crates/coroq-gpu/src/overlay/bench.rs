// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod card;
pub(crate) mod drain;
pub(crate) mod flicker;
#[cfg(any(test, feature = "overlay-shot"))]
pub(super) mod given;
pub(crate) mod jpeg;
mod pipelines;
mod run;
pub(crate) mod shots;

pub(super) use card::record;

use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::panel::draw::DrawList;
pub(in crate::overlay) use run::Phase;
pub(in crate::overlay) use run::Place;
pub(in crate::overlay) use run::Results;
use run::{Frame, Run};

const READ_EVERY: Duration = Duration::from_secs(1);
const EVERY: Duration = Duration::from_millis(200);
const CARD_FOR: Duration = Duration::from_secs(10);
const RISE: Duration = Duration::from_millis(160);
const FALL: Duration = Duration::from_millis(220);
const STEP: Duration = Duration::from_millis(16);
const ZONES: [f64; 6] = [60.0, 60.0, 60.0, 51.0, 46.0, 172.0];

pub(super) fn run_dir() -> Option<PathBuf> {
    std::env::var_os("BENCHMARK_RUN_DIR").filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let off = |k: &str| std::env::var(k).is_ok_and(|v| v.trim() == "0");
        let pure = std::env::var_os("BENCHMARK_FRAME_FILE").is_some_and(|v| !v.is_empty()) || off("COROQ_PERF_OVERLAY");
        let on = run_dir().is_some() && !pure && !off("COROQ_BENCH_OVERLAY");
        if run_dir().is_some() {
            tracing::info!(on, pure, "benchmark overlay: a VIrage measure runs");
        }
        on
    })
}

static STARTED: OnceLock<()> = OnceLock::new();
static FEEDING: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static INCOMING: Mutex<Vec<(i64, usize, bool)>> = Mutex::new(Vec::new());
static HZ: AtomicI64 = AtomicI64::new(0);
static FLIGHT_NS: AtomicI64 = AtomicI64::new(0);

#[cfg(test)]
static A_FLIGHT: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
pub(crate) fn a_flight_for_test() {
    A_FLIGHT.store(true, Ordering::Relaxed);
}

pub(crate) fn flight_second() -> Option<i64> {
    #[cfg(test)]
    if A_FLIGHT.load(Ordering::Relaxed) {
        return Some(0);
    }
    let start = FLIGHT_NS.load(Ordering::Relaxed);
    if start == 0 || !ACTIVE.load(Ordering::Relaxed) {
        return None;
    }
    let elapsed = now_ns() - start;
    (elapsed >= 0).then_some(elapsed / 1_000_000_000)
}

static MEASURED: Mutex<Option<(usize, i64)>> = Mutex::new(None);

pub(crate) fn second_over(zone: u32) -> Option<i64> {
    let (over, flight) = (*MEASURED.lock().unwrap_or_else(|e| e.into_inner()))?;
    (over == zone as usize).then(|| (now_ns() - flight).div_euclid(1_000_000_000))
}

pub(crate) fn zone_in_flight() -> Option<usize> {
    let (zone, flight) = (*MEASURED.lock().unwrap_or_else(|e| e.into_inner()))?;
    (now_ns() >= flight).then_some(zone)
}

static LOOK: Mutex<Option<Arc<Look>>> = Mutex::new(None);
static REVISION: AtomicU64 = AtomicU64::new(0);
static OUTPUT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn frame() {
    static PIPES: OnceLock<()> = OnceLock::new();
    PIPES.get_or_init(|| {
        if let Some(dir) = run_dir() {
            pipelines::start(dir);
            shots::start();
        }
    });
    if !enabled() {
        return;
    }
    STARTED.get_or_init(|| {
        if let Err(e) = std::thread::Builder::new().name("coroq-bench".into()).spawn(watch) {
            tracing::warn!(error = %e, "benchmark overlay: no thread, not shown");
        }
    });
}

pub(crate) fn presented(ticks: i64, swap_chain: usize, generated: bool, hz: i64) {
    if !FEEDING.load(Ordering::Relaxed) {
        return;
    }
    HZ.store(hz, Ordering::Relaxed);
    INCOMING.lock().unwrap_or_else(|e| e.into_inner()).push((ticks, swap_chain, generated));
}

pub(in crate::overlay) fn look() -> Option<Arc<Look>> {
    LOOK.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(in crate::overlay) fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}

pub(in crate::overlay) fn apart() -> bool {
    !super::perf::advanced() || look().is_some_and(|look| look.results.is_some())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::overlay) enum Ask {
    Camera,
    FirstScreens,
    Dialog,
    Other,
}

fn ask_of(text: &str) -> Option<Ask> {
    let after = &text[text.find("\"notice\"")? + "\"notice\"".len()..];
    let after = after.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let word = &after[..after.find('"')?];
    match word {
        "move_camera" => Some(Ask::Camera),
        "wait_first_screens" => Some(Ask::FirstScreens),
        "wait_dialog" => Some(Ask::Dialog),
        w if w.starts_with("wait_") => Some(Ask::Other),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::overlay) struct Said {
    pub title: String,
    pub run: String,
    pub config: String,
    pub loading: String,
    pub warmup: String,
    pub day: String,
    pub night: String,
    pub done: String,
    pub left: String,
    pub fps: String,
    pub rendered: String,
    pub low: String,
    pub saved: String,
    pub incomplete: String,
    pub camera: String,
    pub first_screens: String,
    pub dialog: String,
    pub waiting: String,
}

pub(in crate::overlay) fn said() -> Said {
    said_with(super::perf::translated)
}

pub(in crate::overlay) fn said_with(t: impl Fn(&str) -> String) -> Said {
    Said {
        title: t("bench.title"),
        run: t("bench.run"),
        config: t("bench.config"),
        loading: t("bench.phase.loading"),
        warmup: t("bench.phase.warmup"),
        day: t("bench.day"),
        night: t("bench.night"),
        done: t("bench.phase.done"),
        left: t("bench.left"),
        fps: t("panel.fps_unit"),
        rendered: t("bench.rendered"),
        low: t("panel.adv.pacing.1"),
        saved: t("bench.saved"),
        incomplete: t("bench.incomplete"),
        camera: t("bench.wait_camera"),
        first_screens: t("bench.wait_first_screens"),
        dialog: t("bench.wait_dialog"),
        waiting: t("bench.wait_player"),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::overlay) struct Look {
    pub place: Option<Arc<Place>>,
    pub round: usize,
    pub rounds: usize,
    pub config: usize,
    pub configs: usize,
    pub warmup_pass: bool,
    pub asked: Option<Ask>,
    pub phase: Phase,
    pub left: Option<f64>,
    pub progress: f32,
    pub results: Option<Results>,
    pub card: f32,
    pub said: Said,
}

#[cfg(feature = "overlay-shot")]
pub(super) fn capture(stage: given::Stage, place: &str) {
    *LOOK.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(given::look(stage, said(), place)));
    REVISION.fetch_add(1, Ordering::Release);
    super::set_shown(super::Place::Bench, apart());
}

#[cfg(feature = "overlay-shot")]
pub(super) fn settled() -> bool {
    card::settled()
}

fn plan(dir: &std::path::Path) -> (Vec<run::Pass>, Vec<Arc<Place>>, Option<run::Times>, Option<(usize, usize)>) {
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
    let text = read("bench-plan.json");
    let compare = text.as_deref().and_then(run::compare);
    let places = text.as_deref().map_or_else(Vec::new, run::places);
    for place in &places {
        super::menu::font::ask(&place.name);
    }
    let times = read("bench-time.json").and_then(|t| run::times(&t));
    let seconds = |i: usize, zone: usize| {
        std::env::var(format!("BENCHMARK_P{i}_SCENARIO_SECONDS"))
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|s| *s > 0.0)
            .unwrap_or_else(|| ZONES.get(zone.wrapping_sub(1)).copied().unwrap_or(60.0))
    };
    let passes: Vec<run::Pass> = match text.as_deref().and_then(run::plan) {
        Some(planned) => planned
            .into_iter()
            .enumerate()
            .map(|(i, (zone, warmup, round))| run::Pass { zone, warmup, round, seconds: seconds(i + 1, zone) })
            .collect(),
        None => {
            let count = std::env::var("BENCHMARK_PASS_COUNT")
                .ok()
                .and_then(|v| v.trim().parse::<usize>().ok())
                .filter(|&n| (1..=32).contains(&n))
                .unwrap_or(ZONES.len());
            (1..=count).map(|i| run::Pass { zone: i, warmup: false, round: 1, seconds: seconds(i, i) }).collect()
        }
    };
    tracing::info!(
        passes = passes.len(),
        warm_up = passes.iter().filter(|p| p.warmup).count(),
        runs = passes.iter().map(|p| p.round).max().unwrap_or(1),
        places = places.len(),
        clock = times.is_some(),
        config = compare.map_or(0, |c| c.0),
        configs = compare.map_or(0, |c| c.1),
        "benchmark overlay: the run's plan"
    );
    (passes, places, times, compare)
}

fn now_ns() -> i64 {
    use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    let (mut ticks, mut hz) = (0i64, 0i64);
    unsafe {
        QueryPerformanceCounter(&mut ticks);
        QueryPerformanceFrequency(&mut hz);
    }
    run::to_ns(ticks, hz)
}

fn new_lines(path: &std::path::Path, offset: &mut u64, partial: &mut String) -> Vec<String> {
    let Ok(mut file) = std::fs::File::open(path) else { return Vec::new() };
    let Ok(len) = file.metadata().map(|m| m.len()) else { return Vec::new() };
    if len < *offset {
        *offset = 0;
        partial.clear();
    }
    if len == *offset || file.seek(SeekFrom::Start(*offset)).is_err() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    *offset += bytes.len() as u64;
    partial.push_str(&String::from_utf8_lossy(&bytes));
    let Some(end) = partial.rfind('\n') else { return Vec::new() };
    let lines = partial[..end].lines().map(str::to_owned).collect();
    partial.drain(..=end);
    lines
}

fn asked(dir: &std::path::Path) -> Option<Ask> {
    std::fs::read_to_string(dir.join("bench-notice.json")).ok().as_deref().and_then(ask_of)
}

fn watch() {
    let Some(dir) = run_dir() else { return };
    let path = dir.join("scenario.jsonl");
    let (passes, places, times, compare) = plan(&dir);
    let mut run = Run::new(passes, times);
    let mut drain = drain::Watch::start(&run);
    let (mut offset, mut partial) = (0u64, String::new());
    let mut frames: Vec<Frame> = Vec::new();
    let mut chains: Vec<usize> = Vec::new();
    let mut newest = 0i64;
    let mut results: Option<Results> = None;
    let (mut card_at, mut flown_at): (Option<Instant>, Option<Instant>) = (None, None);
    let mut words = said();
    let mut words_at = Instant::now();
    let mut shown = false;
    let mut cost = (Duration::ZERO, 0u32, Instant::now());
    let mut read_at: Option<Instant> = None;
    let mut ask: Option<Ask> = None;
    let mut compiled_at: Option<u64> = None;
    let mut last: Option<Arc<Look>> = None;
    let mut laid_from: card::LaidFrom = None;
    let mut layout = DrawList::new();
    loop {
        let moving = card_at.is_some_and(|at| at.elapsed() < RISE || at.elapsed() + FALL + EVERY > CARD_FOR);
        std::thread::sleep(if moving { STEP } else { EVERY });
        let began = Instant::now();
        if read_at.is_none_or(|at| at.elapsed() >= READ_EVERY) {
            read_at = Some(began);
            for line in new_lines(&path, &mut offset, &mut partial) {
                if let Some(e) = run::event(&line) {
                    run.push(&e);
                    flicker::event(&run, &e);
                    if let Some(watch) = &mut drain {
                        watch.transition(&run);
                    }
                    if matches!(e.kind.as_str(), "phase" | "finish") {
                        *MEASURED.lock().unwrap_or_else(|e| e.into_inner()) =
                            e.flight_from().filter(|_| !run.warmup_pass).map(|flight| (run.zone, flight));
                    }
                    if e.kind == "phase" {
                        FLIGHT_NS
                            .store(if e.name == "flight" { e.ns } else { 0 }, Ordering::Relaxed);
                        crate::diag::stall::bench_phase(run.zone, &e.name);
                        let measured = e.name == "flight" && !run.warmup_pass;
                        coroq_base::cpu_phase::set(measured.then_some(run.zone as u32));
                    }
                    if compiled_at.is_none() && e.kind == "phase" && e.name == "flight" && !run.warmup_pass {
                        compiled_at = Some(crate::pipeline::compiled_total());
                    }
                    if e.kind != "checkpoint" {
                        tracing::info!(zone = run.zone, "benchmark overlay: {} {}", e.kind, e.name);
                    }
                }
            }
            let was = ask;
            ask = asked(&dir).filter(|a| !run.failed && run.finished.is_none() && (*a != Ask::Camera || !run.anchored));
            if ask != was && let Some(a) = ask {
                tracing::info!("benchmark overlay: the launcher asks the player ({a:?}); the overlay says so");
            }
        }
        if let Some(watch) = &mut drain {
            watch.poll();
        }
        let camera = ask == Some(Ask::Camera);
        if (run.events > 0 || camera) && !FEEDING.load(Ordering::Relaxed) {
            FEEDING.store(true, Ordering::Release);
            ACTIVE.store(true, Ordering::Release);
            if camera {
                tracing::info!("benchmark overlay: the plugin waits for the camera to move; the overlay says so");
            }
            tracing::info!(zones = run.zones, seconds = run.total(), "benchmark overlay: the measure began, its panel takes the performance panel's place");
        }
        if !FEEDING.load(Ordering::Relaxed) {
            continue;
        }
        let incoming = std::mem::take(&mut *INCOMING.lock().unwrap_or_else(|e| e.into_inner()));
        let hz = HZ.load(Ordering::Relaxed);
        for (ticks, swap_chain, generated) in incoming {
            let chain = match chains.iter().position(|&c| c == swap_chain) {
                Some(i) => i,
                None => {
                    chains.push(swap_chain);
                    chains.len() - 1
                }
            } as u32;
            frames.push(Frame { ticks, chain, generated });
            newest = newest.max(run::to_ns(ticks, hz));
        }
        if results.is_none() && (run.flown() || run.finished.is_some() || run.failed) {
            let end = run.windows.last().map_or(0, |w| w.2);
            let waited = flown_at.get_or_insert_with(Instant::now).elapsed();
            let ended = run.finished.is_some() || run.failed || waited >= Duration::from_secs(3);
            if ended && (newest >= end || waited >= Duration::from_millis(1500)) {
                let r = run::compute_series(&run, &frames, hz);
                match (&r.overall, r.mean(), r.slowest()) {
                    (Some(o), Some(mean), slowest) => tracing::info!(
                        complete = r.complete,
                        series = ?r.series,
                        "benchmark overlay: results: {mean:.2} fps ({}), p95 {:.2} ms, p99 {:.2} ms, {} frames; slowest zone {:?}",
                        if r.series.is_some() { "mean of the runs" } else { "mean of the zones" },
                        o.p95,
                        o.p99,
                        o.samples,
                        slowest
                    ),
                    _ => tracing::info!(complete = r.complete, frames = frames.len(), "benchmark overlay: no results (no frame in the flights)"),
                }
                results = Some(r);
                if let Some(watch) = &mut drain {
                    watch.stop();
                }
                card_at = Some(Instant::now());
                if let Some(at) = compiled_at {
                    let compiled = crate::pipeline::compiled_total().saturating_sub(at);
                    tracing::info!(compiled, "benchmark overlay: pipelines the driver compiled during the flights");
                }
            }
        }
        if words_at.elapsed() >= Duration::from_secs(2) {
            (words, words_at) = (said(), Instant::now());
        }
        let card = card_at.map_or(1.0, |at| {
            let left = CARD_FOR.saturating_sub(at.elapsed());
            (at.elapsed().as_secs_f32() / RISE.as_secs_f32()).min(left.as_secs_f32() / FALL.as_secs_f32()).min(1.0)
        });
        if card_at.is_some_and(|at| at.elapsed() >= CARD_FOR) {
            ACTIVE.store(false, Ordering::Release);
            FEEDING.store(false, Ordering::Release);
            super::set_shown(super::Place::Bench, false);
            tracing::info!("benchmark overlay: the results card has shown, the overlay is gone");
            return;
        }
        let total = run.total().max(1.0);
        let left = run.seconds_left(now_ns()).map(f64::round);
        let look = Look {
            place: run.zone.checked_sub(1).and_then(|at| places.get(at)).cloned(),
            round: run.round,
            rounds: run.rounds,
            config: compare.map_or(0, |c| c.0),
            configs: compare.map_or(0, |c| c.1),
            warmup_pass: run.warmup_pass,
            asked: ask,
            phase: run.phase,
            left,
            progress: left.map_or(0.0, |l| (1.0 - l / total) as f32).clamp(0.0, 1.0),
            results: results.clone(),
            card,
            said: words.clone(),
        };
        if last.as_deref() != Some(&look) {
            let look = Arc::new(look);
            let old = LOOK.lock().unwrap_or_else(|e| e.into_inner()).replace(look.clone());
            drop(old);
            REVISION.fetch_add(1, Ordering::Release);
            last = Some(look);
        }
        card::prepare(&mut laid_from, &mut layout, last.as_ref());
        let visible = super::perf::visible() && last.as_deref().is_some_and(card::shows);
        if visible != shown {
            shown = visible;
            super::set_shown(super::Place::Bench, visible);
        }
        cost.0 += began.elapsed();
        cost.1 += 1;
        if cost.2.elapsed() >= Duration::from_secs(30) {
            tracing::info!(
                rounds = cost.1,
                presents_drawn = card::DRAWN.swap(0, Ordering::Relaxed),
                frames = frames.len(),
                "benchmark overlay: its thread took {:.3} ms a round on average",
                cost.0.as_secs_f64() * 1000.0 / f64::from(cost.1.max(1))
            );
            cost = (Duration::ZERO, 0, Instant::now());
        }
    }
}

pub(in crate::overlay) fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::{MEASURED, now_ns, zone_in_flight};

    #[test]
    fn a_zone_is_in_flight_from_the_start_of_its_flight_to_the_next_event() {
        let known = |flight| {
            *MEASURED.lock().unwrap_or_else(|e| e.into_inner()) = flight;
            zone_in_flight()
        };
        let (second, now) = (1_000_000_000, now_ns());
        assert_eq!(known(Some((3, now + 60 * second))), None, "still in its warm-up");
        assert_eq!(known(Some((3, now - second))), Some(3));
        assert_eq!(known(None), None);
    }
}
