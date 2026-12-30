// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::title::Title;

const INDOORS: usize = 0xAB4_BE0C;
const BUILDING: usize = 0x9F1_48D8;
const ROOM: usize = 0x9E5_813C;
const LIGHTNING: usize = 0x9AA_CAC0;
const CLOCK_STEP_S: usize = 0x8D7_A990;
const LAMPS: usize = 0x6B5_2050;
const LAMPS_COUNT: usize = 0x88C_D814;
const CAMERAS: usize = 0xA94_BBB0;
const CAMERA_IN_USE: usize = 0xA21_0D10;

const LAMP: usize = 0x3D0;
const MOST_LAMPS: usize = 0x180;
const LAMP_FIXTURE: usize = 0x288;
const LAMP_LEFT_IT: usize = 0x366;
const CAMERA: usize = 0x730;
const CAMERA_PLACE: usize = 0xF0;

const HURRIED_CLOCK_S: u32 = 5;
const NEAR_M: f32 = 40.0;
const LOOKED_AT_M: f32 = 50.0;
const SAME_M: f32 = 1.5;

type Place = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    Nothing,
    Lamp,
    Whole,
}

pub(super) struct Light {
    indoors: u32,
    room: (usize, u32),
    looked: bool,
    before: Vec<(Place, bool)>,
    now: Vec<(Place, bool)>,
}

fn within(a: Place, b: Place, reach_m: f32) -> bool {
    a.into_iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum::<f32>() <= reach_m * reach_m
}

fn one_is_new(lamps: &[(Place, bool)], known: &[(Place, bool)]) -> bool {
    let (mut met, mut next) = ([false; MOST_LAMPS], 0);
    lamps.iter().any(|&(place, near)| {
        let found = (0..known.len())
            .map(|k| (next + k) % known.len())
            .find(|&k| !met[k] && within(known[k].0, place, SAME_M));
        if let Some(k) = found {
            (met[k], next) = (true, k + 1);
        }
        near && found.is_none()
    })
}

pub(super) unsafe fn camera(title: Title) -> usize {
    let in_use = unsafe { title.read::<u32>(CAMERA_IN_USE) } as usize & 1;
    CAMERAS + in_use * CAMERA
}

impl Light {
    pub(super) const fn new() -> Light {
        Light { indoors: 0, room: (0, 0), looked: false, before: Vec::new(), now: Vec::new() }
    }

    pub(super) unsafe fn changes(&mut self, title: Title, look: bool) -> Change {
        let (indoors, room) = unsafe { (title.read(INDOORS), (title.read(BUILDING), title.read(ROOM))) };
        let walked = std::mem::replace(&mut self.indoors, indoors) != indoors;
        let entered = std::mem::replace(&mut self.room, room) != room;
        let lightning = unsafe { title.read::<u32>(LIGHTNING) } != 0;
        let hurried = unsafe { title.read::<i32>(CLOCK_STEP_S) }.unsigned_abs() >= HURRIED_CLOCK_S;
        let lamp = unsafe { self.lamps_change(title, look) };
        if walked || entered || lightning || hurried {
            Change::Whole
        } else if lamp {
            Change::Lamp
        } else {
            Change::Nothing
        }
    }

    unsafe fn lamps_change(&mut self, title: Title, look: bool) -> bool {
        std::mem::swap(&mut self.before, &mut self.now);
        self.now.clear();
        let looked = std::mem::replace(&mut self.looked, look);
        let (lamps, count) = unsafe { (title.read::<usize>(LAMPS), title.read::<u32>(LAMPS_COUNT) as usize) };
        if !look || lamps == 0 {
            return false;
        }
        let camera: Place = unsafe { title.read(camera(title) + CAMERA_PLACE) };
        for lamp in (0..count.min(MOST_LAMPS)).map(|k| lamps + k * LAMP) {
            let place = unsafe { (lamp as *const Place).read_volatile() };
            let left_it = unsafe { ((lamp + LAMP_LEFT_IT) as *const u8).read_volatile() } != 0;
            let of_a_building = !left_it && unsafe { ((lamp + LAMP_FIXTURE) as *const usize).read_volatile() } != 0;
            if !of_a_building && within(place, camera, LOOKED_AT_M) {
                self.now.push((place, within(place, camera, NEAR_M)));
            }
        }
        looked && (one_is_new(&self.now, &self.before) || one_is_new(&self.before, &self.now))
    }
}

#[cfg(test)]
pub(super) mod for_test {
    pub(in super::super) const PAGES: [std::ops::Range<usize>; 10] = [
        0x6B5_2000..0x6B5_3000,
        0x87B_A000..0x881_7000,
        0x88C_D000..0x88C_E000,
        0x8D7_A000..0x8D7_B000,
        0x9AA_C000..0x9AA_D000,
        0x9E5_8000..0x9E5_9000,
        0x9F1_4000..0x9F1_5000,
        0xA21_0000..0xA21_1000,
        0xA94_B000..0xA94_D000,
        0xAB4_B000..0xAB4_C000,
    ];
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image::{assert_aims, assert_holds, with_pages, write};
    use super::for_test::PAGES;
    use super::*;

    const KEPT_AT: usize = 0x87B_AF40;

    #[test]
    fn the_title_reads_its_light_where_we_do() {
        assert_aims(&[
            (INDOORS, 0x22_CD4F, 0),
            (0x51A_1110, 0x22_CDDB, 0),
            (BUILDING, 0x51A_1127, 0),
            (ROOM, 0x51A_113A, 0),
            (LIGHTNING, 0x49_750F, 0),
            (CLOCK_STEP_S, 0x356_5E22, 0),
            (LAMPS, 0xDC_4928, 0),
            (LAMPS_COUNT, 0xDC_4A9D, 0),
            (CAMERA_IN_USE, 0x22_CFF5, 0),
            (CAMERAS, 0x22_CFFC, 0),
        ]);
        assert_holds(0xDC_492C, &[0x43, 0x80, 0xBC, 0x3C, 0x66, 3, 0, 0, 0]);
        assert_holds(0xDC_4937, &[0x4B, 0x8B, 0xBC, 0x3C, 0x88, 2, 0, 0]);
        assert_holds(0xDC_4AA4, &[0x49, 0x81, 0xC7, 0xD0, 3, 0, 0]);
        assert_holds(0x22_D000, &[0x48, 0x69, 0xC0, 0x30, 7, 0, 0]);
        assert_holds(0x22_D007, &[0xC5, 0xF8, 0x28, 0x94, 0x08, 0xF0, 0, 0, 0]);
    }

    struct Scene(Title, Light);

    impl Scene {
        fn new() -> Scene {
            let base = with_pages(PAGES[9].end, &PAGES);
            write(base + LAMPS, &(base + KEPT_AT).to_le_bytes());
            write(base + CAMERA_IN_USE, &1u32.to_le_bytes());
            let mut scene = Scene(Title(base), Light::new());
            scene.camera([1000.0, -500.0, 30.0]);
            assert_eq!(scene.changes(), Change::Nothing);
            scene
        }

        fn camera(&mut self, place: Place) {
            unsafe { self.0.write(CAMERAS + CAMERA + CAMERA_PLACE, place) };
        }

        fn lamps(&mut self, lamps: &[(Place, usize, u8)]) -> Change {
            for (k, &(place, fixture, left_it)) in lamps.iter().enumerate() {
                let lamp = KEPT_AT + k * LAMP;
                unsafe {
                    self.0.write(lamp, place);
                    self.0.write(lamp + LAMP_FIXTURE, fixture);
                    self.0.write(lamp + LAMP_LEFT_IT, left_it);
                }
            }
            unsafe { self.0.write(LAMPS_COUNT, lamps.len() as u32) };
            self.changes()
        }

        fn set<T>(&mut self, rva: usize, value: T) -> Change {
            unsafe { self.0.write(rva, value) };
            self.changes()
        }

        fn changes(&mut self) -> Change {
            unsafe { self.1.changes(self.0, true) }
        }
    }

    fn at(x: f32) -> Place {
        [1000.0 + x, -500.0, 28.0]
    }

    #[test]
    fn a_shot_or_headlights_near_the_camera_change_the_light_when_they_come_and_when_they_go() {
        let mut scene = Scene::new();
        let street = (at(6.0), 0x1234_5678, 0);
        let lights = |x: f32| (at(x), 0, 0);
        let steps = [
            (vec![street], Change::Nothing),
            (vec![street, lights(12.0)], Change::Lamp),
            (vec![street, lights(12.9)], Change::Nothing),
            (vec![lights(3.0), street, lights(13.8)], Change::Lamp),
            (vec![lights(13.9), lights(3.0), street], Change::Nothing),
            (vec![street, lights(14.0)], Change::Lamp),
            (vec![lights(14.0)], Change::Nothing),
            (vec![lights(14.0), (at(5.0), 0x1234_5678, 1)], Change::Lamp),
            (vec![lights(14.0)], Change::Lamp),
            (vec![lights(14.3), lights(14.0)], Change::Lamp),
            (vec![lights(14.0), lights(14.3)], Change::Nothing),
            (vec![lights(14.3)], Change::Lamp),
        ];
        for (k, (lamps, change)) in steps.into_iter().enumerate() {
            assert_eq!(scene.lamps(&lamps), change, "step {k}");
        }
    }

    #[test]
    fn a_lamp_far_away_and_one_that_crosses_the_reach_change_nothing() {
        let mut scene = Scene::new();
        assert_eq!(scene.lamps(&[(at(90.0), 0, 0)]), Change::Nothing);
        for x in [51.0, 50.4, 49.9, 49.0, 41.0, 40.2, 39.5, 39.0, 40.5, 41.6, 43.0, 44.4, 45.8, 47.2, 48.6, 49.9, 51.0] {
            assert_eq!(scene.lamps(&[(at(x), 0, 0)]), Change::Nothing, "at {x} m");
        }
        assert_eq!(scene.lamps(&[(at(39.0), 0, 0)]), Change::Lamp);
    }

    #[test]
    fn a_picture_that_was_not_looked_at_is_not_compared() {
        let mut scene = Scene::new();
        scene.lamps(&[(at(4.0), 0, 0)]);
        assert_eq!(unsafe { scene.1.changes(scene.0, false) }, Change::Nothing);
        assert_eq!([scene.changes(), scene.changes()], [Change::Nothing; 2]);
        assert_eq!(scene.lamps(&[]), Change::Lamp);
    }

    #[test]
    fn a_room_a_lightning_and_a_hurried_clock_change_the_whole_light() {
        let mut scene = Scene::new();
        for (indoors, change) in [(0.0f32, Change::Nothing), (0.3, Change::Whole), (1.0, Change::Whole), (1.0, Change::Nothing)] {
            assert_eq!(scene.set(INDOORS, indoors), change, "{indoors}");
        }
        assert_eq!([scene.set(ROOM, 7u32), scene.set(ROOM, 7u32)], [Change::Whole, Change::Nothing]);
        assert_eq!([scene.set(BUILDING, 0x20_0000usize), scene.set(ROOM, 7u32)], [Change::Whole, Change::Nothing]);
        assert_eq!([scene.set(LIGHTNING, 2u32), scene.changes()], [Change::Whole; 2]);
        assert_eq!(scene.set(LIGHTNING, 0u32), Change::Nothing);
        for (seconds, change) in [(1, Change::Nothing), (4, Change::Nothing), (5, Change::Whole), (-3600, Change::Whole)] {
            assert_eq!(scene.set(CLOCK_STEP_S, seconds), change, "{seconds} s in one picture");
        }
    }
}
