// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::lang::Lang;
use super::locale;
use coroq_game::settings::{PLAYER_OPTIONS, PlayerOption};
use serde_json::{Map, Value};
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

fn offers(key: &str, word: &str) -> bool {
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
