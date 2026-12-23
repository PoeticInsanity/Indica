// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use super::rules::AMD;

const LONG_US: u64 = 8_000;
const PRESENTS: u32 = 240;
const LONG_ONES: u32 = PRESENTS / 4 * 3;

#[derive(Debug, Default)]
struct Watch {
    presents: u32,
    long: u32,
    held_us: u64,
}

impl Watch {
    fn present(&mut self, us: u64) -> Option<u32> {
        self.presents += 1;
        if us >= LONG_US {
            self.long += 1;
            self.held_us += us;
        }
        if self.presents < PRESENTS {
            return None;
        }
        let seen = std::mem::take(self);
        Some(if seen.long < LONG_ONES { 0 } else { (seen.held_us / u64::from(seen.long)) as u32 })
    }
}

static WATCH: Mutex<Watch> = Mutex::new(Watch { presents: 0, long: 0, held_us: 0 });
static HELD_US: AtomicU32 = AtomicU32::new(0);

pub(crate) fn presented(us: u64, free: bool) {
    if crate::host::vendor() != AMD {
        return;
    }
    let mut watch = WATCH.lock().unwrap_or_else(PoisonError::into_inner);
    let held_us = if free && super::last_accepted() != Some(true) {
        let Some(held_us) = watch.present(us) else { return };
        held_us
    } else {
        *watch = Watch::default();
        0
    };
    let before = HELD_US.swap(held_us, Relaxed);
    if before == 0 && held_us != 0 {
        tracing::info!(
            "AMD: the driver holds the game {:.1} ms in each Present; its own Anti-Lag may be on in AMD Software. \
             Anti-Lag 2, in the game's menu, takes its place and waits before the game's update instead",
            f64::from(held_us) / 1000.0
        );
    } else if before != 0 && held_us == 0 {
        tracing::info!("AMD: the driver no longer holds the game in Present");
    }
}

pub fn driver_hold_ms() -> Option<u32> {
    let us = HELD_US.load(Relaxed);
    (us != 0).then(|| (us + 500) / 1000)
}

#[test]
fn a_driver_that_holds_most_presents_is_told_from_a_few_long_ones() {
    let mut watch = Watch::default();
    let mut course = |of: &dyn Fn(u32) -> u64| (0..PRESENTS).filter_map(|n| watch.present(of(n))).collect::<Vec<_>>();
    assert_eq!(course(&|_| 400), [0], "a Present that waits for nothing");
    assert_eq!(course(&|_| 19_500), [19_500], "held at each picture");
    assert_eq!(course(&|n| if n % 5 == 0 { 300 } else { 18_000 }), [18_000]);
    assert_eq!(course(&|n| if n % 3 == 0 { 300 } else { 18_000 }), [0], "two in three");
    assert_eq!(course(&|n| if n % 40 == 0 { 90_000 } else { 400 }), [0], "a few long ones");
    assert_eq!(course(&|_| LONG_US - 1), [0]);
}
