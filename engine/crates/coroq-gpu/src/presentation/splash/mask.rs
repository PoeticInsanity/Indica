// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::lockup_art::{self, Shape};

pub(crate) struct Mask {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

struct Cells {
    width: usize,
    height: usize,
    rise: Vec<f32>,
    part: Vec<f32>,
}

impl Cells {
    fn new(width: usize, height: usize) -> Cells {
        Cells { width, height, rise: vec![0.0; width * height], part: vec![0.0; width * height] }
    }

    fn edge(&mut self, from: [f32; 2], to: [f32; 2]) {
        let (way, low, high) = if from[1] <= to[1] { (1.0, from, to) } else { (-1.0, to, from) };
        let tall = high[1] - low[1];
        if tall <= 0.0 {
            return;
        }
        let across = |y: f32| low[0] + (high[0] - low[0]) * ((y - low[1]) / tall);
        for row in low[1] as usize..self.height.min(high[1].ceil() as usize) {
            let (top, bottom) = (low[1].max(row as f32), high[1].min(row as f32 + 1.0));
            let (a, b) = (across(top), across(bottom));
            let (left, right) = (a.min(b), a.max(b));
            for column in left as usize..=(right as usize).min(self.width - 1) {
                let (l, r) = (left.max(column as f32), right.min(column as f32 + 1.0));
                let share = if right > left { (r - l).max(0.0) / (right - left) } else { 1.0 };
                let rise = way * (bottom - top).max(0.0) * share;
                let at = row * self.width + column;
                self.rise[at] += rise;
                self.part[at] += rise * (1.0 - ((l + r) / 2.0 - column as f32));
            }
        }
    }

    fn pixels(&self) -> Vec<u8> {
        let rows = self.rise.chunks_exact(self.width).zip(self.part.chunks_exact(self.width));
        rows.flat_map(|(rise, part)| {
            let mut before = 0.0;
            rise.iter().zip(part).map(move |(rise, part)| {
                let cover = (before + part).abs().min(1.0);
                before += rise;
                (cover * 255.0).round() as u8
            })
        })
        .collect()
    }
}

pub(crate) fn fill(points: &[[f32; 2]]) -> Mask {
    fill_many(&[points.to_vec()])
}

pub(crate) fn fill_many(polygons: &[Vec<[f32; 2]>]) -> Mask {
    let mut bounds: Option<(f32, f32, f32, f32)> = None;
    for points in polygons {
        for p in points {
            bounds = Some(match bounds {
                None => (p[0], p[1], p[0], p[1]),
                Some((x0, y0, x1, y1)) => (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1])),
            });
        }
    }
    let Some((x0, y0, x1, y1)) = bounds else {
        return Mask { left: 0, top: 0, width: 1, height: 1, pixels: vec![0] };
    };
    let [left, top] = [x0.floor(), y0.floor()];
    let [width, height] = [x1 - left, y1 - top].map(|side| side.ceil() as usize + 1);
    let mut cells = Cells::new(width, height);
    for points in polygons {
        let inside: Vec<[f32; 2]> = points.iter().map(|p| [p[0] - left, p[1] - top]).collect();
        if inside.len() < 2 {
            continue;
        }
        for (n, &from) in inside.iter().enumerate() {
            cells.edge(from, inside[(n + 1) % inside.len()]);
        }
    }
    Mask { left: left as i32, top: top as i32, width: width as u32, height: height as u32, pixels: cells.pixels() }
}

pub(crate) fn stroke_many(strokes: &[(Shape, f32)]) -> Mask {
    let mut segments: Vec<([f32; 2], [f32; 2], f32)> = Vec::new();
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (shape, width) in strokes {
        let half = width * 0.5;
        for line in lockup_art::flatten_shape(shape, 16) {
            if let Some(first) = line.first() {
                x0 = x0.min(first[0] - half);
                y0 = y0.min(first[1] - half);
                x1 = x1.max(first[0] + half);
                y1 = y1.max(first[1] + half);
            }
            for pair in line.windows(2) {
                for p in pair {
                    x0 = x0.min(p[0] - half);
                    y0 = y0.min(p[1] - half);
                    x1 = x1.max(p[0] + half);
                    y1 = y1.max(p[1] + half);
                }
                segments.push((pair[0], pair[1], half));
            }
        }
    }
    if segments.is_empty() {
        return Mask { left: 0, top: 0, width: 1, height: 1, pixels: vec![0] };
    }
    let left = x0.floor();
    let top = y0.floor();
    let width = ((x1 - left).ceil() as usize + 1).max(1);
    let height = ((y1 - top).ceil() as usize + 1).max(1);
    const SUB: usize = 4;
    const FULL: u32 = (SUB * SUB) as u32;
    let mut pixels = vec![0u8; width * height];
    for py in 0..height {
        for px in 0..width {
            let mut covered = 0u32;
            for sy in 0..SUB {
                for sx in 0..SUB {
                    let x = left + px as f32 + (sx as f32 + 0.5) / SUB as f32;
                    let y = top + py as f32 + (sy as f32 + 0.5) / SUB as f32;
                    let hit = segments.iter().any(|&(a, b, half)| {
                        let dx = b[0] - a[0];
                        let dy = b[1] - a[1];
                        let length2 = dx * dx + dy * dy;
                        let t = if length2 <= f32::EPSILON {
                            0.0
                        } else {
                            (((x - a[0]) * dx + (y - a[1]) * dy) / length2).clamp(0.0, 1.0)
                        };
                        let qx = a[0] + t * dx;
                        let qy = a[1] + t * dy;
                        let ddx = x - qx;
                        let ddy = y - qy;
                        ddx * ddx + ddy * ddy <= half * half
                    });
                    if hit {
                        covered += 1;
                    }
                }
            }
            pixels[py * width + px] = ((covered * 255 + FULL / 2) / FULL) as u8;
        }
    }
    Mask { left: left as i32, top: top as i32, width: width as u32, height: height as u32, pixels }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(mask: &Mask, x: i32, y: i32) -> u8 {
        mask.pixels[(y - mask.top) as usize * mask.width as usize + (x - mask.left) as usize]
    }

    #[test]
    fn a_box_covers_its_pixels_and_parts_of_them() {
        for points in [
            [[2.0, 3.0], [5.5, 3.0], [5.5, 6.25], [2.0, 6.25]],
            [[2.0, 6.25], [5.5, 6.25], [5.5, 3.0], [2.0, 3.0]],
        ] {
            let mask = fill(&points);
            assert_eq!((mask.left, mask.top), (2, 3));
            assert_eq!([at(&mask, 2, 3), at(&mask, 4, 5), at(&mask, 5, 4), at(&mask, 3, 6), at(&mask, 5, 6), at(&mask, 6, 4)], [255, 255, 128, 64, 32, 0]);
        }
    }

    #[test]
    fn the_area_of_a_shape_is_kept_wherever_it_stands() {
        let circle = |x: f32, y: f32| -> Vec<[f32; 2]> {
            (0..720)
                .map(|n| {
                    let (sin, cos) = (n as f32 * std::f32::consts::PI / 360.0).sin_cos();
                    [x + 9.0 * cos, y + 9.0 * sin]
                })
                .collect()
        };
        for (x, y) in [(20.0, 20.0), (-3.3, 40.7), (100.9, -12.1)] {
            let area: f32 = fill(&circle(x, y)).pixels.iter().map(|&p| f32::from(p) / 255.0).sum();
            assert!((area - std::f32::consts::PI * 81.0).abs() < 0.5, "{area}");
        }
    }

    #[test]
    fn a_stroke_keeps_its_half_width_and_round_caps() {
        let line = lockup_art::parse_path("M 10 10 L 30 10");
        let mask = stroke_many(&[(line, 6.0)]);
        assert_eq!((mask.left, mask.top), (7, 7));
        assert_eq!([at(&mask, 20, 10), at(&mask, 10, 10), at(&mask, 9, 10), at(&mask, 7, 7)], [255, 255, 255, 0]);
        assert!(at(&mask, 7, 10) > 200);
        let area: f32 = mask.pixels.iter().map(|&p| f32::from(p) / 255.0).sum();
        let expected = 20.0 * 6.0 + std::f32::consts::PI * 9.0;
        assert!((area - expected).abs() < 5.0, "{area} != {expected}");
        let strokes = lockup_art::wordmark_strokes_at(lockup_art::Affine::IDENTITY);
        let word = stroke_many(&strokes);
        assert_eq!(word.left, 67);
        assert_eq!(word.top, 216);
        assert!(word.pixels.iter().any(|&p| p == 255));
    }

    #[test]
    fn a_hole_open_on_one_side_stays_empty() {
        let mask = fill(&[[0.0, 0.0], [9.0, 0.0], [9.0, 3.0], [3.0, 3.0], [3.0, 6.0], [9.0, 6.0], [9.0, 9.0], [0.0, 9.0]]);
        assert_eq!([at(&mask, 1, 4), at(&mask, 5, 4), at(&mask, 8, 1), at(&mask, 8, 8)], [255, 0, 255, 255]);
    }
}
