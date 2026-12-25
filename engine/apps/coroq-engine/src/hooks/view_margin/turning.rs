// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::lens::{Lens, Margins};

const TO_THE_CAMERA: usize = 0x40;
const SPARE: f64 = 0.25;
const STILL: f64 = 0.01;
const A_CUT: f64 = 20.0;

type Vector = [f64; 3];
pub(super) type Axes = [Vector; 3];

pub(super) unsafe fn axes(view: usize) -> Axes {
    let number = |at: usize| f64::from(unsafe { ((view + TO_THE_CAMERA + at) as *const f32).read() });
    std::array::from_fn(|axis| std::array::from_fn(|k| number(0x10 * k + 4 * axis)))
}

fn dot(a: Vector, b: Vector) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

fn cross([ax, ay, az]: Vector, [bx, by, bz]: Vector) -> Vector {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

struct Turn {
    w: f64,
    v: Vector,
}

impl Turn {
    fn half(before: &Axes, now: &Axes) -> Option<Turn> {
        let from = |i: usize, j: usize| dot(now[i], before[j]);
        let w = 0.5 * (1.0 + from(0, 0) + from(1, 1) + from(2, 2)).max(0.0).sqrt();
        let v = [from(2, 1) - from(1, 2), from(0, 2) - from(2, 0), from(1, 0) - from(0, 1)].map(|one| one / (4.0 * w));
        let by = 2.0 * dot(v, v).sqrt().atan2(w).to_degrees();
        let long = ((w + 1.0) * (w + 1.0) + dot(v, v)).sqrt();
        (STILL..A_CUT).contains(&by).then(|| Turn { w: (w + 1.0) / long, v: v.map(|one| one / long) })
    }

    fn back(&self, ahead: Vector) -> Vector {
        let axis = self.v.map(|one| -one);
        let aside = cross(axis, ahead);
        let twice = cross(axis, aside);
        std::array::from_fn(|k| ahead[k] + 2.0 * (self.w * aside[k] + twice[k]))
    }
}

fn to_see(lens: Lens, turn: &Turn) -> Margins {
    let edges = lens.edges();
    let [left, right, up, down] = edges;
    let corners = [[-left, up, -1.0], [right, up, -1.0], [-left, -down, -1.0], [right, -down, -1.0]].map(|at| turn.back(at));
    let beyond = |side: usize| {
        let reach = |[x, y, z]: Vector| [-x, x, y, -y][side].atan2(-z);
        let furthest = corners.into_iter().map(reach).fold(0.0, f64::max);
        (furthest - edges[side].atan()).to_degrees()
    };
    let [left, right, up, down] = [0, 1, 2, 3].map(beyond).map(|by| if by > STILL { (by + SPARE) as f32 } else { 0.0 });
    Margins::of(left, right, up, down)
}

pub(super) struct Turning(Option<(u32, Axes)>);

impl Turning {
    pub(super) const fn new() -> Turning {
        Turning(None)
    }

    pub(super) fn margins(&mut self, picture: u32, now: Axes, lens: Lens) -> Margins {
        let before = self.0.replace((picture, now));
        let follows = before.filter(|(number, _)| picture.wrapping_sub(*number) == 1);
        let turn = follows.and_then(|(_, before)| Turn::half(&before, &now));
        turn.filter(|_| lens.is_known()).map_or(Margins::NONE, |turn| to_see(lens, &turn))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENS: Lens = Lens { opening: 50.0, shape: 16.0 / 9.0, aside: [0.0; 2] };

    fn camera(across: f64, above: f64, leaning: f64) -> Axes {
        let ((sa, ca), (st, ct), (sl, cl)) =
            (across.to_radians().sin_cos(), above.to_radians().sin_cos(), leaning.to_radians().sin_cos());
        let (side, up) = ([ca, -sa, 0.0], [-sa * st, -ca * st, ct]);
        let mix = |a: Vector, x: f64, b: Vector, y: f64| std::array::from_fn(|k| a[k] * x + b[k] * y);
        let axes: Axes = [mix(side, cl, up, sl), mix(up, cl, side, -sl), [-sa * ct, -ca * ct, -st]];
        axes.map(|axis| axis.map(|one| f64::from(one as f32)))
    }

    fn seen_by(axes: &Axes, [across, above]: [f64; 2]) -> Vector {
        let [left, right, up, down] = LENS.edges();
        let (x, y) = (across * (left + right) - left, above * (up + down) - down);
        std::array::from_fn(|k| axes[0][k] * x + axes[1][k] * y - axes[2][k])
    }

    fn holds(axes: &Axes, lens: Lens, point: Vector) -> bool {
        let [x, y, z] = axes.map(|axis| dot(axis, point));
        let [left, right, up, down] = lens.edges();
        -x <= left * -z && x <= right * -z && y <= up * -z && -y <= down * -z
    }

    fn holds_all(axes: &Axes, lens: Lens, that_sees: &Axes) -> bool {
        let steps = || (0..=16).map(|k| f64::from(k) / 16.0);
        steps().flat_map(|a| steps().map(move |b| [a, b])).all(|at| holds(axes, lens, seen_by(that_sees, at)))
    }

    fn turned(axes: &Axes, about: Vector, by: f64) -> Axes {
        let about = about.map(|one| one / dot(about, about).sqrt());
        let (sin, cos) = by.to_radians().sin_cos();
        axes.map(|axis| {
            let (aside, along) = (cross(about, axis), dot(about, axis) * (1.0 - cos));
            std::array::from_fn(|k| f64::from((axis[k] * cos + aside[k] * sin + about[k] * along) as f32))
        })
    }

    #[test]
    fn what_a_camera_sees_half_a_step_further_is_within_the_margins() {
        let now = camera(52.0, -16.0, 2.0);
        let across = [([0.0, 0.0, 1.0], 3.0), ([0.2, 0.1, -1.0], 6.2), ([0.3, -0.2, 1.0], 12.5)];
        let [above, leaning] = [([0.8, -0.6, 0.0], 2.0), ([0.4, 0.9, 0.2], 4.0)];
        for (about, by) in across.into_iter().chain([above, leaning]) {
            let (before, between) = (turned(&now, about, -by), turned(&now, about, by / 2.0));
            let mut turning = Turning::new();
            assert_eq!(turning.margins(7, before, LENS), Margins::NONE);
            let margins = turning.margins(8, now, LENS);
            let wider = LENS.wider(margins).expect("a camera that turns");
            assert!(holds_all(&now, wider, &between), "{by} degrees about {about:?}: {margins:?}");
            assert!(!holds_all(&now, LENS, &between));
        }
    }

    #[test]
    fn the_side_it_turns_to_gets_half_the_turn_and_a_little_more() {
        let mut turning = Turning::new();
        let mut step = |picture: u32, across: f64| turning.margins(picture, camera(across, 0.0, 0.0), LENS);
        assert_eq!(step(1, 0.0), Margins::NONE);
        let [left, right, up, down] = step(2, 4.0).sides();
        assert!(left == 0.0 && (right - 2.25).abs() < 1e-3, "{left} {right}");
        assert!(up == down && (0.5..1.0).contains(&up), "the corners it turns to rise a little: {up}");
        let [left, right, ..] = step(3, 2.0).sides();
        assert!(right == 0.0 && (left - 1.25).abs() < 1e-3, "{left} {right}");
        assert_eq!(step(4, 2.0), Margins::NONE, "it stands still");
        assert_eq!(step(5, 2.005), Margins::NONE);
        assert_eq!(step(6, 24.0), Margins::NONE, "a cut");
        assert_eq!(step(7, 43.0).sides()[1], 8.0);
        assert_eq!(step(9, 45.0), Margins::NONE, "a picture was not looked at");
        assert!(step(10, 46.0) != Margins::NONE);
    }
}
