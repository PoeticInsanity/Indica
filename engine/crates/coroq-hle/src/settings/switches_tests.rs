// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use serde_json::json;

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
    for sw in SWITCHES.iter().filter(|sw| live(sw.key)) {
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
