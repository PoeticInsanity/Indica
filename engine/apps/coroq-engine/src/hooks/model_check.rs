// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const CHECK: usize = 0x4E6_8560;
const CHECK_BYTES: [u8; 38] = [
    0x56, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x89, 0xC8, 0x89, 0xCE, 0x25, 0xFF, 0xFF, 0xFF, 0x0F, 0x3D, 0xFF, 0xFF, 0xFF,
    0x0F, 0x74, 0x4B, 0x48, 0x8B, 0x0D, 0x1B, 0x40, 0xD6, 0x05, 0x89, 0xC0, 0xB3, 0x01, 0x66, 0x83, 0x3C, 0x81, 0xFF,
];
const FRAME: u8 = CHECK_BYTES[5];
const LEAVE: usize = 0x4E6_8593;
const LEAVE_BYTES: [u8; 9] = [0x89, 0xD8, 0x48, 0x83, 0xC4, FRAME, 0x5B, 0x5E, 0xC3];
const NONE: usize = 0x4E6_85C1;
const NONE_BYTES: [u8; 7] = [0xB8, 0xFF, 0xFF, 0xFF, 0xFF, 0xEB, 0xAE];

const SWITCH: &str = "COROQ_MODEL_NONE_GUARD";
const REPORT_EVERY: Duration = Duration::from_secs(30);

static ANSWERS: AtomicU64 = AtomicU64::new(0);

fn requested(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

fn stub(answers: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(23);
    code.extend([0x48, 0xB8]);
    code.extend((answers as u64).to_le_bytes());
    code.extend([0xF0, 0x48, 0xFF, 0x00]);
    code.extend([0x31, 0xC0]);
    code.extend([0x48, 0x83, 0xC4, FRAME + 8]);
    code.extend([0x5B, 0x5E, 0xC3]);
    code
}

fn same(base: usize, rva: usize, bytes: &[u8]) -> bool {
    unsafe { std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) == bytes }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "the title's model check reads its table as before for the handle meaning no model";
    if !requested(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("models: {WITHOUT} ({SWITCH}=0)");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::info!("models: no site for this build: {WITHOUT}");
        return;
    }
    if !(same(base, CHECK, &CHECK_BYTES) && same(base, LEAVE, &LEAVE_BYTES)) {
        tracing::warn!("models: the model check at title+{CHECK:#x} is not the code read for this guard: {WITHOUT}");
        return;
    }
    let code = stub(ANSWERS.as_ptr() as usize);
    match unsafe { coroq_loader::call_stub(base + NONE, &NONE_BYTES, &code) } {
        Ok(()) => {
            tracing::info!(
                "models: the title's model check (title+{CHECK:#x}) answers \"not loaded\" for the handle meaning no model, \
                 instead of reading its table 16 GB too far ({SWITCH}=0: as before)"
            );
            report();
        }
        Err(e) => tracing::warn!("models: the branch at title+{NONE:#x} not replaced: {e}; {WITHOUT}"),
    }
}

fn report() {
    let spawned = std::thread::Builder::new().name("coroq-models".into()).spawn(|| {
        let mut said = 0;
        loop {
            std::thread::sleep(REPORT_EVERY);
            let now = ANSWERS.load(Ordering::Relaxed);
            if now != said {
                tracing::info!(
                    answers = now,
                    since_last = now - said,
                    "models: the model check was handed the handle meaning no model and answered \"not loaded\", \
                     where it would have read its table 16 GB too far"
                );
                said = now;
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("models: no thread to say the model check's answers: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_counts_answers_not_loaded_and_leaves_by_the_checks_way_out() {
        let code = stub(0x1122_3344_5566_7788);
        assert_eq!(code.len(), 23);
        assert_eq!(code[..2], [0x48, 0xB8]);
        assert_eq!(code[2..10], 0x1122_3344_5566_7788u64.to_le_bytes());
        assert_eq!(code[10..14], [0xF0, 0x48, 0xFF, 0x00]);
        assert_eq!(code[14..16], [0x31, 0xC0]);
        assert_eq!(CHECK_BYTES[..6], [0x56, 0x53, 0x48, 0x83, 0xEC, 0x28]);
        assert_eq!(LEAVE_BYTES[2..], [0x48, 0x83, 0xC4, 0x28, 0x5B, 0x5E, 0xC3]);
        assert_eq!(code[16..], [0x48, 0x83, 0xC4, 0x28 + 8, 0x5B, 0x5E, 0xC3]);
    }

    #[test]
    fn the_branch_replaced_is_the_one_taken_for_no_model() {
        assert_eq!(CHECK_BYTES[15..22], [0x3D, 0xFF, 0xFF, 0xFF, 0x0F, 0x74, 0x4B]);
        assert_eq!(CHECK + 22 + CHECK_BYTES[21] as usize, NONE);
        let back = (NONE + NONE_BYTES.len()) as isize + isize::from(NONE_BYTES[6] as i8);
        assert_eq!(back as usize, CHECK + 22);
        assert!(NONE_BYTES.len() >= 5);
    }

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!(requested(None));
        assert!(requested(Some("1")));
        assert!(requested(Some("on")));
        for off in ["0", "off", " OFF ", "false", "no"] {
            assert!(!requested(Some(off)), "{off}");
        }
    }

    fn in_file(image: &[u8], rva: usize, len: usize) -> Option<&[u8]> {
        let u16_at = |o: usize| image.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let u32_at = |o: usize| image.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let pe = u32_at(0x3C)? as usize;
        let sections = usize::from(u16_at(pe + 6)?);
        let optional = usize::from(u16_at(pe + 20)?);
        (0..sections).find_map(|k| {
            let at = pe + 24 + optional + 40 * k;
            let (size, va, raw) = (u32_at(at + 8)? as usize, u32_at(at + 12)? as usize, u32_at(at + 20)? as usize);
            if !(va..va + size).contains(&rva) {
                return None;
            }
            image.get(raw + rva - va..raw + rva - va + len)
        })
    }

    #[test]
    fn the_bytes_are_those_of_the_title_image_on_this_machine() {
        let Some(local) = std::env::var_os("LOCALAPPDATA") else { return };
        let Some(path) = coroq_base::legacy::cached_image(std::path::Path::new(&local), "series-x", &IMAGE[..16]) else { return };
        let Ok(image) = std::fs::read(&path) else { return };
        assert_eq!(in_file(&image, CHECK, CHECK_BYTES.len()), Some(&CHECK_BYTES[..]));
        assert_eq!(in_file(&image, LEAVE, LEAVE_BYTES.len()), Some(&LEAVE_BYTES[..]));
        assert_eq!(in_file(&image, NONE, NONE_BYTES.len()), Some(&NONE_BYTES[..]));
        assert_eq!(in_file(&image, NONE + NONE_BYTES.len(), 8), Some(&[0xCC; 8][..]));
    }
}
