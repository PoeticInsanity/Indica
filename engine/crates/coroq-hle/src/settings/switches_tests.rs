// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use serde_json::json;

fn alone_to_adopt() -> std::sync::MutexGuard<'static, ()> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn every_switch_has_a_value_per_word_and_a_default_that_sets_nothing() {
    for sw in &SWITCHES {
        assert_eq!(sw.words.len(), sw.values.len(), "{}", sw.key);
        assert!(sw.values[0].is_none(), "{}: the default leaves the variable unset", sw.key);
        assert!(sw.env.starts_with("COROQ_"), "{}", sw.key);
        assert!(sw.values[1..].iter().all(Option::is_some), "{}", sw.key);
    }
    let mut keys: Vec<_> = SWITCHES.iter().map(|s| s.key).collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), COUNT, "one key per switch");
}

#[test]
fn the_full_sun_shadow_switch_is_opt_in_off_by_default() {
    // The water hit-distance row is superseded by Coroq's own raw-reflection settings.
    assert!(of("rr_hit_water").is_none());
    let (key, env) = ("sun_shadow_full", "COROQ_SUN_SHADOW_FULL");
    let at = of(key).unwrap();
    assert_eq!(SWITCHES[at].env, env);
    assert_eq!(SWITCHES[at].words, ["off", "on"]);
    assert_eq!(SWITCHES[at].values, [None, Some("1")]);
    assert_eq!(field(at, 0), Some((key, Value::Null)));
    assert_eq!(field(at, 1), Some((key, json!("on"))));
    let picks = picks_of(json!({ key: "on" }).as_object().unwrap());
    assert_eq!(picks[at], 1, "{key}");
    assert_eq!(picks_of(json!({ key: "off" }).as_object().unwrap())[at], 0, "{key}");
}

#[test]
fn picks_read_words_and_refuse_the_rest() {
    let fields = json!({
        "dlss_nr": "on",
        "render_grid": "OFF",
        "zlib_cache_mb": "512",
        "copy_heap_mib": 8,
        "rt_compact_prebuilt": "maybe",
    });
    let fields = fields.as_object().unwrap();
    let picks = picks_of(fields);
    assert_eq!(picks[of("dlss_nr").unwrap()], 2);
    assert_eq!(picks[of("render_grid").unwrap()], 1);
    assert_eq!(picks[of("zlib_cache_mb").unwrap()], 3);
    assert_eq!(picks[of("copy_heap_mib").unwrap()], 0, "a number is not a word");
    assert_eq!(picks[of("rt_compact_prebuilt").unwrap()], 0);
    let mut refused = Vec::new();
    let mut fields = fields.clone();
    take(&mut fields, |key, _| refused.push(key.to_owned()));
    assert!(fields.is_empty());
    refused.sort();
    assert_eq!(refused, ["copy_heap_mib", "rt_compact_prebuilt"]);
}

#[test]
fn the_default_is_written_as_no_key() {
    let at = of("indirect_guard").unwrap();
    assert_eq!(field(at, 0), Some(("indirect_guard", Value::Null)));
    assert_eq!(field(at, 1), Some(("indirect_guard", json!("on"))));
    assert_eq!(field(at, 2), None);
}

#[test]
fn the_dlss_5_choices_apply_at_once_and_every_word_is_understood() {
    let choices = |fields: Value| {
        let picks = picks_of(fields.as_object().unwrap());
        neural_rendering(&picks, |_| false, |_| None)
    };
    assert_eq!(choices(json!({})), nr::Choices::DEFAULT);
    for (word, mode) in [("off", nr::Mode::Off), ("auto", nr::Mode::Auto), ("on", nr::Mode::On)] {
        assert_eq!(choices(json!({ "dlss_nr": word })).mode, mode, "{word}");
    }
    for sw in SWITCHES.iter().filter(|sw| live(sw.key) && sw.key.starts_with("dlss_nr")) {
        let seen: Vec<nr::Choices> = sw.words.iter().map(|word| choices(json!({ sw.key: word }))).collect();
        assert_eq!(seen[0], nr::Choices::DEFAULT, "{}: the first word is the default", sw.key);
        let named = &seen[usize::from(sw.words[0] == "default")..];
        for (at, taken) in named.iter().enumerate() {
            assert!(!named[..at].contains(taken), "{}: two words for {taken:?}", sw.key);
        }
    }
    assert!(live("dlss_nr") && live("dlss_nr_passes") && !live("dlss_nr_unknown") && !live("render_grid"));
}

#[test]
fn the_lighter_dlss_applies_at_once_and_a_variable_wins_over_the_file() {
    assert!(live(LIGHTER_DLSS));
    let choice = |fields: Value, forced| lighter_dlss(&picks_of(fields.as_object().unwrap()), |_| forced);
    assert_eq!(choice(json!({}), false), Some(int8::Choice::Off));
    for known in int8::Choice::ALL {
        assert_eq!(choice(json!({ "dlss_int8": known.word() }), false), Some(known));
        assert_eq!(choice(json!({ "dlss_int8": known.word() }), true), None);
    }
    assert_eq!(choice(json!({ "dlss_int8": "fp8" }), false), Some(int8::Choice::Off));
}

#[test]
fn a_variable_set_by_hand_reads_as_the_word_it_stands_for() {
    let read = |key: &str, word: &str, variable: &str| {
        let at = of(key).unwrap();
        let picks = picks_of(json!({ key: word }).as_object().unwrap());
        let picks = set_by_hand(picks, |one| one == at, |env| (env == SWITCHES[at].env).then(|| variable.to_owned()));
        SWITCHES[at].words[usize::from(picks[at])]
    };
    for (by_hand, word) in [("auto", "auto"), (" Auto ", "auto"), ("1", "on"), ("on", "on")] {
        assert_eq!(read("middle_image", "off", by_hand), word, "{by_hand}");
    }
    assert_eq!(read("middle_image", "on", "0"), "off");
    assert_eq!(read("middle_image", "on", "later"), "on", "a word no switch has changes nothing");
    assert_eq!((read("dlss_nr", "off", "auto"), read("dlss_nr", "off", "1")), ("auto", "on"));
    assert_eq!(read("dlss_nr_detail", "default", "1"), "100", "the variable holds a value, the file a word");
    assert_eq!([read("tree_distance", "200%", "100"), read("tree_distance", "200%", "300")], ["100%", "300%"]);
    let all = json!({ "render_grid": "off", "file_cache": "off" });
    let picks = picks_of(all.as_object().unwrap());
    assert_eq!(set_by_hand(picks, |_| false, |_| Some("1".to_owned())), picks, "only what was set by hand");
}

#[test]
fn the_unlockers_version_is_held_by_either_variable_and_named_after_the_one_that_holds_it() {
    let at = of(UNLOCKER_VERSION).unwrap();
    let held = |switch: &str, version: &str| {
        let var = |env: &str| match env {
            unlocker::SWITCH => Some(switch.to_owned()),
            unlocker::RELEASE_SWITCH => Some(version.to_owned()),
            _ => None,
        };
        let by = by_hand(&SWITCHES[at], var).map(|(env, _)| env);
        let picks = set_by_hand(Picks::default(), |one| one == at && by.is_some(), var);
        (by, SWITCHES[at].words[usize::from(picks[at])])
    };
    for other in ["", "0", "1", "force"] {
        assert_eq!(held(other, ""), (None, "auto"), "{other}: it names no version");
        assert_eq!(held(other, "1.7.3"), (Some(unlocker::RELEASE_SWITCH), "1.7.3"), "{other}");
    }
    assert_eq!(held("force, 1.8.1", ""), (Some(unlocker::SWITCH), "1.8.1"));
    assert_eq!(held("1.8.1", "1.7.3"), (Some(unlocker::SWITCH), "1.8.1"), "the one that was there first");
    let given = |fields: Value| given_by(&picks_of(fields.as_object().unwrap()), |_| false);
    assert!(given(json!({ "mfg_unlocker_version": "auto" })).is_empty());
    assert_eq!(given(json!({ "mfg_unlocker_version": "1.8.1" })), [(unlocker::RELEASE_SWITCH, "1.8.1")]);
    assert_eq!(given(json!({ "mfg_unlocker_version": "own" })), [(unlocker::RELEASE_SWITCH, "own")]);
}

#[test]
fn the_reflections_for_reconstruction_are_held_by_beers_variable_before_their_own() {
    let at = of(FOR_RECONSTRUCTION).unwrap();
    let held = |hand: &str, own: &str| {
        let var = |env: &str| match env {
            beer::SWITCH => Some(hand.to_owned()),
            beer::SETTING => Some(own.to_owned()),
            _ => None,
        };
        let by = by_hand(&SWITCHES[at], var).map(|(env, _)| env);
        let file = picks_of(json!({ "rr_reflections": "raw" }).as_object().unwrap());
        let picks = set_by_hand(file, |one| one == at && by.is_some(), var);
        (by, SWITCHES[at].words[usize::from(picks[at])])
    };
    assert_eq!([held("", ""), held(" ", "")], [(None, "raw"); 2], "the file's own");
    assert_eq!([held("", "strip"), held("", "sharp")], [(Some(beer::SETTING), "strip"), (Some(beer::SETTING), "sharp")]);
    for own in ["", "strip", "sharp"] {
        assert_eq!(held("1", own), (Some(beer::SWITCH), "sharp"), "{own}");
    }
    assert_eq!([held("0", ""), held("0", "sharp")], [(Some(beer::SWITCH), "title"); 2]);
    assert_eq!(held("0", "strip"), (Some(beer::SETTING), "strip"), "what it does not turn off");
    let given = |word: &str, set: fn(&str) -> bool| {
        given_by(&picks_of(json!({ "rr_reflections": word }).as_object().unwrap()), set)
    };
    assert_eq!(given("sharp", |_| false), [(beer::SETTING, "sharp")]);
    assert!(given("title", |_| false).is_empty());
    for word in ["strip", "raw", "sharp"] {
        assert!(given(word, |env| env == beer::SWITCH).is_empty(), "{word}: the variable decides");
    }
}

#[test]
fn the_grain_filter_is_told_to_the_engine_at_once_and_is_never_a_variable() {
    let picks = |word: &str| picks_of(json!({ "rr_grain_filter": word }).as_object().unwrap());
    for (word, on) in [("off", false), ("on", true), ("later", false)] {
        assert_eq!((grain_filter(&picks(word), |_| false), grain_filter(&picks(word), |_| true)), (Some(on), None), "{word}");
        assert!(given_by(&picks(word), |_| false).is_empty(), "{word}");
    }
    assert!(live(GRAIN_FILTER));
    let _alone = alone_to_adopt();
    for on in [true, false, true] {
        adopt(json!({ "rr_grain_filter": if on { "on" } else { "off" } }).as_object().unwrap());
        assert_eq!(beer::average_chosen(), on, "without a new start");
    }
    adopt(json!({}).as_object().unwrap());
    assert!(!beer::average_chosen());
}

#[test]
fn the_grain_filter_is_held_by_its_variable_as_the_engine_reads_it() {
    let at = of(GRAIN_FILTER).unwrap();
    let held = |hand: &str, file: &str| {
        let var = |env: &str| (env == beer::AVERAGE).then(|| hand.to_owned());
        let by = by_hand(&SWITCHES[at], var).map(|(env, _)| env);
        let picks = picks_of(json!({ "rr_grain_filter": file }).as_object().unwrap());
        (by, SWITCHES[at].words[usize::from(set_by_hand(picks, |one| one == at && by.is_some(), var)[at])])
    };
    for file in ["off", "on"] {
        assert_eq!([held("", file), held(" ", file)], [(None, file); 2]);
        for hand in ["1", "on", "True", "0", "off", "yes", "a word it does not know"] {
            let word = if beer::by_hand(Some(hand)).unwrap() { "on" } else { "off" };
            assert_eq!(held(hand, file), (Some(beer::AVERAGE), word), "{hand}");
        }
    }
}

#[test]
fn the_steadier_bounced_light_is_off_until_asked_and_waits_for_the_next_start() {
    let given = |fields: Value, by_hand: bool| given_by(&picks_of(fields.as_object().unwrap()), |_| by_hand);
    assert!(given(json!({}), false).is_empty());
    assert!(given(json!({ "gi_hold": "off" }), false).is_empty());
    assert_eq!(given(json!({ "gi_hold": "on" }), false), [("COROQ_GI_HOLD", "1")]);
    assert!(given(json!({ "gi_hold": "on" }), true).is_empty(), "a variable set by hand wins");
    assert!(!live("gi_hold"));
}

#[test]
fn a_variable_set_at_the_start_wins_over_the_file() {
    let fields = json!({ "dlss_nr": "on", "dlss_nr_scale": "50" });
    let picks = picks_of(fields.as_object().unwrap());
    let var = |env: &str| match env {
        "COROQ_DLSS_NR_SCALE" => Some("75".to_owned()),
        "COROQ_DLSS_NR_NETWORK" => Some("b".to_owned()),
        "COROQ_DLSS_NR_STRENGTH" => Some("20".to_owned()),
        _ => None,
    };
    let chosen = neural_rendering(&picks, |at| Some(at) == of("dlss_nr_scale"), var);
    assert_eq!((chosen.mode, chosen.scale, chosen.strength), (nr::Mode::On, 0.75, 1.0));
    assert_eq!(chosen.tuning.preset, 2, "a variable no key has is read as it is");
}

#[test]
fn the_extra_image_is_told_to_the_engine_and_only_its_absence_is_a_variable() {
    let given = |word: &str, by_hand: &str| given_by(&picks_of(json!({ "middle_image": word }).as_object().unwrap()), |env| env == by_hand);
    assert_eq!(["auto", "on", "off"].map(|word| given(word, "")), [vec![], vec![], vec![("COROQ_MIDDLE_IMAGE", "0")]]);
    assert!(given("off", "COROQ_MIDDLE_IMAGE").is_empty(), "set by hand, it goes first");
}

#[test]
fn the_extra_image_follows_the_settings_unless_a_variable_holds_it() {
    let on = |word: &str, forced: bool| extra_image(&picks_of(json!({ "middle_image": word }).as_object().unwrap()), |_| forced);
    assert_eq!(["auto", "on", "off"].map(|word| on(word, false)), [Some(Player::Auto), Some(Player::Always), Some(Player::Never)]);
    assert_eq!(["auto", "on", "off"].map(|word| on(word, true)), [None; 3]);
    assert!(live("middle_image"));
}

#[test]
fn the_steps_left_to_the_game_are_told_to_the_engine_at_once_and_are_never_a_variable() {
    let picks = |fields: Value| picks_of(fields.as_object().unwrap());
    let left = |fields: Value, forced: bool| extra_image_steps(&picks(fields), |_| forced);
    let sw = &SWITCHES[of("middle_image_steps").unwrap()];
    assert_eq!(sw.words, middle_image::STEPS_LEFT.map(|steps| steps.to_string()));
    for steps in middle_image::STEPS_LEFT {
        let fields = json!({ "middle_image_steps": steps.to_string() });
        assert_eq!((left(fields.clone(), false), left(fields.clone(), true)), (Some(steps), None));
        assert!(given_by(&picks(fields), |_| false).is_empty(), "{steps}");
    }
    assert_eq!([json!({}), json!({ "middle_image_steps": "25" })].map(|fields| left(fields, false)), [Some(24); 2]);
    assert!(live("middle_image_steps"));
    let _alone = alone_to_adopt();
    adopt(json!({ "middle_image_steps": "35" }).as_object().unwrap());
    assert_eq!(middle_image::least_steps(), 35, "without a new start");
    adopt(json!({}).as_object().unwrap());
    assert_eq!(middle_image::least_steps(), 24);
}

#[test]
fn extra_frames_turned_off_are_not_those_nobody_chose() {
    let at = of("middle_image").unwrap();
    let written = |word: &str| field(at, SWITCHES[at].words.iter().position(|one| *one == word).unwrap()).unwrap().1;
    let given = |fields: Value| given_by(&picks_of(fields.as_object().unwrap()), |_| false);
    assert_eq!([written("off"), written("on"), written("auto")], [json!("off"), json!("on"), Value::Null]);
    assert_eq!(given(json!({ "middle_image": written("off") })), [("COROQ_MIDDLE_IMAGE", "0")]);
    for unchosen in [json!({}), json!({ "middle_image": "auto" }), json!({ "middle_image": "later" })] {
        assert!(given(unchosen.clone()).is_empty(), "{unchosen}: the maker's choice");
    }
}
