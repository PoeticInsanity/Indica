// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(feature = "overlay-shot")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::preparation::View;
use super::stand::Stand;
use crate::host::Host;
use crate::overlay::design::pal;
use crate::overlay::menu::font::{Font, Glyph, Style};
use crate::overlay::panel::draw::{DrawList, Rect, Rgba};
use crate::overlay::panel::gpu::{self, Buffer, Painter};
use crate::overlay::panel::{Fonts, PAINTER, painter};
use crate::overlay::{figures, kit};
use crate::presentation::splash::lockup::{self, BAR, BAR_RADIUS, GLOW, GLOW_STOPS, LINE, Lockup, MARGIN, TRACK};
use crate::presentation::splash::mask::{self, Mask};
use crate::presentation::splash::{clock, logotype, mark, still};
use crate::presentation::window::Script;

const HALO_SIDES: usize = 64;

struct Art {
    stand: Stand,
    lockup: Lockup,
    sheet: Font,
    atlas: Arc<Buffer>,
}

impl Art {
    fn new(host: &Host, stand: Stand) -> Option<Art> {
        let (lockup, word) = logotype::draw(stand.at, stand.scale)
            .map_err(|e| tracing::warn!(error = %e, "world curtain: the logotype could not be drawn"))
            .ok()?;
        let ring = mask::fill(&mark::ring(&lockup.place.scaled(stand.scale, stand.at)).points());
        let sheet = sheet(&[ring, word]);
        let atlas = Arc::new(gpu::atlas(host, &sheet)?);
        Some(Art { stand, lockup, sheet, atlas })
    }
}

#[derive(Default)]
struct Drawing {
    fonts: Fonts,
    art: Option<Art>,
    refused: Option<Stand>,
    list: DrawList,
}

static DRAWING: Mutex<Option<Drawing>> = Mutex::new(None);

struct Canvas<'a> {
    host: &'a Host,
    list: &'a ID3D12GraphicsCommandList,
    back: &'a ID3D12Resource,
    format: DXGI_FORMAT,
    size: [u32; 2],
    painter: &'a mut Painter,
    pipeline: ID3D12PipelineState,
    kept: Vec<Arc<Buffer>>,
}

impl Canvas<'_> {
    fn paint(&mut self, out: &DrawList, font: &Font, atlas: &Arc<Buffer>) {
        let Some(buffer) = self.painter.upload(self.host, &out.verts) else { return };
        let quads = [(&*buffer, out.quads())];
        self.painter.draw(self.host, self.list, self.back, self.format, self.size, &self.pipeline, atlas, font, &quads, None);
        self.kept.extend([atlas.clone(), buffer]);
    }
}

pub(in crate::overlay) fn record_curtain(
    host: &Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    size: [u32; 2],
) -> Option<Vec<Arc<Buffer>>> {
    let view = super::preparation::current();
    let mut held = DRAWING.lock().unwrap_or_else(|e| e.into_inner());
    let Drawing { fonts, art, refused, list: out } = held.get_or_insert_with(Drawing::default);
    let stand = Stand::now(size);
    let glyphs = fonts.at(stand.scale);
    if art.as_ref().is_none_or(|art| art.stand != stand) && *refused != Some(stand) {
        *art = Art::new(host, stand);
        *refused = art.is_none().then_some(stand);
    }
    let art = art.as_ref();
    let mut making = PAINTER.lock().unwrap_or_else(|e| e.into_inner());
    let painter = painter(&mut making, format)?;
    let pipeline = painter.pipeline(host, format)?;
    if view.cover == 0 {
        return None;
    }
    let mut canvas = Canvas { host, list, back, format, size, painter, pipeline, kept: Vec::new() };
    let (t, still, fade) = (clock(), still(), f32::from(view.cover) / 255.0);
    let (font, atlas) = match (art, &glyphs) {
        (Some(art), _) => (&art.sheet, &art.atlas),
        (None, Some((font, atlas))) => (&**font, atlas),
        (None, None) => return None,
    };
    let start = |out: &mut DrawList| {
        out.clear();
        out.fade = fade;
    };
    start(out);
    backdrop(out, size.map(|side| side as f32));
    if let Some(art) = art {
        halo(out, art, lockup::glow_strength(t, still));
        let [ring, _] = lockup::tones();
        stamp(out, &art.sheet, &[kit::ink(ring, 1.0), kit::ink(pal().ink, 1.0)]);
    }
    bar(out, &stand, view, t);
    canvas.paint(out, font, atlas);
    if let Some(art) = art {
        let (sheet, tones) = drop(art, &if still { mark::rest() } else { mark::pose(t) });
        if let Some(atlas) = canvas.painter.upload(host, &sheet.pixels) {
            start(out);
            stamp(out, &sheet, &tones);
            canvas.paint(out, &sheet, &atlas);
        }
    }
    if let Some((font, atlas)) = &glyphs {
        start(out);
        sentence(out, font, &stand, view);
        canvas.paint(out, font, atlas);
    }
    #[cfg(feature = "overlay-shot")]
    WHOLE.store(art.is_some() && glyphs.is_some_and(|(font, _)| font.scale == stand.scale), Ordering::Release);
    Some(canvas.kept)
}

#[cfg(feature = "overlay-shot")]
static WHOLE: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "overlay-shot")]
pub(super) fn whole() -> bool {
    WHOLE.load(Ordering::Acquire)
}

fn backdrop(out: &mut DrawList, [w, h]: [f32; 2]) {
    out.rect(Rect::new(0.0, 0.0, w, h), kit::ink(pal().base, 1.0));
    for glow in lockup::sky() {
        let ([x, y], [rx, ry]) = (glow.centre, glow.radii);
        out.glow([x * w, y * h], [rx * w, ry * h], kit::ink(glow.tone, glow.strength));
    }
}

fn halo(out: &mut DrawList, art: &Art, strength: f32) {
    let light = lockup::light();
    let [cx, cy] = art.lockup.glow;
    let rim = |side: usize, reach: f32| {
        let (sin, cos) = (side as f32 / HALO_SIDES as f32 * std::f32::consts::TAU).sin_cos();
        art.stand.point([cx + GLOW[0] * reach * cos, cy + GLOW[1] * reach * sin])
    };
    for pair in GLOW_STOPS.windows(2) {
        let [(near, a), (far, b)] = [pair[0], pair[1]];
        let [a, b] = [a, b].map(|alpha| kit::ink(light, alpha * strength));
        for side in 0..HALO_SIDES {
            out.quad_colours([rim(side, near), rim(side + 1, near), rim(side, far), rim(side + 1, far)], [a, a, b, b]);
        }
    }
}

fn sheet(masks: &[Mask]) -> Font {
    let width = masks.iter().map(|mask| mask.width).max().unwrap_or(1).next_multiple_of(4);
    let (mut pixels, mut marks) = (Vec::new(), Vec::new());
    for mask in masks {
        let y = pixels.len() as u32 / width;
        marks.push(Glyph { left: mask.left, top: mask.top, width: mask.width, height: mask.height, y, ..Glyph::default() });
        for row in mask.pixels.chunks_exact(mask.width.max(1) as usize) {
            pixels.extend_from_slice(row);
            pixels.resize(pixels.len().next_multiple_of(width as usize), 0);
        }
    }
    Font { scale: 1.0, script: Script::Latin, asked: 0, faces: Vec::new(), marks, width, pixels, colours: Vec::new(), colour_width: 1 }
}

fn stamp(out: &mut DrawList, sheet: &Font, tones: &[Rgba]) {
    for (glyph, &tone) in sheet.marks.iter().zip(tones) {
        out.atlas_box(glyph.left as f32, glyph.top as f32, glyph, tone);
    }
}

fn drop(art: &Art, pose: &mark::Pose) -> (Font, Vec<Rgba>) {
    let place = art.lockup.place.scaled(art.stand.scale, art.stand.at);
    let [_, tone] = lockup::tones();
    let bead = mark::bead(&place, pose).map(|bead| (bead, pose.opacity));
    let shapes = bead.into_iter().chain([(mark::drop(&place, pose), 1.0)]);
    let (masks, tones): (Vec<_>, Vec<_>) = shapes.map(|(shape, opacity)| (mask::fill(&shape.points()), kit::ink(tone, opacity))).unzip();
    (sheet(&masks), tones)
}

fn bar(out: &mut DrawList, stand: &Stand, view: View, t: f32) {
    let s = stand.scale;
    let [x, y] = stand.point([MARGIN, BAR[0]]);
    let rail = Rect::new(x, y, stand.width(), BAR[1] * s);
    out.round(rail, BAR_RADIUS * s, kit::ink(pal().ink, TRACK));
    let (from, to) = view.bar.map_or_else(|| lockup::glide(t), |done| (0.0, f32::from(done.min(100)) / 100.0));
    if to <= from {
        return;
    }
    let [cold, warm] = lockup::fill();
    let (left, right) = (kit::mix(cold, warm, from), kit::mix(cold, warm, to));
    let done = Rect::new(x + rail.w * from, y, rail.w * (to - from), rail.h);
    out.round_shade(done, BAR_RADIUS * s, [left, right, left, right]);
}

fn sentence(out: &mut DrawList, font: &Font, stand: &Stand, view: View) {
    let words = crate::overlay::perf::translated(if view.shaders { "sign.shaders" } else { "sign.world" });
    let [x, top] = stand.point([MARGIN, LINE[0]]);
    let base = figures::base_in(font, Style::Step, top, LINE[1] * stand.scale);
    out.text(font, Style::Step, x, base, &words, kit::ink(pal().ink, 1.0), 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_keeps_every_mask_whole() {
        let mask = |left, width: u32, height: u32, value| Mask { left, top: 5, width, height, pixels: vec![value; (width * height) as usize] };
        let sheet = sheet(&[mask(-3, 5, 2, 90), mask(12, 9, 3, 200)]);
        assert_eq!((sheet.width, sheet.pixels.len()), (12, 60));
        let at = |glyph: &Glyph, x: u32, y: u32| sheet.pixels[((glyph.y + y) * sheet.width + glyph.x + x) as usize];
        let [first, second] = [&sheet.marks[0], &sheet.marks[1]];
        assert_eq!([at(first, 0, 0), at(first, 4, 1), at(first, 5, 1)], [90, 90, 0]);
        assert_eq!([at(second, 0, 0), at(second, 8, 2), at(second, 9, 2)], [200, 200, 0]);
        assert_eq!((first.left, second.left, second.top), (-3, 12, 5));
    }
}
