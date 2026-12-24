// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Off,
    MadeBefore,
    All,
    Behind,
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = asked(std::env::var("COROQ_KEEP_WORLD_LOAD").ok().as_deref());
        if mode == Mode::Behind {
            tracing::info!(
                "pipelines: those the world's load creates and no run drew are made behind the others, a quarter of the \
                 workers at most, and the render phases do not wait for them (COROQ_KEEP_WORLD_LOAD=behind)"
            );
        }
        mode
    })
}

pub(super) fn on() -> bool {
    mode() != Mode::Off
}

pub(super) fn behind() -> bool {
    mode() == Mode::Behind
}

fn asked(value: Option<&str>) -> Mode {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off" | "false" | "no") => Mode::Off,
        Some("behind") => Mode::Behind,
        Some("all") => Mode::All,
        _ => Mode::MadeBefore,
    }
}

fn takes(mode: Mode, made_before: impl FnOnce() -> bool) -> bool {
    match mode {
        Mode::Off => false,
        Mode::MadeBefore => made_before(),
        Mode::All | Mode::Behind => true,
    }
}

const FLOOR: usize = 256;

struct Tier {
    commit: u64,
    total_ram: u64,
    avail_ram: u64,
    cap: usize,
}

const TIERS: [Tier; 4] = [
    Tier { commit: 48 << 30, total_ram: 46 << 30, avail_ram: 16 << 30, cap: 4096 },
    Tier { commit: 32 << 30, total_ram: 30 << 30, avail_ram: 12 << 30, cap: 2048 },
    Tier { commit: 16 << 30, total_ram: 0, avail_ram: 0, cap: 1024 },
    Tier { commit: 8 << 30, total_ram: 0, avail_ram: 0, cap: 512 },
];

fn cap_for(commit: Option<u64>, ram: Option<(u64, u64)>) -> usize {
    let Some(commit) = commit else { return FLOOR };
    let (total, avail) = ram.unwrap_or((0, 0));
    TIERS
        .iter()
        .find(|t| commit >= t.commit && total >= t.total_ram && avail >= t.avail_ram)
        .map_or(FLOOR, |t| t.cap)
}

fn reading() -> Option<(u64, (u64, u64))> {
    let room = crate::memory::commit::room();
    (room != crate::memory::commit::Room::UNKNOWN && room.total_mb != 0)
        .then(|| (room.margin_mb << 20, (room.total_mb << 20, room.available_mb << 20)))
}

static CAP: AtomicUsize = AtomicUsize::new(FLOOR);
static MARKED: AtomicU64 = AtomicU64::new(0);
static KEPT: AtomicU64 = AtomicU64::new(0);
static NEVER_MADE: AtomicU64 = AtomicU64::new(0);
static HOOKED: AtomicBool = AtomicBool::new(false);
static PHASES_DONE: AtomicBool = AtomicBool::new(false);
static HOLD_ENDED_MS: AtomicU64 = AtomicU64::new(0);

const WINDOW_MS: u64 = 600_000;

const LOW_COMMIT: u64 = 4 << 30;
const RESUME_COMMIT: u64 = 6 << 30;
const CHECK_STRIDE: u64 = 64;
static COMMIT_LOW: AtomicBool = AtomicBool::new(false);
static GUARD: Mutex<()> = Mutex::new(());

fn paused(was: bool, headroom: u64) -> bool {
    if was { headroom < RESUME_COMMIT } else { headroom < LOW_COMMIT }
}

fn refresh_guard() {
    let _one = GUARD.lock().unwrap_or_else(|e| e.into_inner());
    let Some((commit, _)) = reading() else { return };
    let was = COMMIT_LOW.load(Relaxed);
    let now = paused(was, commit);
    if now != was {
        COMMIT_LOW.store(now, Relaxed);
        tracing::info!(
            headroom_mb = commit >> 20,
            "pipelines: the world load's pipelines {} (COROQ_KEEP_WORLD_LOAD)",
            if now { "are no longer marked to keep, the PC's commit headroom is under 4 GiB" } else { "are marked to keep again" }
        );
    }
}

pub(super) fn commit_low() -> bool {
    COMMIT_LOW.load(Relaxed)
}

pub(super) fn hooked() {
    HOOKED.store(true, Relaxed);
}

pub(super) fn hold_ended() {
    if !on() || HOLD_ENDED_MS.load(Relaxed) != 0 {
        return;
    }
    let r = reading();
    let cap = cap_for(r.map(|(c, _)| c), r.map(|(_, ram)| ram));
    CAP.store(cap, Relaxed);
    HOLD_ENDED_MS.store(crate::host::now_ms().max(1), Relaxed);
}

pub(super) fn phases_built() {
    PHASES_DONE.store(true, Relaxed);
    let _ = PHASES_AT.set(Instant::now());
    if on() && HOLD_ENDED_MS.load(Relaxed) != 0 {
        tracing::info!(
            world_load_kept = KEPT.load(Relaxed),
            world_load_marked = MARKED.load(Relaxed),
            world_load_cap = CAP.load(Relaxed),
            never_made_creations = NEVER_MADE.load(Relaxed),
            "pipelines: the world's load is over, no more of its pipelines are marked to keep; a creation whose pipeline \
             this version of the engine never made is not waited for (COROQ_KEEP_WORLD_LOAD=all: it is, as before; =0: \
             none is marked)"
        );
    }
}

fn in_window(hooked: bool, phases_done: bool, ended_ms: u64, now_ms: u64) -> bool {
    hooked && !phases_done && ended_ms != 0 && now_ms.saturating_sub(ended_ms) < WINDOW_MS
}

pub(super) fn admits(made_before: impl FnOnce() -> bool) -> bool {
    if !on() || !in_window(HOOKED.load(Relaxed), PHASES_DONE.load(Relaxed), HOLD_ENDED_MS.load(Relaxed), crate::host::now_ms()) {
        return false;
    }
    if !takes(mode(), made_before) {
        NEVER_MADE.fetch_add(1, Relaxed);
        return false;
    }
    let cap = CAP.load(Relaxed);
    if MARKED.load(Relaxed).is_multiple_of(CHECK_STRIDE) {
        refresh_guard();
    }
    if COMMIT_LOW.load(Relaxed) {
        return false;
    }
    MARKED.fetch_update(Relaxed, Relaxed, |n| usize::try_from(n).is_ok_and(|n| n < cap).then_some(n + 1)).is_ok()
}

static PHASES_AT: OnceLock<Instant> = OnceLock::new();
static DRAWN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(super) fn kept() {
    let kept = KEPT.fetch_add(1, Relaxed) + 1;
    if behind()
        && kept == MARKED.load(Relaxed)
        && let Some(phases) = PHASES_AT.get()
    {
        tracing::info!(
            kept,
            ms_after_the_phases = phases.elapsed().as_millis() as u64,
            "pipelines: the last of the world load's pipelines made behind the others is made"
        );
    }
}

pub(super) fn drawn(made: bool) {
    DRAWN[0].fetch_add(1, Relaxed);
    DRAWN[1].fetch_add(u64::from(!made), Relaxed);
}

pub(super) fn line() {
    static SAID: Mutex<Option<(Instant, [u64; 4])>> = Mutex::new(None);
    let now = [MARKED.load(Relaxed), KEPT.load(Relaxed), DRAWN[0].load(Relaxed), DRAWN[1].load(Relaxed)];
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if now[0] == 0 || said.as_ref().is_some_and(|(at, last)| *last == now || at.elapsed() < Duration::from_secs(30)) {
        return;
    }
    *said = Some((Instant::now(), now));
    let [marked, kept, drawn, late] = now;
    tracing::info!(
        "pipelines of the world's load that no run drew: {marked} marked to keep, {kept} made; {drawn} drawn since, {late} \
         of them not made yet at that draw (every 30 s at most when it changes)"
    );
}

#[cfg(test)]
mod world_load_tests {
    use super::*;

    const GIB: u64 = 1 << 30;

    #[test]
    fn cap_scales_with_commit_and_ram() {
        let full = Some((64 * GIB, 32 * GIB));
        assert_eq!(cap_for(None, full), 256);
        assert_eq!(cap_for(Some(8 * GIB - 1), full), 256);
        assert_eq!(cap_for(Some(8 * GIB), full), 512);
        assert_eq!(cap_for(Some(16 * GIB), full), 1024);
        assert_eq!(cap_for(Some(32 * GIB), full), 2048);
        assert_eq!(cap_for(Some(48 * GIB), full), 4096);
        assert_eq!(cap_for(Some(64 * GIB), Some((16 * GIB, 12 * GIB))), 1024);
        assert_eq!(cap_for(Some(64 * GIB), None), 1024);
    }

    #[test]
    fn guard_has_hysteresis_and_switch_reads_off_words() {
        assert!(paused(false, 4 * GIB - 1));
        assert!(!paused(false, 4 * GIB));
        assert!(paused(true, 6 * GIB - 1));
        assert!(!paused(true, 6 * GIB));
        assert_eq!(asked(None), Mode::MadeBefore);
        assert_eq!(asked(Some("1")), Mode::MadeBefore);
        assert_eq!(asked(Some(" All ")), Mode::All);
        for off in ["0", "off", "false", "no", " 0 "] {
            assert_eq!(asked(Some(off)), Mode::Off);
        }
        assert_eq!(asked(Some(" Behind ")), Mode::Behind);
    }

    #[test]
    fn only_a_pipeline_this_version_made_is_waited_for() {
        assert!(takes(Mode::MadeBefore, || true));
        assert!(!takes(Mode::MadeBefore, || false));
        for all in [Mode::All, Mode::Behind] {
            assert!(takes(all, || unreachable!("the receipts are not read")));
        }
        assert!(!takes(Mode::Off, || unreachable!("the receipts are not read")));
    }

    #[test]
    fn window_needs_the_hook_and_closes_with_the_phases() {
        assert!(in_window(true, false, 10, 20));
        assert!(!in_window(false, false, 10, 20));
        assert!(!in_window(true, true, 10, 20));
        assert!(!in_window(true, false, 0, 20));
        assert!(!in_window(true, false, 10, 10 + WINDOW_MS));
    }
}
