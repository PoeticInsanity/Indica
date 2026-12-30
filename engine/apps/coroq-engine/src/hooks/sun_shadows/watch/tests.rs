// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::title_image;
use super::super::a_title;
use super::*;

const SUN_S: [f32; 2] = [0.53, 10.0];
const DAY_MADE: Made = Made { filtered: 3, points: [0.0029, 0.016, 0.0768, 0.4073], day: 0.5, softness: 0.0, sun: SUN_S };
const NIGHT_MADE: Made = Made { points: [0.0058, 0.032, 0.1024, 0.4074], day: 0.9375, ..DAY_MADE };
const TITLES: Reach = Reach { split: None, edges: None };
const HIGH: Picked = Picked { tier: 4, map: Map::Whole, reach: TITLES };
const LOW: Picked = Picked { tier: 2, map: Map::Half, reach: TITLES };

fn frames(watch: &mut Watch, count: u32, picked: Picked, made: Made, zone: Option<usize>) -> Vec<String> {
    (0..count).flat_map(|_| watch.frame(picked, made, zone)).collect()
}

#[test]
fn a_change_is_told_once_the_shadows_are_made_that_way() {
    let mut watch = Watch::new();
    assert!(frames(&mut watch, SETTLES, HIGH, NIGHT_MADE, None).is_empty());
    let day = [concat!(
        "quality high, map whole, 3 of 4 cascades fully filtered, ",
        "points of 2.9, 16.0, 76.8 and 407.3 mm, softness 0.00 for a sun 0.53 degrees wide, 12:00 in the game"
    )];
    assert_eq!(watch.frame(HIGH, DAY_MADE, None), day);
    assert!(frames(&mut watch, 100, HIGH, DAY_MADE, None).is_empty());
    assert!(frames(&mut watch, SETTLES, LOW, DAY_MADE, None).is_empty());
    let night = [concat!(
        "quality low, map half-size, 3 of 4 cascades fully filtered, ",
        "points of 5.8, 32.0, 102.4 and 407.4 mm, softness 0.00 for a sun 0.53 degrees wide, 22:30 in the game"
    )];
    assert_eq!(watch.frame(LOW, NIGHT_MADE, None), night);
    assert!(frames(&mut watch, 100, LOW, NIGHT_MADE, None).is_empty());
}

#[test]
fn each_of_the_three_is_a_change_and_the_size_of_a_point_alone_is_not() {
    let mut watch = Watch::new();
    frames(&mut watch, 10, HIGH, DAY_MADE, None);
    let mut lines = |picked, made| frames(&mut watch, 10, picked, made, None).len();
    assert_eq!(lines(Picked { map: Map::Half, ..HIGH }, DAY_MADE), 1);
    assert_eq!(lines(Picked { tier: 3, map: Map::Half, ..HIGH }, DAY_MADE), 1);
    assert_eq!(lines(LOW, DAY_MADE), 1);
    assert_eq!(lines(LOW, Made { filtered: 2, ..DAY_MADE }), 1);
    assert_eq!(lines(LOW, Made { filtered: 2, points: [9.0; 4], ..DAY_MADE }), 0, "it moves with the camera");
}

#[test]
fn shadows_that_keep_changing_do_not_fill_the_log() {
    let mut watch = Watch::new();
    let of = |k: u32| if k.is_multiple_of(2) { HIGH } else { LOW };
    let said: Vec<String> = (0..1000).flat_map(|k| watch.frame(of(k), DAY_MADE, Some(3))).collect();
    assert_eq!(said.len(), LINES as usize + 1);
    assert!(said[1].ends_with(", 4 changes since the last line"), "{}", said[1]);
    assert_eq!(said.last().map(String::as_str), Some("the next changes are not told"));
    let total = watch.frame(HIGH, DAY_MADE, None);
    assert!(matches!(&total[..], [total] if total.contains("images 999, changes 998,")), "{total:?}");
}

#[test]
fn a_softness_the_weather_changes_is_told_as_it_goes_and_over_the_flight() {
    let mut watch = Watch::new();
    let at = |softness: f32| Made { softness, ..DAY_MADE };
    frames(&mut watch, 10, HIGH, at(0.0), Some(3));
    let slowly: Vec<String> = (0..=100).flat_map(|k| watch.frame(HIGH, at(0.001 * k as f32), Some(3))).collect();
    assert_eq!(slowly.len(), 1, "{slowly:?}");
    assert!(slowly[0].contains(" mm, softness 0.05 for a sun 1.03 degrees wide, "), "{slowly:?}");
    assert_eq!(frames(&mut watch, 10, HIGH, at(0.12), Some(3)).len(), 1);
    assert!(frames(&mut watch, 100, HIGH, at(0.08), Some(3)).is_empty(), "too little to be told");
    let total = watch.frame(HIGH, DAY_MADE, None);
    assert!(matches!(&total[..], [total] if total.ends_with(", softness 0.00 to 0.12")), "{total:?}");
}

#[test]
fn a_flight_ends_with_its_total_and_the_next_one_starts_from_nothing() {
    let mut watch = Watch::new();
    frames(&mut watch, 10, HIGH, DAY_MADE, None);
    assert!(frames(&mut watch, 149, HIGH, DAY_MADE, Some(3)).is_empty());
    assert_eq!(frames(&mut watch, 51, LOW, DAY_MADE, Some(3)).len(), 1);
    assert_eq!(
        watch.frame(LOW, NIGHT_MADE, Some(6)),
        [concat!(
            "flight of zone 3: images 200, changes 1, quality low 25% high 75%, map whole 75% half-size 25%, ",
            "points of 2.9 and 16.0 mm on average in the first two cascades, softness 0.00 to 0.00"
        )]
    );
    assert_eq!(
        watch.frame(LOW, NIGHT_MADE, None),
        [concat!(
            "flight of zone 6: images 1, changes 0, quality low 100%, map half-size 100%, ",
            "points of 5.8 and 32.0 mm on average in the first two cascades, softness 0.00 to 0.00"
        )]
    );
    assert!(frames(&mut watch, 100, LOW, NIGHT_MADE, None).is_empty(), "no flight, no total");
}

#[test]
fn a_map_kept_whole_is_told_apart() {
    let mut watch = Watch::new();
    frames(&mut watch, 10, HIGH, DAY_MADE, Some(3));
    let said = frames(&mut watch, 10, Picked { map: Map::KeptWhole, ..LOW }, DAY_MADE, Some(3));
    assert!(matches!(&said[..], [line] if line.starts_with("quality low, map kept whole, ")), "{said:?}");
    let total = frames(&mut watch, 1, LOW, DAY_MADE, None);
    assert!(total[0].contains(" quality low 47% high 53%, map whole 53% kept whole 47%, "), "{total:?}");
}

#[test]
fn each_turn_of_a_wider_reach_is_told_with_the_points_it_gives() {
    let mut watch = Watch::new();
    frames(&mut watch, 10, HIGH, DAY_MADE, None);
    let wider = Picked { reach: Reach { split: Some(0.83), edges: Some(1.5) }, ..HIGH };
    let said = frames(&mut watch, 10, wider, Made { points: [0.0044, 0.027, 0.0866, 0.4073], ..DAY_MADE }, None);
    let line = concat!(
        "quality high, map whole, cascades cut at 0.83, the first one 1.5 times wider around a character, ",
        "3 of 4 cascades fully filtered, points of 4.4, 27.0, 86.6 and 407.3 mm, softness 0.00 for a sun 0.53 degrees wide, 12:00 in the game"
    );
    assert_eq!(said, [line]);
    assert_eq!(frames(&mut watch, 10, HIGH, DAY_MADE, None).len(), 1, "and so is the way back");
}

#[test]
fn the_points_are_those_of_the_frame_the_title_makes() {
    let (base, _) = a_title();
    for (which, points) in [(0i32, [0.004, 0.016, 0.06, 0.3]), (1, [0.003, 0.012, 0.05, 0.2])] {
        title_image::write(base + WHICH_FRAME, &which.to_le_bytes());
        assert_eq!(unsafe { Made::of(base) }, Made { filtered: 3, points, day: 0.75, softness: 0.25, sun: SUN_S });
    }
    title_image::write(base + SOFTNESS, &(-1.0f32).to_le_bytes());
    assert_eq!(unsafe { Made::of(base) }.sun_s_width(), 0.53, "the title takes none under zero");
}

#[test]
fn a_tier_the_title_does_not_have_reads_as_the_nearest() {
    let (_, object) = a_title();
    for (tier, read) in [(-1, 0), (0, 0), (4, 4), (5, 4)] {
        title_image::write(object + TIER, &i32::to_le_bytes(tier));
        assert_eq!(unsafe { Picked::of(object, Map::Whole, TITLES) }.tier, read);
    }
}

#[test]
fn the_title_writes_what_is_told_where_it_is_read() {
    for (rva, bytes) in KNOWN {
        title_image::assert_holds(rva, bytes);
    }
    title_image::assert_aims(&[
        (FILTERED, FILTERED_SET.0 + 2, 0),
        (WHICH_FRAME, ONE_OF_TWO.0 + 3, 0),
        (FRAMES, ONE_OF_TWO.0 + 10, 0),
        (DAY, DAY_READ.0 + 4, 0),
        (SOFTNESS, SOFTNESS_READ.0 + 4, 0),
        (SUN, SUN_READ.0 + 4, 0),
        (SUN + 4, SUN_READ.0 + 12, 0),
    ]);
    assert_eq!(ONE_OF_TWO.1[28..], (FRAME as u32).to_le_bytes());
    assert_eq!(POINT_SET.1[6..], (POINTS as u32).to_le_bytes());
}
