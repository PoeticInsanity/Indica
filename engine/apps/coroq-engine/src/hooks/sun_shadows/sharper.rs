// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::title_has;
use super::HIGH;

const MAP: &str = "COROQ_SUN_SHADOW_MAP";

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
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image;
    use super::*;

    type Size = extern "system" fn(*mut [u32; 2], u32, u32, u8, *mut u32);
    const SIZE: usize = 0x1CE_8BB0;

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
