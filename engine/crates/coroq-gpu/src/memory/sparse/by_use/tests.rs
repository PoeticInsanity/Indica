// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::System::Memory::{MEM_RESERVE, PAGE_NOACCESS, VirtualAlloc};

use super::*;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const KB: u64 = 1 << 10;
const MB: u64 = 1 << 20;

pub(crate) fn a_range(len: usize) -> u64 {
    let base = unsafe { VirtualAlloc(std::ptr::null(), len, MEM_RESERVE, PAGE_NOACCESS) } as u64;
    assert_ne!(base, 0, "a range of addresses");
    card_pieces::open(base as usize, len);
    base
}

pub(crate) fn counted_so_far() -> (u64, [u64; 2], u64) {
    let sums = count().sums;
    (sums.pictures, sums.named, sums.left_named)
}

pub(crate) fn changed_places() -> [u64; 2] {
    let sums = count().sums;
    [sums.came, sums.left]
}

fn block(n: u32, usual: u64, in_pc: bool) -> Block {
    let used = Used { usual: usual * KB, in_a_row: IN_A_ROW, in_pc, stays: false };
    Block { key: (1, n), at: u64::from(n) * 2 * MB, bytes: 2 * MB, in_pc, used }
}

fn numbers(blocks: &[Block], side: &[usize]) -> Vec<u32> {
    side.iter().map(|&n| blocks[n].key.1).collect()
}

#[test]
fn the_switch_counts_sorts_or_does_nothing() {
    let asked = [None, Some(""), Some("0"), Some(" 1 "), Some("count"), Some("rays")].map(Asked::of);
    let nothing = Asked::Nothing;
    assert_eq!(asked, [nothing, nothing, nothing, Asked::Sort, Asked::Count, Asked::SortKeepingRays]);
}

#[test]
fn what_is_named_counts_within_seconds_and_fades_slowly() {
    let mut used = Used { in_pc: true, ..Used::default() };
    let comes = (1..).find(|_| {
        used.sees(300 * KB);
        used.may_come()
    });
    assert_eq!(comes, Some(IN_A_ROW), "named in as many counted pictures in a row");
    used.sees(0);
    assert!(!used.may_come(), "one picture without it, and it waits again");
    let mut usual = 300 * KB;
    let fades = (1..).find(|_| {
        let mut used = Used { usual, ..Used::default() };
        used.sees(0);
        usual = used.usual;
        usual < 30 * KB
    });
    assert!((30..45).contains(&fades.expect("it fades")), "{fades:?}");
    let mut last = Used { usual: 1, ..Used::default() };
    last.sees(0);
    assert_eq!(last.usual, 0, "nothing is left in the end");
}

#[test]
fn the_most_named_come_for_the_least_named_where_it_pays() {
    let blocks = [
        block(0, 900, true),
        block(1, 0, false),
        block(2, 400, false),
        block(3, 0, true),
        block(4, 5, false),
        block(5, 60, true),
    ];
    let Exchange { come, leave, waits } = exchange(&blocks);
    assert_eq!((numbers(&blocks, &come), numbers(&blocks, &leave), waits), (vec![0], vec![1], 1));
    let even = [block(0, 500, true), block(1, 300, false), block(2, 260, false)];
    let Exchange { come, leave, waits } = exchange(&even);
    assert_eq!((numbers(&even, &come), leave, waits), (vec![0], vec![], 0), "it comes only where there is room");
    let mut of_rays = blocks;
    of_rays[1].used.stays = true;
    let Exchange { come, leave, waits } = exchange(&of_rays);
    assert_eq!((numbers(&blocks, &come), numbers(&blocks, &leave), waits), (vec![0], vec![4], 1), "what stays does not leave");
    let mut passing = [block(0, 900, true), block(1, 0, false)];
    passing[0].used.in_a_row = IN_A_ROW - 1;
    assert!(exchange(&passing).come.is_empty(), "named for too short a time");
}

#[test]
fn eight_megabytes_at_most_change_places_at_once_and_the_others_wait() {
    let mut blocks: Vec<_> = (0..40).map(|n| block(n, if n < 20 { 5_000 - u64::from(n) } else { u64::from(n) }, n < 20)).collect();
    let Exchange { come, leave, waits } = exchange(&blocks);
    assert_eq!((numbers(&blocks, &come), numbers(&blocks, &leave), waits), (vec![0, 1, 2, 3], vec![20, 21, 22, 23], 20));
    let turns: Vec<_> = (0..6).map(|_| sort_on_paper(&mut blocks)).collect();
    assert_eq!(turns, [[4, 20], [4, 16], [4, 12], [4, 8], [4, 4], [0, 0]]);
    assert!(blocks.iter().all(|b| b.used.in_pc == (b.key.1 >= 20)));
}

#[test]
fn the_card_gains_and_loses_places_and_the_sort_follows() {
    let mut blocks: Vec<_> = (0..10).map(|n| block(n, 100 * u64::from(n + 1), n < 5)).collect();
    assert_eq!(sort_on_paper(&mut blocks), [0, 0], "sorted already");
    (0..2).for_each(|n| blocks[n].in_pc = false);
    assert_eq!(sort_on_paper(&mut blocks), [2, 0]);
    let there = |blocks: &[Block]| blocks.iter().filter(|b| !b.used.in_pc).map(|b| b.key.1).collect::<Vec<_>>();
    assert_eq!(there(&blocks), [3, 4, 5, 6, 7, 8, 9], "two more places, the most named take them");
    (5..9).for_each(|n| blocks[n].in_pc = true);
    sort_on_paper(&mut blocks);
    assert_eq!(there(&blocks), [7, 8, 9], "four places less, the least named leave");
}

#[test]
fn a_city_is_sorted_in_seconds_and_then_stays_as_it_is() {
    const BLOCKS: u32 = 450;
    let heat = |at: u64| {
        let n = at / (2 * MB) * 7919 % u64::from(BLOCKS);
        if n < 225 { 4_000 * KB / (n + 1) + 30 * KB } else { 0 }
    };
    let city = || (0..BLOCKS).map(|n| block(n, 0, n >= 170)).map(|b| Block { used: Used::default(), ..b }).collect::<Vec<_>>();
    let mut count = Count::new();
    let mut steps = Vec::new();
    for _ in 0..4 {
        (count.sums, count.waited) = (Sums::NONE, 0);
        (0..60).for_each(|_| count.counted(city(), heat, After::SortsOnPaper));
        steps.push((count.sums, count.waited));
    }
    let mut coldest: Vec<u64> = city().iter().map(|b| heat(b.at)).collect();
    coldest.sort_unstable();
    let best = coldest[..BLOCKS as usize - 170].iter().sum::<u64>();
    let [landed, sorted] = [steps[3].0.named[1], steps[3].0.left_named].map(|bytes| bytes / 60);
    let said = [landed, sorted, best].map(|bytes| bytes / KB);
    assert!(landed > 4 * sorted && 2 * sorted < 3 * best, "KB a picture where they landed, sorted, at best: {said:?}");
    assert!(steps[0].0.came > 20 && steps[0].1 > 0, "{steps:?}");
    assert_eq!((steps[2].0.came, steps[3].0.came, steps[3].1), (0, 0, 0), "once sorted nothing moves again");
    let keeps = to_keep(&count.blocks);
    assert_eq!(keeps.len(), 170);
    count.counted(city(), heat, After::SortsOnPaper);
    assert_eq!(changed(&keeps, &to_keep(&count.blocks)), 0);
}

#[test]
fn a_line_tells_what_was_counted_since_the_one_before() {
    let sums = |of: u64| Sums { pictures: of, named: [10 * of, 20 * of], left_named: 5 * of, came: 2 * of, left: of };
    assert_eq!(sums(7).since(&sums(3)), sums(4));
    assert_eq!(sums(7).since(&Sums::NONE), sums(7));
}

#[test]
fn nothing_changes_places_while_the_world_loads() {
    let mut count = Count::new();
    let blocks = || vec![block(0, 0, true), block(1, 0, false)];
    (0..50).for_each(|_| count.counted(blocks(), |at| if at == 0 { MB } else { 0 }, After::Stays));
    assert_eq!((count.sums.came, count.sums.left_named), (0, 50 * MB));
    count.counted(blocks(), |at| if at == 0 { MB } else { 0 }, After::SortsOnPaper);
    assert_eq!(count.sums.came, 1);
}

#[test]
fn a_sort_that_moves_counts_each_block_where_it_really_stands() {
    let mut count = Count::new();
    let named = |at| if at == 0 { MB } else { 0 };
    count.counted(vec![block(0, 0, true), block(1, 0, false)], named, After::Follows);
    assert_eq!((count.sums.named, count.sums.left_named, count.sums.came), ([0, MB], MB, 0));
    count.counted(vec![block(0, 0, false), block(1, 0, true)], named, After::Follows);
    assert_eq!((count.sums.named, count.sums.left_named, count.sums.came), ([MB, MB], MB, 0));
    assert!(!count.known[&(1, 0)].in_pc && count.known[&(1, 1)].in_pc);
}

#[test]
fn no_more_leaves_while_the_card_reads_what_left_nor_before_its_places_had_time_to_be_taken() {
    let reads = std::sync::Arc::new(());
    let mut places = Places { made: 4, read_by: std::sync::Arc::downgrade(&reads), until_ms: None };
    assert!([1_000, 1_600, 90_000].iter().all(|&now| !places.more_may_leave(0, now)), "the card may still read it");
    drop(reads);
    assert!(!places.more_may_leave(0, 90_050) && !places.more_may_leave(0, 90_549), "its places are free from now on");
    assert!(!places.more_may_leave(2, 90_550), "one way at a time");
    assert!(places.more_may_leave(0, 90_550), "something else took them");
    places.made = 0;
    assert!(places.more_may_leave(0, 1_000), "all taken");
    places = Places::NONE;
    assert!(places.more_may_leave(0, 0), "none made yet");
}

#[test]
fn what_rays_hold_stays_where_it_is_asked() {
    const NAME: &str = "what_rays_hold_stays_where_it_is_asked";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    unsafe { std::env::set_var("COROQ_GEOMETRY_BY_USE", "rays") };
    assert!(counts() && sorts());
    let mut count = Count::new();
    *rays() = BTreeMap::from([(2 * MB, 4_096)]);
    count.counted(vec![block(0, 0, true), block(1, 0, false), block(2, 0, false)], |_| 0, After::Follows);
    let stays = |count: &Count| count.blocks.iter().map(|b| b.used.stays).collect::<Vec<_>>();
    assert_eq!(stays(&count), [false, true, false]);
    rays().clear();
    count.counted(vec![block(1, 0, false)], |_| 0, After::Follows);
    assert_eq!(stays(&count), [false], "until the structure is gone");
}

#[test]
fn a_new_block_lands_in_the_pc_once_some_stand_there_and_a_gone_one_is_forgotten() {
    let mut count = Count::new();
    count.counted(vec![block(0, 0, true), block(1, 0, false)], |_| 0, After::SortsOnPaper);
    count.counted(vec![block(1, 0, false), block(2, 0, false)], |_| 0, After::Stays);
    let places = |count: &Count| count.known.iter().map(|(key, used)| (key.1, used.in_pc)).collect::<Vec<_>>();
    assert_eq!(places(&count), [(1, false), (2, false)], "everything fits: it lands on the card");
    count.counted(vec![block(1, 0, false), block(3, 0, true), block(4, 0, false)], |_| 0, After::Stays);
    assert_eq!(places(&count), [(1, false), (3, true), (4, true)]);
}

#[test]
fn the_list_to_keep_changes_by_those_that_enter_not_by_the_places_the_card_gains() {
    let keys = |of: &[u32]| of.iter().map(|&n| (1, n)).collect::<BTreeSet<Key>>();
    assert_eq!(changed(&keys(&[1, 2, 3]), &keys(&[1, 2, 3, 4, 5])), 0);
    assert_eq!(changed(&keys(&[1, 2, 3]), &keys(&[1, 7, 8])), 2);
    assert_eq!(changed(&keys(&[1, 2, 3, 4]), &keys(&[1, 9])), 1);
}

#[test]
fn a_view_counts_in_the_blocks_its_bytes_stand_in_and_a_live_structure_holds_its_pieces() {
    const NAME: &str = "a_view_counts_in_the_blocks_its_bytes_stand_in_and_a_live_structure_holds_its_pieces";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    unsafe { std::env::set_var("COROQ_GEOMETRY_BY_USE", "count") };
    let len = 2 * card_pieces::LARGE as usize;
    let base = a_range(len);
    let size = card_pieces::chunk_size();
    let seen = || [0, 1, 2].map(|n| card_pieces::named_since(base + n * size));

    card_pieces::named(base, 512);
    assert_eq!(seen(), [0; 3], "not counted unless asked");
    card_pieces::count_named(true);
    card_pieces::named(base + 256, 512);
    card_pieces::named(base + 1_024, 300);
    card_pieces::named(base + 2 * size - 1_024, 4_096);
    card_pieces::named(base + 2 * size, 0);
    card_pieces::named(base - 1, 4_096);
    card_pieces::named(base + len as u64, 4_096);
    card_pieces::named(base + len as u64 - 256, u64::MAX);
    assert_eq!(seen(), [512 + 512, 1_024, 3_072 + 256], "whole units of 256 bytes, a view without a size counts for one");
    assert_eq!(seen(), [0; 3], "each look starts again");
    card_pieces::count_named(false);
    card_pieces::named(base, 512);
    assert_eq!(seen(), [0; 3]);

    let pieces = [(base + 64, 4_096), (base + size - 1_024, 2_048), (base - 64, 4_096), (base + 2 * size, 0)];
    structure_built(0x1000, pieces.into_iter());
    structure_built(0x2000, pieces[..1].iter().copied());
    structure_built(0x3000, pieces[2..].iter().copied());
    structure_copied(0x2000, 0x4000);
    let held = |standing: &[u64]| held_by_rays(|names| names.into_iter().filter(|at| standing.contains(at)).collect());
    let both = BTreeMap::from([(base, 4_096 + 1_024), (base + size, 1_024)]);
    assert_eq!(held(&[0x1000, 0x2000, 0x4000]), both, "a piece two structures share counts once");
    assert_eq!(held(&[0x4000]), both, "one that is not there may still be on its way");
    assert_eq!(held(&[0x4000]), BTreeMap::from([(base, 4_096)]), "at the second look it is gone");
    structure_copied(0x3000, 0x4000);
    assert_eq!(held(&[0x4000]), BTreeMap::new(), "another took its place");
}
