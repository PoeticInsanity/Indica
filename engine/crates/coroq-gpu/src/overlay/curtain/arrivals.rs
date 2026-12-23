// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

const SECOND: Duration = Duration::from_secs(1);
const FEW: u64 = 4;

pub(super) struct Arrivals {
    from: (Instant, u64),
    last: u64,
    most: u64,
}

impl Arrivals {
    pub(super) fn from(now: Instant, rehydrated: u64) -> Self {
        Arrivals { from: (now, rehydrated), last: 0, most: 0 }
    }

    pub(super) fn follow(&mut self, now: Instant, rehydrated: u64) {
        let passed = now.saturating_duration_since(self.from.0);
        if passed < SECOND {
            return;
        }
        let came = rehydrated.saturating_sub(self.from.1);
        self.last = (came as f64 / passed.as_secs_f64()).ceil() as u64;
        self.most = self.most.max(self.last);
        self.from = (now, rehydrated);
    }

    pub(super) fn are_few(&self) -> bool {
        self.last * FEW <= self.most
    }

    pub(super) fn last(&self) -> u64 {
        self.last
    }

    pub(super) fn most(&self) -> u64 {
        self.most
    }
}
