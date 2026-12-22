// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::too_many_arguments)]

use super::super::design::Tone;
use super::super::glass::{self, Pane};
use super::super::menu::font::{Font, Mark, Style};

pub(crate) const SOLID: u32 = 0;
pub(crate) const GLYPH: u32 = 1;
pub(crate) const BOX: u32 = 2;
pub(crate) const OUTLINE: u32 = 3;
pub(crate) const LINE: u32 = 4;
pub(crate) const STROKE: u32 = 5;
pub(crate) const HALO: u32 = 6;
pub(crate) const GLOW: u32 = 8;
pub(crate) const GLASS: u32 = 9;
pub(crate) const SHADOW: u32 = 10;
pub(crate) const PIECE: u32 = 11;
pub(crate) const IMAGE: u32 = 12;

pub(crate) const THUMB: u32 = 1;
pub(crate) const SPECULAR: u32 = 2;
pub(crate) const SUNK: u32 = 4;

pub(in crate::overlay) const EDGE: u32 = 0x140F0B;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Vertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: u32,
    pub shape: [f32; 4],
    pub mode: u32,
}

const _: () = assert!(size_of::<Vertex>() == 40);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn grow(&self, by: f32) -> Rect {
        Rect::new(self.x - by, self.y - by, self.w + 2.0 * by, self.h + 2.0 * by)
    }

}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rgba(pub u32);

impl Rgba {
    pub const fn hex(rgb: u32, alpha: f32) -> Rgba {
        let a = (alpha * 255.0 + 0.5) as u32;
        let a = if a > 255 { 255 } else { a };
        Rgba(((rgb >> 16) & 0xff) | (rgb & 0xff00) | ((rgb & 0xff) << 16) | (a << 24))
    }
    pub fn fade(self, f: f32) -> Rgba {
        let a = ((self.0 >> 24) as f32 * f.clamp(0.0, 1.0) + 0.5) as u32;
        Rgba((self.0 & 0x00ff_ffff) | (a.min(255) << 24))
    }
}

fn corner(radius: f32, w: f32, h: f32) -> f32 {
    radius.min(w.min(h) / 2.0 - 0.5).max(0.0)
}

#[derive(Default)]
pub(crate) struct DrawList {
    pub verts: Vec<Vertex>,
    pub fade: f32,
    pub panes: Vec<Pane>,
}

impl DrawList {
    pub fn new() -> DrawList {
        DrawList { verts: Vec::new(), fade: 1.0, panes: Vec::new() }
    }

    pub fn clear(&mut self) {
        self.verts.clear();
        self.panes.clear();
        self.fade = 1.0;
    }

    pub fn quads(&self) -> usize {
        self.verts.len() / 4
    }

    pub fn shift(&mut self, from: usize, dx: f32, dy: f32) {
        for v in &mut self.verts[from..] {
            v.pos[0] += dx;
            v.pos[1] += dy;
        }
    }

    pub fn glass(&mut self, r: Rect, radius: f32, s: f32, dim: f32, small: bool, veil: f32) {
        let look = glass::look();
        let radius = corner(radius, r.w, r.h);
        let tint = look.tint;
        let alpha = ((veil.clamp(0.0, 1.0) * 255.0).round() as u32).min(255);
        let dim = ((dim.clamp(0.0, 1.0) * 255.0).round() as u32).min(255);
        let material = if small { glass::SMALL } else { glass::PANEL };
        let mode = GLASS | (material << 8) | (alpha << 16) | (dim << 24);
        self.panes.push(Pane { rect: r, blur: look.blur * s });
        self.drop_shadow(r, radius, s);
        let color = Rgba::hex(tint.rgb, 1.0);
        self.shaped(r, [r.w / 2.0, r.h / 2.0, radius, s], [color; 4], mode);
    }

    pub fn pane(&mut self, r: Rect, radius: f32, s: f32, veil: f32) {
        let look = glass::pane();
        let radius = corner(radius, r.w, r.h);
        let alpha = ((veil.clamp(0.0, 1.0) * 255.0).round() as u32).min(255);
        self.panes.push(Pane { rect: r, blur: look.blur * s });
        self.shadows(r, radius, s, [(look.far, look.far_tone), (look.near, look.near_tone)]);
        let color = Rgba::hex(look.tint.rgb, 1.0);
        self.shaped(r, [r.w / 2.0, r.h / 2.0, radius, s], [color; 4], GLASS | (glass::PLAIN << 8) | (alpha << 16));
    }

    pub fn drop_shadow(&mut self, r: Rect, radius: f32, s: f32) {
        let look = glass::look();
        self.shadows(r, radius, s, [(look.far, look.far_tone), (look.near, look.near_tone)]);
    }

    fn shadows(&mut self, r: Rect, radius: f32, s: f32, shadows: [([f32; 3], Tone); 2]) {
        for ([y, blur, spread], tone) in shadows {
            let sigma = (blur * s / 2.0).max(0.5);
            let spread = spread * s;
            let body = Rect::new(r.x - spread, r.y + y * s - spread, r.w + 2.0 * spread, r.h + 2.0 * spread);
            if body.w <= 0.0 || body.h <= 0.0 {
                continue;
            }
            let corner = (radius + spread).max(0.0).min(body.w / 2.0).min(body.h / 2.0);
            let reach = 3.0 * sigma + 1.0;
            let outer = body.grow(reach);
            let (hw, hh) = (body.w / 2.0, body.h / 2.0);
            let local = [[-hw - reach, -hh - reach], [hw + reach, -hh - reach], [-hw - reach, hh + reach], [hw + reach, hh + reach]];
            let color = Rgba::hex(tone.rgb, tone.alpha);
            self.quad(Self::corners(outer), local, [color; 4], [hw, hh, corner, sigma], SHADOW);
        }
    }

    pub fn round(&mut self, r: Rect, radius: f32, color: Rgba) {
        self.rounded(r, radius, 0.5, [color; 4], BOX, 0.0);
    }

    pub fn round_shade(&mut self, r: Rect, radius: f32, colors: [Rgba; 4]) {
        self.rounded(r, radius, 0.5, colors, BOX, 0.0);
    }

    pub fn piece(&mut self, r: Rect, radius: f32, s: f32, fill: [Rgba; 2], lift: f32, shade: f32, flags: u32) {
        let radius = corner(radius, r.w, r.h);
        let byte = |v: f32| ((v.clamp(0.0, 1.0) * 255.0).round() as u32).min(255);
        let mode = PIECE | (byte(lift) << 8) | (byte(shade) << 16) | (flags << 24);
        let [top, bottom] = fill;
        self.shaped(r, [r.w / 2.0, r.h / 2.0, radius, s], [top, top, bottom, bottom], mode);
    }

    pub fn ring(&mut self, r: Rect, radius: f32, width: f32, offset: f32, color: Rgba) {
        let reach = offset + width;
        self.outline(r.grow(reach), (radius + reach).max(0.0), width, color);
    }

    pub(in crate::overlay) fn outline_glyphs(&mut self, start: usize, scale: f32) {
        let end = self.verts.len();
        let spread = scale.max(1.0);
        let margin = (2.0 * spread).ceil();
        let mode = HALO | (((spread * 16.0).round() as u32) << 8);
        for at in (start..end).step_by(4) {
            let glyph = [0, 1, 2, 3].map(|k| self.verts[at + k]);
            if glyph[0].mode != GLYPH {
                continue;
            }
            let ([left, top], [right, bottom]) = (glyph[0].uv, glyph[3].uv);
            for (v, [dx, dy]) in glyph.into_iter().zip([[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0f32]]) {
                self.verts.push(Vertex {
                    pos: [v.pos[0] + dx * margin, v.pos[1] + dy * margin],
                    uv: [v.uv[0] + dx * margin, v.uv[1] + dy * margin],
                    color: Rgba::hex(EDGE, 0.0).0 | (v.color & 0xff00_0000),
                    shape: [left, top, right, bottom],
                    mode,
                });
            }
        }
        self.verts[start..].rotate_left(end - start);
    }

    fn quad(&mut self, pos: [[f32; 2]; 4], uv: [[f32; 2]; 4], color: [Rgba; 4], shape: [f32; 4], mode: u32) {
        let fade = self.fade;
        for i in 0..4 {
            self.verts.push(Vertex { pos: pos[i], uv: uv[i], color: color[i].fade(fade).0, shape, mode });
        }
    }

    fn corners(r: Rect) -> [[f32; 2]; 4] {
        [[r.x, r.y], [r.right(), r.y], [r.x, r.bottom()], [r.right(), r.bottom()]]
    }

    pub fn rect(&mut self, r: Rect, color: Rgba) {
        self.quad(Self::corners(r), [[0.0; 2]; 4], [color; 4], [0.0; 4], SOLID);
    }

    pub fn quad_colours(&mut self, corners: [[f32; 2]; 4], colours: [Rgba; 4]) {
        self.quad(corners, [[0.0; 2]; 4], colours, [0.0; 4], SOLID);
    }

    fn rounded(&mut self, r: Rect, radius: f32, soft: f32, colors: [Rgba; 4], mode: u32, extra: f32) {
        let margin = soft.max(1.0) + 1.0;
        let outer = r.grow(margin);
        let (hw, hh) = (r.w / 2.0, r.h / 2.0);
        let local = [
            [-hw - margin, -hh - margin],
            [hw + margin, -hh - margin],
            [-hw - margin, hh + margin],
            [hw + margin, hh + margin],
        ];
        let radius = corner(radius, r.w, r.h);
        let shape = [hw, hh, radius, if mode == OUTLINE { extra } else { soft }];
        self.quad(Self::corners(outer), local, colors, shape, mode);
    }

    pub fn glow(&mut self, centre: [f32; 2], radii: [f32; 2], color: Rgba) {
        let (rx, ry) = (radii[0].max(1.0), radii[1].max(1.0));
        let r = Rect::new(centre[0] - rx, centre[1] - ry, 2.0 * rx, 2.0 * ry);
        let local = [[-rx, -ry], [rx, -ry], [-rx, ry], [rx, ry]];
        self.quad(Self::corners(r), local, [color; 4], [rx, ry, 0.0, 0.0], GLOW);
    }

    fn shaped(&mut self, r: Rect, shape: [f32; 4], colors: [Rgba; 4], mode: u32) {
        let margin = 2.0;
        let outer = r.grow(margin);
        let (hw, hh) = (r.w / 2.0, r.h / 2.0);
        let local = [
            [-hw - margin, -hh - margin],
            [hw + margin, -hh - margin],
            [-hw - margin, hh + margin],
            [hw + margin, hh + margin],
        ];
        self.quad(Self::corners(outer), local, colors, shape, mode);
    }

    pub fn outline(&mut self, r: Rect, radius: f32, thickness: f32, color: Rgba) {
        self.rounded(r, radius, 0.5, [color; 4], OUTLINE, thickness);
    }

    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: Rgba) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-3 {
            return;
        }
        let half = width / 2.0;
        let reach = half + 1.0;
        let (nx, ny) = (-dy / len * reach, dx / len * reach);
        self.quad(
            [[a[0] + nx, a[1] + ny], [b[0] + nx, b[1] + ny], [a[0] - nx, a[1] - ny], [b[0] - nx, b[1] - ny]],
            [[0.0, reach], [len, reach], [0.0, -reach], [len, -reach]],
            [color; 4],
            [half, 0.0, 0.0, 0.0],
            LINE,
        );
    }

    pub fn stroke(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: Rgba) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt();
        let (ux, uy) = if len > 1e-4 { (dx / len, dy / len) } else { (1.0, 0.0) };
        let half = width / 2.0;
        let reach = half + 1.0;
        let at = |along: f32, across: f32| [a[0] + ux * along - uy * across, a[1] + uy * along + ux * across];
        self.quad(
            [at(-reach, reach), at(len + reach, reach), at(-reach, -reach), at(len + reach, -reach)],
            [[-reach, reach], [len + reach, reach], [-reach, -reach], [len + reach, -reach]],
            [color; 4],
            [half, len, 0.0, 0.0],
            STROKE,
        );
    }

    pub fn path(&mut self, points: &[[f32; 2]], width: f32, color: Rgba) {
        let half = width / 2.0;
        let reach = half + 1.0;
        let ways: Vec<([f32; 2], f32)> = points
            .windows(2)
            .map(|p| {
                let (dx, dy) = (p[1][0] - p[0][0], p[1][1] - p[0][1]);
                let len = (dx * dx + dy * dy).sqrt().max(1e-3);
                ([dx / len, dy / len], len)
            })
            .collect();
        let sides = |k: usize| -> [[f32; 2]; 2] {
            let p = points[k];
            let before = k.checked_sub(1).and_then(|k| ways.get(k));
            let (Some(&(a, la)), Some(&(b, lb))) = (before, ways.get(k)) else {
                let ([ux, uy], end) = before.map_or_else(|| (ways[k].0, -reach), |w| (w.0, reach));
                return [1.0, -1.0].map(|side| [p[0] + ux * end - uy * reach * side, p[1] + uy * end + ux * reach * side]);
            };
            let bend = (1.0 + a[0] * b[0] + a[1] * b[1]).max(1e-3);
            let miter = [-(a[1] + b[1]) * reach / bend, (a[0] + b[0]) * reach / bend];
            let turn = a[0] * b[1] - a[1] * b[0];
            let slide = reach * turn.abs() / bend;
            let inner = (0.5 * la.min(lb) / slide.max(1e-3)).min(1.0);
            let [left, right] = if turn > 0.0 { [inner, 1.0] } else { [1.0, inner] };
            [[p[0] + miter[0] * left, p[1] + miter[1] * left], [p[0] - miter[0] * right, p[1] - miter[1] * right]]
        };
        for (k, &([ux, uy], len)) in ways.iter().enumerate() {
            let a = points[k];
            let ([al, ar], [bl, br]) = (sides(k), sides(k + 1));
            let pos = [al, bl, ar, br];
            let uv = pos.map(|p| {
                let (dx, dy) = (p[0] - a[0], p[1] - a[1]);
                [dx * ux + dy * uy, dy * ux - dx * uy]
            });
            self.quad(pos, uv, [color; 4], [half, len, 0.0, 0.0], STROKE);
        }
    }

    fn atlas_box(&mut self, x0: f32, y0: f32, g: &super::super::menu::font::Glyph, color: Rgba) {
        let (w, h) = (g.width as f32, g.height as f32);
        let (u0, v0) = (g.x as f32, g.y as f32);
        self.quad(
            [[x0, y0], [x0 + w, y0], [x0, y0 + h], [x0 + w, y0 + h]],
            [[u0, v0], [u0 + w, v0], [u0, v0 + h], [u0 + w, v0 + h]],
            [color; 4],
            [0.0; 4],
            GLYPH,
        );
    }

    pub fn text(&mut self, font: &Font, style: Style, x: f32, y: f32, text: &str, color: Rgba, tracking: f32) -> f32 {
        self.text_until(font, style, x, y, text, color, tracking, f32::INFINITY)
    }

    pub fn text_until(
        &mut self,
        font: &Font,
        style: Style,
        x: f32,
        y: f32,
        text: &str,
        color: Rgba,
        tracking: f32,
        limit: f32,
    ) -> f32 {
        let face = font.face(style);
        let mut pen = x;
        let baseline = y.round();
        for c in text.chars() {
            let Some(g) = face.glyph(c) else { continue };
            if pen + g.advance > limit {
                break;
            }
            if g.width > 0 && g.height > 0 {
                self.atlas_box(pen.round() + g.left as f32, baseline + g.top as f32, g, color);
            }
            pen += g.advance + tracking;
        }
        pen - tracking
    }

    pub fn mark(&mut self, font: &Font, m: Mark, x: f32, y: f32, color: Rgba) -> f32 {
        let g = *font.mark(m);
        let x0 = x.round();
        if g.colour {
            let (w, h) = (g.width as f32, g.height as f32);
            let (u0, v0) = (g.x as f32, g.y as f32);
            let y0 = y.round();
            let alpha = Rgba::hex(0xffffff, (color.0 >> 24) as f32 / 255.0);
            self.quad(
                [[x0, y0], [x0 + w, y0], [x0, y0 + h], [x0 + w, y0 + h]],
                [[u0, v0], [u0 + w, v0], [u0, v0 + h], [u0 + w, v0 + h]],
                [alpha; 4],
                [0.0; 4],
                IMAGE,
            );
        } else {
            self.atlas_box(x0, y.round(), &g, color);
        }
        x0 + g.advance
    }


    pub fn text_right(&mut self, font: &Font, style: Style, right: f32, y: f32, text: &str, color: Rgba, tracking: f32) -> f32 {
        let x = right - font.measure(style, text, tracking);
        self.text(font, style, x, y, text, color, tracking);
        x
    }

    pub fn text_centred(&mut self, font: &Font, style: Style, cx: f32, y: f32, text: &str, color: Rgba) {
        let x = cx - font.measure(style, text, 0.0) / 2.0;
        self.text(font, style, x, y, text, color, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_runs_from_its_first_point_past_its_last() {
        let white = Rgba::hex(0xffffff, 1.0);
        for points in [vec![[4.0, 10.0], [24.0, 10.0]], vec![[4.0, 10.0], [14.0, 2.0], [24.0, 10.0]]] {
            let mut out = DrawList::new();
            out.path(&points, 2.0, white);
            assert_eq!(out.quads(), points.len() - 1);
            let across = |pick: fn(f32, f32) -> f32, from| out.verts.iter().map(|v| v.pos[0]).fold(from, pick);
            assert!(across(f32::min, f32::MAX) < 4.0 && across(f32::max, f32::MIN) > 24.0);
            assert!(out.verts.iter().all(|v| v.pos.iter().all(|p| p.is_finite())));
        }
        let mut out = DrawList::new();
        out.path(&[[4.0, 10.0]], 2.0, white);
        out.path(&[], 2.0, white);
        assert_eq!(out.quads(), 0);
    }
}
