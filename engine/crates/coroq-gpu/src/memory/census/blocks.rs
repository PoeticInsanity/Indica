// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, PAGE_WRITECOMBINE, VirtualQuery,
};

const PAGE: usize = 4096;
const LARGE: usize = 64 << 20;
const MOST: usize = 4096;
const TOLD: usize = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Use {
    pub looked: u64,
    pub resident: u64,
    pub written: u64,
}

impl Use {
    pub fn percent(self, part: u64) -> f64 {
        part as f64 * 100.0 / self.looked.max(1) as f64
    }
}

pub(crate) fn in_ram(pages: &[usize]) -> Option<Vec<bool>> {
    use windows_sys::Win32::System::ProcessStatus::{K32QueryWorkingSetEx, PSAPI_WORKING_SET_EX_INFORMATION};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut asked: Vec<PSAPI_WORKING_SET_EX_INFORMATION> = pages
        .iter()
        .map(|&at| PSAPI_WORKING_SET_EX_INFORMATION { VirtualAddress: at as *mut _, ..Default::default() })
        .collect();
    let bytes = size_of_val(asked.as_slice()) as u32;
    if bytes == 0 || unsafe { K32QueryWorkingSetEx(GetCurrentProcess(), asked.as_mut_ptr().cast(), bytes) } == 0 {
        return None;
    }
    Some(asked.iter().map(|page| unsafe { page.VirtualAttributes.Flags } & 1 != 0).collect())
}

pub(crate) fn out_of_ram(pages: &[usize], at_once: usize) {
    for run in pages.chunk_by(|a, b| a + PAGE == *b).flat_map(|near| near.chunks(at_once)) {
        unsafe { windows_sys::Win32::System::Memory::VirtualUnlock(run[0] as *const _, run.len() * PAGE) };
    }
}

pub fn used(pages: &[usize], read: bool) -> Use {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let Some(there) = in_ram(pages) else { return Use::default() };
    let mut held = [0u64; PAGE / 8];
    let mut used = Use { looked: pages.len() as u64, ..Default::default() };
    for (&at, there) in pages.iter().zip(there) {
        if !there {
            continue;
        }
        used.resident += 1;
        let copied = read
            && unsafe {
                ReadProcessMemory(
                    GetCurrentProcess(),
                    at as *const _,
                    held.as_mut_ptr().cast(),
                    PAGE,
                    std::ptr::null_mut(),
                )
            } != 0;
        used.written += u64::from(copied && held.iter().any(|&word| word != 0));
    }
    used
}

fn committed(base: usize, len: usize) -> (Vec<(usize, usize)>, bool) {
    let end = base.saturating_add(len);
    let (mut at, mut runs, mut plain) = (base, Vec::new(), true);
    while at < end {
        let mut m = MEMORY_BASIC_INFORMATION::default();
        if unsafe { VirtualQuery(at as *const _, &mut m, size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
            break;
        }
        let next = (m.BaseAddress as usize).saturating_add(m.RegionSize);
        if next <= at {
            break;
        }
        if m.State == MEM_COMMIT && m.Protect & (PAGE_GUARD | PAGE_NOACCESS) == 0 {
            plain &= m.Protect & PAGE_WRITECOMBINE == 0;
            runs.push((at, next.min(end) - at));
        }
        at = next;
    }
    (runs, plain)
}

fn spread(runs: &[(usize, usize)], most: usize) -> Vec<usize> {
    let pages: usize = runs.iter().map(|&(_, len)| len / PAGE).sum();
    let apart = pages.div_ceil(most).max(1);
    let mut out = Vec::with_capacity(pages / apart + 1);
    let mut skip = 0;
    for &(start, len) in runs {
        let pages = len / PAGE;
        let mut i = skip;
        while i < pages {
            out.push(start + i * PAGE);
            i += apart;
        }
        skip = i - pages;
    }
    out
}

fn alone(mut blocks: Vec<(usize, usize, [u64; 3])>) -> Vec<(usize, usize, [u64; 3])> {
    blocks.retain(|b| b.1 >= LARGE);
    blocks.sort_by_key(|b| (std::cmp::Reverse(b.1), b.0));
    let mut out: Vec<(usize, usize, [u64; 3])> = Vec::new();
    for b in blocks {
        if !out.iter().any(|o| o.0 <= b.0 && b.0 + b.1 <= o.0 + o.1) {
            out.push(b);
        }
    }
    out
}

pub(super) fn line() {
    use std::fmt::Write;
    let mut text = String::new();
    let blocks = alone(crate::memory::regions::told_reservations());
    for &(base, len, [kind, flags, protect]) in blocks.iter().take(TOLD) {
        let (runs, plain) = committed(base, len);
        let bytes: usize = runs.iter().map(|&(_, len)| len).sum();
        let part = used(&spread(&runs, MOST), plain);
        let of = |pages: u64| (bytes as f64 * part.percent(pages) / 100.0) as usize >> 20;
        let name = if crate::memory::pager::in_arena(base, 1) {
            "the streamed arena".to_owned()
        } else if crate::memory::regions::meets_wc_heap(base, len) {
            "the write-combined heap".to_owned()
        } else {
            format!("kind {kind:#x} flags {flags:#x} protection {protect:#x}")
        };
        let _ = write!(
            text,
            "{}{}/{}/{}/{} ({name})",
            if text.is_empty() { "" } else { ", " },
            len >> 20,
            bytes >> 20,
            of(part.resident),
            if plain { of(part.written).to_string() } else { "not read".to_owned() }
        );
    }
    tracing::info!(
        "memory owners: the title's reservations of 64 MB or more, {} of them, the largest first, MB \
         reserved/committed/in RAM/in RAM and not all zeros: {text}",
        blocks.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Memory::{MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};

    const PAGES: usize = 64;

    #[test]
    fn a_page_counts_once_touched_and_holds_something_once_written() {
        let base = unsafe { VirtualAlloc(std::ptr::null(), 2 * PAGES * PAGE, MEM_RESERVE, PAGE_READWRITE) };
        assert!(!base.is_null());
        assert!(!unsafe { VirtualAlloc(base, PAGES * PAGE, MEM_COMMIT, PAGE_READWRITE) }.is_null());
        let at = base.cast::<u8>();
        for n in 0..16 {
            unsafe { at.add(n * PAGE + 9).write_volatile(u8::from(n < 6)) };
        }
        let (runs, plain) = committed(base as usize, 2 * PAGES * PAGE);
        assert_eq!((runs.as_slice(), plain), ([(base as usize, PAGES * PAGE)].as_slice(), true));
        let pages = spread(&runs, PAGES);
        assert_eq!(used(&pages, true), Use { looked: PAGES as u64, resident: 16, written: 6 });
        assert_eq!(used(&pages, false), Use { looked: PAGES as u64, resident: 16, written: 0 });
        unsafe { VirtualFree(base, 0, MEM_RELEASE) };
        assert_eq!(used(&pages, true), Use { looked: PAGES as u64, resident: 0, written: 0 });
        assert_eq!(used(&[], true), Use::default());
    }

    #[test]
    fn the_pages_looked_at_are_evenly_spread_over_all_the_runs() {
        let runs = [(0x10_0000, 3 * PAGE), (0x20_0000, PAGE), (0x30_0000, 6 * PAGE)];
        assert_eq!(spread(&runs, 100).len(), 10);
        let some = spread(&runs, 4);
        assert_eq!(some, [0x10_0000, 0x20_0000, 0x30_0000 + 2 * PAGE, 0x30_0000 + 5 * PAGE]);
    }

    #[test]
    fn a_block_inside_a_larger_one_is_not_told_twice() {
        let told = [(0x1000_0000, LARGE, [0; 3]), (0x1000_0000, 4 * LARGE, [1; 3]), (0x9000_0000, LARGE - PAGE, [2; 3])];
        assert_eq!(alone(told.to_vec()), [(0x1000_0000, 4 * LARGE, [1; 3])]);
    }
}
