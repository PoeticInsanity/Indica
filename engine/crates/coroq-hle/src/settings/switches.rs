// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_gpu::presentation::upscale::nr;
use serde_json::{Map, Value};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Card {
    Any,
    Amd,
    Nvidia,
    Rtx50,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Place {
    Picture,
    Upscaling,
    Fsr,
    Reconstruction,
    Generation,
    RayTracing,
    Game,
    Performance,
    Controls,
    Pad,
    Sound,
    Hidden,
}

pub(super) struct Switch {
    pub key: &'static str,
    pub env: &'static str,
    pub words: &'static [&'static str],
    pub values: &'static [Option<&'static str>],
    pub card: Card,
    pub place: Place,
}

const ON_OFF: [&str; 2] = ["off", "on"];
const KEPT_ON: [&str; 2] = ["on", "off"];
const AUTO_ON_OFF: [&str; 3] = ["auto", "on", "off"];
const AUTO_OFF: [&str; 2] = ["auto", "off"];
const LEFT_ON: [Option<&str>; 2] = [None, Some("off")];
const NR_STRENGTHS: [&str; 9] = ["default", "0", "10", "25", "50", "75", "100", "150", "200"];
const NR_VALUES: [Option<&str>; 9] =
    [None, Some("0"), Some("0.1"), Some("0.25"), Some("0.5"), Some("0.75"), Some("1"), Some("1.5"), Some("2")];

const fn opt_in(key: &'static str, env: &'static str, card: Card, place: Place) -> Switch {
    Switch { key, env, words: &ON_OFF, values: &[None, Some("1")], card, place }
}

const fn kept_on(key: &'static str, env: &'static str, card: Card, place: Place) -> Switch {
    Switch { key, env, words: &KEPT_ON, values: &[None, Some("0")], card, place }
}

pub(super) const SWITCHES: [Switch; 74] = [
    Switch {
        key: "dlss_nr",
        env: "COROQ_DLSS_NR",
        words: &["off", "auto", "on"],
        values: &[None, Some("auto"), Some("1")],
        card: Card::Rtx50,
        place: Place::Upscaling,
    },
    kept_on("render_grid", "COROQ_RENDER_GRID", Card::Any, Place::Upscaling),
    kept_on("menu_fg_pause", "COROQ_MENU_FG_PAUSE", Card::Any, Place::Generation),
    Switch {
        key: "rt_hold_frames",
        env: "COROQ_RT_HOLD_FRAMES",
        words: &AUTO_OFF,
        values: &[None, Some("0")],
        card: Card::Any,
        place: Place::RayTracing,
    },
    Switch {
        key: "rt_compact_prebuilt",
        env: "COROQ_RT_COMPACT_PREBUILT",
        words: &AUTO_ON_OFF,
        values: &[None, Some("1"), Some("0")],
        card: Card::Any,
        place: Place::Hidden,
    },
    opt_in("indirect_guard", "COROQ_INDIRECT_GUARD", Card::Any, Place::Performance),
    Switch {
        key: "amd_glass_prepass",
        env: "COROQ_AMD_GLASS_PREPASS",
        words: &AUTO_ON_OFF,
        values: &[None, Some("1"), Some("0")],
        card: Card::Amd,
        place: Place::Performance,
    },
    kept_on("amd_wave32", "COROQ_AMD_WAVE32", Card::Amd, Place::Hidden),
    kept_on("window_lights_fix", "COROQ_WINDOW_EMISSIVE_BARRIER", Card::Any, Place::Hidden),
    Switch {
        key: "zlib_decoder",
        env: "COROQ_INFLATE",
        words: &["libdeflate", "zlib-rs"],
        values: &[None, Some("zlib-rs")],
        card: Card::Any,
        place: Place::Hidden,
    },
    Switch {
        key: "zlib_cache_mb",
        env: "COROQ_INFLATE_CACHE_MB",
        words: &["auto", "off", "256", "512", "1024"],
        values: &[None, Some("0"), Some("256"), Some("512"), Some("1024")],
        card: Card::Any,
        place: Place::Hidden,
    },
    Switch {
        key: "driver_cache_trim",
        env: "COROQ_DRIVER_CACHE_TRIM",
        words: &AUTO_OFF,
        values: &[None, Some("0")],
        card: Card::Nvidia,
        place: Place::Hidden,
    },
    kept_on("shared_pressure", "COROQ_SHARED_PRESSURE", Card::Any, Place::Hidden),
    kept_on("world_targets_room", "COROQ_WORLD_TARGETS_ROOM", Card::Any, Place::Hidden),
    Switch {
        key: "copy_heap_mib",
        env: "COROQ_COPY_HEAP_MIB",
        words: &["auto", "4", "8", "16"],
        values: &[None, Some("4"), Some("8"), Some("16")],
        card: Card::Any,
        place: Place::Hidden,
    },
    kept_on("barrier_merge", "COROQ_BARRIER_MERGE", Card::Any, Place::Hidden),
    kept_on("barrier_skip_reads", "COROQ_BARRIER_SKIP_READS", Card::Any, Place::Hidden),
    kept_on("transition_runs", "COROQ_TRANSITION_RUNS", Card::Any, Place::Hidden),
    kept_on("coalesce_list_barriers", "COROQ_COALESCE_LIST_BARRIERS", Card::Any, Place::Hidden),
    kept_on("queue_layer_barriers", "COROQ_QUEUE_LAYER_BARRIERS", Card::Any, Place::Hidden),
    kept_on("coalesce_mixed_barriers", "COROQ_COALESCE_MIXED_BARRIERS", Card::Any, Place::Hidden),
    kept_on("skip_intro", "COROQ_SKIP_INTRO", Card::Any, Place::Game),
    kept_on("weather_fix", "COROQ_WEATHER_RELEASE", Card::Any, Place::Hidden),
    Switch {
        key: "recording_threads",
        env: "COROQ_SUBRENDER_WORKERS",
        words: &["auto", "5", "6", "7", "8"],
        values: &[None, Some("5"), Some("6"), Some("7"), Some("8")],
        card: Card::Any,
        place: Place::Hidden,
    },
    opt_in("async_compute_queue", "COROQ_ASYNC_COMPUTE", Card::Any, Place::Hidden),
    kept_on("file_cache", "COROQ_FILE_BUFFERED", Card::Any, Place::Hidden),
    Switch {
        key: "frame_latency",
        env: "COROQ_FRAME_LATENCY",
        words: &["off", "1", "2"],
        values: &[None, Some("1"), Some("2")],
        card: Card::Any,
        place: Place::Hidden,
    },
    kept_on("stream_pool_12g", "COROQ_STREAM_POOL_12G", Card::Any, Place::Hidden),
    kept_on("hdr_refresh", "COROQ_HDR_REFRESH", Card::Any, Place::Hidden),
    Switch {
        key: "dlss_keep_sr",
        env: "COROQ_DLSS_KEEP_SR",
        words: &AUTO_ON_OFF,
        values: &[None, Some("1"), Some("0")],
        card: Card::Nvidia,
        place: Place::Hidden,
    },
    Switch {
        key: "rr_reflections",
        env: "COROQ_RR_RT_BLEND",
        words: &["title", "strip", "raw"],
        values: &[None, Some("strip"), Some("raw")],
        card: Card::Nvidia,
        place: Place::Hidden,
    },
    Switch {
        key: "rr_model",
        env: "COROQ_RR_PRESET",
        words: &["auto", "d", "e", "f", "default"],
        values: &[None, Some("d"), Some("e"), Some("f"), Some("default")],
        card: Card::Nvidia,
        place: Place::Hidden,
    },
    kept_on("fg_motion_repair", "COROQ_FG_MOTION_REPAIR", Card::Any, Place::Hidden),
    Switch {
        key: "rt_tuning",
        env: "COROQ_RT_ULTRA",
        words: &["off", "auto", "crisp", "max", "raw"],
        values: &[None, Some("auto"), Some("crisp"), Some("max"), Some("raw")],
        card: Card::Any,
        place: Place::RayTracing,
    },
    opt_in("gi_ultra", "COROQ_RT_GI_ULTRA", Card::Any, Place::RayTracing),
    opt_in("rt_experimental", "COROQ_RT_EXPERIMENTAL", Card::Any, Place::Hidden),
    Switch {
        key: "rt_probes",
        env: "COROQ_RT_Q3_PROBES",
        words: &["32", "16", "8"],
        values: &[None, Some("16"), Some("8")],
        card: Card::Any,
        place: Place::Hidden,
    },
    kept_on("hair_shadows", "COROQ_HAIR_TILE_SHADOWS", Card::Any, Place::Hidden),
    Switch {
        key: "camera_turn",
        env: "COROQ_MOUSE_TURN_UNCLAMPED",
        words: &["all", "mouse", "title"],
        values: &[None, Some("mouse"), Some("0")],
        card: Card::Any,
        place: Place::Controls,
    },
    Switch {
        key: "audio_cores",
        env: "COROQ_AUDIO_CORES",
        words: &["fast", "primary", "all"],
        values: &[None, Some("primary"), Some("all")],
        card: Card::Any,
        place: Place::Hidden,
    },
    opt_in("audio_realtime", "COROQ_AUDIO_MMCSS", Card::Any, Place::Hidden),
    Switch {
        key: "dlss_nr_strength",
        env: "COROQ_DLSS_NR_STRENGTH",
        words: &["100", "80", "60", "40", "20"],
        values: &[None, Some("80"), Some("60"), Some("40"), Some("20")],
        card: Card::Rtx50,
        place: Place::Hidden,
    },
    Switch {
        key: "dlss_nr_passes",
        env: "COROQ_DLSS_NR_PASSES",
        words: &["1", "2", "3"],
        values: &[None, Some("2"), Some("3")],
        card: Card::Rtx50,
        place: Place::Hidden,
    },
    Switch {
        key: "dlss_nr_intensity",
        env: "COROQ_DLSS_NR_INTENSITY",
        words: &NR_STRENGTHS,
        values: &NR_VALUES,
        card: Card::Rtx50,
        place: Place::Hidden,
    },
    Switch {
        key: "dlss_nr_detail",
        env: "COROQ_DLSS_NR_STRUCTURE",
        words: &NR_STRENGTHS,
        values: &NR_VALUES,
        card: Card::Rtx50,
        place: Place::Hidden,
    },
    Switch {
        key: "dlss_nr_tone",
        env: "COROQ_DLSS_NR_TONE",
        words: &NR_STRENGTHS,
        values: &NR_VALUES,
        card: Card::Rtx50,
        place: Place::Hidden,
    },
    Switch {
        key: "dlss_nr_faces",
        env: "COROQ_DLSS_NR_SKIN",
        words: &NR_STRENGTHS,
        values: &NR_VALUES,
        card: Card::Rtx50,
        place: Place::Hidden,
    },
    Switch {
        key: "tree_distance",
        env: "COROQ_TREE_DISTANCE",
        words: &["100%", "150%", "200%", "300%", "400%"],
        values: &[None, Some("150"), Some("200"), Some("300"), Some("400")],
        card: Card::Any,
        place: Place::Picture,
    },
    kept_on("trees_after_world", "COROQ_TREES_AFTER_WORLD", Card::Any, Place::Hidden),
    Switch {
        key: "dolby_vision",
        env: "COROQ_DOLBY_VISION",
        words: &AUTO_ON_OFF,
        values: &[None, Some("on"), Some("off")],
        card: Card::Any,
        place: Place::Picture,
    },
    opt_in("dolby_vision_hold", "COROQ_DOLBY_VISION_HOLD", Card::Any, Place::Picture),
    kept_on("resizable_bar", "COROQ_REBAR", Card::Any, Place::Hidden),
    Switch {
        key: "dlss_nr_scale",
        env: "COROQ_DLSS_NR_SCALE",
        words: &["100", "75", "50", "25"],
        values: &[None, Some("75"), Some("50"), Some("25")],
        card: Card::Rtx50,
        place: Place::Hidden,
    },
    Switch {
        key: "dlss_nr_preset",
        env: "COROQ_DLSS_NR_PRESET",
        words: &["auto", "a", "b"],
        values: &[None, Some("a"), Some("b")],
        card: Card::Rtx50,
        place: Place::Hidden,
    },
    Switch {
        key: "dlss_nr_style",
        env: "COROQ_DLSS_NR_MODEL",
        words: &["1", "0", "2"],
        values: &[None, Some("0"), Some("2")],
        card: Card::Rtx50,
        place: Place::Hidden,
    },
    kept_on("dlss_nr_auto_mask", "COROQ_DLSS_NR_AUTOMASK", Card::Rtx50, Place::Hidden),
    Switch {
        key: "fsr_version",
        env: "COROQ_FSR_VERSION",
        words: &["auto", "4", "3.1"],
        values: &[None, Some("4"), Some("3.1")],
        card: Card::Any,
        place: Place::Fsr,
    },
    Switch {
        key: "fsr_sharpener",
        env: "COROQ_FSR_SHARPENER",
        words: &["rcas", "nis"],
        values: &[None, Some("nis")],
        card: Card::Any,
        place: Place::Fsr,
    },
    Switch {
        key: "rr_raw_shadows",
        env: "COROQ_RAW_SHADOWS",
        words: &["off", "sun", "both"],
        values: &[None, Some("sun"), Some("both")],
        card: Card::Nvidia,
        place: Place::Reconstruction,
    },
    Switch {
        key: "xbox_light",
        env: "COROQ_XBOX_LED",
        words: &KEPT_ON,
        values: &LEFT_ON,
        card: Card::Any,
        place: Place::Pad,
    },
    kept_on("rumble_glow", "COROQ_LED_ACCENT", Card::Any, Place::Pad),
    kept_on("player_light", "COROQ_DS_PLAYER_LED", Card::Any, Place::Pad),
    Switch {
        key: "ps5_feel",
        env: "COROQ_DS_PS5_FEEL",
        words: &["off", "auto", "on"],
        values: &[None, Some("auto"), Some("1")],
        card: Card::Any,
        place: Place::Pad,
    },
    Switch {
        key: "ccd_placement",
        env: "COROQ_CORES_CCD",
        words: &["ccd", "split", "off"],
        values: &[None, Some("split"), Some("off")],
        card: Card::Any,
        place: Place::Performance,
    },
    kept_on("storm_rain", "COROQ_STORM_RAIN", Card::Any, Place::Hidden),
    kept_on("lod_yield", "COROQ_LOD_YIELD", Card::Any, Place::Hidden),
    kept_on("pool_loan", "COROQ_POOL_LOAN", Card::Any, Place::Hidden),
    kept_on("water_order", "COROQ_WATER_DISTURBER_ORDER", Card::Any, Place::Hidden),
    kept_on("fg_motion_blur", "COROQ_FG_MOTION_BLUR", Card::Any, Place::Hidden),
    kept_on("save_background", "COROQ_SAVE_BACKGROUND", Card::Any, Place::Hidden),
    kept_on("xma_lead_wait", "COROQ_XMA_LEAD_WAIT", Card::Any, Place::Hidden),
    kept_on("mouse_raw_reclaim", "COROQ_MOUSE_RAW_RECLAIM", Card::Any, Place::Hidden),
    kept_on("vehicle_right_click", "COROQ_VEHICLE_RIGHT_CLICK_FREE", Card::Any, Place::Hidden),
    kept_on("cutscene_bars", "COROQ_CUTSCENE_BARS", Card::Any, Place::Hidden),
];

pub(super) const COUNT: usize = SWITCHES.len();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Picks([u8; COUNT]);

impl Picks {
    pub(super) fn get_mut(&mut self, at: usize) -> Option<&mut u8> {
        self.0.get_mut(at)
    }
}

impl Default for Picks {
    fn default() -> Self {
        Picks([0; COUNT])
    }
}

impl std::ops::Index<usize> for Picks {
    type Output = u8;
    fn index(&self, at: usize) -> &u8 {
        &self.0[at]
    }
}

impl std::ops::IndexMut<usize> for Picks {
    fn index_mut(&mut self, at: usize) -> &mut u8 {
        &mut self.0[at]
    }
}

pub(super) fn of(key: &str) -> Option<usize> {
    SWITCHES.iter().position(|s| s.key == key)
}

pub(super) fn live(key: &str) -> bool {
    key.starts_with("dlss_nr") && of(key).is_some()
}

fn word_of(sw: &Switch, v: &Value) -> Option<usize> {
    let word = v.as_str()?.trim();
    sw.words.iter().position(|w| w.eq_ignore_ascii_case(word))
}

pub(super) fn picks_of(fields: &Map<String, Value>) -> Picks {
    let mut picks = Picks::default();
    for (at, sw) in SWITCHES.iter().enumerate() {
        picks[at] = fields.get(sw.key).and_then(|v| word_of(sw, v)).unwrap_or(0) as u8;
    }
    picks
}

pub(super) fn take(fields: &mut Map<String, Value>, mut refused: impl FnMut(&str, &Value)) {
    for sw in &SWITCHES {
        if let Some(v) = fields.remove(sw.key)
            && !v.is_null()
            && word_of(sw, &v).is_none()
        {
            refused(sw.key, &v);
        }
    }
}

pub(super) fn field(at: usize, k: usize) -> Option<(&'static str, Value)> {
    let sw = SWITCHES.get(at)?;
    let word = sw.words.get(k)?;
    Some((sw.key, if k == 0 { Value::Null } else { Value::from(*word) }))
}

struct Start {
    forced: [bool; COUNT],
    picks: Picks,
}

static START: OnceLock<Start> = OnceLock::new();

fn is_set(env: &str) -> bool {
    std::env::var_os(env).is_some_and(|v| !v.to_string_lossy().trim().is_empty())
}

pub fn export() {
    START.get_or_init(|| {
        let picks = super::graphics::read_fields().map(|f| picks_of(&f)).unwrap_or_default();
        let mut forced = [false; COUNT];
        for (at, sw) in SWITCHES.iter().enumerate() {
            forced[at] = is_set(sw.env);
            if forced[at] {
                continue;
            }
            if let Some(Some(value)) = sw.values.get(usize::from(picks[at])) {
                unsafe { std::env::set_var(sw.env, value) };
            }
        }
        Start { forced, picks }
    });
}

static TAKEN: Mutex<Option<Picks>> = Mutex::new(None);

fn taken() -> std::sync::MutexGuard<'static, Option<Picks>> {
    TAKEN.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn adopt(fields: &Map<String, Value>) {
    let picks = picks_of(fields);
    *taken() = Some(picks);
    nr::choose(neural_rendering(&picks, forced, |env| std::env::var(env).ok()));
}

fn neural_rendering(
    picks: &Picks,
    forced: impl Fn(usize) -> bool,
    var: impl Fn(&str) -> Option<String>,
) -> nr::Choices {
    nr::Choices::read(|env| match SWITCHES.iter().position(|sw| sw.env == env) {
        Some(at) if !forced(at) => SWITCHES[at].values[usize::from(picks[at])].map(str::to_owned),
        _ => var(env),
    })
}

pub(super) fn in_force(mut start: Picks) -> Picks {
    if let Some(taken) = *taken() {
        for (at, _) in SWITCHES.iter().enumerate().filter(|(_, sw)| live(sw.key)) {
            start[at] = taken[at];
        }
    }
    start
}

pub fn report() {
    let Some(start) = START.get() else { return };
    let mut taken = Vec::new();
    let mut kept = Vec::new();
    for (at, sw) in SWITCHES.iter().enumerate() {
        let k = usize::from(start.picks[at]);
        if start.forced[at] {
            kept.push(sw.env);
        } else if k != 0 {
            taken.push(format!("{}={}", sw.key, sw.words[k]));
        }
    }
    tracing::info!(
        taken = %if taken.is_empty() { "none".to_owned() } else { taken.join(", ") },
        set_by_variable = %if kept.is_empty() { "none".to_owned() } else { kept.join(", ") },
        "graphics: the engine switches of graphics.json taken at the start"
    );
}

pub(super) fn forced(at: usize) -> bool {
    START.get().map_or_else(|| SWITCHES.get(at).is_some_and(|sw| is_set(sw.env)), |s| s.forced[at])
}

#[cfg(test)]
#[path = "switches_tests.rs"]
mod tests;
