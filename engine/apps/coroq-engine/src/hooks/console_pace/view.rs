// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::light::camera;
use super::title::Title;

const STANCE: usize = 0xC0;
const LENS: usize = 0x6D0;

const MOST_UNSEEN: f32 = 0.0025;
const A_JUMP: f32 = 0.25;
const SETTLES_IN: u32 = 16;
const NEAR_M: f32 = 5.0;
const FAR_M: f32 = 5000.0;
const BORDER: [[f32; 2]; 8] = [[-1.0, 0.0], [1.0, 0.0], [0.0, -1.0], [0.0, 1.0], [-1.0, -1.0], [-1.0, 1.0], [1.0, -1.0], [1.0, 1.0]];
const UNIT: std::ops::Range<f32> = 0.98..1.02;
const HALF_HEIGHTS: std::ops::Range<f32> = 0.01..100.0;
const ASPECTS: std::ops::Range<f32> = 0.1..10.0;

type Axis = [f32; 3];

fn dot(a: Axis, b: Axis) -> f32 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

#[derive(Clone, Copy)]
struct Eye {
    axes: [Axis; 3],
    place: Axis,
    half: [f32; 2],
}

impl Eye {
    unsafe fn of(title: Title) -> Option<Eye> {
        let camera = unsafe { camera(title) };
        let [right, up, back, place] = unsafe { title.read::<[[f32; 4]; 4]>(camera + STANCE) }.map(|[x, y, z, _]| [x, y, z]);
        let [_, _, fov_degrees, aspect] = unsafe { title.read::<[f32; 4]>(camera + LENS) };
        let axes = [right, up, back];
        let high = (0.5 * fov_degrees).to_radians().tan();
        let stands = axes.into_iter().all(|axis| UNIT.contains(&dot(axis, axis))) && place.into_iter().all(f32::is_finite);
        let sees = HALF_HEIGHTS.contains(&high) && ASPECTS.contains(&aspect);
        (stands && sees).then_some(Eye { axes, place, half: [high * aspect, high] })
    }

    fn unseen_by(&self, other: &Eye, far_m: f32) -> f32 {
        let unseen = |[x, y]: [f32; 2]| {
            let from_it: Axis = std::array::from_fn(|n| {
                let ray = x * self.half[0] * self.axes[0][n] + y * self.half[1] * self.axes[1][n] - self.axes[2][n];
                far_m * ray + self.place[n] - other.place[n]
            });
            let [across, above, behind] = other.axes.map(|axis| dot(axis, from_it));
            let edge = (across.abs() / other.half[0]).max(above.abs() / other.half[1]);
            if behind < 0.0 { (0.5 * (edge / -behind - 1.0)).clamp(0.0, 1.0) } else { 1.0 }
        };
        BORDER.into_iter().map(unseen).fold(0.0, f32::max)
    }
}

pub(super) struct View {
    before: Option<Eye>,
    settles_in: u32,
    lands_in: u32,
}

impl View {
    pub(super) const fn new() -> View {
        View { before: None, settles_in: 0, lands_in: 0 }
    }

    pub(super) unsafe fn turns(&mut self, title: Title) {
        let now = unsafe { Eye::of(title) };
        let before = std::mem::replace(&mut self.before, now);
        let unseen = now.zip(before).map_or(1.0, |(now, before)| {
            let [near, far] = [NEAR_M, FAR_M].map(|far_m| now.unseen_by(&before, far_m));
            near.max(far).max(before.unseen_by(&now, FAR_M))
        });
        for (left, most) in [(&mut self.settles_in, MOST_UNSEEN), (&mut self.lands_in, A_JUMP)] {
            *left = if unseen > most { SETTLES_IN } else { left.saturating_sub(1) };
        }
    }

    pub(super) fn settles(&self) -> bool {
        self.settles_in > 0
    }

    pub(super) fn jumps(&self) -> bool {
        self.lands_in > 0
    }
}

#[cfg(test)]
pub(super) mod for_test {
    use super::*;

    pub(in super::super) const STILL: ([f32; 2], f32, [f32; 3]) = ([20.0, -5.0], 43.0, [3000.0, 500.0, 30.0]);

    pub(in super::super) fn looks(base: usize, ([yaw, tilt], fov_degrees, place): ([f32; 2], f32, [f32; 3])) {
        let ((sine, cosine), (up, flat)) = (yaw.to_radians().sin_cos(), tilt.to_radians().sin_cos());
        let axes = [[sine, -cosine, 0.0], [-cosine * up, -sine * up, flat], [-cosine * flat, -sine * flat, -up], place];
        let title = Title(base);
        unsafe {
            title.write(camera(title) + STANCE, axes.map(|[x, y, z]| [x, y, z, 0.0]));
            title.write(camera(title) + LENS, [0.1, 8000.0, fov_degrees, 16.0 / 9.0]);
        }
    }

    pub(in super::super) fn long_still(base: usize) -> View {
        let mut view = View::new();
        (0..=SETTLES_IN).for_each(|_| unsafe { view.turns(Title(base)) });
        assert!(!view.settles());
        view
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image::with_pages;
    use super::super::light::for_test::PAGES;
    use super::for_test::{STILL, long_still, looks};
    use super::*;

    const FPS: f32 = 57.0;

    struct Scene(usize, View);

    impl Scene {
        fn at(look: ([f32; 2], f32, Axis)) -> Scene {
            let base = with_pages(PAGES[9].end, &PAGES);
            looks(base, look);
            Scene(base, long_still(base))
        }

        fn settles(&mut self, look: ([f32; 2], f32, Axis)) -> bool {
            looks(self.0, look);
            unsafe { self.1.turns(Title(self.0)) };
            self.1.settles()
        }
    }

    fn turned(yaw: f32, tilt: f32) -> ([f32; 2], f32, Axis) {
        let ([from, level], fov, place) = STILL;
        ([from + yaw, level + tilt], fov, place)
    }

    fn moved(ahead_m: f32, aside_m: f32) -> ([f32; 2], f32, Axis) {
        let ([yaw, _], fov, [x, y, z]) = STILL;
        let (sine, cosine) = yaw.to_radians().sin_cos();
        ([yaw, 0.0], fov, [x + ahead_m * cosine + aside_m * sine, y + ahead_m * sine - aside_m * cosine, z])
    }

    fn zoomed(by: f32) -> ([f32; 2], f32, Axis) {
        (STILL.0, STILL.1 + by, STILL.2)
    }

    #[test]
    fn the_camera_is_read_where_the_rest_of_the_engine_reads_it() {
        let hooks = coroq_game::hooks::find_build_hooks(super::super::IMAGE);
        let cameras = hooks.and_then(|hooks| hooks.viewports).expect("the cameras of this build");
        let title = Title(Scene::at(STILL).0);
        let [first, second] = [0u32, 1].map(|in_use| unsafe {
            title.write(cameras.index[0], in_use);
            camera(title)
        });
        assert_eq!([first, second - first], [cameras.table, cameras.record]);
        assert_eq!([STANCE, LENS], [cameras.camera, cameras.perspective]);
    }

    #[test]
    fn a_view_that_uncovers_next_to_nothing_lets_it_rest() {
        let paths: [(&str, fn(f32) -> ([f32; 2], f32, Axis)); 7] = [
            ("still", |_| STILL),
            ("a slow look around", |s| turned(4.0 * s, -1.0 * s)),
            ("on foot, straight ahead", |s| moved(1.6 * s, 0.0)),
            ("in a car, straight ahead at 50 metres a second", |s| moved(50.0 * s, 0.0)),
            ("a long bend of a road", |s| turned(6.0 * s, 0.0)),
            ("a view that widens with the speed", |s| zoomed(5.0 * s)),
            ("a slow step aside", |s| moved(0.0, 0.8 * s)),
        ];
        for (what, path) in paths {
            let mut scene = Scene::at(path(0.0));
            let waits = (1..=114).filter(|&k| scene.settles(path(k as f32 / FPS))).count();
            assert_eq!(waits, 0, "{what}");
        }
    }

    #[test]
    fn what_a_view_uncovers_waits_until_its_light_is_sixteen_pictures_old() {
        let changes: [(&str, u32, fn(f32) -> ([f32; 2], f32, Axis)); 10] = [
            ("a flick of the mouse, 35 degrees in three tenths of a second", 17, |part| turned(35.0 * part, 0.0)),
            ("a stick pushed half way for a second", 57, |part| turned(-60.0 * part, 0.0)),
            ("a car that turns at a crossing", 114, |part| turned(90.0 * part, 0.0)),
            ("a look up", 10, |part| turned(0.0, 25.0 * part)),
            ("a look behind", 1, |part| turned(180.0 * part, 0.0)),
            ("a move to another street", 1, |part| moved(0.0, 300.0 * part)),
            ("a jump back", 1, |part| moved(-20.0 * part, 0.0)),
            ("a step aside in one picture", 1, |part| moved(0.0, 0.5 * part)),
            ("a zoom out", 1, |part| zoomed(20.0 * part)),
            ("a weapon that aims, in a quarter of a second", 14, |part| zoomed(-10.0 * part)),
        ];
        for (what, pictures, path) in changes {
            let mut scene = Scene::at(path(0.0));
            let waits = (1..=pictures).filter(|&k| scene.settles(path(k as f32 / pictures as f32))).count();
            assert_eq!(waits, pictures as usize, "{what}");
            let rests_at = (1..=60).find(|_| !scene.settles(path(1.0)));
            assert_eq!(rests_at, Some(SETTLES_IN), "{what}");
        }
    }

    #[test]
    fn a_turn_of_the_hand_is_no_jump_and_another_place_or_a_look_behind_at_once_is_one() {
        let jumps = |pictures: u32, path: fn(f32) -> ([f32; 2], f32, Axis)| {
            let mut scene = Scene::at(path(0.0));
            let jumped = |k: &u32| {
                scene.settles(path(*k as f32 / pictures as f32));
                scene.1.jumps()
            };
            (1..=pictures).filter(jumped).count()
        };
        assert_eq!(jumps(17, |part| turned(35.0 * part, 0.0)), 0, "35 degrees in three tenths of a second");
        assert_eq!(jumps(17, |part| turned(120.0 * part, 0.0)), 0, "120 degrees in as long");
        assert_eq!(jumps(114, |part| turned(90.0 * part, 0.0)), 0, "a car that turns at a crossing");
        assert_eq!(jumps(14, |part| zoomed(-10.0 * part)), 0, "a weapon that aims");
        assert_eq!(jumps(1, |part| turned(180.0 * part, 0.0)), 1, "a look behind");
        assert_eq!(jumps(1, |part| turned(40.0 * part, 0.0)), 1, "40 degrees at once");
        assert_eq!(jumps(1, |part| moved(0.0, 300.0 * part)), 1, "another street");
        let mut scene = Scene::at(turned(180.0, 0.0));
        looks(scene.0, STILL);
        unsafe { scene.1.turns(Title(scene.0)) };
        let lands_at = (1..=60).find(|_| {
            scene.settles(STILL);
            !scene.1.jumps()
        });
        assert_eq!(lands_at, Some(SETTLES_IN));
    }

    #[test]
    fn a_camera_that_cannot_be_read_never_lets_it_rest() {
        let mut scene = Scene::at(STILL);
        for unread in [([f32::NAN, 0.0], STILL.1, STILL.2), (STILL.0, 0.0, STILL.2), (STILL.0, STILL.1, [f32::INFINITY, 0.0, 0.0])] {
            assert!((0..40).all(|_| scene.settles(unread) && scene.1.jumps()), "{unread:?}");
        }
        assert_eq!((0..60).position(|_| !scene.settles(STILL)), Some(SETTLES_IN as usize));
    }
}
