// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use super::{FLAG_SPLIT_2D, GROUPS_PER_PART, counted, guard, unwritten};
use crate::diag::turns::Turns;
use crate::host::middle::{self, fog, hashed};
use crate::pipeline::host::HostPipeline;
use crate::presentation::upscale::raw_shadows;
use crate::raytracing::absent;
use crate::submission::frame;
use crate::textures::views::byte_offset;

pub(crate) const SWITCH: &str = "COROQ_INDIRECT_WHOLE";
pub(crate) const LEAST: u32 = 1 << 20;
const AFTER_THE_FOG: [u64; 2] = [0x1a90_e862_51be_0059, 0x731a_3917_1b56_8298];

static TURNS: Turns = Turns::of(SWITCH);
static LEFT_OUT: AtomicU64 = AtomicU64::new(0);
static AT_REST: AtomicU64 = AtomicU64::new(0);
static MADE_AGAIN: AtomicU64 = AtomicU64::new(0);
const GONE: u64 = 8;

#[cfg(test)]
pub(crate) static CARD_FOR_TEST: OnceLock<u32> = OnceLock::new();
#[cfg(test)]
pub(crate) static NEW_FOR_TEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn wanted(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim), Some("0" | "off" | "false"))
}

fn most_at_once() -> u32 {
    #[cfg(test)]
    if let Some(&most) = CARD_FOR_TEST.get() {
        return most;
    }
    let told = crate::host::host().and_then(|host| byte_offset::options22(&host.device).ok());
    told.map_or(GROUPS_PER_PART, |options| options.most_groups)
}

fn why_not(asked: bool, most: u32, guarded: bool, watched: bool) -> Option<&'static str> {
    [
        (!asked, "turned off"),
        (most < LEAST, "the card or its driver does not take that many groups at once"),
        (guarded, "COROQ_INDIRECT_GUARD bounds every launch to 65,535 groups"),
        (!watched, "COROQ_INDIRECT_MISSING_GUARD=0 leaves them without a bound when a program is missing"),
    ]
    .into_iter()
    .find_map(|(not, why)| not.then_some(why))
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let most = most_at_once();
        let why = why_not(wanted(std::env::var(SWITCH).ok().as_deref()), most, guard::decided(), unwritten::on());
        tracing::info!(
            target: "coroq_gpu::host",
            on = why.is_none(),
            most,
            "indirect launches past 65,535 groups: {} ({SWITCH}: on by default where the card takes {LEAST} groups at once, \
             0 as before)",
            why.map_or_else(
                || "each is sent whole, with the title's own numbers, without a bound and a wait of ours".to_owned(),
                |why| format!("each runs in parts, bounded first: {why}")
            )
        );
        why.is_none()
    })
}

fn from_now(until: &AtomicU64) {
    until.fetch_max(frame::current() + unwritten::KEPT, Relaxed);
}

fn lasts(until: &AtomicU64) -> bool {
    let until = until.load(Relaxed);
    until != 0 && frame::current() <= until
}

pub(crate) fn left_out() {
    from_now(&LEFT_OUT);
}

pub(crate) fn one_was_left_out() -> bool {
    lasts(&LEFT_OUT)
}

pub(crate) fn rests() {
    from_now(&AT_REST);
}

pub(crate) fn light_rests() -> bool {
    lasts(&AT_REST)
}

fn new_in_parts() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let parts = std::env::var("COROQ_INDIRECT_NEW_IN_PARTS").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on = parts,
            "indirect launches past 65,535 groups, in the {} frames after a reset of the title's renderer, and after a program \
             starts to run or runs again: {} (COROQ_INDIRECT_NEW_IN_PARTS: on unless 0)",
            unwritten::KEPT,
            if parts {
                "each runs in parts, bounded first and behind a wait, as what it reads may not be written yet"
            } else {
                "sent whole as in any other frame"
            }
        );
        parts
    })
}

pub(crate) fn renderer_made_again() {
    super::numbers::renderer_made_again();
    if new_in_parts() {
        from_now(&MADE_AGAIN);
    }
}

pub(super) fn ran_since(runs: &mut BTreeMap<u64, [u64; 2]>, program: u64, frame: u64) -> u64 {
    let [since, last] = runs.entry(program).or_insert([frame; 2]);
    if frame > *last + GONE {
        *since = frame;
    }
    *last = frame.max(*last);
    frame.saturating_sub(*since)
}

fn new_here(p: &HostPipeline) -> bool {
    #[cfg(test)]
    if !NEW_FOR_TEST.load(Relaxed) {
        return lasts(&MADE_AGAIN);
    }
    static RUNS: Mutex<BTreeMap<u64, [u64; 2]>> = Mutex::new(BTreeMap::new());
    if !new_in_parts() {
        return false;
    }
    let runs = || RUNS.lock().unwrap_or_else(|e| e.into_inner());
    let ran = program(p).map_or(0, |program| ran_since(&mut runs(), program, frame::current()));
    lasts(&MADE_AGAIN) || ran < unwritten::KEPT
}

pub(crate) fn program(p: &HostPipeline) -> Option<u64> {
    p.stages.first().and_then(|stage| hashed(&stage.shader.hash))
}

fn counted(p: &HostPipeline, record: u64, again: bool) -> bool {
    let holds = if again { counted::holds_again } else { counted::holds };
    program(p).is_some_and(|program| holds(program, record))
}

fn may_miss_its_numbers(p: &HostPipeline) -> bool {
    light_rests()
        || raw_shadows::armed()
        || fog::rests::followed() && program(p).is_none_or(|program| AFTER_THE_FOG.contains(&program))
}

pub(crate) fn asks_who_counts() -> bool {
    on() && (light_rests() || middle::asked())
}

pub(crate) fn goes_again(p: &HostPipeline, record: u64) -> bool {
    !middle::asked() || counted(p, record, true)
}

pub(crate) fn goes(p: &HostPipeline, record: u64) -> bool {
    let again = middle::runs_again();
    if !on() {
        return false;
    }
    let new = new_here(p);
    TURNS.on()
        && p.dispatch.split_flags & FLAG_SPLIT_2D == 0
        && !one_was_left_out()
        && !new
        && !absent::walks_left_out()
        && (!(again || may_miss_its_numbers(p)) || counted(p, record, again))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launches_go_whole_unless_turned_off() {
        assert!([None, Some("1"), Some("on"), Some("")].into_iter().all(wanted));
        assert!(![Some("0"), Some(" off "), Some("false")].into_iter().any(wanted));
    }

    #[test]
    fn only_a_card_that_takes_all_a_launch_may_ask_gets_it_whole() {
        assert_eq!(why_not(true, u32::MAX, false, true), None);
        assert_eq!(why_not(true, LEAST, false, true), None);
        for (asked, most, guarded, watched) in [
            (false, u32::MAX, false, true),
            (true, 0, false, true),
            (true, GROUPS_PER_PART, false, true),
            (true, LEAST - 1, false, true),
            (true, u32::MAX, true, true),
            (true, u32::MAX, false, false),
        ] {
            assert!(why_not(asked, most, guarded, watched).is_some(), "{asked} {most} {guarded} {watched}");
        }
    }

    #[test]
    fn a_program_is_new_when_it_starts_and_after_it_was_gone() {
        let mut runs = BTreeMap::new();
        let mut ran = |program, frame| ran_since(&mut runs, program, frame);
        assert_eq!([ran(1, 100), ran(1, 100), ran(1, 101), ran(1, 101 + GONE), ran(2, 101 + GONE)], [0, 0, 1, 1 + GONE, 0]);
        assert_eq!([ran(1, 108), ran(1, 102 + 2 * GONE), ran(1, 103 + 2 * GONE)], [8, 0, 1]);
    }

    #[test]
    fn the_least_a_card_takes_is_above_what_a_picture_asks() {
        const { assert!(LEAST > 8 * super::super::MOST_TILES_WIDE) };
        assert!(super::super::CLAMP_HLSL.contains("GROUPS = 1u << 20;"));
    }
}
