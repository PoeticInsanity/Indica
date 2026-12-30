// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[test]
fn a_series_ends_with_work_that_may_write_its_records_or_its_meshes() {
    for (work, stays) in [
        (0, true),
        (stages::DRAWN, true),
        (stages::DRAWN | stages::INDIRECT, true),
        (stages::DISPATCHED, false),
        (stages::DISPATCHED | stages::INDIRECT, false),
        (stages::COPIED, false),
        (stages::EVERY, false),
    ] {
        let lists = Lists::default();
        lists.after(work);
        assert!(!lists.is_open(), "{work:#x}");
        lists.open.store(true, Relaxed);
        lists.after(work);
        assert_eq!(lists.is_open(), stays, "{work:#x}");
    }
}

#[test]
fn the_image_with_the_most_series_is_told_even_while_the_next_one_is_being_recorded() {
    let series = Counted::new();
    for image in [70, 70, 71, 70, 71, 72, 71, 71, 71, 74] {
        series.one_in(image);
    }
    assert_eq!(series.most.swap(0, Relaxed), 5, "image 71");
    [72, 74, 74].into_iter().for_each(|image| series.one_in(image));
    assert_eq!(series.most.swap(0, Relaxed), 3, "since then, image 74");
}

#[test]
fn the_room_is_whole_unless_a_trial_gives_less() {
    let told = [(None, ROOMS), (Some("900"), 900), (Some(" 0 "), 0), (Some("9999999"), ROOMS), (Some("-1"), ROOMS), (Some("all"), ROOMS)];
    for (value, groups) in told {
        assert_eq!(given(value), groups, "{value:?}");
    }
    assert!((ROOMS + 1) * ROOM_BYTES <= LIST_BYTES, "the numbers of the corners without a list come before the groups");
}
