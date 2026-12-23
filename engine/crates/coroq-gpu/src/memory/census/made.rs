// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicI64, Ordering::Relaxed};

use super::heap_callers::here;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sort {
    Draws,
    Dispatched,
    NeverDispatched,
}

static MADE: [[AtomicI64; 2]; 3] = [const { [const { AtomicI64::new(0) }; 2] }; 3];

pub(crate) struct Before(Option<i64>);

pub(crate) fn before() -> Before {
    Before((super::mode() == super::Mode::Full).then(here))
}

impl Before {
    pub(crate) fn made(self, sort: impl FnOnce() -> Sort) {
        let Some(before) = self.0 else { return };
        let left = here() - before;
        let made = &MADE[sort() as usize];
        made[0].fetch_add(left, Relaxed);
        made[1].fetch_add(1, Relaxed);
    }
}

fn told(sort: Sort) -> String {
    let [bytes, made] = MADE[sort as usize].each_ref().map(|n| n.load(Relaxed));
    format!("{} MB for {made} ({} KB each)", bytes >> 20, bytes / 1024 / made.max(1))
}

pub(super) fn line() {
    tracing::info!(
        "memory owners: what making a pipeline left in the driver's and Direct3D's blocks on the system's heaps, in \
         the thread that made it, those let go afterwards counted too: for draws {}, compute ones an earlier run \
         dispatched {}, compute ones no run dispatched {}",
        told(Sort::Draws),
        told(Sort::Dispatched),
        told(Sort::NeverDispatched),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_making_left_is_told_by_the_sort_of_pipeline() {
        Before(Some(here() - (3 << 20))).made(|| Sort::NeverDispatched);
        Before(Some(here() - (1 << 20))).made(|| Sort::NeverDispatched);
        Before(None).made(|| unreachable!("nothing is asked without the census"));
        assert_eq!(told(Sort::NeverDispatched), "4 MB for 2 (2048 KB each)");
        assert_eq!(told(Sort::Dispatched), "0 MB for 0 (0 KB each)");
    }
}
