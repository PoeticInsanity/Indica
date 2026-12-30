// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Checked, Progress, Said, ended, needed, says_needed};

const COUNT: &[u8] = include_bytes!("../launcher/testdata/case-prep-count.txt");
const RUN: &str = include_str!("../launcher/testdata/case-prep-run.txt");

#[test]
fn the_window_counts_the_shaders_the_engine_makes() {
    let total = needed(COUNT).unwrap();
    let said: Vec<Progress> = RUN.lines().filter_map(Progress::parse).collect();
    assert_eq!(total, 10);
    assert!(said.iter().all(|progress| progress.total == total));
    assert_eq!(said.last().unwrap().done, total);
}

#[test]
fn only_an_engine_that_knows_the_useful_ones_makes_them_first() {
    assert!(says_needed(b"precompile-check 1200\r\nprecompile scope needed 1200 3145\r\nprecompile-waiting 54\r\n"));
    assert!(!says_needed(COUNT));
    assert!(!says_needed(b"precompile-check 102394\n"));
}

#[test]
fn a_player_who_passes_over_the_rest_is_told_to_the_engine() {
    let at = |done| Progress { done, total: 10, failed: 0, held: false };
    assert_eq!(ended(at(4), true), Checked::Passed);
    assert_eq!(ended(at(10), true), Checked::Made);
    assert_eq!(ended(at(4), false), Checked::Made);
}

#[test]
fn the_window_keeps_what_the_engine_says_of_the_memory_until_it_takes_it_back() {
    let mut value = Progress { done: 0, total: 10, failed: 0, held: false };
    let mut seen = Vec::new();
    for line in ["precompile-held 1\r", "precompile 4 10 0", "precompile-held 2", "precompile-held 0", "precompile 10 10 0"] {
        if let Some(said) = Said::parse(line) {
            said.apply(&mut value);
            seen.push((value.done, value.held));
        }
    }
    assert_eq!(seen, [(0, true), (4, true), (4, false), (10, false)]);
}
