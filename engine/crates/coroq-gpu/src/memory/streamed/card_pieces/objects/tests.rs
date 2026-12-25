// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::apart::tests::chance;
use super::*;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

#[test]
fn an_object_with_a_piece_is_known_at_every_step_and_none_stays_behind() {
    const NAME: &str = "an_object_with_a_piece_is_known_at_every_step_and_none_stays_behind";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, false);
    }
    let mut chance = chance();
    let (mut objects, mut held) = (Objects::default(), HashMap::new());
    let mut order: Vec<usize> = Vec::new();
    let (mut without, mut taken_for_one) = (0, 0);
    for piece in 1..300_000_u64 {
        let object = 0x1_4000_0000 + chance(1 << 22) as usize * 0x40;
        if order.len() < 60_000 || chance(2) == 0 {
            objects.has(object, piece);
            if held.insert(object, piece).is_none() {
                order.push(object);
            }
        } else {
            let object = order.swap_remove(chance(order.len() as u64) as usize);
            let piece = held.remove(&object).expect("it has one");
            objects.loses(object, piece + 1);
            assert_eq!(objects.piece_of(object), Some(piece), "another piece than its own changes nothing");
            objects.loses(object, piece);
            objects.loses(object, piece);
            assert_eq!(objects.piece_of(object), None);
        }
        let near = order[chance(order.len() as u64) as usize];
        for object in [object, near, 0x1_4000_0000 + chance(1 << 22) as usize * 0x40] {
            let piece = held.get(&object).copied();
            assert_eq!(objects.piece_of(object), piece);
            assert!(may_have_one(object) || piece.is_none(), "{object:#x} has a piece");
            without += u64::from(piece.is_none());
            taken_for_one += u64::from(piece.is_none() && may_have_one(object));
        }
    }
    assert!(held.len() > 50_000 && without > 100_000, "{} objects, {without} without", held.len());
    assert!(taken_for_one * 10 < without, "{taken_for_one} of the {without} without a piece still take the lock");
    for (object, piece) in held {
        objects.loses(object, piece);
    }
    assert!(WITH_ONE.iter().all(|n| n.load(Relaxed) == 0), "nothing stays behind");
}

#[test]
fn a_count_that_is_full_stays_so() {
    const NAME: &str = "a_count_that_is_full_stays_so";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, false);
    }
    const OBJECT: usize = 0x1000;
    count(OBJECT).store(u8::MAX - 1, Relaxed);
    let mut objects = Objects::default();
    objects.has(OBJECT, 1);
    assert_eq!(count(OBJECT).load(Relaxed), u8::MAX);
    objects.loses(OBJECT, 1);
    assert!(may_have_one(OBJECT), "too many to be sure: the lock is asked");
}
