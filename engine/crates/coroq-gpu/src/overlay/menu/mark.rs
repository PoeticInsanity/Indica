// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::LazyLock;

use crate::overlay::design::tokens::color;
use crate::presentation::splash::lockup_art;

const SUB: usize = 8;
const TWO_TONE_FROM: f32 = 24.0;

struct Shape {
    leaves: Vec<Vec<[f32; 2]>>,
    left: f32,
    top: f32,
    w: f32,
    h: f32,
}

static OUTLINE: LazyLock<Shape> = LazyLock::new(|| {
    let leaves = lockup_art::leaf_polygons(10);
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in leaves.iter().flatten() {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    Shape { leaves, left: x0, top: y0, w: (x1 - x0).max(1.0), h: (y1 - y0).max(1.0) }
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

fn cover(lines: &[[f32; 2]], g: &Grid) -> Vec<u16> {
    let o = &*OUTLINE;
    let (sw, sh) = (g.w as usize * SUB, g.h as usize * SUB);
    let mut cover = vec![0u16; (g.w * g.h) as usize];
    let mut crossings: Vec<f32> = Vec::new();
    for sy in 0..sh {
        let y = (sy as f32 + 0.5) / SUB as f32 / g.k + o.top;
        crossings.clear();
        for pair in lines.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if (a[1] <= y) != (b[1] <= y) {
                let t = (y - a[1]) / (b[1] - a[1]);
                crossings.push((a[0] + t * (b[0] - a[0]) - o.left) * g.k * SUB as f32);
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

fn cover_all(g: &Grid) -> Vec<u16> {
    let o = &*OUTLINE;
    let mut total = vec![0u16; (g.w * g.h) as usize];
    for leaf in &o.leaves {
        let mut closed = leaf.clone();
        if let Some(&first) = closed.first() {
            closed.push(first);
        }
        for (sum, add) in total.iter_mut().zip(cover(&closed, g)) {
            *sum = sum.saturating_add(add).min(FULL as u16);
        }
    }
    total
}

pub(super) fn flat(height: f32) -> (u32, u32, Vec<u8>) {
    let g = grid(height);
    let cover = cover_all(&g);
    let pixels = cover.iter().map(|&c| level(c)).collect();
    (g.w, g.h, pixels)
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8)
}

fn leaf_rgb(share: f32) -> [u8; 3] {
    const TOP: [u8; 3] = [0xE2, 0xB8, 0xFF];
    const MID: [u8; 3] = [0xB4, 0x5C, 0xFF];
    const LOW: [u8; 3] = [0x6D, 0x28, 0xD9];
    if share < 0.45 {
        mix(TOP, MID, share / 0.45)
    } else {
        mix(MID, LOW, (share - 0.45) / 0.55)
    }
}

pub(super) fn copper(height: f32) -> Option<(u32, u32, Vec<u8>)> {
    let g = grid(height);
    let cover = cover_all(&g);
    let rgb = color::dark::COPPER.rgb;
    let solid = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
    let gradient = height >= TWO_TONE_FROM;
    let mut pixels = Vec::with_capacity(cover.len() * 4);
    for y in 0..g.h {
        let shade = leaf_rgb(y as f32 / g.h.max(1) as f32);
        for x in 0..g.w {
            let a = f32::from(level(cover[(y * g.w + x) as usize])) / 255.0;
            let colour = if gradient { shade } else { solid };
            for channel in colour {
                pixels.push((f32::from(channel) * a).round().clamp(0.0, 255.0) as u8);
            }
            pixels.push((a * 255.0).round().clamp(0.0, 255.0) as u8);
        }
    }
    Some((g.w, g.h, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_leaf_mark_has_coverage() {
        let (w, h, pixels) = flat(16.0);
        assert_eq!(h, 16);
        assert_eq!(pixels.len(), (w * h) as usize);
        assert!(pixels.iter().filter(|&&p| p == 255).count() > 20);
        assert!(pixels.iter().any(|&p| p == 0));
    }

    #[test]
    fn the_two_tone_leaf_is_a_violet_gradient_from_24_pixels() {
        let (w, h, pixels) = copper(56.0).expect("mark");
        assert_eq!(h, 56);
        assert_eq!(pixels.len(), (w * h * 4) as usize);
        let opaque: Vec<&[u8]> = pixels.chunks_exact(4).filter(|p| p[3] == 255).collect();
        assert!(opaque.len() > 40);
        assert!(opaque.iter().all(|p| p[2] >= p[0]), "violet family");
        let first = opaque[0][..3].to_vec();
        assert!(opaque.iter().any(|p| p[..3] != first[..]), "a gradient, not one flat tone");
        let (_, _, small) = copper(16.0).expect("mark");
        let rgb = color::dark::COPPER.rgb;
        assert!(small.chunks_exact(4).filter(|p| p[3] == 255).all(|p| p[..3] == [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]));
    }
}
