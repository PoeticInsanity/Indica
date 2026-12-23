// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering::Acquire, Ordering::Release};

use super::title_has;

mod watch;

use watch::Map;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const LOG: &str = "COROQ_SUN_SHADOW_LOG";

const HALF_SIZE: usize = 0x328_2450;
const HALF_SIZE_ENTRY: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x58];
const ASKED: (usize, [u8; 8]) = (0x146_E480, [0x48, 0x89, 0xF1, 0xE8, 0xC8, 0x3F, 0xE1, 0x01]);
const KNOWN: [(usize, &[u8]); 2] = [(HALF_SIZE, &HALF_SIZE_ENTRY), (ASKED.0, &ASKED.1)];

type HalfSize = extern "system" fn(usize) -> u8;

static BASE: AtomicUsize = AtomicUsize::new(0);
static HALF_SIZE_BODY: AtomicUsize = AtomicUsize::new(0);

extern "system" fn half_size(object: usize) -> u8 {
    let original: HalfSize = unsafe { std::mem::transmute(HALF_SIZE_BODY.load(Acquire)) };
    let half = original(object);
    unsafe { watch::frame(BASE.load(Acquire), object, if half == 0 { Map::Whole } else { Map::Half }) };
    half
}

fn on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if !on(std::env::var(LOG).ok().as_deref()) || !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        return;
    }
    if let Err(why) = unsafe { title_has(base, &KNOWN).and_then(|()| title_has(base, &watch::KNOWN)) } {
        tracing::warn!("sun shadows: {why}: their changes are not told ({LOG})");
        return;
    }
    BASE.store(base, Release);
    let hook = half_size as *const () as usize;
    match unsafe { coroq_loader::detour(base + HALF_SIZE, &HALF_SIZE_ENTRY, &[], hook, &HALF_SIZE_BODY) } {
        Ok(()) => tracing::debug!("hook: the size of the sun's shadow map at title+{HALF_SIZE:#x}"),
        Err(e) => tracing::warn!("sun shadows: title+{HALF_SIZE:#x} not hooked, their changes are not told: {e}"),
    }
}

#[cfg(test)]
fn a_title() -> (usize, usize) {
    use super::title_image::{with_pages, write};
    use watch::{DAY, FILTERED, FRAME, FRAMES, POINTS, TIER};
    let base = with_pages(
        0x861_8000,
        &[0x1000..0x2000, 0x84D_D000..0x84D_E000, 0x84E_2000..0x84E_6000, 0x852_7000..0x852_8000, 0x861_7000..0x861_8000],
    );
    let object = base + 0x1000;
    write(object + TIER, &2i32.to_le_bytes());
    write(base + FILTERED, &3i32.to_le_bytes());
    write(base + DAY, &0.75f32.to_le_bytes());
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
    fn the_title_gets_its_own_answer() {
        extern "system" fn as_the_object_says(object: usize) -> u8 {
            unsafe { (object as *const u8).read_volatile() }
        }
        let (base, object) = a_title();
        BASE.store(base, Release);
        HALF_SIZE_BODY.store(as_the_object_says as *const () as usize, Release);
        for answer in [0u8, 1, 1, 0] {
            title_image::write(object, &[answer]);
            assert_eq!(half_size(object), answer);
        }
    }

    #[test]
    fn the_title_asks_once_a_frame_right_after_its_choice() {
        for (rva, bytes) in KNOWN {
            title_image::assert_holds(rva, bytes);
        }
        title_image::assert_aims(&[(HALF_SIZE, ASKED.0 + 4, 0)]);
    }

    #[test]
    fn it_is_told_unless_turned_off() {
        assert!(on(None) && on(Some("1")) && on(Some("")));
        assert!(!on(Some("0")) && !on(Some(" 0 ")));
    }
}
