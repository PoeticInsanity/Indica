// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{
    DLSS_AUTO_EXPOSURE, DLSS_DEPTH_INVERTED, DLSS_IS_HDR, DLSS_MV_JITTERED, DLSS_MV_LOW_RES,
    FFX_DEPTH_INVERTED, FFX_DISPLAY_RESOLUTION_MV, FFX_HDR, FFX_MV_JITTERED, halton,
};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};

const SR_LEAST_PHASES: i32 = 16;
const RR_LEAST_PHASES: i32 = 32;
const OTHER_LEAST_PHASES: i32 = 8;
const NAMED_PHASES: std::ops::RangeInclusive<i32> = 16..=256;
const CYCLE_LINES: u32 = 16;

fn area(render: u32, display: u32) -> f32 {
    let ratio = display as f32 / render.max(1) as f32;
    8.0 * ratio * ratio
}

fn truncated(render: u32, display: u32) -> i32 {
    area(render, display) as i32
}

fn rounded(render: u32, display: u32) -> i32 {
    (area(render, display) - 1e-3).ceil() as i32
}

fn rounding() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_DLSS_JITTER_ROUND").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            least = SR_LEAST_PHASES,
            "DLSS: the jitter cycle answered to the title is 8 times the scale's square rounded up, at least this many \
             positions (COROQ_DLSS_JITTER_ROUND: on unless 0, which keeps the count rounded down)"
        );
        on
    })
}

fn least_phases_by(value: Option<&str>) -> Option<i32> {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off") => None,
        Some(v) => Some(v.parse::<i32>().ok().filter(|n| NAMED_PHASES.contains(n)).unwrap_or(RR_LEAST_PHASES)),
        None => Some(RR_LEAST_PHASES),
    }
}

fn least_phases() -> Option<i32> {
    static LEAST: OnceLock<Option<i32>> = OnceLock::new();
    *LEAST.get_or_init(|| {
        let least = least_phases_by(std::env::var("COROQ_RR_JITTER_PHASES").ok().as_deref());
        tracing::info!(
            least = least.unwrap_or(0),
            "DLSS Ray Reconstruction: the title's jitter cycle has at least this many positions while it runs or is set \
             to run and waits for its guides (COROQ_RR_JITTER_PHASES: 32 by default, 0 keeps the scale's count, a \
             number from 16 to 256 sets it)"
        );
        least
    })
}

pub(super) fn phases_of(render: u32, display: u32, dlss: bool, round: bool, least: Option<i32>) -> i32 {
    let count = if !dlss {
        truncated(render, display).max(OTHER_LEAST_PHASES)
    } else if round {
        rounded(render, display).max(SR_LEAST_PHASES)
    } else {
        truncated(render, display)
    };
    match least {
        Some(least) if dlss => count.max(least),
        _ => count,
    }
}

static ANSWERED: AtomicU32 = AtomicU32::new(0);

pub(super) fn answered() -> u32 {
    ANSWERED.load(Relaxed)
}

#[inline(never)]
pub(super) fn phases(render: u32, output: u32, spatial: bool, dlss: bool, reconstruction: impl FnOnce() -> bool) -> i32 {
    if spatial {
        ANSWERED.store(0, Relaxed);
        return 1;
    }
    let least = if dlss { least_phases().filter(|_| reconstruction()) } else { None };
    let count = phases_of(render, output, dlss, dlss && rounding(), least);
    ANSWERED.store(if dlss { count as u32 } else { 0 }, Relaxed);
    static LAST: AtomicI32 = AtomicI32::new(0);
    static SAID: AtomicU32 = AtomicU32::new(0);
    if LAST.swap(count, Relaxed) != count && SAID.fetch_add(1, Relaxed) < CYCLE_LINES {
        tracing::info!(
            positions = count,
            render,
            output,
            dlss,
            ray_reconstruction = least.is_some(),
            "upscaler: the jitter cycle answered to the title (the first {CYCLE_LINES} changes are said)"
        );
    }
    count
}

pub(super) fn offset(index: i32, count: i32, spatial: bool) -> [f32; 2] {
    if spatial {
        return [0.0; 2];
    }
    let sample = index.rem_euclid(count) + 1;
    [2, 3].map(|base| halton(sample, base) - 0.5)
}

pub(super) fn jitter(dispatch: [f32; 2], negate: bool) -> [f32; 2] {
    let dispatch = dispatch.map(|v| if v.is_finite() { v } else { 0.0 });
    if negate {
        dispatch.map(|v| -v)
    } else {
        dispatch
    }
}

pub(super) fn motion_scale(scale: [f32; 2]) -> [f32; 2] {
    scale.map(|v| if v == 0.0 || !v.is_finite() { 1.0 } else { v })
}

pub(super) fn frame_delta(ms: f32) -> f32 {
    if ms.is_finite() && ms >= 0.0 { ms } else { 16.667 }
}

pub(super) fn exposure_guard_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = exposure_guard_by(
            std::env::var("COROQ_DLSS_EXPOSURE_GUARD")
                .ok()
                .as_deref(),
        );
        tracing::info!(
            on,
            "DLSS: a pre-exposure only when finite and above 0 (COROQ_DLSS_EXPOSURE_GUARD)"
        );
        on
    })
}

fn exposure_guard_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(super) fn pre_exposure(value: f32, guard: bool) -> f32 {
    let usable = if guard {
        value.is_finite() && value > 0.0
    } else {
        value != 0.0
    };
    if usable { value } else { 1.0 }
}

pub(super) fn feature_flags(ffx: u32, auto_exposure: bool) -> i32 {
    let mut flags = 0;
    if ffx & FFX_HDR != 0 {
        flags |= DLSS_IS_HDR;
    }
    if ffx & FFX_DISPLAY_RESOLUTION_MV == 0 {
        flags |= DLSS_MV_LOW_RES;
    }
    if ffx & FFX_MV_JITTERED != 0 {
        flags |= DLSS_MV_JITTERED;
    }
    if ffx & FFX_DEPTH_INVERTED != 0 {
        flags |= DLSS_DEPTH_INVERTED;
    }
    if auto_exposure {
        flags |= DLSS_AUTO_EXPOSURE;
    }
    flags
}

#[cfg(test)]
mod phase_tests {
    use super::*;

    #[test]
    fn dlss_rounds_up_with_a_16_floor_and_32_under_ray_reconstruction() {
        let modes = [
            ("dlaa", 3840, 16, 32),
            ("ultra_quality", 2960, 16, 32),
            ("quality", 2560, 18, 32),
            ("balanced", 2224, 24, 32),
            ("performance", 1920, 32, 32),
            ("ultra_performance", 1280, 72, 72),
            ("supersampled", 7680, 16, 32),
        ];
        for (mode, render, sr, rr) in modes {
            assert_eq!(phases_of(render, 3840, true, true, None), sr, "{mode} SR");
            assert_eq!(phases_of(render, 3840, true, true, Some(RR_LEAST_PHASES)), rr, "{mode} RR");
        }
        assert_eq!(phases_of(2227, 3840, true, true, None), 24);
        assert_eq!(phases_of(1281, 3840, true, true, None), 72);
        assert_eq!(phases_of(1485, 2560, true, true, None), 24);
        assert_eq!(phases_of(853, 2560, true, true, None), 73);
    }

    #[test]
    fn rounding_off_keeps_the_count_rounded_down() {
        assert_eq!(phases_of(3840, 3840, true, false, None), 8);
        assert_eq!(phases_of(2224, 3840, true, false, None), 23);
        assert_eq!(phases_of(3840, 3840, true, false, Some(RR_LEAST_PHASES)), 32);
    }

    #[test]
    fn other_upscalers_keep_the_truncated_count_with_an_8_floor() {
        for (render, phases) in [(7680, 8), (3840, 8), (2960, 13), (2560, 18), (2224, 23), (1920, 32), (1280, 72)] {
            assert_eq!(phases_of(render, 3840, false, true, None), phases, "render={render}");
            assert_eq!(phases_of(render, 3840, false, true, Some(RR_LEAST_PHASES)), phases, "render={render}");
        }
    }

    #[test]
    fn the_switch_names_off_or_a_count() {
        assert_eq!(least_phases_by(None), Some(32));
        assert_eq!(least_phases_by(Some("")), Some(32));
        assert_eq!(least_phases_by(Some(" on ")), Some(32));
        assert_eq!(least_phases_by(Some("0")), None);
        assert_eq!(least_phases_by(Some(" OFF ")), None);
        assert_eq!(least_phases_by(Some("64")), Some(64));
        assert_eq!(least_phases_by(Some("8")), Some(32));
        assert_eq!(least_phases_by(Some("1000")), Some(32));
    }
}

#[cfg(test)]
mod finite_input_tests {
    use super::{frame_delta, jitter, motion_scale};

    #[test]
    fn inputs_that_are_not_finite_are_replaced() {
        assert_eq!(jitter([f32::NAN, 0.25], false), [0.0, 0.25]);
        assert_eq!(jitter([f32::INFINITY, 0.25], true), [-0.0, -0.25]);
        assert_eq!(motion_scale([0.0, f32::NAN]), [1.0, 1.0]);
        assert_eq!(motion_scale([-2.0, 3.0]), [-2.0, 3.0]);
        assert_eq!(frame_delta(f32::NAN), 16.667);
        assert_eq!(frame_delta(-1.0), 16.667);
        assert_eq!(frame_delta(8.0), 8.0);
    }
}
