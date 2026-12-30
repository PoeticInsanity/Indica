// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

const SWITCH: &str = "COROQ_LONG_SECOND_WORK_MS";
const LONG: Duration = Duration::from_millis(20);
const LAST: &str = "the report handed to the log";

static LONGEST: Mutex<Option<Piece>> = Mutex::new(None);

#[derive(Clone, Copy)]
struct Reading {
    at: Instant,
    ticks: u64,
    ran: u64,
}

impl Reading {
    fn now() -> Reading {
        let ticks = unsafe { core::arch::x86_64::_rdtsc() };
        Reading { at: Instant::now(), ticks, ran: crate::diag::frame_chain::cycles() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Piece {
    name: &'static str,
    took: Duration,
    at_work: f64,
}

impl Piece {
    fn between(name: &'static str, from: Reading, to: Reading) -> Piece {
        let ticks = to.ticks.saturating_sub(from.ticks).max(1) as f64;
        let at_work = (to.ran.saturating_sub(from.ran) as f64 / ticks).min(1.0);
        Piece { name, took: to.at.saturating_duration_since(from.at), at_work }
    }

    fn or_longer(self, other: Option<Piece>) -> Piece {
        other.filter(|other| other.took >= self.took).unwrap_or(self)
    }

    fn told(&self) -> String {
        let ms = self.took.as_secs_f64() * 1e3;
        let worked = ms * self.at_work;
        format!("{}, {ms:.2} ms, {worked:.2} of them at work and {:.2} waiting", self.name, ms - worked)
    }
}

pub(super) struct Pieces {
    began: Reading,
    last: Reading,
    longest: Option<Piece>,
}

impl Pieces {
    pub(super) fn begin() -> Pieces {
        let now = Reading::now();
        Pieces { began: now, last: now, longest: None }
    }

    #[inline]
    pub(super) fn done(&mut self, name: &'static str) {
        self.done_at(name, Reading::now());
    }

    fn done_at(&mut self, name: &'static str, now: Reading) {
        self.longest = Some(Piece::between(name, self.last, now).or_longer(self.longest));
        self.last = now;
    }

    pub(super) fn end(&mut self) -> Duration {
        self.done(LAST);
        let whole = self.last.at.saturating_duration_since(self.began.at);
        if let Some(longest) = self.longest {
            if let Some(line) = line(whole, &longest, least()) {
                tracing::warn!(target: "coroq_gpu::host", "{line}");
            }
            let mut kept = LONGEST.lock().unwrap_or_else(PoisonError::into_inner);
            *kept = Some(longest.or_longer(*kept));
        }
        whole
    }
}

pub(super) fn longest_since_the_last_line() -> String {
    let longest = LONGEST.lock().unwrap_or_else(PoisonError::into_inner).take();
    longest.map_or_else(|| "none".to_owned(), |longest| longest.told())
}

fn least_of(value: Option<&str>) -> Option<Duration> {
    let asked = value.and_then(|value| value.trim().parse().ok()).map_or(LONG, Duration::from_millis);
    (!asked.is_zero()).then_some(asked)
}

fn least() -> Option<Duration> {
    static LEAST: OnceLock<Option<Duration>> = OnceLock::new();
    *LEAST.get_or_init(|| least_of(std::env::var(SWITCH).ok().as_deref()))
}

fn line(whole: Duration, longest: &Piece, least: Option<Duration>) -> Option<String> {
    least.filter(|&least| whole >= least).map(|least| {
        format!(
            "the presenting thread's once-a-second work took {:.1} ms; its longest piece: {} (said from {} ms on, {SWITCH})",
            whole.as_secs_f64() * 1e3,
            longest.told(),
            least.as_millis(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(start: Instant, ms: u64, ran_ms: u64) -> Reading {
        Reading { at: start + Duration::from_millis(ms), ticks: ms * 1_000, ran: ran_ms * 1_000 }
    }

    #[test]
    fn the_longest_piece_is_named_with_what_it_waited() {
        let start = Instant::now();
        let first = reading(start, 0, 0);
        let mut pieces = Pieces { began: first, last: first, longest: None };
        pieces.done_at("one", reading(start, 3, 3));
        pieces.done_at("two", reading(start, 980, 5));
        pieces.done_at("three", reading(start, 984, 9));
        let longest = pieces.longest.expect("a piece");
        assert_eq!((longest.name, longest.took), ("two", Duration::from_millis(977)));
        assert_eq!(longest.told(), "two, 977.00 ms, 2.00 of them at work and 975.00 waiting");
        let said = line(Duration::from_millis(984), &longest, Some(LONG)).expect("a line");
        assert!(said.contains("took 984.0 ms; its longest piece: two, 977.00 ms"), "{said}");
    }

    #[test]
    fn a_short_second_says_nothing_and_the_switch_moves_the_limit() {
        let piece = Piece { name: "one", took: Duration::from_millis(15), at_work: 1.0 };
        let said = |ms: u64, value| line(Duration::from_millis(ms), &piece, least_of(value)).is_some();
        assert_eq!([said(19, None), said(20, None)], [false, true]);
        assert_eq!([said(19, Some("5")), said(4, Some("5")), said(5_000, Some("0"))], [true, false, false]);
        assert_eq!(least_of(Some("what")), Some(LONG));
    }

    #[test]
    fn a_wait_is_told_from_work_on_a_real_thread() {
        let mut pieces = Pieces::begin();
        std::thread::sleep(Duration::from_millis(60));
        pieces.done("asleep");
        let asleep = pieces.longest.take().expect("a piece");
        assert!(asleep.took >= Duration::from_millis(50) && asleep.at_work < 0.2, "{asleep:?}");
        let until = Instant::now() + Duration::from_millis(5);
        while Instant::now() < until {
            std::hint::spin_loop();
        }
        pieces.done("busy");
        assert_eq!(pieces.longest.expect("a piece").name, "busy");
    }
}
