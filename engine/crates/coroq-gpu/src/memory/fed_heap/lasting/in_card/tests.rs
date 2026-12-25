// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod heap;
mod touches;

use super::*;

#[test]
fn the_data_stay_in_the_titles_memory_until_they_are_asked_for_in_the_card() {
    for off in [None, Some(""), Some("0"), Some(" off "), Some("no"), Some("3")] {
        assert_eq!(asked_in(off), Asked::No, "{off:?}");
    }
    for on in ["1", " on ", "TRUE", "yes"] {
        assert_eq!(asked_in(Some(on)), Asked::InCard, "{on:?}");
    }
    assert_eq!(asked_in(Some(" Auto ")), Asked::Auto);
    assert_eq!(asked_in(Some("2")), Asked::Watched);
}

#[test]
fn only_the_numbers_of_the_next_free_items_are_kept_apart() {
    let mut data = vec![0u32; 4 << 10];
    let title = data.as_ptr() as usize + 48;
    let len = size_of_val(&data[..]) - 48;
    let pools = [Items { at: title + 16, size: 8, count: 40 }, Items { at: title + 512, size: 100, count: 30 }];
    data.iter_mut().enumerate().for_each(|(n, word)| *word = n as u32 + 1);
    let links = links_of(title, len, &pools);
    assert_eq!(links % 64, title % 64);
    let mut expected = vec![0u32; len / WORD];
    for items in pools {
        for at in (0..items.count).map(|item| (items.at - title + item * items.size) / WORD) {
            expected[at] = words((title, title + len))[at];
        }
    }
    assert_eq!(words((links, links + len)), expected);
}

#[test]
fn words_written_at_the_ends_of_the_data_are_sent_once() {
    let mut title = vec![LEFT; 64];
    let card = vec![0u32; 64];
    let (at, on_card) = (title.as_ptr() as usize, card.as_ptr() as usize);
    let edges = [(at, at + 20 * WORD), (at + 50 * WORD, at + 64 * WORD)];
    let pool = Pool { range: (at, at + 64 * WORD), links: 0, edges, code: 0 };
    let there = |address: usize| Some(address - at + on_card);
    assert_eq!(pool.sent_from_the_edges(there), 0);
    for n in [0, 19, 20, 49, 50, 63] {
        title[n] = n as u32;
    }
    assert_eq!(pool.sent_from_the_edges(there), 4);
    assert_eq!(pool.sent_from_the_edges(there), 0, "once");
    for n in 0..64 {
        let sent = [19, 50, 63].contains(&n);
        assert_eq!(words((on_card, on_card + 64 * WORD))[n], if sent { n as u32 } else { 0 }, "{n}");
        let left = if [20, 49].contains(&n) { n as u32 } else { LEFT };
        assert_eq!(words((at, at + 64 * WORD))[n], left, "{n}");
    }
}

#[test]
fn an_address_moves_with_the_place_it_lies_in() {
    for (address, there) in [(99, None), (100, Some(1000)), (149, Some(1049)), (150, None), (0, None), (usize::MAX, None)] {
        assert_eq!(moved(address, (100, 150), 1000), there, "{address}");
    }
}
