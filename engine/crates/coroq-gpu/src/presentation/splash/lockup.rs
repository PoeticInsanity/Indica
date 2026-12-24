// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::logotype::Metrics;
use super::mark::Place;
use crate::brand;
use crate::overlay::design::{self, Tone, tokens};

pub(crate) const CARD: [f32; 2] = [720.0, 440.0];
pub(crate) const MARGIN: f32 = 36.0;
pub(crate) const LEAF: f32 = 94.0;
pub(crate) const LOGO: f32 = 40.0;
pub(crate) const LEAF_TOP: f32 = 76.0;
pub(crate) const WORD_TOP: f32 = 182.0;
pub(crate) const LABEL: [f32; 2] = [230.0, 20.0];
pub(crate) const DETAIL: [f32; 2] = [252.0, 18.0];
pub(crate) const BAR: [f32; 2] = [280.0, 4.0];
pub(crate) const BAR_W: f32 = 420.0;
pub(crate) const BAR_RADIUS: f32 = BAR[1] * 0.375;
pub(crate) const TRACK: f32 = 0.12;
pub(crate) const READOUT: [f32; 2] = [292.0, 18.0];
pub(crate) const WARNING: [f32; 2] = [318.0, 16.0];
pub(crate) const LINE: [f32; 2] = [230.0, 20.0];
pub(crate) const GLOW: [f32; 2] = [190.0, 150.0];
pub(crate) const GLOW_STOPS: [(f32, f32); 3] = [(0.0, 0.9), (0.45, 0.38), (1.0, 0.0)];
pub(crate) const BAR_LEFT: f32 = (CARD[0] - BAR_W) / 2.0;

const GLIDE_FOR: f32 = 1.8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lockup {
    pub place: Place,
    pub word: [f32; 2],
    pub glow: [f32; 2],
}

impl Lockup {
    pub(super) fn new(word: &Metrics) -> Lockup {
        let k = LEAF / brand::GRID;
        let left = (CARD[0] - LEAF) / 2.0;
        Lockup {
            place: Place { x: left, y: LEAF_TOP, k },
            word: [(CARD[0] - word.width) / 2.0 - word.left, WORD_TOP - word.top],
            glow: [CARD[0] / 2.0, LEAF_TOP + LEAF / 2.0],
        }
    }

    pub(super) fn baseline(&self, word: &Metrics, scale: f32) -> f32 {
        ((self.word[1] + word.baseline) * scale).round()
    }
}

pub(crate) fn glow_strength(t: f32, still: bool) -> f32 {
    if still { 1.0 } else { 0.82 + 0.18 * (t * 1.3).sin() }
}

pub(crate) fn glide(t: f32) -> (f32, f32) {
    let x = (t / GLIDE_FOR).fract();
    let e = x * x * (3.0 - 2.0 * x);
    ((e * 1.3 - 0.3).max(0.0), (e * 1.3).min(1.0))
}

pub(crate) struct Glow {
    pub tone: Tone,
    pub strength: f32,
    pub centre: [f32; 2],
    pub radii: [f32; 2],
}

macro_rules! sky {
    ($sky:ident) => {{
        use tokens::gradient::$sky::{glows_0 as a, glows_1 as b, glows_2 as c};
        [
            Glow { tone: a::COLOR, strength: a::ALPHA, centre: a::CENTER, radii: a::RADIUS },
            Glow { tone: b::COLOR, strength: b::ALPHA, centre: b::CENTER, radii: b::RADIUS },
            Glow { tone: c::COLOR, strength: c::ALPHA, centre: c::CENTER, radii: c::RADIUS },
        ]
    }};
}

pub(crate) fn sky() -> [Glow; 3] {
    if design::light() { sky!(sky_light) } else { sky!(sky) }
}

pub(crate) fn light() -> Tone {
    if design::light() { tokens::glass::light::lights::COPPER } else { tokens::glass::dark::lights::COPPER }
}

pub(crate) fn tones() -> [Tone; 2] {
    let p = design::pal();
    if design::light() { [p.copper, p.copper] } else { [p.accent, p.accent] }
}

pub(crate) fn fill() -> [Tone; 2] {
    let p = design::pal();
    [p.ink, p.brass]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_leaf_and_the_word_stand_together_in_the_middle_of_the_card() {
        let word = Metrics { left: 1300.0, width: 250.0, top: 37.0, baseline: 78.0 };
        let lockup = Lockup::new(&word);
        assert!((lockup.place.x + LEAF / 2.0 - CARD[0] / 2.0).abs() < 1e-2);
        assert!(((lockup.word[0] + word.left) + word.width / 2.0 - CARD[0] / 2.0).abs() < 1e-2);
        assert!(lockup.place.y > 0.0 && lockup.place.y + LEAF < BAR[0]);
        assert!(BAR[0] + BAR[1] < READOUT[0] && WARNING[0] + WARNING[1] <= CARD[1]);
        assert!(BAR_LEFT > 0.0 && BAR_LEFT + BAR_W < CARD[0]);
    }

    #[test]
    fn the_glide_crosses_the_whole_bar() {
        let steps: Vec<(f32, f32)> = (0..=180).map(|n| glide(n as f32 / 100.0)).collect();
        assert!(steps.iter().all(|(a, b)| (0.0..=1.0).contains(a) && (0.0..=1.0).contains(b) && a <= b));
        assert!(steps.iter().any(|&(a, _)| a < 0.01) && steps.iter().any(|&(_, b)| b > 0.99));
    }
}
