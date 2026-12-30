// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::UnsafeCell;
use std::sync::Once;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};
use std::time::Instant;

use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, EXCEPTION_SINGLE_STEP};
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
};
use windows_sys::Win32::System::Memory::{
    FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_NOACCESS,
    PAGE_READWRITE, UnmapViewOfFile, VirtualProtect, VirtualQuery,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use crate::memory::fed_heap::frame_pages::read_card;
use crate::memory::unified::GRAIN;

pub(super) const PAGE: usize = 4 << 10;
const AT_ONCE: usize = 8;
const ONE_INSTRUCTION: u32 = 1 << 8;
const WRITE: usize = 1;
const FIRST: usize = 16;
const MOST_CODE: usize = 256 << 20;
const WRITTEN: usize = 1 << 63;

struct Open {
    pages: [usize; AT_ONCE],
    count: usize,
    before: [[u8; PAGE]; AT_ONCE],
}

pub(super) struct Shut {
    from: AtomicUsize,
    to: AtomicUsize,
    card: AtomicUsize,
    beside: AtomicUsize,
    by: AtomicU32,
    open: UnsafeCell<Open>,
    touched: [AtomicU64; 2],
    ns: AtomicU64,
    first: [[AtomicUsize; 2]; FIRST],
    said: AtomicU64,
    title: AtomicUsize,
}

unsafe impl Sync for Shut {}

pub(super) static LASTING: Shut = Shut::new();
pub(super) static HEAPS: Shut = Shut::new();
static ALL: [&Shut; 2] = [&LASTING, &HEAPS];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Touch {
    pub(super) code: usize,
    pub(super) at: usize,
    pub(super) written: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    NotOurs,
    Again,
    OneInstruction,
}

fn protected(at: usize, len: usize, how: u32) -> bool {
    let mut was = 0;
    unsafe { VirtualProtect(at as *const _, len, how, &mut was) != 0 }
}

fn open_by_now(at: usize) -> bool {
    let mut there = MEMORY_BASIC_INFORMATION::default();
    let known = unsafe { VirtualQuery(at as *const _, &mut there, size_of_val(&there)) } != 0;
    known && there.Protect & PAGE_READWRITE != 0
}

fn seen_from_elsewhere(at: usize, len: usize) -> Option<usize> {
    let (section, offset) = crate::textures::views::title_pages::one_section(at, len)?;
    let skipped = offset % GRAIN as u64;
    let (first, len) = (offset - skipped, len + skipped as usize);
    let how = FILE_MAP_READ | FILE_MAP_WRITE;
    let view = unsafe { MapViewOfFile(section as *mut _, how, (first >> 32) as u32, first as u32, len) }.Value;
    (!view.is_null()).then(|| view as usize + skipped as usize)
}

fn seen_no_more(at: usize) {
    let view = MEMORY_MAPPED_VIEW_ADDRESS { Value: (at / GRAIN * GRAIN) as *mut _ };
    if unsafe { UnmapViewOfFile(view) } == 0 {
        tracing::warn!("the title's own memory seen from {at:#x} too stays mapped there");
    }
}

fn this_thread() -> u32 {
    unsafe { GetCurrentThreadId() }
}

unsafe fn changed_bytes_written(to: usize, now: &[u8; PAGE], was: &[u8; PAGE]) {
    for (n, (now, _)) in now.iter().zip(was).enumerate().filter(|(_, (now, was))| now != was) {
        unsafe { ((to + n) as *mut u8).write_volatile(*now) };
    }
}

impl Shut {
    const fn new() -> Shut {
        Shut {
            from: AtomicUsize::new(0),
            to: AtomicUsize::new(0),
            card: AtomicUsize::new(0),
            beside: AtomicUsize::new(0),
            by: AtomicU32::new(0),
            open: UnsafeCell::new(Open { pages: [0; AT_ONCE], count: 0, before: [[0; PAGE]; AT_ONCE] }),
            touched: [const { AtomicU64::new(0) }; 2],
            ns: AtomicU64::new(0),
            first: [const { [const { AtomicUsize::new(0) }; 2] }; FIRST],
            said: AtomicU64::new(0),
            title: AtomicUsize::new(0),
        }
    }

    pub(super) fn shut(&self, (begin, end): (usize, usize), card: usize, title: usize) -> Option<(usize, usize)> {
        let (from, to) = (begin.next_multiple_of(PAGE), end / PAGE * PAGE);
        if from >= to || self.range() != (0, 0) {
            return None;
        }
        let beside = seen_from_elsewhere(from, to - from)?;
        handled();
        self.beside.store(beside, Relaxed);
        self.title.store(title, Relaxed);
        self.card.store(card + (from - begin), Relaxed);
        self.from.store(from, Relaxed);
        self.to.store(to, Release);
        if protected(from, to - from, PAGE_NOACCESS) {
            return Some((from, to));
        }
        self.opened(false);
        None
    }

    pub(super) fn opened(&self, as_the_card_has_it: bool) {
        let (from, to) = self.range();
        if from < to {
            self.taken();
            if as_the_card_has_it {
                unsafe { read_card(self.card.load(Relaxed), self.beside.load(Relaxed) as *mut u8, to - from) };
            }
            protected(from, to - from, PAGE_READWRITE);
            self.to.store(0, Release);
            self.from.store(0, Relaxed);
            seen_no_more(self.beside.swap(0, Relaxed));
            self.left();
        }
    }

    pub(super) fn range(&self) -> (usize, usize) {
        let to = self.to.load(Acquire);
        (self.from.load(Relaxed), to)
    }

    pub(super) fn touches(&self) -> ([u64; 2], u64) {
        (self.touched.each_ref().map(|n| n.load(Acquire)), self.ns.load(Relaxed))
    }

    pub(super) fn first(&self, n: usize) -> Option<Touch> {
        let [code, at] = self.first.get(n)?.each_ref().map(|word| word.load(Relaxed));
        Some(Touch { code, at: at & !WRITTEN, written: at & WRITTEN != 0 })
    }

    pub(super) fn new_touches_said(&self, what: &str, switch: &str) -> bool {
        let now: u64 = self.touches().0.iter().sum();
        let said = self.said.swap(now, Relaxed);
        let title = self.title.load(Relaxed);
        for touch in (said..now.min(FIRST as u64)).filter_map(|n| self.first(n as usize)) {
            let code = match touch.code.checked_sub(title) {
                Some(within) if title != 0 && within < MOST_CODE => format!("title+{within:#x}"),
                _ => format!("{:#x}", touch.code),
            };
            tracing::warn!(
                "{what}: {code} {} {:#x}, in the title's own memory; it was given the card's ({switch}; the first {FIRST} are \
                 said)",
                if touch.written { "wrote" } else { "read" },
                touch.at
            );
        }
        said != now
    }

    fn other_sides(&self, page: usize) -> [usize; 2] {
        let within = page - self.from.load(Relaxed);
        [&self.card, &self.beside].map(|side| side.load(Relaxed) + within)
    }

    fn taken(&self) {
        let me = this_thread();
        while self.by.load(Relaxed) != me && self.by.compare_exchange(0, me, Acquire, Relaxed).is_err() {
            std::thread::yield_now();
        }
    }

    fn left(&self) {
        self.by.store(0, Release);
    }

    fn touched(&self, touch: Touch) -> Answer {
        let inside = |(from, to): (usize, usize)| (from..to).contains(&touch.at);
        if !inside(self.range()) {
            return Answer::NotOurs;
        }
        let began = Instant::now();
        self.taken();
        let open = unsafe { &mut *self.open.get() };
        let page = touch.at / PAGE * PAGE;
        if !inside(self.range()) || open.pages[..open.count].contains(&page) {
            self.shut_again();
            self.left();
            return Answer::Again;
        }
        if open.count == AT_ONCE {
            self.shut_again();
        }
        let before = &mut open.before[open.count];
        let [card, beside] = self.other_sides(page);
        unsafe {
            read_card(card, before.as_mut_ptr(), PAGE);
            std::ptr::copy_nonoverlapping(before.as_ptr(), beside as *mut u8, PAGE);
        }
        if !protected(page, PAGE, PAGE_READWRITE) {
            self.shut_again();
            self.left();
            return Answer::NotOurs;
        }
        open.pages[open.count] = page;
        open.count += 1;
        let so_far: u64 = self.touched.iter().map(|n| n.load(Relaxed)).sum();
        if let Some([code, at]) = self.first.get(so_far as usize) {
            code.store(touch.code, Relaxed);
            at.store(touch.at | if touch.written { WRITTEN } else { 0 }, Relaxed);
        }
        self.ns.fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
        self.touched[usize::from(touch.written)].fetch_add(1, Release);
        Answer::OneInstruction
    }

    fn stepped(&self) -> bool {
        if self.by.load(Relaxed) != this_thread() {
            return false;
        }
        let began = Instant::now();
        self.shut_again();
        self.ns.fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
        self.left();
        true
    }

    fn shut_again(&self) {
        let open = unsafe { &mut *self.open.get() };
        for (&page, before) in open.pages[..open.count].iter().zip(&open.before) {
            protected(page, PAGE, PAGE_NOACCESS);
            let [card, beside] = self.other_sides(page);
            unsafe { changed_bytes_written(card, &*(beside as *const [u8; PAGE]), before) };
        }
        open.count = 0;
        unsafe { std::arch::x86_64::_mm_sfence() };
    }
}

unsafe extern "system" fn on_touch(info: *mut EXCEPTION_POINTERS) -> i32 {
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
    let how = record.ExceptionInformation[0];
    match record.ExceptionCode {
        EXCEPTION_ACCESS_VIOLATION if record.NumberParameters >= 2 && how <= WRITE => {
            let touch = Touch { code: context.Rip as usize, at: record.ExceptionInformation[1], written: how == WRITE };
            let answers = ALL.iter().map(|shut| shut.touched(touch));
            match answers.into_iter().find(|answer| *answer != Answer::NotOurs).unwrap_or(Answer::NotOurs) {
                Answer::NotOurs if !open_by_now(touch.at) => return EXCEPTION_CONTINUE_SEARCH,
                Answer::NotOurs | Answer::Again => {}
                Answer::OneInstruction => context.EFlags |= ONE_INSTRUCTION,
            }
            EXCEPTION_CONTINUE_EXECUTION
        }
        EXCEPTION_SINGLE_STEP if ALL.iter().fold(false, |any, shut| shut.stepped() | any) => {
            context.EFlags &= !ONE_INSTRUCTION;
            EXCEPTION_CONTINUE_EXECUTION
        }
        _ => EXCEPTION_CONTINUE_SEARCH,
    }
}

fn handled() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let (from, mut to) = (0u8, 0u8);
        crate::memory::safe_copy::copy_known(&from, &mut to, 1);
        unsafe { AddVectoredExceptionHandler(1, Some(on_touch)) };
    });
}
