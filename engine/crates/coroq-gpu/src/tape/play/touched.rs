// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, Once, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_DESC, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_DEFAULT, ID3D12Device, ID3D12Heap,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_DECOMMIT, MEM_PRIVATE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_READWRITE, VirtualAlloc, VirtualFree,
    VirtualQuery,
};

use crate::memory::census;

const GRAIN: usize = 64 << 10;
const LEAST: usize = 1 << 20;
const EMPTIED_FROM: usize = 4 << 20;
const HEADER: usize = 0x3C;
const DELAYED: usize = 24 + 112 + 13 * 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    end: usize,
    of_the_card: bool,
}

#[derive(Default)]
struct Locked {
    names: BTreeMap<(u32, u32), usize>,
    starts: BTreeSet<usize>,
}

static PLACES: RwLock<BTreeMap<usize, Place>> = RwLock::new(BTreeMap::new());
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

pub(super) fn offered(start: usize, end: usize) {
    handled();
    places_changed().insert(start, Place { end, of_the_card: false });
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

fn place_of(at: usize) -> Option<(usize, usize)> {
    places().range(..=at).next_back().map(|(&start, place)| (start, place.end)).filter(|place| at < place.1)
}

fn region(at: usize) -> MEMORY_BASIC_INFORMATION {
    let mut m = MEMORY_BASIC_INFORMATION::default();
    unsafe { VirtualQuery(at as *const _, &mut m, size_of_val(&m)) };
    m
}

fn taken(at: usize) -> bool {
    let Some((start, end)) = place_of(at) else { return false };
    let grain = at / GRAIN * GRAIN;
    let (mut from, end, mut there) = (grain.max(start), end.min(grain + GRAIN), false);
    while from < end {
        let m = region(from);
        if m.RegionSize == 0 {
            break;
        }
        let to = end.min(m.BaseAddress as usize + m.RegionSize);
        let open = match m.State {
            MEM_COMMIT => m.Protect == PAGE_READWRITE,
            MEM_RESERVE => made(from, to),
            _ => false,
        };
        there |= open && (from..to).contains(&at);
        from = to;
    }
    there
}

fn made(from: usize, to: usize) -> bool {
    !unsafe { VirtualAlloc(from as *const _, to - from, MEM_COMMIT, PAGE_READWRITE) }.is_null()
}

fn emptied_at(start: usize, end: usize) -> bool {
    unsafe { VirtualFree(start as *mut c_void, end - start, MEM_DECOMMIT) != 0 }
}

pub(crate) fn emptied() {
    for (&start, place) in places().iter().filter(|(start, place)| place.of_the_card && place.end - *start >= EMPTIED_FROM) {
        emptied_at(start, place.end);
    }
}

pub(crate) fn whole(at: usize, len: usize) {
    for grain in (at / GRAIN * GRAIN..at + len).step_by(GRAIN) {
        taken(grain.max(at));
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
        places_changed().insert(at, Place { end, of_the_card: true });
    }
}

fn unlocked(name: (u32, u32)) {
    let mut locked = LOCKED.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(at) = locked.names.remove(&name) else { return };
    locked.starts.remove(&at);
    if let Some(place) = places_changed().get_mut(&at) {
        place.of_the_card = false;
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
        let [at, title] = [0; 2].map(|at| asked(at, EMPTIED_FROM, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE));
        locked(name(at), at);
        offered(title, title + EMPTIED_FROM);
        let word = |at: usize| unsafe { &mut *((at + 9 * GRAIN) as *mut u64) };
        let taken_now = || [at, title].map(|at| committed(at, at + EMPTIED_FROM));
        [at, title].into_iter().for_each(|at| *word(at) = 5);
        assert_eq!(taken_now(), [GRAIN, EMPTIED_FROM]);
        emptied();
        assert_eq!((taken_now(), *word(title)), ([0, EMPTIED_FROM], 5));
        assert_eq!((*word(at), taken_now()), (0, [GRAIN, EMPTIED_FROM]));
        *word(at) = 6;
        unlocked(name(at));
        emptied();
        assert_eq!((*word(at), taken_now()), (6, [GRAIN, EMPTIED_FROM]));
        asked(at, EMPTIED_FROM, MEM_COMMIT, PAGE_READWRITE);
        locked(name(at), at);
        assert_eq!((taken_now(), *word(at)), ([0, EMPTIED_FROM], 0));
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

    #[test]
    fn the_functions_a_module_looks_for_later_are_found() {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::core::w;
        let module = unsafe { GetModuleHandleW(w!("kernelbase.dll")) } as usize;
        let slots: Vec<usize> = delayed_imports(module).collect();
        assert!(slots.len() > 10 && slots.iter().all(|&slot| slot > module && region(slot).AllocationBase as usize == module));
    }
}
