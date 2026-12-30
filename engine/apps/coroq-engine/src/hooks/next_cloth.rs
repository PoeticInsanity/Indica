// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{
    AtomicUsize,
    Ordering::{Acquire, Release},
};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_MIDDLE_IMAGE_NEXT_CLOTH";

const WRITE: usize = 0x429_9DD0;
const WRITTEN_BY: usize = 0x2B9_C2AA;
const WRITTEN_BY_BYTES: [u8; 5] = [0xE8, 0x21, 0xDB, 0x6F, 0x01];
const IS_WRITTEN: usize = 0x10;
const WHOSE: usize = 0x18;

type Write = unsafe extern "system" fn(usize, usize) -> usize;

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn write(cloth: usize, to: usize) -> usize {
    let original: Write = unsafe { std::mem::transmute(ORIGINAL.load(Acquire)) };
    let [at, whose] = [0, WHOSE].map(|n| unsafe { ((to + n) as *const u64).read_unaligned() });
    let begun = coroq_hle::title_writes_cloth(at, whose);
    let wrote = unsafe { original(cloth, to) };
    if unsafe { ((to + IS_WRITTEN) as *const u8).read() } != 0 {
        coroq_hle::title_wrote_cloth(begun);
    }
    wrote
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const AS_BEFORE: &str = "the player's clothes go on in the image in the middle with what they hang from";
    if !coroq_hle::middle_image_takes_the_next_cloth() {
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        return tracing::warn!("next cloth: not known for this build: {AS_BEFORE} ({SWITCH})");
    }
    ORIGINAL.store(base + WRITE, Release);
    match unsafe { coroq_loader::call_site(base + WRITTEN_BY, &WRITTEN_BY_BYTES, write as *const () as usize) } {
        Ok(_) => tracing::info!("next cloth: told as soon as the title has written it for its next image ({SWITCH}=1)"),
        Err(why) => tracing::warn!("next cloth: title+{WRITTEN_BY:#x}: {why}: {AS_BEFORE} ({SWITCH})"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    use super::super::title_image;
    use super::*;

    static CALLED: AtomicU32 = AtomicU32::new(0);

    unsafe extern "system" fn writes_seven(cloth: usize, to: usize) -> usize {
        CALLED.fetch_add(1, Relaxed);
        unsafe { ((to + IS_WRITTEN) as *mut u8).write(cloth as u8) };
        7
    }

    #[test]
    fn the_title_writes_its_cloth_there() {
        title_image::assert_holds(WRITTEN_BY, &WRITTEN_BY_BYTES);
        let to = i32::from_le_bytes(std::array::from_fn(|n| WRITTEN_BY_BYTES[1 + n]));
        assert_eq!((WRITTEN_BY + 5).wrapping_add_signed(to as isize), WRITE);
        assert_eq!(title_image::BUILD, IMAGE);
    }

    #[test]
    fn the_title_s_own_writer_is_called_once_and_its_answer_kept() {
        ORIGINAL.store(writes_seven as *const () as usize, Release);
        for (n, is_written) in [1usize, 0].into_iter().enumerate() {
            let mut to = [0x4_5670u64, 0, 0, 0];
            assert_eq!(unsafe { write(is_written, to.as_mut_ptr() as usize) }, 7);
            assert_eq!(CALLED.load(Relaxed) as usize, n + 1);
        }
    }
}
