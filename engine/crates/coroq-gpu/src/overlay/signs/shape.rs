// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::design::{Tone, pal, tokens};
use super::super::figures::{self, inks};
use super::super::kit::{ink, radius};
use super::super::menu::font::{Font, Style};
use super::super::panel::draw::{DrawList, Rect};
use super::places::Spot;

pub(super) const HEIGHT: f32 = 28.0;
const SIDE: f32 = 11.0;
const DOT: f32 = 8.0;
const DOT_GAP: f32 = 9.0;
const FIGURE_GAP: f32 = 10.0;
const UNIT_GAP: f32 = 3.0;
const RAIL: f32 = 4.0;
const GLIDE: f32 = 40.0;
const GLIDE_FOR: f32 = 1.8;

const GAUGE_SIDE: f32 = 12.0;
const GAUGE: f32 = 168.0;
const GAUGE_DIGITS: usize = 3;

const NOTICE_SIDE: f32 = 16.0;
const NOTICE_TOP: f32 = 13.0;
const NOTICE_WIDEST: f32 = 400.0;
const FACT_LINE: f32 = 18.0;
const ACTION_LINE: f32 = 17.0;
const LINES_GAP: f32 = 2.0;
const NOTICE_RADIUS: f32 = tokens::shape::scale::PANE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mood {
    Work,
    Care,
    Done,
}

impl Mood {
    fn tone(self) -> Tone {
        match self {
            Mood::Work => inks().flame,
            Mood::Care => inks().amber,
            Mood::Done => pal().ok,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum After {
    Nothing,
    Count { number: u64, digits: usize },
    Percent { number: u8, unit: String },
    Glide(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Body {
    Gauge { level: f32, unit: String },
    Notice { mood: Mood, text: String },
    State { mood: Mood, text: String, after: After },
}

impl Body {
    pub(super) fn spot(&self) -> Spot {
        match self {
            Body::Gauge { .. } => Spot::BottomCentre,
            Body::Notice { .. } => Spot::TopCentre,
            Body::State { .. } => Spot::BottomRight,
        }
    }

    pub(super) fn radius(&self) -> f32 {
        match self {
            Body::Notice { .. } => NOTICE_RADIUS,
            Body::Gauge { .. } | Body::State { .. } => radius::CONTROL,
        }
    }

    pub(super) fn draw(&self, out: &mut DrawList, font: &Font) -> [f32; 2] {
        match self {
            Body::Gauge { level, unit } => gauge(out, font, *level, unit),
            Body::Notice { mood, text } => notice(out, font, *mood, text),
            Body::State { mood, text, after } => state(out, font, *mood, text, after),
        }
    }
}

pub(in crate::overlay) fn glide(clock: f32) -> (f32, f32) {
    let x = (clock / GLIDE_FOR).fract();
    let e = x * x * (3.0 - 2.0 * x);
    ((e * 1.3 - 0.3).max(0.0), (e * 1.3).min(1.0))
}

fn dot(out: &mut DrawList, x: f32, top: f32, line: f32, s: f32, tone: Tone) {
    let size = (DOT * s).round();
    out.round(Rect::new(x.round(), (top + (line * s - size) / 2.0).round(), size, size), radius::BAR * s, ink(tone, 1.0));
}

fn rail(out: &mut DrawList, x: f32, width: f32, s: f32, from: f32, to: f32) -> f32 {
    let height = (RAIL * s).round();
    let bar = Rect::new(x, ((HEIGHT * s - height) / 2.0).round(), width.round(), height);
    let corner = radius::bar(height);
    out.round(bar, corner, ink(inks().track, 1.0));
    let (start, end) = ((bar.x + bar.w * from).round(), (bar.x + bar.w * to).round());
    if end > start {
        out.round(Rect::new(start, bar.y, end - start, height), corner, ink(inks().flame, 1.0));
    }
    bar.right()
}

fn figure_width(font: &Font, digits: usize, unit: &str) -> f32 {
    figures::hero_width(font, Style::Count, &"0".repeat(digits)) + unit_gap(font, unit) + font.measure(Style::Count, unit.trim_start(), 0.0)
}

fn unit_gap(font: &Font, unit: &str) -> f32 {
    if unit.starts_with(char::is_whitespace) { (UNIT_GAP * font.scale).round() } else { 0.0 }
}

fn figure(out: &mut DrawList, font: &Font, right: f32, base: f32, number: u64, unit: &str) {
    let number = number.to_string();
    let tone = ink(inks().ink, 1.0);
    let sign = unit.trim_start();
    let from = right - font.measure(Style::Count, sign, 0.0);
    out.text(font, Style::Count, from, base, sign, tone, 0.0);
    let end = from - unit_gap(font, unit);
    figures::hero(out, font, Style::Count, end - figures::hero_width(font, Style::Count, &number), base, &number, tone);
}

fn state(out: &mut DrawList, font: &Font, mood: Mood, text: &str, after: &After) -> [f32; 2] {
    let s = font.scale;
    dot(out, SIDE * s, 0.0, HEIGHT, s, mood.tone());
    let x = ((SIDE + DOT + DOT_GAP) * s).round();
    let base = figures::base_in(font, Style::Body, 0.0, HEIGHT * s);
    let end = out.text(font, Style::Body, x, base, text, ink(inks().ink, 1.0), 0.0);
    let figures_base = figures::base_in(font, Style::Count, 0.0, HEIGHT * s);
    let gap = FIGURE_GAP * s;
    let end = match after {
        After::Nothing => end,
        After::Count { number, digits } => {
            let right = (end + gap + figure_width(font, *digits, "")).ceil();
            figure(out, font, right, figures_base, *number, "");
            right
        }
        After::Percent { number, unit } => {
            let right = (end + gap + figure_width(font, 2, unit)).ceil();
            figure(out, font, right, figures_base, u64::from((*number).min(99)), unit);
            right
        }
        After::Glide(clock) => {
            let (from, to) = glide(*clock);
            rail(out, (end + gap).round(), GLIDE * s, s, from, to)
        }
    };
    [(end + SIDE * s).ceil(), (HEIGHT * s).round()]
}

fn gauge(out: &mut DrawList, font: &Font, level: f32, unit: &str) -> [f32; 2] {
    let s = font.scale;
    let end = rail(out, (GAUGE_SIDE * s).round(), GAUGE * s, s, 0.0, level.clamp(0.0, 1.0));
    let right = (end + FIGURE_GAP * s + figure_width(font, GAUGE_DIGITS, unit)).ceil();
    let base = figures::base_in(font, Style::Count, 0.0, HEIGHT * s);
    figure(out, font, right, base, (level.clamp(0.0, 1.0) * 100.0).round() as u64, unit);
    [(right + GAUGE_SIDE * s).ceil(), (HEIGHT * s).round()]
}

fn notice(out: &mut DrawList, font: &Font, mood: Mood, text: &str) -> [f32; 2] {
    let s = font.scale;
    let (left, top) = ((NOTICE_SIDE * s).round(), (NOTICE_TOP * s).round());
    let x = left + ((DOT + DOT_GAP) * s).round();
    dot(out, left, top, FACT_LINE, s, mood.tone());
    let widest = NOTICE_WIDEST * s;
    let (fact, action) = match text.split_once('\n') {
        Some((fact, action)) => {
            (vec![figures::fit(font, Style::Step, fact, widest)], Some(figures::fit(font, Style::Label, action, widest)))
        }
        None => (figures::lines(font, Style::Step, text, widest, 2), None),
    };
    let (mut y, mut right) = (top, x);
    let written = ink(inks().ink, 1.0);
    for line in &fact {
        let base = figures::base_in(font, Style::Step, y, FACT_LINE * s);
        right = right.max(out.text(font, Style::Step, x, base, line, written, 0.0));
        y += (FACT_LINE * s).round();
    }
    if let Some(line) = action {
        y += (LINES_GAP * s).round();
        let base = figures::base_in(font, Style::Label, y, ACTION_LINE * s);
        right = right.max(out.text(font, Style::Label, x, base, &line, ink(inks().muted, 1.0), 0.0));
        y += (ACTION_LINE * s).round();
    }
    [(right + NOTICE_SIDE * s).ceil(), y + top]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::menu::font;
    use crate::overlay::panel::draw::GLYPH;
    use crate::presentation::window::Script;

    fn glyphs(out: &DrawList) -> Vec<Rect> {
        out.verts
            .chunks_exact(4)
            .filter(|quad| quad[0].mode & 255 == GLYPH)
            .map(|quad| Rect::new(quad[0].pos[0], quad[0].pos[1], quad[3].pos[0] - quad[0].pos[0], quad[3].pos[1] - quad[0].pos[1]))
            .collect()
    }

    fn gauge(level: f32, unit: &str) -> Body {
        Body::Gauge { level, unit: unit.to_owned() }
    }

    fn percent(number: u8) -> After {
        After::Percent { number, unit: "\u{202f}%".to_owned() }
    }

    fn bodies() -> Vec<Body> {
        let state = |after| Body::State { mood: Mood::Work, text: "Preparing shaders".to_owned(), after };
        vec![
            gauge(0.72, "%"),
            gauge(1.0, "\u{202f}%"),
            Body::Notice { mood: Mood::Care, text: "Video memory is almost full\nLower Texture detail in F10".to_owned() },
            Body::Notice { mood: Mood::Work, text: "One line without anything to do".to_owned() },
            Body::Notice { mood: Mood::Work, text: "A much longer sentence written by something else ".repeat(5) },
            state(After::Nothing),
            state(After::Count { number: 1873, digits: 4 }),
            state(percent(45)),
            state(After::Glide(0.9)),
        ]
    }

    #[test]
    fn every_glyph_stays_inside_its_sign() {
        for scale in [1.0, 1.25, 2.0] {
            let font = font::build(scale, Script::Latin).unwrap();
            for body in bodies() {
                let mut out = DrawList::new();
                let [w, h] = body.draw(&mut out, &font);
                for g in glyphs(&out) {
                    let side = 9.0 * scale;
                    assert!(g.x >= side && g.right() <= w - side && g.y > 0.0 && g.bottom() < h, "{body:?} x{scale}: {g:?} in {w} x {h}");
                }
            }
        }
    }

    #[test]
    fn a_state_is_28_high_and_keeps_its_width_while_the_count_falls() {
        let font = font::build(1.0, Script::Latin).unwrap();
        let size = |number| {
            Body::State { mood: Mood::Work, text: "Preparing shaders".to_owned(), after: After::Count { number, digits: 4 } }
                .draw(&mut DrawList::new(), &font)
        };
        let [width, height] = size(1873);
        assert_eq!(height, 28.0);
        for number in [1111, 999, 88, 7, 0] {
            assert_eq!(size(number), [width, height]);
        }
        let world = |number| {
            Body::State { mood: Mood::Work, text: "Loading the world".to_owned(), after: percent(number) }
                .draw(&mut DrawList::new(), &font)
        };
        assert_eq!(world(4), world(99));
        let pressed = |level| gauge(level, "%").draw(&mut DrawList::new(), &font);
        assert_eq!(pressed(0.0), pressed(1.0));
    }

    #[test]
    fn a_notice_has_two_lines_at_most() {
        let font = font::build(1.0, Script::Latin).unwrap();
        let height = |text: &str| Body::Notice { mood: Mood::Care, text: text.to_owned() }.draw(&mut DrawList::new(), &font)[1];
        let one = height("Short");
        let two = height("What happens\nWhat to do");
        assert!(one < two);
        assert!(height(&"word ".repeat(200)) <= two + 1.0);
    }

    #[test]
    fn the_glide_crosses_the_whole_bar() {
        let steps: Vec<(f32, f32)> = (0..=180).map(|n| glide(n as f32 / 100.0)).collect();
        assert!(steps.iter().all(|(a, b)| (0.0..=1.0).contains(a) && (0.0..=1.0).contains(b) && a <= b));
        assert!(steps.iter().any(|&(a, _)| a < 0.01) && steps.iter().any(|&(_, b)| b > 0.99));
    }
}
