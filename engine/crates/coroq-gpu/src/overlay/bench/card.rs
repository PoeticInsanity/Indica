// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use super::super::glass::Pane;
use super::super::menu::font::Font;
use super::super::panel::draw::{DrawList, Vertex};
use super::super::panel::gpu::Buffer;
use super::super::panel::ui::{Place, benchmark};
use super::super::panel::{Fonts, PAINTER, painter, scale};
use super::{LOOK, Look, OUTPUT, REVISION};

static FONT: Mutex<Option<Arc<Font>>> = Mutex::new(None);
static PREPARED: Mutex<Option<Arc<Prepared>>> = Mutex::new(None);
pub(super) static DRAWN: AtomicU32 = AtomicU32::new(0);

struct Prepared {
    revision: u64,
    size: [u32; 2],
    font: Arc<Font>,
    verts: Vec<Vertex>,
    panes: Vec<Pane>,
    quads: usize,
}

struct Laid {
    revision: u64,
    size: [u32; 2],
    font: Arc<Font>,
    buffer: Arc<Buffer>,
    panes: Vec<Pane>,
    quads: usize,
}

struct Drawing {
    fonts: Fonts,
    laid: Option<Laid>,
    out: DrawList,
    given: Option<Arc<Font>>,
}

static DRAWING: Mutex<Option<Drawing>> = Mutex::new(None);

#[cfg(feature = "overlay-shot")]
pub(super) fn settled() -> bool {
    DRAWING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|d| d.laid.is_some() && d.fonts.idle())
}

pub(super) type LaidFrom = Option<(u64, [u32; 2], usize)>;

pub(super) fn shows(look: &Look) -> bool {
    look.results.is_some() || !super::super::perf::advanced()
}

fn lay_out(out: &mut DrawList, font: &Font, look: &Look, size: [u32; 2]) {
    let place = Place::of(super::super::BENCH_PLACE.load(Ordering::Relaxed));
    benchmark::card(out, font, look, size, place, super::super::FLOW_SHOWN.load(Ordering::Relaxed));
}

pub(super) fn prepare(from: &mut LaidFrom, layout: &mut DrawList, look: Option<&Arc<Look>>) {
    let Some(look) = look.filter(|l| shows(l)) else {
        return;
    };
    let Some(font) = FONT.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return;
    };
    let o = OUTPUT.load(Ordering::Relaxed);
    let size = [(o >> 32) as u32, (o & 0xffff_ffff) as u32];
    let revision = REVISION.load(Ordering::Acquire);
    let now = (revision, size, Arc::as_ptr(&font) as usize);
    if size[0] == 0 || size[1] == 0 || *from == Some(now) {
        return;
    }
    layout.clear();
    lay_out(layout, &font, look, size);
    let quads = layout.quads();
    let prepared = Arc::new(Prepared {
        revision,
        size,
        font,
        verts: std::mem::take(&mut layout.verts),
        panes: std::mem::take(&mut layout.panes),
        quads,
    });
    let old = PREPARED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .replace(prepared);
    drop(old);
    *from = Some(now);
}

pub(in crate::overlay) fn record(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    size: [u32; 2],
) -> Option<Vec<Arc<Buffer>>> {
    if size[0] == 0 || size[1] == 0 {
        return None;
    }
    OUTPUT.store(
        (u64::from(size[0]) << 32) | u64::from(size[1]),
        Ordering::Relaxed,
    );
    let look = LOOK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .filter(|l| shows(l))?;
    let revision = REVISION.load(Ordering::Acquire);
    let mut drawing = DRAWING.lock().unwrap_or_else(|e| e.into_inner());
    let d = drawing.get_or_insert_with(|| Drawing {
        fonts: Fonts::default(),
        laid: None,
        out: DrawList::new(),
        given: None,
    });
    let mut making = PAINTER.lock().unwrap_or_else(|e| e.into_inner());
    let painter = painter(&mut making, format)?;
    let pipeline = painter.pipeline(host, format)?;
    let factor = super::super::panel_scale();
    let (font, atlas) = d.fonts.at(scale::scale_for(size, scale::shown(), factor, benchmark::UNIT))?;
    if !d.given.as_ref().is_some_and(|f| Arc::ptr_eq(f, &font)) {
        *FONT.lock().unwrap_or_else(|e| e.into_inner()) = Some(font.clone());
        d.given = Some(font.clone());
    }
    let same = |l: &Laid, revision: u64| {
        l.revision == revision && l.size == size && Arc::ptr_eq(&l.font, &font)
    };
    let prepared = PREPARED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .filter(|p| p.size == size && Arc::ptr_eq(&p.font, &font));
    if let Some(p) = prepared {
        if !d.laid.as_ref().is_some_and(|l| same(l, p.revision)) {
            d.laid = painter.upload(host, &p.verts).map(|buffer| Laid {
                revision: p.revision,
                size,
                font: font.clone(),
                buffer,
                panes: p.panes.clone(),
                quads: p.quads,
            });
        }
    } else if !d.laid.as_ref().is_some_and(|l| same(l, revision)) {
        let out = &mut d.out;
        out.clear();
        lay_out(out, &font, &look, size);
        d.laid = painter.upload(host, &out.verts).map(|buffer| Laid {
            revision,
            size,
            font: font.clone(),
            buffer,
            panes: out.panes.clone(),
            quads: out.quads(),
        });
    }
    let laid = d.laid.as_ref()?;
    let behind = super::super::glass::prepare(host, list, back, format, size, &laid.panes);
    painter.draw(host, list, back, format, size, &pipeline, &atlas, &font, &[(&*laid.buffer, laid.quads)], behind.as_ref());
    DRAWN.fetch_add(1, Ordering::Relaxed);
    let mut kept = vec![atlas, laid.buffer.clone()];
    kept.extend(behind.iter().flat_map(super::super::glass::Backdrop::kept));
    Some(kept)
}
