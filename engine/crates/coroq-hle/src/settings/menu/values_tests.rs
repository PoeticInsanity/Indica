// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs;
use std::sync::{Arc, Mutex};

use coroq_game::settings::PLAYER_OPTIONS;
use coroq_gpu::device::console::{self, Console};
use coroq_gpu::memory::card_budget;
use coroq_gpu::presentation::framegen::{automatic, dlssfg, offer::Tier, unlocker, xefg_mfg};
use coroq_gpu::presentation::upscale::{dlss, regeneration, rr, sharpen};
use coroq_gpu::presentation::{antilag, display, reflex};
use coroq_gpu::submission::frame;
use coroq_gpu::textures::{anisotropy, sharpness};
use serde_json::{Map, Value, json};
use tracing::{Event, Level, Metadata, field::Field, field::Visit, span};

use super::super::effects::Effect;
use super::super::graphics_live::{Key, key as kind};
use super::super::{editor, graphics, lang, ours, switches};
use super::model;
use super::placement::contract;
use super::sync_tests::{Bench, alone, home, json_text};
use super::*;
use crate::modules::media::{audio, audio_endpoint, session};
use crate::modules::system::priority;
use crate::population::{self, Group};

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

impl Warnings {
    fn refused(&self) -> Vec<String> {
        let mut keys: Vec<String> = std::mem::take(&mut *self.0.lock().unwrap())
            .iter()
            .filter_map(|line| line.strip_prefix("graphics: ")?.strip_suffix(" not applied")?.split_once('='))
            .map(|(key, _)| key.to_owned())
            .collect();
        keys.sort();
        keys.dedup();
        keys
    }
}

fn both(shown: impl Into<Value>, acting: impl Into<Value>) -> Value {
    let (shown, acting) = (shown.into(), acting.into());
    if shown == acting { shown } else { json!({ "shown": shown, "acting": acting }) }
}

fn layered(s: &State, key: &str) -> Option<Value> {
    let option = match key {
        "dlss_mode" => "upscaler_mode",
        "sharpen" => "upscaler_sharpening",
        "frame_rate_cap" => "frame_rate",
        "frame_generation_multiplier" => "frame_generation",
        "upscaler" | "render_scale" | "frame_generation" | "frame_generator" | "reflex" | "texture_detail"
        | "draw_distance" | "crowd_density" | "traffic_density" => key,
        _ => return None,
    };
    let o = &s.opts[model::option(s, option).unwrap()];
    if key == "frame_rate_cap" {
        return Some(o.wanted.map_or(json!(30), |k| match o.def.choices[k].text {
            "unlocked" => json!(0),
            _ => json!(o.def.choices[k].value as u32),
        }));
    }
    if key == "dlss_mode" {
        let word = |k: Option<usize>| k.map(|k| o.def.choices[k].text.replace(' ', "_"));
        let scale = if dlss::custom_percent().is_some() { 0. } else { f64::from(dlss::request().1) };
        let acting = o.def.choices.iter().position(|choice| (choice.value - scale).abs() < 1e-3);
        return Some(both(word(o.wanted.or_else(|| model::choices::own(o))), word(acting)));
    }
    let mut fields = Map::new();
    editor::put(&mut fields, o.def, o.wanted).unwrap();
    Some(fields.get(key).cloned().unwrap_or(Value::Null))
}

fn in_force(s: &State, key: &str) -> Value {
    if let Some(value) = layered(s, key) {
        return value;
    }
    if let Some(at) = switches::of(key) {
        return json!(switches::SWITCHES[at].words[usize::from(model::launch(s).switches[at])]);
    }
    if let Some(at) = editor::SCREEN_EFFECTS.iter().position(|&(effect, _)| effect == key) {
        let kept = !model::launch(s).effects_off[at];
        return match editor::SCREEN_EFFECTS[at].1 {
            Effect::Timecycle(fx) => both(kept, !crate::screen_fx::is_off(fx)),
            _ => json!(kept),
        };
    }
    let l = model::launch(s);
    let shown = || {
        let fields = graphics::read_fields().unwrap();
        graphics::display(fields.get("display").and_then(Value::as_object).cloned().unwrap_or_default())
    };
    match key {
        "language" => json!(lang::choice().name()),
        "dlss_sharpener" => json!(sharpen::wanted().word()),
        "frame_generation_auto" => json!(automatic::on()),
        "anti_lag" => json!(antilag::allowed()),
        "vendor_latency" => json!(l.vendor_latency),
        "frame_warp" => json!(crate::framewarp::setting()),
        "frame_warp_reach" => json!(crate::framewarp::reach()),
        "frame_warp_edges" => json!(crate::framewarp::edges().word()),
        "frame_rate_cap_frames" => json!(editor::CAP_FRAMES_WORDS[usize::from(!frame::displayed_cap_enabled())]),
        "frame_rate_vrr" => json!(frame::vrr_asked()),
        "background_frame_cap" => json!(frame::background_cap()),
        "first_person" => json!(crate::first_person::on()),
        "first_person_fov" => json!(crate::first_person::fov_setting()),
        "fov_on_foot" => json!(crate::camera_fov::on_foot_setting()),
        "fov_vehicle" => json!(crate::camera_fov::vehicle_setting()),
        "rain_fix" => json!(crate::rain_fix::on()),
        "anisotropic_filtering" => json!(anisotropy::wanted().word()),
        "texture_sharpness" => json!(sharpness::wanted().word()),
        "dlss_preset" => json!(editor::PRESETS[l.preset]),
        "dlss_rr" => json!(rr::setting()),
        "fsr_rr" => json!(regeneration::asked()),
        "vram_limit_mb" => json!(l.limit),
        "texture_budget" => json!(l.texture_budget.word()),
        "alias_share" => json!(editor::ALIAS_SHARES[l.alias_share]),
        "console_request" => {
            let runs = if console::current() == Console::SeriesS { "series-s" } else { "series-x" };
            match editor::CONSOLES[l.console] {
                None if runs == "series-x" => Value::Null,
                shown => both(shown.unwrap_or_default(), runs),
            }
        }
        "ray_tracing_mode" => json!(if l.rt_off { "off" } else { "dxr" }),
        "rt_off_light" => json!(editor::RT_OFF_LIGHTS[usize::from(l.light_off)]),
        "mfg_unlocker" => both(l.mfg_unlocker, unlocker::setting()),
        "dlss_fg_rtx2030" => both(l.fg_route, unlocker::route_setting()),
        "xefg_mfg" => both(l.xefg_mfg, xefg_mfg::setting()),
        "process_priority" => json!(priority::setting().word()),
        "cpu_placement" => json!(editor::PLACEMENTS[l.placement]),
        "efficient_cores" => json!(editor::ECORES[l.ecores]),
        "pipeline_workers" => json!(editor::WORKERS[l.workers]),
        "keep_awake" => json!(!l.keep_awake_off),
        "display.mode" => json!(shown().mode.word()),
        "display.aspect" => json!(shown().aspect.word()),
        "display.shape" => json!(display::Shape::of_config(&shown()).word()),
        "display.lines" => json!(shown().lines),
        "display.wide_ui" => json!(shown().wide_ui.map(display::WideUi::word)),
        "display.monitor" => json!(shown().monitor),
        "display.monitor_id" => json!(shown().monitor_id),
        "display.width" => json!(shown().size.map(|size| size[0])),
        "display.height" => json!(shown().size.map(|size| size[1])),
        "display.refresh" => json!(shown().refresh),
        "display.tearing" => json!(shown().tearing.unwrap_or(true)),
        "display.hdr" => json!(shown().hdr.unwrap_or(coroq_gpu::presentation::hdr::DEFAULT_MODE).word()),
        "display.color_filter" => json!(coroq_gpu::presentation::color_filter::percent()),
        "display.hdr_look" => json!(coroq_gpu::presentation::hdr::look().word()),
        "display.hdr_peak" => json!(shown().hdr_peak.unwrap_or(0)),
        "display.hdr_paper_white" => json!(shown().hdr_paper_white.unwrap_or(coroq_gpu::presentation::hdr::DEFAULT_PAPER)),
        "display.hdr_black" => json!(shown().hdr_black.unwrap_or(0)),
        "audio.device" => json!(audio_endpoint::chosen().map_or_else(|| "default".to_owned(), |(id, _)| id)),
        "audio.device_name" => json!(audio_endpoint::chosen().and_then(|(id, name)| name.filter(|name| *name != id))),
        "audio.volume" => json!(session::volume()),
        "audio.mute_unfocused" => json!(session::mute_unfocused()),
        "audio.channels" => json!(audio_endpoint::channels().word()),
        "audio.latency" => json!(audio::latency().word()),
        _ => panic!("the engine reads no {key}"),
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-6,
        _ => a == b,
    }
}

fn file_with(key: &str, value: Value) -> Map<String, Value> {
    let mut fields = json!({ "format": "coroq-graphics", "version": 1, "upscaler": "dlss" }).as_object().unwrap().clone();
    let companions = match key {
        "audio.device_name" => vec![("audio.device", json!("a device"))],
        "display.width" => vec![("display.height", json!(1080))],
        "display.height" => vec![("display.width", json!(1920))],
        _ => Vec::new(),
    };
    for (path, value) in companions.into_iter().chain([(key, value)]) {
        pick::put_field(&mut fields, path, Some(value)).unwrap();
    }
    fields
}

fn taken_values(rule: &Value) -> Vec<Value> {
    if let Some(values) = rule["values"].as_array() {
        return values.clone();
    }
    match rule["type"].as_str().unwrap() {
        "bool" => vec![json!(false), json!(true)],
        "text" => vec![json!("a text")],
        "integer" => {
            let (least, most) = (rule["least"].as_u64().unwrap(), rule["most"].as_u64().unwrap());
            vec![json!(least), json!(least.midpoint(most)), json!(most)]
        }
        _ => {
            let (least, most) = (rule["least"].as_f64().unwrap(), rule["most"].as_f64().unwrap());
            let step = rule["step"].as_f64().unwrap_or(most - least);
            (0..).map(|n| least + f64::from(n) * step).take_while(|v| *v <= most + 1e-9).map(|v| json!(v)).collect()
        }
    }
}

fn refused_values(rule: &Value) -> Vec<Value> {
    match rule["type"].as_str().unwrap() {
        "word" => vec![json!("no such word"), json!(7), json!(true)],
        "bool" => vec![json!("true"), json!(1)],
        "text" => vec![json!(7)],
        _ => {
            let mut values = vec![json!("many"), json!(true), json!(-1)];
            values.extend(rule["most"].as_f64().map(|most| json!(most + 1.)));
            values.extend(rule["values"].as_array().map(|_| json!(7777)));
            values
        }
    }
}

struct Reader {
    bench: Bench,
    contract: &'static Value,
    said: Warnings,
    wrong: Vec<String>,
}

impl Reader {
    fn read(&mut self, fields: &Map<String, Value>, live: bool) -> Vec<String> {
        let text = json_text(fields);
        self.said.refused();
        if live {
            self.bench.given(r#"{ "format": "coroq-graphics", "version": 1, "upscaler": "dlss" }"#, "");
            self.bench.given(&text, "");
        } else {
            self.bench.start(&text, "");
        }
        self.said.refused()
    }

    fn expect(&mut self, what: &str, key: &str, expected: &Value, refused: bool, said: &[String]) {
        let now = in_force(&self.bench.s, key);
        let now = if now.is_null() { self.contract["keys"][key]["default"].clone() } else { now };
        if !same(&now, expected) {
            self.wrong.push(format!("{what}: {key} is {now}, {expected} in the contract"));
        }
        if said.iter().any(|k| k == key) != refused {
            self.wrong.push(format!("{what}: {key} {} said to be refused", if refused { "not" } else { "wrongly" }));
        }
    }
}

#[test]
#[ignore = "alone in its process: started by the test of the values"]
fn values_of_every_key() {
    let Some(home) = home() else { return };
    let said = Warnings::default();
    tracing::subscriber::with_default(said.clone(), || {
        let mut reader = Reader { bench: Bench::new(), contract: contract(), said, wrong: Vec::new() };
        let contract = reader.contract;
        for case in contract["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let said = reader.read(case["file"].as_object().unwrap(), false);
            for (key, expected) in case["read"].as_object().unwrap() {
                let refused = case["refused"].as_array().is_some_and(|keys| keys.iter().any(|k| k == key));
                reader.expect(&format!("case {name}"), key, expected, refused, &said);
            }
        }
        for (key, rule) in contract["keys"].as_object().unwrap() {
            if rule["effect"] == "kept" || rule["companion"].is_string() {
                continue;
            }
            let absent = if rule["absent"].is_null() { &rule["default"] } else { &rule["absent"] };
            for live in [false, true] {
                let kept = live && key == "language";
                if live && matches!(kind(key), Key::NextStart) {
                    continue;
                }
                let how = if live { "while the game runs" } else { "at the start" };
                for value in taken_values(rule) {
                    let said = reader.read(&file_with(key, value.clone()), live);
                    let value = if value == "fullscreen" { json!("borderless") } else { value };
                    reader.expect(&format!("{value} {how}"), key, &value, false, &said);
                }
                let before = json!(lang::choice().name());
                let said = reader.read(&file_with(key, Value::Null), live);
                reader.expect(&format!("null {how}"), key, if kept { &before } else { &rule["default"] }, false, &said);
                for (older, now) in rule["older"].as_object().into_iter().flatten().filter(|_| key != "frame_generation") {
                    let said = reader.read(&file_with(key, json!(older)), live);
                    reader.expect(&format!("the older {older} {how}"), key, now, false, &said);
                }
                for value in refused_values(rule) {
                    let said = reader.read(&file_with(key, value.clone()), live);
                    reader.expect(&format!("{value} {how}"), key, if kept { &before } else { absent }, true, &said);
                }
            }
        }
        for (given, next) in [
            (json!({}), display::Shape::Screen),
            (json!({ "mode": "windowed" }), display::Shape::Own),
            (json!({ "mode": "borderless" }), display::Shape::Screen),
            (json!({ "mode": "borderless", "aspect": "wide" }), display::Shape::Own),
            (json!({ "mode": "windowed", "aspect": "screen" }), display::Shape::Screen),
            (json!({ "mode": "windowed", "shape": "21:9" }), display::Shape::Wide21),
            (json!({ "mode": "borderless", "aspect": "stretch" }), display::Shape::Own),
        ] {
            let file = json!({ "format": "coroq-graphics", "version": 1, "display": given });
            reader.bench.given(&json_text(file.as_object().unwrap()), "");
            let shown = display::next_shape();
            if shown != next {
                reader.wrong.push(format!("{given} while the game runs: {} at the next start, {} expected", shown.word(), next.word()));
            }
        }
        fs::write(home.join("wrong.txt"), reader.wrong.join("\n")).unwrap();
    });
}

#[test]
#[ignore = "alone in its process: started by the test of the values"]
fn values_of_a_first_start() {
    let Some(home) = home() else { return };
    let mut reader = Reader { bench: Bench::new(), contract: contract(), said: Warnings::default(), wrong: Vec::new() };
    let whole = reader.contract["cases"].as_array().unwrap().iter().max_by_key(|case| case["file"].to_string().len()).unwrap();
    let mut file = whole["file"].as_object().unwrap().clone();
    let mut read = whole["read"].as_object().unwrap().clone();
    for (key, value) in [
        ("display.hdr", json!("on")),
        ("display.color_filter", json!(75)),
        ("display.hdr_look", json!("contrast")),
        ("display.hdr_peak", json!(1000)),
        ("display.hdr_paper_white", json!(250)),
        ("display.hdr_black", json!(50)),
        ("display.wide_ui", json!("centered")),
        ("display.shape", json!("21:9")),
        ("display.tearing", json!(false)),
        ("audio.volume", json!(40)),
        ("audio.latency", json!("low")),
    ] {
        pick::put_field(&mut file, key, Some(value.clone())).unwrap();
        read.insert(key.to_owned(), value);
    }
    reader.bench.first_start(&json_text(&file), "");
    lang::adopt(lang::read_choice(editor::path()).unwrap());
    for (key, value) in &read {
        reader.expect("at a first start", key, value, false, &[]);
    }
    println!("{} settings read at a first start", read.len());
    fs::write(home.join("wrong.txt"), reader.wrong.join("\n")).unwrap();
}

#[test]
fn every_value_of_the_contract_is_read_as_it_says() {
    let mut wrong = String::new();
    for child in ["values_of_a_first_start", "values_of_every_key"] {
        let home = alone(&format!("values_tests::{child}"), &[]);
        wrong += &fs::read_to_string(home.join("wrong.txt")).unwrap();
        let _ = fs::remove_dir_all(home);
    }
    assert!(wrong.is_empty(), "{wrong}");
}

#[test]
#[ignore = "alone in its process: started by the test of the advice"]
fn modes_advised_one_after_the_other() {
    let Some(home) = home() else { return };
    model::card::shown_as(Some(Tier::Rtx50));
    let mut bench = Bench::new();
    let file = |mode: Value, advised: &str| {
        let file = json!({
            "format": "coroq-graphics", "version": 1, "upscaler": "dlss", "dlss_mode": mode, "recommended": { "dlss_mode": advised },
        });
        json_text(file.as_object().unwrap())
    };
    let (mut modes, mut said) = (Vec::new(), Vec::new());
    let mut look = |bench: &Bench| {
        modes.push(in_force(&bench.s, "dlss_mode"));
        let mode = Item::Setting(model::option(&bench.s, "upscaler_mode").unwrap());
        let advised = model::tr("menu.mode.advised").replace("{0}", "");
        said.push(model::facts(&bench.s, mode).iter().any(|fact| fact.ends_with(&advised)));
    };
    bench.start(&file(Value::Null, "balanced"), "");
    look(&bench);
    bench.given(&file(Value::Null, "dlaa"), "");
    look(&bench);
    bench.given(&file(json!("quality"), "performance"), "");
    look(&bench);
    let mode = Item::Setting(model::option(&bench.s, "upscaler_mode").unwrap());
    assert!(pick::reset(&mut bench.s, &[mode]) && pick::commit(&mut bench.s, "the test"), "{:?}", bench.s.menu.note);
    look(&bench);
    modes.push(graphics::read_fields().unwrap().remove("dlss_mode").unwrap_or(json!("absent")));
    fs::write(home.join("modes.json"), json!([modes, said]).to_string()).unwrap();
}

#[test]
fn the_mode_left_alone_follows_the_advice_for_the_card() {
    let of = |given: &[(&str, &str)]| -> Value {
        let home = alone("values_tests::modes_advised_one_after_the_other", given);
        let modes = serde_json::from_str(&fs::read_to_string(home.join("modes.json")).unwrap()).unwrap();
        let _ = fs::remove_dir_all(home);
        modes
    };
    let (followed, chosen) = (json!([true, true, false, true]), json!([false, false, false, false]));
    assert_eq!(of(&[]), json!([["balanced", "dlaa", "quality", "performance", null], followed]));
    assert_eq!(of(&[("COROQ_MODE_ADVISED", "0")]), json!([["quality", "quality", "quality", "quality", null], chosen]));
}

fn asked_of_the_game() -> String {
    format!(
        "{:?}, {:?} of its own size, {:?}, Reflex {:?}, sharpened {}, textures {} down, crowd {}, traffic {}",
        dlss::request(),
        dlss::custom_percent(),
        dlssfg::request(),
        reflex::requested(),
        sharpen::strength(),
        card_budget::texture_drop(),
        population::in_force(Group::Crowd),
        population::in_force(Group::Traffic),
    )
}

#[test]
#[ignore = "alone in its process: started by the test of the defaults"]
fn defaults_of_every_option() {
    let Some(home) = home() else { return };
    let _bench = Bench::new();
    let mut wrong = Vec::new();
    let mut compared = 0;
    ours(PLAYER_OPTIONS.iter().find(|def| def.key == "upscaler").unwrap().target, Some(1.));
    for def in PLAYER_OPTIONS.iter().filter(|def| !def.target.writes_guest_block()) {
        let Some(shown) = def.target.describe_engine_default() else { continue };
        let Some(choice) = def.choices.iter().find(|choice| choice.text == shown) else { continue };
        let mode = PLAYER_OPTIONS.iter().find(|other| other.key == "upscaler_mode").unwrap();
        if def.key == "render_scale" {
            ours(mode.target, mode.choices.iter().find(|choice| choice.text == "custom").map(|choice| choice.value));
        }
        ours(def.target, Some(choice.value));
        let chosen = asked_of_the_game();
        ours(def.target, None);
        let left = asked_of_the_game();
        if chosen != left {
            wrong.push(format!("{}: {shown} by default, but {left} without a choice and {chosen} with it", def.key));
        }
        compared += 1;
    }
    println!("{compared} options compared");
    assert!(compared >= 9, "{compared} options compared");
    fs::write(home.join("wrong.txt"), wrong.join("\n")).unwrap();
}

#[test]
fn an_option_left_alone_does_what_its_default_says() {
    let home = alone("values_tests::defaults_of_every_option", &[]);
    let wrong = fs::read_to_string(home.join("wrong.txt")).unwrap();
    let _ = fs::remove_dir_all(home);
    assert!(wrong.is_empty(), "{wrong}");
}
