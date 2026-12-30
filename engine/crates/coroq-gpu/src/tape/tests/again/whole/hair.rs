// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const HAIR_TOO: &str = "show each image and the one in the middle, with the hair of who walks";
const TO_THE_NEXT: &str = "show each image and the one half way to the camera of the next, with the hair of who walks";

pub(super) const ROWS_BEFORE_ITS_PLACE: u32 = 3;
const FIRST: u64 = CLOSER + 1;
const LAST_ONE: u64 = ASIDE - 1;
const RECORDS: u64 = 0x3000;
const RECORD: usize = 176;
const ENTRIES_OF_A_HEAD: u64 = 5;
const WORN: [(usize, usize); 2] = [(WALKER, 5), (4, 4)];
const OF_ONE_HEAD: [u32; 11] =
    [0, 0, ENTRIES_OF_A_HEAD as u32 | 2 << 24, 3 << 24, 0, 0, 1 << 16 | 184, 4 << 16 | 282, 18, 2 << 16 | 8, 3 << 16 | 86];

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if [HAIR_TOO, TO_THE_NEXT].contains(&role) {
        child.env(SWITCH, "1");
    }
    if role == TO_THE_NEXT {
        child.env(NEXT_CAMERA, "1");
    }
}

fn rows(card: &[f32; 16]) -> [f32; 12] {
    from_fn(|n| card[4 * (n % 4) + n / 4])
}

struct Heads {
    title: Title,
    views: This,
    drawing: This,
}

impl Heads {
    fn new(role: &str) -> Heads {
        let heads = Heads {
            title: Title::new(role),
            views: descriptor_heap(0, (ENTRIES_OF_A_HEAD * WORN.len() as u64 * PLACES) as u32, true),
            drawing: drawing_pipeline(&placed_corners(Placed::AsHair), &coloured(), true),
        };
        for (place, head) in (0..PLACES).flat_map(|place| (0..WORN.len()).map(move |head| (place, head))) {
            let table = heads.table(place, head);
            heads.title.describes(table, place, WORN[head].0 as u64);
            rows_seen(heads.record(place, head), RECORD as u64, table + VIEW);
            seen_card(START as u64 + place * PLACE + CARDS + WORN[head].0 as u64 * CARD, table + 4 * VIEW);
        }
        heads
    }

    fn table(&self, place: u64, head: usize) -> u64 {
        slots(self.views) + ENTRIES_OF_A_HEAD * (WORN.len() as u64 * place + head as u64) * VIEW
    }

    fn record(&self, place: u64, head: usize) -> u64 {
        START as u64 + place * PLACE + RECORDS + 0x100 * head as u64
    }

    fn recorded(&self, list: This, place: u64, image: u64, taken: Taken) {
        self.title.told_of(place, image, taken);
        let eye = taken.eye(image);
        let [now, before] = [image, image - 1].map(|image| things(image, taken.ahead(), &taken.eye(image)));
        call(list, 32, [2, at(&[self.views, self.title.images.samplers])]);
        self.title.begins_to_draw(list, self.drawing);
        for (head, (wearer, model)) in WORN.into_iter().enumerate() {
            let mut record = [7.5f32; RECORD / 4];
            record[12..24].copy_from_slice(&rows(&now[wearer].card(&eye)));
            record[24..36].copy_from_slice(&rows(&before[wearer].card(&eye)));
            write(self.record(place, head), &record);
            written(self.record(place, head), RECORD);
            let table = self.table(place, head);
            crate::submission::tablefill::filled(table, at(&OF_ONE_HEAD));
            call(list, 36, [0, table]);
            let [corners, many] = self.title.models[model];
            call(list, 44, [1, corners]);
            call(list, 12, [many, 1, 0, 0]);
        }
    }
}

#[test]
fn hair_goes_half_a_step_on_with_who_wears_it() {
    if let Some((role, folder)) = role() {
        let heads = Heads::new(&role);
        shows(&heads.title, &role, &folder, (FIRST..=LAST_ONE, each_shown(&role)), |list, sent, image, taken| {
            heads.recorded(list, sent % PLACES, image, taken);
        });
        return;
    }
    let test = "whole::hair::hair_goes_half_a_step_on_with_who_wears_it";
    let (told, seen) = told_and_kept(test, [BY_THE_TITLE, HAIR_TOO, TO_THE_NEXT], |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    assert!(told[2].contains(TOLD_AT_ONCE), "the camera of the next image is not gone to");
    follow(FIRST..=LAST_ONE, &seen, "the hair");
}
