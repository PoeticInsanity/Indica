// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use coroq_game::settings::SETTINGS_BLOCK_LEN;
use coroq_hle::hdr;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const TAKES_HDR: usize = 0x25F_3140;
const ENTRY: [u8; 11] = [0x56, 0x48, 0x83, 0xEC, 0x20, 0x8B, 0x82, 0x90, 0x04, 0x00, 0x00];
const HIGHLIGHTS_AT: usize = 0x484;
const LOWEST: u32 = 400;
const SWITCH: &str = "COROQ_HDR_FIT_SCREEN";

type TakesHdr = extern "system" fn(usize, usize);

static TITLE: AtomicUsize = AtomicUsize::new(0);

fn wanted(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off"))
}

fn fitted(highlights: u32, screen: Option<u32>) -> u32 {
    screen.map_or(highlights, |peak| highlights.min(peak.max(LOWEST)))
}

fn give(before: usize, now: usize, screen: Option<u32>, title: TakesHdr) {
    let kept = unsafe { ((now + HIGHLIGHTS_AT) as *const u32).read_unaligned() };
    let highlights = fitted(kept, screen);
    hdr::set_drawn_peak(highlights);
    if highlights == kept {
        return title(before, now);
    }
    static SAID: AtomicU32 = AtomicU32::new(0);
    if SAID.swap(kept, Ordering::Relaxed) != kept {
        tracing::info!(kept, highlights, "HDR: the title keeps brighter highlights than the screen shows: it draws them at the screen's peak");
    }
    let mut copy = [0u128; SETTINGS_BLOCK_LEN.div_ceil(size_of::<u128>())];
    let block = copy.as_mut_ptr().cast::<u8>();
    unsafe {
        std::ptr::copy_nonoverlapping(now as *const u8, block, SETTINGS_BLOCK_LEN);
        block.add(HIGHLIGHTS_AT).cast::<u32>().write(highlights);
    }
    title(before, block as usize);
}

extern "system" fn takes_hdr(before: usize, now: usize) {
    let title: TakesHdr = unsafe { std::mem::transmute(TITLE.load(Ordering::Acquire)) };
    give(before, now, hdr::known_peak(), title);
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "the title's highlights may pass the screen's peak";
    if !wanted(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("HDR: {WITHOUT} ({SWITCH})");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::info!("HDR: no site for this build: {WITHOUT}");
        return;
    }
    match unsafe { coroq_loader::detour(base + TAKES_HDR, &ENTRY, &[], takes_hdr as *const () as usize, &TITLE) } {
        Ok(()) => tracing::info!("HDR: the title's highlights stay under the screen's peak (title+{TAKES_HDR:#x}; {SWITCH}=0 leaves them)"),
        Err(why) => tracing::warn!("HDR: {why}: {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coroq_game::settings::{Kind, PLAYER_OPTIONS, Target};
    use std::cell::RefCell;

    #[test]
    fn highlights_above_the_screens_peak_come_down_to_it_and_no_others_move() {
        for (highlights, screen, drawn) in [
            (1000, Some(600), 600),
            (4000, Some(1000), 1000),
            (1000, Some(270), 400),
            (400, Some(270), 400),
            (1000, Some(1000), 1000),
            (1000, Some(1499), 1000),
            (500, Some(600), 500),
            (4000, None, 4000),
            (0, Some(600), 0),
        ] {
            assert_eq!(fitted(highlights, screen), drawn, "{highlights} {screen:?}");
        }
    }

    thread_local! {
        static DRAWN: RefCell<Vec<(usize, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
    }

    extern "system" fn draws(before: usize, now: usize) {
        let now = unsafe { std::slice::from_raw_parts(now as *const u8, SETTINGS_BLOCK_LEN) };
        DRAWN.with_borrow_mut(|d| d.push((before, now.to_vec())));
    }

    #[test]
    fn the_title_draws_at_the_screens_peak_and_its_settings_stay_the_players() {
        let mut block: Vec<u8> = (0..SETTINGS_BLOCK_LEN).map(|i| i as u8).collect();
        block[HIGHLIGHTS_AT..HIGHLIGHTS_AT + 4].copy_from_slice(&1000u32.to_le_bytes());
        let settings = block.clone();
        let mut at_the_peak = block.clone();
        at_the_peak[HIGHLIGHTS_AT..HIGHLIGHTS_AT + 4].copy_from_slice(&600u32.to_le_bytes());
        for (screen, drawn) in [(Some(600), &at_the_peak), (Some(1200), &settings), (None, &settings)] {
            give(0x1234, block.as_ptr() as usize, screen, draws);
            assert!(DRAWN.take() == [(0x1234, drawn.clone())], "{screen:?}");
            assert!(block == settings, "{screen:?}");
        }
    }

    #[test]
    fn it_is_on_unless_turned_off() {
        for value in [None, Some(""), Some("1"), Some("on")] {
            assert!(wanted(value), "{value:?}");
        }
        for value in [Some("0"), Some(" off "), Some("OFF")] {
            assert!(!wanted(value), "{value:?}");
        }
    }

    #[test]
    fn the_bytes_are_those_of_the_title_image_on_this_machine() {
        let highlights = PLAYER_OPTIONS.iter().find(|o| o.key == "hdr_peak_brightness").unwrap();
        assert!(matches!(highlights.target, Target::Field { at: HIGHLIGHTS_AT, kind: Kind::U32 }));
        assert_eq!(highlights.choices[0].value, f64::from(LOWEST));
        let Some(title) = crate::hooks::title_image::record(IMAGE) else { return };
        assert_eq!(title.at(TAKES_HDR, ENTRY.len()), Some(&ENTRY[..]));
        for (rva, reads) in [
            (0x25F_316A, [0x3B, 0x96, 0x84, 0x04, 0x00, 0x00]),
            (0x25F_31A0, [0x8B, 0x8E, 0x84, 0x04, 0x00, 0x00]),
            (0x25F_31B6, [0x8B, 0x86, 0x84, 0x04, 0x00, 0x00]),
        ] {
            assert_eq!(title.at(rva, reads.len()), Some(&reads[..]), "title+{rva:#x}");
        }
        const REGISTERED: usize = 0x1E7_7B42;
        let code = title.at(REGISTERED, 7).unwrap();
        assert_eq!(code[..3], [0x48, 0x8D, 0x05]);
        let to = i32::from_le_bytes(code[3..].try_into().unwrap());
        assert_eq!((REGISTERED + 7).wrapping_add_signed(to as isize), TAKES_HDR);
    }
}
