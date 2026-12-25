// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed, Ordering::SeqCst, fence};

pub(super) const LINE: usize = 64;
const BITS: usize = u64::BITS as usize;
const PAGE: usize = BITS * LINE;

pub(super) struct Marks {
    lines: Box<[AtomicU64]>,
    pages: Box<[AtomicU64]>,
}

pub(super) fn cleared(words: usize) -> Box<[AtomicU64]> {
    (0..words).map(|_| AtomicU64::new(0)).collect()
}

fn by_word(from: usize, to: usize, mut each: impl FnMut(usize, u64)) {
    let mut at = from;
    while at < to {
        let (word, bit) = (at / BITS, at % BITS);
        let n = (BITS - bit).min(to - at);
        each(word, (u64::MAX >> (BITS - n)) << bit);
        at += n;
    }
}

fn in_runs(mut bits: u64, mut each: impl FnMut(usize, usize)) {
    while bits != 0 {
        let from = bits.trailing_zeros();
        let to = from + (bits >> from).trailing_ones();
        each(from as usize, to as usize);
        bits &= u64::MAX.checked_shl(to).unwrap_or(0);
    }
}

impl Marks {
    pub(super) fn new(len: usize) -> Marks {
        let pages = len.div_ceil(PAGE);
        Marks { lines: cleared(pages), pages: cleared(pages.div_ceil(BITS)) }
    }

    pub(super) fn mark(&self, from: usize, to: usize) {
        let (first, last) = (from / LINE, (to - 1) / LINE);
        let whole_words = last - first >= BITS - 1;
        if whole_words {
            fence(SeqCst);
        }
        by_word(first, last + 1, |word, bits| {
            if bits == u64::MAX {
                self.lines[word].store(bits, Relaxed);
            } else {
                self.lines[word].fetch_or(bits, SeqCst);
            }
        });
        if whole_words {
            fence(SeqCst);
        }
        by_word(first / BITS, last / BITS + 1, |word, bits| {
            if self.pages[word].load(SeqCst) & bits != bits {
                self.pages[word].fetch_or(bits, SeqCst);
            }
        });
    }

    pub(super) fn any(&self, from: usize, to: usize) -> bool {
        let mut any = false;
        by_word(from / LINE, to.div_ceil(LINE), |word, bits| any |= self.lines[word].load(SeqCst) & bits != 0);
        any
    }

    pub(super) fn take(&self, mut run: impl FnMut(usize, usize)) {
        let mut open: Option<(usize, usize)> = None;
        for (at, pages) in self.pages.iter().enumerate() {
            if pages.load(SeqCst) == 0 {
                continue;
            }
            in_runs(pages.swap(0, SeqCst), |first, end| {
                for page in at * BITS + first..at * BITS + end {
                    in_runs(self.lines[page].swap(0, SeqCst), |first, end| {
                        let (from, to) = (page * PAGE + first * LINE, page * PAGE + end * LINE);
                        match &mut open {
                            Some(last) if last.1 == from => last.1 = to,
                            _ => {
                                if let Some((from, to)) = open.replace((from, to)) {
                                    run(from, to);
                                }
                            }
                        }
                    });
                }
            });
        }
        if let Some((from, to)) = open {
            run(from, to);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    fn taken(marks: &Marks) -> Vec<(usize, usize)> {
        let mut runs = Vec::new();
        marks.take(|from, to| runs.push((from, to)));
        runs
    }

    #[test]
    fn what_was_marked_comes_out_once_in_whole_lines_and_joined() {
        let marks = Marks::new(1 << 20);
        assert!(taken(&marks).is_empty());
        let ranges =
            [(0, 1), (64, 128), (4000, 4200), (200, 256), (8192, 8192 + (300 << 10)), ((1 << 20) - 1, 1 << 20)];
        for (from, to) in ranges {
            marks.mark(from, to);
        }
        assert_eq!(
            taken(&marks),
            [(0, 128), (192, 256), (3968, 4224), (8192, 8192 + (300 << 10)), ((1 << 20) - 64, 1 << 20)]
        );
        assert!(taken(&marks).is_empty());
        marks.mark(0, 1 << 20);
        assert_eq!(taken(&marks), [(0, 1 << 20)]);
    }

    #[test]
    fn a_range_that_meets_a_marked_line_has_a_mark() {
        let marks = Marks::new(1 << 20);
        marks.mark(8_300, 8_301);
        marks.mark(300_000, 700_000);
        let met = [(0, 8_256), (8_255, 8_257), (8_319, 8_320), (8_320, 299_968), (100, 1 << 20), (500_000, 500_001)];
        assert_eq!(met.map(|(from, to)| marks.any(from, to)), [false, true, true, false, true, true]);
        taken(&marks);
        assert!(!marks.any(0, 1 << 20));
    }

    #[test]
    fn runs_are_those_of_a_plain_list_of_lines() {
        const LEN: usize = 3 << 20;
        let marks = Marks::new(LEN);
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut roll = |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below as u64) as usize
        };
        for _ in 0..200 {
            let mut lines = vec![false; LEN / LINE + 1];
            for _ in 0..roll(60) {
                let (from, most) = (roll(LEN), [1, 80, 5_000, 400_000][roll(4)]);
                let to = (from + 1 + roll(most)).min(LEN);
                marks.mark(from, to);
                lines[from / LINE..to.div_ceil(LINE)].fill(true);
            }
            let mut runs = Vec::new();
            let mut open = None;
            for (at, &marked) in lines.iter().enumerate() {
                match (marked, open) {
                    (true, None) => open = Some(at),
                    (false, Some(from)) => {
                        runs.push((from * LINE, at * LINE));
                        open = None;
                    }
                    _ => {}
                }
            }
            assert_eq!(taken(&marks), runs);
        }
    }

    #[test]
    fn a_mark_made_while_another_thread_takes_them_is_never_lost() {
        const LINES: usize = 1 << 11;
        const THREADS: usize = 4;
        const ROUNDS: usize = 60_000;
        let marks = Marks::new(LINES * LINE);
        let written: Vec<AtomicU64> = (0..LINES).map(|_| AtomicU64::new(0)).collect();
        let left = AtomicUsize::new(THREADS);
        let mut seen = vec![0; LINES];
        std::thread::scope(|scope| {
            for thread in 0..THREADS as u64 {
                let (marks, written, left) = (&marks, &written, &left);
                scope.spawn(move || {
                    let mut state = 0xD1B5_4A32_D192_ED03 ^ (thread + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                    for _ in 0..ROUNDS {
                        state ^= state << 13;
                        state ^= state >> 7;
                        state ^= state << 17;
                        let from = (state >> 8) as usize % LINES;
                        let to = (from + 1 + (state as usize & 0xff) * usize::from(state >> 60 == 0)).min(LINES);
                        written[from..to].iter().for_each(|line| _ = line.fetch_add(1, Relaxed));
                        marks.mark(from * LINE, to * LINE);
                    }
                    left.fetch_sub(1, SeqCst);
                });
            }
            loop {
                let last = left.load(SeqCst) == 0;
                marks.take(|from, to| {
                    for line in from / LINE..to / LINE {
                        seen[line] = written[line].load(Relaxed);
                    }
                });
                if last {
                    break;
                }
            }
        });
        let written: Vec<u64> = written.iter().map(|line| line.load(Relaxed)).collect();
        assert_eq!(seen, written);
    }
}
