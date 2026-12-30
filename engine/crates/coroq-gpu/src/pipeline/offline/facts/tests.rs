// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::blobs;
use super::{Choice, LAST_DEVICE, ranges};

#[test]
fn the_cards_that_take_the_same_files_make_one_range() {
    assert_eq!(ranges(|_| 0), [0..=LAST_DEVICE]);
    let families = |device: u32| (0x2600..=0x2FFF).contains(&device);
    assert_eq!(ranges(families), [0..=0x25FF, 0x2600..=0x2FFF, 0x3000..=LAST_DEVICE]);
    let odd = |device: u32| match device {
        0x7481..=0x7490 => 1,
        0x7491.. => 2,
        _ => 0,
    };
    assert_eq!(ranges(odd), [0..=0x7480, 0x7481..=0x7490, 0x7491..=LAST_DEVICE]);
    assert_eq!(ranges(|device| device >= LAST_DEVICE), [0..=LAST_DEVICE - 1, LAST_DEVICE..=LAST_DEVICE]);
    assert_eq!(ranges(|device| device > 0), [0..=0, 1..=LAST_DEVICE]);
    let one_card = |device: u32| device == 0x2684;
    assert_eq!(ranges(one_card), [0..=0x2683, 0x2684..=0x2684, 0x2685..=LAST_DEVICE]);
}

#[test]
fn a_name_asked_alone_makes_nothing() {
    let make = |name| drop(blobs::pipeline(name, "compute", |_| panic!("nothing is made")));
    assert_eq!(blobs::name_alone(|| make("its name")).as_deref(), Some("its name"));
    assert_eq!(blobs::name_alone(|| ["first", "without a stage"].map(make).into_iter().collect()).as_deref(), Some("first+without a stage"));
    assert_eq!(blobs::name_alone(|| {}), None, "refused before it had one");
}

#[test]
fn one_pipeline_in_so_many_is_the_same_one_each_time() {
    let keys: Vec<String> = (0..4096).map(|n| format!("{n:032x}")).collect();
    let of = |one_in: u64| {
        let choice = Choice { one_in: Some(one_in), ..Choice::default() };
        keys.iter().filter(|key| choice.takes(key)).cloned().collect::<std::collections::HashSet<_>>()
    };
    let some = of(16);
    assert_eq!((of(0).len(), of(1).len()), (keys.len(), keys.len()));
    assert!((192..=320).contains(&some.len()), "{}", some.len());
    assert!(some.is_subset(&of(8)), "a larger share holds the smaller one");
    let named = Choice { keys: some.clone(), ..Choice::default() };
    assert!(keys.iter().all(|key| named.takes(key) == some.contains(key)), "the same ones by their keys");
}
