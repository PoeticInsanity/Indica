// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RANGE, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATES, ID3D12CommandList,
    ID3D12GraphicsCommandList, ID3D12Resource,
};

use super::{Why, for_test, lock};
use crate::host::deferred::HeapWrite;
use crate::host::sends::changes_state;
use crate::host::{Host, copy_title, retire, transition};
use crate::memory::fed_heap::card_may_have_written;
use crate::memory::host_pools::Pool;
use crate::memory::shadow::Shadow;
use crate::submission::barriers::card_writes::{Before, finish};

const MOST_IN_ONE: u64 = 1 << 20;
const MOST: usize = 4 << 20;

const OWN: usize = 5;
const OWN_APART: usize = 6;
const NAMED: usize = 3;

static SEEN: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
static UNSEEN: Mutex<Unseen> = Mutex::new(Unseen { too_big: 0, sizeless: 0, largest: Vec::new(), first: Vec::new() });
static LAST: Mutex<Option<Ends>> = Mutex::new(None);

struct Range {
    copy: Arc<Shadow>,
    address: u64,
    on_the_card: u64,
    at: usize,
    len: usize,
    from_the_title: bool,
}

struct Card {
    upload: ID3D12Resource,
    back: ID3D12Resource,
    kept: ID3D12Resource,
}

unsafe impl Send for Card {}

impl Drop for Card {
    fn drop(&mut self) {
        retire(self.upload.clone());
        retire(self.back.clone());
        retire(self.kept.clone());
    }
}

impl Card {
    fn read(&self, from: usize, len: usize) -> Option<Vec<u8>> {
        let mut data = std::ptr::null_mut();
        let asked = D3D12_RANGE { Begin: from, End: from + len };
        unsafe { self.back.Map(0, Some(&raw const asked), Some(&mut data)) }.ok()?;
        let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>().add(from), len) }.to_vec();
        unsafe { self.back.Unmap(0, Some(&D3D12_RANGE::default())) };
        Some(bytes)
    }
}

#[derive(Clone, Copy)]
enum Part {
    First,
    PutBack,
    Second,
}

struct End {
    address: u64,
    at: usize,
    len: usize,
    from_the_title: bool,
}

struct Ends {
    card: Card,
    ranges: Vec<End>,
    size: usize,
}

#[derive(Default)]
pub(super) struct Left {
    ranges: Vec<Range>,
    bytes: Vec<u8>,
    card: Option<Card>,
}

fn outside(kept: impl Iterator<Item = (u64, u64)>, from: u64, to: u64) -> Vec<(u64, u64)> {
    let mut rest = vec![(from, to)];
    for (a, b) in kept.filter(|&(a, b)| a < to && from < b) {
        rest = rest
            .into_iter()
            .flat_map(|(from, to)| [(from, to.min(a)), (from.max(b), to)])
            .filter(|(from, to)| from < to)
            .collect();
    }
    rest
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alike {
    Same,
    InAnotherOrder,
    Apart,
}

fn alike(first: &[u8], second: &[u8]) -> Alike {
    if first == second {
        return Alike::Same;
    }
    let sorted = |bytes: &[u8]| {
        let mut words: Vec<[u8; 4]> = bytes.chunks(4).map(|word| std::array::from_fn(|n| word.get(n).copied().unwrap_or(0))).collect();
        words.sort_unstable();
        words
    };
    if sorted(first) == sorted(second) { Alike::InAnotherOrder } else { Alike::Apart }
}

fn word_at(bytes: &[u8], at: usize) -> u32 {
    let from = at & !3;
    u32::from_le_bytes(std::array::from_fn(|n| bytes.get(from + n).copied().unwrap_or(0)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    FromTheTitle,
    OfTheCard,
    TooBigOfTheCard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    from: u64,
    to: u64,
    sized: bool,
    program: u64,
    phase: Option<&'static str>,
}

const WORD: u64 = 4;

impl Place {
    fn of(write: &HeapWrite) -> Place {
        let sized = write.len < write.copy.left(write.address);
        let to = write.address + if sized { write.len } else { WORD };
        Place { from: write.address, to, sized, program: write.program, phase: write.phase }
    }

    fn len(&self) -> u64 {
        self.to - self.from
    }

    fn said(&self) -> String {
        let len = if self.sized { format!("+{:#x} ({:.2} MB)", self.len(), self.len() as f64 / 1e6) } else { String::new() };
        format!("{:#x}{len} written by {:016x} in {}", self.from, self.program, self.phase.unwrap_or("no phase"))
    }

    fn found(&self, by_the_card: bool, before: &[(u64, u64)]) -> Result<Found, Why> {
        let too_big = !self.sized || self.to - self.from > MOST_IN_ONE;
        match by_the_card {
            true if too_big => Ok(Found::TooBigOfTheCard),
            true => Ok(Found::OfTheCard),
            false if too_big => Err(Why::Sizeless),
            false if before.iter().any(|&(from, to)| from < self.to && self.from < to) => Err(Why::GoesOn),
            false => Ok(Found::FromTheTitle),
        }
    }
}

pub(super) fn places(writes: &[HeapWrite]) -> impl Iterator<Item = (u64, u64)> {
    writes.iter().map(Place::of).map(|place| (place.from, place.to))
}

#[derive(Default)]
struct Unseen {
    too_big: u64,
    sizeless: u64,
    largest: Vec<Place>,
    first: Vec<Place>,
}

impl Unseen {
    fn add(&mut self, place: Place) {
        if !place.sized {
            self.sizeless += 1;
            if self.first.len() < NAMED && self.first.iter().all(|known| known.from != place.from) {
                self.first.push(place);
            }
            return;
        }
        self.too_big += 1;
        match self.largest.iter_mut().find(|known| known.from == place.from) {
            Some(known) if known.len() >= place.len() => return,
            Some(known) => *known = place,
            None => self.largest.push(place),
        }
        self.largest.sort_by_key(|place| std::cmp::Reverse(place.len()));
        self.largest.truncate(NAMED);
    }

    fn said(&self) -> Option<String> {
        let part = |count: u64, what: &str, places: &[Place]| {
            let places: Vec<String> = places.iter().map(Place::said).collect();
            (count > 0).then(|| format!("{count} {what} {}", places.join(", ")))
        };
        let parts = [part(self.too_big, "too big, the largest", &self.largest), part(self.sizeless, "of no known size, first", &self.first)];
        let parts: Vec<String> = parts.into_iter().flatten().collect();
        (!parts.is_empty()).then(|| parts.join("; "))
    }
}

fn not_looked_at(place: Place) {
    SEEN[OWN].fetch_add(1, Ordering::Relaxed);
    lock(&UNSEEN).add(place);
}

pub(super) fn not_compared() -> Option<String> {
    std::mem::take(&mut *lock(&UNSEEN)).said()
}

fn refused(place: &Place, why: Why) {
    static SAID: AtomicU64 = AtomicU64::new(0);
    if SAID.fetch_add(1, Ordering::Relaxed) < 32 {
        tracing::info!(
            target: "coroq_gpu::host",
            range = format_args!("{:#x}+{:#x}", place.from, place.to - place.from),
            sized = place.sized,
            program = format_args!("{:016x}", place.program),
            "the image in the middle: a range that cannot be put back: {} (the first 32 are said)",
            why.said()
        );
    }
}

pub(super) fn say(writes: &[HeapWrite], before: &[(u64, u64)]) {
    for place in writes.iter().map(Place::of) {
        if let Err(why) = place.found(card_may_have_written(place.from, place.to - place.from), before) {
            refused(&place, why);
        }
    }
}

impl Left {
    pub(super) fn keep(&mut self, writes: &[HeapWrite], before: &[(u64, u64)]) -> Result<(), Why> {
        for write in writes {
            let place = Place::of(write);
            let found = place
                .found(card_may_have_written(place.from, place.to - place.from), before)
                .inspect_err(|&why| refused(&place, why))?;
            let from_the_title = found == Found::FromTheTitle;
            if found == Found::TooBigOfTheCard {
                not_looked_at(place);
                continue;
            }
            let kept = self.ranges.iter().map(|range| (range.address, range.address + range.len as u64));
            for (from, to) in outside(kept, place.from, place.to) {
                let (at, len) = (self.bytes.len(), (to - from) as usize);
                let on_the_card = write.copy.offset_in(from).ok_or(Why::Sizeless)?;
                if at + len > MOST {
                    if from_the_title {
                        return Err(Why::Room);
                    }
                    not_looked_at(Place { from, to, ..place });
                    continue;
                }
                self.bytes.resize(at + len, 0);
                if from_the_title {
                    copy_title(self.bytes[at..].as_mut_ptr(), from as *const u8, len);
                }
                self.ranges.push(Range { copy: write.copy.clone(), address: from, on_the_card, at, len, from_the_title });
            }
        }
        Ok(())
    }

    fn from_the_title(&self) -> impl Iterator<Item = &Range> {
        self.ranges.iter().filter(|range| range.from_the_title)
    }

    pub(super) fn put_back(&mut self, host: &Host, number: u64) -> Result<Option<ID3D12CommandList>, Why> {
        if self.ranges.is_empty() || for_test("left") {
            return Ok(None);
        }
        let size = self.bytes.len();
        let (upload, data) = host.upload_buffer(Pool::Upload, size as u64).ok_or(Why::Room)?;
        unsafe { data.copy_from_nonoverlapping(self.bytes.as_ptr(), size) };
        if for_test("spoilt")
            && let Some(first) = self.from_the_title().next()
        {
            unsafe { data.add(first.at).write(self.bytes[first.at] ^ 1) };
        }
        let Some((back, kept)) = host.read_back_buffer(Pool::ReadBack, 3 * size as u64).zip(host.uav_buffer(Pool::Copies, size as u64)) else {
            retire(upload);
            return Err(Why::Room);
        };
        self.card = Some(Card { upload: upload.clone(), back, kept: kept.clone() });
        let put_back = self.from_the_title().fold((0, 0), |(ranges, bytes), range| (ranges + 1, bytes + range.len as u64));
        SEEN[0].fetch_add(put_back.0, Ordering::Relaxed);
        SEEN[1].fetch_add(put_back.1, Ordering::Relaxed);
        SEEN[OWN].fetch_add(self.ranges.len() as u64 - put_back.0, Ordering::Relaxed);
        let list = host.recorded_beside(number, "layer: what the card wrote over, back as the title left it", self.held(), |list| {
            self.look(list, Part::First);
            self.copy_to(list, &kept, 0);
            self.moves(list, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
            self.fill(list, &upload);
            self.moves(list, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
            self.look(list, Part::PutBack);
        });
        if list.is_none() {
            self.card = None;
            return Err(Why::Room);
        }
        Ok(list)
    }

    pub(super) fn are_back(&self) -> bool {
        let Some(card) = &self.card else { return true };
        let size = self.bytes.len();
        let Some(now) = card.read(Part::PutBack as usize * size, size) else { return false };
        let differs = |range: &Range| {
            let at = (range.at..range.at + range.len).find(|&at| now[at] != self.bytes[at])?;
            Some((at, range.address + (at - range.at) as u64))
        };
        let Some((at, address)) = self.from_the_title().find_map(differs) else { return true };
        tracing::warn!(
            target: "coroq_gpu::host",
            address = format_args!("{:#x}", address & !3),
            on_the_card = word_at(&now, at),
            left_by_the_title = word_at(&self.bytes, at),
            "the image in the middle: what the card writes over is not back as the title left it"
        );
        false
    }

    pub(super) fn as_the_first_left_it(&self, host: &Host, number: u64) -> Result<Option<ID3D12CommandList>, Why> {
        let Some(Card { kept, .. }) = &self.card else { return Ok(None) };
        let name = "layer: what the card wrote over, back as the image left it";
        host.recorded_beside(number, name, self.held(), |list| self.fill(list, kept)).map(Some).ok_or(Why::Room)
    }

    pub(super) fn look_at_the_end(&self, list: &ID3D12GraphicsCommandList) {
        self.look(list, Part::Second);
    }

    pub(super) fn looked(&mut self) {
        let end = |range: &Range| End { address: range.address, at: range.at, len: range.len, from_the_title: range.from_the_title };
        let ranges = self.ranges.iter().map(end).collect();
        let ends = self.card.take().map(|card| Ends { card, ranges, size: self.bytes.len() });
        drop(std::mem::replace(&mut *lock(&LAST), ends));
    }

    pub(super) fn held(&self) -> Vec<Arc<Shadow>> {
        self.copies().cloned().collect()
    }

    fn copies(&self) -> impl Iterator<Item = &Arc<Shadow>> {
        let first = |n: usize| self.ranges[..n].iter().all(|before| !Arc::ptr_eq(&before.copy, &self.ranges[n].copy));
        (0..self.ranges.len()).filter(move |&n| first(n)).map(|n| &self.ranges[n].copy)
    }

    fn moves(&self, list: &ID3D12GraphicsCommandList, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) {
        let barriers: Vec<_> = self
            .copies()
            .filter(|copy| changes_state(&copy.buffer))
            .map(|copy| transition(&copy.buffer, from, to))
            .collect();
        if !barriers.is_empty() {
            unsafe { list.ResourceBarrier(&barriers) };
        }
        finish(list, Before::Copies);
    }

    fn fill(&self, list: &ID3D12GraphicsCommandList, upload: &ID3D12Resource) {
        for range in self.from_the_title() {
            unsafe { list.CopyBufferRegion(&range.copy.buffer, range.on_the_card, upload, range.at as u64, range.len as u64) };
        }
    }

    fn look(&self, list: &ID3D12GraphicsCommandList, part: Part) {
        let Some(card) = &self.card else { return };
        self.copy_to(list, &card.back, part as u64 * self.bytes.len() as u64);
    }

    fn copy_to(&self, list: &ID3D12GraphicsCommandList, to: &ID3D12Resource, from: u64) {
        for range in &self.ranges {
            unsafe { list.CopyBufferRegion(to, from + range.at as u64, &range.copy.buffer, range.on_the_card, range.len as u64) };
        }
    }
}

pub(super) fn look_back() {
    let Some(ends) = lock(&LAST).take() else { return };
    let part = |part: Part| ends.card.read(part as usize * ends.size, ends.size);
    let Some((first, second)) = part(Part::First).zip(part(Part::Second)) else { return };
    for &End { address, at, len, from_the_title } in &ends.ranges {
        let (first, second) = (&first[at..at + len], &second[at..at + len]);
        let alike = alike(first, second);
        let apart = SEEN[2 + alike as usize].fetch_add(1, Ordering::Relaxed);
        SEEN[OWN_APART].fetch_add(u64::from(alike == Alike::Apart && !from_the_title), Ordering::Relaxed);
        if alike == Alike::Apart && apart < 32 {
            let differ = |n: &usize| first[*n] != second[*n];
            let at = (0..len).find(differ).unwrap_or(0) & !3;
            tracing::info!(
                target: "coroq_gpu::host",
                range = format_args!("{address:#x}+{len:#x}"),
                at = format_args!("{at:#x}"),
                first = word_at(first, at),
                second = word_at(second, at),
                bytes = (0..len).filter(differ).count(),
                from_the_title,
                "the image in the middle: a range the card writes did not end as in the first image (the first 32 are said)"
            );
        }
    }
}

pub(super) fn taken() -> [u64; 7] {
    SEEN.each_ref().map(|count| count.swap(0, Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_is_kept_as_it_was_before_the_first_write_only() {
        let kept = [(16, 32), (48, 64)];
        let rest = |from, to| outside(kept.into_iter(), from, to);
        assert_eq!(rest(0, 16), [(0, 16)]);
        assert_eq!(rest(16, 32), []);
        assert_eq!(rest(20, 28), []);
        assert_eq!(rest(8, 24), [(8, 16)]);
        assert_eq!(rest(24, 56), [(32, 48)]);
        assert_eq!(rest(0, 80), [(0, 16), (32, 48), (64, 80)]);
    }

    #[test]
    fn only_what_comes_from_the_title_is_put_back() {
        let place = |from, len, sized| Place { from, to: from + len, sized, program: 0, phase: None };
        let before = [(0x1000, 0x1040)];
        assert_eq!(place(0x1040, 0x40, true).found(false, &before), Ok(Found::FromTheTitle));
        assert_eq!(place(0x103c, 0x40, true).found(false, &before), Err(Why::GoesOn));
        assert_eq!(place(0x103c, 0x40, true).found(true, &before), Ok(Found::OfTheCard));
        assert_eq!(place(0x2000, MOST_IN_ONE + 4, true).found(false, &before), Err(Why::Sizeless));
        assert_eq!(place(0x2000, MOST_IN_ONE + 4, true).found(true, &before), Ok(Found::TooBigOfTheCard));
        assert_eq!(place(0x2000, WORD, false).found(false, &before), Err(Why::Sizeless));
        assert_eq!(place(0x2000, WORD, false).found(true, &before), Ok(Found::TooBigOfTheCard));
    }

    #[test]
    fn what_is_not_compared_is_said_with_the_largest_first() {
        let place = |from: u64, len: u64, sized: bool| Place { from, to: from + len, sized, program: 0xab, phase: Some("phase 7") };
        let mut unseen = Unseen::default();
        assert_eq!(unseen.said(), None);
        for (from, len) in [(0x1000, 2_000_000), (0x2000, 3_000_000), (0x1000, 5_000_000), (0x3000, 4_000_000), (0x4000, 1_100_000), (0x3000, 1)] {
            unseen.add(place(from, len, true));
        }
        assert_eq!(unseen.largest.iter().map(|place| (place.from, place.len())).collect::<Vec<_>>(), [
            (0x1000, 5_000_000),
            (0x3000, 4_000_000),
            (0x2000, 3_000_000)
        ]);
        unseen.largest.truncate(1);
        [0x9000, 0x9000, 0xa000].into_iter().for_each(|from| unseen.add(place(from, WORD, false)));
        let said = "6 too big, the largest 0x1000+0x4c4b40 (5.00 MB) written by 00000000000000ab in phase 7; 3 of no known size, first \
                    0x9000 written by 00000000000000ab in phase 7, 0xa000 written by 00000000000000ab in phase 7";
        assert_eq!(unseen.said().as_deref(), Some(said));
    }

    #[test]
    fn what_ends_with_the_same_words_is_told_from_what_does_not() {
        let bytes = |words: &[u32]| words.iter().flat_map(|word| word.to_le_bytes()).collect::<Vec<u8>>();
        assert_eq!(alike(&bytes(&[3, 1, 2]), &bytes(&[3, 1, 2])), Alike::Same);
        assert_eq!(alike(&bytes(&[3, 1, 2]), &bytes(&[3, 2, 1])), Alike::InAnotherOrder);
        assert_eq!(alike(&bytes(&[3, 1, 2]), &bytes(&[6, 1, 2])), Alike::Apart);
        assert_eq!(word_at(&bytes(&[3, 1, 2]), 6), 1);
    }
}
