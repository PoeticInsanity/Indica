// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList;

use super::{Chunk, Close, Command, Front, Hand, Mode, Stream};
use crate::diag::turns::Turns;
use crate::host::compute_queue::folded::Folded;
use crate::host::compute_queue::recording::{Recording, work};
use crate::submission::barriers::coalesce::{self, Held};
use crate::submission::record_workers;

const SWITCH: &str = "COROQ_BARRIERS_BEHIND";
pub(crate) const MOST: usize = 64;

static KEPT_OPEN: AtomicUsize = AtomicUsize::new(0);

#[cfg(test)]
pub(crate) static FORCED: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);

fn asked_by(value: Option<&str>) -> bool {
    value.is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
}

pub(crate) fn asked() -> bool {
    #[cfg(test)]
    if let Some(on) = *FORCED.lock().unwrap() {
        return on;
    }
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let on = asked_by(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "command lists: a list of the title that holds nothing but barriers {} ({SWITCH}: off unless 1)",
            if on { "is written at the end of the list sent before it" } else { "is opened, closed and sent on its own" }
        );
        on
    })
}

pub(in crate::host) fn on() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    asked() && TURNS.on()
}

impl Command {
    pub(super) fn folded(&self) -> Option<Folded> {
        match self {
            Command::Global(barrier) => Some(Folded::Batch(Held::new(&[*barrier], &[]))),
            Command::Barriers(held) => Some(Folded::Batch((**held).clone())),
            Command::Transition(resource, before, after) => Some(Folded::Transition(resource.clone(), *before, *after)),
            _ => None,
        }
    }
}

impl Chunk {
    fn changes_nothing(&self) -> bool {
        self.commands.iter().all(|command| command.work() & !work::BARRIER == 0)
    }

    fn last_wait(&mut self) -> Option<Command> {
        let at = self.last_but_names()?;
        matches!(self.commands[at], Command::Global(_) | Command::Barriers(_)).then(|| self.commands.remove(at))
    }

    fn goes_on_with(&mut self, more: &Held) -> bool {
        let merged = coalesce::list_on()
            && match self.commands.last_mut() {
                Some(Command::Barriers(held)) => held.absorb(more),
                Some(last) => match *last {
                    Command::Global(barrier) => {
                        let mut held = Held::new(&[barrier], &[]);
                        let absorbed = held.absorb(more);
                        if absorbed {
                            *last = Command::Barriers(Box::new(held));
                        }
                        absorbed
                    }
                    _ => false,
                },
                None => false,
            };
        if !merged {
            self.commands.push(Command::Barriers(Box::new(more.clone())));
        }
        merged
    }
}

impl Front {
    pub(super) fn is_unopened(&self) -> bool {
        self.mode == Mode::Unopened || (self.mode == Mode::Held && !self.keeps_open)
    }
}

impl Stream {
    pub(super) fn waits_for_what_follows(self: &Arc<Self>, front: &mut Front) -> bool {
        let unopened = {
            let back = self.back();
            back.opening.is_some() && back.queued.is_empty()
        };
        if unopened && front.open.changes_nothing() {
            return true;
        }
        if KEPT_OPEN.fetch_update(Relaxed, Relaxed, |open| (open < MOST).then_some(open + 1)).is_err() {
            tally::add(tally::NO_PLACE);
            return false;
        }
        tally::add(tally::KEPT_OPEN);
        front.keeps_open = true;
        let last = front.open.last_wait();
        self.hand(front, Hand::Rest);
        front.open.commands.extend(last);
        true
    }

    pub(super) fn ends(&self, front: &mut Front) {
        if front.mode != Mode::Held {
            return;
        }
        if std::mem::take(&mut front.keeps_open) {
            KEPT_OPEN.fetch_sub(1, Relaxed);
        }
        let mut back = self.back();
        let next = back.spare.pop().unwrap_or_else(|| Chunk::fresh(self.front.lean));
        let last = std::mem::replace(&mut front.open, next);
        if last.commands.is_empty() {
            back.spare.push(last);
        } else {
            back.queued.push_back(last);
        }
        back.close = Close::Asked;
        front.mode = Mode::Closing;
    }

    pub(in crate::host::compute_queue) fn barriers_alone(&self) -> Option<Vec<Folded>> {
        let front = self.front();
        let alone = front.mode == Mode::Held && !front.keeps_open;
        let barriers: Vec<Folded> = alone.then(|| front.open.commands.iter().filter_map(Command::folded).collect())?;
        (!barriers.is_empty()).then_some(barriers)
    }

    pub(in crate::host::compute_queue) fn goes_on_with(&self, barriers: &[Folded]) -> Option<bool> {
        let mut front = self.front();
        if front.mode != Mode::Held {
            return None;
        }
        let mut merged = false;
        for barrier in barriers {
            match barrier {
                Folded::Batch(held) => merged |= front.open.goes_on_with(held),
                Folded::Transition(resource, before, after) => {
                    front.open.commands.push(Command::Transition(resource.clone(), *before, *after));
                }
            }
        }
        Some(merged)
    }

    fn ended(self: &Arc<Self>) -> Option<Arc<Self>> {
        let mut front = self.front();
        if front.mode != Mode::Held {
            return None;
        }
        self.ends(&mut front);
        (!self.back().owner.busy()).then(|| Arc::clone(self))
    }

    fn finished_by_a_worker(&self) {
        let mut back = self.back();
        if back.left() && back.owner.waiter_alone() {
            tally::add(tally::BY_WORKER);
            self.drain_taken(back);
            record_workers::drain_ended();
        }
    }

    #[cfg(test)]
    pub(in crate::host::compute_queue) fn refuses_to_close_for_test(&self) {
        self.fail_next.store(true, Relaxed);
    }
}

pub(in crate::host) fn finish<'a>(lists: impl Iterator<Item = &'a Recording<ID3D12GraphicsCommandList>>) {
    let left: Vec<Arc<Stream>> = lists.filter_map(|list| list.stream()?.ended()).collect();
    if !left.is_empty() {
        record_workers::streams().run_tagged(0, move || left.iter().rev().for_each(|stream| stream.finished_by_a_worker()));
    }
}

#[cfg(test)]
pub(crate) fn kept_open_for_test() -> &'static AtomicUsize {
    &KEPT_OPEN
}

pub(crate) mod tally {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    pub(crate) const WENT: usize = 0;
    pub(crate) const MERGED: usize = 1;
    pub(crate) const NONE_BEFORE: usize = 2;
    pub(crate) const NOT_NEXT: usize = 3;
    pub(crate) const CLOSED_BEFORE: usize = 4;
    pub(crate) const KEPT_OPEN: usize = 5;
    pub(crate) const NO_PLACE: usize = 6;
    pub(crate) const BY_WORKER: usize = 7;
    pub(crate) const IN_PLACE: usize = 8;
    pub(crate) const WAITED_ON: usize = 9;
    pub(crate) const WAITED_OFF: usize = 10;
    const LEN: usize = 11;
    const LINE_EVERY: u64 = 5;

    static TOTALS: [AtomicU64; LEN] = [const { AtomicU64::new(0) }; LEN];

    pub(in crate::host) fn add(at: usize) {
        add_many(at, 1);
    }

    pub(in crate::host) fn add_many(at: usize, more: u64) {
        TOTALS[at].fetch_add(more, Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn for_test() -> [u64; LEN] {
        TOTALS.each_ref().map(|count| count.load(Relaxed))
    }

    pub(in crate::host) fn second(frames: f64) {
        static CALLS: AtomicU64 = AtomicU64::new(0);
        static FRAMES: AtomicU64 = AtomicU64::new(0);
        if !super::asked() {
            return;
        }
        FRAMES.fetch_add(frames as u64, Relaxed);
        if !(CALLS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
            return;
        }
        let frames = FRAMES.swap(0, Relaxed).max(1) as f64;
        let t = TOTALS.each_ref().map(|count| count.swap(0, Relaxed) as f64 / frames);
        tracing::info!(
            target: "coroq_gpu::host",
            "title lists of nothing but barriers a frame: {:.1} written at the end of the list before them, {:.1} of those in \
             its last wait; sent on their own: {:.1} with no list before them that may take them, {:.1} behind a mark or a \
             list of the layer, {:.1} behind a list closed already; {:.1} lists kept open for them and {:.1} not, {} being \
             open; {:.1} closed by a worker, {:.1} by the thread that waited; the thread that sends waited {:.2} ms for its \
             lists with it on, {:.2} with it off ({})",
            t[WENT],
            t[MERGED],
            t[NONE_BEFORE],
            t[NOT_NEXT],
            t[CLOSED_BEFORE],
            t[KEPT_OPEN],
            t[NO_PLACE],
            super::MOST,
            t[BY_WORKER],
            t[IN_PLACE],
            t[WAITED_ON] / 1e6,
            t[WAITED_OFF] / 1e6,
            super::SWITCH,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::asked_by;

    #[test]
    fn it_is_off_unless_asked_for() {
        assert!([None, Some("0"), Some("off"), Some("")].into_iter().all(|value| !asked_by(value)));
        assert!(["1", " On ", "true", "yes"].into_iter().all(|value| asked_by(Some(value))));
    }
}
