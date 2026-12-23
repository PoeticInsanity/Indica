// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_game::settings::{PLAYER_OPTIONS, Target};
use serde_json::{Map, Value};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

const MODES: [&str; 5] = ["quality", "dlaa", "balanced", "performance", "ultra performance"];

static MODE: AtomicUsize = AtomicUsize::new(0);
static BY_CARD: LazyLock<bool> = LazyLock::new(|| std::env::var("COROQ_MODE_ADVISED").map_or(true, |v| v.trim() != "0"));

fn at(recommended: Option<&Map<String, Value>>, by_card: bool) -> usize {
    recommended
        .filter(|_| by_card)
        .and_then(|block| block.get("dlss_mode")?.as_str())
        .and_then(|word| MODES.iter().position(|mode| mode.eq_ignore_ascii_case(&word.trim().replace('_', " "))))
        .unwrap_or(0)
}

pub(super) fn in_file(recommended: Option<&Map<String, Value>>) -> String {
    MODES[at(recommended, *BY_CARD)].replace(' ', "_")
}

pub(super) fn take(fields: &Map<String, Value>) -> bool {
    let now = at(fields.get("recommended").and_then(Value::as_object), *BY_CARD);
    MODE.swap(now, Relaxed) != now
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
}
