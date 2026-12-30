// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(crate) struct Model {
    pub(crate) reserve_percent: i64,
    pub(crate) reserve_min: i64,
    pub(crate) reserve_max: i64,
    pub(crate) split: i64,
    pub(crate) output_min: i64,
    pub(crate) output_max: i64,
    pub(crate) internal_min: i64,
    pub(crate) internal_max: i64,
    pub(crate) int8_discount: i64,
    pub(crate) alternate_generator: i64,
    pub(crate) neural_base: i64,
    pub(crate) warp: i64,
    pub(crate) warp_with_fg: i64,
    pub(crate) stream_divisor: i64,
    pub(crate) stream_cap_mib: i64,
    pub(crate) stream_wine_divisor: i64,
    pub(crate) stream_wine_cap_mib: i64,
    pub(crate) stream_x: i64,
    pub(crate) stream_s: i64,
    pub(crate) stream_min: i64,
    pub(crate) stream_max: i64,
    pub(crate) kept_divisor: i64,
    pub(crate) kept_min: i64,
    pub(crate) kept_max: i64,
    pub(crate) margin_divisor: i64,
    pub(crate) margin_min: i64,
    pub(crate) over: i64,
    pub(crate) output_pixels: f64,
    pub(crate) internal_pixels: f64,
    pub(crate) output_rate: f64,
    pub(crate) internal_rate: f64,
    pub(crate) feature_rate: f64,
    pub(crate) neural_rate: f64,
    pub(crate) warp_rate: f64,
    pub(crate) stream_percent: f64,
    pub(crate) kept_percent: f64,
    pub(crate) series_s: [i64; 2],
    pub(crate) series_x: [i64; 2],
    pub(crate) rays_s: i64,
    pub(crate) rays_x: i64,
    pub(crate) pro: [i64; 2],
    pub(crate) amd: [i64; 2],
    pub(crate) texture_one: [i64; 2],
    pub(crate) texture_two: [i64; 2],
    pub(crate) rr: [i64; 2],
    pub(crate) fg: [i64; 3],
    pub(crate) scales: &'static [(&'static str, [f64; 2])],
}

include!(concat!(env!("OUT_DIR"), "/vram_model.rs"));

pub(crate) fn model() -> &'static Model {
    &MODEL
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Settings {
    pub(crate) series_x: bool,
    pub(crate) output: [u32; 2],
    pub(crate) render: [u32; 2],
    pub(crate) upscaler: String,
    pub(crate) upscaler_mode: String,
    pub(crate) scaling_mode: String,
    pub(crate) rays_off: bool,
    pub(crate) ray_reconstruction: bool,
    pub(crate) int8: bool,
    pub(crate) frame_generation: String,
    pub(crate) frame_generator: String,
    pub(crate) texture_detail: u32,
    pub(crate) frame_warp: bool,
    pub(crate) neural_rendering: bool,
    pub(crate) neural_rendering_scale: f64,
    pub(crate) neural_rendering_passes: u32,
    pub(crate) stream_mib: u64,
    pub(crate) kept_mips_mb: u64,
    pub(crate) pro_detail: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Adapter {
    pub(crate) dedicated_bytes: u64,
    pub(crate) nvidia: bool,
    pub(crate) amd: bool,
    pub(crate) nvidia_wine: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Costs {
    pub(crate) base: i64,
    pub(crate) rays: i64,
    pub(crate) pro: i64,
    pub(crate) output: i64,
    pub(crate) internal: i64,
    pub(crate) rr: i64,
    pub(crate) neural: i64,
    pub(crate) fg: i64,
    pub(crate) warp: i64,
}

impl Costs {
    pub(crate) fn total(&self) -> i64 {
        self.base + self.rays + self.pro + self.output + self.internal + self.rr + self.neural + self.fg + self.warp
    }
}

fn pixels([w, h]: [u32; 2]) -> Option<f64> {
    ((1..=65535).contains(&w) && (1..=65535).contains(&h)).then(|| f64::from(w) * f64::from(h))
}

fn ratio(text: &str) -> Option<[f64; 2]> {
    let (a, b) = text.split_once('/')?;
    let a = a.trim().parse::<f64>().ok()?;
    let b = b.trim().parse::<f64>().ok()?;
    (a > 0.0 && b >= a).then_some([a, b])
}

fn percent(text: &str) -> Option<[f64; 2]> {
    let n = text.trim().strip_suffix('%')?.trim().parse::<f64>().ok()?;
    (n > 0.0 && n <= 100.0).then_some([n, 100.0])
}

fn mode_word(mode: &str) -> &str {
    match mode {
        "dlaa" => "native",
        "ultra_performance" => "ultra performance",
        other => other,
    }
}

pub(crate) fn frame_multiplier(mode: &str) -> u32 {
    match mode {
        "dynamic" => 4,
        m => m.strip_suffix('x').and_then(|n| n.parse().ok()).filter(|&n| n >= 2).unwrap_or(0),
    }
}

impl Model {
    pub(crate) fn budget(&self, dedicated: i64, observed: i64, cap: u64) -> i64 {
        let reserve = (dedicated * self.reserve_percent / 100).clamp(self.reserve_min, self.reserve_max);
        let available = if observed > 0 { observed } else { (dedicated - reserve).max(0) };
        if cap > 0 { available.min(cap as i64) } else { available }
    }

    pub(crate) fn margin(&self, budget: i64) -> i64 {
        (budget / self.margin_divisor).max(self.margin_min)
    }

    pub(crate) fn verdict(&self, estimate: i64, budget: i64, heavy: bool) -> &'static str {
        if budget > 0 && estimate >= budget + self.over {
            "over"
        } else if budget > 0 && (estimate + self.margin(budget) >= budget || heavy) {
            "tight"
        } else {
            "fits"
        }
    }

    fn scale(&self, mode: &str) -> Option<[f64; 2]> {
        self.scales.iter().find(|(m, _)| *m == mode).map(|&(_, r)| r)
    }

    pub(crate) fn auto_stream_mib(&self, budget: i64, adapter: Adapter, x: bool) -> f64 {
        let physical = if adapter.dedicated_bytes == 0 { budget as f64 } else { adapter.dedicated_bytes as f64 / 1048576.0 };
        let available = physical.min(budget as f64);
        if available <= 0.0 || (!adapter.nvidia_wine && physical >= self.split as f64) {
            return (if x { self.stream_x } else { self.stream_s }) as f64;
        }
        let (divisor, cap) = if adapter.nvidia_wine {
            (self.stream_wine_divisor, self.stream_wine_cap_mib)
        } else {
            (self.stream_divisor, self.stream_cap_mib)
        };
        ((available * 16.0 / divisor as f64).floor() / 16.0).min(cap as f64)
    }

    fn render_scale(&self, s: &Settings, enabled: bool) -> [f64; 2] {
        let chosen = if enabled {
            self.scale(mode_word(&s.upscaler_mode)).or_else(|| ratio(&s.upscaler_mode)).or_else(|| percent(&s.upscaler_mode))
        } else {
            ratio(&s.scaling_mode)
        };
        chosen
            .or_else(|| self.scale(if s.series_x { "performance" } else { "quality" }))
            .unwrap_or([1.0, 1.0])
    }

    pub(crate) fn neural_pass_mib(&self, pixels: f64) -> i64 {
        self.neural_base + (self.neural_rate * pixels / self.output_pixels).round() as i64
    }

    pub(crate) fn rays_mib(&self, x: bool) -> i64 {
        if x { self.rays_x } else { self.rays_s }
    }

    pub(crate) fn costs(&self, s: &Settings, budget: i64, adapter: Adapter) -> Costs {
        let Adapter { nvidia, amd, .. } = adapter;
        let tier = usize::from(budget >= self.split);
        let x = s.series_x;
        let enabled = s.upscaler != "off";
        let dlss = nvidia && matches!(s.upscaler.as_str(), "default" | "dlss");
        let out = pixels(s.output).unwrap_or(self.output_pixels) / 1e6;
        let rendered = match pixels(s.render) {
            Some(n) => n / 1e6,
            None => {
                let [a, b] = self.render_scale(s, enabled);
                out * (a / b) * (a / b)
            }
        };
        let delta = out - self.output_pixels / 1e6;
        let output = ((delta * self.output_rate).round() as i64).clamp(self.output_min, self.output_max);
        let internal = (((rendered - self.internal_pixels / 1e6) * self.internal_rate).round() as i64)
            .clamp(self.internal_min, self.internal_max);
        let mut base = if x { self.series_x[tier] } else { self.series_s[tier] };
        base += output.min(0) + internal.min(0);
        if amd {
            base += self.amd[tier];
        }
        base -= match s.texture_detail {
            1 => self.texture_one[tier],
            2 => self.texture_two[tier],
            _ => 0,
        };
        let own = if x { self.stream_x } else { self.stream_s };
        let target = if s.stream_mib > 0 { s.stream_mib as f64 } else { own as f64 };
        let auto = self.auto_stream_mib(budget, adapter, x);
        base += (((target - auto) * self.stream_percent / 100.0).round() as i64).clamp(self.stream_min, self.stream_max);
        if s.kept_mips_mb > 0 {
            let auto = (budget / self.kept_divisor).clamp(self.kept_min, self.kept_max);
            base += ((s.kept_mips_mb as f64 - auto as f64) * self.kept_percent / 100.0).round() as i64;
        }
        let rays = self.rays_mib(x);
        let mut c = Costs {
            base: base - rays,
            rays: if s.rays_off { 0 } else { rays },
            pro: if s.pro_detail { self.pro[tier] } else { 0 },
            output: output.max(0),
            internal: internal.max(0),
            ..Costs::default()
        };
        let extra = (delta * self.feature_rate).round().max(0.0) as i64;
        if dlss && s.ray_reconstruction {
            c.rr = self.rr[tier] + extra - if s.int8 { self.int8_discount } else { 0 };
        }
        if nvidia && enabled && s.neural_rendering {
            let nr = if s.neural_rendering_scale > 0.0 { s.neural_rendering_scale.min(1.0) } else { 1.0 };
            let passes = i64::from(s.neural_rendering_passes.max(1));
            c.neural = self.neural_pass_mib(out * 1e6 * nr * nr) * passes;
        }
        let imported_dlss = !nvidia && s.frame_generator == "dlss";
        let alternate = imported_dlss || matches!(s.frame_generator.as_str(), "fsr" | "xess");
        let multiplier = frame_multiplier(&s.frame_generation);
        if enabled && multiplier >= 2 {
            let at = if imported_dlss { 0 } else { (multiplier as usize - 2).min(2) };
            c.fg = self.fg[at] + extra + if alternate { self.alternate_generator } else { 0 };
        }
        if enabled && s.frame_warp {
            c.warp = if c.fg > 0 { self.warp_with_fg } else { self.warp };
            c.warp += (delta * self.warp_rate).round().max(0.0) as i64;
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(nvidia: bool) -> Adapter {
        Adapter { nvidia, amd: !nvidia, ..Adapter::default() }
    }

    fn plain(console_x: bool, output: [u32; 2]) -> Settings {
        Settings {
            series_x: console_x,
            output,
            upscaler: "dlss".into(),
            upscaler_mode: "quality".into(),
            frame_generation: "off".into(),
            stream_mib: if console_x { 6236 } else { 3977 },
            ..Settings::default()
        }
    }

    #[test]
    fn the_embedded_model_reads_the_calibrated_figures() {
        let m = model();
        assert_eq!((m.reserve_percent, m.reserve_min, m.reserve_max, m.split), (12, 960, 1600, 10240));
        assert_eq!((m.series_s, m.series_x, m.fg), ([5980, 6150], [6780, 7200], [290, 340, 390]));
        assert_eq!(m.scale("balanced"), Some([58.0, 100.0]));
        assert_eq!(m.budget(8192, 0, 0), 7209);
        assert_eq!(m.budget(16384, 0, 0), 14784);
        assert_eq!(m.budget(8192, 6900, 0), 6900);
        assert_eq!(m.budget(8192, 0, 5500), 5500);
    }

    #[test]
    fn ray_tracing_has_a_line_of_its_own_and_the_total_stays() {
        let m = model();
        for (x, whole) in [(false, m.series_s), (true, m.series_x)] {
            for (gib, budget, tier) in [(8, 7200, 0), (16, 14_784, 1)] {
                let card = Adapter { dedicated_bytes: gib << 30, nvidia: true, ..Adapter::default() };
                let on = Settings { stream_mib: if gib == 8 { 3600 } else { 0 }, ..plain(x, [1920, 1080]) };
                let off = Settings { rays_off: true, ..on.clone() };
                let (with, without) = (m.costs(&on, budget, card), m.costs(&off, budget, card));
                let what = format!("series x {x}, {gib} GB");
                assert_eq!(with.total(), whole[tier], "{what}: the calibrated figure holds ray tracing");
                assert_eq!((with.rays, without.rays), (m.rays_mib(x), 0), "{what}");
                assert!(with.rays > 0 && with.base == without.base, "{what}: only its own line goes");
                assert_eq!(with.total() - without.total(), with.rays, "{what}");
            }
        }
    }

    #[test]
    fn the_verdict_keeps_a_margin_and_an_over_threshold() {
        let m = model();
        assert_eq!(m.verdict(5650, 5501, false), "tight");
        assert_eq!(m.verdict(5650, 5500, false), "over");
        assert_eq!(m.verdict(5650, 6034, false), "tight");
        assert_eq!(m.verdict(5650, 6035, false), "fits");
        assert_eq!(m.verdict(5650, 0, true), "fits");
        assert_eq!(m.verdict(5545, 7209, true), "tight");
    }

    #[test]
    fn calibrated_cases_at_the_title_pool_on_large_cards() {
        let m = model();
        let budget = m.budget(16384, 0, 0);
        let card = Adapter { dedicated_bytes: 16 << 30, nvidia: true, ..Adapter::default() };
        let mut x = plain(true, [2560, 1440]);
        x.ray_reconstruction = true;
        x.frame_generation = "2x".into();
        x.frame_generator = "dlss".into();
        assert_eq!(m.costs(&x, budget, card).total(), 8976);
        let mut warp = plain(true, [3840, 2160]);
        warp.upscaler_mode = "dlaa".into();
        warp.ray_reconstruction = true;
        warp.frame_generation = "4x".into();
        warp.frame_warp = true;
        assert_eq!(m.costs(&warp, budget, card).total(), 14539);
    }

    #[test]
    fn a_picture_counts_what_the_card_was_asked_for_at_three_sizes() {
        const LESS_THAN_SHARED: i64 = 420;
        let m = model();
        let card = |gib: u64| Adapter { dedicated_bytes: gib << 30, nvidia: true, ..Adapter::default() };
        for (gib, budget, x, output, render, asked, fit) in [
            (10, 9_283, true, [3840, 2160], [2560, 1440], Some([9_950 - LESS_THAN_SHARED, 10_870 - LESS_THAN_SHARED]), "over"),
            (12, 11_176, true, [3840, 2160], [2560, 1440], Some([10_200 - LESS_THAN_SHARED, 11_300 - LESS_THAN_SHARED]), "tight"),
            (8, 7_209, true, [2560, 1440], [1712, 960], Some([7_880 - LESS_THAN_SHARED, 8_135 - LESS_THAN_SHARED]), "over"),
            (8, 7_209, false, [1920, 1080], [1280, 720], Some([6_300 - LESS_THAN_SHARED, 6_770 - LESS_THAN_SHARED]), "fits"),
            (10, 9_283, true, [3840, 2160], [1920, 1080], None, "fits"),
            (12, 11_176, true, [3840, 2160], [1920, 1080], None, "fits"),
            (8, 7_209, false, [2560, 1440], [1712, 960], None, "tight"),
            (8, 7_209, false, [2560, 1440], [1280, 720], None, "fits"),
        ] {
            let stream_mib = m.auto_stream_mib(budget, card(gib), x) as u64;
            let total = m.costs(&Settings { render, stream_mib, ..plain(x, output) }, budget, card(gib)).total();
            let what = format!("{gib} GB, {output:?} from {render:?}: {total} of {budget}");
            assert!(asked.is_none_or(|[least, most]| (least..=most).contains(&total)), "{what}, {asked:?} asked for");
            assert_eq!(m.verdict(total, budget, false), fit, "{what}");
        }
    }

    #[test]
    fn frame_warp_takes_the_same_room_on_every_card() {
        let m = model();
        let extra = ((3840.0 * 2160.0 - m.output_pixels) / 1e6 * m.warp_rate).round() as i64;
        for (generation, generator, room) in [("off", "auto", m.warp), ("2x", "auto", m.warp_with_fg), ("2x", "fsr", m.warp_with_fg)] {
            for nvidia in [false, true] {
                let mut s = plain(true, [3840, 2160]);
                s.frame_generation = generation.into();
                s.frame_generator = generator.into();
                let without = m.costs(&s, 14_784, adapter(nvidia)).total();
                s.frame_warp = true;
                assert_eq!(m.costs(&s, 14_784, adapter(nvidia)).total() - without, room + extra, "{generation} {generator} {nvidia}");
            }
        }
    }

    #[test]
    fn the_streaming_pool_counts_against_the_calibrated_target() {
        let m = model();
        let card = Adapter { dedicated_bytes: 8 << 30, nvidia: true, ..Adapter::default() };
        let mut s = plain(false, [1920, 1080]);
        s.stream_mib = 3600;
        assert_eq!(m.costs(&s, 7200, card).total(), 5980);
        s.stream_mib = 2400;
        assert_eq!(m.costs(&s, 7200, card).total(), 5980 - 360);
        s.stream_mib = 0;
        assert_eq!(m.costs(&s, 7200, card).total(), 5980 + 113);
        let big = Adapter { dedicated_bytes: 16 << 30, nvidia: true, ..Adapter::default() };
        let mut x = plain(true, [1920, 1080]);
        x.stream_mib = 0;
        let own = m.costs(&x, 14784, big).total();
        x.stream_mib = 8192;
        assert_eq!(m.costs(&x, 14784, big).total() - own, 587);
    }

    #[test]
    fn the_render_size_stands_for_the_mode() {
        let m = model();
        let mut s = plain(false, [1920, 1080]);
        let quality = m.costs(&s, 7209, adapter(true)).internal;
        s.render = [1280, 720];
        assert_eq!(m.costs(&s, 7209, adapter(true)).internal, quality);
        s.render = [1920, 1080];
        s.upscaler_mode = "quality".into();
        let native = m.costs(&s, 7209, adapter(true)).internal;
        s.render = [0, 0];
        s.upscaler_mode = "dlaa".into();
        assert_eq!(m.costs(&s, 7209, adapter(true)).internal, native);
        s.upscaler = "off".into();
        s.scaling_mode = "1/2".into();
        s.upscaler_mode = "default".into();
        s.render = [0, 0];
        let half = m.costs(&s, 7209, adapter(true));
        s.render = [960, 540];
        assert_eq!(m.costs(&s, 7209, adapter(true)), half);
    }

    #[test]
    fn imported_dlss_frame_generation_costs_fsr_2x_on_amd() {
        let m = model();
        let mut s = plain(false, [1920, 1080]);
        s.upscaler = "fsr".into();
        s.frame_generator = "dlss".into();
        s.frame_generation = "4x".into();
        let mut fsr = s.clone();
        fsr.frame_generator = "fsr".into();
        fsr.frame_generation = "2x".into();
        let cost = m.costs(&s, 8192, adapter(false)).fg;
        assert_eq!(cost, m.costs(&fsr, 8192, adapter(false)).fg);
        assert_eq!(cost, m.fg[0] + m.alternate_generator);
        assert_eq!(m.costs(&s, 8192, adapter(true)).fg, m.fg[2]);
        s.frame_generation = "8x".into();
        assert_eq!(m.costs(&s, 8192, adapter(true)).fg, m.fg[2]);
    }
}
