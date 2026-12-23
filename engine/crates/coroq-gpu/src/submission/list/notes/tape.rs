// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::mem::MaybeUninit;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Acquire, Ordering::Release};

use crate::device::object::This;

const PAGE: usize = 16 << 10;
const EDGE: usize = 64;
const ROOM: usize = PAGE - EDGE;
const WORD: usize = 8;
const PAGES_KEPT: usize = 1024;

pub(super) type Play = unsafe fn(This, *const u8) -> usize;

const _: () = assert!(size_of::<Option<Play>>() == WORD);

#[repr(C, align(64))]
struct Page {
    next: *mut Page,
    _edge: [u8; EDGE - WORD],
    notes: [MaybeUninit<u64>; ROOM / WORD],
}

const _: () = assert!(size_of::<Page>() == PAGE);

struct Blank(*mut Page);

unsafe impl Send for Blank {}

static BLANK: Mutex<Vec<Blank>> = Mutex::new(Vec::new());

impl Page {
    fn taken() -> *mut Page {
        let blank = BLANK.lock().unwrap_or_else(|e| e.into_inner()).pop();
        blank.map_or_else(|| Box::into_raw(Box::<Page>::new_uninit()).cast(), |page| page.0)
    }

    fn give_back(page: *mut Page) {
        let mut blank = BLANK.lock().unwrap_or_else(|e| e.into_inner());
        if blank.len() < PAGES_KEPT {
            blank.push(Blank(page));
            return;
        }
        drop(blank);
        drop(unsafe { Box::from_raw(page.cast::<MaybeUninit<Page>>()) });
    }

    unsafe fn at(page: *mut Page, byte: usize) -> *mut u8 {
        unsafe { (&raw mut (*page).notes).cast::<u8>().add(byte) }
    }
}

const fn rounded(bytes: usize) -> usize {
    bytes.next_multiple_of(WORD)
}

pub(super) const fn one<A>() -> usize {
    rounded(size_of::<A>())
}

pub(super) fn all<T>(items: *const T, count: u32) -> usize {
    if items.is_null() { 0 } else { (count as usize).saturating_mul(size_of::<T>()).min(PAGE).next_multiple_of(WORD) }
}

#[repr(align(64))]
pub(super) struct Writer {
    page: Cell<*mut Page>,
    at: Cell<usize>,
    before: Cell<u64>,
    written: AtomicU64,
}

#[repr(align(64))]
pub(super) struct Reader {
    page: Cell<*mut Page>,
    at: Cell<usize>,
    before: Cell<u64>,
    played: AtomicU64,
}

pub(super) struct Long<'a> {
    tape: &'a Tape,
    note: *mut u8,
    bytes: usize,
    kept: usize,
}

pub(super) struct Tape {
    writer: Writer,
    reader: Reader,
}

impl Tape {
    pub(super) const fn new() -> Self {
        Tape {
            writer: Writer {
                page: Cell::new(std::ptr::null_mut()),
                at: Cell::new(0),
                before: Cell::new(0),
                written: AtomicU64::new(0),
            },
            reader: Reader {
                page: Cell::new(std::ptr::null_mut()),
                at: Cell::new(0),
                before: Cell::new(0),
                played: AtomicU64::new(0),
            },
        }
    }

    pub(super) fn owes(&self) -> bool {
        let written = self.written();
        self.played() != written
    }

    pub(super) fn written(&self) -> u64 {
        self.writer.written.load(Acquire)
    }

    pub(super) fn played(&self) -> u64 {
        self.reader.played.load(Acquire)
    }

    pub(super) fn begin(&self) {
        self.end();
        let page = Page::taken();
        let from = self.written();
        self.writer.page.set(page);
        self.writer.at.set(0);
        self.writer.before.set(from);
        self.reader.page.set(page);
        self.reader.at.set(0);
        self.reader.before.set(from);
    }

    pub(super) fn end(&self) {
        let page = self.reader.page.replace(std::ptr::null_mut());
        if !page.is_null() {
            Page::give_back(page);
        }
    }

    fn room(&self, bytes: usize) -> *mut u8 {
        let writer = &self.writer;
        if writer.at.get() + bytes + WORD > ROOM {
            let next = Page::taken();
            let page = writer.page.replace(next);
            unsafe {
                (*page).next = next;
                Page::at(page, writer.at.get()).cast::<Option<Play>>().write(None);
            }
            writer.before.set(writer.before.get() + ROOM as u64);
            writer.at.set(0);
        }
        unsafe { Page::at(writer.page.get(), writer.at.get()) }
    }

    fn wrote(&self, bytes: usize) {
        let writer = &self.writer;
        writer.at.set(writer.at.get() + bytes);
        writer.written.store(writer.before.get() + writer.at.get() as u64, Release);
    }

    pub(super) fn write<A: Copy>(&self, play: Play, args: A) {
        const { assert!(align_of::<A>() <= WORD && one::<A>() + 2 * WORD <= ROOM) };
        let bytes = WORD + one::<A>();
        let note = self.room(bytes);
        unsafe {
            note.cast::<Option<Play>>().write(Some(play));
            note.add(WORD).cast::<A>().write(args);
        }
        self.wrote(bytes);
    }

    pub(super) fn long<A: Copy>(&self, kept: usize) -> Option<Long<'_>> {
        const { assert!(align_of::<A>() <= WORD) };
        let head = 2 * WORD + one::<A>();
        let bytes = head + kept;
        (bytes + WORD <= ROOM).then(|| Long { tape: self, note: self.room(bytes), bytes, kept: head })
    }

    pub(super) unsafe fn play(&self, this: This, upto: u64, passed: impl Fn(u64)) -> bool {
        let reader = &self.reader;
        let upto = self.written().min(upto);
        let (mut page, mut at, mut before) = (reader.page.get(), reader.at.get(), reader.before.get());
        if before + at as u64 >= upto {
            return false;
        }
        while before + (at as u64) < upto {
            unsafe {
                let note = Page::at(page, at);
                match note.cast::<Option<Play>>().read() {
                    Some(play) => {
                        at += WORD + play(this, note.add(WORD));
                        let played = before + at as u64;
                        reader.played.store(played, Release);
                        passed(played);
                    }
                    None => {
                        let next = (*page).next;
                        Page::give_back(page);
                        page = next;
                        before += ROOM as u64;
                        at = 0;
                    }
                }
            }
        }
        reader.page.set(page);
        reader.at.set(at);
        reader.before.set(before);
        true
    }
}

impl Drop for Tape {
    fn drop(&mut self) {
        self.end();
    }
}

impl Long<'_> {
    pub(super) fn keep<T: Copy>(&mut self, items: *const T, count: u32) -> *const T {
        const { assert!(align_of::<T>() <= WORD) };
        if items.is_null() {
            return items;
        }
        let bytes = all(items, count);
        assert!(self.kept + bytes <= self.bytes);
        let at = unsafe { self.note.add(self.kept) };
        unsafe { at.copy_from_nonoverlapping(items.cast(), count as usize * size_of::<T>()) };
        self.kept += bytes;
        at.cast()
    }

    pub(super) fn done<A: Copy>(self, play: Play, args: A) {
        assert!(self.kept == self.bytes);
        unsafe {
            self.note.cast::<Option<Play>>().write(Some(play));
            self.note.add(WORD).cast::<usize>().write(self.bytes - WORD);
            self.note.add(2 * WORD).cast::<A>().write(args);
        }
        self.tape.wrote(self.bytes);
    }
}

pub(super) unsafe fn read<A: Copy>(at: *const u8) -> A {
    unsafe { at.cast::<A>().read() }
}

pub(super) unsafe fn read_long<A: Copy>(at: *const u8) -> (usize, A) {
    unsafe { (at.cast::<usize>().read(), at.add(WORD).cast::<A>().read()) }
}
