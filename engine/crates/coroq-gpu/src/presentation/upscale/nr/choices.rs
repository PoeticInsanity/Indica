// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: Candy-LARP tuned defaults selectively ported from Candy v1.5.1 (source
// stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

use crate::presentation::upscale::dlss::Map;

pub const SCALES: [f32; 4] = [1.0, 0.75, 0.5, 0.25];
pub const PASSES_MOST: u32 = 3;

const STYLE_NATURAL: u32 = 1;
const LEAST_STRENGTH: f32 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    Auto,
    On,
}

impl Mode {
    pub fn word(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Auto => "auto",
            Mode::On => "on",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    pub preset: u32,
    pub style: u32,
    pub intensity: f32,
    pub local_structure: f32,
    pub local_tone: f32,
    pub skin_structure: f32,
    pub auto_mask: bool,
}

impl Tuning {
    /// Local change: the look tuned in Candy-LARP. The model's own are intensity 1 and skin -1.
    pub const DEFAULT: Tuning = Tuning {
        preset: 0,
        style: STYLE_NATURAL,
        intensity: 0.9,
        local_structure: 1.0,
        local_tone: 0.0,
        skin_structure: 0.6,
        auto_mask: true,
    };

    pub fn clamped(self) -> Tuning {
        let default = Tuning::DEFAULT;
        Tuning {
            preset: self.preset.min(2),
            style: self.style.min(2),
            intensity: within(self.intensity, 0.0, 2.0, default.intensity),
            local_structure: within(self.local_structure, 0.0, 2.0, default.local_structure),
            local_tone: within(self.local_tone, 0.0, 2.0, default.local_tone),
            skin_structure: within(self.skin_structure, -1.0, 2.0, default.skin_structure),
            auto_mask: self.auto_mask,
        }
    }

    pub(super) fn set(&self, map: &Map) {
        map.set_f32(c"DLSSNR.Intensity", self.intensity);
        map.set_u32(c"DLSSNR.Style", self.style);
        map.set_f32(c"DLSSNR.LocalStructureStrength", self.local_structure);
        map.set_f32(c"DLSSNR.LocalToneStrength", self.local_tone);
        map.set_f32(c"DLSSNR.SkinStructureStrength", self.skin_structure);
        map.set_u32(c"DLSSNR.UseAutoMask", u32::from(self.auto_mask));
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choices {
    pub mode: Mode,
    pub scale: f32,
    pub passes: u32,
    pub strength: f32,
    pub tuning: Tuning,
}

impl Choices {
    pub const DEFAULT: Choices =
        Choices { mode: Mode::Off, scale: 1.0, passes: 1, strength: 1.0, tuning: Tuning::DEFAULT };

    pub fn read(var: impl Fn(&str) -> Option<String>) -> Choices {
        let default = Tuning::DEFAULT;
        let preset = var("COROQ_DLSS_NR_PRESET").filter(|v| !v.trim().is_empty()).or_else(|| var("COROQ_DLSS_NR_NETWORK"));
        Choices {
            mode: parse_mode(var("COROQ_DLSS_NR").as_deref()),
            scale: parse_share(var("COROQ_DLSS_NR_SCALE").as_deref()).map_or(1.0, nearest_scale),
            passes: parse_passes(var("COROQ_DLSS_NR_PASSES").as_deref()),
            strength: parse_share(var("COROQ_DLSS_NR_STRENGTH").as_deref()).map_or(1.0, |v| v.clamp(LEAST_STRENGTH, 1.0)),
            tuning: Tuning {
                preset: parse_preset(preset.as_deref()),
                style: parse_style(var("COROQ_DLSS_NR_MODEL").as_deref()),
                intensity: parse_dial(var("COROQ_DLSS_NR_INTENSITY").as_deref(), default.intensity),
                local_structure: parse_dial(var("COROQ_DLSS_NR_STRUCTURE").as_deref(), default.local_structure),
                local_tone: parse_dial(var("COROQ_DLSS_NR_TONE").as_deref(), default.local_tone),
                skin_structure: parse_dial(var("COROQ_DLSS_NR_SKIN").as_deref(), default.skin_structure),
                auto_mask: parse_auto_mask(var("COROQ_DLSS_NR_AUTOMASK").as_deref()),
            }
            .clamped(),
        }
    }
}

fn within(value: f32, least: f32, most: f32, default: f32) -> f32 {
    if value.is_finite() { value.clamp(least, most) } else { default }
}

pub(super) fn nearest_scale(v: f32) -> f32 {
    let mut best = SCALES[0];
    for s in SCALES {
        if (s - v).abs() < (best - v).abs() {
            best = s;
        }
    }
    best
}

fn word(value: Option<&str>) -> String {
    value.unwrap_or_default().trim().to_ascii_lowercase()
}

fn parse_mode(value: Option<&str>) -> Mode {
    match word(value).as_str() {
        "1" | "on" | "true" | "yes" => Mode::On,
        "auto" => Mode::Auto,
        _ => Mode::Off,
    }
}

fn parse_preset(value: Option<&str>) -> u32 {
    match word(value).as_str() {
        "a" | "1" => 1,
        "b" | "2" => 2,
        _ => 0,
    }
}

fn parse_style(value: Option<&str>) -> u32 {
    match word(value).as_str() {
        "a" | "standard" => 0,
        "b" | "natural" => 1,
        "c" | "cinematic" => 2,
        other => other.parse::<u32>().map_or(STYLE_NATURAL, |v| v.min(2)),
    }
}

fn parse_auto_mask(value: Option<&str>) -> bool {
    match word(value).as_str() {
        "0" | "off" | "false" | "no" => false,
        other => !matches!(other.parse::<i32>(), Ok(0)),
    }
}

fn parse_passes(value: Option<&str>) -> u32 {
    word(value).trim_end_matches('x').parse::<u32>().map_or(1, |v| v.clamp(1, PASSES_MOST))
}

fn parse_share(value: Option<&str>) -> Option<f32> {
    let v = word(value).trim_end_matches('%').trim_end().parse::<f32>().ok().filter(|v| v.is_finite())?;
    Some(if v > 1.0 { v / 100.0 } else { v })
}

fn parse_dial(value: Option<&str>, default: f32) -> f32 {
    word(value).parse::<f32>().ok().filter(|v| v.is_finite()).unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_chosen_is_off_in_the_natural_style_at_full_size_and_strength() {
        let none = Choices::read(|_| None);
        assert_eq!(none, Choices::DEFAULT);
        assert_eq!((none.mode, none.scale, none.passes, none.strength), (Mode::Off, 1.0, 1, 1.0));
        assert_eq!(none.tuning.style, STYLE_NATURAL);
        assert_eq!(Choices::read(|_| Some(String::new())), Choices::DEFAULT);
    }

    #[test]
    fn every_choice_is_read_from_its_own_variable() {
        let vars = |name: &str| {
            Some(
                match name {
                    "COROQ_DLSS_NR" => "on",
                    "COROQ_DLSS_NR_SCALE" => "75",
                    "COROQ_DLSS_NR_PASSES" => "2",
                    "COROQ_DLSS_NR_STRENGTH" => "60",
                    "COROQ_DLSS_NR_PRESET" => "",
                    "COROQ_DLSS_NR_NETWORK" => "b",
                    "COROQ_DLSS_NR_MODEL" => "9",
                    "COROQ_DLSS_NR_INTENSITY" => "0.5",
                    "COROQ_DLSS_NR_STRUCTURE" => "3",
                    "COROQ_DLSS_NR_TONE" => "default",
                    "COROQ_DLSS_NR_SKIN" => "-4",
                    "COROQ_DLSS_NR_AUTOMASK" => "off",
                    _ => return None,
                }
                .to_owned(),
            )
        };
        assert_eq!(
            Choices::read(vars),
            Choices {
                mode: Mode::On,
                scale: 0.75,
                passes: 2,
                strength: 0.6,
                tuning: Tuning {
                    preset: 2,
                    style: 2,
                    intensity: 0.5,
                    local_structure: 2.0,
                    local_tone: 0.0,
                    skin_structure: -1.0,
                    auto_mask: false,
                },
            }
        );
    }

    #[test]
    fn the_words_of_each_choice() {
        for (word, mode) in [
            ("1", Mode::On),
            ("ON", Mode::On),
            ("yes", Mode::On),
            (" Auto ", Mode::Auto),
            ("", Mode::Off),
            ("0", Mode::Off),
            ("off", Mode::Off),
            ("maybe", Mode::Off),
        ] {
            assert_eq!(parse_mode(Some(word)), mode, "{word}");
        }
        assert_eq!(parse_mode(None), Mode::Off);
        let presets = [None, Some("A"), Some("2"), Some("auto")].map(parse_preset);
        assert_eq!(presets, [0, 1, 2, 0]);
        let styles = [None, Some("0"), Some("standard"), Some("b"), Some("1"), Some("c"), Some("7"), Some("x")].map(parse_style);
        assert_eq!(styles, [1, 0, 0, 1, 1, 2, 2, 1]);
        assert!(parse_auto_mask(None) && parse_auto_mask(Some("1")) && !parse_auto_mask(Some("0")));
        let passes = [None, Some("1"), Some("2x"), Some("3"), Some("9"), Some("0"), Some("x")].map(parse_passes);
        assert_eq!(passes, [1, 1, 2, 3, 3, 1, 1]);
        for (word, scale) in [("100", 1.0), ("50%", 0.5), ("0.25", 0.25), ("25", 0.25), ("", 1.0), ("x", 1.0)] {
            assert_eq!(parse_share(Some(word)).map_or(1.0, nearest_scale), scale, "{word}");
        }
        assert_eq!(parse_dial(Some("0.1"), 1.0), 0.1);
        assert_eq!(parse_dial(Some("NaN"), 1.0), 1.0);
    }

    #[test]
    fn the_strength_stays_between_a_fifth_and_the_whole() {
        let strength = |word: &str| Choices::read(|name| (name == "COROQ_DLSS_NR_STRENGTH").then(|| word.to_owned())).strength;
        for (word, taken) in [("100", 1.0), ("80", 0.8), ("20", 0.2), ("5", 0.2), ("0", 0.2), ("0.4", 0.4), ("150", 1.0), ("x", 1.0)] {
            assert_eq!(strength(word), taken, "{word}");
        }
    }

    #[test]
    fn the_scale_asked_is_the_nearest_one_offered() {
        for (asked, taken) in [
            (1.0, 1.0),
            (0.9, 1.0),
            (0.875, 1.0),
            (0.8, 0.75),
            (0.7, 0.75),
            (0.625, 0.75),
            (0.6, 0.5),
            (0.375, 0.5),
            (0.3, 0.25),
            (0.0, 0.25),
            (-1.0, 0.25),
            (4.0, 1.0),
        ] {
            assert_eq!(nearest_scale(asked), taken, "{asked}");
        }
        for offered in SCALES {
            assert_eq!(nearest_scale(offered), offered);
        }
    }

    #[test]
    fn tuning_is_held_to_what_the_model_takes() {
        assert_eq!(Tuning::DEFAULT.clamped(), Tuning::DEFAULT);
        let wild = Tuning {
            preset: 9,
            style: u32::MAX,
            intensity: 7.5,
            local_structure: -3.0,
            local_tone: 2.5,
            skin_structure: -4.0,
            auto_mask: false,
        };
        assert_eq!(
            wild.clamped(),
            Tuning {
                preset: 2,
                style: 2,
                intensity: 2.0,
                local_structure: 0.0,
                local_tone: 2.0,
                skin_structure: -1.0,
                auto_mask: false,
            }
        );
        let kept = Tuning {
            preset: 1,
            style: 0,
            intensity: 0.35,
            local_structure: 1.75,
            local_tone: 0.5,
            skin_structure: 0.0,
            auto_mask: false,
        };
        assert_eq!(kept.clamped(), kept);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let broken = Tuning { intensity: bad, local_structure: bad, local_tone: bad, skin_structure: bad, ..kept };
            assert_eq!(
                broken.clamped(),
                Tuning { intensity: 0.9, local_structure: 1.0, local_tone: 0.0, skin_structure: 0.6, ..kept },
                "{bad}"
            );
        }
    }
}
