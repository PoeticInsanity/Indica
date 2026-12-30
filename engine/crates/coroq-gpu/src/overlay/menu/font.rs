// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard};

use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{Interface, PCWSTR, w};

use crate::overlay::design::fonts::{Embedded, File};
use crate::presentation::window::Script;

mod chinese;
pub use chinese::{chinese_available, chinese_family};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    Caps = 0,
    Body = 1,
    Strong = 2,
    Title = 3,
    Mono = 4,
    Hero = 5,
    HeroWide = 6,
    HeroBand = 7,
    HeroMenu = 8,
    Second = 9,
    SecondWide = 10,
    Value = 11,
    Row = 12,
    Count = 13,
    Detail = 14,
    Label = 15,
    Fine = 16,
    Step = 17,
    Page = 18,
    Nav = 19,
    Head = 20,
    Text = 21,
    Note = 22,
    Word = 23,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Set {
    #[default]
    Panel,
    Menu,
}

const FIGURES: [Style; 4] = [Style::Value, Style::Row, Style::Count, Style::Detail];

const MENU: [Style; 11] = [
    Style::Caps,
    Style::Strong,
    Style::Title,
    Style::Mono,
    Style::HeroMenu,
    Style::Value,
    Style::Row,
    Style::Count,
    Style::Detail,
    Style::Label,
    Style::Step,
];

impl Set {
    fn holds(self, style: usize) -> bool {
        let own = (Style::Page as usize..=Style::Word as usize).contains(&style);
        match self {
            Set::Panel => !own,
            Set::Menu => own || MENU.iter().any(|&s| s as usize == style),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    Text,
    Title,
    Mono,
    Logo,
}

const STYLES: [(f32, i32, Family); 24] = [
    (size::TAG, 500, Family::Mono),
    (size::DETAIL, 500, Family::Text),
    (size::DETAIL, 600, Family::Text),
    (size::CARD_TITLE, 700, Family::Title),
    (size::LABEL, 500, Family::Mono),
    (62.0, 700, Family::Title),
    (84.0, 700, Family::Title),
    (36.0, 700, Family::Title),
    (34.0, 700, Family::Title),
    (26.0, 700, Family::Title),
    (24.0, 700, Family::Title),
    (15.0, 500, Family::Mono),
    (size::BODY, 500, Family::Mono),
    (size::DETAIL, 500, Family::Mono),
    (size::SMALL, 500, Family::Mono),
    (size::SMALL, 400, Family::Text),
    (size::LABEL, 400, Family::Text),
    (13.5, 500, Family::Text),
    (size::PAGE_TITLE, 700, Family::Title),
    (15.0, 500, Family::Text),
    (15.0, 600, Family::Text),
    (14.5, 400, Family::Text),
    (size::DETAIL, 400, Family::Text),
    (22.0, 800, Family::Logo),
];

use crate::overlay::design::tokens::size;

const WORD_SPACE: f32 = 0.27;

const COLOUR_WIDTH: u32 = 512;

const MARKS: [f32; 3] = [14.0, 28.0, 17.0];

const COPPER_FROM: f32 = 24.0;

const STEPS: usize = 4;

const STEPPED_UNDER: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Small = 0,
    Rail = 1,
    Corner = 2,
}

const EXTRA: [char; 42] = [
    '\u{2013}', '\u{2014}', '\u{2019}', '\u{2026}', '\u{2022}', '\u{2190}', '\u{2191}', '\u{2192}',
    '\u{2193}', '\u{2039}', '\u{203A}', '\u{202F}', '\u{221E}', '\u{2009}', '\u{2260}', '\u{153}',
    '\u{2018}', '\u{201C}', '\u{201D}', '\u{201E}', '\u{152}', '\u{25cb}', '\u{25cf}', '\u{401}',
    '\u{451}', '\u{2212}', 'Ą', 'ą', 'Ć', 'ć', 'Ę', 'ę', 'Ł', 'ł', 'Ń', 'ń', 'Ś', 'ś', 'Ź', 'ź',
    'Ż', 'ż',
];

const CYRILLIC: std::ops::RangeInclusive<u32> = 0x410..=0x44F;

const BEFORE_EXTRA: usize = 95 + 96 + 64;

fn slot(c: char) -> Option<usize> {
    let n = c as u32;
    match n {
        0x20..=0x7E => Some(n as usize - 0x20),
        0xA0..=0xFF => Some(n as usize - 0xA0 + 95),
        _ if CYRILLIC.contains(&n) => Some((n - *CYRILLIC.start()) as usize + 95 + 96),
        _ => EXTRA.iter().position(|&e| e == c).map(|i| BEFORE_EXTRA + i),
    }
}

const SLOTS: usize = BEFORE_EXTRA + EXTRA.len();

const GUESTS: usize = 256;

static ASKED: Mutex<BTreeSet<char>> = Mutex::new(BTreeSet::new());

fn asked_letters() -> MutexGuard<'static, BTreeSet<char>> {
    ASKED.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn ask(text: &str) -> bool {
    let mut asked = asked_letters();
    text.chars().filter(|&c| slot(c).is_none()).all(|c| asked.contains(&c) || asked.len() < GUESTS && asked.insert(c))
}

pub(crate) fn asked() -> usize {
    asked_letters().len()
}

fn char_of(slot: usize) -> char {
    match slot {
        0..95 => char::from(0x20 + slot as u8),
        95..191 => char::from(0xA0 + (slot - 95) as u8),
        191..BEFORE_EXTRA => char::from_u32(*CYRILLIC.start() + (slot - 191) as u32).unwrap_or('?'),
        _ => EXTRA[slot - BEFORE_EXTRA],
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Glyph {
    pub advance: f32,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub x: u32,
    pub y: u32,
    pub colour: bool,
}

pub(crate) struct Face {
    pub ascent: f32,
    pub descent: f32,
    pub cap: f32,
    glyphs: Vec<Option<Glyph>>,
    stepped: Vec<Option<[Glyph; STEPS - 1]>>,
    extra: &'static [char],
    guests: Arc<[char]>,
}

impl Face {
    pub fn glyph(&self, c: char) -> Option<&Glyph> {
        self.own(c).or_else(|| {
            let coming = self.place(c).is_none() && ask(c.encode_utf8(&mut [0; 4]));
            self.glyphs[slot(if coming { ' ' } else { '?' })?].as_ref()
        })
    }

    pub fn own(&self, c: char) -> Option<&Glyph> {
        self.glyphs[self.place(c)?].as_ref()
    }

    pub fn at(&self, c: char, pen: f32) -> Option<(&Glyph, f32)> {
        let glyph = self.glyph(c)?;
        let Some(stepped) = slot(c).and_then(|s| self.stepped.get(s)?.as_ref()) else { return Some((glyph, pen.round())) };
        let steps = (pen * STEPS as f32).round();
        let whole = (steps / STEPS as f32).floor();
        let step = (steps - whole * STEPS as f32) as usize;
        Some((if step == 0 { glyph } else { &stepped[step - 1] }, whole))
    }

    fn place(&self, c: char) -> Option<usize> {
        let extra = || self.extra.binary_search(&c).ok().map(|n| SLOTS + n);
        let guest = || self.guests.binary_search(&c).ok().map(|n| SLOTS + self.extra.len() + n);
        slot(c).or_else(extra).or_else(guest)
    }
}

pub(crate) struct Font {
    pub scale: f32,
    pub script: Script,
    pub asked: usize,
    pub faces: Vec<Face>,
    pub marks: Vec<Glyph>,
    pub width: u32,
    pub pixels: Vec<u8>,
    pub colours: Vec<u8>,
    pub colour_width: u32,
}

impl Font {
    pub fn face(&self, style: Style) -> &Face {
        &self.faces[style as usize]
    }

    pub fn mark(&self, m: Mark) -> &Glyph {
        &self.marks[m as usize]
    }

    pub fn measure(&self, style: Style, text: &str, tracking: f32) -> f32 {
        let face = self.face(style);
        let mut width = 0.0;
        let mut count = 0usize;
        for c in text.chars() {
            width += face.glyph(c).map_or(0.0, |g| g.advance);
            count += 1;
        }
        width + tracking * count.saturating_sub(1) as f32
    }
}

pub(crate) struct Shelf {
    width: u32,
    x: u32,
    y: u32,
    row: u32,
}

impl Shelf {
    pub fn new(width: u32) -> Shelf {
        Shelf { width, x: 1, y: 1, row: 0 }
    }

    pub fn place(&mut self, w: u32, h: u32) -> (u32, u32) {
        if self.x + w + 1 > self.width {
            self.x = 1;
            self.y += self.row + 1;
            self.row = 0;
        }
        let at = (self.x, self.y);
        self.x += w + 1;
        self.row = self.row.max(h);
        at
    }

    pub fn height(&self) -> u32 {
        self.y + self.row + 1
    }
}

fn family(collection: &IDWriteFontCollection, names: &[PCWSTR]) -> Option<(IDWriteFontFamily, usize)> {
    names.iter().enumerate().find_map(|(i, name)| {
        let mut index = 0;
        let mut exists = windows::core::BOOL(0);
        unsafe {
            collection.FindFamilyName(*name, &mut index, &mut exists).ok()?;
            if !exists.as_bool() {
                return None;
            }
            Some((collection.GetFontFamily(index).ok()?, i))
        }
    })
}

type Bitmap = (windows::Win32::Foundation::RECT, Vec<u8>);

fn rasterize(factory: &IDWriteFactory, face: &IDWriteFontFace, size: f32, index: u16, from: f32) -> Option<Bitmap> {
    let advance = 0.0f32;
    let run = DWRITE_GLYPH_RUN {
        fontFace: std::mem::ManuallyDrop::new(Some(face.clone())),
        fontEmSize: size,
        glyphCount: 1,
        glyphIndices: &index,
        glyphAdvances: &advance,
        glyphOffsets: std::ptr::null(),
        isSideways: false.into(),
        bidiLevel: 0,
    };
    let result = unsafe {
        let gray = factory.cast::<IDWriteFactory2>().ok().and_then(|f2| {
            let analysis = f2
                .CreateGlyphRunAnalysis(
                    &run,
                    None,
                    DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                    DWRITE_MEASURING_MODE_NATURAL,
                    DWRITE_GRID_FIT_MODE_DEFAULT,
                    DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                    from,
                    0.0,
                )
                .ok()?;
            let bounds = analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_ALIASED_1x1).ok()?;
            let (w, h) = (
                (bounds.right - bounds.left).max(0) as usize,
                (bounds.bottom - bounds.top).max(0) as usize,
            );
            let mut pixels = vec![0u8; w * h];
            if w * h > 0 {
                analysis.CreateAlphaTexture(DWRITE_TEXTURE_ALIASED_1x1, &bounds, &mut pixels).ok()?;
            }
            Some((bounds, pixels))
        });
        gray.or_else(|| {
            let analysis = factory
                .CreateGlyphRunAnalysis(
                    &run,
                    1.0,
                    None,
                    DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                    DWRITE_MEASURING_MODE_NATURAL,
                    from,
                    0.0,
                )
                .ok()?;
            let bounds = analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_CLEARTYPE_3x1).ok()?;
            let (w, h) = (
                (bounds.right - bounds.left).max(0) as usize,
                (bounds.bottom - bounds.top).max(0) as usize,
            );
            let mut three = vec![0u8; w * h * 3];
            if w * h > 0 {
                analysis
                    .CreateAlphaTexture(DWRITE_TEXTURE_CLEARTYPE_3x1, &bounds, &mut three)
                    .ok()?;
            }
            let pixels = three
                .chunks_exact(3)
                .map(|p| ((u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])) / 3) as u8)
                .collect();
            Some((bounds, pixels))
        })
    };
    let _ = std::mem::ManuallyDrop::into_inner(run.fontFace);
    result
}

fn wanted(style: usize, slot: usize) -> bool {
    let among = |styles: &[Style]| styles.iter().any(|&s| s as usize == style);
    if among(&[Style::Hero, Style::HeroWide, Style::HeroBand, Style::HeroMenu, Style::Second, Style::SecondWide]) {
        return slot < 95 && matches!(char_of(slot), '0'..='9' | '.' | ',');
    }
    if among(&FIGURES) {
        return slot < SLOTS;
    }
    !among(&[Style::Word]) || slot < 95 || slot < SLOTS && char_of(slot) == '\u{2026}'
}

const WORLD: [PCWSTR; 8] = [
    w!("Segoe UI"),
    w!("Microsoft YaHei UI"),
    w!("Yu Gothic UI"),
    w!("Malgun Gothic"),
    w!("Leelawadee UI"),
    w!("Nirmala UI"),
    w!("Segoe UI Symbol"),
    w!("Segoe UI Emoji"),
];

fn lend_letters(faces: &mut [Face], set: Set) {
    for to in FIGURES.map(|style| style as usize) {
        let apart = |from: usize| (STYLES[from].0 - STYLES[to].0).abs();
        let from = (0..STYLES.len())
            .rev()
            .filter(|&s| set.holds(s) && STYLES[s].2 == Family::Text && STYLES[s].1 < chinese::STRONG)
            .min_by(|&a, &b| apart(a).total_cmp(&apart(b)));
        if let Some(from) = from {
            let lent = faces[from].glyphs[SLOTS..].to_vec();
            faces[to].glyphs[SLOTS..].copy_from_slice(&lent);
        }
    }
}

struct Loaded {
    face: IDWriteFontFace,
    metrics: DWRITE_FONT_METRICS,
    indices: Vec<u16>,
    designs: Vec<DWRITE_GLYPH_METRICS>,
}

fn load(face: IDWriteFontFace, codepoints: &[u32]) -> windows::core::Result<Loaded> {
    unsafe {
        let mut metrics = DWRITE_FONT_METRICS::default();
        face.GetMetrics(&mut metrics);
        let mut indices = vec![0u16; codepoints.len()];
        face.GetGlyphIndices(codepoints.as_ptr(), codepoints.len() as u32, indices.as_mut_ptr())?;
        let mut designs = vec![DWRITE_GLYPH_METRICS::default(); indices.len()];
        face.GetDesignGlyphMetrics(indices.as_ptr(), indices.len() as u32, designs.as_mut_ptr(), false)?;
        Ok(Loaded { face, metrics, indices, designs })
    }
}

fn system_face(family: &IDWriteFontFamily, weight: i32) -> windows::core::Result<IDWriteFontFace> {
    unsafe {
        family
            .GetFirstMatchingFont(DWRITE_FONT_WEIGHT(weight), DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)?
            .CreateFontFace()
    }
}

fn system_fonts() -> windows::core::Result<(IDWriteFactory, IDWriteFontCollection)> {
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mut collection = None;
        factory.GetSystemFontCollection(&mut collection, false)?;
        Ok((factory, collection.ok_or_else(windows::core::Error::empty)?))
    }
}

pub(crate) fn build(scale: f32, script: Script, set: Set) -> windows::core::Result<Font> {
    let scale = scale.clamp(0.25, 4.0);
    let (factory, collection) = system_fonts()?;
    let (extra, chinese) = if script == Script::Chinese {
        let faces = chinese::faces(&collection).ok_or_else(windows::core::Error::empty)?;
        (chinese::characters(), Some(faces))
    } else {
        (&[][..], None)
    };
    let embedded = Embedded::new(&factory)
        .map_err(|e| tracing::warn!(error = %e, "overlay: the embedded typefaces could not be loaded, the system's are used"))
        .ok();
    let text_names = [w!("Segoe UI Variable Text"), w!("Segoe UI"), w!("Tahoma"), w!("Arial")];
    let display_names = [w!("Segoe UI Variable Display"), w!("Segoe UI"), w!("Tahoma"), w!("Arial")];
    let mono_names = [w!("Cascadia Mono"), w!("Consolas"), w!("Segoe UI")];
    let (text_family, _) = family(&collection, &text_names).ok_or_else(windows::core::Error::empty)?;
    let display_family = family(&collection, &display_names).map_or_else(|| text_family.clone(), |(f, _)| f);
    let mono_family = family(&collection, &mono_names).map_or_else(|| text_family.clone(), |(f, _)| f);
    let guests: Arc<[char]> = asked_letters().iter().copied().collect();
    let guest_codes: Vec<u32> = guests.iter().copied().map(u32::from).collect();
    let world: Vec<Loaded> = WORLD
        .iter()
        .filter(|_| !guests.is_empty())
        .filter_map(|&name| load(system_face(&family(&collection, &[name])?.0, 400).ok()?, &guest_codes).ok())
        .collect();
    let codepoints: Vec<u32> = (0..SLOTS).map(|s| char_of(s) as u32).chain(guest_codes).collect();
    let chinese = chinese
        .map(|(plain, strong)| {
            let codes: Vec<u32> = extra.iter().copied().map(u32::from).collect();
            Ok::<_, windows::core::Error>((load(plain, &codes)?, load(strong, &codes)?))
        })
        .transpose()?;
    let mut shelf = Shelf::new(1024);
    let mut bitmaps = Vec::new();
    let mut faces = Vec::new();
    for (style, &(size, weight, kind)) in STYLES.iter().enumerate() {
        if !set.holds(style) {
            let glyphs = vec![None; SLOTS + extra.len() + guests.len()];
            faces.push(Face { ascent: 0.0, descent: 0.0, cap: 0.0, glyphs, stepped: Vec::new(), extra, guests: guests.clone() });
            continue;
        }
        let px = (size * scale * 2.0).round() / 2.0;
        let file = match kind {
            Family::Text => File::text(weight),
            Family::Title => File::Title,
            Family::Mono => File::mono(weight),
            Family::Logo => File::Logo,
        };
        let system = match kind {
            Family::Text => &text_family,
            Family::Title | Family::Logo => &display_family,
            Family::Mono => &mono_family,
        };
        let own = embedded.as_ref().and_then(|e| e.face(file).ok());
        let primary = own.map_or_else(|| system_face(system, weight), Ok)?;
        let primary = load(primary, &codepoints)?;
        let second = match kind {
            Family::Title | Family::Logo => embedded.as_ref().and_then(|e| e.face(File::SemiBold).ok()),
            Family::Text | Family::Mono => None,
        };
        let fallback = load(second.map_or_else(|| system_face(&text_family, weight), Ok)?, &codepoints)?;
        let em = |l: &Loaded| px / f32::from(l.metrics.designUnitsPerEm.max(1));
        let mut glyphs = Vec::with_capacity(SLOTS + extra.len() + guests.len());
        let mut stepped = vec![None; if px < STEPPED_UNDER { SLOTS } else { 0 }];
        let latin = |s: usize| [&primary, &fallback].into_iter().find(|face| face.indices[s] != 0);
        let fixed = (0..SLOTS).map(|s| (latin(s), s));
        let more = chinese.iter().flat_map(|(plain, strong)| {
            (0..extra.len()).map(move |s| {
                let heavy = weight >= chinese::STRONG && strong.indices[s] != 0;
                (Some(if heavy { strong } else { plain }), s)
            })
        });
        let named = (0..guests.len()).map(|n| match latin(SLOTS + n) {
            Some(face) => (Some(face), SLOTS + n),
            None => (world.iter().find(|face| face.indices[n] != 0), n),
        });
        for (slot, (from, index_in_face)) in fixed.chain(more).chain(named).enumerate() {
            let Some(from) = from.filter(|from| from.indices[index_in_face] != 0 && wanted(style, slot)) else {
                glyphs.push(None);
                continue;
            };
            let index = from.indices[index_in_face];
            let advance = from.designs[index_in_face].advanceWidth as f32 * em(from);
            let mut drawn = |offset: f32| {
                let Some((bounds, pixels)) = rasterize(&factory, &from.face, px, index, offset) else {
                    return Glyph { advance, ..Default::default() };
                };
                let (w, h) = (
                    (bounds.right - bounds.left).max(0) as u32,
                    (bounds.bottom - bounds.top).max(0) as u32,
                );
                let (x, y) = if w * h > 0 { shelf.place(w, h) } else { (0, 0) };
                if w * h > 0 {
                    bitmaps.push((x, y, w, h, pixels));
                }
                Glyph { advance, left: bounds.left, top: bounds.top, width: w, height: h, x, y, colour: false }
            };
            glyphs.push(Some(drawn(0.0)));
            if let Some(steps) = stepped.get_mut(slot) {
                *steps = Some(std::array::from_fn(|n| drawn((n + 1) as f32 / STEPS as f32)));
            }
        }
        if kind == Family::Mono {
            let figures: Vec<usize> = ('0'..='9').filter_map(slot).collect();
            let widest = figures.iter().filter_map(|&s| glyphs[s].map(|g| g.advance)).fold(0.0f32, f32::max);
            for &s in &figures {
                let steps = stepped.get_mut(s).and_then(Option::as_mut).into_iter().flatten();
                for g in glyphs[s].iter_mut().chain(steps) {
                    g.left += ((widest - g.advance) / 2.0).round() as i32;
                    g.advance = widest;
                }
            }
        }
        if matches!(kind, Family::Text | Family::Title) {
            for c in [' ', '\u{a0}'] {
                if let Some(g) = slot(c).and_then(|s| glyphs[s].as_mut()) {
                    g.advance = g.advance.max((px * WORD_SPACE).round());
                }
            }
        }
        for (steps, glyph) in stepped.iter_mut().zip(&glyphs) {
            if let (Some(steps), Some(glyph)) = (steps, glyph) {
                steps.iter_mut().for_each(|step| step.advance = glyph.advance);
            }
        }
        let e = em(&primary);
        faces.push(Face {
            ascent: f32::from(primary.metrics.ascent) * e,
            descent: f32::from(primary.metrics.descent) * e,
            cap: f32::from(primary.metrics.capHeight) * e,
            glyphs,
            stepped,
            extra,
            guests: guests.clone(),
        });
    }
    drop(embedded);
    lend_letters(&mut faces, set);
    let mut marks = Vec::with_capacity(MARKS.len());
    let mut colour_shelf = Shelf::new(COLOUR_WIDTH);
    let mut colour_maps = Vec::new();
    for &h in &MARKS {
        let height = (h * scale).round();
        let copper = (h >= COPPER_FROM).then(|| super::mark::copper(height)).flatten();
        let glyph = match copper {
            Some((w, mh, pixels)) => {
                let (x, y) = colour_shelf.place(w, mh);
                colour_maps.push((x, y, w, mh, pixels));
                Glyph { advance: w as f32, width: w, height: mh, x, y, colour: true, ..Default::default() }
            }
            None => {
                let (w, mh, pixels) = super::mark::flat(height);
                let (x, y) = shelf.place(w, mh);
                bitmaps.push((x, y, w, mh, pixels));
                Glyph { advance: w as f32, width: w, height: mh, x, y, colour: false, ..Default::default() }
            }
        };
        marks.push(glyph);
    }
    let colour_height = colour_shelf.height();
    let mut colours = vec![0u8; (COLOUR_WIDTH * colour_height * 4) as usize];
    for (x, y, w, h, bitmap) in colour_maps {
        for row in 0..h {
            let at = (((y + row) * COLOUR_WIDTH + x) * 4) as usize;
            let from = (row * w * 4) as usize;
            colours[at..at + (w * 4) as usize].copy_from_slice(&bitmap[from..from + (w * 4) as usize]);
        }
    }
    let width = 1024;
    let height = shelf.height().next_multiple_of(4);
    let mut pixels = vec![0u8; (width * height) as usize];
    for (x, y, w, h, bitmap) in bitmaps {
        for row in 0..h {
            let at = ((y + row) * width + x) as usize;
            pixels[at..at + w as usize].copy_from_slice(&bitmap[(row * w) as usize..((row + 1) * w) as usize]);
        }
    }
    Ok(Font {
        scale,
        script,
        asked: guests.len(),
        faces,
        marks,
        width,
        pixels,
        colours,
        colour_width: COLOUR_WIDTH,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::panel::draw::{DrawList, Rgba};

    fn centre(font: &Font, g: &Glyph) -> f32 {
        let ink = |x: u32| (0..g.height).map(|y| f32::from(font.pixels[((g.y + y) * font.width + g.x + x) as usize])).sum::<f32>();
        let (sum, weighed) = (0..g.width).fold((0., 0.), |(sum, weighed), x| (sum + ink(x), weighed + ink(x) * (x as f32 + 0.5)));
        g.left as f32 + weighed / sum
    }

    #[test]
    fn a_small_letter_stands_within_a_quarter_of_a_pixel_of_its_place() {
        let font = build(1., Script::Latin, Set::Panel).unwrap();
        for style in [Style::Fine, Style::Label, Style::Step, Style::Count, Style::Detail] {
            let face = font.face(style);
            for c in "aeilmnopqrstuvéç0123456789,.%".chars() {
                let still = centre(&font, face.glyph(c).unwrap());
                for eighth in -8..=8 {
                    let pen = 40. + eighth as f32 / 8.;
                    let (g, left) = face.at(c, pen).unwrap();
                    let stands = left + centre(&font, g) - still;
                    assert!((stands - pen).abs() < 0.25, "{style:?} {c} at {pen}: {stands}");
                }
            }
        }
        let (large, left) = font.face(Style::HeroWide).at('6', 40.4).unwrap();
        assert_eq!((left, large.x), (40., font.face(Style::HeroWide).glyph('6').unwrap().x));
    }

    #[test]
    fn a_text_ends_where_it_was_measured() {
        for (script, text) in [
            (Script::Latin, "la plus longue 18,9 ms, 1 % bas"),
            (Script::Cyrillic, "низкая задержка 0:42 в игре"),
            (Script::Chinese, "低延迟 Series X 0:42"),
        ] {
            for set in [Set::Panel, Set::Menu] {
                let font = build(1.25, script, set).unwrap();
                for style in [Style::Label, Style::Count, Style::Detail, Style::Step] {
                    for x in [12., 12.3, 12.6] {
                        let end = DrawList::new().text(&font, style, x, 20., text, Rgba::hex(0xffffff, 1.), 0.);
                        let measured = font.measure(style, text, 0.);
                        assert!((end - x - measured).abs() < 0.01, "{style:?} {text}: {} of {measured}", end - x);
                    }
                }
            }
        }
    }

    #[test]
    fn a_name_in_another_alphabet_is_drawn_once_asked_for() {
        let name = "Динаміки, スピーカー, 스피커, Ηχεία, fülhallgató ők, Ğ";
        let guests: BTreeSet<char> = name.chars().filter(|&c| slot(c).is_none()).collect();
        assert!(guests.len() > 12 && ask(name));
        for set in [Set::Menu, Set::Panel] {
            let font = build(1., Script::Latin, set).unwrap();
            assert!(font.asked >= guests.len());
            for style in [Style::Label, Style::Step, Style::Count, Style::Detail] {
                for c in name.chars() {
                    assert!(font.face(style).own(c).is_some_and(|glyph| glyph.advance > 0.), "{set:?} {style:?} {c}");
                }
            }
        }
    }
}
