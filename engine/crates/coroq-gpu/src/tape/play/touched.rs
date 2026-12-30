// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering::{Acquire, Relaxed, Release}};
use std::sync::{Mutex, MutexGuard, Once, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use anyhow::{Result, bail};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_DESC, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_DEFAULT, ID3D12Device, ID3D12Heap,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_DECOMMIT, MEM_PRIVATE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_READWRITE, VirtualAlloc, VirtualFree,
    VirtualQuery,
};

use super::super::pack::Reader;
use super::super::pages::BLOCK;
use super::alone::with_the_others_stopped;
use super::photograph::{self, Contents};
use crate::memory::census;

const GRAIN: usize = 64 << 10;
const LEAST: usize = 1 << 20;
const EMPTIED_FROM: usize = 4 << 20;
const HEADER: usize = 0x3C;
const DELAYED: usize = 24 + 112 + 13 * 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    TheTitle,
    TheCard,
    NoOne,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    end: usize,
    of: Of,
}

#[derive(Default)]
struct Locked {
    names: BTreeMap<(u32, u32), usize>,
    starts: BTreeSet<usize>,
}

static PLACES: RwLock<BTreeMap<usize, Place>> = RwLock::new(BTreeMap::new());
static LAST_READ: Mutex<(usize, Contents)> = Mutex::new((0, Contents::NONE));
static READ_ALONE: AtomicUsize = AtomicUsize::new(0);
static THERE: [AtomicUsize; 1 << 14] = [const { AtomicUsize::new(0) }; 1 << 14];
static LOCKED: Mutex<Locked> = Mutex::new(Locked { names: BTreeMap::new(), starts: BTreeSet::new() });
static LOCK: AtomicUsize = AtomicUsize::new(0);
static UNLOCK: AtomicUsize = AtomicUsize::new(0);

#[repr(C)]
struct Lock {
    device: u32,
    allocation: u32,
    of_the_driver: u32,
    pages: u32,
    page_list: *const u32,
    data: *mut c_void,
    flags: u32,
    address: u64,
}

#[repr(C)]
struct Unlock {
    device: u32,
    count: u32,
    allocations: *const u32,
}

fn places() -> RwLockReadGuard<'static, BTreeMap<usize, Place>> {
    PLACES.read().unwrap_or_else(PoisonError::into_inner)
}

fn places_changed() -> RwLockWriteGuard<'static, BTreeMap<usize, Place>> {
    PLACES.write().unwrap_or_else(PoisonError::into_inner)
}

fn last_read() -> MutexGuard<'static, (usize, Contents)> {
    LAST_READ.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn photographed_by(reader: &Reader) {
    let mut last = last_read();
    photograph::opened(reader);
    *last = (0, Contents::NONE);
}

pub(super) fn read_alone() -> usize {
    READ_ALONE.load(Relaxed)
}

pub(super) fn offered(start: usize, end: usize) -> bool {
    let m = region(start);
    let free = m.State == MEM_RESERVE && m.AllocationProtect == PAGE_READWRITE && m.BaseAddress as usize + m.RegionSize >= end;
    if free {
        handled();
        places_changed().insert(start, Place { end, of: Of::TheTitle });
    }
    free
}

pub(crate) fn offered_and_taken_mb() -> [usize; 2] {
    let places = places();
    let all: usize = places.iter().map(|(start, place)| place.end - start).sum();
    let taken: usize = places.iter().map(|(&start, place)| committed(start, place.end)).sum();
    [all, taken].map(|bytes| bytes >> 20)
}

fn committed(start: usize, end: usize) -> usize {
    let (mut from, mut all) = (start, 0);
    while from < end {
        let m = region(from);
        let to = if m.RegionSize == 0 { end } else { end.min(m.BaseAddress as usize + m.RegionSize) };
        all += if m.State == MEM_COMMIT { to - from } else { 0 };
        from = to;
    }
    all
}

fn place_of(at: usize) -> Option<(usize, Place)> {
    places().range(..=at).next_back().map(|(&start, place)| (start, *place)).filter(|(_, place)| at < place.end)
}

fn places_in(grain: usize) -> Vec<(usize, Place)> {
    let places = places();
    let near = places.range(..grain + GRAIN).rev().take_while(|(_, place)| place.end > grain);
    near.map(|(&start, place)| (start, *place)).collect()
}

fn grains(at: usize, len: usize) -> impl Iterator<Item = usize> {
    (at / GRAIN * GRAIN..at + len).step_by(GRAIN).filter(|&grain| there(grain).load(Acquire) != grain)
}

fn there(grain: usize) -> &'static AtomicUsize {
    &THERE[grain / GRAIN % THERE.len()]
}

fn is_there(at: usize, start: usize, end: usize) {
    let grain = at / GRAIN * GRAIN;
    if start <= grain && grain + GRAIN <= end {
        there(grain).store(grain, Release);
    }
}

fn region(at: usize) -> MEMORY_BASIC_INFORMATION {
    let mut m = MEMORY_BASIC_INFORMATION::default();
    unsafe { VirtualQuery(at as *const _, &mut m, size_of_val(&m)) };
    m
}

fn part(at: usize, start: usize, end: usize) -> (usize, usize) {
    let grain = at / GRAIN * GRAIN;
    (grain.max(start), end.min(grain + GRAIN))
}

fn lacks(at: usize, start: usize, end: usize) -> bool {
    let (from, to) = part(at, start, end);
    committed(from, to) < to - from
}

fn half_there_for_a_while(at: usize, start: usize, end: usize, contents: &Contents) -> bool {
    let (from, to) = part(at, start, end);
    contents.has_some(from, to) && lacks(at, start, end)
}

fn taken(at: usize) -> bool {
    let Some((start, Place { end, of })) = place_of(at) else { return false };
    let none = Contents::NONE;
    if of != Of::TheTitle {
        return opened(at, start, end, &none);
    }
    let block = at / BLOCK * BLOCK;
    let mut last = last_read();
    if last.0 != block && lacks(at, start, end) {
        let Ok(contents) = photograph::of(block) else { return false };
        READ_ALONE.fetch_add(usize::from(!contents.is_empty()), Relaxed);
        *last = (block, contents);
    }
    let contents = if last.0 == block { &last.1 } else { &none };
    let taken = match half_there_for_a_while(at, start, end, contents) {
        true => with_the_others_stopped(|| opened(at, start, end, contents)),
        false => opened(at, start, end, contents),
    };
    if taken {
        is_there(at, start, end);
    }
    taken
}

pub(super) fn present(ranges: impl Iterator<Item = (usize, usize)>) -> Result<()> {
    let wanted: BTreeSet<usize> = ranges.flat_map(|(at, len)| grains(at, len)).collect();
    let mut blocks: BTreeMap<usize, Vec<[usize; 3]>> = BTreeMap::new();
    let none_is_half_there = last_read();
    for grain in wanted {
        for (start, Place { end, .. }) in places_in(grain).into_iter().filter(|(_, place)| place.of == Of::TheTitle) {
            if lacks(grain, start, end) {
                blocks.entry(grain / BLOCK * BLOCK).or_default().push([grain.max(start), start, end]);
            } else {
                is_there(grain, start, end);
            }
        }
    }
    drop(none_is_half_there);
    photograph::of_each(&Vec::from_iter(blocks), |wanted, contents| {
        let _one_at_a_time = last_read();
        let open = || wanted.iter().find(|&&[at, start, end]| !opened(at, start, end, contents));
        let refused = match wanted.iter().any(|&[at, start, end]| half_there_for_a_while(at, start, end, contents)) {
            true => with_the_others_stopped(open),
            false => open(),
        };
        if let Some([at, ..]) = refused {
            bail!("Windows gives no memory at {at:#x}, which the title had");
        }
        wanted.iter().for_each(|&[at, start, end]| is_there(at, start, end));
        Ok(())
    })
}

fn opened(at: usize, start: usize, end: usize, contents: &Contents) -> bool {
    let ((mut from, end), mut there) = (part(at, start, end), false);
    while from < end {
        let m = region(from);
        if m.RegionSize == 0 {
            break;
        }
        let to = end.min(m.BaseAddress as usize + m.RegionSize);
        let open = match m.State {
            MEM_COMMIT => m.Protect == PAGE_READWRITE,
            MEM_RESERVE => made(from, to, contents),
            _ => false,
        };
        there |= open && (from..to).contains(&at);
        from = to;
    }
    there
}

fn made(from: usize, to: usize, contents: &Contents) -> bool {
    let made = !unsafe { VirtualAlloc(from as *const _, to - from, MEM_COMMIT, PAGE_READWRITE) }.is_null();
    if made {
        contents.put(from, to);
    }
    made
}

fn emptied_at(start: usize, end: usize) -> bool {
    unsafe { VirtualFree(start as *mut c_void, end - start, MEM_DECOMMIT) != 0 }
}

pub(crate) fn emptied() {
    for (&start, place) in places().iter().filter(|(start, place)| place.of == Of::TheCard && place.end - *start >= EMPTIED_FROM) {
        emptied_at(start, place.end);
    }
}

pub(crate) fn whole(at: usize, len: usize) {
    for grain in grains(at, len) {
        for (start, _) in places_in(grain) {
            taken(grain.max(start));
        }
    }
}

fn handled() {
    use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, NTSTATUS};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
    };
    unsafe extern "system" fn on_touch(info: *mut EXCEPTION_POINTERS) -> i32 {
        let r = unsafe { &*(*info).ExceptionRecord };
        let touch = r.ExceptionCode == EXCEPTION_ACCESS_VIOLATION as NTSTATUS && r.NumberParameters > 1 && r.ExceptionInformation[0] <= 1;
        if touch && taken(r.ExceptionInformation[1]) { EXCEPTION_CONTINUE_EXECUTION } else { EXCEPTION_CONTINUE_SEARCH }
    }
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let (from, mut to) = (0u8, 0u8);
        crate::memory::safe_copy::copy_known(&from, &mut to, 1);
        unsafe { AddVectoredExceptionHandler(1, Some(on_touch)) };
    });
}

fn locked(name: (u32, u32), at: usize) {
    let mut locked = LOCKED.lock().unwrap_or_else(PoisonError::into_inner);
    if locked.names.insert(name, at).is_some() {
        return;
    }
    let m = region(at);
    let end = at + m.RegionSize;
    let plain = m.State == MEM_COMMIT && m.Type == MEM_PRIVATE && m.Protect == PAGE_READWRITE && m.RegionSize >= LEAST;
    let whole = m.AllocationBase as usize == at && region(end).AllocationBase as usize != at;
    let alone = locked.starts.range(at..end).next().is_none();
    locked.starts.insert(at);
    if plain && whole && alone && emptied_at(at, end) {
        handled();
        places_changed().insert(at, Place { end, of: Of::TheCard });
    }
}

fn unlocked(name: (u32, u32)) {
    let mut locked = LOCKED.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(at) = locked.names.remove(&name) else { return };
    locked.starts.remove(&at);
    if let Some(place) = places_changed().get_mut(&at) {
        place.of = Of::NoOne;
    }
}

unsafe extern "system" fn on_lock(asked: *mut Lock) -> i32 {
    type Asked = unsafe extern "system" fn(*mut Lock) -> i32;
    let status = unsafe { std::mem::transmute::<usize, Asked>(LOCK.load(Relaxed))(asked) };
    if status == 0 {
        let Lock { device, allocation, data, .. } = unsafe { asked.read() };
        locked((device, allocation), data as usize);
    }
    status
}

unsafe extern "system" fn on_unlock(asked: *const Unlock) -> i32 {
    type Asked = unsafe extern "system" fn(*const Unlock) -> i32;
    let Unlock { device, count, allocations } = unsafe { asked.read() };
    for n in 0..count as usize {
        unlocked((device, unsafe { *allocations.add(n) }));
    }
    unsafe { std::mem::transmute::<usize, Asked>(UNLOCK.load(Relaxed))(asked) }
}

fn delayed_imports(module: usize) -> impl Iterator<Item = usize> {
    let word = move |at: usize| unsafe { (at as *const u32).read_unaligned() } as usize;
    let rows = Some(word(module + word(module + HEADER) + DELAYED)).filter(|&rows| rows != 0);
    let rows = rows.into_iter().flat_map(move |rows| (module + rows..).step_by(32).take_while(move |row| word(row + 4) != 0));
    rows.flat_map(move |row| {
        let [slots, names] = [12, 16].map(|field| module + word(row + field));
        let named = move |at: &usize| unsafe { ((names + at) as *const u64).read_unaligned() } != 0;
        (0..).step_by(8).take_while(named).map(move |at| slots + at)
    })
}

fn first_heap(device: &ID3D12Device) {
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: GRAIN as u64,
        Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
        ..Default::default()
    };
    let mut heap: Option<ID3D12Heap> = None;
    if let Err(error) = unsafe { device.CreateHeap(&desc, &mut heap) } {
        tracing::warn!(%error, "frame replay: the software card makes no heap");
    }
}

pub(crate) fn by_the_software_card(device: &ID3D12Device) {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows_sys::core::w;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        super::stood_in::from_now_on();
        first_heap(device);
        let [windows, runtime] = [w!("gdi32.dll"), w!("D3D12Core.dll")].map(|name| unsafe { GetModuleHandleW(name) });
        let theirs = [c"D3DKMTLock", c"D3DKMTUnlock"];
        let theirs = theirs.map(|name| unsafe { GetProcAddress(windows, name.as_ptr().cast()) }.map_or(0, |at| at as usize));
        if runtime.is_null() || theirs.contains(&0) {
            return;
        }
        LOCK.store(theirs[0], Relaxed);
        UNLOCK.store(theirs[1], Relaxed);
        let ours = [on_lock as *const () as usize, on_unlock as *const () as usize];
        let slots = |n: usize| delayed_imports(runtime as usize).filter(move |&slot| unsafe { *(slot as *const usize) } == theirs[n]);
        let [locks, unlocks] = [0, 1].map(|n| slots(n).collect::<Vec<usize>>());
        if !unlocks.is_empty() {
            locks.iter().for_each(|&slot| unsafe { census::replace_import(slot, &theirs, ours[0]) });
            unlocks.iter().for_each(|&slot| unsafe { census::replace_import(slot, &theirs, ours[1]) });
        }
        let changed = [locks.len(), unlocks.len()];
        tracing::info!(
            ?changed,
            "frame replay: the software card makes the title's pipelines with programs that do nothing, and its memory is \
             given back until it is touched"
        );
    });
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Memory::{MEM_RELEASE, PAGE_EXECUTE_READWRITE};

    use super::*;

    const LEN: usize = 1 << 20;
    static ONE_RECORDING: Mutex<()> = Mutex::new(());

    fn one_recording() -> MutexGuard<'static, ()> {
        ONE_RECORDING.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn asked(at: usize, len: usize, kind: u32, protect: u32) -> usize {
        let made = unsafe { VirtualAlloc(at as *const _, len, kind, protect) } as usize;
        assert!(made != 0);
        made
    }

    fn name(at: usize) -> (u32, u32) {
        ((at >> 32) as u32, at as u32)
    }

    fn left(at: usize) {
        unlocked(name(at));
        places_changed().remove(&at);
        assert_ne!(unsafe { VirtualFree(at as *mut _, 0, MEM_RELEASE) }, 0);
    }

    #[test]
    fn only_what_is_touched_is_taken() {
        let at = asked(0, LEN, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
        locked(name(at), at);
        let taken_now = || committed(at, at + LEN);
        assert_eq!(taken_now(), 0);
        let place = unsafe { std::slice::from_raw_parts_mut(at as *mut u8, LEN) };
        place[3 * GRAIN + 5] = 7;
        assert_eq!((place[3 * GRAIN + 5], place[3 * GRAIN], taken_now()), (7, 0, GRAIN));
        let mut read = [1u8; 8];
        assert!(crate::memory::safe_copy::copy_known(&place[9 * GRAIN - 4], read.as_mut_ptr(), read.len()));
        assert_eq!((read, taken_now()), ([0; 8], 3 * GRAIN));
        std::thread::scope(|threads| {
            for n in 0..4 {
                threads.spawn(move || {
                    let word = (at + 12 * GRAIN + 8 * n) as *mut u64;
                    unsafe { word.write_volatile(n as u64 + 1) };
                });
            }
        });
        let words = unsafe { std::slice::from_raw_parts((at + 12 * GRAIN) as *const u64, 4) };
        assert_eq!((words, taken_now()), ([1, 2, 3, 4].as_slice(), 4 * GRAIN));
        assert!(taken(at + 6 * GRAIN - 1) && !taken(at + LEN));
        assert_eq!(taken_now(), 5 * GRAIN);
        assert_ne!(unsafe { VirtualFree((at + 5 * GRAIN) as *mut _, GRAIN / 2, MEM_DECOMMIT) }, 0);
        assert!(place[6 * GRAIN - 1] == 0 && taken_now() == 4 * GRAIN + GRAIN / 2);
        assert!(place[5 * GRAIN] == 0 && taken_now() == 5 * GRAIN);
        locked(name(at), at);
        assert_eq!(taken_now(), 5 * GRAIN);
        left(at);
    }

    #[test]
    fn what_is_small_or_runs_or_has_neighbours_stays_as_it_is() {
        for (len, protect) in [(GRAIN, PAGE_READWRITE), (LEN, PAGE_EXECUTE_READWRITE)] {
            let at = asked(0, len, MEM_RESERVE | MEM_COMMIT, protect);
            locked(name(at), at);
            assert_eq!((region(at).State, region(at).RegionSize, place_of(at)), (MEM_COMMIT, len, None));
            left(at);
        }
        let shared = asked(0, 3 * LEN, MEM_RESERVE, PAGE_READWRITE);
        for part in [1, 0, 2] {
            let at = asked(shared + part * LEN, LEN, MEM_COMMIT, PAGE_READWRITE);
            locked(name(at), at);
            assert_eq!((committed(at, at + LEN), place_of(at)), (LEN, None));
        }
        [1, 2].into_iter().for_each(|part| unlocked(name(shared + part * LEN)));
        left(shared);
    }

    #[test]
    fn what_the_card_holds_is_dropped_until_it_gives_it_back() {
        let [at, title] = [MEM_RESERVE | MEM_COMMIT, MEM_RESERVE].map(|kind| asked(0, EMPTIED_FROM, kind, PAGE_READWRITE));
        locked(name(at), at);
        assert!(offered(title, title + EMPTIED_FROM));
        let word = |at: usize| unsafe { &mut *((at + 9 * GRAIN) as *mut u64) };
        let taken_now = || [at, title].map(|at| committed(at, at + EMPTIED_FROM));
        [at, title].into_iter().for_each(|at| *word(at) = 5);
        assert_eq!(taken_now(), [GRAIN; 2]);
        emptied();
        assert_eq!((taken_now(), *word(title)), ([0, GRAIN], 5));
        assert_eq!((*word(at), taken_now()), (0, [GRAIN; 2]));
        *word(at) = 6;
        unlocked(name(at));
        emptied();
        assert_eq!((*word(at), taken_now()), (6, [GRAIN; 2]));
        asked(at, EMPTIED_FROM, MEM_COMMIT, PAGE_READWRITE);
        locked(name(at), at);
        assert_eq!((taken_now(), *word(at)), ([0, GRAIN], 0));
        [at, title].into_iter().for_each(left);
    }

    #[test]
    fn a_place_the_card_gives_back_and_gets_again_as_it_was_is_still_there() {
        let at = asked(0, LEN, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
        for (life, allocation) in [name(at), (0, 1), (0, 2)].into_iter().enumerate() {
            locked(allocation, at);
            let word = unsafe { &mut *((at + (3 * life + 2) * GRAIN) as *mut u64) };
            assert_eq!((*word, committed(at, at + LEN)), (0, (life + 1) * GRAIN));
            unlocked(allocation);
        }
        left(at);
    }

    fn seen_half_there_by_several_at_once(asked_for: bool) -> usize {
        use super::super::super::pack::{Kind, Writer};
        use super::super::super::pages::PAGE;
        const BLOCKS: usize = 12;
        const READERS: usize = 8;
        const SPINS: u32 = 200;
        let start = [0x3b00_0000_0000, 0x3c00_0000_0000][usize::from(asked_for)];
        let word = |page: usize| page as u64 * 0x9E37_79B9 | 1;
        let path = std::env::temp_dir().join(format!("coroq-tape-touched-at-once-{}.bin", std::process::id()));
        let writer = Writer::create(&path).expect("a file");
        let each = BLOCK / PAGE;
        for block in 0..BLOCKS {
            let pages = block * each..(block + 1) * each;
            let addresses = pages.clone().map(|page| (start + page * PAGE) as u64);
            let words = std::iter::once(each as u64).chain(addresses).flat_map(u64::to_le_bytes);
            let run: Vec<u8> = words.chain(pages.flat_map(|page| word(page).to_le_bytes().repeat(PAGE / 8))).collect();
            writer.put(Kind::Memory, (start + block * BLOCK) as u64, 0, &run);
        }
        photographed_by(&Reader::open(&path).expect("a recording"));
        assert_eq!(asked(start, BLOCKS * BLOCK, MEM_RESERVE, PAGE_READWRITE), start);
        assert!(offered(start, start + BLOCKS * BLOCK));
        let (come, wrong) = (AtomicUsize::new(0), AtomicUsize::new(0));
        std::thread::scope(|threads| {
            for reader in 0..READERS {
                let (come, wrong) = (&come, &wrong);
                threads.spawn(move || {
                    for grain in 0..BLOCKS * BLOCK / GRAIN {
                        come.fetch_add(1, Relaxed);
                        let mut spins = 0;
                        while come.load(Relaxed) < (grain + 1) * READERS {
                            spins += 1;
                            if spins < SPINS { std::hint::spin_loop() } else { std::thread::yield_now() }
                        }
                        let page = grain * GRAIN / PAGE + (GRAIN / PAGE - 1 - reader);
                        if asked_for && reader == 0 {
                            present(std::iter::once((start + grain * GRAIN, GRAIN))).expect("there");
                        }
                        while asked_for && committed(start + page * PAGE, start + (page + 1) * PAGE) == 0 {
                            std::thread::yield_now();
                        }
                        let seen = unsafe { ((start + page * PAGE + 8 * reader) as *const u64).read_volatile() };
                        wrong.fetch_add(usize::from(seen != word(page)), Relaxed);
                    }
                });
            }
        });
        places_changed().remove(&start);
        assert_ne!(unsafe { VirtualFree(start as *mut _, 0, MEM_RELEASE) }, 0);
        std::fs::remove_file(&path).expect("removed");
        wrong.into_inner()
    }

    #[test]
    fn what_is_touched_by_several_at_once_is_never_seen_half_there() {
        let _alone = one_recording();
        assert_eq!([false, true].map(seen_half_there_by_several_at_once), [0; 2], "taken by a touch, then asked for by one of them");
    }

    #[test]
    fn what_the_title_had_is_there_as_soon_as_it_is_touched() {
        let _alone = one_recording();
        use super::super::super::pack::{Kind, Writer};
        use super::super::super::pages::{PAGE, read};
        const AT: usize = 0x3a00_0000_0000;
        let byte = |page: usize| (page % 251) as u8;
        let run = |pages: &[usize]| {
            let addresses = pages.iter().map(|page| (AT + page * PAGE) as u64);
            let words = std::iter::once(pages.len() as u64).chain(addresses).flat_map(u64::to_le_bytes);
            words.chain(pages.iter().flat_map(|&page| [byte(page); PAGE])).collect::<Vec<u8>>()
        };
        let path = std::env::temp_dir().join(format!("coroq-tape-photograph-{}.bin", std::process::id()));
        let writer = Writer::create(&path).expect("a file");
        for (block, pages) in [[3, 5, 17], [256, 300, 510]].iter().enumerate() {
            writer.put(Kind::Memory, (AT + block * BLOCK) as u64, 0, &run(pages));
        }
        photographed_by(&Reader::open(&path).expect("a recording"));
        assert_eq!(asked(AT, 4 * BLOCK, MEM_RESERVE, PAGE_READWRITE), AT);
        assert!(offered(AT + PAGE, AT + 4 * PAGE) && offered(AT + 5 * PAGE, AT + 3 * BLOCK));
        let shown = |page: usize| unsafe { ((AT + page * PAGE + 9) as *const u8).read_volatile() };
        let pages_taken = || committed(AT, AT + 3 * BLOCK) / PAGE;
        assert_eq!(([3, 2].map(shown), pages_taken()), ([3, 0], 3));
        assert_eq!(([5, 15].map(shown), pages_taken()), ([5, 0], 3 + 11));
        assert!(!offered(AT + 5 * PAGE, AT + 6 * PAGE), "a place with something in it was offered");
        let alone = read_alone();
        present([(AT + 16 * PAGE, 1), (AT + BLOCK - PAGE, PAGE + 1), (AT + 2 * BLOCK, PAGE)].into_iter()).expect("there");
        assert_eq!(pages_taken(), 3 + 11 + 4 * 16);
        assert_eq!(([17, 256, 257, 512].map(shown), read_alone()), ([17, byte(256), 0, 0], alone));
        std::thread::scope(|threads| {
            for page in [300, 510] {
                threads.spawn(move || assert_eq!(shown(page), byte(page)));
            }
        });
        let mut whole_page = [1; PAGE];
        assert!(!read(AT + 40 * PAGE, &mut whole_page));
        whole(AT + 40 * PAGE, PAGE);
        assert!(read(AT + 40 * PAGE, &mut whole_page) && whole_page == [0; PAGE]);
        assert!(offered(AT + 3 * BLOCK + PAGE, AT + 3 * BLOCK + 2 * PAGE) && offered(AT + 3 * BLOCK + 3 * PAGE, AT + 4 * BLOCK));
        whole(AT + 3 * BLOCK, GRAIN);
        assert_eq!(committed(AT + 3 * BLOCK, AT + 4 * BLOCK) / PAGE, 1 + 13);
        [1, 5, 3 * BLOCK / PAGE + 1, 3 * BLOCK / PAGE + 3].into_iter().for_each(|page| _ = places_changed().remove(&(AT + page * PAGE)));
        assert_ne!(unsafe { VirtualFree(AT as *mut _, 0, MEM_RELEASE) }, 0);
        std::fs::remove_file(&path).expect("removed");
    }

    #[test]
    fn the_functions_a_module_looks_for_later_are_found() {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::core::w;
        let module = unsafe { GetModuleHandleW(w!("kernelbase.dll")) } as usize;
        let slots: Vec<usize> = delayed_imports(module).collect();
        assert!(slots.len() > 10 && slots.iter().all(|&slot| slot > module && region(slot).AllocationBase as usize == module));
    }
}
