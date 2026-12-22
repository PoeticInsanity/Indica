// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_LOADING_DRAW_WAIT";

const ASKS: usize = 0x4FD_1C2B;
const ASKS_BYTES: [u8; 19] =
    [0x48, 0x8B, 0x0D, 0x3E, 0xC9, 0xAD, 0x04, 0x48, 0x85, 0xC9, 0x74, 0x07, 0xB2, 0x01, 0xE8, 0x52, 0x05, 0x15, 0xFB];
const CALL: usize = ASKS + 14;
const CALL_BYTES: [u8; 5] = [ASKS_BYTES[14], ASKS_BYTES[15], ASKS_BYTES[16], ASKS_BYTES[17], ASKS_BYTES[18]];
const DRAW: usize = 0x12_2190;

const MAKES_POOLS: usize = 0xCB_A720;
const MAKES_POOLS_BYTES: [u8; 15] =
    [0xE8, 0x4B, 0xDA, 0x00, 0x00, 0xE8, 0xE6, 0x3A, 0x00, 0x00, 0xE8, 0x51, 0x68, 0x00, 0x00];
const POOLS_MADE: usize = 0x8FC_017C;
const SAYS_SO: usize = 0xCC_1385;
const SAYS_SO_BYTES: [u8; 14] = [0x48, 0x89, 0x35, 0x3C, 0x24, 0x26, 0x08, 0xC6, 0x05, 0xE9, 0xED, 0x2F, 0x08, 0x01];

static BASE: AtomicUsize = AtomicUsize::new(0);
static SKIPPED: AtomicU64 = AtomicU64::new(0);

fn requested(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

extern "system" fn draw(screens: usize, live: u32) {
    let base = BASE.load(Ordering::Acquire);
    if unsafe { ((base + POOLS_MADE) as *const u8).read_volatile() } != 1 {
        if SKIPPED.fetch_add(1, Ordering::Relaxed) == 0 {
            tracing::info!(
                "loading screen: the title draws it while the pools its draws take from are not made: it is drawn once they are"
            );
        }
        return;
    }
    let skipped = SKIPPED.swap(0, Ordering::Relaxed);
    if skipped != 0 {
        tracing::info!(skipped, "loading screen: the pools are made, it is drawn");
    }
    let original: extern "system" fn(usize, u32) = unsafe { std::mem::transmute(base + DRAW) };
    original(screens, live);
}

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe {
        title_has(base, &[(ASKS, &ASKS_BYTES), (MAKES_POOLS, &MAKES_POOLS_BYTES), (SAYS_SO, &SAYS_SO_BYTES)])?;
        BASE.store(base, Ordering::Release);
        coroq_loader::call_site(base + CALL, &CALL_BYTES, draw as *const () as usize).map_err(|e| e.to_string())
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "a loading screen drawn before the title's pools are made ends the game at its start";
    if !requested(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("loading screen: {WITHOUT} ({SWITCH}=0)");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("loading screen: not placed for this build; {WITHOUT}");
        return;
    }
    match unsafe { place(base) } {
        Ok(()) => tracing::info!(
            "loading screen: not drawn before the title's pools are made, at title+{CALL:#x} ({SWITCH}=0: as before)"
        ),
        Err(e) => tracing::warn!("loading screen: not placed: {e}; {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image::{self, aims_at};
    use super::*;

    const SCREENS: usize = 0x9AA_E570;
    const ENTER: [u8; 4] = [0x48, 0x83, 0xEC, 0x28];
    const LEAVE: [u8; 5] = [0x48, 0x83, 0xC4, 0x28, 0xC3];
    const COUNT_A_DRAW: [u8; 3] = [0xFF, 0x01, 0xC3];

    #[test]
    fn the_loading_screen_is_drawn_once_the_title_says_that_its_pools_are_made() {
        let pages = [DRAW, MAKES_POOLS, SAYS_SO, ASKS, POOLS_MADE, SCREENS].map(|rva| {
            let page = rva & !0xFFF;
            page..page + 0x1000
        });
        let base = title_image::with_pages(pages[5].end, &pages);
        let write = |rva: usize, bytes: &[u8]| title_image::write(base + rva, bytes);
        write(ASKS - ENTER.len(), &ENTER);
        write(ASKS, &ASKS_BYTES);
        write(ASKS + ASKS_BYTES.len(), &LEAVE);
        write(DRAW, &COUNT_A_DRAW);
        write(MAKES_POOLS, &MAKES_POOLS_BYTES);
        write(SAYS_SO, &SAYS_SO_BYTES);
        let draws = AtomicU64::new(0);
        write(SCREENS, &(draws.as_ptr() as usize).to_le_bytes());
        let frame: extern "system" fn() = unsafe { std::mem::transmute(base + ASKS - ENTER.len()) };
        frame();
        assert_eq!(draws.load(Ordering::Relaxed), 1);
        unsafe { place(base) }.expect("placed");
        for (made, drawn) in [(0u8, 1), (0, 1), (1, 2), (1, 3), (0, 3)] {
            write(POOLS_MADE, &[made]);
            frame();
            assert_eq!(draws.load(Ordering::Relaxed), drawn);
        }
        assert!(unsafe { place(base) }.is_err());
    }

    #[test]
    fn the_title_makes_the_constants_pool_then_the_records_pool_then_says_so() {
        assert_eq!(aims_at(ASKS, &ASKS_BYTES, 3, 0), SCREENS);
        assert_eq!(aims_at(ASKS, &ASKS_BYTES, 15, 0), DRAW);
        let (makes_constants, makes_records) = (0xCC_8170, 0xCC_0F80);
        assert_eq!(aims_at(MAKES_POOLS, &MAKES_POOLS_BYTES, 1, 0), makes_constants);
        assert_eq!(aims_at(MAKES_POOLS, &MAKES_POOLS_BYTES, 11, 0), makes_records);
        assert_eq!(aims_at(SAYS_SO, &SAYS_SO_BYTES, 9, 1), POOLS_MADE);
        assert!((makes_records..0xCC_13A9).contains(&SAYS_SO));
        let stores_the_place_of_a_constants_pool =
            [0x48, 0x8D, 0x15, 0x01, 0x5D, 0xAE, 0x06, 0x4D, 0x29, 0xF5, 0x4A, 0x8D, 0x0C, 0x2B, 0x4A, 0x89, 0x0C, 0xC2];
        title_image::assert_holds(0xCC_8608, &stores_the_place_of_a_constants_pool);
        for (rva, bytes) in [(ASKS, &ASKS_BYTES[..]), (MAKES_POOLS, &MAKES_POOLS_BYTES), (SAYS_SO, &SAYS_SO_BYTES)] {
            title_image::assert_holds(rva, bytes);
        }
        assert_eq!(title_image::BUILD, IMAGE);
    }

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!(requested(None));
        assert!(requested(Some("1")));
        for off in ["0", "off", " OFF ", "false", "no"] {
            assert!(!requested(Some(off)), "{off}");
        }
    }
}
