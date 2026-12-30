// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::graphics_live::{Key, RETIRED, key as kind};
use super::lang::Lang;
use super::locale;
use super::profile_text::Speaker;
use coroq_game::settings::{PLAYER_OPTIONS, PlayerOption};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

const TEXT: &str = include_str!("graphics_contract.json");
const LAUNCHERS: &str = include_str!("../../../../../launcher/src/launcher/contract/graphics-contract.json");

fn contract() -> Value {
    serde_json::from_str(TEXT).unwrap()
}

fn object(value: &Value) -> &Map<String, Value> {
    value.as_object().unwrap()
}

fn words(value: &Value) -> Vec<&str> {
    value.as_array().map(|list| list.iter().map(|word| word.as_str().unwrap()).collect()).unwrap_or_default()
}

fn game(key: &str) -> Option<&'static PlayerOption> {
    PLAYER_OPTIONS.iter().find(|option| option.key == key)
}

pub(super) fn offers(key: &str, word: &str) -> bool {
    game(key).is_some_and(|option| option.choices.iter().any(|choice| choice.text == word))
}

fn groups(contract: &Value) -> Vec<(&str, &Value)> {
    contract["menu"]["pages"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|page| {
            let name = page["page"].as_str().unwrap();
            page["groups"].as_array().unwrap().iter().map(move |group| (name, group))
        })
        .collect()
}

fn places(contract: &Value) -> BTreeMap<String, Vec<String>> {
    let menu = &contract["menu"];
    let mut places: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (page, group) in groups(contract) {
        for id in words(&group["rows"]).into_iter().chain(words(&group["launcher"])) {
            places.entry(id.to_owned()).or_default().push(format!("{page}/{}", group["group"].as_str().unwrap()));
        }
    }
    for (key, row) in object(&menu["beside"]) {
        places.entry(key.clone()).or_default().push(format!("beside {row}"));
    }
    for key in words(&menu["unread"]) {
        places.entry(key.to_owned()).or_default().push("unread".to_owned());
    }
    places
}

fn labelled(key: &str) {
    for lang in Lang::ALL {
        assert!(locale::get(lang, key).is_some_and(|text| !text.trim().is_empty()), "{key} in {}", lang.code());
    }
}

#[test]
fn the_launcher_holds_the_same_contract() {
    assert!(TEXT == LAUNCHERS, "copy graphics_contract.json over the launcher's graphics-contract.json");
}

#[test]
fn every_setting_has_exactly_one_place() {
    let contract = contract();
    let places = places(&contract);
    let keys: BTreeSet<&str> = object(&contract["keys"])
        .keys()
        .map(String::as_str)
        .chain(PLAYER_OPTIONS.iter().map(|option| option.key))
        .collect();
    for key in keys {
        match places.get(key).map(Vec::as_slice) {
            Some([_]) => {}
            Some(several) => panic!("{key} stands in {several:?}"),
            None => panic!("{key} has no place"),
        }
    }
    for (id, places) in &places {
        assert_eq!(places.len(), 1, "{id} stands in {places:?}");
    }
}

#[test]
fn what_the_table_names_exists_in_it() {
    let contract = contract();
    let menu = &contract["menu"];
    let mut rows = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut folds = BTreeSet::new();
    for (page, group) in groups(&contract) {
        let name = group["group"].as_str().unwrap();
        assert!(names.insert(name), "two groups are called {name}");
        if let Some(outer) = group["within"].as_str() {
            assert!(folds.contains(&(page, outer)), "{name} stands in {outer}, a fold above it on its page");
        }
        if group["fold"].as_bool() == Some(true) {
            assert!(group["label"].is_string(), "the fold {name} has a label");
            folds.insert((page, name));
        }
        rows.extend(words(&group["rows"]).into_iter().chain(words(&group["launcher"])));
    }
    for (page, group) in groups(&contract) {
        for id in words(&group["shortcuts"]) {
            assert!(rows.contains(id), "{page} repeats {id}, which has no row");
            assert!(!words(&group["rows"]).contains(&id), "{page} shows {id} twice");
        }
    }
    for (key, row) in object(&menu["beside"]) {
        assert!(rows.contains(row.as_str().unwrap()), "{key} goes with {row}, which has no row");
    }
    for part in ["names", "flags", "together"] {
        for id in object(&menu[part]).keys() {
            assert!(rows.contains(id.as_str()), "{part} speaks of {id}, which has no row");
        }
    }
}

#[test]
fn rows_that_set_several_give_values_the_game_has() {
    let contract = contract();
    for (id, levels) in object(&contract["menu"]["together"]) {
        let mut sets: Vec<BTreeSet<&str>> = Vec::new();
        for (level, values) in object(levels) {
            let values = object(values);
            for (key, value) in values {
                assert!(offers(key, value.as_str().unwrap()), "{id} {level}: {key} has no {value}");
            }
            sets.push(values.keys().map(String::as_str).collect());
        }
        assert!(sets.len() > 1 && sets.iter().all(|set| *set == sets[0]), "{id}: every level sets the same rows");
    }
}

#[test]
fn a_row_hidden_by_another_setting_names_a_value_that_shows_it() {
    let contract = contract();
    let rows: BTreeSet<&str> = groups(&contract).into_iter().flat_map(|(_, group)| words(&group["rows"]).into_iter().chain(words(&group["launcher"]))).collect();
    for (row, needs) in object(&contract["menu"]["needs"]) {
        assert!(rows.contains(row.as_str()), "{row} has no row");
        let keys: Vec<&String> = object(needs).keys().collect();
        assert!(!keys.is_empty() && keys.is_sorted(), "{row}: {keys:?}");
        for (key, value) in object(needs) {
            let taken = match key.split_once('.') {
                Some(("title_settings", setting)) => offers(setting, value.as_str().unwrap()),
                Some(("dualsense", "adaptive_triggers" | "light_bar")) => value.is_boolean(),
                Some(("dualsense", "speaker")) => Speaker::of_word(value.as_str().unwrap()).is_some_and(|way| way != Speaker::Off),
                _ => accepts(&contract, key, value) || contract["keys"][key]["default"] == *value,
            };
            assert!(taken, "{row}: {key} takes no {value}");
        }
    }
}

fn values_of(at: &Value) -> Vec<&Value> {
    at.as_array().map_or_else(|| vec![at], |values| values.iter().collect())
}

#[test]
fn a_row_greyed_by_another_setting_says_why_and_never_keeps_both_on() {
    let contract = contract();
    let places = places(&contract);
    let apart = object(&contract["menu"]["apart"]);
    let greys = |row: &str, with: &str| {
        let rules = apart.get(row).and_then(Value::as_array).into_iter().flatten();
        rules.into_iter().any(|rule| rule["with"] == with && rule.get("while").is_none())
    };
    for (row, rules) in apart {
        assert!(places.contains_key(row), "{row} has no row");
        for rule in rules.as_array().unwrap() {
            let with = rule["with"].as_str().unwrap();
            assert!(with != row && places.contains_key(with), "{row}: {with} has no row");
            assert!(values_of(&rule["at"]).iter().all(|at| accepts(&contract, with, at)), "{row}: {with} takes no {}", rule["at"]);
            assert!(rule.get("while").is_none_or(|own| accepts(&contract, row, own)), "{row} takes no {}", rule["while"]);
            assert!(!greys(row, with) || !greys(with, row), "{row} and {with}: neither could be turned off");
            let goes = |what: &Value| match with {
                "frame_generation" => ["generated", "generator", "room"].iter().any(|known| what == known),
                "dlss_nr" => what == "neural",
                "fsr_rr" => what == "regeneration",
                _ => false,
            };
            assert!(rule.get("but_with").is_none_or(goes), "{row}: {rule}");
            labelled(rule["why"].as_str().unwrap());
        }
    }
}

#[test]
fn a_row_that_changes_nothing_keeps_its_place_and_says_why() {
    let contract = contract();
    let places = places(&contract);
    let absent = object(&contract["menu"]["absent"]);
    let together = || object(&contract["menu"]["together"]).values().flat_map(|levels| object(levels).values());
    assert!(absent["map_msaa"].get("card").is_none() && absent["vrs_enabled"]["card"] == "shading_rates");
    for (row, said) in absent {
        assert!(places.contains_key(row) && PLAYER_OPTIONS.iter().any(|def| def.key == row), "{row} has no row");
        assert!(object(said).keys().all(|key| key == "card" || key == "why"), "{row}: {said}");
        assert!(together().all(|level| level.get(row).is_none()), "{row} would gray a whole group");
        labelled(said["why"].as_str().unwrap());
    }
}

#[test]
fn a_row_kept_back_has_a_place_and_a_variable_that_shows_it() {
    let contract = contract();
    let places = places(&contract);
    for (row, variable) in object(&contract["menu"]["kept_back"]) {
        assert!(places.contains_key(row), "{row} has no row");
        assert!(variable.as_str().is_some_and(|name| name.starts_with("COROQ_")), "{row}: {variable}");
    }
}

#[test]
fn the_extra_frames_wait_for_the_upscalers_the_card_cannot_draw_them_with() {
    use coroq_gpu::presentation::middle_image::{FSR4, FSR4_LIGHT, RECONSTRUCTION, unsupported};
    let contract = contract();
    let rules = contract["menu"]["apart"]["middle_image"].as_array().unwrap();
    assert_eq!(rules.iter().any(|rule| rule["with"] == "dlss_rr"), unsupported(RECONSTRUCTION));
    let rule = rules.iter().find(|rule| rule["with"] == "upscaler");
    for upscaler in contract["keys"]["upscaler"]["values"].as_array().unwrap() {
        let waits = rule.is_some_and(|rule| !values_of(&rule["at"]).contains(&upscaler));
        assert_eq!(waits, unsupported(upscaler.as_str().unwrap()), "{upscaler}");
    }
    let rule = rules.iter().find(|rule| rule["with"] == "fsr_version");
    for version in contract["keys"]["fsr_version"]["values"].as_array().unwrap() {
        let waits = rule.is_some_and(|rule| !values_of(&rule["at"]).contains(&version));
        let apart = match version.as_str().unwrap() {
            "4" => unsupported(FSR4),
            "4-light" => unsupported(FSR4_LIGHT),
            _ => false,
        };
        assert_eq!(waits, apart, "FSR {version}");
    }
}

#[test]
fn a_reason_that_names_a_setting_gives_the_name_its_row_has() {
    let named = [
        ("menu.sw.middle_image.why.fsr_rr", "menu.fsr_rr"),
        ("menu.sw.middle_image.why.dlss_rr", "menu.dlss_rr"),
        ("menu.sw.middle_image.state.queue", "menu.sw.frame_latency"),
        ("menu.sw.middle_image.state.shared", "panel.alias_share"),
        ("title.full_water_reflections.why", "menu.sw.full_reflections"),
        ("menu.sw.full_reflections.why", "menu.sw.rr_reflections"),
        ("title.reflection_rays.why", "menu.sw.rr_reflections"),
        ("menu.sw.rr_reflections.why", "menu.dlss_rr"),
        ("menu.sw.mfg_unlocker_version.why.unlock", "menu.mfg_unlocker"),
        ("menu.sw.mfg_unlocker_version.why.route", "menu.dlss_fg_route"),
    ];
    for (reason, row) in named {
        for lang in Lang::ALL {
            let name = locale::text(lang, row).split(['(', '（']).next().unwrap().trim_end();
            assert!(locale::text(lang, reason).contains(name), "{reason} in {}", lang.code());
        }
    }
}

#[test]
fn every_name_of_the_table_is_written_in_every_language() {
    let contract = contract();
    let menu = &contract["menu"];
    for page in menu["pages"].as_array().unwrap() {
        labelled(page["label"].as_str().unwrap());
    }
    for (_, group) in groups(&contract) {
        if let Some(label) = group["label"].as_str().filter(|_| !words(&group["rows"]).is_empty()) {
            labelled(label);
        }
        if let Some(tag) = group["tag"].as_str() {
            labelled(&format!("menu.flag.{tag}"));
        }
    }
    for label in object(&menu["names"]).values() {
        labelled(label.as_str().unwrap());
    }
    for flag in object(&menu["flags"]).values() {
        labelled(&format!("menu.flag.{}", flag.as_str().unwrap()));
    }
    labelled("menu.mixed");
}

pub(super) fn accepts(contract: &Value, key: &str, value: &Value) -> bool {
    if value.is_null() || value == "card" && contract["presets"]["card"].get(key).is_some() {
        return true;
    }
    let rule = &contract["keys"][key];
    match rule["type"].as_str() {
        Some("word") => words(&rule["values"]).contains(&value.as_str().unwrap_or_default()),
        Some("bool") => value.is_boolean(),
        Some("text") => value.is_string(),
        Some("integer" | "number") => {
            let Some(number) = value.as_f64() else { return false };
            match rule["values"].as_array() {
                Some(list) => list.contains(value),
                None => rule["automatic"] == *value || (rule["least"].as_f64().unwrap()..=rule["most"].as_f64().unwrap()).contains(&number),
            }
        }
        _ => false,
    }
}

fn check_block(contract: &Value, preset: &str, block: &Value) {
    for (key, value) in object(block) {
        match key.as_str() {
            "title_settings" => {
                for (key, value) in object(value) {
                    assert!(game(key).is_some(), "{preset}: the game has no {key}");
                    assert!(value.is_null() || offers(key, value.as_str().unwrap()), "{preset}: {key} has no {value}");
                }
            }
            "display" => {
                for (key, value) in object(value) {
                    let key = format!("display.{key}");
                    assert!(accepts(contract, &key, value), "{preset}: {key} takes no {value}");
                }
            }
            _ => assert!(accepts(contract, key, value), "{preset}: {key} takes no {value}"),
        }
    }
}

const CONDITIONS: [&str; 4] = ["output_lines_up_to", "card_gib_under", "card_gib_over", "generates"];

#[test]
fn presets_write_values_the_settings_take() {
    let contract = contract();
    let presets = &contract["presets"];
    let mut seen: Vec<&str> = Vec::new();
    for preset in presets["list"].as_array().unwrap() {
        let id = preset["preset"].as_str().unwrap();
        assert!(!seen.contains(&id), "two presets are called {id}");
        if let Some(from) = preset["from"].as_str() {
            assert!(seen.contains(&from), "{id} starts from {from}, a preset before it");
        }
        seen.push(id);
        check_block(&contract, id, &preset["settings"]);
        for case in preset["cases"].as_array().into_iter().flatten() {
            check_block(&contract, id, &case["settings"]);
            for condition in object(&case["when"]).keys() {
                assert!(CONDITIONS.contains(&condition.as_str()), "{id}: {condition} is no condition");
            }
        }
        for key in words(&preset["raises"]) {
            let settings = &preset["settings"];
            assert!(settings.get(key).or_else(|| settings["title_settings"].get(key)).is_some(), "{id} does not set {key}");
        }
        assert_eq!(preset["settings"].get("frame_rate_cap"), Some(&json!(30)), "{id} caps the frame rate at 30");
    }
    assert_eq!(seen, ["balanced", "console", "ps5pronative", "quality", "ps5pro", "ultrawidemax"]);
}

#[test]
fn the_final_lineup_has_six_visible_labels() {
    let contract = contract();
    let list = contract["presets"]["list"].as_array().unwrap();
    let ids: Vec<&str> = list.iter().map(|p| p["preset"].as_str().unwrap()).collect();
    assert_eq!(ids, ["balanced", "console", "ps5pronative", "quality", "ps5pro", "ultrawidemax"]);
    let expected = [("balanced", "preset.seriess", "Series S"), ("console", "preset.seriesx", "Series X"), ("ps5pronative", "preset.ps5pro", "PS5 Pro"), ("quality", "preset.ultra", "Ultra"), ("ps5pro", "preset.ultrawide", "Ultrawide"), ("ultrawidemax", "preset.ultrawidemax", "Ultrawide Max")];
    for preset in list {
        let id = preset["preset"].as_str().unwrap();
        let (_, key, words) = expected.iter().find(|(one, _, _)| *one == id).copied().unwrap();
        assert_eq!(preset["label"].as_str(), Some(key), "{id}");
        for lang in Lang::ALL {
            assert_eq!(locale::get(lang, key), Some(words), "{id} in {}", lang.code());
            for part in ["line", "help"] {
                let text = locale::text(lang, preset[part].as_str().unwrap());
                assert!(!text.trim().is_empty(), "{id} {part} in {}", lang.code());
                assert!(!text.to_ascii_lowercase().contains("coroq"), "{id} {part} in {} names Coroq", lang.code());
            }
        }
    }
    for gone in ["performance", "5090-dlaa", "5090-quality"] {
        assert!(!list.iter().any(|p| p["preset"] == gone), "{gone} is still offered");
    }
    let first = &contract["presets"]["first"];
    assert_eq!(first["preset"], "quality");
    assert_eq!(first["note"], "preset.ultra.note");
    assert_eq!(first["cases"].as_array().map(Vec::len), Some(0));
}

#[test]
fn the_series_presets_request_their_own_console_and_leave_its_values_to_the_game() {
    let contract = contract();
    let list = &contract["presets"]["list"];
    let of = |id: &str| list.as_array().unwrap().iter().find(|p| p["preset"] == id).unwrap();
    for (id, console) in [("console", "series-x"), ("balanced", "series-s")] {
        let preset = of(id);
        let settings = preset["settings"].as_object().unwrap();
        assert_eq!(settings.get("console_request"), Some(&json!(console)), "{id}");
        for (key, value) in [("upscaler", json!("off")), ("dlss_mode", json!("quality")), ("sharpen", json!(0)), ("frame_generation", json!("off")), ("frame_rate_cap", json!(30)), ("ray_tracing_mode", json!("card")), ("texture_detail", json!(0)), ("draw_distance", json!(100)), ("crowd_density", json!(100)), ("traffic_density", json!(100))] {
            assert_eq!(settings.get(key), Some(&value), "{id}: {key}");
        }
        assert_eq!(preset["rest"], "default", "{id}: every other preset row goes back to the game's own console value");
        if id == "balanced" {
            assert!(!settings.contains_key("title_settings"), "Series S omits title_settings so the engine's own Series S console profile applies at runtime");
            assert_eq!(settings.len(), 11, "{id}: only the console picture and no PC-balanced tuning");
        } else {
            assert_eq!(settings.get("title_settings"), Some(&json!({"frame_rate": null})), "{id}: only the title frame rate is put back to the game's own value");
            assert_eq!(settings.len(), 12, "{id}: only the console picture and no PC-balanced tuning");
        }
    }
    assert_eq!(of("console")["settings"]["console_request"], "series-x");
    assert_eq!(of("balanced")["settings"]["console_request"], "series-s");
    assert_ne!(of("console")["settings"], of("balanced")["settings"]);
}

#[test]
fn ps5_pro_native_matches_the_upstream_ps5_pro_profile_without_a_display_override() {
    let contract = contract();
    let list = contract["presets"]["list"].as_array().unwrap();
    let preset = list.iter().find(|p| p["preset"] == "ps5pronative").unwrap();
    assert_eq!(preset["label"], "preset.ps5pro");
    assert_eq!(preset["line"], "preset.ps5pro.line");
    assert_eq!(preset["help"], "preset.ps5pro.help");
    assert_eq!(preset["switch"], "COROQ_PRESET_PS5PRONATIVE");
    assert_eq!(preset["console"], "series-x");
    assert_eq!(preset["rest"], "default");
    assert!(preset.get("cases").is_none() && preset.get("raises").is_none() && preset.get("from").is_none());
    let expected: Value = serde_json::from_str(
        r#"{
            "upscaler": "card", "dlss_mode": "dlaa", "dlss_preset": "default", "render_scale": 99, "sharpen": 0,
            "frame_generation": "2x", "frame_generation_multiplier": 2, "frame_generation_auto": false,
            "frame_generator": "card", "frame_rate_cap": 30, "reflex": "card", "ray_tracing_mode": "card",
            "texture_detail": 0, "draw_distance": 100, "crowd_density": 100, "traffic_density": 100,
            "title_settings": {
                "frame_rate": "60", "resolution": "2560x1440", "global_illumination_quality": "high",
                "bvh_quality": "ultra", "rt_lod_light_shadows": "on", "rt_dynamic_shadows": "on",
                "reflection_rays": "high", "mirror_quality": "high", "shadow_alpha_shadow_quality": "high",
                "directional_shadow_quality": "high", "local_shadow_quality": "high", "shadow_soft_shadows": "high",
                "sun_screen_shadows": "high", "motion_blur": null, "motion_blur_limit": null,
                "motion_blur_scale": "1.5", "texture_streaming_quality": "high", "people_texture_quality": "ultra",
                "ped_prop_max_texture_quality": "ultra", "weapon_texture_quality": "medium", "max_tex_upgrades_per_frame": "20"
            }
        }"#,
    )
    .unwrap();
    assert_eq!(preset["settings"], expected);
    let settings = preset["settings"].as_object().unwrap();
    assert!(settings.get("display").is_none(), "PS5 Pro has no display override");
    assert_eq!(settings["title_settings"].as_object().unwrap().len(), 21);
    for key in ["dlss_rr", "rr_reflections", "rt_tuning", "rr_raw_shadows", "full_reflections", "anisotropic_filtering"] {
        assert!(settings.get(key).is_none(), "PS5 Pro leaves out {key}");
    }
    assert_eq!(list.iter().position(|p| p["preset"] == "ps5pronative"), Some(2), "PS5 Pro sits directly after Series X and before Ultra");
    let first = &contract["presets"]["first"];
    assert_eq!(first["preset"], "quality", "Ultra stays the default first preset");
}

#[test]
fn ultra_equals_the_approved_1440p_profile_field_by_field() {
    let contract = contract();
    let preset = contract["presets"]["list"].as_array().unwrap().iter().find(|p| p["preset"] == "quality").unwrap();
    let expected: Value = serde_json::from_str(
        r#"{
            "upscaler": "dlss", "dlss_mode": "quality", "dlss_rr": true,
            "frame_generation": "2x", "frame_generation_multiplier": 2, "frame_generator": null,
            "frame_rate_cap": 30, "reflex": "boost", "ray_tracing_mode": "dxr",
            "rr_reflections": "raw", "rt_tuning": "raw", "rr_raw_shadows": "both", "full_reflections": "on",
            "anisotropic_filtering": "16", "texture_detail": 0,
            "draw_distance": 100, "crowd_density": 100, "traffic_density": 100,
            "display": {"mode": "borderless", "width": 2560, "height": 1440},
            "title_settings": {
                "async_compute_enabled": "on", "bvh_quality": "high", "desired_fps": "60",
                "directional_shadow_quality": "ultra", "frame_rate": "60", "global_illumination_quality": "ultra",
                "graphics_quality_preset": "3", "grass_distance": "100%", "hair_gpu_memory_budget": "ultra",
                "lighting_quality": "medium", "local_shadow_quality": "ultra", "map_msaa": "on",
                "people_texture_quality": "ultra", "ped_prop_max_texture_quality": "ultra", "surface_relief": "medium",
                "reflection_rays": "medium", "resolution": "2560x1440",
                "rt_directional_shadows": "medium", "rt_dynamic_shadows": "on", "rt_local_shadows": "medium",
                "rt_lod_light_shadows": "on", "shadow_alpha_shadow_quality": "high", "long_shadows": "off",
                "shadow_soft_shadows": "medium", "sharpen_intensity": "2", "screen_occlusion": "high",
                "skin_scattering": "high", "texture_quality": "ultra", "texture_streaming_quality": "medium",
                "timecycle_quality": "high", "transfer_queues": "on", "vehicle_texture_quality": "ultra",
                "volumetrics_lighting_quality": "ultra", "volumetrics_raymarch_quality": "ultra",
                "volumetrics_raymarch_resolution_unclamped": "on", "water_lighting": "medium",
                "water_simulation_quality": "ultra", "water_surface_wave_sim_quality": "ultra",
                "water_tessellation_quality": "ultra", "water_screen_reflections": "on"
            }
        }"#,
    )
    .unwrap();
    assert_eq!(preset["settings"], expected);
    assert_eq!(preset["rest"], "default");
    assert!(preset.get("cases").is_none() && preset.get("raises").is_none() && preset.get("from").is_none());
}

#[test]
fn ultrawide_uses_the_ps5_pro_base_with_dlss_quality_fixed_x2_and_raw_rays() {
    let contract = contract();
    let preset = contract["presets"]["list"].as_array().unwrap().iter().find(|p| p["preset"] == "ps5pro").unwrap();
    let settings = preset["settings"].as_object().unwrap();
    for (key, value) in [
        ("upscaler", json!("dlss")), ("dlss_mode", json!("quality")), ("frame_generation", json!("2x")),
        ("frame_generation_multiplier", json!(2)), ("frame_generation_auto", json!(false)), ("frame_rate_cap", json!(30)),
        ("dlss_rr", json!(true)), ("rr_reflections", json!("raw")), ("rt_tuning", json!("raw")),
        ("rr_raw_shadows", json!("both")), ("full_reflections", json!("on")), ("texture_detail", json!(0)),
        ("draw_distance", json!(100)), ("crowd_density", json!(100)), ("traffic_density", json!(100)),
        ("display", json!({"mode": "borderless", "shape": "32:9", "wide_ui": "edges", "width": 5120, "height": 1440})),
    ] {
        assert_eq!(settings.get(key), Some(&value), "{key}");
    }
    assert!(settings.get("render_scale").is_none(), "no 99% render-scale assumption");
    assert_eq!(preset["console"], "series-x");
    assert_eq!(preset["switch"], "COROQ_PRESET_PS5PRO");
    let title = settings["title_settings"].as_object().unwrap();
    assert_eq!(title.len(), 21, "the PS5 Pro base title rows stay whole");
    for (key, value) in [("frame_rate", json!("60")), ("resolution", json!("2560x1440")), ("global_illumination_quality", json!("high")), ("bvh_quality", json!("ultra")), ("reflection_rays", json!("high")), ("mirror_quality", json!("high")), ("motion_blur", Value::Null), ("motion_blur_limit", Value::Null), ("motion_blur_scale", json!("1.5")), ("max_tex_upgrades_per_frame", json!("20"))] {
        assert_eq!(title.get(key), Some(&value), "{key}");
    }
    assert_eq!(preset["rest"], "default");
}

#[test]
fn ultrawidemax_mirrors_the_corrected_ultra_on_a_32_9_display() {
    let contract = contract();
    let list = contract["presets"]["list"].as_array().unwrap();
    let quality = list.iter().find(|p| p["preset"] == "quality").unwrap();
    let max = list.iter().find(|p| p["preset"] == "ultrawidemax").unwrap();
    assert_eq!(max["label"], "preset.ultrawidemax");
    assert_eq!(max["line"], "preset.ultrawidemax.line");
    assert_eq!(max["help"], "preset.ultrawidemax.help");
    assert_eq!(max["switch"], "COROQ_PRESET_ULTRAWIDEMAX");
    assert_eq!(max["console"], "series-x");
    assert_eq!(max["rest"], "default");
    assert!(max.get("cases").is_none() && max.get("raises").is_none() && max.get("from").is_none());
    let mut expected = quality["settings"].clone();
    expected["display"] = json!({"mode": "borderless", "shape": "32:9", "wide_ui": "edges", "width": 5120, "height": 1440});
    assert_eq!(max["settings"], expected);
    let title = max["settings"]["title_settings"].as_object().unwrap();
    assert_eq!(title.len(), 40, "Ultra Max carries the corrected Ultra title rows");
    for (key, value) in [
        ("shadow_alpha_shadow_quality", json!("high")), ("desired_fps", json!("60")),
        ("graphics_quality_preset", json!("3")), ("texture_quality", json!("ultra")),
        ("water_simulation_quality", json!("ultra")), ("water_surface_wave_sim_quality", json!("ultra")),
        ("water_tessellation_quality", json!("ultra")), ("async_compute_enabled", json!("on")),
        ("transfer_queues", json!("on")), ("grass_distance", json!("100%")),
        ("long_shadows", json!("off")), ("hair_gpu_memory_budget", json!("ultra")),
        ("surface_relief", json!("medium")), ("sharpen_intensity", json!("2")),
        ("water_screen_reflections", json!("on")), ("map_msaa", json!("on")),
        ("reflection_rays", json!("medium")), ("lighting_quality", json!("medium")),
        ("texture_streaming_quality", json!("medium")), ("local_shadow_quality", json!("ultra")),
        ("rt_directional_shadows", json!("medium")), ("rt_local_shadows", json!("medium")),
        ("shadow_soft_shadows", json!("medium")), ("water_lighting", json!("medium")),
        ("directional_shadow_quality", json!("ultra")), ("global_illumination_quality", json!("ultra")),
        ("volumetrics_raymarch_quality", json!("ultra")),
        ("volumetrics_raymarch_resolution_unclamped", json!("on")), ("resolution", json!("2560x1440")),
    ] {
        assert_eq!(title.get(key), Some(&value), "{key}");
    }
}

#[test]
fn presets_hold_rows_of_the_table() {
    let contract = contract();
    let presets = &contract["presets"];
    let held = words(&presets["groups"]);
    let mut rows = BTreeSet::new();
    let mut every = BTreeSet::new();
    let mut names = BTreeSet::new();
    for (_, group) in groups(&contract) {
        let name = group["group"].as_str().unwrap();
        names.insert(name);
        every.extend(words(&group["rows"]));
        if held.contains(&name) {
            rows.extend(words(&group["rows"]));
        }
    }
    for group in &held {
        assert!(names.contains(group), "no group is called {group}");
    }
    for id in words(&presets["outside"]) {
        assert!(rows.contains(id), "{id} is outside already");
    }
    for id in words(&presets["own"]) {
        assert!(every.contains(id), "{id} has no row");
    }
    for key in object(&presets["card"]).keys() {
        assert!(contract["keys"].get(key).is_some(), "{key} is no setting");
    }
    for key in [&presets["record"], &presets["custom"]["key"]] {
        assert!(words(&contract["meta"]).contains(&key.as_str().unwrap()), "{key} is no setting and stands in meta");
    }
}

#[test]
fn the_preset_a_game_starts_with_is_one_of_the_list() {
    let contract = contract();
    let first = &contract["presets"]["first"];
    let list = contract["presets"]["list"].as_array().unwrap();
    let listed = |one: &Value| list.iter().any(|preset| preset["preset"] == one["preset"]);
    assert!(listed(first), "no preset is called {}", first["preset"]);
    for case in first["cases"].as_array().unwrap() {
        assert!(listed(case), "no preset is called {}", case["preset"]);
        for condition in object(&case["when"]).keys() {
            assert!(CONDITIONS.contains(&condition.as_str()), "{condition} is no condition");
        }
    }
    labelled(first["note"].as_str().unwrap());
}

#[test]
fn every_text_of_a_preset_is_written_in_every_language() {
    let contract = contract();
    for preset in contract["presets"]["list"].as_array().unwrap() {
        for part in ["label", "line", "plain", "help"] {
            if let Some(key) = preset[part].as_str() {
                labelled(key);
                for hole in ["{0}", "{1}"] {
                    let spoken = Lang::ALL.map(|lang| locale::text(lang, key).contains(hole));
                    assert!(spoken.iter().all(|&has| has == spoken[0]), "{key}: {hole} is in some languages only");
                }
            }
        }
    }
    for key in ["name", "none", "custom", "changed", "changed.one", "revert", "save", "undo"] {
        labelled(&format!("preset.{key}"));
    }
    for part in ["label", "note", "help"] {
        labelled(contract["presets"]["custom"][part].as_str().unwrap());
    }
}

#[test]
fn the_texture_sharpness_reads_the_cases_of_the_contract() {
    use super::{editor::TEXTURE_SHARPNESS, graphics::texture_sharpness_of};
    use coroq_gpu::textures::sharpness::{Sharpness, WORDS};
    let contract = contract();
    let key = &contract["keys"][TEXTURE_SHARPNESS];
    assert_eq!(words(&key["values"]), WORDS);
    assert_eq!(key["default"], Sharpness::default().word());
    let cases = contract["cases"].as_array().unwrap().iter();
    let mut read = 0;
    for case in cases.filter(|case| case["read"].get(TEXTURE_SHARPNESS).is_some()) {
        let sharpness = texture_sharpness_of(case["file"].get(TEXTURE_SHARPNESS));
        assert_eq!(case["read"][TEXTURE_SHARPNESS], sharpness.word(), "{}", case["name"]);
        read += 1;
    }
    assert!(read >= 4, "{read} cases");
}

#[test]
fn the_settings_that_are_gone_are_those_of_the_contract() {
    use super::graphics_live::{Key, RETIRED, key, retired_option};
    let contract = contract();
    assert_eq!(words(&contract["retired"]), RETIRED);
    for path in RETIRED {
        assert_eq!(key(path), Key::Meta, "{path}");
        let option = path.trim_start_matches("title_settings.");
        assert!(game(option).is_none(), "{path} still has a row");
        assert!(retired_option(option), "a settings.ini that still holds {option} is read without a warning");
    }
    assert!(!PLAYER_OPTIONS.iter().any(|def| retired_option(def.key)) && !retired_option("no_such_setting"));
}

#[test]
fn a_setting_that_got_another_key_has_a_level_for_each_one_of_before() {
    use super::graphics_live::{Key, RETIRED, key};
    let contract = contract();
    for (from, rule) in contract["moved"].as_object().unwrap() {
        let to = rule["to"].as_str().unwrap();
        let of_the_title = |path: &str| path.strip_prefix("title_settings.").unwrap().to_owned();
        assert!(game(&of_the_title(from)).is_none() && !RETIRED.contains(&from.as_str()), "{from} is now {to}");
        assert!(matches!(key(to), Key::Title(_)), "{to}");
        let def = game(&of_the_title(to)).unwrap_or_else(|| panic!("{to} has no row"));
        for (word, level) in rule["words"].as_object().unwrap() {
            assert!(def.choices.iter().any(|choice| level == choice.text), "{from} {word}: {level} is no level of {to}");
        }
    }
}

#[test]
fn every_setting_acts_when_the_contract_says() {
    let contract = contract();
    let mut wrong = Vec::new();
    for (key, rule) in contract["keys"].as_object().unwrap() {
        let said = rule["effect"].as_str().unwrap();
        let does = match kind(key) {
            Key::Meta => "kept",
            Key::Live => "live",
            Key::NextStart => "next_start",
            Key::Layer(option) => {
                let known = PLAYER_OPTIONS.iter().any(|def| def.key == option);
                if known { "live" } else { "an option that is gone" }
            }
            Key::Title(_) => "a setting of the title",
            Key::Unknown => "nothing",
        };
        if said != does {
            wrong.push(format!("{key}: {said} in the contract, {does} in the engine"));
        }
    }
    for def in PLAYER_OPTIONS.iter().filter(|def| def.target.writes_guest_block()) {
        if !matches!(kind(&format!("title_settings.{}", def.key)), Key::Title(_)) && !RETIRED.contains(&def.key) {
            wrong.push(format!("title_settings.{} is not read", def.key));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_upscaling_mode_left_alone_renders_at_quality() {
    let quality = game("upscaler_mode").unwrap().choices.iter().find(|choice| choice.text == "quality").unwrap();
    assert!((super::unchosen_scale() - quality.value).abs() < 1e-3, "{} and {}", super::unchosen_scale(), quality.value);
}

macro_rules! texts {
    ($($lang:literal),*) => {
        [$((
            $lang,
            include_str!(concat!("locales/", $lang, ".json")),
            include_str!(concat!("../../../../../launcher/src/launcher/menu/menu-", $lang, ".json")),
        )),*]
    };
}

#[test]
fn a_text_both_programs_have_is_the_same_in_both() {
    let of = |text: &str| serde_json::from_str::<Map<String, Value>>(text).unwrap();
    let mut wrong = Vec::new();
    let mut shared = 0;
    for (lang, ours, launcher) in texts!["en", "fr", "es", "de", "it", "pt-BR", "ru", "pl", "zh-CN"] {
        let (ours, launcher) = (of(ours), of(launcher));
        for (key, text) in &ours {
            let Some(other) = launcher.get(key) else { continue };
            shared += 1;
            if other != text {
                wrong.push(format!("{lang} {key}: {text} in the game, {other} in the launcher"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(shared > 9 * 1000, "only {shared} texts compared");
}
