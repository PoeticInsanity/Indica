// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::diag::turns::Turns;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_COMPACTION,
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_UPDATE,
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_MINIMIZE_MEMORY,
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PERFORM_UPDATE,
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_BUILD,
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE, D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO,
};

pub(super) const ALLOW_UPDATE: u32 = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_UPDATE.0 as u32;
pub(super) const ALLOW_COMPACTION: u32 = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_COMPACTION.0 as u32;
pub(super) const PREFER_FAST_TRACE: u32 = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE.0 as u32;
pub(super) const PREFER_FAST_BUILD: u32 = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_BUILD.0 as u32;
pub(super) const MINIMIZE_MEMORY: u32 = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_MINIMIZE_MEMORY.0 as u32;
pub(super) const PERFORM_UPDATE: u32 = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PERFORM_UPDATE.0 as u32;

pub(super) const TITLE_FLAGS: u32 = 0x3F;

const SWITCH: &str = "COROQ_RT_FAST_TRACE";
static TURNS: Turns = Turns::of(SWITCH);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Preference {
    Title,
    TopLevels,
    Static,
    FastBuildTops,
}

impl Preference {
    pub(super) fn from_setting(value: Option<&str>, lot: Option<&str>) -> Self {
        let off = |v: &str| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "no" | "false");
        if lot.is_some_and(off) {
            return Preference::Title;
        }
        match value.map(|v| v.trim().to_ascii_lowercase()) {
            Some(v) if off(v.as_str()) => Preference::Title,
            Some(v) if matches!(v.as_str(), "1" | "static" | "all") => Preference::Static,
            Some(v) if matches!(v.as_str(), "top" | "tops" | "top_levels") => Preference::TopLevels,
            _ => Preference::FastBuildTops,
        }
    }

    pub(super) fn get() -> Self {
        static ONCE: OnceLock<Preference> = OnceLock::new();
        *ONCE.get_or_init(|| {
            let value = std::env::var(SWITCH).ok();
            let lot = std::env::var("COROQ_RT_CARD_LOT").ok();
            let preference = Preference::from_setting(value.as_deref(), lot.as_deref());
            tracing::info!(
                ?preference,
                "host ray tracing: build preference {} (COROQ_RT_FAST_TRACE=0|1|top|build, default build: a \
                 fast-trace static bottom level that outgrows the title's slot moves to a slab; COROQ_RT_CARD_LOT)",
                match preference {
                    Preference::Title => "off, every structure is built with the title's flags",
                    Preference::TopLevels => "trace speed for top levels; bottom levels keep the title's flags",
                    Preference::Static =>
                        "trace speed for top levels and for bottom levels built without ALLOW_UPDATE; bottom levels \
                         the title refits keep its flags",
                    Preference::FastBuildTops =>
                        "build speed for top levels, trace speed for bottom levels built without ALLOW_UPDATE; bottom \
                         levels the title refits keep its flags",
                }
            );
            preference
        })
    }

    pub(super) fn now(top: bool, title: u32) -> Self {
        if remade(top, title) && !TURNS.on() { Preference::FastBuildTops } else { Preference::get() }
    }
}

fn remade(top: bool, title: u32) -> bool {
    top && title & (ALLOW_UPDATE | PERFORM_UPDATE) == 0
}

pub(super) fn in_turns(top: bool, title: u32) -> Option<[u32; 2]> {
    let both = || [Preference::get(), Preference::FastBuildTops].map(|preference| host_flags(top, title, preference));
    (remade(top, title) && TURNS.takes_turns()).then(both)
}

type Sizes = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO;

pub(super) fn room_for_both([one, other]: [Sizes; 2]) -> Sizes {
    Sizes {
        ResultDataMaxSizeInBytes: one.ResultDataMaxSizeInBytes.max(other.ResultDataMaxSizeInBytes),
        ScratchDataSizeInBytes: one.ScratchDataSizeInBytes.max(other.ScratchDataSizeInBytes),
        UpdateScratchDataSizeInBytes: one.UpdateScratchDataSizeInBytes.max(other.UpdateScratchDataSizeInBytes),
    }
}

pub(super) fn host_flags(top: bool, title: u32, preference: Preference) -> u32 {
    if preference == Preference::FastBuildTops && top {
        return (title & !PREFER_FAST_TRACE) | PREFER_FAST_BUILD;
    }
    let prefers = match preference {
        Preference::Title => false,
        Preference::TopLevels => top,
        Preference::Static => top || title & ALLOW_UPDATE == 0,
        Preference::FastBuildTops => title & (ALLOW_UPDATE | PERFORM_UPDATE) == 0,
    };
    if prefers { (title & !PREFER_FAST_BUILD) | PREFER_FAST_TRACE } else { title }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fast_build_preference_builds_top_levels_fast_and_traces_static_bottom_levels_fast() {
        let p = Preference::from_setting(Some(" build "), None);
        assert_eq!(p, Preference::FastBuildTops);
        assert_eq!(host_flags(true, PREFER_FAST_TRACE | ALLOW_UPDATE, p), PREFER_FAST_BUILD | ALLOW_UPDATE);
        assert_eq!(host_flags(true, 0, p), PREFER_FAST_BUILD);
        assert_eq!(host_flags(false, PREFER_FAST_BUILD, p), PREFER_FAST_TRACE);
        assert_eq!(host_flags(false, ALLOW_COMPACTION, p), ALLOW_COMPACTION | PREFER_FAST_TRACE);
        assert_eq!(host_flags(false, ALLOW_UPDATE | PREFER_FAST_BUILD, p), ALLOW_UPDATE | PREFER_FAST_BUILD);
        assert_eq!(host_flags(false, PERFORM_UPDATE, p), PERFORM_UPDATE);
    }

    #[test]
    fn the_default_preference_builds_top_levels_fast() {
        assert_eq!(Preference::from_setting(None, None), Preference::FastBuildTops);
        assert_eq!(Preference::from_setting(Some(""), None), Preference::FastBuildTops);
        assert_eq!(Preference::from_setting(None, Some("0")), Preference::Title);
        assert_eq!(Preference::from_setting(Some("build"), Some("0")), Preference::Title);
    }

    #[test]
    fn the_top_level_preference_stays_selectable() {
        let p = Preference::from_setting(Some(" Top "), None);
        assert_eq!(p, Preference::TopLevels);
        assert_eq!(Preference::from_setting(Some("top_levels"), None), Preference::TopLevels);
        assert_eq!(host_flags(true, PREFER_FAST_BUILD, p), PREFER_FAST_TRACE);
        assert_eq!(host_flags(false, PREFER_FAST_BUILD, p), PREFER_FAST_BUILD);
        assert_eq!(Preference::from_setting(Some("static"), None), Preference::Static);
        assert_eq!(Preference::from_setting(Some("off"), None), Preference::Title);
    }

    #[test]
    fn only_a_top_level_made_anew_each_time_takes_turns_and_with_room_for_either() {
        assert!(remade(true, PREFER_FAST_TRACE) && remade(true, 0));
        assert!(![(false, 0), (true, ALLOW_UPDATE), (true, PERFORM_UPDATE)].into_iter().any(|(top, title)| remade(top, title)));
        let of = |[result, scratch, update]: [u64; 3]| Sizes {
            ResultDataMaxSizeInBytes: result,
            ScratchDataSizeInBytes: scratch,
            UpdateScratchDataSizeInBytes: update,
        };
        let both = room_for_both([of([1024, 512, 0]), of([768, 640, 64])]);
        let both = [both.ResultDataMaxSizeInBytes, both.ScratchDataSizeInBytes, both.UpdateScratchDataSizeInBytes];
        assert_eq!(both, [1024, 640, 64]);
    }
}

pub(super) const MINIMIZE_UNDER: u64 = 9 << 30;

pub(super) fn minimize_for(setting: Option<&str>, room: Option<u64>) -> bool {
    match setting.map(|v| v.trim().to_ascii_lowercase()) {
        Some(v) if matches!(v.as_str(), "1" | "on") => true,
        Some(v) if matches!(v.as_str(), "0" | "off") => false,
        _ => room.is_some_and(|room| room > 0 && room < MINIMIZE_UNDER),
    }
}

fn room() -> Option<u64> {
    crate::memory::card_budget::last_budget()
        .map(|(bytes, _)| bytes)
        .or_else(|| Some(crate::memory::ballast::emulated()).filter(|&b| b > 0))
        .or_else(|| Some(crate::host::dedicated_memory()).filter(|&b| b > 0))
}

pub(super) fn minimize() -> bool {
    static ONCE: OnceLock<bool> = OnceLock::new();
    *ONCE.get_or_init(|| {
        let setting = std::env::var("COROQ_RT_MINIMIZE").ok();
        let room = room();
        let on = minimize_for(setting.as_deref(), room);
        tracing::info!(
            on,
            room_mb = room.unwrap_or(0) >> 20,
            under_mb = MINIMIZE_UNDER >> 20,
            "host ray tracing: bottom levels {} (COROQ_RT_MINIMIZE: auto by the card's room, 1 always, 0 never)",
            if on { "built with MINIMIZE_MEMORY" } else { "built as the title asks for memory" }
        );
        on
    })
}

pub(super) fn with_memory(top: bool, flags: u32, minimize: bool) -> u32 {
    if minimize && !top { flags | MINIMIZE_MEMORY } else { flags }
}

static SEEN: AtomicU64 = AtomicU64::new(0);

pub(super) fn note(top: bool, title: u32, host: u32) {
    let bit = 1u64 << ((u32::from(top) << 5) | (title & TITLE_FLAGS & !PERFORM_UPDATE));
    if SEEN.load(Ordering::Relaxed) & bit != 0 || SEEN.fetch_or(bit, Ordering::Relaxed) & bit != 0 {
        return;
    }
    tracing::info!(
        "host ray tracing: the title builds {} levels with flags {:#04x} ({}); the host builds them with {:#04x} ({})",
        if top { "top" } else { "bottom" },
        title & !PERFORM_UPDATE,
        named(title & !PERFORM_UPDATE),
        host & !PERFORM_UPDATE,
        named(host & !PERFORM_UPDATE),
    );
}

fn named(flags: u32) -> String {
    let names = [
        (ALLOW_UPDATE, "ALLOW_UPDATE"),
        (ALLOW_COMPACTION, "ALLOW_COMPACTION"),
        (PREFER_FAST_TRACE, "PREFER_FAST_TRACE"),
        (PREFER_FAST_BUILD, "PREFER_FAST_BUILD"),
        (MINIMIZE_MEMORY, "MINIMIZE_MEMORY"),
        (PERFORM_UPDATE, "PERFORM_UPDATE"),
    ];
    let set: Vec<&str> = names.iter().filter(|(f, _)| flags & f != 0).map(|(_, n)| *n).collect();
    if set.is_empty() { "none".to_owned() } else { set.join(" | ") }
}

const SAMPLED: usize = 0;
const RESULT_TITLE: usize = 1;
const RESULT_HOST: usize = 2;
const SCRATCH_TITLE: usize = 3;
const SCRATCH_HOST: usize = 4;

pub(super) static SIZES: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

pub(super) const SAMPLES: u64 = 4096;

pub(super) fn sampling() -> bool {
    SIZES[SAMPLED].load(Ordering::Relaxed) < SAMPLES
}

pub(super) fn sample(title: (u64, u64), host: (u64, u64)) {
    let n = SIZES[SAMPLED].fetch_add(1, Ordering::Relaxed) + 1;
    if n > SAMPLES {
        return;
    }
    SIZES[RESULT_TITLE].fetch_add(title.0, Ordering::Relaxed);
    SIZES[RESULT_HOST].fetch_add(host.0, Ordering::Relaxed);
    SIZES[SCRATCH_TITLE].fetch_add(title.1, Ordering::Relaxed);
    SIZES[SCRATCH_HOST].fetch_add(host.1, Ordering::Relaxed);
    if matches!(n, 64 | 256 | 1024 | SAMPLES) {
        let at = |i: usize| SIZES[i].load(Ordering::Relaxed);
        let ratio = |a: u64, b: u64| if a == 0 { 1.0 } else { b as f64 / a as f64 };
        tracing::info!(
            "host ray tracing: the first {n} prebuilds the build preference changed size {:.2} MB of structures and \
             {:.2} MB of scratch with the title's flags, {:.2} MB ({:.3}x) and {:.2} MB ({:.3}x) with the host's",
            at(RESULT_TITLE) as f64 / 1048576.0,
            at(SCRATCH_TITLE) as f64 / 1048576.0,
            at(RESULT_HOST) as f64 / 1048576.0,
            ratio(at(RESULT_TITLE), at(RESULT_HOST)),
            at(SCRATCH_HOST) as f64 / 1048576.0,
            ratio(at(SCRATCH_TITLE), at(SCRATCH_HOST)),
        );
    }
}
