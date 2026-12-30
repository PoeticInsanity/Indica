// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use coroq_gpu::overlay::menu::{Passage, Timing};
use coroq_gpu::presentation::framegen::offer::Tier;
use coroq_gpu::presentation::middle_image;
use serde_json::{Map, Value, json};

use super::super::switches::{self, SWITCHES};
use super::placement::table;
use super::sync_tests::{Bench, all_rows, alone, home, json_text};
use super::*;
use crate::modules::input::gameinput::truekeys::{self, Phase};

fn file(given: &Value) -> String {
    let mut fields = json!({ "format": "coroq-graphics", "version": 1, "upscaler": "dlss" });
    let fields = fields.as_object_mut().unwrap();
    fields.extend(given.as_object().unwrap().clone());
    json_text(fields)
}

fn written(key: &str) -> Option<Value> {
    let fields: Map<String, Value> = serde_json::from_str(&fs::read_to_string(editor::path()).unwrap()).unwrap();
    fields.get(key).cloned()
}

fn restart_offered(s: &State) -> bool {
    let word = tr("menu.changes.restart");
    changes::bar(s, String::new()).is_some_and(|bar| bar.buttons.iter().any(|button| button.word == word))
}

fn named(s: &State, item: Item) -> bool {
    let label = model::label(s, item);
    changes::help(s).passages.iter().any(|passage| matches!(passage, Passage::Pair { name, .. } if *name == label))
}

fn turned(bench: &mut Bench, item: Item, k: usize) {
    let done = pick::choose(&mut bench.s, item, k) && pick::commit(&mut bench.s, "the test");
    assert!(done, "{item:?}, {k}: {:?}", bench.s.menu.note);
}

fn child(name: &str) {
    let _ = fs::remove_dir_all(alone(&format!("restart_tests::{name}"), &[]));
}

#[test]
#[ignore = "alone in its process"]
fn asked_while_the_game_runs() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    for (card, key, at_a_start) in
        [(Tier::Rtx40, "dlss_nr", true), (Tier::Rtx30, "dlss_int8", true), (Tier::Rtx20, "dlss_int8", true), (Tier::Rtx50, "dlss_nr", false)]
    {
        model::card::shown_as(Some(card));
        bench.start(&file(&json!({})), "");
        let at = switches::of(key).unwrap();
        let row = Item::Switch(at as u8);
        let state = |bench: &Bench| {
            let s = &bench.s;
            (model::choices(s, row).unwrap().now, model::timing(s, row), model::waits(s, row), restart_offered(s))
        };
        let when = if at_a_start { Timing::Launch } else { Timing::Live };
        let off = (Some(0), when, Timing::None, false);
        let asked = |k: usize| (Some(k), when, if at_a_start { Timing::Launch } else { Timing::None }, at_a_start);
        assert_eq!(state(&bench), off, "{card:?}, {key}: off, as the game started");
        let last = SWITCHES[at].words.len() - 1;
        for k in 1..=last {
            turned(&mut bench, row, k);
            assert_eq!(state(&bench), asked(k), "{card:?}, {key}: {k} picked in the game");
        }
        turned(&mut bench, row, 0);
        assert_eq!(state(&bench), off, "{card:?}, {key}: off again");
        bench.given(&file(&json!({ key: SWITCHES[at].words[last] })), "");
        assert_eq!(state(&bench), asked(last), "{card:?}, {key}: {last} picked in the launcher");
        if at_a_start {
            changes::run(&mut bench.s, changes::Act::Discard);
            assert_eq!((state(&bench), written(key)), (off, None), "{card:?}, {key}: given up from the bar");
        }
    }
}

#[test]
fn what_a_card_takes_only_at_a_start_offers_the_restart() {
    child("asked_while_the_game_runs");
}

const STARTED: &str = "COROQ_TEST_EXTRA_IMAGE_STARTED";

#[test]
#[ignore = "alone in its process"]
fn the_extra_image_picked_while_the_game_runs() {
    if home().is_none() {
        return;
    }
    let started = std::env::var(STARTED).unwrap();
    let (first, ready) = started.split_once(',').unwrap();
    let ready = ready == "ready";
    let mut bench = Bench::new();
    model::card::shown_as(Some(Tier::Rtx50));
    model::card::EXTRA_IMAGE_WAITS.set(Some(!ready));
    let given = |word: &str| file(&if word == "auto" { json!({}) } else { json!({ "middle_image": word }) });
    bench.start(&given(first), "");
    let (row, words) = (Item::Switch(switches::of("middle_image").unwrap() as u8), ["off", "on", "auto"]);
    let when = if ready { Timing::Live } else { Timing::Launch };
    let check = |bench: &Bench, word: &str, how: &str| {
        let s = &bench.s;
        let waits = !ready && word != first && word != "off";
        let now = model::choices(s, row).unwrap().now.map(|k| words[k]);
        assert_eq!((now, model::timing(s, row)), (Some(word), when), "{started}, {word} {how}");
        assert_eq!((model::waits(s, row), restart_offered(s)), (if waits { Timing::Launch } else { Timing::None }, waits), "{started}, {word} {how}");
    };
    check(&bench, first, "as the game started");
    for word in ["off", "on", "auto", "off", "auto", "on", "off"] {
        if model::choices(&bench.s, row).unwrap().now.map(|k| words[k]) == Some(word) {
            continue;
        }
        turned(&mut bench, row, words.iter().position(|one| *one == word).unwrap());
        check(&bench, word, "picked in the game");
        assert_eq!(middle_image::turned_off(), word == "off", "{started}, {word}: what the engine does at once");
        assert_eq!(written("middle_image"), (word != "auto").then(|| json!(word)));
    }
    for word in ["on", "off", "auto"] {
        bench.given(&given(word), "");
        check(&bench, word, "picked in the launcher");
        assert_eq!(middle_image::turned_off(), word == "off", "{started}, {word}: written by the launcher");
    }
}

#[test]
fn the_extra_image_is_turned_off_at_once_and_on_where_the_game_started_with_what_it_needs() {
    for started in ["auto,ready", "on,ready", "auto,kept out", "off,kept out"] {
        let _ = fs::remove_dir_all(alone("restart_tests::the_extra_image_picked_while_the_game_runs", &[(STARTED, started)]));
    }
}

const BY_THE_CHOICE: [&str; 2] = ["frame_generator", "upscaler_sharpening"];
const NEEDS_A_CARD: &str = "vram_limit_mb";

struct Scene {
    card: Tier,
    another_presents: bool,
    own_wait: bool,
    given: Value,
}

fn scenes() -> Vec<Scene> {
    let of = |card: Tier, given: Value| Scene { card, another_presents: false, own_wait: false, given };
    let two = json!({ "frame_generation": "2x", "frame_generation_multiplier": 2, "frame_generator": "xess" });
    vec![
        of(Tier::Rtx50, json!({})),
        of(Tier::Rtx40, json!({})),
        of(Tier::Rtx30, json!({})),
        of(Tier::Rtx20, json!({})),
        of(Tier::OtherNvidia, json!({ "upscaler": "fsr" })),
        of(Tier::Amd, json!({ "upscaler": "fsr" })),
        of(Tier::Intel, json!({ "upscaler": "xess" })),
        of(Tier::Rtx40, json!({ "dlss_nr": "on" })),
        of(Tier::Rtx50, json!({ "dlss_rr": true })),
        of(Tier::Rtx50, json!({ "dlss_rr": true, "rr_reflections": "sharp" })),
        of(Tier::Rtx50, json!({ "ray_tracing_mode": "off" })),
        of(Tier::Rtx50, json!({ "display": { "hdr": "on" } })),
        of(Tier::Rtx50, json!({ "display": { "shape": "21:9" } })),
        of(Tier::Rtx50, json!({ "frame_generation": "2x", "frame_generation_multiplier": 2 })),
        of(Tier::Rtx50, two),
        Scene { another_presents: true, ..of(Tier::Rtx50, json!({})) },
        Scene { another_presents: true, ..of(Tier::Rtx50, json!({ "frame_warp": true })) },
        Scene { own_wait: true, ..of(Tier::Amd, json!({ "upscaler": "fsr" })) },
        Scene { own_wait: true, ..of(Tier::Intel, json!({ "upscaler": "xess" })) },
    ]
}

#[test]
#[ignore = "alone in its process"]
fn one_row_after_the_other() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    truekeys::found_as(Some(Phase::Running));
    let mut kept: BTreeMap<String, String> = BTreeMap::new();
    let mut tried: BTreeSet<(&str, String)> = BTreeSet::new();
    let mut at_once: BTreeSet<String> = BTreeSet::new();
    let mut wrong = Vec::new();
    for Scene { card, another_presents, own_wait, given } in scenes() {
        model::card::shown_as(Some(card));
        model::card::own_wait_as(Some(own_wait));
        model::card::ANOTHER_PRESENTS.set(another_presents);
        bench.start(&file(&json!({})), "");
        let given = file(&given);
        bench.given(&given, "");
        let already = restart_offered(&bench.s);
        for (id, item) in all_rows(&bench.s) {
            let by_the_choice = BY_THE_CHOICE.contains(&id.as_str());
            let says = by_the_choice || model::timing(&bench.s, item) == Timing::Launch;
            if matches!(item, Item::Together(_)) || !says {
                continue;
            }
            let shown = model::visible(&bench.s, item);
            let why = model::reason(&bench.s, item);
            let choices = model::choices(&bench.s, item);
            let now = choices.as_ref().and_then(|choices| choices.now);
            let names = choices.map(|choices| choices.names).unwrap_or_default();
            let free = |&k: &usize| now != Some(k) && model::choice_reason(&bench.s, item, k).is_none();
            let others: Vec<usize> = (0..names.len()).filter(free).collect();
            if !shown || why.is_some() || others.is_empty() || model::waits(&bench.s, item) != Timing::None {
                kept.insert(id, format!("{}: shown {shown}, {why:?}, {} other choices", card.word(), others.len()));
                continue;
            }
            if !tried.insert((card.word(), id.clone())) && !by_the_choice {
                continue;
            }
            for k in others {
                turned(&mut bench, item, k);
                let name = format!("{}: {id} = {}", card.word(), names[k]);
                let next = model::timing(&bench.s, item) == Timing::Launch;
                if [restart_offered(&bench.s), named(&bench.s, item)] != [next || already, next] {
                    wrong.push(format!("{name}: said for the next launch: {next}, not so in the bar"));
                }
                if !next {
                    at_once.insert(id.clone());
                }
                changes::run(&mut bench.s, changes::Act::Discard);
                if changes::shown(&bench.s) {
                    wrong.push(format!("{name}: not given up from the bar"));
                }
                bench.given(&given, "");
            }
        }
    }
    let never: Vec<_> = kept.iter().filter(|(id, _)| tried.iter().all(|(_, other)| other != *id)).collect();
    println!("{} rows tried", tried.iter().map(|(_, id)| id).collect::<BTreeSet<_>>().len());
    println!("never: {never:#?}");
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(at_once.iter().eq(&BY_THE_CHOICE), "{at_once:#?}");
    assert!(never.iter().all(|(id, _)| *id == NEEDS_A_CARD || table().absent.contains_key(id.as_str())), "{never:#?}");
}

#[test]
fn every_row_that_says_the_next_launch_offers_the_restart() {
    child("one_row_after_the_other");
}
