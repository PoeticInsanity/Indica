// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::watched::Watched;
use super::*;

mod times;

const PAGE: usize = 128 << 10;

#[test]
fn the_pages_are_in_the_card_by_default_and_their_switch_decides() {
    for unsaid in [None, Some(""), Some(" Auto "), Some("3")] {
        assert_eq!(asked_in(unsaid), Asked::Auto, "{unsaid:?}");
    }
    for off in ["0", " off ", "FALSE", "no"] {
        assert_eq!(asked_in(Some(off)), Asked::No, "{off:?}");
    }
    for on in ["1", " on ", "TRUE", "yes"] {
        assert_eq!(asked_in(Some(on)), Asked::InCard, "{on:?}");
    }
    assert_eq!(asked_in(Some(" 2 ")), Asked::Watched);
}

#[test]
fn an_address_has_its_other_side_only_inside_the_pages() {
    let sides = Sides::new();
    let (title, card, len) = (0x3248_0000, 0x1F4_5678_0000, 3 * PAGE);
    assert_eq!(sides.title_side(card), None);
    assert_eq!(sides.title_side(0), None);
    assert_eq!(sides.card_side(title, 1), None);
    sides.set(title, card, len);
    for at in [0, 1, PAGE, len - 1] {
        assert_eq!(sides.title_side(card + at), Some(title + at));
        assert_eq!(sides.card_side(title + at, 1), Some(card + at));
    }
    for outside in [card - 1, card + len, title, title + len, 0, usize::MAX] {
        assert_eq!(sides.title_side(outside), None, "{outside:#x}");
    }
    assert_eq!(sides.card_side(title, len), Some(card));
    assert_eq!(sides.card_side(title + 1, len), None);
    assert_eq!(sides.card_side(title - 1, 2), None);
    assert_eq!(sides.card_side(title + len, 0), None);
    assert_eq!(sides.card_side(title + 8, usize::MAX), None);
}

#[test]
fn a_range_across_the_ends_of_the_pages_is_cut_there() {
    let sides = Sides::new();
    let (title, card, len) = (0x3248_0000, 0x1F4_5678_0000, 3 * PAGE);
    assert_eq!(sides.part_inside(title, title + 64), None, "not handed over");
    sides.set(title, card, len);
    let end = title + len;
    for (from, to, part) in [
        (title, end, Some((title, end))),
        (title + 5, title + 6, Some((title + 5, title + 6))),
        (title - 64, title + 64, Some((title, title + 64))),
        (end - 64, end + 64, Some((end - 64, end))),
        (0, usize::MAX, Some((title, end))),
        (title - 64, title, None),
        (end, end + 64, None),
        (title + 8, title + 8, None),
    ] {
        assert_eq!(sides.part_inside(from, to), part, "{from:#x}..{to:#x}");
    }
}

#[test]
fn the_cards_side_is_read_byte_for_byte_at_any_place_and_length() {
    let bytes: Vec<u8> = (0..1024u32).map(|k| (k.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
    let from = bytes.as_ptr().align_offset(LINE);
    for at in from..from + 2 * LINE {
        for len in [0, 1, 7, 16, 31, 32, 33, 64, 92, 256, 300] {
            let mut read = vec![0xEE; len + 2];
            unsafe { read_card(bytes[at..].as_ptr() as usize, read[1..].as_mut_ptr(), len) };
            assert_eq!(read[1..=len], bytes[at..at + len], "{len} bytes at {at}");
            assert_eq!((read[0], read[len + 1]), (0xEE, 0xEE), "nothing beside {len} bytes at {at}");
        }
    }
    let mut read = vec![0xEE; 92];
    assert!(read_together().is_none_or(|mut card| !card.read(bytes.as_ptr() as usize, read.as_mut_ptr(), 92)));
    assert!(read.iter().all(|&byte| byte == 0xEE), "nothing outside the pages is read this way");
}

fn memory(pages: usize) -> Vec<u64> {
    vec![0u64; pages * PAGE / 8]
}

#[test]
fn the_titles_bytes_are_sent_again_only_to_the_pages_in_the_card() {
    let (title, mut card) = (vec![3u64; 3 * PAGE / 8], memory(1));
    let (at, on_card) = (title.as_ptr() as usize + PAGE, card.as_mut_ptr() as usize);
    let held = |from: usize, to: usize| (0..PAGE / 8).filter(|n| card[*n] == 3).eq(from / 8..to / 8);
    let sides = Sides::new();
    sides.sent_again(at, PAGE);
    assert!(held(0, 0), "not handed over");
    sides.set(at, on_card, PAGE);
    sides.sent_again(at - 64, 64);
    sides.sent_again(at + PAGE, PAGE);
    assert!(held(0, 0), "beside the pages");
    sides.sent_again(at - 64, 192);
    assert!(held(0, 128), "across their start");
    sides.sent_again(at + 128, 2 * PAGE - 128);
    assert!(held(0, PAGE), "to their end");
}

#[test]
fn bytes_written_beside_the_tables_are_found_when_the_page_is_let_go() {
    let (mut title, card) = (memory(2), memory(2));
    let (at, on_card) = (title.as_ptr() as usize, card.as_ptr() as usize);
    let watched = Watched::new(at, on_card, 2 * PAGE);
    watched.table(at + 320, 96);
    title[320 / 8..416 / 8].fill(7);
    assert_eq!(watched.released(at, PAGE), 0, "a table is left in the title's memory");
    assert_eq!(watched.released(at, PAGE), 0);
    title[320 / 8] = 8;
    assert_eq!(watched.released(at, PAGE), 1, "the table went with its page");
    title[(PAGE + 64) / 8] = 1;
    title[(PAGE + 4096) / 8] = 1;
    watched.table(at + PAGE + 64, 32);
    assert_eq!(watched.released(at, PAGE), 0, "the other page is not looked at");
    assert_eq!(watched.released(at + PAGE, PAGE), 1);
    assert_eq!(watched.found()[0], 2);
}

#[test]
fn what_the_layer_writes_in_the_titles_memory_is_no_stranger() {
    let (mut title, card) = (memory(1), memory(1));
    let at = title.as_ptr() as usize;
    let watched = Watched::new(at, card.as_ptr() as usize, PAGE);
    title[512 / 8..640 / 8].fill(5);
    watched.ours(at + 512, 128);
    assert_eq!(watched.released(at, PAGE), 0, "ours");
    title[640 / 8] = 6;
    watched.ours(at + 512, 128);
    assert_eq!(watched.released(at, PAGE), 1, "the block behind it is the title's");
    watched.ours(at + PAGE - 8, 64);
    assert_eq!(watched.released(at, PAGE), 0, "nothing past the end of the pages");
}

#[test]
fn addresses_of_the_cards_side_are_found_where_the_card_reads_them() {
    let (title, mut card) = (memory(1), memory(1));
    let on_card = card.as_ptr() as usize;
    card[9] = (on_card + 256) as u64;
    card[10] = (on_card + PAGE) as u64;
    let watched = Watched::new(title.as_ptr() as usize, on_card, PAGE);
    let heap = [0, on_card as u64, title.as_ptr() as u64, (on_card + PAGE - 1) as u64, on_card as u64 - 1];
    watched.addresses_in(heap.as_ptr() as usize, size_of_val(&heap));
    assert_eq!(watched.found()[1..], [2, 0]);
    watched.addresses_in(heap.as_ptr() as usize + 1, size_of_val(&heap) - 1);
    assert_eq!(watched.found()[1..], [4, 0], "whole words only");
    watched.released(title.as_ptr() as usize, PAGE);
    assert_eq!(watched.found()[1..], [4, 1], "the page let go is read from the card");
}

#[test]
fn what_the_card_reads_otherwise_than_the_title_wrote_is_found() {
    let (mut title, mut card) = (memory(1), memory(1));
    let (at, on_card) = (title.as_ptr() as usize, card.as_ptr() as usize);
    let watched = Watched::new(at, on_card, PAGE);
    title.fill(3);
    card.fill(3);
    watched.table(at + 512, 64);
    title[512 / 8] = 4;
    watched.same(at + 5, PAGE - 5);
    assert_eq!(watched.differing(), [PAGE as u64 - 5, 0], "a table is only the title's");
    card[4096 / 8] = 0x0300_0000_0000_0003;
    watched.same(at, PAGE);
    assert_eq!(watched.differing(), [2 * PAGE as u64 - 5, 1]);
}

fn put_words(at: usize, bytes: usize, seed: u32) {
    let words = unsafe { std::slice::from_raw_parts_mut(at as *mut u32, bytes / 4) };
    words.iter_mut().enumerate().for_each(|(k, word)| *word = seed ^ (k as u32).wrapping_mul(0x9E37_79B9));
}

fn bytes_at(at: usize, len: usize) -> Vec<u8> {
    unsafe { std::slice::from_raw_parts(at as *const u8, len) }.to_vec()
}

#[test]
fn the_card_reads_what_the_title_writes_in_its_pages_and_the_tables_stay() {
    use crate::submission::draw::title_for_test::{a_process_for, is_the_child};
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
    const NAME: &str = "the_card_reads_what_the_title_writes_in_its_pages_and_the_tables_stay";
    const MAPPED: &str = "COROQ_SHARED_MEMORY_IN_PLACE";
    const AT: usize = 0x3000_0000;
    const PAGES: usize = 4 * PAGE;
    const BLOCK: usize = 2 * PAGES;
    const ACROSS: usize = 128;
    const PROTECT: u32 = 0x8404;
    if !is_the_child() {
        for (asked, mapped) in [("1", "1"), ("2", "1"), ("1", "0"), ("0", "1"), ("", "1")] {
            let output = a_process_for(module_path!(), NAME, true).env(SWITCH, asked).env(MAPPED, mapped).output();
            let output = output.expect("the test in a process of its own");
            let said = String::from_utf8_lossy(&output.stdout);
            let wrong = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success() && said.contains("1 passed"), "{asked} {mapped}: {said}\n{wrong}");
        }
        return;
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("a host");
    let title = unsafe { VirtualAlloc(AT as *const _, BLOCK, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
    assert_eq!(title, AT);
    put_words(title, BLOCK, 0x1111_1111);
    crate::memory::regions::reserved(title, BLOCK, MEM_RESERVE, crate::memory::regions::GRAPHICS_HEAP, PROTECT, false);
    crate::memory::fed_heap::hooked();
    crate::textures::views::title_pages::title_memory_view(title, BLOCK, 1, 0);
    crate::memory::shadow::register(title, title as u64, BLOCK as u64);
    let shadow = crate::memory::shadow::find(title as u64, BLOCK as u64).expect("the fed heap");

    let asked = |name: &str| std::env::var(name).unwrap_or_default();
    let taken = hand_over(title, PAGES);
    let reached = crate::host::gpu_upload::fed_heap_direct();
    let wanted = match asked(SWITCH).as_str() {
        "0" => false,
        "" => crate::host::card_as::sheet().is_some_and(|sheet| sheet.own_mb >= 7 << 10),
        _ => true,
    };
    assert_eq!(taken.is_some(), wanted && reached, "refused, on a small card or without Resizable BAR, nothing is handed over");
    match crate::host::card_as::sheet() {
        Some(_) => assert!(!reached || !crate::host::card_as::lacks_upload_heaps(), "this card has none"),
        None => assert_eq!(reached, asked(MAPPED) == "1", "the software card's memory is the title's"),
    }
    assert_eq!(handed_over(), taken.is_some());
    assert!(hand_over(title, PAGES).is_none(), "once");

    let heap = title + PAGES;
    put_words(heap, BLOCK - PAGES, 0x2222_2222);
    crate::memory::fed_heap::written(heap, BLOCK - PAGES, Event::WriteBack);
    let written = taken.unwrap_or(title);
    put_words(written, PAGES, 0x3333_3333);
    let mut expected = bytes_at(written, PAGES);
    let table = table(written + PAGE + 96, 64);
    assert_eq!(table, title + PAGE + 96, "the title's own memory");
    if taken.is_some() {
        put_words(table, 64, 0x4444_4444);
        let ours = title + 2 * PAGE + 16;
        put_words(ours, 64, 0x5555_5555);
        crate::memory::fed_heap::written(ours, 64, Event::Layer);
        expected[2 * PAGE + 16..2 * PAGE + 80].copy_from_slice(&bytes_at(ours, 64));
        let mut read_back = vec![0u8; 300];
        assert!(crate::host::read_title((title + 2 * PAGE + 1) as *const u8, &mut read_back));
        assert_eq!(read_back, expected[2 * PAGE + 1..2 * PAGE + 301], "read where the title wrote it");
        let mut card = read_together().expect("pages in the card");
        for (at, len) in [(0, 80), (100, 80), (2 * PAGE + 24, 92), (PAGES - 16, 16), (512, 0)] {
            let mut read_back = vec![0xEE; len];
            assert!(card.read(title + at, read_back.as_mut_ptr(), len));
            assert_eq!(read_back, expected[at..at + len], "many at a time: {len} bytes at {at:#x}");
        }
        assert!(!card.read(title + PAGES - 16, read_back.as_mut_ptr(), 32), "across the end: by the other way");
        let sizes = [80, 1, 0, 33, 4096, 92, 256, 5000, 16, 31, 700];
        let places: Vec<(usize, usize)> =
            (0..240).map(|k| ((k * 4133 + 7 * (k % 5)) % (2 * PAGE), sizes[k % sizes.len()])).collect();
        let beside = [(PAGES - 16, 32), (PAGES + 64, 80)];
        let mut there = vec![0xEEu8; places.iter().chain(&beside).map(|(_, len)| len + 1).sum::<usize>()];
        let (mut rest, mut pieces) = (&mut there[..], Vec::new());
        for &(at, len) in places[..100].iter().chain(&beside).chain(&places[100..]) {
            let (room, others) = rest.split_at_mut(len + 1);
            pieces.push((room.as_mut_ptr() as usize, title + at, len));
            rest = others;
        }
        let all = pieces.clone();
        card.read_all(&mut pieces);
        assert_eq!(pieces, all[100..102], "what is not all in the pages is left for the other way");
        for (k, &(to, from, len)) in all.iter().enumerate() {
            let (read, at) = (bytes_at(to, len + 1), from - title);
            let expected = if (100..102).contains(&k) { vec![0xEE; len] } else { expected[at..at + len].to_vec() };
            assert!(read[..len] == expected && read[len] == 0xEE, "all at once: {len} bytes at {at:#x}");
        }
        drop(card);
        let mut fills = crate::submission::fills_at_close::AtClose::default();
        let mut filled = vec![0xEE; 3 * 96];
        let views = [title + 100, heap + 64, title + 2 * PAGE + 24];
        for (view, room) in views.into_iter().zip(filled.chunks_mut(96)) {
            let to = room.as_mut_ptr() as usize;
            assert!(fills.hold(to, view, 80, crate::host::StepFrom::FillTable), "kept for the close");
        }
        let reads = COUNTS.total(READS);
        fills.run(true);
        assert_eq!(COUNTS.total(READS) - reads, 2, "the one behind the pages is the title's own memory");
        for (view, room) in views.into_iter().zip(filled.chunks(96)) {
            let there = if view < heap { view - title + written } else { view };
            assert_eq!((&room[..80], room[80]), (&bytes_at(there, 80)[..], 0xEE), "the constants of the view at {view:#x}");
        }
        let mut held = vec![0xEEu8; 61 * 96];
        let (mut together, mut expected_held) = (Vec::new(), Vec::new());
        for (k, room) in held.chunks_mut(96).enumerate() {
            let at = if k % 7 == 3 { PAGES + 64 * k } else { (k * 4133) % (PAGES - 96) };
            together.push((room.as_mut_ptr() as usize, title + at, 80 + k % 9));
            let there = if at < PAGES { written + at } else { title + at };
            expected_held.push(bytes_at(there, 80 + k % 9));
        }
        let behind = together.iter().filter(|fill| fill.1 >= heap).count() as u64;
        let reads = COUNTS.total(READS);
        let [in_the_card, _] = crate::host::done_together_for_test(&together);
        assert_eq!((in_the_card, COUNTS.total(READS) - reads), (61 - behind, 61 - behind), "all those of the pages at once");
        for (room, expected) in held.chunks(96).zip(&expected_held) {
            assert_eq!((&room[..expected.len()], room[expected.len()]), (&expected[..], 0xEE), "a list's fills together");
        }
        assert_eq!(given((written + 256) as u64, Way::RootView), (title + 256) as u64);
        assert_eq!(given(heap as u64, Way::RootView), heap as u64);
        assert_eq!(offset_given(title as u64, (written + 64 - title) as u64), 64);
        assert_eq!(offset_given(title as u64, PAGES as u64 + 4), PAGES as u64 + 4);
        let mut desc = [7u32; 16];
        (desc[10], desc[11]) = ((written + 512) as u32, ((written + 512) as u64 >> 32) as u32);
        let placed = placed_given(desc);
        assert_eq!((placed[10], placed[11], placed[9], placed[12]), ((title + 512) as u32, 0, 7, 7));
    } else {
        crate::memory::fed_heap::written(title, PAGES, Event::TransientRelease);
        assert_eq!(given((title + 256) as u64, Way::RootView), (title + 256) as u64);
    }
    {
        use crate::host::middle::{halos_for_test, title_drew_halos, title_took_its_lamps};
        use crate::presentation::between::{Block, lamps::HALO};
        let halos = 3 * PAGE + 512;
        title_took_its_lamps(Vec::new());
        title_drew_halos(written + halos, 8);
        let there = Block { at: (title + halos) as u64, len: 2 * HALO as u32 };
        assert_eq!(halos_for_test(), [there], "halos the title draws into its pages are found in its heap");
    }
    {
        use crate::diag::sky_watch::tests::{WRITTEN, the_sky_is_read_where_the_title_writes_it};
        use crate::diag::sky_watch::the_sun_is_looked_at_there;
        use crate::host::middle::read_all_for_test;
        use crate::presentation::between::{Block, followed_among};
        let (sky, shadows) = (3 * PAGE + 8192, 3 * PAGE + 8192 + WRITTEN);
        let len = WRITTEN + 0xF0;
        put_words(written + sky, len, 0);
        the_sky_is_read_where_the_title_writes_it(title + sky, written + sky);
        assert!(the_sun_is_looked_at_there((title + sky) as u64), "the sun of the sky is among the title's pages");
        expected[sky..sky + len].copy_from_slice(&bytes_at(written + sky, len));
        if taken.is_none() {
            crate::memory::fed_heap::written(title + sky, len, Event::TransientRelease);
        }
        let blocks = [sky, shadows].map(|at| Block { at: (title + at) as u64, len: 0xF0 });
        let mut read = vec![0; 0xF0];
        for block in blocks {
            assert!(read_all_for_test(&[(block.at, 0xF0)], &mut read));
            let at = block.at as usize - title;
            assert_eq!(read, expected[at..at + 0xF0], "the extra image reads what the title wrote at {at:#x}");
        }
        let followed = followed_among(&blocks, &read_all_for_test);
        assert_eq!(followed, Some(vec![blocks[1].at]), "the numbers of the air stay the title's, the far shadows go on");
    }
    let results = 2 * PAGE + 8192;
    let runs = [(16, 48), (4096, 4100)];
    crate::memory::watch::our_write_in(title + results, (16, 4100), runs.into_iter(), || {
        for (from, to) in runs {
            put_words(title + results + from, to - from, 0x7777_7777);
            expected[results + from..results + to].copy_from_slice(&bytes_at(title + results + from, to - from));
        }
    });
    put_words(heap - ACROSS, 2 * ACROSS, 0x8888_8888);
    let told_before = COUNTS.total(OURS + 1);
    crate::memory::fed_heap::written(heap - ACROSS, 2 * ACROSS, Event::WriteBack);
    assert_eq!(COUNTS.total(OURS + 1) - told_before, u64::from(taken.is_some()), "one told of in the title's memory");
    expected[PAGES - ACROSS..].copy_from_slice(&bytes_at(heap - ACROSS, ACROSS));
    expected.extend(bytes_at(heap, BLOCK - PAGES));
    host.execute(&[]);
    assert!(crate::host::idle());

    let there = host.read_back_buffer(crate::memory::host_pools::Pool::ReadBack, BLOCK as u64).expect("a buffer to read in");
    let mut seen = std::ptr::null_mut();
    unsafe { there.Map(0, None, Some(&mut seen)) }.expect("mapped");
    let card = crate::memory::alias_pool::tiles::tests::Card::new(host);
    let from = shadow.offset(title as u64);
    card.run(host, |list| unsafe { list.CopyBufferRegion(&there, 0, &shadow.buffer, from, BLOCK as u64) });
    let seen = bytes_at(seen as usize, BLOCK);
    let otherwise: Vec<usize> = (0..BLOCK).filter(|&at| seen[at] != expected[at]).collect();
    if let (Some(&first), Some(&last)) = (otherwise.first(), otherwise.last()) {
        let words = |side: &[u8]| side[first / 8 * 8..first / 8 * 8 + 8].to_vec();
        let (there, here) = (words(&seen), words(&expected));
        panic!("{} bytes otherwise, from {first:#x} to {last:#x}: {there:02x?} for {here:02x?}", otherwise.len());
    }

    if taken.is_some() {
        assert_eq!(repaired(), asked(SWITCH) != "2", "what the title told of in its own memory is seen to at once");
        let watched = WATCHED.get().expect("watched from the start, or since then");
        released(written + PAGE, PAGE);
        assert_eq!(watched.found()[0], 0, "the table alone was written in the title's memory");
        let across = if repaired() { 0 } else { ACROSS as u64 / 32 };
        for (at, seed, let_go) in [(64, 0x6666_6666, true), (256, 0x9999_9999, false)] {
            let astray = 3 * PAGE + at;
            put_words(title + astray, 32, seed);
            let look = if let_go { released } else { kept };
            look(written + 3 * PAGE, PAGE);
            let there = bytes_at(written + astray, 32) == bytes_at(title + astray, 32);
            assert_eq!(there, repaired(), "what was written beside the tables reaches the card");
        }
        let found = if repaired() { 2 } else { 1 + across };
        assert_eq!(watched.found()[0], found, "with the ones written across the end where they were not sent yet");
        let unknown = (written + 256) as u64;
        assert!(crate::memory::shadow::held(unknown, 64));
        let found = crate::memory::shadow::find(unknown, 64).expect("an address in the card's memory");
        assert_eq!(found.offset(unknown), shadow.offset((title + 256) as u64), "is the title's");
        assert!(COUNTS.total(LOST) != 0, "and counted");
        assert!(crate::host::read_title((heap - 40) as *const u8, &mut expected[..80]), "read across the end");
        assert_eq!(expected[..80], [bytes_at(written + PAGES - 40, 40), bytes_at(heap, 40)].concat());
    } else {
        assert!(!repaired());
    }
}

#[test]
fn one_page_at_a_time_is_compared_and_what_was_written_beside_its_tables_is_sent() {
    let sample = Sample::new();
    let (mut title, card) = (memory(2), memory(2));
    let (at, on_card) = (title.as_ptr() as usize, card.as_ptr() as usize);
    let let_go = |page: usize| sample.let_go(at + page * PAGE, on_card + page * PAGE, PAGE);
    title[1] = 1;
    assert!(sample.looks_at_this_batch(), "the first one");
    assert_eq!(let_go(0), 0, "chosen: what it held is known");
    title[PAGE / 8] = 1;
    assert!(sample.looks_at_this_batch(), "until the page comes back");
    assert_eq!(let_go(1), 0, "another page is not looked at");
    sample.table(at + 320, 96);
    sample.table(at + PAGE + 320, 96);
    title[320 / 8..416 / 8].fill(7);
    title[1024 / 8] = 3;
    sample.ours(at + 1024, 8);
    title[4096 / 8] = 5;
    assert_eq!(let_go(0), 0, "too soon: the same page let go twice");
    for turn in 3..32 {
        assert_eq!(let_go(1), 0, "turn {turn}");
    }
    assert_eq!((let_go(0), sample.compared()), (1, 1), "a table and what the layer wrote are known");
    for (place, word) in [(0, 0), (8, 0), (320, 0), (1024, 0), (4096, 5)] {
        assert_eq!(bytes_at(on_card + place, 8), u64::to_le_bytes(word), "{place}");
    }
    title[4096 / 8] = 6;
    assert_eq!((1..256).filter(|_| sample.looks_at_this_batch()).count(), 0, "then the pages are left alone for a while");
    assert_eq!(let_go(0), 0, "none is chosen");
    assert!(sample.looks_at_this_batch());
    assert_eq!(let_go(1), 0, "chosen");
    title[PAGE / 8 + 2] = 7;
    title[4096 / 8] = 8;
    let found: usize = (0..40).map(|turn| let_go(turn % 2)).sum();
    assert_eq!((found, sample.compared()), (1, 2), "the page chosen alone, once");
    assert_eq!(bytes_at(on_card + PAGE + 16, 8), 7u64.to_le_bytes());
}

#[test]
fn a_page_still_written_is_looked_at_and_its_tables_stay_known() {
    let (mut title, card) = (memory(1), memory(1));
    let (at, on_card) = (title.as_ptr() as usize, card.as_ptr() as usize);
    let watched = Watched::new(at, on_card, PAGE);
    watched.table(at + 320, 32);
    title[320 / 8] = 7;
    title[4096 / 8] = 5;
    assert_eq!(watched.sent_from_the_title(at, PAGE, false), 1);
    title[320 / 8] = 8;
    title[4096 / 8 + 1] = 6;
    assert_eq!(watched.sent_from_the_title(at, PAGE, true), 1, "the table is still one");
    title[320 / 8] = 9;
    assert_eq!(watched.sent_from_the_title(at, PAGE, true), 1, "it went with its page");
    for (place, word) in [(320, 9), (4096, 5), (4104, 6)] {
        assert_eq!(bytes_at(on_card + place, 8), u64::to_le_bytes(word), "{place}");
    }
}
