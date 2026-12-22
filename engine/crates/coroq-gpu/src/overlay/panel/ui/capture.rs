// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::Host;
use crate::overlay::menu::font;
use crate::overlay::panel::given::{self, State};
use crate::overlay::panel::gpu::{self, Buffer};
use crate::overlay::panel::scale;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

pub(in crate::overlay) fn draw(
    host: &Host,
    list: &ID3D12GraphicsCommandList,
    target: &ID3D12Resource,
    format: DXGI_FORMAT,
    size: [u32; 2],
) -> Vec<Arc<Buffer>> {
    let banded = crate::overlay::SIMPLE_TOP_CENTER.load(Relaxed);
    let (state, factor) = if banded { (State::Generation, 1.25) } else { (State::Limit, 2.0) };
    let view = if banded && scale::holds(size, factor, FIRST_UNITS[View::Band as usize][0]) { View::Band } else { View::Simple };
    let sample = given::sample(state, Words::load());
    let font = font::build(factor, crate::presentation::window::script(), font::Set::Panel).unwrap();
    let input = Inputs {
        font: &font,
        sample: &sample,
        info: None,
        size,
        view,
        hidden: 0,
        large_rendered: false,
        fast: false,
        key: true,
        opacity: f32::from(crate::overlay::SIMPLE_OPACITY.load(Relaxed)) / 100.0,
        place: if view == View::Band { Place::TopCentre } else { Place::of(crate::overlay::CORNER.load(Relaxed)) },
        run: None,
        widest: &band::Widest::default(),
        ease: 1.0,
        fade: 1.0,
    };
    let mut out = DrawList::new();
    let (rect, at) = corner(&mut out, &input);
    assert!(rect.x > 0.0 && rect.y > 0.0 && rect.right() < size[0] as f32 && rect.bottom() < size[1] as f32);
    let at = at.unwrap();
    figures::graph(&mut out, &font, &given::frames(state, view), at.rect, &at.guides, &mut 0.0, at.bare);
    let mut making = crate::overlay::panel::PAINTER.lock().unwrap();
    let painter = crate::overlay::panel::painter(&mut making, format).expect("capture menu first");
    let pipeline = painter.pipeline(host, format).unwrap();
    let atlas = Arc::new(gpu::atlas(host, &font).unwrap());
    let vertices = painter.upload(host, &out.verts).unwrap();
    painter.draw(host, list, target, format, size, &pipeline, &atlas, &font, &[(&vertices, out.quads())], None);
    vec![atlas, vertices]
}
