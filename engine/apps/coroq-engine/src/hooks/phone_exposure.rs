// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const SET: usize = 0x3C2_3680;
const SET_BYTES: [u8; 48] = [
    0x48, 0x83, 0xEC, 0x28, 0x89, 0xCA, 0x48, 0x8D, 0x0D, 0x33, 0x32, 0xF2, 0x06, 0xE8, 0xAE, 0xE9, 0xA5, 0xFC, 0x89, 0x05,
    0x6C, 0x84, 0xF2, 0x06, 0xC7, 0x05, 0x6A, 0x84, 0xF2, 0x06, 0xFF, 0xFF, 0xFF, 0xFF, 0xB9, 0x03, 0x00, 0x00, 0x00, 0x48,
    0x83, 0xC4, 0x28, 0xE9, 0x40, 0xA2, 0xF5, 0x01,
];
const SET_ENTRY: usize = 6;
const CLEAR: usize = 0x3C3_5F40;
const CLEAR_BYTES: [u8; 44] = [
    0x48, 0xB8, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x80, 0x3F, 0xB9, 0x03, 0x00, 0x00, 0x00, 0x48, 0x89, 0x05, 0xAE, 0x5B,
    0xF1, 0x06, 0xC7, 0x05, 0xAC, 0x5B, 0xF1, 0x06, 0xFF, 0xFF, 0xFF, 0xFF, 0xC6, 0x05, 0xB1, 0x5B, 0xF1, 0x06, 0x00, 0xE9,
    0x84, 0x79, 0xF4, 0x01,
];
const CLEAR_ENTRY: usize = 10;
const ASK: usize = 0x5B7_D8F0;
const ASK_BYTES: [u8; 7] = [0x89, 0x0D, 0x0A, 0xBF, 0xAD, 0x01, 0xC3];
const AT_ONCE: usize = 0x765_9800;
const LOOK: usize = 0xAB4_BB04;

const ASKED: u32 = 3;
const PHONE: u32 = 0x89FC_4A95;
const NO_LOOK: i32 = -1;

static TITLE_SET: AtomicUsize = AtomicUsize::new(0);
static TITLE_CLEAR: AtomicUsize = AtomicUsize::new(0);
static BASE: AtomicUsize = AtomicUsize::new(0);
static PHONE_LOOK: AtomicI32 = AtomicI32::new(NO_LOOK);

fn eased<R>(at_once: &AtomicU32, phone: bool, title: impl FnOnce() -> R) -> R {
    let before = at_once.load(Ordering::Relaxed);
    let result = title();
    if phone {
        let _ = at_once.compare_exchange(ASKED, before, Ordering::Relaxed, Ordering::Relaxed);
    }
    result
}

fn is_phone(look: i32, phone: i32) -> bool {
    look != NO_LOOK && look == phone
}

fn at_once() -> &'static AtomicU32 {
    unsafe { AtomicU32::from_ptr((BASE.load(Ordering::Relaxed) + AT_ONCE) as *mut u32) }
}

fn look() -> i32 {
    unsafe { ((BASE.load(Ordering::Relaxed) + LOOK) as *const i32).read_volatile() }
}

extern "system" fn set(name: u32) -> u64 {
    let title: extern "system" fn(u32) -> u64 = unsafe { std::mem::transmute(TITLE_SET.load(Ordering::Acquire)) };
    let phone = name == PHONE;
    let result = eased(at_once(), phone, || title(name));
    if phone {
        PHONE_LOOK.store(look(), Ordering::Relaxed);
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::info!("phone: it comes out, and the scene's exposure eases as it does elsewhere");
        }
    }
    result
}

extern "system" fn clear() -> u64 {
    let title: extern "system" fn() -> u64 = unsafe { std::mem::transmute(TITLE_CLEAR.load(Ordering::Acquire)) };
    eased(at_once(), is_phone(look(), PHONE_LOOK.load(Ordering::Relaxed)), || title())
}

unsafe fn detour(base: usize) -> Result<(), String> {
    let around: [(usize, &[u8]); 3] = [(SET, &SET_BYTES), (CLEAR, &CLEAR_BYTES), (ASK, &ASK_BYTES)];
    let other = around
        .iter()
        .find(|(rva, bytes)| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) } != *bytes);
    if let Some((rva, _)) = other {
        return Err(format!("title+{rva:#x} is not the code read for this fix"));
    }
    BASE.store(base, Ordering::Relaxed);
    unsafe {
        coroq_loader::detour(base + CLEAR, &CLEAR_BYTES[..CLEAR_ENTRY], &[], clear as *const () as usize, &TITLE_CLEAR)
            .and_then(|()| coroq_loader::detour(base + SET, &SET_BYTES[..SET_ENTRY], &[], set as *const () as usize, &TITLE_SET))
    }
    .map_err(|e| e.to_string())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "the scene's exposure jumps when the phone comes out";
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::info!("phone: no site for this build: {WITHOUT}");
        return;
    }
    match unsafe { detour(base) } {
        Ok(()) => tracing::info!("phone: the scene's exposure eases when it comes out and goes away (title+{SET:#x}, title+{CLEAR:#x})"),
        Err(why) => tracing::warn!("phone: {why}: {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phone_leaves_the_exposure_as_it_was_and_nothing_else_does() {
        for (phone, before, title, after) in [(true, 0, ASKED, 0), (true, 2, ASKED, 2), (false, 0, ASKED, ASKED), (true, 0, 2, 2)] {
            let counter = AtomicU32::new(before);
            assert_eq!(
                eased(&counter, phone, || {
                    counter.store(title, Ordering::Relaxed);
                    7
                }),
                7
            );
            assert_eq!(counter.load(Ordering::Relaxed), after, "{phone} {before} {title}");
        }
        assert!(is_phone(3553, 3553));
        assert!(!is_phone(63, 3553));
        assert!(!is_phone(NO_LOOK, NO_LOOK));
    }

    #[test]
    fn the_bytes_are_those_of_the_title_image_on_this_machine() {
        let Some(title) = crate::hooks::title_image::record(IMAGE) else { return };
        for (rva, bytes) in [(SET, &SET_BYTES[..]), (CLEAR, &CLEAR_BYTES[..]), (ASK, &ASK_BYTES[..])] {
            assert_eq!(title.at(rva, bytes.len()), Some(bytes), "title+{rva:#x}");
        }
        let target = |at: usize, end: usize| {
            let to = i32::from_le_bytes(title.at(at, 4).unwrap().try_into().unwrap());
            end.wrapping_add_signed(to as isize)
        };
        assert_eq!(target(SET + 20, SET + 24), LOOK);
        assert_eq!(target(SET + 44, SET + 48), ASK);
        assert_eq!(target(CLEAR + 18, CLEAR + 22), LOOK);
        assert_eq!(target(CLEAR + 40, CLEAR + 44), ASK);
        assert_eq!(target(ASK + 2, ASK + 6), AT_ONCE);
    }
}
