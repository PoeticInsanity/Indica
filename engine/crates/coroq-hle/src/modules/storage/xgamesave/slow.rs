// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const SWITCH: &str = "COROQ_SAVE_DISK_STANDS_MS";
pub(super) const BETWEEN: Duration = Duration::from_secs(5);
const LONGEST_MS: u64 = 60_000;

static STANDS: Mutex<Stood> = Mutex::new(Stood { until: None, times: 0 });

struct Stood {
    until: Option<Instant>,
    times: usize,
}

impl Stood {
    fn begins(&mut self, now: Instant, asked: &[Duration]) -> Option<Duration> {
        if self.until.is_some_and(|until| now < until + BETWEEN) {
            return None;
        }
        let stands = *asked.get(self.times % asked.len().max(1))?;
        self.until = Some(now + stands);
        self.times += 1;
        Some(stands)
    }
}

fn each(value: Option<&str>) -> Vec<Duration> {
    let ms = |one: &str| one.trim().parse::<u64>().ok().filter(|ms| *ms != 0);
    let all = value.and_then(|value| value.split(',').map(ms).collect::<Option<Vec<_>>>()).unwrap_or_default();
    all.into_iter().map(|ms| Duration::from_millis(ms.min(LONGEST_MS))).collect()
}

pub(super) fn asked() -> &'static [Duration] {
    static ASKED: LazyLock<Vec<Duration>> = LazyLock::new(|| each(std::env::var(SWITCH).ok().as_deref()));
    &ASKED
}

pub(super) fn begins() {
    if asked().is_empty() {
        return;
    }
    let stands = STANDS.lock().unwrap_or_else(|e| e.into_inner()).begins(Instant::now(), asked());
    if let Some(stands) = stands {
        tracing::warn!(
            ms = stands.as_millis() as u64,
            "game save: from now on the disk of the saves is made to stand, for a trial ({SWITCH}: how long at each save, \
             one after the other)"
        );
    }
}

pub(super) fn wait() {
    if asked().is_empty() {
        return;
    }
    let until = STANDS.lock().unwrap_or_else(|e| e.into_inner()).until;
    if let Some(left) = until.and_then(|until| until.checked_duration_since(Instant::now())) {
        std::thread::sleep(left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn the_disk_stands_only_when_asked_each_time_in_turn_and_not_twice_at_once() {
        for off in [None, Some(""), Some("0"), Some("x"), Some("300,x")] {
            assert_eq!(each(off), [], "{off:?}");
        }
        assert_eq!(each(Some(" 12000 ")), [MS(12_000)]);
        assert_eq!(each(Some("300, 30000,999999999")), [MS(300), MS(30_000), MS(LONGEST_MS)]);
        let (asked, mut now) = ([MS(300), MS(30_000)], Instant::now());
        let mut stood = Stood { until: None, times: 0 };
        assert_eq!(stood.begins(now, &[]), None);
        for stands in [asked[0], asked[1], asked[0]] {
            assert_eq!(stood.begins(now, &asked), Some(stands));
            assert_eq!(stood.until, Some(now + stands));
            assert_eq!(stood.begins(now + stands, &asked), None);
            now += stands + BETWEEN;
        }
    }
}
