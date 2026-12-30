// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

const LINE_EVERY: u64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Wall {
    Unknown,
    Draw,
    Copy,
    Barrier,
    Heaps,
    Call,
    Full,
    List,
}

const WALLS: [&str; 8] = [
    "a dispatch with an access unknown",
    "a draw",
    "a copy",
    "a barrier that cannot move",
    "other heaps",
    "another call",
    "128 passes",
    "the end of the list or a part written beside the stream",
];

static WALLED: [AtomicU64; WALLS.len()] = [const { AtomicU64::new(0) }; WALLS.len()];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Made {
    pub(crate) runs: u64,
    pub(crate) ordered: u64,
    pub(crate) passes: u64,
    pub(crate) moved: u64,
    pub(crate) waits_before: u64,
    pub(crate) waits: u64,
}

const COUNTS: usize = 6;

impl Made {
    fn words(self) -> [u64; COUNTS] {
        let Made { runs, ordered, passes, moved, waits_before, waits } = self;
        [runs, ordered, passes, moved, waits_before, waits]
    }

    #[cfg(test)]
    fn of([runs, ordered, passes, moved, waits_before, waits]: [u64; COUNTS]) -> Self {
        Made { runs, ordered, passes, moved, waits_before, waits }
    }
}

static MADE: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];
static NANOS: AtomicU64 = AtomicU64::new(0);
static LEFT: AtomicU64 = AtomicU64::new(0);
static DOUBTED: AtomicU64 = AtomicU64::new(0);
static SECOND: AtomicU64 = AtomicU64::new(0);

pub(crate) fn ended(by: Wall, made: Made, time: Duration) {
    WALLED[by as usize].fetch_add(1, Relaxed);
    for (to, add) in MADE.iter().zip(made.words()) {
        to.fetch_add(add, Relaxed);
    }
    NANOS.fetch_add(time.as_nanos() as u64, Relaxed);
}

pub(crate) fn left() {
    LEFT.fetch_add(1, Relaxed);
}

pub(crate) fn second_list() {
    SECOND.fetch_add(1, Relaxed);
}

pub(crate) fn doubted(why: &str) {
    const SAID: u64 = 8;
    if DOUBTED.fetch_add(1, Relaxed) < SAID {
        tracing::error!(target: "coroq_gpu::host", why, "pass order: an order that does not hold, the title's stays");
    }
}

#[cfg(test)]
pub(crate) fn taken() -> Made {
    Made::of(MADE.each_ref().map(|count| count.swap(0, Relaxed)))
}

pub(in crate::host) fn second(frames: f64) {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if !super::on() {
        return;
    }
    FRAMES.fetch_add(frames as u64, Relaxed);
    if (CALLS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
        tracing::info!(target: "coroq_gpu::host", "{}", line(FRAMES.swap(0, Relaxed)));
    }
}

pub(crate) fn line(frames: u64) -> String {
    let frames = frames.max(1) as f64;
    let each = |count: &AtomicU64| count.swap(0, Relaxed) as f64 / frames;
    let [runs, ordered, passes, moved, before, waits] = MADE.each_ref().map(each);
    let (time, left, doubted, second) = (each(&NANOS) / 1000.0, each(&LEFT), each(&DOUBTED), each(&SECOND));
    let walls: Vec<String> = WALLS
        .iter()
        .zip(&WALLED)
        .map(|(by, count)| (by, each(count)))
        .filter(|&(_, n)| n > 0.0)
        .map(|(by, n)| format!("{n:.1} {by}"))
        .collect();
    format!(
        "pass order, a frame: {runs:.1} runs of two known dispatches or more, {ordered:.1} of them ordered; in the \
         runs {passes:.1} dispatches, {moved:.1} of them started before one the title starts first, and {waits:.1} \
         waits in place of {before:.1}; {left:.1} dispatches in no run; {doubted:.1} orders refused; {second:.1} lists \
         of the image in the middle put in order too, counted with the title's own; {time:.1} us to order and write the \
         runs; a run ends at: {}; frame {} of the turns at qpc {} (COROQ_PASS_ORDER)",
        if walls.is_empty() { "nothing".to_owned() } else { walls.join(", ") },
        crate::diag::turns::frame(),
        crate::host::frame_time::counter(),
    )
}
