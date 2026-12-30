// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::Again;
use super::*;
use crate::pipeline::generation::{made_line, ready_line};

mod prepared;

const HERE: &str = "0123456789abcdef0123456789abcdef";
const OTHER: &str = "ffffffffffffffffffffffffffffffff";

#[test]
fn the_receipts_of_a_context_are_counted_once_each() {
    let key = |n: u32| format!("{n:032x}");
    let text = format!(
        "{} {HERE} {OTHER} 1-2\n{} {HERE} no-blob\n{} {HERE} {OTHER} 3-4\n{} {OTHER} {OTHER} 1-2\nshort {HERE} {OTHER}\n",
        key(1),
        key(2),
        key(1),
        key(3)
    );
    assert_eq!(noted_in(&text, HERE), 2);
    assert_eq!(noted_in(&text, OTHER), 1);
    assert_eq!(noted_in("", HERE), 0);
}

fn receipts(lines: &[String]) -> Receipts {
    Receipts::parse(&lines.concat())
}

fn stamped(stamp: &str) -> Option<Receipt<'_>> {
    Some(Receipt { stamp, start: None })
}

#[test]
fn a_receipt_is_for_the_very_programs_it_was_made_with() {
    let (one, two) = ([(1, 1)], [(1, 1), (2, 5)]);
    let read = receipts(&[
        made_line("k", "a", stamped("1-2"), &one),
        made_line("k", "b", None, &two),
        made_line("k", "c", stamped("3-4"), &one),
        ready_line((1, 1)),
    ]);
    assert_eq!(read.of("k", &one).map(|made| (made.blob.as_str(), made.stamp.as_deref())), Some(("c", Some("3-4"))));
    assert_eq!(read.of("k", &two).map(|made| (made.blob.as_str(), made.stamp.as_deref())), Some(("b", None)));
    assert_eq!(read.of("k", &[(1, 2)]), None, "another revision");
    assert_eq!(read.of("other", &one), None);
    assert!(read.ready((1, 1)) && !read.ready((1, 2)) && !read.ready((2, 5)));
}

#[test]
fn a_receipt_says_in_which_start_of_the_driver_it_was_made() {
    let made_in = |start| {
        let line = made_line("k", "a", Some(Receipt { stamp: "1-2", start }), &[(1, 1)]);
        receipts(&[line]).of("k", &[(1, 1)]).map(|made| (made.stamp.clone(), made.start))
    };
    for start in [None, Some(0), Some(0x0a5e_cfee_6b79_e13b)] {
        assert_eq!(made_in(start), Some((Some("1-2".to_owned()), start)));
    }
    assert_eq!(receipts(&["made k a 1-2 0000000000000001:1 start\n".to_owned()]).of("k", &[(1, 1)]), None);
}

#[test]
fn a_line_half_written_is_left_out() {
    let whole = [made_line("k", "a", stamped("1-2"), &[(1, 1)]), ready_line((1, 1))].concat();
    let first = whole.find('\n').unwrap() + 1;
    for length in 0..whole.len() {
        let read = Receipts::parse(&whole[..length]);
        assert_eq!(read.of("k", &[(1, 1)]).is_some(), length >= first, "cut at {length}");
        assert!(!read.ready((1, 1)), "cut at {length}");
    }
    assert!(Receipts::parse(&whole).ready((1, 1)));
}

#[test]
fn the_game_takes_the_pipeline_with_the_most_programs_ready() {
    let read = receipts(&[
        made_line("k", "one", None, &[(1, 1)]),
        made_line("k", "both", None, &[(1, 1), (2, 1)]),
        made_line("l", "two", None, &[(2, 1)]),
    ]);
    let taken = |ready: &[(u64, u32)]| {
        let mut taken: Vec<(String, String)> =
            read.in_play(|program| ready.contains(&program)).map(|(key, made)| (key.to_owned(), made.blob.clone())).collect();
        taken.sort();
        taken
    };
    let named = |named: &[(&str, &str)]| -> Vec<(String, String)> {
        named.iter().map(|&(key, blob)| (key.to_owned(), blob.to_owned())).collect()
    };
    assert_eq!(taken(&[]), named(&[]));
    assert_eq!(taken(&[(1, 1)]), named(&[("k", "one")]));
    assert_eq!(taken(&[(1, 1), (2, 1)]), named(&[("k", "both"), ("l", "two")]));
    assert_eq!(taken(&[(2, 1)]), named(&[("l", "two")]), "the first one still runs as before");
}

#[test]
fn a_program_is_ready_once_every_pipeline_prepared_before_is_made_again() {
    let [one, two, both, alone]: [Programs; 4] =
        [vec![(1, 1)], vec![(2, 1)], vec![(1, 1), (2, 1)], vec![(3, 1)]];
    let met = [&one, &two, &both, &alone];
    let ready = |made: [bool; 3], known: &[(u64, u32)]| {
        let [first, second, third] = made;
        let before = [
            Before { programs: &one, made: first },
            Before { programs: &two, made: second },
            Before { programs: &both, made: third },
        ];
        let lines: Vec<String> = known.iter().map(|&program| ready_line(program)).collect();
        newly_ready(met.into_iter(), &before, &receipts(&lines))
    };
    assert_eq!(ready([true, true, true], &[]), [(1, 1), (2, 1), (3, 1)]);
    assert_eq!(ready([true, true, false], &[]), [(3, 1)], "both wait for the pipeline they share");
    assert_eq!(ready([true, false, true], &[]), [(3, 1)], "the second one is not made, the shared one holds the first");
    assert_eq!(ready([true, true, true], &[(2, 1)]), [(1, 1), (3, 1)], "said once only");
}

#[test]
fn the_work_to_do_again_is_said_with_its_longest_pipeline() {
    assert_eq!(Again::of([].into_iter()), Again::default());
    let again = Again::of([20_000, 0, 4_000].into_iter());
    assert_eq!((again.left, again.work_ms, again.longest_ms), (3, 24_100, 20_000), "one with no cost known counts for little");
}
