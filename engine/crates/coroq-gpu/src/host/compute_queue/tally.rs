// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::submission::queue::host_queues::{
    COMPUTE, GRAPHICS, WAIT_REASONS, WHY_FETCH, WHY_SEND, WHY_SETUP, WHY_SHARED, WHY_STRUCTURES, WHY_TITLE, WHY_UNTOLD,
};

const WAITS: [(usize, &str); WAIT_REASONS] = [
    (WHY_TITLE, "the title's fences"),
    (WHY_SHARED, "a texture, range or copy both name"),
    (WHY_STRUCTURES, "ray-tracing structures"),
    (WHY_SEND, "the layer's sends"),
    (WHY_UNTOLD, "could not tell"),
    (WHY_SETUP, "a list's wait for earlier work"),
    (WHY_FETCH, "a fetch"),
];

struct Counts {
    submissions: [AtomicU64; 2],
    calls: [AtomicU64; 2],
    signals: [AtomicU64; 2],
    waits: [[AtomicU64; WAIT_REASONS]; 2],
    lists: [AtomicU64; 2],
    crossings: AtomicU64,
}

impl Counts {
    const fn new() -> Self {
        Self {
            submissions: [const { AtomicU64::new(0) }; 2],
            calls: [const { AtomicU64::new(0) }; 2],
            signals: [const { AtomicU64::new(0) }; 2],
            waits: [const { [const { AtomicU64::new(0) }; WAIT_REASONS] }; 2],
            lists: [const { AtomicU64::new(0) }; 2],
            crossings: AtomicU64::new(0),
        }
    }

    fn text(&self, frames: f64) -> String {
        let per = |c: &AtomicU64| c.swap(0, Relaxed) as f64 / frames;
        let submissions = self.submissions.each_ref().map(per);
        let calls = self.calls.each_ref().map(per);
        let signals = self.signals.each_ref().map(per);
        let waits = self.waits.each_ref().map(|queue| queue.each_ref().map(per));
        let [bridged, native] = self.lists.each_ref().map(per);
        let crossings = per(&self.crossings);
        let between = waits.iter().flatten().sum::<f64>();
        let sent = format!(
            "{:.1} calls to run lists ({:.1} on graphics, {:.1} on compute, {crossings:.1} on the bridge between them), \
             {:.1} signals of the queues' own fences, {between:.1} waits between the two; submissions of lists: {:.1} to \
             graphics, {:.1} to compute",
            calls.iter().sum::<f64>() + crossings,
            calls[GRAPHICS],
            calls[COMPUTE],
            signals.iter().sum::<f64>(),
            submissions[GRAPHICS],
            submissions[COMPUTE],
        );
        if submissions[COMPUTE] == 0.0 {
            return sent;
        }
        let why = |queue: usize| {
            let told = WAITS.iter().map(|&(at, name)| (name, waits[queue][at])).filter(|(_, n)| *n > 0.0);
            let told: Vec<String> = told.map(|(name, n)| format!("{name} {n:.2}")).collect();
            if told.is_empty() { "none".to_owned() } else { told.join(", ") }
        };
        format!(
            "{sent}; lists on the compute queue {native:.1}, through the bridge {bridged:.1} (two signals and two waits a \
             group); compute waits for graphics {:.2} ({}); graphics waits for compute {:.2} ({})",
            waits[COMPUTE].iter().sum::<f64>(),
            why(COMPUTE),
            waits[GRAPHICS].iter().sum::<f64>(),
            why(GRAPHICS),
        )
    }
}

static COUNTS: Counts = Counts::new();
static SINCE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn submitted(queue: usize) {
    COUNTS.submissions[queue].fetch_add(1, Relaxed);
}

pub(crate) fn waited(queue: usize, why: usize) {
    COUNTS.waits[queue][why].fetch_add(1, Relaxed);
}

pub(crate) fn called(queue: usize) {
    COUNTS.calls[queue].fetch_add(1, Relaxed);
}

pub(crate) fn signalled(queue: usize) {
    COUNTS.signals[queue].fetch_add(1, Relaxed);
}

pub(crate) fn sent(native: bool, lists: usize) {
    COUNTS.lists[usize::from(native)].fetch_add(lists as u64, Relaxed);
    if native { called(COMPUTE) } else { _ = COUNTS.crossings.fetch_add(1, Relaxed) }
}

pub(crate) fn line() {
    let now = crate::submission::frame::current();
    let frames = now.saturating_sub(SINCE.swap(now, Relaxed)).max(1);
    tracing::info!(target: "coroq_gpu::host", "the host queues per frame over {frames} frames: {}", COUNTS.text(frames as f64));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reason_has_its_place() {
        let mut places = WAITS.map(|(at, _)| at);
        places.sort_unstable();
        assert_eq!(places, std::array::from_fn(|at| at));
    }

    #[test]
    fn the_line_says_what_was_counted_and_starts_again() {
        let counts = Counts::new();
        counts.submissions[GRAPHICS].fetch_add(18, Relaxed);
        counts.calls[GRAPHICS].fetch_add(20, Relaxed);
        counts.signals[GRAPHICS].fetch_add(18, Relaxed);
        assert_eq!(
            counts.text(2.0),
            "10.0 calls to run lists (10.0 on graphics, 0.0 on compute, 0.0 on the bridge between them), 9.0 signals of the \
             queues' own fences, 0.0 waits between the two; submissions of lists: 9.0 to graphics, 0.0 to compute"
        );
        counts.submissions[COMPUTE].fetch_add(8, Relaxed);
        counts.calls[COMPUTE].fetch_add(10, Relaxed);
        counts.crossings.fetch_add(2, Relaxed);
        counts.lists[1].fetch_add(12, Relaxed);
        counts.waits[COMPUTE][WHY_TITLE].fetch_add(4, Relaxed);
        let text = counts.text(2.0);
        assert!(text.starts_with("6.0 calls to run lists (0.0 on graphics, 5.0 on compute, 1.0 on the bridge"), "{text}");
        assert!(text.contains("2.0 waits between the two; submissions of lists: 0.0 to graphics, 4.0 to compute; lists on the compute queue 6.0"), "{text}");
        assert!(text.contains("compute waits for graphics 2.00 (the title's fences 2.00); graphics waits for compute 0.00 (none)"), "{text}");
        assert!(counts.text(1.0).starts_with("0.0 calls to run lists"), "every count starts again");
    }
}
