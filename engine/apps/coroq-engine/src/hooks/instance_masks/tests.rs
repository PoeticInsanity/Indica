// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;

use super::super::title_image::{self, aims_at};
use super::*;

const ENTER: [u8; 4] = [0x48, 0x83, 0xEC, 0x28];
const LEAVE: [u8; 5] = [0x48, 0x83, 0xC4, 0x28, 0xC3];
const BITS_SET_WHERE_THEY_ARE: [(usize, &[u8]); 5] = [
    (0x2BD_4C6C, &[0x09, 0x14, 0x8E]),
    (0x2BD_4D0B, &[0x46, 0x09, 0x1C, 0x96]),
    (0x2BD_4D1B, &[0x47, 0x09, 0x1C, 0x94]),
    (0x2BD_4D58, &[0x46, 0x09, 0x0C, 0x16]),
    (0x2BD_4D66, &[0x47, 0x09, 0x0C, 0x84]),
];

#[repr(align(64))]
struct Card([u32; 4 * MOST]);
static CARD: Mutex<Card> = Mutex::new(Card([0; 4 * MOST]));
static CARD_AT: AtomicUsize = AtomicUsize::new(0);
static NEXT: AtomicUsize = AtomicUsize::new(0);

pub(super) fn on_the_cards_side(address: usize) -> bool {
    let card = CARD_AT.load(Ordering::Relaxed);
    card != 0 && (card..card + size_of::<Card>()).contains(&address)
}

extern "system" fn take_next(words: usize, kind: u32, multiple: usize, heap: u32) -> usize {
    assert_eq!((kind, multiple, heap), (6, 1, 1));
    NEXT.fetch_add(size_of::<u32>() * words, Ordering::Relaxed)
}

extern "system" fn told_to_the_card(address: usize) -> usize {
    address ^ 1
}

fn page(rva: usize) -> std::ops::Range<usize> {
    let page = rva & !0xFFF;
    page..page + 0x1000
}

#[test]
fn the_title_makes_its_masks_where_the_table_says() {
    for (sites, to) in [(TAKEN, TAKE), (DONE, OFFSET)] {
        for (rva, bytes) in sites {
            title_image::assert_holds(rva, &bytes);
            assert_eq!(aims_at(rva, &bytes, 1, 0), to, "title+{rva:#x}");
        }
    }
    BITS_SET_WHERE_THEY_ARE.iter().for_each(|(rva, bytes)| title_image::assert_holds(*rva, bytes));
}

#[test]
fn a_mask_is_made_in_the_pcs_memory_and_written_once_in_the_card() {
    let sites = || TAKEN.iter().chain(&DONE);
    let mut pages: Vec<_> = sites().map(|&(rva, _)| page(rva)).chain([page(TAKE), page(OFFSET)]).collect();
    pages.sort_unstable_by_key(|page| page.start);
    pages.dedup();
    let base = title_image::with_pages(pages.iter().map(|page| page.end).max().unwrap(), &pages);
    let write = |rva: usize, bytes: &[u8]| title_image::write(base + rva, bytes);
    let jump = |to: usize| [&[0x48, 0xB8][..], &to.to_le_bytes(), &[0xFF, 0xE0]].concat();
    write(TAKE, &jump(take_next as *const () as usize));
    write(OFFSET, &jump(told_to_the_card as *const () as usize));
    for (rva, bytes) in sites() {
        assert!(unsafe { place(base) }.is_err());
        write(rva - ENTER.len(), &ENTER);
        write(*rva, bytes);
        write(rva + bytes.len(), &LEAVE);
    }
    let [take, tell] = [TAKEN, DONE].map(|sites| sites.map(|(rva, _)| base + rva - ENTER.len()));
    let take = take.map(|at| unsafe { std::mem::transmute::<usize, Take>(at) });
    let tell = tell.map(|at| unsafe { std::mem::transmute::<usize, Offset>(at) });

    let mut card = CARD.lock().unwrap();
    let start = card.0.as_mut_ptr() as usize;
    let made = |words: usize, start: usize, beside: bool| {
        NEXT.store(start, Ordering::Relaxed);
        let mut masks = [0, 1].map(|which| (take[which](words, 6, 1, 1), start + size_of::<u32>() * words * which));
        for (at, to) in &masks {
            assert_eq!(at != to, beside, "{words} words");
        }
        for (at, _) in &masks {
            unsafe { std::ptr::write_bytes(*at as *mut u32, 0, words) };
        }
        for bit in (0..32 * words).filter(|bit| bit % 3 != 0) {
            let which = bit % 2;
            unsafe { *(masks[which].0 as *mut u32).add(bit / 32) |= 1 << (bit % 32) };
        }
        let told = [0, 1].map(|which| tell[which](masks[which].0));
        assert_eq!(told, masks.map(|(_, to)| to ^ 1));
        masks.iter_mut().for_each(|(at, to)| (*at, *to) = (*to, 0));
        masks.map(|(at, _)| unsafe { std::slice::from_raw_parts(at as *const u32, words) }.to_vec())
    };
    let expected = |words: usize| {
        let mut masks = [vec![0u32; words], vec![0u32; words]];
        (0..32 * words).filter(|bit| bit % 3 != 0).for_each(|bit| masks[bit % 2][bit / 32] |= 1 << (bit % 32));
        masks
    };
    for words in [1, 2, 31, MOST] {
        assert_eq!(made(words, start, false), expected(words), "the title's own memory, before");
    }
    unsafe { place(base) }.expect("placed");
    for words in [1, 2, 31, MOST] {
        assert_eq!(made(words, start, false), expected(words), "the title's own memory");
    }
    CARD_AT.store(start, Ordering::Relaxed);
    for words in [1, 2, 31, MOST, 7] {
        unsafe { std::ptr::write_bytes(start as *mut u8, 0xEE, size_of::<Card>()) };
        assert_eq!(made(words, start, true), expected(words), "the card's");
        let rest = unsafe { std::slice::from_raw_parts((start as *const u32).add(2 * words), 4 * MOST - 2 * words) };
        assert!(rest.iter().all(|&word| word == 0xEEEE_EEEE), "nothing beside them is written");
    }
    assert_eq!(made(MOST + 1, start, false), expected(MOST + 1), "too long to be made beside");
    assert_eq!(tell[0](start), start ^ 1, "an address of the title's goes as it is");
    CARD_AT.store(0, Ordering::Relaxed);
    assert!(unsafe { place(base) }.is_err());
    drop(card);
}
