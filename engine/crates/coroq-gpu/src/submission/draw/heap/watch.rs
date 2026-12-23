// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::RangeInclusive;
use std::sync::OnceLock;
use std::time::Instant;

use crate::host::{FastMap, FastSet};

use super::watch_stats::Upkeep;

pub(super) type Watch = (u64, u64);
pub(super) const PAGE: u64 = crate::memory::watch::PAGE as u64;

const ALWAYS: u64 = u64::MAX;
const MAX_PAGES: u64 = 16;
const REFS_MOST: usize = 1 << 19;
const CANDIDATES_MOST: usize = 1 << 16;
const MAX_PROBES: u64 = 4096;
const MAX_CAPACITY_BYTES: usize = 64 << 20;

pub(super) fn requested(value: Option<&std::ffi::OsStr>) -> bool {
    value == Some(std::ffi::OsStr::new("1"))
}

fn use_index(value: Option<&std::ffi::OsStr>, stand: bool) -> bool {
    value.map_or(stand, |_| requested(value))
}

pub(crate) fn heap_watch_index() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = use_index(
            std::env::var_os("COROQ_HEAP_WATCH_INDEX").as_deref(),
            super::super::stand_enabled(),
        );
        tracing::info!(on, "heap watch index");
        on
    })
}

#[cfg(test)]
#[test]
fn record_stand_respects_an_explicit_index_policy() {
    use std::ffi::OsStr;
    for stand in [false, true] {
        assert_eq!(use_index(None, stand), stand);
        assert!(!use_index(Some(OsStr::new("0")), stand));
        assert!(!use_index(Some(OsStr::new("1 ")), stand));
        assert!(use_index(Some(OsStr::new("1")), stand));
    }
}

fn pages((start, end): Watch) -> Option<RangeInclusive<u64>> {
    (start < end).then(|| start / PAGE..=(end - 1) / PAGE)
}

fn buckets(watch: Watch) -> RangeInclusive<u64> {
    match pages(watch) {
        Some(range) if range.end() - range.start() < MAX_PAGES => range,
        _ => ALWAYS..=ALWAYS,
    }
}

fn refs_most() -> usize {
    static MOST: OnceLock<usize> = OnceLock::new();
    *MOST.get_or_init(|| refs_asked(std::env::var("COROQ_HEAP_WATCH_REFS").ok().as_deref()))
}

fn refs_asked(value: Option<&str>) -> usize {
    value.and_then(|v| v.trim().parse().ok()).filter(|&refs| refs > 0).unwrap_or(REFS_MOST)
}

pub(super) struct Index {
    by_page: FastMap<u64, FastSet<Watch>>,
    scratch: Vec<Watch>,
    ranges: usize,
    refs: usize,
    capacity: usize,
    limit: usize,
}

impl Index {
    pub(super) fn new() -> Self {
        Self {
            by_page: FastMap::default(),
            scratch: Vec::new(),
            ranges: 0,
            refs: 0,
            capacity: 0,
            limit: refs_most(),
        }
    }

    fn capacity_bytes(&self) -> usize {
        self.by_page.capacity() * size_of::<(u64, FastSet<Watch>)>()
            + (self.capacity + self.scratch.capacity()) * size_of::<Watch>()
    }

    pub(super) fn sample(&self, upkeep: &mut Upkeep) {
        upkeep.peak_refs = upkeep.peak_refs.max(self.refs);
        upkeep.peak_bytes = upkeep.peak_bytes.max(self.capacity_bytes());
    }

    fn insert(&mut self, watch: Watch) -> Option<()> {
        let range = buckets(watch);
        let count = (range.end() - range.start() + 1) as usize;
        if count > self.limit - self.refs {
            return None;
        }
        for page in range {
            self.by_page.try_reserve(1).ok()?;
            let at = self.by_page.entry(page).or_default();
            let before = at.capacity();
            at.try_reserve(1).ok()?;
            if !at.insert(watch) {
                return None;
            }
            self.refs += 1;
            self.capacity = self.capacity - before + at.capacity();
            if self.capacity_bytes() > MAX_CAPACITY_BYTES {
                return None;
            }
        }
        self.ranges += 1;
        Some(())
    }

    fn remove(&mut self, watch: Watch) -> Option<()> {
        for page in buckets(watch) {
            let at = self.by_page.get_mut(&page)?;
            let before = at.capacity();
            if !at.remove(&watch) {
                return None;
            }
            self.capacity -= before;
            if at.is_empty() {
                self.by_page.remove(&page);
            } else {
                self.capacity += at.capacity();
            }
            self.refs -= 1;
        }
        self.ranges -= 1;
        Some(())
    }

    #[inline]
    pub(super) fn maintain(index: &mut Option<Self>, upkeep: &mut Upkeep, watch: Watch, add: bool) {
        let Some(active) = index.as_mut() else { return };
        let started = Instant::now();
        let ok = if add {
            active.insert(watch)
        } else {
            active.remove(watch)
        };
        active.sample(upkeep);
        if ok.is_none() {
            tracing::warn!(
                refs = active.refs,
                bytes = active.capacity_bytes(),
                most = active.limit,
                "heap watch index: no more room; from now on each pass looks through every view (COROQ_HEAP_WATCH_REFS)"
            );
            *index = None;
            upkeep.failed = true;
        }
        upkeep.edits += 1;
        upkeep.ns += started.elapsed().as_nanos() as u64;
    }

    pub(super) fn candidates(&mut self, joined: &[Watch], distinct: usize) -> Option<&[Watch]> {
        if self.ranges != distinct {
            return None;
        }
        let budget = (distinct / 4).clamp(64, CANDIDATES_MOST);
        let table_bytes = self.capacity_bytes() - self.scratch.capacity() * size_of::<Watch>();
        self.scratch.clear();
        let mut gather = |page| {
            if let Some(at) = self.by_page.get(&page) {
                if self.scratch.len() + at.len() > budget {
                    return None;
                }
                self.scratch.try_reserve(at.len()).ok()?;
                if table_bytes + self.scratch.capacity() * size_of::<Watch>() > MAX_CAPACITY_BYTES {
                    self.scratch = Vec::new();
                    return None;
                }
                self.scratch.extend(at.iter().copied());
            }
            Some(())
        };
        gather(ALWAYS)?;
        let mut next = 0;
        let mut left = MAX_PROBES.min(budget as u64);
        for &change in joined {
            let range = pages(change)?;
            let first = next.max(*range.start());
            let last = *range.end();
            if first > last {
                continue;
            }
            left = left.checked_sub(last - first + 1)?;
            for page in first..=last {
                gather(page)?;
            }
            next = last + 1;
        }
        self.scratch.sort_unstable();
        self.scratch.dedup();
        Some(&self.scratch)
    }
}

#[cfg(test)]
mod room_tests {
    use super::*;

    fn views_until_it_is_let_go(limit: usize, views: u64) -> Option<u64> {
        let mut index = Some(Index { limit, ..Index::new() });
        let mut upkeep = Upkeep::default();
        (0..views).find(|n| {
            Index::maintain(&mut index, &mut upkeep, (n * PAGE + 16, n * PAGE + 80), true);
            index.is_none()
        })
    }

    const THE_MOST_SEEN: u64 = 157_297;

    #[test]
    fn three_times_the_views_of_the_sessions_measured_do_not_end_the_index() {
        assert_eq!(views_until_it_is_let_go(refs_asked(None), 3 * THE_MOST_SEEN), None);
        assert_eq!(views_until_it_is_let_go(refs_asked(Some("262144")), 3 * THE_MOST_SEEN), Some(262_144));
        assert_eq!([Some(""), Some("0"), Some(" 9 ")].map(refs_asked), [REFS_MOST, REFS_MOST, 9]);
    }

    #[test]
    fn a_full_index_still_finds_the_views_of_a_page() {
        let mut index = Index::new();
        let views = 3 * THE_MOST_SEEN;
        for n in 0..views {
            index.insert((n * PAGE + 16, n * PAGE + 80)).expect("room");
        }
        let found = index.candidates(&[(7 * PAGE, 9 * PAGE)], views as usize).expect("the index answers");
        assert_eq!(found, [(7 * PAGE + 16, 7 * PAGE + 80), (8 * PAGE + 16, 8 * PAGE + 80)]);
        assert!(index.capacity_bytes() <= MAX_CAPACITY_BYTES, "{}", index.capacity_bytes());
    }

    #[test]
    fn the_index_and_a_look_through_every_view_pick_the_same_slots() {
        const VIEWS: u32 = 262_145;
        let changes: Vec<Watch> = (0..40).map(|n| (n * 6007 * PAGE + 40, n * 6007 * PAGE + 3 * PAGE)).collect();
        let picked = |indexed: bool| {
            let mut picks = super::super::Picks::<()>::with(indexed, true, |_| false);
            for slot in 0..VIEWS {
                let at = u64::from(slot) * PAGE + 16;
                picks.put(slot, super::super::Picked { copy: None, watch: (at, at + 64), entry: None });
            }
            picks.passes = 1;
            let passes: Vec<_> = (0..9).map(|_| picks.select_pass(&[], Some(changes.clone()), Some(Vec::new()), Vec::new, true)).collect();
            let mut ns: Vec<u64> = passes.iter().map(|pass| pass.search.ns).collect();
            ns.sort_unstable();
            println!("index {indexed}: {VIEWS} views, a pass takes {:.3} ms (half of nine)", ns[4] as f64 / 1e6);
            let mut slots = passes[8].slots.clone();
            slots.sort_unstable();
            (slots, passes[8].search.indexed)
        };
        let (by_index, every_one) = (picked(true), picked(false));
        assert_eq!((by_index.0.len(), by_index.1, every_one.1), (120, true, false));
        assert_eq!(by_index.0, every_one.0);
    }
}
