// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use super::*;
use crate::memory::pager;
use crate::memory::streamed::card_pieces::{self, LARGE, Reader, filled, make, readable};
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const TITLE: usize = 1 << 20;
const STEP: usize = 25 * PAGE;
const LEN: usize = 24 * PAGE - 100;
const HERE: usize = TITLE / STEP;

fn reserved(len: usize, how: u32) -> usize {
    let at = unsafe { VirtualAlloc(std::ptr::null(), len, how, PAGE_READWRITE) } as usize;
    assert_ne!(at, 0);
    at
}

fn bytes() -> Vec<u8> {
    (0..TITLE).map(|i| (i ^ (i >> 8) ^ 0x5a) as u8).collect()
}

fn a_turn(walk: &mut Walk) -> usize {
    walk.turn();
    let mut aside = walk.pass();
    while walk.at != 0 {
        aside += walk.pass();
    }
    aside
}

#[test]
fn what_nobody_uses_leaves_the_ram_once_and_keeps_its_bytes() {
    const NAME: &str = "what_nobody_uses_leaves_the_ram_once_and_keeps_its_bytes";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    let at = reserved(TITLE, MEM_RESERVE | MEM_COMMIT);
    let title = unsafe { std::slice::from_raw_parts_mut(at as *mut u8, TITLE) };
    let bytes = bytes();
    title.copy_from_slice(&bytes);
    pager::arena_for_test(at, TITLE);
    card_pieces::open(reserved(2 * LARGE as usize, MEM_RESERVE), 2 * LARGE as usize);
    let piece = |i: usize| at + i * STEP + 16;
    let on_card: Vec<u64> = (0..HERE).map(|i| make(0x1000 + i, 0, piece(i), LEN, 1).expect("a piece")).collect();
    let there = || -> Vec<usize> {
        let pages: Vec<usize> = (at..at + HERE * STEP).step_by(PAGE).collect();
        let there = in_ram(&pages).expect("the pages in RAM");
        there.chunks(25).map(|piece| piece.iter().filter(|&&t| t).count()).collect()
    };
    let but = |whole: &[usize]| -> Vec<usize> { (0..HERE).map(|i| if whole.contains(&i) { 25 } else { 1 }).collect() };
    let counted = |what: usize| COUNT[what].load(Relaxed) as usize / PAGE;

    let mut walk = Walk::new();
    assert_eq!(a_turn(&mut walk), 0, "they went up just now");
    assert_eq!(there(), [25; HERE]);
    assert_eq!(readable(on_card[3] + 8, 4, Reader::Header), piece(3) as u64 + 8);
    filled(piece(5) + 5000, 10_000);
    out_of_ram(&(piece(9) & !(PAGE - 1)..piece(9) + LEN).step_by(PAGE).collect::<Vec<_>>(), AT_ONCE);
    assert_eq!(a_turn(&mut walk), (HERE - 2) * 24 * PAGE);
    assert_eq!(there(), but(&[3, 5]), "used since the last look, these two stay");
    assert_eq!([EVER, FREED].map(counted), [(HERE - 2) * 24, (HERE - 3) * 24], "one had left the RAM by itself");

    assert!(title[7 * STEP..8 * STEP] == bytes[7 * STEP..8 * STEP], "the system kept the bytes");
    assert_eq!(a_turn(&mut walk), 2 * 24 * PAGE, "nobody used those two since");
    assert_eq!(there(), but(&[7]));
    assert_eq!(walk.known, [(HERE - 4) * 23, 23], "one of them is back in RAM, one was not there to begin with");
    assert_eq!(a_turn(&mut walk), 0, "each leaves once");
    assert_eq!(there(), but(&[7]));
    assert!(title == bytes);
    assert_eq!([EVER, FREED].map(counted), [HERE * 24, (HERE - 1) * 24]);

    let forgot = || COUNT[FORGOT].load(Relaxed);
    card_pieces::released(at + STEP, PAGE);
    assert_eq!(forgot(), PAGE as u64, "one page of the second piece");
    assert!(title[..STEP] == bytes[..STEP] && title[STEP + PAGE..] == bytes[STEP + PAGE..], "the others keep theirs");
    card_pieces::released(at, TITLE);
    assert_eq!(forgot(), (HERE * 24 * PAGE) as u64, "what has left the RAM is not read back for the next one here");
    assert_eq!(BLOCKS.load(Relaxed), 0);
    title.iter_mut().zip(&bytes).for_each(|(there, byte)| *there = !byte);
    assert!(title.iter().zip(&bytes).all(|(there, byte)| *there == !byte), "and serves again");
    card_pieces::released(at, TITLE);
    assert_eq!(forgot(), (HERE * 24 * PAGE) as u64, "each is forgotten once");
    assert_eq!(a_turn(&mut walk), 0);
    assert_eq!(walk.known, [0; 2], "none is left");
}
