// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::Block;
use super::*;
use crate::device::primitive::encode_half;

const HELD: u64 = 0x1000;
const GROWN: u64 = 0x8000;
const ROOM: u32 = 0x4000;
const NOWHERE: u32 = u32::MAX;

#[derive(Clone, Copy)]
struct Group {
    plain: u32,
    finer: u32,
    strands: [u32; 2],
    of_a_strand: [u32; 2],
    reach: [f32; 3],
}

const ONE: Group = Group { plain: 0, finer: NOWHERE, strands: [1, 0], of_a_strand: [1, 2], reach: [1.0; 3] };

impl Group {
    fn told(self) -> Vec<u8> {
        let [first, others] = self.strands;
        let [plain, finer] = self.of_a_strand;
        let bytes = |strands: u32, of_a_strand: u32| strands.wrapping_mul(of_a_strand).wrapping_mul(POINT);
        let mut group = vec![0x5a; GROUP];
        let mut put = |at: usize, word: u32| group[at..at + 4].copy_from_slice(&word.to_le_bytes());
        put(OF_A_STRAND, finer << 24 | plain << 16 | 0x1234);
        REACH.into_iter().zip(self.reach).for_each(|(at, reach)| put(at, u32::from(encode_half(reach)) << 16 | 0xbc00));
        put(PLAIN, self.plain);
        put(PLAIN_OTHERS, self.plain.wrapping_add(bytes(first, plain)));
        put(FINER, self.finer);
        put(FINER_BYTES, if self.finer == NOWHERE { 0 } else { bytes(first.wrapping_add(others), finer) });
        STRANDS.into_iter().zip(self.strands).for_each(|(at, strands)| put(at, strands));
        group
    }
}

pub(in super::super) fn worn_as(record: u32) -> Vec<u8> {
    let mut group = ONE.told();
    group[WORN_AS..WORN_AS + 4].copy_from_slice(&record.to_le_bytes());
    group
}

fn found(groups: &[Vec<u8>], ahead: f32) -> Vec<Points> {
    read(groups, |image, seen| {
        let told = super::grown(image, seen, ahead, None);
        assert_eq!((told.ahead, told.limbs.is_empty()), (ahead, true));
        told.points
    })
}

fn read(groups: &[Vec<u8>], found: impl FnOnce(&Image<'_>, &Seen) -> Vec<Points>) -> Vec<Points> {
    let held = groups.concat();
    let read_all = |asked: &[(u64, usize)], to: &mut [u8]| {
        assert_eq!(asked, [(HELD, held.len())]);
        to.copy_from_slice(&held);
        true
    };
    let image = Image { tables: &[], blocks: &[], read_tables: &|_, _| unreachable!("no table is read"), read_all: &read_all, lends: None };
    let grown = [Block { at: HELD, len: held.len() as u32 }, Block { at: GROWN, len: ROOM }];
    found(&image, &Seen { grown: vec![(grown, None)], ..Seen::default() })
}

#[test]
fn the_points_the_image_after_draws_are_the_same_ones_where_they_stand() {
    let groups = [
        Group { plain: 0, finer: 0x0e00, strands: [12, 2], of_a_strand: [16, 17], reach: [0.5, 1.0, 2.0] },
        Group { plain: 0x2800, finer: NOWHERE, strands: [0, 3], of_a_strand: [5, 6], reach: [0.25; 3] },
    ];
    let groups = groups.map(Group::told);
    let stand: Vec<_> = found(&groups, 0.5).into_iter().map(|of| Points { on: [0.0; 3], ..of }).collect();
    assert_eq!(read(&groups, super::super::grown), stand);
    assert_eq!(stand.len(), 3);
}

#[test]
fn each_group_says_where_its_points_are_and_how_far_a_step_is() {
    let both = Group { plain: 0, finer: 0x0e00, strands: [12, 2], of_a_strand: [16, 17], reach: [0.5, 1.0, 2.0] };
    let plain = Group { plain: 0x2800, finer: NOWHERE, strands: [0, 3], of_a_strand: [5, 6], reach: [0.25; 3] };
    let all = found(&[both, plain].map(Group::told), 0.5);
    let cells = |reach: f32| 0.5 * 65535.0 / reach;
    let (on, cell) = ([cells(0.5), cells(1.0), cells(2.0)], [0.5, 1.0, 2.0].map(|reach: f32| reach / CELLS));
    let (low, worn) = ([-1.0; 3], false);
    let wanted = [
        Points { at: GROWN, many: 14 * 16, on, low, cell, worn },
        Points { at: GROWN + 0x0e00, many: 14 * 17, on, low, cell, worn },
        Points { at: GROWN + 0x2800, many: 15, on: [cells(0.25); 3], low, cell: [0.25 / CELLS; 3], worn },
    ];
    assert_eq!(all, wanted);
    assert_eq!((all[2].bytes(), all[2].place()), (240, GROWN + 0x2800..GROWN + 0x28f0));
}

#[test]
fn hair_told_twice_goes_with_its_wearer() {
    let of = |worn: bool| Points { at: GROWN, many: 4, on: [1.0; 3], low: [0.0; 3], cell: [1.0; 3], worn };
    for all in [[of(false), of(true)], [of(true), of(false)]] {
        assert_eq!(apart(all.to_vec()), [of(true)]);
    }
}

#[test]
fn a_group_that_makes_no_sense_stays() {
    for (group, why) in [
        (Group { strands: [0, 0], ..ONE }, "no strand"),
        (Group { of_a_strand: [0, 0], ..ONE }, "no point"),
        (Group { strands: [1000, 24], of_a_strand: [2, 2], ..ONE }, "past the end"),
        (Group { plain: ROOM, ..ONE }, "at the end"),
        (Group { plain: 8, ..ONE }, "between two points"),
        (Group { strands: [u32::MAX, 0], of_a_strand: [255, 255], ..ONE }, "too many"),
        (Group { strands: [u32::MAX, 1], ..ONE }, "more than there can be"),
        (Group { reach: [1.0, 0.0, 1.0], ..ONE }, "flat"),
    ] {
        assert_eq!(found(&[group.told()], 0.5), [], "{why}");
    }
    assert_eq!(found(&[ONE.told()], 0.5).len(), 1, "the one the others are made from");
    assert_eq!(found(&[ONE.told()], 0.0), [], "nothing goes on");
}

#[test]
fn a_group_whose_numbers_do_not_agree_stays() {
    let both = Group { finer: 0x40, strands: [2, 1], of_a_strand: [1, 2], ..ONE };
    let places = |group: Vec<u8>| -> Vec<u64> { found(&[group], 0.5).iter().map(|points| points.at - GROWN).collect() };
    let changed = |at: usize| {
        let mut group = both.told();
        group[at] ^= 0x10;
        group
    };
    assert_eq!(places(both.told()), [0, 0x40]);
    assert_eq!(places(changed(PLAIN_OTHERS)), [0x40], "its other strands start elsewhere");
    assert_eq!(places(changed(FINER_BYTES)), [0], "its finer strands take another room");
}

#[test]
fn points_are_moved_once() {
    let [first, over, after] = [0, 0x20, 0x40].map(|plain| Group { plain, of_a_strand: [4, 5], ..ONE }.told());
    let places: Vec<u64> = found(&[first, over, after], 0.5).iter().map(|points| points.at - GROWN).collect();
    assert_eq!(places, [0, 0x40]);
}
