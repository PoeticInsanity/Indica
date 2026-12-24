// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use super::pack::{Kind, Writer, workers};

pub(super) const PAGE: usize = 4096;
pub(super) const BLOCK: usize = 1 << 20;
const BLOCK_PAGES: usize = BLOCK / PAGE;

type Marks = Box<[u64; BLOCK_PAGES]>;

pub(super) fn kept(marks: &Marks, address: usize) -> u64 {
    marks[address % BLOCK / PAGE]
}

pub(super) struct Pages {
    known: Mutex<HashMap<usize, Arc<Mutex<Marks>>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Saved {
    pub(super) committed_mb: u64,
    pub(super) pages: u64,
    pub(super) unreadable: u64,
}

pub(super) fn mark(page: &[u8]) -> u64 {
    if page.iter().all(|&b| b == 0) {
        return 0;
    }
    let hash = blake3::hash(page);
    u64::from_le_bytes(hash.as_bytes()[..8].try_into().unwrap_or_default()) | 1
}

pub(super) fn read(at: usize, into: &mut [u8]) -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    super::seen_by_windows([at as *const u8, into.as_ptr()], into.len());
    let mut done = 0;
    let read = unsafe { ReadProcessMemory(GetCurrentProcess(), at as *const _, into.as_mut_ptr().cast(), into.len(), &mut done) };
    read != 0 && done == into.len()
}

pub(super) fn committed(areas: &[(usize, usize)]) -> Vec<(usize, usize)> {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery,
    };
    let mut areas: Vec<_> = areas.iter().map(|&(start, len)| (start / PAGE * PAGE, (start + len).next_multiple_of(PAGE))).collect();
    areas.sort_unstable();
    let mut found: Vec<(usize, usize)> = Vec::new();
    let mut reached = 0;
    for (start, end) in areas {
        let mut at = start.max(reached);
        reached = reached.max(end);
        while at < end {
            let mut info = MEMORY_BASIC_INFORMATION::default();
            if unsafe { VirtualQuery(at as *const _, &mut info, size_of_val(&info)) } == 0 {
                break;
            }
            let upto = (info.BaseAddress as usize + info.RegionSize).min(end);
            if info.State == MEM_COMMIT && info.Protect & (PAGE_GUARD | PAGE_NOACCESS) == 0 {
                match found.last_mut() {
                    Some(last) if last.0 + last.1 == at => last.1 += upto - at,
                    _ => found.push((at, upto - at)),
                }
            }
            at = upto.max(at + PAGE);
        }
    }
    found
}

fn blocks(ranges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut blocks = Vec::new();
    for &(start, len) in ranges {
        let end = start + len;
        let mut at = start;
        while at < end {
            let upto = ((at / BLOCK + 1) * BLOCK).min(end);
            blocks.push((at, upto - at));
            at = upto;
        }
    }
    blocks
}

impl Pages {
    pub(super) fn new() -> Pages {
        Pages { known: Mutex::new(HashMap::new()) }
    }

    pub(super) fn saved(&self, out: &Writer, kind: Kind, frame: u64) -> Saved {
        let ranges = committed(&super::areas());
        let listed: Vec<u8> = ranges.iter().flat_map(|&(at, len)| [at as u64, len as u64]).flat_map(u64::to_le_bytes).collect();
        out.put(Kind::Ranges, 0, frame, &listed);
        let blocks = blocks(&ranges);
        let next = AtomicUsize::new(0);
        let (pages, unreadable) = (AtomicU64::new(0), AtomicU64::new(0));
        std::thread::scope(|scope| {
            for _ in 0..workers().min(blocks.len()) {
                scope.spawn(|| {
                    let mut bytes = vec![0; BLOCK];
                    while let Some(&(at, len)) = blocks.get(next.fetch_add(1, Relaxed)) {
                        let [kept, lost] = self.block(at, &mut bytes[..len], |run| out.put(kind, at as u64, frame, run));
                        pages.fetch_add(kept, Relaxed);
                        unreadable.fetch_add(lost, Relaxed);
                    }
                });
            }
        });
        Saved {
            committed_mb: ranges.iter().map(|r| r.1 as u64).sum::<u64>() >> 20,
            pages: pages.load(Relaxed),
            unreadable: unreadable.load(Relaxed),
        }
    }

    fn of_block(&self, address: usize) -> Arc<Mutex<Marks>> {
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        known.entry(address / BLOCK).or_insert_with(|| Arc::new(Mutex::new(Box::new([0; BLOCK_PAGES])))).clone()
    }

    pub(super) fn marks(&self, address: usize) -> Marks {
        self.of_block(address).lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn block(&self, at: usize, bytes: &mut [u8], put: impl FnOnce(&[u8])) -> [u64; 2] {
        let whole = read(at, bytes);
        let known = self.of_block(at);
        let mut known = known.lock().unwrap_or_else(|e| e.into_inner());
        let (mut listed, mut changed) = (Vec::new(), Vec::new());
        let mut lost = 0;
        for (n, page) in bytes.chunks_mut(PAGE).enumerate() {
            let address = at + n * PAGE;
            if !whole && !read(address, page) {
                lost += 1;
                continue;
            }
            let mark = mark(page);
            let before = &mut known[address % BLOCK / PAGE];
            if *before != mark {
                *before = mark;
                listed.extend_from_slice(&(address as u64).to_le_bytes());
                changed.extend_from_slice(page);
            }
        }
        drop(known);
        let count = listed.len() as u64 / 8;
        if count > 0 {
            let mut run = count.to_le_bytes().to_vec();
            run.extend_from_slice(&listed);
            run.extend_from_slice(&changed);
            put(&run);
        }
        [count, lost]
    }
}

pub(super) fn pages(run: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    let count = u64::from_le_bytes(run[..8].try_into().unwrap_or_default()) as usize;
    let (addresses, pages) = run[8..].split_at(count * 8);
    let addresses = addresses.chunks_exact(8).map(|a| u64::from_le_bytes(a.try_into().unwrap_or_default()) as usize);
    addresses.zip(pages.chunks_exact(PAGE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_of_one_block_read_side_by_side_keep_their_marks() {
        let memory = vec![3u8; 2 * BLOCK];
        let first = (memory.as_ptr() as usize).next_multiple_of(BLOCK);
        for _ in 0..50 {
            let pages = Pages::new();
            std::thread::scope(|scope| {
                for n in 0..8 {
                    let pages = &pages;
                    scope.spawn(move || pages.block(first + 2 * n * PAGE, &mut [0; PAGE], |_| ()));
                }
            });
            let marks = pages.marks(first);
            assert!((0..8).all(|n| kept(&marks, first + 2 * n * PAGE) != 0));
        }
    }

    #[test]
    fn an_area_that_ends_inside_a_page_is_kept_to_the_end_of_it() {
        let memory = vec![7u8; 6 * PAGE];
        let first = (memory.as_ptr() as usize).next_multiple_of(PAGE);
        let areas = [(first + 2 * PAGE + 10, 20), (first, PAGE + 64)];
        assert_eq!(committed(&areas), [(first, 3 * PAGE)]);
        let mut run = Vec::new();
        assert_eq!(Pages::new().block(first, &mut vec![0; 3 * PAGE], |bytes| run.extend_from_slice(bytes)), [3, 0]);
        let found: Vec<usize> = pages(&run).map(|(at, _)| at).collect();
        assert_eq!(found, [first, first + PAGE, first + 2 * PAGE]);
    }
}
