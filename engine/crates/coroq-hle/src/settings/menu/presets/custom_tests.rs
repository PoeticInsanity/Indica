// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::tests::{fields, machines, pc};
use super::*;

fn top() -> Machine {
    Machine { name: "NVIDIA GeForce RTX 5090".into(), ..pc(Tier::Rtx50, 32., 2160) }
}

fn every_path() -> Vec<String> {
    let title = PLAYER_OPTIONS.iter().filter(|option| option.target.writes_guest_block()).map(|option| format!("title_settings.{}", option.key));
    let keys = contract()["keys"].as_object().unwrap().keys().filter(|key| !LEFT.contains(&key.as_str())).cloned();
    keys.chain(title).collect()
}

fn moved(path: &str) -> Value {
    if let Some(name) = path.strip_prefix("title_settings.") {
        let option = PLAYER_OPTIONS.iter().find(|option| option.key == name).unwrap();
        return json!(option.choices.last().unwrap().text);
    }
    let key = &contract()["keys"][path];
    let other = |value: &&Value| **value != key["default"] && !value.is_null();
    match key["type"].as_str().unwrap() {
        "bool" => json!(key["default"] != json!(true)),
        "text" => json!("another"),
        _ => match key["values"].as_array() {
            Some(values) => values.iter().rfind(other).unwrap().clone(),
            None => [&key["most"], &key["least"]].into_iter().find(other).unwrap().clone(),
        },
    }
}

fn everything_moved() -> Fields {
    every_path().into_iter().map(|path| (path.clone(), moved(&path))).collect()
}

fn pick(id: &str, now: &Fields, pc: &Machine, mine: &[Own]) -> Fields {
    let asked = |one: &Listed| match one {
        Listed::Built(built) => built.id() == id,
        Listed::Own(own) => own.name == id,
        _ => false,
    };
    after_pick(listed(now, pc, mine).into_iter().find(asked).unwrap(), now, pc, mine)
}

fn standing_on(id: &str, pc: &Machine) -> Fields {
    let mut now = pick(id, &Fields::new(), pc, &[]);
    now.remove(CUSTOM);
    assert_eq!(in_use_of(&now, pc, &[]).changed, 0);
    now
}

fn back(now: &Fields, pc: &Machine, mine: &[Own]) -> Option<Fields> {
    let kept = listed(now, pc, mine).into_iter().find(|one| matches!(one, Listed::Custom(_)))?;
    Some(after_pick(kept, now, pc, mine))
}

fn unlike(one: &Fields, other: &Fields, pc: &Machine) -> Vec<String> {
    every_path().into_iter().filter(|path| effective(one, path, pc) != effective(other, path, pc)).collect()
}

#[test]
fn the_settings_of_the_player_come_back_whole_after_any_two_presets() {
    let starts = [
        everything_moved(),
        fields(json!({ "crowd_density": 50 })),
        fields(json!({ "upscaler": null, "reflex": null, "texture_detail": "1 level down", "frame_generation": "on", "frame_generation_multiplier": 3 })),
    ];
    for pc in machines().into_iter().chain([top()]) {
        let ids: Vec<&str> = Built::all().filter(|built| built.offered(&pc)).map(Built::id).collect();
        for start in &starts {
            let from = in_use_of(start, &pc, &[]);
            assert!(from.changed > 0, "{}: the start is the player's own", pc.name);
            for one in &ids {
                for other in &ids {
                    let tried = pick(other, &pick(one, start, &pc, &[]), &pc, &[]);
                    let again = back(&tried, &pc, &[]).unwrap_or_else(|| panic!("{one}, then {other}: nothing to go back to"));
                    assert_eq!(unlike(&again, start, &pc), Vec::<String>::new(), "{}: {one}, then {other}", pc.name);
                    assert_eq!((in_use_of(&again, &pc, &[]), again.get(CUSTOM)), (from.clone(), None), "{one}, then {other}");
                }
            }
        }
    }
}

#[test]
fn what_was_custom_changes_places_with_what_comes_back() {
    let pc = pc(Tier::Rtx40, 16., 1440);
    let first = overlaid(&standing_on("quality", &pc), &fields(json!({ "crowd_density": 50 })));
    assert_eq!((in_use_of(&first, &pc, &[]).changed, first.get(CUSTOM)), (1, None));
    let tried = pick("console", &first, &pc, &[]);
    let second = overlaid(&tried, &fields(json!({ "draw_distance": 200, "title_settings": { "water_simulation_quality": "ultra" } })));
    let again = back(&second, &pc, &[]).unwrap();
    assert_eq!(unlike(&again, &first, &pc), Vec::<String>::new());
    assert_eq!(in_use_of(&again, &pc, &[]), InUse { from: Name::Built("quality"), changed: 1 });
    let swapped = back(&again, &pc, &[]).unwrap();
    assert_eq!(unlike(&swapped, &second, &pc), Vec::<String>::new());
    assert_eq!(in_use_of(&swapped, &pc, &[]), InUse { from: Name::Built("console"), changed: 2 });
}

#[test]
fn a_preset_left_as_it_was_picked_takes_the_place_of_nothing() {
    let pc = pc(Tier::Rtx40, 16., 1440);
    let plain = pick("ps5pro", &standing_on("quality", &pc), &pc, &[]);
    assert_eq!(plain.get(CUSTOM), None);
    assert!(back(&plain, &pc, &[]).is_none());
    let start = overlaid(&plain, &fields(json!({ "crowd_density": 50 })));
    let tried = pick("quality", &start, &pc, &[]);
    let kept = tried.get(CUSTOM).cloned();
    assert!(kept.is_some());
    assert_eq!(pick("console", &pick("balanced", &tried, &pc, &[]), &pc, &[]).get(CUSTOM), kept.as_ref());
}

#[test]
fn a_row_that_only_a_preset_of_the_player_changes_comes_back_too() {
    let pc = pc(Tier::Rtx40, 16., 1440);
    let settings = json!({ "first_person": true, "vram_limit_mb": 6144, "audio": { "volume": 40, "device": "another" }, "display": { "hdr_peak": 1500 } });
    let mine = [Own { name: "Eyes".into(), settings: fields(settings) }];
    let start = fields(json!({ "crowd_density": 50, "fov_on_foot": 100 }));
    let tried = pick("Eyes", &pick("quality", &start, &pc, &mine), &pc, &mine);
    assert_eq!((tried.get("first_person"), tried.get("audio.volume")), (Some(&json!(true)), Some(&json!(40))));
    let tried = overlaid(&tried, &fields(json!({ "fov_on_foot": 110 })));
    let again = back(&tried, &pc, &mine).unwrap();
    assert_eq!(unlike(&again, &start, &pc), ["fov_on_foot"], "a setting that no preset changes stays as the player has it now");
}

#[test]
fn the_screen_the_sound_and_the_memory_limit_of_this_pc_stay_out_of_it() {
    let now = everything_moved();
    let kept = flat(&custom_now(&now, &[])["settings"]);
    let here: Vec<&str> = kept.keys().map(String::as_str).filter(|path| ELSEWHERE.contains(path) || LEFT.contains(path)).collect();
    assert_eq!(here, ["console_request", "display.refresh"], "a built-in preset changes these two");
    assert!(Built::all().flat_map(Built::named).all(|path| kept.contains_key(&path)));
    assert!(kept.iter().all(|(path, value)| !value.is_null() || path == "console_request"));
    let bare = flat(&custom_now(&Fields::new(), &[])["settings"]);
    assert!(bare.keys().eq(kept.keys()));
    let said: Vec<&str> = bare.iter().filter(|(_, value)| !value.is_null()).map(|(path, _)| path.as_str()).collect();
    assert_eq!(said, ["reflex", "upscaler"], "a missing key that does not mean the default");
}

#[test]
fn it_stands_after_the_built_in_presets_as_long_as_it_would_change_something() {
    let pc = pc(Tier::Rtx40, 16., 1440);
    let mine = [Own { name: "Evening".into(), settings: fields(json!({ "upscaler": "fsr" })) }];
    let start = fields(json!({ "upscaler": "fsr", "dlss_mode": "balanced", "frame_generation": "3x", "title_settings": { "resolution": "2560x1440" } }));
    let tried = pick("quality", &start, &pc, &mine);
    let list = listed(&tried, &pc, &mine);
    let at = list.iter().position(|one| matches!(one, Listed::Custom(_))).unwrap();
    assert!(matches!((&list[at - 1], &list[at + 1]), (Listed::Built(_), Listed::Own(_))));
    let shown = shown_of(&list[at], &tried, &pc);
    assert_eq!((shown.name, shown.note), (tr("preset.custom"), tr("preset.custom.note")));
    assert_eq!(shown.line, format!("FSR {}, 1440p, {}", tr("choice.balanced"), choices::word_of("3x")));
    assert_eq!(shown.help, tr("preset.custom.back"));
    let mut same = tried.clone();
    same.extend(flat(&tried[CUSTOM]["settings"]).into_iter().filter(|(_, value)| !value.is_null()));
    for path in flat(&tried[CUSTOM]["settings"]).into_iter().filter(|(_, value)| value.is_null()).map(|(path, _)| path) {
        same.remove(&path);
    }
    assert!(back(&same, &pc, &mine).is_none());
}

#[test]
fn settings_that_are_gone_are_no_change_and_bring_nothing_back() {
    let pc = pc(Tier::Rtx40, 16., 1440);
    let gone = |word: &str| -> Fields {
        graphics_live::RETIRED.iter().filter(|path| path.starts_with("title_settings.")).map(|&path| (path.to_owned(), json!(word))).collect()
    };
    let now = overlaid(&standing_on("quality", &pc), &gone("ultra"));
    assert_eq!(in_use_of(&now, &pc, &[]), InUse { from: Name::Built("quality"), changed: 0 });
    let mut kept = now.clone();
    kept.insert(CUSTOM.into(), json!({ "settings": nested(gone("low").iter()) }));
    assert!(back(&kept, &pc, &[]).is_none(), "a block that only holds settings that are gone");
    let mine = [Own { name: "Evening".into(), settings: overlaid(&gone("low"), &fields(json!({ "crowd_density": 50 }))) }];
    let evening = pick("Evening", &now, &pc, &mine);
    assert_eq!(evening.get("crowd_density"), Some(&json!(50)));
    assert_eq!(in_use_of(&overlaid(&evening, &gone("high")), &pc, &mine), InUse { from: Name::Own("Evening".into()), changed: 0 });
}

#[test]
fn a_damaged_block_offers_nothing() {
    let pc = pc(Tier::Rtx40, 16., 1440);
    let start = standing_on("quality", &pc);
    for block in [json!("quality"), json!(null), json!({}), json!({ "settings": [] }), json!({ "settings": { "language": "fr", "preset": {} } })] {
        let mut now = start.clone();
        now.insert(CUSTOM.into(), block.clone());
        assert!(back(&now, &pc, &[]).is_none(), "{block}");
    }
}

fn back_to_the_old_keys(fields: &mut Map<String, Value>) {
    for mark in [RECORD, CUSTOM] {
        let Some(kept) = fields.get_mut(mark).and_then(Value::as_object_mut) else { continue };
        if let Some(settings) = kept.get_mut("settings").and_then(Value::as_object_mut) {
            back_to_the_old_keys(settings);
        }
        back_to_the_old_keys(kept);
    }
    let Some(title) = fields.get_mut("title_settings").and_then(Value::as_object_mut) else { return };
    let name = |path: &str| path.strip_prefix("title_settings.").unwrap().to_owned();
    for (from, rule) in contract()["moved"].as_object().unwrap() {
        let to = rule["to"].as_str().unwrap();
        let Some(level) = title.remove(&name(to)) else { continue };
        let words = rule["words"].as_object().unwrap();
        if words.is_empty() {
            // No old level maps to this one (the contract drops it when reading an old file).
            title.insert(name(to), level);
            continue;
        }
        let before = words.iter().find(|(_, now)| **now == level);
        let was = before.map(|(word, _)| json!(word)).or_else(|| level.is_null().then_some(Value::Null));
        title.insert(name(from), was.unwrap_or_else(|| panic!("{to} {level}: no level gave that picture before")));
    }
}

#[test]
fn a_file_from_before_a_setting_got_another_key_still_follows_its_preset() {
    for pc in machines().into_iter().chain([top()]) {
        let start = overlaid(&standing_on("quality", &pc), &fields(json!({ "crowd_density": 50 })));
        for one in Built::all().filter(|built| built.offered(&pc)) {
            let now = pick(one.id(), &start, &pc, &[]);
            assert!(now[CUSTOM]["preset"]["settings"].is_object() && now[RECORD]["settings"].is_object());
            let mut file = nested(now.iter());
            back_to_the_old_keys(&mut file);
            moved::into_place(&mut file);
            assert_eq!(editor::flat(&file), now, "{}, {}", pc.name, one.id());
        }
    }
}

#[test]
fn a_file_that_is_no_preset_is_left_out() {
    let folder = std::env::temp_dir().join(format!("coroq-not-presets-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let named = |settings: Value| json!({ "format": FORMAT, "name": "Theirs", "settings": settings });
    let files = [json!([]), json!("text"), json!(5), json!({}), named(json!([])), json!({ "format": "another", "name": "A", "settings": {} })];
    for (i, file) in files.iter().enumerate() {
        std::fs::write(folder.join(format!("{i}.json")), file.to_string()).unwrap();
    }
    std::fs::write(folder.join("good.json"), named(json!({ "upscaler": "dlss" })).to_string()).unwrap();
    let found = read_own(&folder);
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(found, [Own { name: "Theirs".into(), settings: fields(json!({ "upscaler": "dlss" })) }]);
}

#[test]
fn a_preset_leaves_the_box_of_mfg_unlocker_as_it_is_unless_it_names_it() {
    let folder = std::env::temp_dir().join(format!("coroq-presets-and-the-box-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, settings) in [
        ("Silent", json!({ "upscaler": "dlss", "frame_generation": "4x" })),
        ("Null", json!({ "upscaler": "dlss", "frame_generation": "4x", "mfg_unlocker": null })),
        ("Ticked", json!({ "upscaler": "dlss", "frame_generation": "2x", "mfg_unlocker": true })),
        ("Unticked", json!({ "upscaler": "dlss", "frame_generation": "4x", "mfg_unlocker": false })),
    ] {
        let file = json!({ "format": FORMAT, "name": name, "settings": settings });
        std::fs::write(folder.join(format!("{name}.json")), file.to_string()).unwrap();
    }
    let mine = read_own(&folder);
    std::fs::remove_dir_all(&folder).unwrap();
    let pc = pc(Tier::Rtx40, 16., 1440);
    let ticked = |name: &str, generation: &str, given: Option<bool>| {
        let mut file = json!({ "upscaler": "dlss", "frame_generation": generation }).as_object().unwrap().clone();
        if let Some(given) = given {
            file.insert("mfg_unlocker".into(), json!(given));
        }
        moved::into_place(&mut file);
        let mut file = nested(pick(name, &editor::flat(&file), &pc, &mine).iter());
        moved::box_written(&mut file);
        moved::into_place(&mut file);
        file.get("mfg_unlocker") == Some(&json!(true))
    };
    for name in ["Silent", "Null"] {
        for generation in ["off", "2x"] {
            assert!(!ticked(name, generation, None), "{name} over {generation}");
            assert!(!ticked(name, generation, Some(false)), "{name} over {generation}, not ticked");
            assert!(ticked(name, generation, Some(true)), "{name} over {generation}, ticked");
        }
        assert!(!ticked(name, "4x", Some(false)) && ticked(name, "4x", None), "{name} over 4x");
    }
    for given in [None, Some(false), Some(true)] {
        assert!(ticked("Ticked", "2x", given) && !ticked("Unticked", "2x", given), "{given:?}");
    }
    let now = pick("Ticked", &fields(json!({ "upscaler": "dlss" })), &pc, &mine);
    assert_eq!(in_use_of(&now, &pc, &mine).changed, 0);
    assert_eq!(in_use_of(&overlaid(&now, &fields(json!({ "mfg_unlocker": false }))), &pc, &mine).changed, 1);
}
