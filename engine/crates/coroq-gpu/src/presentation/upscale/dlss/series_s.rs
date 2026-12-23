// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::Ordering::Relaxed;

use super::{Console, DLSS, FSR, SeriesSFallback, XESS};

pub(super) const TAA: u32 = 6;

pub(super) fn fallback_named(value: Option<&str>) -> Option<SeriesSFallback> {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("" | "fsr") => Some(SeriesSFallback::Temporal),
        Some("nis") => Some(SeriesSFallback::Spatial),
        Some("taau") => Some(SeriesSFallback::Taau),
        Some("console") => Some(SeriesSFallback::Console),
        Some(_) => None,
    }
}

pub(super) fn stands_in() -> bool {
    needs_stand_in(crate::device::console::current(), super::series_s_fallback())
}

fn needs_stand_in(console: Console, fallback: SeriesSFallback) -> bool {
    console == Console::SeriesS && fallback == SeriesSFallback::Temporal
}

pub(super) fn stand_in(ready: impl Fn(u32) -> bool) -> Option<u32> {
    [FSR, DLSS, XESS].into_iter().find(|&upscaler| ready(upscaler))
}

fn opted_in(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

pub(super) fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| opted_in(std::env::var("COROQ_S_TITLE_AA").ok().as_deref()))
}

fn select(
    enabled: bool,
    console: Console,
    upscaler: u32,
    part: f32,
    title_part: f32,
    limited: bool,
    generating: bool,
) -> u32 {
    if enabled
        && console == Console::SeriesS
        && upscaler == DLSS
        && part == 1.0
        && title_part == 1.0
        && !limited
        && !generating
    {
        TAA
    } else {
        upscaler
    }
}

pub(super) fn requested(upscaler: u32) -> u32 {
    if upscaler != DLSS || super::NOT_USED.get().is_some() {
        return upscaler;
    }
    let enabled = enabled();
    select(
        enabled,
        crate::device::console::current(),
        upscaler,
        f32::from_bits(super::ASKED_SCALE.load(Relaxed)),
        super::title_own_scale(),
        enabled && super::dlaa_held(),
        enabled && (super::generating() || crate::presentation::framegen::dlssfg::requested()),
    )
}

#[cfg(test)]
mod tests {
    use super::super::{DEFAULT, OWN, Ready, answer, unhooked_native};
    use super::*;

    const ALL: Ready = Ready { dlss: true, fsr: true, xess: true };
    const NONE: Ready = Ready { dlss: false, fsr: false, xess: false };

    #[test]
    fn only_series_s_needs_a_stand_in_for_its_upscaler() {
        assert_eq!(fallback_named(None), Some(SeriesSFallback::Temporal));
        assert_eq!(fallback_named(Some(" FSR ")), Some(SeriesSFallback::Temporal));
        assert_eq!(fallback_named(Some("nis")), Some(SeriesSFallback::Spatial));
        assert_eq!(fallback_named(Some("taau")), Some(SeriesSFallback::Taau));
        assert_eq!(fallback_named(Some("console")), Some(SeriesSFallback::Console));
        assert_eq!(fallback_named(Some("bicubic")), None);
        assert!(needs_stand_in(Console::SeriesS, SeriesSFallback::Temporal));
        for fallback in [SeriesSFallback::Spatial, SeriesSFallback::Taau, SeriesSFallback::Console] {
            assert!(!needs_stand_in(Console::SeriesS, fallback));
        }
        assert!(!needs_stand_in(Console::SeriesX, SeriesSFallback::Temporal));
    }

    #[test]
    fn the_upscaler_off_keeps_the_consoles_own_on_series_x_and_takes_fsr_on_series_s() {
        assert_eq!(answer(OWN, ALL, false, false, false), (OWN, false));
        assert_eq!(answer(OWN, ALL, false, false, true), (FSR, true));
        assert_eq!(answer(OWN, ALL, false, true, true), (FSR, true));
        assert_eq!(answer(OWN, Ready { fsr: false, ..ALL }, false, false, true), (DLSS, true));
        assert_eq!(answer(OWN, Ready { xess: true, ..NONE }, false, false, true), (XESS, true));
        assert_eq!(answer(OWN, NONE, false, false, true), (OWN, false));
        assert!(unhooked_native(true, OWN, false, false));
        assert!(!unhooked_native(true, OWN, false, true));
        assert!(!unhooked_native(true, OWN, true, false));
        assert!(!unhooked_native(false, OWN, false, false));
    }

    #[test]
    fn a_missing_upscaler_leaves_series_s_with_another_at_the_mode_asked() {
        let amd = Ready { dlss: false, ..ALL };
        assert_eq!(answer(DLSS, amd, false, false, false), (OWN, false));
        assert_eq!(answer(DLSS, amd, false, false, true), (FSR, false));
        assert_eq!(answer(DLSS, ALL, false, false, true), (DLSS, false));
        assert_eq!(answer(DEFAULT, Ready { xess: true, ..NONE }, false, false, false), (OWN, false));
        assert_eq!(answer(DEFAULT, Ready { xess: true, ..NONE }, false, false, true), (XESS, false));
    }

    #[test]
    fn frame_generation_keeps_its_own_order_on_both_consoles() {
        for series_s in [false, true] {
            assert_eq!(answer(OWN, ALL, true, false, series_s), (DLSS, true));
            assert_eq!(answer(OWN, Ready { dlss: false, ..ALL }, true, false, series_s), (FSR, true));
        }
        assert_eq!(answer(OWN, Ready { xess: true, ..NONE }, true, false, false), (OWN, false));
        assert_eq!(answer(OWN, Ready { xess: true, ..NONE }, true, false, true), (XESS, true));
    }
}
