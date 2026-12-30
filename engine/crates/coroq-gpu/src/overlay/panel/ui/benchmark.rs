// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::overlay::bench::{self, Ask, Look, Phase, Results, Said};
use crate::overlay::design;

pub(in crate::overlay) const UNIT: [f32; 2] = [simple::WIDTH, 151.0];

const OPACITY: f32 = 0.88;
const OPACITY_LEAST: f32 = 0.8;
const SIDE: f32 = 18.0;
const LINE: f32 = 16.0;
const WORDS: f32 = 4.0;
const GAP: f32 = 9.0;
const BAR: f32 = 5.0;
const WORD: f32 = 14.0;
const UNDER: f32 = 18.0;
const TRAVEL: f32 = 8.0;

pub(in crate::overlay) struct Run<'a> {
    pub look: Option<&'a Look>,
    pub said: &'a Said,
}

pub(super) fn opacity(player: f32) -> f32 {
    player.max(OPACITY_LEAST)
}

struct Left {
    before: String,
    time: String,
    after: String,
}

impl Left {
    fn of(look: &Look, said: &Said) -> Option<Left> {
        let seconds = look.left.filter(|&seconds| seconds >= 1.0)?;
        let (before, after) = said.left.split_once("{0}").unwrap_or_default();
        Some(Left { before: before.to_owned(), time: bench::clock(seconds), after: after.to_owned() })
    }

    fn width(&self, pen: &Pen) -> f32 {
        pen.width(Style::Label, &self.before) + pen.width(Style::Count, &self.time) + pen.width(Style::Label, &self.after)
    }

    fn draw(&self, pen: &mut Pen, x: f32, base: f32) {
        let x = pen.text(Style::Label, x, base, &self.before, pen.inks.faint);
        let x = pen.text(Style::Count, x, base, &self.time, pen.inks.ink);
        pen.text(Style::Label, x, base, &self.after, pen.inks.faint);
    }
}

impl Look {
    fn measures(&self) -> bool {
        matches!(self.phase, Phase::Flight | Phase::Night) && !self.warmup_pass && self.asked.is_none()
    }

    fn words(&self) -> (String, Vec<String>) {
        let said = &self.said;
        let measured = !self.warmup_pass;
        let phase = match self.phase {
            Phase::Loading if measured => &said.loading,
            Phase::Flight | Phase::Night if measured => &said.title,
            Phase::Done => &said.done,
            _ => &said.warmup,
        };
        let mut rest = Vec::new();
        let place = match (&self.place, self.phase) {
            (Some(place), Phase::Flight | Phase::Night) if measured => {
                let of_hour = if self.phase == Phase::Night { &said.night } else { &said.day };
                if place.day_then_night { of_hour.replace("{0}", &place.name) } else { place.name.clone() }
            }
            (Some(place), _) => {
                rest.push(phase.clone());
                place.name.clone()
            }
            (None, _) => phase.clone(),
        };
        let of = |text: &str, n: usize, all: usize| text.replace("{0}", &n.to_string()).replace("{1}", &all.to_string());
        if self.rounds > 1 && self.round >= 1 && measured {
            rest.push(of(&said.run, self.round, self.rounds));
        }
        if self.configs > 1 && self.config >= 1 {
            rest.push(of(&said.config, self.config, self.configs));
        }
        (place, rest)
    }

    fn request(&self) -> Option<&str> {
        let said = &self.said;
        Some(match self.asked? {
            Ask::Camera => &said.camera,
            Ask::FirstScreens => &said.first_screens,
            Ask::Dialog => &said.dialog,
            Ask::Other => &said.waiting,
        })
    }
}

impl Run<'_> {
    pub(super) fn asked(&self) -> Option<Note> {
        Some(Note { warning: true, text: self.look?.request()?.to_owned() })
    }

    pub(super) fn header(&self, pen: &mut Pen, left: f32, right: f32, top: f32) -> f32 {
        let s = pen.s;
        let (place, rest) = self.look.map_or_else(|| (self.said.loading.clone(), Vec::new()), Look::words);
        let (base, small) = (pen.base(Style::Step, top, LINE), pen.base(Style::Label, top, LINE));
        let mut room = right;
        if let Some(time) = self.look.and_then(|look| Left::of(look, self.said)) {
            let x = right - time.width(pen);
            time.draw(pen, x, small);
            room = x - WORD * s;
        }
        let place = figures::fit(pen.font, Style::Step, &place, room - left);
        let mut x = pen.text(Style::Step, left, base, &place, pen.inks.ink) + WORD * s;
        for text in &rest {
            if x + pen.width(Style::Label, text) > room {
                break;
            }
            x = pen.text(Style::Label, x, small, text, pen.inks.muted) + WORD * s;
        }
        let y = top + (LINE + GAP) * s;
        progress(pen, self.look, left, right, y);
        y + (BAR + UNDER) * s
    }
}

fn progress(pen: &mut Pen, look: Option<&Look>, left: f32, right: f32, top: f32) {
    let r = Rect::new(left.round(), top.round(), (right - left).round(), (BAR * pen.s).round());
    figures::bar(pen.out, r, look.map_or(0.0, |look| look.progress), ink(pen.inks.copper, 1.0), pen.bare);
}

pub(in crate::overlay) fn card(out: &mut DrawList, font: &Font, look: &Look, size: [u32; 2], place: Place, flow_shown: bool) -> Rect {
    let s = font.scale;
    let start = out.verts.len();
    let bare = look.results.is_none() && look.measures();
    out.fade = look.card;
    let height = design::night(bare, || {
        let mut pen = Pen { out, font, inks: figures::inks_on(bare), s, bare };
        match &look.results {
            Some(results) => ended(&mut pen, look, results, flow_shown),
            None if bare => measuring(&mut pen, look),
            None => running(&mut pen, look),
        }
    });
    let r = place.rect([simple::WIDTH * s, height], size, s, (1.0 - look.card) * TRAVEL * s);
    out.shift(start, r.x, r.y);
    if bare {
        out.outline_glyphs(start, s);
    } else {
        kit::pane(out, start, r, RADIUS, s, OPACITY);
    }
    out.fade = 1.0;
    r
}

fn measuring(pen: &mut Pen, look: &Look) -> f32 {
    let s = pen.s;
    let (left, top) = (SIDE * s, SIDE * s);
    figures::dot(pen.out, left, top, s, ink(pen.inks.flame, 1.0), true);
    if let Some(time) = Left::of(look, &look.said) {
        time.draw(pen, left + figures::note_indent(s), pen.base(Style::Label, top, LINE));
    }
    (LINE + 2.0 * SIDE) * s
}

fn running(pen: &mut Pen, look: &Look) -> f32 {
    let s = pen.s;
    let (left, right, top) = (SIDE * s, (simple::WIDTH - SIDE) * s, SIDE * s);
    let from = left + figures::note_indent(s);
    let asked = look.request();
    let dot = if asked.is_some() { pen.inks.amber } else { pen.inks.flame };
    figures::dot(pen.out, left, top, s, ink(dot, 1.0), false);
    pen.text(Style::Step, from, pen.base(Style::Step, top, LINE), &look.said.title, pen.inks.ink);
    if let Some(time) = Left::of(look, &look.said) {
        let (x, base) = (right - time.width(pen), pen.base(Style::Label, top, LINE));
        time.draw(pen, x, base);
    }
    let mut y = top + (LINE + WORDS) * s;
    let (place, rest) = look.words();
    let base = pen.base(Style::Label, y, LINE);
    let place = figures::fit(pen.font, Style::Label, &place, right - from);
    let mut x = pen.text(Style::Label, from, base, &place, pen.inks.muted) + WORD * s;
    for text in &rest {
        if x + pen.width(Style::Label, text) > right {
            break;
        }
        x = pen.text(Style::Label, x, base, text, pen.inks.faint) + WORD * s;
    }
    y += (LINE + GAP) * s;
    progress(pen, Some(look), left, right, y);
    y += BAR * s;
    if let Some(text) = asked {
        y += GAP * s;
        for line in figures::lines(pen.font, Style::Label, text, right - left, NOTE_LINES) {
            pen.text(Style::Label, left, pen.base(Style::Label, y, LINE), &line, pen.inks.ink);
            y += LINE * s;
        }
    }
    y + SIDE * s
}

fn ended(pen: &mut Pen, look: &Look, results: &Results, flow_shown: bool) -> f32 {
    let s = pen.s;
    let (left, right, mut y) = (SIDE * s, (simple::WIDTH - SIDE) * s, SIDE * s);
    let said = &look.said;
    if let Some(all) = results.overall {
        let low = all.low1.map(|low| whole(low as f32));
        let number = whole(all.fps as f32);
        let rendered = if all.generated { said.rendered.as_str() } else { "" };
        let flow = all.flow.filter(|_| flow_shown).map(|flow| flow.round() as u32).filter(|&flow| flow > 0);
        let kind = flow.map_or(rendered.to_owned(), |flow| {
            let [open, close] = if rendered.is_empty() { [String::new(), String::new()] } else { [format!("{rendered} ("), ")".to_owned()] };
            let room = right - simple::unit_end(pen, &number, &said.fps, left) - pen.width(Style::Label, &format!("{open}{close}"));
            format!("{open}{}{close}", pen.flow_said([&said.flow[0], &said.flow[1]], flow, room))
        });
        let low = low.as_deref().map(|low| [said.low.as_str(), low, ""]);
        y = simple::large(pen, &number, [&said.fps, &kind], low, [left, right], y) + UNDER * s;
    }
    let (text, dot) = if results.complete { (&said.saved, design::pal().ok) } else { (&said.incomplete, pen.inks.amber) };
    let lines = figures::note_lines(pen.font, text, right - left, NOTE_LINES);
    figures::note(pen.out, pen.font, left, y, &lines, ink(dot, 1.0), ink(pen.inks.ink, 1.0), false) + SIDE * s
}

#[cfg(test)]
mod tests {
    use super::super::super::draw::HALO;
    use super::super::tests::{glyphs, languages};
    use super::*;
    use crate::overlay::bench::given::{Stage, look};
    use crate::overlay::bench::said_with;
    use crate::overlay::panel::words::{LOCALES, text};
    use std::sync::Arc;

    fn given(stage: Stage, code: &str) -> Look {
        look(stage, said_with(|key| text(code, key)), "Downtown")
    }

    #[test]
    fn every_word_stays_inside_the_card_in_every_language() {
        for scale in [1.0, 2.0] {
            for (font, codes) in languages(scale) {
                for code in codes {
                    for stage in Stage::ALL {
                        let mut out = DrawList::new();
                        let r = card(&mut out, &font, &given(stage, code), [1920, 1080], Place::Corner(0), true);
                        let side = (SIDE - 2.0) * scale;
                        for g in glyphs(&out) {
                            let inside = g.x >= r.x + side && g.right() <= r.right() - side && g.y > r.y && g.bottom() < r.bottom();
                            assert!(inside, "{code} {stage:?} x{scale}: {g:?} in {r:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn only_the_dot_and_the_time_left_stay_while_it_measures() {
        for (font, codes) in languages(1.0) {
            for code in codes {
                let look = given(Stage::Measure, code);
                let mut out = DrawList::new();
                card(&mut out, &font, &look, [1920, 1080], Place::Corner(0), true);
                let written = look.said.left.replace("{0}", "9:43");
                assert!(out.panes.is_empty(), "{code}");
                let letters = written.chars().filter(|c| !c.is_whitespace()).count();
                assert_eq!(glyphs(&out).len(), letters, "{code}: {written}");
                assert_eq!(out.verts.iter().filter(|v| v.mode & 255 == HALO).count(), 4 * letters, "{code}: {written}");
            }
        }
    }

    #[test]
    fn the_end_of_a_run_names_the_extra_frames_only_where_they_are_wanted() {
        for (font, codes) in languages(1.0) {
            for code in codes {
                let letters = |stage: Stage, flow_shown: bool, named: bool| {
                    let mut look = given(stage, code);
                    if !named {
                        look.said.flow = Default::default();
                    }
                    let mut out = DrawList::new();
                    card(&mut out, &font, &look, [1920, 1080], Place::Corner(0), flow_shown);
                    glyphs(&out).len()
                };
                for stage in [Stage::Flow, Stage::Generated] {
                    assert_eq!(letters(stage, false, true), letters(stage, false, false), "{code} {stage:?}");
                }
                assert!(letters(Stage::Flow, true, true) >= letters(Stage::Flow, false, true) + 4, "{code}");
                assert_eq!(letters(Stage::Flow, false, true), letters(Stage::Ended, true, true), "{code}");
            }
        }
    }

    #[test]
    fn the_end_of_a_run_gives_the_rate_over_all_its_frames() {
        for (font, codes) in languages(1.0) {
            for code in codes {
                let letters = |mean: Option<f64>| {
                    let mut look = given(Stage::Ended, code);
                    look.results.as_mut().unwrap().fps_of_zones = mean;
                    let mut out = DrawList::new();
                    card(&mut out, &font, &look, [1920, 1080], Place::Corner(0), true);
                    glyphs(&out).len()
                };
                assert_eq!(letters(Some(101.4)), letters(None), "{code}");
            }
        }
    }

    #[test]
    fn the_place_is_said_in_words() {
        for (code, _) in LOCALES {
            let [mut measured, warm_up] = [Stage::Measure, Stage::WarmUp].map(|stage| given(stage, code));
            let day = measured.words();
            measured.phase = Phase::Night;
            let night = measured.words();
            assert!(day.0.starts_with("Downtown") && night.0.starts_with("Downtown") && day.0 != night.0, "{code}");
            assert_eq!(warm_up.words(), ("Downtown".to_owned(), vec![warm_up.said.warmup.clone(), day.1[0].clone()]));
            assert!(!day.1[0].contains(['/', '{']), "{code}: {}", day.1[0]);
            measured.place = Some(Arc::new(bench::Place { name: "Atlantic, 22:00".to_owned(), day_then_night: false }));
            assert_eq!(measured.words(), ("Atlantic, 22:00".to_owned(), night.1.clone()), "{code}: the hour that does not change");
        }
    }

    #[test]
    fn a_question_to_the_player_brings_the_card_back() {
        let mut look = given(Stage::Measure, "en");
        assert!(look.measures());
        look.asked = Some(Ask::Dialog);
        assert!(!look.measures());
        assert_eq!(look.request(), Some(look.said.dialog.as_str()));
        look.asked = None;
        look.warmup_pass = true;
        assert!(!look.measures());
    }

    #[test]
    fn every_language_has_every_word_of_the_benchmark() {
        let asked = std::cell::RefCell::new(Vec::new());
        said_with(|key| {
            asked.borrow_mut().push(key.to_owned());
            String::new()
        });
        for (code, _) in LOCALES {
            for key in asked.borrow().iter() {
                assert!(!text(code, key).is_empty(), "{code}: {key}");
            }
        }
    }
}
