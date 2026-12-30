// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod heap;
mod items;

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering::SeqCst};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFileEx, PAGE_READWRITE, UnmapViewOfFile,
};

use super::*;

pub(in super::super) struct View {
    pub(in super::super) section: HANDLE,
    pub(in super::super) at: usize,
}

impl View {
    pub(in super::super) fn new(len: usize, at: usize) -> View {
        let sizes = ((len as u64 >> 32) as u32, len as u32);
        let section = unsafe {
            CreateFileMappingW(INVALID_HANDLE_VALUE, std::ptr::null(), PAGE_READWRITE, sizes.0, sizes.1, std::ptr::null())
        };
        View::of(section, len, at)
    }

    pub(in super::super) fn of(section: HANDLE, len: usize, at: usize) -> View {
        assert!(!section.is_null());
        let there = unsafe { MapViewOfFileEx(section, FILE_MAP_ALL_ACCESS, 0, 0, len, at as *const _) }.Value as usize;
        assert!(there != 0 && (at == 0 || there == at));
        View { section, at: there }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.at as *mut _ });
            CloseHandle(self.section);
        }
    }
}

struct Title {
    view: RefCell<Option<View>>,
    range: (usize, usize),
    buffer: Cell<Card>,
    card: RefCell<Vec<u8>>,
    lost: Cell<bool>,
}

struct Told {
    whole: bool,
    doubted: u64,
    pieces: Vec<(usize, usize)>,
    bytes: u64,
}

impl Title {
    fn new(pages: usize) -> Title {
        Title::between(0, pages * PAGE)
    }

    fn between(from: usize, to: usize) -> Title {
        Title::in_view(View::new(to, 0), from, to)
    }

    fn in_view(view: View, from: usize, to: usize) -> Title {
        let range = (view.at + from, view.at + to);
        Title {
            view: RefCell::new(Some(view)),
            range,
            buffer: Cell::new((1, 0)),
            card: RefCell::new(vec![0; to - from]),
            lost: Cell::new(false),
        }
    }

    fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.range.0 as *const u8, self.range.1 - self.range.0) }
    }

    fn write(&self, at: usize, bytes: &[u8]) {
        assert!(at + bytes.len() <= self.range.1 - self.range.0);
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), (self.range.0 + at) as *mut u8, bytes.len()) };
    }

    fn announced(&self, known: &mut Known, doubts: &Doubts) -> Told {
        let whole = known.begin(doubts, self.range, self.buffer.get());
        let doubted = known.compare(doubts, whole);
        let bytes = known.send(|from, to, held| {
            assert!(!held.none() && self.range.0 <= from && from < to && to <= self.range.1);
            if !self.lost.get() {
                held.take(from, unsafe { self.card.borrow_mut().as_mut_ptr().add(from - self.range.0) }, to - from);
            }
        });
        Told { whole, doubted, pieces: known.pieces.clone(), bytes }
    }

    fn sent_apart(&self, doubts: &Doubts, at: usize, len: usize) {
        let _apart = doubts.sent_apart(self.range.0 + at, self.range.0 + at + len).expect("it lies there");
        self.card.borrow_mut()[at..at + len].copy_from_slice(&self.bytes()[at..at + len]);
    }

    fn alike(&self) -> bool {
        self.card.borrow().as_slice() == self.bytes()
    }

    fn pages(&self, known: &Known, told: &Told) -> usize {
        (0..known.pages()).filter(|&page| told.pieces.iter().any(|&(from, to)| (from..to).contains(&known.page(page)))).count()
    }
}

struct Seed(u32);

impl Seed {
    fn next(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as usize % most
    }
}

#[test]
fn it_is_on_unless_its_switch_says_no() {
    assert!(["0", " off ", "FALSE", "no"].into_iter().all(|value| asked_in(Some(value)) == Asked::No));
    assert!([None, Some(""), Some("1"), Some("on"), Some("3")].into_iter().all(|value| asked_in(value) == Asked::Changed));
    assert_eq!(asked_in(Some("2")), Asked::Checked);
}

#[test]
fn one_byte_otherwise_is_seen_at_any_place() {
    for len in [0, 1, 7, 8, 9, 31, 32, 33, 64, 100, 4096] {
        let title: Vec<u8> = (0..len).map(|at| (at * 31) as u8).collect();
        assert!(alike(&title, &title.clone()), "{len}");
        for at in 0..len {
            let mut held = title.clone();
            held[at] ^= 1 << (at % 8);
            assert!(!alike(&title, &held), "{at} of {len}");
        }
    }
}

#[test]
fn only_what_is_otherwise_goes_up_and_the_card_holds_what_was_announced() {
    for (from, to) in [(0, 300 * PAGE), (100, 300 * PAGE - 7), (PAGE - 1, 17 * PAGE + 1)] {
        let title = Title::between(from, to);
        let (mut known, doubts, len) = (Known::new(), Doubts::new(), to - from);
        title.write(0, &vec![5; len]);
        for time in ["at first", "once more"] {
            let told = title.announced(&mut known, &doubts);
            assert!(told.whole && told.pieces == [title.range] && title.alike(), "all of it {time}");
        }
        let told = title.announced(&mut known, &doubts);
        assert!(!told.whole && told.pieces.is_empty(), "nothing written, nothing sent");
        let mut seed = Seed(0x9E37_79B9);
        for frame in 0..200usize {
            for _ in 0..seed.next(9) {
                let len = 1 + seed.next(3 * PAGE);
                title.write(seed.next(title.bytes().len() - len), &vec![frame as u8 ^ seed.next(256) as u8; len]);
            }
            let told = title.announced(&mut known, &doubts);
            assert!(title.alike(), "frame {frame}");
            assert_eq!((told.whole, told.doubted), (false, 0));
            assert!(told.bytes <= 9 * 4 * PAGE as u64, "frame {frame}: {} bytes", told.bytes);
        }
    }
}

#[test]
fn pages_side_by_side_go_up_as_one_piece() {
    let title = Title::new(64);
    let (mut known, doubts) = (Known::new(), Doubts::new());
    (0..2).for_each(|_| _ = title.announced(&mut known, &doubts));
    [3, 4, 5, 15, 16, 63].into_iter().for_each(|page| title.write(page * PAGE + 9, &[1]));
    let pieces = title.announced(&mut known, &doubts).pieces;
    let pages: Vec<_> = pieces.iter().map(|&(from, to)| ((from - title.range.0) / PAGE, (to - title.range.0) / PAGE)).collect();
    assert_eq!(pages, [(3, 6), (15, 17), (63, 64)]);
}

#[test]
fn what_did_not_reach_the_card_goes_up_again() {
    let title = Title::new(40);
    let (mut known, doubts) = (Known::new(), Doubts::new());
    (0..2).for_each(|_| _ = title.announced(&mut known, &doubts));
    title.write(3 * PAGE, &[1; 9]);
    title.sent_apart(&doubts, 20 * PAGE, 8);
    title.lost.set(true);
    for _ in 0..3 {
        let told = title.announced(&mut known, &doubts);
        told.pieces.iter().for_each(|&(from, to)| doubts.raise(from, to));
        assert_eq!(title.pages(&known, &told), 2, "the page written and the one in doubt");
        assert!(!title.alike());
    }
    title.lost.set(false);
    assert_eq!(title.announced(&mut known, &doubts).pieces.len(), 2);
    assert!(title.alike());
    assert_eq!(title.announced(&mut known, &doubts).pieces.len(), 0);
}

#[test]
fn another_buffer_on_the_card_is_given_all_of_it() {
    let title = Title::new(40);
    let (mut known, doubts) = (Known::new(), Doubts::new());
    title.write(0, &vec![7; 40 * PAGE]);
    (0..4).for_each(|_| _ = title.announced(&mut known, &doubts));
    for card in [(2, 0), (2, 0x7000), (1, 0)] {
        title.card.borrow_mut().fill(0);
        title.buffer.set(card);
        for whole in [true, true, false] {
            assert_eq!(title.announced(&mut known, &doubts).whole, whole, "{card:?}");
            assert!(title.alike());
        }
    }
}

#[test]
fn another_place_goes_up_whole() {
    let (one, other) = (Title::new(20), Title::new(24));
    let (mut known, doubts) = (Known::new(), Doubts::new());
    for turn in 0..3u8 {
        for title in [&one, &other] {
            title.write(PAGE * usize::from(turn), &[4 + turn; 5]);
            for whole in [true, true, false] {
                assert_eq!(title.announced(&mut known, &doubts).whole, whole);
                assert!(title.alike(), "turn {turn}");
            }
            assert_eq!(known.held.capacity(), title.bytes().len(), "the copy of the former place is let go");
        }
    }
}

#[test]
fn other_memory_at_the_same_place_goes_up_though_nothing_was_written() {
    const AT: usize = 0x5A5A_0000_0000;
    const LEN: usize = 64 * PAGE;
    let title = Title::in_view(View::new(LEN, AT), 0, LEN);
    let (mut known, doubts) = (Known::new(), Doubts::new());
    title.write(0, &[3; LEN]);
    (0..3).for_each(|_| _ = title.announced(&mut known, &doubts));
    for turn in 0..3 {
        title.view.borrow_mut().take();
        title.view.replace(Some(View::new(LEN, AT)));
        title.write(0, &[3; LEN]);
        title.write((10 + turn) * PAGE, &[9; 2 * PAGE]);
        let told = title.announced(&mut known, &doubts);
        assert!((1..=3).contains(&title.pages(&known, &told)) && title.alike(), "load {turn}");
    }
}

#[test]
fn what_went_up_by_itself_goes_up_again_though_the_title_put_the_old_bytes_back() {
    let title = Title::new(16);
    let (mut known, doubts) = (Known::new(), Doubts::new());
    title.write(0, &vec![1; 16 * PAGE]);
    (0..2).for_each(|_| _ = title.announced(&mut known, &doubts));
    title.write(5 * PAGE + 64, &[2; 64]);
    title.sent_apart(&doubts, 5 * PAGE + 64, 64);
    title.write(5 * PAGE + 64, &[1; 64]);
    assert!(!title.alike());
    let told = title.announced(&mut known, &doubts);
    assert_eq!((title.pages(&known, &told), told.doubted), (1, 1));
    assert!(title.alike());
    assert!(title.announced(&mut known, &doubts).pieces.is_empty());
}

#[test]
fn what_is_still_going_up_by_itself_goes_up_again_the_next_time_too() {
    let title = Title::new(16);
    let (mut known, doubts) = (Known::new(), Doubts::new());
    (0..2).for_each(|_| _ = title.announced(&mut known, &doubts));
    let at = title.range.0 + 7 * PAGE;
    let apart = doubts.sent_apart(at, at + 8);
    assert_eq!(title.announced(&mut known, &doubts).pieces.len(), 1);
    title.card.borrow_mut()[7 * PAGE] = 9;
    drop(apart);
    assert!(!title.alike());
    assert_eq!(title.announced(&mut known, &doubts).pieces.len(), 1);
    assert!(title.alike());
    assert!(title.announced(&mut known, &doubts).pieces.is_empty());
}

#[test]
fn the_card_is_read_back_a_few_pages_at_a_time() {
    let title = Title::new(40);
    let (mut known, doubts) = (Known::new(), Doubts::new());
    title.write(0, &vec![5; 40 * PAGE]);
    let card = |from: usize, into: &mut [u8]| into.copy_from_slice(&title.card.borrow()[from - title.range.0..][..into.len()]);
    assert_eq!(known.look(&doubts, |_, _| true, card), Looked::default(), "nothing went up yet");
    title.announced(&mut known, &doubts);
    assert_eq!(known.look(&doubts, |_, _| true, card).later, LOOKS as u64, "once it went up twice");
    title.announced(&mut known, &doubts);
    let mut all = |doubts: &Doubts, landed: &dyn Fn(usize, usize) -> bool| {
        (0..40usize.div_ceil(LOOKS)).fold(Looked::default(), |mut sum, _| {
            let looked = known.look(doubts, landed, card);
            sum.pages += looked.pages;
            sum.later += looked.later;
            sum.otherwise.extend(looked.otherwise);
            sum
        })
    };
    let page = |n: usize| (title.range.0 + n * PAGE, title.range.0 + (n + 1) * PAGE);
    assert_eq!(all(&doubts, &|_, _| true), Looked { pages: 40, later: 0, otherwise: Vec::new() });
    [9, 21, 30].into_iter().for_each(|n| title.card.borrow_mut()[n * PAGE + n] ^= 1);
    title.write(35 * PAGE, &[1]);
    let mut looked = all(&doubts, &|_, _| true);
    looked.otherwise.sort_unstable();
    assert_eq!(looked, Looked { pages: 40, later: 0, otherwise: [9, 21, 30].map(page).to_vec() }, "what went up, not the title's");
    doubts.raise(page(21).0, page(21).1);
    let mut looked = all(&doubts, &|from, _| from != page(30).0);
    looked.otherwise.sort_unstable();
    assert_eq!(looked, Looked { pages: 38, later: 2, otherwise: vec![page(9)] });
}

#[test]
fn whatever_many_threads_write_and_send_the_card_ends_alike() {
    const PAGES: usize = 80;
    let (view, doubts) = (View::new(PAGES * PAGE, 0), Doubts::new());
    let (at, range) = (view.at, (view.at, view.at + PAGES * PAGE));
    let card: Vec<AtomicU8> = (0..PAGES * PAGE).map(|_| AtomicU8::new(0)).collect();
    let locks: Vec<Mutex<()>> = (0..PAGES).map(|_| Mutex::new(())).collect();
    let put = |from: usize, bytes: &[u8]| bytes.iter().zip(&card[from - at..]).for_each(|(byte, there)| there.store(*byte, Relaxed));
    let mut known = Known::new();
    let mut told = |doubts: &Doubts| {
        let whole = known.begin(doubts, range, (1, 0));
        known.compare(doubts, whole);
        known.send(|from, to, held| {
            for from in (from..to).step_by(PAGE) {
                let _order = locks[(from - at) / PAGE].lock().expect("no writer failed");
                let mut bytes = [0u8; PAGE];
                held.take(from, bytes.as_mut_ptr(), PAGE);
                put(from, &bytes);
            }
        });
    };
    let word = |page: usize, k: usize| unsafe { &*((at + page * PAGE + 64 * k) as *const AtomicU8) };
    (0..2).for_each(|_| told(&doubts));
    for round in 0..300u32 {
        let stop = AtomicBool::new(false);
        std::thread::scope(|threads| {
            for k in 0..3usize {
                let (stop, doubts, locks) = (&stop, &doubts, &locks);
                threads.spawn(move || {
                    let mut seed = Seed(round * 7 + k as u32);
                    while !stop.load(Relaxed) {
                        let page = seed.next(3) * 31 + k;
                        word(page, k).store(1, SeqCst);
                        let from = at + page * PAGE + 64 * k;
                        {
                            let _order = locks[page].lock().expect("no writer failed");
                            let _apart = doubts.sent_apart(from, from + 64).expect("it lies there");
                            let mut bytes = [0u8; 64];
                            super::super::taken(from, bytes.as_mut_ptr(), 64);
                            put(from, &bytes);
                        }
                        word(page, k).store(0, SeqCst);
                    }
                });
            }
            (0..5).for_each(|_| told(&doubts));
            stop.store(true, Relaxed);
        });
        told(&doubts);
        let title = unsafe { std::slice::from_raw_parts(at as *const u8, PAGES * PAGE) };
        let otherwise: Vec<usize> = (0..PAGES * PAGE).filter(|&k| card[k].load(Relaxed) != title[k]).collect();
        assert!(otherwise.is_empty(), "round {round}: {otherwise:?}");
    }
}
