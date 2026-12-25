// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::System::Memory::{
    MEM_RESERVE, PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE, VirtualAlloc, VirtualProtect,
};

use super::*;
use crate::host::Host;
use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
use crate::memory::alias_pool::tiles::tests::Card;
use crate::memory::host_pools::Pool;
use crate::memory::pager;
use crate::memory::shadow;
use crate::memory::sparse::to_card::tests::in_the_pc;
use crate::memory::unified::meets;
use crate::memory::unified::tests::an_arena_that_moves;

const ARENA: usize = 64 << 20;
const PAGES: usize = GRAIN as usize;
const BLOCK: u64 = 4 * GRAIN;
const INSIDE: usize = 0x130;
const LEN: usize = 100_000;
const NEXT: usize = 70_000;
const SMALL: usize = 5_000;
const VERTICES: u16 = 9;

#[test]
fn only_a_chip_that_shares_the_memory_reads_in_place_unless_all_do() {
    let of = |value| [true, false].map(|shared| asked(value, shared));
    assert_eq!(of(None), [ON_SHARED_CHIPS, Read::Copied]);
    assert_eq!(of(Some("0")), [Read::Copied; 2]);
    assert_eq!(of(Some(" 1 ")), [Read::InPlace, Read::Copied]);
    assert_eq!(of(Some("all")), [Read::InPlace; 2]);
    assert_eq!(of(Some("2")), of(None));
}

#[test]
fn a_piece_is_read_through_its_block_two_megabytes_at_a_time() {
    let base = 0x7000_0000_0000;
    let of = |grains: usize, at: usize, used: usize| {
        Window::of((base, grains * PAGES), base + at, used)
            .map(|window| ((window.at - base) / PAGES, window.len / PAGES))
    };
    assert_eq!(of(4, INSIDE, LEN), Some((0, 4)), "a whole block");
    assert_eq!(of(4, 3 * PAGES, PAGES - READ_PAST), Some((0, 4)));
    assert_eq!(of(4, 3 * PAGES, PAGES - READ_PAST + 1), None, "what the card may read past its end is not there");
    assert_eq!(of(40, 5, LEN), Some((0, 32)), "a part of a larger one");
    assert_eq!(of(40, MOST + 5, LEN), Some((32, 8)), "and its end");
    assert_eq!(
        [of(40, MOST - PAGES - 5, 2 * PAGES), of(40, MOST - 5, SMALL)],
        [None; 2],
        "one that crosses two parts is copied"
    );
    assert_eq!(
        [of(1, 5, SMALL), of(33, MOST + 5, SMALL)],
        [Some((0, 1)), Some((32, 1))],
        "the smallest block, the smallest end"
    );
}

fn reserved(len: usize, how: u32) -> usize {
    let at = unsafe { VirtualAlloc(std::ptr::null(), len, MEM_RESERVE, how) } as usize;
    assert_ne!(at, 0);
    at
}

fn title() {
    title_with(ARENA, false);
}

fn title_with(arena: usize, committed_ahead: bool) -> usize {
    let at = an_arena_that_moves(arena, committed_ahead);
    super::super::open(reserved(4 * LARGE as usize, PAGE_NOACCESS), 4 * LARGE as usize);
    at
}

fn words(at: usize, len: usize) -> &'static mut [u32] {
    unsafe { std::slice::from_raw_parts_mut(at as *mut u32, len / 4) }
}

fn write(at: usize, len: usize, salt: u32) {
    words(at, len).iter_mut().enumerate().for_each(|(n, to)| *to = (n as u32).wrapping_mul(0x9E37_79B9) ^ salt);
}

fn read(host: &Host, card: &Card, address: u64, len: usize) -> Vec<u32> {
    read_in(host, card, &shadow::find(address, len as u64).expect("something the card reads"), address, len)
}

fn read_in(host: &Host, card: &Card, copy: &Shadow, address: u64, len: usize) -> Vec<u32> {
    let there = host.read_back_buffer(Pool::ReadBack, len as u64).expect("a buffer to read in");
    assert!(copy.left(address) >= len as u64);
    card.run(host, |list| unsafe { list.CopyBufferRegion(&there, 0, &copy.buffer, copy.offset(address), len as u64) });
    let mut seen = std::ptr::null_mut();
    unsafe { there.Map(0, None, Some(&mut seen)) }.expect("mapped");
    words(seen as usize, len).to_vec()
}

fn holds_the_title_s(host: &Host, card: &Card, address: u64, at: usize, len: usize) -> bool {
    read(host, card, address, len) == words(at, len)
}

fn over() -> usize {
    assert!(take().is_empty());
    state().as_ref().map_or(0, |s| s.resting.len() + s.closing.len())
}

fn the_card_reads_what_the_title_writes(host: &Host) {
    title();
    let card = Card::new(host);
    let block = pager::a_block(BLOCK);
    let (at, next) = (block + INSIDE, block + INSIDE + LEN);
    let (small, early, last) = (next + NEXT, next + NEXT + 2 * SMALL, block + 3 * PAGES);
    let good = |address: u64, at: usize, len: usize| holds_the_title_s(host, &card, address, at, len);
    for round in 0..3u32 {
        write(block, BLOCK as usize, round);
        let first = make(0x2000, 0, early, SMALL, VERTICES).expect("a piece");
        assert!((0..4).all(|grain| meets(block + grain * PAGES, 1)), "its whole block");
        assert_eq!(first % GRAIN, (early % PAGES) as u64, "named by whole pages");
        let address = make(0x1000, 0, at, LEN, VERTICES).expect("a piece");
        assert_eq!(first - address, (early - at) as u64);
        let beside = [(0x1001, next, NEXT), (0x1002, small, SMALL)].map(|(object, from, len)| {
            let beside = make(object, 0, from, len, VERTICES).expect("a piece in the same pages");
            assert_eq!(beside - address, (from - at) as u64, "as far from the first as in the title's memory");
            (beside, from, len)
        });
        assert!(take().is_empty(), "nothing goes up");
        assert_eq!((alias_source(0x1000, 64), system(address + 100)), (Some(address), Some(at as u64 + 100)));
        assert!(good(address, at, LEN) && good(first, early, SMALL), "round {round}: as made");
        assert!(beside.iter().all(|&(beside, from, len)| good(beside, from, len)), "round {round}: those beside it");
        write(at, LEN, !round);
        filled(at, LEN);
        assert!(take().is_empty(), "nothing goes up again");
        assert!(good(address + 4_096, at + 4_096, LEN - 4_096), "round {round}: written again");
        for (object, from, len) in [(0x2001, last, PAGES), (0x2002, at + 4_096, SMALL)] {
            let copied = make(object, 0, from, len, VERTICES).expect("a piece");
            assert_eq!(
                (take().len(), slot_of(copied) == slot_of(first)),
                (1, false),
                "what ends with its block, or lies over another"
            );
        }
        ended(0x1000, at);
        assert_eq!((over(), system(address)), (0, None));
        assert!(
            meets(block, 1) && beside.iter().all(|&(beside, from, len)| good(beside, from, len)),
            "those beside it stay"
        );
        assert_eq!(make(0x1003, 0, at, LEN, VERTICES), Some(address), "the same bytes, the same address");
        assert!(take().is_empty() && good(address, at, LEN));

        let held = shadow::find(address, 4).expect("a list that still reads it");
        let bytes = words(at, LEN).to_vec();
        pager::a_block_back(block, BLOCK);
        assert_eq!([0x1001, 0x1002, 0x1003, 0x2000, 0x2001, 0x2002].map(|object| alias_source(object, 64)), [None; 6]);
        assert_eq!((over(), shadow::find(address, 4).is_some(), meets(block, BLOCK as usize)), (0, false, false));
        assert_eq!(pager::a_block(BLOCK), block, "round {round}: the title has its memory again at once");
        write(block, BLOCK as usize, 0x5555);
        assert!(
            read_in(host, &card, &held, address, LEN) == bytes,
            "round {round}: what a list still reads stays as it was"
        );
        drop(held);
    }
    let protect = |how| assert_ne!(unsafe { VirtualProtect(block as *const _, 4_096, how, &mut 0) }, 0);
    protect(PAGE_READONLY);
    assert!(make(0x1000, 0, at, LEN, VERTICES).is_some());
    assert_eq!((take().len(), meets(block, 1)), (1, false), "a page the title protects");
    protect(PAGE_READWRITE);
    assert_eq!(COUNT.each_ref().map(|n| n.load(Relaxed)), [3, 0, 0, 1, 0, 0, 0]);
}

#[test]
fn the_card_reads_a_large_piece_where_the_title_keeps_it() {
    const NAME: &str = "the_card_reads_a_large_piece_where_the_title_keeps_it";
    if !is_the_child() {
        for (_, said) in of_cards(
            &that_are(|card| card.offer.shared_memory),
            module_path!(),
            NAME,
            &[("COROQ_GEOMETRY_IN_PLACE", "1")],
        ) {
            print!("{said}");
        }
        return;
    }
    crate::host::install_warp();
    the_card_reads_what_the_title_writes(crate::host::host().expect("the software card"));
}

struct Block {
    at: usize,
    len: usize,
    objects: std::ops::Range<usize>,
    in_place: Vec<(u64, usize, usize)>,
}

fn a_city_goes_by(host: &Host, committed_ahead: bool) {
    let len = if committed_ahead { 4 << 30 } else { ARENA };
    let arena = title_with(len, committed_ahead);
    if committed_ahead {
        pager::keeps_blocks_warm();
    }
    let card = Card::new(host);
    let mut seed = 0x2F6E_2B1Du32;
    let mut any = |below: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % below
    };
    let (mut blocks, mut still_read, mut objects) = (Vec::<Block>::new(), Vec::new(), 0x10_0000);
    let (mut places, mut copies, mut checked) = (0, 0, 0);
    for round in 0..700 {
        if blocks.len() < 10 {
            let len = (1 + any(if round % 4 == 0 { 72 } else { 12 })) * PAGES;
            let at = pager::a_block(len as u64);
            write(at, len, round as u32);
            let (first, mut from, mut in_place) = (objects, at + 16 * any(200), Vec::new());
            loop {
                let len_of = 16 * (1 + any(if objects % 3 == 0 { 12_000 } else { 1_500 }));
                if from + len_of + READ_PAST > at + len {
                    break;
                }
                let address = make(objects, 0, from, len_of, VERTICES).expect("a piece");
                match take().len() {
                    0 => in_place.push((address, from, len_of)),
                    n => copies += n,
                }
                objects += 1;
                from += len_of + 16 * any(3_000);
            }
            places += in_place.len();
            blocks.push(Block { at, len, objects: first..objects, in_place });
        } else {
            let block = blocks.swap_remove(any(blocks.len()));
            for &(address, at, len) in block.in_place.iter().step_by(1 + any(6)) {
                assert!(holds_the_title_s(host, &card, address, at, len), "round {round}");
                checked += 1;
            }
            if let Some(&(address, at, len)) = block.in_place.last() {
                let copy = shadow::find(address, len as u64).expect("a list that still reads it");
                still_read.push((copy, address, words(at, len).to_vec()));
            }
            for (object, &(_, at, _)) in block.objects.clone().zip(&block.in_place).step_by(2) {
                if round % 3 == 0 && alias_source(object, 16).is_some() {
                    ended(object, at);
                }
            }
            pager::a_block_back(block.at, block.len as u64);
            assert!(block.objects.clone().all(|object| alias_source(object, 16).is_none()) && over() == 0);
            if still_read.len() > 24 {
                let (copy, address, bytes) = still_read.swap_remove(any(24));
                assert!(
                    read_in(host, &card, &copy, address, bytes.len() * 4) == bytes,
                    "round {round}: what a list still reads"
                );
            }
        }
    }
    for (copy, address, bytes) in &still_read {
        assert!(read_in(host, &card, copy, *address, bytes.len() * 4) == *bytes, "what a list still reads");
    }
    drop(still_read);
    blocks.iter().for_each(|block| pager::a_block_back(block.at, block.len as u64));
    assert_eq!(over(), 0);
    let [_, held, open, not_shared, refused, pieces, bytes] = COUNT.each_ref().map(|n| n.load(Relaxed));
    println!("{places} pieces in place, {copies} copied, {checked} read by the card; {}", unified::said());
    assert_eq!([held, open, not_shared, refused, pieces, bytes], [0; 6]);
    assert!(places > 10 * copies && checked > 300);
    let over = std::time::Instant::now();
    while committed_ahead && meets(arena, len) && over.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!meets(arena, len), "the title has all its memory again");
}

#[test]
fn a_whole_city_goes_by() {
    const NAME: &str = "a_whole_city_goes_by";
    if !is_the_child() {
        let cards = that_are(|card| card.offer.shared_memory);
        for (_, said) in of_cards(&cards[..1], module_path!(), NAME, &[("COROQ_GEOMETRY_IN_PLACE", "1")]) {
            print!("{said}");
        }
        return;
    }
    crate::host::install_warp();
    a_city_goes_by(crate::host::host().expect("the software card"), false);
}

#[test]
fn a_whole_city_goes_by_while_a_thread_commits_its_memory_ahead() {
    const NAME: &str = "a_whole_city_goes_by_while_a_thread_commits_its_memory_ahead";
    if !is_the_child() {
        let cards = that_are(|card| card.offer.shared_memory);
        for (_, said) in of_cards(&cards[..1], module_path!(), NAME, &[("COROQ_GEOMETRY_IN_PLACE", "1")]) {
            print!("{said}");
        }
        return;
    }
    crate::host::install_warp();
    a_city_goes_by(crate::host::host().expect("the software card"), true);
}

#[test]
#[ignore = "opens a card of this PC, the one of COROQ_PREFERRED_PCI=vendor:device, with COROQ_GEOMETRY_IN_PLACE=all"]
fn a_whole_city_goes_by_on_a_card_of_this_pc() {
    a_city_goes_by(crate::host::host().expect("a card"), false);
}

#[test]
#[ignore = "opens a card of this PC, the one of COROQ_PREFERRED_PCI=vendor:device, with COROQ_GEOMETRY_IN_PLACE=all"]
fn a_card_of_this_pc_reads_a_large_piece_where_the_title_keeps_it() {
    the_card_reads_what_the_title_writes(crate::host::host().expect("a card"));
}

#[test]
fn a_card_with_memory_of_its_own_reads_copies_whatever_is_asked_but_all() {
    const NAME: &str = "a_card_with_memory_of_its_own_reads_copies_whatever_is_asked_but_all";
    if !is_the_child() {
        let cards = that_are(|card| ["rtx4060", "rx6600", "b580"].contains(&card.word));
        for (_, said) in of_cards(&cards, module_path!(), NAME, &[("COROQ_GEOMETRY_IN_PLACE", "1")]) {
            print!("{said}");
        }
        return;
    }
    crate::host::install_warp();
    assert!(
        crate::host::host().is_some() && !on() && !unified::asked(),
        "its memory is reserved as without the switch"
    );
    title();
    let block = pager::a_block(BLOCK);
    let copied = |object: usize| {
        make(object, 0, block, LEN, VERTICES).expect("a piece");
        (take().len(), meets(block, BLOCK as usize)) == (1, false)
    };
    assert!(copied(0x1000), "while the card has room");
    let sparse = state().as_ref().and_then(|s| s.buffers.values().next()?.sparse.clone()).expect("a reserved buffer");
    let chunk = chunk_size();
    let _full = in_the_pc(&sparse, chunk, 2 * chunk);
    assert!((0..=chunk as usize / LEN).all(|n| copied(0x3000 + n)), "and once it has none");
}
