// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use super::*;

pub(super) const RADIUS: f32 = 16.0;
const HEIGHT: f32 = 54.0;
const SIDE: f32 = 22.0;
const GAP: f32 = 28.0;
const BESIDE: f32 = 10.0;
const PAIR: f32 = 7.0;
const CLOSE: f32 = 20.0;
const GRAPH: [f32; 2] = [170.0, 26.0];

const HERO: usize = 0;
const SECOND: usize = 1;
const LOW: usize = 2;
const CPU: usize = 3;
const GPU: usize = 4;
const VRAM: usize = 5;
pub(super) const NAME: usize = 6;
pub(super) const WORD: usize = 7;

#[derive(Default)]
pub(in crate::overlay) struct Widest(Cell<[f32; 8]>);

impl Widest {
    pub(super) fn keep(&self, place: usize, width: f32) -> f32 {
        let mut all = self.0.get();
        all[place] = all[place].max(width);
        self.0.set(all);
        all[place]
    }
}

pub(super) fn draw(pen: &mut Pen, i: &Inputs) -> ([f32; 2], Option<GraphAt>) {
    let s = pen.s;
    let keep = |place: usize, width: f32| i.widest.keep(place, width / s) * s;
    let (w, st) = (i.words(), i.sample);
    let rate = Rate::of(st, i.large_rendered);
    let mut x = hero(pen, w, &rate, SIDE * s, &keep) + GAP * s;
    let [width, height] = GRAPH.map(|v| (v * s).round());
    let graph = Rect::new(x.round(), (HEIGHT * s / 2.0 - height / 2.0).round(), width, height);
    x = graph.right();
    let base = pen.base(Style::Value, (HEIGHT / 2.0 - 9.0) * s, 18.0);
    let muted = pen.inks.muted;
    if let Some(low) = rate.low(st.pacing.and_then(|p| p.low1)) {
        let value = pen.text(Style::Label, x + GAP * s, base, &w.lows[0], muted) + PAIR * s;
        let text = whole(low);
        pen.text(Style::Value, value, base, &text, pen.inks.ink);
        x = value + keep(LOW, pen.width(Style::Value, &text));
    } else if i.key {
        x += (GAP + PAIR) * s + pen.width(Style::Label, &w.lows[0]) + pen.width(Style::Value, "00");
    }
    let held = facts::held_by(st);
    let parts = [("CPU", st.timing.cpu_ms, Part::Cpu, CPU), ("GPU", st.timing.gpu_ms, Part::Gpu, GPU)];
    let mut gap = GAP;
    for (name, ms, part, place) in parts {
        if ms.is_none() && !i.key {
            continue;
        }
        let text = w.number(ms.unwrap_or(0.0), 1);
        let mut value = x + gap * s + pen.width(Style::Label, name) + PAIR * s;
        if ms.is_some() {
            value = pen.text(Style::Label, x + gap * s, base, name, muted) + PAIR * s;
            pen.with_unit(Style::Value, value, base, &text, &w.units.ms, pen.held_tone(part, held));
        }
        x = value + keep(place, pen.with_unit_width(Style::Value, &text, &w.units.ms));
        gap = CLOSE;
    }
    if let Some(room) = facts::video_memory(st) {
        let [_, tone] = pen.room_tones(&room);
        let value = pen.text(Style::Label, x + GAP * s, base, &w.vram, muted) + PAIR * s;
        let (used, total) = (room.used_text(w), room.total_text(w));
        pen.with_unit(Style::Value, value, base, &used, &total, tone);
        x = value + keep(VRAM, pen.with_unit_width(Style::Value, &used, &total));
    }
    let width = x + SIDE * s;
    let mut height = HEIGHT * s;
    let notes = i.notes();
    if !notes.is_empty() {
        height = pen.notes(&notes, SIDE * s, height - 4.0 * s, width - 2.0 * SIDE * s) + 14.0 * s;
    }
    ([width, height], Some(GraphAt { rect: graph, guides: Vec::new(), bare: pen.bare }))
}

fn hero(pen: &mut Pen, w: &Words, rate: &Rate, left: f32, keep: &impl Fn(usize, f32) -> f32) -> f32 {
    let s = pen.s;
    let Some(number) = rate.hero.map(whole) else { return left };
    let base = pen.base(Style::HeroBand, (HEIGHT / 2.0 - 13.0) * s, 26.0);
    let color = ink(pen.inks.ink, 1.0);
    figures::hero(pen.out, pen.font, Style::HeroBand, left, base, &number, color);
    let x = left + keep(HERO, figures::hero_width(pen.font, Style::HeroBand, &number)) + BESIDE * s;
    let muted = ink(pen.inks.muted, 1.0);
    if let Some((number, word)) = pen.second_of(rate, w, Style::Second, f32::INFINITY) {
        let mut x = figures::caps(pen.out, pen.font, x, base, &w.fps, muted);
        let kind = pen.flow_above(rate, w, f32::INFINITY);
        let named = keep(NAME, kind.as_deref().map_or(0.0, |kind| WORD_GAP * s + pen.width(Style::Label, kind)));
        if let Some(kind) = &kind {
            pen.text(Style::Label, x + WORD_GAP * s, base, kind, pen.inks.muted);
        }
        x += named + (BESIDE + PAIR) * s;
        figures::hero(pen.out, pen.font, Style::Second, x, base, &number, color);
        let x = x + keep(SECOND, figures::hero_width(pen.font, Style::Second, &number)) + PAIR * s;
        let end = pen.text(Style::Label, x, base, &word, pen.inks.muted);
        return x + keep(WORD, end - x);
    }
    let unit = pen.base(figures::UNIT, (HEIGHT / 2.0 - 15.0) * s, 12.0);
    let end = figures::caps(pen.out, pen.font, x, unit, &w.fps, muted);
    let what = rate.beside().map_or(x, |what| {
        let base = pen.base(Style::Count, (HEIGHT / 2.0 + 1.0) * s, 14.0);
        pen.beside(w, what, [x, f32::INFINITY], base)
    });
    x + keep(SECOND, end.max(what) - x)
}
