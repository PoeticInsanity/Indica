// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

pub(super) const FIRST: [f32; 2] = [240.0, 99.0];
const SIDE: f32 = 16.0;
const TOP: f32 = 13.0;
const BOTTOM: [f32; 2] = [13.0, 22.0];
const DIGITS: usize = 3;
const ABOVE: f32 = 16.0;

fn cells(number: &str) -> String {
    "0".repeat(number.chars().count().max(DIGITS))
}

pub(super) fn draw(pen: &mut Pen, i: &Inputs) -> ([f32; 2], Option<GraphAt>) {
    let s = pen.s;
    let (w, left, top) = (i.words(), SIDE * s, TOP * s);
    let rate = Rate::of(i.sample, i.large_rendered);
    let number = rate.hero.map(whole).unwrap_or_default();
    let [.., figure, _] = flow_words(w.extra.names(), rate.flow().unwrap_or_default());
    let second = second_of(&rate, w).map(|(number, word)| match rate.flow_below() {
        Some(_) => (number, format!("{word} ({figure})")),
        None => (number, word),
    });
    let beside = figures::hero_width(pen.font, Style::Hero, &cells(&number)) + simple::BESIDE * s;
    let kind = rate.flow_above().map_or(String::new(), |_| figure);
    let named = i.widest.keep(band::NAME, pen.width(Style::Label, &kind) / s) * s;
    let first = beside + named.max(figures::caps_width(pen.font, &w.fps));
    let below = second.as_ref().map_or(0.0, |(number, word)| {
        figures::hero_width(pen.font, Style::SecondWide, &cells(number)) + WORD_GAP * s + i.widest.keep(band::WORD, pen.width(Style::Label, word) / s) * s
    });
    let wide = first.max(below).ceil();
    let said = second.as_ref().map(|(number, word)| ["", number.as_str(), word.as_str()]);
    let bottom = simple::large(pen, &number, [&w.fps, ""], said, [left, left + wide + s], top);
    let x = left + figures::hero_width(pen.font, Style::Hero, &number) + simple::BESIDE * s;
    let base = (pen.base(Style::Hero, top, simple::HERO) - ABOVE * s).round();
    pen.text(Style::Label, x, base, &kind, pen.inks.muted);
    ([wide + 2.0 * left, bottom + BOTTOM[usize::from(said.is_some())] * s], None)
}
