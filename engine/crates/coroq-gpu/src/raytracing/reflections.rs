// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::diag::turns::Turns;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direct {
    FixedUltra,
    AllLevels,
}

impl Direct {
    pub fn for_start(full: Option<&str>, fix: Option<&str>, fixed_ultra: bool) -> Option<Self> {
        if full.map(str::trim) == Some("1") {
            Some(Self::AllLevels)
        } else if fixed_ultra && fix.map(str::trim) != Some("0") {
            Some(Self::FixedUltra)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub shifts: [[u32; 3]; 4],
    pub upscale: u8,
}

impl Grid {
    pub fn direct(self, mode: Direct) -> Option<Self> {
        if self.upscale != 1 || self.shifts != [[1; 3], [1; 3], [1; 3], [0; 3]] {
            return None;
        }
        let shifts = match mode {
            Direct::FixedUltra => self.shifts,
            Direct::AllLevels => [self.shifts[3]; 4],
        };
        Some(Self { shifts, upscale: 0 })
    }
}

const FULL_RESOLUTION_TIER: i32 = 3;

static TIER: AtomicUsize = AtomicUsize::new(0);
static EVERY_TIER: AtomicBool = AtomicBool::new(false);
static WATER: AtomicBool = AtomicBool::new(false);

pub fn traced() -> bool {
    super::structures::traces_for_the_title()
}

pub unsafe fn follow_tier(tier: usize) {
    TIER.store(tier, Ordering::Relaxed);
}

pub fn full_at_every_tier(on: bool) {
    EVERY_TIER.store(on, Ordering::Relaxed);
}

pub fn water_in_full(on: bool) {
    WATER.store(on, Ordering::Relaxed);
}

pub(crate) fn some_in_full() -> bool {
    WATER.load(Ordering::Relaxed) || full_resolution()
}

pub(crate) fn full_resolution() -> bool {
    if EVERY_TIER.load(Ordering::Relaxed) {
        return true;
    }
    let at = TIER.load(Ordering::Relaxed);
    at != 0 && unsafe { (at as *const i32).read_volatile() } == FULL_RESOLUTION_TIER
}

pub const PANES_SWITCH: &str = "COROQ_RR_PANES";

static PANES: Turns = Turns::of(PANES_SWITCH);
static PANES_PROGRAM: AtomicBool = AtomicBool::new(false);
static PANES_FILTERED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn asks_for_our_filter(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.trim() == "ours")
}

pub(crate) fn panes_keep_the_titles_filter() -> bool {
    static OURS: OnceLock<bool> = OnceLock::new();
    !*OURS.get_or_init(|| asks_for_our_filter(std::env::var(PANES_SWITCH).ok().as_deref()))
}

pub(crate) fn panes_program_made() {
    if !PANES_PROGRAM.load(Ordering::Relaxed) {
        PANES_PROGRAM.store(true, Ordering::Relaxed);
    }
}

pub(crate) fn panes_filtered(ours: bool) {
    static SAID: AtomicBool = AtomicBool::new(false);
    PANES_FILTERED[usize::from(ours)].fetch_add(1, Ordering::Relaxed);
    if ours && !SAID.load(Ordering::Relaxed) && !SAID.swap(true, Ordering::Relaxed) {
        tracing::info!(
            "DLSS Ray Reconstruction: while it denoises, a filter of our own adds up the rays of the last pictures on window \
             panes, and forgets them where the reflection changed ({PANES_SWITCH}=ours; without it, the title's own with a ray \
             for every piece; 0: the title's own alone; said once)"
        );
    }
}

pub(crate) fn second(frames: f64) {
    const LINE_EVERY: u64 = 5;
    static SECONDS: AtomicU64 = AtomicU64::new(0);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if !PANES_PROGRAM.load(Ordering::Relaxed) {
        return;
    }
    FRAMES.fetch_add(frames as u64, Ordering::Relaxed);
    if !(SECONDS.fetch_add(1, Ordering::Relaxed) + 1).is_multiple_of(LINE_EVERY) {
        return;
    }
    let frames = FRAMES.swap(0, Ordering::Relaxed).max(1) as f64;
    let [titles, ours] = PANES_FILTERED.each_ref().map(|times| times.swap(0, Ordering::Relaxed) as f64 / frames);
    if titles + ours > 0.0 {
        tracing::info!(
            target: "coroq_gpu::host",
            "reflections on window panes, per frame: {ours:.2} times through our own filter, {titles:.2} through the title's \
             ({PANES_SWITCH})"
        );
    }
}

pub fn panes_have_every_ray() -> bool {
    PANES_PROGRAM.load(Ordering::Relaxed)
        && PANES.on()
        && crate::presentation::upscale::rr::denoising()
        && !full_resolution()
}

pub fn detach_borrowed(first: &mut [usize; 2], second: [usize; 2]) {
    if *first == second {
        *first = [0; 2];
    }
}

pub const SAFE_ROUGHNESS: [f32; 4] = [1.0, 2.0, 1.0, 1.0];
pub const SAFE_REMAP: [f32; 4] = [0.0, 0.25, 0.0, 0.0];

pub fn degenerate(v: [f32; 4]) -> bool {
    v.iter().any(|x| !x.is_finite()) || ((v[1] - v[0]).abs() < 1e-4 && v[0] > 0.5)
}

static FINITE: OnceLock<Vec<(usize, [f32; 4])>> = OnceLock::new();

static SAID: AtomicU32 = AtomicU32::new(0);

fn finite_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub unsafe fn keep_finite(roughness: &[usize], remap: &[usize]) -> Option<u32> {
    if !finite_on(std::env::var("COROQ_RT_ROUGHNESS_GUARD").ok().as_deref()) {
        return None;
    }
    let sites = roughness
        .iter()
        .map(|&at| (at, SAFE_ROUGHNESS))
        .chain(remap.iter().map(|&at| (at, SAFE_REMAP)))
        .collect();
    FINITE.set(sites).ok()?;
    Some(finite_sites())
}

pub fn keep_finite_now() {
    let n = finite_sites();
    if n > 0 && SAID.fetch_add(1, Ordering::Relaxed) < 4 {
        tracing::info!(n, "reflections: a degenerate roughness vector of the title's was kept finite (the first 4 are said)");
    }
}

fn finite_sites() -> u32 {
    let Some(sites) = FINITE.get() else { return 0 };
    let mut n = 0;
    for &(at, safe) in sites {
        let p = at as *mut [f32; 4];
        unsafe {
            if degenerate(p.read_volatile()) {
                p.write_volatile(safe);
                n += 1;
            }
        }
    }
    n
}

pub const PROBES_GUARD_SWITCH: &str = "COROQ_RT_PROBES_GUARD";

pub const PROBE_SIDES: [u32; 3] = [32, 16, 8];

pub const MOST_PROBES: u64 = 1 << 16;

pub fn probe_count(side: u32, [width, height]: [u32; 2]) -> u64 {
    let side = side.max(1);
    u64::from(width.div_ceil(side)) * u64::from(height.div_ceil(side))
}

pub fn probes_within(asked: u32, render: [u32; 2]) -> u32 {
    let mut sides = PROBE_SIDES;
    sides.sort_unstable();
    let widest = sides[sides.len() - 1];
    sides
        .into_iter()
        .filter(|&side| side >= asked)
        .find(|&side| probe_count(side, render) <= MOST_PROBES)
        .unwrap_or(widest)
}

fn guard_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub fn probes_guard_asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| guard_on(std::env::var(PROBES_GUARD_SWITCH).ok().as_deref()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProbesWritten {
    pub asked: u32,
    pub side: u32,
    pub render: [u32; 2],
}

static PROBES_WRITTEN: Mutex<Option<ProbesWritten>> = Mutex::new(None);

pub fn set_probes_written(now: ProbesWritten) -> bool {
    let mut written = PROBES_WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    let changed = *written != Some(now);
    *written = Some(now);
    changed
}

pub fn probes_written() -> Option<ProbesWritten> {
    *PROBES_WRITTEN.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn panes_counted() -> [u64; 2] {
        PANES_FILTERED.each_ref().map(|times| times.load(Ordering::Relaxed))
    }

    #[test]
    fn panes_take_our_filter_only_when_it_is_asked_for() {
        assert!(asks_for_our_filter(Some("ours")) && asks_for_our_filter(Some(" ours ")));
        assert!([None, Some(""), Some("0"), Some("1"), Some("rays")].iter().all(|value| !asks_for_our_filter(*value)));
    }

    #[test]
    fn the_safe_vectors_are_finite_and_the_title_one_is_not() {
        assert!(degenerate([1.0; 4]));
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(degenerate([0.0, 0.25, bad, 0.0]), "{bad}");
        }
        for v in [SAFE_ROUGHNESS, SAFE_REMAP] {
            assert!(!degenerate(v));
            assert!((1.0 / (v[1] - v[0])).is_finite());
        }
        assert!(!degenerate([0.5, 0.75, 1.0, 1.0]));
        assert!(finite_on(None) && !finite_on(Some("0")));
    }

    #[test]
    fn every_level_is_traced_in_full_when_asked_and_only_over_the_title_s_own_grid() {
        let title = Grid { shifts: [[1; 3], [1; 3], [1; 3], [0; 3]], upscale: 1 };
        for fixed_ultra in [false, true] {
            assert_eq!(Direct::for_start(Some(" 1 "), None, fixed_ultra), Some(Direct::AllLevels));
            assert_ne!(Direct::for_start(Some("0"), None, fixed_ultra), Some(Direct::AllLevels));
            assert_ne!(Direct::for_start(None, None, fixed_ultra), Some(Direct::AllLevels));
        }
        assert_eq!(title.direct(Direct::AllLevels), Some(Grid { shifts: [[0; 3]; 4], upscale: 0 }));
        assert_eq!(title.direct(Direct::FixedUltra), Some(Grid { upscale: 0, ..title }));
        let other = Grid { shifts: [[1; 3], [0; 3], [1; 3], [0; 3]], upscale: 1 };
        for mode in [Direct::AllLevels, Direct::FixedUltra] {
            assert_eq!(other.direct(mode), None);
            assert_eq!(Grid { upscale: 0, ..title }.direct(mode), None);
        }
    }

    #[test]
    fn the_probes_stay_within_what_the_title_s_record_names() {
        assert_eq!(probe_count(8, [3840, 2160]), 129_600);
        assert_eq!(probes_within(8, [3840, 2160]), 16);
        assert_eq!(probe_count(16, [3840, 2160]), 32_400);
        assert_eq!(probe_count(8, [2560, 1440]), 57_600);
        assert_eq!(probes_within(8, [2560, 1440]), 8);
        assert_eq!(probe_count(8, [2048, 2048]), MOST_PROBES);
        assert_eq!(probes_within(8, [2048, 2048]), 8);
        assert_eq!(probes_within(8, [2048, 2056]), 16);
        assert_eq!(probe_count(8, [3440, 1441]), 430 * 181);
        assert_eq!(probes_within(8, [3440, 1440]), 16);
        assert_eq!(probes_within(16, [1920, 1080]), 16);
        assert_eq!(probes_within(32, [3840, 2160]), 32);
        assert_eq!(probes_within(8, [5120, 2880]), 16);
        assert_eq!(probes_within(8, [7680, 4320]), 32);
        assert_eq!(probes_within(8, [30720, 17280]), 32);
        for render in [[1280, 720], [1920, 1080], [2560, 1440], [3440, 1440], [3840, 2160], [5120, 2880]] {
            for asked in PROBE_SIDES {
                let side = probes_within(asked, render);
                assert!(side >= asked && PROBE_SIDES.contains(&side));
                assert!(probe_count(side, render) <= MOST_PROBES, "{asked} at {render:?}");
            }
        }
        assert!(guard_on(None) && guard_on(Some("1")) && !guard_on(Some(" 0 ")));
    }
}
