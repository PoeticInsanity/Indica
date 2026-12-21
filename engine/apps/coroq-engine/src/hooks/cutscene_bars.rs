// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_CUTSCENE_BARS";

const SIZES: usize = 0x191_4942;
const SCALED: [u8; 4] = [0xC5, 0xE8, 0x59, 0xC0];
const NONE: [u8; 4] = [0xC5, 0xE8, 0x57, 0xC2];
const AROUND: [(usize, [u8; 8]); 2] = [
    (0x191_4932, [0xC5, 0xFB, 0x10, 0x15, 0x92, 0xCD, 0xFA, 0x07]),
    (0x191_4946, [0xC5, 0xF8, 0x13, 0x05, 0x8A, 0xCD, 0xFA, 0x07]),
];

fn kept(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

unsafe fn remove(base: usize) -> Result<(), String> {
    if let Some((at, _)) = AROUND.iter().find(|(at, code)| unsafe { ((base + at) as *const [u8; 8]).read_unaligned() } != *code) {
        return Err(format!("title+{at:#x} is not what this option was read from"));
    }
    unsafe { coroq_loader::patch(base + SIZES, &SCALED, &NONE) }.map_err(|e| e.to_string())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if kept(std::env::var(SWITCH).ok().as_deref()) {
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("cutscene bars: no site for this build: the title's black bars stay");
        return;
    }
    match unsafe { remove(base) } {
        Ok(()) => tracing::info!("cutscene bars: removed from cutscenes and the idle camera ({SWITCH}=0)"),
        Err(why) => tracing::warn!("cutscene bars: {why}: the title's black bars stay"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> Vec<u8> {
        let mut image = vec![0xCC; SIZES + 0x100];
        for (at, code) in AROUND {
            image[at..at + 8].copy_from_slice(&code);
        }
        image[SIZES..SIZES + 4].copy_from_slice(&SCALED);
        image
    }

    #[test]
    fn the_bars_stay_unless_turned_off() {
        for on in [None, Some(""), Some("1"), Some("on")] {
            assert!(kept(on), "{on:?}");
        }
        for off in ["0", " Off ", "false", "no"] {
            assert!(!kept(Some(off)), "{off}");
        }
    }

    #[test]
    fn only_the_product_of_the_sizes_becomes_zero() {
        let mut bare = image();
        assert_eq!(unsafe { remove(bare.as_mut_ptr() as usize) }, Ok(()));
        let mut expected = image();
        expected[SIZES + 2..SIZES + 4].copy_from_slice(&[0x57, 0xC2]);
        assert!(bare == expected);
        assert!(unsafe { remove(bare.as_mut_ptr() as usize) }.is_err());
        assert!(bare == expected);
    }

    #[test]
    fn other_code_is_left_alone() {
        for at in [AROUND[0].0 + 4, SIZES + 2, AROUND[1].0] {
            let mut other = image();
            other[at] ^= 1;
            let before = other.clone();
            assert!(unsafe { remove(other.as_mut_ptr() as usize) }.is_err());
            assert!(other == before, "title+{at:#x}");
        }
    }
}
