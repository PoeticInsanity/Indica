// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::{
    __m128i, _mm_loadu_si128, _mm_storeu_si128, _mm256_cvtph_ps, _mm256_cvtps_ph, _mm256_loadu_ps, _mm256_storeu_ps,
};

use super::eight::{self, Found};
use super::eye::{Point, Reaches};
use super::lens::{Lens, Margins};

pub(super) type Part = [f32; 4];

pub(super) const NOTHING: Part = [256.0, 256.0, -256.0, -256.0];
pub(super) const ALL: Part = [-1.0, -1.0, 1.0, 1.0];
const LEAST_AHEAD: f64 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Goes {
    Always,
    IfItReachesAnEdge,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Seen {
    own: Lens,
    wider: Lens,
    turns: [f64; 4],
    eye: Option<Reaches>,
}

pub(super) fn is_nothing([left, down, right, up]: Part) -> bool {
    !(left < right && down < up)
}

pub(super) fn seen_from_each_place(
    own: Part,
    corners: [Point; 4],
    eye: &Reaches,
    product: &[Point; 4],
    from: impl Fn([Point; 4]) -> Part,
) -> Part {
    if eye.may_stand_in(corners) {
        return ALL;
    }
    let Found { part, cut } = unsafe { eight::seen_from(&corners, eye.by_eight(), product) };
    let across_an_edge = (0..8).filter(|place| cut >> place & 1 != 0).map(|place| {
        let [a, b, c] = eye.by_eight().map(|along| along[place]);
        from(corners.map(|[x, y, z, w]| [x - a, y - b, z - c, w]))
    });
    let seen = [own].into_iter().chain(part).chain(across_an_edge).filter(|part| !is_nothing(*part));
    let around = |[a, b, c, d]: Part, [left, down, right, up]: Part| [a.min(left), b.min(down), c.max(right), d.max(up)];
    seen.reduce(around).unwrap_or(own)
}

pub(super) fn towards(lens: Lens, [x, y]: [f64; 2]) -> [f64; 2] {
    let [left, right, up, down] = lens.edges();
    [0.5 * (x + 1.0) * (left + right) - left, 0.5 * (y + 1.0) * (up + down) - down]
}

fn on_screen(lens: Lens, [x, y]: [f64; 2]) -> [f64; 2] {
    let [left, right, up, down] = lens.edges();
    [2.0 * (x + left) / (left + right) - 1.0, 2.0 * (y + down) / (up + down) - 1.0]
}

fn once_turned([x, y]: [f64; 2], heading: f64, pitch: f64) -> Option<[f64; 2]> {
    let ((across, along), (above, level)) = (heading.sin_cos(), pitch.sin_cos());
    let (aside, ahead) = (x * along + across, along - x * across);
    let (over, ahead) = (y * level - ahead * above, ahead * level + y * above);
    (ahead > LEAST_AHEAD).then(|| [aside / ahead, over / ahead])
}

impl Seen {
    pub(super) fn through(own: Lens, wider: Lens, by: Margins) -> Seen {
        let [left, right, up, down] = by.sides().map(|degrees| f64::from(degrees).to_radians());
        Seen { own, wider, turns: [left, -right, up, -down], eye: None }
    }

    pub(super) fn from_its_eye(self, eye: Option<Reaches>) -> Seen {
        Seen { eye, ..self }
    }

    pub(super) fn eye(&self) -> Option<Reaches> {
        self.eye
    }

    fn still(&self, [left, down, right, up]: Part) -> [f64; 4] {
        let [[left, down], [right, up]] =
            [[left, down], [right, up]].map(|at| on_screen(self.own, towards(self.wider, at.map(f64::from))));
        [left, down, right, up]
    }

    pub(super) fn holds_in_its_own_picture(&self, part: Part) -> bool {
        const EDGE: f64 = 1.01;
        let [left, down, right, up] = self.still(part);
        !is_nothing(part) && left < EDGE && down < EDGE && right > -EDGE && up > -EDGE
    }

    pub(super) fn in_its_own_view(&self, part: Part) -> Part {
        if is_nothing(part) || part == ALL { part } else { self.still(part).map(|side| side as f32) }
    }

    fn reaches_an_edge(&self, part: Part) -> bool {
        let [left, down, right, up] = self.still(part);
        left < -1.0 || down < -1.0 || right > 1.0 || up > 1.0
    }

    pub(super) fn in_the_picture(&self, part: Part, goes: Goes) -> Part {
        if is_nothing(part) || part == ALL {
            return part;
        }
        let [left, down, right, up] = part.map(f64::from);
        let corners = [[left, down], [right, down], [left, up], [right, up]].map(|at| towards(self.wider, at));
        let mut reached = self.still(part);
        if goes == Goes::Always || self.reaches_an_edge(part) {
            let [to_left, to_right, over, under] = self.turns;
            let turns = [to_left, 0.0, to_right].into_iter().flat_map(|heading| [over, 0.0, under].map(|pitch| (heading, pitch)));
            for (heading, pitch) in turns {
                for at in corners {
                    let Some(turned) = once_turned(at, heading, pitch) else { return ALL };
                    let ([left, down, right, up], [x, y]) = (reached, on_screen(self.own, turned));
                    reached = [left.min(x), down.min(y), right.max(x), up.max(y)];
                }
            }
        }
        let held: Part = std::array::from_fn(|side| {
            let at_the_edge = if side < 2 { part[side] <= -1.0 } else { part[side] >= 1.0 };
            if at_the_edge { ALL[side] } else { reached[side].clamp(-1.0, 1.0) as f32 }
        });
        if is_nothing(held) { NOTHING } else { held }
    }

    #[target_feature(enable = "avx2,f16c")]
    pub(super) unsafe fn halves_in_the_picture(&self, at: *mut __m128i, goes: Goes) -> bool {
        let mut parts = [[0.0f32; 4]; 2];
        unsafe { _mm256_storeu_ps(parts.as_mut_ptr().cast(), _mm256_cvtph_ps(_mm_loadu_si128(at))) };
        let let_in = parts.into_iter().any(|part| !is_nothing(part) && part != ALL && self.reaches_an_edge(part));
        let parts = parts.map(|part| self.in_the_picture(part, goes));
        unsafe { _mm_storeu_si128(at, _mm256_cvtps_ph::<0>(_mm256_loadu_ps(parts.as_ptr().cast()))) };
        let_in
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: Lens = Lens { opening: 50.0, shape: 16.0 / 9.0, aside: [0.0; 2] };

    fn seen(by: [f32; 4]) -> Seen {
        let margins = Margins::up_to(21.0, by);
        Seen::through(OWN, OWN.wider(margins).expect("a view that is known"), margins)
    }

    fn across(lens: Lens, degrees: f64) -> f32 {
        on_screen(lens, [degrees.to_radians().tan(), 0.0])[0] as f32
    }

    fn near(a: Part, b: Part) -> bool {
        a.into_iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
    }

    #[test]
    fn a_door_in_the_middle_of_the_picture_stays_where_the_title_put_it() {
        let seen = seen([12.0, 0.0, 3.0, 3.0]);
        let door = |lens: Lens| [across(lens, -20.0), -0.1, across(lens, -8.0), 0.1];
        let [left, _, right, _] = seen.in_the_picture(door(seen.wider), Goes::IfItReachesAnEdge);
        let [own_left, _, own_right, _] = door(OWN);
        assert!((left - own_left).abs() < 1e-3 && (right - own_right).abs() < 1e-3, "{left} {right}");
    }

    #[test]
    fn a_door_beyond_the_edge_is_let_in_as_far_as_the_camera_may_turn() {
        let seen = seen([12.0, 0.0, 0.0, 0.0]);
        let edge = f64::from(OWN.opening / 2.0).to_radians().tan() * f64::from(OWN.shape);
        let edge = edge.atan().to_degrees();
        let door = |from: f64, to: f64| [across(seen.wider, -edge - from), -0.2, across(seen.wider, -edge - to), 0.2];
        let [left, _, right, _] = seen.in_the_picture(door(9.0, 5.0), Goes::IfItReachesAnEdge);
        assert!(left == -1.0 && (right - across(OWN, -edge + 7.0)).abs() < 1e-3, "{left} {right}");
        let cut = seen.in_the_picture(door(3.0, -2.0), Goes::IfItReachesAnEdge);
        assert!(cut[0] == -1.0 && (cut[2] - across(OWN, -edge + 14.0)).abs() < 1e-3, "{cut:?}");
        let to_the_right = [across(seen.wider, edge - 1.0), -0.2, 1.0, 0.2];
        let there = seen.in_the_picture(to_the_right, Goes::IfItReachesAnEdge);
        assert!((there[0] - across(OWN, edge - 1.0)).abs() < 1e-3 && there[2] == 1.0, "{there:?}");
    }

    #[test]
    fn nothing_stays_nothing_and_all_stays_all() {
        let seen = seen([5.0, 5.0, 2.0, 2.0]);
        for goes in [Goes::Always, Goes::IfItReachesAnEdge] {
            assert_eq!(seen.in_the_picture(NOTHING, goes), NOTHING);
            assert_eq!(seen.in_the_picture(ALL, goes), ALL);
            assert!(is_nothing(seen.in_the_picture([f32::NAN, 0.0, 0.5, 0.5], goes)));
        }
        let to_one_side = self::seen([7.3, 0.0, 0.0, 1.1]);
        let [left, down, right, up] = to_one_side.in_the_picture([-1.0, -0.9, 1.0, 1.0], Goes::Always);
        assert_eq!([left, down, right, up], ALL, "to the very edge where the title's own reaches it");
    }

    #[test]
    fn a_window_shows_the_outside_wherever_the_camera_turns_within_the_margin() {
        let seen = seen([10.0, 4.0, 3.0, 2.0]);
        let window = [[-14.0f64, -6.0f64], [9.0, 7.0]].map(|at| at.map(|degrees| degrees.to_radians().tan()));
        let [[left, down], [right, up]] = window.map(|at| on_screen(seen.wider, at).map(|side| side as f32));
        let let_through = seen.in_the_picture([left, down, right, up], Goes::Always);
        for (heading, pitch) in [(10.0, 3.0), (10.0, -2.0), (-4.0, 3.0), (-4.0, -2.0), (0.0, 0.0), (6.0, 1.0)] {
            for at in [[0, 0], [0, 1], [1, 0], [1, 1]] {
                let corner = [window[at[0]][0], window[at[1]][1]];
                let turned = once_turned(corner, f64::to_radians(heading), f64::to_radians(pitch)).expect("ahead");
                let [x, y] = on_screen(OWN, turned).map(|side| side as f32);
                let [left, down, right, up] = let_through;
                let inside = x > left - 1e-4 && x < right + 1e-4 && y > down - 1e-4 && y < up + 1e-4;
                assert!(inside, "{heading} {pitch} {x} {y} {let_through:?}");
            }
        }
        assert!(let_through.into_iter().all(|side| side.abs() < 0.75), "no more than the turn asks: {let_through:?}");
    }

    #[test]
    fn the_halves_of_the_title_hold_the_same() {
        let seen = seen([12.0, 0.0, 3.0, 3.0]);
        let parts = [[-0.5f32, -0.25, 0.125, 0.75], NOTHING];
        let mut halves = [0u16; 8];
        let turned = unsafe {
            _mm_storeu_si128(halves.as_mut_ptr().cast(), _mm256_cvtps_ph::<0>(_mm256_loadu_ps(parts.as_ptr().cast())));
            seen.halves_in_the_picture(halves.as_mut_ptr().cast(), Goes::Always);
            let mut turned = [[0.0f32; 4]; 2];
            _mm256_storeu_ps(turned.as_mut_ptr().cast(), _mm256_cvtph_ps(_mm_loadu_si128(halves.as_ptr().cast())));
            turned
        };
        assert!(near(turned[0], seen.in_the_picture(parts[0], Goes::Always)), "{turned:?}");
        assert_eq!(turned[1], NOTHING);
    }
}
