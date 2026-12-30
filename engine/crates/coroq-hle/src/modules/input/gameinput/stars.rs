// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{LazyLock, Once};
use std::time::{Duration, Instant};

use super::pins;

pub(crate) const SWITCH: &str = "COROQ_DS_STARS";

const LAMPS: [u8; 6] = [0x00, 0x04, 0x0A, 0x15, 0x1B, 0x1F];

const BLINKING: u32 = LAMPS.len() as u32;

const BLINK: Duration = Duration::from_millis(500);

static LEVEL_AT: AtomicUsize = AtomicUsize::new(0);
static CHOSEN: AtomicBool = AtomicBool::new(false);

fn word(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "on" => Some(true),
        "0" | "off" => Some(false),
        _ => None,
    }
}

pub(crate) fn forced() -> Option<bool> {
    static FORCED: LazyLock<Option<bool>> = LazyLock::new(|| {
        let on = word(&std::env::var(SWITCH).ok()?)?;
        tracing::info!(on, "wanted stars on a DualSense's player lights ({SWITCH})");
        Some(on)
    });
    *FORCED
}

pub(super) fn choose(on: bool) {
    CHOSEN.store(on, Ordering::Relaxed);
}

pub fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "a DualSense's player lights never show them";
    let Some(wanted) = coroq_game::hooks::find_build_hooks(blake3_hex).and_then(|h| h.wanted) else {
        tracing::info!("wanted stars: none for this build: {WITHOUT}");
        return;
    };
    match unsafe { pins::held(base, wanted.pins) } {
        Ok(()) => LEVEL_AT.store(base + wanted.level, Ordering::Release),
        Err(why) => tracing::warn!("wanted stars: not read ({why}): {WITHOUT}"),
    }
}

fn level() -> Option<u32> {
    if !forced().unwrap_or_else(|| CHOSEN.load(Ordering::Relaxed)) {
        return None;
    }
    let at = LEVEL_AT.load(Ordering::Acquire);
    (at != 0).then(|| unsafe { &*(at as *const AtomicU32) }.load(Ordering::Relaxed))
}

fn lamps(level: u32, shown: Duration) -> Option<u8> {
    match level {
        BLINKING => Some(if (shown.as_millis() / BLINK.as_millis()).is_multiple_of(2) { LAMPS[5] } else { LAMPS[0] }),
        _ => LAMPS.get(level as usize).copied(),
    }
}

#[derive(Default)]
pub(super) struct Stars {
    level: u32,
    since: Option<Instant>,
}

impl Stars {
    pub fn lamps(&mut self, seated: bool, now: Instant) -> Option<u8> {
        self.shown(level().filter(|_| seated), now)
    }

    fn shown(&mut self, level: Option<u32>, now: Instant) -> Option<u8> {
        let Some(level) = level else {
            self.since = None;
            return None;
        };
        let since = match self.since {
            Some(since) if self.level == level => since,
            _ => {
                self.level = level;
                said(level);
                *self.since.insert(now)
            }
        };
        lamps(level, now.saturating_duration_since(since))
    }
}

fn said(level: u32) {
    static FIRST: Once = Once::new();
    let mut now = super::pad_effects::logged();
    if level != 0 {
        FIRST.call_once(|| now = true);
    }
    if now {
        tracing::info!(level, "wanted stars: the title's level, on the player lights of the DualSense in use");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_star_lights_one_more_lamp_and_six_make_them_blink() {
        for level in 0..=5 {
            for shown in [0, 499, 500, 10_000] {
                let lit = lamps(level, Duration::from_millis(shown)).unwrap();
                assert_eq!(lit.count_ones(), level);
                assert_eq!(lit, lit.reverse_bits() >> 3, "{level}: the same from both sides");
            }
        }
        let six = |shown| lamps(6, Duration::from_millis(shown));
        assert_eq!([0, 499, 500, 999, 1000].map(six), [0x1F, 0x1F, 0, 0, 0x1F].map(Some));
        for unknown in [7, 255, u32::MAX] {
            assert_eq!(lamps(unknown, Duration::ZERO), None);
        }
    }

    #[test]
    fn a_new_level_starts_lit_and_a_pad_out_of_its_seat_shows_none() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut stars = Stars::default();
        assert_eq!(stars.shown(None, at(0)), None);
        assert_eq!(stars.shown(Some(0), at(0)), Some(0));
        assert_eq!(stars.shown(Some(2), at(700)), Some(0x0A));
        assert_eq!(stars.shown(Some(6), at(1300)), Some(0x1F));
        assert_eq!(stars.shown(Some(6), at(1799)), Some(0x1F));
        assert_eq!(stars.shown(Some(6), at(1800)), Some(0));
        assert_eq!(stars.shown(Some(6), at(2300)), Some(0x1F));
        assert_eq!(stars.shown(None, at(2900)), None);
        assert_eq!(stars.shown(Some(6), at(2900)), Some(0x1F), "lit first, whenever it comes back");
        assert_eq!(stars.shown(Some(7), at(3000)), None);
    }

    #[test]
    fn the_switch_takes_its_words_and_leaves_the_rest_to_the_setting() {
        assert_eq!([" 1 ", "ON", "0", " Off"].map(word), [Some(true), Some(true), Some(false), Some(false)]);
        assert_eq!(["", "2", "stars"].map(word), [None; 3]);
    }

    #[test]
    fn the_level_is_read_only_where_the_titles_code_writes_it() {
        let wanted = coroq_game::hooks::find_build_hooks(pins::file::TITLE).unwrap().wanted.unwrap();
        if let Some(file) = pins::file::here() {
            file.holds(wanted.pins.iter().map(|pin| (pin.rva, pin.bytes)));
        }
        let first = wanted.pins.iter().map(|pin| pin.rva).min().unwrap();
        let last = wanted.pins.iter().map(|pin| pin.rva + pin.bytes.len()).max().unwrap();
        let mut code = vec![0u8; last - first];
        let base = |code: &Vec<u8>| code.as_ptr().addr().wrapping_sub(first);
        assert!(unsafe { pins::held(base(&code), wanted.pins) }.is_err());
        for pin in wanted.pins {
            code[pin.rva - first..][..pin.bytes.len()].copy_from_slice(pin.bytes);
        }
        assert_eq!(unsafe { pins::held(base(&code), wanted.pins) }, Ok(()));
        let end = code.len() - 1;
        code[end] ^= 1;
        let why = unsafe { pins::held(base(&code), wanted.pins) }.unwrap_err();
        assert!(why.contains("title+0x88b7e7") && why.contains("title+0x7446558"), "{why}");
    }
}
