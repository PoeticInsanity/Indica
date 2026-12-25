// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};

use smallvec::SmallVec;

use super::super::pages::{self, PAGE};
use super::super::record;
use super::steps::Seen;
use crate::submission::descriptor::recorded::alike;

const LINE: usize = 64;
const EXAMPLES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Apart {
    pub at: usize,
    pub len: usize,
    pub step: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reads {
    pub same: u64,
    pub other: u64,
    pub by_the_card: u64,
    pub not_in_the_recording: u64,
    pub never_read_again: u64,
    pub first: Vec<Apart>,
}

pub(super) struct Told {
    pub(super) window: Range<usize>,
    pub(super) readers: Vec<Option<usize>>,
    pub(super) by_the_card: BTreeSet<usize>,
    pub(super) memory: Vec<Range<usize>>,
}

struct Comparing {
    seen: Arc<Vec<Seen>>,
    first: usize,
    readers: Vec<Option<usize>>,
    lines: HashMap<usize, SmallVec<[(u32, bool); 2]>>,
    by_the_card: BTreeSet<usize>,
    memory: Vec<Range<usize>>,
    found: Reads,
}

fn lines(at: usize, len: usize) -> impl Iterator<Item = (usize, Range<usize>)> {
    let end = at + len;
    (at / LINE..end.div_ceil(LINE)).map(move |line| (line, at.max(line * LINE)..end.min((line + 1) * LINE)))
}

fn within(memory: &[Range<usize>], at: usize) -> bool {
    memory.get(memory.partition_point(|range| range.end <= at)).is_some_and(|range| range.start <= at)
}

impl Comparing {
    fn new(seen: Arc<Vec<Seen>>, Told { window, readers, by_the_card, memory }: Told) -> Comparing {
        let first = window.start;
        let mut lines_read: HashMap<usize, SmallVec<[(u32, bool); 2]>> = HashMap::new();
        for n in window.filter(|&n| within(&memory, seen[n].at)) {
            for (line, _) in lines(seen[n].at, seen[n].bytes.len()) {
                lines_read.entry(line).or_default().push((n as u32, false));
            }
        }
        Comparing { seen, first, readers, lines: lines_read, by_the_card, memory, found: Reads::default() }
    }

    fn read(&mut self, at: usize, bytes: &[u8], step: usize) {
        let Comparing { seen, first, readers, lines: known, by_the_card, found, .. } = self;
        let mut apart: Option<Range<usize>> = None;
        for (line, part) in lines(at, bytes.len()) {
            let (len, now) = (part.len() as u64, &bytes[part.start - at..part.end - at]);
            let (mut met, mut same, mut here) = (false, false, None);
            for (n, again) in known.get_mut(&line).into_iter().flatten() {
                let then = &seen[*n as usize];
                let both = part.start.max(then.at)..part.end.min(then.at + then.bytes.len());
                if both.is_empty() {
                    continue;
                }
                let reader = readers.get(*n as usize - *first).copied().flatten();
                met |= reader.is_none_or(|reader| reader <= step);
                let alike = alike(&then.bytes[both.start - then.at..both.end - then.at], &now[both.start - part.start..both.end - part.start]);
                *again |= alike;
                same |= alike;
                if reader == Some(step) {
                    here = Some(alike || here == Some(true));
                }
            }
            match (met, here.unwrap_or(same)) {
                (_, true) => found.same += len,
                (false, _) => found.not_in_the_recording += len,
                _ if by_the_card.contains(&(line * LINE / PAGE * PAGE)) => found.by_the_card += len,
                _ => {
                    found.other += len;
                    apart = Some(apart.map_or(part.start, |apart| apart.start)..part.end);
                }
            }
        }
        if let Some(apart) = apart.filter(|_| found.first.len() < EXAMPLES) {
            found.first.push(Apart { at: apart.start, len: apart.len(), step });
        }
    }

    fn found(self) -> Reads {
        let Comparing { seen, lines: known, mut found, .. } = self;
        for (line, reads) in known {
            let part = |n: u32| {
                let then = &seen[n as usize];
                let (from, to) = ((line * LINE).max(then.at), ((line + 1) * LINE).min(then.at + then.bytes.len()));
                (from, &then.bytes[from - then.at..to - then.at])
            };
            let mut left: Vec<_> = reads.iter().filter(|(_, again)| !again).map(|&(n, _)| part(n)).collect();
            left.sort_unstable();
            left.dedup();
            found.never_read_again += left.iter().map(|(_, bytes)| bytes.len() as u64).sum::<u64>();
        }
        found
    }
}

static COMPARING: Mutex<Option<Comparing>> = Mutex::new(None);
static STEP: AtomicUsize = AtomicUsize::new(0);

fn comparing() -> MutexGuard<'static, Option<Comparing>> {
    COMPARING.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn begun(seen: Arc<Vec<Seen>>, told: Told) {
    *comparing() = Some(Comparing::new(seen, told));
    record::see(true);
}

pub(super) fn at_step(step: usize) {
    STEP.store(step, Relaxed);
}

pub(super) fn ended() -> Option<Reads> {
    record::see(false);
    comparing().take().map(Comparing::found)
}

pub(in crate::tape) fn read(at: usize, len: usize) {
    let mut bytes = vec![0; len];
    if let Some(comparing) = &mut *comparing()
        && within(&comparing.memory, at)
        && pages::read(at, &mut bytes)
    {
        comparing.read(at, &bytes, STEP.load(Relaxed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: usize = 5 * PAGE;

    fn told(window: Range<usize>, readers: Vec<Option<usize>>, by_the_card: BTreeSet<usize>) -> Told {
        Told { window, readers, by_the_card, memory: vec![0..PAGE, AT..AT + 3 * PAGE] }
    }

    fn seen(order: u64, at: usize, bytes: &[u8]) -> Seen {
        Seen { order, thread: 0, at, landing: false, bytes: bytes.to_vec() }
    }

    #[test]
    fn a_read_is_looked_for_among_those_of_the_recording() {
        let all = vec![
            seen(1, AT, &[9; 64]),
            seen(2, AT, &[1; 256]),
            seen(3, AT + 64, &[2; 64]),
            seen(4, AT + 100, &[1; 4]),
            seen(5, AT + PAGE, &[7; 128]),
            seen(6, AT + 2 * PAGE, &[4; 32]),
            seen(7, AT + 3 * PAGE, &[4; 32]),
        ];
        let mut comparing = Comparing::new(Arc::new(all), told(1..7, Vec::new(), BTreeSet::from([AT + PAGE])));
        comparing.read(AT + 32, &[1; 64], 10);
        comparing.read(AT + 64, &[2; 64], 11);
        comparing.read(AT + 128, &[1; 128], 12);
        assert_eq!(comparing.found, Reads { same: 256, ..Default::default() });
        comparing.read(AT, &[9; 64], 13);
        comparing.read(AT + PAGE, &[[7; 64], [6; 64]].concat(), 14);
        comparing.read(AT + 512, &[0; 8], 15);
        let first = vec![Apart { at: AT, len: 64, step: 13 }];
        let found = Reads { same: 320, other: 64, by_the_card: 64, not_in_the_recording: 8, never_read_again: 0, first };
        assert_eq!(comparing.found, found);
        let left = 4 + 64 + 32;
        assert_eq!(comparing.found(), Reads { never_read_again: left, ..found });
    }

    #[test]
    fn a_step_reads_what_it_read_in_the_recording() {
        let all = vec![seen(1, AT, &[1; 64]), seen(2, AT, &[2; 64]), seen(3, AT, &[3; 64])];
        let mut comparing = Comparing::new(Arc::new(all), told(0..3, vec![Some(10), Some(20), None], BTreeSet::new()));
        comparing.read(AT, &[1; 64], 10);
        comparing.read(AT, &[1; 64], 15);
        comparing.read(AT, &[3; 64], 15);
        assert_eq!(comparing.found, Reads { same: 192, ..Default::default() });
        comparing.read(AT, &[1; 64], 20);
        assert_eq!(comparing.found, Reads { same: 192, other: 64, first: vec![Apart { at: AT, len: 64, step: 20 }], ..Default::default() });
    }

    #[test]
    fn what_the_game_reads_only_later_says_nothing_of_a_read() {
        let all = vec![seen(1, AT, &[1; 64]), seen(2, AT, &[2; 64])];
        let mut comparing = Comparing::new(Arc::new(all), told(0..2, vec![Some(10), Some(20)], BTreeSet::new()));
        comparing.read(AT, &[0; 64], 5);
        assert_eq!(comparing.found, Reads { not_in_the_recording: 64, ..Default::default() });
        comparing.read(AT, &[1; 64], 10);
        comparing.read(AT, &[0; 64], 15);
        let first = vec![Apart { at: AT, len: 64, step: 15 }];
        let found = Reads { same: 64, other: 64, not_in_the_recording: 64, never_read_again: 0, by_the_card: 0, first };
        assert_eq!(comparing.found, found);
        assert_eq!(comparing.found(), Reads { never_read_again: 64, ..found });
    }
}
