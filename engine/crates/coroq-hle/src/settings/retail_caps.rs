// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::trees;

const LOW: f64 = 0.0;
pub(super) const ASYNC_COMPUTE: &str = "async_compute_enabled";

static ASYNC_COMPUTE_HELD: AtomicBool = AtomicBool::new(false);

pub fn hold_async_compute_off() {
    if !ASYNC_COMPUTE_HELD.swap(true, Ordering::AcqRel) {
        tracing::info!("settings: asynchronous compute reads off: the title's queue for it is not used in this run");
    }
}

fn async_compute_held() -> bool {
    ASYNC_COMPUTE_HELD.load(Ordering::Acquire)
}

#[derive(Clone, Copy)]
struct Caps {
    sun_free: bool,
    local_free: bool,
    trees_free: bool,
    thin_free: bool,
    tessellation_free: bool,
}

fn lifted(var: &str) -> bool {
    std::env::var(var).is_ok_and(|v| v.trim() == "1")
}

fn caps() -> Caps {
    static CAPS: OnceLock<Caps> = OnceLock::new();
    let mut caps = *CAPS.get_or_init(|| {
        let caps = Caps {
            sun_free: lifted("COROQ_RT_SUN_ABOVE_LOW"),
            local_free: lifted("COROQ_RT_LOCAL_SHADOWS_ABOVE_RETAIL"),
            trees_free: lifted(trees::ABOVE_SWITCH),
            thin_free: lifted("COROQ_THIN_LIGHT_ABOVE_RETAIL"),
            tessellation_free: lifted("COROQ_ALLOW_TREE_TESSELLATION"),
        };
        tracing::info!(
            sun = !caps.sun_free,
            local_shadows = !caps.local_free,
            trees = !caps.trees_free && !trees::detailed(),
            thin_light = !caps.thin_free,
            tree_tessellation = !caps.tessellation_free,
            "settings: ray-traced sun shadows held at Low, ray-traced local shadows, trees and thin-surface light at \
             the title's own value, tree tessellation off (COROQ_RT_SUN_ABOVE_LOW, \
             COROQ_RT_LOCAL_SHADOWS_ABOVE_RETAIL, COROQ_TREES_ABOVE_RETAIL, COROQ_THIN_LIGHT_ABOVE_RETAIL, \
             COROQ_ALLOW_TREE_TESSELLATION set to 1 lift each)"
        );
        caps
    });
    caps.trees_free |= trees::detailed();
    caps
}

pub(super) fn cap(key: &str, written: Option<f64>, title: Option<f64>) -> Option<f64> {
    cap_with(&caps(), key, written, title)
}

pub(super) fn in_effect(key: &str, written: Option<f64>, title: Option<f64>) -> Option<f64> {
    in_effect_with(&caps(), async_compute_held(), key, written, title)
}

pub(super) fn key_lifted(key: &str) -> bool {
    lifted_with(&caps(), key)
}

fn lifted_with(caps: &Caps, key: &str) -> bool {
    match key {
        "rt_directional_shadows" => caps.sun_free,
        "rt_local_shadows" => caps.local_free,
        "tree_quality" | "imposter_quality" => caps.trees_free,
        "alpha_transmission" => caps.thin_free,
        "tree_tessellation_enabled" => caps.tessellation_free,
        _ => true,
    }
}

fn cap_with(caps: &Caps, key: &str, written: Option<f64>, title: Option<f64>) -> Option<f64> {
    let above_title = |free: bool| match (written, title) {
        (Some(w), Some(t)) if !free && w > t => Some(t),
        _ => None,
    };
    match key {
        "rt_directional_shadows" if !caps.sun_free && written.or(title).is_some_and(|v| v > LOW) => Some(LOW),
        "rt_local_shadows" => above_title(caps.local_free),
        "tree_quality" | "imposter_quality" => above_title(caps.trees_free),
        "alpha_transmission" => above_title(caps.thin_free),
        "tree_tessellation_enabled" if !caps.tessellation_free && written.or(title).is_some_and(|v| v != 0.0) => {
            Some(0.0)
        }
        _ => None,
    }
}

fn in_effect_with(caps: &Caps, held: bool, key: &str, written: Option<f64>, title: Option<f64>) -> Option<f64> {
    if key == ASYNC_COMPUTE { held_off(held, written, title) } else { cap_with(caps, key, written, title) }
}

fn held_off(held: bool, written: Option<f64>, title: Option<f64>) -> Option<f64> {
    (held && written.or(title).is_some_and(|v| v != 0.0)).then_some(0.0)
}

#[cfg(test)]
mod tests {
    use super::{ASYNC_COMPUTE, Caps, cap_with, in_effect_with, lifted_with};

    const HELD: Caps =
        Caps { sun_free: false, local_free: false, trees_free: false, thin_free: false, tessellation_free: false };
    const FREE: Caps =
        Caps { sun_free: true, local_free: true, trees_free: true, thin_free: true, tessellation_free: true };

    #[test]
    fn the_sun_shadows_are_held_at_low_unless_lifted() {
        assert_eq!(cap_with(&HELD, "rt_directional_shadows", Some(3.0), Some(0.0)), Some(0.0));
        assert_eq!(cap_with(&HELD, "rt_directional_shadows", None, Some(2.0)), Some(0.0));
        assert_eq!(cap_with(&HELD, "rt_directional_shadows", None, Some(0.0)), None);
        assert_eq!(cap_with(&FREE, "rt_directional_shadows", Some(3.0), Some(0.0)), None);
    }

    #[test]
    fn the_others_stay_at_the_title_value_at_most() {
        for key in ["rt_local_shadows", "tree_quality", "imposter_quality", "alpha_transmission"] {
            assert_eq!(cap_with(&HELD, key, Some(3.0), Some(1.0)), Some(1.0), "{key}");
            assert_eq!(cap_with(&HELD, key, Some(1.0), Some(2.0)), None, "{key}");
            assert_eq!(cap_with(&HELD, key, None, Some(2.0)), None, "{key}");
            assert_eq!(cap_with(&FREE, key, Some(3.0), Some(1.0)), None, "{key}");
        }
        assert_eq!(cap_with(&HELD, "global_illumination_quality", Some(3.0), Some(2.0)), None);
    }

    #[test]
    fn tree_tessellation_is_off_unless_allowed() {
        assert_eq!(cap_with(&HELD, "tree_tessellation_enabled", None, Some(1.0)), Some(0.0));
        assert_eq!(cap_with(&HELD, "tree_tessellation_enabled", Some(1.0), Some(0.0)), Some(0.0));
        assert_eq!(cap_with(&HELD, "tree_tessellation_enabled", None, Some(0.0)), None);
        assert_eq!(cap_with(&FREE, "tree_tessellation_enabled", Some(1.0), Some(0.0)), None);
    }

    #[test]
    fn async_compute_reads_off_only_with_more_recording_threads() {
        let shown = |held, written, title| in_effect_with(&HELD, held, ASYNC_COMPUTE, written, title);
        assert_eq!(shown(true, Some(1.0), Some(0.0)), Some(0.0));
        assert_eq!(shown(true, None, Some(1.0)), Some(0.0));
        assert_eq!(shown(true, None, Some(0.0)), None);
        assert_eq!(shown(false, Some(1.0), Some(1.0)), None);
    }

    #[test]
    fn the_titles_saved_file_keeps_its_own_async_compute() {
        assert!(coroq_game::settings::PLAYER_OPTIONS.iter().any(|o| o.key == ASYNC_COMPUTE));
        for caps in [&HELD, &FREE] {
            assert_eq!(cap_with(caps, ASYNC_COMPUTE, None, Some(1.0)), None);
            assert_eq!(cap_with(caps, ASYNC_COMPUTE, Some(1.0), Some(1.0)), None);
        }
    }

    #[test]
    fn every_other_option_reads_what_the_block_holds() {
        for option in coroq_game::settings::PLAYER_OPTIONS.iter().filter(|o| o.key != ASYNC_COMPUTE) {
            for (written, title) in [(Some(3.0), Some(1.0)), (None, Some(2.0)), (Some(0.0), None), (None, None)] {
                assert_eq!(
                    in_effect_with(&HELD, true, option.key, written, title),
                    cap_with(&HELD, option.key, written, title),
                    "{}",
                    option.key
                );
            }
        }
    }

    #[test]
    fn the_contract_says_which_options_are_held_and_where() {
        let contract: serde_json::Value = serde_json::from_str(include_str!("graphics_contract.json")).unwrap();
        let held = contract["menu"]["held"].as_object().unwrap();
        let mut found = 0;
        for option in coroq_game::settings::PLAYER_OPTIONS.iter().filter(|o| !matches!(o.key, "tree_quality" | "imposter_quality")) {
            for own in option.choices {
                let most = held.get(option.key).map(|said| match said["at"].as_str().unwrap() {
                    "own" => own.value,
                    word => option.choices.iter().find(|choice| choice.text == word).unwrap().value,
                });
                for asked in option.choices {
                    let said = most.filter(|&most| asked.value > most);
                    let (key, over, asked) = (option.key, own.text, asked.value);
                    assert_eq!(cap_with(&HELD, key, Some(asked), Some(own.value)), said, "{key} {asked} over {over}");
                    found += usize::from(said.is_some());
                }
            }
        }
        assert!(found > 0 && held.keys().all(|key| !lifted_with(&HELD, key)));
        for (key, variable) in [
            ("rt_directional_shadows", "COROQ_RT_SUN_ABOVE_LOW"),
            ("rt_local_shadows", "COROQ_RT_LOCAL_SHADOWS_ABOVE_RETAIL"),
            ("alpha_transmission", "COROQ_THIN_LIGHT_ABOVE_RETAIL"),
            ("tree_tessellation_enabled", "COROQ_ALLOW_TREE_TESSELLATION"),
        ] {
            assert_eq!(held[key]["unless"], variable, "{key}");
        }
    }

    #[test]
    fn a_key_is_lifted_with_its_cap() {
        for key in ["tree_quality", "tree_tessellation_enabled", "rt_local_shadows", "rt_directional_shadows"] {
            assert!(!lifted_with(&HELD, key), "{key}");
            assert!(lifted_with(&FREE, key), "{key}");
        }
        assert!(lifted_with(&HELD, "global_illumination_quality"));
    }
}
