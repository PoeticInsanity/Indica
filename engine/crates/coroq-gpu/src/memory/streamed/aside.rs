// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::card_pieces::{at_rest, newest};
use crate::memory::census::{in_ram, out_of_ram};

#[cfg(test)]
mod tests;

const PAGE: usize = 4096;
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
static COUNT: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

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
        for there in in_ram(&known).unwrap_or_default() {
            self.known[usize::from(there)] += 1;
        }
        if fresh.is_empty() {
            return 0;
        }
        fresh.sort_unstable();
        fresh.dedup();
        let began = Instant::now();
        out_of_ram(&fresh, AT_ONCE);
        let spent = began.elapsed().as_micros() as u64;
        COUNT[EVER].fetch_add((fresh.len() * PAGE) as u64, Relaxed);
        COUNT[SPENT].fetch_add(spent, Relaxed);
        COUNT[LONGEST].fetch_max(spent, Relaxed);
        fresh.len() * PAGE
    }
}

fn text() -> String {
    let [ever, out, back, spent, longest] = COUNT.each_ref().map(|n| n.load(Relaxed));
    let mb = |bytes: u64| bytes as f64 / 1e6;
    format!(
        "{:.1} MB of the title's copies set aside since the start, in {:.1} ms in all and {longest} us at most at once; \
         at the last look {:.1} MB of them out of the RAM, {:.1} MB back in it",
        mb(ever),
        spent as f64 / 1e3,
        mb(out),
        mb(back)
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
