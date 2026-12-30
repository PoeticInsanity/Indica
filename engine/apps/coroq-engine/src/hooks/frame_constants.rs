// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_hle::memory::fed_heap::image_heaps::in_card;

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_CONSTANTS_ON_256";

const MULTIPLE: u32 = 256;
const KEPT_WITH_A_DRAW: usize = 0x49_474F;
const TAKEN: [usize; 10] = [
    0x1F_1CE2, 0x22_A4DE, 0x22_A572, 0x22_FAFB, 0x2A_8A99, 0x2E_AD44, 0x3A_E752, 0x2BD_271A, 0x501_7CC8, 0x52E_52A0,
];
const TAKEN_FROM_THE_TOP: usize = 0x39F_2261;
const TAKEN_FROM_THE_TOP_BYTES: [u8; 5] = [0xE8, 0x5A, 0xF7, 0x43, 0x01];
const FROM_THE_TOP: usize = 0x4E3_19C0;
const FROM_THE_TOP_BYTES: [u8; 27] = [
    0x48, 0x83, 0xEC, 0x28, 0x89, 0xD0, 0x44, 0x89, 0x44, 0x24, 0x20, 0x41, 0xB9, 0x01, 0x00, 0x00, 0x00, 0xB2, 0x01, 0x41, 0x89,
    0xC0, 0xE8, 0x55, 0x04, 0x20, 0xFB,
];
const TAKE: usize = 0x3_1E30;

static TAKE_AT: AtomicUsize = AtomicUsize::new(0);

fn requested(value: Option<&str>, copied_from_the_card: bool) -> bool {
    match value.map(str::trim) {
        None | Some("") => copied_from_the_card,
        asked => asked == Some("1"),
    }
}

const fn asks_for(multiple: u32) -> [u8; 6] {
    let [a, b, c, d] = multiple.to_le_bytes();
    [0x41, 0xB8, a, b, c, d]
}

const SIXTEEN: [u8; 6] = asks_for(16);
const ANY: [u8; 6] = asks_for(1);
const WANTED: [u8; 6] = asks_for(MULTIPLE);

extern "system" fn take_from_the_top(bytes: usize, class: u32, heap: u32) -> usize {
    let take: extern "system" fn(usize, u8, u32, usize, u32) -> usize =
        unsafe { std::mem::transmute(TAKE_AT.load(Ordering::Acquire)) };
    take(bytes, 1, class, MULTIPLE as usize, heap)
}

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe {
        title_has(base, &[(FROM_THE_TOP, &FROM_THE_TOP_BYTES), (TAKEN_FROM_THE_TOP, &TAKEN_FROM_THE_TOP_BYTES)])?;
        TAKE_AT.store(base + TAKE, Ordering::Release);
        let mut edits: Vec<(usize, &[u8], &[u8])> = vec![(base + KEPT_WITH_A_DRAW, &SIXTEEN, &WANTED)];
        edits.extend(TAKEN.map(|rva| (base + rva, &ANY[..], &WANTED[..])));
        coroq_loader::patch_all(&edits).map_err(|e| e.to_string())?;
        coroq_loader::call_site(
            base + TAKEN_FROM_THE_TOP,
            &TAKEN_FROM_THE_TOP_BYTES,
            take_from_the_top as *const () as usize,
        )
        .map_err(|e| e.to_string())
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if !requested(std::env::var(SWITCH).ok().as_deref(), in_card::wanted()) {
        tracing::debug!(
            "constants of a frame: the title places most of its small ones as on the console ({SWITCH}=1: on 256 bytes; unset, \
             so where it writes them in the card's memory)"
        );
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("constants of a frame: the places the title asks for them are not known in this build ({SWITCH})");
        return;
    }
    match unsafe { place(base) } {
        Ok(()) => tracing::info!(
            "constants of a frame: the title asks for them on 256 bytes at {} more places, where a shader reads them with no \
             copy ({SWITCH}=0: as on the console)",
            TAKEN.len() + 2
        ),
        Err(e) => tracing::warn!("constants of a frame: not all of them on 256 bytes: {e} ({SWITCH})"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image::{self, aims_at};
    use super::*;

    const ENTER: [u8; 4] = [0x48, 0x83, 0xEC, 0x28];
    const LEAVE: [u8; 5] = [0x48, 0x83, 0xC4, 0x28, 0xC3];

    fn page(rva: usize) -> std::ops::Range<usize> {
        let page = rva & !0xFFF;
        page..page + 0x1000
    }

    #[test]
    fn the_title_asks_for_its_constants_where_the_table_says() {
        title_image::assert_holds(KEPT_WITH_A_DRAW, &SIXTEEN);
        for rva in TAKEN {
            title_image::assert_holds(rva, &ANY);
        }
        title_image::assert_holds(TAKEN_FROM_THE_TOP, &TAKEN_FROM_THE_TOP_BYTES);
        title_image::assert_holds(FROM_THE_TOP, &FROM_THE_TOP_BYTES);
        assert_eq!(aims_at(TAKEN_FROM_THE_TOP, &TAKEN_FROM_THE_TOP_BYTES, 1, 0), FROM_THE_TOP);
        assert_eq!(aims_at(FROM_THE_TOP, &FROM_THE_TOP_BYTES, 23, 0), TAKE);
        assert_eq!(title_image::BUILD, IMAGE);
    }

    #[test]
    fn every_place_asks_for_256_bytes_and_the_rest_of_the_call_stays() {
        let mut pages = vec![page(TAKE), page(KEPT_WITH_A_DRAW), page(TAKEN_FROM_THE_TOP), page(FROM_THE_TOP)];
        pages.extend(TAKEN.map(page));
        let end = pages.iter().map(|p| p.end).max().unwrap();
        let base = title_image::with_pages(end, &pages);
        let write = |rva: usize, bytes: &[u8]| title_image::write(base + rva, bytes);
        write(KEPT_WITH_A_DRAW, &SIXTEEN);
        TAKEN.iter().for_each(|&rva| write(rva, &ANY));
        write(FROM_THE_TOP, &FROM_THE_TOP_BYTES);
        write(FROM_THE_TOP + FROM_THE_TOP_BYTES.len(), &LEAVE);
        write(TAKEN_FROM_THE_TOP - ENTER.len(), &ENTER);
        write(TAKEN_FROM_THE_TOP + TAKEN_FROM_THE_TOP_BYTES.len(), &LEAVE);
        assert!(unsafe { place(base) }.is_err());
        write(TAKEN_FROM_THE_TOP, &TAKEN_FROM_THE_TOP_BYTES);
        let asks: extern "system" fn(usize, u32, u32) -> usize =
            unsafe { std::mem::transmute(base + TAKEN_FROM_THE_TOP - ENTER.len()) };
        let says: [(&[u8], usize, usize); 5] = [
            (&[0x48, 0x89, 0xC8, 0xC3], 0xE0, 0xE0),
            (&[0x0F, 0xB6, 0xC2, 0xC3], 1, 1),
            (&[0x44, 0x89, 0xC0, 0xC3], 3, 3),
            (&[0x4C, 0x89, 0xC8, 0xC3], 1, 256),
            (&[0x8B, 0x44, 0x24, 0x28, 0xC3], 2, 2),
        ];
        for (code, before, _) in says {
            write(TAKE, code);
            assert_eq!(asks(0xE0, 3, 2), before);
        }
        unsafe { place(base) }.expect("placed");
        for (code, _, after) in says {
            write(TAKE, code);
            assert_eq!(asks(0xE0, 3, 2), after);
        }
        for rva in TAKEN.into_iter().chain([KEPT_WITH_A_DRAW]) {
            assert_eq!(unsafe { std::slice::from_raw_parts((base + rva) as *const u8, 6) }, WANTED, "title+{rva:#x}");
        }
        assert!(unsafe { place(base) }.is_err());
    }

    #[test]
    fn unless_it_is_said_they_are_on_256_bytes_where_the_title_writes_them_in_the_card() {
        for unsaid in [None, Some(""), Some("  ")] {
            assert_eq!([false, true].map(|in_card| requested(unsaid, in_card)), [false, true], "{unsaid:?}");
        }
        for in_card in [false, true] {
            assert!(requested(Some(" 1 "), in_card));
            assert!(["0", "yes"].into_iter().all(|off| !requested(Some(off), in_card)));
        }
    }
}
