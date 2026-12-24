// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::lockup_art::{self, Affine};
use crate::overlay::design::{self, Tone, tokens};

pub(crate) const CARD: [f32; 2] = [720.0, 440.0];
pub(crate) const MARGIN: f32 = 36.0;
pub(crate) const LOCKUP_SCALE: f32 = 0.5;
pub(crate) const LOCKUP_LEFT: f32 = 200.0;
pub(crate) const LOCKUP_TOP: f32 = 36.0;
pub(crate) const LOCKUP_WIDTH: f32 = lockup_art::VIEWBOX[0] * LOCKUP_SCALE;
pub(crate) const LOCKUP_HEIGHT: f32 = lockup_art::VIEWBOX[1] * LOCKUP_SCALE;
pub(crate) const GLOW_CENTER: [f32; 2] = [360.0, 123.0];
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

pub(crate) fn card_matrix() -> Affine {
    Affine::mul(Affine::translate(LOCKUP_LEFT, LOCKUP_TOP), Affine::scale(LOCKUP_SCALE))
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

    fn near(a: f32, b: f32) -> bool { (a - b).abs() < 1e-3 }

    #[test]
    fn the_lockup_sits_at_the_approved_place_and_its_ink_bounds_hold() {
        assert_eq!(CARD, [720.0, 440.0]);
        assert_eq!((LOCKUP_LEFT, LOCKUP_TOP, LOCKUP_SCALE), (200.0, 36.0, 0.5));
        assert_eq!((LOCKUP_WIDTH, LOCKUP_HEIGHT), (320.0, 170.0));
        let art = lockup_art::art();
        let ink = lockup_art::placed_ink_bounds(&art, card_matrix());
        for (got, want) in ink.iter().zip([233.75, 45.64, 486.25, 191.75]) {
            assert!(near(*got, want), "{got} != {want} in {ink:?}");
        }
        assert_eq!(GLOW_CENTER, [360.0, 123.0]);
        assert_eq!(GLOW, [190.0, 150.0]);
        assert!(BAR[0] > LOCKUP_TOP + LOCKUP_HEIGHT);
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
