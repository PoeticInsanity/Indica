// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::hint::black_box;
use std::time::{Duration, Instant};

use super::*;

const CHUNKS: [u64; 3] = [1 << 20, CHUNK_TIGHT, CHUNK_NORMAL];

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 32) as u32 % n
    }

    fn piece(&mut self) -> u32 {
        1 + match self.below(100) {
            0..60 => self.below(64),
            60..88 => self.below(1024),
            _ => self.below(8192),
        }
    }

    fn piece_of_any_size(&mut self) -> u32 {
        match self.below(400) {
            0 => 1 + self.below((OWN / UNIT) as u32),
            1..8 => 1 + self.below(40_000),
            _ => self.piece(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Placed {
    slot: u32,
    first: u32,
    n: u32,
}

trait Places {
    fn buffers(&self) -> u32;
    fn place(&self, n: u32) -> Option<(u32, u32)>;
    fn take(&mut self, piece: Placed);
    fn release(&mut self, piece: Placed);

    fn put(&mut self, n: u32) -> Placed {
        let (slot, first) = self.place(n).unwrap_or((self.buffers(), 0));
        let piece = Placed { slot, first, n };
        self.take(piece);
        piece
    }
}

#[derive(Default)]
struct Walked(BTreeMap<u32, BTreeMap<u32, u32>>);

impl Walked {
    fn passed(&self, n: u32) -> usize {
        self.0.values().flat_map(BTreeMap::values).take_while(|&&len| len < n).count()
    }
}

impl Places for Walked {
    fn buffers(&self) -> u32 {
        self.0.len() as u32
    }

    fn place(&self, n: u32) -> Option<(u32, u32)> {
        self.0.iter().find_map(|(&slot, free)| {
            let (&first, _) = free.iter().find(|&(_, &len)| len >= n)?;
            Some((slot, first))
        })
    }

    fn take(&mut self, Placed { slot, first, n }: Placed) {
        take_range(self.0.entry(slot).or_insert_with(|| BTreeMap::from([(0, UNITS)])), first, n);
    }

    fn release(&mut self, Placed { slot, first, n }: Placed) {
        give(self.0.get_mut(&slot).expect("a buffer"), first, n);
    }
}

struct Indexed(u64, BTreeMap<u32, Space>);

impl Indexed {
    fn spaces(&self) -> impl Iterator<Item = (u32, &Space)> + Clone {
        self.1.iter().map(|(&slot, space)| (slot, space))
    }
}

impl Places for Indexed {
    fn buffers(&self) -> u32 {
        self.1.len() as u32
    }

    fn place(&self, n: u32) -> Option<(u32, u32)> {
        first_place(self.spaces(), n)
    }

    fn take(&mut self, Placed { slot, first, n }: Placed) {
        self.1.entry(slot).or_insert_with(|| Space::new(self.0)).take(first, n);
    }

    fn release(&mut self, Placed { slot, first, n }: Placed) {
        self.1.get_mut(&slot).expect("a buffer").release(first, n, 1);
    }
}

fn alike(walked: &Walked, indexed: &Indexed) {
    assert_eq!(walked.buffers(), indexed.buffers());
    for (free, space) in walked.0.values().zip(indexed.1.values()) {
        assert!(*free == space.free, "the free runs");
        assert!((0..space.longest.len()).all(|c| space.longest[c] == space.longest_in(c)), "the longest run of each chunk");
        for n in space.longest.iter().flat_map(|&longest| [longest, longest + 1]).filter(|&n| n > 0) {
            assert_eq!(indexed.place(n), walked.place(n), "{n} units");
        }
    }
}

#[test]
fn a_piece_goes_where_a_walk_of_every_free_run_puts_it() {
    const STEPS: u32 = 150_000;
    const WAVE: u32 = 12_000;
    for (seed, chunk) in (1..).zip(CHUNKS) {
        let (mut walked, mut indexed) = (Walked::default(), Indexed(chunk, BTreeMap::new()));
        let (mut dice, mut pieces) = (Dice(0x9E37_79B9_7F4A_7C15 ^ seed), Vec::new());
        let (mut told, mut passed, mut elsewhere) = (0, 0, 0);
        for step in 0..STEPS {
            let grows = step % WAVE < WAVE * 2 / 3;
            if !pieces.is_empty() && dice.below(100) < if grows { 30 } else { 85 } {
                let piece = pieces.swap_remove(dice.below(pieces.len() as u32) as usize);
                walked.release(piece);
                indexed.release(piece);
                continue;
            }
            let n = dice.piece_of_any_size();
            let place = indexed.place(n);
            assert_eq!(place, walked.place(n), "step {step}, {n} units, chunks of {} MB", chunk >> 20);
            told += 1;
            passed += walked.passed(n);
            let fullest = if dice.below(16) == 0 { pick_place(indexed.spaces(), n, 1) } else { None };
            let piece = if let Some((slot, first)) = fullest.filter(|_| fullest != place) {
                elsewhere += 1;
                let piece = Placed { slot, first, n };
                walked.take(piece);
                indexed.take(piece);
                piece
            } else {
                let piece = indexed.put(n);
                assert_eq!(piece, walked.put(n));
                piece
            };
            pieces.push(piece);
            if step % 500 == 0 {
                alike(&walked, &indexed);
            }
        }
        alike(&walked, &indexed);
        println!(
            "chunks of {} MB: {told} places the same, {} runs too short walked before each, {} buffers; {elsewhere} pieces put \
             where the fullest chunk had room",
            chunk >> 20,
            passed / told,
            indexed.buffers()
        );
        assert!(told > 70_000 && passed > 100 * told && elsewhere > 1000 && indexed.buffers() > 2);
        pieces.drain(..).for_each(|piece| {
            walked.release(piece);
            indexed.release(piece);
        });
        alike(&walked, &indexed);
        assert!(indexed.1.values().all(|space| space.free == BTreeMap::from([(0, UNITS)])));
    }
}

#[test]
fn a_run_longer_than_a_chunk_is_found_from_the_chunk_it_starts_in() {
    for chunk in CHUNKS {
        let mut space = Space::new(chunk);
        let units = space.chunk_units;
        assert_eq!([1, units + 1, UNITS, UNITS + 1].map(|n| space.first_fit(n)), [Some(0), Some(0), Some(0), None]);
        space.take(0, units / 2);
        assert_eq!([1, 3 * units].map(|n| space.first_fit(n)), [Some(units / 2); 2]);
        space.take(2 * units, 1);
        let most = 3 * units / 2;
        assert_eq!([1, most, most + 1].map(|n| space.first_fit(n)), [units / 2, units / 2, 2 * units + 1].map(Some));
        space.release(2 * units, 1, 1);
        assert_eq!(space.first_fit(3 * units), Some(units / 2));
        space.release(0, units / 2, 1);
        assert_eq!((space.first_fit(UNITS), &space.free), (Some(0), &BTreeMap::from([(0, UNITS)])));
        space.take(0, UNITS);
        assert_eq!(space.first_fit(1), None);
        space.release(UNITS - 1, 1, 1);
        assert_eq!([1, 2].map(|n| space.first_fit(n)), [Some(UNITS - 1), None]);
    }
}

fn searched(places: &impl Places, sizes: &[u32]) -> Duration {
    let began = Instant::now();
    for &n in sizes {
        black_box(places.place(black_box(n)));
    }
    began.elapsed()
}

fn churned(places: &mut impl Places, pieces: &mut [Placed], sizes: &[u32], between: &[u64]) -> Duration {
    let (mut dice, mut took) = (Dice(0xD1B5_4A32_D192_ED03), Duration::ZERO);
    for &n in sizes {
        let piece = &mut pieces[dice.below(pieces.len() as u32) as usize];
        black_box(between.iter().sum::<u64>());
        let began = Instant::now();
        places.release(*piece);
        *piece = places.put(n);
        took += began.elapsed();
    }
    took
}

#[test]
#[ignore = "a measure: what placing a piece and letting one go cost, by a walk of the free runs and by the longest of each chunk"]
fn what_placing_a_piece_costs() {
    const TURNS: usize = 20_000;
    let other_work = vec![1u64; 2 << 17];
    println!("ns a piece, walked and by chunk; caches cold: 2 MB read in between");
    println!("pieces buffers  runs passed {:>20} {:>24} {:>24}", "the search", "placed and let go", "the same, caches cold");
    for live in [500, 2_000, 5_000, 7_000, 10_000, 20_000, 40_000] {
        let (mut walked, mut indexed) = (Walked::default(), Indexed(CHUNK_NORMAL, BTreeMap::new()));
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
        let mut pieces: Vec<Placed> = (0..live).map(|_| dice.piece()).map(|n| (walked.put(n), indexed.put(n)).1).collect();
        let mut the_same = pieces.clone();
        let mut sizes = |count: usize| (0..count).map(|_| dice.piece()).collect::<Vec<u32>>();
        let settle = sizes(5 * live);
        churned(&mut walked, &mut pieces, &settle, &[]);
        churned(&mut indexed, &mut the_same, &settle, &[]);
        let (sizes, fewer) = (sizes(TURNS), sizes(TURNS / 10));
        let passed = sizes.iter().map(|&n| walked.passed(n)).sum::<usize>() / TURNS;
        let runs = walked.0.values().map(BTreeMap::len).sum::<usize>();
        let took = [
            [searched(&walked, &sizes), searched(&indexed, &sizes)],
            [churned(&mut walked, &mut pieces, &sizes, &[]), churned(&mut indexed, &mut the_same, &sizes, &[])],
            [
                churned(&mut walked, &mut pieces, &fewer, &other_work) * 10,
                churned(&mut indexed, &mut the_same, &fewer, &other_work) * 10,
            ],
        ];
        assert!(pieces == the_same, "the same places");
        let [search, whole, cold] = took.map(|took| {
            let [old, new] = took.map(|took| took.as_nanos() as f64 / TURNS as f64);
            format!("{old:.0} to {new:.0} ({:.1}x)", old / new)
        });
        println!("{live:>6} {:>7} {runs:>5} {passed:>6} {search:>20} {whole:>24} {cold:>24}", walked.buffers());
    }
}
