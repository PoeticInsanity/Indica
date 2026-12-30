// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::too_many_arguments)]

use std::collections::VecDeque;

use super::design::{self, Tone};
use super::kit::{self, ink};
use super::menu::font::{Font, Style};
use super::panel::draw::{self, DrawList, Rect, Rgba};

#[derive(Clone, Copy, Debug)]
pub(super) struct Inks {
    pub ink: Tone,
    pub muted: Tone,
    pub faint: Tone,
    pub flame: Tone,
    pub copper: Tone,
    pub amber: Tone,
    pub danger: Tone,
    pub track: Tone,
    pub dash: Tone,
}

const fn tone(rgb: u32, alpha: f32) -> Tone {
    Tone { rgb, alpha }
}

const DARK: Inks = Inks {
    ink: tone(0xF4ECFF, 1.0),
    muted: tone(0xB9A8D6, 1.0),
    faint: tone(0x8A75AD, 1.0),
    flame: tone(0xB45CFF, 1.0),
    copper: tone(0x9D6BFF, 1.0),
    amber: tone(0xFBBF24, 1.0),
    danger: tone(0xFB7185, 1.0),
    track: tone(0xF4ECFF, 0.14),
    dash: tone(0xF4ECFF, 0.20),
};

const LIGHT: Inks = Inks {
    ink: tone(0x120B1D, 1.0),
    muted: tone(0x55466E, 1.0),
    faint: tone(0x6F5F8C, 1.0),
    flame: tone(0x6D28D9, 1.0),
    copper: tone(0x6D28D9, 1.0),
    amber: tone(0x8A5A00, 1.0),
    danger: tone(0xBE123C, 1.0),
    track: tone(0x120B1D, 0.13),
    dash: tone(0x120B1D, 0.22),
};

const BARE: Inks = Inks { muted: DARK.ink, faint: DARK.ink, dash: tone(0xF4ECFF, 0.6), ..DARK };

pub(super) fn inks() -> &'static Inks {
    if design::light() { &LIGHT } else { &DARK }
}

pub(super) fn inks_on(bare: bool) -> &'static Inks {
    if bare { &BARE } else { inks() }
}

const SHADE: Rgba = Rgba::hex(0x000000, 0.55);
const HALO: [(f32, Rgba); 2] = [(4.0, Rgba::hex(draw::EDGE, 0.38)), (2.0, Rgba::hex(draw::EDGE, 0.85))];

const CELL: f32 = 0.952;

fn cell(font: &Font, style: Style) -> f32 {
    let face = font.face(style);
    let widest = ('0'..='9').filter_map(|c| face.own(c)).map(|g| g.advance).fold(0.0f32, f32::max);
    (widest * CELL).round()
}

pub(super) fn hero_width(font: &Font, style: Style, number: &str) -> f32 {
    cell(font, style) * number.chars().count() as f32
}

pub(super) fn hero(out: &mut DrawList, font: &Font, style: Style, x: f32, base: f32, number: &str, color: Rgba) -> f32 {
    let (face, cell) = (font.face(style), cell(font, style));
    let mut left = x.round();
    let mut digit = [0u8; 4];
    for c in number.chars() {
        if let Some(g) = face.own(c) {
            out.text(font, style, left + (cell - g.advance) / 2.0, base, c.encode_utf8(&mut digit), color, 0.0);
        }
        left += cell;
    }
    left
}

pub(super) fn base_in(font: &Font, style: Style, top: f32, line: f32) -> f32 {
    let face = font.face(style);
    (top + (line + face.ascent - face.descent) / 2.0).round()
}

pub(super) const UNIT: Style = Style::Mono;
const UNIT_TRACKING: f32 = 0.1;

pub(super) fn caps_width(font: &Font, text: &str) -> f32 {
    font.measure(UNIT, &text.to_uppercase(), UNIT_TRACKING * design::tokens::size::LABEL * font.scale)
}

pub(super) fn caps(out: &mut DrawList, font: &Font, x: f32, base: f32, text: &str, color: Rgba) -> f32 {
    let tracking = UNIT_TRACKING * design::tokens::size::LABEL * font.scale;
    out.text(font, UNIT, x, base, &text.to_uppercase(), color, tracking)
}

const KEY_HEIGHT: f32 = 20.0;
const KEY_LEAST: f32 = 26.0;
const KEY_PAD: f32 = 6.0;

pub(super) fn key(out: &mut DrawList, font: &Font, right: f32, top: f32, name: &str, bare: bool) -> Rect {
    let (s, inks) = (font.scale, inks_on(bare));
    let letters = kit::letters_width(font, name);
    let width = (letters + 2.0 * KEY_PAD * s).max(KEY_LEAST * s).round();
    let r = Rect::new((right - width).round(), top.round(), width, (KEY_HEIGHT * s).round());
    let (radius, line) = (KEY_PAD * s, s.max(1.0).round());
    if bare {
        out.outline(r.grow(line), radius + line, 3.0 * line, SHADE);
    }
    out.outline(r, radius, line, ink(inks.faint, 1.0));
    kit::letters(out, font, name, r.x + (width - letters) / 2.0, r.y + r.h / 2.0, ink(inks.ink, 1.0));
    r
}

pub(super) const LINE: f32 = 1.6;
const STEP: f32 = 5.0 / 3.0;
const HEADROOM: f32 = 1.2;
const FILL: f32 = 0.24;
const SETTLE: f32 = 0.08;

#[derive(Clone, Copy, Debug)]
pub(super) struct Guide<'a> {
    pub ms: f32,
    pub label: &'a str,
}

fn samples(width: f32, s: f32) -> usize {
    (width / (STEP * s)).ceil() as usize + 1
}

fn top_for(times: impl Iterator<Item = f32> + Clone, guide: f32) -> f32 {
    let (sum, n, peak) = times.fold((0.0f32, 0u32, 0.0f32), |(sum, n, peak), ms| (sum + ms, n + 1, peak.max(ms)));
    let usual = sum / n.max(1) as f32;
    (guide * HEADROOM).max(peak.min(usual * 2.5) * 1.1).max(1.0)
}

pub(super) fn graph(
    out: &mut DrawList,
    font: &Font,
    times: &VecDeque<f32>,
    r: Rect,
    guides: &[Guide],
    top: &mut f32,
    bare: bool,
) {
    let (s, inks) = (font.scale, inks_on(bare));
    let start = out.verts.len();
    let n = times.len().min(samples(r.w, s));
    let shown = times.iter().skip(times.len() - n).copied();
    let want = top_for(shown.clone(), guides.first().map_or(0.0, |g| g.ms));
    *top = if *top <= 0.0 { want } else { *top + (want - *top) * SETTLE };
    let bottom = r.bottom();
    let y_of = |ms: f32| bottom - s - (ms / *top).clamp(0.0, 1.0) * (r.h - 2.0 * s);
    let thick = s.round().max(1.0);
    for guide in guides.iter().filter(|g| g.ms < *top) {
        let y = (y_of(guide.ms) - thick / 2.0).round();
        let mut k = 0.0;
        while k * 6.0 * s < r.w {
            let x = (r.x + k * 6.0 * s).round();
            let w = (2.0 * s).round().max(1.0).min(r.right() - x);
            if w > 0.0 {
                let dash = Rect::new(x, y, w, thick);
                if bare {
                    out.round(dash.grow(thick), thick, SHADE);
                }
                out.rect(dash, ink(inks.dash, 1.0));
            }
            k += 1.0;
        }
        if !guide.label.is_empty() {
            let cap = font.face(Style::Caps).cap;
            out.text(font, Style::Caps, r.right() + 8.0 * s, y + (thick + cap) / 2.0, guide.label, ink(inks.faint, 1.0), 0.0);
        }
    }
    if n >= 2 {
        let step = STEP * s;
        let x0 = r.right() - (n - 1) as f32 * step;
        let mut points: Vec<[f32; 2]> = shown.enumerate().map(|(k, ms)| [x0 + k as f32 * step, y_of(ms)]).collect();
        if x0 < r.x {
            let ([ax, ay], [bx, by]) = (points[0], points[1]);
            points[0] = [r.x, ay + (by - ay) * (r.x - ax) / (bx - ax)];
        }
        let fill = |y: f32| ink(inks.flame, FILL * ((bottom - y) / r.h).clamp(0.0, 1.0));
        for p in points.windows(2) {
            let ([ax, ay], [bx, by]) = (p[0], p[1]);
            out.quad_colours([[ax, ay], [bx, by], [ax, bottom], [bx, bottom]], [fill(ay), fill(by), fill(bottom), fill(bottom)]);
        }
        for (wider, tone) in HALO.into_iter().filter(|_| bare) {
            out.path(&points, (LINE + wider) * s, tone);
        }
        out.path(&points, LINE * s, ink(inks.flame, 1.0));
    }
    if bare {
        out.outline_glyphs(start, s);
    }
}

pub(super) fn bar(out: &mut DrawList, r: Rect, fraction: f32, tone: Rgba, bare: bool) {
    let radius = r.h / 2.0;
    if bare {
        out.round(r.grow((r.h / 5.0).round().max(1.0)), radius + (r.h / 5.0).round().max(1.0), SHADE);
    }
    out.round(r, radius, ink(inks().track, 1.0));
    let width = (r.w * fraction.clamp(0.0, 1.0)).round();
    if width > 0.0 {
        out.round(Rect::new(r.x, r.y, width.max(r.h), r.h), radius, tone);
    }
}

pub(super) const NOTE_STEP: f32 = 16.0;
const NOTE_DOT: f32 = 8.0;
const NOTE_GAP: f32 = 9.0;

pub(super) fn fit(font: &Font, style: Style, text: &str, width: f32) -> String {
    if font.measure(style, text, 0.0) <= width {
        return text.to_owned();
    }
    let mut kept: Vec<char> = text.chars().collect();
    while kept.pop().is_some() {
        let cut = kept.iter().collect::<String>().trim_end().to_owned() + "\u{2026}";
        if font.measure(style, &cut, 0.0) <= width {
            return cut;
        }
    }
    String::new()
}

pub(super) fn lines(font: &Font, style: Style, text: &str, width: f32, most: usize) -> Vec<String> {
    let mut lines = font.chinese_lines(style, text, width).unwrap_or_else(|| {
        let mut lines: Vec<String> = Vec::new();
        for word in text.split_ascii_whitespace() {
            match lines.last_mut() {
                Some(line) if font.measure(style, &format!("{line} {word}"), 0.0) <= width => {
                    line.push(' ');
                    line.push_str(word);
                }
                _ => lines.push(word.to_owned()),
            }
        }
        lines
    });
    if lines.len() > most {
        let rest = lines.split_off(most.max(1) - 1);
        lines.push(rest.join(if font.script == crate::presentation::window::Script::Chinese { "" } else { " " }));
    }
    lines.iter().map(|line| fit(font, style, line, width)).collect()
}

pub(super) fn dot(out: &mut DrawList, x: f32, top: f32, s: f32, tone: Rgba, bare: bool) {
    let size = (NOTE_DOT * s).round();
    let square = Rect::new(x.round(), (top + ((NOTE_STEP * s).round() - size) / 2.0).round(), size, size);
    if bare {
        let edge = s.round().max(1.0);
        out.round(square.grow(edge), 3.0 * s + edge, SHADE);
    }
    out.round(square, 3.0 * s, tone);
}

pub(super) fn note_indent(s: f32) -> f32 {
    ((NOTE_DOT + NOTE_GAP) * s).round()
}

pub(super) fn note_lines(font: &Font, text: &str, width: f32, most: usize) -> Vec<String> {
    lines(font, Style::Label, text, width - note_indent(font.scale), most)
}

pub(super) fn note(
    out: &mut DrawList,
    font: &Font,
    x: f32,
    top: f32,
    lines: &[String],
    dot: Rgba,
    text: Rgba,
    bare: bool,
) -> f32 {
    let (s, step) = (font.scale, (NOTE_STEP * font.scale).round());
    self::dot(out, x, top, s, dot, bare);
    let mut y = top;
    for line in lines {
        out.text(font, Style::Label, x.round() + note_indent(s), base_in(font, Style::Label, y, step), line, text, 0.0);
        y += step;
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::menu::font;
    use crate::presentation::window::Script;

    const HEROES: [Style; 6] = [Style::Hero, Style::HeroWide, Style::HeroBand, Style::HeroMenu, Style::Second, Style::SecondWide];

    #[test]
    fn a_hero_keeps_its_width_while_its_digit_count_is_the_same() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let font = font::build(scale, Script::Latin, font::Set::Panel).unwrap();
            for style in HEROES {
                for (one, other) in [("111", "888"), ("47", "70"), ("9", "1"), ("1000", "1717")] {
                    assert_eq!(hero_width(&font, style, one), hero_width(&font, style, other), "{style:?} at {scale}");
                    let mut out = DrawList::new();
                    let ends = [one, other].map(|n| hero(&mut out, &font, style, 36.0, 62.0, n, Rgba::hex(0xffffff, 1.0)));
                    assert_eq!(ends[0], ends[1], "{style:?} at {scale}");
                    assert_eq!(ends[0], 36.0 + hero_width(&font, style, one));
                }
            }
        }
    }

    #[test]
    fn a_digit_stands_at_the_same_place_whatever_its_neighbours() {
        let font = font::build(1.0, Script::Latin, font::Set::Panel).unwrap();
        let last = |number: &str| {
            let mut out = DrawList::new();
            hero(&mut out, &font, Style::Hero, 0.0, 62.0, number, Rgba::hex(0xffffff, 1.0));
            assert_eq!(out.quads(), number.len());
            out.verts[out.verts.len() - 4].pos
        };
        assert_eq!(last("118"), last("998"));
        assert_eq!(last("147"), last("607"));
    }

    #[test]
    fn a_hitch_does_not_flatten_the_graph() {
        let guide = 1000.0 / 30.0;
        let calm = [16.7f32; 130];
        assert_eq!(top_for(calm.iter().copied(), guide), guide * HEADROOM);
        let mut hitch = calm;
        hitch[60] = 900.0;
        assert!(top_for(hitch.iter().copied(), guide) < 100.0);
        assert!(top_for([100.0f32; 130].into_iter(), guide) > 100.0);
    }

    #[test]
    fn a_sentence_is_cut_only_when_its_lines_are_used_up() {
        let font = font::build(1.0, Script::Latin, font::Set::Panel).unwrap();
        let text = "Video memory is almost full. Lower Texture detail.";
        let two = note_lines(&font, text, 216.0, 3);
        assert_eq!(two.len(), 2);
        assert_eq!(two.join(" "), text);
        let one = note_lines(&font, text, 216.0, 1);
        assert_eq!(one.len(), 1);
        assert!(one[0].ends_with('\u{2026}'));
        assert!(font.measure(Style::Label, &one[0], 0.0) <= 216.0 - note_indent(1.0));
    }

    #[test]
    fn no_line_of_a_note_begins_with_a_sign() {
        let font = font::build(1.0, Script::Latin, font::Set::Panel).unwrap();
        for space in ['\u{a0}', '\u{202f}'] {
            let text = format!("Mémoire vidéo presque pleine{space}: baissez les textures à 50{space}%");
            for width in (90..300).step_by(3) {
                let lines = note_lines(&font, &text, width as f32, 9);
                assert!(lines.iter().all(|line| !line.starts_with([':', '%'])), "{width}: {lines:?}");
            }
        }
    }
}
