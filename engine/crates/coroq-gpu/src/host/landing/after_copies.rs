// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::host::Host;
use crate::host::copy_queue::CopiesSent;

const AT_MOST: Duration = Duration::from_secs(2);
const BETWEEN_LOOKS: Duration = Duration::from_micros(50);
const SAID_AT_MOST: u64 = 8;

static LOOKED_AT: AtomicU64 = AtomicU64::new(0);
static WAITS: AtomicU64 = AtomicU64::new(0);
static WAITED_US: AtomicU64 = AtomicU64::new(0);
static GIVEN_UP: AtomicU64 = AtomicU64::new(0);

fn asked(value: Option<&str>) -> bool {
    value.is_none_or(|value| value.trim() != "0")
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var("COROQ_FENCES_AFTER_COPIES").ok().as_deref());
        tracing::info!(
            on,
            "the title's fences where the card copies its graphics heap: {} (COROQ_FENCES_AFTER_COPIES=0: as soon as the \
             submission before it is over)",
            if on {
                "one is written once the copies of the submissions before it are seen to be over"
            } else {
                "written without a look at the copies"
            }
        );
        on
    })
}

fn until(over: impl Fn() -> bool, most: Duration) -> bool {
    let began = Instant::now();
    while !over() {
        if began.elapsed() >= most {
            return false;
        }
        std::thread::sleep(BETWEEN_LOOKS);
    }
    true
}

pub(crate) fn told() -> [u64; 4] {
    [&LOOKED_AT, &WAITS, &WAITED_US, &GIVEN_UP].map(|count| count.swap(0, Relaxed))
}

impl Host {
    pub(crate) fn after_copies(&self, behind: impl Iterator<Item = CopiesSent>) {
        let Some(last) = behind.reduce(CopiesSent::later) else { return };
        if !crate::memory::fed_heap::fetched_by_the_card() || !on() {
            return;
        }
        LOOKED_AT.fetch_add(1, Relaxed);
        if self.copies_over(last) {
            return;
        }
        let began = Instant::now();
        let over = until(|| self.copies_over(last), AT_MOST);
        let waited = began.elapsed().as_micros() as u64;
        WAITED_US.fetch_add(waited, Relaxed);
        GIVEN_UP.fetch_add(u64::from(!over), Relaxed);
        static SAID: AtomicU64 = AtomicU64::new(0);
        WAITS.fetch_add(1, Relaxed);
        if SAID.fetch_add(1, Relaxed) < SAID_AT_MOST {
            tracing::warn!(
                waited_us = waited,
                over,
                "the title's fences: a submission was over before the copies it reads; the title's fence waited for them \
                 (COROQ_FENCES_AFTER_COPIES)"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fence_waits_for_the_copies_and_never_for_ever() {
        assert_eq!([None, Some(""), Some("1"), Some(" 0 ")].map(asked), [true, true, true, false]);
        let looks = AtomicU64::new(0);
        assert!(until(|| looks.fetch_add(1, Relaxed) == 3, Duration::from_secs(20)));
        assert_eq!(looks.load(Relaxed), 4);
        assert!(until(|| true, Duration::ZERO) && !until(|| false, Duration::from_millis(1)));
    }
}
