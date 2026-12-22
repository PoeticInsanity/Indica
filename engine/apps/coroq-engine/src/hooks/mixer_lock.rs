// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const MIX: usize = 0x526_7720;
const MIX_BYTES: [u8; 39] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x68, 0x04, 0x00, 0x00, 0x48,
    0x89, 0x54, 0x24, 0x48, 0x48, 0x89, 0xCF, 0xE8, 0x00, 0xD4, 0xD9, 0xFA, 0x83, 0xBF, 0x2C, 0x05, 0x00, 0x00, 0x00,
];
const NO_STREAM: usize = MIX + MIX_BYTES.len();
const NO_STREAM_BYTES: [u8; 6] = [0x0F, 0x84, 0xAE, 0x05, 0x00, 0x00];

const LOCKED: usize = 0x526_7CFB;
const LOCKED_BYTES: [u8; 20] = [
    0x48, 0x81, 0xC4, 0x68, 0x04, 0x00, 0x00, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E, 0x41, 0x5F, 0xC3,
];
const RELEASED: usize = 0x526_7C7F;
const RELEASED_BYTES: [u8; 30] = [
    0x48, 0x89, 0xF9, 0x48, 0x81, 0xC4, 0x68, 0x04, 0x00, 0x00, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E,
    0x41, 0x5F, 0xC5, 0xF8, 0x77, 0xE9, 0x13, 0x5E, 0xB3, 0xFF,
];

const fn branch_to(target: usize) -> [u8; 6] {
    let to = ((target - NO_STREAM - NO_STREAM_BYTES.len()) as u32).to_le_bytes();
    [0x0F, 0x84, to[0], to[1], to[2], to[3]]
}

unsafe fn redirect(base: usize) -> Result<(), String> {
    let around: [(usize, &[u8]); 3] = [(MIX, &MIX_BYTES), (LOCKED, &LOCKED_BYTES), (RELEASED, &RELEASED_BYTES)];
    let other = around
        .iter()
        .find(|(rva, bytes)| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) } != *bytes);
    if let Some((rva, _)) = other {
        return Err(format!("title+{rva:#x} is not the code read for this fix"));
    }
    unsafe { coroq_loader::patch(base + NO_STREAM, &NO_STREAM_BYTES, &branch_to(RELEASED)) }.map_err(|e| e.to_string())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "the title's mixer keeps its lock when no stream is open";
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::info!("sound: no site for this build: {WITHOUT}");
        return;
    }
    match unsafe { redirect(base) } {
        Ok(()) => tracing::info!("sound: the title's mixer (title+{MIX:#x}) gives its lock back when no stream is open"),
        Err(why) => tracing::warn!("sound: {why}: {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> Vec<u8> {
        let mut window = vec![0xCC; LOCKED + LOCKED_BYTES.len() - MIX];
        for (rva, bytes) in
            [(MIX, &MIX_BYTES[..]), (NO_STREAM, &NO_STREAM_BYTES[..]), (RELEASED, &RELEASED_BYTES[..]), (LOCKED, &LOCKED_BYTES[..])]
        {
            window[rva - MIX..rva - MIX + bytes.len()].copy_from_slice(bytes);
        }
        window
    }

    fn base(window: &mut [u8]) -> usize {
        window.as_mut_ptr() as usize - MIX
    }

    #[test]
    fn the_branch_leaves_the_way_out_that_keeps_the_lock_for_the_one_that_gives_it_back() {
        assert_eq!(NO_STREAM_BYTES, branch_to(LOCKED));
        assert_eq!(branch_to(RELEASED), [0x0F, 0x84, 0x32, 0x05, 0x00, 0x00]);
        assert_eq!(LOCKED_BYTES[..19], RELEASED_BYTES[3..22]);
        assert_eq!(LOCKED_BYTES[19], 0xC3);
        assert_eq!(MIX_BYTES[24..27], [0x48, 0x89, 0xCF]);
        assert_eq!(RELEASED_BYTES[..3], [0x48, 0x89, 0xF9]);
    }

    #[test]
    fn only_the_branch_changes() {
        let mut mixer = window();
        assert_eq!(unsafe { redirect(base(&mut mixer)) }, Ok(()));
        let mut expected = window();
        expected[NO_STREAM - MIX + 2..NO_STREAM - MIX + 4].copy_from_slice(&[0x32, 0x05]);
        assert!(mixer == expected);
        assert!(unsafe { redirect(base(&mut mixer)) }.is_err());
        mixer[0] ^= 1;
        assert!(unsafe { redirect(base(&mut mixer)) }.is_err());
    }

    #[test]
    fn other_code_is_left_alone() {
        for rva in [MIX + 27, NO_STREAM + 2, RELEASED + 26, LOCKED + 19] {
            let mut other = window();
            other[rva - MIX] ^= 1;
            let before = other.clone();
            assert!(unsafe { redirect(base(&mut other)) }.is_err());
            assert!(other == before, "title+{rva:#x}");
        }
    }

    #[test]
    fn the_bytes_are_those_of_the_title_image_on_this_machine() {
        let Some(title) = crate::hooks::title_image::record(IMAGE) else { return };
        for (rva, bytes) in
            [(MIX, &MIX_BYTES[..]), (NO_STREAM, &NO_STREAM_BYTES[..]), (RELEASED, &RELEASED_BYTES[..]), (LOCKED, &LOCKED_BYTES[..])]
        {
            assert_eq!(title.at(rva, bytes.len()), Some(bytes), "title+{rva:#x}");
        }
    }
}
