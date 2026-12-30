// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::lit::{TABLE_OF_ALL, VIEWS_OF_ONE, counting_by};
use super::*;
use crate::diag::card_time::name_guest_phase;
use crate::submission::draw::depth_again::for_test::{makes, map_of};

const MADE_AGAIN: &str = "show each image, its map of the farthest depths made again";
const IN_BOTH: &str = "show each image and the one in the middle, the map of the farthest depths made again";
const LEFT: &str = "show each image and the one in the middle, the map of the farthest depths left as the title makes it";

const AGAIN: &str = "COROQ_DEPTH_MAP_AGAIN";
const TREES: &str = "phase 76: g-buffer, trees";
const SHOWN: u64 = 6;
const MAP: [u32; 2] = [256, 128];
const MAPS: u16 = 8;
const TAPS: [u32; 2] = [2, 3];
const R32: u32 = 41;
const COUNTED_AT: u64 = OWN + 0x300;
const OWN_DEPTHS: &str = "of its own depths";

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if [IN_BOTH, LEFT].contains(&role) {
        child.env(SWITCH, "1");
    }
    if [MADE_AGAIN, IN_BOTH].contains(&role) {
        child.env(AGAIN, "1");
    }
}

struct Farthest {
    title: Title,
    views: This,
    map: This,
    maker: This,
}

impl Farthest {
    fn new(role: &str) -> Farthest {
        let farthest = Farthest {
            title: Title::new(role),
            views: descriptor_heap(0, VIEWS_OF_ONE as u32, true),
            map: committed(&shaped([MAP[0], MAP[1], 1], MAPS, R32, STORES)),
            maker: compute_pipeline(&counting_by(1)),
        };
        let counted = [1 << 32, COUNTED_AT / 4, 1 | 4 << 32, 0, 0];
        call(device(), 19, [farthest.title.images.buffer as u64, 0, at(&counted), farthest.table(0)]);
        let read = farthest.table(1) + VIEW;
        call(device(), 18, [farthest.title.depth as u64, at(&[R32, 4, 0x1688, 0, 0, 1, 0, 0, 0, 0]), read]);
        stored_view(farthest.map, read + VIEW);
        crate::pipeline::wait_until_all_made();
        makes(crate::pipeline::program_hashes(farthest.maker).next().expect("a program"), TAPS);
        farthest
    }

    fn table(&self, slot: u64) -> u64 {
        slots(self.views) + slot * TABLE_OF_ALL * VIEW
    }

    fn recorded(&self, list: This, sent: u64, image: u64, taken: Taken) {
        if sent == 1 {
            turned(list, self.map, COMMON, READ | COPIED_FROM);
        } else {
            self.said(sent - 1);
        }
        call(list, 32, [2, at(&[self.views, self.title.images.samplers])]);
        call(list, 25, [self.maker as u64]);
        crate::submission::tablefill::filled(self.table(0), at(&ONE_STORED));
        (0..2).for_each(|slot| _ = call(list, 35, [slot, self.table(slot)]));
        let sides = [MAP[0], MAP[1], WIDE, HIGH].map(|side| 1.0 / side as f32);
        call(list, 39, [2, sides.len() as u64, at(&sides), 0]);
        call(list, 14, [1, 1, 1]);
        let before = name_guest_phase(Some(TREES));
        self.title.recorded(list, sent % PLACES, image, taken);
        name_guest_phase(before);
    }

    fn said(&self, sent: u64) {
        waited(self.title.images.fence, sent);
        let [depth, map] = [self.title.depth, self.map].map(texels);
        let words = |bytes: &[u8]| bytes.as_chunks().0.iter().map(|&word| f32::from_le_bytes(word)).collect::<Vec<_>>();
        let own = map_of(&words(&depth), [[WIDE, HIGH], MAP, TAPS], MAPS.into());
        let whose = if own == words(&map) { OWN_DEPTHS } else { "of other depths" };
        let [depth, map] = [depth, map].map(|bytes| summed(bytes.into_iter()));
        println!("image {sent} ends with sums {depth:016x} and a map {map:016x} {whose}");
    }
}

#[test]
fn the_map_of_an_image_in_the_middle_is_made_again_from_its_own_depths() {
    if let Some((role, folder)) = role() {
        let farthest = Farthest::new(&role);
        shows(&farthest.title, &role, &folder, (1..=SHOWN, each_shown(&role)), |list, sent, image, taken| {
            farthest.recorded(list, sent, image, taken);
        });
        farthest.said(SHOWN);
        return;
    }
    let test = "whole::farthest::the_map_of_an_image_in_the_middle_is_made_again_from_its_own_depths";
    let told = told_by(test, [MADE_AGAIN, IN_BOTH, LEFT]);
    told.iter().for_each(|told| without_a_fault(told));
    let [once, both, left] = told.each_ref().map(|told| ends(told));
    assert_eq!([&once, &both, &left].map(Vec::len), [SHOWN as usize; 3]);
    let own = |ends: &[&str]| ends.iter().filter(|end| end.ends_with(OWN_DEPTHS)).count();
    assert_eq!([own(&once), own(&both), own(&left)], [once.len(), both.len(), 0], "{once:#?} {both:#?} {left:#?}");
    let sums = |end: &str| end.split_once(" and a map ").map(|(depth, map)| [depth.to_owned(), map.to_owned()]).expect("two sums");
    for (once, both) in once.iter().zip(&both) {
        let ([depth, map], [middle_depth, middle_map]) = (sums(once), sums(both));
        assert!(depth != middle_depth && map != middle_map, "the image in the middle leaves the title's: {once} and {both}");
    }
    let of_the_title = |ends: &[&str]| ends.iter().map(|end| sums(end)[0].clone()).collect::<Vec<_>>();
    assert_eq!(of_the_title(&both), of_the_title(&left), "the map moves what is drawn before it");
}
