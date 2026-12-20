// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::overlay::limiter::Limit;
use crate::overlay::menu::font::{Font, Style};

use super::super::draw::DrawList;
use super::super::words::Words;
use super::palette::*;
use super::{c, fit_left, fit_right};

pub(super) fn line(
    out: &mut DrawList,
    font: &Font,
    w: &Words,
    limit: Option<Limit>,
    x: f32,
    y: f32,
    width: f32,
    s: f32,
) -> f32 {
    let Some(limit) = limit else { return y };
    let small = font.face(Style::Small);
    let base = (y + small.cap).round();
    let end = fit_left(
        out,
        font,
        Style::Small,
        x,
        base,
        &w.limiter,
        width * 0.5,
        c(MUTED, 1.0),
    );
    let tone = match limit {
        Limit::Unknown => MUTED,
        Limit::Gpu | Limit::Vram | Limit::Ram | Limit::Cpu | Limit::FrameCap | Limit::Shaders => INK,
    };
    let word = &w.limits[limit.index()];
    fit_right(
        out,
        font,
        Style::Mono,
        x + width,
        base,
        word,
        x + width - end - 10.0 * s,
        c(tone, 1.0),
    );
    base + 12.0 * s
}
