// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::{UPLOAD_SWITCH, card_of, scratch_in_card, tables_in_card, tables_way};
use super::super::REPORTS;
use super::super::tests::{MB, TOLD, stand_told_to_the_child};
use super::*;
use crate::host::HostList;
use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
use crate::memory::alias_pool::tiles::tests::Card;
use crate::submission::descriptor::host::HostHeap;

#[test]
fn the_share_holds_the_tables_and_leaves_room_to_others() {
    let shares = |tables: u64| move |free: u64| share(free * MB + 4096, tables * MB).map(|bytes| bytes / MB);
    assert_eq!(
        [24, 135, 136, 150, 192, 210, 16_000].map(shares(56)),
        [None, None, Some(72), Some(86), Some(120), Some(120), Some(120)]
    );
    assert_eq!([127, 128, 192].map(shares(48)), [None, Some(64), Some(112)]);
}

const BLOCK: u64 = 4 * MB;
const FIRST: u64 = MB / 4;

fn read_back(host: &Host, card: &Card, (buffer, at): (&ID3D12Resource, u64), bytes: u64) -> Vec<u32> {
    let there = host.read_back_buffer(Pool::ReadBack, bytes).expect("a buffer to read in");
    card.run(host, |list| unsafe { list.CopyBufferRegion(&there, 0, buffer, at, bytes) });
    let mut seen = std::ptr::null_mut();
    unsafe { there.Map(0, None, Some(&mut seen)) }.expect("mapped");
    unsafe { std::slice::from_raw_parts(seen.cast::<u32>(), bytes as usize / 4) }.to_vec()
}

fn filled(host: &Host, card: &Card, list: &HostList, lens: impl Iterator<Item = u64>, seed: u32) -> Vec<u64> {
    lens.zip(seed..)
        .map(|(len, seed)| {
            let (buffer, at, gpu, data) = list.scratch_view(len).expect("a place in a block");
            let words = unsafe { std::slice::from_raw_parts_mut(data.cast::<u32>(), len as usize / 4) };
            words.iter_mut().zip(0u32..).for_each(|(to, n)| *to = seed << 24 ^ n.wrapping_mul(0x9E37_79B9));
            let seen = read_back(host, card, (&buffer, at), len);
            assert!(
                seen.iter().zip(0u32..).all(|(seen, n)| *seen == seed << 24 ^ n.wrapping_mul(0x9E37_79B9)),
                "{seed}"
            );
            gpu
        })
        .collect()
}

#[test]
fn the_constants_and_the_tables_are_read_where_the_driver_put_them() {
    const NAME: &str = "the_constants_and_the_tables_are_read_where_the_driver_put_them";
    if !is_the_child() {
        let (on, none) = ((SWITCH, "1"), (UPLOAD_SWITCH, "none"));
        let (both, window) = ((super::super::SWITCH, "1"), (super::super::SWITCH, "window"));
        let cases: [(&[&str], &str, &[(&str, &str)]); 20] = [
            (&["gtx1060", "gtx1660", "rtx2060"], "none card 214 210 window", &[on]),
            (&["rtx2060"], "none card 214 136 window", &[on]),
            (&["rtx2060"], "none card 214 135 pc", &[on]),
            (&["rtx2060"], "none pc 214 210 pc", &[on]),
            (&["rtx2060"], "none none 214 210 pc", &[on]),
            (&["rtx2060"], "none none 0 0 pc", &[on]),
            (&["rtx2060"], "none card 214 210 pc", &[]),
            (&["rtx2060"], "none card 214 210 pc", &[on, ("COROQ_REBAR", "0")]),
            (&["rtx4060", "rx6600", "rx5700xt", "a380", "b580"], "none card 214 210 ordinary", &[on, none]),
            (&["rtx4060", "b580"], "none card 214 210 pc", &[none]),
            (&["rtx4060", "rx6600", "b580"], "none card 214 210 offered", &[on]),
            (&["780m", "140v"], "none card 214 210 shared", &[on, none]),
            (&["rtx2060"], "none card 420 400 window,window", &[both]),
            (&["gtx1060", "rtx2060"], "none card 224 192 window,copies", &[both]),
            (&["rtx4060"], "none card 224 192 window,copies", &[both, (UPLOAD_SWITCH, "small")]),
            (&["rtx2060"], "none card 224 192 pc,window", &[both, (SWITCH, "0")]),
            (&["rtx4060", "rx6600"], "card card 8188 7000 ordinary,ordinary", &[both, none]),
            (&["rtx4060"], "card card 8188 7000 window,window", &[window, none]),
            (&["rtx4060"], "pc card 8188 7000 window,window", &[both, none]),
            (&["rx6600"], "pc none 0 0 ordinary,copies", &[both, none]),
        ];
        for (words, told, set) in cases {
            let cards = that_are(|card| words.contains(&card.word));
            assert_eq!(cards.len(), words.len());
            for (card, said) in of_cards(&cards, module_path!(), NAME, &[set, &[(TOLD, told)]].concat()) {
                let (_, taken) = said.lines().find_map(|line| line.split_once("way taken: ")).expect("the way taken");
                println!("{:<8} {told:<28} {taken}", card.word);
            }
        }
        return;
    }
    let (_, expected) = stand_told_to_the_child();
    let (expected, heap) = expected.split_once(',').map_or((&*expected, None), |(ours, heap)| (ours, Some(heap)));
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    let (way, why) = tables_way(card_of(&host.device), scratch_in_card() && tables_in_card());
    println!("way taken: {way}: {why}");
    assert_eq!(way, expected);
    assert!(heap.is_none_or(|heap| super::super::told().0 == heap), "{:?}", super::super::told());
    let on_card = match &*way {
        "window" | "offered" => [true; 2],
        "ordinary" => [false, true],
        _ => [false; 2],
    };
    assert_eq!(([scratch_in_card(), tables_in_card()], in_window()), (on_card, way == "window"));

    let all = KEPT.lock().unwrap().as_ref().map_or(0, |kept| kept.bytes);
    let whole = tables();
    assert_eq!((all == 0, whole), (way != "window", 56 * MB));
    let blocks = all.saturating_sub(whole + FIRST) / BLOCK;
    let used = || {
        let [bytes, free] = window::held();
        assert!(bytes == 0 || bytes == all);
        bytes - free
    };
    let card = Card::new(host);
    let list = host.new_list().expect("a list");
    let first = filled(host, &card, &list, [1000 / 4 * 4].into_iter(), 1);
    assert_eq!(used(), if way == "window" { FIRST } else { 0 });
    let more = blocks as usize + 3;
    let lent = filled(host, &card, &list, std::iter::repeat_n(BLOCK, more), 2);
    let taken = if way == "window" { FIRST + blocks * BLOCK } else { 0 };
    assert_eq!(used(), taken, "the place of the tables still to come stays whole");
    REPORTS.store(0, Relaxed);
    super::super::line();

    let heap = HostHeap::new(false, 1024).expect("a heap of views");
    let ready = crate::memory::by_address::ready(&list, &heap, &[], &[], false).expect("the memory directory");
    assert_ne!(ready.directory, 0);
    let tables = if way == "window" { whole } else { 0 };
    assert_eq!(used(), taken + tables, "every table found its place");

    drop(list);
    assert_eq!(used(), taken + tables, "the blocks wait for the next list");
    let next = host.new_list().expect("another list");
    let again = filled(host, &card, &next, [1000 / 4 * 4].into_iter().chain(std::iter::repeat_n(BLOCK, more)), 100);
    assert_eq!(used(), taken + tables, "no block is made while one is free");
    let there = |places: &[u64]| {
        let mut places = places[..=blocks as usize].to_vec();
        places.sort_unstable();
        places
    };
    if way == "window" {
        assert_eq!(there(&again), there(&[first, lent].concat()), "the blocks on the card are lent first");
    }
    drop(next);
    drop(heap);
    assert!(device_is_there(host), "the card is lost");
}

fn device_is_there(host: &Host) -> bool {
    unsafe { host.device.GetDeviceRemovedReason() }.is_ok()
}
