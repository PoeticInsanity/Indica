// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use coroq_hle::diag::turns::Turns;

use super::super::title_has;
use super::{HIGH, PLAYERS, quality, watch};

const MAP: &str = "COROQ_SUN_SHADOW_MAP";
const SPLIT: &str = "COROQ_SUN_SHADOW_SPLIT";
const EDGES: &str = "COROQ_SUN_SHADOW_EDGES";

const WIDTHS: (usize, [u8; 16]) =
    (0x63D_EFF8, [0x00, 0x06, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00]);
const WIDTH_READ: (usize, [u8; 23]) = (
    0x1CE_8BB7,
    [
        0xBE, 0x00, 0x04, 0x00, 0x00, 0x83, 0xFA, 0x03, 0x77, 0x0D, 0x89, 0xD0, 0x4C, 0x8D, 0x15, 0x2E, 0x64, 0x6F, 0x04,
        0x41, 0x8B, 0x34, 0x82,
    ],
);
const TITLES: u32 = 2048;
const WIDER: u32 = 3072;

const SPLITS: usize = 0xCC_1690;
const FOLLOWED: usize = 0x2E_E0F0;

static BASE: AtomicUsize = AtomicUsize::new(0);
static SPLIT_ASKED: Asked = Asked {
    switch: SPLIT,
    known: 0.5..=0.95,
    call: Call {
        code: (0x146_E061, &[0xC5, 0xF8, 0x28, 0xC6, 0xE8, 0x26, 0x36, 0x85, 0xFF]),
        to: (SPLITS, &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xC8, 0x01, 0x00, 0x00]),
    },
    value: AtomicU32::new(0),
    turns: Turns::of(SPLIT),
};
static EDGES_ASKED: Asked = Asked {
    switch: EDGES,
    known: 1.0..=3.0,
    call: Call {
        code: (
            0x98_1419,
            &[
                0xC5, 0xFA, 0x10, 0x0D, 0x17, 0xC9, 0xB5, 0x07, 0xC5, 0xFA, 0x10, 0x15, 0xAF, 0x5A, 0x64, 0x05, 0x48, 0x8D,
                0x4C, 0x24, 0x40, 0xE8, 0xBD, 0xCC, 0x96, 0xFF,
            ],
        ),
        to: (FOLLOWED, &[0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xE0, 0x00, 0x00, 0x00]),
    },
    value: AtomicU32::new(0),
    turns: Turns::of(EDGES),
};

struct Call {
    code: (usize, &'static [u8]),
    to: (usize, &'static [u8]),
}

struct Asked {
    switch: &'static str,
    known: RangeInclusive<f32>,
    call: Call,
    value: AtomicU32,
    turns: Turns,
}

impl Call {
    unsafe fn take(&self, base: usize, hook: usize) -> Result<(), String> {
        let (at, code) = self.code;
        let call: &[u8; 5] = code.last_chunk().ok_or("no call")?;
        unsafe {
            title_has(base, &PLAYERS)?;
            title_has(base, &[self.code, self.to])?;
            coroq_loader::call_site(base + at + code.len() - call.len(), call, hook).map_err(|e| e.to_string())
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Reach {
    pub(super) split: Option<f32>,
    pub(super) edges: Option<f32>,
}

impl Reach {
    pub(super) fn now(base: usize) -> Self {
        Self { split: SPLIT_ASKED.now(base), edges: EDGES_ASKED.now(base) }
    }
}

impl fmt::Display for Reach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(weight) = self.split {
            write!(f, ", cascades cut at {weight}")?;
        }
        if let Some(times) = self.edges {
            write!(f, ", the first one {times} times wider around a character")?;
        }
        Ok(())
    }
}

impl Asked {
    fn now(&self, base: usize) -> Option<f32> {
        let value = f32::from_bits(self.value.load(Relaxed));
        (value != 0.0 && self.turns.on() && unsafe { quality(base) } >= HIGH).then_some(value)
    }

    fn install(&self, base: usize, hook: usize, does: &str) {
        let Some(asked) = number(std::env::var(self.switch).ok().as_deref(), &self.known) else { return };
        let placed = asked.and_then(|value| {
            self.value.store(value.to_bits(), Relaxed);
            unsafe { self.call.take(base, hook) }.map(|()| value)
        });
        match placed {
            Ok(value) => {
                watch::tell_more();
                tracing::info!("sun shadows: in high and ultra quality, {does} ({}={value})", self.switch);
            }
            Err(why) => {
                self.value.store(0, Relaxed);
                tracing::warn!("sun shadows: {why}: left to the title ({})", self.switch);
            }
        }
    }
}

extern "system" fn split(weight: f32) {
    let base = BASE.load(Acquire);
    let title: extern "system" fn(f32) = unsafe { std::mem::transmute(base + SPLITS) };
    title(SPLIT_ASKED.now(base).map_or(weight, |asked| weight.min(asked)));
}

extern "system" fn around_the_followed(sphere: usize, scale: f32, ahead: f32) -> u8 {
    let base = BASE.load(Acquire);
    let title: extern "system" fn(usize, f32, f32) -> u8 = unsafe { std::mem::transmute(base + FOLLOWED) };
    let asked = if scale == 1.0 { EDGES_ASKED.now(base) } else { None };
    title(sphere, asked.unwrap_or(scale), ahead)
}

fn number(value: Option<&str>, known: &RangeInclusive<f32>) -> Option<Result<f32, String>> {
    let asked = value.map(str::trim).filter(|v| !matches!(*v, "" | "0"))?;
    let within = asked.parse().ok().filter(|v| known.contains(v));
    Some(within.ok_or_else(|| format!("{asked} is not a number from {:?} to {:?}", known.start(), known.end())))
}

fn width(value: Option<&str>) -> Result<u32, &str> {
    match value.map(str::trim) {
        None | Some("" | "0" | "2048") => Ok(TITLES),
        Some("3072") => Ok(WIDER),
        Some(other) => Err(other),
    }
}

unsafe fn widen(base: usize) -> Result<(), String> {
    let high = base + WIDTHS.0 + size_of::<u32>() * HIGH as usize;
    unsafe {
        title_has(base, &[(WIDTHS.0, &WIDTHS.1), (WIDTH_READ.0, &WIDTH_READ.1)])?;
        coroq_loader::patch(high, &TITLES.to_le_bytes(), &WIDER.to_le_bytes()).map_err(|e| e.to_string())
    }
}

pub(super) fn install(base: usize) {
    match width(std::env::var(MAP).ok().as_deref()) {
        Ok(TITLES) => {}
        Ok(_) => match unsafe { widen(base) } {
            Ok(()) => tracing::info!("sun shadows: in high quality their map is {WIDER} points wide instead of {TITLES} ({MAP}={WIDER})"),
            Err(why) => tracing::warn!("sun shadows: {why}: their map keeps the title's width ({MAP})"),
        },
        Err(other) => tracing::warn!("sun shadows: their map can be {TITLES} or {WIDER} points wide, not {other} ({MAP})"),
    }
    BASE.store(base, Release);
    SPLIT_ASKED.install(base, split as *const () as usize, "the nearest cascades end farther from the camera");
    EDGES_ASKED.install(
        base,
        around_the_followed as *const () as usize,
        "the first cascade covers more room around the character or the vehicle",
    );
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use super::super::super::title_image;
    use super::super::{QUALITY, QUALITY_READ, SETTINGS};
    use super::*;

    type Size = extern "system" fn(*mut [u32; 2], u32, u32, u8, *mut u32);
    const SIZE: usize = 0x1CE_8BB0;
    const SCALE: usize = 0x84D_DD38;
    const ONE: usize = 0x5FC_6ED8;
    const ENDS: usize = 0x84D_DB40;

    fn one_title_at_a_time() -> MutexGuard<'static, ()> {
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn gives(address: usize) -> Vec<u8> {
        [&[0x48, 0xB8][..], &address.to_le_bytes(), &[0xC3]].concat()
    }

    fn a_title(asked: &Asked, hook: usize) -> (usize, usize) {
        let ((at, code), (to, entry)) = (asked.call.code, asked.call.to);
        let pages = [0x1000, to, at, QUALITY_READ.0, SETTINGS, ONE, SCALE].map(|rva| rva & !0xFFF..(rva & !0xFFF) + 0x1000);
        let base = title_image::with_pages(pages[6].end, &pages);
        let write = |rva: usize, bytes: &[u8]| title_image::write(base + rva, bytes);
        for (rva, bytes) in PLAYERS.into_iter().chain([(at, code), (to, entry)]) {
            write(rva, bytes);
        }
        unsafe { asked.call.take(base, hook) }.expect("taken");
        assert!(unsafe { asked.call.take(base, hook) }.is_err(), "taken once");
        let settings = base + 0x1000;
        write(SETTINGS, &gives(settings));
        (base, settings)
    }

    #[test]
    fn the_cascades_end_farther_through_the_title_s_own_call_when_asked() {
        const KEEPS: [u8; 12] = [0x48, 0x83, 0xEC, 0x38, 0x0F, 0x29, 0x74, 0x24, 0x20, 0x0F, 0x28, 0xF0];
        const LEAVES: [u8; 10] = [0x0F, 0x28, 0x74, 0x24, 0x20, 0x48, 0x83, 0xC4, 0x38, 0xC3];
        let _one = one_title_at_a_time();
        let (base, settings) = a_title(&SPLIT_ASKED, split as *const () as usize);
        let (at, code) = SPLIT_ASKED.call.code;
        let notes = [&[0xF3, 0x0F, 0x11, 0x05][..], &((ENDS - SPLITS - 8) as u32).to_le_bytes(), &[0xC3]].concat();
        for (rva, bytes) in [(at - KEEPS.len(), &KEEPS[..]), (at + code.len(), &LEAVES), (SPLITS, &notes)] {
            title_image::write(base + rva, bytes);
        }
        BASE.store(base, Release);
        SPLIT_ASKED.value.store(0.78f32.to_bits(), Relaxed);
        let frame: extern "system" fn(f32) = unsafe { std::mem::transmute(base + at - KEEPS.len()) };
        let given = |quality: i32, weight: f32| {
            title_image::write(settings + QUALITY, &quality.to_le_bytes());
            frame(weight);
            unsafe { ((base + ENDS) as *const f32).read_volatile() }
        };
        assert_eq!([0, 1, 2, 3].map(|quality| given(quality, 0.9)), [0.9, 0.9, 0.78, 0.78]);
        assert_eq!([0, 1, 2, 3].map(|quality| given(quality, 0.7)), [0.7; 4], "never nearer than the title ends them");
    }

    #[test]
    fn the_title_s_own_sums_end_the_first_cascade_at_9_metres_or_11_instead_of_6() {
        extern "system" fn power(x: f32, y: f32) -> f32 {
            x.powf(y)
        }
        const EVEN: usize = 0xCC_1410;
        const CASCADES: usize = 0x84D_DBE0;
        const POWER: usize = 0x679_46E0;
        let _one = one_title_at_a_time();
        let Some((base, _turn)) = title_image::mapped_without_running() else { return };
        let here = |rva: usize| unsafe { ((base + rva) as *const [u8; 8]).read_volatile() };
        let (power_s, ours) = (here(POWER), (power as *const () as usize).to_le_bytes());
        unsafe { coroq_loader::patch(base + POWER, &power_s, &ours) }.expect("a stand-in");
        unsafe { ((base + CASCADES) as *mut i32).write_volatile(4) };
        let even: extern "system" fn(i32) = unsafe { std::mem::transmute(base + EVEN) };
        let mix: extern "system" fn(f32) = unsafe { std::mem::transmute(base + SPLITS) };
        let ends = |weight: f32| {
            even(4);
            mix(weight);
            let metres = |k: usize| unsafe { ((base + ENDS + 4 * k) as *const f32).read_volatile() };
            [1, 2, 3, 4].map(|k| (10.0 * metres(k)).round() / 10.0)
        };
        assert_eq!(ends(0.96), [3.9, 12.6, 44.4, 176.6]);
        assert_eq!(ends(0.9), [6.4, 17.3, 49.9, 176.6]);
        assert_eq!(ends(0.88), [7.2, 18.9, 51.7, 176.6]);
        assert_eq!(ends(0.83), [9.4, 22.8, 56.3, 176.6]);
        assert_eq!(ends(0.78), [11.5, 26.8, 60.9, 176.6]);
        unsafe { coroq_loader::patch(base + POWER, &ours, &power_s) }.expect("as it was");
    }

    #[test]
    fn the_first_cascade_covers_more_room_only_where_the_title_s_scripts_ask_nothing() {
        const ENTERS: [u8; 7] = [0x48, 0x81, 0xEC, 0x88, 0x00, 0x00, 0x00];
        const LEAVES: [u8; 14] = [0xC5, 0xFA, 0x10, 0x44, 0x24, 0x40, 0x48, 0x81, 0xC4, 0x88, 0x00, 0x00, 0x00, 0xC3];
        const NOTES: [u8; 5] = [0xF3, 0x0F, 0x11, 0x09, 0xC3];
        let _one = one_title_at_a_time();
        let (base, settings) = a_title(&EDGES_ASKED, around_the_followed as *const () as usize);
        let (at, code) = EDGES_ASKED.call.code;
        for (rva, bytes) in [
            (at - ENTERS.len(), &ENTERS[..]),
            (at + code.len(), &LEAVES),
            (FOLLOWED, &NOTES),
            (ONE, &1.0f32.to_le_bytes()),
        ] {
            title_image::write(base + rva, bytes);
        }
        BASE.store(base, Release);
        EDGES_ASKED.value.store(1.5f32.to_bits(), Relaxed);
        let first: extern "system" fn() -> f32 = unsafe { std::mem::transmute(base + at - ENTERS.len()) };
        let given = |quality: i32, scale: f32| {
            title_image::write(settings + QUALITY, &quality.to_le_bytes());
            title_image::write(base + SCALE, &scale.to_le_bytes());
            first()
        };
        assert_eq!([0, 1, 2, 3].map(|quality| given(quality, 1.0)), [1.0, 1.0, 1.5, 1.5]);
        assert_eq!([0, 1, 2, 3].map(|quality| given(quality, 0.6)), [0.6; 4], "a scale its scripts chose is kept");
    }

    #[test]
    fn the_title_calls_there_what_ends_its_cascades_and_what_follows_the_character() {
        for asked in [&SPLIT_ASKED, &EDGES_ASKED] {
            let ((at, code), (to, entry)) = (asked.call.code, asked.call.to);
            title_image::assert_holds(at, code);
            title_image::assert_holds(to, entry);
            title_image::assert_aims(&[(to, at + code.len() - 4, 0)]);
        }
        let (at, _) = EDGES_ASKED.call.code;
        title_image::assert_aims(&[(SCALE, at + 4, 0), (ONE, at + 12, 0)]);
        title_image::assert_holds(ONE, &1.0f32.to_le_bytes());
    }

    #[test]
    fn a_number_out_of_what_is_known_is_refused_and_none_leaves_all_to_the_title() {
        let (split, edges) = (&SPLIT_ASKED.known, &EDGES_ASKED.known);
        for none in [None, Some(""), Some("0"), Some(" 0 ")] {
            assert!(number(none, split).is_none() && number(none, edges).is_none(), "{none:?}");
        }
        assert_eq!(number(Some("0.88"), split), Some(Ok(0.88)));
        assert_eq!(number(Some(" 1.5 "), edges), Some(Ok(1.5)));
        assert_eq!(number(Some("0.2"), split), Some(Err("0.2 is not a number from 0.5 to 0.95".to_owned())));
        for other in ["4", "-1", "NaN", "inf", "wide"] {
            assert!(number(Some(other), edges).is_some_and(|asked| asked.is_err()), "{other}");
        }
    }

    #[test]
    fn the_title_makes_its_high_map_of_3072_points_and_the_others_as_before() {
        let Some((base, _turn)) = title_image::mapped_without_running() else { return };
        let size: Size = unsafe { std::mem::transmute(base + SIZE) };
        let sizes = |rays: u32, half: u8| {
            [0, 1, 2, 3].map(|quality| {
                let mut made = [0; 2];
                size(&mut made, quality, rays, half, std::ptr::null_mut());
                assert_eq!(made[1], 4 * made[0]);
                made[0]
            })
        };
        let all = || [sizes(0, 0), sizes(0, 1), sizes(1, 1)];
        assert_eq!(all(), [[1536, 1280, 2048, 4096], [768, 640, 1024, 2048], [1024, 1024, 1024, 2048]]);
        unsafe { widen(base) }.expect("widened");
        assert_eq!(all(), [[1536, 1280, 3072, 4096], [768, 640, 1536, 2048], [1024, 1024, 1536, 2048]]);
        assert!(unsafe { widen(base) }.is_err(), "a table changed once is not the title's any more");
        let high = base + WIDTHS.0 + 8;
        unsafe { coroq_loader::patch(high, &WIDER.to_le_bytes(), &TITLES.to_le_bytes()) }.expect("as it was");
    }

    #[test]
    fn the_title_reads_the_width_in_the_table_that_is_changed() {
        for (rva, bytes) in [(WIDTHS.0, &WIDTHS.1[..]), (WIDTH_READ.0, &WIDTH_READ.1)] {
            title_image::assert_holds(rva, bytes);
        }
        title_image::assert_aims(&[(WIDTHS.0, WIDTH_READ.0 + 15, 0)]);
        assert_eq!(u32::from_le_bytes(WIDTHS.1[8..12].try_into().unwrap()), TITLES);
    }

    #[test]
    fn the_map_is_the_title_s_unless_a_known_width_is_asked() {
        assert_eq!([None, Some(""), Some("0"), Some("2048")].map(width), [Ok(TITLES); 4]);
        assert_eq!([Some("3072"), Some(" 3072 ")].map(width), [Ok(WIDER); 2]);
        assert_eq!([Some("4096"), Some("1"), Some("on")].map(width), [Err("4096"), Err("1"), Err("on")]);
    }
}
