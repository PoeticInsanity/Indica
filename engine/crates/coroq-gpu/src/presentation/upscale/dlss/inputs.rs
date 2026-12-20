// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{
    DLSS_AUTO_EXPOSURE, DLSS_DEPTH_INVERTED, DLSS_IS_HDR, DLSS_MV_JITTERED, DLSS_MV_LOW_RES,
    FFX_DEPTH_INVERTED, FFX_DISPLAY_RESOLUTION_MV, FFX_HDR, FFX_MV_JITTERED, halton,
};
use std::sync::OnceLock;

pub(super) fn phases(render: u32, display: u32, spatial: bool) -> i32 {
    if spatial {
        return 1;
    }
    let ratio = display as f32 / render as f32;
    (8.0 * ratio.powf(2.0)) as i32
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
