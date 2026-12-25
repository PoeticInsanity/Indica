// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const MB: u64 = 1 << 20;
const TARGET: u64 = 6_697 * MB;

static TOLD: Mutex<Option<[u64; 2]>> = Mutex::new(None);

pub(super) fn told() -> Option<[u64; 2]> {
    *TOLD.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn full_or_empty(textures: u64) -> Look {
    Look { used: if textures > 0 { TARGET } else { 0 }, target: TARGET, textures, geometry: geometry_in_pc() }
}

pub(crate) fn tell(textures_wait: bool, still: bool) {
    *TOLD.lock().unwrap_or_else(|e| e.into_inner()) = Some([if textures_wait { 300 * MB } else { 0 }, u64::from(still)]);
}

pub(crate) fn turned(gives_way: bool) {
    tell(gives_way, true);
    (0..2 * CALM_LOOKS).for_each(|_| look());
    assert_ne!(now(), gives_way, "nothing turns while the world loads");
    tell(gives_way, false);
    (0..CALM_LOOKS).take_while(|_| now() != gives_way).for_each(|_| look());
    assert_eq!([now(), ended(), keeps_off()], [gives_way, !gives_way, gives_way]);
}

pub(crate) fn gone() -> [u64; 2] {
    [0, 1].map(|i| GONE[i].load(Relaxed))
}

fn look_of(used: u64, textures: u64, geometry: u64) -> Look {
    Look { used: used * MB, target: TARGET, textures: textures * MB, geometry: geometry * MB }
}

fn looks(watch: &mut Watch, look: Look, count: u32) -> u32 {
    (0..count).filter(|_| watch.turns(&look, false)).count() as u32
}

#[test]
fn nothing_moves_before_the_world_has_been_there_for_a_while_nor_soon_after_a_reset() {
    let s = Duration::from_secs;
    assert!(still_for(None, None) && still_for(Some(s(4)), None) && !still_for(Some(s(5)), None));
    assert!(still_for(Some(s(500)), Some(s(19))) && !still_for(Some(s(500)), Some(s(20))));
    assert!(still_for(None, Some(s(500))));
    let (mut watch, full) = (Watch::new(), look_of(6_690, 300, 540));
    assert!((0..200).all(|_| !watch.turns(&full, true)));
    assert_eq!(looks(&mut watch, full, WAIT_LOOKS - 1), 0, "looks taken meanwhile do not count");
    assert!(!watch.turns(&full, true), "nor those taken before");
    assert_eq!(looks(&mut watch, full, WAIT_LOOKS), 1);
}

#[test]
fn two_copies_are_two_pictures_apart_and_neither_is_larger_than_the_most() {
    let next = AtomicU64::new(0);
    let taken: Vec<u64> = [7, 7, 8, 9, 10, 11, 12, 40, 41].into_iter().filter(|&now| picture_taken(&next, now)).collect();
    assert_eq!(taken, [7, 9, 11, 40]);
    let heap = |chunk: u64, count| (0..count).map(|n| Held { id: 1, chunk: n, bytes: chunk * MB, users: 1 }).collect();
    for (chunk, count, leave) in [(2, 4, 4), (4, 8, 2), (2, 1, 1), (8, 4, 1), (4, 1, 1)] {
        assert_eq!(at_once(heap(chunk, count)).len(), leave, "{count} chunks of {chunk} MB");
    }
}

#[test]
fn the_switch_alone_makes_geometry_give_way() {
    let on = |value| six_gb::asked(value) == Some(true);
    assert_eq!([None, Some(""), Some("0"), Some(" 1 ")].map(on), [false, false, false, true]);
}

#[test]
fn a_card_where_everything_fits_keeps_its_geometry() {
    let mut watch = Watch::new();
    assert_eq!(looks(&mut watch, look_of(6_450, 0, 0), 2_000), 0);
    assert_eq!(looks(&mut watch, look_of(6_450, 100, 60), 2_000), 0, "the card has room for those that wait");
    assert_eq!(looks(&mut watch, look_of(6_697, 60, 60), 2_000), 0, "few of them wait");
    for _ in 0..50 {
        assert_eq!(looks(&mut watch, look_of(6_697, 300, 60), WAIT_LOOKS - 1), 0, "a rush that is soon over");
        assert_eq!(looks(&mut watch, look_of(6_500, 0, 60), 1), 0);
    }
    assert_eq!((watch.gives_way, watch.turns), (false, 0));
}

#[test]
fn textures_that_wait_for_two_seconds_go_first_until_everything_fits() {
    let mut watch = Watch::new();
    let full = look_of(6_690, 300, 540);
    assert_eq!(looks(&mut watch, full, WAIT_LOOKS), 1);
    assert!(watch.gives_way && !full.geometry_may_grow());

    let left = (0..).step_by(8).find(|&gone| !look_of(6_690 - gone, 300, 540 + gone).textures_need_room());
    assert_eq!(left, Some(328), "as much leaves as they ask for, and a block of theirs");

    for still_full in [look_of(6_690, 0, 870), look_of(6_100, 0, 870), look_of(5_000, 20, 870)] {
        assert_eq!(looks(&mut watch, still_full, 4_000), 0, "{still_full:?}");
    }
    let light = look_of(5_600, 0, 870);
    assert!(light.geometry_may_grow(), "new geometry goes on the card where there is plenty of room");
    assert_eq!(looks(&mut watch, light, CALM_LOOKS - 1), 0);
    assert_eq!(looks(&mut watch, look_of(5_600, 20, 870), 1), 0, "one waits again: counted from the start");
    assert_eq!(looks(&mut watch, light, CALM_LOOKS), 1);
    assert!(!watch.gives_way);
    assert_eq!(looks(&mut watch, look_of(5_600 + 870, 0, 0), 4_000), 0, "once it is back nothing turns again");
    assert_eq!(watch.turns, 2);
}

#[test]
fn the_heap_with_the_least_in_use_leaves_first_and_none_before_its_first_mapping() {
    let heap = |id: u64, users: &[u32], unmapped: bool| {
        let chunks = users.iter().zip(0..).map(|(&users, chunk)| Held { id, chunk, bytes: 2 * MB, users }).collect();
        Heap { chunks, named: 0, unmapped }
    };
    let first = |heaps: Vec<Heap>| least_used(heaps, 0).iter().map(|c| c.id).collect::<Vec<_>>();
    assert_eq!(first(vec![heap(1, &[4, 4], false), heap(2, &[900], false), heap(3, &[1, 1, 1], false)]), [2]);
    assert_eq!(first(vec![heap(1, &[4, 4], false), heap(2, &[3, 4], false)]), [2; 2], "of two as full, the less used");
    assert_eq!(first(vec![heap(1, &[4, 4], false), heap(2, &[1], true)]), [1; 2]);
    assert_eq!(first(vec![heap(2, &[1], true)]), []);
    let drawn = |id, users, named| Heap { named, ..heap(id, users, false) };
    assert_eq!(first(vec![drawn(1, &[1], 90), drawn(2, &[4, 4, 4], 3)]), [2; 3], "the least drawn before the emptiest");
    let three = || vec![drawn(1, &[1; 4], 9 * MB), drawn(2, &[1; 4], 2 * MB), drawn(3, &[1; 4], 5 * MB)];
    let kept = |worth: u64| least_used(three(), worth * 2 * MB).iter().map(|c| c.id).collect::<Vec<_>>();
    assert_eq!([kept(0), kept(8)], [[2; 4], [2; 4]], "two heaps hold the eight blocks worth a place");
    assert_eq!(kept(9), [], "nine want all three");
    assert!(worth_more_than_textures(768 << 10, 2 * MB) && !worth_more_than_textures((768 << 10) - 1, 2 * MB));
}
