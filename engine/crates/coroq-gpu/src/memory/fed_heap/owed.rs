// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::kept::{KEPT_MOST, Kept};
use super::{Outside, card_written, take};

pub(super) struct Owed {
    ranges: Vec<(usize, usize)>,
}

impl Owed {
    pub(super) const fn new() -> Owed {
        Owed { ranges: Vec::new() }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    pub(super) fn ranges(&self) -> &[(usize, usize)] {
        &self.ranges
    }

    pub(super) fn owe(&mut self, writes: impl Iterator<Item = (u64, u64)>) {
        let more: Vec<(usize, usize)> = writes.map(|(at, end)| (at as usize, end as usize)).collect();
        self.ranges = card_written::joined(&self.ranges, &more);
    }

    pub(super) fn absorb(&mut self, other: &mut Owed) {
        if !other.is_empty() {
            self.ranges = card_written::joined(&self.ranges, &std::mem::take(&mut other.ranges));
        }
    }

    pub(super) fn take_again(&mut self, kept: &mut Kept, start: usize, own: &[(usize, usize)]) -> bool {
        while let Some((from, to)) = self.ranges.pop() {
            for (mut at, end) in Outside::new(start + from, start + to, own) {
                while at < end {
                    let len = (end - at).min(KEPT_MOST);
                    if !kept.room(len) {
                        self.ranges.push((at - start, to));
                        return true;
                    }
                    let into = kept.keep((at - start) as u64, len);
                    crate::memory::census_paths::kept(|| take(at, into.as_mut_ptr(), into.len()));
                    at += len;
                }
            }
        }
        !kept.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::super::kept::KEPT_CAP;
    use super::*;

    fn writes(ranges: &[(usize, usize)]) -> impl Iterator<Item = (u64, u64)> {
        ranges.iter().map(|&(from, to)| (from as u64, to as u64))
    }

    fn sent(kept: &mut Kept, card: &mut [u8]) -> Vec<(usize, usize)> {
        let mut upload = vec![0; kept.plan(None) as usize];
        let mut spans = Vec::new();
        kept.write(&mut upload, |_, _| unreachable!("no holes are asked for"), |span| spans.push(span));
        kept.clear();
        spans
            .into_iter()
            .map(|span| {
                let (at, offset, len) = (span.at as usize, span.offset as usize, span.len as usize);
                card[at..at + len].copy_from_slice(&upload[offset..offset + len]);
                (at, at + len)
            })
            .collect()
    }

    #[test]
    fn ranges_owed_twice_or_side_by_side_are_owed_once() {
        let mut owed = Owed::new();
        assert!(owed.is_empty());
        owed.owe(writes(&[(40, 48), (0, 16), (8, 24), (64, 64)]));
        assert_eq!(owed.ranges(), [(0, 24), (40, 48)]);
        owed.owe(writes(&[(24, 30), (44, 60)]));
        assert_eq!(owed.ranges(), [(0, 30), (40, 60)]);
    }

    #[test]
    fn what_the_feed_owes_joins_what_its_sender_owes() {
        let (mut sender, mut feed) = (Owed::new(), Owed::new());
        sender.absorb(&mut feed);
        assert!(sender.is_empty());
        sender.owe(writes(&[(0, 16)]));
        feed.owe(writes(&[(8, 32), (64, 80)]));
        sender.absorb(&mut feed);
        assert_eq!(sender.ranges(), [(0, 32), (64, 80)]);
        assert!(feed.is_empty());
    }

    #[test]
    fn what_is_owed_is_taken_as_title_memory_has_it_now_outside_what_the_card_owns() {
        let mut title: Vec<u8> = vec![1; 4 * KEPT_MOST];
        let base = title.as_ptr() as usize;
        let own = [(base + 100, base + 200)];
        let (mut owed, mut kept) = (Owed::new(), Kept::new());
        owed.owe(writes(&[(300, 300 + 2 * KEPT_MOST), (120, 128), (40, 140)]));
        for (i, byte) in title.iter_mut().enumerate() {
            *byte = (i / 7) as u8;
        }
        assert!(owed.take_again(&mut kept, base, &own));
        assert!(owed.is_empty());
        let mut card = vec![0; title.len()];
        assert_eq!(sent(&mut kept, &mut card), [(40, 100), (300, 300 + 2 * KEPT_MOST)]);
        assert_eq!(card[40..100], title[40..100]);
        assert_eq!(card[300..300 + 2 * KEPT_MOST], title[300..300 + 2 * KEPT_MOST]);
        assert!(!owed.take_again(&mut kept, base, &own));
    }

    #[test]
    fn nothing_is_taken_again_once_the_card_owns_all_that_was_owed() {
        let title = [7u8; 64];
        let base = title.as_ptr() as usize;
        let (mut owed, mut kept) = (Owed::new(), Kept::new());
        owed.owe(writes(&[(8, 16), (32, 40)]));
        assert!(!owed.take_again(&mut kept, base, &[(base, base + 64)]));
        assert!(owed.is_empty() && kept.is_empty());
    }

    #[test]
    fn more_than_is_kept_at_once_goes_up_in_rounds() {
        let title: Vec<u8> = (0..2 * KEPT_CAP + 5).map(|i| (i / 251) as u8).collect();
        let base = title.as_ptr() as usize;
        let (mut owed, mut kept) = (Owed::new(), Kept::new());
        owed.owe(writes(&[(0, 10), (20, title.len())]));
        let (mut card, mut rounds) = (vec![0; title.len()], 0);
        while owed.take_again(&mut kept, base, &[]) {
            assert!(kept.held() <= KEPT_CAP);
            sent(&mut kept, &mut card);
            rounds += 1;
        }
        assert_eq!(rounds, 3);
        assert_eq!(card[..10], title[..10]);
        assert_eq!(card[10..20], [0; 10]);
        assert_eq!(card[20..], title[20..]);
    }
}
