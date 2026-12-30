// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use coroq_game::settings::{PLAYER_OPTIONS, PlayerOption, Target};

pub const SWITCH: &str = "COROQ_TITLE_LEVELS";
const NOT_CHOSEN: u32 = u32::MAX;
const HIGHEST: f32 = 3.0;
pub(super) const ULTRA: f64 = HIGHEST as f64;

#[derive(Clone, Copy)]
enum Alone {
    Unread(f64),
    Reads([f64; 4]),
}

use Alone::{Reads, Unread};

impl Alone {
    fn level(self, title: f64) -> f64 {
        match self {
            Unread(level) => level,
            Reads(levels) => levels[title.clamp(0.0, HIGHEST.into()) as usize],
        }
    }
}

pub struct Pick {
    key: &'static str,
    alone: Alone,
    held_here: Option<&'static str>,
    bits: AtomicU32,
}

impl Pick {
    const fn of(key: &'static str, alone: Alone) -> Self {
        Self { key, alone, held_here: None, bits: AtomicU32::new(NOT_CHOSEN) }
    }

    const fn held_here(key: &'static str, alone: Alone, alone_from: &'static str) -> Self {
        Self { held_here: Some(alone_from), ..Self::of(key, alone) }
    }

    pub fn key(&self) -> &'static str {
        self.key
    }

    pub fn value(&self) -> Option<f32> {
        Some(self.bits.load(Relaxed)).filter(|&bits| bits != NOT_CHOSEN).map(f32::from_bits)
    }

    pub fn level(&self) -> Option<usize> {
        self.value().map(|value| value.clamp(0.0, HIGHEST) as usize)
    }

    pub fn take(&self, value: Option<f64>) {
        self.bits.store(value.map_or(NOT_CHOSEN, |value| (value as f32).to_bits()), Relaxed);
    }
}

pub static PEOPLE_TEXTURES: Pick = Pick::of("people_texture_quality", Unread(3.0));
pub static VEHICLE_TEXTURES: Pick = Pick::of("vehicle_texture_quality", Unread(3.0));
pub static WEAPON_TEXTURES: Pick = Pick::of("weapon_texture_quality", Unread(1.0));
pub static GRASS_DISTANCE: Pick = Pick::of("grass_distance", Unread(1.0));
pub static WATER_SCREEN_REFLECTIONS: Pick = Pick::of("water_screen_reflections", Unread(1.0));
pub static LONG_SHADOWS: Pick = Pick::of("long_shadows", Unread(0.0));
pub static DECAL_DISTANCE: Pick = Pick::of("decal_distance", Reads([1.0, 1.0, 2.0, 2.0]));
pub static IMPOSTER_DETAIL: Pick = Pick::of("imposter_detail", Reads([1.0, 1.0, 2.0, 3.0]));
pub static FUR: Pick = Pick::of("fur_quality", Reads([1.0, 1.0, 2.0, 2.0]));
pub static SKIN_SCATTERING: Pick = Pick::of("skin_scattering", Reads([1.0, 1.0, 2.0, 2.0]));
pub static TRANSFER_QUEUES: Pick = Pick::of("transfer_queues", Unread(1.0));
pub static SURFACE_RELIEF: Pick = Pick::of("surface_relief", Unread(1.0));
pub static REFLECTION_RAYS: Pick =
    Pick::held_here("reflection_rays", Reads([1.0, 1.0, 2.0, 1.0]), "global_illumination_quality");
pub static DISTANT_SUN_SHADOWS: Pick = Pick::held_here("distant_sun_shadows", Unread(1.0), "distant_sun_shadows");
pub static SCREEN_OCCLUSION: Pick = Pick::held_here("screen_occlusion", Unread(1.0), "screen_occlusion");
pub static WATER_LIGHTING: Pick = Pick::held_here("water_lighting", Unread(1.0), "water_lighting");
pub static FULL_WATER_REFLECTIONS: Pick =
    Pick::held_here("full_water_reflections", Unread(0.0), "full_water_reflections");

static ALL: [&Pick; 17] = [
    &PEOPLE_TEXTURES,
    &VEHICLE_TEXTURES,
    &WEAPON_TEXTURES,
    &GRASS_DISTANCE,
    &WATER_SCREEN_REFLECTIONS,
    &LONG_SHADOWS,
    &DECAL_DISTANCE,
    &IMPOSTER_DETAIL,
    &FUR,
    &SKIN_SCATTERING,
    &TRANSFER_QUEUES,
    &SURFACE_RELIEF,
    &REFLECTION_RAYS,
    &DISTANT_SUN_SHADOWS,
    &SCREEN_OCCLUSION,
    &WATER_LIGHTING,
    &FULL_WATER_REFLECTIONS,
];

static TAKEN_HERE: AtomicBool = AtomicBool::new(false);

fn asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked(std::env::var(SWITCH).ok().as_deref()))
}

fn pick(key: &str) -> Option<&'static Pick> {
    ALL.iter().copied().find(|pick| pick.key == key)
}

pub(super) fn held_here(key: &str) -> bool {
    pick(key).is_some_and(|pick| pick.held_here.is_some())
}

pub(super) fn alone_from(def: &PlayerOption) -> Target {
    let from = pick(def.key).and_then(|pick| pick.held_here);
    from.and_then(|from| PLAYER_OPTIONS.iter().find(|option| option.key == from)).map_or(def.target, |option| option.target)
}

pub(super) fn own(key: &str, title: f64) -> f64 {
    pick(key).map_or(title, |pick| pick.alone.level(title))
}

pub(super) fn given(key: &str, value: Option<f64>) {
    if let Some(pick) = pick(key).filter(|_| on()) {
        pick.take(value);
        if pick.held_here.is_some() {
            TAKEN_HERE.store(true, Relaxed);
        }
    }
}

pub fn taken_here() -> bool {
    TAKEN_HERE.swap(false, Relaxed)
}

#[cfg(test)]
pub(super) fn held_level(key: &str) -> Option<usize> {
    pick(key).and_then(Pick::level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_act_unless_turned_off() {
        assert_eq!([None, Some("1"), Some(""), Some("0"), Some(" 0 ")].map(asked), [true, true, true, false, false]);
    }

    #[test]
    fn each_pick_is_an_option_and_what_the_title_does_alone_is_one_of_its_choices() {
        for pick in ALL {
            let option = PLAYER_OPTIONS.iter().find(|option| option.key == pick.key);
            let option = option.unwrap_or_else(|| panic!("no option {}", pick.key));
            for today in [0.0, 1.0, 2.0, 3.0].map(|title| own(pick.key, title)) {
                assert!(option.choices.iter().any(|choice| choice.value == today), "{}", pick.key);
            }
        }
    }

    #[test]
    fn nothing_is_chosen_until_a_level_is_given_and_after_it_is_taken_back() {
        static ONE: Pick = Pick::of("one", Unread(0.0));
        assert_eq!((ONE.value(), ONE.level()), (None, None));
        for (given, value, level) in [(0.0, 0.0, 0), (1.0, 1.0, 1), (3.0, 3.0, 3), (1.5, 1.5, 1), (9.0, 9.0, 3)] {
            ONE.take(Some(given));
            assert_eq!((ONE.value(), ONE.level()), (Some(value), Some(level)));
        }
        ONE.take(None);
        assert_eq!((ONE.value(), ONE.level()), (None, None));
    }

    #[test]
    fn what_the_title_has_alone_is_the_level_that_draws_it() {
        assert_eq!([0.0, 1.0, 2.0, 3.0].map(|title| own("imposter_detail", title)), [1.0, 1.0, 2.0, 3.0]);
        assert_eq!([0.0, 1.0, 2.0, 3.0].map(|title| own("decal_distance", title)), [1.0, 1.0, 2.0, 2.0]);
        for key in ["fur_quality", "skin_scattering"] {
            assert_eq!([0.0, 1.0, 2.0, 3.0].map(|title| own(key, title)), [1.0, 1.0, 2.0, 2.0], "{key}");
        }
        assert_eq!([0.0, 2.0].map(|title| own("weapon_texture_quality", title)), [1.0; 2]);
        assert_eq!([0.0, 1.0, 2.0, 3.0].map(|title| own("surface_relief", title)), [1.0; 4]);
        assert_eq!([0.8, 1.0].map(|title| own("grass_distance", title)), [1.0; 2]);
        assert_eq!([0.0, 1.0, 2.0, 3.0].map(|title| own("reflection_rays", title)), [1.0, 1.0, 2.0, 1.0]);
        assert_eq!(own("lod_scale", 0.8), 0.8);
    }

    #[test]
    fn a_level_held_here_is_read_where_the_title_decides_it_alone() {
        let option = |key: &str| PLAYER_OPTIONS.iter().find(|option| option.key == key).unwrap();
        for pick in ALL {
            assert_eq!(held_here(pick.key), pick.held_here.is_some(), "{}", pick.key);
            let from = pick.held_here.unwrap_or(pick.key);
            assert_eq!(alone_from(option(pick.key)), option(from).target, "{}", pick.key);
        }
        assert!(!held_here("lod_scale") && alone_from(option("lod_scale")) == option("lod_scale").target);
    }
}
