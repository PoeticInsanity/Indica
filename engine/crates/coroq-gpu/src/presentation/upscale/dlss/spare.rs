// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use super::{Feature, Kind};

const GRACE_DISPATCHES: [u32; 3] = [180, 600, 1800];
const LEAST_IDLE: Duration = Duration::from_secs(3);
const ROOM_BUDGET: u64 = 10 << 30;
const ROOM_FREE: u64 = 1 << 30;
const QUICK_RETURN: Duration = Duration::from_secs(15);
const RETURN_WINDOW: Duration = Duration::from_secs(60);
const RETURNS_TO_HOLD: usize = 3;
const HOLD_LEAST: Duration = Duration::from_secs(60);
const HOLD_MOST: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Keep {
    Always,
    Never,
    Auto,
}

fn keep_of(value: Option<&str>) -> Keep {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "true" | "on" | "yes") => Keep::Always,
        Some("0" | "false" | "off" | "no") => Keep::Never,
        _ => Keep::Auto,
    }
}

fn keep() -> Keep {
    static KEEP: OnceLock<Keep> = OnceLock::new();
    *KEEP.get_or_init(|| {
        let keep = keep_of(std::env::var("COROQ_DLSS_KEEP_SR").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            ?keep,
            "DLSS: an idle feature beside the running one (Super Resolution beside Ray Reconstruction) is {} \
             (COROQ_DLSS_KEEP_SR: 1 keeps it, 0 lets it go at once, unset lets it go on cards short of room)",
            match keep {
                Keep::Always => "kept",
                Keep::Never => "let go at once",
                Keep::Auto => "let go on cards under 10 GiB or with less than 1 GiB free",
            }
        );
        keep
    })
}

#[derive(Clone, Copy, Debug)]
struct Room {
    budget: u64,
    used: u64,
    target: u64,
    giving: bool,
}

impl Room {
    fn now() -> Option<Self> {
        let figures = crate::memory::card_budget::pressure_figures(crate::memory::card_budget::figures())?;
        Some(Self {
            budget: figures.budget,
            used: figures.used,
            target: figures.target(),
            giving: crate::memory::card_budget::pressure::giving(),
        })
    }

    fn spares_one(&self) -> bool {
        self.used <= self.target && self.budget >= ROOM_BUDGET && self.budget.saturating_sub(self.used) >= ROOM_FREE
    }

    fn pressed(&self) -> bool {
        self.giving || self.used > self.target
    }
}

struct Backoff {
    step: usize,
    returns: VecDeque<Instant>,
    next: Duration,
    held: Option<(Instant, Duration)>,
}

static BACKOFF: Mutex<Backoff> = Mutex::new(Backoff::new());

fn backoff() -> std::sync::MutexGuard<'static, Backoff> {
    BACKOFF.lock().unwrap_or_else(|e| e.into_inner())
}

impl Backoff {
    const fn new() -> Self {
        Self { step: 0, returns: VecDeque::new(), next: HOLD_LEAST, held: None }
    }

    fn grace(&self) -> u32 {
        GRACE_DISPATCHES[self.step.min(GRACE_DISPATCHES.len() - 1)]
    }

    fn returned(&mut self, released: Instant, now: Instant) -> Option<Duration> {
        self.step = (self.step + 1).min(GRACE_DISPATCHES.len() - 1);
        self.returns.retain(|&at| now.saturating_duration_since(at) <= RETURN_WINDOW);
        self.returns.push_back(now);
        let soon = now.saturating_duration_since(released) < QUICK_RETURN || self.returns.len() >= RETURNS_TO_HOLD;
        self.held = soon.then_some((now, self.next));
        self.held.map(|(_, hold)| hold)
    }

    fn lets_go(&self, now: Instant, room: Option<Room>) -> bool {
        let Some(room) = room.filter(|r| !r.spares_one()) else { return false };
        self.held.is_none_or(|(since, hold)| {
            now.saturating_duration_since(since) >= if room.pressed() { QUICK_RETURN } else { hold }
        })
    }

    fn released(&mut self, room: Option<Room>) {
        let held = self.held.take();
        if room.is_some_and(|r| r.pressed()) {
            self.next = HOLD_LEAST;
        } else if let Some((_, hold)) = held {
            self.next = (hold * 2).min(HOLD_MOST);
        }
    }
}

fn should_release(keep: Keep, runs: u32, idle_for: Duration, grace: u32, lets_go: impl FnOnce() -> bool) -> bool {
    match keep {
        Keep::Always => false,
        Keep::Never => runs >= 1,
        Keep::Auto => runs >= grace && idle_for >= LEAST_IDLE && lets_go(),
    }
}

#[derive(Default)]
pub(super) struct Idle {
    runs: u32,
    since: Option<Instant>,
    released: Option<(Kind, Instant)>,
}

impl Idle {
    pub(super) fn swapped(&mut self) {
        self.runs = 0;
        self.since = None;
    }

    pub(super) fn released_within(&self, kind: Kind, now: Instant) -> bool {
        released_recently(self.released, kind, now)
    }

    pub(super) fn made(&mut self, kind: Kind, now: Instant) {
        self.swapped();
        let Some((_, released)) = self.released.take_if(|(k, _)| *k == kind) else { return };
        if let Some(hold) = backoff().returned(released, now) {
            tracing::info!(
                kind = kind.name(),
                after_s = now.saturating_duration_since(released).as_secs(),
                hold_s = hold.as_secs(),
                "DLSS: a feature let go while idle was made again soon; it is kept beside the running one for a while, \
                 less when the card runs out of room"
            );
        }
    }
}

fn released_recently(released: Option<(Kind, Instant)>, kind: Kind, now: Instant) -> bool {
    released.is_some_and(|(k, at)| k == kind && now.saturating_duration_since(at) < QUICK_RETURN)
}

pub(super) fn release_idle(idle: &mut Idle, spare: &mut Option<Arc<Feature>>, running: Kind, now: Instant) -> Option<Arc<Feature>> {
    if !spare.as_ref().is_some_and(|s| s.kind != running) {
        idle.swapped();
        return None;
    }
    idle.runs = idle.runs.saturating_add(1);
    let since = *idle.since.get_or_insert(now);
    let mut backoff = backoff();
    let mut room = None;
    let lets_go = || {
        room = Room::now();
        backoff.lets_go(now, room)
    };
    if !should_release(keep(), idle.runs, now.saturating_duration_since(since), backoff.grace(), lets_go) {
        return None;
    }
    backoff.released(room);
    drop(backoff);
    let gone = spare.take()?;
    tracing::info!(
        kind = gone.kind.name(),
        running = running.name(),
        dispatches = idle.runs,
        render = format_args!("{}x{}", gone.render[0], gone.render[1]),
        output = format_args!("{}x{}", gone.output[0], gone.output[1]),
        "DLSS: an idle feature let go beside the running one; released once the lists holding it retire"
    );
    idle.released = Some((gone.kind, now));
    idle.swapped();
    Some(gone)
}

pub(super) fn hands_over_tightly(kind: Kind) -> bool {
    kind == Kind::Reconstruction
        && match keep() {
            Keep::Always => false,
            Keep::Never => true,
            Keep::Auto => backoff().lets_go(Instant::now(), Room::now()),
        }
}

const REMAKE_MOST_WAIT: Duration = Duration::from_secs(3);
const REMAKE_SAID_EVERY: Duration = Duration::from_secs(5);

fn remake_settle() -> Duration {
    static MS: OnceLock<u64> = OnceLock::new();
    Duration::from_millis(*MS.get_or_init(|| {
        let ms = std::env::var("COROQ_DLSS_REMAKE_SETTLE_MS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(1000);
        tracing::info!(
            target: "coroq_gpu::host",
            ms,
            "DLSS: a feature that no longer fits is replaced once the title has asked the same for {ms} ms and the old one \
             is released (COROQ_DLSS_REMAKE_SETTLE_MS)"
        );
        ms
    }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RemakeStep {
    Make,
    Settling,
    Releasing,
}

fn remake_step(stable: Duration, settle: Duration, old_alive: bool, survivor_alive: bool, waited: Duration) -> RemakeStep {
    if stable < settle {
        RemakeStep::Settling
    } else if old_alive && (survivor_alive || waited < REMAKE_MOST_WAIT) {
        RemakeStep::Releasing
    } else {
        RemakeStep::Make
    }
}

type Asked = ([u32; 2], [u32; 2], bool, Kind);

#[derive(Default)]
pub(super) struct Remake {
    old: Option<(Weak<Feature>, Kind)>,
    survivor: Option<Weak<Feature>>,
    asked: Option<(Asked, Instant)>,
    gave_up: Option<Instant>,
    said: Option<Instant>,
}

impl Remake {
    pub(super) fn step(&mut self, asked: Asked, old: Option<&Arc<Feature>>, now: Instant) -> RemakeStep {
        let pending = self.old.as_ref().is_some_and(|(_, kind)| *kind == asked.3);
        if old.is_none() && !pending {
            return RemakeStep::Make;
        }
        let since = match self.asked {
            Some((a, t)) if a == asked => t,
            _ => {
                self.asked = Some((asked, now));
                now
            }
        };
        if let Some(o) = old {
            self.old = Some((Arc::downgrade(o), asked.3));
            self.gave_up = Some(now);
        }
        let alive = match old {
            Some(o) => Arc::strong_count(o) > 1,
            None => self.old.as_ref().is_some_and(|(w, _)| w.strong_count() > 0),
        };
        let waited = self.gave_up.map_or(Duration::ZERO, |t| now.saturating_duration_since(t));
        let survivor_alive = self.survivor.as_ref().is_some_and(|w| w.strong_count() > 0);
        if !survivor_alive {
            self.survivor = None;
        }
        let step = remake_step(now.saturating_duration_since(since), remake_settle(), alive, survivor_alive, waited);
        if step == RemakeStep::Make {
            if alive {
                self.survivor = self.old.as_ref().map(|(w, _)| w.clone());
                tracing::info!(
                    waited_ms = waited.as_millis() as u64,
                    "DLSS: the old feature outlived the wait; the new one is made and no further one until one of them retires"
                );
            }
            self.old = None;
            self.gave_up = None;
            self.asked = None;
        } else if self.said.is_none_or(|t| now.saturating_duration_since(t) >= REMAKE_SAID_EVERY) {
            self.said = Some(now);
            tracing::info!(
                render = format_args!("{}x{}", asked.0[0], asked.0[1]),
                output = format_args!("{}x{}", asked.1[0], asked.1[1]),
                waiting_for = if step == RemakeStep::Settling { "the title to settle" } else { "the old feature's release" },
                "DLSS: a new feature waits (the old one is given up first, so at most one more is alive)"
            );
        }
        step
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feature_let_go_is_not_made_ahead_again_within_the_return_window() {
        let at = Instant::now();
        let released = Some((Kind::Super, at));
        assert!(released_recently(released, Kind::Super, at));
        assert!(released_recently(released, Kind::Super, at + QUICK_RETURN - Duration::from_millis(1)));
        assert!(!released_recently(released, Kind::Super, at + QUICK_RETURN));
        assert!(!released_recently(released, Kind::Reconstruction, at));
        assert!(!released_recently(None, Kind::Super, at));
    }

    #[test]
    fn the_keep_switch_reads_three_ways() {
        assert_eq!(keep_of(None), Keep::Auto);
        assert_eq!(keep_of(Some("1")), Keep::Always);
        assert_eq!(keep_of(Some(" On ")), Keep::Always);
        assert_eq!(keep_of(Some("0")), Keep::Never);
        assert_eq!(keep_of(Some("no")), Keep::Never);
        assert_eq!(keep_of(Some("auto")), Keep::Auto);
    }

    const GIB: u64 = 1 << 30;

    fn room(budget: u64, used_halves: u64, giving: bool) -> Option<Room> {
        Some(Room { budget: budget * GIB, used: used_halves * GIB / 2, target: budget * GIB * 15 / 16, giving })
    }

    #[test]
    fn an_idle_feature_goes_only_after_its_grace_on_a_card_short_of_room() {
        let s = Duration::from_secs;
        let now = Instant::now();
        let asks = |keep, runs, idle, room| {
            should_release(keep, runs, s(idle), 180, || Backoff::new().lets_go(now, room))
        };
        let (small, roomy, full_big) = (room(8, 12, false), room(16, 16, false), room(12, 23, false));
        assert!(!asks(Keep::Auto, 179, 10, small));
        assert!(asks(Keep::Auto, 180, 10, small));
        assert!(!asks(Keep::Auto, 180, 2, small));
        assert!(!asks(Keep::Auto, 600, 30, roomy));
        assert!(!asks(Keep::Auto, 600, 30, room(16, 16, true)), "pressure alone is no lack of room");
        assert!(asks(Keep::Auto, 600, 30, full_big));
        assert!(asks(Keep::Auto, 600, 30, room(40, 76, false)), "past the target");
        assert!(!asks(Keep::Auto, 600, 30, None));
        assert!(asks(Keep::Never, 1, 0, roomy));
        assert!(!asks(Keep::Always, 10_000, 100, small));
    }

    #[test]
    fn only_a_quick_or_repeated_return_holds_the_feature() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let mut b = Backoff::new();
        assert_eq!(b.returned(t0, t0 + s(20)), None);
        assert_eq!(b.grace(), 600);
        assert_eq!(b.returned(t0 + s(20), t0 + s(30)), Some(HOLD_LEAST), "back within 15 s");
        let mut b = Backoff::new();
        assert_eq!(b.returned(t0, t0 + s(16)), None);
        assert_eq!(b.returned(t0 + s(16), t0 + s(32)), None);
        assert_eq!(b.grace(), 1800);
        assert_eq!(b.returned(t0 + s(32), t0 + s(48)), Some(HOLD_LEAST), "three returns within a minute");
    }

    #[test]
    fn each_quick_return_holds_it_twice_as_long_up_to_ten_minutes() {
        let s = Duration::from_secs;
        let tight = room(8, 12, false);
        let mut b = Backoff::new();
        let mut now = Instant::now();
        for hold in [60, 120, 240, 480, 600, 600] {
            let back = now + s(1);
            assert_eq!(b.returned(now, back), Some(s(hold)));
            assert!(!b.lets_go(back + s(hold) - Duration::from_millis(1), tight));
            assert!(!b.lets_go(back + s(hold), room(16, 16, false)), "a card with room keeps it");
            now = back + s(hold);
            assert!(b.lets_go(now, tight));
            b.released(tight);
        }
    }

    #[test]
    fn a_card_out_of_room_ends_the_hold_after_fifteen_seconds() {
        let s = Duration::from_secs;
        let t0 = Instant::now();
        for out in [room(8, 12, true), room(12, 23, false)] {
            let mut b = Backoff { next: HOLD_MOST, ..Backoff::new() };
            assert_eq!(b.returned(t0, t0 + s(1)), Some(HOLD_MOST));
            assert!(!b.lets_go(t0 + s(1) + QUICK_RETURN - Duration::from_millis(1), out));
            assert!(b.lets_go(t0 + s(1) + QUICK_RETURN, out));
            b.released(out);
            assert_eq!(b.returned(t0 + s(20), t0 + s(21)), Some(HOLD_LEAST), "and the next hold starts short again");
        }
    }

    #[test]
    fn a_remake_waits_for_the_title_to_settle_then_for_the_release() {
        let ms = Duration::from_millis;
        assert_eq!(remake_step(ms(0), ms(1000), false, false, ms(0)), RemakeStep::Settling);
        assert_eq!(remake_step(ms(999), ms(1000), true, false, ms(999)), RemakeStep::Settling);
        assert_eq!(remake_step(ms(1000), ms(1000), true, false, ms(1000)), RemakeStep::Releasing);
        assert_eq!(remake_step(ms(1000), ms(1000), false, false, ms(1000)), RemakeStep::Make);
        assert_eq!(remake_step(ms(0), ms(0), true, false, REMAKE_MOST_WAIT), RemakeStep::Make);
        assert_eq!(remake_step(ms(0), ms(0), false, false, ms(0)), RemakeStep::Make);
        assert_eq!(remake_step(ms(0), ms(0), true, false, ms(10)), RemakeStep::Releasing);
    }

    #[test]
    fn a_survivor_of_the_timeout_holds_back_the_next_creation() {
        let ms = Duration::from_millis;
        assert_eq!(remake_step(ms(1000), ms(1000), true, true, REMAKE_MOST_WAIT), RemakeStep::Releasing);
        assert_eq!(remake_step(ms(1000), ms(1000), false, true, ms(0)), RemakeStep::Make);
    }
}
