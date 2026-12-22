// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::preparation::View;
use crate::overlay::design::{pal, tokens};
use crate::overlay::menu::font::{Font, Mark, Style};
use crate::overlay::panel::draw::{DrawList, Rect};
use crate::overlay::panel::gpu::Buffer;
use crate::overlay::panel::{Fonts, PAINTER, painter};
use crate::overlay::kit;
use crate::presentation::splash::lockup;

struct Drawing {
    fonts: Fonts,
    list: DrawList,
}

static DRAWING: Mutex<Option<Drawing>> = Mutex::new(None);

pub(in crate::overlay) fn record_curtain(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    size: [u32; 2],
) -> Option<Vec<Arc<Buffer>>> {
    let view = super::preparation::current();
    let mut held = DRAWING.lock().unwrap_or_else(|e| e.into_inner());
    let d = held.get_or_insert_with(|| Drawing { fonts: Fonts::default(), list: DrawList::new() });
    let (w, h) = (size[0] as f32, size[1] as f32);
    let glyphs = d.fonts.at(((h / 1080.0 * 4.0).round() / 4.0).clamp(0.5, 4.0));
    let mut making = PAINTER.lock().unwrap_or_else(|e| e.into_inner());
    let painter = painter(&mut making, format)?;
    let pipeline = painter.pipeline(host, format)?;
    let (font, atlas) = glyphs?;
    if view.cover == 0 {
        return None;
    }
    let out = &mut d.list;
    out.clear();
    out.fade = f32::from(view.cover) / 255.0;
    fullscreen(out, &font, view, w, h, crate::presentation::splash::clock());
    let buffer = painter.upload(host, &out.verts)?;
    let quads = out.quads();
    painter.draw(host, list, back, format, size, &pipeline, &atlas, &font, &[(&*buffer, quads)], None);
    Some(vec![atlas, buffer])
}

fn fullscreen(out: &mut DrawList, font: &Font, view: View, w: f32, h: f32, t: f32) {
    out.rect(Rect::new(0.0, 0.0, w, h), kit::ink(pal().base, 1.0));
    {
        use tokens::gradient::sky::{glows_0 as a, glows_1 as b, glows_2 as c};
        for (color, strength, centre, radius) in [
            (a::COLOR, a::ALPHA, a::CENTER, a::RADIUS),
            (b::COLOR, b::ALPHA, b::CENTER, b::RADIUS),
            (c::COLOR, c::ALPHA, c::CENTER, c::RADIUS),
        ] {
            out.glow(
                [centre[0] * w, centre[1] * h],
                [radius[0] * w, radius[1] * h],
                kit::ink(color, strength),
            );
        }
    }
    let s = font.scale;
    let cx = w / 2.0;
    let mark = *font.mark(Mark::Large);
    let top = h / 2.0 - mark.height as f32 - 18.0 * s;
    out.mark(font, Mark::Large, (cx - mark.advance / 2.0).round(), top.round(), kit::ink(pal().accent, 1.0));
    let title = h / 2.0 + 22.0 * s;
    let words = crate::overlay::perf::translated(if view.shaders { "sign.shaders" } else { "sign.world" });
    out.text_centred(font, Style::Title, cx, title, &words, kit::ink(pal().ink, 1.0));
    let bar = Rect::new((cx - 140.0 * s).round(), (title + 22.0 * s).round(), (280.0 * s).round(), (3.0 * s).max(2.0).round());
    let (from, to) = view.bar.map_or_else(|| lockup::glide(t), |done| (0.0, f32::from(done) / 100.0));
    kit::progress(out, bar, from, to);
}
