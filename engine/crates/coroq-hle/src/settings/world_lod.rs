// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

pub(super) fn marked_writes() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !std::env::var("COROQ_LOD_COPY_SOURCE").is_ok_and(|v| v.trim() == "0"))
}

pub(super) fn mark(v: f32) -> f32 {
    let mut v = v;
    while v.is_finite() && v > f32::MIN_POSITIVE && format!("{v:.2e}").parse::<f32>() == Ok(v) {
        v = f32::from_bits(v.to_bits() - 1);
    }
    v
}

pub(super) const PART_RANGE: std::ops::RangeInclusive<f64> = 0.5..=2.0;
const MOST_SCALE: f64 = 4.0;

static AT: AtomicUsize = AtomicUsize::new(0);
static HELD: AtomicU32 = AtomicU32::new(0);
static BASE: AtomicU32 = AtomicU32::new(0);
static SAID: AtomicU32 = AtomicU32::new(0);
static YIELD_SAID: AtomicU32 = AtomicU32::new(0);
static LAST_YIELDED: AtomicU32 = AtomicU32::new(0);
const MOST_LINES: u32 = 4;
const MOST_YIELD_LINES: u32 = 64;

pub(super) fn at(address: usize) {
    AT.store(address, Ordering::Release);
}

pub(super) fn known() -> bool {
    AT.load(Ordering::Acquire) != 0
}

pub(super) fn scaled(base: f64, part: Option<f64>) -> Option<f64> {
    scaled_with(base, part, marked_writes())
}

fn scaled_with(base: f64, part: Option<f64>, marked: bool) -> Option<f64> {
    let part = part.filter(|p| p.is_finite())?.clamp(*PART_RANGE.start(), *PART_RANGE.end());
    (part != 1.0 && base.is_finite() && base > 0.0).then(|| {
        let scaled = base * part;
        let v = if part > 1.0 { scaled.min(MOST_SCALE.max(base)) } else { scaled } as f32;
        f64::from(if marked { mark(v) } else { v })
    })
}

pub(super) fn hold(value: Option<f64>) {
    let bits = value.map(|v| v as f32).filter(|v| v.is_finite() && *v > 0.0).map_or(0, f32::to_bits);
    HELD.store(bits, Ordering::Relaxed);
}

pub(super) fn hold_over(value: Option<f64>, title: Option<f64>) {
    let bits = title.map(|v| v as f32).filter(|v| v.is_finite() && *v > 0.0).map_or(0, f32::to_bits);
    BASE.store(bits, Ordering::Relaxed);
    hold(value);
}

pub(super) fn yielded(full: f32, title: Option<f32>, level: u8) -> f32 {
    use coroq_gpu::memory::pager::lod_yield::STEPS;
    let base = title.filter(|b| b.is_finite() && *b > 0.0).unwrap_or(1.0);
    if level == 0 || !full.is_finite() || full <= base {
        return full;
    }
    let kept = f32::from(STEPS - level.min(STEPS)) / f32::from(STEPS);
    base + (full - base) * kept
}

fn yielded_bits(full: u32) -> u32 {
    let level = coroq_gpu::memory::pager::lod_yield::level();
    if level == 0 {
        return full;
    }
    let base = BASE.load(Ordering::Relaxed);
    let full_value = f32::from_bits(full);
    let v = yielded(full_value, (base != 0).then(|| f32::from_bits(base)), level);
    if v == full_value {
        return full;
    }
    (if marked_writes() { mark(v) } else { v }).to_bits()
}

#[cfg(test)]
pub(super) fn held() -> Option<f32> {
    let bits = HELD.load(Ordering::Relaxed);
    (bits != 0).then(|| f32::from_bits(bits))
}

pub(super) fn keep() {
    let full = HELD.load(Ordering::Relaxed);
    if full == 0 {
        return;
    }
    let at = AT.load(Ordering::Acquire);
    if at == 0 {
        return;
    }
    let want = yielded_bits(full);
    let cell = at as *mut u32;
    let now = unsafe { cell.read_volatile() };
    if now == want {
        return;
    }
    unsafe { cell.write_volatile(want) };
    let yielding = want != full;
    let last = LAST_YIELDED.swap(if yielding { want } else { 0 }, Ordering::Relaxed);
    let changed = if yielding { last != want } else { last != 0 };
    if changed && YIELD_SAID.fetch_add(1, Ordering::Relaxed) < MOST_YIELD_LINES {
        tracing::info!(
            "draw distance: the world's LOD scale {} -> {} ({} of {} thirds of the distance past the title's own given \
             up for the title's stream pool; the player's choice {})",
            f32::from_bits(now),
            f32::from_bits(want),
            coroq_gpu::memory::pager::lod_yield::level(),
            coroq_gpu::memory::pager::lod_yield::STEPS,
            f32::from_bits(full)
        );
        return;
    }
    if SAID.fetch_add(1, Ordering::Relaxed) < MOST_LINES {
        tracing::info!(
            "draw distance: the world's LOD scale was {} (the title's), held at {}",
            f32::from_bits(now),
            f32::from_bits(want)
        );
    }
}
