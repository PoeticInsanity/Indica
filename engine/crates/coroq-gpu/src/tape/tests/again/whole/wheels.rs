// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const WHEELS_TOO: &str = "show each image and the one in the middle, with wheels that roll";
const TO_THE_NEXT: &str = "show each image and the one half way to the camera of the next, with wheels that roll";

const FIRST: u64 = CLOSER + 1;
const LAST_ONE: u64 = ASIDE - 1;
const PLACES_OF_THEM: u64 = 0x3000;
const EACH: u64 = 0x100;
const HELD: u64 = 0x80;
const ALONE: u64 = 0xC0;
const ENTRIES_OF_ONE: u64 = 5;
const DRAWN: u64 = 2 * ROLLING as u64;
const SHAPES: [usize; ROLLING] = [2, 4];
const WITH_ITS_PLACE_BEFORE: [u32; 10] =
    [0, 0, ENTRIES_OF_ONE as u32 | 1 << 24, 3 << 24, 0, 0, 1 << 16 | 1004, 18, 2 << 16 | 8, 3 << 16 | 86];
const AMONG_OTHERS: [u32; 11] =
    [0, 0, ENTRIES_OF_ONE as u32 | 2 << 24, 3 << 24, 0, 0, 1 << 16 | 717, 4 << 16 | 1314, 18, 2 << 16 | 8, 3 << 16 | 86];
const ONCE_MORE: [u32; 10] = [0, 0, ENTRIES_OF_ONE as u32 | 1 << 24, 3 << 24, 0, 0, 1 << 16 | 717, 18, 2 << 16 | 8, 3 << 16 | 86];

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if [WHEELS_TOO, TO_THE_NEXT].contains(&role) {
        child.env(SWITCH, "1");
    }
    if role == TO_THE_NEXT {
        child.env(NEXT_CAMERA, "1");
    }
}

struct Wheels {
    title: Title,
    views: This,
    drawing: This,
}

impl Wheels {
    fn new(role: &str) -> Wheels {
        let wheels = Wheels {
            title: Title::new(role),
            views: descriptor_heap(0, (ENTRIES_OF_ONE * DRAWN * PLACES) as u32, true),
            drawing: drawing_pipeline(&placed_corners(Placed::InTheWorld), &coloured(), true),
        };
        for (place, n) in (0..PLACES).flat_map(|place| (0..DRAWN).map(move |n| (place, n))) {
            let (table, at) = (wheels.table(place, n), wheels.at(place, n % ROLLING as u64));
            wheels.title.describes(table, place, 0);
            let (from, len) = [(0, 128), (0, 64), (ALONE, 64), (ALONE, 64)][n as usize];
            rows_seen(at + from, len, table + VIEW);
            rows_seen(at + HELD, 64, table + 4 * VIEW);
        }
        wheels
    }

    fn table(&self, place: u64, n: u64) -> u64 {
        slots(self.views) + ENTRIES_OF_ONE * (DRAWN * place + n) * VIEW
    }

    fn at(&self, place: u64, n: u64) -> u64 {
        START as u64 + place * PLACE + PLACES_OF_THEM + EACH * n
    }

    fn recorded(&self, list: This, place: u64, image: u64, taken: Taken) {
        self.title.told_of(place, image, taken);
        let [now, before] = [image, image - 1].map(|image| rolling(image, taken.ahead()));
        call(list, 32, [2, at(&[self.views, self.title.images.samplers])]);
        self.title.begins_to_draw(list, self.drawing);
        for (n, model) in SHAPES.into_iter().enumerate() {
            let stands = self.at(place, n as u64);
            let held = if n == 0 { 48 } else { HELD };
            write(stands, &[7.5f32; EACH as usize / 4]);
            write(stands, &now[n]);
            write(stands + held, &before[n]);
            write(stands + ALONE, &now[n]);
            written(stands, EACH as usize);
            let layout = if n == 0 { at(&WITH_ITS_PLACE_BEFORE) } else { at(&AMONG_OTHERS) };
            let [corners, many] = self.title.models[model];
            for (n, layout) in [(n, layout), (n + ROLLING, at(&ONCE_MORE))] {
                let table = self.table(place, n as u64);
                crate::submission::tablefill::filled(table, layout);
                call(list, 36, [0, table]);
                call(list, 44, [1, corners]);
                call(list, 12, [many, 1, 0, 0]);
            }
        }
    }
}

#[test]
fn wheels_roll_half_a_step_on() {
    if let Some((role, folder)) = role() {
        let wheels = Wheels::new(&role);
        shows(&wheels.title, &role, &folder, (FIRST..=LAST_ONE, each_shown(&role)), |list, sent, image, taken| {
            wheels.recorded(list, sent % PLACES, image, taken);
        });
        return;
    }
    let test = "whole::wheels::wheels_roll_half_a_step_on";
    let (told, seen) = told_and_kept(test, [BY_THE_TITLE, WHEELS_TOO, TO_THE_NEXT], |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let told_of = "2 of them wheels or things drawn together with others, 2 drawn once more alone, as the marks on them are";
    assert!(told[1].contains(told_of), "the journal does not tell of them");
    assert!(told[2].contains(TOLD_AT_ONCE), "the camera of the next image is not gone to");
    follow(FIRST..=LAST_ONE, &seen, "the wheels");
}
