// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_hle::middle_image::{SORTED_AHEAD, SORTED_SPARE};

use super::lens::{Lens, MOST, Margins};

pub(super) const TO_THE_CAMERA: usize = 0x40;
const STILL: f64 = 0.01;
const A_CUT: f64 = 45.0;
const AT_REST: f32 = 2.0;
const SPARE: f32 = 0.5;

#[derive(Clone, Copy)]
pub(super) struct Reach {
    ahead: f64,
    hand: Option<[f64; 4]>,
    most: f32,
    corners: bool,
}

impl Reach {
    pub(super) const HALF_WAY: Reach = Reach { ahead: SORTED_AHEAD, hand: None, most: MOST, corners: true };

    pub(super) fn with_the_hand(sides: [f64; 4]) -> Reach {
        Reach { ahead: 0.9, hand: Some(sides), most: MOST.max(12.0), corners: true }
    }

    pub(super) fn as_far_as(self, most: f32) -> Reach {
        Reach { most: most.max(self.most), ..self }
    }

    pub(super) fn with_its_corners(self, corners: bool) -> Reach {
        Reach { corners, ..self }
    }

    fn by_hand(&self, lens: Lens, now: &Axes) -> [f32; 4] {
        if !self.corners {
            return self.hand.map_or([0.0; 4], |sides| sides.map(|by| (by.to_degrees() as f32 + SPARE).max(AT_REST)));
        }
        let [left, right, up, down] = self.hand.unwrap_or([0.0; 4]);
        let ways = [[left, up], [left, -down], [-right, up], [-right, -down]];
        let sides = ways.map(|by| beyond(lens, |corner| turned_by_hand(now, by, corner)));
        std::array::from_fn(|side| sides.iter().map(|sides| sides[side]).fold(0.0, f64::max) as f32)
            .map(|by: f32| (by + SPARE).max(AT_REST))
    }
}

pub(super) type Vector = [f64; 3];
pub(super) type Axes = [Vector; 3];

pub(super) unsafe fn axes(view: usize) -> Axes {
    let number = |at: usize| f64::from(unsafe { ((view + TO_THE_CAMERA + at) as *const f32).read() });
    std::array::from_fn(|axis| std::array::from_fn(|k| number(0x10 * k + 4 * axis)))
}

pub(super) fn dot(a: Vector, b: Vector) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

pub(super) fn cross([ax, ay, az]: Vector, [bx, by, bz]: Vector) -> Vector {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

struct Turn {
    w: f64,
    v: Vector,
}

enum Went {
    Nowhere,
    By(Turn),
    Cut,
}

impl Turn {
    fn ahead(before: &Axes, now: &Axes, part: f64) -> Went {
        let from = |i: usize, j: usize| dot(now[i], before[j]);
        let w = 0.5 * (1.0 + from(0, 0) + from(1, 1) + from(2, 2)).max(0.0).sqrt();
        let v = [from(2, 1) - from(1, 2), from(0, 2) - from(2, 0), from(1, 0) - from(0, 1)].map(|one| one / (4.0 * w));
        let long = dot(v, v).sqrt();
        let half = long.atan2(w);
        let (sin, cos) = (part * half).sin_cos();
        match 2.0 * half.to_degrees() {
            ..STILL => Went::Nowhere,
            STILL..A_CUT => Went::By(Turn { w: cos, v: v.map(|one| one * sin / long) }),
            _ => Went::Cut,
        }
    }

    fn back(&self, ahead: Vector) -> Vector {
        let axis = self.v.map(|one| -one);
        let aside = cross(axis, ahead);
        let twice = cross(axis, aside);
        std::array::from_fn(|k| ahead[k] + 2.0 * (self.w * aside[k] + twice[k]))
    }
}

fn about(axis: Vector, by: f64, at: Vector) -> Vector {
    let ((sin, cos), aside) = (by.sin_cos(), cross(axis, at));
    let along = dot(axis, at) * (1.0 - cos);
    std::array::from_fn(|k| at[k] * cos + aside[k] * sin + axis[k] * along)
}

fn turned_by_hand(now: &Axes, [heading, pitch]: [f64; 2], corner: Vector) -> Vector {
    about(now.map(|axis| axis[2]), heading, about([1.0, 0.0, 0.0], pitch, corner))
}

fn beyond(lens: Lens, seen: impl Fn(Vector) -> Vector) -> [f64; 4] {
    let edges = lens.edges();
    let [left, right, up, down] = edges;
    let corners = [[-left, up, -1.0], [right, up, -1.0], [-left, -down, -1.0], [right, -down, -1.0]].map(seen);
    [0, 1, 2, 3].map(|side: usize| {
        let reach = |[x, y, z]: Vector| [-x, x, y, -y][side].atan2(-z);
        let furthest = corners.into_iter().map(reach).fold(0.0, f64::max);
        (furthest - edges[side].atan()).to_degrees()
    })
}

fn to_see(lens: Lens, turn: &Turn) -> [f32; 4] {
    beyond(lens, |at| turn.back(at)).map(|by| if by > STILL { (by + SORTED_SPARE) as f32 } else { 0.0 })
}

pub(super) struct Turning(Option<(u32, Axes)>);

impl Turning {
    pub(super) const fn new() -> Turning {
        Turning(None)
    }

    pub(super) fn margins(&mut self, picture: u32, now: Axes, lens: Lens, reach: Reach) -> Margins {
        let before = self.0.replace((picture, now));
        let follows = before.filter(|(number, _)| picture.wrapping_sub(*number) == 1);
        let Some((_, before)) = follows.filter(|_| lens.is_known()) else { return Margins::NONE };
        let sides = match Turn::ahead(&before, &now, reach.ahead) {
            Went::Nowhere => [0.0; 4],
            Went::By(turn) => to_see(lens, &turn),
            Went::Cut => return Margins::NONE,
        };
        let (by_hand, at_most) = (reach.by_hand(lens, &now), lens.at_most());
        Margins::up_to(reach.most, std::array::from_fn(|side| sides[side].max(by_hand[side]).min(at_most[side])))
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
    fn what_a_camera_sees_on_its_way_to_a_step_a_third_longer_is_within_the_margins() {
        let now = camera(52.0, -16.0, 2.0);
        let across = [([0.0, 0.0, 1.0], 3.0), ([0.2, 0.1, -1.0], 6.2), ([0.3, -0.2, 1.0], 9.5), ([0.1, 0.0, 1.0], 23.0), ([0.0, 0.1, 1.0], 30.0)];
        let [above, leaning] = [([0.8, -0.6, 0.0], 2.0), ([0.4, 0.9, 0.2], 4.0)];
        for (about, by) in across.into_iter().chain([above, leaning]) {
            let mut turning = Turning::new();
            assert_eq!(turning.margins(7, turned(&now, about, -by), LENS, Reach::HALF_WAY), Margins::NONE);
            let margins = turning.margins(8, now, LENS, Reach::HALF_WAY);
            let wider = LENS.wider(margins).expect("a camera that turns");
            for step in [0.7, 1.0, 4.0 / 3.0] {
                let between = turned(&now, about, by * step / 2.0);
                assert!(holds_all(&now, wider, &between), "{step} x {by} degrees about {about:?}: {margins:?}");
                assert!(!holds_all(&now, LENS, &between));
            }
        }
    }

    #[test]
    fn the_side_it_turns_to_gets_two_thirds_of_the_turn_and_a_little_more() {
        let mut turning = Turning::new();
        let mut step = |picture: u32, across: f64| turning.margins(picture, camera(across, 0.0, 0.0), LENS, Reach::HALF_WAY);
        assert_eq!(step(1, 0.0), Margins::NONE);
        let [left, right, up, down] = step(2, 4.0).sides();
        assert!(left == 2.0 && (right - 2.917).abs() < 1e-3, "{left} {right}");
        assert_eq!([up, down], [2.0; 2]);
        let [left, right, ..] = step(3, 0.0).sides();
        assert!(right == 2.0 && (left - 2.917).abs() < 1e-3, "{left} {right}");
        assert_eq!(step(4, 0.0).sides(), [2.0; 4], "it stands still, and may start");
        assert_eq!(step(5, 0.005).sides(), [2.0; 4]);
        assert_eq!(step(6, 48.0), Margins::NONE, "a cut");
        let [_, right, up, down] = step(7, 66.0).sides();
        assert!((right - 12.25).abs() < 1e-3 && up == down && (4.0..6.0).contains(&up), "its corners rise as it turns: {right} {up}");
        assert!((step(8, 92.0).sides()[1] - 17.583).abs() < 1e-3, "half of its turn round, and more");
        assert_eq!(step(9, 136.0).sides()[1], 21.0);
        assert_eq!(step(11, 138.0), Margins::NONE, "a picture was not looked at");
        assert!(step(12, 139.0) != Margins::NONE);
    }

    #[test]
    fn what_the_hand_turns_to_until_the_image_in_the_middle_is_within_the_margins() {
        let now = camera(52.0, -16.0, 0.0);
        for (about, by) in [([0.0, 0.0, 1.0], 1.0), ([0.2, 0.1, -1.0], 6.2), ([0.8, -0.6, 0.0], 5.0), ([0.0, 0.0, 1.0], 11.5)] {
            let mut turning = Turning::new();
            turning.margins(7, turned(&now, about, -by), LENS, Reach::with_the_hand([0.0; 4]));
            let margins = turning.margins(8, now, LENS, Reach::with_the_hand([0.0; 4]));
            let wider = LENS.wider(margins).expect("a camera that turns");
            for part in [0.4, 0.9] {
                assert!(holds_all(&now, wider, &turned(&now, about, by * part)), "{part} x {by} degrees about {about:?}: {margins:?}");
            }
        }
    }

    #[test]
    fn what_the_hand_turns_to_from_a_standstill_is_within_the_margins_corners_and_all() {
        for above in [0.0, -16.0, 25.0] {
            for [heading, pitch] in [[5.0, 0.0], [-15.0, 0.0], [12.0, -4.0], [-9.0, 3.0], [0.0, 8.0], [18.0, 1.0]] {
                let now = camera(52.0, above, 0.0);
                let sides = [heading, -heading, pitch, -pitch].map(f64::to_radians);
                let mut turning = Turning::new();
                turning.margins(7, now, LENS, Reach::with_the_hand([0.0; 4]));
                let margins = turning.margins(8, now, LENS, Reach::with_the_hand(sides));
                let wider = LENS.wider(margins).expect("a hand that moves");
                for part in [0.3, 1.0] {
                    let turned = camera(52.0 - part * heading, above + part * pitch, 0.0);
                    assert!(holds_all(&now, wider, &turned), "{part} of {heading} and {pitch} from {above}: {margins:?}");
                }
            }
        }
    }

    #[test]
    fn a_hand_that_turns_fast_is_looked_for_farther_and_no_other() {
        let now = camera(52.0, -8.0, 0.0);
        let looked = |heading: f64, most: f32| {
            let sides = [heading, -heading, 0.0, 0.0].map(f64::to_radians);
            let mut turning = Turning::new();
            turning.margins(7, now, LENS, Reach::HALF_WAY);
            turning.margins(8, now, LENS, Reach::with_the_hand(sides).as_far_as(most))
        };
        let holds_it = |heading: f64, most: f32| {
            let wider = LENS.wider(looked(heading, most)).expect("a hand that moves");
            holds_all(&now, wider, &camera(52.0 - heading, -8.0, 0.0))
        };
        for heading in [24.0, -27.0, 30.0] {
            assert_eq!([21.0, 31.0].map(|most| holds_it(heading, most)), [false, true], "{heading}");
            let [left, right, ..] = looked(heading, 31.0).sides();
            assert!(left.max(right) > 24.0 && left.min(right) <= 4.0, "only where it turns to: {left} {right}");
        }
        for heading in [0.0, 3.0, -12.0, 17.0] {
            assert_eq!(looked(heading, 31.0), looked(heading, 21.0), "{heading}: as before");
        }
        assert_eq!(looked(17.0, 0.0), looked(17.0, 21.0), "never less than for a camera half way");
    }

    #[test]
    fn a_very_wide_picture_is_told_no_more_than_what_is_looked_for() {
        let now = camera(52.0, -8.0, 0.0);
        let degrees = |lens: Lens| lens.edges().map(|edge| edge.atan().to_degrees());
        let views = [(50.0, 16.0 / 9.0, 31.0), (65.0, 21.0 / 9.0, 28.93), (50.0, 32.0 / 9.0, 26.1), (60.0, 32.0 / 9.0, 20.97)];
        for (opening, shape, right) in views {
            let lens = Lens { opening, shape, aside: [0.0; 2] };
            let mut turning = Turning::new();
            turning.margins(7, now, lens, Reach::HALF_WAY);
            let sides = [-40.0, 40.0, 0.0, 0.0].map(f64::to_radians);
            let margins = turning.margins(8, now, lens, Reach::with_the_hand(sides).as_far_as(31.0));
            let (own, looked) = (degrees(lens), degrees(lens.wider(margins).expect("a hand that moves")));
            let told = margins.sides().map(f64::from);
            assert!((0..4).all(|side| (looked[side] - own[side] - told[side]).abs() < 2e-4), "{opening} {shape}: {looked:?} for {margins}");
            assert!((margins.sides()[1] - right).abs() < 0.02, "{opening} {shape}: {margins}");
        }
    }

    #[test]
    fn a_hand_may_start_from_a_standstill() {
        let mut turning = Turning::new();
        let mut step = |picture: u32, across: f64| turning.margins(picture, camera(across, 0.0, 0.0), LENS, Reach::with_the_hand([0.0; 4]));
        assert_eq!(step(1, 0.0), Margins::NONE, "nothing is known of the picture before");
        assert_eq!(step(2, 0.0).sides(), [2.0; 4]);
        let [left, right, ..] = step(3, 4.0).sides();
        assert!(left == 2.0 && (right - 3.85).abs() < 0.01, "{left} {right}");
        let most = Reach::with_the_hand([0.0; 4]).most;
        assert!(most >= Reach::HALF_WAY.most, "never less than for a camera half way");
        assert!((step(4, 19.0).sides()[1] - most.min(13.75)).abs() < 0.01);
        assert_eq!(step(5, 79.0), Margins::NONE, "a cut");
    }

    #[test]
    fn a_hand_that_quickens_is_looked_for_where_it_goes() {
        let of_the_hand = |[heading, pitch]: [f64; 2]| {
            let sides = [heading, -heading, pitch, -pitch].map(f64::to_radians);
            let mut turning = Turning::new();
            turning.margins(1, camera(0.0, 0.0, 0.0), LENS, Reach::HALF_WAY);
            turning.margins(2, camera(1.0, 0.0, 0.0), LENS, Reach::with_the_hand(sides)).sides()
        };
        let near = |by: [f64; 2], sides: [f32; 4]| {
            let found = of_the_hand(by);
            assert!(found.iter().zip(sides).all(|(is, was)| (is - was).abs() < 0.06), "{by:?}: {found:?}");
        };
        near([5.0, 0.0], [5.5, 2.0, 2.3, 2.3]);
        near([-7.0, -3.0], [2.0, 8.24, 2.0, 6.39]);
        near([0.5, 4.0], [2.0, 2.0, 4.7, 2.0]);
        assert_eq!(of_the_hand([60.0, 0.0])[0], Reach::with_the_hand([0.0; 4]).most);
    }

    #[test]
    fn the_switch_gives_the_margins_side_by_side_again() {
        let of = |by: f64, reach: Reach| {
            let mut turning = Turning::new();
            turning.margins(1, camera(0.0, 0.0, 0.0), LENS, Reach::HALF_WAY);
            turning.margins(2, camera(by, 0.0, 0.0), LENS, reach.with_its_corners(false)).sides()
        };
        let hand = |by: [f64; 4]| Reach::with_the_hand(by.map(f64::to_radians));
        assert_eq!(of(0.0, hand([5.0, -5.0, 0.0, 0.0])), [5.5, 2.0, 2.0, 2.0]);
        assert_eq!(of(0.0, hand([-7.0, 7.0, -3.0, 3.0])), [2.0, 7.5, 2.0, 3.5]);
        assert_eq!(of(0.0, Reach::HALF_WAY), [0.0; 4], "nothing at rest without the mouse");
        assert!(of(4.0, Reach::HALF_WAY)[0] == 0.0);
    }
}
