// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, TryLockError};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
use windows_sys::Win32::System::Memory::{
    GetProcessHeap, HEAP_NO_SERIALIZE, HEAP_ZERO_MEMORY, HeapLock, HeapUnlock, HeapWalk, PROCESS_HEAP_ENTRY,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use super::imports::{self, Names};
use super::past::{self, Past};
use crate::crash::heap_report::{Told, tell};
use crate::crash::unwind::diagnostic_bytes;

const GUARD: [u8; 16] = 0x61BE_8634_206B_B24D_DC76_3B6E_04C1_1DB7_u128.to_le_bytes();
const FILL: u8 = 0xEF;
const HELD: usize = 0x5EA1_ED0B_10C4_C04A;
const GIVEN_BACK: usize = 0x6A11_0C4A_71F0_0D5E;
pub(super) const CALLERS: usize = 4;
const SMALL: usize = 4 << 10;
const LARGE: usize = 1 << 20;
const LARGE_FILLED: usize = 64 << 10;
const RINGS: usize = 16;
const BUSY: u16 = 4;
const NOBODY: Callers = [0; CALLERS];

pub(in crate::crash) type Callers = [usize; CALLERS];

#[repr(C)]
#[derive(Clone, Copy)]
struct Trailer {
    guard: [u8; GUARD.len()],
    asked_by: Callers,
    bytes: usize,
    seal: usize,
}

const TRAILER: usize = size_of::<Trailer>();
const _: () = assert!(TRAILER == 64);

#[derive(Clone, Copy)]
struct Kept {
    block: usize,
    by: Callers,
    thread: u32,
}

struct Ring<const N: usize> {
    next: usize,
    kept: [Kept; N],
}

const NOTHING: Kept = Kept { block: 0, by: NOBODY, thread: 0 };

impl<const N: usize> Ring<N> {
    const EMPTY: Ring<N> = Ring { next: 0, kept: [NOTHING; N] };

    fn take_the_place_of_the_oldest(&mut self, new: Kept) -> Kept {
        let place = &mut self.kept[self.next];
        self.next = (self.next + 1) % N;
        std::mem::replace(place, new)
    }
}

static SMALL_ONES: [Mutex<Ring<512>>; RINGS] = [const { Mutex::new(Ring::EMPTY) }; RINGS];
static LARGE_ONES: Mutex<Ring<64>> = Mutex::new(Ring::EMPTY);

type Allocate = unsafe extern "system" fn(HANDLE, u32, usize) -> *mut c_void;
type Reallocate = unsafe extern "system" fn(HANDLE, u32, *const c_void, usize) -> *mut c_void;
type Free = unsafe extern "system" fn(HANDLE, u32, *const c_void) -> i32;
type Size = unsafe extern "system" fn(HANDLE, u32, *const c_void) -> usize;

static WINDOWS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];

const NAMES: [Names; 4] = [
    [c"HeapAlloc", c"RtlAllocateHeap"],
    [c"HeapReAlloc", c"RtlReAllocateHeap"],
    [c"HeapFree", c"RtlFreeHeap"],
    [c"HeapSize", c"RtlSizeHeap"],
];

fn hooks() -> [usize; 4] {
    [allocate as *const (), reallocate as *const (), free as *const (), size as *const ()].map(|hook| hook as usize)
}

pub(super) fn begin(why: &str, ours_too: bool) -> bool {
    let [ntdll, ..] = imports::system();
    for (place, names) in WINDOWS.iter().zip(NAMES) {
        let Some(at) = imports::found_in(ntdll, names[1]) else { return false };
        place.store(at, Relaxed);
    }
    past::begin();
    let (modules, slots) = imports::hook(NAMES.into_iter().zip(hooks()), ours_too);
    tracing::warn!(
        modules,
        slots,
        ours_too,
        "heap guard: on in this run ({why}); each block the modules ask of Windows' heaps ends with a mark, looked at \
         as the block is given back, and the last blocks given back are kept a while to see what still writes in them; \
         what is found goes to crashes.log with who asked for the block"
    );
    slots > 0
}

fn windows_allocate(heap: HANDLE, flags: u32, bytes: usize) -> *mut c_void {
    unsafe { std::mem::transmute::<usize, Allocate>(WINDOWS[0].load(Relaxed))(heap, flags, bytes) }
}

fn windows_reallocate(heap: HANDLE, flags: u32, block: *const c_void, bytes: usize) -> *mut c_void {
    unsafe { std::mem::transmute::<usize, Reallocate>(WINDOWS[1].load(Relaxed))(heap, flags, block, bytes) }
}

fn windows_free(heap: HANDLE, flags: u32, block: *const c_void) -> i32 {
    unsafe { std::mem::transmute::<usize, Free>(WINDOWS[2].load(Relaxed))(heap, flags, block) & 0xFF }
}

fn windows_size(heap: HANDLE, flags: u32, block: *const c_void) -> usize {
    unsafe { std::mem::transmute::<usize, Size>(WINDOWS[3].load(Relaxed))(heap, flags & HEAP_NO_SERIALIZE, block) }
}

fn code(block: usize, bytes: usize) -> usize {
    block ^ bytes.rotate_left(32)
}

impl Trailer {
    fn write(block: usize, bytes: usize, asked_by: Callers) {
        let trailer = Trailer { guard: GUARD, asked_by, bytes, seal: HELD ^ code(block, bytes) };
        unsafe { ((block + bytes) as *mut Trailer).write_unaligned(trailer) };
        past::note(block, bytes, &asked_by);
    }

    fn read(block: usize, total: usize) -> Option<(Trailer, bool)> {
        let bytes = total.checked_sub(TRAILER).filter(|_| total != usize::MAX)?;
        let at = block.checked_add(bytes)?;
        let trailer = if past::of(block).is_some_and(|noted| noted.bytes == bytes) {
            unsafe { (at as *const Trailer).read_unaligned() }
        } else {
            unsafe { std::mem::transmute::<[u8; TRAILER], Trailer>(diagnostic_bytes(at)?) }
        };
        let state = trailer.seal ^ code(block, bytes);
        (trailer.bytes == bytes && (state == HELD || state == GIVEN_BACK)).then_some((trailer, state == HELD))
    }

    fn seal(&self, block: usize, seal: usize) {
        unsafe { ((block + self.bytes + TRAILER - size_of::<usize>()) as *mut usize).write_unaligned(seal) };
    }

    fn look(&self, block: usize, given_back_by: &Callers) -> bool {
        let damaged = GUARD.iter().zip(self.guard).position(|(&guard, byte)| guard != byte);
        if let Some(n) = damaged {
            self.tell("was written past its end", block, Some(self.bytes + n), given_back_by);
        }
        damaged.is_none()
    }

    fn mend(&self, block: usize) {
        unsafe { ((block + self.bytes) as *mut [u8; GUARD.len()]).write_unaligned(GUARD) };
    }

    fn tell(&self, what: &'static str, block: usize, from: Option<usize>, given_back_by: &Callers) {
        let noted = past::of(block).filter(|noted| noted.bytes == self.bytes);
        let asked_by = noted.map_or(self.asked_by, |noted| noted.asked_by);
        tell(&Told { what, sure: true, block, bytes: self.bytes, from, asked_by: &asked_by, given_back_by });
    }
}

pub(in crate::crash) fn mark_is_whole(block: usize, bytes: usize) -> bool {
    diagnostic_bytes(block + bytes).is_some_and(|mark| mark == GUARD)
}

fn tells_a_lost_mark(block: usize, total: usize, given_back_by: &Callers) -> bool {
    let Some(Past { bytes, asked_by, .. }) = past::of(block) else { return false };
    let lost = total.checked_sub(bytes) == Some(TRAILER);
    if lost {
        let what = "lost its whole mark: written past its end, or given back and asked for again unseen";
        tell(&Told { what, sure: false, block, bytes, from: None, asked_by: &asked_by, given_back_by });
    }
    if lost || !mark_is_whole(block, bytes) {
        past::forget(block);
    }
    lost
}

#[inline(never)]
fn callers() -> Callers {
    let mut frames = [std::ptr::null_mut(); CALLERS];
    unsafe { RtlCaptureStackBackTrace(2, CALLERS as u32, frames.as_mut_ptr(), std::ptr::null_mut()) };
    frames.map(|frame| frame as usize)
}

unsafe extern "system" fn allocate(heap: HANDLE, flags: u32, bytes: usize) -> *mut c_void {
    let block = windows_allocate(heap, flags, bytes.saturating_add(TRAILER));
    if !block.is_null() {
        Trailer::write(block as usize, bytes, callers());
    }
    block
}

unsafe extern "system" fn reallocate(heap: HANDLE, flags: u32, block: *const c_void, bytes: usize) -> *mut c_void {
    let (at, by) = (block as usize, callers());
    let total = if at == 0 { 0 } else { windows_size(heap, flags, block) };
    let before = Trailer::read(at, total);
    match &before {
        Some((trailer, true)) => {
            trailer.look(at, &by);
            past::forget(at);
        }
        Some((trailer, false)) => {
            trailer.tell("was asked for in another size after it was given back", at, None, &by);
            return std::ptr::null_mut();
        }
        None => _ = tells_a_lost_mark(at, total, &by),
    }
    let made = windows_reallocate(heap, flags, block, bytes.saturating_add(TRAILER));
    if made.is_null() {
        return made;
    }
    if let Some((trailer, _)) = before
        && flags & HEAP_ZERO_MEMORY != 0
        && bytes > trailer.bytes
    {
        unsafe { made.cast::<u8>().add(trailer.bytes).write_bytes(0, TRAILER.min(bytes - trailer.bytes)) };
    }
    Trailer::write(made as usize, bytes, by);
    made
}

unsafe extern "system" fn size(heap: HANDLE, flags: u32, block: *const c_void) -> usize {
    let total = windows_size(heap, flags, block);
    match Trailer::read(block as usize, total) {
        Some((trailer, _)) => trailer.bytes,
        None => total,
    }
}

unsafe extern "system" fn free(heap: HANDLE, flags: u32, block: *const c_void) -> i32 {
    let (at, by) = (block as usize, callers());
    let total = if at == 0 { 0 } else { windows_size(heap, flags, block) };
    let Some((trailer, held)) = Trailer::read(at, total) else {
        tells_a_lost_mark(at, total, &by);
        return windows_free(heap, flags, block);
    };
    if !held {
        trailer.tell("was given back twice", at, None, &by);
        return 1;
    }
    trailer.look(at, &by);
    if heap != unsafe { GetProcessHeap() } || flags & HEAP_NO_SERIALIZE != 0 || trailer.bytes > LARGE {
        past::forget(at);
        trailer.seal(at, 0);
        return windows_free(heap, flags, block);
    }
    trailer.seal(at, GIVEN_BACK ^ code(at, trailer.bytes));
    unsafe { (at as *mut u8).write_bytes(FILL, trailer.bytes.min(LARGE_FILLED)) };
    let oldest = keep(Kept { block: at, by, thread: unsafe { GetCurrentThreadId() } }, trailer.bytes);
    if oldest.block != 0 {
        let_go(heap, &oldest);
    }
    1
}

fn keep(new: Kept, bytes: usize) -> Kept {
    fn swap<const N: usize>(ring: &Mutex<Ring<N>>, new: Kept) -> Kept {
        match ring.try_lock() {
            Ok(mut ring) => ring.take_the_place_of_the_oldest(new),
            Err(TryLockError::Poisoned(ring)) => ring.into_inner().take_the_place_of_the_oldest(new),
            Err(TryLockError::WouldBlock) => new,
        }
    }
    if bytes <= SMALL { swap(&SMALL_ONES[new.thread as usize / 4 % RINGS], new) } else { swap(&LARGE_ONES, new) }
}

#[inline(never)]
fn let_go(heap: HANDLE, kept: &Kept) {
    let block = kept.block as *const c_void;
    match Trailer::read(kept.block, windows_size(heap, 0, block)) {
        Some((trailer, _)) => {
            let filled = trailer.bytes.min(LARGE_FILLED);
            let filled = unsafe { std::slice::from_raw_parts(kept.block as *const u8, filled) };
            if filled.iter().fold(0, |all, &byte| all | (byte ^ FILL)) != 0 {
                let from = filled.iter().position(|&byte| byte != FILL);
                trailer.tell("was written after it was given back", kept.block, from, &kept.by);
            }
            trailer.look(kept.block, &kept.by);
            past::forget(kept.block);
            trailer.seal(kept.block, 0);
        }
        None => {
            let noted = past::of(kept.block);
            if !noted.is_some_and(|noted| mark_is_whole(kept.block, noted.bytes)) {
                let what = "was written after it was given back, over its size too";
                let (bytes, asked_by) = noted.map_or((0, NOBODY), |noted| (noted.bytes, noted.asked_by));
                let (block, given_back_by) = (kept.block, &kept.by);
                tell(&Told { what, sure: true, block, bytes, from: None, asked_by: &asked_by, given_back_by });
                past::forget(kept.block);
            }
        }
    }
    windows_free(heap, 0, block);
}

pub(super) fn walk() -> bool {
    let heap = unsafe { GetProcessHeap() };
    let (mut entry, mut whole) = (PROCESS_HEAP_ENTRY::default(), true);
    if unsafe { HeapLock(heap) } == 0 {
        return whole;
    }
    while unsafe { HeapWalk(heap, &mut entry) } != 0 {
        if entry.wFlags & BUSY == 0 {
            continue;
        }
        let (block, total) = (entry.lpData as usize, windows_size(heap, HEAP_NO_SERIALIZE, entry.lpData));
        match Trailer::read(block, total) {
            Some((trailer, true)) if !trailer.look(block, &NOBODY) => {
                trailer.mend(block);
                whole = false;
            }
            None => whole &= !tells_a_lost_mark(block, total, &NOBODY),
            Some(_) => {}
        }
    }
    unsafe { HeapUnlock(heap) };
    whole
}

pub(in crate::crash) fn ours(pc: usize) -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::RtlLookupFunctionEntry;

    if WINDOWS[0].load(Relaxed) == 0 {
        return false;
    }
    let mut base = 0;
    let entry = unsafe { RtlLookupFunctionEntry(pc as u64, &mut base, std::ptr::null_mut()) };
    let start = (!entry.is_null()).then(|| base as usize + unsafe { (*entry).BeginAddress } as usize);
    start.is_some_and(|start| start == let_go as *const () as usize || hooks().contains(&start))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{BYTES, CHILD, WENT_ON, block, give_back, in_a_child, our_name, variables, went_on};
    use super::super::{GUARD, WALK_EVERY};
    use super::*;
    use crate::crash::HEAP_CORRUPTION;
    use crate::crash::child::{Told, end, told_by_this_test};
    use crate::crash::heap_report::WATCH_THE_NEXT_RUN;
    use std::ffi::OsStr;
    use std::time::Instant;
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
    use windows_sys::Win32::System::Memory::{HeapAlloc, HeapCreate, HeapFree, HeapReAlloc, HeapSize};

    const START: &str = "Indica: heap guard: a block of 100 bytes at 0x";
    const PAST_A_LIBRARY_S_BLOCK: [&str; 3] = [
        " was written past its end, from its byte 101\n",
        "\n  asked for by ucrtbase.dll+0x",
        "\n  given back by ucrtbase.dll+0x",
    ];

    fn guarded(more: &[(&str, &OsStr)]) -> Told {
        let told = told_by_this_test(&variables(&[&[(GUARD, "1".as_ref())], more].concat()));
        assert!(told.log.contains("heap guard: on in this run (COROQ_HEAP_GUARD=1)"), "{}", told.log);
        told
    }

    fn a_child_goes_on(entries: usize, what: &str) {
        goes_on(guarded(&[]), entries, what);
    }

    fn a_library_writes_past_its_block() {
        let library = unsafe { LoadLibraryW(windows_sys::core::w!("ucrtbase.dll")) } as usize;
        let [ask, give_back] = [c"malloc", c"free"].map(|name| imports::found_in(library, name).unwrap());
        unsafe {
            let block = std::mem::transmute::<usize, extern "C" fn(usize) -> *mut u8>(ask)(BYTES);
            block.add(BYTES + 1).write(7);
            std::mem::transmute::<usize, extern "C" fn(*mut u8)>(give_back)(block);
        }
    }

    fn ends_well() {
        super::super::the_run_ends_well();
        coroq_base::logging::flush();
        end(WENT_ON);
    }

    fn goes_on(told: Told, entries: usize, what: &str) {
        assert!(told.watches_the_next_run);
        let ours = our_name();
        let (asked, back) = (format!("\n  asked for by {ours}+0x"), format!("\n  given back by {ours}+0x"));
        went_on(told, START, entries, &[what, &asked, &back]);
    }

    #[test]
    fn a_byte_past_the_end_is_told_with_who_asked_for_the_block() {
        in_a_child(|| {
            for heap in unsafe { [GetProcessHeap(), HeapCreate(0, 0, 0)] } {
                let block = block(heap);
                unsafe { block.add(BYTES).write(7) };
                give_back(heap, block);
            }
        });
        a_child_goes_on(2, " was written past its end, from its byte 100\n");
    }

    #[test]
    fn the_run_after_damaged_memory_is_guarded() {
        if std::env::var_os(CHILD).is_some() {
            let folder = std::path::PathBuf::from(std::env::var_os("COROQ_LOG_DIR").unwrap());
            std::fs::write(folder.join(WATCH_THE_NEXT_RUN), "").unwrap();
        }
        in_a_child(|| {
            a_library_writes_past_its_block();
            if super::super::guarded().is_none() {
                coroq_base::logging::flush();
                end(WENT_ON);
            }
        });
        let told = told_by_this_test(&variables(&[]));
        assert!(told.log.contains("heap guard: on in this run (the last one found damaged memory; "), "{}", told.log);
        assert!(told.watches_the_next_run);
        went_on(told, START, 1, &PAST_A_LIBRARY_S_BLOCK);
        for (name, value) in [(GUARD, "0"), ("BENCHMARK_RUN_DIR", "a measured run")] {
            let told = told_by_this_test(&variables(&[(name, value.as_ref())]));
            assert!(told.watches_the_next_run && !told.log.contains("heap guard:"), "{name}: {}", told.log);
        }
    }

    #[test]
    fn the_blocks_of_the_engine_can_be_left_out() {
        in_a_child(|| {
            assert!(begin("a test", false));
            for heap in unsafe { [GetProcessHeap(), HeapCreate(0, 0, 0)] } {
                let ours = block(heap);
                unsafe { ours.add(BYTES).write(7) };
                give_back(heap, ours);
            }
            a_library_writes_past_its_block();
            end(WENT_ON);
        });
        let Told { child, crashes, .. } = told_by_this_test(&variables(&[]));
        assert_eq!((child.code, crashes.matches(START).count()), (Some(WENT_ON as i32), 1), "{crashes}");
        assert!(PAST_A_LIBRARY_S_BLOCK.iter().all(|part| crashes.contains(part)), "{crashes}");
    }

    #[test]
    fn a_crash_of_a_guarded_run_says_so_and_leaves_the_next_run_alone() {
        in_a_child(|| {
            use windows_sys::Win32::System::Diagnostics::Debug::RaiseException;

            let heap = unsafe { GetProcessHeap() };
            let block = block(heap);
            unsafe { block.add(BYTES).write(7) };
            give_back(heap, block);
            unsafe { RaiseException(HEAP_CORRUPTION as u32, 1, 0, std::ptr::null()) };
        });
        let Told { child, reports, watches_the_next_run, .. } = guarded(&[]);
        assert_eq!((child.code, reports.len()), (Some(HEAP_CORRUPTION), 1), "{}", child.stderr);
        assert!(!watches_the_next_run && !reports[0].contains("\nhint: "), "{}", reports[0]);
        assert!(reports[0].contains("\nheap guard: on, 1 damaged blocks found before this one; "), "{}", reports[0]);
    }

    #[test]
    fn a_guarded_run_that_falls_leaves_the_next_run_alone() {
        in_a_child(|| {
            let heap = unsafe { GetProcessHeap() };
            let block = block(heap);
            unsafe { block.add(BYTES).write(7) };
            give_back(heap, block);
            unsafe { std::ptr::without_provenance_mut::<u8>(8).write_volatile(7) };
        });
        let Told { child, crashes, watches_the_next_run, .. } = guarded(&[]);
        let parts = [START, "unhandled exception 0xc0000005 at ", "(write 0x8: "];
        assert!(parts.iter().all(|part| crashes.contains(part)), "{}\n{crashes}", child.stderr);
        assert!(!watches_the_next_run);
    }

    #[test]
    fn a_write_over_the_whole_mark_is_told_as_not_sure_and_leaves_the_next_run_alone() {
        in_a_child(|| {
            for heap in unsafe { [GetProcessHeap(), HeapCreate(0, 0, 0)] } {
                let block = block(heap);
                unsafe { block.add(BYTES).write_bytes(0x5A, TRAILER) };
                give_back(heap, block);
            }
            ends_well();
        });
        let Told { child, crashes, watches_the_next_run, .. } = guarded(&[]);
        assert_eq!((child.code, watches_the_next_run), (Some(WENT_ON as i32), false), "{}", child.stderr);
        assert!(!crashes.contains(START), "{crashes}");
        let ours = our_name();
        let (asked, back) = (format!("\n  asked for by {ours}+0x"), format!("\n  given back by {ours}+0x"));
        let lost = " lost its whole mark: written past its end, or ";
        for part in ["Indica: heap guard, not sure: a block of 100 bytes at 0x", lost, &asked, &back] {
            assert_eq!(crashes.matches(part).count(), 2, "no {part:?} in\n{crashes}");
        }
    }

    #[test]
    fn a_crash_tells_who_asked_for_the_blocks_beside_the_damage() {
        in_a_child(|| {
            const LONG: usize = 20_000;
            let heap = unsafe { HeapCreate(0, 0, 0) };
            let mut blocks: Vec<usize> = (0..8).map(|_| unsafe { HeapAlloc(heap, 0, LONG) } as usize).collect();
            blocks.sort_unstable();
            let pairs = blocks.windows(2).map(|pair| (pair[0], pair[1]));
            let (short, beside) = pairs.min_by_key(|(first, second)| second - first).unwrap();
            unsafe { ((short + LONG) as *mut u8).write_bytes(0x5A, beside - short - LONG) };
            give_back(heap, beside as *mut u8);
        });
        let Told { child, crashes, reports, .. } = guarded(&[]);
        assert_eq!((child.code, reports.len()), (Some(HEAP_CORRUPTION), 1), "{}\n{crashes}", child.stderr);
        for told in [&crashes, &reports[0]] {
            let (_, first) = told.split_once("\n  guarded block of 20000 bytes at 0x").expect(told);
            assert!(first.contains(&format!(", its mark OVERWRITTEN, asked for by {}+0x", our_name())), "{told}");
            assert!(first.contains("\n  guarded block of 20000 bytes at 0x"), "{told}");
            assert!(first.contains(", its mark whole, asked for by "), "{told}");
        }
    }

    #[test]
    fn a_write_after_the_block_was_given_back_is_told_with_who_gave_it_back() {
        in_a_child(|| {
            let heap = unsafe { GetProcessHeap() };
            let gone = block(heap);
            give_back(heap, gone);
            unsafe { gone.add(40).write(7) };
            (0..600).for_each(|_| give_back(heap, block(heap)));
        });
        a_child_goes_on(1, " was written after it was given back, from its byte 40\n");
    }

    #[test]
    fn a_block_given_back_twice_is_told_and_does_not_reach_windows() {
        in_a_child(|| {
            let heap = unsafe { GetProcessHeap() };
            let block = block(heap);
            give_back(heap, block);
            give_back(heap, block);
        });
        a_child_goes_on(1, " was given back twice\n");
    }

    #[test]
    fn a_block_that_is_never_given_back_is_found_by_a_walk() {
        in_a_child(|| unsafe { block(GetProcessHeap()).add(BYTES + 9).write(7) });
        let Told { child, crashes, log, .. } = guarded(&[(WALK_EVERY, "1".as_ref())]);
        assert_eq!(child.code, Some(WENT_ON as i32), "{}", child.stderr);
        assert_eq!(crashes.matches(START).count(), 1, "{crashes}");
        assert!(crashes.contains(" was written past its end, from its byte 109\n"), "{crashes}");
        assert!(crashes.contains("\n  given back by\n"), "{crashes}");
        assert!(log.contains("1 damaged blocks found so far, 0 before"), "{log}");
    }

    #[test]
    fn the_modules_see_the_sizes_they_asked_for() {
        in_a_child(|| {
            const CABINET: windows_sys::core::PCWSTR = windows_sys::core::w!("cabinet.dll");
            let bytes = |block: *mut u8, len| unsafe { std::slice::from_raw_parts(block, len) }.to_vec();
            for heap in unsafe { [GetProcessHeap(), HeapCreate(0, 0, 0)] } {
                let long = unsafe {
                    let short: *mut u8 = HeapAlloc(heap, HEAP_ZERO_MEMORY, BYTES).cast();
                    assert_eq!((HeapSize(heap, 0, short.cast()), bytes(short, BYTES)), (BYTES, vec![0; BYTES]));
                    short.write_bytes(7, BYTES);
                    HeapReAlloc(heap, HEAP_ZERO_MEMORY, short.cast(), 5000)
                };
                assert_eq!(unsafe { HeapSize(heap, 0, long) }, 5000);
                assert_eq!(bytes(long.cast(), 5000), [vec![7; BYTES], vec![0; 5000 - BYTES]].concat());
                assert_eq!(unsafe { HeapFree(heap, 0, long) }, 1);
                assert_eq!(unsafe { HeapFree(heap, 0, std::ptr::null()) }, 1);
            }
            let before = imports::slots();
            assert!(!unsafe { LoadLibraryW(CABINET) }.is_null());
            assert!(imports::slots() > before, "{before}");
            assert!(ours(free as *const () as usize + 1) && !ours(callers as *const () as usize + 1));
            ends_well();
        });
        let Told { child, crashes, watches_the_next_run, .. } = guarded(&[]);
        assert_eq!((child.code, crashes.as_str()), (Some(WENT_ON as i32), ""), "{}", child.stderr);
        assert!(!watches_the_next_run);
    }

    #[test]
    #[ignore = "a measure, to run alone"]
    fn what_a_block_costs() {
        const PAIRS: usize = 200_000;
        fn work() {
            let heap = unsafe { GetProcessHeap() };
            let mut held = [std::ptr::null_mut(); 64];
            for n in 0..PAIRS {
                let place = &mut held[n * 7 % 64];
                unsafe {
                    HeapFree(heap, 0, *place);
                    *place = HeapAlloc(heap, 0, 24 + n * 37 % 800);
                }
            }
        }
        let pair = |threads: usize| {
            let started = Instant::now();
            std::thread::scope(|scope| (0..threads).for_each(|_| _ = scope.spawn(work)));
            started.elapsed().as_nanos() as usize / PAIRS
        };
        let before = [1, 4, 8].map(pair);
        assert!(begin("a measure", true));
        eprintln!("ns a block, with 1, 4 and 8 threads: {before:?}; with the guard: {:?}", [1, 4, 8].map(pair));
    }
}
