// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

const FOLLOWED: Duration = Duration::from_secs(10);
const AT_ONCE: Duration = Duration::from_secs(1);
const FELT: Duration = Duration::from_millis(50);
const FIRST_PICTURES: u32 = 12;

struct Change {
    begun: Instant,
    stop: Duration,
    over: Option<Instant>,
    at_once: u32,
    later: u32,
    longest: Duration,
    last: Duration,
}

static CHANGE: Mutex<Option<Change>> = Mutex::new(None);
static FOLLOWS: AtomicBool = AtomicBool::new(false);
static FIRST: AtomicU32 = AtomicU32::new(0);

impl Change {
    fn new(begun: Instant) -> Change {
        Change { begun, stop: Duration::ZERO, over: None, at_once: 0, later: 0, longest: Duration::ZERO, last: Duration::ZERO }
    }

    fn presented(&mut self, gap: Duration, now: Instant) -> bool {
        let Some(over) = self.over else {
            self.stop = self.stop.max(gap);
            self.over = (gap > FELT || now.saturating_duration_since(self.begun) >= AT_ONCE).then_some(now);
            return false;
        };
        let since = now.saturating_duration_since(over);
        if gap > FELT {
            if since.saturating_sub(gap) < AT_ONCE {
                self.at_once += 1;
            } else {
                self.later += 1;
                self.longest = self.longest.max(gap);
                self.last = since;
            }
        }
        since >= FOLLOWED
    }

    fn say(&self) {
        let Some(over) = self.over else { return };
        tracing::info!(
            stop_ms = self.stop.as_millis() as u64,
            from_the_reset_ms = over.saturating_duration_since(self.begun).as_millis() as u64,
            gaps_in_the_first_second = self.at_once,
            gaps_after_it = self.later,
            longest_after_it_ms = self.longest.as_millis() as u64,
            last_after_s = format_args!("{:.1}", self.last.as_secs_f32()),
            "upscaler: what the change of mode cost the picture (stop: the present that waited for the title's reset; \
             gaps: the presents more than {} ms apart in the {} s that followed)",
            FELT.as_millis(),
            FOLLOWED.as_secs()
        );
    }
}

fn change() -> std::sync::MutexGuard<'static, Option<Change>> {
    CHANGE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn begins() {
    let before = change().replace(Change::new(Instant::now()));
    FOLLOWS.store(true, Relaxed);
    FIRST.store(FIRST_PICTURES, Relaxed);
    if let Some(before) = before {
        before.say();
    }
}

pub(super) fn under_way() -> bool {
    FOLLOWS.load(Relaxed) && change().as_ref().is_some_and(|change| change.over.is_none())
}

pub(crate) fn one_of_the_first() -> bool {
    FIRST.fetch_update(Relaxed, Relaxed, |left| left.checked_sub(1)).is_ok()
}

pub(crate) fn presented(gap_us: Option<u32>, now: Instant) {
    if !FOLLOWS.load(Relaxed) {
        return;
    }
    let gap = Duration::from_micros(u64::from(gap_us.unwrap_or(0)));
    let mut change = change();
    if change.as_mut().is_none_or(|c| c.presented(gap, now)) {
        FOLLOWS.store(false, Relaxed);
        let ended = change.take();
        drop(change);
        if let Some(ended) = ended {
            ended.say();
        }
    }
}

#[test]
fn a_change_is_told_by_its_stop_and_by_the_gaps_that_follow() {
    let begun = Instant::now();
    let ms = Duration::from_millis;
    let mut change = Change::new(begun);
    let mut now = begun;
    let mut shown = |change: &mut Change, gap: u64| {
        now += ms(gap);
        change.presented(ms(gap), now)
    };
    assert!(!shown(&mut change, 22) && change.over.is_none(), "a picture of before may still come");
    assert!(!shown(&mut change, 1_519));
    for gap in [20, 120, 50, 700, 110, 60] {
        assert!(!shown(&mut change, gap));
    }
    assert_eq!(change.stop, ms(1_519));
    assert_eq!((change.at_once, change.later), (3, 1), "a gap counts where it begins, one of 50 ms is not felt");
    assert_eq!((change.longest, change.last), (ms(60), ms(1_060)));
    for _ in 0..446 {
        assert!(!shown(&mut change, 20));
    }
    assert!(!shown(&mut change, 19));
    assert!(shown(&mut change, 1), "ten seconds after the stop");
    assert_eq!((change.at_once, change.later, change.longest), (3, 1, ms(60)));
}
