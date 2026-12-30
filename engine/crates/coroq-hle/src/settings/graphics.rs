// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use coroq_game::settings::{PLAYER_OPTIONS, TakesEffect, Target, unpack_size};
use coroq_gpu::presentation::display::Config;
use coroq_gpu::presentation::framegen::dlssfg::Generator;
use coroq_gpu::presentation::framegen::losses;
use coroq_gpu::presentation::framegen::swap_maker::{self, Picked};
use coroq_gpu::presentation::middle_image::{Generated, Generates, GivesWay, RECONSTRUCTION, Start, generated_by, neural_by, unsupported_by};
use coroq_gpu::presentation::upscale::fsr;
use serde_json::{Map, Value};

use super::graphics_live::{Key, RETIRED, Tally};
use super::{Opt, Pick, State, editor, lang, moved, parse};

pub fn select_console(command_line: Option<coroq_gpu::device::console::Console>) {
    use coroq_gpu::device::console::{self, Console};
    super::lang::publish();
    let by_hand = command_line.is_some() && std::env::var_os("COROQ_LAUNCHER").is_none();
    super::editor::CONSOLE_FIXED.store(by_hand, std::sync::atomic::Ordering::Relaxed);
    let console = command_line.unwrap_or_else(|| {
        let fields = read_fields();
        match fields.as_ref().and_then(|f| f.get("console_request")).and_then(Value::as_str) {
            Some("series-s") => Console::SeriesS,
            _ => Console::SeriesX,
        }
    });
    console::set(console);
}

pub fn configure_display() {
    coroq_gpu::presentation::display::on_switch(display_switched);
    coroq_gpu::presentation::display::on_f11(neural_key);
    coroq_gpu::presentation::display::configure(display_in(&read_fields().unwrap_or_default()));
}

pub fn try_other_screen() {
    coroq_gpu::try_other_screen(|| display_in(&read_fields().unwrap_or_default()));
}

fn display_in(fields: &Map<String, Value>) -> Config {
    let block = match fields.get("display") {
        Some(Value::Object(d)) => d.clone(),
        Some(v) => {
            skipped("display", v);
            Map::new()
        }
        None => Map::new(),
    };
    let resolution = fields.get("title_settings").and_then(|title| title.get("resolution"));
    Config { listed: listed(resolution), ..display(block) }
}

fn listed(resolution: Option<&Value>) -> Option<[u32; 2]> {
    let def = PLAYER_OPTIONS.iter().find(|def| matches!(def.target, Target::OutputSize { .. }))?;
    let choice = parse(def, resolution?.as_str()?.trim())??;
    let (width, height) = unpack_size(def.choices[choice].value);
    Some([width, height])
}

pub(super) fn display(mut d: Map<String, Value>) -> Config {
    use coroq_gpu::presentation::display::{Aspect, Mode};
    let mut config = Config::default();
    if let Some(v) = d.remove("mode") {
        match v.as_str().map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("borderless") => config.mode = Mode::Borderless,
            Some("fullscreen") => {
                config.mode = Mode::Borderless;
                if said("display.mode") {
                    tracing::info!(
                        "graphics: display.mode=fullscreen uses a borderless window and keeps the desktop mode"
                    );
                }
            }
            Some("windowed") => config.mode = Mode::Windowed,
            _ => skipped("display.mode", &v),
        }
    }
    if let Some(v) = d.remove("monitor") {
        match v.as_str().map(str::trim) {
            Some(name) if !name.is_empty() => config.monitor = Some(name.to_owned()),
            _ => skipped("display.monitor", &v),
        }
    }
    if let Some(v) = d.remove("monitor_id") {
        match v.as_str().map(str::trim) {
            Some(id) if !id.is_empty() => config.monitor_id = Some(id.to_owned()),
            _ => skipped("display.monitor_id", &v),
        }
    }
    let mut side = |key: &str| -> Option<u32> {
        let v = d.remove(key)?;
        let n = v.as_u64().filter(|n| (320..=16384).contains(n)).map(|n| n as u32);
        if n.is_none() {
            skipped(&format!("display.{key}"), &v);
        }
        n
    };
    match (side("width"), side("height")) {
        (Some(w), Some(h)) => config.size = Some([w, h]),
        (None, None) => {}
        _ if !said("display.width") && !said("display.height") => {}
        _ => tracing::warn!("graphics: display.width and display.height go together; the window's own size is used"),
    }
    if let Some(v) = d.remove("tearing") {
        match v.as_bool() {
            Some(allowed) => config.tearing = Some(allowed),
            None => skipped("display.tearing", &v),
        }
    }
    if let Some(v) = d.remove("refresh") {
        match v.as_f64().filter(|hz| (1.0..=1000.0).contains(hz)) {
            Some(hz) => config.refresh = Some(hz.round() as u32),
            None => skipped("display.refresh", &v),
        }
    }
    if let Some(v) = d.remove("lines").filter(|v| !v.is_null()) {
        match v.as_u64().filter(|n| (720..=2160).contains(n)) {
            Some(n) => config.lines = Some(n as u32),
            None => skipped("display.lines", &v),
        }
    }
    if let Some(v) = d.remove("wide_ui").filter(|v| !v.is_null()) {
        match v
            .as_str()
            .and_then(coroq_gpu::presentation::display::WideUi::of_word)
        {
            Some(choice) => config.wide_ui = Some(choice),
            None => skipped("display.wide_ui", &v),
        }
    }
    if let Some(v) = d.remove("shape") {
        match v.as_str().and_then(coroq_gpu::presentation::display::Shape::of_word) {
            Some(shape) => config.shape = Some(shape),
            None => skipped("display.shape", &v),
        }
    }
    if let Some(v) = d.remove("hdr") {
        match v.as_str().and_then(hdr_mode) {
            Some(mode) => config.hdr = Some(mode),
            None => skipped("display.hdr", &v),
        }
    }
    if let Some(v) = d.remove("hdr_peak") {
        let nits = v.as_u64().and_then(|n| u32::try_from(n).ok());
        match nits.filter(|n| coroq_gpu::presentation::hdr::PEAKS.contains(n)) {
            Some(nits) => config.hdr_peak = Some(nits),
            None => skipped("display.hdr_peak", &v),
        }
    }
    if let Some(v) = d.remove("hdr_paper_white") {
        let nits = v.as_u64().and_then(|n| u32::try_from(n).ok());
        match nits.filter(|n| coroq_gpu::presentation::hdr::PAPER_WHITES.contains(n)) {
            Some(nits) => config.hdr_paper_white = Some(nits),
            None => skipped("display.hdr_paper_white", &v),
        }
    }
    if let Some(v) = d.remove("hdr_black") {
        let units = v.as_u64().and_then(|n| u32::try_from(n).ok());
        match units.filter(|n| coroq_gpu::presentation::hdr::BLACKS.contains(n)) {
            Some(units) => config.hdr_black = Some(units),
            None => skipped("display.hdr_black", &v),
        }
    }
    if let Some(v) = d.remove("color_filter") {
        let percent = v.as_u64().and_then(|n| u32::try_from(n).ok());
        match percent.filter(|n| coroq_gpu::presentation::color_filter::PERCENTS.contains(n)) {
            Some(percent) => config.color_filter = Some(percent),
            None => skipped("display.color_filter", &v),
        }
    }
    if let Some(v) = d.remove("hdr_look") {
        match v.as_str().and_then(coroq_gpu::presentation::hdr::Look::of_word) {
            Some(look) => config.hdr_look = Some(look),
            None => skipped("display.hdr_look", &v),
        }
    }
    let aspect = d.remove("aspect").and_then(|v| {
        let aspect = v.as_str().and_then(Aspect::of_word);
        if aspect.is_none() {
            skipped("display.aspect", &v);
        }
        aspect
    });
    config.aspect = aspect.unwrap_or(if config.mode == Mode::Borderless { Aspect::Screen } else { Aspect::Wide });
    for (key, v) in d {
        skipped(&format!("display.{key}"), &v);
    }
    config
}

pub(super) fn display_quietly(d: Map<String, Value>, resolution: Option<&Value>) -> Config {
    let was = SAYING.replace(Some(Vec::new()));
    let config = Config { listed: listed(resolution), ..display(d) };
    SAYING.set(was);
    config
}

fn hdr_mode(word: &str) -> Option<coroq_gpu::presentation::hdr::Mode> {
    coroq_gpu::presentation::hdr::Mode::ALL.into_iter().find(|m| m.word().eq_ignore_ascii_case(word.trim()))
}

/// F11, on the window's thread: the file is written on another one, as for the window's mode.
fn neural_key() {
    let spawned = std::thread::Builder::new().name("coroq-dlss5-key".into()).spawn(|| {
        if let Some(s) = super::state().as_mut() {
            super::menu::neural_switched(s);
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("settings: DLSS 5 not switched by F11 ({e})");
    }
}

/// Calls the same function pointer registered with `display::on_f11` in a test without a
/// shown window. The GPU crate keeps the registered callback in a private `OnceLock` and only
/// invokes it from its window message handler; this seam covers our side of that link.
#[cfg(test)]
pub(super) fn f11_callback_for_test() {
    neural_key();
}

fn display_switched(mode: coroq_gpu::presentation::display::Mode) {
    let spawned = std::thread::Builder::new().name("coroq-display-mode".into()).spawn(move || {
        let mut guard = super::state();
        let opts = guard.as_ref().map_or(&[][..], |s| &s.opts[..]);
        if let Err(e) = super::editor::display_field(opts, "mode", Value::from(mode.word())) {
            super::menu::mode_not_kept(guard.as_mut(), &e);
        }
        if let Some(fields) = read_fields().filter(|fields| fields.get("display").is_some_and(Value::is_object)) {
            coroq_gpu::presentation::display::set_next(display_in(&fields));
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("settings: the window's mode not written ({e})");
    }
}

static FRAME_WARP_AT_START: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static WARP_SHAPE_AT_START: OnceLock<(u32, crate::framewarp::Edges)> = OnceLock::new();
static XESS_AT_START: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DlssFgAtStart {
    Asked,
    Off,
    OtherGenerator,
}

static DLSS_FG_AT_START: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn dlss_fg_at_start() -> Option<DlssFgAtStart> {
    match DLSS_FG_AT_START.load(Ordering::Relaxed) {
        1 => Some(DlssFgAtStart::Asked),
        2 => Some(DlssFgAtStart::Off),
        3 => Some(DlssFgAtStart::OtherGenerator),
        _ => None,
    }
}

static MORE_THAN_2X_AT_START: AtomicBool = AtomicBool::new(false);

pub fn more_than_2x_at_start() -> bool {
    MORE_THAN_2X_AT_START.load(Ordering::Relaxed)
}

fn times_of(word: &str) -> u64 {
    let word = word.trim().to_ascii_lowercase();
    let times = word.strip_suffix('x').and_then(|times| times.parse().ok());
    match &*word {
        "0" => 0,
        "dynamic" => u64::MAX,
        _ => times.or_else(|| word.parse::<u64>().ok().map(|generated| generated + 1)).unwrap_or(0),
    }
}

fn more_than(most: u64, fields: Option<&Map<String, Value>>, generation: Option<&str>) -> bool {
    if let Some(word) = generation.filter(|w| generation_env_word(w).is_some()) {
        return times_of(word) > most;
    }
    let Some(fields) = fields else { return false };
    let Some(word) = fields.get("frame_generation").and_then(Value::as_str) else { return false };
    if word.trim().eq_ignore_ascii_case("on") {
        return fields.get("frame_generation_multiplier").and_then(Value::as_u64).is_some_and(|n| n > most);
    }
    generation_field_word(word) && times_of(word) > most
}

fn generation_env_word(word: &str) -> Option<bool> {
    match word.trim().to_ascii_lowercase().as_str() {
        "0" | "off" => Some(false),
        "1" | "2" | "3" | "4" | "5" | "6" | "8" | "2x" | "3x" | "4x" | "5x" | "6x" | "8x" | "dynamic" => Some(true),
        _ => None,
    }
}

fn generation_field_word(word: &str) -> bool {
    word.trim().eq_ignore_ascii_case("on") || generation_env_word(word).unwrap_or(false)
}

fn generator_env_word(word: &str) -> Option<Generator> {
    match word.trim().to_ascii_lowercase().as_str() {
        "1" | "dlss" => Some(Generator::Dlss),
        "2" | "fsr" => Some(Generator::Fsr),
        "3" | "xess" => Some(Generator::Xess),
        _ => None,
    }
}

fn generator_named(fields: Option<&Map<String, Value>>, generator: Option<&str>) -> Option<Generator> {
    let field = || fields?.get("frame_generator")?.as_str().filter(|word| !word.trim().chars().all(|c| c.is_ascii_digit()));
    generator.and_then(generator_env_word).or_else(|| field().and_then(generator_env_word))
}

fn dlss_fg_of(fields: Option<&Map<String, Value>>, generation: Option<&str>, generator: Option<&str>) -> Option<DlssFgAtStart> {
    let on = generation.and_then(generation_env_word).or_else(|| {
        fields.map(|f| f.get("frame_generation").and_then(Value::as_str).is_some_and(generation_field_word))
    })?;
    if !on {
        return Some(DlssFgAtStart::Off);
    }
    let other = generator_named(fields, generator).is_some_and(|by| by != Generator::Dlss);
    Some(if other { DlssFgAtStart::OtherGenerator } else { DlssFgAtStart::Asked })
}

pub(super) fn extra_frames_at_start(fields: Option<&Map<String, Value>>) -> Start {
    start_of(fields, |env| std::env::var(env).ok())
}

fn start_of(fields: Option<&Map<String, Value>>, var: impl Fn(&str) -> Option<String>) -> Start {
    let plain = |word: &str| word.trim().to_ascii_lowercase();
    let by_hand = |env: &str| var(env).map(|word| plain(&word)).filter(|word| !word.is_empty());
    let field = |key: &str| fields.and_then(|fields| fields.get(key));
    let word = |env: &str, key: &str| by_hand(env).or_else(|| field(key).and_then(Value::as_str).map(plain));
    let on = |env: &str, key: &str| match by_hand(env).as_deref() {
        None | Some("auto") => field(key) == Some(&Value::Bool(true)),
        Some(word) => word == "1",
    };
    let [generation, generator] = ["COROQ_FRAME_GENERATION", "COROQ_FRAME_GENERATOR"].map(&var);
    let [generation, generator] = [&generation, &generator].map(Option::as_deref);
    let at_start = dlss_fg_of(fields, generation, generator);
    let generating = matches!(at_start, Some(DlssFgAtStart::Asked | DlssFgAtStart::OtherGenerator));
    let generates = generating
        .then(|| Generates { by: generator_named(fields, generator), twice: !more_than(2, fields, generation) });
    let upscaler = word("COROQ_UPSCALER", "upscaler").unwrap_or_default();
    let rays_off = !rays_and_light(fields)[0];
    let rebuilt = !rays_off && matches!(&*upscaler, "dlss" | "auto") && on("COROQ_DLSS_RR", editor::DLSS_RR);
    let without = |upscaler: &str| unsupported_by(upscaler, &var);
    let fsr = fsr::named_by(word("COROQ_FSR_VERSION", "fsr_version").as_deref());
    let upscaled = upscaler == "xess" && without("xess");
    let neural = word("COROQ_DLSS_NR", "dlss_nr").is_some_and(|mode| !matches!(&*mode, "0" | "off")) && !neural_by(&var);
    let apart = rebuilt && without(RECONSTRUCTION);
    let warped = on("COROQ_FRAME_WARP", editor::FRAME_WARP) && generated_by(&var) != Generated::Always;
    let gives_way = [
        (upscaled, GivesWay::Upscaler),
        (neural, GivesWay::Neural),
        (apart, GivesWay::Reconstruction),
        (warped, GivesWay::FrameWarp),
    ];
    let gives_way = gives_way.into_iter().find_map(|(held, by)| held.then_some(by));
    let regenerates = !rays_off && matches!(&*upscaler, "fsr" | "auto") && on("COROQ_FSR_RR", editor::FSR_RR);
    let always = field("middle_image").and_then(Value::as_str).is_some_and(|word| plain(word) == "on");
    Start {
        always,
        gives_way,
        generates,
        upscaler_by_card: upscaler == "auto",
        by_fsr: upscaler == "fsr",
        fsr,
        regenerates,
        rays_off,
        ..Start::default()
    }
}

fn unless_paused(asked: DlssFgAtStart, generator: Option<Generator>, paused: impl FnOnce(Picked) -> bool) -> DlssFgAtStart {
    if asked != DlssFgAtStart::Off && paused(generator.into()) { DlssFgAtStart::Off } else { asked }
}

pub fn read_route_setting() {
    let mut fields = read_fields();
    let [generation, generator] = ["COROQ_FRAME_GENERATION", "COROQ_FRAME_GENERATOR"].map(|name| std::env::var(name).ok());
    let dlss = dlss_fg_of(fields.as_ref(), generation.as_deref(), generator.as_deref())
        .map(|asked| unless_paused(asked, generator_named(fields.as_ref(), generator.as_deref()), losses::holds_at_start));
    DLSS_FG_AT_START.store(
        match dlss {
            Some(DlssFgAtStart::Asked) => 1,
            Some(DlssFgAtStart::Off) => 2,
            Some(DlssFgAtStart::OtherGenerator) => 3,
            None => 0,
        },
        Ordering::Relaxed,
    );
    MORE_THAN_2X_AT_START.store(
        more_than(2, fields.as_ref(), std::env::var("COROQ_FRAME_GENERATION").ok().as_deref()),
        Ordering::Relaxed,
    );
    let on = fields.as_mut().and_then(|fields| fields.remove("dlss_fg_rtx2030")).and_then(|v| v.as_bool());
    coroq_gpu::presentation::framegen::unlocker::set_route_setting(on);
    let warp = coroq_gpu::presentation::framewarp::imposed_on()
        .unwrap_or_else(|| frame_warp_of(fields.as_ref().and_then(|fields| fields.get(editor::FRAME_WARP))));
    FRAME_WARP_AT_START.store(warp, std::sync::atomic::Ordering::Relaxed);
    let xess = fields
        .as_ref()
        .and_then(|fields| fields.get("frame_generator"))
        .and_then(Value::as_str)
        .is_some_and(|word| word.trim().eq_ignore_ascii_case("xess"));
    use coroq_gpu::presentation::framegen::xefg;
    xefg::choose(xess);
    let generating = matches!(dlss, Some(DlssFgAtStart::Asked | DlssFgAtStart::OtherGenerator));
    let takes = xefg::chosen() && swap_maker::Start::of(Picked::Xess, generating, warp).maker() == swap_maker::Maker::Xess;
    XESS_AT_START.store(takes, Ordering::Relaxed);
}

pub fn xess_at_start() -> bool {
    XESS_AT_START.load(Ordering::Relaxed)
}

pub fn frame_warp_at_start() -> bool {
    FRAME_WARP_AT_START.load(std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn warp_shape_at_start() -> (u32, crate::framewarp::Edges) {
    *WARP_SHAPE_AT_START.get_or_init(|| (crate::framewarp::reach(), crate::framewarp::edges()))
}

pub fn read_start_settings() {
    let l = read_fields().map(|fields| editor::launch_of(&fields)).unwrap_or_default();
    use crate::modules::system::{lifecycle::awake, placement};
    use coroq_gpu::platform::processors::{self, Background};
    let mode = placement::PlacementMode::ALL.get(l.placement).copied().unwrap_or_default();
    let ecores = Background::ALL.get(l.ecores).copied().unwrap_or_default();
    let workers = editor::WORKERS.get(l.workers).copied().unwrap_or(0) as usize;
    placement::set_setting(mode);
    processors::set_background_setting(ecores);
    coroq_gpu::pipeline::set_worker_setting(workers);
    awake::set_setting(!l.keep_awake_off);
    if super::effects::effects_live() {
        coroq_gpu::pipeline::screen_effects::allow_live();
    }
    coroq_gpu::presentation::low_latency::set_requested(l.vendor_latency);
    tracing::info!(
        cpu_placement = mode.word(),
        efficient_cores = ecores.word(),
        pipeline_workers = workers,
        keep_awake = !l.keep_awake_off,
        vendor_latency = l.vendor_latency,
        "graphics: the performance switches taken at the start"
    );
}

const PREP_RAYS: &str = "COROQ_PREP_RAY_SETTING";

fn rays_and_light(fields: Option<&Map<String, Value>>) -> [bool; 2] {
    fields.map_or([true; 2], |fields| {
        let l = editor::launch_of(fields);
        [!l.rt_off, !l.light_off]
    })
}

pub fn ray_tracing_ahead() {
    if std::env::var_os(PREP_RAYS).is_some_and(|v| v == "0") {
        return;
    }
    let [rays, light] = rays_and_light(read_fields().as_ref());
    coroq_gpu::raytracing::structures::configure(rays);
    coroq_gpu::raytracing::absent::configure_light(light);
    if !rays {
        tracing::info!(
            target: coroq_base::logging::PRECOMPILE,
            "precompile: ray tracing is off in the settings: the title's ray programs are made as the game asks for them then, \
             with node tests that miss ({PREP_RAYS}=0: with the card's ray queries, as before)"
        );
    }
}

pub(super) fn read_fields() -> Option<Map<String, Value>> {
    let explicit = std::env::var_os("COROQ_GRAPHICS_FILE").filter(|p| !p.is_empty());
    let path = super::editor::path();
    let text = match editor::patiently(editor::EDIT_RETRIES, || std::fs::read_to_string(path)) {
        Ok(text) => text,
        Err(e) if (explicit.is_none() || editor::refused_file().is_some()) && e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            tracing::warn!("graphics: {} not applied: {e}", path.display());
            return None;
        }
    };
    let mut fields =
        match serde_json::from_str::<Map<String, Value>>(text.trim_start_matches('\u{feff}')) {
            Ok(fields)
                if fields.get("format").and_then(Value::as_str).is_some_and(|f| f == "coroq-graphics") =>
            {
                fields
            }
            Ok(_) => {
                tracing::warn!(
                    "graphics: {} not applied: expected coroq-graphics",
                    path.display()
                );
                return None;
            }
            Err(e) => {
                tracing::warn!("graphics: {} not applied: {e}", path.display());
                return None;
            }
        };
    moved::into_place(&mut fields);
    if let Err(e) = super::later::graphics_over(&mut fields) {
        tracing::warn!("graphics: a choice that waits is not applied over {}: {e}", path.display());
    }
    Some(fields)
}

static BASE: OnceLock<Vec<Pick>> = OnceLock::new();

pub(super) fn load(opts: &mut [Opt]) {
    let _ = BASE.set(opts.iter().map(|o| o.wanted).collect());
    let time = editor::stamp();
    let fields = read_fields();
    editor::shared().started(Instant::now(), time.filter(|_| fields.is_some()), fields.as_ref().map(editor::flat));
    if let Some(fields) = fields {
        editor::observe(&fields);
        super::advised::take(&fields);
        read_into(opts, fields, true);
    }
    coroq_gpu::raytracing::absent::configure_light(!editor::startup().light_off);
    let _ = WARP_SHAPE_AT_START.set((crate::framewarp::reach(), crate::framewarp::edges()));
}

pub(super) fn reread(s: &mut State, at_once: bool) {
    let stamp = if at_once { editor::stamp } else { editor::last_stamp };
    let Some(before) = editor::shared().look(Instant::now(), at_once, stamp) else {
        return;
    };
    let fresh = match read_again() {
        Ok(fields) => Some(fields),
        Err(e) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                tracing::warn!(
                    "graphics: {} changed but not read ({e}): the settings in force are kept, and it is read again at the next look",
                    editor::path().display()
                );
            }
            None
        }
    };
    let changed = editor::shared().reread(before, fresh.as_ref().map(editor::flat));
    let (Some(fields), Some(changed)) = (fresh, changed) else { return };
    if super::advised::take(&fields) {
        for opt in s.opts.iter().filter(|opt| opt.def.target == Target::UpscalerScale && opt.wanted.is_none()) {
            if !matches!(opt.when(s.live), TakesEffect::Start(_)) {
                super::ours(opt.def.target, opt.written());
            }
        }
    }
    if changed.is_empty() {
        return;
    }
    if let Some(line) = adopt(s, &fields, &changed).line() {
        tracing::info!("{line}");
    }
}

pub(super) fn adopt(s: &mut State, fields: &Map<String, Value>, changed: &[String]) -> Tally {
    SAYING.set(Some(changed.to_vec()));
    let tally = changes(s, fields, changed);
    SAYING.set(None);
    tally
}

pub(super) fn picks_of(opts: &[Opt], fields: &Map<String, Value>) -> Vec<Pick> {
    let mut read = opts.to_vec();
    if let Some(base) = BASE.get() {
        for (o, &b) in read.iter_mut().zip(base) {
            o.wanted = b;
        }
    }
    read_into(&mut read, fields.clone(), false);
    read.into_iter().map(|o| o.wanted).collect()
}

fn read_again() -> Result<Map<String, Value>, String> {
    let text = std::fs::read_to_string(editor::path()).map_err(|e| e.to_string())?;
    let mut fields = serde_json::from_str::<Map<String, Value>>(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    if !fields.get("format").and_then(Value::as_str).is_some_and(|f| f == editor::FORMAT) {
        return Err("expected coroq-graphics".into());
    }
    moved::into_place(&mut fields);
    super::later::graphics_over(&mut fields).map_err(|e| e.to_string())?;
    Ok(fields)
}

fn changes(s: &mut State, fields: &Map<String, Value>, changed: &[String]) -> Tally {
    use crate::modules::media::{audio, audio_endpoint, session};
    use coroq_gpu::presentation::display::{self as screen, Mode};
    let has = |key: &str| changed.iter().any(|k| k == key);
    let mut later: Vec<&str> = Vec::new();

    for (i, pick) in picks_of(&s.opts, fields).into_iter().enumerate() {
        if pick != s.opts[i].wanted {
            super::menu::apply(s, i, pick);
        }
    }

    if has("language")
        && let Some(c) = lang::Choice::of_file(fields.get("language").and_then(Value::as_str))
        && c != lang::choice()
    {
        lang::adopt(c);
    }

    if has(editor::ANTI_LAG) {
        anti_lag(fields.get(editor::ANTI_LAG));
    }
    if has("process_priority") {
        use crate::modules::system::priority::{self, Priority};
        let chosen = Priority::ALL[editor::priority_of(fields)];
        if chosen != priority::setting() {
            priority::set(chosen);
        }
    }
    if has(editor::CAP_FRAMES)
        && let Some(displayed) = cap_frames_of(fields.get(editor::CAP_FRAMES))
    {
        coroq_gpu::submission::frame::set_cap_frames(displayed);
    }
    if has(editor::BACKGROUND_CAP)
        && let Some(fps) = editor::background_cap_of(fields.get(editor::BACKGROUND_CAP).unwrap_or(&Value::Null))
    {
        coroq_gpu::submission::frame::set_background_cap((fps > 0).then_some(fps));
    }
    if has(editor::FRAME_RATE_VRR)
        && let Some(on) = fields.get(editor::FRAME_RATE_VRR).cloned().map_or(Some(None), |v| flag(editor::FRAME_RATE_VRR, v))
    {
        coroq_gpu::submission::frame::set_vrr(on == Some(true));
    }
    if has(editor::FIRST_PERSON)
        && let Some(on) = fields.get(editor::FIRST_PERSON).cloned().map_or(Some(None), |v| flag(editor::FIRST_PERSON, v))
    {
        crate::first_person::set(on == Some(true));
    }
    if has(editor::FRAME_PACING)
        && let Some(on) = fields.get(editor::FRAME_PACING).cloned().map_or(Some(None), |v| flag(editor::FRAME_PACING, v))
    {
        coroq_gpu::submission::frame::set_frame_pacing(on != Some(false));
    }
    if has(editor::RAIN_FIX)
        && let Some(on) = fields.get(editor::RAIN_FIX).cloned().map_or(Some(None), |v| flag(editor::RAIN_FIX, v))
    {
        crate::rain_fix::set(on != Some(false));
    }
    if has(editor::FIRST_PERSON_FOV)
        && let Some(degrees) = editor::first_person_fov_of(fields.get(editor::FIRST_PERSON_FOV).unwrap_or(&Value::Null))
    {
        crate::first_person::set_fov(degrees);
    }
    for (key, set) in [
        (editor::FOV_ON_FOOT, crate::camera_fov::set_on_foot as fn(u32)),
        (editor::FOV_VEHICLE, crate::camera_fov::set_vehicle),
    ] {
        if has(key)
            && let Some(degrees) = editor::camera_fov_of(fields.get(key).unwrap_or(&Value::Null))
        {
            set(degrees);
        }
    }
    if has(editor::FG_AUTO)
        && let Some(on) = fg_auto_of(fields.get(editor::FG_AUTO))
    {
        coroq_gpu::presentation::framegen::automatic::set_setting(on);
    }
    if has(editor::FSR_RR)
        && let Some(on) = fsr_rr_of(fields.get(editor::FSR_RR))
    {
        coroq_gpu::presentation::upscale::regeneration::set_setting(on);
    }
    if has(editor::DLSS_RR)
        && let Some(on) = dlss_rr_of(fields.get(editor::DLSS_RR))
    {
        coroq_gpu::presentation::upscale::rr::set_setting(on);
    }
    if has(editor::FRAME_WARP) {
        crate::framewarp::set_setting(frame_warp_of(fields.get(editor::FRAME_WARP)));
    }
    if has(editor::FRAME_WARP_REACH) {
        crate::framewarp::set_reach(frame_warp_reach_of(fields.get(editor::FRAME_WARP_REACH)));
    }
    if has(editor::FRAME_WARP_EDGES) {
        crate::framewarp::set_edges(frame_warp_edges_of(fields.get(editor::FRAME_WARP_EDGES)));
    }
    if has(editor::ANISOTROPY) {
        coroq_gpu::textures::anisotropy::set(anisotropy_of(fields.get(editor::ANISOTROPY)));
    }
    if has(editor::TEXTURE_SHARPNESS) {
        coroq_gpu::textures::sharpness::set(texture_sharpness_of(fields.get(editor::TEXTURE_SHARPNESS)));
    }
    if has(editor::DLSS_SHARPENER) {
        coroq_gpu::presentation::upscale::sharpen::set(dlss_sharpener_of(
            fields.get(editor::DLSS_SHARPENER),
        ));
    }
    if changed.iter().any(|key| super::switches::live(key)) {
        super::switches::adopt(fields);
    }

    if has("console_request")
        || has("dlss_preset")
        || has("vram_limit_mb")
        || has("alias_share")
        || has("texture_budget")
        || has("dlss_fg_rtx2030")
        || has("xefg_mfg")
        || has("ray_tracing_mode")
        || has("rt_off_light")
        || editor::SCREEN_EFFECTS.iter().any(|&(key, _)| has(key))
        || has("mfg_unlocker")
        || has("cpu_placement")
        || has("efficient_cores")
        || has("pipeline_workers")
        || has("keep_awake")
        || has(editor::VENDOR_LATENCY)
        || super::switches::SWITCHES.iter().any(|sw| has(sw.key))
    {
        super::menu::update_launch(s, editor::launch_of(fields));
    }
    for (at, &(key, _)) in editor::SCREEN_EFFECTS.iter().enumerate() {
        if has(key) && !super::effects::live_row(at) {
            later.push(key);
        }
    }

    if changed.iter().any(|k| k.starts_with("audio.")) {
        let a = match fields.get("audio") {
            Some(Value::Object(a)) => audio_choices(a.clone()),
            _ => audio_choices(Map::new()),
        };
        if has("audio.device") || has("audio.device_name") {
            audio_endpoint::set_device(a.device.as_deref().map(|id| (id, a.device_name.as_deref().unwrap_or(id))));
        }
        if has("audio.channels") {
            audio_endpoint::set_channels(a.channels);
        }
        if has("audio.volume") {
            match a.volume {
                Some(v) => session::set_volume(v),
                None => session::clear_volume(),
            }
        }
        if has("audio.mute_unfocused") {
            session::set_mute_unfocused(a.mute_unfocused);
        }
        if has("audio.latency") {
            audio::set_latency(a.latency);
        }
    }

    if changed.iter().any(|key| key.starts_with("display.") || key == "title_settings.resolution") {
        screen::set_next(display_in(fields));
    }
    if has("display.tearing") {
        screen::tearing::set_next(screen::next().tearing.unwrap_or(true));
    }
    if has("display.wide_ui") {
        screen::set_next_wide_ui(screen::next().wide_ui.unwrap_or_default());
    }
    if has("display.hdr")
        || has("display.hdr_peak")
        || has("display.hdr_paper_white")
        || has("display.hdr_black")
    {
        use coroq_gpu::presentation::hdr;
        let config = screen::next();
        hdr::set_next_mode(config.hdr.unwrap_or(hdr::DEFAULT_MODE));
        hdr::set_next_peak(config.hdr_peak.unwrap_or(0));
        hdr::set_next_paper(config.hdr_paper_white.unwrap_or(hdr::DEFAULT_PAPER));
        hdr::set_next_black(config.hdr_black.unwrap_or(0));
        if has("display.hdr_paper_white") {
            hdr::ask_ui_white(Some(config.hdr_paper_white.unwrap_or(hdr::DEFAULT_PAPER)));
        }
    }
    if has("display.hdr_look") {
        coroq_gpu::presentation::hdr::set_look(screen::next().hdr_look.unwrap_or_default());
    }
    if has("display.color_filter") {
        coroq_gpu::presentation::color_filter::set(screen::next().color_filter.unwrap_or(0));
    }
    if has("display.mode") || has("display.aspect") {
        let config = screen::next();
        if has("display.aspect") && config.aspect != screen::aspect() {
            screen::set_aspect(config.aspect);
        }
        let switch = has("display.mode") && (config.mode == Mode::Borderless) != screen::fullscreen();
        if switch {
            tracing::info!(mode = ?config.mode, "display: the mode switched by graphics.json read again");
        }
        if switch && let Err(e) = screen::toggle_fullscreen() {
            tracing::warn!("settings: display mode not changed: {e}");
            later.push("display.mode");
        }
    }

    let option = |name: &str, title: bool| {
        s.opts
            .iter()
            .find(|o| o.def.key == name && (!title || o.def.target.writes_guest_block()))
            .map(|o| !matches!(o.when(s.live), TakesEffect::Start(_)))
    };
    let mut tally = Tally::default();
    for k in changed {
        let live = match super::graphics_live::key(k) {
            Key::Meta => continue,
            Key::Live => Some(!later.contains(&k.as_str())),
            Key::NextStart => Some(false),
            Key::Layer(name) => option(name, false),
            Key::Title(name) => option(name, true),
            Key::Unknown => None,
        };
        match live {
            Some(true) => tally.live.push(k.clone()),
            Some(false) => tally.next_start.push(k.clone()),
            None => tally.unused.push(k.clone()),
        }
    }
    tally
}

pub(super) fn read_into(opts: &mut [Opt], mut fields: Map<String, Value>, launch: bool) {
    let mut defaults = Vec::new();
    for (field, key) in [
        ("upscaler", "upscaler"),
        ("dlss_mode", "upscaler_mode"),
        ("render_scale", "render_scale"),
        ("reflex", "reflex"),
        ("frame_generation", "frame_generation"),
        ("sharpen", "upscaler_sharpening"),
        ("frame_rate_cap", "frame_rate"),
        ("frame_generator", "frame_generator"),
        ("texture_detail", "texture_detail"),
        ("draw_distance", "draw_distance"),
        ("crowd_density", "crowd_density"),
        ("traffic_density", "traffic_density"),
    ] {
        if fields.get(field) == Some(&Value::Null) {
            if field == "frame_rate_cap" {
                fields.insert(field.to_owned(), Value::from(0));
                continue;
            }
            fields.remove(field);
            defaults.push(key);
        }
    }
    apply(opts, fields, launch);
    for o in opts.iter_mut().filter(|o| defaults.contains(&o.def.key)) {
        o.wanted = None;
    }
}

const WORLD: [&str; 3] = ["draw_distance", "crowd_density", "traffic_density"];

struct Audio {
    device: Option<String>,
    device_name: Option<String>,
    channels: crate::modules::media::audio_endpoint::Channels,
    volume: Option<u8>,
    mute_unfocused: bool,
    latency: crate::modules::media::audio::Latency,
}

fn audio(a: Map<String, Value>) {
    use crate::modules::media::{audio, audio_endpoint, session};
    let a = audio_choices(a);
    audio_endpoint::configure(a.device.as_deref(), a.device_name.as_deref(), a.channels);
    session::configure(a.volume, a.mute_unfocused);
    audio::set_latency(a.latency);
}

fn audio_choices(mut a: Map<String, Value>) -> Audio {
    use crate::modules::media::{audio, audio_endpoint};
    let device = match a.remove("device") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.trim().is_empty() || s.trim().eq_ignore_ascii_case("default") => None,
        Some(Value::String(s)) => Some(s.trim().to_owned()),
        Some(v) => {
            skipped("audio.device", &v);
            None
        }
    };
    let channels = match a.remove("channels") {
        None | Some(Value::Null) => audio_endpoint::Channels::Auto,
        Some(v) => v.as_str().and_then(audio_endpoint::Channels::of_word).unwrap_or_else(|| {
            skipped("audio.channels", &v);
            audio_endpoint::Channels::Auto
        }),
    };
    let device_name = match a.remove("device_name") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s),
        Some(v) => {
            skipped("audio.device_name", &v);
            None
        }
    };
    let volume = match a.remove("volume") {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_u64().filter(|n| *n <= 100) {
            Some(n) => Some(n as u8),
            None => {
                skipped("audio.volume", &v);
                None
            }
        },
    };
    let mute_unfocused = match a.remove("mute_unfocused") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => b,
        Some(v) => {
            skipped("audio.mute_unfocused", &v);
            false
        }
    };
    let latency = match a.remove("latency") {
        None | Some(Value::Null) => audio::Latency::Auto,
        Some(v) => v.as_str().and_then(audio::Latency::of_word).unwrap_or_else(|| {
            skipped("audio.latency", &v);
            audio::Latency::Auto
        }),
    };
    for (key, v) in a {
        skipped(&format!("audio.{key}"), &v);
    }
    Audio { device, device_name, channels, volume, mute_unfocused, latency }
}

thread_local! {
    static SAYING: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

fn said(key: &str) -> bool {
    SAYING.with_borrow(|only| only.as_ref().is_none_or(|keys| keys.iter().any(|k| k == key)))
}

fn skipped(key: &str, value: &Value) {
    if !value.is_null() && said(key) {
        tracing::warn!("graphics: {key}={value} not applied");
    }
}

fn unapplied(key: &str, value: &Value, mode_given: bool) {
    if !asks_nothing(key, value, mode_given) {
        skipped(key, value);
    } else if said(key) {
        tracing::debug!("graphics: {key}={value} not applied (it asks for nothing)");
    }
}

fn asks_nothing(key: &str, value: &Value, mode_given: bool) -> bool {
    let word = value.as_str().map(str::trim);
    match key {
        "shadows" | "ray_tracing" | "reflections" | "volumetrics" | "ambient_occlusion" => word == Some("console"),
        "lod_bias" | "skip_intro" => word == Some("off"),
        "quality" => mode_given || word == Some("quality"),
        _ => false,
    }
}

fn set(opt: &mut Opt, text: &str, source: &str) -> bool {
    let Some(pick) = parse(opt.def, text) else {
        return false;
    };
    opt.wanted = pick;
    if let Some((_, fixed)) = &opt.env
        && pick.map(|i| opt.def.choices[i].value) != Some(*fixed)
        && said(source)
    {
        tracing::warn!(
            "graphics: {source} not applied: overridden by {}",
            opt.def.env.unwrap_or_default()
        );
    }
    true
}

fn word<'a>(
    fields: &mut Map<String, Value>,
    key: &str,
    choices: &[&'a str],
    default: &'a str,
) -> &'a str {
    let Some(v) = fields.remove(key) else {
        return default;
    };
    if let Some(word) = v.as_str()
        && let Some(choice) = choices.iter().find(|c| c.eq_ignore_ascii_case(word.trim()))
    {
        return choice;
    }
    skipped(key, &v);
    default
}

pub(super) fn text_of(v: &Value) -> Option<String> {
    v.as_str().map(|s| s.trim().to_owned()).or_else(|| v.as_u64().map(|n| n.to_string()))
}

fn number(fields: &mut Map<String, Value>, key: &str, choices: &[u64], default: u64) -> u64 {
    let Some(v) = fields.remove(key) else {
        return default;
    };
    if let Some(n) = v.as_u64().filter(|n| choices.contains(n)) {
        return n;
    }
    skipped(key, &v);
    default
}

fn frame_cap_values(offered: bool) -> &'static [u64] {
    if offered { &[0, 20, 30, 40, 60, 75, 80, 90, 120, 144] } else { &[0, 30, 40, 60, 75, 80, 90, 120, 144] }
}

fn anti_lag(v: Option<&Value>) {
    if let Some(on) = v.map_or(Some(true), |v| anti_lag_of(Some(v))) {
        coroq_gpu::presentation::antilag::set(on);
    }
}

pub(super) fn anti_lag_of(v: Option<&Value>) -> Option<bool> {
    let on = v.and_then(Value::as_bool);
    if on.is_none() {
        skipped(super::editor::ANTI_LAG, v.unwrap_or(&Value::Null));
    }
    on
}

pub(super) fn cap_frames_of(v: Option<&Value>) -> Option<bool> {
    match v {
        None | Some(Value::Null) => Some(true),
        Some(Value::String(w)) if w == editor::CAP_FRAMES_WORDS[0] => Some(true),
        Some(Value::String(w)) if w == editor::CAP_FRAMES_WORDS[1] => Some(false),
        Some(v) => {
            skipped(editor::CAP_FRAMES, v);
            None
        }
    }
}

pub(super) fn fg_auto_of(v: Option<&Value>) -> Option<bool> {
    match v {
        None | Some(Value::Null) => Some(false),
        Some(Value::Bool(on)) => Some(*on),
        Some(v) => {
            skipped(editor::FG_AUTO, v);
            None
        }
    }
}

pub(super) fn fsr_rr_of(v: Option<&Value>) -> Option<bool> {
    match v {
        None | Some(Value::Null) => Some(false),
        Some(Value::Bool(on)) => Some(*on),
        Some(v) => {
            skipped(editor::FSR_RR, v);
            None
        }
    }
}

pub(super) fn dlss_rr_of(v: Option<&Value>) -> Option<bool> {
    match v {
        None | Some(Value::Null) => Some(false),
        Some(Value::Bool(on)) => Some(*on),
        Some(v) => {
            skipped(editor::DLSS_RR, v);
            None
        }
    }
}

pub(super) fn frame_warp_of(v: Option<&Value>) -> bool {
    match v {
        None => false,
        Some(Value::Bool(on)) => *on,
        Some(v) => {
            skipped(editor::FRAME_WARP, v);
            false
        }
    }
}

pub(super) fn frame_warp_reach_of(v: Option<&Value>) -> u32 {
    use crate::framewarp::{REACH_DEFAULT, REACHES};
    let Some(v) = v else { return REACH_DEFAULT };
    match v
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| REACHES.contains(n))
    {
        Some(tenths) => tenths,
        None => {
            skipped(editor::FRAME_WARP_REACH, v);
            REACH_DEFAULT
        }
    }
}

pub(super) fn frame_warp_edges_of(v: Option<&Value>) -> crate::framewarp::Edges {
    use crate::framewarp::Edges;
    let Some(v) = v else { return Edges::default() };
    match v.as_str().and_then(Edges::of_word) {
        Some(edges) => edges,
        None => {
            skipped(editor::FRAME_WARP_EDGES, v);
            Edges::default()
        }
    }
}

pub(super) fn anisotropy_of(v: Option<&Value>) -> coroq_gpu::textures::anisotropy::Level {
    use coroq_gpu::textures::anisotropy::Level;
    let Some(v) = v else { return Level::Auto };
    match v.as_str().and_then(Level::of_word) {
        Some(level) => level,
        None => {
            skipped(editor::ANISOTROPY, v);
            Level::Auto
        }
    }
}

pub(super) fn texture_sharpness_of(v: Option<&Value>) -> coroq_gpu::textures::sharpness::Sharpness {
    use coroq_gpu::textures::sharpness::Sharpness;
    let Some(v) = v else { return Sharpness::default() };
    match v.as_str().and_then(Sharpness::of_word) {
        Some(sharpness) => sharpness,
        None => {
            skipped(editor::TEXTURE_SHARPNESS, v);
            Sharpness::default()
        }
    }
}

pub(super) fn dlss_sharpener_of(
    v: Option<&Value>,
) -> coroq_gpu::presentation::upscale::sharpen::Sharpener {
    use coroq_gpu::presentation::upscale::sharpen::Sharpener;
    let Some(v) = v else {
        return Sharpener::default();
    };
    match v.as_str().and_then(Sharpener::of_word) {
        Some(sharpener) => sharpener,
        None => {
            skipped(editor::DLSS_SHARPENER, v);
            Sharpener::default()
        }
    }
}

pub(super) fn flag(key: &str, v: Value) -> Option<Option<bool>> {
    match v {
        Value::Bool(on) => Some(Some(on)),
        Value::Null => Some(None),
        v => {
            skipped(key, &v);
            None
        }
    }
}

fn performance(fields: &mut Map<String, Value>, launch: bool) {
    use crate::modules::system::priority::{self, Priority};
    let named = fields.get("process_priority").and_then(Value::as_str).and_then(Priority::of_word);
    word(fields, "process_priority", &editor::PRIORITIES, editor::PRIORITIES[0]);
    if launch {
        priority::start(named);
    }
    word(fields, "cpu_placement", &editor::PLACEMENTS, editor::PLACEMENTS[0]);
    word(fields, "efficient_cores", &editor::ECORES, editor::ECORES[0]);
    number(fields, "pipeline_workers", &editor::WORKERS, 0);
    if let Some(v) = fields.remove("keep_awake")
        && !v.is_boolean()
    {
        skipped("keep_awake", &v);
    }
}

fn frame_generation(fields: &mut Map<String, Value>) -> String {
    let multiplier = fields.remove("frame_generation_multiplier");
    let Some(v) = fields.remove("frame_generation") else { return "off".into() };
    let Some(word) = v.as_str().map(|s| s.trim().to_ascii_lowercase()) else {
        skipped("frame_generation", &v);
        return "off".into();
    };
    match word.as_str() {
        "off" | "2x" | "3x" | "4x" | "5x" | "6x" | "8x" | "dynamic" => word,
        "on" => match multiplier.as_ref().map(|m| (m, m.as_u64())) {
            None => "2x".into(),
            Some((_, Some(n @ (2 | 3 | 4 | 5 | 6 | 8)))) => format!("{n}x"),
            Some((m, _)) => {
                skipped("frame_generation_multiplier", m);
                "2x".into()
            }
        },
        _ => {
            skipped("frame_generation", &v);
            "off".into()
        }
    }
}

fn apply(opts: &mut [Opt], mut fields: Map<String, Value>, launch: bool) {
    let mode_given = fields.contains_key("dlss_mode");
    let mut choice = |key: &str, source: &str, text: &str| {
        let opt = opts
            .iter_mut()
            .find(|o| o.def.key == key)
            .expect("layer setting");
        set(opt, text, source);
    };
    let upscaler = word(
        &mut fields,
        "upscaler",
        &["auto", "dlss", "fsr", "xess", "native", "off"],
        "off",
    );
    choice(
        "upscaler",
        "upscaler",
        match upscaler {
            "auto" => "default",
            "native" => "off",
            s => s,
        },
    );
    if upscaler == "dlss" || fields.contains_key("dlss_mode") {
        let mode = word(
            &mut fields,
            "dlss_mode",
            &[
                "dlaa",
                "quality",
                "balanced",
                "performance",
                "ultra_performance",
                "custom",
            ],
            "default",
        );
        choice(
            "upscaler_mode",
            "dlss_mode",
            if mode == "ultra_performance" {
                "ultra performance"
            } else {
                mode
            },
        );
    }
    if let Some(v) = fields.remove("render_scale") {
        match v.as_u64().filter(|n| (33..=100).contains(n)) {
            Some(n) => choice("render_scale", "render_scale", &format!("{n}%")),
            None => skipped("render_scale", &v),
        }
    }
    choice("frame_generation", "frame_generation", &frame_generation(&mut fields));
    fields.remove("frame_generation_unlock");
    for key in RETIRED {
        fields.remove(key);
    }
    if let Some(displayed) = cap_frames_of(fields.remove(editor::CAP_FRAMES).as_ref())
        && launch
    {
        coroq_gpu::submission::frame::set_cap_frames(displayed);
    }
    if let Some(v) = fields.remove(editor::BACKGROUND_CAP) {
        match editor::background_cap_of(&v) {
            Some(fps) if launch => coroq_gpu::submission::frame::set_background_cap((fps > 0).then_some(fps)),
            Some(_) => {}
            None => skipped(editor::BACKGROUND_CAP, &v),
        }
    }
    if let Some(v) = fields.remove(editor::FRAME_RATE_VRR)
        && let Some(on) = flag(editor::FRAME_RATE_VRR, v)
        && launch
    {
        coroq_gpu::submission::frame::set_vrr(on == Some(true));
    }
    if let Some(v) = fields.remove(editor::FIRST_PERSON)
        && let Some(on) = flag(editor::FIRST_PERSON, v)
        && launch
    {
        crate::first_person::set(on == Some(true));
    }
    if let Some(v) = fields.remove(editor::FRAME_PACING)
        && let Some(on) = flag(editor::FRAME_PACING, v)
        && launch
    {
        coroq_gpu::submission::frame::set_frame_pacing(on != Some(false));
    }
    if let Some(v) = fields.remove(editor::RAIN_FIX)
        && let Some(on) = flag(editor::RAIN_FIX, v)
        && launch
    {
        crate::rain_fix::set(on != Some(false));
    }
    if let Some(v) = fields.remove(editor::FIRST_PERSON_FOV) {
        match editor::first_person_fov_of(&v) {
            Some(degrees) if launch => crate::first_person::set_fov(degrees),
            Some(_) => {}
            None => skipped(editor::FIRST_PERSON_FOV, &v),
        }
    }
    for (key, set) in [
        (editor::FOV_ON_FOOT, crate::camera_fov::set_on_foot as fn(u32)),
        (editor::FOV_VEHICLE, crate::camera_fov::set_vehicle),
    ] {
        if let Some(v) = fields.remove(key) {
            match editor::camera_fov_of(&v) {
                Some(degrees) if launch => set(degrees),
                Some(_) => {}
                None => skipped(key, &v),
            }
        }
    }
    if let Some(on) = fg_auto_of(fields.remove(editor::FG_AUTO).as_ref())
        && launch
    {
        coroq_gpu::presentation::framegen::automatic::set_setting(on);
    }
    if let Some(on) = fsr_rr_of(fields.remove(editor::FSR_RR).as_ref())
        && launch
    {
        coroq_gpu::presentation::upscale::regeneration::set_setting(on);
    }
    if let Some(on) = dlss_rr_of(fields.remove(editor::DLSS_RR).as_ref())
        && launch
    {
        coroq_gpu::presentation::upscale::rr::set_setting(on);
    }
    choice(
        "reflex",
        "reflex",
        word(&mut fields, "reflex", &["off", "on", "boost"], "off"),
    );
    let explicit_cap = fields.contains_key("frame_rate_cap");
    let cap_n = number(&mut fields, "frame_rate_cap", frame_cap_values(super::frame_rate_20_offered()), 0);
    let cap_forces = explicit_cap && cap_n != 30;
    super::measured::set_player_cap(cap_forces.then_some(cap_n as u32));
    let cap = if cap_n == 0 { "unlocked".into() } else { cap_n.to_string() };
    if explicit_cap {
        choice("frame_rate", "frame_rate_cap", if cap_forces { &cap } else { "default" });
    }

    if let Some(v) = fields.remove("sharpen") {
        let strength = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok());
        if let Some(n) = strength.filter(|n| (0.0..=1.0).contains(n)) {
            choice(
                "upscaler_sharpening",
                "sharpen",
                &format!("{:.1}", (n * 10.0).round() / 10.0),
            );
        } else {
            skipped("sharpen", &v);
        }
    }
    let preset = fields.contains_key("dlss_preset").then(|| {
        match word(
            &mut fields,
            "dlss_preset",
            &["default", "recommended", "j", "k", "l", "m"],
            "default",
        ) {
            "recommended" => coroq_gpu::presentation::upscale::dlss::PRESET_RECOMMENDED,
            "j" => 10,
            "k" => 11,
            "l" => 12,
            "m" => 13,
            _ => 0,
        }
    });
    if launch {
        coroq_gpu::presentation::upscale::dlss::configure_launcher(preset);
    }
    if let Some(v) = fields.remove(editor::ANTI_LAG)
        && let Some(on) = anti_lag_of(Some(&v))
        && launch
    {
        coroq_gpu::presentation::antilag::set(on);
    }
    let warp = frame_warp_of(fields.remove(editor::FRAME_WARP).as_ref());
    let reach = frame_warp_reach_of(fields.remove(editor::FRAME_WARP_REACH).as_ref());
    let edges = frame_warp_edges_of(fields.remove(editor::FRAME_WARP_EDGES).as_ref());
    if launch {
        crate::framewarp::set_setting(warp);
        crate::framewarp::set_reach(reach);
        crate::framewarp::set_edges(edges);
    }
    let anisotropy = anisotropy_of(fields.remove(editor::ANISOTROPY).as_ref());
    if launch {
        coroq_gpu::textures::anisotropy::set(anisotropy);
    }
    let sharpness = texture_sharpness_of(fields.remove(editor::TEXTURE_SHARPNESS).as_ref());
    if launch {
        coroq_gpu::textures::sharpness::set(sharpness);
    }
    let sharpener = dlss_sharpener_of(fields.remove(editor::DLSS_SHARPENER).as_ref());
    if launch {
        coroq_gpu::presentation::upscale::sharpen::set(sharpener);
    }
    for upscaler in editor::SHARPENED {
        let key = editor::kept_sharpen_key(upscaler);
        if let Some(v) = fields.remove(&key)
            && !v.is_null()
            && v.as_f64().is_none_or(|n| !(0.0..=1.0).contains(&n))
        {
            skipped(&key, &v);
        }
    }
    if fields.contains_key("ray_tracing_mode") {
        let on = word(&mut fields, "ray_tracing_mode", &["dxr", "off", "console"], "dxr") != "off";
        if launch {
            coroq_gpu::raytracing::structures::configure(on);
        }
    }
    word(
        &mut fields,
        "rt_off_light",
        &editor::RT_OFF_LIGHTS,
        "uniform",
    );
    if fields.contains_key("alias_share") {
        let share = match word(&mut fields, "alias_share", &["auto", "on", "off"], "auto") {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        };
        if launch {
            coroq_gpu::memory::card_budget::set_share_setting(share);
        }
    }
    {
        use coroq_gpu::memory::pager::texture_budget::{self, Mode};
        let mode = Mode::parse(word(&mut fields, "texture_budget", &texture_budget::WORDS, Mode::Game.word()));
        if launch && mode != Mode::Game {
            texture_budget::set_startup(mode);
        }
    }
    if let Some(value) = fields.remove("vram_limit_mb") {
        let mb = super::editor::limit_mib(&value).unwrap_or_else(|| {
            skipped("vram_limit_mb", &value);
            0
        });
        if launch {
            coroq_gpu::memory::card_budget::set_file_limit(mb);
        }
    }
    for key in WORLD {
        if let Some(v) = fields.remove(key) {
            let taken = v.as_u64().is_some_and(|n| {
                let opt = opts.iter_mut().find(|o| o.def.key == key).expect("a world option");
                opt.def.choices.iter().any(|c| (c.value * 100.0).round() as u64 == n) && set(opt, &format!("{n}%"), key)
            });
            if !taken && !v.is_null() {
                skipped(key, &v);
            }
        }
    }
    if let Some(v) = fields.remove("mfg_unlocker") {
        let on = flag("mfg_unlocker", v).flatten();
        if launch {
            coroq_gpu::presentation::framegen::unlocker::set_setting(on);
        }
    }
    if let Some(v) = fields.remove("dlss_fg_rtx2030") {
        let on = flag("dlss_fg_rtx2030", v).flatten();
        if launch {
            coroq_gpu::presentation::framegen::unlocker::set_route_setting(on);
        }
    }
    if let Some(v) = fields.remove("xefg_mfg") {
        let on = flag("xefg_mfg", v).flatten();
        if launch {
            coroq_gpu::presentation::framegen::xefg_mfg::set_setting(on);
        }
    }
    if let Some(v) = fields.remove(editor::VENDOR_LATENCY) {
        let on = flag(editor::VENDOR_LATENCY, v).flatten();
        if launch {
            coroq_gpu::presentation::low_latency::set_requested(on == Some(true));
        }
    }
    for (key, effect) in editor::SCREEN_EFFECTS {
        if let Some(v) = fields.remove(key) {
            let kept = flag(key, v).flatten();
            if launch {
                match effect {
                    super::effects::Effect::Program(shader) => coroq_gpu::pipeline::screen_effects::set_setting(shader, kept),
                    super::effects::Effect::Timecycle(fx) => crate::screen_fx::set(
                        fx,
                        super::effects::timecycle_off(kept == Some(false), std::env::var(fx.switch_name()).ok().as_deref()),
                    ),
                    super::effects::Effect::Camera(_) => {}
                }
            }
        } else if launch && let super::effects::Effect::Timecycle(fx) = effect {
            crate::screen_fx::set(fx, super::effects::timecycle_off(false, std::env::var(fx.switch_name()).ok().as_deref()));
        }
    }
    performance(&mut fields, launch);
    super::switches::take(&mut fields, skipped);
    for (key, v) in fields {
        match (key.as_str(), v) {
            ("format" | "version" | "updated_at" | "updated_by" | "recommended" | "preset" | "custom", _) => {}
            ("language", v) => {
                if !v.is_null() && lang::Choice::of_file(v.as_str()).is_none() {
                    skipped("language", &v);
                }
            }
            ("console_request", v) => {
                if !v.is_null() && v.as_str().is_none_or(|word| !editor::CONSOLES.contains(&Some(word))) {
                    skipped("console_request", &v);
                }
            }
            ("display", _) => {}
            ("audio", Value::Object(a)) => {
                if launch {
                    audio(a);
                }
            }
            ("frame_generator" | "texture_detail", v) => {
                if !opts
                    .iter_mut()
                    .find(|o| o.def.key == key)
                    .is_some_and(|o| text_of(&v).is_some_and(|s| set(o, &s, &key)))
                {
                    skipped(&key, &v);
                }
            }
            ("title_settings", Value::Object(picks)) => {
                for (field, pick) in picks {
                    let source = format!("title_settings.{field}");
                    if RETIRED.contains(&source.as_str()) {
                        continue;
                    }
                    if field == "frame_rate" && cap_forces {
                        if text_of(&pick).as_deref() != Some(cap.as_str()) {
                            skipped(&source, &pick);
                        }
                        continue;
                    }
                    let opt = opts
                        .iter_mut()
                        .find(|o| o.def.key == field && o.def.target.writes_guest_block());
                    if !opt.is_some_and(|o| text_of(&pick).is_some_and(|s| set(o, &s, &source))) {
                        skipped(&source, &pick);
                    }
                }
            }
            (_, v) => unapplied(&key, &v, mode_given),
        }
    }
}

#[cfg(test)]
mod start_tests {
    use super::{DlssFgAtStart, Picked, dlss_fg_of, more_than, rays_and_light, start_of, unless_paused};
    use coroq_gpu::presentation::framegen::dlssfg::Generator;
    use coroq_gpu::presentation::middle_image::{FSR4, FSR4_LIGHT, Generates, GivesWay, RECONSTRUCTION, unsupported};
    use serde_json::{Map, Value, json};

    fn file(generation: Option<&str>, generator: Option<&str>) -> Map<String, Value> {
        let mut fields = Map::new();
        if let Some(g) = generation {
            fields.insert("frame_generation".into(), json!(g));
        }
        if let Some(g) = generator {
            fields.insert("frame_generator".into(), json!(g));
        }
        fields
    }

    #[test]
    fn the_preparation_takes_the_rays_and_the_light_of_the_settings() {
        let of = |text: &str| rays_and_light(Some(&serde_json::from_str(text).unwrap()));
        assert_eq!(rays_and_light(None), [true; 2]);
        assert_eq!(of("{}"), [true; 2]);
        assert_eq!(of(r#"{"ray_tracing_mode":"dxr","rt_off_light":"uniform"}"#), [true; 2]);
        assert_eq!(of(r#"{"ray_tracing_mode":null,"rt_off_light":null}"#), [true; 2]);
        assert_eq!(of(r#"{"ray_tracing_mode":" Off "}"#), [false, true]);
        assert_eq!(of(r#"{"ray_tracing_mode":"off","rt_off_light":"off"}"#), [false, false]);
    }

    #[test]
    fn the_extra_frames_know_what_the_game_starts_with() {
        let start = |fields: Value, var: Option<(&str, &str)>| {
            let var = |env: &str| var.filter(|&(name, _)| name == env).map(|(_, word)| word.to_owned());
            let start = start_of(fields.as_object(), var);
            (start.gives_way.is_some(), start.rays_off)
        };
        for plain in [
            Value::Null,
            json!({}),
            json!({ "frame_generation": "off", "upscaler": "dlss", "dlss_nr": "off", "dlss_rr": false, "frame_warp": false }),
            json!({ "upscaler": "auto" }),
            json!({ "upscaler": "off", "dlss_rr": true }),
            json!({ "dlss_rr": true }),
            json!({ "dlss_nr": "on" }),
            json!({ "dlss_nr": "auto" }),
            json!({ "frame_generation": "2x" }),
            json!({ "frame_generation": "dynamic", "frame_generator": "xess", "upscaler": "fsr" }),
            json!({ "frame_generation": "6x", "frame_generator": "dlss", "upscaler": "dlss", "dlss_rr": true }),
        ] {
            assert_eq!(start(plain.clone(), None), (false, false), "{plain}");
        }
        for apart in [
            json!({ "frame_generation": "2x", "frame_warp": true }),
            json!({ "frame_warp": true }),
        ] {
            assert_eq!(start(apart.clone(), None), (true, false), "{apart}");
        }
        let by = |fields: Value| start_of(fields.as_object(), |env| (env == "COROQ_NR_ASYNC").then(|| "1".to_owned())).gives_way;
        assert_eq!(by(json!({ "frame_warp": true })), Some(GivesWay::FrameWarp));
        assert_eq!(by(json!({ "dlss_nr": "on" })), Some(GivesWay::Neural));
        assert_eq!(by(json!({ "dlss_nr": "on", "frame_warp": true })), Some(GivesWay::Neural), "one is named, the first");
        let generates = |fields: Value, var: Option<(&str, &str)>| {
            let var = |env: &str| var.filter(|&(name, _)| name == env).map(|(_, word)| word.to_owned());
            start_of(fields.as_object(), var).generates
        };
        let (dlss, fsr, xess) = (Some(Generator::Dlss), Some(Generator::Fsr), Some(Generator::Xess));
        let doubled = json!({ "frame_generation": "2x", "frame_generator": "dlss" });
        for (fields, var, asked) in [
            (Value::Null, None, None),
            (json!({ "frame_generation": "off", "frame_generator": "dlss" }), None, None),
            (json!({ "frame_generation": "2x" }), None, Some((None, true))),
            (json!({ "frame_generation": "on", "frame_generator": "auto" }), None, Some((None, true))),
            (json!({ "frame_generation": "on", "frame_generation_multiplier": 4 }), None, Some((None, false))),
            (json!({ "frame_generation": "6x", "frame_generator": "dlss" }), None, Some((dlss, false))),
            (json!({ "frame_generation": "dynamic", "frame_generator": "dlss" }), None, Some((dlss, false))),
            (json!({ "frame_generation": "2x", "frame_generator": "fsr" }), None, Some((fsr, true))),
            (json!({ "frame_generation": "4x", "frame_generator": "xess" }), None, Some((xess, false))),
            (json!({ "frame_generation": "2x", "frame_generator": "2" }), None, Some((None, true))),
            (doubled.clone(), None, Some((dlss, true))),
            (doubled.clone(), Some(("COROQ_FRAME_GENERATION", "5")), Some((dlss, false))),
            (doubled.clone(), Some(("COROQ_FRAME_GENERATION", "0")), None),
            (doubled.clone(), Some(("COROQ_FRAME_GENERATOR", "2")), Some((fsr, true))),
            (doubled.clone(), Some(("COROQ_FRAME_GENERATOR", "3")), Some((xess, true))),
            (doubled, Some(("COROQ_FRAME_GENERATOR", "nis")), Some((dlss, true))),
            (Value::Null, Some(("COROQ_FRAME_GENERATION", "4")), Some((None, false))),
        ] {
            assert_eq!(generates(fields.clone(), var), asked.map(|(by, twice)| Generates { by, twice }), "{fields}, {var:?}");
        }
        for upscaler in ["dlss", "auto"] {
            let rebuilt = json!({ "upscaler": upscaler, "dlss_rr": true });
            assert_eq!(start(rebuilt.clone(), None), (unsupported(RECONSTRUCTION), false), "{rebuilt}");
            for (word, apart) in [("1", false), ("on", false), ("0", true), (" off ", true)] {
                let told = Some(("COROQ_MIDDLE_IMAGE_RR", word));
                assert_eq!(start(rebuilt.clone(), told), (apart, false), "{rebuilt}, {word}");
            }
        }
        assert_eq!(start(json!({ "upscaler": "xess" }), None), (unsupported("xess"), false));
        assert_eq!(start(json!({ "upscaler": "fsr" }), None), (false, false), "the card says which FSR");
        for (version, fsr) in [
            (json!("auto"), None),
            (Value::Null, None),
            (json!("3.1"), Some("fsr")),
            (json!("4"), Some(FSR4)),
            (json!("v4.1.2"), Some(FSR4)),
            (json!("4-light"), Some(FSR4_LIGHT)),
        ] {
            for upscaler in ["fsr", "auto", "dlss"] {
                let fields = json!({ "upscaler": upscaler, "fsr_version": version });
                let start = start_of(fields.as_object(), |_| None);
                let seen = (start.gives_way.is_some(), start.by_fsr, start.upscaler_by_card, start.fsr);
                assert_eq!(seen, (false, upscaler == "fsr", upscaler == "auto", fsr), "{fields}");
            }
        }
        assert_eq!(start(json!({ "ray_tracing_mode": "off", "upscaler": "dlss", "dlss_rr": true }), None), (false, true), "nothing to rebuild");
        for (env, word, apart) in [
            ("COROQ_UPSCALER", "XeSS", unsupported("xess")),
            ("COROQ_DLSS_NR", "1", false),
            ("COROQ_DLSS_RR", "1", unsupported(RECONSTRUCTION)),
            ("COROQ_FRAME_WARP", "1", true),
            ("COROQ_FRAME_WARP", "", false),
        ] {
            assert_eq!(start(json!({ "upscaler": "dlss" }), Some((env, word))).0, apart, "{env}={word}");
        }
        for (switch, word, apart) in [
            ("COROQ_MIDDLE_IMAGE_NEURAL", "1", false),
            ("COROQ_MIDDLE_IMAGE_NEURAL", "", false),
            ("COROQ_MIDDLE_IMAGE_NEURAL", "0", true),
            ("COROQ_MIDDLE_IMAGE_NEURAL", "off", true),
            ("COROQ_NR_ASYNC", "1", true),
            ("COROQ_NR_ASYNC", "0", false),
        ] {
            for neural in ["on", "auto"] {
                assert_eq!(start(json!({ "dlss_nr": neural }), Some((switch, word))).0, apart, "DLSS 5 {neural}, {switch}=\"{word}\"");
            }
        }
        let warped = json!({ "frame_warp": true });
        assert_eq!(start(warped.clone(), Some(("COROQ_FRAME_WARP", "0"))), (false, false), "the variable goes first");
        assert_eq!(start(warped.clone(), Some(("COROQ_FRAME_WARP", "auto"))), (true, false), "the setting decides");
        for (word, gives_way) in [("1", false), ("dlss", true), ("0", true), ("", true)] {
            let both = Some(("COROQ_MIDDLE_IMAGE_GENERATED", word));
            assert_eq!(start(warped.clone(), both).0, gives_way, "Frame Warp and the extra frames, asked for by \"{word}\"");
        }
        for (word, always) in [(json!("on"), true), (json!(" On "), true), (json!("auto"), false), (json!("off"), false), (Value::Null, false)] {
            assert_eq!(start_of(json!({ "middle_image": word }).as_object(), |_| None).always, always, "{word}");
        }
        let by_card = |fields: Value, word: Option<&str>| {
            let var = |env: &str| word.filter(|_| env == "COROQ_UPSCALER").map(str::to_owned);
            start_of(fields.as_object(), var).upscaler_by_card
        };
        assert!(by_card(json!({ "upscaler": "auto" }), None) && by_card(json!({ "upscaler": "dlss" }), Some("Auto")));
        for chosen in [Value::Null, json!({}), json!({ "upscaler": "off" }), json!({ "upscaler": "dlss" })] {
            assert!(!by_card(chosen.clone(), None), "{chosen}");
        }
        assert!(!by_card(json!({ "upscaler": "auto" }), Some("dlss")), "the variable goes first");
        let regenerates = |fields: Value, var: Option<(&str, &str)>| {
            let var = |env: &str| var.filter(|&(name, _)| name == env).map(|(_, word)| word.to_owned());
            start_of(fields.as_object(), var).regenerates
        };
        for upscaler in ["fsr", "auto"] {
            assert!(regenerates(json!({ "upscaler": upscaler, "fsr_rr": true }), None), "{upscaler}");
        }
        for without in [
            json!({ "upscaler": "fsr" }),
            json!({ "upscaler": "fsr", "fsr_rr": false }),
            json!({ "upscaler": "dlss", "fsr_rr": true }),
            json!({ "upscaler": "xess", "fsr_rr": true }),
            json!({ "upscaler": "fsr", "fsr_rr": true, "ray_tracing_mode": "off" }),
        ] {
            assert!(!regenerates(without.clone(), None), "{without}");
        }
        assert!(regenerates(json!({ "upscaler": "fsr" }), Some(("COROQ_FSR_RR", "1"))));
        assert!(!regenerates(json!({ "upscaler": "fsr", "fsr_rr": true }), Some(("COROQ_FSR_RR", "0"))));
        for (setting, asked) in [(json!(true), true), (json!(false), false), (Value::Null, false)] {
            let fields = json!({ "upscaler": "fsr", "fsr_rr": setting });
            assert_eq!(regenerates(fields.clone(), Some(("COROQ_FSR_RR", " Auto "))), asked, "{fields}");
        }
    }

    #[test]
    fn generation_paused_after_lost_cards_takes_no_route_at_the_start() {
        use DlssFgAtStart::*;
        let picks = [(None, Picked::Auto), (Some(Generator::Dlss), Picked::Dlss), (Some(Generator::Fsr), Picked::Fsr), (Some(Generator::Xess), Picked::Xess)];
        for (generator, picked) in picks {
            for asked in [Asked, OtherGenerator] {
                assert_eq!(unless_paused(asked, generator, |by| by == picked), Off, "{picked:?}");
                assert_eq!(unless_paused(asked, generator, |by| by != picked), asked, "{picked:?}: another generator is paused");
            }
            assert_eq!(unless_paused(Off, generator, |_| unreachable!("off: nothing is read")), Off);
        }
    }

    #[test]
    fn the_route_is_wanted_only_for_dlss_frame_generation_at_the_start() {
        use DlssFgAtStart::*;
        assert_eq!(dlss_fg_of(None, None, None), None);
        assert_eq!(dlss_fg_of(Some(&file(None, None)), None, None), Some(Off));
        assert_eq!(dlss_fg_of(Some(&file(Some("off"), Some("dlss"))), None, None), Some(Off));
        for generation in ["2x", "4x", "dynamic", "on"] {
            assert_eq!(dlss_fg_of(Some(&file(Some(generation), None)), None, None), Some(Asked), "{generation}");
            assert_eq!(dlss_fg_of(Some(&file(Some(generation), Some("auto"))), None, None), Some(Asked));
            assert_eq!(dlss_fg_of(Some(&file(Some(generation), Some("dlss"))), None, None), Some(Asked));
            assert_eq!(dlss_fg_of(Some(&file(Some(generation), Some("fsr"))), None, None), Some(OtherGenerator));
            assert_eq!(dlss_fg_of(Some(&file(Some(generation), Some("xess"))), None, None), Some(OtherGenerator));
        }
        let fsr = file(Some("2x"), Some("fsr"));
        assert_eq!(dlss_fg_of(Some(&fsr), None, Some("1")), Some(Asked));
        assert_eq!(dlss_fg_of(Some(&fsr), None, Some("dlss")), Some(Asked));
        assert_eq!(dlss_fg_of(Some(&fsr), Some("0"), None), Some(Off));
        assert_eq!(dlss_fg_of(None, Some("2"), None), Some(Asked));
        assert_eq!(dlss_fg_of(None, Some("2"), Some("2")), Some(OtherGenerator));
        assert_eq!(dlss_fg_of(None, Some("off"), None), Some(Off));
        assert_eq!(dlss_fg_of(None, Some("7"), None), None);
        assert_eq!(dlss_fg_of(Some(&file(Some("3x"), None)), Some("bad"), Some("auto")), Some(Asked));
    }

    #[test]
    fn a_start_beyond_2x_or_4x_is_told_from_the_file_or_the_environment() {
        for (word, beyond) in [
            ("off", [false; 2]),
            ("2x", [false; 2]),
            ("on", [false; 2]),
            ("bad", [false; 2]),
            ("3x", [true, false]),
            ("4x", [true, false]),
            ("5x", [true; 2]),
            ("8x", [true; 2]),
            ("dynamic", [true; 2]),
        ] {
            assert_eq!([2, 4].map(|most| more_than(most, Some(&file(Some(word), None)), None)), beyond, "{word}");
        }
        for (word, beyond) in [("0", [false; 2]), ("1", [false; 2]), ("2", [true, false]), ("3", [true, false]), ("4", [true; 2])] {
            assert_eq!([2, 4].map(|most| more_than(most, None, Some(word))), beyond, "as many generated as {word}");
        }
        let older = |many: u32| {
            let mut older = file(Some("on"), None);
            older.insert("frame_generation_multiplier".into(), json!(many));
            [2, 4].map(|most| more_than(most, Some(&older), None))
        };
        assert_eq!([2, 3, 4, 6].map(older), [[false; 2], [true, false], [true, false], [true; 2]]);
        assert!(more_than(2, Some(&file(Some("2x"), None)), Some("2")));
        assert!(!more_than(2, Some(&file(Some("4x"), None)), Some("2x")));
        assert!(more_than(2, Some(&file(Some("4x"), None)), Some("bad")));
        assert!(!more_than(2, None, None));
    }
}

#[cfg(test)]
mod older_files {
    use super::{Opt, RETIRED, apply};
    use coroq_game::settings::PLAYER_OPTIONS;
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};
    use tracing::{Event, Level, Metadata, field::Field, field::Visit, span};

    #[derive(Clone, Default)]
    struct Warnings(Arc<Mutex<Vec<String>>>);

    impl Visit for Warnings {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                self.0.lock().unwrap().push(format!("{value:?}"));
            }
        }
    }

    impl tracing::Subscriber for Warnings {
        fn enabled(&self, metadata: &Metadata<'_>) -> bool {
            *metadata.level() <= Level::WARN
        }
        fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
            span::Id::from_u64(1)
        }
        fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
        fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
        fn event(&self, event: &Event<'_>) {
            event.record(&mut self.clone());
        }
        fn enter(&self, _: &span::Id) {}
        fn exit(&self, _: &span::Id) {}
    }

    fn read(title: Value) -> (Vec<&'static str>, Vec<String>) {
        let opt = |def| Opt { def, wanted: None, running: None, queued: None, title: None, env: None };
        let mut opts: Vec<Opt> = PLAYER_OPTIONS.iter().map(opt).collect();
        let file = json!({ "format": "coroq-graphics", "version": 1, "frame_generation_pause": true, "title_settings": title });
        let warnings = Warnings::default();
        tracing::subscriber::with_default(warnings.clone(), || apply(&mut opts, file.as_object().unwrap().clone(), false));
        let asked = opts.iter().filter(|o| o.wanted.is_some() && o.def.target.writes_guest_block()).map(|o| o.def.key).collect();
        (asked, std::mem::take(&mut *warnings.0.lock().unwrap()))
    }

    #[test]
    fn settings_that_are_gone_are_left_out_without_a_warning() {
        let gone = RETIRED.iter().filter_map(|path| path.strip_prefix("title_settings.")).map(|key| (key, json!("ultra")));
        let title: Value = gone.chain([("lod_scale", json!("2"))]).collect();
        assert_eq!(read(title), (vec!["lod_scale"], Vec::new()));
        let unknown = || read(json!({ "no_such_setting": "1" }));
        unknown();
        let (asked, said) = unknown();
        assert!(asked.is_empty() && said.len() == 1 && said[0].contains("title_settings.no_such_setting"), "{asked:?} {said:?}");
    }
}
