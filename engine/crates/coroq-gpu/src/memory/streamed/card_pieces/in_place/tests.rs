// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::System::Memory::{MEM_RESERVE, PAGE_NOACCESS, PAGE_READWRITE, VirtualAlloc};

use super::*;
use crate::host::Host;
use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
use crate::memory::alias_pool::tiles::tests::Card;
use crate::memory::host_pools::Pool;
use crate::memory::pager;
use crate::memory::shadow;
use crate::memory::sparse::to_card::tests::in_the_pc;

const ARENA: usize = 64 << 20;
const PAGES: usize = GRAIN as usize;
const BLOCK: u64 = 4 * GRAIN;
const INSIDE: usize = 0x130;
const LEN: usize = 100_000;
const NEXT: usize = 70_000;
const SMALL: usize = 5_000;
const VERTICES: u16 = 9;

#[test]
fn a_chip_reads_all_of_it_in_place_and_a_card_what_it_has_no_room_for() {
    let of = |value| [true, false].map(|shared| asked(value, shared));
    assert_eq!(of(None), [ON_SHARED_CHIPS, ON_CARDS]);
    assert_eq!(of(Some("0")), [Read::Copied; 2]);
    assert_eq!(of(Some(" 1 ")), [Read::InPlace, Read::ForWantOfRoom]);
    assert_eq!(of(Some("all")), [Read::InPlace; 2]);
    assert_eq!(of(Some("2")), of(None));
}

#[test]
fn a_block_waits_for_every_place_open_in_it() {
    let base = 0x7000_0000_0000;
    let near = |grain: usize| [(base + grain * PAGES - 1, 1), (base + grain * PAGES, 1)].map(|(at, len)| meets(at, len));
    let (one, two) = (Open::new(base + PAGES, 2 * PAGES), Open::new(base + 2 * PAGES, 2 * PAGES));
    assert_eq!([1, 4].map(near), [[false, true], [true, false]]);
    assert!(meets(base, 16 * PAGES) && !meets(base, PAGES));
    drop(one);
    assert_eq!([1, 2].map(near), [[false; 2], [false, true]]);
    drop(two);
    assert!(!meets(base, 16 * PAGES));
}

fn reserved(len: usize, how: u32) -> usize {
    let at = unsafe { VirtualAlloc(std::ptr::null(), len, MEM_RESERVE, how) } as usize;
    assert_ne!(at, 0);
    at
}

fn title() {
    pager::open(reserved(ARENA, PAGE_READWRITE), ARENA);
    super::super::open(reserved(4 * LARGE as usize, PAGE_NOACCESS), 4 * LARGE as usize);
}

fn words(at: usize, len: usize) -> &'static mut [u32] {
    unsafe { std::slice::from_raw_parts_mut(at as *mut u32, len / 4) }
}

fn write(at: usize, len: usize, salt: u32) {
    words(at, len).iter_mut().enumerate().for_each(|(n, to)| *to = (n as u32).wrapping_mul(0x9E37_79B9) ^ salt);
}

fn read(host: &Host, card: &Card, address: u64, len: usize) -> Vec<u32> {
    let there = host.read_back_buffer(Pool::ReadBack, len as u64).expect("a buffer to read in");
    let copy = shadow::find(address, len as u64).expect("something the card reads");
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
    let (at, next) = (block + INSIDE, (block + INSIDE + LEN).next_multiple_of(16));
    for round in 0..3u32 {
        write(at, LEN, round);
        write(next, NEXT, round + 10);
        let address = make(0x1000, 0, at, LEN, VERTICES).expect("a piece");
        let beside = make(0x1001, 0, next, NEXT, VERTICES).expect("a piece in the same pages");
        assert_eq!([address, beside].map(|a| a % GRAIN), [at, next].map(|a| (a % PAGES) as u64), "named by whole pages");
        assert!((0..3).all(|grain| meets(block + grain * PAGES, 1)) && !meets(block + 3 * PAGES, 1));
        assert!(take().is_empty(), "nothing goes up");
        assert_eq!((alias_source(0x1000, 64), system(address + 100)), (Some(address), Some(at as u64 + 100)));
        assert!(holds_the_title_s(host, &card, address, at, LEN), "round {round}: as made");
        assert!(holds_the_title_s(host, &card, beside, next, NEXT), "round {round}: the one beside it");
        write(at, LEN, !round);
        filled(at, LEN);
        assert!(take().is_empty(), "nothing goes up again");
        assert!(holds_the_title_s(host, &card, address + 4_096, at + 4_096, LEN - 4_096), "round {round}: written again");
        let small = make(0x2000, 0, next + NEXT, SMALL, VERTICES).expect("a piece");
        assert_eq!((take().len(), slot_of(small) == slot_of(address)), (1, false), "a small one is copied");
        let last = make(0x2001, 0, block + 2 * PAGES, 2 * PAGES, VERTICES).expect("a piece");
        assert_eq!((take().len(), slot_of(last)), (1, slot_of(small)), "and one that ends with its block");

        let held = shadow::find(address, 4).expect("a list that still reads it");
        pager::a_block_back(block, BLOCK);
        assert_eq!([0x1000, 0x1001, 0x2000, 0x2001].map(|object| alias_source(object, 64)), [None; 4]);
        assert_eq!((over(), shadow::find(address, 4).is_some()), (0, false));
        assert!(meets(block, 1) && !meets(block + 2 * PAGES, 1));
        let other = pager::a_block(BLOCK);
        assert_ne!(other, block, "round {round}: the title gets no memory the card may still read");
        drop(held);
        assert!(!meets(block, BLOCK as usize));
        assert_eq!(pager::a_block(BLOCK), block, "round {round}: it comes back once the card is done");
        pager::a_block_back(other, BLOCK);
    }
    let [ever, held, bytes, not_whole, refused, ..] = COUNT.each_ref().map(|n| n.load(Relaxed));
    assert_eq!([ever, held, bytes, not_whole, refused], [6, 0, 0, 3, 0]);
    println!("opened in {} us in all, {} us at most", COUNT[SPENT_US].load(Relaxed), COUNT[LONGEST_US].load(Relaxed));
}

#[test]
fn the_card_reads_a_large_piece_where_the_title_keeps_it() {
    const NAME: &str = "the_card_reads_a_large_piece_where_the_title_keeps_it";
    if !is_the_child() {
        for (_, said) in of_cards(&that_are(|card| card.offer.shared_memory), module_path!(), NAME, &[("COROQ_GEOMETRY_IN_PLACE", "1")]) {
            print!("{said}");
        }
        return;
    }
    crate::host::install_warp();
    the_card_reads_what_the_title_writes(crate::host::host().expect("the software card"));
}

#[test]
#[ignore = "opens a card of this PC, the one of COROQ_PREFERRED_PCI=vendor:device, with COROQ_GEOMETRY_IN_PLACE=all"]
fn a_card_of_this_pc_reads_a_large_piece_where_the_title_keeps_it() {
    the_card_reads_what_the_title_writes(crate::host::host().expect("a card"));
}

#[test]
fn a_card_without_room_reads_what_would_go_to_the_pc_in_place() {
    const NAME: &str = "a_card_without_room_reads_what_would_go_to_the_pc_in_place";
    if !is_the_child() {
        let cards = that_are(|card| !card.offer.shared_memory);
        for (_, said) in of_cards(&cards[..1], module_path!(), NAME, &[("COROQ_GEOMETRY_IN_PLACE", "1")]) {
            print!("{said}");
        }
        return;
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    title();
    let card = Card::new(host);
    let block = pager::a_block(4 * BLOCK);
    write(block, 4 * BLOCK as usize, 7);
    let on_card = make(0x1000, 0, block, LEN, VERTICES).expect("a piece");
    assert_eq!((take().len(), meets(block, PAGES)), (1, false), "the card has room: a copy");
    let sparse = state().as_ref().and_then(|s| s.buffers.values().next()?.sparse.clone()).expect("a reserved buffer");
    let chunk = chunk_size();
    let _full = in_the_pc(&sparse, chunk, 2 * chunk);
    let copies = (1..chunk as usize / LEN).filter(|n| make(0x3000 + n, 0, block, LEN, VERTICES).is_some()).count();
    assert_eq!((take().len(), meets(block, PAGES)), (copies, false), "the chunk the card holds is filled first");
    let at = block + 8 * PAGES;
    let in_place = make(0x2000, 0, at, LEN, VERTICES).expect("a piece");
    assert_eq!((take().len(), meets(at, PAGES)), (0, true), "no room left on the card");
    assert_ne!(slot_of(in_place), slot_of(on_card));
    assert!(holds_the_title_s(host, &card, in_place, at, LEN));
    let small = make(0x2001, 0, block + 12 * PAGES, SMALL, VERTICES).expect("a piece");
    assert_eq!((take().len(), slot_of(small)), (1, slot_of(on_card)), "a small one is copied");
}
