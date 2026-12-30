// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{ERROR_INVALID_ADDRESS, GetLastError, SetLastError};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_DECOMMIT, MEM_PRESERVE_PLACEHOLDER, MEM_RELEASE, MEM_REPLACE_PLACEHOLDER, MEM_RESERVE,
    MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READONLY, PAGE_READWRITE, UnmapViewOfFile2, VirtualAlloc, VirtualAlloc2,
    VirtualFree, VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::memory::pager::region_of;

pub(crate) mod early;
mod slabs;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) use slabs::{GRAIN, Span};

const MEM_64K_PAGES: u32 = 0x2040_0000;
const MEM_COALESCE_PLACEHOLDERS: u32 = 1;
const TRIES: usize = 8;
const COMMIT_TRIES: usize = 200;
const READS_END: Duration = if cfg!(test) { Duration::from_millis(200) } else { Duration::from_micros(500) };

pub fn asked() -> bool {
    crate::memory::streamed::card_pieces::in_place::on()
}

pub fn memory_for_both(len: usize) -> *mut c_void {
    let Some(section) = slabs::Section::new(len) else { return std::ptr::null_mut() };
    early::open(&section, len);
    section.kept()
}

pub fn memory_for_both_closed(section: *mut c_void) {
    early::closed(section as usize);
}

static ON: AtomicBool = AtomicBool::new(false);
static PAGES: AtomicUsize = AtomicUsize::new(0);
static CUT: AtomicBool = AtomicBool::new(false);

pub fn arena_moves(large_pages: bool) {
    PAGES.store(if large_pages { MEM_64K_PAGES as usize } else { 0 }, Relaxed);
    ON.store(true, Relaxed);
}

pub(crate) fn on() -> bool {
    ON.load(Relaxed)
}

struct Window {
    len: usize,
    span: Option<Arc<Span>>,
}

type Windows = BTreeMap<usize, Window>;

static WINDOWS: Mutex<Windows> = Mutex::new(BTreeMap::new());
static MOVED: Condvar = Condvar::new();
static HELD: AtomicUsize = AtomicUsize::new(0);
static MOVES: AtomicU64 = AtomicU64::new(0);
static LATE: Mutex<BTreeSet<usize>> = Mutex::new(BTreeSet::new());

const EVER: usize = 0;
const EVER_BYTES: usize = 1;
const HELD_BYTES: usize = 2;
const SPENT_US: usize = 3;
const LONGEST_US: usize = 4;
const NOT_MOVED: usize = 5;
const AGAIN: usize = 6;
const UNWATCHED: usize = 7;
const READ_MEANWHILE: usize = 8;
static COUNT: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];

fn windows() -> MutexGuard<'static, Windows> {
    WINDOWS.lock().unwrap_or_else(|e| e.into_inner())
}

fn over(windows: &Windows, at: usize, len: usize) -> impl Iterator<Item = (usize, &Window)> {
    let before = windows.range(..at + len.max(1)).rev();
    before.take_while(move |(from, window)| **from + window.len > at).map(|(&from, window)| (from, window))
}

pub(crate) fn meets(at: usize, len: usize) -> bool {
    HELD.load(Relaxed) != 0 && over(&windows(), at, len).next().is_some()
}

pub(crate) fn changing(at: usize, len: usize) -> bool {
    HELD.load(Relaxed) != 0 && over(&windows(), at, len).any(|(_, window)| window.span.is_none())
}

pub(crate) fn unwatched(start: usize, end: usize) -> bool {
    let unwatched = on() && crate::memory::pager::in_arena(start, 1) && !covers(start, end);
    if unwatched {
        COUNT[UNWATCHED].fetch_add(1, Relaxed);
    }
    unwatched
}

pub fn written_later(at: usize, len: usize) {
    if on() && crate::memory::pager::in_arena(at, len) {
        LATE.lock().unwrap_or_else(|e| e.into_inner()).extend(at / GRAIN..(at + len).div_ceil(GRAIN));
    }
}

fn late(at: usize, len: usize) -> bool {
    let late = LATE.lock().unwrap_or_else(|e| e.into_inner());
    late.range(at / GRAIN..(at + len).div_ceil(GRAIN)).next().is_some()
}

fn covers(start: usize, end: usize) -> bool {
    let windows = windows();
    let mut from = end;
    for (at, window) in over(&windows, start, end - start) {
        if window.span.is_none() || at + window.len < from {
            return false;
        }
        from = at;
    }
    from <= start
}

pub(crate) fn share(at: usize, len: usize) -> Option<Arc<Span>> {
    if !on() {
        return None;
    }
    if let Some(there) = there(at, len) {
        return there;
    }
    let span = slabs::room(len)?;
    let began = Instant::now();
    let ours = span.ours()?;
    if !crate::memory::pager::ready_to_move(at, len, || enter(at, len)) {
        COUNT[NOT_MOVED].fetch_add(1, Relaxed);
        return None;
    }
    let moved = moved(at, len, &span, ours.at());
    if moved {
        COUNT[EVER].fetch_add(1, Relaxed);
        COUNT[EVER_BYTES].fetch_add(len as u64, Relaxed);
        COUNT[HELD_BYTES].fetch_add(len as u64, Relaxed);
        if let Some(window) = windows().get_mut(&at) {
            window.span = Some(span.clone());
        }
    } else {
        COUNT[NOT_MOVED].fetch_add(1, Relaxed);
        windows().remove(&at);
        HELD.fetch_sub(1, Relaxed);
    }
    MOVED.notify_all();
    drop(ours);
    let spent = began.elapsed().as_micros() as u64;
    COUNT[SPENT_US].fetch_add(spent, Relaxed);
    COUNT[LONGEST_US].fetch_max(spent, Relaxed);
    moved.then_some(span)
}

fn there(at: usize, len: usize) -> Option<Option<Arc<Span>>> {
    let mut windows = windows();
    loop {
        let (from, window) = over(&windows, at, len).next()?;
        if from != at || window.len != len {
            return Some(None);
        }
        if window.span.is_some() {
            return Some(window.span.clone());
        }
        windows = MOVED.wait(windows).unwrap_or_else(|e| e.into_inner());
    }
}

fn enter(at: usize, len: usize) -> bool {
    let mut windows = windows();
    let free = over(&windows, at, len).next().is_none();
    if free {
        windows.insert(at, Window { len, span: None });
        HELD.fetch_add(1, Relaxed);
    }
    free
}

fn moved(at: usize, len: usize, span: &Span, ours: usize) -> bool {
    let Some(_moving) = crate::memory::watch::title_memory_moving(at, len, READS_END) else {
        COUNT[READ_MEANWHILE].fetch_add(1, Relaxed);
        return false;
    };
    if late(at, len) {
        return false;
    }
    let parts: Vec<(usize, usize)> = parts(at, len).collect();
    let was: Vec<Option<u32>> = parts.iter().map(|&part| protected(part, PAGE_READONLY)).collect();
    if was.iter().any(|&was| was != Some(PAGE_READWRITE)) {
        parts.iter().zip(was).for_each(|(&part, was)| _ = was.map(|was| protected(part, was)));
        return false;
    }
    unsafe { std::ptr::copy_nonoverlapping(at as *const u8, ours as *mut u8, len) };
    let given = parts.iter().take_while(|&&(from, to)| freed(from, to - from, MEM_PRESERVE_PLACEHOLDER)).count();
    CUT.fetch_or(given != 0, Relaxed);
    let joined = given == parts.len() && (given == 1 || freed(at, len, MEM_COALESCE_PLACEHOLDERS));
    let shown = joined && span.shown_at(at);
    if !shown {
        let empty = if joined { &[(at, at + len)][..] } else { &parts[..given] };
        empty.iter().for_each(|&(from, to)| private_again(from, to - from, ours + (from - at)));
        parts[given..].iter().for_each(|&part| _ = protected(part, PAGE_READWRITE));
    }
    MOVES.fetch_add(1, Ordering::SeqCst);
    shown
}

fn protected((from, to): (usize, usize), how: u32) -> Option<u32> {
    let mut was = 0;
    (unsafe { VirtualProtect(from as *const c_void, to - from, how, &mut was) } != 0).then_some(was)
}

fn freed(at: usize, len: usize, how: u32) -> bool {
    unsafe { VirtualFree(at as *mut c_void, len, MEM_RELEASE | how) != 0 }
}

fn private_again(at: usize, len: usize, from: usize) {
    for _ in 0..COMMIT_TRIES {
        if reserved(at, len, MEM_COMMIT) {
            return unsafe { std::ptr::copy_nonoverlapping(from as *const u8, at as *mut u8, len) };
        }
        crate::memory::commit::wake();
        std::thread::sleep(Duration::from_millis(5));
    }
    tracing::error!(
        at = format_args!("{at:#x}"),
        len,
        "unified memory: the host neither shows a block of the title in the memory the card reads nor takes it back"
    );
}

fn reserved(at: usize, len: usize, also: u32) -> bool {
    let how = MEM_RESERVE | MEM_REPLACE_PLACEHOLDER | also | PAGES.load(Relaxed) as u32;
    let none = std::ptr::null_mut();
    !unsafe { VirtualAlloc2(none, at as *const c_void, len, how, PAGE_READWRITE, std::ptr::null_mut(), 0) }.is_null()
}

fn unmapped(at: usize, how: u32) -> bool {
    let view = MEMORY_MAPPED_VIEW_ADDRESS { Value: at as *mut c_void };
    unsafe { UnmapViewOfFile2(GetCurrentProcess(), view, how) != 0 }
}

pub(crate) fn gone(at: usize, len: usize) -> bool {
    if HELD.load(Relaxed) == 0 {
        return false;
    }
    let window = {
        let mut windows = windows();
        let ours = windows.get(&at).is_some_and(|window| window.len == len && window.span.is_some());
        ours.then(|| windows.remove(&at)).flatten()
    };
    if window.is_none() {
        return false;
    }
    HELD.fetch_sub(1, Relaxed);
    COUNT[HELD_BYTES].fetch_sub(len as u64, Relaxed);
    if !unmapped(at, MEM_PRESERVE_PLACEHOLDER) || !reserved(at, len, 0) {
        tracing::error!(
            at = format_args!("{at:#x}"),
            len,
            error = %std::io::Error::last_os_error(),
            "unified memory: a block of the arena did not come back from the memory the card reads"
        );
    }
    crate::memory::watch::title_memory_view_again(at, len);
    true
}

fn end_of_reservation(at: usize, most: usize) -> Option<usize> {
    let (base, mut end) = region_of(at)?;
    while end < most
        && let Some((next, further)) = region_of(end)
        && next == base
        && further > end
    {
        end = further;
    }
    (end > at).then_some(end.min(most))
}

fn parts(at: usize, len: usize) -> impl Iterator<Item = (usize, usize)> {
    let mut from = at;
    std::iter::from_fn(move || {
        let to = (from < at + len).then(|| end_of_reservation(from, at + len))??;
        Some((std::mem::replace(&mut from, to), to))
    })
}

pub(crate) fn committed(at: usize, len: usize) -> *mut c_void {
    let commit = |at: usize, len: usize| unsafe { VirtualAlloc(at as *const c_void, len, MEM_COMMIT, PAGE_READWRITE) };
    let whole = commit(at, len);
    if !whole.is_null() || !CUT.load(Relaxed) || unsafe { GetLastError() } != ERROR_INVALID_ADDRESS {
        return whole;
    }
    let mut done = at;
    for (from, to) in parts(at, len) {
        if commit(from, to - from).is_null() {
            break;
        }
        done = to;
    }
    if done == at + len {
        return at as *mut c_void;
    }
    let why = unsafe { GetLastError() };
    for (from, to) in parts(at, done - at) {
        unsafe { VirtualFree(from as *mut c_void, to - from, MEM_DECOMMIT) };
    }
    unsafe { SetLastError(why) };
    std::ptr::null_mut()
}

pub(crate) fn given_up(pages: &[(usize, usize)]) -> std::borrow::Cow<'_, [(usize, usize)]> {
    if !CUT.load(Relaxed) {
        return pages.into();
    }
    pages.iter().flat_map(|&(from, to)| parts(from, to - from)).filter(|&(from, to)| !meets(from, to - from)).collect()
}

pub(crate) fn through_moves(at: usize, len: usize, read: impl Fn() -> bool) -> bool {
    if !on() || !crate::memory::pager::in_arena(at, len) {
        return read();
    }
    for _ in 0..TRIES {
        let seen = MOVES.load(Ordering::SeqCst);
        if read() {
            return true;
        }
        if !crate::memory::watch::moves_end(at, len) && MOVES.load(Ordering::SeqCst) == seen {
            return false;
        }
        COUNT[AGAIN].fetch_add(1, Relaxed);
    }
    false
}

pub fn held(at: usize, len: usize) -> Option<crate::memory::watch::Reading> {
    (on() && crate::memory::pager::in_arena(at, len)).then(|| crate::memory::watch::title_memory_reading(at, len))
}

pub(crate) fn line() {
    static SAID: AtomicU64 = AtomicU64::new(0);
    let asked = COUNT[EVER].load(Relaxed) + COUNT[NOT_MOVED].load(Relaxed);
    if on() && SAID.swap(asked, Relaxed) != asked {
        tracing::info!("unified memory: {}", said());
    }
}

pub(crate) fn said() -> String {
    let [ever, bytes, held, spent, longest, not_moved, again, unwatched, read] =
        COUNT.each_ref().map(|n| n.load(Relaxed));
    let slabs = slabs::figures();
    format!(
        "{} ranges of the title's streamed memory ({} MB) are where the card reads them too, in {} pieces of \
         {} MB, {} MB of them empty; {ever} ranges ({} MB) moved there since the start in {:.1} ms in all, {longest} us at \
         most; {not_moved} left where they were, {read} of them as something still read them; {again} reads made again; \
         {unwatched} ranges asked about that nothing watches; {} pieces opened off the title's threads, {} us at most; the \
         title's threads waited for one {:.1} ms in all, {} times for nothing",
        HELD.load(Relaxed),
        held >> 20,
        slabs.slabs,
        slabs::SLAB >> 20,
        slabs.free_mb,
        bytes >> 20,
        spent as f64 / 1e3,
        slabs.ever,
        slabs.longest_us,
        slabs.waited_us as f64 / 1e3,
        slabs.no_room,
    )
}
