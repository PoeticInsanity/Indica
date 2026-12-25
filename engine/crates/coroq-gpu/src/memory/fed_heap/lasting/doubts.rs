// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

use super::{MOST, PAGE};

pub(super) const WORD: usize = u64::BITS as usize;

pub(super) struct Doubts {
    place: AtomicU64,
    pages: [AtomicU64; MOST / PAGE / WORD],
    under_way: AtomicU64,
}

pub(in crate::memory::fed_heap) struct Apart<'a>(&'a AtomicU64);

impl Drop for Apart<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

impl Doubts {
    pub(super) const fn new() -> Doubts {
        Doubts {
            place: AtomicU64::new(0),
            pages: [const { AtomicU64::new(0) }; MOST / PAGE / WORD],
            under_way: AtomicU64::new(0),
        }
    }

    pub(super) fn put_at(&self, (from, to): (usize, usize)) {
        let (first, last) = (from / PAGE, to.div_ceil(PAGE));
        self.place.store((first as u64) << 16 | (last - first) as u64, SeqCst);
    }

    fn within(&self, from: usize, to: usize) -> Range<usize> {
        let place = self.place.load(SeqCst);
        let (first, count) = ((place >> 16) as usize, (place & 0xFFFF) as usize);
        let within = |page: usize| page.clamp(first, first + count) - first;
        within(from / PAGE)..within(to.div_ceil(PAGE))
    }

    pub(super) fn raise(&self, from: usize, to: usize) {
        for (word, pages) in words(self.within(from, to)) {
            self.pages[word].fetch_or(pages, SeqCst);
        }
    }

    pub(super) fn raised(&self, from: usize, to: usize) -> bool {
        words(self.within(from, to)).any(|(word, pages)| self.pages[word].load(SeqCst) & pages != 0)
    }

    pub(super) fn sent_apart(&self, from: usize, to: usize) -> Option<Apart<'_>> {
        if self.within(from, to).is_empty() {
            return None;
        }
        self.under_way.fetch_add(1, SeqCst);
        let apart = Apart(&self.under_way);
        self.raise(from, to);
        Some(apart)
    }

    pub(super) fn settled(&self, word: usize) -> u64 {
        let raised = self.pages[word].swap(0, SeqCst);
        if raised != 0 && self.under_way.load(SeqCst) != 0 {
            self.pages[word].fetch_or(raised, SeqCst);
        }
        raised
    }
}

fn words(pages: Range<usize>) -> impl Iterator<Item = (usize, u64)> {
    let below = |bit: usize| if bit < WORD { (1 << bit) - 1 } else { u64::MAX };
    (pages.start / WORD..pages.end.div_ceil(WORD)).map(move |word| {
        let bit = |page: usize| page.clamp(word * WORD, (word + 1) * WORD) - word * WORD;
        (word, below(bit(pages.end)) & !below(bit(pages.start)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_of_a_range_are_those_it_touches() {
        for (start, end) in [(0, 0), (0, 1), (5, 5), (63, 65), (0, 64), (64, 128), (3, 300), (127, 129), (190, 191)] {
            let mut met = Vec::new();
            for (word, pages) in words(start..end) {
                met.extend((0..WORD).filter(|bit| pages >> bit & 1 != 0).map(|bit| word * WORD + bit));
            }
            assert_eq!(met, (start..end).collect::<Vec<_>>(), "{start}..{end}");
        }
    }

    #[test]
    fn a_doubt_is_raised_only_where_the_lasting_data_lies() {
        let doubts = Doubts::new();
        assert!(doubts.sent_apart(0, usize::MAX).is_none(), "nothing is known yet");
        let place = (0x7_5DF1_B000 + 100, 0x7_5DF1_B000 + 100 * PAGE + 7);
        doubts.put_at(place);
        assert!(doubts.sent_apart(place.0 / PAGE * PAGE - 1, place.0 / PAGE * PAGE).is_none());
        assert!(doubts.sent_apart(place.1.next_multiple_of(PAGE), usize::MAX).is_none());
        let page = |n: usize| (place.0 / PAGE + n) * PAGE;
        drop(doubts.sent_apart(page(1) - 1, page(1) + 1).expect("two pages of it"));
        drop(doubts.sent_apart(page(100) + 6, page(200)).expect("its last page"));
        let raised: Vec<usize> = (0..=100).filter(|&n| doubts.raised(page(n), page(n) + 1)).collect();
        assert_eq!(raised, [0, 1, 100]);
        assert_eq!(doubts.settled(0), 0b11);
        assert_eq!(doubts.settled(1), 1 << (100 - WORD));
        assert!(!doubts.raised(0, usize::MAX), "settled");
    }

    #[test]
    fn a_doubt_stays_while_something_goes_up_by_itself() {
        let doubts = Doubts::new();
        doubts.put_at((0, 64 * PAGE));
        let apart = doubts.sent_apart(3 * PAGE, 4 * PAGE);
        assert!(apart.is_some());
        assert_eq!([doubts.settled(0), doubts.settled(0)], [1 << 3; 2], "it may still be written");
        drop(apart);
        assert_eq!([doubts.settled(0), doubts.settled(0)], [1 << 3, 0]);
    }

    #[test]
    fn the_largest_range_has_a_doubt_for_each_page() {
        let doubts = Doubts::new();
        for from in [0, 1, PAGE - 1] {
            let place = (from, from + MOST - PAGE);
            doubts.put_at(place);
            doubts.raise(place.0, place.1);
            assert_eq!(doubts.settled(MOST / PAGE / WORD - 1), if from == 0 { u64::MAX >> 1 } else { u64::MAX }, "{from}");
            (0..MOST / PAGE / WORD).for_each(|word| _ = doubts.settled(word));
        }
    }
}
