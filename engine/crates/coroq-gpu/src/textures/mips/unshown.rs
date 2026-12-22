// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

const LINE_EVERY: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Sent {
    reads: u32,
    bytes: u64,
}

struct Tally([AtomicU64; 2]);

impl Tally {
    const fn new() -> Self {
        Self([const { AtomicU64::new(0) }; 2])
    }

    fn add(&self, bytes: u64) {
        self.0[0].fetch_add(1, Relaxed);
        self.0[1].fetch_add(bytes, Relaxed);
    }

    fn now(&self) -> [u64; 2] {
        self.0.each_ref().map(|n| n.load(Relaxed))
    }
}

pub(super) struct Counts {
    whole: Tally,
    early: Tally,
    late: Tally,
    shown: Tally,
    unshown: Tally,
    released: Tally,
}

impl Counts {
    const fn new() -> Self {
        Self {
            whole: Tally::new(),
            early: Tally::new(),
            late: Tally::new(),
            shown: Tally::new(),
            unshown: Tally::new(),
            released: Tally::new(),
        }
    }

    pub(super) fn read(&self, sent: &mut Sent, bytes: u64, others: bool, given_up: bool) {
        sent.reads += 1;
        sent.bytes += bytes;
        let of = if given_up {
            &self.late
        } else if others {
            &self.early
        } else {
            &self.whole
        };
        of.add(bytes);
    }

    pub(super) fn ended(&self, sent: Sent, shown: bool) {
        if sent.reads != 0 {
            if shown { &self.shown } else { &self.unshown }.add(sent.bytes);
        }
    }

    pub(super) fn released(&self, sent: impl Iterator<Item = Sent>) {
        sent.filter(|s| s.reads != 0).for_each(|s| self.released.add(s.bytes));
    }

    fn now(&self) -> [[u64; 2]; 6] {
        [&self.whole, &self.early, &self.late, &self.shown, &self.unshown, &self.released].map(Tally::now)
    }
}

pub(super) static COUNTS: Counts = Counts::new();

fn line_of(now: [[u64; 2]; 6]) -> String {
    let [whole, early, late, shown, unshown, released] = now.map(|[n, bytes]| format!("{n} ({} MB)", bytes >> 20));
    format!(
        "mip reads sent to the card since the start: {whole} the last of their change, {early} while others of it were still \
         to land, {late} after it was given up; the changes they were for: {shown} shown, {unshown} ended without being \
         shown, {released} released before their end"
    )
}

pub(super) fn report() {
    static SAID: Mutex<Option<(Instant, [[u64; 2]; 6])>> = Mutex::new(None);
    let now = COUNTS.now();
    if now == [[0; 2]; 6] {
        return;
    }
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if said.as_ref().is_some_and(|(at, last)| *last == now || at.elapsed() < LINE_EVERY) {
            return;
        }
        *said = Some((Instant::now(), now));
    }
    tracing::info!("{}", line_of(now));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_the_changes_they_were_for_are_told_apart() {
        let counts = Counts::new();
        let (mut whole, mut left, mut let_go) = (Sent::default(), Sent::default(), Sent::default());
        counts.read(&mut whole, 100, true, false);
        counts.read(&mut whole, 20, false, false);
        counts.ended(whole, true);
        counts.read(&mut left, 3, true, false);
        counts.read(&mut left, 4, false, true);
        counts.ended(left, false);
        counts.ended(Sent::default(), false);
        counts.read(&mut let_go, 5, true, false);
        counts.released([let_go, Sent::default()].into_iter());
        assert_eq!(counts.now(), [[1, 20], [3, 108], [1, 4], [1, 120], [1, 7], [1, 5]]);
    }

    #[test]
    fn the_line_gives_each_count_with_its_megabytes() {
        let line = line_of([[1, 2 << 20], [3, 4 << 20], [5, 6 << 20], [7, 8 << 20], [9, 10 << 20], [11, 12 << 20]]);
        let reads = ["1 (2 MB) the last", "3 (4 MB) while", "5 (6 MB) after"];
        let changes = ["7 (8 MB) shown", "9 (10 MB) ended", "11 (12 MB) released"];
        for part in reads.iter().chain(&changes) {
            assert!(line.contains(part), "{line}");
        }
    }
}
