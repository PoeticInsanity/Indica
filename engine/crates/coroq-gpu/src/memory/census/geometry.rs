// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::blocks::in_ram;
use crate::memory::streamed::card_pieces::{Held, held};

const PAGE: usize = 4096;
const AT_ONCE: usize = 4 << 20;
const SMALL_GAP: usize = 256;

type Page = (usize, (bool, u16));

fn whole_pages(held: impl Iterator<Item = Held>, gap: usize) -> Vec<Page> {
    let (mut to, mut page, mut read, mut out) = (0, 0, false, Vec::new());
    for h in held {
        if h.at > to + gap {
            page = h.at.next_multiple_of(PAGE);
            read = false;
        }
        to = to.max(h.at + h.len);
        read |= h.read;
        while page + PAGE <= to {
            out.push((page, (read, h.bind)));
            page += PAGE;
            read = h.read;
        }
    }
    out
}

fn there(pages: &[Page]) -> Vec<bool> {
    in_ram(&pages.iter().map(|p| p.0).collect::<Vec<_>>()).unwrap_or_default()
}

fn set_aside(pages: &[Page]) {
    let aside = |from: usize, to: usize| {
        unsafe { windows_sys::Win32::System::Memory::VirtualUnlock(from as *const _, to - from) };
    };
    let mut run: Option<(usize, usize)> = None;
    for &(page, _) in pages {
        run = match run {
            Some((from, to)) if to == page && to - from < AT_ONCE => Some((from, page + PAGE)),
            Some((from, to)) => {
                aside(from, to);
                Some((page, page + PAGE))
            }
            None => Some((page, page + PAGE)),
        };
    }
    if let Some((from, to)) = run {
        aside(from, to);
    }
}

fn by_use(pages: &[Page], touched: &[bool]) -> BTreeMap<(bool, u16), [usize; 2]> {
    let mut by: BTreeMap<(bool, u16), [usize; 2]> = BTreeMap::new();
    for (&(_, kind), &touched) in pages.iter().zip(touched) {
        let one = by.entry(kind).or_default();
        one[0] += usize::from(touched);
        one[1] += 1;
    }
    by
}

static NEWEST: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(super) fn line() {
    let mut held = held();
    held.sort_unstable_by_key(|h| h.at);
    let [seen, aside] = NEWEST.each_ref().map(|n| n.load(Relaxed));
    let of = |from: u64, to: u64, gap| whole_pages(held.iter().filter(|h| h.id > from && h.id <= to).copied(), gap);
    let mb = |pages: usize| (pages * PAGE) as f64 / 1e6;
    let count = |there: &[bool]| there.iter().filter(|&&t| t).count();
    let watched = of(0, aside, SMALL_GAP);
    let touched = there(&watched);
    let new = of(aside, u64::MAX, SMALL_GAP);
    let by = by_use(&watched, &touched);
    let told = |ours: bool| {
        let parts = by.iter().filter(|(kind, _)| kind.0 == ours);
        let parts: Vec<String> =
            parts.map(|((_, bind), [touched, all])| format!("{bind:#x} {:.1}/{:.1}", mb(*touched), mb(*all))).collect();
        if parts.is_empty() { "none".to_owned() } else { parts.join(", ") }
    };
    tracing::info!(
        "memory owners: streamed geometry the card has a copy of: {} buffers, {:.1} MB in the title's memory, {:.1} MB in \
         whole pages, {:.1} with the gaps under {SMALL_GAP} bytes between two of them; not set aside yet {:.1} MB, {:.1} MB \
         of them in RAM; set aside at an earlier look {:.1} MB, touched since the last one {:.1} MB; touched/set aside by \
         the buffers' flags, those the layer reads itself: {}; those it does not: {}",
        held.len(),
        held.iter().map(|h| h.len).sum::<usize>() as f64 / 1e6,
        mb(of(0, u64::MAX, 0).len()),
        mb(of(0, u64::MAX, SMALL_GAP).len()),
        mb(new.len()),
        mb(count(&there(&new))),
        mb(watched.len()),
        mb(count(&touched)),
        told(true),
        told(false)
    );
    set_aside(&of(0, seen, SMALL_GAP));
    NEWEST[1].store(seen, Relaxed);
    NEWEST[0].fetch_max(held.iter().map(|h| h.id).max().unwrap_or(0), Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree,
    };

    fn one(id: u64, at: usize, len: usize, bind: u16) -> Held {
        Held { id, at, len, bind, read: bind == 3 }
    }

    #[test]
    fn only_pages_the_buffers_cover_whole_are_counted() {
        let held = [
            one(1, 0x10_0800, 0x1000, 1),
            one(2, 0x10_1800, 0x2000, 2),
            one(3, 0x10_2000, 0x1000, 3),
            one(4, 0x10_4000, 0x1000, 4),
            one(5, 0x10_5010, 0x1ff0, 5),
        ];
        let strict =
            [(0x10_1000, 2), (0x10_2000, 2), (0x10_4000, 4), (0x10_6000, 5)].map(|(at, bind)| (at, (false, bind)));
        assert_eq!(whole_pages(held.into_iter(), 0), strict);
        let mut loose = strict.to_vec();
        loose.insert(3, (0x10_5000, (false, 5)));
        assert_eq!(whole_pages(held.into_iter(), SMALL_GAP), loose);
    }

    #[test]
    fn a_page_with_a_buffer_the_layer_reads_is_told_apart() {
        let held = [one(1, 0x10_0000, 0x800, 3), one(2, 0x10_0800, 0x1800, 2)];
        assert_eq!(whole_pages(held.into_iter(), 0), [(0x10_0000, (true, 2)), (0x10_1000, (false, 2))]);
    }

    #[test]
    fn a_page_set_aside_keeps_its_bytes_and_is_seen_once_touched() {
        const PAGES: usize = 3000;
        let base = unsafe { VirtualAlloc(std::ptr::null(), PAGES * PAGE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) };
        assert!(!base.is_null());
        let at = |n: usize| unsafe { base.cast::<u8>().add(n * PAGE + 5) };
        (0..PAGES).for_each(|n| unsafe { at(n).write_volatile(n as u8 | 1) });
        let pages = whole_pages([one(1, base as usize, PAGES * PAGE, 7)].into_iter(), 0);
        assert_eq!(there(&pages).iter().filter(|&&t| t).count(), PAGES);
        set_aside(&pages);
        assert_eq!(there(&pages).iter().filter(|&&t| t).count(), 0);
        for n in [0, 1500, PAGES - 1] {
            assert_eq!(unsafe { at(n).read_volatile() }, n as u8 | 1);
        }
        assert_eq!(by_use(&pages, &there(&pages)), BTreeMap::from([((false, 7), [3, PAGES])]));
        unsafe { VirtualFree(base, 0, MEM_RELEASE) };
    }
}
