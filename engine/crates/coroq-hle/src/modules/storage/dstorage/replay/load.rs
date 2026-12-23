// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;

use super::super::{OPT_BCPACK, OPT_ZLIB};

#[derive(Clone, Copy, Debug)]
pub(super) struct Wanted {
    pub(super) options: u64,
    pub(super) source: u32,
    pub(super) destination: u32,
    pub(super) intermediate: u32,
    pub(super) from_memory: bool,
    pub(super) texture: bool,
    pub(super) disk_us: u32,
    pub(super) works_us: f32,
    pub(super) lands_us: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Looks {
    pub(super) first: u64,
    pub(super) every: u64,
    pub(super) behind: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Ring,
    Spot,
    Unwatched,
}

#[derive(Clone, Debug)]
pub(super) struct Ask {
    pub(super) lane: u64,
    pub(super) due: u64,
    pub(super) after: Option<(usize, u64)>,
    pub(super) reads: Range<usize>,
    pub(super) looks: Option<Looks>,
    pub(super) part: Part,
}

#[derive(Default)]
pub(super) struct Load {
    pub(super) queues: Vec<(u64, i8, u16)>,
    pub(super) reads: Vec<Wanted>,
    pub(super) asks: Vec<Ask>,
}

pub(super) const RING: usize = 16;

pub(super) struct Dice(pub(super) u64);

impl Dice {
    pub(super) fn below(&mut self, most: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % most
    }

    fn from(&mut self, range: Range<u64>) -> u64 {
        range.start + self.below(range.end - range.start)
    }
}

impl Load {
    fn ask(&mut self, dice: &mut Dice, part: Part, lane: u64, due: u64, reads: u64) -> usize {
        let first = self.reads.len();
        for _ in 0..reads {
            self.reads.push(Wanted {
                options: OPT_ZLIB | if dice.below(3) > 0 { OPT_BCPACK } else { 0 },
                source: dice.from(16 << 10..56 << 10) as u32,
                destination: 64 << 10,
                intermediate: 64 << 10,
                from_memory: false,
                texture: true,
                disk_us: 0,
                works_us: dice.from(60..260) as f32,
                lands_us: 10.0,
            });
        }
        self.asks.push(Ask { lane, due, after: None, reads: first..self.reads.len(), looks: None, part });
        self.asks.len() - 1
    }

    pub(super) fn made_up(seed: u64, seconds: u64) -> Load {
        const FRAME_US: u64 = 20_000;
        let (spot, high, normal, low) = (RING as u64 + 1, RING as u64 + 2, RING as u64 + 3, RING as u64 + 4);
        let mut load = Load::default();
        load.queues.extend((1..=spot).map(|id| (id, 2, 2048)));
        load.queues.extend([(high, 1, 2048), (normal, 0, 2048), (low, -1, 2048)]);
        let mut dice = Dice(seed);
        let mut ring: Vec<usize> = Vec::new();
        for frame in 0..seconds * 1_000_000 / FRAME_US {
            let due = frame * FRAME_US;
            let asks = if dice.below(40) == 0 { dice.from(12..20) } else { dice.below(3) };
            for _ in 0..asks {
                let lane = (ring.len() % RING) as u64 + 1;
                let (reads, into) = (dice.from(8..72), dice.below(3_000));
                let ask = load.ask(&mut dice, Part::Ring, lane, due + into, reads);
                load.asks[ask].after = ring.len().checked_sub(RING).map(|slot| (ring[slot], 500));
                load.asks[ask].looks = Some(Looks { first: 2_000, every: 5_000, behind: ring.last().copied() });
                ring.push(ask);
            }
            if dice.below(16) == 0 {
                let reads = dice.from(1..4);
                let ask = load.ask(&mut dice, Part::Spot, spot, due + 4_000, reads);
                load.asks[ask].looks = Some(Looks { first: 10, every: 0, behind: None });
            }
            for (lane, one_in, most) in [(high, 6, 12), (normal, 3, 24), (low, 8, 16)] {
                if dice.below(one_in) == 0 {
                    let reads = dice.from(1..most);
                    load.ask(&mut dice, Part::Unwatched, lane, due + 6_000, reads);
                }
            }
        }
        load
    }

    pub(super) fn ends(&self) -> u64 {
        self.asks.iter().map(|ask| ask.due).max().unwrap_or(0)
    }
}
