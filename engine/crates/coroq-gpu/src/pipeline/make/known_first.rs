// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::{FINISHED, HOLD, LISTED_QUEUED, WAITING, drawn, one_must_be_waited_for, slow, warm_skip};

const SWITCH: &str = "COROQ_KNOWN_BEFORE_WORLD";
const MOST: Duration = Duration::from_secs(20);
const LONGEST_ASKED: f64 = 120.0;
const SLOW_ONES_THAT_TELL: u64 = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Asked {
    most: Duration,
    slow_ones: u64,
}

fn asked(value: Option<&str>) -> Option<Asked> {
    let value = value?.trim();
    if value.eq_ignore_ascii_case("slow") {
        return Some(Asked { most: MOST, slow_ones: SLOW_ONES_THAT_TELL });
    }
    let most = match value.parse::<f64>().ok()? {
        1.0 => MOST,
        seconds if seconds > 1.0 => Duration::from_secs_f64(seconds.min(LONGEST_ASKED)),
        _ => return None,
    };
    Some(Asked { most, slow_ones: 0 })
}

fn in_play() -> Option<Asked> {
    static ASKED: OnceLock<Option<Asked>> = OnceLock::new();
    *ASKED.get_or_init(|| asked(std::env::var(SWITCH).ok().as_deref()))
}

fn slow_so_far() -> u64 {
    slow::THIS_RUN.load(Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug)]
struct Queued {
    known: u64,
    others_made_at: u64,
    alone_since: Option<Instant>,
}

impl Queued {
    fn may_be_left(&mut self, most: Duration, finished: u64, now: Instant) -> bool {
        if finished < self.others_made_at {
            return false;
        }
        now.saturating_duration_since(*self.alone_since.get_or_insert(now)) >= most
    }
}

pub(super) struct Wait {
    asked: Option<Asked>,
    began: Instant,
    queued: Option<Queued>,
}

impl Wait {
    pub(super) fn begin() -> Wait {
        Wait { asked: in_play(), began: Instant::now(), queued: None }
    }

    pub(super) fn for_the_list(&mut self) -> bool {
        let Some(Asked { most, slow_ones }) = self.asked.filter(|_| HOLD.load(Ordering::SeqCst)) else { return false };
        let slow = slow_so_far();
        if slow < slow_ones {
            return false;
        }
        if !LISTED_QUEUED.load(Ordering::SeqCst) {
            return self.began.elapsed() < most;
        }
        if HOLD.swap(false, Ordering::SeqCst) {
            let [finished, others] = [&FINISHED, &WAITING].map(|n| n.load(Ordering::Relaxed));
            warm_skip::hold_ended(finished);
            drawn::queue_after_hold();
            let known = WAITING.load(Ordering::Relaxed).saturating_sub(others);
            self.queued = Some(Queued { known, others_made_at: finished + others, alone_since: None });
            tracing::info!(
                others,
                known,
                slow,
                most_s = most.as_secs_f64(),
                "pipelines: the world is asked for before the menu's hold is over: those drawn in earlier runs are made \
                 now, and the render phases wait for them, this long at most once the others are made ({SWITCH}=1, or a \
                 number of seconds; =slow: only once {SLOW_ONES_THAT_TELL} took a second or more; unset: they are queued \
                 once the hold is over, in the world)"
            );
        }
        false
    }

    pub(super) fn may_leave_the_known(&mut self) -> bool {
        let (Some(asked), Some(queued)) = (self.asked, self.queued.as_mut()) else { return false };
        queued.may_be_left(asked.most, FINISHED.load(Ordering::Relaxed), Instant::now()) && !one_must_be_waited_for()
    }

    pub(super) fn ended(&self, left: u64) {
        if let Some(Queued { known, alone_since, .. }) = self.queued {
            tracing::info!(
                known,
                left,
                alone_ms = alone_since.map_or(0, |since| since.elapsed().as_millis() as u64),
                "pipelines: the render phases' wait for those drawn in earlier runs is over ({SWITCH})"
            );
        } else if self.asked.is_some_and(|a| slow_so_far() < a.slow_ones) && HOLD.load(Ordering::SeqCst) {
            tracing::info!(
                slow = slow_so_far(),
                "pipelines: the world begins without those drawn in earlier runs, too few took a second or more to wait for \
                 them ({SWITCH}=slow: {SLOW_ONES_THAT_TELL})"
            );
        }
    }
}

#[cfg(test)]
mod tests;
