// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::super::stuck;
use crate::host::present_queue::halfway;
use crate::host::queue_trail::{self, Awaited};
use crate::host::now_us;

pub(super) const LONG: Duration = Duration::from_millis(100);
const TOLD_MOST: u32 = 20;

static PENDING: AtomicBool = AtomicBool::new(false);
static LATE: Mutex<Option<Late>> = Mutex::new(None);
static WAITS_TOLD: AtomicU32 = AtomicU32::new(0);
static OVERDUE_TOLD: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum By {
    Gate,
    Queue(Awaited),
    Unknown,
}

pub(super) struct Late {
    pub(super) mark: u64,
    pub(super) from: Instant,
    pub(super) held: String,
    pub(super) by: By,
    pub(super) took: Option<Duration>,
}

fn late() -> MutexGuard<'static, Option<Late>> {
    LATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn ms(of: Duration) -> f64 {
    of.as_secs_f64() * 1e3
}

impl Late {
    fn who(&self) -> String {
        let known = match self.by {
            By::Gate => Some("our own thread coroq-present-gate opens it".to_owned()),
            By::Queue(awaited) => Some(queue_trail::said(awaited)),
            By::Unknown => None,
        };
        known.unwrap_or_else(|| "who lets it go is not known".to_owned())
    }

    pub(super) fn went_on(&self, who: &str) -> String {
        let waited = match self.took {
            Some(took) => format!("an image waited {:.1} ms for an older one, held by {}", ms(took), self.held),
            None => format!("the older image is done, seen {:.1} ms after the wait began", ms(self.from.elapsed())),
        };
        format!("room before Present: {waited}: {who}")
    }

    pub(super) fn overdue(&self, let_go: u32, who: &str) -> String {
        format!(
            "room before Present: after {:.1} ms the older image is still held by {}: {who}; {let_go} held images let go \
             before their time",
            ms(self.from.elapsed()),
            self.held,
        )
    }
}

fn tell(told: &AtomicU32, line: impl FnOnce() -> String) {
    if told.fetch_add(1, Relaxed) < TOLD_MOST {
        tracing::warn!(target: "coroq_gpu::host", "{}", line());
    }
}

pub(super) fn begins(mark: u64, from: Instant) {
    let (held, by) = match stuck::held_by() {
        Some((held, (fence, value))) => {
            let since = now_us().saturating_sub(from.elapsed().as_micros() as u64);
            let held = if held.is_empty() { "its own last list".to_owned() } else { held };
            let by = if halfway::holds_by(&fence) {
                By::Gate
            } else {
                queue_trail::awaits(&fence, value, since).map_or(By::Unknown, By::Queue)
            };
            (held, by)
        }
        None => ("what is not known".to_owned(), By::Unknown),
    };
    *late() = Some(Late { mark, from, held, by, took: None });
    PENDING.store(true, Relaxed);
}

pub(super) fn ends(let_go: Option<u32>) {
    let mut late = late();
    let Some(late) = late.as_mut() else { return };
    match let_go {
        Some(let_go) => tell(&OVERDUE_TOLD, || late.overdue(let_go, &late.who())),
        None => late.took = Some(late.from.elapsed()),
    }
}

pub(super) fn went_on(reached: u64) {
    if !PENDING.load(Relaxed) {
        return;
    }
    let gone = late().take_if(|late| reached >= late.mark);
    if let Some(late) = gone {
        PENDING.store(false, Relaxed);
        let told = if late.took.is_some() { &WAITS_TOLD } else { &OVERDUE_TOLD };
        tell(told, || late.went_on(&late.who()));
    }
}

#[cfg(test)]
pub(super) fn who_for_test() -> Option<String> {
    late().as_ref().map(Late::who)
}
