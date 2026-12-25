// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const PAGE: usize = 128 << 10;

fn pool() -> TransientPagePool {
    let events = coroq_game::hooks::find_build_hooks("b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93");
    events.and_then(|hooks| hooks.heap_events.as_ref()).expect("the build's hooks").transient
}

#[test]
fn every_page_of_the_pool_and_its_base_move_to_the_card() {
    let pool = pool();
    let (count, record) = (5, pool.sites.record);
    let mut records = vec![0xABu8; count * record];
    let mut image = vec![0u8; pool.sites.records.max(pool.pool_base) + 16];
    let at = image.as_mut_ptr() as usize;
    unsafe { put(at + pool.sites.records, records.as_mut_ptr() as usize) };
    let card = 0x1F4_5678_0000;
    unsafe { moved(&pool, at, card, count, PAGE) };
    assert_eq!(unsafe { get::<usize>(at + pool.pool_base) }, card);
    for i in 0..count {
        let page = &records[i * record..(i + 1) * record];
        let memory = &page[pool.page_memory_at..pool.page_memory_at + 8];
        assert_eq!(usize::from_le_bytes(memory.try_into().expect("eight bytes")), card + i * PAGE);
        assert!(page[..pool.page_memory_at].iter().chain(&page[pool.page_memory_at + 8..]).all(|&byte| byte == 0xAB));
    }
}

static FIRST: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];
static SECOND: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];
static CALLED: AtomicUsize = AtomicUsize::new(0);

on_the_titles_side! {
    first_argument "rcx" FIRST SECOND CALLED;
    third_argument "r8" FIRST SECOND CALLED;
}

extern "system" fn as_called(a: usize, b: usize, c: usize, d: usize, told: *mut [usize; 4]) -> usize {
    unsafe { told.write([a, b, c, d]) };
    a ^ c
}

#[test]
fn an_address_on_the_card_reaches_the_title_as_its_own_and_nothing_else_changes() {
    type Function = extern "system" fn(usize, usize, usize, usize, *mut [usize; 4]) -> usize;
    let (card, len, title) = (0x1F4_5678_0000, 3 * PAGE, 0x3248_0000);
    let (other_card, other_len, other_title) = (0x1F4_6000_0080, 100 * PAGE + 64, 0x3C70_0080);
    CALLED.store(as_called as *const () as usize, Ordering::Release);
    let functions = [first_argument, third_argument].map(|f| f as *const () as usize);
    let call = |at: usize, arguments: [usize; 4]| {
        let function: Function = unsafe { std::mem::transmute(functions[at]) };
        let [a, b, c, d] = arguments;
        let mut told = [0; 4];
        let answer = function(a, b, c, d, &mut told);
        assert_eq!(answer, told[0] ^ told[2]);
        told
    };
    let first = [card, card + 7, card + len - 1, card + len, card - 1, title, title + 64, 0, usize::MAX];
    let second = [other_card, other_card + 9, other_card + other_len - 1, other_card + other_len, other_card - 1, other_title];
    let asked = [&first[..], &second[..]].concat();
    let sides = [(&FIRST, card, len, title), (&SECOND, other_card, other_len, other_title)];
    for given in &asked {
        assert_eq!(call(0, [*given, card, card, card]), [*given, card, card, card], "nothing was handed over");
    }
    for known in [[false, true], [true, true], [true, false]] {
        let mut there: Vec<(usize, usize)> = asked.iter().map(|&given| (given, given)).collect();
        for ((places, card, len, title), known) in sides.into_iter().zip(known) {
            for (place, value) in [(TITLE_AT, title), (CARD_AT, card), (LEN_AT, if known { len } else { 0 })] {
                places[place / 8].store(value, Ordering::Release);
            }
            let inside = there.iter_mut().filter(|(given, _)| known && (card..card + len).contains(given));
            inside.for_each(|(given, there)| *there = *given - card + title);
        }
        for (given, there) in there {
            assert_eq!(call(0, [given, 1, 2, 3]), [there, 1, 2, 3], "{given:#x} in the first, {known:?}");
            assert_eq!(call(1, [1, 2, given, 3]), [1, 2, there, 3], "{given:#x} in the third, {known:?}");
        }
    }
}
