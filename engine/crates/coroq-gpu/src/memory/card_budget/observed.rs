// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError, mpsc};

use super::Figures;
use crate::device::console::{self, Console};

pub type Choices = fn() -> Option<Vec<(&'static str, String)>>;

pub const FILE: &str = "vram-observed.json";
const WINDOW_SECONDS: u32 = 15;
const LEAST_USED_MB: u64 = 3500;
const LEAST_WINDOWS: usize = 3;
pub(crate) const OVER_BUDGET_LEVEL: u32 = 4;

static SOURCE: OnceLock<(PathBuf, Choices)> = OnceLock::new();
static WINDOW: Mutex<(Window, u32)> = Mutex::new((Window::EMPTY, 0));

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_VRAM_OBSERVED").as_deref().map(str::trim) != Ok("0");
        tracing::info!(
            on,
            "video memory: the measured use of the run, its peak, budget and pressure, {} (COROQ_VRAM_OBSERVED)",
            if on { "kept next to graphics.json for the launcher's estimate" } else { "not kept" }
        );
        on
    })
}

pub fn observe_settings(graphics: &Path, choices: Choices) {
    if on() {
        let _ = SOURCE.set((graphics.with_file_name(FILE), choices));
    }
}

pub(crate) fn choices() -> Option<Vec<(&'static str, String)>> {
    let (_, choices) = SOURCE.get()?;
    choices()
}

pub(crate) fn choice(values: &[(&'static str, String)], key: &str) -> Option<String> {
    values.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone())
}

fn word(on: bool) -> String {
    if on { "on" } else { "off" }.to_owned()
}

pub(crate) fn pro_detail(series_x: bool, values: &[(&'static str, String)]) -> bool {
    series_x
        && choice(values, "bvh_quality").as_deref() == Some("ultra")
        && choice(values, "vehicle_texture_quality").as_deref() == Some("ultra")
}

fn identity() -> Option<BTreeMap<&'static str, String>> {
    use crate::presentation::upscale::dlss;
    let values = choices()?;
    let output @ [w, h] = dlss::output_size();
    (w != 0 && h != 0).then(|| identity_of(&values, output, dlss::render_size_after_reset()))
}

fn identity_of(values: &[(&'static str, String)], [w, h]: [u32; 2], [rw, rh]: [u32; 2]) -> BTreeMap<&'static str, String> {
    use crate::presentation::{framewarp, upscale};
    use crate::raytracing::structures;
    let x = console::current() == Console::SeriesX;
    let get = |key: &str, default: &str| choice(values, key).unwrap_or_else(|| default.to_owned());
    BTreeMap::from([
        ("console", if x { "series-x" } else { "series-s" }.to_owned()),
        ("resolution", format!("{w}x{h}")),
        ("render", format!("{rw}x{rh}")),
        ("upscaler", get("upscaler", "default")),
        ("frameGeneration", get("frame_generation", "off")),
        ("frameGenerator", get("frame_generator", "default")),
        ("textureDetail", get("texture_detail", "full")),
        ("rayTracing", word(structures::requested())),
        ("rayReconstruction", word(upscale::rr::setting())),
        ("frameWarp", word(framewarp::setting())),
        ("neuralRendering", word(upscale::nr::wanted())),
        ("dlssPreset", upscale::dlss::launcher_preset_word().to_owned()),
        ("proDetail", word(pro_detail(x, values))),
        ("textureBudget", crate::memory::pager::texture_budget::chosen_word().unwrap_or("default").to_owned()),
        ("streamBudget", crate::memory::pager::requested_mb().to_string()),
        ("cardBudget", (super::requested() >> 20).to_string()),
    ])
}

fn adapter() -> Option<&'static (String, String)> {
    static ADAPTER: OnceLock<(String, String)> = OnceLock::new();
    if let Some(known) = ADAPTER.get() {
        return Some(known);
    }
    let name = crate::host::adapter_name()?;
    let v = crate::host::driver_version()?;
    let part = |shift: u32| (v >> shift) & 0xffff;
    Some(ADAPTER.get_or_init(|| (name, format!("{}.{}.{}.{}", part(48), part(32), part(16), part(0)))))
}

pub(crate) fn second(f: &Figures, level: u32) {
    if SOURCE.get().is_none() {
        return;
    }
    let window = {
        let mut w = WINDOW.lock().unwrap_or_else(PoisonError::into_inner);
        w.0.sample(f, level);
        w.1 += 1;
        if w.1 < WINDOW_SECONDS {
            return;
        }
        w.1 = 0;
        std::mem::replace(&mut w.0, Window::EMPTY)
    };
    window.publish();
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Window {
    samples: u64,
    over_target: u64,
    peak: u32,
    pressure: u32,
    used: u32,
    budget: u32,
}

impl Window {
    pub(crate) const EMPTY: Self = Self { samples: 0, over_target: 0, peak: 0, pressure: 0, used: 0, budget: 0 };

    pub(crate) fn sample(&mut self, f: &Figures, level: u32) {
        if f.used >> 20 < LEAST_USED_MB || f.system == 0 || f.budget == 0 {
            return;
        }
        self.samples += 1;
        self.over_target += u64::from(f.used > f.target());
        self.pressure = self.pressure.max(level);
        self.used = (f.used >> 20) as u32;
        self.peak = self.peak.max(self.used);
        self.budget = (f.system >> 20) as u32;
    }

    fn publish(self) {
        if self.samples == 0 {
            return;
        }
        let Some((path, _)) = SOURCE.get() else { return };
        static WRITER: OnceLock<Option<mpsc::SyncSender<Window>>> = OnceLock::new();
        let writer = WRITER.get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel(1);
            std::thread::Builder::new()
                .name("vram-observed".into())
                .spawn(move || {
                    let mut session = Session::default();
                    for window in rx {
                        let (Some(settings), Some((gpu, driver))) = (identity(), adapter()) else { continue };
                        if let Some(record) = session.record(window, settings, gpu, driver)
                            && let Err(e) = save(path, &record.json())
                        {
                            tracing::debug!("video memory: {} not written ({e})", path.display());
                        }
                    }
                })
                .ok()?;
            Some(tx)
        });
        if let Some(writer) = writer {
            let _ = writer.try_send(self);
        }
    }
}

#[derive(Debug, Default)]
struct Session {
    settings: BTreeMap<&'static str, String>,
    used: Vec<u32>,
    budgets: Vec<u32>,
    peak: u32,
    pressure: u32,
    samples: u64,
    over_target: u64,
}

#[derive(Debug, PartialEq, Eq)]
struct Record {
    gpu: String,
    driver: String,
    settings: BTreeMap<&'static str, String>,
    windows: u64,
    peak_used_mb: u32,
    median_used_mb: u32,
    median_budget_mb: u32,
    max_pressure_level: u32,
    over_target_samples: u64,
    total_samples: u64,
}

fn median(values: &mut [u32]) -> u32 {
    values.sort_unstable();
    let mid = values.len() / 2;
    (values[mid] + values[(values.len() - 1) / 2]).div_ceil(2)
}

fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl Session {
    fn record(
        &mut self,
        window: Window,
        settings: BTreeMap<&'static str, String>,
        gpu: &str,
        driver: &str,
    ) -> Option<Record> {
        if self.settings != settings {
            *self = Self { settings, ..Self::default() };
        }
        self.used.push(window.used);
        self.budgets.push(window.budget);
        self.peak = self.peak.max(window.peak);
        self.pressure = self.pressure.max(window.pressure);
        self.samples += window.samples;
        self.over_target += window.over_target;
        if self.used.len() < LEAST_WINDOWS {
            return None;
        }
        Some(Record {
            gpu: gpu.into(),
            driver: driver.into(),
            settings: self.settings.clone(),
            windows: self.used.len() as u64,
            median_used_mb: median(&mut self.used),
            median_budget_mb: median(&mut self.budgets),
            peak_used_mb: self.peak,
            max_pressure_level: self.pressure,
            over_target_samples: self.over_target,
            total_samples: self.samples,
        })
    }
}

impl Record {
    fn json(&self) -> String {
        let settings = self
            .settings
            .iter()
            .map(|(k, v)| format!("{}:{}", quoted(k), quoted(v)))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"schema\":1,\"gpu\":{},\"driverVersion\":{},\"settings\":{{{settings}}},\"windows\":{},\"peakUsedMb\":{},\
             \"medianUsedMb\":{},\"medianBudgetMb\":{},\"maxPressureLevel\":{},\"overTargetSamples\":{},\"totalSamples\":{}}}",
            quoted(&self.gpu),
            quoted(&self.driver),
            self.windows,
            self.peak_used_mb,
            self.median_used_mb,
            self.median_budget_mb,
            self.max_pressure_level,
            self.over_target_samples,
            self.total_samples,
        )
    }
}

fn save(path: &Path, text: &str) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() => return Ok(()),
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let (tmp, file) = loop {
        let seq = SEQUENCE.fetch_add(1, Relaxed);
        let tmp = path.with_extension(format!("{}-{seq}.tmp", std::process::id()));
        match fs::File::create_new(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let result = (|| {
        let mut file = file;
        file.write_all(text.as_bytes())?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::card_budget::limits::ACardOf;

    #[test]
    fn world_windows_keep_peaks_and_reset_on_a_live_change() {
        let _card = ACardOf::mib(8192);
        let mut s = Session::default();
        let mut w = Window::default();
        let f = Figures { system: 7200 << 20, budget: 6800 << 20, used: 3400 << 20, shared: 0 };
        w.sample(&f, 3);
        assert_eq!(w, Window::EMPTY);
        w.sample(&Figures { used: 6900 << 20, ..f }, 2);
        w.sample(&Figures { used: 5100 << 20, ..f }, 0);
        let settings = BTreeMap::from([("console", "series-s".to_owned())]);
        for _ in 0..2 {
            assert!(s.record(w, settings.clone(), "card", "driver").is_none());
        }
        let r = s.record(w, settings.clone(), "card", "driver").unwrap();
        assert_eq!(
            (r.median_used_mb, r.median_budget_mb, r.peak_used_mb, r.max_pressure_level),
            (5100, 7200, 6900, 2)
        );
        assert_eq!((r.over_target_samples, r.total_samples), (3, 6));
        assert!(r.json().contains("\"settings\":{\"console\":\"series-s\"}"));
        let changed = BTreeMap::from([("console", "series-x".to_owned())]);
        assert!(s.record(w, changed, "card", "driver").is_none());
    }

    #[test]
    fn the_record_keeps_the_player_s_ray_reconstruction_with_ray_tracing_off() {
        use crate::presentation::upscale::rr;
        use crate::raytracing::structures;
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            let name = "the_record_keeps_the_player_s_ray_reconstruction_with_ray_tracing_off";
            return in_a_process_of_its_own(module_path!(), name, false);
        }
        observe_settings(Path::new("graphics.json"), || Some(Vec::new()));
        for rays in [true, false] {
            structures::configure(rays);
            assert_eq!(structures::rays_off(), !rays);
            for (chosen, kept) in [(true, "on"), (false, "off")] {
                rr::set_setting(chosen);
                let settings = identity().expect("the settings of this start");
                assert_eq!(settings["rayReconstruction"], kept, "ray tracing: {rays}, chosen: {chosen}");
                assert_eq!(settings["rayTracing"], word(rays), "chosen: {chosen}");
            }
        }
    }

    #[test]
    fn a_record_says_whether_its_run_traced_rays() {
        let told = identity_of(&[], [1920, 1080], [1280, 720]);
        assert_eq!(told.get("rayTracing"), Some(&word(crate::raytracing::structures::requested())));
        assert_eq!(told.len(), 16, "the keys the launcher compares: {told:?}");
    }

    #[test]
    fn the_record_quotes_names() {
        assert_eq!(quoted("NVIDIA \"RTX\" \\ 5080\n"), "\"NVIDIA \\\"RTX\\\" \\\\ 5080\\u000a\"");
    }
}
