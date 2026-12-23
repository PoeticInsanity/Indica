// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::tally::{Late, Move, Recorded, Span, mix};

const LATE_WITHIN: Duration = Duration::from_millis(30);

pub(super) struct Watched {
    list: usize,
    address: u64,
    len: u32,
    pub(super) copy: Option<Span>,
    hash: Option<u64>,
}

fn read_words(address: u64, words: &mut [u32]) -> bool {
    let bytes = unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), size_of_val(words)) };
    crate::host::read_title(address as *const u8, bytes)
}

fn hash_of(words: &[u32]) -> u64 {
    words.iter().fold(0, |h, &w| mix(h, u64::from(w)))
}

impl Watched {
    pub(super) fn new(list: usize, address: u64, len: u32, copy: Option<Span>) -> Watched {
        Watched { list, address, len, copy, hash: None }
    }

    fn kept<'w>(&self, words: &'w mut [u32]) -> Option<&'w mut [u32]> {
        self.copy.and_then(|c| words.get_mut(c.at as usize..(c.at + c.len) as usize))
    }

    fn read(&mut self, words: &mut [u32], scratch: &mut Vec<u32>) {
        let into = match self.kept(words) {
            Some(kept) => kept,
            None => {
                scratch.resize((self.len / 4) as usize, 0);
                &mut scratch[..]
            }
        };
        self.hash = read_words(self.address, into).then(|| hash_of(into));
    }

    fn late(&self, words: &mut [u32], scratch: &mut Vec<u32>) -> Late {
        scratch.resize((self.len / 4) as usize, 0);
        if self.hash.is_none() || !read_words(self.address, scratch) || Some(hash_of(scratch)) == self.hash {
            return Late::No;
        }
        let Some(kept) = self.kept(words) else { return Late::Somewhere };
        let mut bits = vec![0u64; kept.len().div_ceil(64)];
        for (k, _) in kept.iter().zip(&*scratch).enumerate().filter(|(_, (a, b))| a != b) {
            bits[k / 64] |= 1 << (k % 64);
        }
        Late::Words(bits.into())
    }
}

#[derive(Default)]
struct Watching {
    filled: bool,
    handed: Option<Instant>,
    lists: usize,
    before: Vec<(usize, Vec<Move>)>,
    ranges: Vec<Watched>,
    words: Vec<u32>,
    scratch: Vec<u32>,
}

impl Watching {
    fn read(&mut self, from_list: usize) {
        let Watching { ranges, words, scratch, .. } = self;
        ranges.iter_mut().filter(|w| w.list >= from_list).for_each(|w| w.read(words, scratch));
    }
}

#[derive(Default)]
pub(super) struct Watch {
    state: Mutex<Watching>,
    moved: Condvar,
}

impl Watch {
    fn lock(&self) -> MutexGuard<'_, Watching> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn fill(&self, ranges: Vec<Watched>, words: Vec<u32>, lists: usize) {
        let mut g = self.lock();
        (g.ranges, g.words, g.lists, g.filled) = (ranges, words, lists, true);
        g.read(0);
    }

    pub(super) fn handed(&self, list: usize, before: Vec<Move>) {
        let mut g = self.lock();
        g.before.push((list, before));
        if g.filled {
            g.read(list);
            g.handed.get_or_insert_with(Instant::now);
            drop(g);
            self.moved.notify_all();
        }
    }

    pub(super) fn handed_within(&self, most: Duration) -> Option<Instant> {
        let g = self.lock();
        let (g, limit) = self
            .moved
            .wait_timeout_while(g, most, |g| g.handed.is_none() || g.before.len() < g.lists)
            .unwrap_or_else(PoisonError::into_inner);
        g.handed.filter(|_| !limit.timed_out())
    }

    pub(super) fn settle(&self, recorded: &mut Recorded) {
        self.settle_within(recorded, LATE_WITHIN);
    }

    pub(super) fn settle_within(&self, recorded: &mut Recorded, most: Duration) {
        let mut g = self.lock();
        let Watching { filled, handed, before, ranges, words, scratch, .. } = &mut *g;
        recorded.before = std::mem::take(before);
        recorded.late.clear();
        if handed.is_some_and(|at| at.elapsed() < most) {
            recorded.late.extend(ranges.iter().map(|w| w.late(words, scratch)));
        }
        recorded.words = std::mem::take(words);
        ranges.clear();
        *filled = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buffer_written_after_it_was_handed_over_is_late() {
        let mut memory = vec![0u32; 64];
        let address = memory.as_mut_ptr() as u64;
        let write = |at: usize, value: u32| unsafe { (address as *mut u32).add(at).write_volatile(value) };
        let watching = || {
            let watch = Watch::default();
            watch.handed(0, Vec::new());
            assert_eq!(watch.handed_within(Duration::ZERO), None, "handed over before the part ended: nothing to compare");
            let copy = Some(Span { at: 0, len: 32 });
            watch.fill(vec![Watched::new(1, address, 128, copy), Watched::new(2, address + 128, 128, None)], vec![0; 32], 3);
            watch
        };
        let late_within = |watch: &Watch, most: Duration| {
            let mut made = Recorded::default();
            watch.settle_within(&mut made, most);
            made.late
        };
        let late = |watch: &Watch| late_within(watch, Duration::MAX);
        let watch = watching();
        write(40, 1);
        assert_eq!(late(&watch), [], "never handed over: nothing to say");
        let watch = watching();
        write(8, 1);
        watch.handed(1, Vec::new());
        assert_eq!(watch.handed_within(Duration::ZERO), None, "one of its lists is still to come");
        write(41, 2);
        watch.handed(2, Vec::new());
        assert!(watch.handed_within(Duration::ZERO).is_some());
        assert_eq!(late(&watch), [Late::No, Late::No], "a write before the list that reads it is in time");
        let watch = watching();
        watch.handed(1, Vec::new());
        write(9, 1);
        watch.handed(2, Vec::new());
        write(42, 2);
        assert_eq!(late(&watch), [Late::Words([1 << 9].into()), Late::Somewhere]);
        let watch = watching();
        watch.handed(1, Vec::new());
        watch.handed(2, Vec::new());
        write(9, 3);
        assert_eq!(late_within(&watch, Duration::ZERO), [], "looked at so long after it, the memory may serve another frame");
    }

    #[test]
    fn a_list_handed_over_after_its_part_was_judged_is_left_alone() {
        let memory = [5u32; 32];
        let watch = Watch::default();
        watch.fill(vec![Watched::new(0, memory.as_ptr() as u64, 128, Some(Span { at: 156, len: 32 }))], vec![0; 188], 1);
        assert_eq!(watch.handed_within(Duration::ZERO), None);
        let mut made = Recorded::default();
        watch.settle(&mut made);
        assert_eq!((made.words.len(), &made.words[156..], made.late.len()), (188, &memory[..], 0));
        watch.handed(0, Vec::new());
        assert_eq!(watch.handed_within(Duration::ZERO), None);
    }

    #[test]
    fn no_order_of_its_calls_stops_it() {
        let memory = [7u32; 64];
        let address = memory.as_ptr() as u64;
        let copy = Some(Span { at: 0, len: 32 });
        let ranges = || vec![Watched::new(0, address, 128, copy), Watched::new(1, address + 128, 128, None)];
        let mut seed = 1u32;
        let (mut judged, mut late) = (0, 0);
        for _ in 0..2000 {
            let watch = Watch::default();
            for _ in 0..8 {
                seed = seed.wrapping_mul(0x343FD).wrapping_add(0x26_9EC3);
                match seed >> 16 & 3 {
                    0 => watch.fill(ranges(), vec![0; 32], 2),
                    k @ (1 | 2) => watch.handed(k as usize - 1, Vec::new()),
                    _ => {
                        let mut made = Recorded::default();
                        watch.settle_within(&mut made, Duration::MAX);
                        judged += usize::from(!made.late.is_empty());
                        late += made.late.iter().filter(|&l| *l != Late::No).count();
                    }
                }
            }
        }
        assert!(judged > 500);
        assert_eq!(late, 0, "nothing wrote to the memory");
    }
}
