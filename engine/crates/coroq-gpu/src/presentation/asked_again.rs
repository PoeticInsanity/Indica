// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::time::{Duration, Instant};

const FIRST_MS: u64 = 5_000;
const LONGEST: Duration = Duration::from_secs(300);

fn first_by(value: Option<&str>) -> Option<Duration> {
    let ms = value.and_then(|v| v.trim().parse().ok()).unwrap_or(FIRST_MS);
    (ms > 0).then(|| Duration::from_millis(ms))
}

fn first() -> Option<Duration> {
    static FIRST: OnceLock<Option<Duration>> = OnceLock::new();
    *FIRST.get_or_init(|| {
        let first = first_by(std::env::var("COROQ_REFUSED_AGAIN_MS").ok().as_deref());
        tracing::info!(
            first_ms = first.map_or(0, |first| first.as_millis() as u64),
            "upscaler and frame generation: what could not be made is {} (COROQ_REFUSED_AGAIN_MS)",
            if first.is_some() {
                "asked for again by itself, after a wait that doubles at each refusal, five minutes at most"
            } else {
                "given up for the run"
            }
        );
        first
    })
}

pub(crate) fn on() -> bool {
    first().is_some()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rest {
    times: u32,
    until: Option<Instant>,
}

impl Rest {
    pub(crate) fn after(before: Option<Rest>, now: Instant) -> Rest {
        Rest::with(first(), before, now)
    }

    fn with(first: Option<Duration>, before: Option<Rest>, now: Instant) -> Rest {
        if let Some(rest) = before.filter(|rest| !rest.over(now)) {
            return rest;
        }
        let times = before.map_or(0, |rest| rest.times);
        let wait = first.map(|first| first.saturating_mul(1 << times.min(16)).min(LONGEST));
        Rest { times: times + 1, until: wait.map(|wait| now + wait) }
    }

    pub(crate) fn over(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| now >= until)
    }

    pub(crate) fn times(&self) -> u32 {
        self.times
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_asked_again_after_waits_that_grow_to_five_minutes() {
        let start = Instant::now();
        let (mut now, mut rest, mut waits) = (start, None, Vec::new());
        for _ in 0..9 {
            let next = Rest::with(first_by(None), rest, now);
            let wait = (1..).find(|&s| next.over(now + Duration::from_secs(s))).expect("an end");
            assert!(!next.over(now) && !next.over(now + Duration::from_secs(wait - 1)));
            assert_eq!(Rest::with(first_by(None), Some(next), now), next, "refused twice at once is refused once");
            now += Duration::from_secs(wait);
            waits.push(wait);
            rest = Some(next);
        }
        assert_eq!(waits, [5, 10, 20, 40, 80, 160, 300, 300, 300]);
        assert_eq!(rest.map(|rest| rest.times()), Some(9));
    }

    #[test]
    fn a_zero_gives_up_for_the_run() {
        assert_eq!([None, Some(" 200 "), Some("no"), Some("0")].map(first_by), [Some(5_000), Some(200), Some(5_000), None].map(|ms| ms.map(Duration::from_millis)));
        let now = Instant::now();
        let rest = Rest::with(first_by(Some("0")), None, now);
        assert!(!rest.over(now + Duration::from_secs(86_400)));
    }
}
