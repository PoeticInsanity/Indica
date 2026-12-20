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
const RETURNS_TO_PIN: usize = 3;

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

fn room() -> Option<(u64, u64)> {
    crate::memory::card_budget::figures().map(|f| (f.budget, f.used))
}

fn keeps_room(figures: Option<(u64, u64)>) -> bool {
    figures.is_none_or(|(budget, used)| budget >= ROOM_BUDGET && budget.saturating_sub(used) >= ROOM_FREE)
}

struct Backoff {
    step: usize,
    returns: VecDeque<Instant>,
    pinned: bool,
}

static BACKOFF: Mutex<Backoff> = Mutex::new(Backoff { step: 0, returns: VecDeque::new(), pinned: false });

fn backoff() -> std::sync::MutexGuard<'static, Backoff> {
    BACKOFF.lock().unwrap_or_else(|e| e.into_inner())
}

impl Backoff {
    fn grace(&self) -> u32 {
        GRACE_DISPATCHES[self.step.min(GRACE_DISPATCHES.len() - 1)]
    }

    fn returned(&mut self, released: Instant, now: Instant) -> bool {
        if self.pinned {
            return true;
        }
        self.step = (self.step + 1).min(GRACE_DISPATCHES.len() - 1);
        self.returns.retain(|&at| now.saturating_duration_since(at) <= RETURN_WINDOW);
        self.returns.push_back(now);
        self.pinned = now.saturating_duration_since(released) < QUICK_RETURN || self.returns.len() >= RETURNS_TO_PIN;
        self.pinned
    }
}

fn should_release(keep: Keep, runs: u32, idle_for: Duration, grace: u32, pinned: bool, room: impl FnOnce() -> Option<(u64, u64)>) -> bool {
    match keep {
        Keep::Always => false,
        Keep::Never => runs >= 1,
        Keep::Auto => !pinned && runs >= grace && idle_for >= LEAST_IDLE && !keeps_room(room()),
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
        if backoff().returned(released, now) {
            tracing::info!(
                kind = kind.name(),
                after_s = now.saturating_duration_since(released).as_secs(),
                "DLSS: a feature let go while idle was made again soon; it is kept beside the running one for the run"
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
    let (grace, pinned) = {
        let b = backoff();
        (b.grace(), b.pinned)
    };
    if !should_release(keep(), idle.runs, now.saturating_duration_since(since), grace, pinned, room) {
        return None;
    }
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
            Keep::Auto => !backoff().pinned && !keeps_room(room()),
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

    #[test]
    fn an_idle_feature_goes_only_after_its_grace_on_a_card_short_of_room() {
        let gib = 1u64 << 30;
        let small = || Some((8 * gib, 6 * gib));
        let roomy = || Some((16 * gib, 8 * gib));
        let full_big = || Some((12 * gib, 11 * gib + gib / 2));
        let s = Duration::from_secs;
        assert!(!should_release(Keep::Auto, 179, s(10), 180, false, small));
        assert!(should_release(Keep::Auto, 180, s(10), 180, false, small));
        assert!(!should_release(Keep::Auto, 180, s(2), 180, false, small));
        assert!(!should_release(Keep::Auto, 600, s(30), 180, false, roomy));
        assert!(should_release(Keep::Auto, 600, s(30), 180, false, full_big));
        assert!(!should_release(Keep::Auto, 600, s(30), 180, true, small));
        assert!(!should_release(Keep::Auto, 600, s(30), 180, false, || None));
        assert!(should_release(Keep::Never, 1, Duration::ZERO, 180, true, roomy));
        assert!(!should_release(Keep::Always, 10_000, s(100), 180, false, small));
    }

    #[test]
    fn a_quick_or_repeated_return_keeps_the_feature_for_the_run() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let mut b = Backoff { step: 0, returns: VecDeque::new(), pinned: false };
        assert!(!b.returned(t0, t0 + s(20)));
        assert_eq!(b.grace(), 600);
        assert!(b.returned(t0 + s(20), t0 + s(30)), "back within 15 s");
        let mut b = Backoff { step: 0, returns: VecDeque::new(), pinned: false };
        assert!(!b.returned(t0, t0 + s(16)));
        assert!(!b.returned(t0 + s(16), t0 + s(32)));
        assert_eq!(b.grace(), 1800);
        assert!(b.returned(t0 + s(32), t0 + s(48)), "three returns within a minute");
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
