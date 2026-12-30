// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::fade::{self, Band};
use super::font::Style;
use super::icon::Icon;
use super::motion::{self, Part};
use super::paint::{DIM, Paint, RADIUS_CONTROL, RADIUS_ROW, RADIUS_TINY, Zone, c, lit, shade};
use super::sheet::{Button, Control, Flag, Hit, Kind, LIST_TOP, Row, Sheet, Timing};
use crate::overlay::design::{Tone, pal};
use crate::overlay::kit;
use crate::overlay::panel::draw::{Rect, Rgba};

pub(super) const LEFT: f32 = 282.;
pub(super) const RIGHT: f32 = 982.;
pub(super) const TEXT: f32 = 300.;
pub(super) const CONTROL: f32 = 734.;
pub(super) const CONTROL_END: f32 = 966.;
const WIDE: f32 = CONTROL_END - CONTROL;
const INSET: f32 = 6.;
const SOFT: f32 = 24.;
const NEAR: f32 = 96.;
const FAR: f32 = 160.;
const SCROLL_X: f32 = 991.;
const SCROLL_WIDE: f32 = 5.;
const DASHES: usize = 8;
const DASH: f32 = 14.;
const DASH_GAP: f32 = 4.;
const BAR: f32 = 104.;
const BEHIND: f32 = 0.6;
const SLIDER_VALUE: f32 = 58.;

pub(super) fn timing(t: Timing) -> Option<Tone> {
    let p = pal();
    match t {
        Timing::None => None,
        Timing::Live => Some(p.ok),
        Timing::Pause => Some(p.teal),
        Timing::Launch => Some(p.amber),
    }
}

fn span(depth: u8) -> (f32, f32) {
    if depth == 0 { (LEFT, RIGHT) } else { (LEFT + INSET, RIGHT - INSET) }
}

pub(super) fn list(p: &mut Paint, m: &Sheet, fresh: bool, end: f32) -> f32 {
    let view = end - LIST_TOP;
    let most = (m.length - view).max(0.);
    let goal = m.scroll.clamp(0., most);
    if fresh {
        p.motion.jump(Part::Scroll, [goal]);
    }
    let [gone] = p.motion.glide(Part::Scroll, [goal], motion::SCROLL);
    let gone = gone.clamp(goal - NEAR, goal + NEAR);
    let gone = (gone * p.s).round() / p.s;
    let start = p.out.verts.len();
    let band = (p.y(LIST_TOP) - 2., p.y(end));
    p.clip = Some(band);
    let top = LIST_TOP - gone;
    for well in &m.wells {
        if fresh {
            p.motion.jump(Part::Well(well.key), [1.]);
        }
        let [share] = p.motion.glide_from(Part::Well(well.key), [0.], [1.], motion::KNOB);
        let (x0, x1) = span(well.depth);
        let r = Rect::new(x0, top + well.top, x1 - x0, well.bottom - well.top);
        p.round(r, if well.depth == 0 { RADIUS_ROW } else { RADIUS_CONTROL }, shade(0.14 * share));
    }
    if let Some(row) = m.rows.iter().find(|r| r.focused) {
        highlight(p, row, top, fresh);
    }
    let [open] = p.motion.glide(Part::Behind, [f32::from(m.list.is_some())], motion::LIST);
    let fade = p.out.fade;
    for row in &m.rows {
        p.out.fade = fade * if row.focused { 1. } else { 1. - BEHIND * open };
        self::row(p, row, top + row.y, m.list.as_ref().is_some_and(|l| l.row == row.at));
    }
    p.out.fade = fade;
    p.clip = None;
    let soft = |room: f32| (room.clamp(0., SOFT) * p.s).round();
    let band = Band { top: band.0, bottom: band.1, above: soft(gone), below: soft(most - gone) };
    fade::cut(p.out, start, &band);
    if most > 0. {
        scroll_bar(p, view, m.length, gone / most);
    }
    if m.rows.is_empty() && m.search.open && !m.search.nothing.is_empty() {
        p.text(Style::Text, &m.search.nothing, TEXT, LIST_TOP + 22., RIGHT - TEXT, c(pal().muted, 1.));
    }
    top
}

fn highlight(p: &mut Paint, row: &Row, top: f32, fresh: bool) {
    let (x0, x1) = span(row.depth);
    let goal = [x0, row.y, x1, row.y + row.kind.height()];
    let far = p.motion.known(Part::Focus) && {
        let [_, y, ..] = p.motion.glide(Part::Focus, goal, motion::FOCUS);
        (y - goal[1]).abs() > FAR
    };
    if fresh || far {
        p.motion.jump(Part::Focus, goal);
    }
    let [x0, y0, x1, y1] = p.motion.glide(Part::Focus, goal, motion::FOCUS);
    let r = Rect::new(x0, top + y0, x1 - x0, y1 - y0);
    if row.kind == Kind::Preset {
        p.round(r, RADIUS_ROW, shade(0.18));
    }
    p.chosen(r, if row.depth == 0 { RADIUS_ROW } else { RADIUS_CONTROL }, 20., 1.);
}

fn scroll_bar(p: &mut Paint, view: f32, length: f32, share: f32) {
    let tall = (view * view / length).max(40.);
    let y = LIST_TOP + (view - tall) * share.clamp(0., 1.);
    p.round(Rect::new(SCROLL_X, y, SCROLL_WIDE, tall), kit::radius::BAR, c(pal().ink, 0.22));
    let px = tall * p.s;
    p.zone(Rect::new(SCROLL_X - 8., LIST_TOP, SCROLL_WIDE + 16., view), Zone::Scroll(px));
}

fn row(p: &mut Paint, row: &Row, y: f32, open: bool) {
    let pal = pal();
    let tall = row.kind.height();
    let mid = y + row.kind.middle();
    if let Kind::Heading { .. } = row.kind {
        p.text(Style::Strong, &row.label, TEXT, y + tall - 16., RIGHT - TEXT, c(pal.muted, 1.));
        return;
    }
    if let Kind::Banner = row.kind {
        banner(p, row, y);
        return;
    }
    if matches!(row.kind, Kind::Achievement { .. }) {
        achievement(p, row, y);
        return;
    }
    if row.kind == Kind::Filter {
        filter_row(p, row, y);
        return;
    }
    let (x0, x1) = span(row.depth);
    let body = Rect::new(x0, y, x1 - x0, tall);
    if row.kind == Kind::Preset && !row.focused {
        p.round(body, RADIUS_ROW, shade(0.18));
    }
    p.hit(body, Hit::Row(row.at));
    if let Control::Preset { name, note, lines, buttons } = &row.control {
        preset(p, row, y, [name, note], lines, buttons, open);
        return;
    }
    let share = if row.enabled { 1. } else { DIM };
    let over = match &row.control {
        Control::Slider { value, figures, .. } => p.measure(value_style(*figures), value) - SLIDER_VALUE,
        _ => 0.,
    };
    let mut room = CONTROL - 16. - TEXT - over.max(0.);
    let fold = matches!(row.kind, Kind::Fold { .. });
    if let Some((when, word)) = &row.waits
        && let Some(tone) = timing(*when)
    {
        let right = if fold { CONTROL_END - 28. } else { CONTROL - 16. };
        let mut x = right;
        if !word.is_empty() {
            x = p.right(Style::Note, word, right, mid, 200., c(pal.muted, 1.)) - 8.;
        }
        p.dot(x - 8., mid, tone);
        room -= right - x + 24.;
    }
    let style = if fold {
        Style::Head
    } else if row.depth > 0 {
        Style::Text
    } else {
        Style::Nav
    };
    let found = row.kind == Kind::Found && !row.under.is_empty();
    let line = if found { mid - 9. } else { mid };
    let wide = p.measure(style, &row.label);
    let flags = row.flag.as_ref().map_or(0., |f| flag_width(p, f) + 10.);
    p.text(style, &row.label, TEXT, line, (room - flags).max(60.), c(pal.ink, share));
    if let Some(flag) = &row.flag {
        self::flag(p, flag, TEXT + wide.min((room - flags).max(60.)) + 10., line);
    }
    if found {
        let end = if row.control == Control::None { CONTROL_END } else { CONTROL - 16. };
        p.text(Style::Note, &row.under, TEXT, mid + 10., end - TEXT, c(pal.faint, 1.));
    } else if row.kind == Kind::Noted {
        p.text(Style::Note, &row.under, TEXT, y + tall - 16., CONTROL_END - TEXT, c(pal.muted, 1.));
    }
    if let Kind::Fold { open } = row.kind {
        let ink = if row.focused { c(pal.ink, 1.) } else { c(pal.muted, 1.) };
        chevron(p, row.key, open, CONTROL_END - 19., mid, 18., ink);
        if let Control::Info { text, .. } = &row.control {
            p.right(Style::Note, text, CONTROL_END - 28., mid, WIDE, c(pal.muted, 1.));
        }
        return;
    }
    control(p, row, mid, share, open);
}

fn banner(p: &mut Paint, row: &Row, y: f32) {
    let pal = pal();
    let room = CONTROL_END - TEXT;
    let mut dy = y + 4.;
    for part in p.wrapped(Style::Note, &row.label, room).into_iter().take(4) {
        p.text(Style::Note, &part, TEXT, dy + 8., room, c(pal.muted, 1.));
        dy += 18.;
    }
}

fn achievement(p: &mut Paint, row: &Row, y: f32) {
    let pal = pal();
    let trophy = matches!(row.kind, Kind::Achievement { trophy: true });
    let body = Rect::new(LEFT, y, RIGHT - LEFT, row.kind.height());
    if trophy {
        p.round(body, RADIUS_ROW, c(pal.brass, if row.focused { 0.10 } else { 0.08 }));
        p.edge(body, RADIUS_ROW, c(pal.brass, 0.55));
    }
    p.hit(body, Hit::Row(row.at));
    let x0 = TEXT + if trophy { 34. } else { 0. };
    if trophy {
        p.icon(Icon::Trophy, TEXT, y + 20., 24., c(pal.brass, 1.));
    }
    let (value, status, line, at, of, unlocked) = match &row.control {
        Control::Progress { value, status, line, at, of, unlocked, .. } => {
            (value.as_str(), status.as_str(), line.as_str(), *at, (*of).max(1), *unlocked)
        }
        _ => ("", "", "", 0, 1, false),
    };
    let mut name_room = CONTROL_END - x0;
    if let Some(flag) = &row.flag {
        let fw = flag_width(p, flag);
        self::flag(p, flag, CONTROL_END - fw, y + 18.);
        name_room -= fw + 12.;
    }
    p.text(Style::Nav, &row.label, x0, y + 18., name_room.max(80.), c(pal.ink, 1.));
    let room = CONTROL_END - x0;
    let mut dy = y + 30.;
    for part in p.wrapped(Style::Note, &row.under, room).into_iter().take(4) {
        p.text(Style::Note, &part, x0, dy + 8., room, c(pal.muted, 1.));
        dy += 16.;
    }
    let meta = y + 102.;
    let value_ink = if unlocked {
        c(if trophy { pal.brass } else { pal.teal }, 1.)
    } else if at > 0 {
        c(pal.accent_line, 1.)
    } else {
        c(pal.muted, 1.)
    };
    let value_end = p.text(Style::Step, value, x0, meta, room, value_ink);
    let status_ink = if unlocked { c(pal.ink, 1.) } else { c(pal.muted, 1.) };
    p.text(Style::Note, status, value_end + 10., meta + 0.5, (CONTROL_END - value_end - 10.).max(0.), status_ink);
    let bar = Rect::new(x0, y + 112., room, 6.);
    p.round(bar, 3., c(pal.hollow, 1.));
    let share = if of == 0 { 0. } else { (f32::from(at) / f32::from(of)).clamp(0., 1.) };
    if share > 0. {
        let full = p.at(Rect::new(bar.x, bar.y, (bar.w * share).max(4.), bar.h));
        let (a, b) = if trophy { (c(pal.brass, 1.), c(pal.copper, 1.)) } else { (lit(0.), lit(share)) };
        p.out.round_shade(full, 3. * p.s, [a, b, a, b]);
    }
    if !line.is_empty() {
        p.text(Style::Note, line, x0, y + 130., room, c(pal.muted, 1.));
    }
}

fn chevron(p: &mut Paint, key: u64, open: bool, x: f32, mid: f32, size: f32, ink: Rgba) {
    let [turn] = p.motion.glide(Part::Turn(key), [f32::from(open)], motion::KNOB);
    p.icon_turned(Icon::Down, x, mid, size, ink, turn * std::f32::consts::PI);
}

fn flag_width(p: &Paint, flag: &Flag) -> f32 {
    p.measure(Style::Caps, &flag.word) + 12.
}

fn flag(p: &mut Paint, flag: &Flag, x: f32, mid: f32) {
    let pal = pal();
    let r = Rect::new(x, mid - 9., flag_width(p, flag), 18.);
    p.round(r, RADIUS_TINY, shade(0.20));
    p.text(Style::Caps, &flag.word, x + 6., mid, r.w, c(if flag.strong { pal.brass } else { pal.muted }, 1.));
}

fn preset(p: &mut Paint, row: &Row, y: f32, [name, note]: [&str; 2], lines: &[String], buttons: &[Button], open: bool) {
    let pal = pal();
    let ink = if row.focused { c(pal.ink, 1.) } else { c(pal.muted, 1.) };
    chevron(p, row.key, open, CONTROL_END - 19., y + 40., 18., ink);
    let mut right = CONTROL_END - 34.;
    for (i, b) in buttons.iter().enumerate().rev() {
        let w = p.button_width(b);
        let r = Rect::new(right - w, y + 23., w, 34.);
        p.button(b, r, false);
        p.hit(r, Hit::Button(row.at, i));
        right -= w + 8.;
    }
    let room = right - 16. - TEXT;
    let end = p.text(Style::Title, name, TEXT, y + 28., room, c(pal.ink, 1.));
    if !note.is_empty() {
        p.text(Style::Text, note, end + 10., y + 28.5, right - 16. - end - 10., c(pal.muted, 1.));
    }
    p.text(Style::Text, p.fitting(Style::Text, lines, room), TEXT, y + 54., room, c(pal.muted, 1.));
}

fn segments(names: &[String], measure: impl Fn(&str) -> f32) -> Option<Vec<f32>> {
    segments_in(names, measure, WIDE - 6.)
}

fn segments_in(names: &[String], measure: impl Fn(&str) -> f32, room: f32) -> Option<Vec<f32>> {
    let texts: Vec<f32> = names.iter().map(|n| measure(n)).collect();
    let count = names.len() as f32;
    let even = room / count;
    if texts.iter().all(|t| t + 16. <= even) {
        return Some(vec![even; names.len()]);
    }
    let slack = (room - texts.iter().sum::<f32>()) / count;
    (slack >= 14.).then(|| texts.iter().map(|t| t + slack).collect())
}

fn filter_row(p: &mut Paint, row: &Row, y: f32) {
    let pal = pal();
    let body = Rect::new(LEFT, y, RIGHT - LEFT, row.kind.height());
    p.hit(body, Hit::Row(row.at));
    let mid = y + row.kind.height() / 2.;
    let label_room = (p.measure(Style::Nav, &row.label) + 12.).min(260.);
    let x0 = (TEXT + label_room + 12.).max(CONTROL - 140.);
    let room = (CONTROL_END - x0).max(120.);
    p.text(Style::Nav, &row.label, TEXT, mid, label_room, c(pal.ink, 1.));
    let Control::Segments { names, picked, lists } = &row.control else { return };
    if let Some(widths) = segments_in(names, |t| p.measure(Style::Step, t), room - 6.) {
        let r = Rect::new(x0, mid - 17., room, 34.);
        p.well(r);
        let starts: Vec<f32> = widths
            .iter()
            .scan(x0 + 3., |x, w| {
                let at = *x;
                *x += w;
                Some(at)
            })
            .collect();
        if let Some(k) = picked.filter(|&k| k < widths.len()) {
            let [x, w] = p.motion.glide(Part::Knob(row.key), [starts[k], widths[k]], motion::KNOB);
            p.thumb(Rect::new(x, mid - 14., w, 28.));
        }
        for (k, name) in names.iter().enumerate() {
            let ink = if Some(k) == *picked { c(pal.ink, 1.) } else { c(pal.muted, 1.) };
            p.centred(Style::Step, name, starts[k] + widths[k] / 2., mid, widths[k], ink);
            p.hit(Rect::new(starts[k], mid - 17., widths[k], 34.), Hit::Choice(row.at, k));
        }
    } else if *lists {
        let r = Rect::new(x0, mid - 18., room, 36.);
        p.well(r);
        let name = picked.and_then(|k| names.get(k)).map_or("", String::as_str);
        let style = if p.measure(Style::Text, name) > room - 50. { Style::Note } else { Style::Text };
        p.text(style, name, x0 + 14., mid, room - 50., c(pal.ink, 1.));
        chevron(p, row.key, false, CONTROL_END - 25., mid, 16., c(pal.muted, 1.));
        p.hit(r, Hit::Value(row.at));
    } else {
        let name = picked.and_then(|k| names.get(k)).map_or("", String::as_str);
        let leads = [picked.is_some_and(|k| k > 0), picked.is_none_or(|k| k + 1 < names.len())];
        let ink = c(pal.ink, 1.);
        p.icon(Icon::Previous, x0 + 6., mid, 18., ink.fade(if leads[0] { 1. } else { 0.3 }));
        p.icon(Icon::Next, CONTROL_END - 24., mid, 18., ink.fade(if leads[1] { 1. } else { 0.3 }));
        p.centred(Style::Text, name, x0 + room / 2., mid, room - 64., ink);
        p.hit(Rect::new(x0, mid - 19., 34., 38.), Hit::Less(row.at));
        p.hit(Rect::new(CONTROL_END - 34., mid - 19., 34., 38.), Hit::More(row.at));
    }
}

pub(super) fn control(p: &mut Paint, row: &Row, mid: f32, share: f32, open: bool) {
    let pal = pal();
    let at = row.at;
    let fade = p.out.fade;
    p.out.fade = fade * share;
    let value = if row.focused { c(pal.ink, 1.) } else { c(pal.muted, 1.) };
    match &row.control {
        Control::None | Control::Preset { .. } => {}
        Control::Info { text, figures } => {
            p.right(value_style(*figures), text, CONTROL_END, mid, WIDE + 120., c(pal.muted, 1.));
        }
        Control::Switch { on, word } => switch(p, row.key, *on, word, mid, value),
        Control::Segments { names, picked, lists } => match segments(names, |t| p.measure(Style::Step, t)) {
            Some(widths) => segmented(p, row, names, &widths, *picked, mid),
            None => {
                let name = picked.and_then(|k| names.get(k)).map_or("", String::as_str);
                if *lists {
                    closed_list(p, row, name, false, mid, value, open);
                } else {
                    let leads = [picked.is_some_and(|k| k > 0), picked.is_none_or(|k| k + 1 < names.len())];
                    stepper(p, at, name, false, leads, None, mid, value);
                }
            }
        },
        Control::Stepper { value: text, figures, less, more, gauge } => {
            stepper(p, at, text, *figures, [*less, *more], *gauge, mid, value);
        }
        Control::Slider { value: text, figures, at: k, last } => slider(p, at, text, *figures, *k, *last, mid, value),
        Control::List { value: text, figures } => closed_list(p, row, text, *figures, mid, value, open),
        Control::Keys { keys, at: chosen, waiting } => {
            let mut right = CONTROL_END;
            for (k, name) in keys.iter().enumerate().rev() {
                let (ink, line) = match *chosen == Some(k) {
                    true if *waiting => (c(pal.amber, 1.), c(pal.amber, 0.8)),
                    true => (c(pal.ink, 1.), c(pal.accent_line, 1.)),
                    false => (c(pal.ink, 1.), c(pal.edge_strong, 1.)),
                };
                let wide = p.cap_width(Style::Count, name, 28.);
                p.cap(Style::Count, name, right - wide, mid, 28., ink, line);
                p.hit(Rect::new(right - wide, mid - 14., wide, 28.), Hit::Choice(at, k));
                right -= wide + 6.;
            }
        }
        Control::Action { word } => {
            let wide = (p.measure(Style::Step, word) + 28.).clamp(72., WIDE + 60.);
            let r = Rect::new(CONTROL_END - wide, mid - 16., wide, 32.);
            let box_ = p.at(r);
            kit::quiet(p.out, box_, p.s);
            p.centred(Style::Step, word, r.x + wide / 2., mid, wide - 16., c(pal.ink, 1.));
            p.hit(r, Hit::Value(at));
        }
        Control::Progress { value: text, .. } => {
            p.right(Style::Text, text, CONTROL_END, mid, WIDE, value);
        }
    }
    p.out.fade = fade;
}

fn closed_list(p: &mut Paint, row: &Row, text: &str, figures: bool, mid: f32, ink: Rgba, open: bool) {
    let r = Rect::new(CONTROL, mid - 18., WIDE, 36.);
    p.well(r);
    let style = match value_style(figures) {
        Style::Text if p.measure(Style::Text, text) > WIDE - 50. => Style::Note,
        style => style,
    };
    p.text(style, text, CONTROL + 14., mid, WIDE - 50., ink);
    chevron(p, row.key, open, CONTROL_END - 27., mid, 16., ink);
    p.hit(r, Hit::Value(row.at));
}

fn switch(p: &mut Paint, key: u64, on: Option<bool>, word: &str, mid: f32, ink: Rgba) {
    let pal = pal();
    let track = Rect::new(CONTROL_END - 44., mid - 12., 44., 24.);
    let asked = [on.map_or(0.5, f32::from), f32::from(on == Some(true))];
    let [place, share] = p.motion.glide(Part::Knob(key), asked, motion::KNOB);
    p.round(track, RADIUS_CONTROL, c(pal.edge_strong, 1.));
    if share > 0. {
        let box_ = p.at(track);
        let (top, bottom) = (c(pal.accent_hover, share), c(pal.accent, share));
        p.out.round_shade(box_, RADIUS_CONTROL * p.s, [top, top, bottom, bottom]);
        if crate::overlay::design::light() {
            p.edge(track, RADIUS_CONTROL, c(pal.accent_line, 0.34 * share));
        }
    }
    let knob = Rect::new(track.x + 4. + 20. * place, mid - 8., 16., 16.);
    p.round(knob, RADIUS_TINY, c(pal.knob, 1.));
    p.right(Style::Text, word, track.x - 12., mid, WIDE - 60., ink);
}

fn segmented(p: &mut Paint, row: &Row, names: &[String], widths: &[f32], picked: Option<usize>, mid: f32) {
    let pal = pal();
    p.well(Rect::new(CONTROL, mid - 17., WIDE, 34.));
    let starts: Vec<f32> = widths
        .iter()
        .scan(CONTROL + 3., |x, w| {
            let at = *x;
            *x += w;
            Some(at)
        })
        .collect();
    if let Some(k) = picked.filter(|&k| k < widths.len()) {
        let [x, w] = p.motion.glide(Part::Knob(row.key), [starts[k], widths[k]], motion::KNOB);
        p.thumb(Rect::new(x, mid - 14., w, 28.));
    }
    for (k, name) in names.iter().enumerate() {
        let ink = if Some(k) == picked { c(pal.ink, 1.) } else { c(pal.muted, 1.) };
        p.centred(Style::Step, name, starts[k] + widths[k] / 2., mid, widths[k], ink);
        p.hit(Rect::new(starts[k], mid - 17., widths[k], 34.), Hit::Choice(row.at, k));
    }
}

#[allow(clippy::too_many_arguments)]
fn stepper(
    p: &mut Paint,
    row: usize,
    text: &str,
    figures: bool,
    [less, more]: [bool; 2],
    gauge: Option<(usize, usize)>,
    mid: f32,
    ink: Rgba,
) {
    for (icon, x, live) in [(Icon::Previous, CONTROL + 6., less), (Icon::Next, CONTROL_END - 24., more)] {
        p.icon(icon, x, mid, 18., ink.fade(if live { 1. } else { 0.3 }));
    }
    p.hit(Rect::new(CONTROL + 34., mid - 19., WIDE - 68., 38.), Hit::Value(row));
    p.hit(Rect::new(CONTROL, mid - 19., 34., 38.), Hit::Less(row));
    p.hit(Rect::new(CONTROL_END - 34., mid - 19., 34., 38.), Hit::More(row));
    let centre = CONTROL + WIDE / 2.;
    let style = match value_style(figures) {
        Style::Text if p.measure(Style::Text, text) > WIDE - 68. => Style::Note,
        style => style,
    };
    p.centred(style, text, centre, if gauge.is_some() { mid - 4. } else { mid }, WIDE - 64., ink);
    if let Some((lit, all)) = gauge {
        self::gauge(p, centre, mid + 11., lit, all);
    }
}

fn gauge(p: &mut Paint, centre: f32, y: f32, on: usize, all: usize) {
    let rest = c(pal().ink, 0.16);
    if all <= DASHES {
        let wide = all as f32 * (DASH + DASH_GAP) - DASH_GAP;
        for k in 0..all {
            let r = Rect::new(centre - wide / 2. + k as f32 * (DASH + DASH_GAP), y, DASH, 3.);
            let color = if k < on { lit(k as f32 / (all - 1).max(1) as f32) } else { rest };
            p.round(r, 1., color);
        }
        return;
    }
    let r = Rect::new(centre - BAR / 2., y, BAR, 3.);
    p.round(r, 1., rest);
    if on > 0 {
        let share = on as f32 / all as f32;
        let full = p.at(Rect::new(r.x, r.y, (BAR * share).max(4.), 3.));
        let (a, b) = (lit(0.), lit(share));
        p.out.round_shade(full, p.s, [a, b, a, b]);
    }
}

fn value_style(figures: bool) -> Style {
    if figures { Style::Row } else { Style::Text }
}

#[allow(clippy::too_many_arguments)]
fn slider(p: &mut Paint, row: usize, text: &str, figures: bool, at: usize, last: usize, mid: f32, ink: Rgba) {
    let pal = pal();
    p.right(value_style(figures), text, CONTROL + SLIDER_VALUE, mid, 200., ink);
    let track = Rect::new(CONTROL + 74., mid - 2., WIDE - 74., 4.);
    p.round(track, 2., c(pal.edge_strong, 1.));
    let share = at as f32 / last.max(1) as f32;
    let knob = track.x + (track.w - 16.) * share;
    let full = p.at(Rect::new(track.x, track.y, knob + 8. - track.x, 4.));
    let (a, b) = (lit(0.), lit(share));
    p.out.round_shade(full, 2. * p.s, [a, b, a, b]);
    p.round(Rect::new(knob, mid - 8., 16., 16.), RADIUS_TINY, c(pal.ink, 1.));
    p.zone(Rect::new(track.x, mid - 17., track.w, 34.), Zone::Track(row));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(t: &str) -> f32 {
        t.chars().count() as f32 * 8.
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|&s| s.to_owned()).collect()
    }

    #[test]
    fn short_words_share_the_control_evenly() {
        let w = segments(&names(&["On", "Off"]), wide).expect("fits");
        assert_eq!(w, [113., 113.]);
    }

    #[test]
    fn a_long_word_takes_more_room_than_the_others() {
        let w = segments(&names(&["Automatic", "On", "Off"]), wide).expect("fits");
        assert!(w[0] > w[1] && (w.iter().sum::<f32>() - 226.).abs() < 0.01);
    }

    #[test]
    fn words_that_do_not_fit_are_not_cut_in_segments() {
        assert!(segments(&names(&["Sonne und Lampen", "Nur die Sonne", "Aus"]), wide).is_none());
    }
}
