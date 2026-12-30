// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::title_has;

const SWITCH: &str = "COROQ_SHADOW_LEVELS";

const WIDTHS: (usize, [u8; 8]) = (0x63D_EFF8, [0x00, 0x06, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00]);
const WIDTH_READ: (usize, [u8; 14]) =
    (0x1CE_8BC1, [0x89, 0xD0, 0x4C, 0x8D, 0x15, 0x2E, 0x64, 0x6F, 0x04, 0x41, 0x8B, 0x34, 0x82, 0x48]);
const LOW: (u32, u32) = (1536, 1024);

const HALVINGS: (usize, [u8; 19]) = (
    0x328_F660,
    [
        0x31, 0xD2, 0x83, 0xF9, 0x02, 0xB8, 0x02, 0x00, 0x00, 0x00, 0x0F, 0x95, 0xC2, 0x85, 0xC9, 0x0F, 0x45, 0xC2, 0xC3,
    ],
);
const HALVED: (usize, [u8; 18]) = (
    0xCC_3B90,
    [0x8B, 0x8E, 0x4C, 0x01, 0x00, 0x00, 0xE8, 0xC5, 0xBA, 0x5C, 0x02, 0xC4, 0xE2, 0x7A, 0xF7, 0x5C, 0x24, 0x5C],
);
const IF_OTHER_THAN_HIGH: [u8; 3] = [0x0F, 0x95, 0xC2];
const IF_BELOW_HIGH: [u8; 3] = [0x0F, 0x9C, 0xC2];
const TEST_AT: usize = 10;

fn asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

unsafe fn low_below_medium(base: usize) -> Result<(), String> {
    unsafe {
        title_has(base, &[(WIDTHS.0, &WIDTHS.1), (WIDTH_READ.0, &WIDTH_READ.1)])?;
        coroq_loader::patch(base + WIDTHS.0, &LOW.0.to_le_bytes(), &LOW.1.to_le_bytes()).map_err(|e| e.to_string())
    }
}

unsafe fn ultra_not_below_high(base: usize) -> Result<(), String> {
    unsafe {
        title_has(base, &[(HALVINGS.0, &HALVINGS.1), (HALVED.0, &HALVED.1)])?;
        coroq_loader::patch(base + HALVINGS.0 + TEST_AT, &IF_OTHER_THAN_HIGH, &IF_BELOW_HIGH).map_err(|e| e.to_string())
    }
}

pub(super) fn install(base: usize) {
    if !asked(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("shadow quality: Low for the sun and Ultra for see-through surfaces as the title has them ({SWITCH}=0)");
        return;
    }
    match unsafe { low_below_medium(base) } {
        Ok(()) => tracing::info!("shadow quality: the sun's map is {} points wide in Low instead of {}, below Medium's ({SWITCH})", LOW.1, LOW.0),
        Err(why) => tracing::warn!("shadow quality: {why}: Low stays sharper than Medium for the sun ({SWITCH})"),
    }
    match unsafe { ultra_not_below_high(base) } {
        Ok(()) => tracing::info!("shadow quality: the map of see-through surfaces is whole in Ultra as in High, not halved ({SWITCH})"),
        Err(why) => tracing::warn!("shadow quality: {why}: Ultra stays below High for see-through surfaces ({SWITCH})"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image;
    use super::*;

    #[test]
    fn no_level_of_the_sun_is_coarser_than_the_one_below_it() {
        type Size = extern "system" fn(*mut [u32; 2], u32, u32, u8, *mut u32);
        const SIZE: usize = 0x1CE_8BB0;
        let Some((base, _turn)) = title_image::mapped_without_running() else { return };
        let size: Size = unsafe { std::mem::transmute(base + SIZE) };
        let sizes = |rays: u32, half: u8| {
            [0, 1, 2, 3].map(|quality| {
                let mut made = [0; 2];
                size(&mut made, quality, rays, half, std::ptr::null_mut());
                made[0]
            })
        };
        let all = || [sizes(0, 0), sizes(0, 1), sizes(1, 1)];
        assert_eq!(all(), [[1536, 1280, 2048, 4096], [768, 640, 1024, 2048], [1024, 1024, 1024, 2048]], "the title's own");
        unsafe { low_below_medium(base) }.expect("set in order");
        assert_eq!(all(), [[1024, 1280, 2048, 4096], [512, 640, 1024, 2048], [1024, 1024, 1024, 2048]]);
        assert!(all().iter().all(|sizes| sizes.is_sorted()));
        assert!(unsafe { low_below_medium(base) }.is_err(), "a table changed once is not the title's any more");
        unsafe { coroq_loader::patch(base + WIDTHS.0, &LOW.1.to_le_bytes(), &LOW.0.to_le_bytes()) }.expect("as it was");
    }

    #[test]
    fn no_level_of_the_see_through_shadows_is_coarser_than_the_one_below_it() {
        let Some((base, _turn)) = title_image::mapped_without_running() else { return };
        let halvings: extern "system" fn(i32) -> i32 = unsafe { std::mem::transmute(base + HALVINGS.0) };
        let all = || [0, 1, 2, 3].map(|quality| halvings(quality));
        assert_eq!(all(), [2, 1, 0, 1], "the title's own");
        unsafe { ultra_not_below_high(base) }.expect("set in order");
        assert_eq!(all(), [2, 1, 0, 0]);
        assert!(unsafe { ultra_not_below_high(base) }.is_err(), "changed once");
        unsafe { coroq_loader::patch(base + HALVINGS.0 + TEST_AT, &IF_BELOW_HIGH, &IF_OTHER_THAN_HIGH) }.expect("as it was");
    }

    #[test]
    fn the_title_reads_both_where_they_are_changed() {
        for (rva, bytes) in
            [(WIDTHS.0, &WIDTHS.1[..]), (WIDTH_READ.0, &WIDTH_READ.1), (HALVINGS.0, &HALVINGS.1), (HALVED.0, &HALVED.1)]
        {
            title_image::assert_holds(rva, bytes);
        }
        title_image::assert_aims(&[(WIDTHS.0, WIDTH_READ.0 + 5, 0), (HALVINGS.0, HALVED.0 + 7, 0)]);
        assert_eq!(HALVINGS.1[TEST_AT..TEST_AT + 3], IF_OTHER_THAN_HIGH);
        assert_eq!(u32::from_le_bytes(WIDTHS.1[..4].try_into().unwrap()), LOW.0);
    }

    #[test]
    fn both_levels_are_put_in_order_unless_turned_off() {
        assert_eq!([None, Some("1"), Some(""), Some("0"), Some(" 0 ")].map(asked), [true, true, true, false, false]);
    }
}
