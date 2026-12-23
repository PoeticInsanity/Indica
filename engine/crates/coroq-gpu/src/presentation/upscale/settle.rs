// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

const SETTLE_MS: u64 = 1_200;
const MOST_MS: u64 = 10_000;

pub(super) type Choice = [u64; 2];

fn settle_of(value: Option<&str>) -> Duration {
    Duration::from_millis(value.and_then(|v| v.trim().parse().ok()).unwrap_or(SETTLE_MS).min(MOST_MS))
}

fn settle() -> Duration {
    static SETTLE: OnceLock<Duration> = OnceLock::new();
    *SETTLE.get_or_init(|| {
        let settle = settle_of(std::env::var("COROQ_UPSCALER_SETTLE_MS").ok().as_deref());
        tracing::info!(
            ms = settle.as_millis() as u64,
            "upscaler: the title makes its targets again once the choice has stayed the same this long, so that a walk \
             through the modes asks for it once; a change with none just before it does not wait while the card has \
             room for what the new targets add to the old ones, or for both while the old ones are held \
             (COROQ_UPSCALER_SETTLE_MS, 0 never waits)"
        );
        settle
    })
}

#[derive(Clone, Copy)]
struct Asked {
    choice: Choice,
    since: Instant,
    alone: bool,
}

struct Settling {
    asked: Option<Asked>,
    moved: Option<Instant>,
}

impl Settling {
    const fn new() -> Self {
        Self { asked: None, moved: None }
    }

    fn due(&mut self, choice: Choice, now: Instant, settle: Duration, room: impl FnOnce() -> bool) -> bool {
        let past = |at: Instant| now.saturating_duration_since(at) >= settle;
        let asked = self.asked.filter(|asked| asked.choice == choice).unwrap_or_else(|| {
            let alone = self.moved.is_none_or(past);
            self.moved = Some(now);
            Asked { choice, since: now, alone }
        });
        self.asked = Some(asked);
        past(asked.since) || (asked.alone && room())
    }

    fn rebuilt(&mut self, now: Instant) {
        *self = Self { asked: None, moved: Some(now) };
    }
}

static SETTLING: Mutex<Settling> = Mutex::new(Settling::new());

fn settling() -> MutexGuard<'static, Settling> {
    SETTLING.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn due(choice: Choice, room: impl FnOnce() -> bool) -> bool {
    settling().due(choice, Instant::now(), settle(), room)
}

pub(super) fn idle() {
    settling().asked = None;
}

pub(super) fn rebuilt() {
    settling().rebuilt(Instant::now());
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME_MS: u64 = 25;
    const OWN: Choice = [0, 0];

    fn rebuilds(changes: &[(u64, Choice)], settle: Duration, room: impl Fn(u64) -> bool) -> Vec<(u64, Choice)> {
        let start = Instant::now();
        let mut settling = Settling::new();
        let (mut taken, mut asked, mut made) = (OWN, OWN, Vec::new());
        for ms in (0..10_000).step_by(FRAME_MS as usize) {
            if let Some(&(_, choice)) = changes.iter().find(|c| c.0 == ms) {
                asked = choice;
            }
            let now = start + Duration::from_millis(ms);
            if asked == taken {
                settling.asked = None;
            } else if settling.due(asked, now, settle, || room(ms)) {
                taken = asked;
                settling.rebuilt(now);
                made.push((ms, asked));
            }
        }
        made
    }

    #[test]
    fn a_walk_through_the_modes_rebuilds_once_after_the_last_step() {
        let settle = settle_of(None);
        assert_eq!(settle, Duration::from_millis(1_200));
        let walk = [(0, [1, 1]), (500, [1, 2]), (1_500, [1, 3]), (2_000, [1, 4])];
        assert_eq!(rebuilds(&walk, settle, |_| false), [(3_200, [1, 4])]);
        assert_eq!(rebuilds(&walk, settle, |_| true), [(0, [1, 1]), (3_200, [1, 4])]);
        assert_eq!(rebuilds(&walk, settle_of(Some("0")), |_| false), walk);
    }

    #[test]
    fn a_change_alone_waits_only_when_the_card_is_short_of_room() {
        let settle = settle_of(None);
        let apart = [(0, [1, 1]), (3_000, [2, 1]), (6_000, [3, 1])];
        assert_eq!(rebuilds(&apart, settle, |_| true), apart);
        assert_eq!(rebuilds(&apart, settle, |_| false), [(1_200, [1, 1]), (4_200, [2, 1]), (7_200, [3, 1])]);
        assert_eq!(rebuilds(&[(0, [1, 1])], settle, |ms| ms >= 300), [(300, [1, 1])]);
    }

    #[test]
    fn a_choice_taken_back_rebuilds_nothing_and_waits_anew_the_next_time() {
        let settle = settle_of(None);
        let back = [(0, [1, 1]), (800, OWN), (5_000, [1, 1])];
        assert_eq!(rebuilds(&back, settle, |_| false), [(6_200, [1, 1])]);
    }

    #[test]
    fn the_wait_is_read_in_milliseconds_and_held_to_ten_seconds() {
        assert_eq!(settle_of(Some(" 400 ")), Duration::from_millis(400));
        assert_eq!(settle_of(Some("long")), Duration::from_millis(SETTLE_MS));
        assert_eq!(settle_of(Some("600000")), Duration::from_millis(MOST_MS));
    }
}
