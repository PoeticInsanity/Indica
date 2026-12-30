// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::System::Memory::MEM_RESERVE;

use super::super::super::tests::View;
use super::*;
use crate::memory::fed_heap::{frame_pages, hooked, written};
use crate::memory::{alias_pool::tiles::tests::Card as Reader, regions, shadow, watch};
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

const AT: usize = 0x3000_0000;
const BLOCK: usize = 14 << 20;
const PAGES: usize = 512 << 10;
const FROM: usize = (2 << 20) + (64 << 10) + 128;
const LEN: usize = (9 << 20) + (36 << 10) + 64;
const POOLS: [(usize, usize, usize); 3] = [(0, 96, 9_000), (864_064, 1_580, 5_000), (8_764_160, 20, 10_000)];
const ROUNDS: u32 = 24;

fn bytes_at(at: usize, len: usize) -> &'static [u8] {
    unsafe { std::slice::from_raw_parts(at as *const u8, len) }
}

struct Seed(u32);

impl Seed {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x9E37_79B9).wrapping_add(0x7F4A_7C15).rotate_left(13);
        self.0 as usize % below
    }
}

struct Expected(Vec<u8>);

impl Expected {
    fn put(&mut self, to: usize, at: usize, len: usize, seed: u32) {
        for n in 0..len / WORD {
            let word = (seed ^ (n as u32).wrapping_mul(0x9E37_79B9)) | 1;
            unsafe { ((to + n * WORD) as *mut u32).write_volatile(word) };
            self.0[at + n * WORD..][..WORD].copy_from_slice(&word.to_le_bytes());
        }
    }
}

#[test]
fn the_card_reads_the_items_the_title_writes_and_whatever_goes_astray() {
    const NAME: &str = "the_card_reads_the_items_the_title_writes_and_whatever_goes_astray";
    const ASKED: [&str; 4] = [SWITCH, "COROQ_SHARED_MEMORY_IN_PLACE", "COROQ_FRAME_PAGES_IN_CARD", "COROQ_TURNS"];
    if !is_the_child() {
        for asked in [
            ["1", "1", "0", ""],
            ["1", "1", "1", "COROQ_LASTING_IN_CARD:3f"],
            ["2", "1", "1", ""],
            ["1", "1", "2", ""],
            ["2", "1", "2", "COROQ_LASTING_IN_CARD:2f"],
            ["1", "0", "1", ""],
            ["0", "1", "1", ""],
            ["auto", "1", "1", ""],
            ["", "1", "0", ""],
        ] {
            let output = a_process_for(module_path!(), NAME, true).envs(ASKED.into_iter().zip(asked)).output();
            let output = output.expect("the test in a process of its own");
            let [said, wrong] = [&output.stdout, &output.stderr].map(|text| String::from_utf8_lossy(text).into_owned());
            assert!(output.status.success() && said.contains("1 passed"), "{asked:?}: {said}\n{wrong}");
            said.lines().filter(|line| line.contains("handed over")).for_each(|line| println!("{asked:?}: {line}"));
        }
        return;
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("a host");
    let view = View::new(BLOCK, AT);
    let title = view.at;
    let mut expected = Expected(vec![0; BLOCK]);
    expected.put(title, 0, BLOCK, 0x1111_1111);
    regions::reserved(title, BLOCK, MEM_RESERVE, regions::GRAPHICS_HEAP, 0x8404, false);
    hooked();
    crate::textures::views::title_pages::title_memory_view(title, BLOCK, view.section as usize, 0);
    shadow::register(title, title as u64, BLOCK as u64);
    let heap = shadow::find(title as u64, BLOCK as u64).expect("the fed heap");
    let mapped = crate::host::gpu_upload::fed_heap_direct();

    let there = host.read_back_buffer(crate::memory::host_pools::Pool::ReadBack, BLOCK as u64).expect("a buffer to read in");
    let mut seen = std::ptr::null_mut();
    unsafe { there.Map(0, None, Some(&mut seen)) }.expect("mapped");
    let reader = Reader::new(host);
    let the_card_holds = |expected: &Expected, what: &str| {
        host.execute(&[]);
        assert!(crate::host::idle(), "{what}");
        let from = heap.offset(title as u64);
        reader.run(host, |list| unsafe { list.CopyBufferRegion(&there, 0, &heap.buffer, from, BLOCK as u64) });
        let card = bytes_at(seen as usize, BLOCK);
        let apart: Vec<usize> = (0..BLOCK).step_by(WORD).filter(|&k| card[k..k + WORD] != expected.0[k..k + WORD]).collect();
        assert!(apart.is_empty(), "{what}: {} words otherwise, {:#x} to {:#x}", apart.len(), apart[0], apart[apart.len() - 1]);
    };
    the_card_holds(&expected, "at first");

    let pages = frame_pages::hand_over(title, PAGES);
    let lasting = title + FROM;
    let items = POOLS.map(|(at, size, count)| Items { at: lasting + at, size, count });
    let enough = crate::host::card_as::sheet().is_some_and(|sheet| sheet.own_mb >= 7 << 10);
    let wanted = [Asked::InCard, Asked::Watched].contains(&asked()) || asked() == Asked::Auto && enough;
    let laid_otherwise = [Items { at: lasting + LEN - 96, size: 96, count: 2 }];
    assert!(!hand_over(lasting, LEN, &laid_otherwise, 0), "past the end of the data");
    let handed_over = hand_over(lasting, LEN, &items, 0);
    assert_eq!(handed_over, wanted && mapped, "refused, on a small card or without Resizable BAR, nothing is handed over");
    assert_eq!(on_card(lasting) != lasting, handed_over);
    let either = [lasting, lasting + LEN - 1, on_card(lasting), on_card(lasting) + LEN - 1].map(frame_pages::on_either_side);
    assert_eq!(either, [handed_over; 4], "whichever address the title tells it from");
    assert!(![lasting - 1, lasting + LEN].into_iter().any(frame_pages::on_either_side));
    println!("handed over: {handed_over}, with the pages of constants: {}", pages.is_some());
    for items in items {
        for at in [items.at, items.at + items.size * (items.count - 1)] {
            let link = bytes_at(links(at), WORD);
            assert_eq!(link, &expected.0[at - title..][..WORD], "the number of the next free item");
        }
    }
    the_card_holds(&expected, "handed over");

    let told = |at: usize, len: usize| {
        let before = SHUT.touches().0;
        written(at, len, Event::WriteBack);
        assert_eq!(SHUT.touches().0, before, "nothing of ours reads the title's own memory of them");
    };
    let mut seed = Seed(0x2545_F491);
    for round in 0..ROUNDS {
        crate::diag::turns::of_a_replay(round);
        for n in 0..40 {
            let items = items[n % items.len()];
            let at = items.at + seed.next(items.count) * items.size;
            let (skipped, whole) = if n % 3 == 0 { (4 * seed.next(items.size / 4), false) } else { (0, true) };
            let to = if whole { item_taken(links(at)) } else { on_card(items.at) + (at - items.at) + skipped };
            assert_eq!(to != at + skipped, handed_over);
            expected.put(to, at + skipped - title, (items.size - skipped).min(4 + 4 * seed.next(40)), round << 16 | n as u32);
        }
        if handed_over && round % 2 == 0 {
            for n in 0..6 {
                let at = lasting + 4 * seed.next(LEN / 4 - 16);
                let mut read = [0u8; 40];
                unsafe { std::ptr::copy_nonoverlapping(at as *const u8, read.as_mut_ptr(), read.len()) };
                let (from, to) = SHUT.range();
                assert!(at < from || at + read.len() > to || read == expected.0[at - title..][..40], "read astray at {at:#x}");
                expected.put(at, at - title, 4 + 4 * seed.next(12), !(round << 16 | n));
            }
        }
        if let Some(pages) = pages {
            expected.put(pages + 4096 * round as usize, 4096 * round as usize, 2048, round);
        }
        let ours = FROM + 4 * seed.next(LEN / 4 - 4096);
        let runs = [(16, 48), (4096, 4100)];
        watch::our_write_in(title + ours, (16, 4100), runs.into_iter(), || {
            runs.into_iter().for_each(|(from, to)| expected.put(title + ours + from, ours + from, to - from, round << 8));
        });
        for (at, len) in [(FROM - 256, 512), (FROM + LEN - 128, 640), (FROM + LEN + 4096, 9000)] {
            expected.put(title + at, at, len, round << 12 | len as u32);
            told(title + at, len);
        }
        told(lasting, LEN);
        if round % 3 != 1 {
            the_card_holds(&expected, &format!("round {round}"));
        }
        let mut read = vec![0u8; 300];
        let at = FROM + seed.next(LEN - 300);
        assert!(crate::host::read_title((title + at) as *const u8, &mut read));
        assert_eq!(read, expected.0[at..at + 300], "the layer reads what the title wrote");
    }
    assert!(!handed_over || COUNTS[TAKEN].load(Relaxed) >= u64::from(ROUNDS) * 20);
    assert!(!handed_over || SHUT.touches().0.iter().all(|&n| n != 0) && COUNTS[ASTRAY].load(Relaxed) != 0);
    assert_eq!(repaired(), handed_over && asked() != Asked::Watched, "the next start copies them");
    let turns = std::env::var("COROQ_TURNS").is_ok_and(|turns| !turns.is_empty());
    assert_eq!(COUNTS[AS_BEFORE].load(Relaxed), if handed_over && turns { u64::from(ROUNDS) / 2 } else { 0 });
    let watched = u64::from(asked() == Asked::Watched);
    assert_eq!(look_alikes::found() + COUNTS[LOST].load(Relaxed), 0);

    if handed_over {
        let item = on_card(lasting + 864_064 + 1_580);
        assert_eq!(frame_pages::given(item as u64, frame_pages::Way::Constants), (lasting + 864_064 + 1_580) as u64);
        assert!(frame_pages::holds(lasting as u64, LEN as u64));
        let found = shadow::find(item as u64, 64).expect("an address in the card's memory");
        assert_eq!(found.offset(item as u64), heap.offset((lasting + 864_064 + 1_580) as u64), "is the title's");
        assert_ne!(COUNTS[LOST].load(Relaxed), 0, "and counted");
        unsafe { ((title + BLOCK - 64) as *mut u64).write_volatile(item as u64) };
        expected.0[BLOCK - 64..BLOCK - 56].copy_from_slice(&(item as u64).to_le_bytes());
        told(title + BLOCK - 128, 128);
        assert_eq!(look_alikes::found(), watched, "one where the card reads it");
        let (at, word) = (864_064 + 1_580 * 9 + 8, (item as u64).to_le_bytes());
        unsafe { ((on_card(lasting) + at) as *mut u64).write_volatile(item as u64) };
        expected.0[FROM + at..][..8].copy_from_slice(&word);
        (0..PARTS).for_each(|_| told(lasting, LEN));
        assert_eq!(look_alikes::found(), 2 * watched, "one more in the data themselves");
        the_card_holds(&expected, "with addresses in them");
        line(1.0);
        assert!(!hand_over(lasting, LEN, &items, 0), "laid out again");
        assert_eq!((on_card(lasting), SHUT.range()), (lasting, (0, 0)));
        assert!(!hand_over(lasting, LEN, &items, 0), "for good");
    }
    let still = if pages.is_some() { PAGES } else { 0 };
    assert!(bytes_at(title + still, BLOCK - still) == &expected.0[still..], "the title's own memory holds all of it");
    for round in 0..4 {
        for _ in 0..30 {
            let at = FROM + 4 * seed.next(LEN / 4 - 64);
            expected.put(title + at, at, 4 + 4 * seed.next(60), round);
        }
        written(lasting, LEN, Event::WriteBack);
        the_card_holds(&expected, &format!("copied as before, round {round}"));
    }
}
