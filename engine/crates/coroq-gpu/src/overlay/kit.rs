// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::too_many_arguments)]

use super::design::{Tone, pal, tokens};
use super::glass;
use super::menu::font::{Font, Style};
use super::menu::icon::{self, Icon};
use super::panel::draw::{DrawList, Rect, Rgba};

pub(super) fn ink(t: Tone, a: f32) -> Rgba {
    Rgba::hex(t.rgb, t.alpha * a)
}

pub(super) mod radius {
    use super::tokens::shape::scale;

    pub const BAR: f32 = scale::BAR;
    pub const TINY: f32 = scale::TINY;
    pub const CONTROL: f32 = scale::CONTROL;
    pub const ROW: f32 = scale::R1;
    pub const INNER: f32 = scale::R2;
    pub const FRAME: f32 = scale::R3;

    pub fn bar(h: f32) -> f32 {
        h * 0.375
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Surface {
    pub radius: f32,
    pub dim: f32,
    pub small: bool,
}

impl Surface {
    pub const CARD: Surface = Surface { radius: radius::INNER, dim: 0.0, small: false };
    pub const DIALOG: Surface = Surface { radius: radius::FRAME, dim: 0.0, small: false };
    pub const NOTICE: Surface = Surface { radius: radius::ROW, dim: 0.0, small: true };
}

pub(super) fn veil(opacity: f32) -> f32 {
    veil_over(glass::look().tint.alpha, opacity)
}

fn veil_over(tint: f32, opacity: f32) -> f32 {
    const AT: f32 = 0.88;
    if opacity <= AT { tint * (opacity / AT).max(0.0) } else { tint + (1.0 - tint) * ((opacity - AT) / (1.0 - AT)).min(1.0) }
}

pub(super) fn body(out: &mut DrawList, start: usize, r: Rect, s: f32, opacity: f32, fade: f32, look: &Surface) {
    let mut back = DrawList::new();
    back.fade = fade;
    back.glass(r, look.radius * s, s, look.dim, look.small, veil(opacity));
    out.panes.extend(back.panes.iter().copied());
    out.verts.splice(start..start, back.verts);
}

pub(super) fn pane(out: &mut DrawList, start: usize, r: Rect, radius: f32, s: f32, opacity: f32) {
    let mut back = DrawList::new();
    back.fade = out.fade;
    back.pane(r, radius * s, s, veil_over(glass::pane().tint.alpha, opacity));
    out.panes.extend(back.panes.iter().copied());
    out.verts.splice(start..start, back.verts);
}

pub(super) fn eyebrow_width(font: &Font, text: &str) -> f32 {
    font.measure(Style::Mono, &text.to_uppercase(), eyebrow_tracking(font))
}

pub(super) fn eyebrow(out: &mut DrawList, font: &Font, x: f32, mid: f32, text: &str, color: Rgba) -> f32 {
    let face = font.face(Style::Mono);
    out.text(font, Style::Mono, x, mid + face.cap / 2.0, &text.to_uppercase(), color, eyebrow_tracking(font))
}

fn eyebrow_tracking(font: &Font) -> f32 {
    use tokens::r#type::eyebrow::{SIZE, TRACKING};
    TRACKING * SIZE * font.scale
}

fn symbol_size(font: &Font) -> f32 {
    (font.face(Style::Caps).cap * 1.7).round()
}

pub(super) fn letters_width(font: &Font, key: &str) -> f32 {
    let (face, size) = (font.face(Style::Caps), symbol_size(font));
    key.chars().map(|c| if Icon::symbol(c).is_some() { size } else { face.glyph(c).map_or(0.0, |g| g.advance) }).sum()
}

pub(super) fn letters(out: &mut DrawList, font: &Font, key: &str, x: f32, mid: f32, color: Rgba) {
    let (size, base) = (symbol_size(font), mid + font.face(Style::Caps).cap / 2.0);
    let (mut pen, mut from) = (x.round(), 0);
    for (at, c) in key.char_indices() {
        let Some(icon) = Icon::symbol(c) else { continue };
        pen = out.text(font, Style::Caps, pen, base, &key[from..at], color, 0.0);
        icon::draw(out, icon, pen, (mid - size / 2.0).round(), size, color);
        pen += size;
        from = at + c.len_utf8();
    }
    out.text(font, Style::Caps, pen, base, &key[from..], color, 0.0);
}

pub(super) fn key_width(font: &Font, key: &str, s: f32) -> f32 {
    (letters_width(font, key) + 14.0 * s).round().max((20.0 * s).round())
}

pub(super) fn key(out: &mut DrawList, font: &Font, key: &str, x: f32, mid: f32, s: f32, color: Rgba) -> Rect {
    let p = pal();
    let h = (20.0 * s).round();
    let w = key_width(font, key, s);
    let r = Rect::new(x.round(), (mid - h / 2.0).round(), w, h);
    out.piece(r, radius::TINY * s, s, [ink(p.ink, 0.10), ink(p.ink, 0.04)], 0.0, 0.0, 0);
    out.outline(r, radius::TINY * s, s.max(1.0).round(), ink(p.edge_strong, 1.0));
    letters(out, font, key, r.x + (w - letters_width(font, key)) / 2.0, mid, color);
    r
}

fn dot_size(s: f32) -> (f32, f32) {
    use tokens::badge::{DOT, tag};
    ((DOT * s).round(), (tag::GAP * s).round())
}

pub(super) fn tag_width(font: &Font, word: &str, s: f32, dot: bool) -> f32 {
    let (d, gap) = dot_size(s);
    (font.measure(Style::Small, word, 0.0) + if dot { d + gap } else { 0.0 }).ceil()
}

pub(super) fn tag(out: &mut DrawList, font: &Font, word: &str, x: f32, mid: f32, s: f32, dot: Option<Tone>, text: Tone) -> Rect {
    let (d, gap) = dot_size(s);
    let face = font.face(Style::Small);
    let mut at = x.round();
    if let Some(tone) = dot {
        out.round(Rect::new(at, (mid - d / 2.0).round(), d, d), radius::BAR * s, ink(tone, 1.0));
        at += d + gap;
    }
    let end = out.text(font, Style::Small, at, (mid + face.cap / 2.0).round(), word, ink(text, 1.0), 0.0);
    let h = face.ascent + face.descent;
    Rect::new(x.round(), (mid - h / 2.0).round(), (end - x.round()).ceil(), h.ceil())
}

pub(super) fn select(out: &mut DrawList, r: Rect, radius: f32, s: f32, active: bool) {
    let p = pal();
    out.round(r, radius, ink(p.nav_on, 1.0));
    out.outline(r, radius, s.max(1.0).round(), ink(p.nav_edge, 1.0));
    if active {
        let (w, h) = ((3.0 * s).round().max(2.0), (r.h * 0.43).round());
        let bar = Rect::new(r.x.round(), (r.y + (r.h - h) / 2.0).round(), w, h);
        if !super::design::light() {
            out.glow([bar.x + w / 2.0, bar.y + h / 2.0], [5.0 * w, 0.5 * h + 6.0 * s], ink(p.accent, 0.22));
        }
        out.round(bar, radius::bar(w), ink(p.accent_line, 1.0));
    }
}

pub(super) fn primary(out: &mut DrawList, r: Rect, s: f32) {
    let p = pal();
    let radius = radius::CONTROL * s;
    out.piece(r, radius, s, [ink(p.accent_hover, 1.0), ink(p.accent, 1.0)], 0.5, 0.25, 0);
    if super::design::light() {
        out.outline(r, radius, s.max(1.0).round(), ink(p.accent_line, 0.34));
    }
}

pub(super) fn quiet(out: &mut DrawList, r: Rect, s: f32) {
    let p = pal();
    let radius = radius::CONTROL * s;
    out.round(r, radius, ink(p.hollow, 1.0));
    out.outline(r, radius, s.max(1.0).round(), ink(p.edge_strong, 1.0));
}

pub(super) fn focus_ring(out: &mut DrawList, r: Rect, radius: f32, s: f32) {
    use tokens::shape::focus_ring::{OFFSET, WIDTH};
    out.ring(r, radius, (WIDTH * s).max(1.5).round(), (OFFSET * s).round(), ink(pal().focus, 1.0));
}

pub(super) fn progress(out: &mut DrawList, r: Rect, from: f32, to: f32) {
    let p = pal();
    let radius = radius::bar(r.h);
    out.round(r, radius, ink(p.edge_strong, 1.0));
    let (from, to) = (from.clamp(0.0, 1.0), to.clamp(0.0, 1.0));
    if to <= from {
        return;
    }
    let [(a, _), (b, _)] = tokens::gradient::progress::STOPS;
    let (a, b) = if super::design::light() { (p.copper, p.accent_line) } else { (a, b) };
    let x0 = (r.x + r.w * from).round();
    let x1 = (r.x + r.w * to).round().max(x0 + r.h);
    let (left, right) = (mix(a, b, from), mix(a, b, to));
    out.round_shade(Rect::new(x0, r.y, x1 - x0, r.h), radius, [left, right, left, right]);
}

pub(super) fn mix(a: Tone, b: Tone, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    let ch = |v: u32, k: u32| ((v >> k) & 0xff) as f32;
    let one = |k: u32| (ch(a.rgb, k) + (ch(b.rgb, k) - ch(a.rgb, k)) * t).round() as u32;
    Rgba::hex((one(16) << 16) | (one(8) << 8) | one(0), a.alpha + (b.alpha - a.alpha) * t)
}

pub(super) fn sentence_width(font: &Font, style: Style, template: &str, number: &str) -> f32 {
    let (before, after) = template.split_once("{0}").unwrap_or((template, ""));
    let gap = if template.contains("{0}") { font.measure(Style::Mono, number, 0.0) } else { 0.0 };
    font.measure(style, before, 0.0) + gap + font.measure(style, after, 0.0)
}

pub(super) fn sentence(
    out: &mut DrawList,
    font: &Font,
    style: Style,
    x: f32,
    base: f32,
    template: &str,
    number: &str,
    color: Rgba,
    number_color: Rgba,
) -> f32 {
    match template.split_once("{0}") {
        Some((before, after)) => {
            let e = out.text(font, style, x, base, before, color, 0.0);
            let e = out.text(font, Style::Mono, e, base, number, number_color, 0.0);
            out.text(font, style, e, base, after, color, 0.0)
        }
        None => out.text(font, style, x, base, template, color, 0.0),
    }
}
