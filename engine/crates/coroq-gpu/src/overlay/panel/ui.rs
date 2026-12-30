// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod advanced;
pub(super) mod band;
pub(in crate::overlay) mod benchmark;
#[cfg(feature = "menu-captures")]
pub(in crate::overlay) mod capture;
mod rate;
mod simple;

use super::super::design::Tone;
use super::super::figures::{self, Guide, Inks};
use super::super::kit::{self, ink};
use super::super::menu::font::{Font, Mark, Style};
use super::draw::{DrawList, Rect, Rgba};
use super::facts::{self, Beside, Foot, Level, Note, Part, Rate, Room};
use super::system::{Info, Sample};
use super::words::{flow_words, short, Words};

pub(super) const MARGIN: f32 = 18.0;
pub(super) const FIRST_UNITS: [[f32; 2]; 4] = [[simple::WIDTH, 276.0], [900.0, 54.0], [advanced::WIDTH, 397.0], rate::FIRST];
const SLIDE: f32 = 6.0;
pub(super) const BARE_UNDER: f32 = 0.5;
const RADIUS: f32 = 20.0;
const UNIT_GAP: f32 = 4.0;
const WORD_GAP: f32 = 5.0;
const NOTE_LINES: usize = 3;
const NOTE_APART: f32 = 6.0;
const CALM: f32 = 0.8;
const FOOT_GAP: f32 = 18.0;
const FOOT_LINE: f32 = 14.0;

const THIRTY: Guide = Guide { ms: 1000.0 / 30.0, label: "30" };
const SIXTY: Guide = Guide { ms: 1000.0 / 60.0, label: "60" };
const FAST: Guide = Guide { ms: 1000.0 / 120.0, label: "120" };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Simple,
    Band,
    Advanced,
    Rate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::overlay) enum Place {
    Corner(usize),
    TopCentre,
    BottomCentre,
    Foot([i32; 2]),
}

impl Place {
    pub(in crate::overlay) fn of(n: usize) -> Place {
        match n {
            4 => Place::TopCentre,
            5 => Place::BottomCentre,
            n => Place::Corner(n.min(3)),
        }
    }

    pub(in crate::overlay) fn centred(self) -> bool {
        matches!(self, Place::TopCentre | Place::BottomCentre)
    }

    pub(in crate::overlay) fn low(self) -> bool {
        match self {
            Place::Corner(n) => n & 2 != 0,
            Place::TopCentre => false,
            Place::BottomCentre | Place::Foot(_) => true,
        }
    }

    pub(in crate::overlay) fn rect(self, size: [f32; 2], screen: [u32; 2], s: f32, slide: f32) -> Rect {
        let ([width, height], [screen_width, screen_height]) = (size.map(f32::round), screen.map(|v| v as f32));
        if let Place::Foot([left, bottom]) = self {
            return Rect::new(left as f32, bottom as f32 - height, width, height);
        }
        let margin = MARGIN * s;
        let x = match self {
            Place::Corner(n) if n & 1 != 0 => screen_width - margin - width,
            Place::Corner(_) => margin,
            Place::TopCentre | Place::BottomCentre | Place::Foot(_) => (screen_width - width) / 2.0,
        };
        let y = if self.low() { screen_height - margin - height + slide } else { margin - slide };
        Rect::new(x.round(), y.round(), width, height)
    }
}

pub(in crate::overlay) struct Inputs<'a> {
    pub font: &'a Font,
    pub sample: &'a Sample,
    pub info: Option<&'a Info>,
    pub size: [u32; 2],
    pub view: View,
    pub hidden: u8,
    pub large_rendered: bool,
    pub fast: bool,
    pub key: bool,
    pub opacity: f32,
    pub place: Place,
    pub run: Option<benchmark::Run<'a>>,
    pub widest: &'a band::Widest,
    pub ease: f32,
    pub fade: f32,
}

impl Inputs<'_> {
    fn words(&self) -> &Words {
        &self.sample.words
    }

    fn shows(&self, section: u8) -> bool {
        self.hidden & (1 << section) == 0
    }

    fn notes(&self) -> Vec<Note> {
        let note = if self.view == View::Advanced { facts::note } else { facts::note_left };
        let passing = self.run.as_ref().and_then(benchmark::Run::asked).or_else(|| note(self.sample));
        [passing, facts::session_note(self.sample)].into_iter().flatten().collect()
    }
}

#[derive(Clone, Debug)]
pub(in crate::overlay) struct GraphAt {
    pub rect: Rect,
    pub guides: Vec<Guide<'static>>,
    pub bare: bool,
}

struct Pen<'a> {
    out: &'a mut DrawList,
    font: &'a Font,
    inks: &'static Inks,
    s: f32,
    bare: bool,
}

impl Pen<'_> {
    fn base(&self, style: Style, top: f32, line: f32) -> f32 {
        figures::base_in(self.font, style, top, line * self.s)
    }

    fn width(&self, style: Style, text: &str) -> f32 {
        self.font.measure(style, text, 0.0)
    }

    fn text(&mut self, style: Style, x: f32, base: f32, text: &str, tone: Tone) -> f32 {
        self.out.text(self.font, style, x, base, text, ink(tone, 1.0), 0.0)
    }

    fn text_right(&mut self, style: Style, right: f32, base: f32, text: &str, tone: Tone) -> f32 {
        self.out.text_right(self.font, style, right, base, text, ink(tone, 1.0), 0.0)
    }

    fn with_unit_width(&self, style: Style, value: &str, unit: &str) -> f32 {
        let unit = if unit.is_empty() { 0.0 } else { UNIT_GAP * self.s + self.width(Style::Label, unit) };
        self.width(style, value) + unit
    }

    fn with_unit(&mut self, style: Style, x: f32, base: f32, value: &str, unit: &str, tone: Tone) -> f32 {
        let end = self.text(style, x, base, value, tone);
        if unit.is_empty() { end } else { self.text(Style::Label, end + UNIT_GAP * self.s, base, unit, self.inks.faint) }
    }

    fn beside(&mut self, w: &Words, what: Beside, [x, right]: [f32; 2], base: f32) -> f32 {
        let ink = self.inks.ink;
        match what {
            Beside::Limit(rate) | Beside::Refresh(rate) => {
                let word = what.limit(w).map_or("", |(word, _)| word);
                let word = self.text(Style::Label, x, base, word, self.inks.faint);
                self.text(Style::Count, word + WORD_GAP * self.s, base, &rate.to_string(), ink)
            }
            Beside::Frame(ms) => self.with_unit(Style::Count, x, base, &w.number(ms, 1), &w.units.ms, ink),
            Beside::Extra(rates) => self.game_and_flow(w, rates, [x, right], base),
            Beside::Rendered(rate) => self.with_unit(Style::Count, x, base, &whole(rate), &w.rendered, ink),
            Beside::Displayed(rate) => self.with_unit(Style::Count, x, base, &whole(rate), &w.displayed, ink),
        }
    }

    fn game_and_flow(&mut self, w: &Words, rates: [u32; 2], [x, right]: [f32; 2], base: f32) -> f32 {
        let ([game, flow], gap, ink) = (rates.map(|rate| rate.to_string()), UNIT_GAP * self.s, self.inks.ink);
        let end = |[of_game, of_flow]: [&str; 2]| {
            let plus = self.width(Style::Label, "+") + 2.0 * gap;
            x + self.with_unit_width(Style::Count, &game, of_game) + plus + self.with_unit_width(Style::Count, &flow, of_flow)
        };
        let least = short(&w.extra.name);
        let names = [[w.extra.game.as_str(), &w.extra.name], ["", &w.extra.name], ["", least]];
        let Some([of_game, of_flow]) = names.into_iter().find(|&names| end(names) <= right) else {
            return self.with_unit(Style::Count, x, base, &flow, least, ink);
        };
        let game = self.with_unit(Style::Count, x, base, &game, of_game, ink);
        let x = self.text(Style::Label, game + gap, base, "+", self.inks.faint) + gap;
        self.with_unit(Style::Count, x, base, &flow, of_flow, ink)
    }

    fn flow_said(&self, names: [&str; 2], flow: u32, room: f32) -> String {
        let [.., least] = flow_words(names, flow);
        flow_words(names, flow).into_iter().find(|said| self.width(Style::Label, said) <= room).unwrap_or(least)
    }

    fn flow_above(&self, rate: &Rate, w: &Words, room: f32) -> Option<String> {
        rate.flow_above().map(|flow| self.flow_said(w.extra.names(), flow, room))
    }

    fn second_of(&self, rate: &Rate, w: &Words, style: Style, room: f32) -> Option<(String, String)> {
        let (number, word) = second_of(rate, w)?;
        let Some(flow) = rate.flow_below() else { return Some((number, word)) };
        let taken = figures::hero_width(self.font, style, &number) + WORD_GAP * self.s;
        let room = room - taken - self.width(Style::Label, &format!("{word} ()"));
        let word = format!("{word} ({})", self.flow_said(w.extra.names(), flow, room));
        Some((number, word))
    }

    fn corner_sign(&mut self, i: &Inputs, right: f32, top: f32) {
        if i.key && !i.words().key.is_empty() {
            figures::key(self.out, self.font, right, top, &i.words().key, self.bare);
        } else if i.run.is_none() {
            let mark = *self.font.mark(Mark::Corner);
            self.out.mark(self.font, Mark::Corner, right - mark.width as f32, top, ink(self.inks.copper, 1.0));
        }
    }

    fn notes(&mut self, notes: &[Note], x: f32, top: f32, width: f32) -> f32 {
        let mut y = top;
        for (at, note) in notes.iter().enumerate() {
            let dot = if note.warning { self.inks.amber } else { self.inks.copper };
            let lines = figures::note_lines(self.font, &note.text, width, NOTE_LINES);
            let from = if at == 0 { y } else { y + NOTE_APART * self.s };
            y = figures::note(self.out, self.font, x, from, &lines, ink(dot, 1.0), ink(self.inks.ink, 1.0), self.bare);
        }
        y
    }

    fn foot(&mut self, foot: &Foot, played: &str, left: f32, right: f32, top: f32) -> f32 {
        let s = self.s;
        let (gap, bright, plain) = (FOOT_GAP * s, self.inks.ink, self.inks.muted);
        if !self.bare {
            self.out.rect(Rect::new(left, top.round(), right - left, s.round().max(1.0)), ink(self.inks.track, 1.0));
        }
        let line = top + FOOT_LINE * s;
        let base = self.base(Style::Fine, line, 14.0);
        let mark = *self.font.mark(Mark::Small);
        let middle = line + (14.0 * s - mark.height as f32) / 2.0;
        self.out.mark(self.font, Mark::Small, left, middle.round(), ink(self.inks.copper, 1.0));
        let name = self.text(Style::Fine, left + mark.advance + 9.0 * s, base, "Indica", bright);
        let mut x = self.text(Style::Fine, name + 5.0 * s, base, &foot.release, plain);
        let mut end = self.text_right(Style::Fine, right, base, played, plain);
        for part in &foot.about {
            if x + 2.0 * gap + self.width(Style::Fine, part) > end {
                break;
            }
            x = self.text(Style::Fine, x + gap, base, part, plain);
        }
        for part in foot.machine.iter().rev() {
            if x + 2.0 * gap + self.width(Style::Fine, part) > end {
                break;
            }
            end = self.text_right(Style::Fine, end - gap, base, part, plain);
        }
        line + 14.0 * s
    }

    fn held_tone(&self, part: Part, held: Option<Part>) -> Tone {
        if held == Some(part) { self.inks.flame } else { self.inks.ink }
    }

    fn room_tones(&self, room: &Room) -> [Tone; 2] {
        match room.level {
            Level::Fine => [self.inks.copper, self.inks.ink],
            Level::High => [self.inks.amber; 2],
            Level::Full => [self.inks.danger; 2],
        }
    }
}

fn whole(rate: f32) -> String {
    format!("{:.0}", rate.max(0.0))
}

fn second_of(rate: &Rate, w: &Words) -> Option<(String, String)> {
    match rate.other? {
        Beside::Rendered(v) => Some((whole(v), w.rendered.clone())),
        Beside::Displayed(v) => Some((whole(v), w.displayed.clone())),
        Beside::Limit(_) | Beside::Refresh(_) | Beside::Extra(_) | Beside::Frame(_) => None,
    }
}

pub(in crate::overlay) fn corner(out: &mut DrawList, i: &Inputs) -> (Rect, Option<GraphAt>) {
    let s = i.font.scale;
    let start = out.verts.len();
    out.fade = i.fade;
    let opacity = if i.run.is_some() { benchmark::opacity(i.opacity) } else { i.opacity };
    let bare = opacity < BARE_UNDER;
    let mut pen = Pen { out, font: i.font, inks: figures::inks_on(bare), s, bare };
    let (size, graph) = match i.view {
        View::Simple => simple::draw(&mut pen, i),
        View::Band => band::draw(&mut pen, i),
        View::Advanced => advanced::draw(&mut pen, i),
        View::Rate => rate::draw(&mut pen, i),
    };
    let r = i.place.rect(size, i.size, s, (1.0 - i.ease) * SLIDE * s);
    out.shift(start, r.x, r.y);
    if bare {
        out.outline_glyphs(start, s);
    }
    if opacity > 0.0 {
        let pane = if matches!(i.place, Place::Foot(_)) { kit::inlay } else { kit::pane };
        pane(out, start, r, if i.view == View::Band { band::RADIUS } else { RADIUS }, s, opacity);
    }
    out.fade = 1.0;
    let graph = graph.map(|at| GraphAt { rect: Rect::new(at.rect.x + r.x, at.rect.y + r.y, at.rect.w, at.rect.h), ..at });
    (r, graph)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::draw::{GLYPH, PIECE};
    use super::super::extra::Extra;
    use super::super::given::{self, State};
    use super::super::words::LOCALES;
    use super::*;
    use crate::host::Slower;
    use crate::overlay::latency::Latency;
    use crate::overlay::menu::font;
    use crate::presentation::window::Script;

    const VIEWS: [(View, f32); 4] = [(View::Simple, 18.0), (View::Band, 22.0), (View::Advanced, 24.0), (View::Rate, 16.0)];

    pub(super) fn languages(scale: f32) -> Vec<(Font, Vec<&'static str>)> {
        [Script::Latin, Script::Cyrillic, Script::Chinese]
            .into_iter()
            .map(|script| {
                let of = |code: &str| match code {
                    "ru" => Script::Cyrillic,
                    "zh-CN" => Script::Chinese,
                    _ => Script::Latin,
                };
                let codes = LOCALES.into_iter().map(|(code, _)| code).filter(|code| of(code) == script).collect();
                (font::build(scale, script, font::Set::Panel).unwrap(), codes)
            })
            .collect()
    }

    pub(super) fn inputs<'a>(font: &'a Font, sample: &'a Sample, view: View, widest: &'a band::Widest) -> Inputs<'a> {
        Inputs {
            font,
            sample,
            info: None,
            size: [3840, 2160],
            view,
            hidden: 0,
            large_rendered: false,
            fast: false,
            key: false,
            opacity: 0.88,
            place: Place::Corner(0),
            run: None,
            widest,
            ease: 1.0,
            fade: 1.0,
        }
    }

    fn drawn(font: &Font, code: &str, state: State, view: View, change: impl FnOnce(&mut Inputs)) -> (DrawList, Rect) {
        let sample = given::sample(state, Words::in_language(code));
        let (info, widest) = (given::info(state), band::Widest::default());
        let mut input = Inputs { info: Some(&info), ..inputs(font, &sample, view, &widest) };
        change(&mut input);
        let mut out = DrawList::new();
        let (rect, _) = corner(&mut out, &input);
        (out, rect)
    }

    pub(super) fn glyphs(out: &DrawList) -> Vec<Rect> {
        out.verts
            .chunks_exact(4)
            .filter(|quad| quad[0].mode & 255 == GLYPH)
            .map(|quad| {
                let ([x, y], [right, bottom]) = (quad[0].pos, quad[3].pos);
                Rect::new(x, y, right - x, bottom - y)
            })
            .collect()
    }

    #[test]
    fn every_word_stays_inside_the_glass_in_every_language() {
        for scale in [1.0, 2.0] {
            for (font, codes) in languages(scale) {
                for code in codes {
                    for state in State::ALL {
                        for (view, side) in VIEWS {
                            for (key, large_rendered) in [(false, false), (true, true)] {
                                let (out, r) = drawn(&font, code, state, view, |i| (i.key, i.large_rendered) = (key, large_rendered));
                                let side = (side - 2.0) * scale;
                                for g in glyphs(&out) {
                                    let inside = g.x >= r.x + side && g.right() <= r.right() - side && g.y > r.y && g.bottom() < r.bottom();
                                    assert!(inside, "{code} {state:?} {view:?} x{scale}: {g:?} in {r:?}");
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_passing_note_leaves_the_one_of_the_session_its_place() {
        for (font, codes) in languages(1.0) {
            for code in codes {
                let lost = [(true, true), (false, true), (false, false)].map(|(flow, shaders)| Slower::AfterALoss { flow, shaders });
                for slower in [Slower::Traced].into_iter().chain(lost) {
                    let quiet = given::sample(State::Limit, Words::in_language(code));
                    let one = Sample { slower: Some(slower), ..quiet.clone() };
                    let two = Sample { making: Some(12), ..one.clone() };
                    for (view, side) in [(View::Simple, 16.0), (View::Band, 16.0), (View::Advanced, 22.0)] {
                        let [quiet, one, two] = [&quiet, &one, &two].map(|sample| {
                            let (mut out, widest) = (DrawList::new(), band::Widest::default());
                            let (r, _) = corner(&mut out, &inputs(&font, sample, view, &widest));
                            apart(&out, &format!("{code} {slower:?} {view:?}"));
                            let inside = |g: &Rect| g.right() <= r.right() - side && g.bottom() < r.bottom();
                            assert!(glyphs(&out).iter().all(inside), "{code} {slower:?} {view:?}");
                            (glyphs(&out).len(), r.h)
                        });
                        assert!(quiet.0 < one.0 && one.0 < two.0, "{code} {slower:?} {view:?}: both are written");
                        assert!(quiet.1 < one.1 && one.1 < two.1, "{code} {slower:?} {view:?}: each has its lines");
                    }
                }
            }
        }
    }

    #[test]
    fn no_word_is_written_over_another() {
        for (font, codes) in languages(1.0) {
            for code in codes {
                for state in State::ALL {
                    for ((view, _), large_rendered) in VIEWS.into_iter().flat_map(|view| [(view, false), (view, true)]) {
                        let (out, _) = drawn(&font, code, state, view, |i| (i.key, i.large_rendered) = (true, large_rendered));
                        apart(&out, &format!("{code} {state:?} {view:?} {large_rendered}"));
                    }
                }
            }
        }
    }

    fn apart(out: &DrawList, said: &str) {
        let all = glyphs(out);
        for (at, a) in all.iter().enumerate() {
            for b in &all[at + 1..] {
                let w = a.right().min(b.right()) - a.x.max(b.x);
                let h = a.bottom().min(b.bottom()) - a.y.max(b.y);
                let shared = w.max(0.0) * h.max(0.0);
                let least = (a.w * a.h).min(b.w * b.h);
                assert!(shared <= 0.4 * least, "{said}: {a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn the_advanced_view_names_the_extra_frames_whatever_section_is_hidden() {
        for (font, codes) in languages(1.0) {
            for code in codes {
                for state in [State::Extra, State::ExtraGenerated] {
                    let letters = |hidden: u8, named: bool| {
                        let mut words = Words::in_language(code);
                        if !named {
                            (words.extra.name, words.extra.part) = Default::default();
                        }
                        let (sample, widest) = (given::sample(state, words), band::Widest::default());
                        let mut out = DrawList::new();
                        let (r, _) = corner(&mut out, &Inputs { hidden, ..inputs(&font, &sample, View::Advanced, &widest) });
                        let all = glyphs(&out);
                        assert!(all.iter().all(|g| g.right() <= r.right() - 16.0), "{code} {state:?} {hidden:#b}");
                        apart(&out, &format!("{code} {state:?} {hidden:#b}"));
                        all.len()
                    };
                    let one = (0..7).map(|section| 1u8 << section);
                    for hidden in one.clone().chain(one.map(|bit| 0b111_1111 ^ bit)).chain([0, 0b111_1111]) {
                        assert!(letters(hidden, true) >= letters(hidden, false) + 4, "{code} {state:?} {hidden:#b}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_extra_frames_are_counted_without_a_word_until_they_are_wanted() {
        for (font, codes) in languages(1.0) {
            for code in codes {
                for state in State::ALL {
                    let whole = Sample { flow_costs: true, ..given::sample(state, Words::in_language(code)) };
                    let quiet = whole.without_flow();
                    let mut words = Words::in_language(code);
                    words.extra = Default::default();
                    let nameless = given::sample(state, words).without_flow();
                    for (view, large_rendered) in VIEWS.into_iter().flat_map(|(view, _)| [(view, false), (view, true)]) {
                        let laid = |sample: &Sample| {
                            let (mut out, widest) = (DrawList::new(), band::Widest::default());
                            let (r, _) = corner(&mut out, &Inputs { large_rendered, ..inputs(&font, sample, view, &widest) });
                            (glyphs(&out).len(), [r.w, r.h])
                        };
                        assert_eq!(laid(&quiet), laid(&nameless), "{code} {state:?} {view:?}");
                        let [[width, height], [most, highest]] = [&quiet, &whole].map(|sample| laid(sample).1);
                        assert!(width <= most && height <= highest, "{code} {state:?} {view:?}: no hole");
                        let [said, counted] = [&quiet, &whole].map(|sample| Rate::of(sample, large_rendered));
                        assert_eq!((said.hero, said.frame_ms, said.flow()), (counted.hero, counted.frame_ms, None), "{code} {state:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_panel_keeps_its_size_while_the_figures_move() {
        let font = font::build(1.0, Script::Latin, font::Set::Panel).unwrap();
        let mut sizes = Vec::new();
        let widest = band::Widest::default();
        for (displayed, low) in [(188.0f32, 31.0f32), (111.0, 11.1), (166.0, 40.0)] {
            let mut sample = given::sample(State::Generation, Words::in_language("en"));
            sample.timing.displayed = displayed;
            sample.pacing.as_mut().unwrap().low1 = Some(low);
            sizes.push(VIEWS.map(|(view, _)| {
                let input = Inputs { place: Place::TopCentre, ..inputs(&font, &sample, view, &widest) };
                let (r, _) = corner(&mut DrawList::new(), &input);
                [r.x, r.y, r.w, r.h]
            }));
        }
        assert_eq!(sizes[1], sizes[0]);
        assert_eq!(sizes[2], sizes[0]);
    }

    #[test]
    fn the_part_of_the_extra_frames_names_them_in_every_language_down_to_one_word() {
        for (code, _) in LOCALES {
            let w = Words::in_language(code);
            let [whole, shorter, figure, least] = flow_words(w.extra.names(), 40);
            assert!(whole.contains("Indica Flow") && shorter.len() < whole.len() && !shorter.contains("Coroq"), "{code}: {whole}, {shorter}");
            assert!([&whole, &shorter, &figure].iter().all(|said| said.contains("40") && said.contains("Flow")), "{code}: {whole}");
            assert_eq!([figure.as_str(), least.as_str()], ["40 Flow", "Flow"], "{code}");
        }
    }

    #[test]
    fn the_rate_alone_shows_nothing_but_the_rates() {
        for scale in [1.0, 2.0] {
            for (font, codes) in languages(scale) {
                for code in codes {
                    for state in State::ALL {
                        let (out, r) = drawn(&font, code, state, View::Rate, |_| {});
                        let sample = given::sample(state, Words::in_language(code));
                        let rate = Rate::of(&sample, false);
                        let (w, second) = (&sample.words, second_of(&rate, &sample.words));
                        let below = second.as_ref().map_or(String::new(), |(number, word)| number.clone() + word);
                        let said = rate.hero.map(whole).unwrap_or_default() + &w.fps + &below;
                        let letters = |said: &str| said.chars().filter(|c| !c.is_whitespace()).count();
                        let marks = if rate.flow_below().is_some() { "()" } else { "" };
                        let flow = rate.flow().map_or(String::new(), |flow| format!("{flow} Flow"));
                        let wanted = letters(&said) + letters(&flow) + marks.len();
                        assert_eq!(glyphs(&out).len(), wanted, "{code} {state:?} x{scale}: {said} and {flow}");
                        let [width, height] = FIRST_UNITS[View::Rate as usize].map(|side| side * scale);
                        assert!(r.w <= width && r.h <= height, "{code} {state:?} x{scale}: {r:?} of {width} x {height}");
                        assert_eq!(r.h < height - 1.0, second.is_none(), "{code} {state:?} x{scale}: {r:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_panel_keeps_its_size_while_the_extra_frames_come_and_go() {
        let font = font::build(1.0, Script::Latin, font::Set::Panel).unwrap();
        let widest = band::Widest::default();
        let sizes = |extra: Option<Extra>, rate: f32| {
            let mut sample = given::sample(State::Extra, Words::in_language("en"));
            (sample.extra, sample.timing.extra) = (extra, rate);
            VIEWS.map(|(view, _)| {
                let (r, _) = corner(&mut DrawList::new(), &inputs(&font, &sample, view, &widest));
                [r.w, r.h]
            })
        };
        let drawn = sizes(Some(Extra::Drawn), 66.0);
        for why in ["Paused".to_owned(), "a reason longer than its line ".repeat(9)] {
            assert_eq!(sizes(Some(Extra::Kept(why.clone())), 0.0), drawn, "{why}");
        }
        let [simple, band, advanced, rate] = sizes(None, 0.0);
        assert_eq!([simple, band, rate], [drawn[0], drawn[1], drawn[3]]);
        assert!(advanced[1] < drawn[2][1], "turned off, their line has no place");
    }

    #[test]
    fn the_extra_frames_stay_beside_the_large_figure_however_high_it_is() {
        for (font, codes) in languages(1.0) {
            for code in codes {
                for rate in [66.0, 132.0, 288.0, 888.0] {
                    let mut sample = given::sample(State::Extra, Words::in_language(code));
                    (sample.timing.fps, sample.timing.extra) = (rate, rate / 2.0);
                    let mut out = DrawList::new();
                    let (r, _) = corner(&mut out, &inputs(&font, &sample, View::Simple, &band::Widest::default()));
                    assert!(glyphs(&out).iter().all(|g| g.right() <= r.right() - 16.0), "{code} {rate}");
                }
            }
        }
    }

    #[test]
    fn an_unknown_figure_keeps_its_place_until_the_panel_settles() {
        let font = font::build(1.0, Script::Latin, font::Set::Panel).unwrap();
        let heights = |view, key| drawn(&font, "en", State::Unknown, view, |i| i.key = key).1.h;
        assert_eq!(heights(View::Simple, true), heights(View::Simple, false));
        let widths = |key| drawn(&font, "en", State::Unknown, View::Band, |i| i.key = key).1.w;
        assert!(widths(true) > widths(false));
    }

    #[test]
    fn the_latency_takes_a_line_only_where_it_is_known_and_wanted() {
        let font = font::build(1.0, Script::Latin, font::Set::Panel).unwrap();
        let widest = band::Widest::default();
        let height = |view, hidden, latency| {
            let mut sample = given::sample(State::Generation, Words::in_language("en"));
            sample.timing.latency = latency;
            let input = Inputs { hidden, ..inputs(&font, &sample, view, &widest) };
            corner(&mut DrawList::new(), &input).0.h
        };
        let known = Some(Latency { ms: 41.0, estimated: false });
        let added = [(View::Simple, 0), (View::Band, 0), (View::Advanced, 0), (View::Advanced, 1)]
            .map(|(view, hidden)| height(view, hidden, known) - height(view, hidden, None));
        assert_eq!(added, [27.0, 0.0, 17.0, 0.0]);
    }

    #[test]
    fn a_hidden_section_closes_up() {
        let font = font::build(1.0, Script::Latin, font::Set::Panel).unwrap();
        let size = |hidden: u8| {
            let (_, r) = drawn(&font, "en", State::Generation, View::Advanced, |i| i.hidden = hidden);
            [r.w, r.h]
        };
        let [width, full] = size(0);
        for section in [2u8, 3, 4, 5, 6] {
            let [w, h] = size(1 << section);
            assert!(w == width && h < full, "section {section}: {w} x {h} of {width} x {full}");
        }
        let [w, h] = size(0b111_1111);
        assert!(w < width / 2.0 && h < full / 2.0);
    }

    #[test]
    fn the_last_line_is_a_single_line_in_every_language() {
        for (font, codes) in languages(1.0) {
            for code in codes {
                for state in State::ALL {
                    let height = |hidden| drawn(&font, code, state, View::Advanced, |i| i.hidden = hidden).1.h;
                    let added = height(0) - height(1 << 6);
                    assert!((added - 44.0).abs() < 0.01, "{code} {state:?}: {added}");
                }
            }
        }
    }

    #[test]
    fn a_sample_stands_on_the_foot_of_its_room() {
        let font = font::build(0.41, Script::Latin, font::Set::Panel).unwrap();
        for view in [View::Simple, View::Advanced] {
            for (state, ease) in State::ALL.into_iter().flat_map(|state| [(state, 0.0), (state, 1.0)]) {
                let (_, r) = drawn(&font, "de", state, view, |i| (i.place, i.ease) = (Place::Foot([1318, 884]), ease));
                let [width, height] = FIRST_UNITS[view as usize];
                assert_eq!([r.x, r.bottom()], [1318.0, 884.0], "{state:?} {view:?} {ease}");
                assert!(r.w <= width * 0.41 + 1.0 && r.h < 1.3 * height * 0.41, "{state:?} {view:?}: {r:?}");
            }
        }
    }

    #[test]
    fn a_sample_is_painted_on_the_menu_without_a_copy_of_the_picture() {
        let font = font::build(0.41, Script::Latin, font::Set::Panel).unwrap();
        for view in [View::Simple, View::Advanced] {
            for (opacity, alpha) in [(0.44, 0.37), (0.88, 0.74), (1.0, 1.0)] {
                let of = |place| drawn(&font, "en", State::Generation, view, |i| (i.place, i.opacity) = (place, opacity));
                let (out, r) = of(Place::Foot([1318, 884]));
                let ground = &out.verts[0];
                assert!(out.panes.is_empty(), "{view:?} at {opacity}: {:?}", out.panes);
                assert!(ground.pos[0] <= r.x && ground.pos[1] <= r.y && out.verts[3].pos[0] >= r.right() && out.verts[3].pos[1] >= r.bottom());
                assert_eq!([ground.mode & 255, ground.color >> 24], [PIECE, (alpha * 255.0f32).round() as u32], "{view:?} at {opacity}");
                assert_eq!(of(Place::Corner(0)).0.panes.len(), 1);
            }
        }
    }

    #[test]
    fn a_place_is_a_corner_or_a_middle() {
        assert_eq!([0, 3, 4, 5, 9].map(Place::of), [
            Place::Corner(0),
            Place::Corner(3),
            Place::TopCentre,
            Place::BottomCentre,
            Place::Corner(3),
        ]);
        assert_eq!([0, 1, 2, 3, 4, 5].map(|n| Place::of(n).low()), [false, false, true, true, false, true]);
        assert!(Place::TopCentre.centred() && !Place::Corner(1).centred());
    }
}
