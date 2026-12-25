// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

const UNIT: usize = 32;
const WORD: usize = 8;
const ONE_PAGE_IN: u64 = 64;
const MOST_SAID: u64 = 16;

pub(super) struct Watched {
    title: usize,
    card: usize,
    len: usize,
    kept: Mutex<Vec<u8>>,
    tables: Box<[AtomicU64]>,
    pages: AtomicU64,
    read: AtomicU64,
    strangers: AtomicU64,
    addresses: [AtomicU64; 2],
    looked: [AtomicU64; 2],
    compared: [AtomicU64; 2],
    left_out: AtomicU64,
    played: AtomicU64,
}

impl Watched {
    pub(super) fn new(title: usize, card: usize, len: usize) -> Watched {
        let kept = unsafe { std::slice::from_raw_parts(title as *const u8, len) }.to_vec();
        Watched {
            title,
            card,
            len,
            kept: Mutex::new(kept),
            tables: (0..len.div_ceil(UNIT * 64)).map(|_| AtomicU64::new(0)).collect(),
            pages: AtomicU64::new(0),
            read: AtomicU64::new(0),
            strangers: AtomicU64::new(0),
            addresses: [const { AtomicU64::new(0) }; 2],
            looked: [const { AtomicU64::new(0) }; 2],
            compared: [const { AtomicU64::new(0) }; 2],
            left_out: AtomicU64::new(0),
            played: AtomicU64::new(0),
        }
    }

    fn units(&self, at: usize, len: usize) -> std::ops::Range<usize> {
        let from = at.saturating_sub(self.title).min(self.len);
        from / UNIT..(from + len).min(self.len).div_ceil(UNIT)
    }

    pub(super) fn played(&self, bytes: usize) {
        self.played.fetch_add(bytes as u64, Relaxed);
    }

    pub(super) fn ours(&self, at: usize, len: usize) {
        let from = at.saturating_sub(self.title).min(self.len);
        let to = (from + len).min(self.len);
        let now = unsafe { std::slice::from_raw_parts((self.title + from) as *const u8, to - from) };
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)[from..to].copy_from_slice(now);
    }

    pub(super) fn table(&self, at: usize, len: usize) {
        for unit in self.units(at, len) {
            self.tables[unit / 64].fetch_or(1 << (unit % 64), Relaxed);
        }
    }

    fn strangers_in(&self, at: usize, len: usize, let_go: bool, mut each: impl FnMut(usize, &[u8], &[u8])) -> usize {
        let units = self.units(at, len);
        let (mut found, mut first) = (0, None);
        {
            let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
            for unit in units.clone() {
                let place = unit * UNIT..(unit * UNIT + UNIT).min(self.len);
                let mut read = [0u8; UNIT];
                let now = &mut read[..place.len()];
                unsafe { std::ptr::copy_nonoverlapping((self.title + place.start) as *const u8, now.as_mut_ptr(), now.len()) };
                let was = &mut kept[place.clone()];
                if was == now {
                    continue;
                }
                if self.tables[unit / 64].load(Relaxed) >> (unit % 64) & 1 == 0 {
                    each(place.start, was, now);
                    found += 1;
                }
                was.copy_from_slice(now);
                first = first.or((found == 1).then_some((self.title + place.start, read)));
            }
        }
        for unit in units.filter(|_| let_go) {
            self.tables[unit / 64].fetch_and(!(1 << (unit % 64)), Relaxed);
        }
        if let Some((at, now)) = first
            && self.strangers.fetch_add(found as u64, Relaxed) < MOST_SAID
        {
            tracing::warn!(
                "the title's pages of constants: {found} blocks of {UNIT} bytes written in the title's own memory with no \
                 table of views there, the first at {at:#x}: {now:02x?}"
            );
        }
        found
    }

    pub(super) fn released(&self, at: usize, len: usize) -> usize {
        let found = self.strangers_in(at, len, true, |_, _, _| ());
        if self.pages.fetch_add(1, Relaxed).is_multiple_of(ONE_PAGE_IN) {
            self.addresses_on_card(at, len);
        }
        found
    }

    pub(super) fn sent_from_the_title(&self, at: usize, len: usize, let_go: bool) -> usize {
        self.strangers_in(at, len, let_go, |from, was, now| {
            for word in (0..now.len()).step_by(WORD) {
                let part = word..(word + WORD).min(now.len());
                if was[part.clone()] != now[part.clone()] {
                    let card = (self.card + from + part.start) as *mut u8;
                    unsafe { std::ptr::copy_nonoverlapping(now[part.clone()].as_ptr(), card, part.len()) };
                }
            }
        })
    }

    fn addresses_on_card(&self, at: usize, len: usize) {
        let from = at.saturating_sub(self.title).min(self.len);
        let len = len.min(self.len - from);
        let mut words = vec![0u64; len / 8];
        unsafe { super::read_card(self.card + from, words.as_mut_ptr().cast(), len / 8 * 8) };
        self.read.fetch_add(1, Relaxed);
        self.look(1, self.card + from, words.into_iter());
    }

    pub(super) fn same(&self, at: usize, len: usize) {
        let from = at.saturating_sub(self.title).min(self.len);
        let len = len.min(self.len - from);
        let mut on_card = vec![0u8; len];
        unsafe { super::read_card(self.card + from, on_card.as_mut_ptr(), len) };
        let title = unsafe { std::slice::from_raw_parts((self.title + from) as *const u8, len) };
        let is_table = |unit: usize| self.tables[unit / 64].load(Relaxed) >> (unit % 64) & 1 != 0;
        let differs = |k: &usize| on_card[*k] != title[*k] && !is_table((from + k) / UNIT);
        let (first, count) = (0..len).filter(differs).fold((None, 0u64), |(first, count), k| (first.or(Some(k)), count + 1));
        let tables = self.units(at, len).filter(|&unit| is_table(unit)).count();
        self.left_out.fetch_add((tables * UNIT) as u64, Relaxed);
        self.compared[0].fetch_add(len as u64, Relaxed);
        if let Some(first) = first
            && self.compared[1].fetch_add(count, Relaxed) < MOST_SAID
        {
            let word = first / 8 * 8..(first / 8 * 8 + 8).min(len);
            tracing::warn!(
                "the title's pages of constants: the card reads {count} of {len} bytes otherwise than the title wrote them, \
                 the first at {:#x}: {:02x?} for {:02x?}",
                at + first,
                &on_card[word.clone()],
                &title[word],
            );
        }
    }

    pub(super) fn addresses_in(&self, at: usize, len: usize) {
        let from = at.next_multiple_of(8);
        let words = (at + len).saturating_sub(from) / 8;
        self.look(0, from, (0..words).map(|k| unsafe { (from as *const u64).add(k).read() }));
    }

    fn look(&self, place: usize, at: usize, words: impl Iterator<Item = u64>) {
        let (mut looked, mut found, mut first) = (0, 0, None);
        for (k, word) in words.enumerate() {
            looked += 1;
            if (word as usize).wrapping_sub(self.card) < self.len {
                found += 1;
                first = first.or(Some((at + 8 * k, word)));
            }
        }
        self.looked[place].fetch_add(looked * 8, Relaxed);
        if let Some((at, word)) = first
            && self.addresses[place].fetch_add(found, Relaxed) < MOST_SAID
            && place == 0
        {
            tracing::warn!(
                "the title's pages of constants: {found} addresses in the card's own memory lie in what the card reads, \
                 the first at {at:#x}: {word:#x}"
            );
        }
    }

    pub(super) fn line(&self, frames: f64) {
        let taken = |n: &AtomicU64| n.load(Relaxed);
        tracing::info!(
            "the title's pages of constants, watched, since they were handed over: {} pages let go, {} of them read back from \
             the card, with {} addresses of these pages in {:.1} MB, which the title alone follows (its lists of who still \
             reads a page); to be none: blocks of {UNIT} bytes written in the title's own memory beside its tables {}, \
             addresses of the card's own memory in the heaps {} (of {:.1} MB looked at), bytes the card reads otherwise {} \
             (of {:.1} MB, in a replay, {:.1} of them the title's tables, which stay its own; {:.1} MB written by the \
             replay); over {frames:.0} frames",
            taken(&self.pages),
            taken(&self.read),
            taken(&self.addresses[1]),
            taken(&self.looked[1]) as f64 / 1e6,
            taken(&self.strangers),
            taken(&self.addresses[0]),
            taken(&self.looked[0]) as f64 / 1e6,
            taken(&self.compared[1]),
            taken(&self.compared[0]) as f64 / 1e6,
            taken(&self.left_out) as f64 / 1e6,
            taken(&self.played) as f64 / 1e6,
        );
    }

    #[cfg(test)]
    pub(super) fn found(&self) -> [u64; 3] {
        [&self.strangers, &self.addresses[0], &self.addresses[1]].map(|n| n.load(Relaxed))
    }

    #[cfg(test)]
    pub(super) fn differing(&self) -> [u64; 2] {
        self.compared.each_ref().map(|n| n.load(Relaxed))
    }
}
