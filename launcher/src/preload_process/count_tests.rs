// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Progress, needed};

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
