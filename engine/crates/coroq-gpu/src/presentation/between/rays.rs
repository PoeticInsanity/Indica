// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
pub(crate) mod tests;

use std::array::from_fn;

use super::Drawn;
use super::camera::Camera;
use super::objects::{Moved, Shown};

pub(crate) const HEAD: usize = 32;
pub(crate) const PIECE: usize = 64;
pub(crate) const MOST: usize = 512;
pub(crate) const FROM_BESIDE: u32 = 1 << 31;

type Piece = [f32; PIECE / 4];

impl Drawn {
    pub(crate) fn rays(&self) -> Vec<u8> {
        told(&self.camera, &self.objects)
    }
}

pub(crate) fn from_beside(shift: [f32; 3]) -> Option<[u8; HEAD]> {
    let head = head(FROM_BESIDE, shift, shift);
    (shift != [0.0; 3]).then(|| from_fn(|n| head[n / 4].to_le_bytes()[n % 4]))
}

fn head(first: u32, seen_from: [f32; 3], built_from: [f32; 3]) -> [u32; HEAD / 4] {
    let ([x, y, z], [was_x, was_y, was_z]) = (seen_from.map(f32::to_bits), built_from.map(f32::to_bits));
    [first, x, y, z, was_x, was_y, was_z, 0]
}

fn piece(moved: &Moved, camera: &Camera) -> Piece {
    from_fn(|n| match (n / 4, n % 4) {
        (3, 3) => 0.0,
        (3, n) => (moved.from[n] + f64::from(camera.minus[n])) as f32,
        (row, 3) => moved.push[row] as f32,
        (row, n) => moved.spin.map_or(f32::from(row == n), |spin| spin[n][row] as f32),
    })
}

fn told(camera: &Camera, objects: &Shown) -> Vec<u8> {
    let mut pieces: Vec<Piece> = objects.apart().map(|moved| piece(moved, camera)).collect();
    let far = |piece: &Piece| piece[12..15].iter().map(|n| n * n).sum::<f32>();
    pieces.sort_unstable_by(|one, other| far(one).total_cmp(&far(other)));
    pieces.truncate(MOST);
    let head = head(1 + pieces.len() as u32, camera.shift, camera.seen_first_from().map(|n| n as f32));
    head.into_iter().chain(pieces.iter().flatten().map(|n| n.to_bits())).flat_map(u32::to_le_bytes).collect()
}
