// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime};

pub type Flat<V> = BTreeMap<String, V>;

pub const OBJECTS: [&str; 3] = ["audio", "display", "title_settings"];

pub const RETIRED: [&str; 4] = [
    "frame_generation_pause",
    "title_settings.manual_mip_bias",
    "title_settings.volumetrics_quality",
    "title_settings.water_quality",
];

pub(super) fn retired_option(key: &str) -> bool {
    RETIRED.iter().any(|path| path.trim_start_matches("title_settings.") == key)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key<'a> {
    Meta,
    Live,
    NextStart,
    Layer(&'static str),
    Title(&'a str),
    Unknown,
}

pub fn key(path: &str) -> Key<'_> {
    match path {
        "format" | "version" | "updated_at" | "updated_by" | "recommended" | "preset" | "custom" | "frame_generation_unlock" => Key::Meta,
        k if RETIRED.contains(&k) => Key::Meta,
        "language" | "display.mode" | "display.aspect" | "audio.device" | "audio.device_name" | "audio.channels"
        | "audio.volume" | "audio.mute_unfocused" | "audio.latency" => Key::Live,
        "ray_tracing_mode" | "rt_off_light" => Key::NextStart,
        "console_request" | "dlss_preset" | "vram_limit_mb" | "alias_share" | "mfg_unlocker"
        | "texture_budget" | "dlss_fg_rtx2030" | "xefg_mfg" | "display.monitor" | "display.monitor_id"
        | "display.width" | "display.height" | "display.refresh" | "display.tearing"
        | "display.lines" | "display.wide_ui" => Key::NextStart,
        "vignette" | "depth_of_field" | "heat_haze" | "dark_edges" | "aim_vignette"
        | "speed_vignette" | "film_grain" | "lens_flares" => Key::Live,
        "sharpen_dlss" | "sharpen_fsr" | "sharpen_xess" => Key::Meta,
        "anti_lag" | "frame_generation_auto" | "dlss_rr" | "fsr_rr" | "process_priority" => Key::Live,
        "frame_rate_cap_frames" | "background_frame_cap" | "frame_rate_vrr" | "frame_pacing" => Key::Live,
        "first_person" | "first_person_fov" | "fov_on_foot" | "fov_vehicle" | "rain_fix" => Key::Live,
        "frame_warp" | "frame_warp_reach" | "frame_warp_edges" => Key::Live,
        "anisotropic_filtering" | "texture_sharpness" => Key::Live,
        "dlss_sharpener" => Key::Live,
        "cpu_placement" | "efficient_cores" | "pipeline_workers" | "keep_awake" => Key::NextStart,
        "vendor_latency" => Key::NextStart,
        "display.shape"
        | "display.hdr"
        | "display.hdr_peak"
        | "display.hdr_black" => Key::NextStart,
        "display.hdr_paper_white" | "display.hdr_look" | "display.color_filter" => Key::Live,
        "upscaler" => Key::Layer("upscaler"),
        "dlss_mode" => Key::Layer("upscaler_mode"),
        "render_scale" => Key::Layer("render_scale"),
        "sharpen" => Key::Layer("upscaler_sharpening"),
        "frame_generation" | "frame_generation_multiplier" => Key::Layer("frame_generation"),
        "frame_generator" => Key::Layer("frame_generator"),
        "reflex" => Key::Layer("reflex"),
        "frame_rate_cap" => Key::Layer("frame_rate"),
        "texture_detail" => Key::Layer("texture_detail"),
        "draw_distance" => Key::Layer("draw_distance"),
        "crowd_density" => Key::Layer("crowd_density"),
        "traffic_density" => Key::Layer("traffic_density"),
        k if super::switches::live(k) => Key::Live,
        k if super::switches::of(k).is_some() => Key::NextStart,
        _ => match path.strip_prefix("title_settings.") {
            Some(option) if !option.is_empty() => Key::Title(option),
            _ => Key::Unknown,
        },
    }
}

pub fn changed<V: PartialEq>(known: &Flat<V>, fresh: &Flat<V>) -> Vec<String> {
    let mut keys: Vec<String> = fresh
        .iter()
        .filter(|&(k, v)| known.get(k) != Some(v))
        .map(|(k, _)| k)
        .chain(known.keys().filter(|k| !fresh.contains_key(*k)))
        .filter(|k| key(k) != Key::Meta)
        .cloned()
        .collect();
    keys.sort();
    keys
}

#[derive(Debug, Default)]
pub struct Watch {
    seen: Option<(Instant, Option<SystemTime>)>,
}

impl Watch {
    pub const EVERY: Duration = Duration::from_secs(1);

    pub const fn new() -> Watch {
        Watch { seen: None }
    }

    pub fn look(&mut self, now: Instant, at_once: bool, stamp: impl FnOnce() -> Option<SystemTime>) -> Option<Option<SystemTime>> {
        if !at_once && self.seen.is_some_and(|(at, _)| now.saturating_duration_since(at) < Self::EVERY) {
            return None;
        }
        let time = stamp();
        match self.seen.replace((now, time)) {
            Some((_, before)) if before != time => Some(before),
            _ => None,
        }
    }

    pub fn noted(&mut self, now: Instant, stamp: Option<SystemTime>) {
        self.seen = Some((now, stamp));
    }

    pub fn unread(&mut self, before: Option<SystemTime>) {
        if let Some((at, _)) = self.seen {
            self.seen = Some((at, before));
        }
    }
}

#[derive(Debug)]
pub struct Shared<V> {
    watch: Watch,
    known: Option<Flat<V>>,
}

impl<V> Shared<V> {
    pub const fn new() -> Shared<V> {
        Shared { watch: Watch::new(), known: None }
    }
}

impl<V> Default for Shared<V> {
    fn default() -> Shared<V> {
        Shared::new()
    }
}

impl<V: Clone + PartialEq> Shared<V> {
    pub fn known(&self) -> Option<&Flat<V>> {
        self.known.as_ref()
    }

    pub fn started(&mut self, now: Instant, stamp: Option<SystemTime>, read: Option<Flat<V>>) {
        self.watch.noted(now, stamp);
        self.known = read;
    }

    pub fn look(&mut self, now: Instant, at_once: bool, stamp: impl FnOnce() -> Option<SystemTime>) -> Option<Option<SystemTime>> {
        self.watch.look(now, at_once, stamp)
    }

    pub fn reread(&mut self, before: Option<SystemTime>, read: Option<Flat<V>>) -> Option<Vec<String>> {
        let Some(fresh) = read else {
            self.watch.unread(before);
            return None;
        };
        let changed = changed(self.known.as_ref().unwrap_or(&Flat::new()), &fresh);
        self.known = Some(fresh);
        Some(changed)
    }

    pub fn edited(&mut self, now: Instant, stamp: Option<SystemTime>, read: Option<&Flat<V>>, written: &Flat<V>) {
        let empty = Flat::new();
        let read = read.unwrap_or(&empty);
        let known = self.known.get_or_insert_with(Flat::new);
        if changed(known, read).is_empty() {
            *known = written.clone();
            self.watch.noted(now, stamp);
            return;
        }
        for k in changed(read, written) {
            match written.get(&k) {
                Some(v) => known.insert(k, v.clone()),
                None => known.remove(&k),
            };
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub live: Vec<String>,
    pub next_start: Vec<String>,
    pub unused: Vec<String>,
}

impl Tally {
    pub fn line(&self) -> Option<String> {
        let changed = self.live.len() + self.next_start.len() + self.unused.len();
        if changed == 0 {
            return None;
        }
        let parts: Vec<String> = [("live", &self.live), ("next start", &self.next_start), ("not used", &self.unused)]
            .into_iter()
            .filter(|(_, keys)| !keys.is_empty())
            .map(|(name, keys)| format!("{name}: {}", keys.join(", ")))
            .collect();
        Some(format!(
            "graphics: {changed} keys changed by another program, {} applied live, {} at the next start ({})",
            self.live.len(),
            self.next_start.len(),
            parts.join("; ")
        ))
    }
}
