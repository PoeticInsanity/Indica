// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use coroq_hle::modules::storage::dstorage::watch::Standing as Reads;
use coroq_loader::{Standing, TitleThreads};

use super::ms;

pub(super) const LOOK: Duration = Duration::from_millis(100);
const FLOWING_LOOKS: usize = 10;
const FLOWING_LEAST: u64 = 40;
const QUIET_LOOKS: usize = 6;
const QUIET_MOST: u64 = 5;
const TOLD_MOST: u32 = 24;
const CALLS_MOST: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Seen {
    Nothing,
    Stopped { stop: u32, met: u64, before: u64 },
    Over { stop: u32, looks: u32 },
}

#[derive(Default)]
pub(super) struct Stops {
    last: Option<u64>,
    looks: VecDeque<u64>,
    stopped: Option<u32>,
    told: u32,
}

impl Stops {
    pub(super) fn look(&mut self, total: u64) -> Seen {
        let met = total.wrapping_sub(self.last.replace(total).unwrap_or(total));
        if let Some(looks) = self.stopped.as_mut() {
            *looks += 1;
            if met <= QUIET_MOST {
                return Seen::Nothing;
            }
            let looks = *looks;
            *self = Stops { last: self.last, told: self.told, ..Stops::default() };
            return Seen::Over { stop: self.told, looks };
        }
        self.looks.push_back(met);
        if self.looks.len() > FLOWING_LOOKS + QUIET_LOOKS {
            self.looks.pop_front();
        }
        if self.looks.len() < FLOWING_LOOKS + QUIET_LOOKS || self.told == TOLD_MOST {
            return Seen::Nothing;
        }
        let before = self.looks.iter().take(FLOWING_LOOKS).sum();
        let met = self.looks.iter().skip(FLOWING_LOOKS).sum();
        if before < FLOWING_LEAST || met > QUIET_MOST {
            return Seen::Nothing;
        }
        self.told += 1;
        self.stopped = Some(QUIET_LOOKS as u32);
        Seen::Stopped { stop: self.told, met, before }
    }
}

#[derive(Default)]
pub(super) struct Threads {
    looker: TitleThreads,
    told: HashMap<u32, Vec<usize>>,
}

impl Threads {
    fn moved(&mut self, thread: &Standing) -> bool {
        self.told.insert(thread.id, thread.title.clone()).is_none_or(|told| told != thread.title)
    }

    pub(super) fn say(&mut self) {
        let began = Instant::now();
        let standing = self.looker.look();
        let (all, took) = (standing.len(), began.elapsed());
        let moved: Vec<String> = standing.iter().filter(|thread| self.moved(thread)).map(place).collect();
        tracing::info!(
            "population stand: {all} threads in the title's code, {} elsewhere than when last looked at, in {} ms",
            moved.len(),
            ms(took)
        );
        for line in moved {
            tracing::info!("population stand: {line}");
        }
    }
}

fn place(thread: &Standing) -> String {
    let calls: Vec<String> = thread.title.iter().take(CALLS_MOST).map(|rva| format!("{rva:#x}")).collect();
    let mut outside = thread.outside.join(" < ");
    if !outside.is_empty() {
        outside.push_str(" < ");
    }
    format!("{} \"{}\" {outside}title {}", thread.id, thread.name, calls.join(" < "))
}

pub(super) fn reads_standing(reads: &[Reads]) -> String {
    reads
        .iter()
        .map(|r| {
            format!(
                " reads{}x{}={}/{}/{} last_sent={} by={}",
                r.flow.class,
                r.flow.capacity,
                r.flow.waiting,
                r.flow.running,
                ms(r.flow.oldest),
                ms(r.since),
                r.thread
            )
        })
        .collect()
}

#[cfg(test)]
mod tests;
