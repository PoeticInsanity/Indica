// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const TEST: usize = 0x20_5046;
const BLACK_BEHIND: [u8; 8] = [0x89, 0xF0, 0x83, 0xC8, 0x20, 0x83, 0xF8, 0x2B];
const SCENE_BEHIND: [u8; 8] = [0x8D, 0x46, 0xF5, 0x24, 0xDF, 0x40, 0x08, 0xF8];
const AROUND: [(usize, &[u8]); 3] = [
    (0x20_4CC0, &[0x89, 0xD6]),
    (0x20_4CD8, &[0x44, 0x89, 0xCF, 0x44, 0x89, 0xC5]),
    (0x20_504E, &[0x0F, 0x84, 0xEA, 0x02, 0x00, 0x00, 0x89, 0xE9, 0x89, 0xFA, 0x41, 0x89, 0xD8]),
];

unsafe fn keep_the_scene(base: usize) -> Result<(), String> {
    let other = AROUND
        .iter()
        .find(|(rva, bytes)| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) } != *bytes);
    if let Some((rva, _)) = other {
        return Err(format!("title+{rva:#x} is not the code read for this fix"));
    }
    unsafe { coroq_loader::patch(base + TEST, &BLACK_BEHIND, &SCENE_BEHIND) }.map_err(|e| e.to_string())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "windows seen from under water stay black";
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::info!("water: no site for this build: {WITHOUT}");
        return;
    }
    match unsafe { keep_the_scene(base) } {
        Ok(()) => tracing::info!("water: glass drawn again from under water shows what is behind it (title+{TEST:#x})"),
        Err(why) => tracing::warn!("water: {why}: {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree,
    };

    const OPAQUE: u32 = 0x0C;
    const SCREEN: u32 = 0x0E;
    const GLASS: u32 = 0x0B;
    const MIRROR: u32 = 0x2B;

    fn black_behind(test: &[u8; 8], pass: u32, after_the_water: bool) -> bool {
        let mut code = vec![0x56, 0x57, 0x89, 0xCE, 0x89, 0xD7];
        code.extend_from_slice(test);
        code.extend_from_slice(&[0x0F, 0x94, 0xC0, 0x0F, 0xB6, 0xC0, 0x5F, 0x5E, 0xC3]);
        unsafe {
            let page = VirtualAlloc(std::ptr::null(), 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) as *mut u8;
            assert!(!page.is_null());
            std::ptr::copy_nonoverlapping(code.as_ptr(), page, code.len());
            let run: extern "system" fn(u32, u32) -> u32 = std::mem::transmute(page);
            let taken = run(pass, 0xA5A5_A500 | u32::from(after_the_water));
            VirtualFree(page.cast(), 0, MEM_RELEASE);
            taken != 0
        }
    }

    #[test]
    fn only_the_glass_drawn_again_after_the_water_keeps_the_scene_behind_it() {
        for pass in [OPAQUE, SCREEN, GLASS, MIRROR] {
            let glass = pass == GLASS || pass == MIRROR;
            assert_eq!(black_behind(&BLACK_BEHIND, pass, false), glass);
            assert_eq!(black_behind(&BLACK_BEHIND, pass, true), glass);
            assert_eq!(black_behind(&SCENE_BEHIND, pass, false), glass);
            assert!(!black_behind(&SCENE_BEHIND, pass, true));
        }
    }

    fn window() -> Vec<u8> {
        let start = AROUND[0].0;
        let mut window = vec![0xCC; 0x400];
        for (rva, bytes) in AROUND.into_iter().chain([(TEST, &BLACK_BEHIND[..])]) {
            window[rva - start..rva - start + bytes.len()].copy_from_slice(bytes);
        }
        window
    }

    #[test]
    fn only_the_test_changes_and_other_code_is_left_alone() {
        let start = AROUND[0].0;
        let mut code = window();
        assert_eq!(unsafe { keep_the_scene(code.as_mut_ptr() as usize - start) }, Ok(()));
        let mut expected = window();
        expected[TEST - start..TEST - start + 8].copy_from_slice(&SCENE_BEHIND);
        assert!(code == expected);
        for rva in [AROUND[0].0, AROUND[1].0 + 2, TEST + 7, AROUND[2].0 + 5] {
            let mut other = window();
            other[rva - start] ^= 1;
            let before = other.clone();
            assert!(unsafe { keep_the_scene(other.as_mut_ptr() as usize - start) }.is_err());
            assert!(other == before, "title+{rva:#x}");
        }
    }

    #[test]
    fn the_bytes_are_those_of_the_title_image_on_this_machine() {
        let Some(title) = crate::hooks::title_image::record(IMAGE) else { return };
        for (rva, bytes) in AROUND.into_iter().chain([(TEST, &BLACK_BEHIND[..])]) {
            assert_eq!(title.at(rva, bytes.len()), Some(bytes), "title+{rva:#x}");
        }
        const SET_UP: usize = 0x20_4CB0;
        let callers: [(usize, u32, bool); 5] = [
            (0x20_4C80, OPAQUE, false),
            (0x1F8_D650, SCREEN, false),
            (0x1F8_D680, GLASS, false),
            (0x1F8_D6B0, GLASS, true),
            (0x25C_F5B0, MIRROR, false),
        ];
        for (rva, pass, after_the_water) in callers {
            let code = title.at(rva, 0x21).unwrap();
            assert_eq!(code[12], 0xBA);
            assert_eq!(code[13..17], pass.to_le_bytes(), "title+{rva:#x}");
            assert_eq!(code[20..23], if after_the_water { [0x41, 0xB1, 0x01] } else { [0x45, 0x31, 0xC9] }, "title+{rva:#x}");
            let to = i32::from_le_bytes(code[29..33].try_into().unwrap());
            assert_eq!(code[28], 0xE8);
            assert_eq!((rva + 33).wrapping_add_signed(to as isize), SET_UP);
        }
    }
}
