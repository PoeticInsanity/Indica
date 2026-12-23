// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::memory::census::in_ram;

const PAGE: usize = 4096;
const BLOCK: usize = 16 * PAGE;

const WRITTEN: usize = 0;
const GONE_ARENA: usize = 1;
const GONE: usize = 2;
const FORGOTTEN: usize = 3;
static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub fn before_a_read_over(at: usize, len: usize) {
    let forget = crate::memory::commit::compact::reads_forget_old();
    if forget || crate::memory::census::on() {
        let [written, gone, forgotten] = look(at, len, forget);
        let place = if crate::memory::pager::in_arena(at, len) { GONE_ARENA } else { GONE };
        for (what, bytes) in [(WRITTEN, written), (place, gone), (FORGOTTEN, forgotten)] {
            COUNT[what].fetch_add(bytes as u64, Relaxed);
        }
    }
}

fn look(at: usize, len: usize, forget: bool) -> [usize; 3] {
    use windows_sys::Win32::System::Memory::{MEM_RESET, PAGE_READWRITE, VirtualAlloc};
    let (from, to) = (at.next_multiple_of(PAGE), at.saturating_add(len) & !(PAGE - 1));
    if to < from.saturating_add(BLOCK) {
        return [0; 3];
    }
    let blocks: Vec<usize> = (from..to).step_by(BLOCK).collect();
    let there = in_ram(&blocks).unwrap_or_default();
    let left: Vec<usize> = blocks.into_iter().zip(there).filter(|&(_, there)| !there).map(|(block, _)| block).collect();
    let (mut gone, mut forgotten) = (0, 0);
    for run in left.chunk_by(|a, b| a + BLOCK == *b) {
        let len = (run[0] + run.len() * BLOCK).min(to) - run[0];
        gone += len;
        if forget && !unsafe { VirtualAlloc(run[0] as *const _, len, MEM_RESET, PAGE_READWRITE) }.is_null() {
            forgotten += len;
        }
    }
    [to - from, gone, forgotten]
}

pub(crate) fn text() -> String {
    let [written, arena, gone, forgotten] = COUNT.each_ref().map(|n| n.load(Relaxed) >> 20);
    format!(
        "files read over {written} MB of the title's memory since the start, of which out of the RAM just before (one \
         page in {} looked at) {arena} MB of the streamed arena, pages just taken from Windows among them, and {gone} MB \
         elsewhere; {forgotten} MB of it forgotten first, not read back from the disk (COROQ_READS_FORGET_OLD)",
        BLOCK / PAGE
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::census::out_of_ram;

    #[test]
    fn a_read_forgets_what_it_writes_over_only_where_it_left_the_ram() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree,
        };
        const LEN: usize = 8 * BLOCK;
        let base = unsafe { VirtualAlloc(std::ptr::null(), LEN, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
        assert!(!base.is_null());
        let memory = unsafe { std::slice::from_raw_parts_mut(base.cast::<u8>(), LEN) };
        memory.fill(7);
        let at = base as usize;
        assert_eq!(look(at, LEN, true), [LEN, 0, 0], "all of it is in the RAM");
        let pages = |from: usize, to: usize| (at + from..at + to).step_by(PAGE).collect::<Vec<_>>();
        out_of_ram(&pages(0, 3 * BLOCK), 64);
        assert_eq!(look(at, LEN, false), [LEN, 3 * BLOCK, 0], "only counted");
        assert_eq!(look(at, LEN, true), [LEN, 3 * BLOCK, 3 * BLOCK]);
        assert!(memory[3 * BLOCK..].iter().all(|&b| b == 7), "what stayed in the RAM keeps its bytes");
        memory.fill(9);
        out_of_ram(&pages(0, LEN), 64);
        assert!(memory.iter().all(|&b| b == 9), "what is written after stays, even once out of the RAM");
        unsafe { VirtualFree(base, 0, MEM_RELEASE) };
    }

    #[test]
    fn the_pages_a_read_shares_with_others_are_left_alone() {
        const LEN: usize = 6 * BLOCK;
        let memory = vec![7u8; LEN];
        let first = (memory.as_ptr() as usize).next_multiple_of(PAGE);
        out_of_ram(&(first..first + 4 * BLOCK).step_by(PAGE).collect::<Vec<_>>(), 64);
        let [written, gone, forgotten] = look(first + 100, 3 * BLOCK, true);
        assert_eq!([written, gone, forgotten], [3 * BLOCK - PAGE; 3]);
        assert!(memory[first - memory.as_ptr() as usize..][..PAGE].iter().all(|&b| b == 7));
        assert!(memory[first + 3 * BLOCK - memory.as_ptr() as usize..].iter().all(|&b| b == 7));
        assert_eq!(look(first + 100, BLOCK, true), [0; 3], "less than 64 KB of whole pages: not looked at");
    }
}
