//! Indica opt-in test diagnostics (`LARP_INDICA_DIAG=1`).
//!
//! Off by default: a single cached environment check per present. When on, writes a
//! per-present CSV (path from `LARP_INDICA_DIAG_CSV`, optional) and prints a session
//! summary on exit with real frame-time percentiles and 1% / 0.1% low estimates.
//! Runtime-only: never part of shader or pipeline cache identity.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const THRESH_34_US: u64 = 34_000;
const THRESH_50_US: u64 = 50_000;
const THRESH_65_US: u64 = 65_000;
const THRESH_100_US: u64 = 100_000;

struct State {
    started: Instant,
    frames: u64,
    draws_total: u64,
    draws_max: u64,
    intervals_us: Vec<u32>,
    lane_sum_us: [u64; 6],
    lane_max_us: [u64; 6],
    over_34: u64,
    over_50: u64,
    over_65: u64,
    over_100: u64,
    csv: Option<BufWriter<File>>,
    csv_error: bool,
}

static ENABLED: OnceLock<bool> = OnceLock::new();
static STATE: OnceLock<Mutex<Option<State>>> = OnceLock::new();

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "on" | "true" | "yes"
        )
    })
}

pub fn enabled() -> bool {
    *ENABLED.get_or_init(|| env_flag("LARP_INDICA_DIAG") || env_flag("INDICA_DIAG"))
}

fn open_csv() -> (Option<BufWriter<File>>, bool) {
    let Some(path) = std::env::var_os("LARP_INDICA_DIAG_CSV").filter(|p| !p.is_empty()) else {
        return (None, false);
    };
    let path = std::path::PathBuf::from(path);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match File::create(&path) {
        Ok(file) => {
            let mut writer = BufWriter::with_capacity(256 * 1024, file);
            let header = "frame,time_ms,interval_ms,draws,prep_ms,present_ms,thin_wait_ms,reflex_ms,gpu_wait_ms,frame_wait_ms\n";
            if writer.write_all(header.as_bytes()).is_err() {
                return (None, true);
            }
            (Some(writer), false)
        }
        Err(err) => {
            eprintln!("INDICA_DIAG: could not create CSV {}: {err}", path.display());
            (None, true)
        }
    }
}

/// Records one title present. `lanes` order: prep, present, thin_wait, reflex, gpu_wait, frame_wait (microseconds).
pub fn frame(interval_us: u32, draws: u64, lanes: [u64; 6]) {
    if !enabled() {
        return;
    }
    let mut guard = STATE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let state = guard.get_or_insert_with(|| {
        let (csv, csv_error) = open_csv();
        State {
            started: Instant::now(),
            frames: 0,
            draws_total: 0,
            draws_max: 0,
            intervals_us: Vec::with_capacity(4096),
            lane_sum_us: [0; 6],
            lane_max_us: [0; 6],
            over_34: 0,
            over_50: 0,
            over_65: 0,
            over_100: 0,
            csv,
            csv_error,
        }
    });
    let interval = u64::from(interval_us);
    state.frames += 1;
    state.draws_total = state.draws_total.saturating_add(draws);
    state.draws_max = state.draws_max.max(draws);
    state.intervals_us.push(interval_us);
    for i in 0..6 {
        state.lane_sum_us[i] = state.lane_sum_us[i].saturating_add(lanes[i]);
        state.lane_max_us[i] = state.lane_max_us[i].max(lanes[i]);
    }
    if interval >= THRESH_34_US {
        state.over_34 += 1;
    }
    if interval >= THRESH_50_US {
        state.over_50 += 1;
    }
    if interval >= THRESH_65_US {
        state.over_65 += 1;
    }
    if interval >= THRESH_100_US {
        state.over_100 += 1;
    }
    if let Some(csv) = state.csv.as_mut() {
        let _ = writeln!(
            csv,
            "{},{:.3},{:.3},{},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3}",
            state.frames.saturating_sub(1),
            state.started.elapsed().as_secs_f64() * 1000.0,
            interval as f64 / 1000.0,
            draws,
            lanes[0] as f64 / 1000.0,
            lanes[1] as f64 / 1000.0,
            lanes[2] as f64 / 1000.0,
            lanes[3] as f64 / 1000.0,
            lanes[4] as f64 / 1000.0,
            lanes[5] as f64 / 1000.0,
        );
        if state.frames % 60 == 0 {
            let _ = csv.flush();
        }
    }
}

fn percentile(sorted: &[u32], share: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f64 * share).round() as usize;
    sorted[index] as f64 / 1000.0
}

fn low_fps(sorted: &[u32], tail: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f64 * (1.0 - tail)).round() as usize;
    let ms = sorted[index] as f64 / 1000.0;
    if ms > 0.0 { 1000.0 / ms } else { 0.0 }
}

/// Prints the session summary; call when the title's main thread returns.
pub fn summary() {
    let Some(lock) = STATE.get() else { return };
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    let Some(mut state) = guard.take() else { return };
    if let Some(csv) = state.csv.as_mut() {
        let _ = csv.flush();
    }
    let seconds = state.started.elapsed().as_secs_f64().max(0.001);
    let minutes = seconds / 60.0;
    let mut sorted = state.intervals_us.clone();
    sorted.sort_unstable();
    let frames = state.frames.max(1) as f64;
    let mean_fps = state.frames as f64 / seconds;
    let mean_ms = sorted.iter().map(|&v| f64::from(v)).sum::<f64>() / frames / 1000.0;
    let p50 = percentile(&sorted, 0.50);
    let p95 = percentile(&sorted, 0.95);
    let p99 = percentile(&sorted, 0.99);
    let p999 = percentile(&sorted, 0.999);
    let max_ms = sorted.last().copied().unwrap_or(0) as f64 / 1000.0;
    let low1 = low_fps(&sorted, 0.01);
    let low01 = low_fps(&sorted, 0.001);
    let avg = |i: usize| state.lane_sum_us[i] as f64 / frames / 1000.0;
    let max = |i: usize| state.lane_max_us[i] as f64 / 1000.0;
    eprintln!(
        "INDICA_DIAG summary: seconds={seconds:.1} frames={} fps_mean={mean_fps:.2} ms_mean={mean_ms:.3} \
p50_ms={p50:.3} p95_ms={p95:.3} p99_ms={p99:.3} p99.9_ms={p999:.3} max_ms={max_ms:.1} \
low1_fps={low1:.2} low0.1_fps={low01:.2} \
over34={} over34_per_min={:.2} over50={} over50_per_min={:.2} over65={} over65_per_min={:.2} over100={} over100_per_min={:.2} \
draws_mean={:.0} draws_max={} \
avg_ms[prep={:.2} present={:.2} thin_wait={:.2} reflex={:.2} gpu_wait={:.2} frame_wait={:.2}] \
max_ms[prep={:.1} present={:.1} thin_wait={:.1} reflex={:.1} gpu_wait={:.1} frame_wait={:.1}] csv_error={}",
        state.frames,
        state.over_34,
        state.over_34 as f64 / minutes,
        state.over_50,
        state.over_50 as f64 / minutes,
        state.over_65,
        state.over_65 as f64 / minutes,
        state.over_100,
        state.over_100 as f64 / minutes,
        state.draws_total as f64 / frames,
        state.draws_max,
        avg(0),
        avg(1),
        avg(2),
        avg(3),
        avg(4),
        avg(5),
        max(0),
        max(1),
        max(2),
        max(3),
        max(4),
        max(5),
        state.csv_error,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_and_lows_use_sorted_intervals() {
        let mut v = vec![33_300u32; 99];
        v.push(50_000);
        v.sort_unstable();
        assert!((percentile(&v, 0.5) - 33.3).abs() < 0.01);
        assert!((percentile(&v, 0.99) - 33.3).abs() < 0.01);
        assert!((percentile(&v, 1.0) - 50.0).abs() < 0.01);
        assert!(low_fps(&v, 0.001) > 19.0 && low_fps(&v, 0.001) < 21.0);
    }

    #[test]
    fn flag_parser_accepts_common_truthy_values() {
        for v in ["1", "on", "TRUE", "yes"] {
            assert!(matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"));
        }
        for v in ["0", "off", "false", "no", ""] {
            assert!(!matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"));
        }
    }
}
