// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;
use std::f64::consts::PI;
use std::ops::RangeInclusive;

use crate::presentation::between::CameraStep;

pub(super) type Vector = [f64; 3];
pub(super) type Corner = [[f32; 4]; 2];
type Rows = [[f64; 4]; 4];

pub(super) const WALKS: RangeInclusive<u64> = 1..=6;
pub(super) const FLICKS: RangeInclusive<u64> = 7..=18;
pub(super) const SLOWS: RangeInclusive<u64> = 15..=18;
pub(super) const NEARLY_STILL: u64 = 19;
pub(super) const SPINS: RangeInclusive<u64> = 20..=22;
pub(super) const ELSEWHERE: u64 = 23;
pub(super) const CLOSER: u64 = 27;
pub(super) const THROWN: u64 = 30;
pub(super) const ASIDE: u64 = 34;
pub(super) const BOUNCES: u64 = 36;
pub(super) const LAST: u64 = 38;
pub(super) const TURNS_AT_ANOTHER_SPEED: [u64; 5] = [7, 8, 18, 19, ASIDE];
const SHOTS: [u64; 2] = [ELSEWHERE, CLOSER];

const LENS: Rows = [[1.25, 0.0, 0.0, 0.0], [0.0, 2.25, 0.0, 0.0], [0.0, 0.0, 2e-5, -1.0], [0.0, 0.0, 0.2, 0.0]];
const TILE: f64 = 5.0;
const TILES: [i32; 4] = [-8, 28, -8, 16];
const TOP: std::ops::Range<usize> = 6..12;
const SUNWARD: Vector = [0.4, 0.3, 0.75];
const LIT: f64 = 64.0;
const DEEP: f64 = 120.0;
const HOVERS: f64 = 0.15;

fn dot(a: Vector, b: Vector) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

fn cross([ax, ay, az]: Vector, [bx, by, bz]: Vector) -> Vector {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

fn less(a: Vector, b: Vector) -> Vector {
    from_fn(|n| a[n] - b[n])
}

fn along(from: Vector, way: Vector, by: f64) -> Vector {
    from_fn(|n| from[n] + way[n] * by)
}

#[derive(Clone, Copy)]
pub(super) struct Pose {
    axes: [Vector; 3],
    place: Vector,
}

impl Pose {
    pub(super) fn upright(place: Vector, degrees: f64) -> Pose {
        let (sine, cosine) = degrees.to_radians().sin_cos();
        Pose { axes: [[cosine, sine, 0.0], [-sine, cosine, 0.0], [0.0, 0.0, 1.0]], place }
    }

    fn of(&self, corner: Vector) -> Vector {
        from_fn(|n| self.place[n] + (0..3).map(|axis| corner[axis] * self.axes[axis][n]).sum::<f64>())
    }

    fn sized(self, by: f64) -> Pose {
        Pose { axes: self.axes.map(|axis| axis.map(|n| n * by)), ..self }
    }

    pub(super) fn stands(&self) -> ([[f32; 3]; 3], Vector) {
        (self.axes.map(|axis| axis.map(|n| n as f32)), self.place)
    }

    pub(super) fn card(&self, eye: &Eye) -> [f32; 16] {
        let from = less(self.place, eye.place);
        from_fn(|n| match (n / 4, n % 4) {
            (3, 3) => 1.0,
            (_, 3) => 0.0,
            (3, column) => from[column] as f32,
            (row, column) => self.axes[row][column] as f32,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Eye {
    axes: [Vector; 3],
    place: Vector,
}

pub(super) fn step(image: u64) -> f64 {
    match image {
        image if !WALKS.contains(&image) => 1.0,
        image if image % 2 == 0 => 1.3,
        _ => 0.7,
    }
}

pub(super) fn clock(image: u64, ahead: f64) -> f64 {
    (1..=image).map(step).sum::<f64>() + ahead * step(image + 1)
}

fn yaw(image: u64, t: f64) -> f64 {
    let flick = |t: f64| 7.0 + 30.0 * (1.0 - (PI * (t - 7.0) / 12.0).cos());
    match image {
        ASIDE.. => 200.0 + (ASIDE - ELSEWHERE) as f64,
        ELSEWHERE.. => 200.0 + t - ELSEWHERE as f64,
        19.. => flick(19.0) + 5.0 * (t - 19.0),
        7.. => flick(t),
        _ => t,
    }
}

fn looking(degrees: [f64; 2]) -> [Vector; 3] {
    let [(sy, cy), (sp, cp)] = degrees.map(|n| n.to_radians().sin_cos());
    [[sy, -cy, 0.0], [-sp * cy, -sp * sy, cp], [cp * cy, cp * sy, sp].map(|n| -n)]
}

pub(super) fn eye(image: u64, ahead: f64) -> Eye {
    let t = clock(image, ahead);
    let up_and_down = if FLICKS.contains(&image) { 3.0 * (1.0 - (PI * (t - 7.0) / 6.0).cos()) } else { 0.0 };
    let [across, above] = super::by_hand::follows_the_hand(image as f64 + ahead);
    let axes = looking([yaw(image, t) + across, up_and_down - 8.0 + above]);
    let [right, _, forward] = [axes[0], axes[1], axes[2].map(|n| -n)];
    let walked = match image {
        ELSEWHERE.. => along([100.0, 40.0, 1.7], [-0.08, -0.03, 0.0], t - ELSEWHERE as f64),
        _ => along([0.0, 0.0, 1.7], [0.08, 0.06, 0.0], t),
    };
    let place = if image >= CLOSER { along(walked, forward, 3.0) } else { walked };
    let place = if image >= ASIDE { along(place, right, 0.2 * (t - ASIDE as f64)) } else { place };
    Eye { axes, place }
}

fn turn_from(before: [Vector; 3], now: [Vector; 3]) -> (Vector, f64) {
    let turned = |i: usize, j: usize| (0..3).map(|axis| now[axis][i] * before[axis][j]).sum::<f64>();
    let about = [turned(2, 1) - turned(1, 2), turned(0, 2) - turned(2, 0), turned(1, 0) - turned(0, 1)];
    let sine = dot(about, about).sqrt();
    let by = sine.atan2(turned(0, 0) + turned(1, 1) + turned(2, 2) - 1.0);
    (about.map(|n| n / sine.max(f64::MIN_POSITIVE)), by)
}

fn turned(axes: [Vector; 3], (about, by): (Vector, f64)) -> [Vector; 3] {
    let (sine, cosine) = by.sin_cos();
    axes.map(|axis| {
        let (aside, rest) = (cross(about, axis), dot(about, axis) * (1.0 - cosine));
        from_fn(|n| axis[n] * cosine + aside[n] * sine + about[n] * rest)
    })
}

pub(super) fn eye_half_way(image: u64) -> Eye {
    if SHOTS.contains(&(image + 1)) {
        return eye(image, 0.5);
    }
    let [now, next] = [image, image + 1].map(|image| eye(image, 0.0));
    let (about, by) = turn_from(now.axes, next.axes);
    Eye { axes: turned(now.axes, (about, by / 2.0)), place: along(now.place, less(next.place, now.place), 0.5) }
}

fn times(a: &Rows, b: &Rows) -> Rows {
    from_fn(|row| from_fn(|n| (0..4).map(|k| a[row][k] * b[k][n]).sum()))
}

impl Eye {
    pub(super) fn ahead_of_a_wall(place: Vector) -> Eye {
        Eye { axes: [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]], place }
    }

    pub(super) fn under_the_sky(degrees: [f64; 2]) -> Eye {
        Eye { axes: looking(degrees), place: [0.0, 0.0, 1.7] }
    }

    pub(super) fn directions(&self) -> [[f64; 3]; 3] {
        let [right, up, back] = self.axes;
        from_fn(|n| [right[n] / LENS[0][0], up[n] / LENS[1][1], -back[n]])
    }

    pub(super) fn turned_by_since(&self, before: &Eye) -> [f64; 2] {
        let [now, before] = [self, before].map(|eye| eye.axes[2].map(|n| -n));
        [now[1].atan2(now[0]) - before[1].atan2(before[0]), now[2].asin() - before[2].asin()]
    }

    pub(super) fn turned_by_hand(self, [heading, pitch]: [f64; 2], arm: Vector) -> Eye {
        let axes = turned(self.axes, ([0.0, 0.0, 1.0], heading));
        let axes = turned(axes, (axes[0], pitch));
        let swung = |n: usize| (0..3).map(|k| arm[k] * (axes[k][n] - self.axes[k][n])).sum::<f64>();
        Eye { axes, place: from_fn(|n| self.place[n] + swung(n)) }
    }

    pub(super) fn off(&self, chosen: &Eye, step: &CameraStep) -> [f64; 2] {
        let axes = chosen.axes.map(|axis| step.turned.map(|row| dot(row, axis)));
        let away = less(along(chosen.place, step.by, 1.0), self.place);
        [dot(away, away).sqrt(), turn_from(self.axes, axes).1.to_degrees()]
    }

    pub(super) fn turned(&self) -> [[f32; 3]; 3] {
        from_fn(|n| self.axes.map(|axis| axis[n] as f32))
    }

    pub(super) fn stands(&self) -> [f32; 3] {
        self.place.map(|n| n as f32)
    }

    fn seen(&self, way: Vector) -> Vector {
        self.axes.map(|axis| dot(way, axis))
    }

    fn view(&self, behind: Vector) -> Rows {
        from_fn(|row| from_fn(|n| if n == 3 { f64::from(u8::from(row == 3)) } else if row == 3 { behind[n] } else { self.axes[n][row] }))
    }

    pub(super) fn block(&self, former: &Eye) -> [f32; 128] {
        self.through(&LENS, former)
    }

    fn through(&self, lens: &Rows, former: &Eye) -> [f32; 128] {
        let mut all = [0.0; 128];
        let (now, before) = (self.view([0.0; 3]), former.view(former.seen(less(self.place, former.place))));
        let axes: Rows = from_fn(|row| from_fn(|n| if row < 3 && n < 3 { self.axes[row][n] } else { f64::from(u8::from(row == n)) }));
        let [x, y, z] = self.place;
        let tile = self.place.map(|n| n - (n / 32.0).floor() * 32.0);
        let places = [[-x, -y, -z, 1.0], [tile[0], tile[1], tile[2], 0.0]];
        let mut put = |at: usize, rows: &[[f64; 4]]| {
            rows.iter().flatten().enumerate().for_each(|(n, value)| all[at / 4 + n] = *value as f32);
        };
        put(0x00, &now);
        put(0x40, lens);
        put(0x80, &axes);
        put(0xC0, &places);
        put(0xE0, &before);
        put(0x120, lens);
        put(0x160, &times(&now, lens));
        put(0x1A0, &times(&before, lens));
        all
    }

    fn of_the_sun(&self, image: u64) -> (Eye, Rows) {
        let unit = |way: Vector| way.map(|n| n / dot(way, way).sqrt());
        let back = unit(SUNWARD);
        let right = unit(cross([0.0, 0.0, 1.0], back));
        let sun = Eye { axes: [right, cross(back, right), back], place: self.place };
        let middle = if image < ELSEWHERE { [12.0, 5.0, 0.0] } else { [92.0, 36.0, 0.0] };
        let [x, y, z] = sun.seen(less(middle, self.place));
        let (wide, deep) = (2.0 / LIT, 1.0 / DEEP);
        let middle = [-wide * x, -wide * y, 0.5 - deep * z, 1.0];
        (sun, [[wide, 0.0, 0.0, 0.0], [0.0, wide, 0.0, 0.0], [0.0, 0.0, deep, 0.0], middle])
    }

    pub(super) fn sun(&self, image: u64, slice: f64) -> ([f32; 128], [f32; 192]) {
        let (sun, lens) = self.of_the_sun(image);
        let mut read = [0.0; 192];
        let mut put = |at: usize, row: Vector| (0..3).for_each(|n| read[at / 4 + n] = row[n] as f32);
        (0..3).for_each(|row| put(16 * row, sun.axes.map(|axis| axis[row])));
        let [_, _, deep, [x, y, near, _]] = lens;
        put(0x90, [slice / LIT, -slice / LIT, deep[2]]);
        put(0xD0, [slice * (0.5 + x / 2.0), slice * (0.5 - y / 2.0), near + HOVERS / DEEP]);
        (sun.through(&lens, &sun), read)
    }

    pub(super) fn sees(&self, part: &Part, [left, right, up, down]: [f64; 4]) -> bool {
        let [x, y, back] = self.seen(less(part.centre, self.place));
        let outside = |(side, axis, margin): (f64, usize, f64)| {
            let (sine, cosine) = (edge(axis) + margin.to_radians()).sin_cos();
            side * cosine + back * sine > part.radius
        };
        ![(-x, 0, left), (x, 0, right), (y, 1, up), (-y, 1, down)].into_iter().any(outside)
    }
}

fn edge(axis: usize) -> f64 {
    (1.0 / LENS[axis][axis]).atan()
}

pub(super) fn margins(image: u64) -> [f64; 4] {
    let [before, now] = [image - 1, image].map(|image| eye(image, 0.0).axes);
    let (about, by) = turn_from(before, now);
    if !(0.01..20.0).contains(&by.to_degrees()) {
        return [0.0; 4];
    }
    let further = turned(now, (about, by / 2.0));
    let corners = [[-1.0, -1.0], [-1.0, 1.0], [1.0, -1.0], [1.0, 1.0]].map(|[x, y]| {
        let way = along(along(further[2].map(|n: f64| -n), further[0], x / LENS[0][0]), further[1], y / LENS[1][1]);
        now.map(|axis| dot(way, axis))
    });
    [(0, -1.0), (0, 1.0), (1, 1.0), (1, -1.0)].map(|(axis, side)| {
        let furthest = corners.map(|corner| (side * corner[axis]).atan2(-corner[2])).into_iter().fold(0.0, f64::max);
        let beyond = (furthest - edge(axis)).to_degrees();
        if beyond > 0.01 { beyond + 0.25 } else { 0.0 }
    })
}

pub(super) const THINGS: usize = 8;
pub(super) const WALKER: usize = THINGS - 1;
const SIZE_OF_THE_WALKER: f64 = 0.942;

pub(super) fn things(image: u64, ahead: f64, eye: &Eye) -> [Pose; THINGS] {
    let t = clock(image, ahead);
    let there = f64::from(u8::from(image >= THROWN));
    let [right, up, back] = eye.axes;
    let held = from_fn(|n| eye.place[n] + 0.3 * right[n] - 0.22 * up[n] - 0.9 * back[n]);
    [
        Pose::upright([0.0; 3], 0.0),
        Pose::upright([6.0 + 0.25 * t, 2.0, 0.0], 0.0),
        Pose::upright([9.0, -1.0 + 0.05 * t, 0.0], 10.0 * t),
        Pose { axes: [right, up, back], place: held },
        Pose::upright([91.0, 36.0, 0.6 + 1.2 * (PI * t / 9.0).sin().abs()], 0.0),
        Pose::upright([90.0 - 12.0 * there, 32.0, 0.0], 0.0),
        Pose::upright([88.0, 38.5 + 1.5 * there, 0.0], 0.0),
        Pose::upright([93.0, 35.0 + 0.05 * (t - ELSEWHERE as f64), 0.0], 90.0).sized(SIZE_OF_THE_WALKER),
    ]
}

pub(super) const ROLLING: usize = 2;

pub(super) fn rolling(image: u64, ahead: f64) -> [[f32; 12]; ROLLING] {
    let t = clock(image, ahead) - CLOSER as f64;
    let wheel = |place: Vector, sizes: Vector, turned: f64, rolled: f64| {
        let ((sine, cosine), (s, c)) = (turned.to_radians().sin_cos(), rolled.to_radians().sin_cos());
        let axes = [[cosine, sine, 0.0], [-sine * c, cosine * c, s], [sine * s, -cosine * s, c]];
        from_fn(|n| (if n % 4 == 3 { place[n / 4] } else { sizes[n / 4] * axes[n / 4][n % 4] }) as f32)
    };
    [
        wheel([92.0 - 0.2 * t, 36.2, 1.4], [0.7, 1.6, 0.8], 25.0 + 3.0 * t, 24.0 * t),
        wheel([90.5, 38.0 - 0.15 * t, 0.9], [1.2, 0.6, 1.0], 70.0, -31.0 * t),
    ]
}

pub(super) fn boxed(from: Vector, to: Vector, colour: [f32; 3], pose: &Pose) -> Vec<Corner> {
    const FACES: [([usize; 4], f32); 6] =
        [([0, 1, 3, 2], 0.5), ([4, 5, 7, 6], 1.0), ([0, 1, 5, 4], 0.7), ([2, 3, 7, 6], 0.8), ([0, 2, 6, 4], 0.6), ([1, 3, 7, 5], 0.9)];
    let corner = |n: usize| pose.of(from_fn(|axis| if n >> axis & 1 == 1 { to[axis] } else { from[axis] }));
    let seen = |n: usize, light: f32| {
        let [x, y, z] = corner(n).map(|n| n as f32);
        [[x, y, z, 1.0], [colour[0] * light, colour[1] * light, colour[2] * light, 1.0]]
    };
    FACES.iter().flat_map(|&(of, light)| [0, 1, 2, 0, 2, 3].map(|n: usize| seen(of[n], light))).collect()
}

pub(super) struct Part {
    pub(super) corners: Vec<Corner>,
    centre: Vector,
    radius: f64,
}

impl Part {
    fn new(from: Vector, to: Vector, colour: [f32; 3]) -> Part {
        let half = less(to, from).map(|n| n / 2.0);
        let corners = boxed(from, to, colour, &Pose::upright([0.0; 3], 0.0));
        Part { corners, centre: along(from, half, 1.0), radius: dot(half, half).sqrt() }
    }
}

pub(super) fn still() -> Vec<Part> {
    let [west, east, south, north] = TILES;
    let tile = |x: i32, y: i32| {
        let from = [f64::from(x) * TILE, f64::from(y) * TILE, -0.2];
        let shade = 0.35 + 0.3 * ((x + y).rem_euclid(2) as f32) + 0.02 * ((x * 7 + y * 3).rem_euclid(5) as f32);
        let Part { corners, centre, radius } = Part::new(from, [from[0] + TILE, from[1] + TILE, 0.0], [shade, shade, 0.9 * shade]);
        Part { corners: corners[TOP].to_vec(), centre, radius }
    };
    let house = |n: i32| {
        let (x, y) = (f64::from((n * 37).rem_euclid(180) - 40), f64::from((n * 53).rem_euclid(116) - 38));
        let (wide, high) = (1.0 + f64::from(n % 3), 2.0 + f64::from(n * 5 % 7));
        let colour = [0.3 + 0.1 * (n % 7) as f32, 0.9 - 0.1 * (n % 6) as f32, 0.2 + 0.15 * (n % 5) as f32];
        Part::new([x, y, 0.0], [x + wide, y + wide, high], colour)
    };
    let clear = |part: &Part| {
        let near = |[x, y]: [f64; 2]| (part.centre[0] - x).hypot(part.centre[1] - y) < 6.0;
        !near([0.0, 0.0]) && !near([98.0, 39.0])
    };
    let tiles = (west..east).flat_map(|x| (south..north).map(move |y| (x, y))).map(|(x, y)| tile(x, y));
    tiles.chain((0..90).map(house).filter(clear)).collect()
}

pub(super) fn thing(n: usize) -> Vec<Corner> {
    let whole = Pose::upright([0.0; 3], 0.0);
    let of = |half: [f64; 2], from: f64, to: f64, colour| boxed([-half[0], -half[1], from], [half[0], half[1], to], colour, &whole);
    match n {
        1 => [of([2.0, 0.9], 0.3, 1.0, [0.9, 0.1, 0.1]), of([1.0, 0.8], 1.0, 1.6, [0.2, 0.3, 0.6])].concat(),
        2 => of([0.8, 0.25], 0.2, 1.8, [0.95, 0.8, 0.1]),
        3 => boxed([-0.04, -0.05, -0.25], [0.04, 0.05, 0.25], [0.2, 0.9, 0.9], &whole),
        4 => of([0.4, 0.4], -0.4, 0.4, [0.9, 0.3, 0.9]),
        5 => of([0.6, 0.6], 0.0, 1.4, [0.1, 0.9, 0.3]),
        6 => of([0.3, 0.3], 0.0, 1.0, [1.0, 0.5, 0.0]),
        _ => Vec::new(),
    }
}

pub(super) fn walker(image: u64, ahead: f64) -> Vec<Corner> {
    let swing = 30.0 * (PI * clock(image, ahead) / 14.0).sin();
    let whole = Pose::upright([0.0; 3], 0.0);
    let limb = |at: Vector, long: f64, degrees: f64, colour| {
        let (sine, cosine) = degrees.to_radians().sin_cos();
        let pose = Pose { axes: [[cosine, 0.0, sine], [0.0, 1.0, 0.0], [-sine, 0.0, cosine]], place: at };
        boxed([-0.07, -0.07, -long], [0.07, 0.07, 0.0], colour, &pose)
    };
    [
        boxed([-0.12, -0.2, 0.85], [0.12, 0.2, 1.45], [0.2, 0.4, 0.9], &whole),
        boxed([-0.1, -0.1, 1.5], [0.1, 0.1, 1.75], [0.95, 0.75, 0.6], &whole),
        limb([0.0, 0.1, 0.87], 0.87, swing, [0.3, 0.3, 0.35]),
        limb([0.0, -0.1, 0.87], 0.87, -swing, [0.45, 0.45, 0.5]),
        limb([0.0, 0.28, 1.42], 0.6, -swing, [0.95, 0.75, 0.6]),
        limb([0.0, -0.28, 1.42], 0.6, swing, [0.85, 0.65, 0.5]),
    ]
    .concat()
}
