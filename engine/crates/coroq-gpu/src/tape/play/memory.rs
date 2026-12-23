// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use anyhow::{Result, bail, ensure};

use super::super::pack::{Chunk, Kind, Reader};
use super::super::pages::{self, BLOCK, PAGE};
use crate::submission::descriptor::recorded::uncarried;

const GRAIN: usize = 64 << 10;

type Range = (usize, usize);

pub(super) fn joined(ranges: impl Iterator<Item = Range>, touching: bool) -> Vec<Range> {
    let mut all: Vec<Range> = ranges.filter(|r| r.0 < r.1).collect();
    all.sort_unstable();
    let mut joined: Vec<Range> = Vec::new();
    for (start, end) in all {
        match joined.last_mut() {
            Some(last) if start < last.1 || (touching && start == last.1) => last.1 = last.1.max(end),
            _ => joined.push((start, end)),
        }
    }
    joined
}

pub(super) fn outside(taken: &[Range], at: usize, len: usize) -> Vec<Range> {
    let (mut from, end) = (at, at + len);
    let mut left = Vec::new();
    for &(start, stop) in taken.iter().filter(|range| range.0 < end && range.1 > at) {
        if from < start {
            left.push((from, start));
        }
        from = from.max(stop);
    }
    if from < end {
        left.push((from, end));
    }
    left
}

fn grained((start, len): Range) -> Range {
    (start / GRAIN * GRAIN, (start + len).next_multiple_of(GRAIN))
}

fn reserved((start, end): Range) -> bool {
    use windows_sys::Win32::System::Memory::{MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
    const MEM_WRITE_WATCH: u32 = 0x0020_0000;
    unsafe { VirtualAlloc(start as *const _, end - start, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE) as usize == start }
}

pub(super) fn committed((start, end): Range) -> bool {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, PAGE_READWRITE, VirtualAlloc};
    unsafe { !VirtualAlloc(start as *const _, end - start, MEM_COMMIT, PAGE_READWRITE).is_null() }
}

const LEAST_MB: u64 = 512;
const SPARE_MB: u64 = 8192;
const PIECE: usize = 256 << 20;

static SPARE: AtomicU64 = AtomicU64::new(0);

fn asked_of_windows(mb: u64) -> bool {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};
    let at = unsafe { VirtualAlloc(std::ptr::null(), (mb << 20) as usize, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) };
    !at.is_null() && unsafe { VirtualFree(at, 0, MEM_RELEASE) } != 0
}

fn enough(reader: &Reader, ranges: &[Range]) -> Result<()> {
    let title: u64 = ranges.iter().map(|&(start, end)| (end - start) as u64).sum();
    let raw = |kinds: &[Kind]| kinds.iter().flat_map(|&kind| reader.of(kind)).map(|chunk| chunk.raw as u64).sum::<u64>() >> 20;
    let [title_mb, card_mb] = [title >> 20, raw(&[Kind::Card, Kind::Held, Kind::Pieces, Kind::Positions])];
    let calls_mb = 2 * raw(&[Kind::Events]);
    let needed_mb = LEAST_MB + title_mb + card_mb + calls_mb + (title_mb + card_mb) / 2;
    let spare_mb = needed_mb.min(SPARE_MB);
    let before_mb = crate::memory::commit::room_now().margin_mb;
    let given = asked_of_windows(needed_mb + spare_mb);
    let left_mb = crate::memory::commit::room_now().margin_mb;
    SPARE.store(spare_mb, Relaxed);
    tracing::info!(title_mb, card_mb, calls_mb, needed_mb, spare_mb, before_mb, left_mb, given, "frame replay: the memory it takes");
    ensure!(
        given && left_mb >= needed_mb + spare_mb,
        "this replay takes about {needed_mb} MB of memory ({title_mb} of the title's, {card_mb} of the card's, which Windows \
         counts too) and leaves {spare_mb} free; this PC has {left_mb} left: end other programs first"
    );
    Ok(())
}

pub(super) fn still_enough() -> Result<()> {
    let [least_mb, left_mb] = [SPARE.load(Relaxed) / 2, crate::memory::commit::room_now().margin_mb];
    ensure!(left_mb >= least_mb, "this PC has {left_mb} MB of memory left, less than {least_mb}: the replay stops");
    Ok(())
}

fn read_ranges(reader: &Reader) -> Result<Vec<Range>> {
    let chunks: Vec<Chunk> = reader.of(Kind::Ranges).copied().collect();
    let read = reader.each(&chunks, |_, bytes| Ok(super::words(&bytes)))?;
    let ranges = read.iter().flat_map(|words| words.as_chunks::<2>().0).map(|&[at, len]| (at as usize, len as usize));
    Ok(joined(ranges.map(|(at, len)| (at, at + len)), true))
}

pub(super) fn kept(reader: &Reader, areas: &[u64]) -> Result<Vec<Range>> {
    let ranges = read_ranges(reader)?;
    enough(reader, &ranges)?;
    let areas = areas.as_chunks::<2>().0.iter().map(|&[at, len]| grained((at as usize, len as usize)));
    let mut whole: Vec<Range> = Vec::new();
    for area in joined(areas, false) {
        if reserved(area) {
            whole.push(area);
        }
    }
    for &(start, end) in &ranges {
        let mut at = start;
        while at < end {
            let area = whole.iter().find(|area| area.0 <= at && at < area.1);
            let upto = match area {
                Some(area) => area.1.min(end),
                None => ((at / GRAIN + 1) * GRAIN).min(end),
            };
            if area.is_none() {
                reserved(grained((at, upto - at)));
            }
            given((at, upto))?;
            at = upto;
        }
    }
    Ok(ranges)
}

fn given((start, end): Range) -> Result<()> {
    for at in (start..end).step_by(PIECE) {
        if !committed((at, end.min(at + PIECE))) {
            let why = std::io::Error::last_os_error();
            bail!("the memory at {at:#x}, which the title had, is not given to this process ({why}): start the replay again");
        }
    }
    Ok(())
}

pub(super) fn beside(ranges: &[Range], rooms: impl Iterator<Item = [u64; 2]>) -> Result<Vec<Range>> {
    let rooms = joined(rooms.map(|[at, len]| (at as usize, (at + len) as usize)), true);
    let beside: Vec<Range> = rooms.into_iter().flat_map(|(at, end)| outside(ranges, at, end - at)).collect();
    for &(at, end) in &beside {
        reserved(grained((at, end - at)));
        given((at, end))?;
    }
    Ok(beside)
}

pub(super) type Pages = BTreeMap<usize, Vec<u8>>;

struct Known {
    bytes: [u8; PAGE],
    known: [u64; PAGE / 64],
}

#[derive(Default)]
pub(super) struct Patches(BTreeMap<usize, Box<Known>>);

fn words(bytes: std::ops::Range<usize>) -> impl Iterator<Item = (usize, u64, usize)> {
    let words = if bytes.is_empty() { 0..0 } else { bytes.start / 64..bytes.end.div_ceil(64) };
    words.map(move |word| {
        let from = word * 64;
        let (first, end) = (bytes.start.max(from) - from, bytes.end.min(from + 64) - from);
        (word, u64::MAX >> (64 - (end - first)) << first, from)
    })
}

impl Patches {
    pub(super) fn put(&mut self, at: usize, bytes: &[u8]) {
        let mut done = 0;
        while done < bytes.len() {
            let from = (at + done) % PAGE;
            let n = (PAGE - from).min(bytes.len() - done);
            let page = self.0.entry(at + done - from).or_insert_with(|| Box::new(Known { bytes: [0; PAGE], known: [0; PAGE / 64] }));
            page.bytes[from..from + n].copy_from_slice(&bytes[done..done + n]);
            words(from..from + n).for_each(|(word, bits, _)| page.known[word] |= bits);
            done += n;
        }
    }

    pub(super) fn forget(&mut self, at: usize, was: &[u8], now: &[u8]) {
        let Some(page) = self.0.get_mut(&(at / PAGE * PAGE)) else { return };
        for (n, (was, now)) in was.iter().zip(now).enumerate() {
            if was != now {
                let i = at % PAGE + n;
                page.known[i / 64] &= !(1 << (i % 64));
            }
        }
    }

    pub(super) fn taken(&mut self, at: usize, len: usize) -> Vec<(usize, Vec<u8>)> {
        let end = at.saturating_add(len);
        let mut runs: Vec<(usize, Vec<u8>)> = Vec::new();
        for (&base, page) in self.0.range_mut(at / PAGE * PAGE..end) {
            for (word, bits, from) in words(at.max(base) - base..end.min(base + PAGE) - base) {
                let mut known = page.known[word] & bits;
                page.known[word] &= !bits;
                while known != 0 {
                    let first = known.trailing_zeros();
                    let n = (known >> first).trailing_ones();
                    known &= !(u64::MAX >> (64 - n) << first);
                    let at = from + first as usize;
                    let bytes = &page.bytes[at..at + n as usize];
                    match runs.last_mut().filter(|(from, run)| from + run.len() == base + at) {
                        Some((_, run)) => run.extend_from_slice(bytes),
                        None => runs.push((base + at, bytes.to_vec())),
                    }
                }
            }
        }
        runs
    }

    pub(super) fn pages(&self) -> BTreeSet<usize> {
        self.0.keys().copied().collect()
    }

    pub(super) fn holds(&self, at: usize) -> bool {
        self.0.contains_key(&at)
    }

    pub(super) fn over(&self, at: usize, page: &mut [u8]) {
        let Some(known) = self.0.get(&at) else { return };
        for (i, byte) in page.iter_mut().enumerate().filter(|(i, _)| known.known[i / 64] >> (i % 64) & 1 != 0) {
            *byte = known.bytes[i];
        }
    }
}

pub(super) fn put(at: usize, page: &[u8]) {
    const LINE: usize = 64;
    for (n, line) in page.chunks(LINE).enumerate() {
        let to = (at + n * LINE) as *mut u8;
        if unsafe { std::slice::from_raw_parts(to, line.len()) } != line {
            unsafe { std::ptr::copy_nonoverlapping(line.as_ptr(), to, line.len()) };
        }
    }
}

fn as_read(mut bytes: Vec<u8>) -> Vec<u8> {
    let count = u64::from_le_bytes(bytes[..8].try_into().unwrap_or_default()) as usize;
    uncarried(&mut bytes[8 + count * 8..]);
    bytes
}

pub(super) fn photographed(reader: &Reader, wanted: &BTreeSet<usize>) -> Result<Pages> {
    let blocks: BTreeSet<usize> = wanted.iter().map(|at| at / BLOCK).collect();
    let chunks: Vec<Chunk> = reader.of(Kind::Memory).filter(|chunk| blocks.contains(&(chunk.a as usize / BLOCK))).copied().collect();
    let read = reader.each(&chunks, |_, bytes| {
        let bytes = as_read(bytes);
        Ok(pages::pages(&bytes).filter(|(at, _)| wanted.contains(at)).map(|(at, page)| (at, page.to_vec())).collect::<Vec<_>>())
    })?;
    let mut found: Pages = read.into_iter().flatten().collect();
    for &at in wanted {
        found.entry(at).or_insert_with(|| vec![0; PAGE]);
    }
    Ok(found)
}

pub(super) fn as_changed<T: Send>(reader: &Reader, frame: u64, each: impl Fn(usize, &[u8]) -> T + Sync) -> Result<Vec<T>> {
    let chunks: Vec<Chunk> = reader.of(Kind::Changed).filter(|chunk| chunk.b == frame).copied().collect();
    let read = reader.each(&chunks, |_, bytes| Ok(pages::pages(&as_read(bytes)).map(|(at, page)| each(at, page)).collect::<Vec<T>>()))?;
    Ok(read.into_iter().flatten().collect())
}

#[derive(Default)]
pub(super) struct Written {
    pub(super) of_heaps: Pages,
    pub(super) seen: BTreeSet<usize>,
    pub(super) held: Pages,
}

pub(super) fn written(reader: &Reader, kind: Kind, frame: u64, but: &[Range], held: impl Fn(usize) -> bool + Sync) -> Result<Written> {
    let chunks: Vec<Chunk> = reader.of(kind).filter(|chunk| chunk.b == frame).copied().collect();
    let read = reader.each(&chunks, |_, bytes| {
        let bytes = as_read(bytes);
        let mut found = Written::default();
        for (at, page) in pages::pages(&bytes) {
            found.seen.insert(at);
            let parts = outside(but, at, page.len());
            if parts != [(at, at + page.len())] {
                found.of_heaps.insert(at, page.to_vec());
            }
            if held(at) {
                found.held.insert(at, page.to_vec());
            } else {
                parts.into_iter().for_each(|(from, to)| put(from, &page[from - at..to - at]));
            }
        }
        Ok(found)
    })?;
    Ok(read.into_iter().fold(Written::default(), |mut all, found| {
        all.of_heaps.extend(found.of_heaps);
        all.seen.extend(found.seen);
        all.held.extend(found.held);
        all
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_join_where_they_meet() {
        let ranges = || [(0x40, 0x50), (0x10, 0x20), (0x20, 0x30), (0x18, 0x1c), (0x60, 0x60)].into_iter();
        assert_eq!(joined(ranges(), true), [(0x10, 0x30), (0x40, 0x50)]);
        assert_eq!(joined(ranges(), false), [(0x10, 0x20), (0x20, 0x30), (0x40, 0x50)]);
        assert_eq!(grained((0x1_2345, 0x10)), (0x1_0000, 0x2_0000));
    }

    #[test]
    fn a_room_the_recording_has_no_contents_of_is_there_all_the_same() {
        const AT: usize = 0x3800_0001_0000;
        let rooms = || [[AT as u64, 0x4ce0], [AT as u64 + 0x4_0000, 0x160]].into_iter();
        let ranges = [(AT - PAGE, AT + PAGE)];
        let beside = beside(&ranges, rooms()).expect("a place nothing else has");
        assert_eq!(beside, [(AT + PAGE, AT + 0x4ce0), (AT + 0x4_0000, AT + 0x4_0160)]);
        for (at, end) in beside {
            let room = unsafe { std::slice::from_raw_parts_mut(at as *mut u8, end - at) };
            assert!(room.iter().all(|&byte| byte == 0));
            room.fill(1);
        }
        assert!(super::beside(&[(AT, AT + 0x5_0000)], rooms()).expect("nothing to give").is_empty());
    }

    #[test]
    fn the_bytes_beside_a_heap_are_told_from_its_own() {
        let heaps = [(0x800, 0x1800), (0x1900, 0x1a00), (0x1a00, 0x1b00)];
        assert_eq!(outside(&heaps, 0, 0x1000), [(0, 0x800)]);
        assert_eq!(outside(&heaps, 0x1000, 0x1000), [(0x1800, 0x1900), (0x1b00, 0x2000)]);
        assert_eq!(outside(&heaps, 0x2000, 0x1000), [(0x2000, 0x3000)]);
        assert!(outside(&heaps, 0x1000, 0x800).is_empty());
    }

    #[test]
    fn what_the_card_wrote_last_is_known_until_it_is_written_over() {
        let mut card = Patches::default();
        card.put(3 * PAGE - 4, &[9; 8]);
        card.put(2 * PAGE + 10, &[7; 2]);
        card.put(3 * PAGE - 2, &[5; 3]);
        assert!(card.holds(2 * PAGE) && card.holds(3 * PAGE) && !card.holds(4 * PAGE));
        let shown = |card: &Patches, at: usize| {
            let mut page = [1; PAGE];
            card.over(at, &mut page);
            page
        };
        let page = shown(&card, 2 * PAGE);
        assert_eq!((page[9], page[10], page[11], page[12]), (1, 7, 7, 1));
        assert_eq!(page[PAGE - 5..], [1, 9, 9, 5, 5]);
        assert_eq!(shown(&card, 3 * PAGE)[..6], [5, 9, 9, 9, 1, 1]);
        assert_eq!(shown(&card, 4 * PAGE), [1; PAGE]);
        card.forget(3 * PAGE, &[5, 9, 9, 9], &[5, 8, 9, 2]);
        card.forget(4 * PAGE, &[0; 2], &[1; 2]);
        assert_eq!(shown(&card, 3 * PAGE)[..6], [5, 1, 9, 1, 1, 1]);
    }

    #[test]
    fn what_is_taken_is_given_once_run_by_run() {
        let mut bytes = Patches::default();
        bytes.put(PAGE - 2, &[1, 2, 3, 4]);
        bytes.put(PAGE + 10, &[5, 6]);
        bytes.put(5 * PAGE, &[7]);
        assert!([(2 * PAGE, PAGE), (PAGE, 0), (PAGE + 10, 0)].iter().all(|&(at, len)| bytes.taken(at, len).is_empty()));
        assert_eq!(bytes.taken(PAGE - 1, 12), [(PAGE - 1, vec![2, 3, 4]), (PAGE + 10, vec![5])]);
        assert_eq!(bytes.taken(0, usize::MAX), [(PAGE - 2, vec![1]), (PAGE + 11, vec![6]), (5 * PAGE, vec![7])]);
        assert!(bytes.taken(0, usize::MAX).is_empty());
        let long: Vec<u8> = (0..200).collect();
        bytes.put(PAGE + 30, &long);
        assert_eq!(bytes.taken(PAGE + 63, 2), [(PAGE + 63, vec![33, 34])]);
        assert_eq!(bytes.taken(0, usize::MAX), [(PAGE + 30, long[..33].to_vec()), (PAGE + 65, long[35..].to_vec())]);
    }
}
