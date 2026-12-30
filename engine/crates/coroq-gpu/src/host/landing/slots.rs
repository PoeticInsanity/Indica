// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::OnceLock;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicU32, AtomicUsize};
use std::time::Duration;

use super::super::flights::{BATCH_RETIRED, Landed, Late, line};
use super::super::{fence_state, middle};
use crate::submission::descriptor::{DynamicRun, release_dynamic};
use crate::submission::list::Detached;

static OWED: AtomicUsize = AtomicUsize::new(0);
static ON_THE_WAY: AtomicU32 = AtomicU32::new(0);

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted(std::env::var("COROQ_SLOTS_ON_DEMAND").ok().as_deref());
        tracing::info!(
            on,
            "dynamic descriptor slots: with less than a quarter of them free, {} (COROQ_SLOTS_ON_DEMAND)",
            if on {
                "a thread that asks for some gives back those of the lists the card has run, and waits for the card when \
                 there are none"
            } else {
                "what asks for some waits for nothing, and is left out when there are none"
            }
        );
        on
    })
}

fn wanted(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

#[derive(Default)]
#[must_use]
pub(super) struct Slots {
    runs: Vec<DynamicRun>,
    many: u32,
}

impl Slots {
    fn out_of(batch: &mut Landed) -> Slots {
        let mut runs = Vec::new();
        if std::mem::take(&mut batch.owes) {
            OWED.fetch_sub(1, Relaxed);
            batch.lists.iter_mut().for_each(|list| list.slots_out(&mut runs));
        }
        let many = runs.iter().map(DynamicRun::slots).sum();
        ON_THE_WAY.fetch_add(many, Relaxed);
        Slots { runs, many }
    }

    pub(super) fn give_back(self) -> u32 {
        self.runs.into_iter().for_each(release_dynamic);
        ON_THE_WAY.fetch_sub(self.many, Release);
        self.many
    }
}

pub(super) fn landed(batches: usize) {
    OWED.fetch_add(batches, Relaxed);
}

pub(super) fn taken(kept: &mut VecDeque<Landed>, landed: &mut VecDeque<Landed>) -> Slots {
    if !on() {
        std::mem::swap(landed, kept);
        return Slots::default();
    }
    kept.pop_front().map_or_else(Slots::default, |mut batch| {
        let slots = Slots::out_of(&mut batch);
        landed.push_back(batch);
        slots
    })
}

pub(crate) fn one_batch_back() -> Option<u32> {
    if OWED.load(Relaxed) == 0 {
        return None;
    }
    let slots = Slots::out_of(line().landed.iter_mut().find(|batch| batch.owes)?);
    Some(slots.give_back())
}

pub(crate) fn next_landing(within: Duration) -> bool {
    let line = line();
    if fence_state::lost() {
        drop(line);
        fence_state::stop("a wait for descriptor slots");
    }
    if OWED.load(Relaxed) > 0 {
        return true;
    }
    let flying = line.settling || line.line.iter().any(|item| matches!(item, Late::Run(_)));
    if !flying && ON_THE_WAY.load(Acquire) == 0 {
        return false;
    }
    middle::waited_for(&line);
    drop(BATCH_RETIRED.wait_timeout(line, within));
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Part {
    pub(crate) lists: usize,
    pub(crate) slots: u32,
}

impl Part {
    fn add(&mut self, lists: &[Detached], ring: u64) {
        self.lists += lists.len();
        self.slots += lists.iter().map(|list| list.slots_of(ring)).sum::<u32>();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Held {
    pub(crate) sent: Part,
    pub(crate) landing: usize,
    pub(crate) run: Part,
    pub(crate) oldest: Duration,
    pub(crate) on_the_way: u32,
}

pub(crate) fn held(ring: u64) -> Held {
    let line = line();
    let mut held = Held { on_the_way: ON_THE_WAY.load(Relaxed), ..Held::default() };
    let mut in_line = 0;
    for item in &line.line {
        if let Late::Run(flight) = item {
            held.sent.add(&flight.lists, ring);
            in_line += flight.order.len().max(1);
        }
    }
    held.landing = line.lists.saturating_sub(in_line);
    for batch in line.landed.iter().filter(|batch| batch.owes) {
        held.run.add(&batch.lists, ring);
        held.oldest = held.oldest.max(batch.at.elapsed());
    }
    held
}

#[cfg(test)]
static STARVED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
pub(super) fn starved() -> bool {
    STARVED.load(Acquire)
}

#[cfg(not(test))]
pub(super) fn starved() -> bool {
    false
}

#[cfg(test)]
pub(crate) fn starve_for_test(starved: bool) {
    let _line = line();
    STARVED.store(starved, Release);
    BATCH_RETIRED.notify_all();
}

#[cfg(test)]
pub(crate) fn owed_for_test() -> usize {
    OWED.load(Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_nought_leaves_what_finds_no_slot_out() {
        assert!([None, Some(""), Some("1"), Some("on")].iter().all(|value| wanted(*value)));
        assert!(!wanted(Some("0")) && !wanted(Some(" 0 ")));
    }
}
