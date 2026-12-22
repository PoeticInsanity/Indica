// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) mod font;
pub use font::{chinese_available, chinese_family};
pub(super) mod icon;
mod limiter;
pub(super) mod lucide;
mod mark;

use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use super::design::{self, Tone, pal, tokens};
use super::kit::{self, Surface};
use super::panel::draw::{DrawList, Rect, Rgba, SPECULAR, SUNK, THUMB};
use super::panel::gpu::Buffer;
use super::panel::{Fonts, PAINTER, painter};
use font::{Font, Mark, Style};
use icon::Icon;

#[cfg(feature = "menu-captures")]
pub mod capture;

pub const VISIBLE: usize = 10;
const W: f32 = 1320.;
const H: f32 = 800.;
const RAIL: f32 = 276.;
const MAIN: f32 = 296.;
const INFO: f32 = W - 32. - 344.;
const LIST_END: f32 = INFO - 22.;
const BODY: f32 = 112.;
const ROW: f32 = 58.;
const FIRST: f32 = BODY + 8.;
const TAB: f32 = 46.;
const PAGES: f32 = 9.;
const LEADING: f32 = 25.;
const QUIT_TOP: f32 = H - 62. - 42.;
const ANSWER: f32 = 52.;
const ANSWERS: f32 = RAIL - 16. - 2. * ANSWER;
const RELAUNCH_TOP: f32 = QUIT_TOP - 50.;
const WAITING_TOP: f32 = RELAUNCH_TOP - 50.;
const WAITING_LEFT: f32 = 16.;

const SCRIM: f32 = 0.42;
const OPACITY: f32 = 0.88;
const RAIL_BOX: Rect = Rect::new(12., 12., RAIL - 18., H - 24.);
const ITEM_LEFT: f32 = 20.;
const ITEM_RIGHT: f32 = RAIL - 14.;

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Step,
    Action,
    Limiter(Box<[String; super::limiter::KINDS]>),
    Choices { names: Vec<(String, bool)>, picked: usize },
    Slider { picked: usize, last: usize },
    Section,
    List,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dropdown {
    pub row: usize,
    pub names: Vec<(String, bool)>,
    pub picked: Option<usize>,
    pub focus: usize,
    pub first: usize,
}

pub const DROPDOWN_VISIBLE: usize = 8;
const ENTRY: f32 = 34.;
const ENTRY_PAD: f32 = 4.;

#[derive(Clone, Debug, PartialEq)]
pub struct Search {
    pub query: String,
    pub label: String,
    pub count: String,
    pub hint: String,
    pub pages: Vec<usize>,
    pub keyboard: Option<(Vec<String>, usize)>,
    pub typing: bool,
}

pub const KEY_SPACE: &str = " ";
pub const KEY_ERASE: &str = "\u{8}";
pub const KEY_DONE: &str = "\n";
pub const KEY_COLUMNS: usize = 7;
const FIELD: Rect = Rect::new(MAIN, 38., 430., 42.);
const KEY: f32 = 38.;
const KEY_STEP: f32 = 44.;
const KEYBOARD_ROWS: f32 = 5.;
const KEYBOARD_TOP: f32 = H - 62. - 20. - (KEYBOARD_ROWS * KEY_STEP - (KEY_STEP - KEY));

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quit {
    #[default]
    Off,
    Focused,
    Asking { yes: bool },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Held {
    #[default]
    Off,
    Apply,
    Cancel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    pub apply: String,
    pub cancel: String,
    pub focus: Held,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub label: String,
    pub badge: String,
    pub control: Control,
    pub value: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub tabs: Vec<String>,
    pub page: usize,
    pub rail_focus: bool,
    pub title: String,
    pub subtitle: String,
    pub settings: String,
    pub lines: Vec<Line>,
    pub first: usize,
    pub count: usize,
    pub selected: usize,
    pub label: String,
    pub help: String,
    pub status: String,
    pub locked: bool,
    pub later: bool,
    pub footer: String,
    pub quit: Quit,
    pub quit_words: [String; 4],
    pub relaunch: Quit,
    pub relaunch_words: [String; 4],
    pub waiting: Option<Waiting>,
    pub search: Option<Search>,
    pub dropdown: Option<Dropdown>,
}

#[derive(Copy, Clone, PartialEq, Eq)]
pub enum Hit {
    Outside,
    Card,
    Close,
    Tab(usize),
    Row(usize),
    Step(usize, i32),
    Choice(usize, usize),
    Scroll(u16),
    Quit,
    QuitAnswer(bool),
    Relaunch,
    RelaunchAnswer(bool),
    Waiting(bool),
    Field,
    Key(usize),
    Entry(usize),
}

static OUTPUT: Mutex<(u32, u32)> = Mutex::new((0, 0));
static STEPPED: Mutex<Vec<bool>> = Mutex::new(Vec::new());

fn scale(w: u32, h: u32) -> f32 {
    (h as f32 / 1080.)
        .min(w as f32 / (W + 32.))
        .min(h as f32 / (H + 32.))
        .clamp(0.01, 3.)
}

pub fn hit(x: f32, y: f32, sheet: &Sheet) -> Hit {
    let (first, len) = (sheet.first, sheet.count);
    let (w, h) = *OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
    if w == 0 || h == 0 {
        return Hit::Card;
    }
    let s = scale(w, h);
    let x = (x - 0.5) * w as f32 / s + W / 2.;
    let y = (y - 0.5) * h as f32 / s + H / 2.;
    if !(0. ..W).contains(&x) || !(0. ..H).contains(&y) {
        return Hit::Outside;
    }
    if let Some(d) = &sheet.dropdown
        && let Some(r) = dropdown_box(d, sheet.first)
        && (r.x..r.right()).contains(&x)
        && (r.y..r.bottom()).contains(&y)
    {
        let k = d.first + ((y - r.y - ENTRY_PAD).max(0.) / ENTRY) as usize;
        return if y >= r.y + ENTRY_PAD && k < d.names.len() && k < d.first + DROPDOWN_VISIBLE { Hit::Entry(k) } else { Hit::Card };
    }
    if x >= W - 60. && y < 64. {
        return Hit::Close;
    }
    if let Some(search) = &sheet.search {
        if (FIELD.x..FIELD.right()).contains(&x) && (FIELD.y..FIELD.bottom()).contains(&y) {
            return Hit::Field;
        }
        if let Some((keys, _)) = &search.keyboard
            && let Some(k) = key_at(x, y, keys.len())
        {
            return Hit::Key(k);
        }
    }
    if x < RAIL && (BODY..BODY + PAGES * TAB).contains(&y) {
        return Hit::Tab(((y - BODY) / TAB) as usize);
    }
    if (10. ..RAIL - 10.).contains(&x) && (QUIT_TOP..QUIT_TOP + 42.).contains(&y) {
        return match sheet.quit {
            Quit::Asking { .. } if (ANSWERS..ANSWERS + ANSWER).contains(&x) => Hit::QuitAnswer(true),
            Quit::Asking { .. } if (ANSWERS + ANSWER..ANSWERS + 2. * ANSWER).contains(&x) => Hit::QuitAnswer(false),
            Quit::Asking { .. } => Hit::Card,
            _ => Hit::Quit,
        };
    }
    if !sheet.relaunch_words[0].is_empty() && (10. ..RAIL - 10.).contains(&x) && (RELAUNCH_TOP..RELAUNCH_TOP + 42.).contains(&y) {
        return match sheet.relaunch {
            Quit::Asking { .. } if (ANSWERS..ANSWERS + ANSWER).contains(&x) => Hit::RelaunchAnswer(true),
            Quit::Asking { .. } if (ANSWERS + ANSWER..ANSWERS + 2. * ANSWER).contains(&x) => Hit::RelaunchAnswer(false),
            Quit::Asking { .. } => Hit::Card,
            _ => Hit::Relaunch,
        };
    }
    if sheet.waiting.is_some() && (WAITING_LEFT..RAIL - WAITING_LEFT).contains(&x) && (WAITING_TOP..WAITING_TOP + 42.).contains(&y) {
        return Hit::Waiting(x < RAIL / 2.);
    }
    if (FIRST..FIRST + ROW * VISIBLE as f32).contains(&y) && (MAIN..LIST_END).contains(&x) {
        if x > LIST_END - 14. && len > VISIBLE {
            return Hit::Scroll(((y - FIRST) / (ROW * VISIBLE as f32) * 1000.) as u16);
        }
        let i = first + ((y - FIRST) / ROW) as usize;
        if i < len {
            let control = &sheet.lines[i - first].control;
            if *control == Control::Section {
                return Hit::Card;
            }
            let stepped = matches!(control, Control::Choices { .. })
                && STEPPED.lock().unwrap_or_else(|e| e.into_inner()).get(i - first).copied().unwrap_or(false);
            if !stepped && (LIST_END - 245. ..LIST_END - 19.).contains(&x) {
                let fraction = (x - (LIST_END - 245.)) / 226.;
                match control {
                    Control::Choices { names, .. } => return Hit::Choice(i, (fraction * names.len() as f32) as usize),
                    Control::Slider { last, .. } => return Hit::Choice(i, (fraction * (*last as f32)).round() as usize),
                    _ => {}
                }
            }
            if *control != Control::Step && !stepped {
                return Hit::Row(i);
            }
            if x > LIST_END - 58. {
                return Hit::Step(i, 1);
            }
            if x > LIST_END - 245. && x < LIST_END - 202. {
                return Hit::Step(i, -1);
            }
            return Hit::Row(i);
        }
    }
    Hit::Card
}

const CAPS_LEADING: f32 = 17.;

fn wrap(text: &str, room: f32, width: impl Fn(&str) -> f32) -> Vec<String> {
    if width(text) <= room {
        return vec![text.to_owned()];
    }
    let mut first = String::new();
    let mut words = text.split(' ').peekable();
    while let Some(word) = words.peek() {
        let longer = if first.is_empty() { (*word).to_owned() } else { format!("{first} {word}") };
        if !first.is_empty() && width(&longer) > room {
            break;
        }
        first = longer;
        words.next();
    }
    let rest: Vec<&str> = words.collect();
    if rest.is_empty() { vec![first] } else { vec![first, rest.join(" ")] }
}

fn dropdown_box(d: &Dropdown, first: usize) -> Option<Rect> {
    let j = d.row.checked_sub(first).filter(|&j| j < VISIBLE)?;
    let shown = d.names.len().min(DROPDOWN_VISIBLE).max(1) as f32;
    let h = shown * ENTRY + 2. * ENTRY_PAD;
    let row = FIRST + j as f32 * ROW;
    let below = row + 48.;
    let top = if below + h <= H - 62. - 6. { below } else { (row + 10. - h).max(BODY + 6.) };
    Some(Rect::new(LIST_END - 245., top, 226., h))
}

fn key_box(k: usize) -> Rect {
    let (col, row) = ((k % KEY_COLUMNS) as f32, (k / KEY_COLUMNS) as f32);
    Rect::new(INFO + 20. + col * KEY_STEP, KEYBOARD_TOP + row * KEY_STEP, KEY, KEY)
}

fn key_at(x: f32, y: f32, n: usize) -> Option<usize> {
    (0..n).find(|&k| {
        let r = key_box(k);
        (r.x..r.right()).contains(&x) && (r.y..r.bottom()).contains(&y)
    })
}

fn choices_fit(p: &Paint, names: &[(String, bool)], s: f32) -> Option<Style> {
    let width = 226. / names.len().max(1) as f32;
    [Style::Strong, Style::Small]
        .into_iter()
        .find(|&style| names.iter().all(|(name, _)| p.font.measure(style, name, 0.) / s <= width - 8.))
}

fn font_scale(s: f32) -> f32 {
    (s * 1.3).clamp(0.5, 4.)
}

struct Laid {
    number: u64,
    size: [u32; 2],
    font: Arc<Font>,
    buffer: Arc<Buffer>,
    quads: usize,
    panes: Vec<super::glass::Pane>,
    theme: u8,
}

struct State {
    fonts: Fonts,
    laid: Option<Laid>,
    out: DrawList,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub(super) fn record(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    size: [u32; 2],
) -> Option<Vec<Arc<Buffer>>> {
    if size[0] == 0 || size[1] == 0 {
        return None;
    }
    let mut held = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = held.get_or_insert_with(|| State { fonts: Fonts::default(), laid: None, out: DrawList::new() });
    let mut making = PAINTER.lock().unwrap_or_else(|e| e.into_inner());
    let painter = painter(&mut making, format)?;
    let pipeline = painter.pipeline(host, format)?;
    let (font, atlas) = st.fonts.at(font_scale(scale(size[0], size[1])))?;
    let changed = {
        let mut shown = super::SHEET.lock().unwrap_or_else(|e| e.into_inner());
        let (number, sheet) = shown.as_mut()?;
        let theme = design::theme_key();
        let fresh = st
            .laid
            .as_ref()
            .is_some_and(|l| l.number == *number && l.size == size && Arc::ptr_eq(&l.font, &font) && l.theme == theme);
        limiter::needs_layout(&mut sheet.lines, fresh, super::limiter::current)
            .then(|| (*number, sheet.clone()))
    };
    if let Some((number, sheet)) = changed {
        let out = &mut st.out;
        out.clear();
        lay_out(out, &font, &sheet, size);
        *OUTPUT.lock().unwrap_or_else(|e| e.into_inner()) = (size[0], size[1]);
        st.laid = painter.upload(host, &out.verts).map(|buffer| Laid {
            number,
            size,
            font: font.clone(),
            buffer,
            quads: out.quads(),
            panes: out.panes.clone(),
            theme: design::theme_key(),
        });
    }
    let laid = st.laid.as_ref()?;
    let behind = super::glass::prepare(host, list, back, format, size, &laid.panes);
    painter.draw(host, list, back, format, size, &pipeline, &atlas, &font, &[(&*laid.buffer, laid.quads)], behind.as_ref());
    let mut kept = vec![atlas, laid.buffer.clone()];
    kept.extend(behind.iter().flat_map(super::glass::Backdrop::kept));
    Some(kept)
}

fn c(t: Tone, alpha: f32) -> Rgba {
    kit::ink(t, alpha)
}

fn lit() -> Tone {
    pal().accent_line
}

struct Paint<'a> {
    out: &'a mut DrawList,
    font: &'a Font,
    s: f32,
    origin: [f32; 2],
}

impl Paint<'_> {
    fn x(&self, v: f32) -> f32 {
        self.origin[0] + v * self.s
    }

    fn y(&self, v: f32) -> f32 {
        self.origin[1] + v * self.s
    }

    fn at(&self, r: Rect) -> Rect {
        let (left, top) = (self.x(r.x).round(), self.y(r.y).round());
        Rect::new(left, top, self.x(r.right()).round() - left, self.y(r.bottom()).round() - top)
    }

    fn line(&self) -> f32 {
        self.s.max(1.).round()
    }

    fn round(&mut self, r: Rect, radius: f32, color: Rgba) {
        let r = self.at(r);
        self.out.round(r, radius * self.s, color);
    }

    fn edge(&mut self, r: Rect, radius: f32, color: Rgba) {
        let r = self.at(r);
        let thick = self.line();
        self.out.outline(r, radius * self.s, thick, color);
    }

    fn panel(&mut self, r: Rect, radius: f32) {
        let p = pal();
        let hollow = super::glass::look().hollow;
        self.round(r, radius, c(hollow, 0.55));
        self.edge(r, radius, c(p.edge, 1.));
    }

    fn well(&mut self, r: Rect) {
        let radius = kit::radius::CONTROL;
        let at = self.at(r);
        let hollow = super::glass::look().hollow;
        self.out.piece(at, radius * self.s, self.s, [c(hollow, 1.); 2], 0., 0., SUNK);
        self.edge(r, radius, c(pal().edge, 1.));
    }

    fn thumb(&mut self, r: Rect, radius: f32) {
        let at = self.at(r);
        self.out.piece(at, radius * self.s, self.s, [Rgba(0xffff_ffff); 2], 0., 0., THUMB | SPECULAR);
        self.out.outline(at, radius * self.s, self.line(), c(pal().thumb_edge, 1.));
    }

    fn chosen(&mut self, r: Rect, focused: bool) {
        let at = self.at(r);
        kit::select(self.out, at, kit::radius::ROW * self.s, self.s, focused);
    }

    fn focus(&mut self, r: Rect, radius: f32) {
        let at = self.at(r);
        kit::focus_ring(self.out, at, radius * self.s, self.s);
    }

    fn primary(&mut self, r: Rect) {
        let at = self.at(r);
        kit::primary(self.out, at, self.s);
    }

    fn quiet(&mut self, r: Rect) {
        let at = self.at(r);
        kit::quiet(self.out, at, self.s);
    }

    fn eyebrow(&mut self, text: &str, x: f32, centre: f32, page: bool) {
        let (x, y) = (self.x(x), self.y(centre));
        let tone = if page { lit() } else { pal().muted };
        kit::eyebrow(self.out, self.font, x, y, text, c(tone, 1.));
    }

    fn tag(&mut self, word: &str, x: f32, centre: f32, dot: Option<Tone>, text: Tone) -> f32 {
        let (x, y) = (self.x(x), self.y(centre));
        let r = kit::tag(self.out, self.font, word, x, y, self.s, dot, text);
        (r.right() - self.origin[0]) / self.s
    }


    fn pastille(&mut self, r: Rect) {
        let at = self.at(r);
        let (top, bottom) = (pal().accent_hover, pal().accent);
        let radius = kit::radius::TINY * self.s;
        self.out.drop_shadow(at, radius, self.s * 0.35);
        self.out.piece(at, radius, self.s, [c(top, 1.), c(bottom, 1.)], 0.5, 0.25, 0);
    }

    fn rule(&mut self, x: f32, y: f32, w: f32, color: Rgba) {
        let r = self.at(Rect::new(x, y, w, 0.));
        self.out.rect(Rect::new(r.x, r.y, r.w, self.line()), color);
    }

    fn icon(&mut self, icon: Icon, x: f32, centre: f32, size: f32, ink: Rgba) {
        let (x, y) = (self.x(x).round(), self.y(centre - size / 2.).round());
        icon::draw(self.out, icon, x, y, (size * self.s).round(), ink);
    }

    fn text(&mut self, style: Style, text: &str, x: f32, centre: f32, width: f32, ink: Rgba) -> f32 {
        let face = self.font.face(style);
        let base = self.y(centre) + face.cap / 2.;
        let (x, limit) = (self.x(x), self.x(x + width));
        let end = self.out.text_until(self.font, style, x, base, text, ink, 0., limit);
        (end - self.origin[0]) / self.s
    }

    fn text_fit(&mut self, style: Style, text: &str, x: f32, centre: f32, width: f32, ink: Rgba) {
        let room = width * self.s;
        if self.font.measure(style, text, 0.) <= room {
            self.text(style, text, x, centre, width, ink);
            return;
        }
        let ellipsis = self.font.measure(style, "\u{2026}", 0.);
        let mut kept = String::new();
        for ch in text.chars() {
            kept.push(ch);
            if self.font.measure(style, &kept, 0.) + ellipsis > room {
                kept.pop();
                break;
            }
        }
        let cut = format!("{}\u{2026}", kept.trim_end());
        self.text(style, &cut, x, centre, width, ink);
    }

    fn detail(&mut self, style: Style, text: &str, mut y: f32, end: f32, indent: f32, ink: Rgba) -> f32 {
        let (x, width) = (INFO + 20. + indent, 304. - indent);
        if let Some(lines) = self.font.chinese_lines(style, text, width * self.s) {
            for line in lines {
                if y > end {
                    break;
                }
                self.text(style, &line, x, y, width, ink);
                y += LEADING;
            }
            return y;
        }
        let mut line = String::new();
        for word in text.split_whitespace() {
            if !line.is_empty() && self.font.measure(style, &format!("{line} {word}"), 0.) > width * self.s {
                if y > end {
                    return y;
                }
                self.text(style, &line, x, y, width, ink);
                line.clear();
                y += LEADING;
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if y <= end {
            self.text(style, &line, x, y, width, ink);
        }
        y + LEADING
    }

    fn hints(&mut self, text: &str, x: f32, centre: f32, width: f32) {
        let p = pal();
        let limit = self.x(x + width);
        let mut pen = self.x(x);
        let small = self.font.face(Style::Small);
        let base = self.y(centre) + small.cap / 2.;
        let mid = self.y(centre);
        let s = self.s;
        for hint in text.split("      ").map(str::trim).filter(|h| !h.is_empty()) {
            let (keys, what) = hint.split_once("  ").unwrap_or(("", hint));
            let mut caps: Vec<(&str, &str)> = Vec::new();
            let mut rest = keys.trim();
            while !rest.is_empty() {
                let cut = [" / ", " \u{b7} "].iter().filter_map(|sep| rest.find(sep).map(|at| (at, *sep))).min();
                match cut {
                    Some((at, sep)) => {
                        caps.push((&rest[..at], sep.trim()));
                        rest = &rest[at + sep.len()..];
                    }
                    None => {
                        caps.push((rest, ""));
                        rest = "";
                    }
                }
            }
            let need: f32 = caps.iter().map(|(k, _)| kit::key_width(self.font, k, s) + 12. * s).sum::<f32>()
                + self.font.measure(Style::Small, what.trim(), 0.);
            if pen + need > limit {
                return;
            }
            for (key, sep) in &caps {
                let r = kit::key(self.out, self.font, key, pen, mid, s, c(p.ink, 0.92));
                pen = r.right() + 4. * s;
                if !sep.is_empty() {
                    pen = self.out.text(self.font, Style::Small, pen, base, sep, c(p.faint, 1.), 0.) + 4. * s;
                }
            }
            pen = self.out.text(self.font, Style::Small, pen + 4. * s, base, what.trim(), c(p.muted, 1.), 0.);
            pen += 22. * s;
        }
    }
}

fn lay_out(out: &mut DrawList, font: &Font, m: &Sheet, size: [u32; 2]) {
    let p = *pal();
    let s = scale(size[0], size[1]);
    let (w, h) = (size[0] as f32, size[1] as f32);
    let origin = [((w - W * s) / 2.).round(), ((h - H * s) / 2.).round()];
    out.rect(Rect::new(0., 0., w, h), c(p.scrim, SCRIM));
    let card = Rect::new(origin[0], origin[1], (W * s).round(), (H * s).round());
    let start = out.verts.len();
    kit::body(out, start, card, s, OPACITY, 1., &Surface { dim: SCRIM, ..Surface::DIALOG });
    let mut p_ = Paint { out, font, s, origin };
    let p2 = &mut p_;

    p2.panel(RAIL_BOX, kit::radius::INNER);
    let mark = *font.mark(Mark::Header);
    let mark_end = p2.out.mark(font, Mark::Header, p2.x(ITEM_LEFT + 6.), (p2.y(42.) - mark.height as f32 / 2.).round(), c(p.copper, 1.));
    let brand = (mark_end - origin[0]) / s + 10.;
    p2.text(Style::Logo, "COROQ", brand, 34., ITEM_RIGHT - brand, c(p.ink, 1.));
    p2.eyebrow(&m.settings, brand, 54., true);
    let pages = m.tabs.len();
    let shown: Vec<usize> = m.search.as_ref().map_or_else(|| (0..pages).collect(), |search| search.pages.clone());
    for (j, &i) in shown.iter().enumerate() {
        let Some(tab) = m.tabs.get(i) else { continue };
        let y = BODY + j as f32 * TAB;
        let on = i == m.page;
        if on {
            let below = m.quit != Quit::Off || m.relaunch != Quit::Off || m.waiting.as_ref().is_some_and(|w| w.focus != Held::Off);
            p2.chosen(Rect::new(ITEM_LEFT, y, ITEM_RIGHT - ITEM_LEFT, 42.), m.rail_focus && !below);
        }
        let ink = if on { c(p.ink, 1.) } else { c(p.muted, 1.) };
        if let Some(icon) = Icon::page(i) {
            p2.icon(icon, ITEM_LEFT + 12., y + 21., tokens::size::ICON + 2., ink);
        }
        let left = ITEM_LEFT + 42.;
        let room = ITEM_RIGHT - left - 10.;
        let style = if p2.font.measure(Style::Body, tab, 0.) / p2.s <= room { Style::Body } else { Style::Small };
        p2.text_fit(style, tab, left, y + 21., room, ink);
    }
    quit(p2, m);

    let mid = 30.;
    let at = MAIN;
    if let Some(search) = &m.search {
        field(p2, search, at, mid);
    } else {
        p2.eyebrow(&format!("{:02} / {pages:02}", m.page + 1), at, mid, true);
        p2.text(Style::Title, &m.title, MAIN, 60., W - MAIN - 118., c(p.ink, 1.));
        p2.text(Style::Body, &m.subtitle, MAIN, 89., W - MAIN - 54., c(p.muted, 1.));
    }
    let close = Rect::new(W - 64., 22., 38., 38.);
    p2.quiet(close);
    p2.icon(Icon::Close, W - 54., 41., 18., c(p.ink, 1.));

    p2.panel(Rect::new(MAIN, BODY, LIST_END - MAIN, H - BODY - 62.), kit::radius::INNER);
    p2.panel(Rect::new(INFO, BODY, W - 32. - INFO, H - BODY - 62.), kit::radius::INNER);
    let mut stepped = vec![false; m.lines.len()];
    for (j, line) in m.lines.iter().enumerate() {
        let y = FIRST + j as f32 * ROW;
        let selected = m.first + j == m.selected;
        if line.control == Control::Section {
            let lines = wrap(&line.label.to_uppercase(), LIST_END - MAIN - 40., |t| kit::eyebrow_width(p2.font, t) / s);
            let n = lines.len();
            for (k, text) in lines.iter().enumerate() {
                p2.eyebrow(text, MAIN + 19., y + ROW - 16. - (n - 1 - k) as f32 * CAPS_LEADING, false);
            }
            continue;
        }
        let heading_next = m.lines.get(j + 1).is_some_and(|next| next.control == Control::Section);
        if j + 1 < m.lines.len() && !selected && m.first + j + 1 != m.selected && !heading_next {
            p2.rule(MAIN + 19., y + ROW - 1., LIST_END - MAIN - 40., c(p.edge, 0.8));
        }
        if selected {
            p2.chosen(Rect::new(MAIN + 7., y + 1., LIST_END - MAIN - 22., ROW - 4.), !m.rail_focus);
        }
        let color = if line.enabled { c(p.ink, 1.) } else { c(p.faint, 1.) };
        let bare = line.control == Control::Action && line.value.is_empty();
        p2.text(
            Style::Strong,
            &line.label,
            MAIN + 19.,
            if line.badge.is_empty() { y + ROW / 2. } else { y + 19. },
            if bare { LIST_END - MAIN - 40. } else { LIST_END - MAIN - 267. },
            color,
        );
        let x = LIST_END - 245.;
        let mid = y + ROW / 2.;
        if !line.badge.is_empty() {
            let (dot, text) = if line.enabled { (Some(p.accent_line), p.muted) } else { (None, p.faint) };
            p2.tag(&line.badge, MAIN + 19., y + 41., dot, text);
        }
        let muted = if line.enabled { c(p.muted, 1.) } else { c(p.faint, 1.) };
        match &line.control {
            Control::Action if line.value == "\u{25cf}" => {
                p2.icon(Icon::Check, x - 2., mid, 20., if line.enabled { c(lit(), 1.) } else { c(p.faint, 1.) });
            }
            Control::Action => {
                p2.text(Style::Strong, &line.value, x, mid, 226., color);
            }
            Control::Limiter(_) => {
                p2.text_fit(Style::Strong, &line.value, x, mid, 226., color);
            }
            Control::Choices { names, picked } => match choices_fit(p2, names, s) {
                None => {
                    stepped[j] = true;
                    let value = names.get(*picked).map_or("", |(name, _)| name.as_str());
                    selector(p2, x, y, value, color, muted);
                }
                Some(style) => {
                    let width = 226. / names.len().max(1) as f32;
                    p2.well(Rect::new(x, y + 12., 226., 34.));
                    for (i, (name, enabled)) in names.iter().enumerate() {
                        let left = x + i as f32 * width;
                        if *picked == i && (*enabled || !*super::adapter::ENABLED) {
                            p2.thumb(Rect::new(left + 3., y + 15., width - 6., 28.), kit::radius::TINY);
                        }
                        let ink = if !line.enabled || !enabled {
                            c(p.faint, 1.)
                        } else if *picked == i {
                            c(p.ink, 1.)
                        } else {
                            c(p.muted, 1.)
                        };
                        let inset = ((width - p2.font.measure(style, name, 0.) / s) / 2.).max(4.);
                        p2.text(style, name, left + inset, mid, width - inset - 3., ink);
                    }
                }
            },
            Control::Slider { picked, last } => {
                let style = [Style::Mono, Style::Small]
                    .into_iter()
                    .find(|&style| p2.font.measure(style, &line.value, 0.) / s <= 226.)
                    .unwrap_or(Style::Small);
                p2.text_fit(style, &line.value, x, y + 20., 226., color);
                let fraction = *picked as f32 / (*last).max(1) as f32;
                let track = p2.at(Rect::new(x, y + 38., 226., 4.));
                if line.enabled {
                    kit::progress(p2.out, track, 0., fraction);
                } else {
                    p2.out.round(track, kit::radius::bar(track.h), c(p.edge_strong, 1.));
                }
                let knob = Rect::new(x + 212. * fraction, y + 33., 14., 14.);
                if line.enabled {
                    p2.pastille(knob);
                } else {
                    p2.round(knob, kit::radius::TINY, c(p.faint, 1.));
                }
            }
            Control::Step => selector(p2, x, y, &line.value, color, muted),
            Control::List => {
                let open = m.dropdown.as_ref().is_some_and(|d| d.row == m.first + j);
                let well = Rect::new(x, y + 12., 226., 34.);
                p2.well(well);
                if open {
                    p2.focus(well, kit::radius::CONTROL);
                }
                let room = 226. - 14. - 36.;
                let style = [Style::Strong, Style::Body, Style::Small]
                    .into_iter()
                    .find(|&style| p2.font.measure(style, &line.value, 0.) / p2.s <= room)
                    .unwrap_or(Style::Small);
                p2.text_fit(style, &line.value, x + 14., mid, room, color);
                p2.icon(Icon::Down, LIST_END - 48., mid, 18., if open { c(lit(), 1.) } else { muted });
            }
            Control::Section => {}
        }
    }
    if let Some(search) = &m.search
        && m.count == 0
        && !search.count.is_empty()
    {
        p2.text(Style::Body, &search.count, MAIN + 19., FIRST + ROW / 2., LIST_END - MAIN - 40., c(p.muted, 1.));
    }
    *STEPPED.lock().unwrap_or_else(|e| e.into_inner()) = stepped;
    if m.count > VISIBLE {
        let track = ROW * VISIBLE as f32;
        let bar = track * VISIBLE as f32 / m.count as f32;
        let top = FIRST + (track - bar) * m.first as f32 / (m.count - VISIBLE) as f32;
        p2.round(Rect::new(LIST_END - 10., top, 4., bar), kit::radius::bar(4.), c(p.ink, 0.32));
    }

    let keyboard = m.search.as_ref().and_then(|search| search.keyboard.as_ref());
    let help_end = if keyboard.is_some() { KEYBOARD_TOP - 40. } else { H - 220. };
    let y = p2.detail(Style::Title, &m.label, BODY + 38., BODY + 160., 0., c(p.ink, 1.));
    let y = p2.detail(Style::Body, &m.help, y + 20., help_end, 0., c(p.muted, 1.));
    if let Some((keys, focused)) = keyboard {
        on_screen_keyboard(p2, keys, *focused);
    } else if !m.status.trim().is_empty() {
        let (icon, tone) = if m.locked {
            (Icon::Locked, p.faint)
        } else if m.later {
            (Icon::Later, p.amber)
        } else {
            (Icon::Applies, p.ok)
        };
        let y = y + 25.;
        let status = m.status.trim();
        if p2.font.measure(Style::Body, status, 0.) / s <= 304. - 20. {
            let dot = tokens::badge::DOT;
            p2.round(Rect::new(INFO + 22., y - dot / 2., dot, dot), kit::radius::BAR, c(tone, 1.));
            p2.text(Style::Body, status, INFO + 22. + dot + tokens::badge::tag::GAP + 2., y, 304. - 20., c(p.muted, 1.));
        } else {
            p2.icon(icon, INFO + 20., y, 18., c(tone, 1.));
            p2.detail(Style::Body, status, y, H - 86., 28., c(p.ink, 1.));
        }
    }
    if m.count == 0 && m.search.is_none() {
        let large = *font.mark(Mark::Large);
        p2.out.mark(font, Mark::Large, p2.x(MAIN + 30.), p2.y(BODY + 30.), c(p.copper, 1.));
        let below = (p2.y(BODY + 30.) + large.height as f32 - origin[1]) / s;
        p2.text(Style::Logo, "COROQ", MAIN + 30., below + 28., 400., c(p.ink, 1.));
        p2.text(Style::Mono, env!("CARGO_PKG_VERSION"), MAIN + 30., below + 58., 300., c(p.muted, 1.));
        p2.text(Style::Body, "The Coroq contributors", MAIN + 30., below + 86., 400., c(p.muted, 1.));
    }
    p2.hints(&m.footer, MAIN, H - 30., W - 32. - MAIN);
    if let Some(d) = &m.dropdown {
        dropdown(p2, d, m.first);
    }
}

fn dropdown(p: &mut Paint, d: &Dropdown, first: usize) {
    let Some(r) = dropdown_box(d, first) else { return };
    let pal = *pal();
    let radius = kit::radius::ROW;
    let at = p.at(r);
    p.out.drop_shadow(at, radius * p.s, p.s);
    p.out.round(at, radius * p.s, Rgba(super::glass::look().opaque));
    p.edge(r, radius, c(pal.edge_strong, 1.));
    let scrolls = d.names.len() > DROPDOWN_VISIBLE;
    let width = r.w - 2. * ENTRY_PAD - if scrolls { 8. } else { 0. };
    for (k, (name, enabled)) in d.names.iter().enumerate().skip(d.first).take(DROPDOWN_VISIBLE) {
        let line = Rect::new(r.x + ENTRY_PAD, r.y + ENTRY_PAD + (k - d.first) as f32 * ENTRY, width, ENTRY);
        let mid = line.y + ENTRY / 2.;
        let focused = k == d.focus;
        if focused {
            let at = p.at(line);
            kit::select(p.out, at, kit::radius::CONTROL * p.s, p.s, true);
        }
        let ink = match (*enabled, focused) {
            (false, _) => c(pal.faint, 1.),
            (true, true) => c(pal.ink, 1.),
            (true, false) => c(pal.muted, 1.),
        };
        let room = width - 12. - 30.;
        let style = if focused { Style::Strong } else { Style::Body };
        let style = if p.font.measure(style, name, 0.) / p.s <= room { style } else { Style::Small };
        p.text_fit(style, name, line.x + 12., mid, room, ink);
        if d.picked == Some(k) && (*enabled || !*super::adapter::ENABLED) {
            p.icon(Icon::Check, line.right() - 26., mid, 18., if *enabled { c(lit(), 1.) } else { c(pal.faint, 1.) });
        }
    }
    if scrolls {
        let track = Rect::new(r.right() - ENTRY_PAD - 5., r.y + ENTRY_PAD + 4., 4., r.h - 2. * ENTRY_PAD - 8.);
        let bar = track.h * DROPDOWN_VISIBLE as f32 / d.names.len() as f32;
        let top = track.y + (track.h - bar) * d.first as f32 / (d.names.len() - DROPDOWN_VISIBLE) as f32;
        p.round(Rect::new(track.x, top, 4., bar), kit::radius::bar(4.), c(pal.ink, 0.32));
    }
}

fn field(p: &mut Paint, search: &Search, eyebrow: f32, mid: f32) {
    let pal = *pal();
    p.eyebrow(&search.label, eyebrow, mid - 18., true);
    p.well(FIELD);
    if search.typing {
        p.focus(FIELD, kit::radius::CONTROL);
    }
    let centre = FIELD.y + FIELD.h / 2.;
    p.icon(Icon::Search, FIELD.x + 16., centre, 18., c(pal.muted, 1.));
    let x = FIELD.x + 44.;
    let room = FIELD.w - 60.;
    let end = if search.query.is_empty() {
        p.text(Style::Body, &search.label, x, centre, room, c(pal.faint, 1.));
        x
    } else {
        let mut shown = search.query.as_str();
        while !shown.is_empty() && p.font.measure(Style::Body, shown, 0.) > room * p.s {
            let cut = shown.char_indices().nth(1).map_or(shown.len(), |(i, _)| i);
            shown = &shown[cut..];
        }
        p.text(Style::Body, shown, x, centre, room, c(pal.ink, 1.))
    };
    if search.typing {
        p.round(Rect::new(end + 2., centre - 11., 2., 22.), kit::radius::bar(2.), c(lit(), 1.));
    }
    p.text(Style::Strong, &search.count, FIELD.right() + 16., centre, 220., c(pal.muted, 1.));
    if search.hint.chars().count() <= 2 {
        let width = kit::key_width(p.font, &search.hint, p.s) / p.s;
        let (kx, ky) = (p.x(W - 80. - width), p.y(centre));
        kit::key(p.out, p.font, &search.hint, kx, ky, p.s, c(pal.ink, 0.92));
    } else {
        let width = p.font.measure(Style::Small, &search.hint, 0.) / p.s;
        p.text(Style::Small, &search.hint, W - 80. - width, centre, width + 1., c(pal.muted, 1.));
    }
}

fn on_screen_keyboard(p: &mut Paint, keys: &[String], focused: usize) {
    let pal = *pal();
    for (k, key) in keys.iter().enumerate() {
        let r = key_box(k);
        let on = k == focused;
        let at = p.at(r);
        let hollow = super::glass::look().hollow;
        let radius = kit::radius::CONTROL;
        p.out.piece(at, radius * p.s, p.s, [c(hollow, 1.); 2], 0., 0., SUNK);
        if on {
            p.round(r, radius, c(pal.nav_on, 1.));
            p.edge(r, radius, c(pal.nav_edge, 1.));
            p.focus(r, radius);
        } else {
            p.edge(r, radius, c(pal.edge, 1.));
        }
        let ink = if on { c(pal.ink, 1.) } else { c(pal.muted, 1.) };
        let icon = match key.as_str() {
            KEY_SPACE => Some(Icon::Space),
            KEY_ERASE => Some(Icon::Erase),
            KEY_DONE => Some(Icon::Check),
            _ => None,
        };
        let centre = r.y + KEY / 2.;
        if let Some(icon) = icon {
            p.icon(icon, r.x + (KEY - 20.) / 2., centre, 20., if key == KEY_DONE { c(lit(), 1.) } else { ink });
        } else {
            let width = p.font.measure(Style::Strong, key, 0.) / p.s;
            p.text(Style::Strong, key, r.x + (KEY - width) / 2., centre, KEY, ink);
        }
    }
}

fn quit(p: &mut Paint, m: &Sheet) {
    let restart = !m.relaunch_words[0].is_empty();
    let top = match (&m.waiting, restart) {
        (Some(_), _) => WAITING_TOP,
        (None, true) => RELAUNCH_TOP,
        (None, false) => QUIT_TOP,
    };
    p.rule(ITEM_LEFT + 6., top - 14., ITEM_RIGHT - ITEM_LEFT - 12., c(pal().edge, 1.));
    if let Some(waiting) = &m.waiting {
        held(p, waiting);
    }
    if restart {
        button(p, Icon::Later, RELAUNCH_TOP, m.relaunch, &m.relaunch_words);
    }
    button(p, Icon::Quit, QUIT_TOP, m.quit, &m.quit_words);
}

fn held(p: &mut Paint, w: &Waiting) {
    let pal = *pal();
    let top = WAITING_TOP;
    let mid = top + 21.;
    let width = RAIL - 2. * WAITING_LEFT;
    for (i, (word, this)) in [(&w.apply, Held::Apply), (&w.cancel, Held::Cancel)].into_iter().enumerate() {
        let left = WAITING_LEFT + i as f32 * width / 2.;
        let r = Rect::new(left + 4., top + 6., width / 2. - 8., 30.);
        let ink = if this == Held::Apply {
            p.primary(r);
            c(pal.accent_ink, 1.)
        } else {
            p.quiet(r);
            c(pal.ink, 1.)
        };
        if w.focus == this {
            p.focus(r, kit::radius::CONTROL);
        }
        let room = r.w - 12.;
        let style = [Style::Strong, Style::Body, Style::Small]
            .into_iter()
            .find(|&style| p.font.measure(style, word, 0.) / p.s <= room)
            .unwrap_or(Style::Small);
        let inset = ((r.w - p.font.measure(style, word, 0.) / p.s) / 2.).max(6.);
        p.text_fit(style, word, r.x + inset, mid, room, ink);
    }
}

fn button(p: &mut Paint, icon: Icon, top: f32, state: Quit, words: &[String; 4]) {
    let pal = *pal();
    let [label, question, yes, no] = words;
    let mid = top + 21.;
    if state != Quit::Off {
        p.chosen(Rect::new(ITEM_LEFT, top, ITEM_RIGHT - ITEM_LEFT, 42.), true);
    }
    let on = state != Quit::Off;
    let ink = if on { c(pal.ink, 1.) } else { c(pal.muted, 1.) };
    p.icon(icon, ITEM_LEFT + 12., mid, tokens::size::ICON + 2., ink);
    let Quit::Asking { yes: picked } = state else {
        p.text_fit(Style::Body, label, ITEM_LEFT + 42., mid, ITEM_RIGHT - ITEM_LEFT - 52., ink);
        return;
    };
    p.text_fit(Style::Strong, question, ITEM_LEFT + 42., mid, ANSWERS - ITEM_LEFT - 42. - 6., c(pal.ink, 1.));
    for (i, (word, this)) in [(yes, true), (no, false)].into_iter().enumerate() {
        let r = Rect::new(ANSWERS + i as f32 * ANSWER + 3., top + 6., ANSWER - 6., 30.);
        let ink = if this {
            p.primary(r);
            c(pal.accent_ink, 1.)
        } else {
            p.quiet(r);
            c(pal.ink, 1.)
        };
        if this == picked {
            p.focus(r, kit::radius::CONTROL);
        }
        let style = if p.font.measure(Style::Strong, word, 0.) / p.s <= r.w - 8. { Style::Strong } else { Style::Small };
        let inset = ((r.w - p.font.measure(style, word, 0.) / p.s) / 2.).max(4.);
        p.text(style, word, r.x + inset, mid, r.w - inset - 2., ink);
    }
}

fn selector(p: &mut Paint, x: f32, y: f32, value: &str, color: Rgba, arrows: Rgba) {
    let mid = y + ROW / 2.;
    p.well(Rect::new(x, y + 12., 226., 34.));
    p.icon(Icon::Previous, x + 10., mid, 18., arrows);
    p.icon(Icon::Next, LIST_END - 47., mid, 18., arrows);
    let room = 226. - 2. * 36.;
    let style = [Style::Strong, Style::Body, Style::Small]
        .into_iter()
        .find(|&style| p.font.measure(style, value, 0.) / p.s <= room)
        .unwrap_or(Style::Small);
    let width = (p.font.measure(style, value, 0.) / p.s).min(room);
    p.text_fit(style, value, x + 113. - width / 2., mid, room, color);
}

#[cfg(feature = "overlay-shot")]
pub(super) fn settled() -> bool {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|st| st.laid.is_some() && st.fonts.idle())
}
