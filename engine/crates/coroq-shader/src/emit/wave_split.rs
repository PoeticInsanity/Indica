// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock, PoisonError};

use super::{HostShader, by_hash, lower};
use crate::ShaderError;
use crate::dxbc::Container;
use crate::ir::Program;
use crate::native::{NativeProgram, StageIo};
use crate::structure::Structured;

const LOOP_HAZARD: &str = "a group barrier in a loop each lane leaves on its own";
const COUNTER_HAZARD: &str = "multiple returning LDS counter atomics";

thread_local! {
    static CHOSEN: Cell<u8> = const { Cell::new(0) };
}

#[cfg(test)]
thread_local! {
    pub(super) static TEST_GUARD: Cell<Option<bool>> = const { Cell::new(None) };
}

pub(super) fn guard_on() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_GUARD.get() {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| guard_from(std::env::var("COROQ_WAVE_SPLIT_GUARD").ok().as_deref()))
}

fn guard_from(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(super) fn one_console_wave(native: &NativeProgram) -> bool {
    native.wave64 && matches!(native.io, StageIo::Cs(cs) if cs.threads.iter().product::<u32>() == 64)
}

pub(super) fn returning_counters(p: &Program) -> usize {
    p.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|i| matches!(i.name(), "ds_add_rtn_u32" | "ds_sub_rtn_u32"))
        .count()
}

pub(super) fn split_hazards(native: &NativeProgram, p: &Program, st: &Structured, meets: &[usize], split_lds: bool) -> u8 {
    if !one_console_wave(native) {
        return 0;
    }
    let mut hazards = 0;
    if !meets.is_empty()
        && lower::own_loop_blocks(st).is_some_and(|blocks| meets.iter().any(|&b| blocks.get(b) == Some(&true)))
    {
        hazards |= lower::LOOP_BARRIERS;
    }
    if split_lds && returning_counters(p) >= 2 {
        hazards |= lower::SPLIT_LDS_ATOMICS;
    }
    hazards
}

pub(super) fn forget() {
    CHOSEN.set(0);
}

pub(super) fn note(hazards: u8) {
    CHOSEN.set(hazards & (lower::LOOP_BARRIERS | lower::SPLIT_LDS_ATOMICS));
}

fn hazard_text(hazards: u8) -> Option<&'static str> {
    if hazards & lower::LOOP_BARRIERS != 0 {
        Some(LOOP_HAZARD)
    } else if hazards & lower::SPLIT_LDS_ATOMICS != 0 {
        Some(COUNTER_HAZARD)
    } else {
        None
    }
}

pub(super) fn settle(
    c: &Container,
    chosen: HostShader,
    pairs_off: bool,
    pairs: impl FnOnce() -> Result<(HostShader, Option<u32>), ShaderError>,
) -> Result<HostShader, ShaderError> {
    let Some(hazard) = hazard_text(CHOSEN.take()) else {
        return Ok(chosen);
    };
    if !guard_on() || pairs_off {
        super::fired("WAVE-SPLIT-KEPT");
        return Ok(chosen);
    }
    let hash = by_hash::hash(c);
    let _rules = by_hash::enter(by_hash::rules(c));
    let _hash = by_hash::enter_hash(hash);
    let _lowering = by_hash::enter_lowering(by_hash::lowering(c));
    let paired = pairs();
    let host_wave32 = lower::host_max_wave() == 32;
    super::fired(match &paired {
        Ok((_, wave)) if *wave != Some(64) => "WAVE-SPLIT-PAIRS",
        _ if host_wave32 => "WAVE-SPLIT-REFUSED",
        _ => "WAVE-SPLIT-KEPT",
    });
    paired_or_refused(Ok(chosen), Some(paired), hash, host_wave32, hazard)
}

pub(super) fn paired_or_refused<T>(
    chosen: Result<T, ShaderError>,
    paired: Option<Result<(T, Option<u32>), ShaderError>>,
    hash: u64,
    host_wave32: bool,
    hazard: &str,
) -> Result<T, ShaderError> {
    let why = match paired {
        None => return chosen,
        Some(Ok((shader, wave))) if wave != Some(64) => return Ok(shader),
        Some(_) if !host_wave32 => return chosen,
        Some(Err(e @ ShaderError::Unsupported { what: lower::ONLY_DATA, .. })) => return Err(e),
        Some(Ok(_)) => "the paired form asks for 64-lane waves".to_owned(),
        Some(Err(ShaderError::Unsupported { what, .. })) => what.to_owned(),
        Some(Err(e)) => e.to_string(),
    };
    Err(ShaderError::Unsupported {
        offset: 0,
        what: kept_text(format!(
            "program {hash:016x}: {hazard}, in a group of one console wave run as two 32-lane host waves; \
             lane pairs refused: {why}"
        )),
    })
}

fn kept_text(text: String) -> &'static str {
    static KEPT: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(&known) = kept.get(text.as_str()) {
        return known;
    }
    let new: &'static str = Box::leak(text.into_boxed_str());
    kept.insert(new);
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guard_is_on_unless_zero() {
        assert!(guard_from(None));
        assert!(guard_from(Some("1")));
        assert!(guard_from(Some("")));
        assert!(!guard_from(Some("0")));
        assert!(!guard_from(Some(" 0 ")));
    }

    #[test]
    fn the_loop_hazard_is_named_before_the_counter_hazard() {
        assert_eq!(hazard_text(0), None);
        assert_eq!(hazard_text(lower::LOOP_MEET | lower::FIRST_OWN), None);
        assert_eq!(hazard_text(lower::SPLIT_LDS_ATOMICS), Some(COUNTER_HAZARD));
        assert_eq!(hazard_text(lower::LOOP_BARRIERS | lower::SPLIT_LDS_ATOMICS), Some(LOOP_HAZARD));
    }

    #[test]
    fn a_noted_form_keeps_only_the_split_hazards() {
        forget();
        note(lower::LOOP_MEET | lower::SPLIT_LDS_ATOMICS);
        assert_eq!(CHOSEN.get(), lower::SPLIT_LDS_ATOMICS);
        forget();
        assert_eq!(CHOSEN.get(), 0);
    }

    fn refusal(what: &'static str) -> Result<(u32, Option<u32>), ShaderError> {
        Err(ShaderError::Unsupported { offset: 0, what })
    }

    #[test]
    fn the_paired_form_stands_and_a_failed_pairing_refuses_only_on_32_lane_hosts() {
        let hash = 0x0123_4567_89ab_cdef;
        for host32 in [true, false] {
            let choose = |paired| paired_or_refused(Ok(1u32), paired, hash, host32, LOOP_HAZARD);
            assert_eq!(choose(None), Ok(1));
            assert_eq!(choose(Some(Ok((2, Some(32))))), Ok(2));
            for (paired, reason) in [
                (refusal(OTHER), OTHER),
                (refusal("a per-lane descriptor"), "a per-lane descriptor"),
                (Ok((2, Some(64))), "64-lane waves"),
            ] {
                let result = choose(Some(paired));
                if !host32 {
                    assert_eq!(result, Ok(1));
                    continue;
                }
                let Err(ShaderError::Unsupported { what, .. }) = result else {
                    panic!("a refusal on a 32-lane host for {reason}");
                };
                for detail in ["0123456789abcdef", "loop", "32-lane", reason] {
                    assert!(what.contains(detail), "{detail:?} missing from {what:?}");
                }
            }
        }
    }

    const OTHER: &str = "lane pairs: a write to memory other than the thread group's";

    #[test]
    fn a_measured_descriptor_refusal_of_the_paired_form_is_kept_for_the_retry() {
        let only_data = ShaderError::Unsupported { offset: 0x2f, what: lower::ONLY_DATA };
        let paired = || Some(Err(ShaderError::Unsupported { offset: 0x2f, what: lower::ONLY_DATA }));
        assert_eq!(paired_or_refused(Ok(1u32), paired(), 1, true, COUNTER_HAZARD), Err(only_data));
        assert_eq!(paired_or_refused(Ok(1u32), paired(), 1, false, COUNTER_HAZARD), Ok(1));
    }

    #[test]
    fn refused_texts_are_kept_once() {
        let a = kept_text("program 0000000000000001: x".to_owned());
        let b = kept_text("program 0000000000000001: x".to_owned());
        assert!(std::ptr::eq(a, b));
    }
}
