// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::objects::tests::{self as objects, Instance};
use super::*;

pub(crate) struct Scene {
    pub(crate) told: Vec<u8>,
    pub(crate) moving: Vec<[Instance; 2]>,
    pub(crate) still: Vec<[Instance; 2]>,
}

pub(crate) fn scene() -> Scene {
    let objects::Scene { camera, shown, moving, still } = objects::scene();
    Scene { told: told(&camera, &shown), moving, still }
}

pub(crate) fn told_from_beside(shift: [f32; 3]) -> Vec<u8> {
    let objects::Scene { camera, shown, .. } = objects::scene();
    let first = Some((camera.from, shift.map(f64::from)));
    told(&Camera { first, ..camera }, &shown)
}

fn floats(told: &[u8]) -> Vec<f32> {
    told.as_chunks::<4>().0.iter().map(|word| f32::from_le_bytes(*word)).collect()
}

#[test]
fn each_object_that_moves_is_told_once_from_the_camera_the_nearest_first() {
    let Scene { told, moving, .. } = scene();
    assert_eq!(told.len(), HEAD + moving.len() * PIECE);
    let floats = floats(&told);
    assert_eq!((floats[0].to_bits(), &floats[1..4]), (1 + moving.len() as u32, &[0.37f32, -0.021, 0.004][..]));
    let places = |of: &[Piece]| of.iter().map(|piece| [piece[12], piece[13], piece[14]]).collect::<Vec<_>>();
    let pieces = floats[HEAD / 4..].as_chunks::<{ PIECE / 4 }>().0;
    let mut nearest: Vec<[f32; 3]> = moving.iter().map(|[was, _]| [was[3], was[7], was[11]]).collect();
    nearest.sort_unstable_by(|one, other| {
        let far = |place: &[f32; 3]| place.iter().map(|n| n * n).sum::<f32>();
        far(one).total_cmp(&far(other))
    });
    assert_eq!(places(pieces), nearest);
}

#[test]
fn a_camera_alone_is_a_head_alone() {
    let camera = Camera { shift: [1.0, 2.0, 3.0], ..Camera::default() };
    let told = told(&camera, &Shown::default());
    assert_eq!(told.len(), HEAD);
    assert_eq!((told[0], &floats(&told)[1..]), (1, &[1.0f32, 2.0, 3.0, 0.0, 0.0, 0.0, 0.0][..]));
    let beside = from_beside([1.0, 2.0, 3.0]).expect("it goes beside");
    assert_eq!(floats(&beside)[0].to_bits(), FROM_BESIDE);
    assert_eq!(floats(&beside)[1..], [1.0, 2.0, 3.0, 1.0, 2.0, 3.0, 0.0]);
    assert_eq!(from_beside([0.0; 3]), None, "the title builds as ever");
}
