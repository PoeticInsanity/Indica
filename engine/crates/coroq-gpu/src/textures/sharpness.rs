// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

pub const SWITCH: &str = "COROQ_SECOND_LOD_BIAS";

pub const WORDS: [&str; 3] = ["off", "soft", "sharp"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sharpness {
    Off,
    Soft,
    #[default]
    Sharp,
}

impl Sharpness {
    pub const ALL: [Sharpness; 3] = [Sharpness::Off, Sharpness::Soft, Sharpness::Sharp];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn word(self) -> &'static str {
        WORDS[self.index()]
    }

    pub fn of_word(word: &str) -> Option<Sharpness> {
        Sharpness::ALL
            .into_iter()
            .find(|s| s.word().eq_ignore_ascii_case(word.trim()))
    }

    fn of_index(i: u8) -> Sharpness {
        Sharpness::ALL.get(usize::from(i)).copied().unwrap_or_default()
    }

    pub(crate) fn bias(self, asked: f32) -> f32 {
        const HELD: (f32, f32) = (-2.0, 1.9375);
        let asked = if asked.is_finite() { asked } else { 0.0 };
        match self {
            Sharpness::Off => 0.0,
            Sharpness::Soft if asked < 0.0 => (asked + 1.0).clamp(HELD.0, 0.0),
            Sharpness::Soft | Sharpness::Sharp => asked.clamp(HELD.0, HELD.1),
        }
    }
}

fn forced_of(value: Option<&str>) -> Option<Sharpness> {
    match value?.trim() {
        "0" => Some(Sharpness::Off),
        "1" => Some(Sharpness::Sharp),
        word => Sharpness::of_word(word),
    }
}

pub fn forced() -> Option<Sharpness> {
    static FORCED: OnceLock<Option<Sharpness>> = OnceLock::new();
    *FORCED.get_or_init(|| {
        let value = std::env::var(SWITCH).ok().filter(|v| !v.trim().is_empty());
        let forced = forced_of(value.as_deref());
        match (&value, forced) {
            (Some(v), None) => {
                tracing::warn!("texture sharpness: {SWITCH}={v} is none of sharp, soft, off, 1 or 0; the file's choice is used");
            }
            (_, Some(sharpness)) => {
                tracing::info!(sharpness = sharpness.word(), "texture sharpness: fixed by {SWITCH}");
            }
            _ => {}
        }
        forced
    })
}

static SETTING: AtomicU8 = AtomicU8::new(Sharpness::Sharp as u8);

static IN_FORCE: AtomicU8 = AtomicU8::new(Sharpness::Sharp as u8);

pub fn set(sharpness: Sharpness) {
    let before = Sharpness::of_index(SETTING.swap(sharpness.index() as u8, Ordering::SeqCst));
    if before != sharpness {
        match forced() {
            Some(fixed) => tracing::info!(
                asked = sharpness.word(),
                kept = fixed.word(),
                "texture sharpness: {SWITCH} fixes it; the file's choice waits"
            ),
            None => tracing::info!(
                sharpness = sharpness.word(),
                "texture sharpness: graphics.json's choice, from the next present"
            ),
        }
    }
}

pub fn setting() -> Sharpness {
    Sharpness::of_index(SETTING.load(Ordering::Relaxed))
}

pub fn wanted() -> Sharpness {
    forced().unwrap_or_else(setting)
}

pub fn in_force() -> Sharpness {
    Sharpness::of_index(IN_FORCE.load(Ordering::SeqCst))
}

pub(crate) fn presented() {
    let wanted = wanted();
    if wanted == in_force() {
        return;
    }
    let before = Sharpness::of_index(IN_FORCE.swap(wanted.index() as u8, Ordering::SeqCst));
    let remade = crate::submission::descriptor::remake_samplers();
    tracing::info!(
        from = before.word(),
        to = wanted.word(),
        remade,
        "texture sharpness: in force from this frame, the title's sampler slots made again"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked_by_the_title(scale: f32) -> f32 {
        scale.log2() - 1.0
    }

    #[test]
    fn soft_takes_the_levels_of_the_outputs_size() {
        for (scale, soft, sharp) in [
            (1.0, 0.0, -1.0),
            (0.77, -0.377, -1.377),
            (2.0 / 3.0, -0.585, -1.585),
            (0.5, -1.0, -2.0),
            (1.0 / 3.0, -1.585, -2.0),
        ] {
            let asked = asked_by_the_title(scale);
            for (sharpness, expected) in [(Sharpness::Off, 0.0), (Sharpness::Soft, soft), (Sharpness::Sharp, sharp)] {
                let bias = sharpness.bias(asked);
                assert!((bias - expected).abs() < 1e-3, "{sharpness:?} at {scale}: {bias}, not {expected}");
            }
        }
    }

    #[test]
    fn a_bias_that_is_not_the_upscalers_stays_as_the_title_gives_it() {
        assert_eq!(Sharpness::Soft.bias(0.0), 0.0);
        assert_eq!(Sharpness::Soft.bias(1.0), 1.0);
        assert_eq!(Sharpness::Soft.bias(-0.5), 0.0);
        assert_eq!(Sharpness::Sharp.bias(f32::INFINITY), 0.0);
        assert_eq!(Sharpness::Sharp.bias(4.0), 1.9375);
    }

    #[test]
    fn the_words_and_the_variable_name_the_three_choices() {
        for sharpness in Sharpness::ALL {
            assert_eq!(Sharpness::of_word(sharpness.word()), Some(sharpness));
            assert_eq!(forced_of(Some(sharpness.word())), Some(sharpness));
            assert_eq!(Sharpness::of_index(sharpness.index() as u8), sharpness);
        }
        assert_eq!(Sharpness::of_word(" SOFT "), Some(Sharpness::Soft));
        assert_eq!((Sharpness::of_word("1"), Sharpness::of_word("")), (None, None));
        assert_eq!((forced_of(Some(" 1 ")), forced_of(Some("0"))), (Some(Sharpness::Sharp), Some(Sharpness::Off)));
        assert_eq!((forced_of(Some("2")), forced_of(None)), (None, None));
    }

    #[test]
    fn a_first_start_is_as_sharp_as_the_title_asks_and_a_choice_waits_for_the_present() {
        assert_eq!(Sharpness::default(), Sharpness::Sharp);
        assert_eq!((setting(), in_force()), (Sharpness::Sharp, Sharpness::Sharp));
        set(Sharpness::Soft);
        assert_eq!((setting(), wanted(), in_force()), (Sharpness::Soft, Sharpness::Soft, Sharpness::Sharp));
        presented();
        assert_eq!(in_force(), Sharpness::Soft);
        set(Sharpness::Sharp);
        presented();
        assert_eq!(in_force(), Sharpness::Sharp);
    }
}
