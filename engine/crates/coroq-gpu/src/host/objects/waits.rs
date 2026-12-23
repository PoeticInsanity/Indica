// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(in crate::host) enum At {
    OpenLists = 0,
    Card,
    OwnThread,
    Uploads,
}

const PLACES: usize = 4;

const LONG_MS: u64 = 250;

const LONG_BATCH_US: u64 = 50_000;

type Three = [u64; 3];

static WAITED: [[AtomicU64; 3]; PLACES] = [const { [const { AtomicU64::new(0) }; 3] }; PLACES];

static TOOK: [[AtomicU64; 3]; 2] = [const { [const { AtomicU64::new(0) }; 3] }; 2];

fn sum(now: u64, since: impl Iterator<Item = u64>) -> Three {
    since.fold([0; 3], |[objects, ms, longest], since| {
        let waited = now.saturating_sub(since);
        [objects + 1, ms + waited, longest.max(waited)]
    })
}

fn add(to: &[AtomicU64; 3], [objects, time, longest]: Three) {
    to[0].fetch_add(objects, Relaxed);
    to[1].fetch_add(time, Relaxed);
    to[2].fetch_max(longest, Relaxed);
}

pub(in crate::host) fn note(at: At, now: u64, since: impl Iterator<Item = u64>) {
    add(&WAITED[at as usize], sum(now, since));
}

pub(in crate::host) fn note_batch(at: At, now: u64, since: u64, objects: u64) {
    let waited = now.saturating_sub(since);
    add(&WAITED[at as usize], [objects, waited * objects, waited]);
}

pub(in crate::host) fn took(apart: bool, objects: u64, us: u64) {
    add(&TOOK[usize::from(apart)], [objects, us, us]);
}

fn text(waited: &[Three; PLACES], took: &[Three; 2]) -> Option<String> {
    if waited.iter().all(|w| w[2] < LONG_MS) && took.iter().all(|t| t[2] < LONG_BATCH_US) {
        return None;
    }
    let behind = |at: At| {
        let [objects, ms, longest] = waited[at as usize];
        format!("{objects} ({} ms on average, {longest} at most)", ms.checked_div(objects).unwrap_or(0))
    };
    let batches = |apart: bool| {
        let [objects, us, longest] = took[usize::from(apart)].map(|n| n as f64);
        format!("{objects} in {:.1} ms, the longest batch {:.1} ms", us / 1e3, longest / 1e3)
    };
    Some(format!(
        "objects let go, where they waited since the last line (said when one waited {LONG_MS} ms or more at one place, or \
         a batch took {} ms or more to let go): behind the lists the title still recorded {}, then behind the card {}, \
         then for the thread that lets them go {}; the upload memory of the layer's own copies, behind the card only, \
         {}; the system's own time to let them go: on that thread {}; on the thread that lands the card's work, which \
         holds up everything behind it, {}",
        LONG_BATCH_US / 1_000,
        behind(At::OpenLists),
        behind(At::Card),
        behind(At::OwnThread),
        behind(At::Uploads),
        batches(true),
        batches(false),
    ))
}

fn taken<const N: usize>(figures: &[[AtomicU64; 3]; N]) -> [Three; N] {
    figures.each_ref().map(|f| f.each_ref().map(|n| n.swap(0, Relaxed)))
}

pub(in crate::host) fn line() {
    if let Some(text) = text(&taken(&WAITED), &taken(&TOOK)) {
        tracing::info!(target: "coroq_gpu::host", "{text}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_is_counted_from_the_moment_each_object_came() {
        assert_eq!(sum(1_000, [1_000, 990, 700].into_iter()), [3, 310, 300]);
        assert_eq!(sum(5, [9].into_iter()), [1, 0, 0]);
        assert_eq!(sum(5, std::iter::empty()), [0; 3]);
    }

    #[test]
    fn the_line_comes_only_once_something_waited_long() {
        let quick = [[300, 900, 80], [40, 200, 49_999]];
        assert_eq!(text(&[[0; 3]; PLACES], &[[0; 3]; 2]), None);
        assert_eq!(text(&[[900, 9_000, 249], [900, 90, 3], [40, 80, 2], [70, 140, 9]], &quick), None);
        let said = text(&[[900, 9_000, 1_380], [900, 90, 3], [0; 3], [70, 140, 9]], &quick).expect("a line");
        assert!(said.contains("recorded 900 (10 ms on average, 1380 at most)"), "{said}");
        assert!(said.contains("the card 900 (0 ms on average, 3 at most)"), "{said}");
        assert!(said.contains("the thread that lets them go 0 (0 ms on average, 0 at most)"), "{said}");
        assert!(said.contains("behind the card only, 70 (2 ms on average, 9 at most)"), "{said}");
    }

    #[test]
    fn a_batch_slow_to_let_go_is_told_from_a_wait_for_the_lists() {
        let slow = [[279, 68_700, 68_700], [2_292, 393_800, 393_800]];
        let waited = [[2_571, 25_710, 30], [2_571, 77_130, 90], [2_292, 91_680, 40], [0; 3]];
        let said = text(&waited, &slow).expect("a line");
        assert!(said.contains("on that thread 2292 in 393.8 ms, the longest batch 393.8 ms"), "{said}");
        assert!(said.ends_with("behind it, 279 in 68.7 ms, the longest batch 68.7 ms"), "{said}");
    }
}
