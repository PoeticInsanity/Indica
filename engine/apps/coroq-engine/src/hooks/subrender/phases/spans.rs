// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, PoisonError};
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

struct Spans {
    from: u64,
    open: Option<(u64, bool)>,
    before: Option<(u64, bool)>,
    of: [Sums; 2],
}

impl Spans {
    const fn new() -> Self {
        let none = Sums { frames: 0, recorded: 0, closed: 0, followed: 0, whole: 0 };
        Self { from: 0, open: None, before: None, of: [none; 2] }
    }

    fn opens(&mut self, now: u64, filled: bool) {
        if self.open.is_some() {
            return;
        }
        if let Some((opened, filled)) = self.before.take()
            && now - opened < PAUSE_US
        {
            let sums = &mut self.of[usize::from(filled)];
            sums.followed += 1;
            sums.whole += now - opened;
        }
        self.open = Some((now, filled));
    }

    fn closes(&mut self, last_end: u64, now: u64) -> Option<[Sums; 2]> {
        let (opened, filled) = self.open.take()?;
        self.before = Some((opened, filled));
        let sums = &mut self.of[usize::from(filled)];
        sums.frames += 1;
        sums.recorded += last_end.saturating_sub(opened);
        sums.closed += now - last_end.clamp(opened, now);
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

fn spans() -> std::sync::MutexGuard<'static, Spans> {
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
    let Some([in_order, filled]) = told else {
        return;
    };
    tracing::info!(
        "render phases, the last second: two threads in the title's order, {}; one thread in order (COROQ_PHASE_FILL), \
         {}",
        says(&in_order),
        says(&filled)
    );
}

fn says(sums: &Sums) -> String {
    let ms = |us: u64, of: u64| us as f64 / 1e3 / of.max(1) as f64;
    format!(
        "{} frames: {:.2} ms to record, {:.2} ms to close, {:.2} ms until the next",
        sums.frames,
        ms(sums.recorded, sums.frames),
        ms(sums.closed, sums.frames),
        ms(sums.whole, sums.followed)
    )
}

#[cfg(test)]
mod tests {
    use super::{Spans, Sums, says};

    #[test]
    fn each_frame_counts_once_for_the_rule_it_was_recorded_with() {
        let mut spans = Spans::new();
        let mut told: Vec<[Sums; 2]> = Vec::new();
        let mut at = 5_000_000;
        for frame in 0..300u64 {
            let filled = frame % 2 == 1;
            let recorded = if filled { 13_000 } else { 14_000 };
            spans.opens(at, filled);
            spans.opens(at + 10, !filled);
            told.extend(spans.closes(at + recorded, at + recorded + 900));
            at += recorded + 4_000;
        }
        let sums = told.iter().chain([&spans.of]);
        let frames = sums.clone().fold([0, 0], |n, of| [n[0] + of[0].frames, n[1] + of[1].frames]);
        assert_eq!(frames, [150, 150]);
        assert!(told.len() >= 5, "{}", told.len());
        for of in &told[1..] {
            for (sums, lengths) in of.iter().zip([(14.0, 18.0), (13.0, 17.0)]) {
                let (recorded, whole) = lengths;
                let expected = format!("{recorded:.2} ms to record, 0.90 ms to close, {whole:.2} ms until the next");
                assert_eq!(says(sums), format!("{} frames: {expected}", sums.frames));
            }
            assert!((28..=30).contains(&of[0].frames) && of[0].frames.abs_diff(of[1].frames) <= 1);
        }
    }

    #[test]
    fn a_pause_is_no_frame_and_a_wave_nothing_waited_for_has_no_length() {
        let mut spans = Spans::new();
        spans.opens(1_000_000, true);
        let [_, filled] = spans.closes(0, 1_002_000).unwrap();
        assert_eq!(says(&filled), "1 frames: 0.00 ms to record, 2.00 ms to close, 0.00 ms until the next");
        spans.opens(9_000_000, true);
        let [_, filled] = spans.closes(9_001_000, 9_001_500).unwrap();
        assert_eq!((filled.followed, filled.whole, filled.recorded, filled.closed), (0, 0, 1_000, 500));
        assert_eq!(spans.closes(9_002_000, 9_003_000), None, "nothing was open");
    }
}
