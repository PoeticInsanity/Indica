// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use coroq_hle::diag::turns::Turns;

use super::title_has;

mod levels;
mod sharper;
mod watch;

use watch::Map;
pub(in crate::hooks) use watch::points;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const LOG: &str = "COROQ_SUN_SHADOW_LOG";
const FULL: &str = "COROQ_SUN_SHADOW_FULL";

const HALF_SIZE: usize = 0x328_2450;
const HALF_SIZE_ENTRY: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x58];
const ASKED: (usize, [u8; 8]) = (0x146_E480, [0x48, 0x89, 0xF1, 0xE8, 0xC8, 0x3F, 0xE1, 0x01]);
const SETTINGS: usize = 0x504_C1B0;
const SETTINGS_ENTRY: [u8; 5] = [0xE9, 0x0B, 0x00, 0x00, 0x00];
const SETTINGS_BODY: (usize, [u8; 50]) = (
    0x504_C1C0,
    [
        0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0x15, 0x7B, 0xA8, 0x05, 0x48, 0x8D, 0x15, 0x3E, 0x78, 0x02, 0x00, 0x48,
        0x8B, 0x48, 0x08, 0x48, 0x8B, 0x01, 0x48, 0x8B, 0x40, 0x48, 0x48, 0x39, 0xD0, 0x75, 0x10, 0xE8, 0x29, 0x78, 0x02,
        0x00, 0x48, 0x05, 0x50, 0x04, 0x00, 0x00, 0x48, 0x83, 0xC4, 0x28, 0xC3,
    ],
);
const QUALITY_READ: (usize, [u8; 3]) = (0xCC_38BC, [0x8B, 0x51, QUALITY as u8]);
const PLAYERS: [(usize, &[u8]); 3] =
    [(SETTINGS, &SETTINGS_ENTRY), (SETTINGS_BODY.0, &SETTINGS_BODY.1), (QUALITY_READ.0, &QUALITY_READ.1)];
const KNOWN: [(usize, &[u8]); 5] =
    [(HALF_SIZE, &HALF_SIZE_ENTRY), (ASKED.0, &ASKED.1), PLAYERS[0], PLAYERS[1], PLAYERS[2]];
const QUALITY: usize = 0x50;
const HIGH: i32 = 2;

type HalfSize = extern "system" fn(usize) -> u8;

static BASE: AtomicUsize = AtomicUsize::new(0);
static HALF_SIZE_BODY: AtomicUsize = AtomicUsize::new(0);
static TOLD: AtomicBool = AtomicBool::new(false);
static FORCED: OnceLock<Option<bool>> = OnceLock::new();
static KEPT_NOW: Turns = Turns::of(FULL);

fn keep_whole_with(forced: Option<bool>, menu: bool) -> bool {
    forced.unwrap_or(menu)
}

fn forced_by(value: Option<&str>) -> Option<bool> {
    value.map(|value| kept(Some(value)))
}

extern "system" fn half_size(object: usize) -> u8 {
    let original: HalfSize = unsafe { std::mem::transmute(HALF_SIZE_BODY.load(Acquire)) };
    let half = original(object);
    let base = BASE.load(Acquire);
    let map = match half {
        0 => Map::Whole,
        _ if keep_whole_with(FORCED.get().copied().flatten(), coroq_hle::nr::candy::keep_sun_map())
            && KEPT_NOW.on()
            && unsafe { quality(base) } >= HIGH =>
        {
            Map::KeptWhole
        }
        _ => Map::Half,
    };
    if TOLD.load(Relaxed) {
        unsafe { watch::frame(base, object, map) };
    }
    if map == Map::KeptWhole { 0 } else { half }
}

unsafe fn quality(base: usize) -> i32 {
    let settings: extern "system" fn() -> usize = unsafe { std::mem::transmute(base + SETTINGS) };
    unsafe { ((settings() + QUALITY) as *const i32).read_volatile() }
}

fn told(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn kept(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        return;
    }
    sharper::install(base);
    levels::install(base);
    let asked = |switch: &str| std::env::var(switch).ok();
    let told = told(asked(LOG).as_deref());
    let forced = forced_by(asked(FULL).as_deref());
    // F10 can enable the full map after launch, independently of the logging switch.
    if let Err(why) = unsafe { title_has(base, &KNOWN).and_then(|()| title_has(base, &watch::KNOWN)) } {
        tracing::warn!("sun shadows: {why}: left to the title and not told ({LOG}, {FULL})");
        return;
    }
    BASE.store(base, Release);
    TOLD.store(told, Relaxed);
    let _ = FORCED.set(forced);
    let hook = half_size as *const () as usize;
    match unsafe { coroq_loader::detour(base + HALF_SIZE, &HALF_SIZE_ENTRY, &[], hook, &HALF_SIZE_BODY) } {
        Ok(()) if forced == Some(true) => tracing::info!(
            "sun shadows: in high and ultra quality their map stays whole where the title halves it, at night, indoors and under a low sun ({FULL}=1)"
        ),
        Ok(()) => tracing::debug!("hook: the size of the sun's shadow map at title+{HALF_SIZE:#x}"),
        Err(e) => tracing::warn!("sun shadows: title+{HALF_SIZE:#x} not hooked, left to the title and not told: {e}"),
    }
}

#[cfg(test)]
fn a_title() -> (usize, usize) {
    use super::title_image::{with_pages, write};
    use watch::{DAY, FILTERED, FRAME, FRAMES, POINTS, SOFTNESS, SUN, TIER};
    let pages = [
        0x1000..0x3000,
        0x504_C000..0x504_D000,
        0x84D_D000..0x84D_F000,
        0x84E_2000..0x84E_6000,
        0x852_7000..0x852_8000,
        0x861_7000..0x861_8000,
        0xAB4_9000..0xAB4_A000,
    ];
    let base = with_pages(0xAB4_A000, &pages);
    let (object, settings) = (base + 0x1000, base + 0x2000);
    write(object + TIER, &2i32.to_le_bytes());
    write(base + SETTINGS, &[&[0x48, 0xB8][..], &settings.to_le_bytes(), &[0xC3]].concat());
    write(settings + QUALITY, &HIGH.to_le_bytes());
    write(base + FILTERED, &3i32.to_le_bytes());
    write(base + DAY, &0.75f32.to_le_bytes());
    write(base + SOFTNESS, &0.25f32.to_le_bytes());
    write(base + SUN, &[0.53f32.to_le_bytes(), 10.0f32.to_le_bytes()].concat());
    for (k, metres) in [0.004f32, 0.016, 0.06, 0.3, 0.003, 0.012, 0.05, 0.2].into_iter().enumerate() {
        write(base + FRAMES + FRAME * (k / 4) + POINTS + 4 * (k % 4), &metres.to_le_bytes());
    }
    (base, object)
}

#[cfg(test)]
mod tests {
    use super::super::title_image;
    use super::*;

    #[test]
    fn the_map_stays_whole_only_where_it_is_asked_and_the_player_chose_a_sharp_one() {
        extern "system" fn as_the_object_says(object: usize) -> u8 {
            unsafe { (object as *const u8).read_volatile() }
        }
        let (base, object) = a_title();
        BASE.store(base, Release);
        HALF_SIZE_BODY.store(as_the_object_says as *const () as usize, Release);
        TOLD.store(true, Relaxed);
        let answers = |quality: i32| {
            title_image::write(base + 0x2000 + QUALITY, &quality.to_le_bytes());
            [0u8, 1].map(|half| {
                title_image::write(object, &[half]);
                half_size(object)
            })
        };
        assert_eq!([0, 1, 2, 3].map(answers), [[0, 1]; 4], "the title's own answers");
        use coroq_hle::nr::candy::{SUN_MAP, ask};
        ask([(SUN_MAP, 0.0)]);
        assert_eq!([0, 1, 2, 3].map(answers), [[0, 1]; 4], "menu default off");
        ask([(SUN_MAP, 1.0)]);
        assert_eq!([0, 1, 2, 3].map(answers), [[0, 1], [0, 1], [0, 0], [0, 0]], "menu on enables live");
        ask([(SUN_MAP, 0.0)]);
        assert_eq!([0, 1, 2, 3].map(answers), [[0, 1]; 4], "menu off again");
        assert!(keep_whole_with(Some(true), false));
        assert!(!keep_whole_with(Some(false), true));
        assert!(keep_whole_with(None, true));
        assert!(!keep_whole_with(None, false));
        assert_eq!([None, Some("1"), Some(" 1 "), Some("0"), Some("")].map(forced_by), [None, Some(true), Some(true), Some(false), Some(false)]);
        FORCED.set(Some(true)).unwrap();
        assert_eq!([0, 1, 2, 3].map(answers), [[0, 1], [0, 1], [0, 0], [0, 0]], "an explicit env override forces the full map");
    }

    #[test]
    fn the_title_asks_once_a_frame_and_sizes_its_maps_by_the_same_setting() {
        for (rva, bytes) in KNOWN {
            title_image::assert_holds(rva, bytes);
        }
        title_image::assert_aims(&[
            (HALF_SIZE, ASKED.0 + 4, 0),
            (SETTINGS_BODY.0, SETTINGS + 1, 0),
            (SETTINGS, 0xCC_1F5F, 0),
        ]);
    }

    #[test]
    fn it_is_told_unless_turned_off_and_changed_only_when_asked() {
        assert_eq!([None, Some("1"), Some(""), Some("0"), Some(" 0 ")].map(told), [true, true, true, false, false]);
        assert_eq!([None, Some("1"), Some(" 1 "), Some(""), Some("0")].map(kept), [false, true, true, false, false]);
    }
}
