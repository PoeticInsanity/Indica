// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::alloc::Layout;
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::ptr::NonNull;
use std::sync::Mutex;

pub(crate) struct Room {
    at: NonNull<u8>,
    layout: Layout,
    kept: Kept,
}

unsafe impl Send for Room {}
unsafe impl Sync for Room {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kept {
    Heap,
    Arena,
    Given,
}

const ARENA: usize = 0x3000_0000_0000;
const ARENA_LEN: usize = 64 << 30;
const STEP: usize = 64;
const PRESENTS_KEPT: u64 = 4;

struct Arena {
    reserved: bool,
    end: usize,
    free: BTreeMap<usize, usize>,
    gone: VecDeque<(u64, usize, usize)>,
}

static ROOMS: Mutex<Arena> = Mutex::new(Arena { reserved: false, end: ARENA, free: BTreeMap::new(), gone: VecDeque::new() });
static OF_THE_TITLE: Mutex<BTreeMap<usize, usize>> = Mutex::new(BTreeMap::new());

thread_local! {
    static NAMED: RefCell<Vec<[u64; 2]>> = const { RefCell::new(Vec::new()) };
    static GIVEN: RefCell<VecDeque<u64>> = const { RefCell::new(VecDeque::new()) };
}

pub(super) fn give(rooms: impl Iterator<Item = u64>) {
    GIVEN.with_borrow_mut(|given| {
        given.clear();
        given.extend(rooms);
    });
}

fn given() -> Option<NonNull<u8>> {
    if !super::replaying() {
        return None;
    }
    NonNull::new(GIVEN.with_borrow_mut(VecDeque::pop_front)? as *mut u8)
}

fn noted(at: NonNull<u8>, len: u64) {
    NAMED.with_borrow_mut(|named| named.push([at.as_ptr() as u64, len]));
}

pub(crate) fn of_the_title(at: NonNull<u8>, len: u64) {
    if super::on() {
        OF_THE_TITLE.lock().unwrap_or_else(|e| e.into_inner()).insert(at.as_ptr() as usize, len as usize);
        noted(at, len);
    }
}

pub(crate) fn given_back(at: NonNull<u8>) {
    if super::on() {
        OF_THE_TITLE.lock().unwrap_or_else(|e| e.into_inner()).remove(&(at.as_ptr() as usize));
    }
}

pub(super) fn named() -> Vec<[u64; 2]> {
    NAMED.take()
}

pub(super) fn used() -> Vec<(usize, usize)> {
    let end = ROOMS.lock().unwrap_or_else(|e| e.into_inner()).end;
    let of_the_title = OF_THE_TITLE.lock().unwrap_or_else(|e| e.into_inner());
    of_the_title.iter().map(|(&at, &len)| (at, len)).chain([(ARENA, end - ARENA)]).collect()
}

impl Arena {
    fn reserve(&mut self) -> bool {
        use windows_sys::Win32::System::Memory::{MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
        if !self.reserved {
            let at = unsafe { VirtualAlloc(ARENA as *const _, ARENA_LEN, MEM_RESERVE, PAGE_READWRITE) };
            self.reserved = at as usize == ARENA;
        }
        self.reserved
    }

    fn put_back(&mut self, at: usize, len: usize) {
        let (mut at, mut len) = (at, len);
        if let Some((&before, &n)) = self.free.range(..at).next_back()
            && before + n == at
        {
            self.free.remove(&before);
            (at, len) = (before, n + len);
        }
        if let Some(n) = self.free.remove(&(at + len)) {
            len += n;
        }
        self.free.insert(at, len);
    }

    fn take(&mut self, len: usize, align: usize, now: u64) -> Option<usize> {
        while let Some(&(at_present, at, len)) = self.gone.front()
            && now >= at_present + PRESENTS_KEPT
        {
            self.gone.pop_front();
            self.put_back(at, len);
        }
        let fits = |at: usize, n: usize| Some(at.next_multiple_of(align)).filter(|start| start + len <= at + n);
        let found = self.free.iter().find_map(|(&at, &n)| Some((at, n, fits(at, n)?)));
        if let Some((at, n, start)) = found {
            self.free.remove(&at);
            for (from, to) in [(at, start), (start + len, at + n)] {
                if from < to {
                    self.free.insert(from, to - from);
                }
            }
            return Some(start);
        }
        let start = self.end.next_multiple_of(align);
        if start + len > ARENA + ARENA_LEN {
            return None;
        }
        if self.end < start {
            self.free.insert(self.end, start - self.end);
        }
        self.end = start + len;
        Some(start)
    }
}

fn in_arena(layout: Layout) -> Option<NonNull<u8>> {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, PAGE_READWRITE, VirtualAlloc};
    let len = layout.size().next_multiple_of(STEP);
    let mut arena = ROOMS.lock().unwrap_or_else(|e| e.into_inner());
    if !arena.reserve() {
        return None;
    }
    let at = arena.take(len, layout.align().max(STEP), crate::submission::queue::presented())?;
    let made = unsafe { VirtualAlloc(at as *const _, len, MEM_COMMIT, PAGE_READWRITE) };
    drop(arena);
    let at = NonNull::new(at as *mut u8).filter(|_| !made.is_null())?;
    unsafe { at.as_ptr().write_bytes(0, layout.size()) };
    Some(at)
}

impl Room {
    fn of_a_recording(layout: Layout) -> Option<Room> {
        if let Some(at) = given() {
            return Some(Room { at, layout, kept: Kept::Given });
        }
        let at = super::on().then(|| in_arena(layout)).flatten()?;
        noted(at, layout.size() as u64);
        Some(Room { at, layout, kept: Kept::Arena })
    }

    pub(crate) fn zeroed(layout: Layout) -> Option<Room> {
        Room::of_a_recording(layout).or_else(|| {
            let at = NonNull::new(crate::heap::system_alloc_zeroed(layout))?;
            Some(Room { at, layout, kept: Kept::Heap })
        })
    }

    pub(crate) fn for_an_upload(layout: Layout) -> Room {
        Room::of_a_recording(layout).unwrap_or_else(|| {
            let at = NonNull::new(unsafe { std::alloc::alloc_zeroed(layout) });
            Room { at: at.unwrap_or_else(|| std::alloc::handle_alloc_error(layout)), layout, kept: Kept::Heap }
        })
    }

    pub(crate) fn start(&self) -> NonNull<u8> {
        self.at
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        match self.kept {
            Kept::Heap => unsafe { std::alloc::dealloc(self.at.as_ptr(), self.layout) },
            Kept::Arena => {
                let gone = (crate::submission::queue::presented(), self.at.as_ptr() as usize, self.layout.size().next_multiple_of(STEP));
                ROOMS.lock().unwrap_or_else(|e| e.into_inner()).gone.push_back(gone);
            }
            Kept::Given => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_is_used_again_only_after_some_presents() {
        let mut arena = Arena { reserved: true, end: ARENA, free: BTreeMap::new(), gone: VecDeque::new() };
        let first = arena.take(256, 64, 10);
        assert_eq!(first, Some(ARENA));
        assert_eq!(arena.take(4096, 4096, 10), Some(ARENA + 4096));
        assert_eq!(arena.take(128, 64, 10), Some(ARENA + 256));
        arena.gone.push_back((10, ARENA, 256));
        assert_eq!(arena.take(256, 64, 13), Some(ARENA + 384));
        assert_eq!(arena.take(256, 64, 14), Some(ARENA));
        arena.put_back(ARENA + 256, 128);
        arena.put_back(ARENA + 384, 256);
        assert_eq!(arena.free.get(&(ARENA + 256)), Some(&(4096 - 256)));
        assert_eq!(arena.take(ARENA_LEN, 64, 14), None);
    }
}
