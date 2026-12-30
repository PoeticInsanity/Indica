// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_game::settings::{PLAYER_OPTIONS, Target};
use serde_json::{Map, Value};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

const MODES: [&str; 5] = ["quality", "dlaa", "balanced", "performance", "ultra performance"];

static MODE: AtomicUsize = AtomicUsize::new(0);
static GIVEN: AtomicBool = AtomicBool::new(false);
static BY_CARD: LazyLock<bool> = LazyLock::new(|| std::env::var("COROQ_MODE_ADVISED").map_or(true, |v| v.trim() != "0"));
static FULL_TEXTURES: AtomicBool = AtomicBool::new(false);
static TEXTURES_TOO: LazyLock<Option<bool>> =
    LazyLock::new(|| textures_too(std::env::var("COROQ_TEXTURES_ADVISED").ok().as_deref()));

fn textures_too(value: Option<&str>) -> Option<bool> {
    match value.map(str::trim) {
        Some("1" | "10") => Some(false),
        Some("16") => Some(true),
        _ => None,
    }
}

fn found(recommended: Option<&Map<String, Value>>, by_card: bool) -> Option<usize> {
    recommended
        .filter(|_| by_card)
        .and_then(|block| block.get("dlss_mode")?.as_str())
        .and_then(|word| MODES.iter().position(|mode| mode.eq_ignore_ascii_case(&word.trim().replace('_', " "))))
}

fn at(recommended: Option<&Map<String, Value>>, by_card: bool) -> usize {
    found(recommended, by_card).unwrap_or(0)
}

pub(super) fn in_file(recommended: Option<&Map<String, Value>>) -> String {
    MODES[at(recommended, *BY_CARD)].replace(' ', "_")
}

pub(super) fn take(fields: &Map<String, Value>) -> bool {
    let given = found(fields.get("recommended").and_then(Value::as_object), *BY_CARD);
    GIVEN.store(given.is_some(), Relaxed);
    let now = given.unwrap_or(0);
    FULL_TEXTURES.store(TEXTURES_TOO.is_some() && full_textures_in(fields), Relaxed);
    MODE.swap(now, Relaxed) != now
}

fn full_textures_in(fields: &Map<String, Value>) -> bool {
    let full = |block: &Map<String, Value>| {
        block
            .get("texture_detail")
            .is_some_and(|v| v.as_u64() == Some(0) || matches!(v.as_str().map(str::trim), Some("0" | "full")))
    };
    full(fields) && fields.get("recommended").and_then(Value::as_object).is_some_and(full)
}

pub(super) fn full_textures() -> Option<bool> {
    TEXTURES_TOO.filter(|_| FULL_TEXTURES.load(Relaxed))
}

pub(super) fn mode_given() -> bool {
    GIVEN.load(Relaxed)
}

pub(super) fn left_alone(target: Target) -> Option<&'static str> {
    if target == Target::UpscalerScale { Some(MODES[MODE.load(Relaxed)]) } else { target.describe_engine_default() }
}

pub(super) fn scale() -> f64 {
    let mode = MODES[MODE.load(Relaxed)];
    let modes = PLAYER_OPTIONS.iter().find(|option| option.target == Target::UpscalerScale);
    modes
        .and_then(|option| option.choices.iter().find(|choice| choice.text == mode))
        .map_or(coroq_gpu::presentation::upscale::dlss::DEFAULT_SCALE, |choice| choice.value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_mode_left_alone_is_the_one_advised_for_the_card() {
        let of = |block: Value, by_card: bool| MODES[at(block.as_object(), by_card)];
        for (word, mode) in [
            ("dlaa", "dlaa"),
            ("quality", "quality"),
            (" Balanced ", "balanced"),
            ("performance", "performance"),
            ("ultra_performance", "ultra performance"),
            ("custom", "quality"),
            ("best", "quality"),
        ] {
            assert_eq!(of(json!({ "dlss_mode": word }), true), mode, "{word}");
            assert_eq!(of(json!({ "dlss_mode": word }), false), "quality", "{word}");
        }
        for nothing in [json!({}), json!({ "dlss_mode": null }), json!({ "dlss_mode": 2 }), json!("dlaa")] {
            assert_eq!(of(nothing, true), "quality");
        }
    }

    #[test]
    fn advised_textures_stay_full_unless_a_size_of_card_is_given() {
        for value in [None, Some(""), Some("0"), Some("on"), Some("12")] {
            assert_eq!(textures_too(value), None, "{value:?}");
        }
        assert_eq!([Some("1"), Some(" 10 ")].map(textures_too), [Some(false); 2]);
        assert_eq!(textures_too(Some("16")), Some(true));
    }

    #[test]
    fn full_textures_the_launcher_advised_are_not_the_players_choice() {
        let advised = |file: Value| full_textures_in(file.as_object().unwrap());
        let both = |mine: &Value, theirs: &Value| {
            advised(json!({ "texture_detail": mine, "recommended": { "texture_detail": theirs } }))
        };
        for full in [json!(0), json!("full"), json!("0")] {
            assert!(both(&full, &json!(0)), "{full}");
        }
        for (mine, theirs) in [(json!(0), json!(1)), (json!(1), json!(0)), (json!(null), json!(0)), (json!(0), json!(null))] {
            assert!(!both(&mine, &theirs), "{mine} against {theirs}");
        }
        for alone in [
            json!({}),
            json!({ "texture_detail": 0 }),
            json!({ "recommended": { "texture_detail": 0 } }),
            json!({ "texture_detail": 0, "recommended": 0 }),
        ] {
            assert!(!advised(alone.clone()), "{alone}");
        }
    }
}
