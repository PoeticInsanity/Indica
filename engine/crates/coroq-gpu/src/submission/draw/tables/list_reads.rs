// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::packed_shifts;
use crate::diag::turns::Turns;

const SWITCH: &str = "COROQ_LISTS_AS_READ";
static TURNS: Turns = Turns::of(SWITCH);

#[cfg(test)]
thread_local! {
    pub(in crate::submission::draw) static WHOLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(in crate::submission::draw) static MADE_WHOLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn lists_as_read() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var(SWITCH).map_or(cfg!(test), |value| value.trim() == "1") && packed_shifts::kept();
        tracing::info!(
            on,
            "table lists: a table's list holds {} ({SWITCH}{})",
            if on { "the entries the bound programs read there, and none is made where they read nothing" } else { "every entry of its table" },
            if on { "" } else { "=1: only the entries the bound programs read there" }
        );
        on
    })
}

#[inline]
pub(in crate::submission::draw) fn on_now() -> bool {
    lists_as_read() && TURNS.on()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ListReads {
    words: Box<[u64]>,
}

impl ListReads {
    pub(crate) fn of(mut entries: Vec<(u8, u32)>) -> ListReads {
        entries.sort_unstable();
        let mut words: Vec<u64> = Vec::new();
        let mut head = 0;
        for (slot, entry) in entries {
            if words.is_empty() || words[head] >> 32 != u64::from(slot) {
                head = words.len();
                words.push(u64::from(slot) << 32);
            }
            let at = head + 1 + entry as usize / 64;
            if words.len() <= at {
                words[head] += (at + 1 - words.len()) as u64;
                words.resize(at + 1, 0);
            }
            words[at] |= 1 << (entry % 64);
        }
        ListReads { words: words.into_boxed_slice() }
    }

    pub(in crate::submission::draw) fn words(&self) -> &[u64] {
        &self.words
    }

    fn tables(&self) -> impl Iterator<Item = (u8, &[u64])> {
        let mut left = &self.words[..];
        std::iter::from_fn(move || {
            let (&head, rest) = left.split_first()?;
            let (bits, others) = rest.split_at(head as u32 as usize);
            left = others;
            Some(((head >> 32) as u8, bits))
        })
    }

    #[inline]
    pub(super) fn of_table(&self, slot: u8) -> &[u64] {
        self.tables().find(|(of, _)| *of == slot).map_or(&[], |(_, bits)| bits)
    }

    #[cfg(test)]
    pub(crate) fn entries(&self) -> Vec<(u8, u32)> {
        let set = |(slot, bits): (u8, &[u64])| -> Vec<(u8, u32)> {
            (0..bits.len() as u32 * 64).filter(|k| bits[*k as usize / 64] & 1 << (k % 64) != 0).map(|k| (slot, k)).collect()
        };
        self.tables().flat_map(set).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::ListReads;

    #[test]
    fn what_a_program_reads_is_told_for_each_table_apart() {
        assert_eq!(ListReads::of(Vec::new()), ListReads::default());
        let entries = vec![(1, 130), (0, 147), (1, 0), (7, 63), (1, 0), (0, 64), (7, 64)];
        let reads = ListReads::of(entries);
        assert_eq!(reads.entries(), [(0, 64), (0, 147), (1, 0), (1, 130), (7, 63), (7, 64)]);
        assert_eq!(reads.of_table(0), [0, 1, 1 << (147 - 128)]);
        assert_eq!(reads.of_table(1), [1, 0, 1 << 2]);
        assert_eq!(reads.of_table(7), [1 << 63, 1]);
        assert!([2, 6, 8].iter().all(|&slot| reads.of_table(slot).is_empty()));
    }
}
