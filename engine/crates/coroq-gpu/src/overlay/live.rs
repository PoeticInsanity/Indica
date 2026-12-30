// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Mutex, OnceLock};

use super::limiter::Limit;
use super::panel::pacing;
use super::panel::rates::rates;
use super::panel::system::Upscaler;
use super::perf::Timing;
use super::upscaling::Upscaling;
use crate::device::console::Console;
use crate::presentation::framegen::{automatic, dlssfg};
use crate::presentation::upscale::dlss;

mod panel;

const MOST_CHARS: usize = 160;
const MODES: [&str; 5] = ["dlaa", "quality", "balanced", "performance", "ultra-performance"];

static FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
static WAKE: OnceLock<Option<SyncSender<()>>> = OnceLock::new();
static ENDED: Mutex<bool> = Mutex::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);

fn file() -> Option<&'static PathBuf> {
    FILE.get_or_init(|| {
        let p = PathBuf::from(std::env::var_os("COROQ_LIVE_FILE").filter(|p| !p.is_empty())?);
        p.is_absolute().then_some(p)
    })
    .as_ref()
}

pub(crate) fn second() {
    let Some(path) = file() else { return };
    if let Some(wake) = WAKE.get_or_init(|| start(path)) {
        let _ = wake.try_send(());
    }
}

pub(crate) fn end() {
    let Some(path) = FILE.get().and_then(Option::as_ref) else { return };
    let mut ended = ENDED.lock().unwrap_or_else(|e| e.into_inner());
    *ended = true;
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(beside(path));
}

fn start(path: &'static Path) -> Option<SyncSender<()>> {
    let (send, receive) = sync_channel(1);
    match std::thread::Builder::new().name("coroq-live".into()).spawn(move || run(path, &receive)) {
        Ok(_) => {
            tracing::info!(file = %path.display(), "live figures: written about once a second (COROQ_LIVE_FILE)");
            Some(send)
        }
        Err(e) => {
            tracing::warn!(error = %e, "live figures: no thread, the live file is not written");
            None
        }
    }
}

fn beside(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    PathBuf::from(name)
}

fn run(path: &Path, wake: &Receiver<()>) {
    let staged = beside(path);
    let mut reader = Reader::default();
    let mut watch = panel::Watch::beside(path);
    while wake.recv().is_ok() {
        let at_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let text = reader.read().json(at_ms, std::process::id(), watch.panel().as_deref());
        publish(path, &staged, &text);
    }
}

fn publish(path: &Path, staged: &Path, text: &str) {
    let ended = ENDED.lock().unwrap_or_else(|e| e.into_inner());
    if *ended {
        return;
    }
    let written = std::fs::write(staged, text).and_then(|()| std::fs::rename(staged, path));
    drop(ended);
    if let Err(e) = written
        && !FAILED.swap(true, Ordering::Relaxed)
    {
        tracing::info!(file = %path.display(), error = %e, "live figures: the live file not written (said once)");
    }
}

#[derive(Default)]
struct Reader {
    evaluated: [u64; 3],
    window: Vec<f32>,
}

impl Reader {
    fn read(&mut self) -> Snapshot {
        let limit = super::limiter::current();
        let Timing { fps: rendered, displayed, frame_ms: title_ms, cpu_ms, gpu_ms, .. } = super::perf::timing();
        super::perf::window(&mut self.window);
        let low1 = pacing::summary(&mut self.window, super::perf::unified_metrics()).and_then(|p| p.low1);
        let generated = dlssfg::generated_each();
        let generating = dlssfg::running().filter(|_| generated > 0);
        let r = rates(rendered, displayed, generating.map(|_| generated));
        let counted = |v: f32| (v.is_finite() && v > 0.0).then_some(v);
        let vram = crate::memory::card_budget::panel_figures().map(|(f, _)| f.shown());
        let [made, loaded, making, _] = crate::pipeline::host_counts();
        let pending = crate::pipeline::waited_for();
        let scene = crate::diag::capture::scene_shown();
        let upscaling = Upscaling::sample(&mut self.evaluated);
        let sizes = upscaling.render().map(|(s, _)| s);
        let (upscaler, mode) = upscaler_and_mode(upscaling, scene);
        let frame_generation = match generating {
            Some(g) => Some(format!("{} {}x", g.word(), generated + 1)),
            None if automatic::suspension().is_some() => Some("suspended".to_owned()),
            None if scene => Some("off".to_owned()),
            None => None,
        };
        Snapshot {
            fps: r.headline,
            displayed_fps: counted(displayed),
            rendered_fps: counted(rendered),
            frame_ms: r.headline.and_then(|_| counted(r.headline_ms(title_ms))),
            low1_fps: low1.map(|low| low * r.each()),
            cpu_ms,
            gpu_ms,
            gpu_busy_percent: gpu_busy(),
            limited_by: limit_word(limit),
            vram_used_mb: vram.map(|(used, _)| used >> 20),
            vram_budget_mb: vram.map(|(_, budget)| budget >> 20).filter(|&mb| mb > 0),
            ram_private_mb: private_bytes().map(|bytes| bytes >> 20),
            compiling: pending > 0 || (super::perf::unified_metrics() && making > 0),
            pending: Some(pending),
            compiled: Some(made + loaded),
            upscaler,
            mode,
            render: sizes.map(|[w, h, _, _]| [w, h]),
            output: sizes.map(|[_, _, w, h]| [w, h]).or_else(crate::presentation::display::title_output),
            frame_generation,
            chain: scene.then(|| dlss::chain::now().panel("game", "player", "Console TAA")),
            console: Some(match crate::device::console::current() {
                Console::SeriesX => "series-x",
                Console::SeriesS => "series-s",
            }),
        }
    }
}

fn gpu_busy() -> Option<f32> {
    let sensor = super::panel::system::latest()
        .and_then(|s| s.gpu_busy)
        .map(|v| v as f32)
        .filter(|&v| v <= 100.0);
    let [_, _, clock] = super::perf::per_second();
    let shown = if super::perf::unified_metrics() { sensor } else { sensor.or(clock) };
    shown.or_else(|| super::limiter::busy().map(|b| (b * 100.0).clamp(0.0, 100.0)))
}

fn private_bytes() -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
    let read = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), c.cb) } != 0;
    read.then_some(c.PrivateUsage as u64)
}

fn limit_word(limit: Option<Limit>) -> &'static str {
    match limit {
        Some(Limit::Cpu | Limit::Shaders) => "cpu",
        Some(Limit::Gpu) => "gpu",
        Some(Limit::Vram) => "vram",
        Some(Limit::Ram) => "memory",
        Some(Limit::FrameCap | Limit::Refresh) => "display",
        Some(Limit::Unknown) | None => "unknown",
    }
}

fn upscaler_word(upscaler: Upscaler) -> &'static str {
    match upscaler {
        Upscaler::Dlss => "dlss",
        Upscaler::Fsr => "fsr",
        Upscaler::Xess => "xess",
    }
}

fn upscaler_and_mode(upscaling: Upscaling, scene: bool) -> (Option<&'static str>, Option<String>) {
    match upscaling {
        Upscaling::Running(up, mode) => (Some(upscaler_word(up)), Some(mode_word(up, mode))),
        Upscaling::TurnedOff(up, _) => (Some(upscaler_word(up)), None),
        Upscaling::TitleAa if scene => (Some("taa"), None),
        Upscaling::Off if scene => (Some("off"), None),
        _ => (None, None),
    }
}

fn mode_word(upscaler: Upscaler, mode: usize) -> String {
    if let Some(part) = dlss::chosen_custom().filter(|_| mode == 5) {
        return format!("custom {part}%");
    }
    match (upscaler, mode) {
        (Upscaler::Fsr | Upscaler::Xess, 0) => "native".to_owned(),
        _ => MODES.get(mode).copied().unwrap_or("custom").to_owned(),
    }
}

#[derive(Debug)]
struct Snapshot {
    fps: Option<f32>,
    displayed_fps: Option<f32>,
    rendered_fps: Option<f32>,
    frame_ms: Option<f32>,
    low1_fps: Option<f32>,
    cpu_ms: Option<f32>,
    gpu_ms: Option<f32>,
    gpu_busy_percent: Option<f32>,
    limited_by: &'static str,
    vram_used_mb: Option<u64>,
    vram_budget_mb: Option<u64>,
    ram_private_mb: Option<u64>,
    compiling: bool,
    pending: Option<u64>,
    compiled: Option<u64>,
    upscaler: Option<&'static str>,
    mode: Option<String>,
    render: Option<[u32; 2]>,
    output: Option<[u32; 2]>,
    frame_generation: Option<String>,
    chain: Option<String>,
    console: Option<&'static str>,
}

impl Snapshot {
    fn json(&self, at_ms: u128, pid: u32, panel: Option<&str>) -> String {
        let mut out = format!("{{\"format\":\"coroq-live\",\"version\":1,\"at_ms\":{at_ms},\"pid\":{pid}");
        for (key, value) in [
            ("fps", self.fps),
            ("displayed_fps", self.displayed_fps),
            ("rendered_fps", self.rendered_fps),
            ("frame_ms", self.frame_ms),
            ("low1_fps", self.low1_fps),
            ("cpu_ms", self.cpu_ms),
            ("gpu_ms", self.gpu_ms),
            ("gpu_busy_percent", self.gpu_busy_percent),
        ] {
            let _ = write!(out, ",\"{key}\":{}", number(value));
        }
        let _ = write!(out, ",\"limited_by\":{}", text(Some(self.limited_by)));
        for (key, value) in [
            ("vram_used_mb", self.vram_used_mb),
            ("vram_budget_mb", self.vram_budget_mb),
            ("ram_private_mb", self.ram_private_mb),
        ] {
            let _ = write!(out, ",\"{key}\":{}", whole(value));
        }
        let _ = write!(
            out,
            ",\"shaders\":{{\"state\":{},\"pending\":{},\"compiled\":{}}}",
            text(Some(if self.compiling { "compiling" } else { "idle" })),
            whole(self.pending),
            whole(self.compiled)
        );
        let size = |v: Option<[u32; 2]>, i: usize| whole(v.map(|s| u64::from(s[i])));
        let _ = write!(
            out,
            ",\"upscaler\":{{\"name\":{},\"mode\":{},\"render_width\":{},\"render_height\":{},\"output_width\":{},\"output_height\":{},\"frame_generation\":{},\"chain\":{}}}",
            text(self.upscaler),
            text(self.mode.as_deref()),
            size(self.render, 0),
            size(self.render, 1),
            size(self.output, 0),
            size(self.output, 1),
            text(self.frame_generation.as_deref()),
            text(self.chain.as_deref())
        );
        let _ = write!(out, ",\"console\":{}", text(self.console));
        if let Some(panel) = panel {
            let _ = write!(out, ",\"panel\":{panel}");
        }
        out.push('}');
        out
    }
}

fn number(value: Option<f32>) -> String {
    value
        .filter(|v| v.is_finite())
        .map_or_else(|| "null".to_owned(), |v| ((f64::from(v) * 100.0).round() / 100.0).to_string())
}

fn whole(value: Option<u64>) -> String {
    value.map_or_else(|| "null".to_owned(), |v| v.to_string())
}

fn text(value: Option<&str>) -> String {
    let Some(value) = value else { return "null".to_owned() };
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars().take(MOST_CHARS) {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::super::upscaling::For;
    use super::*;

    #[test]
    fn an_upscaler_turned_off_is_told_without_a_mode() {
        let told = |upscaling| upscaler_and_mode(upscaling, true);
        assert_eq!(told(Upscaling::Running(Upscaler::Dlss, 1)), (Some("dlss"), Some("quality".to_owned())));
        assert_eq!(told(Upscaling::TurnedOff(Upscaler::Dlss, For::Generation)), (Some("dlss"), None));
        assert_eq!(told(Upscaling::TurnedOff(Upscaler::Fsr, For::Console)), (Some("fsr"), None));
        assert_eq!(told(Upscaling::Off), (Some("off"), None));
    }
}
