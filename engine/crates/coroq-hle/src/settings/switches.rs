// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_gpu::presentation::framegen::unlocker;
use coroq_gpu::presentation::middle_image::{self, Player};
use coroq_gpu::presentation::upscale::{int8, nr, rr::beer};
use serde_json::{Map, Value};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Card {
    Any,
    Amd,
    Nvidia,
    Rtx,
    Rtx20And30,
    Rtx40And50,
}

pub(super) struct Switch {
    pub key: &'static str,
    pub env: &'static str,
    pub words: &'static [&'static str],
    pub values: &'static [Option<&'static str>],
    pub card: Card,
}

pub(super) const LIGHTER_DLSS: &str = "dlss_int8";
pub(super) const EXTRA_IMAGE: &str = "middle_image";
pub(super) const EXTRA_IMAGE_STEPS: &str = "middle_image_steps";
pub(super) const UNLOCKER_VERSION: &str = "mfg_unlocker_version";
pub(super) const FOR_RECONSTRUCTION: &str = "rr_reflections";
pub(super) const GRAIN_FILTER: &str = "rr_grain_filter";
const ON_OFF: [&str; 2] = ["off", "on"];
const KEPT_ON: [&str; 2] = ["on", "off"];
const AUTO_ON_OFF: [&str; 3] = ["auto", "on", "off"];
const AUTO_OFF: [&str; 2] = ["auto", "off"];
const LEFT_ON: [Option<&str>; 2] = [None, Some("off")];
const NR_STRENGTHS: [&str; 9] = ["default", "0", "10", "25", "50", "75", "100", "150", "200"];
const NR_VALUES: [Option<&str>; 9] =
    [None, Some("0"), Some("0.1"), Some("0.25"), Some("0.5"), Some("0.75"), Some("1"), Some("1.5"), Some("2")];

const fn opt_in(key: &'static str, env: &'static str, card: Card) -> Switch {
    Switch { key, env, words: &ON_OFF, values: &[None, Some("1")], card }
}

const fn kept_on(key: &'static str, env: &'static str, card: Card) -> Switch {
    Switch { key, env, words: &KEPT_ON, values: &[None, Some("0")], card }
}

pub(super) const SWITCHES: [Switch; 83] = [
    Switch {
        key: "dlss_nr",
        env: "COROQ_DLSS_NR",
        words: &["off", "auto", "on"],
        values: &[None, Some("auto"), Some("1")],
        card: Card::Rtx40And50,
    },
    Switch {
        key: EXTRA_IMAGE,
        env: "COROQ_MIDDLE_IMAGE",
        words: &AUTO_ON_OFF,
        values: &[None, Some("1"), Some("0")],
        card: Card::Any,
    },
    Switch {
        key: EXTRA_IMAGE_STEPS,
        env: "COROQ_MIDDLE_IMAGE_LEAST_STEPS",
        words: &["24", "20", "30", "35", "40"],
        values: &[None, Some("20"), Some("30"), Some("35"), Some("40")],
        card: Card::Any,
    },
    kept_on("render_grid", "COROQ_RENDER_GRID", Card::Any),
    kept_on("menu_fg_pause", "COROQ_MENU_FG_PAUSE", Card::Any),
    Switch {
        key: "rt_hold_frames",
        env: "COROQ_RT_HOLD_FRAMES",
        words: &AUTO_OFF,
        values: &[None, Some("0")],
        card: Card::Any,
    },
    Switch {
        key: "rt_compact_prebuilt",
        env: "COROQ_RT_COMPACT_PREBUILT",
        words: &AUTO_ON_OFF,
        values: &[None, Some("1"), Some("0")],
        card: Card::Any,
    },
    opt_in("indirect_guard", "COROQ_INDIRECT_GUARD", Card::Any),
    Switch {
        key: "amd_glass_prepass",
        env: "COROQ_AMD_GLASS_PREPASS",
        words: &AUTO_ON_OFF,
        values: &[None, Some("1"), Some("0")],
        card: Card::Amd,
    },
    kept_on("amd_wave32", "COROQ_AMD_WAVE32", Card::Amd),
    kept_on("window_lights_fix", "COROQ_WINDOW_EMISSIVE_BARRIER", Card::Any),
    Switch {
        key: "zlib_decoder",
        env: "COROQ_INFLATE",
        words: &["libdeflate", "zlib-rs"],
        values: &[None, Some("zlib-rs")],
        card: Card::Any,
    },
    Switch {
        key: "zlib_cache_mb",
        env: "COROQ_INFLATE_CACHE_MB",
        words: &["auto", "off", "256", "512", "1024"],
        values: &[None, Some("0"), Some("256"), Some("512"), Some("1024")],
        card: Card::Any,
    },
    Switch {
        key: "driver_cache_trim",
        env: "COROQ_DRIVER_CACHE_TRIM",
        words: &AUTO_OFF,
        values: &[None, Some("0")],
        card: Card::Nvidia,
    },
    kept_on("shared_pressure", "COROQ_SHARED_PRESSURE", Card::Any),
    kept_on("world_targets_room", "COROQ_WORLD_TARGETS_ROOM", Card::Any),
    Switch {
        key: "copy_heap_mib",
        env: "COROQ_COPY_HEAP_MIB",
        words: &["auto", "4", "8", "16"],
        values: &[None, Some("4"), Some("8"), Some("16")],
        card: Card::Any,
    },
    kept_on("barrier_merge", "COROQ_BARRIER_MERGE", Card::Any),
    kept_on("barrier_skip_reads", "COROQ_BARRIER_SKIP_READS", Card::Any),
    kept_on("transition_runs", "COROQ_TRANSITION_RUNS", Card::Any),
    kept_on("coalesce_list_barriers", "COROQ_COALESCE_LIST_BARRIERS", Card::Any),
    kept_on("queue_layer_barriers", "COROQ_QUEUE_LAYER_BARRIERS", Card::Any),
    kept_on("coalesce_mixed_barriers", "COROQ_COALESCE_MIXED_BARRIERS", Card::Any),
    kept_on("skip_intro", "COROQ_SKIP_INTRO", Card::Any),
    kept_on("weather_fix", "COROQ_WEATHER_RELEASE", Card::Any),
    Switch {
        key: "recording_threads",
        env: "COROQ_SUBRENDER_WORKERS",
        words: &["auto", "5", "6", "7", "8"],
        values: &[None, Some("5"), Some("6"), Some("7"), Some("8")],
        card: Card::Any,
    },
    opt_in("async_compute_queue", "COROQ_ASYNC_COMPUTE", Card::Any),
    kept_on("file_cache", "COROQ_FILE_BUFFERED", Card::Any),
    Switch {
        key: "frame_latency",
        env: "COROQ_FRAME_LATENCY",
        words: &["off", "1", "2"],
        values: &[None, Some("1"), Some("2")],
        card: Card::Any,
    },
    kept_on("stream_pool_12g", "COROQ_STREAM_POOL_12G", Card::Any),
    kept_on("hdr_refresh", "COROQ_HDR_REFRESH", Card::Any),
    Switch {
        key: "dlss_keep_sr",
        env: "COROQ_DLSS_KEEP_SR",
        words: &AUTO_ON_OFF,
        values: &[None, Some("1"), Some("0")],
        card: Card::Nvidia,
    },
    Switch {
        key: FOR_RECONSTRUCTION,
        env: beer::SETTING,
        words: &["title", "strip", "raw", beer::WORD],
        values: &[None, Some("strip"), Some("raw"), Some(beer::WORD)],
        card: Card::Nvidia,
    },
    opt_in(GRAIN_FILTER, beer::AVERAGE, Card::Nvidia),
    Switch {
        key: "rr_model",
        env: "COROQ_RR_PRESET",
        words: &["auto", "d", "e", "f", "default"],
        values: &[None, Some("d"), Some("e"), Some("f"), Some("default")],
        card: Card::Nvidia,
    },
    kept_on("fg_motion_repair", "COROQ_FG_MOTION_REPAIR", Card::Any),
    Switch {
        key: "rt_tuning",
        env: "COROQ_RT_ULTRA",
        words: &["off", "auto", "crisp", "max", "raw"],
        values: &[None, Some("auto"), Some("crisp"), Some("max"), Some("raw")],
        card: Card::Any,
    },
    opt_in("gi_ultra", "COROQ_RT_GI_ULTRA", Card::Any),
    opt_in("gi_hold", "COROQ_GI_HOLD", Card::Any),
    opt_in("full_reflections", "COROQ_RT_SPECULAR_FULL", Card::Any),
    opt_in("sun_shadow_full", "COROQ_SUN_SHADOW_FULL", Card::Any),
    opt_in("rt_experimental", "COROQ_RT_EXPERIMENTAL", Card::Any),
    Switch {
        key: "rt_probes",
        env: "COROQ_RT_Q3_PROBES",
        words: &["32", "16", "8"],
        values: &[None, Some("16"), Some("8")],
        card: Card::Any,
    },
    kept_on("hair_shadows", "COROQ_HAIR_TILE_SHADOWS", Card::Any),
    Switch {
        key: "camera_turn",
        env: "COROQ_MOUSE_TURN_UNCLAMPED",
        words: &["all", "mouse", "title"],
        values: &[None, Some("mouse"), Some("0")],
        card: Card::Any,
    },
    Switch {
        key: "audio_cores",
        env: "COROQ_AUDIO_CORES",
        words: &["fast", "primary", "all"],
        values: &[None, Some("primary"), Some("all")],
        card: Card::Any,
    },
    opt_in("audio_realtime", "COROQ_AUDIO_MMCSS", Card::Any),
    Switch {
        key: "dlss_nr_strength",
        env: "COROQ_DLSS_NR_STRENGTH",
        words: &["100", "80", "60", "40", "20"],
        values: &[None, Some("80"), Some("60"), Some("40"), Some("20")],
        card: Card::Rtx40And50,
    },
    Switch {
        key: "dlss_nr_passes",
        env: "COROQ_DLSS_NR_PASSES",
        words: &["1", "2", "3"],
        values: &[None, Some("2"), Some("3")],
        card: Card::Rtx40And50,
    },
    Switch {
        key: "dlss_nr_intensity",
        env: "COROQ_DLSS_NR_INTENSITY",
        words: &NR_STRENGTHS,
        values: &NR_VALUES,
        card: Card::Rtx40And50,
    },
    Switch {
        key: "dlss_nr_detail",
        env: "COROQ_DLSS_NR_STRUCTURE",
        words: &NR_STRENGTHS,
        values: &NR_VALUES,
        card: Card::Rtx40And50,
    },
    Switch {
        key: "dlss_nr_tone",
        env: "COROQ_DLSS_NR_TONE",
        words: &NR_STRENGTHS,
        values: &NR_VALUES,
        card: Card::Rtx40And50,
    },
    Switch {
        key: "dlss_nr_faces",
        env: "COROQ_DLSS_NR_SKIN",
        words: &NR_STRENGTHS,
        values: &NR_VALUES,
        card: Card::Rtx40And50,
    },
    Switch {
        key: "tree_distance",
        env: "COROQ_TREE_DISTANCE",
        words: &["100%", "150%", "200%", "300%", "400%"],
        values: &[None, Some("150"), Some("200"), Some("300"), Some("400")],
        card: Card::Any,
    },
    kept_on("trees_after_world", "COROQ_TREES_AFTER_WORLD", Card::Any),
    Switch {
        key: "dolby_vision",
        env: "COROQ_DOLBY_VISION",
        words: &AUTO_ON_OFF,
        values: &[None, Some("on"), Some("off")],
        card: Card::Any,
    },
    opt_in("dolby_vision_hold", "COROQ_DOLBY_VISION_HOLD", Card::Any),
    kept_on("resizable_bar", "COROQ_REBAR", Card::Any),
    Switch {
        key: "dlss_nr_scale",
        env: "COROQ_DLSS_NR_SCALE",
        words: &["100", "75", "50", "25"],
        values: &[None, Some("75"), Some("50"), Some("25")],
        card: Card::Rtx40And50,
    },
    Switch {
        key: "dlss_nr_preset",
        env: "COROQ_DLSS_NR_PRESET",
        words: &["auto", "a", "b"],
        values: &[None, Some("a"), Some("b")],
        card: Card::Rtx40And50,
    },
    Switch {
        key: "dlss_nr_style",
        env: "COROQ_DLSS_NR_MODEL",
        words: &["1", "0", "2"],
        values: &[None, Some("0"), Some("2")],
        card: Card::Rtx40And50,
    },
    kept_on("dlss_nr_auto_mask", "COROQ_DLSS_NR_AUTOMASK", Card::Rtx40And50),
    Switch {
        key: "fsr_version",
        env: "COROQ_FSR_VERSION",
        words: &["auto", "4", "4-light", "3.1"],
        values: &[None, Some("4"), Some("4-light"), Some("3.1")],
        card: Card::Amd,
    },
    Switch {
        key: "fsr_sharpener",
        env: "COROQ_FSR_SHARPENER",
        words: &["rcas", "nis"],
        values: &[None, Some("nis")],
        card: Card::Any,
    },
    Switch {
        key: "rr_raw_shadows",
        env: "COROQ_RAW_SHADOWS",
        words: &["off", "sun", "both"],
        values: &[None, Some("sun"), Some("both")],
        card: Card::Nvidia,
    },
    Switch {
        key: "xbox_light",
        env: "COROQ_XBOX_LED",
        words: &KEPT_ON,
        values: &LEFT_ON,
        card: Card::Any,
    },
    kept_on("rumble_glow", "COROQ_LED_ACCENT", Card::Any),
    kept_on("player_light", "COROQ_DS_PLAYER_LED", Card::Any),
    Switch {
        key: "ps5_feel",
        env: "COROQ_DS_PS5_FEEL",
        words: &["off", "auto", "on"],
        values: &[None, Some("auto"), Some("1")],
        card: Card::Any,
    },
    Switch {
        key: "ccd_placement",
        env: "COROQ_CORES_CCD",
        words: &["ccd", "split", "off"],
        values: &[None, Some("split"), Some("off")],
        card: Card::Any,
    },
    kept_on("storm_rain", "COROQ_STORM_RAIN", Card::Any),
    kept_on("lod_yield", "COROQ_LOD_YIELD", Card::Any),
    kept_on("pool_loan", "COROQ_POOL_LOAN", Card::Any),
    kept_on("water_order", "COROQ_WATER_DISTURBER_ORDER", Card::Any),
    kept_on("fg_motion_blur", "COROQ_FG_MOTION_BLUR", Card::Any),
    kept_on("save_background", "COROQ_SAVE_BACKGROUND", Card::Any),
    kept_on("xma_lead_wait", "COROQ_XMA_LEAD_WAIT", Card::Any),
    Switch {
        key: "truekeys",
        env: "COROQ_TRUEKEYS",
        words: &["truekeys", "coroq"],
        values: &[None, Some("0")],
        card: Card::Any,
    },
    kept_on("mouse_raw_reclaim", "COROQ_MOUSE_RAW_RECLAIM", Card::Any),
    kept_on("vehicle_right_click", "COROQ_VEHICLE_RIGHT_CLICK_FREE", Card::Any),
    kept_on("cutscene_bars", "COROQ_CUTSCENE_BARS", Card::Any),
    Switch {
        key: LIGHTER_DLSS,
        env: "COROQ_DLSS_INT8",
        words: &["off", "precision", "performance"],
        values: &[None, Some("precision"), Some("performance")],
        card: Card::Rtx20And30,
    },
    Switch {
        key: UNLOCKER_VERSION,
        env: unlocker::RELEASE_SWITCH,
        words: &["auto", unlocker::RELEASES[0], unlocker::RELEASES[1], unlocker::OWN],
        values: &[None, Some(unlocker::RELEASES[0]), Some(unlocker::RELEASES[1]), Some(unlocker::OWN)],
        card: Card::Rtx,
    },
];

pub(super) const COUNT: usize = SWITCHES.len();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Picks([u8; COUNT]);

impl Picks {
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
    (key.starts_with("dlss_nr") || matches!(key, LIGHTER_DLSS | EXTRA_IMAGE | EXTRA_IMAGE_STEPS | GRAIN_FILTER)) && of(key).is_some()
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

fn said_by(sw: &Switch, variable: &str) -> Option<usize> {
    let said = variable.trim().to_ascii_lowercase();
    let word = |word: &str| sw.words.iter().position(|w| w.trim_end_matches('%') == word);
    let value = sw.values.iter().position(|value| value.is_some_and(|value| value == said));
    value.or_else(|| word(&said)).or_else(|| match said.as_str() {
        "1" | "true" | "yes" => word("on"),
        "0" | "false" | "no" => word("off"),
        _ => None,
    })
}

fn by_hand(sw: &Switch, var: impl Fn(&str) -> Option<String>) -> Option<(&'static str, String)> {
    let release = || Some((unlocker::SWITCH, unlocker::release_named(&var(unlocker::SWITCH)?)?.to_owned()));
    let raw_rays = || {
        let on = beer::by_hand(var(beer::SWITCH).as_deref())?;
        let other = || var(sw.env).is_some_and(|word| !word.trim().is_empty() && !word.trim().eq_ignore_ascii_case(beer::WORD));
        (on || !other()).then(|| (beer::SWITCH, if on { beer::WORD } else { sw.words[0] }.to_owned()))
    };
    let named = match sw.key {
        UNLOCKER_VERSION => release(),
        FOR_RECONSTRUCTION => raw_rays(),
        GRAIN_FILTER => {
            let on = beer::by_hand(var(sw.env).as_deref());
            on.map(|on| (sw.env, ON_OFF[usize::from(on)].to_owned()))
        }
        _ => None,
    };
    named.or_else(|| Some((sw.env, var(sw.env)?))).filter(|(_, value)| !value.trim().is_empty())
}

fn set_by_hand(mut picks: Picks, forced: impl Fn(usize) -> bool, var: impl Fn(&str) -> Option<String>) -> Picks {
    for (at, sw) in SWITCHES.iter().enumerate().filter(|&(at, _)| forced(at)) {
        if let Some(k) = by_hand(sw, &var).and_then(|(_, value)| said_by(sw, &value)) {
            picks[at] = k as u8;
        }
    }
    picks
}

fn variable(env: &str) -> Option<String> {
    std::env::var(env).ok()
}

pub(super) fn in_effect(fields: &Map<String, Value>) -> Picks {
    set_by_hand(picks_of(fields), forced, variable)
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
    forced: [Option<&'static str>; COUNT],
    picks: Picks,
}

static START: OnceLock<Start> = OnceLock::new();

fn is_set(env: &str) -> bool {
    std::env::var_os(env).is_some_and(|v| !v.to_string_lossy().trim().is_empty())
}

fn given_by(picks: &Picks, set: impl Fn(&str) -> bool) -> Vec<(&'static str, &'static str)> {
    let told_at_the_start = |at: usize| match SWITCHES[at].key {
        EXTRA_IMAGE => !turned_off(picks, at),
        key => matches!(key, EXTRA_IMAGE_STEPS | GRAIN_FILTER),
    };
    let decided = |sw: &Switch| set(sw.env) || sw.key == FOR_RECONSTRUCTION && set(beer::SWITCH);
    let here = SWITCHES.iter().enumerate().filter(|&(at, sw)| !decided(sw) && !told_at_the_start(at));
    here.filter_map(|(at, sw)| Some((sw.env, (*sw.values.get(usize::from(picks[at]))?)?))).collect()
}

pub fn export() {
    START.get_or_init(|| {
        let fields = super::graphics::read_fields();
        let picks = fields.as_ref().map(picks_of).unwrap_or_default();
        middle_image::starts_with(super::graphics::extra_frames_at_start(fields.as_ref()));
        let forced = std::array::from_fn(|at| by_hand(&SWITCHES[at], variable).map(|(env, _)| env));
        for (env, value) in given_by(&picks, is_set) {
            unsafe { std::env::set_var(env, value) };
        }
        if let Some(steps) = extra_image_steps(&picks, |at| forced[at].is_some()) {
            middle_image::leaves_at_least(steps);
        }
        if let Some(on) = grain_filter(&picks, |at| forced[at].is_some()) {
            beer::average(on);
        }
        Start { forced, picks }
    });
}

static TAKEN: Mutex<Option<Picks>> = Mutex::new(None);

fn taken() -> std::sync::MutexGuard<'static, Option<Picks>> {
    TAKEN.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn adopt(fields: &Map<String, Value>) {
    let picks = in_effect(fields);
    *taken() = Some(picks);
    nr::choose(neural_rendering(&picks, forced, variable));
    if let Some(choice) = lighter_dlss(&picks, forced) {
        int8::choose(choice);
    }
    if let Some(to) = extra_image(&picks, forced) {
        middle_image::turn(to);
    }
    if let Some(steps) = extra_image_steps(&picks, forced) {
        middle_image::leaves_at_least(steps);
    }
    if let Some(on) = grain_filter(&picks, forced) {
        beer::average(on);
    }
}

fn grain_filter(picks: &Picks, forced: impl Fn(usize) -> bool) -> Option<bool> {
    let at = of(GRAIN_FILTER).filter(|&at| !forced(at))?;
    Some(!turned_off(picks, at))
}

fn extra_image(picks: &Picks, forced: impl Fn(usize) -> bool) -> Option<Player> {
    let at = of(EXTRA_IMAGE).filter(|&at| !forced(at))?;
    Some(match SWITCHES[at].words[usize::from(picks[at])] {
        "off" => Player::Never,
        "on" => Player::Always,
        _ => Player::Auto,
    })
}

fn extra_image_steps(picks: &Picks, forced: impl Fn(usize) -> bool) -> Option<u32> {
    let at = of(EXTRA_IMAGE_STEPS).filter(|&at| !forced(at))?;
    SWITCHES[at].words[usize::from(picks[at])].parse().ok()
}

fn turned_off(picks: &Picks, at: usize) -> bool {
    SWITCHES[at].words[usize::from(picks[at])] == "off"
}

fn lighter_dlss(picks: &Picks, forced: impl Fn(usize) -> bool) -> Option<int8::Choice> {
    let at = of(LIGHTER_DLSS).filter(|&at| !forced(at))?;
    int8::Choice::of_word(SWITCHES[at].words[usize::from(picks[at])])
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
    let Some(taken) = *taken() else { return start };
    let at_once = super::menu::model::acts_at_once();
    let goes_off = |at: usize, key: &str| key == EXTRA_IMAGE && turned_off(&taken, at);
    for (at, _) in SWITCHES.iter().enumerate().filter(|(at, sw)| at_once(sw.key) || goes_off(*at, sw.key)) {
        start[at] = taken[at];
    }
    start
}

pub fn report() {
    let Some(start) = START.get() else { return };
    let mut taken = Vec::new();
    let mut kept = Vec::new();
    for (at, sw) in SWITCHES.iter().enumerate() {
        let k = usize::from(start.picks[at]);
        if let Some(by) = start.forced[at] {
            kept.push(by);
        } else if k != 0 {
            taken.push(format!("{}={}", sw.key, sw.words[k]));
        }
    }
    tracing::info!(
        taken = %if taken.is_empty() { "none".to_owned() } else { taken.join(", ") },
        set_by_variable = %if kept.is_empty() { "none".to_owned() } else { kept.join(", ") },
        "graphics: the engine switches of graphics.json taken at the start"
    );
    middle_image::by_gain();
}

pub(super) fn forced_by(at: usize) -> Option<&'static str> {
    START.get().map_or_else(|| by_hand(SWITCHES.get(at)?, variable).map(|(env, _)| env), |start| start.forced[at])
}

pub(super) fn forced(at: usize) -> bool {
    forced_by(at).is_some()
}

#[cfg(test)]
#[path = "switches_tests.rs"]
mod tests;
