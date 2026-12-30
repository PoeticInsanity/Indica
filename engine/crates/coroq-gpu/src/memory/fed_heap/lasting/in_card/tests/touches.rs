// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::asm;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_FREE, MEM_MAPPED, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_NOACCESS, PAGE_READWRITE, VirtualAlloc,
    VirtualQuery,
};

use super::super::super::tests::View;
use crate::memory::fed_heap::touched::{LASTING as SHUT, PAGE, Touch};
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

const PAGES: usize = 24;
const LEN: usize = PAGES * PAGE;
const BEFORE: usize = 3 * PAGE;
const BEGINS: usize = 128;
const ENDS: usize = LEN - 64;

fn memory() -> usize {
    let at = unsafe { VirtualAlloc(std::ptr::null(), LEN, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) };
    assert!(!at.is_null());
    at as usize
}

fn protection(at: usize) -> u32 {
    let mut m = MEMORY_BASIC_INFORMATION::default();
    assert_ne!(unsafe { VirtualQuery(at as *const _, &mut m, size_of_val(&m)) }, 0);
    m.Protect
}

fn views() -> usize {
    let (mut views, mut at, mut m) = (0, 0usize, MEMORY_BASIC_INFORMATION::default());
    while unsafe { VirtualQuery(at as *const _, &mut m, size_of_val(&m)) } != 0 {
        views += usize::from(m.State != MEM_FREE && m.Type == MEM_MAPPED && m.AllocationBase == m.BaseAddress);
        at = m.BaseAddress as usize + m.RegionSize;
    }
    views
}

struct Seed(u32);

impl Seed {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x9E37_79B9).wrapping_add(0x7F4A_7C15).rotate_left(13);
        self.0 as usize % below
    }
}

unsafe fn moved_byte_by_byte(from: usize, to: usize, len: usize) {
    unsafe { asm!("rep movsb", inout("rsi") from => _, inout("rdi") to => _, inout("rcx") len => _, options(nostack)) };
}

unsafe fn gathered(at: usize, places: [i32; 8]) -> [u32; 8] {
    use std::arch::x86_64::{__m256i, _mm256_i32gather_epi32, _mm256_loadu_si256, _mm256_storeu_si256};
    let mut read = [0u32; 8];
    unsafe {
        let places = _mm256_loadu_si256(places.as_ptr().cast::<__m256i>());
        _mm256_storeu_si256(read.as_mut_ptr().cast(), _mm256_i32gather_epi32::<1>(at as *const i32, places));
    }
    read
}

#[test]
fn whatever_touches_the_titles_own_memory_reads_and_writes_the_cards() {
    const NAME: &str = "whatever_touches_the_titles_own_memory_reads_and_writes_the_cards";
    if !is_the_child() {
        let output = a_process_for(module_path!(), NAME, true).output().expect("the test in a process of its own");
        let [said, wrong] = [&output.stdout, &output.stderr].map(|text| String::from_utf8_lossy(text).into_owned());
        assert!(output.status.success() && said.contains("1 passed"), "{said}\n{wrong}");
        said.lines().filter(|line| line.contains("touches")).for_each(|line| println!("{line}"));
        return;
    }
    let view = View::new(LEN + BEFORE, 0);
    let (title, card) = (view.at + BEFORE, memory());
    assert_eq!(SHUT.shut((title + BEGINS, title + ENDS), card + BEGINS, 0), None, "memory that cannot be seen from elsewhere");
    crate::textures::views::title_pages::title_memory_view(view.at, LEN + BEFORE, view.section as usize, 0);
    let bytes = |at: usize, len: usize| unsafe { std::slice::from_raw_parts_mut(at as *mut u8, len) };
    let mut seed = Seed(5);
    bytes(card, LEN).iter_mut().for_each(|byte| *byte = seed.next(256) as u8);
    let mut expected = bytes(card, LEN).to_vec();
    let shut = SHUT.shut((title + BEGINS, title + ENDS), card + BEGINS, 0).expect("shut");
    assert_eq!(shut, (title + PAGE, title + LEN - PAGE));
    assert_eq!(SHUT.shut((title + BEGINS, title + ENDS), card + BEGINS, 0), None, "once");
    let all_shut = || (1..PAGES - 1).all(|page| protection(title + page * PAGE) == PAGE_NOACCESS);
    assert!(all_shut() && [0, PAGES - 1].iter().all(|page| protection(title + page * PAGE) == PAGE_READWRITE));

    let first = title + 3 * PAGE + 40;
    assert_eq!(unsafe { (first as *const u64).read_volatile() }.to_le_bytes(), expected[3 * PAGE + 40..][..8]);
    unsafe { (first as *mut u16).write_volatile(0xBEEF) };
    expected[3 * PAGE + 40..][..2].copy_from_slice(&0xBEEFu16.to_le_bytes());
    assert_eq!(SHUT.touches().0, [1, 1]);
    let said = [SHUT.first(0), SHUT.first(1)].map(|touch| touch.map(|Touch { at, written, .. }| (at, written)));
    assert_eq!(said, [Some((first, false)), Some((first, true))]);
    assert!(SHUT.first(0).is_some_and(|touch| touch.code != 0) && all_shut());

    let inside = |seed: &mut Seed, len: usize| PAGE + seed.next((PAGES - 2) * PAGE - len + 1);
    for turn in 0..900 {
        let len = [1, 2, 4, 8, 16, 32, 300, 9000][turn % 8];
        let at = inside(&mut seed, len);
        match seed.next(4) {
            0 => {
                let written: Vec<u8> = (0..len).map(|_| seed.next(256) as u8).collect();
                unsafe { std::ptr::copy_nonoverlapping(written.as_ptr(), (title + at) as *mut u8, len) };
                expected[at..at + len].copy_from_slice(&written);
            }
            1 => {
                let mut read = vec![0u8; len];
                unsafe { std::ptr::copy_nonoverlapping((title + at) as *const u8, read.as_mut_ptr(), len) };
                assert!(read == expected[at..at + len], "turn {turn}: {len} bytes read at {at:#x}");
            }
            2 => {
                bytes(card + at, len).fill(turn as u8);
                expected[at..at + len].fill(turn as u8);
            }
            _ => {
                let len = len.min(40);
                let to = inside(&mut seed, len);
                if at.abs_diff(to) >= len {
                    unsafe { moved_byte_by_byte(title + at, title + to, len) };
                    expected.copy_within(at..at + len, to);
                }
            }
        }
        assert!(bytes(card, LEN) == expected, "turn {turn}: {len} bytes at {at:#x}");
    }
    assert!(all_shut());

    for turn in 0..40 {
        let places: [i32; 8] =
            std::array::from_fn(|n| ((1 + (turn * 3 + n * 5) % (PAGES - 2)) * PAGE + 4 * seed.next(1000) + 2) as i32);
        let read = unsafe { gathered(title, places) };
        let there = places.map(|at| u32::from_le_bytes(expected[at as usize..][..4].try_into().expect("a word")));
        assert_eq!(read, there, "from eight pages at once");
    }

    let shared = 5 * PAGE + 64;
    bytes(card + shared, 4).fill(0);
    std::thread::scope(|threads| {
        for thread in 0..6usize {
            threads.spawn(move || {
                for turn in 0..200usize {
                    unsafe { &*((title + shared) as *const AtomicU32) }.fetch_add(1, Relaxed);
                    let own = title + 6 * PAGE + 4 * thread + 64 * turn;
                    unsafe { (own as *mut u32).write_volatile((thread << 16 | turn) as u32) };
                    assert_eq!(unsafe { (own as *const u32).read_volatile() }, (thread << 16 | turn) as u32);
                }
            });
        }
    });
    assert_eq!(bytes(card + shared, 4), 1200u32.to_le_bytes(), "one at a time");
    expected[shared..shared + 4].copy_from_slice(&1200u32.to_le_bytes());
    for (thread, turn) in (0..6).flat_map(|thread| (0..200).map(move |turn| (thread, turn))) {
        let at = 6 * PAGE + 4 * thread + 64 * turn;
        expected[at..at + 4].copy_from_slice(&((thread << 16 | turn) as u32).to_le_bytes());
    }
    assert!(bytes(card, LEN) == expected && all_shut());

    let ([read, written], ns) = SHUT.touches();
    println!("touches: {read} read and {written} written, {:.1} us each", ns as f64 / 1e3 / (read + written) as f64);
    SHUT.opened(true);
    assert!((0..PAGES).all(|page| protection(title + page * PAGE) == PAGE_READWRITE));
    assert!(bytes(title + PAGE, (PAGES - 2) * PAGE) == &expected[PAGE..LEN - PAGE], "the title's own memory again");
    assert_eq!((SHUT.touches().0, SHUT.range()), ([read, written], (0, 0)));

    let before = views();
    for turn in 0..40u8 {
        assert_eq!(SHUT.shut((title, title + LEN), card, 0), Some((title, title + LEN)));
        assert_eq!(views(), before + 1, "seen from elsewhere while it is shut");
        unsafe { ((title + 9) as *mut u8).write_volatile(turn) };
        assert_eq!(bytes(card + 9, 1), [turn]);
        SHUT.opened(turn % 2 == 0);
        assert_eq!((views(), SHUT.range()), (before, (0, 0)), "turn {turn}: and no more once it is open");
    }
    assert!(bytes(title, LEN) == bytes(card, LEN));
}
