// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use super::card_pieces::{at_rest, newest};
use crate::memory::census::{in_ram, out_of_ram};

#[cfg(test)]
mod tests;

const PAGE: usize = 4096;
const BLOCK: usize = 16 * PAGE;
const AT_ONCE: usize = 64;
const A_PASS: usize = 1024;
const PIECES: usize = 512;
const EVERY: Duration = Duration::from_millis(100);
const TURN: Duration = Duration::from_secs(20);
const TOLD: Duration = Duration::from_secs(30);

const EVER: usize = 0;
const OUT: usize = 1;
const BACK: usize = 2;
const SPENT: usize = 3;
const LONGEST: usize = 4;
const FORGOT: usize = 5;
const FREED: usize = 6;
static COUNT: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

#[derive(Default)]
struct Aside {
    pages: u16,
    freed: u16,
}

fn place(at: usize) -> (usize, u16) {
    (at / BLOCK, 1 << (at % BLOCK / PAGE))
}

static LEFT: Mutex<BTreeMap<usize, Aside>> = Mutex::new(BTreeMap::new());
static BLOCKS: AtomicUsize = AtomicUsize::new(0);

fn left(change: impl FnOnce(&mut BTreeMap<usize, Aside>)) {
    let mut left = LEFT.lock().unwrap_or_else(|e| e.into_inner());
    change(&mut left);
    BLOCKS.store(left.len(), Relaxed);
}

pub(super) fn released(at: usize, len: usize) {
    use windows_sys::Win32::System::Memory::{MEM_RESET, PAGE_READWRITE, VirtualAlloc};
    if BLOCKS.load(Relaxed) == 0 || len == 0 {
        return;
    }
    let to = at + len;
    let mut gone = Vec::new();
    left(|left| {
        let blocks: Vec<usize> = left.range(at / BLOCK..to.div_ceil(BLOCK)).map(|(&block, _)| block).collect();
        for block in blocks {
            let Aside { mut pages, freed } = left.remove(&block).unwrap_or_default();
            for page in (0..16).filter(|page| pages >> page & 1 != 0).collect::<Vec<_>>() {
                let from = block * BLOCK + page * PAGE;
                if from >= at && from + PAGE <= to {
                    pages &= !(1 << page);
                    gone.push(from);
                }
            }
            if pages != 0 {
                left.insert(block, Aside { pages, freed: freed & pages });
            }
        }
    });
    for run in gone.chunk_by(|a, b| a + PAGE == *b) {
        unsafe { VirtualAlloc(run[0] as *const _, run.len() * PAGE, MEM_RESET, PAGE_READWRITE) };
    }
    COUNT[FORGOT].fetch_add((gone.len() * PAGE) as u64, Relaxed);
}

struct Walk {
    at: u64,
    old: u64,
    young: u64,
    since: Instant,
    known: [usize; 2],
}

impl Walk {
    fn new() -> Self {
        Self { at: 0, old: 0, young: 0, since: Instant::now(), known: [0; 2] }
    }

    fn turn(&mut self) {
        for (what, pages) in [OUT, BACK].into_iter().zip(self.known) {
            COUNT[what].store((pages * PAGE) as u64, Relaxed);
        }
        *self = Self { old: self.young, young: newest(), ..Self::new() };
    }

    fn pass(&mut self) -> usize {
        let (mut fresh, mut known) = (Vec::new(), Vec::new());
        self.at = at_rest(self.at, self.old, PIECES, |system, used, aside| {
            let to = system + used;
            if aside {
                known.extend((system.next_multiple_of(PAGE)..to).step_by(PAGE));
            } else {
                fresh.extend((system & !(PAGE - 1)..to).step_by(PAGE));
            }
            fresh.len() < A_PASS
        });
        for known in known.chunks(A_PASS) {
            let there = in_ram(known).unwrap_or_default();
            left(|left| {
                for (&page, there) in known.iter().zip(there) {
                    let (block, bit) = place(page);
                    let freed = left.get(&block).is_some_and(|aside| aside.freed & bit != 0);
                    self.known[usize::from(there)] += usize::from(freed);
                }
            });
        }
        if fresh.is_empty() {
            return 0;
        }
        fresh.sort_unstable();
        fresh.dedup();
        let there = in_ram(&fresh).unwrap_or_else(|| vec![true; fresh.len()]);
        left(|left| {
            for (&page, &there) in fresh.iter().zip(&there) {
                let (block, bit) = place(page);
                let aside = left.entry(block).or_default();
                aside.pages |= bit;
                aside.freed |= if there { bit } else { 0 };
            }
        });
        let began = Instant::now();
        out_of_ram(&fresh, AT_ONCE);
        let spent = began.elapsed().as_micros() as u64;
        COUNT[FREED].fetch_add((there.iter().filter(|&&there| there).count() * PAGE) as u64, Relaxed);
        COUNT[EVER].fetch_add((fresh.len() * PAGE) as u64, Relaxed);
        COUNT[SPENT].fetch_add(spent, Relaxed);
        COUNT[LONGEST].fetch_max(spent, Relaxed);
        fresh.len() * PAGE
    }
}

fn text() -> String {
    let [ever, out, back, spent, longest, forgot, freed] = COUNT.each_ref().map(|n| n.load(Relaxed));
    let mb = |bytes: u64| bytes as f64 / 1e6;
    format!(
        "{:.1} MB of the title's copies set aside since the start, {:.1} MB of them in the RAM until then, in {:.1} ms in \
         all and {longest} us at most at once; at the last look {:.1} MB of these out of the RAM, {:.1} MB back in it; \
         {:.1} MB forgotten as the title let go of their memory",
        mb(ever),
        mb(freed),
        spent as f64 / 1e3,
        mb(out),
        mb(back),
        mb(forgot)
    )
}

pub(super) fn start() {
    static STARTED: Once = Once::new();
    if cfg!(test) || !crate::memory::commit::compact::geometry_aside() {
        return;
    }
    STARTED.call_once(|| {
        tracing::info!(
            "streamed geometry: the pages the card has a copy of leave the game's RAM once, {} s or more after they went \
             up; the system keeps their bytes (COROQ_GEOMETRY_ASIDE)",
            TURN.as_secs()
        );
        let made = std::thread::Builder::new().name("coroq-geometry-aside".into()).spawn(|| {
            let (mut walk, mut told) = (Walk::new(), Instant::now());
            loop {
                std::thread::sleep(EVERY);
                if walk.at == 0 && walk.since.elapsed() >= TURN {
                    walk.turn();
                    walk.pass();
                } else if walk.at != 0 {
                    walk.pass();
                }
                if told.elapsed() >= TOLD {
                    told = Instant::now();
                    tracing::info!("streamed geometry: {}", text());
                }
            }
        });
        if let Err(error) = made {
            tracing::warn!(%error, "streamed geometry: no thread to set its pages aside");
        }
    });
}
