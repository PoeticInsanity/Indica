// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{
    AtomicU32, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release, SeqCst},
};

use super::{BASE, GUEST, Guest, LISTS_LOST, MOST_LISTS, SWITCH, WHO_ASKED, title, title_has, title_tls_block};

pub(super) const NO_WORD: u32 = 3;
pub(super) const PLACE_OF_THE_THREAD: usize = 0x530;
const NOT_A_WORKER: i32 = -1;

pub(super) const LIST_OF: (usize, [u8; 8]) = (0x502_FD30, [0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE]);
pub(super) const FORGET_LIST: (usize, [u8; 8]) = (0x510_4C50, [0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE]);
pub(super) const MAKE_LIST: (usize, [u8; 7]) = (0x25_31E0, [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20]);
pub(super) const TAKE_WORD_BACK: (usize, [u8; 9]) = (0xC4_8BD0, [0x48, 0x83, 0xEC, 0x28, 0xE8, 0x87, 0x71, 0x3E, 0x04]);
pub(super) const SET_WORD: (usize, [u8; 7]) = (0x350_9850, [0x56, 0x48, 0x83, 0xEC, 0x20, 0x89, 0xCE]);
pub(super) const WORD: (usize, [u8; 9]) = (0x52E_3B40, [0x48, 0x83, 0xEC, 0x28, 0xE8, 0x17, 0xC2, 0xD4, 0xFF]);

pub(super) const WORDS: usize = 0x876_68A0;
pub(super) const ALLOCATE: usize = 0x4F9_7130;
pub(super) const COPY_LIST: usize = 0x4DD_4EC0;

pub(super) const FIRST_LIST: usize = 0x168;
const LISTS: usize = 0x188;
pub(super) const MADE_ROOM: usize = 0x1C8;
pub(super) const MADE_HEAD: usize = 0x1CC;
pub(super) const MADE_TAIL: usize = 0x1D0;
pub(super) const MADE_TURNS: usize = 0x1D8;
pub(super) const MADE: usize = 0x1E0;
const LIST_BYTES: usize = 0x20;
const LOST_TOLD: u32 = 8;

static MAKE_LIST_OF_THE_TITLE: AtomicUsize = AtomicUsize::new(0);

pub(super) struct List {
    of: usize,
    at: usize,
    turn: Option<u32>,
}

impl List {
    unsafe fn is_there_for(&self, object: usize) -> bool {
        self.of == object && self.turn.is_none_or(|turn| unsafe { Made::of(object) }.holds(turn))
    }
}

struct Made {
    room: u32,
    head: &'static AtomicU32,
    tail: &'static AtomicU32,
}

impl Made {
    unsafe fn of(object: usize) -> Made {
        let number = |at: usize| unsafe { &*((object + at) as *const AtomicU32) };
        Made { room: number(MADE_ROOM).load(Acquire), head: number(MADE_HEAD), tail: number(MADE_TAIL) }
    }

    fn held(&self) -> u32 {
        let head = self.head.load(Acquire);
        self.tail.load(Acquire).wrapping_sub(head)
    }

    fn holds(&self, turn: u32) -> bool {
        let head = self.head.load(Acquire);
        turn.wrapping_sub(head) < self.tail.load(Acquire).wrapping_sub(head)
    }
}

fn when_lent<T>(then: impl FnOnce(&Guest) -> T) -> Option<T> {
    GUEST.with(|guest| {
        guest.lent.get().then(|| {
            WHO_ASKED.fetch_add(1, Relaxed);
            then(guest)
        })
    })
}

unsafe fn place_of_the_thread() -> Option<usize> {
    let place = unsafe { ((title_tls_block() + PLACE_OF_THE_THREAD) as *const i32).read() };
    (place != NOT_A_WORKER).then_some(place as usize)
}

unsafe fn list_kept(object: usize) -> Option<*mut usize> {
    unsafe { place_of_the_thread() }.map(|place| (object + LISTS + 8 * place) as *mut usize)
}

unsafe fn word_kept() -> Option<*mut u32> {
    unsafe { place_of_the_thread() }.map(|place| (BASE.load(Acquire) + WORDS + 4 * place) as *mut u32)
}

unsafe extern "win64" fn list_of(object: usize) -> usize {
    let own = when_lent(|guest| {
        let lists = guest.lists.borrow();
        lists.iter().rfind(|list| unsafe { list.is_there_for(object) }).map_or(0, |list| list.at)
    });
    own.unwrap_or_else(|| unsafe { list_kept(object).map_or(0, |kept| kept.read()) })
}

unsafe extern "win64" fn forget_list(object: usize) {
    if when_lent(|guest| guest.lists.borrow_mut().retain(|list| list.of != object)).is_none() {
        unsafe { list_kept(object).inspect(|kept| kept.write(0)) };
    }
}

unsafe extern "win64" fn make_list(object: usize) -> usize {
    type Make = unsafe extern "win64" fn(usize) -> usize;
    when_lent(|guest| {
        let list = unsafe { copy_of_the_first(object) };
        let turn = unsafe { put_with_those_made(object, list) };
        guest.lists.borrow_mut().push(List { of: object, at: list, turn });
        unsafe { count_lists(object, turn.is_none()) };
        list
    })
    .unwrap_or_else(|| unsafe {
        let made = Made::of(object);
        let no_room = made.held() >= made.room;
        let list = std::mem::transmute::<usize, Make>(MAKE_LIST_OF_THE_TITLE.load(Acquire))(object);
        count_lists(object, no_room);
        list
    })
}

unsafe fn count_lists(object: usize, lost: bool) {
    let made = unsafe { Made::of(object) };
    MOST_LISTS.fetch_max(made.held(), Relaxed);
    if lost && LISTS_LOST.fetch_add(1, Relaxed) < LOST_TOLD {
        tracing::warn!(
            "update: a list of the object {object:#x} is lost, its {} places are taken ({SWITCH})",
            made.room
        );
    }
}

unsafe fn copy_of_the_first(object: usize) -> usize {
    let allocate: unsafe extern "win64" fn(usize) -> usize = title(ALLOCATE);
    let copy: unsafe extern "win64" fn(usize, usize) = title(COPY_LIST);
    unsafe {
        let list = allocate(LIST_BYTES);
        if list != 0 {
            std::ptr::write_bytes(list as *mut u8, 0, LIST_BYTES);
        }
        copy(list, object + FIRST_LIST);
        list
    }
}

unsafe fn put_with_those_made(object: usize, list: usize) -> Option<u32> {
    let Made { room, head, tail } = unsafe { Made::of(object) };
    let [turns, made] = [MADE_TURNS, MADE].map(|at| unsafe { ((object + at) as *const usize).read() });
    loop {
        let at = tail.load(Acquire);
        if at.wrapping_sub(head.load(Acquire)) >= room {
            return None;
        }
        let place = (at & (room - 1)) as usize;
        let turn = unsafe { &*((turns + 4 * place) as *const AtomicU32) };
        if turn.load(Acquire) == at && tail.compare_exchange(at, at.wrapping_add(1), SeqCst, Relaxed).is_ok() {
            unsafe { ((made + 8 * place) as *mut usize).write(list) };
            turn.store(at.wrapping_add(1), Release);
            return Some(at);
        }
        std::hint::spin_loop();
    }
}

unsafe extern "win64" fn take_word_back() {
    unsafe { set_word(NO_WORD) }
}

unsafe extern "win64" fn set_word(word: u32) {
    if when_lent(|guest| guest.word.set(word)).is_none() {
        unsafe { word_kept().inspect(|kept| kept.write(word)) };
    }
}

unsafe extern "win64" fn word() -> u32 {
    when_lent(|guest| guest.word.get()).unwrap_or_else(|| unsafe { word_kept().map_or(NO_WORD, |kept| kept.read()) })
}

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    let whole: [(usize, &[u8], usize); 5] = [
        (LIST_OF.0, &LIST_OF.1, list_of as *const () as usize),
        (FORGET_LIST.0, &FORGET_LIST.1, forget_list as *const () as usize),
        (TAKE_WORD_BACK.0, &TAKE_WORD_BACK.1, take_word_back as *const () as usize),
        (SET_WORD.0, &SET_WORD.1, set_word as *const () as usize),
        (WORD.0, &WORD.1, word as *const () as usize),
    ];
    unsafe {
        title_has(base, &whole.map(|(rva, bytes, _)| (rva, bytes)))?;
        title_has(base, &[(MAKE_LIST.0, &MAKE_LIST.1)])?;
        let ours = make_list as *const () as usize;
        coroq_loader::detour(base + MAKE_LIST.0, &MAKE_LIST.1, &[], ours, &MAKE_LIST_OF_THE_TITLE)
            .map_err(|e| e.to_string())?;
        for (rva, bytes, ours) in whole {
            coroq_loader::replace(base + rva, bytes, ours).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
