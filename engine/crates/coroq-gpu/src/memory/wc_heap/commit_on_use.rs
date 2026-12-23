// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};

use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_DECOMMIT, VirtualAlloc, VirtualFree};

const PAGE: usize = 4096;

static ALLOCATOR: AtomicUsize = AtomicUsize::new(0);
static RANGE: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static PROTECT: AtomicUsize = AtomicUsize::new(0);
static LIVE: Mutex<BTreeMap<usize, Allocation>> = Mutex::new(BTreeMap::new());
static KEPT: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
static ANY_KEPT: AtomicBool = AtomicBool::new(false);
static COUNTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
const COMMITS: usize = 4;
const COMMIT_NS: usize = 5;
const DECOMMITS: usize = 6;
const DECOMMIT_NS: usize = 7;

struct Allocation {
    len: usize,
    counted: bool,
}

pub(crate) const SMALL: usize = 64 << 10;
pub(crate) const BLOCK: usize = 64 << 10;

static TOUCH: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
const DEFERRED: usize = 0;
const TOUCHES: usize = 1;
const TOUCHED_BYTES: usize = 2;
const KERNEL_BYTES: usize = 3;

pub fn touch_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = chosen(std::env::var("COROQ_WC_COMMIT_ON_TOUCH").ok().as_deref());
        tracing::info!(
            on,
            "write-combined heap: an allocation over {} KiB {} (COROQ_WC_COMMIT_ON_TOUCH=1: committed at its first \
             touch)",
            SMALL >> 10,
            if on { "is committed at its first touch, 64 KiB at a time" } else { "is committed whole when handed out" }
        );
        on
    })
}

fn chosen(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

pub(crate) fn touch_figures() -> [u64; 4] {
    TOUCH.each_ref().map(|c| c.load(Relaxed))
}

pub(crate) fn touch_block(page: usize, at: usize, len: usize) -> (usize, usize) {
    let (start, end) = (at & !(PAGE - 1), (at + len).next_multiple_of(PAGE));
    if page < start || page >= end {
        return (page, page + PAGE);
    }
    let block = page & !(BLOCK - 1);
    (block.max(start), (block + BLOCK).min(end))
}

pub(crate) fn before_kernel_write(at: usize, len: usize) {
    let (base, end) = (RANGE[0].load(Relaxed), RANGE[1].load(Relaxed));
    if base == 0 || len == 0 || !touch_on() {
        return;
    }
    let from = (at & !(PAGE - 1)).max(base);
    let to = at.saturating_add(len).next_multiple_of(PAGE).min(end);
    if from >= to {
        return;
    }
    let commit = || unsafe { VirtualAlloc(from as *const _, to - from, MEM_COMMIT, PROTECT.load(Relaxed) as u32) };
    let mut done = commit();
    if done.is_null() {
        let first = std::cell::Cell::new(Some(crate::memory::commit::last_code()));
        done = crate::memory::commit::for_title("a kernel write into the write-combined heap", (to - from) as u64, || {
            if let Some(code) = first.take() {
                return Err(code);
            }
            let d = commit();
            if d.is_null() { Err(crate::memory::commit::last_code()) } else { Ok(d) }
        })
        .unwrap_or(std::ptr::null_mut());
    }
    if done.is_null() {
        COUNTS[3].fetch_add(1, Relaxed);
    } else {
        TOUCH[KERNEL_BYTES].fetch_add((to - from) as u64, Relaxed);
    }
}
static FIGURES_FRAME: AtomicU64 = AtomicU64::new(0);

pub fn arm(allocator: usize) {
    ALLOCATOR.store(allocator, Relaxed);
}

pub fn on_demand(kind: u32, flags: u64, protect: u32) -> bool {
    ALLOCATOR.load(Relaxed) != 0 && crate::memory::regions::is_wc_heap(kind, flags, protect)
}

pub fn reserved(base: usize, len: usize, protect: u32) {
    PROTECT.store(protect as usize, Relaxed);
    RANGE[1].store(base + len, Relaxed);
    RANGE[0].store(base, Relaxed);
    crate::memory::commit::start();
    touch_on();
    install();
}

fn in_range(at: usize) -> bool {
    let base = RANGE[0].load(Relaxed);
    base != 0 && base <= at && at < RANGE[1].load(Relaxed)
}

fn live() -> std::sync::MutexGuard<'static, BTreeMap<usize, Allocation>> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

fn pages(at: usize, len: usize) -> (usize, usize) {
    (at & !(PAGE - 1), (at + len).next_multiple_of(PAGE))
}

fn charge(live: &mut BTreeMap<usize, Allocation>, counts: &[AtomicU64; 8], at: usize) {
    let Some(entry) = live.get_mut(&at).filter(|entry| !entry.counted) else {
        return;
    };
    entry.counted = true;
    let (from, to) = pages(at, entry.len);
    let now = counts[0].fetch_add((to - from) as u64, Relaxed) + (to - from) as u64;
    counts[1].fetch_max(now, Relaxed);
}

fn freeing_with(
    live: &mut BTreeMap<usize, Allocation>,
    counts: &[AtomicU64; 8],
    at: usize,
    decommit: impl FnOnce(usize, usize),
) {
    let Some(Allocation { len, counted }) = live.remove(&at) else {
        return;
    };
    let below = live.range(..at).next_back().map_or(0, |(&a, entry)| a + entry.len);
    let above = live.range(at..).next().map_or(usize::MAX, |(&a, _)| a);
    let (start, end) = pages(at, len);
    let from = start.max(below.next_multiple_of(PAGE));
    let to = end.min(above & !(PAGE - 1));
    if counted {
        counts[0].fetch_sub((end - start) as u64, Relaxed);
    }
    if from < to {
        let started = std::time::Instant::now();
        decommit(from, to - from);
        counts[DECOMMIT_NS].fetch_add(started.elapsed().as_nanos() as u64, Relaxed);
        counts[DECOMMITS].fetch_add(1, Relaxed);
    }
}

pub fn allocated(allocator: usize, at: usize, len: usize) {
    if at == 0 || allocator != ALLOCATOR.load(Relaxed) || !in_range(at) {
        return;
    }
    let len = len.max(1);
    let (from, to) = pages(at, len);
    let mut live = live();
    live.insert(at, Allocation { len, counted: false });
    if len > SMALL && touch_on() {
        TOUCH[DEFERRED].fetch_add(1, Relaxed);
        charge(&mut live, &COUNTS, at);
        return;
    }
    let started = std::time::Instant::now();
    let commit = || unsafe { VirtualAlloc(from as *const _, to - from, MEM_COMMIT, PROTECT.load(Relaxed) as u32) };
    let mut done = commit();
    COUNTS[COMMIT_NS].fetch_add(started.elapsed().as_nanos() as u64, Relaxed);
    COUNTS[COMMITS].fetch_add(1, Relaxed);
    if done.is_null() {
        let code = crate::memory::commit::last_code();
        drop(live);
        let first = std::cell::Cell::new(Some(code));
        done = crate::memory::commit::for_title("the write-combined heap's allocation", (to - from) as u64, || {
            if let Some(code) = first.take() {
                return Err(code);
            }
            let d = commit();
            if d.is_null() { Err(crate::memory::commit::last_code()) } else { Ok(d) }
        })
        .unwrap_or(std::ptr::null_mut());
        if done.is_null() {
            let error = std::io::Error::last_os_error();
            COUNTS[3].fetch_add(1, Relaxed);
            tracing::error!(at = format_args!("{at:#x}"), len, %error, "write-combined heap: an allocation's pages could not be committed");
            return;
        }
        charge(&mut self::live(), &COUNTS, at);
        return;
    }
    charge(&mut live, &COUNTS, at);
}

pub fn freeing(allocator: usize, at: usize) {
    if at == 0 || allocator != ALLOCATOR.load(Relaxed) || !in_range(at) {
        return;
    }
    let mut gone = None;
    freeing_with(&mut live(), &COUNTS, at, |from, size| {
        if !decommitted(from, size) {
            keep(from, size);
        }
        gone = Some((from, size));
    });
    if let Some((from, size)) = gone {
        crate::memory::shadow::object_bytes_changed(from, size);
    }
}

fn decommitted(from: usize, size: usize) -> bool {
    unsafe { VirtualFree(from as *mut _, size, MEM_DECOMMIT) != 0 }
}

fn keep(from: usize, size: usize) {
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if !kept.iter().any(|&(at, len)| at <= from && from + size <= at + len) {
        kept.push((from, size));
        ANY_KEPT.store(true, Relaxed);
    }
}

fn unused(live: &BTreeMap<usize, Allocation>, from: usize, to: usize) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut at = from;
    let below = live.range(..from).next_back();
    for (&start, entry) in below.into_iter().chain(live.range(from..to)) {
        let (start, end) = pages(start, entry.len);
        if start > at {
            found.push((at, start - at));
        }
        at = at.max(end);
    }
    if at < to {
        found.push((at, to - at));
    }
    found
}

pub(crate) fn commit_around(at: usize, len: usize) {
    if len == 0 || !in_range(at) || !in_range(at + len - 1) {
        return;
    }
    let live = live();
    for (from, size) in unused(&live, at, at + len) {
        if unsafe { VirtualAlloc(from as *const _, size, MEM_COMMIT, PROTECT.load(Relaxed) as u32) }.is_null() {
            return;
        }
        keep(from, size);
    }
}

pub(crate) fn give_back_kept() {
    if !ANY_KEPT.load(Relaxed) {
        return;
    }
    let live = live();
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    kept.retain(|&(from, size)| {
        let given: Vec<bool> = unused(&live, from, from + size).into_iter().map(|(from, size)| decommitted(from, size)).collect();
        given.contains(&false)
    });
    ANY_KEPT.store(!kept.is_empty(), Relaxed);
}

pub(crate) fn figures() -> Option<([u64; 4], [f64; 4])> {
    if RANGE[0].load(Relaxed) == 0 {
        return None;
    }
    let now = crate::submission::queue::presented();
    let frames = now.saturating_sub(FIGURES_FRAME.swap(now, Relaxed)).max(1) as f64;
    let per_frame = [COMMITS, COMMIT_NS, DECOMMITS, DECOMMIT_NS].map(|i| {
        let n = COUNTS[i].swap(0, Relaxed) as f64 / frames;
        if i == COMMIT_NS || i == DECOMMIT_NS { n / 1e6 } else { n }
    });
    Some((std::array::from_fn(|i| COUNTS[i].load(Relaxed)), per_frame))
}

fn install() {
    use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, NTSTATUS};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
    };
    unsafe extern "system" fn outside(info: *mut EXCEPTION_POINTERS) -> i32 {
        let r = unsafe { &*(*info).ExceptionRecord };
        if r.ExceptionCode != EXCEPTION_ACCESS_VIOLATION as NTSTATUS || r.NumberParameters < 2 {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let (what, at) = (r.ExceptionInformation[0], r.ExceptionInformation[1]);
        if what > 1 || !in_range(at) {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let page = at & !(PAGE - 1);
        let inside = if touch_on() {
            LIVE.try_lock().ok().and_then(|live| {
                live.range(..=at)
                    .next_back()
                    .filter(|&(&a, entry)| at < a + entry.len)
                    .map(|(&a, entry)| (a, entry.len))
            })
        } else {
            None
        };
        let (from, to) = inside.map_or((page, page + PAGE), |(a, n)| touch_block(page, a, n));
        let commit =
            || unsafe { !VirtualAlloc(from as *const _, to - from, MEM_COMMIT, PROTECT.load(Relaxed) as u32).is_null() };
        if !crate::memory::commit::in_handler(commit) {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        if inside.is_some() {
            TOUCH[TOUCHES].fetch_add(1, Relaxed);
            TOUCH[TOUCHED_BYTES].fetch_add((to - from) as u64, Relaxed);
            return EXCEPTION_CONTINUE_EXECUTION;
        }
        if COUNTS[2].fetch_add(1, Relaxed) < 8 {
            tracing::warn!(
                at = format_args!("{at:#x}"),
                code = format_args!("{:#x}", r.ExceptionAddress as usize),
                write = what == 1,
                "write-combined heap: an uncommitted page was accessed and committed"
            );
        }
        EXCEPTION_CONTINUE_EXECUTION
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        AddVectoredExceptionHandler(1, Some(outside));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zero_counts() -> [AtomicU64; 8] {
        [const { AtomicU64::new(0) }; 8]
    }

    fn hand_out(
        live: &mut BTreeMap<usize, Allocation>,
        counts: &[AtomicU64; 8],
        at: usize,
        len: usize,
        committed: bool,
    ) {
        live.insert(at, Allocation { len, counted: false });
        if committed {
            charge(live, counts, at);
        }
    }

    #[test]
    fn refused_commit_keeps_the_shared_page_and_never_goes_below_zero() {
        let base = 0x10000;
        let half = PAGE / 2;
        for (refused, neighbour) in [(base, base + half), (base + half, base)] {
            let mut live = BTreeMap::new();
            let counts = zero_counts();
            hand_out(&mut live, &counts, refused, half, false);
            assert!(!live[&refused].counted);
            assert_eq!(counts[0].load(Relaxed), 0);
            assert_eq!(counts[1].load(Relaxed), 0);
            hand_out(&mut live, &counts, neighbour, half, true);
            assert_eq!(counts[0].load(Relaxed), PAGE as u64);
            freeing_with(&mut live, &counts, neighbour, |_, _| panic!("shared page still in use"));
            assert_eq!(counts[0].load(Relaxed), 0);
            assert_eq!(counts[DECOMMITS].load(Relaxed), 0);
            let mut decommitted = None;
            freeing_with(&mut live, &counts, refused, |from, size| decommitted = Some((from, size)));
            assert_eq!(decommitted, Some((base, PAGE)));
            assert!(live.is_empty());
            assert_eq!(counts[0].load(Relaxed), 0);
            assert_eq!(counts[DECOMMITS].load(Relaxed), 1);
        }
    }

    #[test]
    fn freeing_a_refused_commit_first_keeps_the_neighbours_charge_and_page() {
        let mut live = BTreeMap::new();
        let counts = zero_counts();
        let base = 0x10000;
        let other = base + PAGE / 2;
        hand_out(&mut live, &counts, base, PAGE / 2, true);
        hand_out(&mut live, &counts, other, PAGE, false);
        let mut freed = Vec::new();
        freeing_with(&mut live, &counts, other, |from, size| freed.push((from, size)));
        assert_eq!(freed, [(base + PAGE, PAGE)]);
        assert_eq!(counts[0].load(Relaxed), PAGE as u64);
        freeing_with(&mut live, &counts, base, |from, size| freed.push((from, size)));
        assert_eq!(freed, [(base + PAGE, PAGE), (base, PAGE)]);
        assert_eq!(counts[0].load(Relaxed), 0);
    }

    #[test]
    fn what_no_allocation_holds_is_found_page_by_page() {
        let base = 0x10000;
        let mut live = BTreeMap::new();
        assert_eq!(unused(&live, base, base + 8 * PAGE), [(base, 8 * PAGE)]);
        live.insert(base - PAGE, Allocation { len: PAGE + 1, counted: true });
        live.insert(base + 2 * PAGE + 8, Allocation { len: PAGE, counted: true });
        live.insert(base + 4 * PAGE, Allocation { len: 16, counted: false });
        live.insert(base + 7 * PAGE + 8, Allocation { len: 4 * PAGE, counted: true });
        assert_eq!(
            unused(&live, base, base + 8 * PAGE),
            [(base + PAGE, PAGE), (base + 5 * PAGE, 2 * PAGE)],
            "a page belongs to whatever holds one byte of it"
        );
        assert!(unused(&live, base + 2 * PAGE, base + 4 * PAGE).is_empty());
        assert_eq!(unused(&live, base - 2 * PAGE, base), [(base - 2 * PAGE, PAGE)]);
    }

    #[test]
    fn a_live_neighbour_keeps_the_shared_page_until_both_are_freed() {
        let mut live = BTreeMap::new();
        let counts = zero_counts();
        let base = 0x10000;
        hand_out(&mut live, &counts, base, PAGE / 2, true);
        hand_out(&mut live, &counts, base + PAGE / 2, PAGE / 2, true);
        charge(&mut live, &counts, base);
        assert_eq!(counts[0].load(Relaxed), (PAGE * 2) as u64);
        assert_eq!(counts[1].load(Relaxed), (PAGE * 2) as u64);
        let mut decommitted = None;
        freeing_with(&mut live, &counts, base, |from, size| decommitted = Some((from, size)));
        assert_eq!(decommitted, None);
        assert_eq!(counts[0].load(Relaxed), PAGE as u64);
        freeing_with(&mut live, &counts, base + PAGE / 2, |from, size| decommitted = Some((from, size)));
        assert_eq!(decommitted, Some((base, PAGE)));
        assert_eq!(counts[0].load(Relaxed), 0);
        assert_eq!(counts[1].load(Relaxed), (PAGE * 2) as u64);
        assert_eq!(counts[DECOMMITS].load(Relaxed), 1);
    }
}
