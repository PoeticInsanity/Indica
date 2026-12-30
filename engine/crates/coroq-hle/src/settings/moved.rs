// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use serde_json::{Map, Value, json};

use super::file::File;
use super::graphics::text_of;

const TITLE: &str = "title_settings.";
const ANY: &str = "*";
const KEPT_BY: [&str; 2] = ["preset", "custom"];
const UNLOCKER: &str = "mfg_unlocker";

type Table = Map<String, Value>;

fn table() -> &'static Table {
    super::menu::contract()["moved"].as_object().expect("the contract's settings that got another key")
}

fn level<'a>(rule: &'a Value, was: &str) -> Option<&'a str> {
    let words = rule["words"].as_object()?;
    let known = words.iter().find(|(word, _)| word.eq_ignore_ascii_case(was)).map(|(_, level)| level);
    known.or_else(|| words.get(ANY))?.as_str()
}

fn value(rule: &Value, was: Value) -> Option<Value> {
    let word = text_of(&was);
    if was.is_null() || word.as_deref().is_some_and(|word| word.eq_ignore_ascii_case("default")) {
        return Some(was);
    }
    level(rule, &word?).map(|level| json!(level))
}

fn into_place_by(table: &Table, fields: &mut Map<String, Value>) {
    for mark in KEPT_BY {
        let Some(Value::Object(kept)) = fields.get_mut(mark) else { continue };
        if let Some(Value::Object(settings)) = kept.get_mut("settings") {
            into_place_by(table, settings);
        }
        into_place_by(table, kept);
    }
    let Some(Value::Object(title)) = fields.get_mut(TITLE.trim_end_matches('.')) else { return };
    for (from, rule) in table {
        let to = rule["to"].as_str().and_then(|to| to.strip_prefix(TITLE));
        let (Some(from), Some(to)) = (from.strip_prefix(TITLE), to) else { continue };
        let Some(was) = title.remove(from) else { continue };
        if !title.contains_key(to)
            && let Some(value) = value(rule, was)
        {
            title.insert(to.to_owned(), value);
        }
    }
}

fn three_to_six(fields: &Table) -> bool {
    let Some(word) = fields.get("frame_generation").and_then(Value::as_str) else { return false };
    match word.trim().to_ascii_lowercase().as_str() {
        "3x" | "4x" | "5x" | "6x" => true,
        "on" => fields.get("frame_generation_multiplier").and_then(Value::as_u64).is_some_and(|times| (3..=6).contains(&times)),
        _ => false,
    }
}

fn box_left(fields: &mut Table, ticked: bool) {
    if three_to_six(fields) && !fields.get(UNLOCKER).is_some_and(Value::is_boolean) {
        fields.insert(UNLOCKER.into(), json!(ticked));
    }
}

pub(super) fn into_place(fields: &mut Map<String, Value>) {
    into_place_by(table(), fields);
    box_left(fields, true);
}

pub(super) fn preset_into_place(fields: &mut Map<String, Value>) {
    into_place_by(table(), fields);
    if fields.get(UNLOCKER).is_some_and(Value::is_null) {
        fields.remove(UNLOCKER);
    }
}

pub(super) fn box_written(fields: &mut Map<String, Value>) {
    box_left(fields, false);
}

fn line_by<'a>(table: &'a Table, there: impl Fn(&str) -> bool, key: &'a str, was: &'a str) -> Option<(&'a str, &'a str)> {
    let Some((_, rule)) = table.iter().find(|(from, _)| from.strip_prefix(TITLE) == Some(key)) else { return Some((key, was)) };
    let to = rule["to"].as_str()?.strip_prefix(TITLE)?;
    let now = if was.eq_ignore_ascii_case("default") { was } else { level(rule, was)? };
    (!there(to)).then_some((to, now))
}

pub(super) fn line<'a>(file: &File, key: &'a str, was: &'a str) -> Option<(&'a str, &'a str)> {
    line_by(table(), |key| file.entries().any(|entry| entry.key == key), key, was)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Table {
        let table = json!({
            "title_settings.fog": { "to": "title_settings.mist", "words": { "low": "medium", "*": "high" } },
            "title_settings.sea": { "to": "title_settings.water", "words": { "on": "on" } }
        });
        table.as_object().unwrap().clone()
    }

    fn placed(fields: Value) -> Value {
        let mut fields = fields.as_object().unwrap().clone();
        into_place_by(&sample(), &mut fields);
        let once = Value::Object(fields.clone());
        into_place_by(&sample(), &mut fields);
        assert_eq!(Value::Object(fields), once, "read again, it is the same");
        once
    }

    #[test]
    fn a_level_goes_to_the_new_key_as_the_level_that_gives_the_same_picture() {
        for (was, now) in [(json!("low"), json!("medium")), (json!(" LOW "), json!("medium")), (json!("ultra"), json!("high")), (json!(3), json!("high"))] {
            assert_eq!(placed(json!({ "title_settings": { "fog": was, "taa": "1" } })), json!({ "title_settings": { "mist": now, "taa": "1" } }));
        }
        for left_to_the_game in [json!("default"), Value::Null] {
            assert_eq!(placed(json!({ "title_settings": { "fog": left_to_the_game } })), json!({ "title_settings": { "mist": left_to_the_game } }));
        }
    }

    #[test]
    fn a_level_that_is_not_one_of_the_old_ones_is_left_out() {
        assert_eq!(placed(json!({ "title_settings": { "sea": "off" } })), json!({ "title_settings": {} }));
        assert_eq!(placed(json!({ "title_settings": { "fog": { "a": 1 }, "sea": true } })), json!({ "title_settings": {} }));
    }

    #[test]
    fn a_level_already_chosen_under_the_new_key_stays() {
        let both = json!({ "title_settings": { "fog": "low", "mist": "ultra" } });
        assert_eq!(placed(both), json!({ "title_settings": { "mist": "ultra" } }));
    }

    #[test]
    fn what_a_preset_wrote_and_the_settings_kept_under_it_go_along() {
        let file = |sea: Value, fog: Value| {
            json!({
                "title_settings": sea,
                "preset": { "id": "console", "settings": { "title_settings": sea } },
                "custom": { "settings": { "title_settings": fog }, "preset": { "name": "Mine", "settings": { "title_settings": fog } } }
            })
        };
        let read = placed(file(json!({ "sea": "on" }), json!({ "fog": "low" })));
        assert_eq!(read, file(json!({ "water": "on" }), json!({ "mist": "medium" })));
        for other in [json!({}), json!({ "title_settings": "none", "custom": 4, "preset": [] }), json!({ "sea": "on", "preset": { "settings": 1 } })] {
            assert_eq!(placed(other.clone()), other);
        }
    }

    #[test]
    fn a_file_without_the_box_keeps_it_ticked_only_where_it_holds_3x_or_more() {
        let read = |fields: Value| {
            let mut fields = fields.as_object().unwrap().clone();
            into_place(&mut fields);
            fields.get(UNLOCKER).cloned()
        };
        assert_eq!(read(json!({})), None);
        for word in ["off", "2x", "8x", "dynamic", "on", "4", "x"] {
            assert_eq!(read(json!({ "frame_generation": word, "frame_generation_multiplier": 2 })), None, "{word}");
        }
        for word in ["3x", "4x", "5x", "6x", " 4X "] {
            assert_eq!(read(json!({ "frame_generation": word })), Some(json!(true)), "{word}");
            assert_eq!(read(json!({ "frame_generation": word, "mfg_unlocker": null })), Some(json!(true)), "{word}");
            assert_eq!(read(json!({ "frame_generation": word, "mfg_unlocker": false })), Some(json!(false)), "{word}");
            assert_eq!(read(json!({ "frame_generation": word, "mfg_unlocker": true })), Some(json!(true)), "{word}");
        }
        assert_eq!(read(json!({ "frame_generation": "on", "frame_generation_multiplier": 3 })), Some(json!(true)));
        for word in ["2x", "off"] {
            for ticked in [true, false] {
                assert_eq!(read(json!({ "frame_generation": word, "mfg_unlocker": ticked })), Some(json!(ticked)), "{word}");
            }
        }
    }

    #[test]
    fn a_file_that_goes_down_to_2x_keeps_the_box_and_one_that_goes_up_does_not_tick_it() {
        let mut from_before = json!({ "frame_generation": "4x" }).as_object().unwrap().clone();
        into_place(&mut from_before);
        from_before.insert("frame_generation".into(), json!("2x"));
        box_written(&mut from_before);
        into_place(&mut from_before);
        assert_eq!(from_before.get(UNLOCKER), Some(&json!(true)));
        let mut untouched = json!({ "frame_generation": "2x" }).as_object().unwrap().clone();
        into_place(&mut untouched);
        box_written(&mut untouched);
        assert_eq!(untouched.get(UNLOCKER), None);
        untouched.insert("frame_generation".into(), json!("4x"));
        box_written(&mut untouched);
        into_place(&mut untouched);
        assert_eq!(untouched.get(UNLOCKER), Some(&json!(false)));
    }

    #[test]
    fn a_line_of_settings_ini_goes_along() {
        let table = sample();
        let line = |key, was| line_by(&table, |_| false, key, was);
        assert_eq!(line("fog", "Low"), Some(("mist", "medium")));
        assert_eq!(line("fog", "default"), Some(("mist", "default")));
        assert_eq!(line("sea", "off"), None, "not one of the old levels");
        assert_eq!(line("mist", "low"), Some(("mist", "low")));
        let beside_the_new_key = |key, was| line_by(&table, |key| key == "mist", key, was);
        assert_eq!(beside_the_new_key("fog", "default"), None);
        assert_eq!(beside_the_new_key("mist", "low"), Some(("mist", "low")));
        assert_eq!(beside_the_new_key("sea", "on"), Some(("water", "on")));
    }
}
