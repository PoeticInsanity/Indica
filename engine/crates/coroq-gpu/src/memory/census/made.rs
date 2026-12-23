// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::heap_callers::here;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sort {
    Draws,
    Dispatched,
    NeverDispatched,
}

const UNDER_MS: [u64; 7] = [2, 5, 10, 20, 50, 200, 1000];

#[derive(Clone, Copy)]
struct Tally {
    took: Duration,
    longest: Duration,
    by_time: [(u64, i64); UNDER_MS.len() + 1],
    let_go: (u64, i64),
}

impl Tally {
    const NONE: Tally = Tally {
        took: Duration::ZERO,
        longest: Duration::ZERO,
        by_time: [(0, 0); UNDER_MS.len() + 1],
        let_go: (0, 0),
    };

    fn add(&mut self, left: i64, took: Duration) {
        self.took += took;
        self.longest = self.longest.max(took);
        let (made, bytes) = &mut self.by_time[UNDER_MS.partition_point(|&ms| took >= Duration::from_millis(ms))];
        *made += 1;
        *bytes += left;
    }

    fn text(&self) -> String {
        let made: u64 = self.by_time.iter().map(|&(made, _)| made).sum();
        let left: i64 = self.by_time.iter().map(|&(_, left)| left).sum();
        if made == 0 {
            return "none".to_owned();
        }
        let times: Vec<String> = UNDER_MS
            .iter()
            .map(|ms| format!("under {ms} ms"))
            .chain(["longer".to_owned()])
            .zip(self.by_time)
            .filter(|(_, (made, _))| *made > 0)
            .map(|(time, (made, left))| format!("{made} {time} ({} MB)", left >> 20))
            .collect();
        let let_go = match self.let_go {
            (0, _) => String::new(),
            (gone, back) => format!("; {gone} let go right after gave {} MB back", back >> 20),
        };
        format!(
            "{made} left {} MB ({} KB each), {:.1} ms each, {:.0} ms the longest: {}{let_go}",
            left >> 20,
            left / 1024 / made.cast_signed(),
            self.took.as_secs_f64() * 1e3 / made as f64,
            self.longest.as_secs_f64() * 1e3,
            times.join(", ")
        )
    }
}

static MADE: Mutex<[Tally; 3]> = Mutex::new([Tally::NONE; 3]);

fn made() -> MutexGuard<'static, [Tally; 3]> {
    MADE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) struct Before(Option<(i64, Instant)>);

pub(crate) fn before() -> Before {
    Before((super::mode() == super::Mode::Full).then(|| (here(), Instant::now())))
}

impl Before {
    pub(crate) fn made(self, sort: impl FnOnce() -> Sort) {
        let Some((before, began)) = self.0 else { return };
        let (left, took) = (here() - before, began.elapsed());
        made()[sort() as usize].add(left, took);
    }

    pub(crate) fn let_go(self, sort: impl FnOnce() -> Sort) {
        let Some((before, _)) = self.0 else { return };
        let back = before - here();
        let (gone, bytes) = &mut made()[sort() as usize].let_go;
        *gone += 1;
        *bytes += back;
    }
}

pub(super) fn line() {
    let made = *made();
    let told = |sort: Sort| made[sort as usize].text();
    tracing::info!(
        "memory owners: what making a pipeline left in the driver's and Direct3D's blocks on the system's heaps, in \
         the thread that made it, and the time it took; for draws: {}; compute ones an earlier run dispatched: {}; \
         compute ones no run dispatched: {}",
        told(Sort::Draws),
        told(Sort::Dispatched),
        told(Sort::NeverDispatched),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_making_left_and_its_time_are_told_by_the_sort_of_pipeline() {
        let left = |mb: i64| Before(Some((here() - (mb << 20), Instant::now())));
        left(3).made(|| Sort::NeverDispatched);
        left(1).made(|| Sort::NeverDispatched);
        Before(None).made(|| unreachable!("nothing is asked without the census"));
        left(-5).let_go(|| Sort::NeverDispatched);
        Before(None).let_go(|| unreachable!("nor here"));
        let made = *made();
        let sums = |sort: Sort| {
            made[sort as usize].by_time.iter().fold((0, 0), |(made, left), more| (made + more.0, left + more.1))
        };
        assert_eq!(sums(Sort::NeverDispatched), (2, 4 << 20));
        assert_eq!(made[Sort::NeverDispatched as usize].let_go, (1, 5 << 20));
        assert_eq!(made[Sort::Dispatched as usize].text(), "none");
    }

    #[test]
    fn the_makings_are_counted_by_the_time_they_took() {
        let mut tally = Tally::NONE;
        let makings = [(1, 0), (1, 1_999), (2, 2_000), (4, 19_999), (8, 999_999), (16, 1_000_000), (0, 3_000_000)];
        for (left_mb, us) in makings {
            tally.add(left_mb << 20, Duration::from_micros(us));
        }
        let told = "7 left 32 MB (4681 KB each), 717.7 ms each, 3000 ms the longest: 2 under 2 ms (2 MB), 1 under \
                    5 ms (2 MB), 1 under 20 ms (4 MB), 1 under 1000 ms (8 MB), 2 longer (16 MB)";
        assert_eq!(tally.text(), told);
        tally.let_go = (3, 7 << 20);
        assert_eq!(tally.text(), format!("{told}; 3 let go right after gave 7 MB back"));
    }
}
