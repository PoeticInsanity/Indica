// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::PresentQueue;
use crate::host::try_snapshot;

#[derive(Default)]
pub(super) struct Reached {
    finished: AtomicU64,
    copied: AtomicU64,
    generated: AtomicU64,
}

impl Reached {
    pub(super) fn finishes(&self, done: u64) {
        if done != u64::MAX {
            self.finished.fetch_max(done, Relaxed);
        }
    }

    pub(super) fn takes(&self, sent: u64, generated: bool) {
        if generated { &self.generated } else { &self.copied }.store(sent, Relaxed);
    }
}

impl PresentQueue {
    pub(in crate::host) fn last_sent(&self) -> u64 {
        self.reached.copied.load(Relaxed).max(self.reached.generated.load(Relaxed))
    }

    fn stood(&self) -> String {
        self.completed();
        let [finished, copied, generated] =
            [&self.reached.finished, &self.reached.copied, &self.reached.generated].map(|value| value.load(Relaxed));
        said(try_snapshot(&self.sent, |sent| *sent), finished, copied, generated)
    }
}

pub(in crate::host) fn stood() -> String {
    super::swap_chain_queue().map_or_else(
        || "there is none, the pictures go to the window from the graphics queue".to_owned(),
        PresentQueue::stood,
    )
}

fn said(sent: Option<u64>, finished: u64, copied: u64, generated: u64) -> String {
    let given = sent.map_or_else(|| "a thread is giving it a work".to_owned(), |sent| format!("last number set {sent}"));
    let last = |value: u64| match value {
        0 => "none".to_owned(),
        value if value <= finished => format!("{value}, seen finished"),
        value => format!("{value}, not seen finished"),
    };
    format!(
        "{given}, last seen finished {finished}; last copy to the window: {}; last picture of frame generation: {}",
        last(copied),
        last(generated)
    )
}

#[cfg(test)]
mod tests {
    use super::said;

    #[test]
    fn a_picture_that_was_not_seen_to_reach_the_window_is_named() {
        assert_eq!(
            said(Some(37_423), 37_421, 37_423, 36_990),
            "last number set 37423, last seen finished 37421; last copy to the window: 37423, not seen finished; last picture of \
             frame generation: 36990, seen finished"
        );
        assert_eq!(
            said(None, 0, 0, 1),
            "a thread is giving it a work, last seen finished 0; last copy to the window: none; last picture of frame generation: 1, \
             not seen finished"
        );
    }
}
