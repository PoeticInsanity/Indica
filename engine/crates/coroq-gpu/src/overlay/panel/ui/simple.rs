// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

pub(super) const WIDTH: f32 = 252.0;
const SIDE: f32 = 18.0;
const TOP: f32 = 18.0;
const BOTTOM: f32 = 16.0;
pub(super) const HERO: f32 = 46.0;
pub(super) const BESIDE: f32 = 10.0;
const UNDER: f32 = 28.0;
const LOWER: f32 = 18.0;
const GRAPH_GAP: f32 = 15.0;
const GRAPH: f32 = 32.0;
const GAP: f32 = 13.0;
const BAR: f32 = 5.0;

pub(super) fn draw(pen: &mut Pen, i: &Inputs) -> ([f32; 2], Option<GraphAt>) {
    let s = pen.s;
    let (left, right, top) = (SIDE * s, (WIDTH - SIDE) * s, TOP * s);
    let rate = Rate::of(i.sample, i.large_rendered);
    let under = hero(pen, i.words(), &rate, [left, right], top);
    pen.corner_sign(i, right, top);
    let graph = Rect::new(left.round(), (under + GRAPH_GAP * s).round(), (right - left).round(), (GRAPH * s).round());
    let mut y = graph.bottom() + GAP * s;
    if let Some(bottom) = columns(pen, i, &rate, left, right, y) {
        y = bottom + GAP * s;
    }
    if let Some(room) = facts::video_memory(i.sample) {
        y = memory(pen, i.words(), &room, left, right, y) + GAP * s;
    }
    if let Some((name, ms)) = facts::latency(i.sample) {
        y = delay(pen, name, [&ms, &i.words().units.ms], left, right, y) + GAP * s;
    }
    let notes = i.notes();
    if !notes.is_empty() {
        y = pen.notes(&notes, left, y, right - left) + GAP * s;
    }
    let guide = Guide { label: "", ..THIRTY };
    ([WIDTH * s, y + (BOTTOM - GAP) * s], Some(GraphAt { rect: graph, guides: vec![guide], bare: pen.bare }))
}

fn hero(pen: &mut Pen, w: &Words, rate: &Rate, sides: [f32; 2], top: f32) -> f32 {
    let s = pen.s;
    let Some(number) = rate.hero.map(whole) else { return top + HERO * s };
    let [left, right] = sides;
    if let Some((second, word)) = pen.second_of(rate, w, Style::SecondWide, right - left) {
        let kind = pen.flow_above(rate, w, right - unit_end(pen, &number, &w.fps, left)).unwrap_or_default();
        return large(pen, &number, [&w.fps, &kind], Some(["", &second, &word]), sides, top);
    }
    let x = digits(pen, &number, sides[0], top);
    let unit = pen.base(figures::UNIT, top + 16.0 * s, 12.0);
    figures::caps(pen.out, pen.font, x, unit, &w.fps, ink(pen.inks.muted, 1.0));
    if let Some(what) = rate.beside() {
        let base = pen.base(Style::Count, top + 32.0 * s, 14.0);
        pen.beside(w, what, [x, sides[1]], base);
    }
    top + HERO * s
}

pub(super) fn unit_end(pen: &Pen, number: &str, unit: &str, left: f32) -> f32 {
    left + figures::hero_width(pen.font, Style::Hero, number) + BESIDE * pen.s + figures::caps_width(pen.font, unit) + WORD_GAP * pen.s
}

fn digits(pen: &mut Pen, number: &str, left: f32, top: f32) -> f32 {
    let base = pen.base(Style::Hero, top, HERO);
    figures::hero(pen.out, pen.font, Style::Hero, left, base, number, ink(pen.inks.ink, 1.0)) + BESIDE * pen.s
}

pub(super) fn large(
    pen: &mut Pen,
    number: &str,
    [unit, kind]: [&str; 2],
    second: Option<[&str; 3]>,
    [left, right]: [f32; 2],
    top: f32,
) -> f32 {
    let s = pen.s;
    let muted = pen.inks.muted;
    let base = pen.base(Style::Hero, top, HERO);
    let x = digits(pen, number, left, top);
    let end = figures::caps(pen.out, pen.font, x, base, unit, ink(muted, 1.0)) + WORD_GAP * s;
    let kind = figures::fit(pen.font, Style::Label, kind, right - end);
    pen.text(Style::Label, end, base, &kind, muted);
    let Some([before, number, after]) = second else { return top + HERO * s };
    let base = (base + UNDER * s).round();
    let mut x = left;
    if !before.is_empty() {
        x = pen.text(Style::Label, x, base, before, muted) + WORD_GAP * s;
    }
    let end = figures::hero(pen.out, pen.font, Style::SecondWide, x, base, number, ink(pen.inks.ink, 1.0)) + WORD_GAP * s;
    let after = figures::fit(pen.font, Style::Label, after, right - end);
    pen.text(Style::Label, end, base, &after, muted);
    top + (HERO + LOWER) * s
}

fn columns(pen: &mut Pen, i: &Inputs, rate: &Rate, left: f32, right: f32, top: f32) -> Option<f32> {
    let s = pen.s;
    let (w, sample, settling) = (i.words(), i.sample, i.key);
    let held = facts::held_by(sample);
    let ms = |v: Option<f32>| v.map(|v| w.number(v, 1));
    let low = rate.low(sample.pacing.and_then(|p| p.low1));
    let mut cells = vec![
        (w.lows[0].as_str(), low.map(whole), "", pen.inks.ink),
        ("CPU", ms(sample.timing.cpu_ms), w.units.ms.as_str(), pen.held_tone(Part::Cpu, held)),
        ("GPU", ms(sample.timing.gpu_ms), w.units.ms.as_str(), pen.held_tone(Part::Gpu, held)),
    ];
    if !settling {
        cells.retain(|(_, value, ..)| value.is_some());
    }
    if cells.is_empty() {
        return None;
    }
    let step = (right - left) / 3.0;
    let label = pen.base(Style::Label, top, 14.0);
    let figure = pen.base(Style::Value, top + 17.0 * s, 18.0);
    for (at, (name, value, unit, tone)) in cells.iter().enumerate() {
        let Some(value) = value else { continue };
        let x = left + step * at as f32;
        pen.text(Style::Label, x, label, name, pen.inks.muted);
        pen.with_unit(Style::Value, x, figure, value, unit, *tone);
    }
    Some(top + 35.0 * s)
}

fn memory(pen: &mut Pen, w: &Words, room: &Room, left: f32, right: f32, top: f32) -> f32 {
    let s = pen.s;
    let [bar, figure] = pen.room_tones(room);
    let label = pen.base(Style::Label, top, 14.0);
    let from = pen.text(Style::Label, left, label, &w.vram, pen.inks.muted) + 10.0 * s;
    let base = pen.base(Style::Count, top, 14.0);
    let total = pen.text_right(Style::Label, right, base, &room.total_text(w), pen.inks.faint);
    let used = pen.text_right(Style::Count, total - UNIT_GAP * s, base, &room.used_text(w), figure);
    let to = used - 10.0 * s;
    let height = (BAR * s).round();
    let r = Rect::new(from.round(), (top + (14.0 * s - height) / 2.0).round(), (to - from).round(), height);
    if r.w > 0.0 {
        figures::bar(pen.out, r, room.fraction(), ink(bar, 1.0), pen.bare);
    }
    top + 14.0 * s
}

fn delay(pen: &mut Pen, name: &str, [ms, unit]: [&str; 2], left: f32, right: f32, top: f32) -> f32 {
    let s = pen.s;
    let label = pen.base(Style::Label, top, 14.0);
    pen.text(Style::Label, left, label, name, pen.inks.muted);
    let base = pen.base(Style::Count, top, 14.0);
    let unit = pen.text_right(Style::Label, right, base, unit, pen.inks.faint);
    pen.text_right(Style::Count, unit - UNIT_GAP * s, base, ms, pen.inks.ink);
    top + 14.0 * s
}
