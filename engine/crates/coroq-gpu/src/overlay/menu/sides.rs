// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::font::{Mark, Style};
use super::icon::Icon;
use super::motion::{self, Mark as Sliding, Part, Placed};
use super::paint::{Paint, RADIUS_CONTROL, RADIUS_ROW, RADIUS_TINY, c, shade};
use super::rows::{self, CONTROL, CONTROL_END, LEFT, RIGHT, TEXT};
use super::sheet::{
    Bar, Button, ENTRIES, GAP, Hit, KEY_COLUMNS, KEY_DONE, KEY_ERASE, KEY_SPACE, Kind, LIST_END, List, Passage, Sheet, Spot, Weight,
};
use crate::overlay::design::{Tone, pal, tokens};
use crate::overlay::kit::{self, Surface};
use crate::overlay::panel::draw::Rect;

const HEAD: f32 = 44.;
const RAIL: Rect = Rect::new(12., 12., 240., 776.);
const NAV_X: f32 = 24.;
const NAV_WIDE: f32 = 216.;
const NAV_TOP: f32 = 84.;
const NAV: f32 = 44.;
const NAV_TEXT: f32 = 72.;
const NAV_BAR: f32 = 19.;
const NAV_PUSH: f32 = 1.5;
const QUIT_TOP: f32 = 732.;
const SIDE: f32 = 1018.;
const SIDE_WIDE: f32 = 272.;
const HINTS: f32 = 772.;
const KEY: f32 = 34.;
const KEY_STEP: f32 = 39.;
const KEYBOARD_TOP: f32 = 80.;

pub(super) fn rail(p: &mut Paint, m: &Sheet) {
    let pal = pal();
    p.round(RAIL, kit::radius::INNER, shade(0.16));
    let mark = *p.font.mark(Mark::Rail);
    let top = (p.origin[1] + HEAD * p.s - mark.height as f32 / 2.).round();
    let left = p.x(NAV_X + 12.);
    let end = p.out.mark(p.font, Mark::Rail, left, top, c(pal.copper, 1.));
    let word = (end - p.origin[0]) / p.s + 9.;
    p.text(Style::Word, "INDICA", word, HEAD, NAV_X + NAV_WIDE - word, c(pal.ink, 1.));
    let navs = navs(m);
    let over = m.over.filter(|_| p.motion.slides);
    let on = |nav: &Nav| over == Some(nav.hit);
    let pushes = shares(p, &navs, Part::Press, motion::PRESS, |nav| m.pressed && on(nav));
    let washes = shares(p, &navs, Part::Over, motion::OVER, on);
    let inks = shares(p, &navs, Part::Ink, motion::OVER, |nav| nav.on || on(nav));
    let [flame, tab, foot] = marks(p, m, &navs);
    let push = |hit: Hit| navs.iter().zip(&pushes).find(|(nav, _)| nav.hit == hit).map_or(0., |(_, &push)| push);
    let last = if m.rail == Some(Spot::Restart) { Hit::Restart } else { Hit::Quit };
    for (mark, hit) in [(tab, Hit::Tab(m.page)), (foot, last)] {
        if let Some(mark) = mark {
            let r = pushed(Rect::new(NAV_X, mark.top, NAV_WIDE, mark.bottom - mark.top), push(hit));
            p.round(r, RADIUS_CONTROL, c(pal.nav_on, mark.share));
            p.edge(r, RADIUS_CONTROL, c(pal.nav_edge, mark.share));
        }
    }
    for ((nav, &share), &push) in navs.iter().zip(&washes).zip(&pushes).filter(|((_, share), _)| **share > 0.) {
        p.round(pushed(nav.r, push), RADIUS_CONTROL, c(pal.hover, share));
    }
    for mark in [flame, foot].into_iter().flatten() {
        let tall = mark.bottom - mark.top;
        p.flame(NAV_X, mark.top + tall / 2., NAV_BAR * tall / NAV, mark.share);
    }
    for (nav, &share) in navs.iter().zip(&inks) {
        let ink = kit::mix(pal.muted, pal.ink, share);
        let mid = nav.r.y + NAV / 2.;
        if let Some(icon) = nav.icon {
            p.icon(icon, NAV_X + 14., mid, tokens::size::ICON + 2., ink);
        }
        p.text(Style::Nav, nav.word, NAV_TEXT, mid, nav.r.right() - NAV_TEXT - 18., ink);
        if let Some(tone) = nav.waits {
            p.dot(nav.r.right() - 14., mid, tone);
        }
        p.hit(nav.r, nav.hit);
    }
    question(p, m);
}

struct Nav<'a> {
    r: Rect,
    hit: Hit,
    icon: Option<Icon>,
    word: &'a str,
    waits: Option<Tone>,
    on: bool,
}

fn navs(m: &Sheet) -> Vec<Nav<'_>> {
    let mut all = Vec::with_capacity(m.tabs.len() + 2);
    let mut add = |y: f32, hit: Hit, icon: Option<Icon>, word, waits: Option<Tone>, on: bool| {
        all.push(Nav { r: Rect::new(NAV_X, y, NAV_WIDE, NAV), hit, icon, word, waits, on });
    };
    for (i, tab) in m.tabs.iter().enumerate() {
        add(
            NAV_TOP + i as f32 * (NAV + GAP),
            Hit::Tab(i),
            Icon::for_tabs(i, m.tabs.len()),
            tab.label.as_str(),
            rows::timing(tab.waits),
            i == m.page,
        );
    }
    if m.foot.question.is_none() {
        add(QUIT_TOP, Hit::Quit, Some(Icon::Quit), &m.foot.quit, None, m.rail == Some(Spot::Quit));
        if let Some(word) = &m.foot.restart {
            add(QUIT_TOP - above_quit(m), Hit::Restart, Some(Icon::Restart), word, None, m.rail == Some(Spot::Restart));
        }
    }
    all
}

fn shares(p: &mut Paint, navs: &[Nav], part: fn(usize) -> Part, spans: [f32; 2], on: impl Fn(&Nav) -> bool) -> Vec<f32> {
    navs.iter().enumerate().map(|(k, nav)| p.motion.lit(part(k), on(nav), spans)).collect()
}

fn pushed(r: Rect, share: f32) -> Rect {
    let by = NAV_PUSH * share;
    Rect::new(r.x + by, r.y + by, r.w - 2. * by, r.h - 2. * by)
}

fn marks(p: &mut Paint, m: &Sheet, navs: &[Nav]) -> [Option<Placed>; 3] {
    let place = |hit: Hit| navs.iter().find(|nav| nav.hit == hit).map(|nav| [nav.r.y, nav.r.bottom()]);
    let whole = !p.motion.known(Part::View);
    let page = place(Hit::Tab(m.page));
    let foot = match m.rail {
        Some(Spot::Quit) => place(Hit::Quit),
        Some(Spot::Restart) => place(Hit::Restart),
        _ => None,
    };
    let flame = p.motion.slide(Sliding::Page, page, None, whole);
    let tab = p.motion.slide(Sliding::Tab, page.filter(|_| m.rail == Some(Spot::Tab)), flame, whole);
    let foot = if m.foot.question.is_none() { p.motion.slide(Sliding::Foot, foot, None, whole) } else { None };
    [flame, tab, foot]
}

fn question(p: &mut Paint, m: &Sheet) {
    let pal = pal();
    let Some([text, yes, no]) = &m.foot.question else { return };
    let lines = p.wrapped(Style::Note, text, NAV_WIDE - 24.);
    let mut y = QUIT_TOP - 10. - lines.len() as f32 * 19.;
    for line in &lines {
        p.text(Style::Note, line, NAV_X + 12., y + 9.5, NAV_WIDE - 20., c(pal.ink, 1.));
        y += 19.;
    }
    let wide = (NAV_WIDE - 16. - 8.) / 2.;
    for (i, (word, answer, weight)) in [(yes, true, Weight::Danger), (no, false, Weight::Quiet)].into_iter().enumerate() {
        let r = Rect::new(NAV_X + 8. + i as f32 * (wide + 8.), QUIT_TOP + 2., wide, 36.);
        let b = Button { word: word.clone(), weight, ..Button::default() };
        p.button(&b, r, m.rail == Some(Spot::Answer(answer)));
        p.hit(r, Hit::Answer(answer));
    }
}

pub(super) fn above_quit(m: &Sheet) -> f32 {
    if m.foot.restart.is_some() { NAV + GAP } else { 0. }
}

pub(super) fn head(p: &mut Paint, m: &Sheet) {
    let pal = pal();
    let end = p.text(Style::Page, &m.title, TEXT, HEAD, CONTROL_END - TEXT, c(pal.ink, 1.));
    if !m.readout.is_empty() {
        p.right(Style::Row, &m.readout, CONTROL_END, HEAD + 1., CONTROL_END - end - 24., c(pal.muted, 1.));
    }
}

pub(super) fn search(p: &mut Paint, m: &Sheet) {
    let pal = pal();
    let s = &m.search;
    let r = Rect::new(SIDE, HEAD - 19., SIDE_WIDE - 48., 38.);
    p.well(r);
    if s.open {
        p.edge(r, RADIUS_CONTROL, c(pal.accent_line, 0.6));
    }
    p.icon(Icon::Search, r.x + 13., HEAD, 16., c(if s.open { pal.ink } else { pal.muted }, 1.));
    let x = r.x + 38.;
    let mut room = r.right() - x - 10.;
    if !s.open && !s.key.is_empty() {
        let wide = p.cap_width(Style::Detail, &s.key, 22.);
        p.cap(Style::Detail, &s.key, r.right() - 8. - wide, HEAD, 22., c(pal.muted, 1.), c(pal.edge_strong, 1.));
        room -= wide + 6.;
    }
    let end = if s.query.is_empty() {
        p.text(Style::Text, &s.label, x + if s.typing { 4. } else { 0. }, HEAD, room, c(pal.faint, 1.));
        x
    } else {
        let query = if s.typing { p.end_of(Style::Text, &s.query, room) } else { &s.query };
        p.text(Style::Text, query, x, HEAD, room, c(pal.ink, 1.))
    };
    if s.typing {
        p.round(Rect::new(end + 1., HEAD - 9., 1.5, 18.), 0., c(pal.accent_line, 1.));
    }
    p.hit(r, Hit::Field);
    let close = Rect::new(SIDE + SIDE_WIDE - 38., HEAD - 19., 38., 38.);
    p.well(close);
    p.icon(Icon::Close, close.x + 10., HEAD, 18., c(pal.ink, 1.));
    p.hit(close, Hit::Close);
    if let Some((keys, focus)) = &s.keyboard {
        keyboard(p, keys, *focus);
    }
}

fn keyboard(p: &mut Paint, keys: &[String], focus: usize) {
    let pal = pal();
    for (k, key) in keys.iter().enumerate() {
        let (row, column) = (k / KEY_COLUMNS, k % KEY_COLUMNS);
        let r = Rect::new(SIDE + column as f32 * KEY_STEP, KEYBOARD_TOP + row as f32 * KEY_STEP, KEY, KEY);
        p.round(r, RADIUS_CONTROL, if k == focus { c(pal.nav_on, 1.) } else { shade(0.16) });
        if k == focus {
            p.ring(r, RADIUS_CONTROL);
        }
        let mid = r.y + KEY / 2.;
        let ink = c(pal.ink, 1.);
        let icon = match key.as_str() {
            KEY_SPACE => Some(Icon::Space),
            KEY_ERASE => Some(Icon::Erase),
            KEY_DONE => Some(Icon::Check),
            _ => None,
        };
        match icon {
            Some(icon) => p.icon(icon, r.x + KEY / 2. - 8., mid, 16., ink),
            None => p.centred(Style::Head, &key.to_uppercase(), r.x + KEY / 2., mid, KEY, ink),
        }
        p.hit(r, Hit::Key(k));
    }
}

pub(super) fn help(p: &mut Paint, m: &Sheet) -> f32 {
    let pal = pal();
    let end = LIST_END;
    let mut y = match &m.search.keyboard {
        Some((keys, _)) => KEYBOARD_TOP + keys.len().div_ceil(KEY_COLUMNS) as f32 * KEY_STEP + 18.,
        None => NAV_TOP + 11.,
    };
    if !m.help.title.is_empty() {
        y = p.paragraph(Style::Title, &m.help.title, SIDE, y, SIDE_WIDE, 22., end, c(pal.ink, 1.)) + 10.;
    }
    let mut pairs = false;
    for passage in &m.help.passages {
        let pair = matches!(passage, Passage::Pair { .. });
        if std::mem::replace(&mut pairs, pair) && !pair {
            y += 12.;
        }
        y = match passage {
            Passage::Text(text) => p.paragraph(Style::Text, text, SIDE, y, SIDE_WIDE, 22., end, c(pal.muted, 1.)) + 12.,
            Passage::When(timing, text) => {
                let x = match rows::timing(*timing) {
                    Some(tone) => {
                        p.dot(SIDE, y + 11., tone);
                        SIDE + 17.
                    }
                    None => SIDE,
                };
                p.paragraph(Style::Text, text, x, y, SIDE + SIDE_WIDE - x, 22., end, c(pal.ink, 1.)) + 12.
            }
            Passage::Locked(text) => p.paragraph(Style::Text, text, SIDE, y, SIDE_WIDE, 22., end, c(pal.ink, 1.)) + 12.,
            Passage::Note(text) => p.paragraph(Style::Note, text, SIDE, y, SIDE_WIDE, 20., end, c(pal.faint, 1.)) + 12.,
            Passage::Heading(text) => p.paragraph(Style::Strong, text, SIDE, y + 8., SIDE_WIDE, 20., end, c(pal.muted, 1.)) + 2.,
            Passage::Since { title, line, figures } => {
                let top = p.paragraph(Style::Note, title, SIDE, y + 6., SIDE_WIDE, 20., end, c(pal.faint, 1.));
                let style = if *figures { Style::Value } else { Style::Text };
                p.paragraph(style, line, SIDE, top, SIDE_WIDE, 24., end, c(pal.ink, 1.)) + 12.
            }
            Passage::Pair { .. } if y + 24. > end => y,
            Passage::Pair { name, value, picked } => {
                let ink = c(if *picked { pal.ink } else { pal.muted }, 1.);
                let room = value_room(p.measure(Style::Note, name));
                let from = p.right(Style::Count, value, SIDE + SIDE_WIDE, y + 12., room, ink);
                p.paragraph(Style::Note, name, SIDE, y + 3., from - SIDE - 12., 18., end, ink) + 3.
            }
        };
    }
    y
}

fn value_room(name: f32) -> f32 {
    (SIDE_WIDE - 12. - name).max(SIDE_WIDE * 0.6)
}

pub(super) fn sample(p: &Paint, from: f32) -> Rect {
    p.at(Rect::new(SIDE, from, SIDE_WIDE, (LIST_END - from).max(0.)))
}

pub(super) fn hints(p: &mut Paint, m: &Sheet) {
    let pal = pal();
    let mut x = TEXT;
    for hint in &m.hints {
        let caps: f32 = hint.keys.iter().map(|k| p.cap_width(Style::Detail, k, 22.) + GAP).sum();
        if x + caps + 4. + p.measure(Style::Note, &hint.word) > SIDE + SIDE_WIDE {
            #[cfg(feature = "overlay-shot")]
            super::cut::note(&hint.word);
            break;
        }
        for key in &hint.keys {
            x = p.cap(Style::Detail, key, x, HINTS, 22., c(pal.ink, 0.92), c(pal.edge_strong, 1.)) + GAP;
        }
        x = p.text(Style::Note, &hint.word, x + 4., HINTS, SIDE_WIDE, c(pal.muted, 1.)) + 22.;
    }
}

pub(super) fn bar(p: &mut Paint, bar: &Bar, share: f32) {
    let pal = pal();
    let fade = p.out.fade;
    p.out.fade = fade * share;
    let r = Rect::new(LEFT, 676. + 14. * (1. - share), RIGHT - LEFT, 60.);
    p.round(r, RADIUS_ROW, c(pal.raised, 0.96));
    p.edge(r, RADIUS_ROW, if bar.focus.is_some() { c(pal.accent_line, 0.45) } else { c(pal.edge_strong, 1.) });
    p.hit(r, Hit::Bar);
    let mut right = CONTROL_END + 4.;
    for (i, b) in bar.buttons.iter().enumerate().rev() {
        let wide = p.button_width(b);
        let b_box = Rect::new(right - wide, r.y + 12., wide, 36.);
        p.button(b, b_box, bar.focus == Some(i));
        p.hit(b_box, Hit::BarButton(i));
        right -= wide + 8.;
    }
    let tone = rows::timing(bar.waits);
    let x = if tone.is_some() { TEXT + 17. } else { TEXT };
    let titled = x + p.measure(Style::Head, &bar.title) + 12.;
    let wide = p.cap_width(Style::Detail, &bar.key, 22.);
    let beside = right - wide - 12.;
    let whole = |line: &String| TEXT + p.measure(Style::Note, line) + 12. <= beside;
    if !bar.key.is_empty() && titled <= beside && bar.lines.iter().any(whole) {
        p.cap(Style::Detail, &bar.key, right - wide - 4., r.y + 30., 22., c(pal.muted, 1.), c(pal.edge_strong, 1.));
        right -= wide + 12.;
    }
    let room = right - 12. - TEXT;
    if let Some(tone) = tone {
        p.dot(TEXT, r.y + 21., tone);
    }
    p.text(Style::Head, &bar.title, x, r.y + 21., right - 12. - x, c(pal.ink, 1.));
    let line = p.fitting(Style::Note, &bar.lines, room);
    p.text(Style::Note, line, TEXT, r.y + 41., room, c(pal.muted, 1.));
    p.out.fade = fade;
}

pub(super) fn popover(p: &mut Paint, m: &Sheet, list: &List, top: f32) {
    let pal = pal();
    let Some(row) = m.rows.iter().find(|r| r.at == list.row) else { return };
    let preset = row.kind == Kind::Preset;
    let [share] = p.motion.glide_from(Part::List, [0.], [1.], motion::LIST);
    let fade = p.out.fade;
    p.out.fade = fade * share;
    let tall = if preset { 44. } else { 36. };
    let shown = list.entries.len().min(ENTRIES);
    let height = shown as f32 * tall + 12.;
    let (x, wide) = if preset {
        (LEFT, RIGHT - LEFT)
    } else {
        let most = list.entries.iter().map(|e| p.measure(Style::Nav, &e.name) + p.measure(Style::Note, &e.note)).fold(0., f32::max);
        let wide = (most + 72.).clamp(CONTROL_END - CONTROL, 460.);
        (CONTROL_END - wide, wide)
    };
    let mid = top + row.y + row.kind.middle();
    let half = if preset { row.kind.height() / 2. } else { 18. };
    let below = mid + half + 6.;
    let y = if below + height <= LIST_END + 20. { below } else { (mid - half - 6. - height).max(HEAD + 24.) };
    let r = Rect::new(x, y - 4. * (1. - share), wide, height);
    let body = p.at(r);
    p.out.drop_shadow(body, RADIUS_ROW * p.s, p.s);
    p.round(r, RADIUS_ROW, c(pal.raised, 0.98));
    p.edge(r, RADIUS_ROW, c(pal.edge_strong, 1.));
    p.hit(r, Hit::Card);
    for (j, (i, entry)) in list.entries.iter().enumerate().skip(list.first).take(shown).enumerate() {
        let line = Rect::new(r.x + 6., r.y + 6. + j as f32 * tall, wide - 12., tall);
        let mid = line.y + tall / 2.;
        if i == list.focus {
            p.round(line, RADIUS_CONTROL, c(pal.nav_on, 1.));
            p.edge(line, RADIUS_CONTROL, c(pal.nav_edge, 1.));
        }
        let ink = if !entry.enabled {
            c(pal.faint, 0.7)
        } else if i == list.focus || Some(i) == list.picked {
            c(pal.ink, 1.)
        } else {
            c(pal.muted, 1.)
        };
        let left = r.x + 18.;
        if preset {
            let end = p.text(Style::Nav, &entry.name, left, mid, 340., ink);
            let end = if entry.note.is_empty() {
                end
            } else {
                p.text(Style::Note, &entry.note, end + 8., mid + 0.5, 160., c(pal.muted, 1.))
            };
            let from = (end + 20.).max(left + 228.);
            p.text(Style::Note, &entry.line, from, mid + 0.5, line.right() - 34. - from, c(pal.muted, if entry.enabled { 1. } else { 0.7 }));
        } else {
            let note = p.measure(Style::Note, &entry.note);
            p.text(Style::Nav, &entry.name, left, mid, wide - 60. - note, ink);
            if !entry.note.is_empty() {
                p.right(Style::Note, &entry.note, line.right() - 30., mid, wide, c(pal.faint, 1.));
            }
        }
        if Some(i) == list.picked {
            p.icon(Icon::Check, line.right() - 26., mid, 16., c(pal.accent_line, 1.));
        }
        p.hit(line, Hit::Entry(i));
    }
    if list.entries.len() > shown {
        let room = height - 16.;
        let tall = (room * shown as f32 / list.entries.len() as f32).max(24.);
        let most = (list.entries.len() - shown) as f32;
        let at = r.y + 8. + (room - tall) * (list.first as f32 / most).min(1.);
        p.round(Rect::new(r.right() - 5., at, 3., tall), RADIUS_TINY / 4., c(pal.ink, 0.25));
    }
    p.out.fade = fade;
}

pub(super) fn strip(p: &mut Paint, m: &Sheet, size: [u32; 2], share: f32) -> Option<Rect> {
    let row = m.rows.iter().find(|r| r.focused)?;
    let pal = pal();
    let (wide, tall) = ((RIGHT - LEFT) * p.s, 64. * p.s);
    let left = ((size[0] as f32 - wide) / 2.).round();
    let edge = (44. + 12. * share) * p.s;
    let top = if m.strip_high { edge } else { size[1] as f32 - tall - edge }.round();
    let start = p.out.verts.len();
    let body = Rect::new(left, top, wide.round(), tall.round());
    kit::body(p.out, start, body, p.s, 0.88, share, &Surface::CARD);
    let (origin, fade) = (p.origin, p.out.fade);
    p.origin = [left - LEFT * p.s, top];
    p.out.fade = share;
    p.text(Style::Nav, &row.label, TEXT, 32., CONTROL - TEXT - 16., c(pal.ink, 1.));
    rows::control(p, row, 32., if row.enabled { 1. } else { super::paint::DIM }, false);
    p.origin = origin;
    p.out.fade = fade;
    Some(body)
}

#[cfg(test)]
mod tests {
    use super::super::font::{Set, build};
    use super::super::icon::Icon;
    use super::super::motion::Motion;
    use super::super::sheet::{Hit, Sheet, Tab, Timing};
    use super::super::{DrawList, Touch, lay_out};
    use super::{Bar, Button, QUIT_TOP, SIDE_WIDE, Style, Weight, navs, value_room};
    use crate::presentation::window::Script;

    #[test]
    fn a_change_shows_its_whole_value_beside_a_short_name() {
        let font = build(1., Script::Latin, Set::Menu).unwrap();
        let wide = |style: Style, text: &str| font.measure(style, text, 0.);
        let value = wide(Style::Count, "Natywna (3440 \u{d7} 1440)");
        assert!(value > SIDE_WIDE * 0.6 && value <= value_room(wide(Style::Note, "Rozdzielczo\u{15b}\u{107}")), "{value}");
        assert_eq!(value_room(SIDE_WIDE), SIDE_WIDE * 0.6);
    }

    #[test]
    fn ten_tabs_fit_above_the_quit_button_and_use_the_trophy_icon() {
        let tabs: Vec<Tab> = (0..10).map(|i| Tab { label: format!("Tab {i}"), waits: Timing::None }).collect();
        let sheet = Sheet { tabs, ..Sheet::default() };
        let navs = navs(&sheet);
        let tabs: Vec<_> = navs.iter().filter(|nav| matches!(nav.hit, Hit::Tab(_))).collect();
        assert_eq!(tabs.len(), 10);
        let last = tabs.last().unwrap();
        assert!(last.r.bottom() <= QUIT_TOP, "last tab ends at {} before quit at {QUIT_TOP}", last.r.bottom());
        assert_eq!(Icon::for_tabs(8, 10), Some(Icon::Trophy));
        assert_eq!(Icon::for_tabs(9, 10), Some(Icon::System));
        assert_eq!(Icon::for_tabs(8, 9), Some(Icon::System));
        assert_eq!(Icon::page(8), Some(Icon::System));
    }

    #[test]
    fn the_shortcut_of_the_bar_gives_way_before_its_line_is_cut() {
        let font = build(1., Script::Latin, Set::Menu).unwrap();
        let drawn = |line: &str, key: &str| {
            let button = |word: &str| Button { word: word.into(), key: String::new(), weight: Weight::Quiet };
            let bar = Bar {
                title: "Zmiany: 10".into(),
                lines: vec![line.into()],
                key: key.into(),
                buttons: ["Odrzu\u{107}", "Uruchom ponownie", "Zastosuj"].map(button).into(),
                ..Bar::default()
            };
            let (mut out, sheet) = (DrawList::new(), Sheet { bar: Some(bar), ..Sheet::default() });
            let mut touch = Touch { size: [1920, 1080], ..Touch::default() };
            lay_out(&mut out, &font, &mut Motion::new(true), &mut touch, &sheet, true);
            out.verts.len()
        };
        let (short, long) = ("Ray tracing, +9", "Dodatkowe renderowane klatki, +9");
        assert!(drawn(short, "Ctrl+Enter") > drawn(short, ""), "it stands beside a short line");
        assert_eq!(drawn(long, "Ctrl+Enter"), drawn(long, ""), "nothing but the whole line");
    }
}
