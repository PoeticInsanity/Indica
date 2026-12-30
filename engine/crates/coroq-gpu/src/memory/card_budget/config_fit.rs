// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use super::vram_model::{self, Adapter, Settings};
use crate::device::console::Console;

const SETTLE: Duration = Duration::from_secs(5);
const DYNAMIC_AT_MOST: u32 = 4;

#[derive(Clone, Debug, Default, PartialEq)]
struct Config {
    console: Console,
    output: [u32; 2],
    render: [u32; 2],
    upscaler: &'static str,
    rays_off: bool,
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
            rays_off: crate::raytracing::structures::rays_off(),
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

    fn asked(budget: u64, rays_off: bool, beside: u32) -> Self {
        use crate::presentation::{framewarp, upscale, upscale::dlss};
        let console = crate::device::console::current();
        let values = choices_or_the_last();
        let target = crate::memory::pager::stream_target_at_the_start_mib(budget);
        let fg = times_asked().max(beside);
        Config {
            console,
            output: dlss::output_size(),
            render: dlss::render_size_chosen(),
            upscaler: upscaler_counted(dlss::request().0, fg),
            rays_off,
            rr: upscale::rr::asked() && !rays_off,
            neural: upscale::nr::asked(),
            neural_scale: f64::from(upscale::nr::in_use().0),
            neural_passes: upscale::nr::passes_at_the_start(),
            fg,
            generator: named_generator(&values),
            warp: framewarp::setting(),
            texture_detail: super::texture_drop(),
            stream_mib: stream_at_the_start(console, crate::memory::ballast::effective_size(), target),
            pro_detail: super::observed::pro_detail(console == Console::SeriesX, &values),
            ..Config::default()
        }
    }

    fn settings(&self) -> Settings {
        Settings {
            series_x: self.console == Console::SeriesX,
            output: self.output,
            render: self.render,
            upscaler: self.upscaler.into(),
            rays_off: self.rays_off,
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
        if self.rays_off {
            features.push("ray_tracing=off".into());
        }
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

fn choices_or_the_last() -> Vec<(&'static str, String)> {
    static LAST: Mutex<Vec<(&'static str, String)>> = Mutex::new(Vec::new());
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(now) = super::observed::choices() {
        *last = now;
    }
    last.clone()
}

pub(crate) fn times_asked() -> u32 {
    use crate::presentation::framegen::dlssfg;
    if dlssfg::dynamic() { DYNAMIC_AT_MOST } else { dlssfg::asked_each() + 1 }
}

fn upscaler_counted(asked: &'static str, fg: u32) -> &'static str {
    match asked {
        "off" if fg < 2 => "off",
        "fsr" | "xess" => asked,
        _ => "dlss",
    }
}

fn named_generator(values: &[(&'static str, String)]) -> Option<&'static str> {
    let said = super::observed::choice(values, "frame_generator")?;
    ["dlss", "fsr", "xess"].into_iter().find(|&word| word == said)
}

fn stream_at_the_start(console: Console, dedicated: u64, target: u64) -> u64 {
    let (model, x) = (vram_model::model(), console == Console::SeriesX);
    let titles = if x { model.stream_x } else { model.stream_s } as u64;
    match target {
        1.. if target < titles => target,
        _ if x => crate::memory::pager::stream_most_mib(dedicated),
        _ => titles,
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

pub(crate) struct AtTheStart {
    pub(crate) bytes: u64,
    pub(crate) output: [u32; 2],
    pub(crate) render: [u32; 2],
    pub(crate) times: u32,
}

pub(crate) fn at_the_start(budget: u64, rays_off: bool, beside: u32) -> Option<AtTheStart> {
    let (config, card) = (Config::asked(budget, rays_off, beside), card()?);
    let bytes = (config.estimate_mib(budget, card).max(0) as u64) << 20;
    Some(AtTheStart { bytes, output: config.output, render: config.render, times: config.fg })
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
        assert_eq!(cfg.estimate_mib(7200 << 20, ampere(8)), 5980);
        assert_eq!(cfg.fit(7209 << 20, ampere(8)), "fits");
        cfg.rr = true;
        cfg.fg = 2;
        cfg.generator = Some("dlss");
        cfg.warp = true;
        assert_eq!(cfg.estimate_mib(7209 << 20, ampere(8)), 5980 + 310 + 290 + 90);
        assert_eq!(cfg.fit(7000 << 20, ampere(8)), "tight");
        assert_eq!(cfg.fit(6400 << 20, ampere(8)), "over");
    }

    #[test]
    fn a_start_with_ray_tracing_off_leaves_it_out_and_ray_reconstruction_with_it() {
        use crate::presentation::upscale::rr;
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "a_start_with_ray_tracing_off_leaves_it_out_and_ray_reconstruction_with_it", false);
        }
        for asked in [false, true] {
            rr::set_setting(asked);
            assert_eq!([false, true].map(|rays_off| Config::asked(8 * GB, rays_off, 1).rr), [asked, false], "asked: {asked}");
            assert_eq!([false, true].map(|rays_off| Config::asked(8 * GB, rays_off, 1).rays_off), [false, true], "asked: {asked}");
        }
        for (console, budget, output, render, more) in [
            (Console::SeriesS, 7_209, [1920, 1080], [1280, 720], 920),
            (Console::SeriesS, 7_209, [2560, 1440], [1280, 720], 993),
            (Console::SeriesX, 9_283, [2560, 1440], [1712, 960], 1_163),
            (Console::SeriesX, 10_900, [2560, 1440], [1712, 960], 1_343),
            (Console::SeriesX, 15_209, [3840, 2160], [1920, 1080], 1_550),
        ] {
            let start = |rays_off| Config { console, output, render, stream_mib: 0, ..Config::asked(budget << 20, rays_off, 1) };
            let [on, off] = [false, true].map(|rays_off| start(rays_off).estimate_mib(budget << 20, ampere(16)));
            assert_eq!(on - off, more, "{console:?}, {budget} MB, {output:?}");
        }
    }

    const ONE_TABLE: &str = include_str!("../../../../../../launcher/src/launcher/testdata/case-flow-room.txt");
    static SAID: Mutex<Vec<(&'static str, String)>> = Mutex::new(Vec::new());

    fn size(said: &str) -> [u32; 2] {
        let (across, down) = said.split_once('x').expect("a size");
        [across, down].map(|side| side.parse().expect("a side"))
    }

    fn ask(upscaler: &str, more: &str) -> u64 {
        use crate::presentation::framegen::dlssfg;
        use crate::presentation::{framewarp, upscale::dlss, upscale::rr};
        let of = |key: &str| more.split(',').find_map(|one| one.split_once('=').filter(|(k, _)| *k == key)).map(|(_, v)| v);
        dlss::ask_upscaler(Some([dlss::OWN, dlss::DLSS, dlss::FSR, dlss::XESS][at(["off", "dlss", "fsr", "xess"], upscaler)]));
        rr::set_setting(of("dlss_rr") == Some("on"));
        framewarp::set_setting(of("frame_warp") == Some("on"));
        dlssfg::ask(match of("frame_generation") {
            Some("dynamic") => dlssfg::DYNAMIC,
            Some(times) => times.trim_end_matches('x').parse::<u32>().expect("a multiplier") - 1,
            None => 0,
        });
        super::super::ask_texture_drop(of("texture_detail").map_or(0, |levels| levels.parse().expect("levels")));
        let ultra = of("detail").unwrap_or("high").to_owned();
        *SAID.lock().unwrap() = vec![
            ("frame_generator", of("frame_generator").unwrap_or("default").to_owned()),
            ("bvh_quality", ultra.clone()),
            ("vehicle_texture_quality", ultra),
        ];
        of("vram_limit").map_or(u64::MAX, |mb| mb.parse::<u64>().expect("a limit") << 20)
    }

    fn at<const N: usize>(words: [&str; N], said: &str) -> usize {
        words.iter().position(|word| *word == said).unwrap_or_else(|| panic!("{said}"))
    }

    #[test]
    fn the_room_for_the_middle_image_is_the_launchers_on_every_size_of_card() {
        use super::super::middle_room::{Room, on_a_card};
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "the_room_for_the_middle_image_is_the_launchers_on_every_size_of_card", false);
        }
        super::super::observed::observe_settings(std::path::Path::new("graphics.json"), || Some(SAID.lock().unwrap().clone()));
        let (mut card, mut own, mut budget, mut tried) = (ampere(0), 0, 0, 0);
        let mut apart = Vec::new();
        for line in ONE_TABLE.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words[..] {
                ["card", mb, left, maker, ..] => {
                    [own, budget] = [mb, left].map(|n| n.parse::<u64>().unwrap() << 20);
                    card.adapter = Adapter { dedicated_bytes: own, nvidia: maker == "NVIDIA", amd: maker == "AMD", ..Adapter::default() };
                }
                [console, output, _, render, rays, upscaler, more, stream, starts, with, room, answer] => {
                    let limit = ask(upscaler, more);
                    let budget = budget.min(limit);
                    let target = crate::memory::pager::stream_target_on_a_card_mib(own.min(limit), budget);
                    let console = [Console::SeriesS, Console::SeriesX][at(["series-s", "series-x"], console)];
                    crate::device::console::set(console);
                    let config = Config {
                        output: size(output),
                        render: size(render),
                        stream_mib: stream_at_the_start(console, own, target),
                        ..Config::asked(budget, at(["rays", "no-rays"], rays) == 1, 1)
                    };
                    let on_the_grid = config.render.iter().zip(config.output).all(|(side, whole)| side % 16 == 0 || *side == whole);
                    assert!(on_the_grid, "a size no game draws at: {line}");
                    let bytes = (config.estimate_mib(budget, card) as u64) << 20;
                    let (with_it, left, found) = on_a_card(budget, bytes, config.render);
                    let ours = [config.stream_mib, bytes >> 20, with_it >> 20, left >> 20].map(|n| n.to_string());
                    let word = if found == Room::Enough { "enough" } else { "short" };
                    if (ours.each_ref().map(String::as_str), word) != ([stream, starts, with, room], answer) {
                        apart.push(format!("{} MB: {line}, here {} {word}", own >> 20, ours.join(" ")));
                    }
                    tried += 1;
                }
                _ => panic!("{line}"),
            }
        }
        assert!(apart.is_empty(), "{}", apart.join("\n"));
        assert_eq!(tried, 149);
    }

    #[test]
    fn a_generator_turned_on_in_play_is_counted_with_the_settings_of_the_start() {
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "a_generator_turned_on_in_play_is_counted_with_the_settings_of_the_start", false);
        }
        crate::device::console::set(Console::SeriesS);
        let beside = |times| {
            let config = Config::asked(7189 << 20, false, times);
            Config { output: [2560, 1440], render: [1280, 720], stream_mib: 3594, ..config }.estimate_mib(7189 << 20, ampere(8))
        };
        ask("off", "-");
        assert_eq!([1, 2, 3, 4].map(beside), [6149, 6512, 6562, 6612]);
        ask("off", "frame_generation=4x");
        assert_eq!([1, 2, 3, 4].map(beside), [6612; 4]);
        ask("off", "frame_generation=dynamic");
        assert_eq!([1, 2, 3, 4].map(beside), [6612; 4]);
    }

    #[test]
    fn the_upscaler_chosen_is_the_one_counted_at_the_start() {
        for (asked, fg, counted) in
            [("auto", 1, "dlss"), ("dlss", 1, "dlss"), ("fsr", 2, "fsr"), ("xess", 1, "xess"), ("off", 1, "off"), ("off", 2, "dlss")]
        {
            assert_eq!(upscaler_counted(asked, fg), counted, "{asked}, {fg}");
        }
    }

    #[test]
    fn a_generator_is_counted_by_the_name_the_settings_give_it() {
        for (said, named) in [("fsr", Some("fsr")), ("xess", Some("xess")), ("dlss", Some("dlss")), ("default", None)] {
            assert_eq!(named_generator(&[("frame_generator", said.to_owned())]), named, "{said}");
        }
        assert_eq!(named_generator(&[("upscaler", "fsr".to_owned())]), None);
    }

    #[test]
    fn a_session_without_ray_tracing_is_estimated_without_it() {
        let mut cfg = series_s();
        let card = ampere(8);
        let rays = vram_model::model().rays_mib(false);
        let with = cfg.estimate_mib(5800 << 20, card);
        assert_eq!(cfg.fit(5800 << 20, card), "over");
        cfg.rays_off = true;
        assert_eq!(cfg.estimate_mib(5800 << 20, card), with - rays);
        assert_ne!(cfg.fit(5800 << 20, card), "over");
        assert!(cfg.features(card.arch).contains(",ray_tracing=off,"), "{}", cfg.features(card.arch));
    }

    #[test]
    fn a_start_counts_the_textures_of_the_small_card_and_not_the_console_s() {
        for (console, gib, target, counted) in [
            (Console::SeriesS, 12, 0, 3977),
            (Console::SeriesS, 8, 3594, 3594),
            (Console::SeriesS, 24, 8192, 3977),
            (Console::SeriesX, 12, 0, 8192),
            (Console::SeriesX, 12, 7000, 8192),
            (Console::SeriesX, 24, 0, 12_288),
            (Console::SeriesX, 8, 3594, 3594),
        ] {
            assert_eq!(stream_at_the_start(console, gib * GB, target), counted, "{console:?}, {gib} GB, {target}");
        }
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
