// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::LazyLock;

use super::lucide::{self, Point};
use crate::overlay::design::tokens::color;

const RING: &str = "M36.5 3.51A24 24 0 1 0 22.4 47.95L26.26 35.78A12 12 0 1 1 32.64 15.67Z";
const DROP: &str = "M39.93 12.53L45.65 30.56A6 6 0 1 1 34.21 30.56Z";

const SUB: usize = 8;
const TWO_TONE_FROM: f32 = 48.0;

struct Outline {
    ring: Vec<Vec<Point>>,
    drop: Vec<Vec<Point>>,
    left: f32,
    top: f32,
    w: f32,
    h: f32,
}

static OUTLINE: LazyLock<Outline> = LazyLock::new(|| {
    let ring = lucide::flatten(RING).unwrap_or_default();
    let drop = lucide::flatten(DROP).unwrap_or_default();
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in ring.iter().chain(drop.iter()).flatten() {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    Outline { ring, drop, left: x0, top: y0, w: (x1 - x0).max(1.0), h: (y1 - y0).max(1.0) }
});

struct Grid {
    w: u32,
    h: u32,
    k: f32,
}

fn grid(height: f32) -> Grid {
    let o = &*OUTLINE;
    let h = height.max(1.).round() as u32;
    let w = ((h as f32 * o.w / o.h).round() as u32).max(1);
    Grid { w, h, k: h as f32 / o.h }
}

fn cover(lines: &[Vec<Point>], g: &Grid) -> Vec<u16> {
    let o = &*OUTLINE;
    let (sw, sh) = (g.w as usize * SUB, g.h as usize * SUB);
    let mut cover = vec![0u16; (g.w * g.h) as usize];
    let mut crossings: Vec<f32> = Vec::new();
    for sy in 0..sh {
        let y = (sy as f32 + 0.5) / SUB as f32 / g.k + o.top;
        crossings.clear();
        for line in lines {
            for pair in line.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if (a[1] <= y) != (b[1] <= y) {
                    let t = (y - a[1]) / (b[1] - a[1]);
                    crossings.push((a[0] + t * (b[0] - a[0]) - o.left) * g.k * SUB as f32);
                }
            }
        }
        crossings.sort_by(f32::total_cmp);
        let row = (sy / SUB) * g.w as usize;
        for span in crossings.chunks_exact(2) {
            let from = (span[0] - 0.5).ceil().max(0.0) as usize;
            let to = ((span[1] - 0.5).floor() as isize).min(sw as isize - 1);
            if to < from as isize {
                continue;
            }
            for sx in from..=to as usize {
                cover[row + sx / SUB] += 1;
            }
        }
    }
    cover
}

const FULL: u32 = (SUB * SUB) as u32;

fn level(c: u16) -> u8 {
    ((u32::from(c) * 255 + FULL / 2) / FULL).min(255) as u8
}

pub(super) fn flat(height: f32) -> (u32, u32, Vec<u8>) {
    let o = &*OUTLINE;
    let g = grid(height);
    let ring = cover(&o.ring, &g);
    let drop = cover(&o.drop, &g);
    let pixels = ring.iter().zip(&drop).map(|(&r, &d)| level(r.saturating_add(d).min(FULL as u16))).collect();
    (g.w, g.h, pixels)
}

pub(super) fn copper(height: f32) -> Option<(u32, u32, Vec<u8>)> {
    let o = &*OUTLINE;
    let g = grid(height);
    let ring = cover(&o.ring, &g);
    let drop = cover(&o.drop, &g);
    let ring_rgb = color::dark::COPPER.rgb;
    let drop_rgb = if height >= TWO_TONE_FROM { color::dark::ACCENT.rgb } else { ring_rgb };
    let channel = |rgb: u32, shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    let mut pixels = Vec::with_capacity(ring.len() * 4);
    for (&r, &d) in ring.iter().zip(&drop) {
        let a_ring = f32::from(level(r)) / 255.0;
        let a_drop = f32::from(level(d)) / 255.0;
        let under = a_ring * (1.0 - a_drop);
        let alpha = a_drop + under;
        for shift in [16, 8, 0] {
            let premultiplied = channel(drop_rgb, shift) * a_drop + channel(ring_rgb, shift) * under;
            pixels.push((premultiplied * 255.0).round().clamp(0.0, 255.0) as u8);
        }
        pixels.push((alpha * 255.0).round().clamp(0.0, 255.0) as u8);
    }
    Some((g.w, g.h, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_mark_has_two_tones_from_48_pixels() {
        let (w, h, pixels) = copper(56.0).expect("mark");
        assert_eq!(h, 56);
        assert_eq!(pixels.len(), (w * h * 4) as usize);
        let opaque: Vec<&[u8]> = pixels.chunks_exact(4).filter(|p| p[3] == 255).collect();
        assert!(opaque.iter().any(|p| p[..3] == [0xD0, 0x7A, 0x3E]));
        assert!(opaque.iter().any(|p| p[..3] == [0xFF, 0x8A, 0x3D]));
        let (_, _, small) = copper(32.0).expect("mark");
        assert!(small.chunks_exact(4).filter(|p| p[3] == 255).all(|p| p[..3] == [0xD0, 0x7A, 0x3E]));
    }
}
