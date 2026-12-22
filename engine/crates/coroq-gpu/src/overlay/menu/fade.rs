// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::overlay::panel::draw::{DrawList, Vertex};

#[derive(Clone, Copy, Debug)]
pub(super) struct Band {
    pub top: f32,
    pub bottom: f32,
    pub above: f32,
    pub below: f32,
}

impl Band {
    fn share(&self, y: f32) -> f32 {
        let edge = |inside: f32, soft: f32| if soft > 0. { (inside / soft).clamp(0., 1.) } else { f32::from(inside >= 0.) };
        edge(y - self.top, self.above).min(edge(self.bottom - y, self.below))
    }
}

fn dimmed(color: u32, share: f32) -> u32 {
    let alpha = ((color >> 24) as f32 * share).round() as u32;
    (color & 0x00ff_ffff) | (alpha.min(255) << 24)
}

fn between(a: &Vertex, b: &Vertex, t: f32) -> Vertex {
    let mix = |p: f32, q: f32| p + (q - p) * t;
    let channel = |k: u32| {
        let (p, q) = ((a.color >> k) & 0xff, (b.color >> k) & 0xff);
        (mix(p as f32, q as f32).round() as u32) << k
    };
    Vertex {
        pos: [mix(a.pos[0], b.pos[0]), mix(a.pos[1], b.pos[1])],
        uv: [mix(a.uv[0], b.uv[0]), mix(a.uv[1], b.uv[1])],
        color: channel(0) | channel(8) | channel(16) | channel(24),
        shape: a.shape,
        mode: a.mode,
    }
}

pub(super) fn cut(out: &mut DrawList, start: usize, band: &Band) {
    let verts = out.verts.split_off(start);
    for quad in verts.chunks_exact(4) {
        let ys = quad.iter().map(|v| v.pos[1]);
        let (y0, y1) = (ys.clone().fold(f32::MAX, f32::min), ys.fold(f32::MIN, f32::max));
        if y1 <= band.top || y0 >= band.bottom {
            continue;
        }
        if y0 >= band.top + band.above && y1 <= band.bottom - band.below {
            out.verts.extend_from_slice(quad);
            continue;
        }
        let straight = quad[0].pos[1] == quad[1].pos[1]
            && quad[2].pos[1] == quad[3].pos[1]
            && quad[0].pos[0] == quad[2].pos[0]
            && quad[1].pos[0] == quad[3].pos[0]
            && quad[0].pos[1] < quad[2].pos[1];
        if !straight {
            out.verts.extend(quad.iter().map(|v| Vertex { color: dimmed(v.color, band.share(v.pos[1])), ..*v }));
            continue;
        }
        let (from, to) = (y0.max(band.top), y1.min(band.bottom));
        let mut lines = [from, band.top + band.above, band.bottom - band.below, to];
        lines.sort_by(f32::total_cmp);
        for pair in lines.windows(2) {
            let (a, b) = (pair[0].max(from), pair[1].min(to));
            if b - a < 0.01 {
                continue;
            }
            let at = |y: f32, left: usize| {
                let v = between(&quad[left], &quad[left + 2], (y - y0) / (y1 - y0));
                Vertex { color: dimmed(v.color, band.share(y)), ..v }
            };
            out.verts.extend([at(a, 0), at(a, 1), at(b, 0), at(b, 1)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::panel::draw::{Rect, Rgba};

    fn alpha(v: &Vertex) -> u32 {
        v.color >> 24
    }

    #[test]
    fn what_is_inside_is_left_as_it_is() {
        let mut out = DrawList::new();
        out.rect(Rect::new(0., 40., 10., 10.), Rgba::hex(0xffffff, 1.));
        let before = out.verts.clone();
        cut(&mut out, 0, &Band { top: 0., bottom: 100., above: 20., below: 20. });
        assert_eq!(out.verts.len(), before.len());
        assert!(out.verts.iter().zip(&before).all(|(a, b)| a.pos == b.pos && a.color == b.color));
    }

    #[test]
    fn what_is_outside_goes_away() {
        let mut out = DrawList::new();
        out.rect(Rect::new(0., -20., 10., 10.), Rgba::hex(0xffffff, 1.));
        out.rect(Rect::new(0., 100., 10., 10.), Rgba::hex(0xffffff, 1.));
        cut(&mut out, 0, &Band { top: 0., bottom: 100., above: 0., below: 0. });
        assert!(out.verts.is_empty());
    }

    #[test]
    fn an_edge_is_soft_only_where_asked() {
        let mut out = DrawList::new();
        out.rect(Rect::new(0., -10., 10., 120.), Rgba::hex(0xffffff, 1.));
        cut(&mut out, 0, &Band { top: 0., bottom: 100., above: 20., below: 0. });
        let ys: Vec<f32> = out.verts.iter().map(|v| v.pos[1]).collect();
        assert_eq!(ys, [0., 0., 20., 20., 20., 20., 100., 100.]);
        assert_eq!(out.verts.iter().map(alpha).collect::<Vec<_>>(), [0, 0, 255, 255, 255, 255, 255, 255]);
    }

    #[test]
    fn a_cut_glyph_keeps_its_own_pixels() {
        let mut out = DrawList::new();
        out.rect(Rect::new(4., 10., 8., 20.), Rgba::hex(0xffffff, 1.));
        for (v, uv) in out.verts.iter_mut().zip([[100., 200.], [108., 200.], [100., 220.], [108., 220.]]) {
            v.uv = uv;
        }
        cut(&mut out, 0, &Band { top: 15., bottom: 100., above: 0., below: 0. });
        assert_eq!(out.verts[0].pos, [4., 15.]);
        assert_eq!(out.verts[0].uv, [100., 205.]);
        assert_eq!(out.verts[3].uv, [108., 220.]);
    }
}
