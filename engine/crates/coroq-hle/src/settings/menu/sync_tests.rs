// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use coroq_game::settings::PLAYER_OPTIONS;
use coroq_gpu::overlay::adapter;
use coroq_gpu::overlay::menu::Timing;
use coroq_gpu::presentation::framegen::offer::Tier;
use coroq_gpu::presentation::framegen::{unlocker, xefg_mfg};
use coroq_gpu::presentation::upscale::dlss;
use coroq_gpu::presentation::{display as screen, hdr};
use serde_json::{Map, Value, json};

use super::super::contract_tests::{accepts, offers};
use super::super::lang::{self, Lang};
use super::super::{Opt, addons, bindings, editor, effects, first, graphics, profile, profile_text, put_in_force};
use crate::modules::input::gameinput::truekeys::{self, Phase};
use crate::modules::media::{audio, audio_endpoint, session};
use super::model::{self, card};
use super::placement::{contract, items_of, table};
use super::tests::menu;
use super::*;

const ALONE: &str = "COROQ_TEST_SETTINGS_ALONE";
const OUT: &str = "COROQ_TEST_SETTINGS_ROWS";
const FULL: &str = "COROQ_TEST_SETTINGS_FULL";
const EMPTY: &str = r#"{ "format": "coroq-graphics", "version": 1 }"#;
const KNOWN: &str = include_str!("../../../../../../launcher/src/launcher/testdata/case-settings-rows.json");
const LAUNCHERS: &str = include_str!("../../../../../../launcher/src/launcher/testdata/case-settings-launcher.json");

type Files = BTreeMap<String, Value>;

const CARD: (&str, &str) = ("COROQ_CARD_EMULATE_MB", "8192");
const BY_CARD: [&str; 1] = ["ray_tracing_mode"];
pub(super) const NO_DEVICE: (&str, &str) = ("COROQ_HOST_DEVICE", "0");

pub(super) fn alone(child: &str, given: &[(&str, &str)]) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let home = std::env::temp_dir().join(format!("coroq-settings-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    fs::create_dir_all(&home).unwrap();
    let mut run = Command::new(std::env::current_exe().unwrap());
    run.args([&format!("settings::menu::{child}"), "--exact", "--ignored", "--nocapture", "--test-threads=1"]);
    for (name, _) in std::env::vars_os().filter(|(name, _)| name.to_string_lossy().starts_with("COROQ_")) {
        run.env_remove(name);
    }
    run.env(ALONE, &home)
        .env("COROQ_GRAPHICS_FILE", home.join("graphics.json"))
        .env("COROQ_SETTINGS", home.join("overlay.toml"))
        .env("COROQ_DATA_DIR", &home)
        .env("APPDATA", &home)
        .env("LOCALAPPDATA", &home)
        .env("COROQ_SHAPE_MONITOR", "3440x1440")
        .envs(given.iter().copied().chain([NO_DEVICE]));
    let out = run.output().unwrap();
    let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    assert!(out.status.success(), "{child}:\n{}\n{}", said(&out.stdout), said(&out.stderr));
    home
}

pub(super) fn home() -> Option<PathBuf> {
    std::env::var_os(ALONE).map(PathBuf::from)
}

fn put_down(file: &Path, text: &str) {
    static AT: AtomicU64 = AtomicU64::new(1_700_000_000);
    fs::write(file, text).unwrap();
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(AT.fetch_add(1, Ordering::Relaxed));
    fs::File::options().write(true).open(file).unwrap().set_modified(at).unwrap();
}

struct Scene {
    name: &'static str,
    card: Tier,
    graphics: Value,
    panel: &'static str,
    own_wait: bool,
    truekeys: bool,
}

fn scene(name: &'static str, card: Tier, graphics: Value) -> Scene {
    Scene { name, card, graphics, panel: "", own_wait: false, truekeys: false }
}

fn scenes() -> Vec<Scene> {
    let mut all = vec![
        scene("rtx50", Tier::Rtx50, json!({})),
        scene("rtx50 bare", Tier::Rtx50, json!({ "upscaler": "auto", "dlss_mode": "", "reflex": "", "recommended": { "texture_detail": 0 } })),
        scene("rtx50 custom", Tier::Rtx50, json!({ "dlss_mode": "custom", "render_scale": 60 })),
        scene("rtx50 generation", Tier::Rtx50, json!({ "frame_generation": "2x", "frame_generation_multiplier": 2 })),
        scene("rtx50 xess generation", Tier::Rtx50, json!({ "frame_generation": "2x", "frame_generation_multiplier": 2, "frame_generator": "xess" })),
        scene(
            "rtx50 xess with frame warp",
            Tier::Rtx50,
            json!({ "frame_generation": "2x", "frame_generation_multiplier": 2, "frame_generator": "xess", "frame_warp": true }),
        ),
        scene(
            "rtx50 xess four pictures",
            Tier::Rtx50,
            json!({ "frame_generation": "4x", "frame_generation_multiplier": 4, "frame_generator": "xess", "xefg_mfg": true, "mfg_unlocker": false }),
        ),
        scene("rtx50 upscaler off", Tier::Rtx50, json!({ "upscaler": "off" })),
        scene("rtx50 fsr", Tier::Rtx50, json!({ "upscaler": "fsr" })),
        scene("rtx50 xess", Tier::Rtx50, json!({ "upscaler": "xess" })),
        scene("rtx50 hdr", Tier::Rtx50, json!({ "display": { "hdr": "on" } })),
        scene("rtx50 no rays", Tier::Rtx50, json!({ "ray_tracing_mode": "off" })),
        scene("rtx50 frame warp", Tier::Rtx50, json!({ "frame_warp": true })),
        scene("rtx50 first person", Tier::Rtx50, json!({ "first_person": true })),
        scene("rtx50 dlss 5", Tier::Rtx50, json!({ "dlss_nr": "on" })),
        scene("rtx50 ray reconstruction", Tier::Rtx50, json!({ "dlss_rr": true })),
        scene("rtx50 a ray for every pixel", Tier::Rtx50, json!({ "dlss_rr": true, "rr_reflections": "sharp" })),
        scene("rtx50 16:9", Tier::Rtx50, json!({ "display": { "shape": "16:9" } })),
        scene("rtx50 window", Tier::Rtx50, json!({ "display": { "mode": "windowed" } })),
        scene("rtx50 no motion blur", Tier::Rtx50, json!({ "title_settings": { "motion_blur": "off" } })),
        scene("rtx50 series s", Tier::Rtx50, json!({ "console_request": "series-s" })),
        scene("rtx40", Tier::Rtx40, json!({})),
        scene("rtx40 dlss 5", Tier::Rtx40, json!({ "dlss_nr": "on" })),
        scene("rtx40 unlock on", Tier::Rtx40, json!({ "mfg_unlocker": true })),
        scene("rtx30", Tier::Rtx30, json!({})),
        scene("rtx30 route off", Tier::Rtx30, json!({ "dlss_fg_rtx2030": false })),
        scene(
            "rtx30 frame warp",
            Tier::Rtx30,
            json!({ "frame_generation": "2x", "frame_generation_multiplier": 2, "frame_warp": true }),
        ),
        scene("rtx20", Tier::Rtx20, json!({})),
        scene("rtx20 fsr", Tier::Rtx20, json!({ "upscaler": "fsr" })),
        scene("gtx", Tier::OtherNvidia, json!({ "upscaler": "fsr" })),
        scene("amd", Tier::Amd, json!({ "upscaler": "fsr" })),
        scene("amd xess", Tier::Amd, json!({ "upscaler": "xess" })),
        scene("intel", Tier::Intel, json!({ "upscaler": "xess" })),
        scene("gtx left alone", Tier::OtherNvidia, json!({ "upscaler": "auto", "dlss_mode": "" })),
        scene("amd left alone", Tier::Amd, json!({ "upscaler": "auto", "dlss_mode": "" })),
        scene("intel left alone", Tier::Intel, json!({ "upscaler": "auto", "dlss_mode": "", "ray_tracing_mode": "off" })),
        scene("amd generation", Tier::Amd, json!({ "upscaler": "auto", "frame_generation": "2x", "frame_generation_multiplier": 2 })),
        scene(
            "amd xess generation",
            Tier::Amd,
            json!({ "upscaler": "fsr", "frame_generation": "2x", "frame_generation_multiplier": 2, "frame_generator": "xess" }),
        ),
        scene(
            "amd xess three pictures",
            Tier::Amd,
            json!({
                "upscaler": "fsr", "frame_generation": "3x", "frame_generation_multiplier": 3, "frame_generator": "xess", "xefg_mfg": true,
                "mfg_unlocker": false,
            }),
        ),
        scene("intel generation", Tier::Intel, json!({ "upscaler": "auto", "frame_generation": "2x", "frame_generation_multiplier": 2 })),
        scene(
            "intel frame warp",
            Tier::Intel,
            json!({ "upscaler": "auto", "frame_generation": "2x", "frame_generation_multiplier": 2, "frame_warp": true }),
        ),
        scene("amd latency asked", Tier::Amd, json!({ "upscaler": "auto", "vendor_latency": true })),
    ];
    all.push(Scene {
        panel: "[overlay]\nview = \"advanced\"\nsimple_close = true\n[mouse]\nenabled = true\nvehicle_camera = \"free\"\n\
                car_camera = \"console\"\n[dualsense]\nadaptive_triggers = false\n\
                light_bar = false\nspeaker = \"both\"\n[dlc]\nenabled = false\n",
        ..scene("rtx50 panel", Tier::Rtx50, json!({}))
    });
    let own_wait = [
        scene("amd own wait", Tier::Amd, json!({ "upscaler": "auto" })),
        scene("amd own wait, the maker's asked", Tier::Amd, json!({ "upscaler": "auto", "vendor_latency": true })),
        scene("amd own wait off", Tier::Amd, json!({ "upscaler": "auto", "reflex": "off" })),
        scene("intel own wait", Tier::Intel, json!({ "upscaler": "auto" })),
    ];
    all.extend(own_wait.map(|scene| Scene { own_wait: true, ..scene }));
    let truekeys = [
        scene("rtx50 truekeys", Tier::Rtx50, json!({})),
        scene("rtx50 truekeys set aside", Tier::Rtx50, json!({ "truekeys": "coroq" })),
    ];
    all.extend(truekeys.map(|scene| Scene { truekeys: true, ..scene }));
    let extra_image = [
        ("rtx50 extra image", json!({ "middle_image": "on" })),
        ("rtx50 extra image off", json!({ "middle_image": "off" })),
        ("rtx50 extra image, 30 of the game's", json!({ "middle_image_steps": "30" })),
        ("rtx50 extra image and xess", json!({ "middle_image": "on", "upscaler": "xess" })),
        ("rtx50 extra image and fsr", json!({ "middle_image": "on", "upscaler": "fsr" })),
        ("rtx50 extra image and generation", json!({ "middle_image": "on", "frame_generation": "2x", "frame_generation_multiplier": 2 })),
        ("rtx50 extra image and dlss 5", json!({ "middle_image": "on", "dlss_nr": "on" })),
        ("rtx50 extra image at 60", json!({ "middle_image": "on", "frame_rate_cap": 60 })),
    ];
    all.extend(extra_image.map(|(name, graphics)| scene(name, Tier::Rtx50, graphics)));
    all.push(Scene { panel: "[keys]\nlayout = \"pc\"\n", ..scene("rtx50 pc standard keys", Tier::Rtx50, json!({})) });
    all
}

fn advised(card: Tier) -> Value {
    let (upscaler, mode, rays) = match card {
        Tier::Rtx50 | Tier::Rtx40 | Tier::Rtx30 | Tier::Rtx20 => ("dlss", "quality", "dxr"),
        Tier::Intel => ("xess", "performance", "off"),
        _ => ("fsr", "performance", "dxr"),
    };
    json!({
        "upscaler": upscaler, "dlss_mode": mode, "reflex": "on", "frame_generation": "off", "texture_detail": 0,
        "ray_tracing_mode": rays,
    })
}

fn starts_as(scene: &Scene) -> Map<String, Value> {
    let mut fields = Map::new();
    let usual = json!({
        "format": "coroq-graphics", "version": 1, "upscaler": "dlss", "dlss_mode": "quality", "reflex": "on",
        "frame_generation": "off", "frame_rate_cap": 0, "recommended": advised(scene.card),
    });
    for (key, value) in usual.as_object().unwrap().iter().chain(scene.graphics.as_object().unwrap()) {
        if value.as_str() == Some("") {
            fields.remove(key);
        } else {
            fields.insert(key.clone(), value.clone());
        }
    }
    fields
}

pub(super) fn json_text(fields: &Map<String, Value>) -> String {
    serde_json::to_string_pretty(fields).unwrap() + "\n"
}

fn graphics_now() -> Files {
    let text = fs::read_to_string(editor::path()).unwrap();
    let fields: Map<String, Value> = serde_json::from_str(&text).unwrap();
    editor::flat(&fields).into_iter().filter(|(key, _)| !key.starts_with("updated_")).collect()
}

fn panel_at_rest() -> Files {
    panel_of(&profile_text::write("", &profile::Profile::default()))
}

fn panel_now() -> Files {
    let mut found = panel_at_rest();
    found.extend(panel_of(&fs::read_to_string(profile::path()).unwrap_or_default()));
    found
}

fn keys() -> (Value, String) {
    let named: Vec<u8> = (1..=254).filter(|&vk| bindings::parse_key(&bindings::key_name(vk)) == Some(vk)).collect();
    let names: Map<String, Value> = named.iter().map(|&vk| (vk.to_string(), json!(bindings::key_name(vk)))).collect();
    let fixed: Vec<u8> = named.into_iter().filter(|&vk| vk < 0xBA).collect();
    (Value::Object(names), spoken(|| fixed.iter().map(|&vk| bindings::key_label(vk)).collect::<Vec<_>>().join("\n")))
}

fn panel_of(text: &str) -> Files {
    let mut section = String::new();
    let mut found = Files::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')) {
        if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.split(']').next()) {
            name.trim().clone_into(&mut section);
        } else if let Some((key, value)) = line.split_once('=') {
            found.insert(format!("{section}.{}", key.trim()), json!(value.trim().trim_matches('"')));
        }
    }
    found
}

fn differences(before: &Files, after: &Files) -> Value {
    let mut put = Map::new();
    let mut gone = Vec::new();
    for (key, value) in after.iter().filter(|(key, value)| before.get(*key) != Some(value)) {
        put.insert(key.clone(), value.clone());
    }
    for key in before.keys().filter(|key| !after.contains_key(*key)) {
        gone.push(json!(key));
    }
    if !gone.is_empty() {
        put.insert("-".to_owned(), Value::Array(gone));
    }
    Value::Object(put)
}

fn unknown(wrote: &Value) -> Vec<String> {
    let mut unknown = Vec::new();
    for (key, value) in wrote.as_object().unwrap().iter().filter(|(key, _)| *key != "-") {
        let taken = match key.strip_prefix("title_settings.") {
            Some(setting) => value.as_str().is_some_and(|word| word == "default" || offers(setting, word)),
            None => accepts(contract(), key, value),
        };
        if !taken {
            unknown.push(format!("{key} = {value}"));
        }
    }
    unknown
}

fn named(s: &State, id: &str, item: Item) -> String {
    match item {
        Item::Setting(i) => s.opts[i].def.key.to_owned(),
        Item::AntiLag => "anti_lag".to_owned(),
        Item::Bind(action) => format!("keys.{}", action.name()),
        Item::PadButton(button) => format!("pad.{}", button.name()),
        Item::Section(at) => format!("overlay.sections.{}", profile::SECTIONS[usize::from(at)]),
        Item::DlcAddon(at) => format!("dlc.{}", addons::FREE[usize::from(at)].name),
        _ => id.to_owned(),
    }
}

pub(super) fn all_rows(s: &State) -> Vec<(String, Item)> {
    let mut all: Vec<(String, Item)> = Vec::new();
    for id in table().groups.iter().flat_map(|group| &group.rows) {
        let mut items = Vec::new();
        items_of(s, id, &mut items);
        for item in items {
            if all.iter().all(|(_, other)| *other != item) {
                all.push((named(s, id, item), item));
            }
        }
    }
    // The Candy controls are this build's own: the launcher has no rows for them.
    all.retain(|(_, item)| !matches!(item, Item::BodyWho | Item::BodyReset | Item::Body(_) | Item::Fx(_)));
    all
}

fn clock(timing: Timing) -> &'static str {
    match timing {
        Timing::None => "none",
        Timing::Live => "live",
        Timing::Pause => "pause",
        Timing::Launch => "next",
    }
}

fn hash(text: &str) -> String {
    let sum = text.replace(['\u{a0}', '\u{202f}'], " ").bytes().fold(0x811c_9dc5_u32, |sum, byte| (sum ^ u32::from(byte)).wrapping_mul(0x0100_0193));
    format!("{:04x}", (sum >> 16) ^ (sum & 0xffff))
}

pub(super) fn spoken(told: impl Fn() -> String) -> String {
    let texts: Vec<String> = Lang::ALL.into_iter().map(|l| hash(&lang::speaking(l, &told))).collect();
    texts.join(" ")
}

fn names(s: &State, item: Item) -> Option<Vec<String>> {
    let names = model::choices(s, item)?.names;
    Some(if item == Item::SoundDevice { names[..1].to_vec() } else { names })
}

fn listed(s: &State, item: Item) -> String {
    let own = pick::own_rate(s, item).map(|_| tr("menu.rate.own"));
    own.into_iter().chain(names(s, item).unwrap_or_default()).collect::<Vec<_>>().join("\n")
}

fn texts() -> (String, String) {
    (fs::read_to_string(editor::path()).unwrap(), fs::read_to_string(profile::path()).unwrap_or_default())
}

pub(super) struct Bench {
    pub s: State,
    fresh: Vec<Opt>,
    graphics: String,
    panel: String,
    wrong: Vec<String>,
}

impl Bench {
    pub(super) fn new() -> Bench {
        dlss::reset_hooked(1);
        dlss::render_thread_hooked();
        effects::as_with_the_title();
        let mut s = menu();
        s.opts = PLAYER_OPTIONS.iter().map(first).collect();
        let fresh = s.opts.clone();
        Bench { s, fresh, graphics: String::new(), panel: String::new(), wrong: Vec::new() }
    }

    fn put(&mut self, scene: &Scene) {
        card::shown_as(Some(scene.card));
        card::own_wait_as(Some(scene.own_wait));
        let runs = if scene.graphics["truekeys"] == "coroq" { Phase::Aside } else { Phase::Running };
        truekeys::found_as(scene.truekeys.then_some(runs));
        self.graphics = json_text(&starts_as(scene));
        self.panel = scene.panel.to_owned();
        let (graphics, panel) = (self.graphics.clone(), self.panel.clone());
        self.start(&graphics, &panel);
    }

    fn back(&mut self) {
        let (graphics, panel) = (self.graphics.clone(), self.panel.clone());
        self.given(&graphics, &panel);
        graphics::select_console(None);
        lang::adopt(lang::Choice::Lang(Lang::En));
    }

    pub(super) fn given(&mut self, graphics: &str, panel: &str) {
        put_down(editor::path(), graphics);
        put_down(profile::path(), panel);
        graphics::reread(&mut self.s, true);
        profile::look_at_once();
    }

    pub(super) fn first_start(&mut self, graphics: &str, panel: &str) {
        put_down(editor::path(), graphics);
        put_down(profile::path(), panel);
        self.s.opts.clone_from(&self.fresh);
        graphics::select_console(None);
        graphics::configure_display();
        graphics::load(&mut self.s.opts);
        put_in_force(&mut self.s.opts);
        self.s.menu.launch = graphics::read_fields().map(|fields| editor::launch_of(&fields));
        profile::look_at_once();
    }

    pub(super) fn start(&mut self, graphics: &str, panel: &str) {
        self.given(EMPTY, "");
        audio_endpoint::configure(None, None, audio_endpoint::Channels::Auto);
        session::configure(None, false);
        audio::set_latency(audio::Latency::Auto);
        xefg_mfg::set_setting(None);
        unlocker::set_setting(None);
        unlocker::set_route_setting(None);
        self.first_start(graphics, panel);
        lang::adopt(lang::read_choice(editor::path()).unwrap_or(lang::Choice::Lang(Lang::En)));
        let fields = graphics::read_fields().unwrap_or_default();
        let display = graphics::display(fields.get("display").and_then(Value::as_object).cloned().unwrap_or_default());
        screen::set_next_wide_ui(display.wide_ui.unwrap_or_default());
        hdr::set_next_mode(hdr::chosen().0);
        hdr::set_next_peak(hdr::chosen().1);
        hdr::set_next_paper(hdr::chosen_tone().0);
        hdr::set_next_black(hdr::chosen_tone().1);
    }

    fn now(&self, item: Item) -> Option<usize> {
        model::choices(&self.s, item).and_then(|c| c.now)
    }

    fn check(&mut self, id: &str, item: Item, k: usize, how: &str) {
        if self.now(item) == Some(k) {
            return;
        }
        let shown = model::choices(&self.s, item).map(|c| c.value().to_owned());
        let asked = names(&self.s, item).and_then(|names| names.get(k).cloned());
        self.wrong.push(format!("{id}: {asked:?} {how}, {shown:?} shown"));
    }

    fn elsewhere(&mut self, item: Item, k: usize) -> Option<usize> {
        if self.now(item) != Some(k) {
            return None;
        }
        let count = names(&self.s, item).map_or(0, |names| names.len());
        let free = |&other: &usize| other != k && model::choice_reason(&self.s, item, other).is_none();
        let others: Vec<usize> = (0..count).filter(free).collect();
        others.into_iter().find(|&other| !self.greyed_by(item, other))
    }

    fn greyed_by(&mut self, item: Item, k: usize) -> bool {
        let rules = item.id(&self.s).and_then(|id| table().apart.get(id));
        if !rules.is_some_and(|rules| rules.iter().any(|rule| rule.only.is_some())) {
            return false;
        }
        let taken = pick::choose(&mut self.s, item, k) && pick::commit(&mut self.s, "the test");
        let greyed = taken && model::reason(&self.s, item).is_some();
        self.back();
        greyed
    }

    fn tried(&mut self, id: &str, item: Item, k: usize) -> Value {
        let (graphics, panel) = (graphics_now(), panel_now());
        for to in self.elsewhere(item, k).into_iter().chain([k]) {
            if !(pick::choose(&mut self.s, item, to) && pick::commit(&mut self.s, "the test")) {
                let why = self.s.menu.note.take();
                self.wrong.push(format!("{id}: choice {to} not taken, {why:?}"));
                self.back();
                return Value::Null;
            }
        }
        self.check(id, item, k, "picked");
        let wrote = json!([differences(&graphics, &graphics_now()), differences(&panel, &panel_now())]);
        self.wrong.extend(unknown(&wrote[0]).into_iter().map(|what| format!("{id}: {what} written, not in the contract")));
        let (graphics, panel) = texts();
        self.back();
        self.given(&graphics, &panel);
        self.check(id, item, k, "read again while the game runs");
        self.start(&graphics, &panel);
        self.check(id, item, k, "read at the next start");
        self.back();
        wrote
    }
}

fn refusals(s: &State, item: Item) -> String {
    let choices = model::choices(s, item).map_or(0, |c| c.names.len());
    let refused = (0..choices).filter_map(|k| model::choice_reason(s, item, k));
    let all: Vec<String> = [model::reason(s, item).unwrap_or_default()].into_iter().chain(refused).collect();
    all.join("\n")
}

fn described(s: &State, id: &str, item: Item) -> Value {
    let mut row = json!({
        "id": id,
        "label": model::label(s, item),
        "when": clock(model::timing(s, item)),
        "labels": spoken(|| model::label(s, item)),
        "helps": spoken(|| model::help(s, item)),
    });
    let mut put = |key: &str, value: Value| {
        if !value.is_null() {
            row[key] = value;
        }
    };
    if std::env::var_os(FULL).is_some() {
        put("help", json!(model::help(s, item)));
    }
    put("lock", json!(model::reason(s, item)));
    if !refusals(s, item).is_empty() {
        put("why", json!(spoken(|| refusals(s, item))));
    }
    let Some(names) = names(s, item) else { return row };
    let choices = model::choices(s, item).unwrap();
    let off: Vec<Value> = (0..names.len()).map(|k| json!(model::choice_reason(s, item, k))).collect();
    if off.iter().any(|why| !why.is_null()) {
        put("off", json!(off));
    }
    put("now", json!(choices.now));
    if choices.now.is_none() {
        put("other", json!(choices.other));
    }
    put("names", json!(spoken(|| listed(s, item))));
    put("choices", json!(names));
    row
}

fn row(bench: &mut Bench, id: &str, item: Item, mut row: Value) -> Value {
    let Some(names) = names(&bench.s, item) else { return row };
    let fixed = matches!(item, Item::Perf | Item::Measure | Item::KeyContext | Item::PadContext | Item::Display);
    if fixed || model::reason(&bench.s, item).is_some() {
        return row;
    }
    let mut writes = Vec::new();
    for k in 0..names.len() {
        let off = model::choice_reason(&bench.s, item, k).is_some();
        writes.push(if off { Value::Null } else { bench.tried(id, item, k) });
    }
    row["writes"] = Value::Array(writes);
    let (graphics, panel) = (graphics_now(), panel_now());
    pick::reset(&mut bench.s, &[item]);
    pick::commit(&mut bench.s, "the test");
    if let Some(rest) = bench.now(item) {
        row["rest"] = json!(rest);
    }
    let reset = json!([differences(&graphics, &graphics_now()), differences(&panel, &panel_now())]);
    if reset != json!([{}, {}]) {
        row["reset"] = reset;
    }
    bench.back();
    row
}

fn lines(scenes: &[Value]) -> String {
    let mut text = String::from("[");
    for (at, scene) in scenes.iter().enumerate() {
        let mut head = scene.clone();
        let rows = head.as_object_mut().unwrap().remove("rows").unwrap();
        let head = serde_json::to_string(&head).unwrap();
        let rows: Vec<String> = rows.as_array().unwrap().iter().map(|row| serde_json::to_string(row).unwrap()).collect();
        let comma = if at == 0 { "" } else { "," };
        text += &format!("{comma}\n{},\"rows\":[\n{}\n]}}", head.strip_suffix('}').unwrap(), rows.join(",\n"));
    }
    text + "\n]\n"
}

#[test]
#[ignore = "alone in its process: started by the test of the rows"]
fn rows_of_every_scene() {
    let Some(home) = home() else { return };
    let full = std::env::var_os(FULL).is_some();
    let mut bench = Bench::new();
    let mut known: BTreeMap<String, (Value, Value)> = BTreeMap::new();
    let mut all = Vec::new();
    let mut wrong = Vec::new();
    let mut needed: BTreeMap<&str, (bool, bool)> = table().needs.keys().map(|&row| (row, (false, false))).collect();
    needed.retain(|row, _| table().groups.iter().any(|group| group.rows.contains(row)) && *row != "fsr_rr");
    for scene in scenes() {
        let started = Instant::now();
        bench.put(&scene);
        let mut rows = Vec::new();
        let mut seen = Vec::new();
        let mut hidden = Map::new();
        for (id, item) in all_rows(&bench.s) {
            if !model::visible(&bench.s, item) {
                if let Some(why) = model::hidden(&bench.s, item) {
                    needed.get_mut(&*id).unwrap().1 = true;
                    hidden.insert(id, json!([why, spoken(|| model::hidden(&bench.s, item).unwrap())]));
                }
                continue;
            }
            if let Some((shown, _)) = needed.get_mut(&*id) {
                *shown = true;
            }
            seen.push(id.clone());
            let told = described(&bench.s, &id, item);
            let before = known.get(&id);
            if !full && !BY_CARD.contains(&&*id) && before.is_some_and(|(before, _)| *before == told) {
                continue;
            }
            let whole = row(&mut bench, &id, item, told.clone());
            if before.is_none_or(|(_, before)| *before != whole) {
                rows.push(whole.clone());
            }
            if all.is_empty() {
                known.insert(id, (told, whole));
            }
        }
        let gone: Vec<&String> = known.keys().filter(|id| !seen.contains(id)).collect();
        println!("{}: {} rows, {} of their own, in {:?}", scene.name, seen.len(), rows.len(), started.elapsed());
        wrong.extend(bench.wrong.drain(..).map(|line| format!("{}, {line}", scene.name)));
        let mut told = json!({
            "scene": scene.name, "card": scene.card.word(), "graphics": starts_as(&scene), "panel": scene.panel,
            "gone": gone, "hidden": hidden, "rows": rows,
        });
        if scene.own_wait {
            told["own_wait"] = json!(true);
        }
        if scene.truekeys {
            told["truekeys"] = json!(true);
        }
        if all.is_empty() {
            let (names, labels) = keys();
            told["panel_at_rest"] = json!(panel_at_rest());
            told["keys"] = names;
            told["key_labels"] = json!(labels);
        }
        all.push(told);
    }
    let never = needed.iter().filter(|(_, (shown, hidden))| !shown || !hidden);
    wrong.extend(never.map(|(row, (shown, hidden))| format!("{row}, in the scenes: shown {shown}, hidden by another setting {hidden}")));
    wrong.extend(adapter::card().map(|(name, _)| format!("the rows are those of this PC's card, {name}")));
    fs::write(home.join("rows.json"), lines(&all)).unwrap();
    fs::write(home.join("wrong.txt"), wrong.join("\n")).unwrap();
}

#[test]
fn every_row_of_every_scene_is_the_one_both_programs_know() {
    let full = std::env::var_os(FULL).map(|_| (FULL, "1"));
    let given: Vec<_> = full.into_iter().chain([CARD]).collect();
    let home = alone("sync_tests::rows_of_every_scene", &given);
    let rows = fs::read_to_string(home.join("rows.json")).unwrap();
    let wrong = fs::read_to_string(home.join("wrong.txt")).unwrap();
    if let Some(out) = std::env::var_os(OUT) {
        fs::write(out, &rows).unwrap();
    }
    let _ = fs::remove_dir_all(home);
    assert!(wrong.is_empty(), "{wrong}");
    if full.is_none() {
        let known = KNOWN.replace('\r', "");
        let differs = rows.lines().zip(known.lines()).find(|(now, known)| now != known);
        assert!(
            rows == known,
            "the rows of the menu are no longer the ones the launcher's tests know.\nNow:   {}\nKnown: {}\nWith {OUT} set to the path of \
             launcher/src/launcher/testdata/case-settings-rows.json this test writes them again; then run the launcher's settingsSync suite.",
            differs.map_or("", |(now, _)| now),
            differs.map_or("", |(_, known)| known),
        );
    }
}

#[test]
#[ignore = "alone in its process: started by the test of the key of DLSS 5"]
fn dlss_5_by_its_key() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    let mut presses_while = |card, graphics, standing: fn() -> nr::Standing, count: usize| -> Vec<(Option<String>, Option<Value>)> {
        bench.put(&scene("the key", card, graphics));
        (0..count).map(|_| (turn_dlss5(&mut bench.s, standing), graphics_now().remove("dlss_nr"))).collect()
    };
    let mut presses = |card, graphics, count| presses_while(card, graphics, || nr::Standing::NoGuides, count);
    let said = |text: &str, word: Option<&str>| (Some(text.to_owned()), word.map(|word| json!(word)));
    let first = presses(Tier::Rtx50, json!({}), 3);
    assert_eq!(first, [said("DLSS 5: Auto", Some("auto")), said("DLSS 5: Off", None), said("DLSS 5: Auto", Some("auto"))]);
    let kept = presses(Tier::Rtx50, json!({ "dlss_nr": "on" }), 2);
    assert_eq!(kept, [said("DLSS 5: Off", None), said("DLSS 5: On", Some("on"))], "the mode it had comes back");
    let waits = presses(Tier::Rtx40, json!({}), 1);
    assert_eq!(waits, [said("DLSS 5: On. Applies at the next launch.", Some("on"))]);
    for card in [Tier::Rtx30, Tier::Amd, Tier::Intel] {
        assert_eq!(presses(card, json!({}), 1), [said(&tr("bind.Dlss5.why"), None)], "{card:?}");
    }
    let unfed = said("DLSS 5: On. Waiting: needs DLSS, FSR or XeSS.", Some("on"));
    let without = presses_while(Tier::Rtx50, json!({ "upscaler": "off" }), nr::standing, 3);
    assert_eq!(without, [unfed.clone(), said("DLSS 5: Off", None), unfed], "what the renderer says right after each press");
    let old = presses_while(Tier::Rtx50, json!({}), || nr::Standing::OldDriver, 1);
    assert_eq!(old, [said("DLSS 5: On. The graphics driver is too old. Update it, then restart the game.", Some("on"))]);
    let both = presses_while(Tier::Rtx40, json!({}), || nr::Standing::NoUpscaler, 1);
    assert_eq!(both, [said("DLSS 5: On. Applies at the next launch. Waiting: needs DLSS, FSR or XeSS.", Some("on"))]);
}

#[test]
fn the_key_of_dlss_5_turns_its_row_and_says_so() {
    let _ = fs::remove_dir_all(alone("sync_tests::dlss_5_by_its_key", &[CARD]));
}

fn with(fields: &mut Map<String, Value>, wrote: &Value) {
    for (key, value) in wrote.as_object().unwrap() {
        let gone = value.as_array().filter(|_| key == "-").into_iter().flatten().filter_map(Value::as_str).map(|key| (key, None));
        for (key, value) in gone.chain((key != "-").then_some((key.as_str(), Some(value)))) {
            let (block, name) = match key.split_once('.') {
                Some((block, name)) => (fields.entry(block).or_insert_with(|| json!({})).as_object_mut().unwrap(), name),
                None => (&mut *fields, key),
            };
            match value {
                Some(value) => block.insert(name.to_owned(), value.clone()),
                None => block.remove(name),
            };
        }
    }
}

#[test]
#[ignore = "alone in its process: started by the test of what the launcher writes"]
fn choices_made_in_the_launcher() {
    if home().is_none() {
        return;
    }
    let made: Vec<Value> = serde_json::from_str(LAUNCHERS).unwrap();
    let mut bench = Bench::new();
    let mut read = 0;
    let mut wrong = Vec::new();
    for scene in scenes() {
        bench.put(&scene);
        let rows: BTreeMap<String, Item> = all_rows(&bench.s).into_iter().collect();
        for one in made.iter().filter(|one| one["scene"] == scene.name) {
            let (id, k) = (one["id"].as_str().unwrap(), one["choice"].as_u64().unwrap() as usize);
            let mut fields = starts_as(&scene);
            with(&mut fields, &one["graphics"]);
            let (graphics, panel) = (json_text(&fields), one["panel"].as_str().unwrap_or(scene.panel));
            bench.given(&graphics, panel);
            bench.check(id, rows[id], k, "chosen in the launcher while the game runs");
            bench.start(&graphics, panel);
            bench.check(id, rows[id], k, "chosen in the launcher before the start");
            bench.back();
            read += 1;
        }
        wrong.extend(bench.wrong.drain(..).map(|line| format!("{}, {line}", scene.name)));
    }
    assert_eq!(read, made.len(), "a scene the menu's tests no longer have");
    assert!(wrong.is_empty(), "{} wrong of {read}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn what_the_launcher_writes_is_read_as_the_choice_that_was_made() {
    assert!(LAUNCHERS.lines().count() > 400, "written again by the launcher's settingsSync suite, with COROQ_TEST_SETTINGS_LAUNCHER");
    let _ = fs::remove_dir_all(alone("sync_tests::choices_made_in_the_launcher", &[CARD]));
}
