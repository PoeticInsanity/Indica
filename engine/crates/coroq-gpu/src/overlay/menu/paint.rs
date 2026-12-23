// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::too_many_arguments)]

use super::font::{Font, Style};
use super::icon::{self, Icon};
use super::motion::Motion;
use super::sheet::{Button, Hit, Weight};
use crate::overlay::design::{self, Tone, pal, tokens};
use crate::overlay::kit;
use crate::overlay::panel::draw::{DrawList, Rect, Rgba};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Zone {
    Plain(Hit),
    Track(usize),
    Scroll(f32),
}

pub(super) struct Paint<'a> {
    pub out: &'a mut DrawList,
    pub font: &'a Font,
    pub s: f32,
    pub origin: [f32; 2],
    pub motion: &'a mut Motion,
    pub zones: &'a mut Vec<(Rect, Zone)>,
    pub clip: Option<(f32, f32)>,
}

pub(super) fn c(t: Tone, alpha: f32) -> Rgba {
    kit::ink(t, alpha)
}

pub(super) fn shade(share: f32) -> Rgba {
    let hollow = pal().hollow;
    let full = if design::light() { 0.16 } else { 0.28 };
    Rgba::hex(hollow.rgb, (hollow.alpha * share / full).min(1.))
}

pub(super) const RADIUS_ROW: f32 = kit::radius::ROW;
pub(super) const RADIUS_CONTROL: f32 = kit::radius::CONTROL;
pub(super) const RADIUS_TINY: f32 = kit::radius::TINY;

pub(super) const DIM: f32 = 0.45;

impl Paint<'_> {
    pub fn x(&self, v: f32) -> f32 {
        (self.origin[0] + v * self.s).round()
    }

    pub fn y(&self, v: f32) -> f32 {
        (self.origin[1] + v * self.s).round()
    }

    pub fn at(&self, r: Rect) -> Rect {
        let (x0, y0, x1, y1) = (self.x(r.x), self.y(r.y), self.x(r.right()), self.y(r.bottom()));
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }

    pub fn hair(&self) -> f32 {
        self.s.max(1.).round()
    }

    pub fn round(&mut self, r: Rect, radius: f32, color: Rgba) {
        let r = self.at(r);
        self.out.round(r, radius * self.s, color);
    }

    pub fn edge(&mut self, r: Rect, radius: f32, color: Rgba) {
        let (r, hair) = (self.at(r), self.hair());
        self.out.outline(r, radius * self.s, hair, color);
    }

    pub fn well(&mut self, r: Rect) {
        self.round(r, RADIUS_CONTROL, c(pal().hollow, 1.));
    }

    pub fn thumb(&mut self, r: Rect) {
        let p = pal();
        self.round(r, RADIUS_TINY, c(p.thumb, 1.));
        self.edge(r, RADIUS_TINY, c(p.thumb_edge, 1.));
    }

    pub fn chosen(&mut self, r: Rect, radius: f32, bar: f32, share: f32) {
        let p = pal();
        self.round(r, radius, c(p.nav_on, share));
        self.edge(r, radius, c(p.nav_edge, share));
        self.flame(r.x, r.y + r.h / 2., bar, share);
    }

    pub fn flame(&mut self, x: f32, mid: f32, height: f32, share: f32) {
        let p = pal();
        let bar = self.at(Rect::new(x, mid - height / 2., 3., height));
        let bar = Rect::new(bar.x, bar.y, bar.w.max(2.), bar.h);
        if !design::light() {
            let centre = [bar.x + bar.w / 2., bar.y + bar.h / 2.];
            self.out.glow(centre, [5. * bar.w, 0.5 * bar.h + 6. * self.s], c(p.accent, 0.22 * share));
        }
        self.out.round(bar, kit::radius::bar(bar.w), c(p.accent_line, share));
    }

    pub fn ring(&mut self, r: Rect, radius: f32) {
        let r = self.at(r);
        kit::focus_ring(self.out, r, radius * self.s, self.s);
    }

    pub fn icon(&mut self, icon: Icon, x: f32, mid: f32, size: f32, ink: Rgba) {
        self.icon_turned(icon, x, mid, size, ink, 0.);
    }

    pub fn icon_turned(&mut self, icon: Icon, x: f32, mid: f32, size: f32, ink: Rgba, turn: f32) {
        let px = (size * self.s).round();
        let top = (self.origin[1] + mid * self.s - px / 2.).round();
        let left = self.x(x);
        icon::turned(self.out, icon, left, top, px, ink, turn);
    }

    pub fn measure(&self, style: Style, text: &str) -> f32 {
        self.font.measure(style, text, 0.) / self.s
    }

    pub fn fitting<'a>(&self, style: Style, lines: &'a [String], width: f32) -> &'a str {
        let fits = |line: &&String| self.measure(style, line) <= width;
        lines.iter().find(fits).or(lines.last()).map_or("", String::as_str)
    }

    pub fn fitted(&self, style: Style, text: &str, width: f32) -> String {
        #[cfg(feature = "overlay-shot")]
        super::cut::undrawn(self.font.face(style), text);
        let room = width * self.s;
        if self.font.measure(style, text, 0.) <= room + 0.5 {
            return text.to_owned();
        }
        #[cfg(feature = "overlay-shot")]
        super::cut::note(text);
        let room = room - self.font.measure(style, "\u{2026}", 0.);
        let mut kept = String::new();
        let mut wide = 0.;
        for ch in text.chars() {
            wide += self.font.face(style).glyph(ch).map_or(0., |g| g.advance);
            if wide > room {
                break;
            }
            kept.push(ch);
        }
        kept.truncate(kept.trim_end().len());
        kept.push('\u{2026}');
        kept
    }

    pub fn end_of<'t>(&self, style: Style, text: &'t str, width: f32) -> &'t str {
        let face = self.font.face(style);
        last(text, width * self.s, |ch| face.glyph(ch).map_or(0., |g| g.advance))
    }

    fn base(&self, style: Style, mid: f32) -> f32 {
        self.origin[1] + mid * self.s + self.font.face(style).cap / 2.
    }

    pub fn text(&mut self, style: Style, text: &str, x: f32, mid: f32, width: f32, ink: Rgba) -> f32 {
        let text = self.fitted(style, text, width);
        let (left, base) = (self.x(x), self.base(style, mid));
        let end = self.out.text(self.font, style, left, base, &text, ink, 0.);
        (end - self.origin[0]) / self.s
    }

    pub fn right(&mut self, style: Style, text: &str, right: f32, mid: f32, width: f32, ink: Rgba) -> f32 {
        let text = self.fitted(style, text, width);
        let base = self.base(style, mid);
        let end = self.x(right);
        let start = self.out.text_right(self.font, style, end, base, &text, ink, 0.);
        (start - self.origin[0]) / self.s
    }

    pub fn centred(&mut self, style: Style, text: &str, centre: f32, mid: f32, width: f32, ink: Rgba) {
        let text = self.fitted(style, text, width);
        let base = self.base(style, mid);
        let at = self.origin[0] + centre * self.s;
        self.out.text_centred(self.font, style, at, base, &text, ink);
    }

    pub fn wrapped(&self, style: Style, text: &str, width: f32) -> Vec<String> {
        if let Some(lines) = self.font.chinese_lines(style, text, width * self.s) {
            return lines;
        }
        wrap(text, width * self.s, |t| self.font.measure(style, t, 0.))
    }

    pub fn paragraph(&mut self, style: Style, text: &str, x: f32, top: f32, width: f32, leading: f32, end: f32, ink: Rgba) -> f32 {
        let mut y = top;
        for line in self.wrapped(style, text, width) {
            if y + leading > end {
                #[cfg(feature = "overlay-shot")]
                super::cut::note(text);
                break;
            }
            self.text(style, &line, x, y + leading / 2., width + 2., ink);
            y += leading;
        }
        y
    }

    pub fn dot(&mut self, x: f32, mid: f32, tone: Tone) {
        let d = tokens::badge::DOT;
        self.round(Rect::new(x, mid - d / 2., d, d), kit::radius::BAR, c(tone, 1.));
    }

    fn cap_parts(&self, style: Style, key: &str) -> (f32, f32) {
        let face = self.font.face(style);
        #[cfg(feature = "overlay-shot")]
        super::cut::undrawn(face, key);
        let mark = (face.cap * 1.55).round();
        let inner: f32 = key
            .chars()
            .map(|ch| if Icon::symbol(ch).is_some() { mark } else { face.glyph(ch).map_or(0., |g| g.advance) })
            .sum();
        (inner, mark)
    }

    pub fn cap_width(&self, style: Style, key: &str, height: f32) -> f32 {
        let (inner, _) = self.cap_parts(style, key);
        (inner / self.s + if height > 24. { 20. } else { 12. }).max(if height > 24. { 34. } else { 24. })
    }

    pub fn cap(&mut self, style: Style, key: &str, x: f32, mid: f32, height: f32, ink: Rgba, line: Rgba) -> f32 {
        let p = pal();
        let width = self.cap_width(style, key, height);
        let r = Rect::new(x, mid - height / 2., width, height);
        let at = self.at(r);
        self.out.round_shade(at, RADIUS_TINY * self.s, [c(p.ink, 0.10), c(p.ink, 0.10), c(p.ink, 0.04), c(p.ink, 0.04)]);
        let hair = self.hair();
        self.out.outline(at, RADIUS_TINY * self.s, hair, line);
        let (inner, mark) = self.cap_parts(style, key);
        let base = self.base(style, mid);
        let middle = self.origin[1] + mid * self.s;
        let mut pen = (at.x + (at.w - inner) / 2.).round();
        let mut from = 0;
        for (i, ch) in key.char_indices() {
            let Some(symbol) = Icon::symbol(ch) else { continue };
            pen = self.out.text(self.font, style, pen, base, &key[from..i], ink, 0.);
            icon::draw(self.out, symbol, pen, (middle - mark / 2.).round(), mark, ink);
            pen += mark;
            from = i + ch.len_utf8();
        }
        self.out.text(self.font, style, pen, base, &key[from..], ink, 0.);
        x + width
    }

    pub fn button_width(&self, b: &Button) -> f32 {
        let key = if b.key.is_empty() { 0. } else { self.cap_width(Style::Detail, &b.key, 20.) + 8. };
        (self.measure(Style::Head, &b.word) + key + 28.).ceil()
    }

    pub fn button(&mut self, b: &Button, r: Rect, picked: bool) {
        let p = pal();
        let at = self.at(r);
        let ink = match b.weight {
            Weight::Main => {
                kit::primary(self.out, at, self.s);
                c(p.accent_ink, 1.)
            }
            Weight::Danger => {
                self.round(r, RADIUS_CONTROL, c(p.danger_soft, 1.));
                self.edge(r, RADIUS_CONTROL, c(p.danger_edge, 1.));
                c(p.danger, 1.)
            }
            Weight::Quiet => {
                kit::quiet(self.out, at, self.s);
                c(p.ink, 1.)
            }
        };
        if picked {
            self.ring(r, RADIUS_CONTROL);
        }
        let mid = r.y + r.h / 2.;
        let mut x = r.x + 14. + ((r.w - self.button_width(b)) / 2.).max(0.);
        if !b.key.is_empty() {
            let line = if b.weight == Weight::Main { c(p.accent_ink, 0.45) } else { c(p.edge_strong, 1.) };
            x = self.cap(Style::Detail, &b.key, x, mid, 20., ink, line) + 8.;
        }
        self.text(Style::Head, &b.word, x, mid, r.right() - x - 6., ink);
    }

    pub fn zone(&mut self, r: Rect, zone: Zone) {
        let mut r = self.at(r);
        if let Some((top, bottom)) = self.clip {
            let (y0, y1) = (r.y.max(top), r.bottom().min(bottom));
            if y1 <= y0 {
                return;
            }
            r = Rect::new(r.x, y0, r.w, y1 - y0);
        }
        self.zones.push((r, zone));
    }

    pub fn hit(&mut self, r: Rect, hit: Hit) {
        self.zone(r, Zone::Plain(hit));
    }
}

fn wrap(text: &str, room: f32, width: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    for part in text.split('\n') {
        let mut line = String::new();
        for word in part.split_ascii_whitespace() {
            if line.is_empty() {
                line.push_str(word);
                continue;
            }
            let long = format!("{line} {word}");
            if width(&long) > room {
                lines.push(std::mem::replace(&mut line, word.to_owned()));
            } else {
                line = long;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

pub(super) fn lit(share: f32) -> Rgba {
    let p = pal();
    kit::mix(p.copper, p.accent_line, share)
}

fn last(text: &str, room: f32, wide: impl Fn(char) -> f32) -> &str {
    let mut left = room;
    let from = text.char_indices().rev().take_while(|&(_, ch)| {
        left -= wide(ch);
        left >= 0.
    });
    from.last().map_or("", |(at, _)| &text[at..])
}

#[cfg(test)]
mod tests {
    use super::{last, wrap};

    #[test]
    fn a_typed_text_too_long_for_its_field_keeps_the_end_where_the_player_writes() {
        let by_letters = |_: char| 1.;
        assert_eq!(last("ombres", 10., by_letters), "ombres");
        assert_eq!(last("ombres des arbres", 10., by_letters), "des arbres");
        assert_eq!(last("тени деревьев", 8., by_letters), "деревьев");
        assert_eq!(last("ombres", 0.5, by_letters), "");
        assert_eq!(last("", 10., by_letters), "");
    }

    #[test]
    fn a_text_breaks_between_words_and_at_its_own_lines() {
        let by_letters = |t: &str| t.chars().count() as f32;
        assert_eq!(wrap("one two three", 7., by_letters), ["one two", "three"]);
        assert_eq!(wrap("one\ntwo", 20., by_letters), ["one", "two"]);
        assert_eq!(wrap("extraordinary", 4., by_letters), ["extraordinary"]);
        for space in ['\u{a0}', '\u{202f}'] {
            assert_eq!(wrap(&format!("en jeu{space}: non"), 7., by_letters), ["en".to_owned(), format!("jeu{space}:"), "non".to_owned()]);
        }
        assert!(wrap("", 4., by_letters).is_empty());
    }
}
