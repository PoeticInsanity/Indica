// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::host::FastMap;
use crate::pipeline::host::BundlePlan;
use crate::submission::descriptor::{Record, constants_in, is_view, stage, words_of};

use super::Mix;

#[derive(Clone, Copy)]
#[repr(usize)]
pub(in crate::submission::draw) enum Of {
    Bundles,
    StillBundles,
    BundlesOfAny,
    Lists,
    FixedLists,
    FixedParts,
}

const NAMES: [&str; 6] = [
    "bundles of promoted views",
    "those with neither constants nor bytes of the fed heap",
    "the same whatever their program",
    "lists",
    "those with neither constants nor bytes of the fed heap",
    "the rest of the entries of all",
];

const COLUMNS: usize = 6;
const MADE: usize = 0;
const ENTRIES: usize = 1;
const BY_THE_LIST: usize = 2;
const IN_THE_FRAME: usize = 3;
const LATELY: usize = 4;
const LONG_AGO: usize = 5;
const FRAMES_LATELY: u64 = 2;

static COUNTS: [[AtomicU64; COLUMNS]; NAMES.len()] = [const { [const { AtomicU64::new(0) }; COLUMNS] }; NAMES.len()];

const SHARDS: usize = 64;
const KEYS_MOST: usize = 1 << 13;
const FRAMES_KEPT: u64 = 60;

#[derive(Default)]
struct Seen(FastMap<u64, (u64, u64)>);

static SEEN: [Mutex<Option<Seen>>; SHARDS] = [const { Mutex::new(None) }; SHARDS];

impl Seen {
    fn add(&mut self, key: u64, now: (u64, u64)) -> Option<(u64, u64)> {
        if self.0.len() >= KEYS_MOST {
            self.make_room(now.0);
        }
        self.0.insert(key, now)
    }

    fn make_room(&mut self, frame: u64) {
        for frames in [FRAMES_KEPT, FRAMES_LATELY] {
            self.0.retain(|_, was| was.0 + frames >= frame);
            if self.0.len() <= KEYS_MOST / 4 * 3 {
                return;
            }
        }
        self.0.clear();
    }
}

fn column(was: Option<(u64, u64)>, (frame, list): (u64, u64)) -> Option<usize> {
    let (when, by) = was?;
    Some(match frame.saturating_sub(when) {
        0 if by == list => BY_THE_LIST,
        0 => IN_THE_FRAME,
        1..=FRAMES_LATELY => LATELY,
        _ => LONG_AGO,
    })
}

pub(in crate::submission::draw) fn made(of: Of, key: u64, list: u64, entries: u64) {
    if !super::on() {
        return;
    }
    let mut mixed = Mix(key);
    mixed.word(of as u64);
    let key = mixed.end();
    let now = (crate::submission::frame::current(), list);
    let was = {
        let mut seen = SEEN[(key >> 40) as usize % SHARDS].lock().unwrap_or_else(|e| e.into_inner());
        seen.get_or_insert_default().add(key, now)
    };
    let counts = &COUNTS[of as usize];
    counts[MADE].fetch_add(1, Relaxed);
    counts[ENTRIES].fetch_add(entries, Relaxed);
    if let Some(column) = column(was, now) {
        counts[column].fetch_add(1, Relaxed);
    }
}

fn moves(words: &[u32; 8]) -> bool {
    is_view(words) && (constants_in(words).is_some() || stage::carried_bytes(&Record::of(words)).is_some())
}

pub(super) struct Fixed {
    content: u64,
    entries: u64,
    left: u64,
}

impl Fixed {
    pub(super) fn start(content: u64) -> Self {
        Fixed { content, entries: 0, left: 0 }
    }

    pub(super) fn entry(&mut self, shape: u32, record: Option<&[u64; 4]>) {
        if record.is_some_and(|r| moves(&words_of(r))) {
            self.left += 1;
        } else {
            self.entries += 1;
            self.content = super::content_word(self.content, shape, record);
        }
    }

    pub(super) fn built(self, list: u64, whole: u64) {
        let all = self.entries + self.left;
        made(Of::Lists, whole, list, all);
        if self.left == 0 {
            made(Of::FixedLists, whole, list, all);
        }
        made(Of::FixedParts, super::content_key(self.content), list, self.entries);
    }
}

pub(in crate::submission::draw) const PROOFS: usize = 5;

const PROOFS_OF: [&str; PROOFS] = [
    "a view made or moved",
    "a texture published",
    "the copies refreshed",
    "a texture written",
    "an object opened",
];

#[derive(Default)]
struct Last {
    list: u64,
    proofs: [u64; PROOFS],
    records: Vec<[u32; 8]>,
}

thread_local! {
    static LAST: RefCell<FastMap<u64, Last>> = RefCell::new(FastMap::default());
}

const PLANS_MOST: usize = 1 << 12;
const FOLLOWS: usize = 0;
const CHANGED: usize = 1;
const CHANGED_MOVING: usize = 2;
const STILL_PROVEN: usize = 3;
const BY_PROOF: usize = 4;
const BY_CHANGES: usize = BY_PROOF + PROOFS;
const CHANGES: [usize; 5] = [0, 2, 4, 8, usize::MAX];

static AFTER_ANOTHER: [AtomicU64; BY_CHANGES + CHANGES.len()] = [const { AtomicU64::new(0) }; BY_CHANGES + CHANGES.len()];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Changed {
    entries: usize,
    moving: usize,
    proofs: [bool; PROOFS],
}

impl Last {
    fn follow(&mut self, records: &[[u32; 8]], list: u64, proofs: [u64; PROOFS]) -> Option<Changed> {
        let changed = (self.list == list && self.records.len() == records.len()).then(|| {
            let changed = || self.records.iter().zip(records).filter(|(old, new)| old != new);
            Changed {
                entries: changed().count(),
                moving: changed().filter(|(_, new)| moves(new)).count(),
                proofs: std::array::from_fn(|k| self.proofs[k] != proofs[k]),
            }
        });
        (self.list, self.proofs) = (list, proofs);
        self.records.clear();
        self.records.extend_from_slice(records);
        changed
    }
}

fn after_another(plan: u64, records: &[[u32; 8]], list: u64, proofs: [u64; PROOFS]) {
    let changed = LAST.with_borrow_mut(|last| {
        if last.len() >= PLANS_MOST {
            last.clear();
        }
        last.entry(plan).or_default().follow(records, list, proofs)
    });
    let Some(Changed { entries: changed, moving, proofs }) = changed else { return };
    AFTER_ANOTHER[FOLLOWS].fetch_add(1, Relaxed);
    AFTER_ANOTHER[CHANGED].fetch_add(changed as u64, Relaxed);
    AFTER_ANOTHER[CHANGED_MOVING].fetch_add(moving as u64, Relaxed);
    AFTER_ANOTHER[STILL_PROVEN].fetch_add(u64::from(proofs == [false; PROOFS]), Relaxed);
    AFTER_ANOTHER[BY_PROOF..].iter().zip(proofs).filter(|(_, lapsed)| *lapsed).for_each(|(count, _)| {
        count.fetch_add(1, Relaxed);
    });
    let class = CHANGES.iter().position(|&most| changed <= most).unwrap_or(CHANGES.len() - 1);
    AFTER_ANOTHER[BY_CHANGES + class].fetch_add(1, Relaxed);
}

fn after_another_line(frames: u64) -> Option<String> {
    let counts = AFTER_ANOTHER.each_ref().map(|count| count.swap(0, Relaxed) as f64);
    if counts[FOLLOWS] == 0.0 {
        return None;
    }
    let share = |n: f64| 100.0 * n / counts[FOLLOWS];
    let by = &counts[BY_CHANGES..];
    let lapsed = PROOFS_OF.iter().zip(&counts[BY_PROOF..]).map(|(what, &n)| format!("{:.1}% {what}", share(n)));
    Some(format!(
        "{:.0} bundles follow one of the same program in their list, {:.1} of their entries changed ({:.1} constants or \
         bytes of the fed heap): none {:.1}%, up to 2 {:.1}%, up to 4 {:.1}%, up to 8 {:.1}%, more {:.1}%; with nothing \
         else changed since the last {:.1}%, with {}",
        counts[FOLLOWS] / frames as f64,
        counts[CHANGED] / counts[FOLLOWS],
        counts[CHANGED_MOVING] / counts[FOLLOWS],
        share(by[0]),
        share(by[1]),
        share(by[2]),
        share(by[3]),
        share(by[4]),
        share(counts[STILL_PROVEN]),
        lapsed.collect::<Vec<_>>().join(", "),
    ))
}

pub(in crate::submission::draw) fn bundle(
    bundle: &BundlePlan,
    records: &[[u32; 8]],
    list: u64,
    proofs: [u64; PROOFS],
) {
    if !super::on() {
        return;
    }
    after_another(bundle.id, records, list, proofs);
    let mut content = Mix(0xB0_4D1E);
    for &(at, shift, _, _, shape) in &bundle.entries {
        content.word(u64::from(at) | u64::from(shift) << 8 | u64::from(shape) << 16);
    }
    for record in records {
        record.as_chunks::<2>().0.iter().for_each(|&[low, high]| content.word(u64::from(low) | u64::from(high) << 32));
    }
    let any = content.0;
    content.word(bundle.id);
    let (key, entries) = (content.end(), records.len() as u64);
    made(Of::Bundles, key, list, entries);
    if !records.iter().any(moves) {
        made(Of::StillBundles, key, list, entries);
        made(Of::BundlesOfAny, any, list, entries);
    }
}

pub(super) fn line(frames: u64) -> Option<String> {
    let mut text = String::new();
    for (name, counts) in NAMES.iter().zip(&COUNTS) {
        let counts = counts.each_ref().map(|c| c.swap(0, Relaxed) as f64);
        if counts[MADE] == 0.0 {
            continue;
        }
        let share = |column: usize| 100.0 * counts[column] / counts[MADE];
        text += &format!(
            "{}{name}: {:.0} of {:.1} entries, made before by the list {:.1}%, by another list of the frame {:.1}%, in the \
             {FRAMES_LATELY} frames before {:.1}%, earlier {:.1}%",
            if text.is_empty() { "" } else { "; " },
            counts[MADE] / frames as f64,
            counts[ENTRIES] / counts[MADE],
            share(BY_THE_LIST),
            share(IN_THE_FRAME),
            share(LATELY),
            share(LONG_AGO),
        );
    }
    if let Some(after) = after_another_line(frames) {
        text += &format!("; {after}");
    }
    (!text.is_empty()).then(|| format!("contents made again, per frame over {frames} frames: {text}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bundle_is_told_by_what_changed_since_the_last_of_its_list() {
        let constant = [u32::from_le_bytes(*b"vVIE"), 0x1000, 1 << 30, 0, 0, 0, 0, 0];
        let (mut last, still, now) = (Last::default(), [1u32; 8], [3; PROOFS]);
        let told = |entries, moving| Some(Changed { entries, moving, proofs: [false; PROOFS] });
        assert_eq!(last.follow(&[still; 3], 5, now), None);
        assert_eq!(last.follow(&[still; 3], 5, now), told(0, 0));
        assert_eq!(last.follow(&[still, constant, [2; 8]], 5, now), told(2, 1));
        assert_eq!(last.follow(&[still, constant, [2; 8]], 6, now), None);
        assert_eq!(last.follow(&[still; 2], 6, now), None);
        let proofs = [false, true, false, false, false];
        assert_eq!(last.follow(&[still; 2], 6, [3, 4, 3, 3, 3]), Some(Changed { entries: 0, moving: 0, proofs }));
    }

    #[test]
    fn a_content_is_told_by_when_and_by_whom_it_was_made() {
        let at = |when, by| column(Some((when, by)), (10, 7));
        assert_eq!(column(None, (10, 7)), None);
        assert_eq!([at(10, 7), at(10, 8), at(9, 7), at(8, 8), at(7, 7)].map(Option::unwrap), [
            BY_THE_LIST, IN_THE_FRAME, LATELY, LATELY, LONG_AGO,
        ]);
    }

    #[test]
    fn a_crowd_of_new_contents_is_gone_through_once_every_few_thousand() {
        for each_frame in [100, 1_500, 20_000u64] {
            let (mut seen, mut before, mut emptied, mut known) = (Seen::default(), 0, 0u64, [0u64; 2]);
            for n in 0..200_000u64 {
                let frame = 100 + n / each_frame;
                let again = n % 10 == 9 && n > each_frame;
                let key = if again { n - each_frame - 1 } else { n };
                let was = seen.add(key, (frame, 0));
                known[0] += u64::from(again);
                known[1] += u64::from(again && was.is_some_and(|was| was.0 + 1 == frame));
                emptied += u64::from(seen.0.len() < before);
                before = seen.0.len();
                assert!(before <= KEYS_MOST);
            }
            assert!(emptied <= 200_000 / (KEYS_MOST as u64 / 4), "{emptied} times for {each_frame} a frame");
            let told = known[1] as f64 / known[0] as f64;
            println!("{each_frame} new contents a frame: gone through {emptied} times, {:.0}% of those made again told", told * 100.0);
            assert!(each_frame > KEYS_MOST as u64 / 4 || known[0] == known[1], "{known:?} for {each_frame} a frame");
        }
    }
}
