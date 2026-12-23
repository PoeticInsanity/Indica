// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

const PAUSE_US: u64 = 200_000;

static ASKED: AtomicBool = AtomicBool::new(false);
static ZERO: LazyLock<Instant> = LazyLock::new(Instant::now);
static LAST_END: AtomicU64 = AtomicU64::new(0);
static SPANS: Mutex<Spans> = Mutex::new(Spans::new());

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sums {
    frames: u64,
    recorded: u64,
    closed: u64,
    followed: u64,
    whole: u64,
}

impl Sums {
    fn says(&self) -> String {
        let ms = |us: u64, of: u64| us as f64 / 1e3 / of.max(1) as f64;
        format!(
            "{} frames of {:.2} ms to record, {:.2} ms to close, {:.2} ms until the next",
            self.frames,
            ms(self.recorded, self.frames),
            ms(self.closed, self.frames),
            ms(self.whole, self.followed)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    opened: u64,
    filled: bool,
    after_filled: bool,
}

type Told = [[Sums; 2]; 2];

struct Spans {
    from: u64,
    open: Option<Frame>,
    before: Option<Frame>,
    of: Told,
}

impl Spans {
    const fn new() -> Self {
        let none = Sums { frames: 0, recorded: 0, closed: 0, followed: 0, whole: 0 };
        Self { from: 0, open: None, before: None, of: [[none; 2]; 2] }
    }

    fn of(&mut self, frame: Frame) -> &mut Sums {
        &mut self.of[usize::from(frame.filled)][usize::from(frame.after_filled)]
    }

    fn opens(&mut self, now: u64, filled: bool) {
        if self.open.is_some() {
            return;
        }
        let before = self.before.take().filter(|before| now - before.opened < PAUSE_US);
        if let Some(before) = before {
            let sums = self.of(before);
            sums.followed += 1;
            sums.whole += now - before.opened;
        }
        self.open = Some(Frame { opened: now, filled, after_filled: before.map_or(filled, |before| before.filled) });
    }

    fn closes(&mut self, last_end: u64, now: u64) -> Option<Told> {
        let frame = self.open.take()?;
        self.before = Some(frame);
        let sums = self.of(frame);
        sums.frames += 1;
        sums.recorded += last_end.saturating_sub(frame.opened);
        sums.closed += now - last_end.clamp(frame.opened, now);
        if now - self.from < 1_000_000 {
            return None;
        }
        self.from = now;
        Some(std::mem::take(&mut self.of))
    }
}

fn now() -> u64 {
    ZERO.elapsed().as_micros() as u64 + 1
}

fn spans() -> MutexGuard<'static, Spans> {
    SPANS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn ask() {
    ASKED.store(true, Relaxed);
}

pub(super) fn opens(filled: bool) {
    if ASKED.load(Relaxed) {
        spans().opens(now(), filled);
    }
}

pub(super) fn a_phase_ended() {
    if ASKED.load(Relaxed) {
        LAST_END.store(now(), Relaxed);
    }
}

pub(super) fn closes() {
    if !ASKED.load(Relaxed) {
        return;
    }
    let told = spans().closes(LAST_END.load(Relaxed), now());
    if let Some(told) = told {
        tracing::info!("{}", line(&told));
    }
}

fn line(told: &Told) -> String {
    let [[same, other], [other_filled, same_filled]] = told.map(|after| after.map(|sums| sums.says()));
    format!(
        "render phases, the last second: two threads in the title's order, after the same {same}, after the other rule \
         {other}; one thread in order (COROQ_PHASE_FILL), after the same {same_filled}, after the other rule \
         {other_filled}"
    )
}

#[cfg(test)]
mod tests {
    use super::{Spans, Told, line};

    #[test]
    fn each_frame_counts_once_for_its_rule_and_the_one_before() {
        let mut spans = Spans::new();
        let mut told: Vec<Told> = Vec::new();
        let mut at = 5_000_000;
        for frame in 0..300u64 {
            let (filled, after_filled) = (frame & 2 != 0, frame.saturating_sub(1) & 2 != 0);
            let recorded = 14_000 - 1_000 * u64::from(filled) + 200 * u64::from(after_filled);
            spans.opens(at, filled);
            spans.opens(at + 10, !filled);
            told.extend(spans.closes(at + recorded, at + recorded + 900));
            at += recorded + 4_000;
        }
        let all = |of: &Told| of.map(|after| after.map(|sums| sums.frames));
        let frames = told.iter().chain([&spans.of]).map(all).fold([[0; 2]; 2], |mut n, of| {
            n.iter_mut().flatten().zip(of.iter().flatten()).for_each(|(n, of)| *n += of);
            n
        });
        assert_eq!(frames, [[76, 74], [75, 75]], "the first frame counts as one after its own rule");
        assert!(told.len() >= 5, "{}", told.len());
        for of in &told[1..] {
            assert!(all(of).iter().flatten().all(|frames| (13..=16).contains(frames)), "{:?}", all(of));
            let says = |filled: usize, after: usize, recorded: &str, whole: &str| {
                let frames = of[filled][after].frames;
                format!("{frames} frames of {recorded} ms to record, 0.90 ms to close, {whole} ms until the next")
            };
            assert_eq!(
                line(of),
                format!(
                    "render phases, the last second: two threads in the title's order, after the same {}, after the \
                     other rule {}; one thread in order (COROQ_PHASE_FILL), after the same {}, after the other rule {}",
                    says(0, 0, "14.00", "18.00"),
                    says(0, 1, "14.20", "18.20"),
                    says(1, 1, "13.20", "17.20"),
                    says(1, 0, "13.00", "17.00")
                )
            );
        }
    }

    #[test]
    fn a_pause_is_no_frame_and_a_wave_nothing_waited_for_has_no_length() {
        let mut spans = Spans::new();
        spans.opens(1_000_000, true);
        let [_, [_, filled]] = spans.closes(0, 1_002_000).unwrap();
        assert_eq!(filled.says(), "1 frames of 0.00 ms to record, 2.00 ms to close, 0.00 ms until the next");
        spans.opens(9_000_000, false);
        let [[of, _], _] = spans.closes(9_001_000, 9_001_500).unwrap();
        assert_eq!((of.frames, of.followed, of.whole, of.recorded, of.closed), (1, 0, 0, 1_000, 500));
        assert_eq!(spans.closes(9_002_000, 9_003_000), None, "nothing was open");
    }
}
