// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use super::vram_model::{self, Adapter, Settings};
use crate::device::console::Console;

const SETTLE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Default, PartialEq)]
struct Config {
    console: Console,
    output: [u32; 2],
    render: [u32; 2],
    upscaler: &'static str,
    rr: bool,
    neural: bool,
    neural_scale: f64,
    neural_passes: u32,
    fg: u32,
    generator: Option<&'static str>,
    warp: bool,
    preset: Option<String>,
    texture_detail: u32,
    stream_mib: u64,
    pro_detail: bool,
}

#[derive(Clone, Copy, Debug)]
struct Card {
    adapter: Adapter,
    arch: &'static str,
}

impl Config {
    fn current() -> Self {
        use crate::presentation::upscale::dlss::{self, DLSS, FSR, XESS};
        use crate::presentation::{framegen, framewarp, upscale};
        let (fg, generator) = if framegen::xefg::generates() {
            (2, Some("xess"))
        } else {
            (framegen::dlssfg::generated_each() + 1, framegen::dlssfg::running().map(|g| g.word()))
        };
        let console = crate::device::console::current();
        let values = super::observed::choices().unwrap_or_default();
        let (neural_scale, neural_passes) = upscale::nr::in_use();
        Config {
            console,
            output: dlss::output_size(),
            render: dlss::render_size_after_reset(),
            upscaler: match dlss::upscaler() {
                DLSS => "dlss",
                FSR => "fsr",
                XESS => "xess",
                _ => "off",
            },
            rr: upscale::rr::denoising(),
            neural: upscale::nr::on(),
            neural_scale: f64::from(neural_scale),
            neural_passes,
            fg,
            generator,
            warp: matches!(framewarp::standing(), framewarp::Standing::Warping),
            preset: dlss::preset_letter(),
            texture_detail: super::texture_drop(),
            stream_mib: crate::memory::pager::stream_target_mib(),
            pro_detail: super::observed::pro_detail(console == Console::SeriesX, &values),
        }
    }

    fn settings(&self) -> Settings {
        Settings {
            series_x: self.console == Console::SeriesX,
            output: self.output,
            render: self.render,
            upscaler: self.upscaler.into(),
            ray_reconstruction: self.rr,
            frame_generation: if self.fg > 1 { format!("{}x", self.fg) } else { "off".into() },
            frame_generator: self.generator.unwrap_or("default").into(),
            texture_detail: self.texture_detail,
            frame_warp: self.warp,
            neural_rendering: self.neural,
            neural_rendering_scale: self.neural_scale,
            neural_rendering_passes: self.neural_passes,
            stream_mib: self.stream_mib,
            pro_detail: self.pro_detail,
            ..Settings::default()
        }
    }

    fn estimate_mib(&self, budget: u64, card: Card) -> i64 {
        vram_model::model().costs(&self.settings(), mib(budget), card.adapter).total()
    }

    fn fit(&self, budget: u64, card: Card) -> &'static str {
        vram_model::model().verdict(self.estimate_mib(budget, card), mib(budget), self.heavy_preset(card.arch))
    }

    fn heavy_preset(&self, arch: &str) -> bool {
        !self.rr && matches!(arch, "turing" | "ampere") && matches!(self.preset.as_deref(), Some("M" | "L"))
    }

    fn features(&self, arch: &str) -> String {
        let console = if self.console == Console::SeriesX { "series_x" } else { "series_s" };
        let [w, h] = self.output;
        let [rw, rh] = self.render;
        let mut features = vec![console.to_owned(), format!("{w}x{h}"), format!("render={rw}x{rh}"), format!("upscaler={}", self.upscaler)];
        if self.rr {
            features.push("ray_reconstruction".into());
        }
        if self.neural {
            features.push("neural_rendering".into());
        }
        if self.fg > 1 {
            features.push(format!("frame_generation={}x", self.fg));
        }
        if let Some(generator) = self.generator {
            features.push(format!("frame_generator={generator}"));
        }
        if self.warp {
            features.push("frame_warp".into());
        }
        if let Some(preset) = &self.preset {
            features.push(format!("dlss_preset={preset}"));
        }
        if self.texture_detail > 0 {
            features.push(format!("texture_detail=-{}", self.texture_detail));
        }
        if self.pro_detail {
            features.push("pro_detail".into());
        }
        features.push(format!("stream_mb={}", self.stream_mib));
        if self.heavy_preset(arch) {
            features.push("heavy_compute".into());
        }
        format!("[{}]", features.join(","))
    }

    fn log(&self, budget: u64, used: u64, card: Card) {
        tracing::info!(
            config_fit = %self.fit(budget, card),
            est_gb = format_args!("{:.2}", self.estimate_mib(budget, card) as f64 / 1024.0),
            budget_gb = format_args!("{:.2}", gb(budget)),
            arch = %card.arch,
            observed_fit = %observed_fit(used, budget),
            used_gb = format_args!("{:.2}", gb(used)),
            features = %self.features(card.arch),
            "video memory: configuration estimate"
        );
    }
}

fn mib(bytes: u64) -> i64 {
    (bytes >> 20) as i64
}

fn gb(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1u32 << 30)
}

fn observed_fit(used: u64, budget: u64) -> &'static str {
    if used >= budget {
        "over"
    } else if budget - used <= (vram_model::model().margin(mib(budget)) as u64) << 20 {
        "tight"
    } else {
        "fits"
    }
}

fn architecture(adapter: &str) -> &'static str {
    let lower = adapter.trim_end_matches('\0').to_ascii_lowercase();
    if lower.contains("rtx") {
        for word in lower.split_ascii_whitespace() {
            match word {
                "blackwell" => return "blackwell",
                "ada" => return "ada",
                "quadro" => return "turing",
                _ => {}
            }
        }
    }
    if let Some((_, suffix)) = lower.split_once("rx") {
        let model = suffix.trim_start().as_bytes();
        if model.iter().take_while(|b| b.is_ascii_digit()).count() == 4 {
            return match model[0] {
                b'6' => "rdna2",
                b'7' => "rdna3",
                b'9' => "rdna4",
                _ => "unknown",
            };
        }
    }
    let name = lower.replace(' ', "");
    for (model, arch) in [
        ("titanrtx", "turing"),
        ("rtxa", "ampere"),
        ("rtx2050", "ampere"),
        ("rtx20", "turing"),
        ("gtx16", "turing"),
        ("rtx30", "ampere"),
        ("rtx40", "ada"),
        ("rtx50", "blackwell"),
        ("intel(r)arc", "arc"),
        ("intelarc", "arc"),
    ] {
        if name.contains(model) {
            return arch;
        }
    }
    "unknown"
}

fn card() -> Option<Card> {
    static CARD: OnceLock<(u32, &'static str)> = OnceLock::new();
    let (vendor, arch) = match CARD.get() {
        Some(&known) => known,
        None => {
            let (vendor, _, name) = crate::host::made_adapter()?;
            *CARD.get_or_init(|| (vendor, architecture(&name)))
        }
    };
    Some(Card {
        adapter: Adapter {
            dedicated_bytes: crate::memory::ballast::effective_size(),
            nvidia: vendor == 0x10DE,
            amd: vendor == 0x1002 || arch.starts_with("rdna"),
            nvidia_wine: false,
        },
        arch,
    })
}

fn current_fit() -> Option<(Config, u64, u64, Card)> {
    let f = super::figures()?;
    let budget = vram_model::model().budget(0, mib(f.system), super::requested() >> 20);
    if budget <= 0 {
        return None;
    }
    Some((Config::current(), (budget as u64) << 20, f.used, card()?))
}

pub(crate) fn alert_fit() -> (&'static str, &'static str) {
    current_fit().map_or(("unknown", "unknown"), |(config, budget, used, card)| {
        (config.fit(budget, card), observed_fit(used, budget))
    })
}

pub(crate) fn frame() {
    static STAMPED: OnceLock<()> = OnceLock::new();
    static WORLD_SINCE: Mutex<Option<Instant>> = Mutex::new(None);
    if STAMPED.get().is_some() {
        return;
    }
    let mut since = WORLD_SINCE.lock().unwrap_or_else(|e| e.into_inner());
    if !crate::diag::capture::world_shown() {
        *since = None;
        return;
    }
    let first = *since.get_or_insert_with(Instant::now);
    if first.elapsed() < SETTLE {
        return;
    }
    drop(since);
    if let Some((config, budget, used, card)) = current_fit() {
        STAMPED.get_or_init(|| config.log(budget, used, card));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    fn ampere(gib: u64) -> Card {
        Card { adapter: Adapter { dedicated_bytes: gib * GB, nvidia: true, ..Adapter::default() }, arch: "ampere" }
    }

    fn series_s() -> Config {
        Config {
            console: Console::SeriesS,
            output: [1920, 1080],
            render: [1280, 720],
            upscaler: "dlss",
            fg: 1,
            stream_mib: 3600,
            preset: Some("K".into()),
            ..Default::default()
        }
    }

    #[test]
    fn the_estimate_follows_the_calibrated_model() {
        let mut cfg = series_s();
        assert_eq!(cfg.estimate_mib(7200 << 20, ampere(8)), 6400);
        assert_eq!(cfg.fit(7209 << 20, ampere(8)), "fits");
        cfg.rr = true;
        cfg.fg = 2;
        cfg.generator = Some("dlss");
        cfg.warp = true;
        assert_eq!(cfg.estimate_mib(7209 << 20, ampere(8)), 6400 + 310 + 290 + 90);
        assert_eq!(cfg.fit(7209 << 20, ampere(8)), "tight");
        assert_eq!(cfg.fit(6900 << 20, ampere(8)), "over");
    }

    #[test]
    fn heavy_presets_count_only_on_older_cards_without_ray_reconstruction() {
        let mut cfg = series_s();
        cfg.preset = Some("M".into());
        let mut ada = ampere(16);
        assert_eq!(cfg.fit(12 * GB, ampere(16)), "tight");
        ada.arch = "ada";
        assert_eq!(cfg.fit(12 * GB, ada), "fits");
        cfg.rr = true;
        assert_eq!(cfg.fit(12 * GB, ampere(16)), "fits");
    }

    #[test]
    fn the_measured_use_has_its_own_verdict() {
        assert_eq!(observed_fit(7 * GB, 7 * GB), "over");
        assert_eq!(observed_fit(6800 << 20, 7200 << 20), "tight");
        assert_eq!(observed_fit(5 * GB, 7200 << 20), "fits");
    }

    #[test]
    fn architectures_from_adapter_names() {
        assert_eq!(architecture("NVIDIA GeForce RTX 3070"), "ampere");
        assert_eq!(architecture("NVIDIA GeForce RTX 2050"), "ampere");
        assert_eq!(architecture("NVIDIA GeForce RTX 2080 Ti"), "turing");
        assert_eq!(architecture("NVIDIA GeForce RTX 4060 Laptop GPU"), "ada");
        assert_eq!(architecture("NVIDIA GeForce RTX 5080"), "blackwell");
        assert_eq!(architecture("NVIDIA GeForce GTX 1660 SUPER"), "turing");
        assert_eq!(architecture("NVIDIA RTX A4000"), "ampere");
        assert_eq!(architecture("NVIDIA RTX 2000 Ada Generation"), "ada");
        assert_eq!(architecture("AMD Radeon RX 7800 XT"), "rdna3");
        assert_eq!(architecture("AMD Radeon RX 9070 XT"), "rdna4");
        assert_eq!(architecture("AMD Radeon RX 6600"), "rdna2");
        assert_eq!(architecture("Intel(R) Arc(TM) A770 Graphics"), "arc");
        assert_eq!(architecture("Microsoft Basic Render Driver"), "unknown");
    }
}
