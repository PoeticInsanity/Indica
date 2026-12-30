// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};

use super::{Luminance, pq_encode};

pub const LOOK_SWITCH: &str = "COROQ_HDR_LOOK";
pub const ROLLOFF_SWITCH: &str = "COROQ_HDR_ROLLOFF";

const PQ_NITS: f32 = 10_000.0;
const DIM_SCREEN: f32 = 400.0;
const SOFT_FROM: f32 = 200.0;
const SOFT_END_SLOPE: f32 = 0.35;
const CONTRAST: f32 = 0.5;
const CONTRAST_PIVOT: f32 = 36.0;
const NEVER: f32 = 2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    #[default]
    Original,
    Soft,
    Contrast,
}

impl Look {
    pub const ALL: [Look; 3] = [Look::Original, Look::Soft, Look::Contrast];

    pub const fn word(self) -> &'static str {
        match self {
            Look::Original => "original",
            Look::Soft => "soft",
            Look::Contrast => "contrast",
        }
    }

    pub fn of_word(word: &str) -> Option<Look> {
        Look::ALL.into_iter().find(|look| look.word().eq_ignore_ascii_case(word.trim()))
    }

    pub const fn index(self) -> usize {
        self as usize
    }
}

static CHOSEN: AtomicU8 = AtomicU8::new(0);
static DRAWN: AtomicU32 = AtomicU32::new(0);

pub fn set_look(look: Look) {
    CHOSEN.store(look.index() as u8, Ordering::Relaxed);
}

pub fn look_forced() -> Option<Look> {
    static FORCED: OnceLock<Option<Look>> = OnceLock::new();
    *FORCED.get_or_init(|| {
        let value = std::env::var(LOOK_SWITCH).ok().filter(|v| !v.trim().is_empty())?;
        let look = Look::of_word(&value);
        if look.is_none() {
            tracing::warn!(value = %value, "HDR: {LOOK_SWITCH} takes original, soft or contrast; the settings' choice is used");
        }
        look
    })
}

pub fn look() -> Look {
    look_forced().unwrap_or_else(|| Look::ALL[usize::from(CHOSEN.load(Ordering::Relaxed)) % Look::ALL.len()])
}

pub fn look_failed() -> bool {
    crate::presentation::planes::curve_failed()
}

pub fn look_shown() -> Look {
    if look_failed() { Look::Original } else { look() }
}

pub fn set_drawn_peak(nits: u32) {
    DRAWN.store(nits, Ordering::Relaxed);
}

fn drawn_peak() -> f32 {
    match DRAWN.load(Ordering::Relaxed) {
        0 => Luminance::CONSOLE_DEFAULT.max,
        nits => nits as f32,
    }
}

fn rolls_off() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var(ROLLOFF_SWITCH).ok().is_none_or(|v| v.trim() != "0"))
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Curve {
    top: f32,
    drawn: f32,
    contrast: f32,
    pivot: f32,
    soft_from: f32,
    soft: f32,
    knee: f32,
    knee_top: f32,
    ceiling: f32,
}

impl Curve {
    pub(crate) const WORDS: usize = size_of::<Curve>() / size_of::<u32>();

    pub(crate) fn of(look: Look, drawn: f32, screen: Option<f32>) -> Option<Curve> {
        let screen = screen.filter(|&peak| peak < DIM_SCREEN.min(drawn));
        if look == Look::Original && screen.is_none() {
            return None;
        }
        let top = pq_encode(drawn / PQ_NITS);
        let at = |nits: f32| pq_encode(nits / PQ_NITS) / top;
        let from = at(SOFT_FROM);
        let knee_top = screen.map_or(1.0, at);
        Some(Curve {
            top,
            drawn: drawn / PQ_NITS,
            contrast: if look == Look::Contrast { CONTRAST } else { 0.0 },
            pivot: at(CONTRAST_PIVOT),
            soft_from: from,
            soft: if look == Look::Soft && from < 1.0 { (1.0 - SOFT_END_SLOPE) / (2.0 * (1.0 - from)) } else { 0.0 },
            knee: screen.map_or(NEVER, |_| 1.5 * knee_top - 0.5),
            knee_top,
            ceiling: screen.map_or(1.0, |peak| peak / PQ_NITS),
        })
    }
}

fn dim_screen() -> Option<u32> {
    super::known_peak().filter(|_| rolls_off())
}

pub(crate) fn curve_in(look: Look) -> Option<Curve> {
    Curve::of(look, drawn_peak(), dim_screen().map(|peak| peak as f32))
}

pub(crate) fn curve() -> Option<Curve> {
    let look = look();
    let (curve, drawn, screen) = (curve_in(look), drawn_peak(), dim_screen());
    static SAID: AtomicU64 = AtomicU64::new(0);
    let under = curve.filter(|c| c.knee < 1.0).and(screen).unwrap_or(0);
    let now = curve.map_or(0, |_| (look.index() as u64) << 48 | u64::from(under) << 32 | u64::from(drawn as u32));
    if SAID.swap(now, Ordering::Relaxed) != now {
        tracing::info!(
            look = look.word(),
            drawn,
            under,
            "HDR: the picture's curve ({LOOK_SWITCH}; under: the peak of a dim screen, where the highlights end, {ROLLOFF_SWITCH})"
        );
    }
    curve
}
