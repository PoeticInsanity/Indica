// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::alloc::{GlobalAlloc, Layout, System};
use std::ffi::{c_long, c_void};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};

pub(crate) mod quiet;
#[cfg_attr(feature = "diagnostics", allow(dead_code))]
pub(crate) mod sites;

unsafe extern "C" {
    fn mi_is_in_heap_region(p: *const c_void) -> bool;
    fn mi_collect(force: bool);
    fn mi_option_set_default(option: i32, value: c_long);
    fn mi_stats_get(stats: *mut c_void) -> bool;
}

const MI_OPTION_PURGE_DELAY: i32 = 15;
const MI_OPTION_PAGE_COMMIT_ON_DEMAND: i32 = 40;

const MI_STATS_VERSION: i64 = 5;
const MI_STATS_WORDS: usize = 546;
const MI_STATS_COMMITTED_PEAK: usize = 9;
const MI_STATS_COMMITTED_NOW: usize = 10;
const MI_STATS_PURGED: usize = 12;

pub(crate) const PURGE_DELAY_MS: c_long = 200;

static TUNED: AtomicBool = AtomicBool::new(false);

pub(crate) const ROOMY: u64 = 24 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Auto,
    System,
    Mimalloc,
}

pub(crate) fn asked(value: &[u16]) -> Asked {
    let trimmed = unblanked(value);
    if same(trimmed, "system") || same(trimmed, "0") {
        Asked::System
    } else if same(trimmed, "mimalloc") || same(trimmed, "1") {
        Asked::Mimalloc
    } else {
        Asked::Auto
    }
}

pub(crate) fn chooses_mimalloc(asked: Asked, total: u64, emulated: Option<u64>, job_limit: Option<u64>) -> bool {
    match asked {
        Asked::System => false,
        Asked::Mimalloc => true,
        Asked::Auto => {
            let memory = emulated.map_or(total, |e| e.min(total));
            memory > ROOMY && job_limit.is_none_or(|limit| limit > ROOMY)
        }
    }
}

pub(crate) fn tuned(value: &[u16]) -> bool {
    let value = unblanked(value);
    ["1", "on", "true", "yes"].iter().any(|word| same(value, word))
}

fn tune_mimalloc() {
    unsafe {
        mi_option_set_default(MI_OPTION_PURGE_DELAY, PURGE_DELAY_MS);
        mi_option_set_default(MI_OPTION_PAGE_COMMIT_ON_DEMAND, 1);
    }
}

static CHOICE: AtomicU8 = AtomicU8::new(0);
const SYSTEM: u8 = 1;
const MIMALLOC: u8 = 2;

#[inline]
fn on() -> bool {
    match CHOICE.load(Relaxed) {
        SYSTEM => false,
        MIMALLOC => true,
        _ => choose(),
    }
}

#[cold]
fn choose() -> bool {
    let mut value = [0u16; 32];
    let asked = asked(env(&wide::<19>("COROQ_ALLOCATOR"), &mut value));
    let mut emulate = [0u16; 32];
    let emulated = mb(env(&wide::<24>("COROQ_RAM_EMULATE_MB"), &mut emulate)).map(|mb| mb << 20);
    let mi = chooses_mimalloc(asked, total_memory(), emulated, job_limit());
    if mi {
        let mut tune = [0u16; 8];
        if tuned(env(&wide::<23>("COROQ_MIMALLOC_TUNE"), &mut tune)) {
            tune_mimalloc();
            TUNED.store(true, Relaxed);
        }
    }
    let wanted = if mi { MIMALLOC } else { SYSTEM };
    match CHOICE.compare_exchange(0, wanted, Relaxed, Relaxed) {
        Ok(_) => mi,
        Err(stood) => stood == MIMALLOC,
    }
}

pub fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        log_choice();
        quiet::start();
    });
}

fn log_choice() {
    let mi = on();
    let tuned = TUNED.load(Relaxed);
    tracing::info!(
        mimalloc = mi,
        tuned,
        "engine heap: {} (COROQ_ALLOCATOR=system|mimalloc|auto; auto, the default, takes mimalloc above 24 GiB of \
         memory; the title's memory stays on the system's heap){}",
        if mi { "mimalloc for the engine's own blocks" } else { "the system's heap, as before" },
        match (mi, tuned) {
            (true, true) => {
                "; mimalloc tuned, as asked: freed pages purged after 200 ms, pages committed as used \
                 (COROQ_MIMALLOC_TUNE=1)"
            }
            (true, false) => {
                "; mimalloc with its own defaults, 1000 ms purge and whole pages (COROQ_MIMALLOC_TUNE=1: 200 ms \
                 purge and pages committed as used)"
            }
            _ => "",
        }
    );
}

pub(crate) fn mimalloc_commit() -> Option<(u64, u64)> {
    if CHOICE.load(Relaxed) != MIMALLOC {
        return None;
    }
    arenas_commit()
}

fn stats<const N: usize>(words: [usize; N]) -> Option<[u64; N]> {
    let mut stats = [0i64; MI_STATS_WORDS];
    stats[0] = size_of_val(&stats) as i64;
    stats[1] = MI_STATS_VERSION;
    unsafe { mi_stats_get(stats.as_mut_ptr().cast()) }.then(|| words.map(|word| stats[word].max(0) as u64))
}

fn arenas_commit() -> Option<(u64, u64)> {
    stats([MI_STATS_COMMITTED_NOW, MI_STATS_COMMITTED_PEAK]).map(|[now, peak]| (now, peak))
}

fn purged() -> u64 {
    stats([MI_STATS_PURGED]).map_or(0, |[bytes]| bytes)
}

pub(crate) fn mimalloc_tuned() -> bool {
    TUNED.load(Relaxed)
}

#[cfg(test)]
std::thread_local! {
    pub(crate) static ALLOCATIONS: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, 0)) };
}

#[cfg(test)]
fn requested(bytes: usize) {
    let (calls, total) = ALLOCATIONS.get();
    ALLOCATIONS.set((calls + 1, total + bytes as u64));
}

#[inline]
pub(crate) unsafe fn alloc(layout: Layout) -> *mut u8 {
    #[cfg(test)]
    requested(layout.size());
    if on() {
        unsafe {
            if fits_plain(layout.align(), layout.size()) {
                libmimalloc_sys::mi_malloc(layout.size()).cast()
            } else {
                libmimalloc_sys::mi_malloc_aligned(layout.size(), layout.align()).cast()
            }
        }
    } else {
        unsafe { System.alloc(layout) }
    }
}

#[inline]
pub(crate) unsafe fn alloc_zeroed(layout: Layout) -> *mut u8 {
    #[cfg(test)]
    requested(layout.size());
    if on() {
        unsafe {
            if fits_plain(layout.align(), layout.size()) {
                libmimalloc_sys::mi_zalloc(layout.size()).cast()
            } else {
                libmimalloc_sys::mi_zalloc_aligned(layout.size(), layout.align()).cast()
            }
        }
    } else {
        unsafe { System.alloc_zeroed(layout) }
    }
}

#[inline]
pub(crate) unsafe fn dealloc(at: *mut u8, layout: Layout) {
    unsafe {
        if on() && mi_is_in_heap_region(at.cast()) {
            libmimalloc_sys::mi_free(at.cast());
        } else {
            System.dealloc(at, layout);
        }
    }
}

#[inline]
pub(crate) unsafe fn realloc(at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
    #[cfg(test)]
    requested(size);
    unsafe {
        if on() && mi_is_in_heap_region(at.cast()) {
            if fits_plain(layout.align(), size) {
                libmimalloc_sys::mi_realloc(at.cast(), size).cast()
            } else {
                libmimalloc_sys::mi_realloc_aligned(at.cast(), size, layout.align()).cast()
            }
        } else {
            System.realloc(at, layout, size)
        }
    }
}

#[inline]
fn fits_plain(align: usize, size: usize) -> bool {
    align <= 16 && align <= size
}

pub fn system_alloc(layout: Layout) -> *mut u8 {
    if layout.size() == 0 {
        return std::ptr::null_mut();
    }
    system_block(layout, false)
}

pub fn system_alloc_zeroed(layout: Layout) -> *mut u8 {
    if layout.size() == 0 {
        return std::ptr::null_mut();
    }
    system_block(layout, true)
}

#[cfg(not(feature = "diagnostics"))]
fn system_block(layout: Layout, zeroed: bool) -> *mut u8 {
    crate::out_of_memory::system_block(layout, zeroed)
}

#[cfg(feature = "diagnostics")]
fn system_block(layout: Layout, zeroed: bool) -> *mut u8 {
    crate::diag::copy_counts::system_block(layout, zeroed)
}

pub(crate) fn trim() {
    if CHOICE.load(Relaxed) == MIMALLOC {
        unsafe { mi_collect(true) };
    }
}

const fn wide<const N: usize>(name: &str) -> [u16; N] {
    let bytes = name.as_bytes();
    assert!(bytes.len() < N);
    let mut out = [0u16; N];
    let mut i = 0;
    while i < bytes.len() {
        out[i] = bytes[i] as u16;
        i += 1;
    }
    out
}

fn env<'a>(name: &[u16], buffer: &'a mut [u16]) -> &'a [u16] {
    let n = unsafe {
        windows_sys::Win32::System::Environment::GetEnvironmentVariableW(
            name.as_ptr(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
        )
    } as usize;
    if n < buffer.len() { &buffer[..n] } else { &[] }
}

fn unblanked(value: &[u16]) -> &[u16] {
    let blank = |c: &u16| *c == u16::from(b' ') || *c == u16::from(b'\t');
    let start = value.iter().position(|c| !blank(c)).unwrap_or(value.len());
    let end = value.iter().rposition(|c| !blank(c)).map_or(start, |i| i + 1);
    &value[start..end]
}

fn same(value: &[u16], word: &str) -> bool {
    value.len() == word.len()
        && value.iter().zip(word.bytes()).all(|(&c, w)| u8::try_from(c).is_ok_and(|c| c.eq_ignore_ascii_case(&w)))
}

fn mb(value: &[u16]) -> Option<u64> {
    let digits = unblanked(value);
    if digits.is_empty() {
        return None;
    }
    digits.iter().try_fold(0u64, |n, &c| {
        let d = c.checked_sub(u16::from(b'0')).filter(|&d| d < 10)?;
        n.checked_mul(10)?.checked_add(u64::from(d))
    })
}

fn total_memory() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 { m.ullTotalPhys } else { 0 }
}

fn job_limit() -> Option<u64> {
    use windows_sys::Win32::System::JobObjects::{
        JOB_OBJECT_LIMIT_JOB_MEMORY, JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, QueryInformationJobObject,
    };
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    let asked = unsafe {
        QueryInformationJobObject(
            std::ptr::null_mut(),
            JobObjectExtendedLimitInformation,
            (&raw mut info).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            std::ptr::null_mut(),
        )
    } != 0;
    if !asked {
        return None;
    }
    let flags = info.BasicLimitInformation.LimitFlags;
    let process = (flags & JOB_OBJECT_LIMIT_PROCESS_MEMORY != 0).then_some(info.ProcessMemoryLimit as u64);
    let job = (flags & JOB_OBJECT_LIMIT_JOB_MEMORY != 0).then_some(info.JobMemoryLimit as u64);
    match (process, job) {
        (Some(p), Some(j)) => Some(p.min(j)),
        (p, j) => p.or(j),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    #[test]
    fn the_commit_told_is_mimallocs_own_and_not_the_process_s() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "the_commit_told_is_mimallocs_own_and_not_the_process_s", false);
        }
        const BLOCK: usize = 96 << 20;
        const SLACK: u64 = 48 << 20;
        let (before, _) = arenas_commit().expect("the library's figures, in the layout this file expects");
        let at = unsafe { libmimalloc_sys::mi_malloc(BLOCK) }.cast::<u8>();
        assert!(!at.is_null());
        unsafe { at.write_bytes(1, BLOCK) };
        let (with, peak) = arenas_commit().expect("the library's figures");
        assert!(with + SLACK >= before + BLOCK as u64, "{before} then {with}: the block is not in it");
        assert!(peak >= with, "{peak} at the most, {with} now");
        let outside = unsafe {
            windows_sys::Win32::System::Memory::VirtualAlloc(
                std::ptr::null(),
                4 * BLOCK,
                windows_sys::Win32::System::Memory::MEM_COMMIT | windows_sys::Win32::System::Memory::MEM_RESERVE,
                windows_sys::Win32::System::Memory::PAGE_READWRITE,
            )
        };
        assert!(!outside.is_null());
        let (beside, _) = arenas_commit().expect("the library's figures");
        unsafe {
            windows_sys::Win32::System::Memory::VirtualFree(outside, 0, windows_sys::Win32::System::Memory::MEM_RELEASE);
            libmimalloc_sys::mi_free(at.cast());
        }
        assert!(beside < with + 4 * BLOCK as u64 - SLACK, "{with} then {beside}: memory of others is in it");
    }
}
