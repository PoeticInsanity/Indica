// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::Duration;

use windows_sys::Win32::System::Memory::MEM_RESERVE;

use super::super::super::lasting::tests::View;
use super::super::super::look_alikes::{found, tests::ByItself};
use super::*;
use crate::memory::fed_heap::{self, fetched, frame_pages, written};
use crate::memory::{alias_pool::tiles::tests::Card as Reader, host_pools::Pool, regions, shadow, unified, watch};
use crate::presentation::middle_image;
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

const AT: usize = 0x3100_0000;
const SIZE: usize = 4 << 20;
const PAGES: usize = 128 << 10;
const FIRST: usize = PAGES + 64;
const HEAPS: [(usize, usize); 2] = [(0x9_0080, 2), (0x3_0100, 3)];
const ALL: (usize, usize) = (AT + FIRST, AT + FIRST + 2 * 0x9_0080 + 3 * 0x3_0100);
const IMAGES: u32 = 30;
const NEVER_DONE_AT: u32 = 8;
const DONE_LATE_AT: u32 = 14;
const ASTRAY_AT: u32 = 18;
const ASTRAY_IN_TURNS: u32 = IMAGES - 2;
const THREADS: usize = 4;

fn structure_at(address: usize) -> u64 {
    crate::raytracing::bvh::hooked_again();
    let words = [0, 11, 0, 0, address as u32, (address >> 32) as u32, 0, 0, 0, 0];
    crate::submission::descriptor::host::view_address(&crate::submission::descriptor::View::Shader(0, Some(words)))
}

struct Seed(u32);

impl Seed {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x9E37_79B9).wrapping_add(0x7F4A_7C15).rotate_left(13);
        self.0 as usize % below
    }
}

struct Expected(*mut u8);

unsafe impl Sync for Expected {}

impl Expected {
    fn new() -> Expected {
        Expected(vec![0u8; SIZE].leak().as_mut_ptr())
    }

    fn bytes(&self) -> &'static [u8] {
        unsafe { std::slice::from_raw_parts(self.0, SIZE) }
    }

    fn word(&self, title: usize) -> u32 {
        u32::from_le_bytes(self.bytes()[title - AT..][..4].try_into().expect("four bytes"))
    }

    fn put(&self, to: usize, title: usize, len: usize, seed: u32) {
        for n in 0..len / WORD {
            let word = (seed ^ (n as u32).wrapping_mul(0x9E37_79B9)) | 1;
            unsafe {
                ((to + n * WORD) as *mut u32).write_volatile(word);
                self.0.add(title - AT + n * WORD).cast::<u32>().write(word);
            }
        }
    }
}

fn pieces_of(image: u32) -> [(usize, usize); 2] {
    let mut heap = ALL.0;
    HEAPS.map(|(len, count)| {
        let piece = heap + image as usize % count * len;
        heap += len * count;
        (piece, len)
    })
}

struct Filling<'a> {
    given: [usize; 2],
    pieces: [(usize, usize); 2],
    cursors: [[AtomicUsize; 2]; 2],
    filled: [AtomicUsize; 2],
    expected: &'a Expected,
    image: u32,
}

impl Filling<'_> {
    fn filled_by(&self, thread: usize) {
        let mut seed = Seed((self.image << 8 | thread as u32) ^ 0x2545_F491);
        let mut left = [true; 2];
        while left.contains(&true) {
            let (heap, from_the_end) = (seed.next(2), seed.next(2));
            let (title, len) = self.pieces[heap];
            let size = (4 + seed.next([16, 92, 700, 9_000][seed.0 as usize >> 7 & 3])).next_multiple_of(WORD);
            let at = self.cursors[heap][from_the_end].fetch_add(size, SeqCst);
            left[heap] = left[heap] && at + size <= len / 2;
            if at + size > len / 2 {
                continue;
            }
            if from_the_end == 0 {
                self.filled[heap].fetch_max(at + size, SeqCst);
            }
            let at = if from_the_end == 1 { len - at - size } else { at };
            let (to, there) = (self.given[heap] + at, self.given[heap] != title);
            self.expected.put(to, title + at, size, seed.0);
            if !there || seed.next(4) != 0 {
                written(to, size, Event::WriteBack);
            }
            if there && seed.next(3) == 0 {
                self.expected.put(to, title + at, size, !seed.0);
            }
        }
    }
}

fn next_while_the_card_is_late(image: u32, pieces: [(usize, usize); 2]) -> [usize; 2] {
    let late = &crate::host::SAID_LATE_FOR_TEST;
    late.store(if [NEVER_DONE_AT, DONE_LATE_AT].contains(&image) { u64::MAX } else { 0 }, SeqCst);
    let given = std::thread::scope(|scope| {
        if image == DONE_LATE_AT {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(5));
                late.store(0, SeqCst);
            });
        }
        next(0, ALL, pieces)
    });
    late.store(0, SeqCst);
    given
}

#[test]
fn it_is_asked_for_and_never_taken_by_itself() {
    assert!([None, Some(""), Some("  "), Some("0"), Some("off")].into_iter().all(|value| asked_of(value) == Asked::No));
    assert_eq!(asked_of(Some("1")), Asked::InCard);
    assert_eq!(asked_of(Some(" 2 ")), Asked::Watched);
    assert_eq!(asked_of(Some("auto")), Asked::Auto);
}

#[test]
fn it_gives_way_to_the_image_in_the_middle_which_is_not_looked_for_unless_it_is_asked_for() {
    for told in [Asked::Auto, Asked::InCard, Asked::Watched] {
        assert_eq!(unless_drawn_again(told, || true), (Asked::No, true));
        assert_eq!(unless_drawn_again(told, || false), (told, false));
    }
    assert_eq!(unless_drawn_again(Asked::No, || panic!("looked for")), (Asked::No, false));
}

#[test]
fn it_gives_way_to_the_image_in_the_middle_asked_for_by_name_or_not() {
    const NAME: &str = "it_gives_way_to_the_image_in_the_middle_asked_for_by_name_or_not";
    const SETTING: &str = "COROQ_THE_PLAYER_ASKS_FOR_IT";
    const ASKED: [&str; 3] = [SWITCH, "COROQ_MIDDLE_IMAGE", SETTING];
    if !is_the_child() {
        for asked in [
            ["1", "", "always"],
            ["2", "", "always"],
            ["auto", "", "always"],
            ["1", "1", ""],
            ["1", "auto", ""],
            ["1", "moved", ""],
            ["1", "price", ""],
            ["1", "0", "always"],
            ["1", "0", ""],
            ["", "1", ""],
        ] {
            let output = a_process_for(module_path!(), NAME, true).envs(ASKED.into_iter().zip(asked)).output();
            let output = output.expect("the test in a process of its own");
            let [said, wrong] = [&output.stdout, &output.stderr].map(|text| String::from_utf8_lossy(text).into_owned());
            assert!(output.status.success() && said.contains("1 passed"), "{asked:?}: {said}\n{wrong}");
        }
        return;
    }
    let told = |name: &str| std::env::var(name).unwrap_or_default();
    let always = told(SETTING) == "always";
    middle_image::starts_with(middle_image::Start { always, ..Default::default() });
    let drawn_again = match told("COROQ_MIDDLE_IMAGE").as_str() {
        "" => always,
        named => named != "0",
    };
    assert_eq!(wanted(), !drawn_again && !told(SWITCH).is_empty());
    assert_eq!(crate::host::middle::asked(), drawn_again);
}

#[test]
fn the_titles_bytes_are_copied_again_only_to_the_pieces_in_the_card() {
    let (title, mut card) = (vec![7u8; 4096], vec![0u8; 4096]);
    let (at, on_card) = (title.as_ptr() as usize, card.as_mut_ptr() as usize);
    let pieces = [(at + 512, at + 1024), (at + 1024, at + 1536), (at + 3072, at + 3584)];
    let copied = |from: usize, to: usize| {
        let side = |title: usize, len: usize| (title - at + len <= card.len()).then(|| on_card + title - at);
        copied_to(pieces.into_iter(), side, (at + from, at + to));
        let held: Vec<usize> =
            (0..card.len()).filter(|&n| unsafe { ((on_card + n) as *const u8).read_volatile() } == 7).collect();
        unsafe { std::ptr::write_bytes(on_card as *mut u8, 0, card.len()) };
        held
    };
    assert_eq!(copied(0, 512), [0usize; 0]);
    assert_eq!(copied(1536, 3072), [0usize; 0]);
    assert_eq!(copied(600, 700), Vec::from_iter(600..700));
    assert_eq!(copied(0, 600), Vec::from_iter(512..600));
    assert_eq!(copied(1000, 3080), Vec::from_iter((1000..1536).chain(3072..3080)));
    assert_eq!(copied(0, 4096), Vec::from_iter((512..1536).chain(3072..3584)));
}

#[test]
fn the_card_holds_what_the_title_writes_in_the_memory_it_is_given() {
    const NAME: &str = "the_card_holds_what_the_title_writes_in_the_memory_it_is_given";
    const ASKED: [&str; 5] =
        [SWITCH, "COROQ_SHARED_MEMORY_IN_PLACE", "COROQ_FRAME_PAGES_IN_CARD", "COROQ_TURNS", "COROQ_HEAP_FETCHED"];
    if !is_the_child() {
        for asked in [
            ["1", "1", "0", "", "0"],
            ["2", "1", "2", "", "0"],
            ["1", "1", "1", "COROQ_IMAGE_HEAPS_IN_CARD:1f", "0"],
            ["1", "1", "0", "COROQ_IMAGE_HEAPS_IN_CARD:3f", "0"],
            ["auto", "1", "1", "", "0"],
            ["1", "0", "0", "", "0"],
            ["0", "1", "1", "", "0"],
            ["", "1", "0", "", "0"],
            ["1", "1", "1", "", "all"],
            ["2", "1", "2", "", "all"],
            ["1", "1", "1", "COROQ_IMAGE_HEAPS_IN_CARD:3f,COROQ_HEAP_FETCHED:2f", "all"],
            ["1", "0", "0", "", "1"],
        ] {
            let mut alone = a_process_for(module_path!(), NAME, true);
            alone.envs(ASKED.into_iter().zip(asked)).env("COROQ_MIDDLE_IMAGE", "0");
            let output = alone.output().expect("the test in a process of its own");
            let [said, wrong] = [&output.stdout, &output.stderr].map(|text| String::from_utf8_lossy(text).into_owned());
            assert!(output.status.success() && said.contains("1 passed"), "{asked:?}: {said}\n{wrong}");
            for (_, line) in said.lines().filter_map(|line| line.split_once("heaps in the card: ")) {
                println!("heaps in the card, {asked:?}: {line}");
            }
        }
        return;
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("a host");
    let told = |switch: &str| std::env::var(switch).unwrap_or_default();
    let how = told("COROQ_HEAP_FETCHED");
    let view = if how != "0" { View::of(unified::memory_for_both(SIZE), SIZE, AT) } else { View::new(SIZE, AT) };
    let expected = Expected::new();
    expected.put(AT, AT, SIZE, 0x1111_1111);
    regions::reserved(AT, SIZE, MEM_RESERVE, regions::GRAPHICS_HEAP, 0x8404, false);
    fed_heap::hooked();
    crate::textures::views::title_pages::title_memory_view(AT, SIZE, view.section as usize, 0);
    shadow::register(AT, AT as u64, SIZE as u64);
    let block = shadow::find(AT as u64, SIZE as u64).expect("the fed heap");
    let mapped = crate::host::gpu_upload::fed_heap_direct();
    let by_the_card = how == "all" || how == "1" && !mapped;
    assert_eq!(asked() == Asked::No, ["", "0"].contains(&&*told(SWITCH)), "nothing else puts it off here");

    let there = host.read_back_buffer(Pool::ReadBack, SIZE as u64).expect("a buffer to read in");
    let mut seen = std::ptr::null_mut();
    unsafe { there.Map(0, None, Some(&mut seen)) }.expect("mapped");
    let reader = Reader::new(host);
    let the_card_holds = |what: &str| {
        host.execute(&[]);
        assert!(crate::host::idle(), "{what}");
        let from = block.offset(AT as u64);
        reader.run(host, |list| unsafe { list.CopyBufferRegion(&there, 0, &block.buffer, from, SIZE as u64) });
        let (card, all) = (unsafe { std::slice::from_raw_parts(seen as *const u8, SIZE) }, expected.bytes());
        let apart: Vec<usize> = (0..SIZE).step_by(WORD).filter(|&k| card[k..k + WORD] != all[k..k + WORD]).collect();
        assert!(apart.is_empty(), "{what}: {} words otherwise, {:#x} to {:#x}", apart.len(), apart[0], apart[apart.len() - 1]);
    };
    the_card_holds("at first");

    let constants = frame_pages::hand_over(AT, PAGES);
    let enough = crate::host::card_as::sheet().is_some_and(|sheet| sheet.own_mb >= 7 << 10);
    let asked_for = [Asked::InCard, Asked::Watched].contains(&asked()) || asked() == Asked::Auto && enough;
    let (reached, turns) = (asked_for && mapped, TURNS.takes_turns());
    let watched = asked() == Asked::Watched;
    let mut seed = Seed(0x9E37_79B9);
    let (mut in_the_card, mut waited, mut told_astray, mut card_late, mut too_late) = (0, 0, 0, 0, 0);
    let (mut leaves, mut queued) = (false, false);
    for image in 0..IMAGES {
        crate::diag::turns::of_a_replay(image);
        let pieces = pieces_of(image);
        let was = image.checked_sub(HEAPS[0].1 as u32).map(|_| card_side(pieces[0].0, pieces[0].1).is_some());
        if turns {
            host.execute(&[]);
            assert!(crate::host::idle());
        }
        let late = image % 7 == 5;
        if late && was == Some(false) {
            fed_heap::cut(crate::host::started() + 1);
            expected.put(pieces[0].0, pieces[0].0, 64, image);
            written(pieces[0].0, 64, Event::WriteBack);
        }
        let on = reached && TURNS.on() && !leaves;
        card_late += u64::from(on && [NEVER_DONE_AT, DONE_LATE_AT].contains(&image));
        let on = on && image != NEVER_DONE_AT;
        let waited_before = COUNTS[EARLY_US].load(Relaxed);
        let given = next_while_the_card_is_late(image, pieces);
        assert_eq!(COUNTS[EARLY].load(Relaxed), card_late, "image {image}");
        let given_up = on && image == DONE_LATE_AT && given[1] == pieces[1].0;
        if given_up {
            let waited = Duration::from_micros(COUNTS[EARLY_US].load(Relaxed) - waited_before);
            assert!(waited >= LATE_MOST, "image {image}, after {waited:?}");
            too_late += 1;
        }
        let on = on && !given_up;
        let sides = [0, 1].map(|heap| given[heap] != pieces[heap].0);
        let kept_back = late && was == Some(false) && on;
        assert_eq!(sides, [on && !kept_back, on], "image {image}");
        waited += u32::from(kept_back);
        in_the_card += u32::from(sides[1]);
        assert_eq!(repaired(), leaves, "image {image}");
        for ((title, len), given) in pieces.into_iter().zip(given) {
            assert_eq!((title_side(given), title_side(given + len - 1)), (title, title + len - 1));
            assert_eq!(card_side(title, len).is_some(), given != title);
            for (at, len) in [(title, len), (title - 32, 64), (title + len - 32, 64), (title + len / 2, 4)] {
                assert!(
                    given == title || frame_pages::meets(at, len),
                    "a place it lies in, {at:#x}+{len:#x}, is no place to shut"
                );
            }
            assert_eq!(frame_pages::given(given as u64 + 256, frame_pages::Way::Buffer), title as u64 + 256);
        }
        let filling =
            Filling { given, pieces, cursors: Default::default(), filled: Default::default(), expected: &expected, image };
        let done = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for thread in 0..THREADS {
                let (filling, done) = (&filling, &done);
                scope.spawn(move || {
                    filling.filled_by(thread);
                    done.fetch_add(1, SeqCst);
                });
            }
            while done.load(SeqCst) < THREADS {
                host.execute(&[]);
                fed_heap::cut(crate::host::started() + 1);
            }
        });
        let filled = filling.filled.each_ref().map(|filled| filled.load(SeqCst));
        let is_shut = on && !turns;
        if is_shut && image == ASTRAY_AT {
            let (from, to) = touched::HEAPS.range();
            assert!(from >= ALL.0 && to <= ALL.1 && to - from > ALL.1 - ALL.0 - 8192, "its own pages are shut");
            for n in 0..40 {
                let (title, len) = pieces[n % 2];
                let at = title + 8192 + WORD * seed.next(len / WORD - 8192);
                expected.put(at, at, 4 + WORD * seed.next(20), n as u32);
                let mut read = [0u8; 40];
                unsafe { std::ptr::copy_nonoverlapping(at as *const u8, read.as_mut_ptr(), read.len()) };
                assert_eq!(read, expected.bytes()[at - AT..][..40], "read astray at {at:#x}");
            }
            assert!(touched::HEAPS.touches().0.iter().all(|&n| n >= 40));
            leaves = !watched;
        }
        if !is_shut || image == ASTRAY_AT {
            let ours = pieces[1].0 + WORD * seed.next((filled[1] - 4100) / WORD);
            let runs = [(16, 48), (400, 420), (4096, 4100)];
            watch::our_write_in(ours, (16, 4100), runs.into_iter(), || {
                runs.into_iter().for_each(|(from, to)| expected.put(ours + from, ours + from, to - from, image << 8));
            });
        }
        if turns && on && image == ASTRAY_IN_TURNS {
            if std::env::var("COROQ_TURNS").is_ok_and(|turns| turns.ends_with(":1f")) {
                assert_eq!(structure_at(pieces[0].0 + 256), pieces[0].0 as u64 + 256, "the title's own address stays as it is");
                assert!(!repaired());
                assert_eq!(structure_at(given[0] + 256), pieces[0].0 as u64 + 256, "a program reads where the card has it");
            } else {
                let astray = pieces[0].0 + pieces[0].1 - 512;
                expected.put(astray, astray, 200, image);
                written(astray, 200, Event::WriteBack);
                told_astray = 1;
            }
            assert!(repaired());
            leaves = true;
        }
        for ((title, _), filled) in pieces.into_iter().zip(filled) {
            let mut read = vec![0u8; 300];
            let at = title + seed.next(filled - 300);
            assert!(crate::host::read_title(at as *const u8, &mut read));
            assert_eq!(read, expected.bytes()[at - AT..][..300], "the layer reads what the title wrote");
        }
        for (((title, len), given), filled) in pieces.into_iter().zip(given).zip(filled) {
            written(given, if given == title { filled } else { len / 2 }, Event::WriteBack);
        }
        let outside = ALL.1 + WORD * seed.next((AT + SIZE - ALL.1) / WORD - 4096);
        expected.put(outside, outside, 9_000, image);
        written(outside, 9_000, Event::WriteBack);
        queued |= fetched::queued();
        if let Some(constants) = constants {
            expected.put(constants + 4096 * image as usize, AT + 4096 * image as usize, 2048, image);
        }
        if image % 3 != 1 {
            the_card_holds(&format!("image {image}"));
        }
    }
    host.execute(&[]);
    the_card_holds("at the end");
    let expected_there = match (reached, turns, watched) {
        (false, ..) => 0,
        (true, true, _) => (0..IMAGES).filter(|&image| TURNS.on_at(image) && image != NEVER_DONE_AT).count() as u32,
        (true, false, true) => IMAGES - 1,
        (true, false, false) => ASTRAY_AT,
    };
    assert_eq!(in_the_card + too_late, expected_there);
    assert_eq!(queued, by_the_card, "what is beside them, copied by the card itself");
    assert_eq!((COUNTS[ASTRAY].load(Relaxed), COUNTS[LOST].load(Relaxed), found()), (told_astray, 0, 0));
    println!("heaps in the card: {in_the_card} images of {IMAGES}, {waited} pieces left for a copy not landed yet");
    if in_the_card == 0 {
        return;
    }
    line(1.0);
    if watched {
        let (title, given) = (pieces_of(IMAGES)[0].0, next(0, ALL, pieces_of(IMAGES))[0]);
        unsafe { ((given + 1024) as *mut u64).write_volatile(given as u64 + 64) };
        (0..PARTS).for_each(|_| written(given, WHOLE, Event::WriteBack));
        assert_eq!(found(), 1, "an address of the card's side, in what the title wrote there");
        unsafe { ((AT + SIZE - 64) as *mut u64).write_volatile(given as u64) };
        written(AT + SIZE - 128, 128, Event::WriteBack);
        assert_eq!(found(), 2, "and one more in its own memory");
        assert_eq!(shadow::find(given as u64, 64).expect("found").offset(given as u64), block.offset(title as u64));
        assert_eq!(COUNTS[LOST].load(Relaxed), 1);
        let by_itself = ByItself::new(host);
        for at in [0x48, 0x1_1000 + WORD, 0x8_0000] {
            let there = std::array::from_fn(|n| expected.word(title + at + 4 * n));
            assert_eq!(by_itself.read(structure_at(given + at)), Some(there), "{at:#x} into the piece, as the title wrote it");
            assert_eq!(by_itself.read(structure_at(title + at)), Some(there));
            assert_eq!(by_itself.read((given + at) as u64), None, "as it is, a program would read nothing there");
        }
        assert!(crate::host::idle(), "the card is there");
        assert!(!repaired(), "only told of while they are watched");
    }
}
