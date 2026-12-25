// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use super::room;
use crate::memory::card_budget::hysteresis;

static PRESSED: AtomicBool = AtomicBool::new(false);
static CARD_CUT: AtomicU64 = AtomicU64::new(0);
static KEPT_DROPPED: AtomicU64 = AtomicU64::new(0);
static ARENA_REFUSED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static NEXT_REFUSAL_MS: AtomicU64 = AtomicU64::new(0);
static REFUSAL_WAIT_MS: AtomicU64 = AtomicU64::new(REFUSAL_WAIT_LEAST_MS);
static START: OnceLock<Instant> = OnceLock::new();

const REFUSAL_WAIT_LEAST_MS: u64 = 10;
const REFUSAL_WAIT_MOST_MS: u64 = 1000;
const GIVE_EVERY: u32 = 10;
const GIVE_SELDOM: u32 = 60;
const GAVE_LITTLE: u64 = 256 << 20;
const DECOMMIT_EVERY: u32 = 5;
const LINE_EVERY: u32 = 5;

fn switch(name: &str) -> bool {
    super::margin_caps_on() && std::env::var(name).ok().is_none_or(|v| v.trim() != "0")
}

fn kept_give_way_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| switch("COROQ_MARGIN_KEPT_GIVE_WAY"))
}

pub(crate) fn arena_decommit_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| switch("COROQ_MARGIN_ARENA_DECOMMIT"))
}

fn pool_budget_live() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        super::margin_caps_on()
            && pool_budget_asked(std::env::var("COROQ_MARGIN_POOL_BUDGET").ok().as_deref())
    })
}

fn pool_budget_asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

static POOL_HELD: AtomicU64 = AtomicU64::new(0);

fn pool_starve_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| switch("COROQ_MARGIN_POOL_STARVE"))
}

static POOL_WATCH: Mutex<room::PoolWatch> = Mutex::new(room::PoolWatch {
    starved_s: 0,
    floor_mb: 0,
    fit_mb: 0,
});
static REFUSED_SEEN: AtomicU64 = AtomicU64::new(0);
static LAST_WATCHED: AtomicU8 = AtomicU8::new(0);
static OWN_GIVEN_MB: AtomicU64 = AtomicU64::new(u64::MAX);

pub(crate) fn small_reserve_any() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| switch("COROQ_MARGIN_SMALL_RESERVE"))
}

pub(crate) fn arena_emergency_for(bytes: u64) -> bool {
    let r = super::room();
    room::arena_emergency(r.margin_mb, r.limit_mb, bytes)
}

fn card_cut_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        super::margin_caps_on()
            && std::env::var("COROQ_MARGIN_CARD_CUT").is_ok_and(|v| v.trim() == "1")
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CardCap {
    Off,
    Auto,
    Ram,
    On,
}

fn card_cap_asked(value: Option<&str>) -> CardCap {
    match value.map(str::trim) {
        Some("0") => CardCap::Off,
        None | Some("" | "auto") => CardCap::Auto,
        Some(v) if v.eq_ignore_ascii_case("ram") => CardCap::Ram,
        Some(_) => CardCap::On,
    }
}

const CARD_CAP_UP_TO_MB: u64 = crate::heap::ROOMY >> 20;

fn card_cap_holds(asked: CardCap, total_mb: u64) -> bool {
    match asked {
        CardCap::Off => false,
        CardCap::On | CardCap::Auto => true,
        CardCap::Ram => total_mb != 0 && total_mb <= CARD_CAP_UP_TO_MB,
    }
}

fn card_cap_of(asked: CardCap, budget_mb: u64, used_mb: u64, margin_mb: u64, limit_mb: u64, givable_mb: u64) -> Option<u64> {
    match asked {
        CardCap::Off => None,
        CardCap::Auto => room::card_cap_given(budget_mb, used_mb, margin_mb, limit_mb, givable_mb),
        CardCap::Ram | CardCap::On => room::card_cap(budget_mb, used_mb, margin_mb, limit_mb),
    }
}

fn card_cap_on() -> Option<CardCap> {
    static ON: OnceLock<Option<CardCap>> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = card_cap_asked(std::env::var("COROQ_MARGIN_CARD_CAP").ok().as_deref());
        let total_mb = super::room().total_mb;
        let on = super::margin_caps_on() && card_cap_holds(asked, total_mb);
        tracing::info!(
            ?asked,
            on,
            "commit margin: the card's cap {} (COROQ_MARGIN_CARD_CAP: unset or auto, on any PC, the card asked to \
             give back what the margin lacks but no more than its kept mip textures and the free space of its heaps, \
             none under {} MB to give, lifted {} s where its use does not follow; ram, the use less what the \
             margin lacks on a PC of {} MB of memory or less, {} MB here; 1 that on any PC; 0 never)",
            if on { "holds under the threshold" } else { "off, the card's budget its own" },
            room::CARD_GIVE_LEAST_MB,
            room::CAP_REST_S,
            CARD_CAP_UP_TO_MB,
            total_mb
        );
        on.then_some(asked)
    })
}

fn cap_large_pc_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = large_pc_asked(std::env::var("COROQ_MARGIN_CAP_LARGE_PC").ok().as_deref());
        tracing::info!(
            on,
            "commit margin: on a PC of more than {} MB the card's cap by what it can give holds only in the margin's \
             emergency, the card's budget the system's until then (COROQ_MARGIN_CAP_LARGE_PC: on unless 0)",
            room::CAP_LARGE_PC_MB
        );
        on
    })
}

fn large_pc_asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn givable_mb() -> u64 {
    let kept = crate::memory::card_budget::pressure::cache_bytes();
    let free = crate::textures::heap::bytes().map_or(0, |[heaps, taken]| heaps.saturating_sub(taken));
    kept.saturating_add(free) >> 20
}

static CAP_WATCH: Mutex<Option<(Instant, room::CapWatch)>> = Mutex::new(None);

static CARD_CAP_SAID: AtomicU64 = AtomicU64::new(0);

static CAP_BOUND_MS: AtomicU64 = AtomicU64::new(0);
const CAP_HOLD_MS: u64 = 10_000;
const CAP_HOLD_ABOVE_MB: u64 = 512;

fn cap_hold_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = large_pc_asked(std::env::var("COROQ_MARGIN_CAP_HOLD").ok().as_deref());
        tracing::info!(
            on,
            "commit margin: the card's cap, once it binds, {} (COROQ_MARGIN_CAP_HOLD: on unless 0)",
            if on {
                format!(
                    "keeps binding for {} s and until the margin is {CAP_HOLD_ABOVE_MB} MB above a quarter of the threshold",
                    CAP_HOLD_MS / 1000
                )
            } else {
                "lets go as soon as the margin's rule does".to_owned()
            }
        );
        on
    })
}

const fn calm_over_mb(threshold_mb: u64) -> u64 {
    threshold_mb / 4 + CAP_HOLD_ABOVE_MB
}

pub(crate) fn calm_from_mb(r: &room::Room) -> u64 {
    calm_from(cap_large_pc_on(), r)
}

fn calm_from(large_pc_rule: bool, r: &room::Room) -> u64 {
    let threshold = room::threshold_mb(r.limit_mb);
    if large_pc_rule && room::large_pc(r.total_mb, r.job_limit_mb) {
        calm_over_mb(threshold)
    } else {
        threshold + CAP_HOLD_ABOVE_MB
    }
}

#[cfg(test)]
#[test]
fn the_card_s_budget_is_its_own_from_the_calm_margin_on() {
    let pc = |total_mb, limit_mb, job_limit_mb| room::Room { total_mb, limit_mb, job_limit_mb, ..room::Room::UNKNOWN };
    for (r, calm) in [
        (pc(62_884, 90_532, 0), 1_536),
        (pc(16_000, 24_000, 0), 2_400 + 512),
        (pc(62_884, 90_532, 16_384), 4_096 + 512),
    ] {
        assert_eq!(calm_from(true, &r), calm);
        assert!(calm_from(false, &r) >= calm);
        let cut = |margin| {
            room::card_cap_binds(true, r.total_mb, r.job_limit_mb, margin, r.limit_mb)
                && room::card_cap_given_by(12_000, 11_000, margin, r.limit_mb, 900, |target| target).is_some()
        };
        assert!(!cut(calm), "nothing holds it down at {calm} MB");
        assert!(cut(calm - CAP_HOLD_ABOVE_MB - 65), "it is held down under it");
    }
}

const CAP_AT_ONCE_MB: u64 = 512;

fn kept_first_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = kept_give_way_on() && large_pc_asked(std::env::var("COROQ_MARGIN_KEPT_FIRST").ok().as_deref());
        tracing::info!(
            on,
            "commit margin: on a PC of more than {} MB the card's cap binds {} (COROQ_MARGIN_KEPT_FIRST: on unless 0)",
            room::CAP_LARGE_PC_MB,
            if on {
                format!(
                    "after the kept mip textures gave way: once the margin's emergency has lasted {} s, or at once \
                     under {CAP_AT_ONCE_MB} MB",
                    hysteresis::GRACE.as_secs()
                )
            } else {
                "as the margin's emergency begins".to_owned()
            }
        );
        on
    })
}

fn cap_binds(
    kept_first: bool,
    large_pc_rule: bool,
    low: &mut hysteresis::LowMargin,
    now: Instant,
    r: &room::Room,
) -> bool {
    let binds = room::card_cap_binds(large_pc_rule, r.total_mb, r.job_limit_mb, r.margin_mb, r.limit_mb);
    if kept_first && large_pc_rule && room::large_pc(r.total_mb, r.job_limit_mb) {
        low.sustained(now, binds, r.margin_mb < CAP_AT_ONCE_MB)
    } else {
        binds
    }
}

#[cfg(test)]
#[test]
fn the_kept_textures_give_way_before_the_card_s_cap_binds() {
    use std::time::Duration;
    let start = Instant::now();
    let bound_after = |kept_first: bool, total_mb: u64, margins: &[(u64, u64)]| {
        let mut low = hysteresis::LowMargin::new();
        let mut ms = 0;
        for &(margin_mb, lasts) in margins {
            for _ in 0..lasts / 50 {
                let r = room::Room { total_mb, limit_mb: 90_532, margin_mb, ..room::Room::UNKNOWN };
                if cap_binds(kept_first, true, &mut low, start + Duration::from_millis(ms), &r) {
                    return Some(ms);
                }
                ms += 50;
            }
        }
        None
    };
    let spells = [(1_023, 2_400), (1_024, 50), (700, 2_400), (3_000, 1_000), (512, 2_900), (1_100, 50)];
    assert_eq!(bound_after(true, 62_884, &spells), None);
    assert_eq!(bound_after(false, 62_884, &spells), Some(0));
    assert_eq!(bound_after(true, 62_884, &[(900, 10_000)]), Some(3_000));
    assert_eq!(bound_after(true, 62_884, &[(900, 1_000), (511, 50)]), Some(1_000));
    assert_eq!(bound_after(true, 16_000, &[(4_000, 50)]), Some(0));
}

fn cap_held(binds: bool, margin_mb: u64, limit_mb: u64) -> bool {
    if !cap_hold_on() {
        return binds;
    }
    let now = crate::host::now_ms().max(1);
    held_at(&CAP_BOUND_MS, now, binds, margin_mb, room::threshold_mb(limit_mb))
}

fn held_at(bound_ms: &AtomicU64, now: u64, binds: bool, margin_mb: u64, threshold_mb: u64) -> bool {
    if binds {
        bound_ms.store(now, Relaxed);
        return true;
    }
    let since = bound_ms.load(Relaxed);
    if since == 0 {
        return false;
    }
    let held = now < since + CAP_HOLD_MS || margin_mb < calm_over_mb(threshold_mb);
    if !held {
        bound_ms.store(0, Relaxed);
    }
    held
}

#[cfg(test)]
#[test]
fn a_bound_cap_holds_ten_seconds_and_past_a_quarter_of_the_threshold() {
    let bound = AtomicU64::new(0);
    assert!(!held_at(&bound, 1_000, false, 0, 4096));
    assert!(held_at(&bound, 1_000, true, 100, 4096));
    assert!(held_at(&bound, 5_000, false, 4096, 4096));
    assert!(held_at(&bound, 20_000, false, 1024 + 511, 4096));
    assert!(!held_at(&bound, 20_000, false, 1024 + 512, 4096));
    assert!(!held_at(&bound, 20_001, false, 0, 4096));
}

pub(crate) fn card_cap_mb(budget_mb: u64, used_mb: u64) -> Option<u64> {
    let asked = card_cap_on()?;
    let r = super::room();
    let binds = asked != CardCap::Auto || {
        static LOW: Mutex<hysteresis::LowMargin> = Mutex::new(hysteresis::LowMargin::new());
        let mut low = LOW.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let binds = cap_binds(kept_first_on(), cap_large_pc_on(), &mut low, Instant::now(), &r);
        cap_held(binds, r.margin_mb, r.limit_mb)
    };
    let under = binds && r.margin_mb < room::threshold_mb(r.limit_mb);
    let givable = if asked == CardCap::Auto && under { givable_mb() } else { 0 };
    let cap = if binds {
        card_cap_of(asked, budget_mb, used_mb, r.margin_mb, r.limit_mb, givable)
    } else {
        None
    };
    let cap = if asked == CardCap::Auto {
        let mut w = CAP_WATCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (start, watch) = w.get_or_insert_with(|| (Instant::now(), room::CapWatch::default()));
        let (cap, lifted) = watch.step(start.elapsed().as_secs(), used_mb, cap);
        if lifted {
            tracing::info!(
                "commit margin: the card's cap lifted for {} s: the card's use ({used_mb} MB) did not come down by {} MB \
                 in {} s, what it could give is not where it can give it; margin {} MB (COROQ_MARGIN_CARD_CAP)",
                room::CAP_REST_S,
                room::CAP_FALL_MB,
                room::CAP_STILL_S,
                r.margin_mb
            );
        }
        cap
    } else {
        cap
    };
    let now = cap.unwrap_or(0);
    let was = CARD_CAP_SAID.load(Relaxed);
    if (now == 0) != (was == 0) || now.abs_diff(was) >= 256 {
        CARD_CAP_SAID.store(now, Relaxed);
        match cap {
            Some(cap) => tracing::info!(
                "commit margin: the card's budget held at {cap} MB (its own {budget_mb} MB, {used_mb} MB in use, {} MB it \
                 can give back), the card giving back what the margin lacks; margin {} MB (COROQ_MARGIN_CARD_CAP {:?})",
                givable,
                r.margin_mb,
                asked
            ),
            None => tracing::info!(
                "commit margin: the card's budget its own again ({budget_mb} MB); margin {} MB",
                r.margin_mb
            ),
        }
    }
    cap
}

fn arena_refuse_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| switch("COROQ_MARGIN_ARENA_REFUSE"))
}

pub(crate) fn pressed() -> bool {
    PRESSED.load(Relaxed)
}

pub(crate) fn kept_give_way() -> bool {
    PRESSED.load(Relaxed) && kept_give_way_on()
        && (!*hysteresis::ENABLED || arena_emergency_for(0))
}

pub(crate) fn kept_given_way(bytes: u64) {
    KEPT_DROPPED.fetch_add(bytes, Relaxed);
}

pub(crate) fn arena_decommits() -> bool {
    PRESSED.load(Relaxed) && arena_decommit_on()
}

pub(crate) fn card_cut() -> u64 {
    CARD_CUT.load(Relaxed)
}

pub(crate) fn arena_refuses(bytes: u64) -> bool {
    if !arena_refuse_on() {
        return false;
    }
    let r = super::room();
    if !room::arena_emergency(r.margin_mb, r.limit_mb, bytes) {
        if REFUSAL_WAIT_MS.load(Relaxed) != REFUSAL_WAIT_LEAST_MS {
            REFUSAL_WAIT_MS.store(REFUSAL_WAIT_LEAST_MS, Relaxed);
        }
        return false;
    }
    let now = START.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if now < NEXT_REFUSAL_MS.load(Relaxed) {
        return false;
    }
    let wait = REFUSAL_WAIT_MS.load(Relaxed);
    NEXT_REFUSAL_MS.store(now + wait, Relaxed);
    REFUSAL_WAIT_MS.store((wait * 2).min(REFUSAL_WAIT_MOST_MS), Relaxed);
    ARENA_REFUSED[0].fetch_add(1, Relaxed);
    ARENA_REFUSED[1].fetch_add(bytes, Relaxed);
    true
}

struct Ticks {
    give: u32,
    gave: u64,
    decommit: u32,
    line: u32,
}

static TICKS: std::sync::Mutex<Ticks> = std::sync::Mutex::new(Ticks { give: 0, gave: u64::MAX, decommit: 0, line: 0 });

fn give_rests_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| switch("COROQ_GIVE_BACK_RESTS"))
}

fn give_again_after(gave: u64, emergency: bool, rests: bool) -> u32 {
    if rests && !emergency && gave < GAVE_LITTLE { GIVE_SELDOM } else { GIVE_EVERY }
}

#[cfg(test)]
#[test]
fn a_give_back_that_gave_little_is_not_asked_for_again_for_a_minute() {
    let mb = |m: u64| m << 20;
    for gave in [0, mb(80), mb(255)] {
        assert_eq!(give_again_after(gave, false, true), 60);
        assert_eq!(give_again_after(gave, true, true), 10, "the emergency waits for nothing");
        assert_eq!(give_again_after(gave, false, false), 10, "as before");
    }
    for gave in [mb(256), mb(700), u64::MAX] {
        assert_eq!(give_again_after(gave, false, true), 10);
    }
}

pub(crate) fn second() {
    super::driver_work::start();
    if !super::margin_caps_on() {
        return;
    }
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        tracing::info!(
            kept_give_way = kept_give_way_on(),
            arena_decommit = arena_decommit_on(),
            give_rests = give_rests_on(),
            pool_budget = pool_budget_live(),
            card_cut = card_cut_on(),
            card_cap = ?card_cap_on(),
            arena_refuse = arena_refuse_on(),
            pool_starve = pool_starve_on(),
            small_reserve = small_reserve_any(),
            "commit margin: the watch under the threshold, the larger of 1536 MB and a tenth of the commit limit, \
             a tenth bounded by COROQ_MARGIN_THRESHOLD_MOST_MB \
             (COROQ_MARGIN_KEPT_GIVE_WAY, _ARENA_DECOMMIT, _POOL_BUDGET, _ARENA_REFUSE, _POOL_STARVE, \
             _SMALL_RESERVE: 0 turns one off; \
             COROQ_MARGIN_CARD_CUT: 1 turns it on; COROQ_GIVE_BACK_RESTS=0: what gave little is asked for again as \
             often)"
        );
    });
    let mut r = super::room();
    if super::reserve::look(&r) {
        r = super::caps::room_now();
    }
    let threshold = room::threshold_mb(r.limit_mb);
    let was = PRESSED.load(Relaxed);
    let emergency = room::arena_emergency(r.margin_mb, r.limit_mb, 0);
    let low = room::margin_pressed(r.margin_mb, r.limit_mb, was);
    let now = if *hysteresis::ENABLED {
        static WATCH: Mutex<hysteresis::LowMargin> = Mutex::new(hysteresis::LowMargin::new());
        WATCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
            .sustained(Instant::now(), low, emergency)
    } else {
        low
    };
    PRESSED.store(now, Relaxed);
    if now && !was {
        OWN_GIVEN_MB.store(u64::MAX, Relaxed);
    }
    if now != was {
        tracing::info!(
            "commit margin: {} the threshold: margin {} MB, threshold {} MB, {} of {} MB committed",
            if now { "under" } else { "back over" },
            r.margin_mb,
            threshold,
            r.committed_mb,
            r.limit_mb
        );
    }
    if !low || now {
        pool_budget(&r);
    }
    if card_cut_on() {
        card_budget_cut(&r);
    }
    let mut t = TICKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    t.give = t.give.saturating_add(1);
    t.decommit = t.decommit.saturating_add(1);
    t.line = t.line.saturating_add(1);
    if now && arena_decommit_on() && (!was || t.decommit >= DECOMMIT_EVERY) {
        t.decommit = 0;
        let _hurry = crate::platform::hurry::Hurry::new();
        let bytes = crate::memory::pager::give_up_kept();
        if bytes > 0 {
            tracing::info!(
                "commit margin: the streamed arena's placed pages kept committed decommitted: {} MB, margin {} MB",
                bytes >> 20,
                r.margin_mb
            );
        }
    }
    let again_after = give_again_after(t.gave, emergency, give_rests_on());
    if now && kept_give_way_on() && (!was || t.give >= again_after) {
        t.give = 0;
        let all = !*hysteresis::ENABLED || emergency;
        let (before, [pool, kept, copies], after) = super::give_back_parts(all);
        t.gave = before.saturating_sub(after);
        OWN_GIVEN_MB.store((pool + kept + copies) >> 20, Relaxed);
        tracing::info!(
            "commit margin: given back ahead of a refusal: the snapshot pool {} MB, the kept mip textures {} MB, cold \
             host copies of title textures {} MB, private bytes {} -> {} MB; margin {} MB",
            pool >> 20,
            kept >> 20,
            copies >> 20,
            before >> 20,
            after >> 20,
            r.margin_mb
        );
    }
    drop(t);
    last_state(&r, threshold, now);
    let mut t = TICKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if t.line >= LINE_EVERY {
        t.line = 0;
        let kept = KEPT_DROPPED.swap(0, Relaxed);
        let [refused, refused_bytes] = ARENA_REFUSED.each_ref().map(|c| c.swap(0, Relaxed));
        if kept > 0 || refused > 0 {
            tracing::info!(
                "commit margin: in the last {LINE_EVERY} s, kept mip textures given way {} MB, the streamed arena's \
                 hand-outs refused near the limit {refused} ({} MB); margin {} MB",
                kept >> 20,
                refused_bytes >> 20,
                r.margin_mb
            );
        }
    }
}

fn last_state_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_LAST_STATE").map_or(true, |v| v.trim() != "0"))
}

fn last_state(r: &room::Room, threshold: u64, pressed: bool) {
    if !last_state_on() {
        return;
    }
    let mb = |b: u64| b >> 20;
    let at = START.get_or_init(Instant::now).elapsed().as_secs();
    let pool = crate::memory::pager::pool().map_or_else(
        || "none yet".to_owned(),
        |(used, budget, own)| {
            let starved = POOL_WATCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner).starved_s;
            let watched = match LAST_WATCHED.load(Relaxed) {
                x if x == room::Watched::Held as u8 => "held in the arena's emergency",
                x if x == room::Watched::Yielded as u8 => "given back to a starved title",
                _ => "the budget's rule",
            };
            format!(
                "{} MB used of a budget of {} MB (its own {} MB), starved {starved} s, the watch: {watched}",
                mb(used),
                mb(budget),
                mb(own)
            )
        },
    );
    let (in_flight, waits, waited_ms, last) = crate::pipeline::compile_slots();
    let (held_back, dropped) = crate::pipeline::emergency_holds();
    let (driver_held, holds) = super::driver_work::state();
    let text = format!(
        "Indica: the engine's state at {at} s of its watch\n\
         commit: margin {} MB, {} of {} MB committed (the tightest of the PC's and the job's), the process {} MB \
         private; the threshold {threshold} MB, under it {}\n\
         the title's stream pool: {pool}; refused for the budget since the start {}\n\
         pipelines: {in_flight} creations in flight{}; waits for the commit's slots {waits} ({waited_ms} ms in all); \
         held back in the emergency {held_back}, draws and dispatches dropped meanwhile {dropped}\n\
         the driver's background work: {} ({holds} holds since the start; the hold: {})\n\
         the commit reserve: {}\n\
         the page file: {}\n\
         the D3D runtime's background threads: {}\n\
         the retire of finished lists: {}\n\
         title submissions sent in groups: {}\n\
         {}",
        r.margin_mb,
        r.committed_mb,
        r.limit_mb,
        mb(super::private()),
        if pressed { "yes" } else { "no" },
        crate::memory::pager::budget_refusals(),
        last.map_or_else(String::new, |(name, ms)| format!(", the last begun {name} {ms} ms ago")),
        if driver_held { "held" } else { "the driver's" },
        super::driver_work::availability(),
        super::reserve::said(),
        super::page_file::said(),
        crate::host::background_threads::said(),
        crate::submission::retire::said(),
        crate::host::send_early_said(),
        crate::diag::lock_waits::said(),
    );
    coroq_base::last_state::set(&[&text]);
}

fn pool_budget(r: &room::Room) {
    let Some((used, budget, own)) = crate::memory::pager::pool() else {
        return;
    };
    let mb = |b: u64| b >> 20;
    let refused_now = crate::memory::pager::budget_refusals_with_waits();
    let refused = refused_now.wrapping_sub(REFUSED_SEEN.swap(refused_now, Relaxed));
    if crate::memory::pager::loan::lent() != 0 && !pressed() {
        return;
    }
    let live = pool_budget_live();
    if live && pool_starve_on() {
        pool_watch(r, used, budget, own, refused);
        return;
    }
    let current = match POOL_HELD.load(Relaxed) {
        held if !live && held != 0 => held,
        _ => budget,
    };
    let next = room::pool_budget_step(mb(own), mb(current), mb(used), r.margin_mb, r.limit_mb);
    let next = if super::physical_budgets_on() {
        r.pool_recovery_mb(mb(current), mb(used), next)
    } else {
        next
    };
    let next = if next >= mb(own) { own } else { next << 20 };
    if next == current {
        return;
    }
    if !live {
        POOL_HELD.store(next, Relaxed);
        tracing::info!(
            "commit margin: the title's stream pool budget held at {} MB for this run; the margin asks {} -> {} MB \
             (its own {} MB, {} MB used) for the next start (--stream-budget; COROQ_MARGIN_POOL_BUDGET=0 holds \
             it); margin {} MB",
            mb(budget),
            mb(current),
            mb(next),
            mb(own),
            mb(used),
            r.margin_mb
        );
        return;
    }
    let set = crate::memory::pager::set_pool_budget(next);
    tracing::info!(
        "commit margin: the title's stream pool budget {} -> {} MB (its own {} MB, {} MB used), its categories in the \
         same ratio; margin {} MB",
        mb(budget),
        mb(set),
        mb(own),
        mb(used),
        r.margin_mb
    );
}

fn pool_watch(r: &room::Room, used: u64, budget: u64, own: u64, refused: u64) {
    let mb = |b: u64| b >> 20;
    let bytes = |m: u64| if m >= mb(own) { own } else { m << 20 };
    let mut w = POOL_WATCH
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let fit_before = if w.fit_mb == 0 { mb(budget) } else { w.fit_mb };
    let own_spent = !kept_give_way_on() || OWN_GIVEN_MB.load(Relaxed) < room::OWN_SPENT_MB;
    let mut step = w.step(
        mb(own),
        mb(budget),
        used.div_ceil(1 << 20),
        r.margin_mb,
        r.limit_mb,
        refused,
        own_spent,
    );
    if super::physical_budgets_on() && step.watched == room::Watched::Rule {
        step.fit_mb = r.pool_recovery_mb(fit_before, mb(used), step.fit_mb);
        w.fit_mb = step.fit_mb;
        step.pool_mb = step.fit_mb.max(used.div_ceil(1 << 20).min(mb(budget)));
    }
    let starved_s = w.starved_s;
    let floor = w.floor_mb;
    drop(w);
    let watched = step.watched as u8;
    let was = LAST_WATCHED.swap(watched, Relaxed);
    let stepped = if step.pool_mb == mb(budget) {
        budget
    } else {
        bytes(step.pool_mb)
    };
    let pool = stepped.max(used.min(budget));
    let fit = bytes(step.fit_mb);
    if step.watched == room::Watched::Held {
        if was != watched {
            tracing::warn!(
                "commit margin: the title starved {starved_s} s under a stream pool budget of {} MB ({refused} \
                 hand-outs refused in the last second), and {} MB more would bring the margin ({} MB) to the \
                 arena's emergency: the budgets held, neither raised nor lowered (COROQ_MARGIN_POOL_STARVE)",
                mb(budget),
                room::POOL_YIELD_MB,
                r.margin_mb
            );
        }
        return;
    }
    if pool == budget && step.fit_mb == fit_before {
        return;
    }
    let set = crate::memory::pager::set_pool_budgets(pool, fit);
    if step.watched == room::Watched::Yielded {
        tracing::info!(
            "commit margin: the title starved {starved_s} s under a stream pool budget of {} MB ({refused} hand-outs \
             refused in the last second): its pool and category budgets given back to {} MB (its own {} MB, {} MB \
             used), never lowered under {floor} MB again (COROQ_MARGIN_POOL_STARVE); margin {} MB",
            mb(budget),
            mb(set),
            mb(own),
            mb(used),
            r.margin_mb
        );
    } else {
        tracing::info!(
            "commit margin: the title's stream pool budget {} -> {} MB, never under its use ({} MB used, its own {} \
             MB), its categories in the ratio of {} -> {} MB to its own {} MB; margin {} MB",
            mb(budget),
            mb(set),
            mb(used),
            mb(own),
            fit_before,
            step.fit_mb,
            mb(own),
            r.margin_mb
        );
    }
}

fn card_budget_cut(r: &room::Room) {
    let cut = CARD_CUT.load(Relaxed);
    let Some(f) = crate::memory::card_budget::figures() else {
        return;
    };
    let uncut = (f.budget + cut) >> 20;
    let next = room::card_cut_step(cut >> 20, r.margin_mb, r.limit_mb, uncut) << 20;
    if next == cut {
        return;
    }
    CARD_CUT.store(next, Relaxed);
    tracing::info!(
        "commit margin: the card's budget cut by {} MB ({} MB before; {} -> {} MB), the card's use {} MB; margin {} MB",
        next >> 20,
        cut >> 20,
        uncut,
        uncut - (next >> 20),
        f.used >> 20,
        r.margin_mb
    );
}
