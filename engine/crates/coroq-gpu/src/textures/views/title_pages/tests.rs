// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use super::*;
use crate::memory::watch::MANY_VIEWS;

const FAR: usize = 0x6000_0000_0000;

#[test]
fn an_address_past_the_most_is_not_listed() {
    let section = usize::MAX - 7;
    let at = |k: usize| FAR + k * ALIAS_BLOCK;
    assert_eq!(aliases_of_block(at(0), 0), Some(Vec::new()), "nothing is shown there");
    for k in 0..4 {
        title_memory_view(at(k), ALIAS_BLOCK, section, 0);
        let others: Vec<usize> = (0..k).map(at).collect();
        assert_eq!(aliases_of_block(at(k), k + 1), Some(others), "{k} others");
        assert_eq!(aliases_of_block(at(k), k), None, "{k} others are not under {k}");
    }
    views_gone(at(0), 3 * ALIAS_BLOCK);
    assert_eq!(aliases_of_block(at(3), 1), Some(Vec::new()), "the others are gone");
    views_gone(at(3), ALIAS_BLOCK);
}

#[test]
#[ignore = "times a hundred layouts of targets, run alone with --ignored --nocapture"]
fn the_time_a_layout_takes_once_the_ones_before_it_stay() {
    const LAYOUTS: usize = 100;
    const TARGETS: usize = 638;
    const PAGES: usize = 85;
    const POOL: usize = 11_136;
    let section = usize::MAX - 9;
    let mut place = 1usize;
    for layout in 1..=LAYOUTS {
        let start = FAR + (1 << 40) + layout * TARGETS * PAGES * ALIAS_BLOCK;
        let targets: Vec<(usize, u64)> = (0..TARGETS)
            .map(|k| {
                place = place.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (start + k * PAGES * ALIAS_BLOCK, ((place >> 33) % (POOL - PAGES) * ALIAS_BLOCK) as u64)
            })
            .collect();
        let began = Instant::now();
        for &(at, offset) in &targets {
            title_memory_view(at, PAGES * ALIAS_BLOCK, section, offset);
        }
        let took = began.elapsed();
        if layout == 1 || layout % 10 == 0 {
            let began = Instant::now();
            let blocks = targets.iter().flat_map(|&(at, _)| (0..PAGES).map(move |k| at + k * ALIAS_BLOCK));
            let read: usize = blocks.map(|block| aliases_of_block(block, usize::MAX).map_or(0, |others| others.len())).sum();
            let whole = began.elapsed();
            println!(
                "layout {layout}: {took:.1?} to tell of its {} pages; {whole:.1?} to read every address of them, {} each",
                TARGETS * PAGES,
                read / (TARGETS * PAGES)
            );
            assert!(layout * 6 < MANY_VIEWS || took < whole, "{took:?} {whole:?}");
        }
    }
    views_gone(FAR + (1 << 40), (LAYOUTS + 2) * TARGETS * PAGES * ALIAS_BLOCK);
}
