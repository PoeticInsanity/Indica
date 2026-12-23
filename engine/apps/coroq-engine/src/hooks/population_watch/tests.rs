// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::title_image;
use super::*;

#[test]
fn only_1_turns_the_watch_on() {
    for (value, on) in [(None, false), (Some(""), false), (Some("0"), false), (Some("1"), true), (Some(" 1 "), true)] {
        assert_eq!(requested(value), on, "{value:?}");
    }
}

#[test]
fn the_code_checked_before_reading_is_the_title_s() {
    assert_eq!(title_image::BUILD, IMAGE);
    for (rva, bytes) in
        [(GATES, &GATES_BYTES[..]), (KINDS, &KINDS_BYTES), (PLACES, &PLACES_BYTES), (SHARES, &SHARES_BYTES)]
    {
        title_image::assert_holds(rva, bytes);
    }
}

#[test]
fn each_group_of_queues_gives_its_reads_and_its_batches() {
    let models = Reads { class: 1, capacity: 256, waiting: 40, running: 6, ..Reads::default() };
    let textures = Reads {
        class: 2,
        capacity: 4096,
        batches: 12,
        reads: 480,
        apart: Duration::from_micros(4_250),
        longest_apart: Duration::from_millis(31),
        oldest: Duration::from_micros(900),
        ..Reads::default()
    };
    assert_eq!(
        reads_said(&[models, textures]),
        " reads1x256=40/6/0.0 sent1x256=0/0/0.0/0.0 reads2x4096=0/0/0.9 sent2x4096=12/480/4.2/31.0"
    );
    assert_eq!(reads_said(&[]), "");
}
