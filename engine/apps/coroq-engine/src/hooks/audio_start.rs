// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_hle::modules::media::{audio_endpoint, audio_start};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const OPEN: usize = 0x1E7_F580;
const OPEN_BYTES: [u8; 71] = [
    0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xA8, 0x00, 0x00, 0x00, 0x48,
    0x8D, 0xAC, 0x24, 0x80, 0x00, 0x00, 0x00, 0xC5, 0xF8, 0x29, 0x75, 0x10, 0x48, 0x8B, 0x85, 0x90, 0x00, 0x00, 0x00, 0x44,
    0x89, 0xCB, 0x44, 0x89, 0xC7, 0x49, 0x89, 0xD6, 0x48, 0x89, 0xCE, 0x8B, 0x40, 0x04, 0x89, 0x41, 0x40, 0x48, 0x8D, 0x45,
    0xC0, 0xC7, 0x81, 0x10, 0x0E, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00,
];
const DISPLACED: usize = 12;

unsafe fn detour(base: usize) -> Result<(), String> {
    if unsafe { std::slice::from_raw_parts((base + OPEN) as *const u8, OPEN_BYTES.len()) } != OPEN_BYTES {
        return Err(format!("title+{OPEN:#x} is not the code read for this fix"));
    }
    let hook = audio_start::start as *const () as usize;
    unsafe { coroq_loader::detour(base + OPEN, &OPEN_BYTES[..DISPLACED], &[], hook, &audio_start::TITLE) }
        .map_err(|e| e.to_string())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "an output that refuses the game's sound stays mute";
    if !audio_endpoint::on() {
        tracing::info!("audio output: COROQ_AUDIO_PROXY=0: {WITHOUT}");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::info!("audio output: no site for this build: {WITHOUT}");
        return;
    }
    match unsafe { detour(base) } {
        Ok(()) => tracing::info!("audio output: asked again in stereo, then the other outputs, when one refuses (title+{OPEN:#x})"),
        Err(why) => tracing::warn!("audio output: {why}: {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bytes_are_those_of_the_title_image_on_this_machine() {
        let Some(title) = crate::hooks::title_image::record(IMAGE) else { return };
        assert_eq!(title.at(OPEN, OPEN_BYTES.len()), Some(&OPEN_BYTES[..]));
        const CALL: usize = 0x5C5_958A;
        let to = ((OPEN as i64 - (CALL + 5) as i64) as i32).to_le_bytes();
        assert_eq!(title.at(CALL, 9), Some(&[0xE8, to[0], to[1], to[2], to[3], 0x89, 0xC7, 0x84, 0xC0][..]));
    }

    #[test]
    fn other_code_is_left_alone() {
        for at in [0, DISPLACED + 1, OPEN_BYTES.len() - 1] {
            let mut code = OPEN_BYTES;
            code[at] ^= 1;
            let before = code;
            assert!(unsafe { detour(code.as_mut_ptr() as usize - OPEN) }.is_err());
            assert_eq!(code, before);
        }
    }
}
