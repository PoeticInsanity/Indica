// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;

pub(super) type V = [f32; 3];
pub(super) type Wide = [f64; 3];
pub(super) type Turn = [V; 3];
pub(super) type Spin = [Wide; 3];

pub(super) fn wide(v: V) -> Wide {
    v.map(f64::from)
}

pub(super) fn narrow(v: Wide) -> V {
    v.map(|x| x as f32)
}

pub(super) fn dot(a: Wide, b: Wide) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn length(v: Wide) -> f64 {
    dot(v, v).sqrt()
}

pub(super) fn column(turn: &Turn, n: usize) -> V {
    from_fn(|i| turn[i][n])
}

pub(super) fn into_view(v: Wide, turn: &Turn) -> Wide {
    from_fn(|n| dot(v, wide(column(turn, n))))
}

pub(super) fn into_world(v: Wide, turn: &Turn) -> Wide {
    from_fn(|n| dot(v, wide(turn[n])))
}

pub(super) fn spun(spin: &Spin, v: Wide) -> Wide {
    from_fn(|n| dot(spin[n], v))
}

pub(super) fn spin(from: &Turn, to: &Turn) -> Spin {
    spin_and_zoom(from, to, [1.0; 2])
}

pub(super) fn spin_and_zoom(from: &Turn, to: &Turn, [across, down]: [f64; 2]) -> Spin {
    from_fn(|i| {
        let [right, up, back] = wide(to[i]);
        from_fn(|j| dot([across * right, down * up, back], wide(from[j])))
    })
}

pub(super) fn across(from: &Turn, to: &Turn) -> Spin {
    from_fn(|i| from_fn(|j| dot(wide(column(to, i)), wide(column(from, j)))))
}

pub(super) fn sound(turn: &Turn) -> bool {
    let square = spin(turn, turn);
    (0..3).all(|i| (0..3).all(|j| (square[i][j] - if i == j { 1.0 } else { 0.0 }).abs() < 1e-3))
}

fn axis_and_angle(spin: &Spin) -> (Wide, f64) {
    let twice = [spin[2][1] - spin[1][2], spin[0][2] - spin[2][0], spin[1][0] - spin[0][1]];
    let sine = length(twice);
    let angle = sine.atan2(spin[0][0] + spin[1][1] + spin[2][2] - 1.0);
    if sine < 1e-12 { ([0.0; 3], angle) } else { (twice.map(|x| x / sine), angle) }
}

pub(in crate::presentation::between) fn angle(from: &Turn, to: &Turn) -> f64 {
    axis_and_angle(&spin(from, to)).1
}

pub(in crate::presentation::between) fn carried(former: &Turn, now: &Turn, ahead: f32) -> Turn {
    if ahead == -1.0 { *former } else { turned_by(former, now, ahead, now) }
}

pub(super) fn turned_by(from: &Turn, to: &Turn, part: f32, turn: &Turn) -> Turn {
    if part == 0.0 || from == to {
        return *turn;
    }
    let (axis, angle) = axis_and_angle(&spin(from, to));
    spun_by(&about(axis, angle * f64::from(part)), turn)
}

pub(super) fn turned_by_hand(turn: &Turn, [heading, pitch]: [f64; 2]) -> Turn {
    let turned = spun_by(&about([0.0, 0.0, 1.0], heading), turn);
    spun_by(&about(wide(column(&turned, 0)), pitch), &turned)
}

pub(super) fn swing(arm: Wide, from: &Turn, to: &Turn) -> Wide {
    let [from, to] = [from, to].map(|turn| into_world(arm, turn));
    from_fn(|n| to[n] - from[n])
}

fn about([x, y, z]: Wide, angle: f64) -> Spin {
    let (sine, cosine) = angle.sin_cos();
    let rest = 1.0 - cosine;
    [
        [cosine + rest * x * x, rest * x * y - sine * z, rest * x * z + sine * y],
        [rest * x * y + sine * z, cosine + rest * y * y, rest * y * z - sine * x],
        [rest * x * z - sine * y, rest * y * z + sine * x, cosine + rest * z * z],
    ]
}

fn spun_by(spin: &Spin, turn: &Turn) -> Turn {
    let columns: [Wide; 3] = from_fn(|n| spun(spin, wide(column(turn, n))));
    from_fn(|i| from_fn(|n| columns[n][i] as f32))
}
