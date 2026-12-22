// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::ui::MARGIN;

const SLACK: f32 = 0.98;

#[cfg(feature = "overlay-shot")]
static GIVEN: std::sync::Mutex<Option<(u32, u32)>> = std::sync::Mutex::new(None);

#[cfg(feature = "overlay-shot")]
pub(in crate::overlay) fn give(dpi: (u32, u32)) {
    *GIVEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(dpi);
}

pub(in crate::overlay) fn shown() -> Option<(u32, u32)> {
    #[cfg(feature = "overlay-shot")]
    if let Some(given) = *GIVEN.lock().unwrap_or_else(|e| e.into_inner()) {
        return Some(given);
    }
    crate::host::shown_dpi()
}

pub(in crate::overlay) fn requested(size: [u32; 2], dpi: Option<(u32, u32)>, factor: f32) -> f32 {
    let (dpi, client) = dpi.unwrap_or((96, size[1]));
    let stretch = if client > 0 {
        size[1] as f32 / client as f32
    } else {
        1.0
    };
    let wanted = dpi as f32 / 96.0 * stretch * factor.clamp(0.5, 2.0);
    (wanted * 4.0).round() / 4.0
}

pub(in crate::overlay) fn holds(size: [u32; 2], scale: f32, width: f32) -> bool {
    size[0] as f32 >= (width + 2.0 * MARGIN) * scale
}

pub(in crate::overlay) fn scale_for(
    size: [u32; 2],
    dpi: Option<(u32, u32)>,
    factor: f32,
    unit: [f32; 2],
) -> f32 {
    let fit = SLACK
        * (size[0] as f32 / (unit[0] + 2.0 * MARGIN))
            .min(size[1] as f32 / (unit[1] + 2.0 * MARGIN));
    let quarter = requested(size, dpi, factor);
    let s = if quarter <= fit {
        quarter
    } else {
        (fit * 4.0).floor() / 4.0
    };
    s.clamp(0.5, 4.0)
}
