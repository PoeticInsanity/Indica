// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use super::{lock, named_in};
use crate::diag::turns::Turns;
use crate::presentation::between::{Seen, Table};
use crate::presentation::middle_image;

pub(super) const SWITCH: &str = "COROQ_MIDDLE_IMAGE_TABLES_ASIDE";
const WORTH_A_THREAD: usize = if cfg!(test) { 1 } else { 64 };

const GIVEN: usize = 0;
const TIME: usize = 1;
const NOT_BEGUN: usize = 2;
const STOOD: usize = 3;
static READ: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

static LEFT: Left = Left { all: Mutex::new(VecDeque::new()), moved: Condvar::new() };

struct Left {
    all: Mutex<VecDeque<Arc<Closed>>>,
    moved: Condvar,
}

impl Left {
    fn gives(&self, closed: Arc<Closed>) {
        lock(&self.all).push_back(closed);
        self.moved.notify_one();
    }

    fn takes(&self) -> Arc<Closed> {
        let mut all = lock(&self.all);
        loop {
            if let Some(closed) = all.pop_front() {
                return closed;
            }
            all = self.moved.wait(all).unwrap_or_else(|e| e.into_inner());
        }
    }
}

enum Stage {
    Given(Vec<Table>),
    Begun,
    Read(Vec<Table>, Option<Seen>),
    Over,
}

pub(crate) struct Closed {
    stage: Mutex<Stage>,
    moved: Condvar,
}

fn seen_in(tables: &[Table]) -> Option<Seen> {
    catch_unwind(AssertUnwindSafe(|| named_in(tables).ok())).unwrap_or_default()
}

impl Closed {
    fn of(tables: Vec<Table>) -> Arc<Closed> {
        Arc::new(Closed { stage: Mutex::new(Stage::Given(tables)), moved: Condvar::new() })
    }

    fn begins(&self) -> Option<Vec<Table>> {
        let mut stage = lock(&self.stage);
        let Stage::Given(tables) = &mut *stage else { return None };
        let tables = std::mem::take(tables);
        *stage = Stage::Begun;
        Some(tables)
    }

    fn reads(&self, read: impl FnOnce(&[Table]) -> Option<Seen>) {
        let Some(tables) = self.begins() else { return };
        let since = Instant::now();
        let seen = read(&tables);
        READ[TIME].fetch_add(since.elapsed().as_nanos() as u64, Relaxed);
        *lock(&self.stage) = Stage::Read(tables, seen);
        self.moved.notify_all();
    }

    pub(super) fn answers(&self) -> (Vec<Table>, Option<Seen>) {
        self.answers_or(seen_in)
    }

    fn answers_or(&self, read: impl FnOnce(&[Table]) -> Option<Seen>) -> (Vec<Table>, Option<Seen>) {
        let since = Instant::now();
        if let Some(tables) = self.begins() {
            *lock(&self.stage) = Stage::Over;
            let seen = read(&tables);
            READ[NOT_BEGUN].fetch_add(1, Relaxed);
            READ[STOOD].fetch_add(since.elapsed().as_nanos() as u64, Relaxed);
            return (tables, seen);
        }
        let mut stage = self.once_read();
        READ[STOOD].fetch_add(since.elapsed().as_nanos() as u64, Relaxed);
        match std::mem::replace(&mut *stage, Stage::Over) {
            Stage::Read(tables, seen) => (tables, seen),
            _ => (Vec::new(), None),
        }
    }

    fn once_read(&self) -> MutexGuard<'_, Stage> {
        let stage = lock(&self.stage);
        self.moved.wait_while(stage, |stage| matches!(stage, Stage::Begun)).unwrap_or_else(|e| e.into_inner())
    }

    fn is_given_up(&self) {
        *self.once_read() = Stage::Over;
    }
}

pub(crate) struct Aside(Arc<Closed>);

impl Aside {
    pub(super) fn answers(self) -> (Vec<Table>, Option<Seen>) {
        self.0.answers()
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        self.0.is_given_up();
    }
}

fn there() -> bool {
    static THERE: OnceLock<bool> = OnceLock::new();
    *THERE.get_or_init(|| {
        let works = || {
            crate::host::frame_thread();
            loop {
                LEFT.takes().reads(seen_in);
            }
        };
        let started = std::thread::Builder::new().name("coroq-middle-tables".into()).spawn(works);
        if let Err(e) = &started {
            tracing::warn!(target: "coroq_gpu::host", error = %e, "the image in the middle: no thread to read the tables of the lists closed ({SWITCH})");
        }
        started.is_ok()
    })
}

pub(super) fn wanted(tables: &[Table]) -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| middle_image::brings(SWITCH)) && tables.len() >= WORTH_A_THREAD && TURNS.on() && there()
}

pub(super) fn given(tables: Vec<Table>) -> Aside {
    READ[GIVEN].fetch_add(1, Relaxed);
    let closed = Closed::of(tables);
    LEFT.gives(closed.clone());
    Aside(closed)
}

pub(super) fn taken(images: u64) -> String {
    match READ.each_ref().map(|count| count.swap(0, Relaxed)) {
        [0, ..] => String::new(),
        all => {
            let [given, time, not_begun, stood] = all.map(|count| count as f64 / images.max(1) as f64);
            format!(
                "; the tables of {given:.0} lists read aside in {:.2} ms by a thread of our own, {not_begun:.1} of them by the one \
                 that sends them, which spent {:.3} ms on it ({SWITCH})",
                time / 1e6,
                stood / 1e6
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::*;
    use crate::submission::tablefill::Described;

    fn tables(many: u64) -> Vec<Table> {
        (0..many).map(|at| Table { at, described: Described::None }).collect()
    }

    fn none(_: &[Table]) -> Option<Seen> {
        panic!("read already")
    }

    #[test]
    fn a_closed_list_is_read_once_by_whoever_comes_first() {
        let first = Closed::of(tables(3));
        first.reads(|tables| (tables.len() == 3).then(Seen::default));
        first.reads(none);
        assert_eq!(first.answers_or(none), (tables(3), Some(Seen::default())), "read by the thread aside");
        let late = Closed::of(tables(2));
        assert_eq!(late.answers_or(|tables| (tables.len() == 2).then(Seen::default)), (tables(2), Some(Seen::default())));
        late.reads(none);
    }

    fn while_it_is_read(then: impl FnOnce(&Arc<Closed>, &AtomicBool)) {
        let (closed, begun, over) = (Closed::of(tables(1)), std::sync::Barrier::new(2), AtomicBool::new(false));
        std::thread::scope(|s| {
            s.spawn(|| {
                closed.reads(|_| {
                    begun.wait();
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    over.store(true, Relaxed);
                    Some(Seen::default())
                });
            });
            begun.wait();
            then(&closed, &over);
        });
    }

    #[test]
    fn whoever_sends_a_list_stands_behind_the_thread_that_reads_it() {
        while_it_is_read(|closed, _| assert_eq!(closed.answers_or(none), (tables(1), Some(Seen::default()))));
    }

    #[test]
    fn a_list_begun_anew_goes_on_only_once_nobody_reads_what_it_named() {
        while_it_is_read(|closed, over| {
            drop(Aside(closed.clone()));
            assert!(over.load(Relaxed), "the title may write there from now on");
        });
    }

    #[test]
    fn a_list_begun_anew_before_it_was_sent_is_not_read() {
        let closed = Closed::of(tables(1));
        drop(Aside(closed.clone()));
        closed.reads(none);
        assert_eq!(closed.answers_or(none), (Vec::new(), None));
    }
}
