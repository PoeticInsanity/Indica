// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_hle::middle_image::SORTED_AHEAD;

use super::eight::Eight;
use super::lens::{Lens, Margins};
use super::rooms::{ALL, Part, towards};
use super::turning::{Axes, Vector, axes, cross, dot};

const AWAY: usize = 0x78;
const PLACE: usize = 0xF0;
pub(super) const SIDES: usize = 0x560;
const ENDS: usize = 0x5A0;
const BY_ROWS: [usize; 2] = [0x5C0, 0x600];
const FARTHEST: f64 = 3.0;
const SPARE: f64 = 0.01;
const BESIDE_A_DOOR: f64 = 0.5;
const AMONG_ITS_SIDES: f64 = 50.0;
const BETWEEN_ITS_ENDS: f64 = 1.0;

pub(super) type Point = [f32; 4];

#[derive(Clone, Copy, Debug)]
pub(super) struct Stands {
    axes: Axes,
    place: Vector,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Reaches {
    axes: Axes,
    place: Vector,
    lens: Lens,
    from: Vector,
    to: Vector,
    farthest: f64,
    places: [Eight; 3],
}

pub(super) fn turned(axes: &Axes, heading: f64, pitch: f64) -> Axes {
    let ((across, along), (above, level)) = (heading.sin_cos(), pitch.sin_cos());
    let [right, up, back] = axes.map(|[x, y, z]| [x * along - y * across, x * across + y * along, z]);
    let mix = |a: Vector, x: f64, b: Vector, y: f64| std::array::from_fn(|k| a[k] * x + b[k] * y);
    [right, mix(up, level, back, above), mix(back, level, up, -above)]
}

pub(super) fn held_by(arm: Vector, axes: &Axes) -> Vector {
    std::array::from_fn(|k| (0..3).map(|axis| arm[axis] * axes[axis][k]).sum())
}

fn less(a: Vector, b: Vector) -> Vector {
    std::array::from_fn(|k| a[k] - b[k])
}

impl Stands {
    pub(super) unsafe fn of(view: usize) -> Stands {
        let place = std::array::from_fn(|k| f64::from(unsafe { ((view + PLACE + 4 * k) as *const f32).read() }));
        Stands { axes: unsafe { axes(view) }, place }
    }

    pub(super) fn reaches(&self, before: Option<&Stands>, arm: Vector, lens: Lens, by: Margins) -> Option<Reaches> {
        let lens = lens.wider(by)?;
        let round = |of: &Stands| less(of.place, held_by(arm, &of.axes));
        let walked = before.map_or([0.0; 3], |before| less(round(self), round(before)));
        let walked = if dot(walked, walked).sqrt() < FARTHEST { walked.map(|along| along * SORTED_AHEAD) } else { [0.0; 3] };
        let [left, right, up, down] = by.sides().map(|degrees| f64::from(degrees).to_radians());
        let held = held_by(arm, &self.axes);
        let (mut from, mut to) = ([0.0f64; 3], [0.0f64; 3]);
        for heading in [-right, -0.5 * right, 0.0, 0.5 * left, left] {
            for pitch in [-down, -0.5 * down, 0.0, 0.5 * up, up] {
                let swung = less(held_by(arm, &turned(&self.axes, heading, pitch)), held);
                for axis in 0..3 {
                    let along = dot(swung, self.axes[axis]);
                    (from[axis], to[axis]) = (from[axis].min(along), to[axis].max(along));
                }
            }
        }
        for axis in 0..3 {
            let along = dot(walked, self.axes[axis]);
            from[axis] += along.min(0.0) - SPARE;
            to[axis] += along.max(0.0) + SPARE;
        }
        from.into_iter().chain(to).all(f64::is_finite).then(|| Reaches::between(self, lens, from, to))
    }
}

impl Reaches {
    fn between(stands: &Stands, lens: Lens, from: Vector, to: Vector) -> Reaches {
        let Stands { axes, place } = *stands;
        let corners: [Vector; 8] = std::array::from_fn(|corner| {
            let at = std::array::from_fn(|axis| if corner >> axis & 1 == 0 { from[axis] } else { to[axis] });
            held_by(at, &axes)
        });
        let places = std::array::from_fn(|k| corners.map(|corner| corner[k] as f32));
        let square = |axis: usize| from[axis].abs().max(to[axis].abs()).powi(2);
        let farthest = (0..3).map(square).sum::<f64>().sqrt();
        Reaches { axes, place, lens, from, to, farthest, places }
    }

    pub(super) fn along(&self, way: Vector) -> f64 {
        let along = |axis: usize| {
            let along = dot(way, self.axes[axis]);
            (along * self.from[axis]).max(along * self.to[axis])
        };
        (0..3).map(along).sum()
    }

    pub(super) fn places(&self) -> [[f32; 3]; 8] {
        std::array::from_fn(|corner| self.places.map(|along| along[corner]))
    }

    pub(super) fn by_eight(&self) -> &[Eight; 3] {
        &self.places
    }

    pub(super) fn farthest(&self) -> f64 {
        self.farthest
    }

    pub(super) fn seen_along(self, axes: Axes) -> Reaches {
        Reaches::between(&Stands { axes, place: self.place }, self.lens, self.from, self.to)
    }

    pub(super) fn looks_along(&self, axes: &Axes) -> bool {
        self.axes == *axes
    }

    pub(super) fn may_stand_in(&self, door: [Point; 4]) -> bool {
        let [first, second, third, last] = door;
        let least = |a: Point, b: Point| -> Point { std::array::from_fn(|k| if a[k] < b[k] { a[k] } else { b[k] }) };
        let most = |a: Point, b: Point| -> Point { std::array::from_fn(|k| if a[k] > b[k] { a[k] } else { b[k] }) };
        let low = least(least(first, second), least(third, last));
        let high = most(most(first, second), most(third, last));
        let away = |axis: usize| (f64::from(low[axis]) - self.place[axis]).max(self.place[axis] - f64::from(high[axis]));
        let near = self.farthest + BESIDE_A_DOOR;
        if !(0..3).all(|axis| away(axis) <= near) {
            return false;
        }
        let [first, second, third] = [first, second, third].map(|[x, y, z, _]| less([x, y, z].map(f64::from), self.place));
        let across = cross(less(second, first), less(third, first));
        let ahead = dot(across, first);
        ahead <= self.along(across) && -ahead <= self.along(across.map(|one| -one))
    }

    fn among(&self, part: Part) -> [Vector; 2] {
        let [left, down, right, up] = part.map(f64::from);
        let [x, y] = towards(self.lens, [0.5 * (left + right), 0.5 * (down + up)]);
        let ahead = held_by([x, y, -1.0], &self.axes);
        [AMONG_ITS_SIDES, BETWEEN_ITS_ENDS].map(|far| std::array::from_fn(|k| self.place[k] + far * ahead[k]))
    }

    fn farther(&self, [x, y, z, w]: Point, inside: Vector) -> f32 {
        let (way, off) = ([x, y, z].map(f64::from), f64::from(w));
        let side = (dot(way, inside) + off).signum();
        (off + side * self.along(way.map(|one| -side * one))) as f32
    }

    unsafe fn moves_four(&self, rows: usize, inside: Vector) {
        let [x, y, z, w] = std::array::from_fn(|row| (rows + 0x10 * row) as *mut Point);
        let [x, y, z, off] = [x, y, z, w].map(|row| unsafe { row.read_unaligned() });
        let off: Point = std::array::from_fn(|k| self.farther([x[k], y[k], z[k], off[k]], inside));
        unsafe { w.write_unaligned(off) };
    }

    pub(super) unsafe fn moves_the_sides_of(&self, view: usize) {
        let [sides, ends] = self.among(ALL);
        for (at, inside) in (0..4).map(|k| (SIDES + 0x10 * k, sides)).chain([(ENDS, ends), (ENDS + 0x10, ends)]) {
            let plane = (view + at) as *mut Point;
            let [x, y, z, w] = unsafe { plane.read_unaligned() };
            unsafe { plane.write_unaligned([x, y, z, self.farther([x, y, z, w], inside)]) };
        }
        BY_ROWS.into_iter().zip([sides, ends]).for_each(|(rows, inside)| unsafe { self.moves_four(view + rows, inside) });
    }

    pub(super) unsafe fn moves_the_planes(&self, planes: usize, part: Part) {
        [planes, planes + 0x40]
            .into_iter()
            .zip(self.among(part))
            .for_each(|(rows, inside)| unsafe { self.moves_four(rows, inside) });
    }

    pub(super) unsafe fn steps_back_in(&self, view: usize) {
        let sides = (SIDES..ENDS).step_by(0x10).map(|side| unsafe { ((view + side) as *const Point).read_unaligned() });
        let [among, _] = self.among(ALL);
        let back = sides.filter_map(|[x, y, z, w]| {
            let way = [x, y, z].map(f64::from);
            let inside = (dot(way, among) + f64::from(w)).signum();
            let out = way.map(|one| -inside * one);
            let by = self.along(out) / dot(out, self.axes[2]);
            (by.is_finite() && by > 0.0).then_some(by)
        });
        let back = back.fold(0.0, f64::max);
        let place = (view + PLACE) as *mut [f32; 3];
        let stands = unsafe { place.read_unaligned() };
        let stands = std::array::from_fn(|k| (f64::from(stands[k]) + back * self.axes[2][k]) as f32);
        unsafe { place.write_unaligned(stands) };
        let along_its_back = (view + AWAY) as *mut f32;
        unsafe { along_its_back.write(along_its_back.read() - back as f32) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARM: Vector = [0.45, 0.2, 2.7];
    const LENS: Lens = Lens { opening: 50.0, shape: 16.0 / 9.0, aside: [0.0; 2] };

    fn camera(across: f64, above: f64) -> Axes {
        turned(&[[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]], across.to_radians(), above.to_radians())
    }

    fn stands(axes: Axes, round: Vector) -> Stands {
        let held = held_by(ARM, &axes);
        Stands { axes, place: std::array::from_fn(|k| round[k] + held[k]) }
    }

    fn holds(reaches: &Reaches, moved: Vector) -> bool {
        (0..3).all(|axis| {
            let along = dot(moved, reaches.axes[axis]);
            (reaches.from[axis] - 1e-9..=reaches.to[axis] + 1e-9).contains(&along)
        })
    }

    #[test]
    fn wherever_the_camera_turns_within_the_margin_its_eye_is_within_reach() {
        let now = stands(camera(37.0, -9.0), [100.0, 200.0, 30.0]);
        for by in [[2.0; 4], [12.0, 2.0, 3.0, 2.0], [2.0, 21.0, 2.0, 6.0]] {
            let reaches = now.reaches(None, ARM, LENS, Margins::up_to(21.0, by)).expect("a margin");
            let [left, right, up, down] = by.map(|degrees| f64::from(degrees).to_radians());
            for heading in (0..=40).map(|k| f64::from(k) / 40.0 * (left + right) - right) {
                for pitch in (0..=20).map(|k| f64::from(k) / 20.0 * (up + down) - down) {
                    let there = held_by(ARM, &turned(&now.axes, heading, pitch));
                    assert!(holds(&reaches, less(there, held_by(ARM, &now.axes))), "{by:?} {heading} {pitch} {reaches:?}");
                }
            }
            assert!(
                reaches.farthest() < 1.25 * 2.8 * left.max(right).max(up).max(down) * 1.42 + 0.02,
                "{by:?} {}",
                reaches.farthest()
            );
        }
        assert_eq!(now.reaches(None, ARM, LENS, Margins::NONE), None, "nothing turns");
    }

    #[test]
    fn what_it_goes_round_walks_on_until_the_image_in_the_middle() {
        let before = stands(camera(40.0, 0.0), [0.0; 3]);
        let now = stands(camera(37.0, 0.0), [0.12, -0.09, 0.0]);
        let by = Margins::up_to(21.0, [2.0; 4]);
        let [walks, waits] = [Some(&before), None].map(|before| now.reaches(before, ARM, LENS, by).expect("a margin"));
        assert!(holds(&walks, [0.08, -0.06, 0.0]) && !holds(&walks, [-0.08, 0.06, 0.0]), "two thirds of its step");
        let walked = [0.08, -0.06, 0.0];
        assert!((walks.along(walked) - waits.along(walked) - 0.01).abs() < 1e-9, "no more than that");
        let far = stands(camera(37.0, 0.0), [40.0, 0.0, 0.0]);
        let jumped = far.reaches(Some(&before), ARM, LENS, by).expect("a margin");
        assert!(jumped.farthest() < waits.farthest() + 1e-9, "a jump is not a step");
    }

    #[test]
    fn its_reach_along_a_way_is_that_of_its_farthest_corner() {
        let now = stands(camera(-61.0, 14.0), [5.0, 6.0, 7.0]);
        let reaches = now.reaches(None, ARM, LENS, Margins::up_to(21.0, [9.0, 2.0, 4.0, 2.0])).expect("a margin");
        for way in [[1.0, 0.0, 0.0], [0.3, -0.8, 0.52], [-0.6, 0.1, -0.79]] {
            let corners = reaches.places().map(|place| dot(place.map(f64::from), way));
            assert!((corners.into_iter().fold(f64::MIN, f64::max) - reaches.along(way)).abs() < 1e-6);
        }
        assert_eq!(reaches.along([0.0; 3]), 0.0);
    }

    #[test]
    fn a_plane_goes_away_from_what_it_borders_whichever_way_it_is_written() {
        let now = stands(camera(-61.0, 14.0), [2505.0, -5226.0, 7.0]);
        let reaches = now.reaches(None, ARM, LENS, Margins::up_to(21.0, [9.0, 2.0, 4.0, 2.0])).expect("a margin");
        let part = [0.4, -0.3, 0.7, 0.2];
        let to = |x: f32, y: f32| -> Vector {
            let [x, y] = towards(reaches.lens, [x, y].map(f64::from));
            held_by([x, y, -1.0], &now.axes)
        };
        let [left, down, right, up] = part;
        let corners = [to(left, down), to(right, down), to(right, up), to(left, up)];
        for written in [1.0, -1.0] {
            let mut rows = [[0.0f32; 4]; 4];
            for k in 0..4 {
                let out = cross(corners[k], corners[(k + 1) % 4]);
                let way = out.map(|one| written * one / dot(out, out).sqrt());
                (0..3).for_each(|axis| rows[axis][k] = way[axis] as f32);
                rows[3][k] = -dot(way, now.place) as f32;
            }
            let was = rows;
            unsafe { reaches.moves_four(&raw mut rows as usize, reaches.among(part)[0]) };
            for k in 0..4 {
                let way: Vector = std::array::from_fn(|axis| f64::from(was[axis][k]));
                let side = (dot(way, reaches.among(part)[0]) + f64::from(was[3][k])).signum();
                let away = side * f64::from(rows[3][k] - was[3][k]);
                assert!((away - reaches.along(way.map(|one| -side * one))).abs() < 2e-3 && away > 0.0, "{written} {k}: {away}");
            }
        }
    }
}
