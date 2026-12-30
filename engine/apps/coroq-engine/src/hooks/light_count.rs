// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering::Acquire, Ordering::Relaxed};

use coroq_hle::diag::turns::Turns;
use coroq_hle::rr_denoising;

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_GI_LONG_COUNT";

const GATHERS: usize = 0x22_A3B0;
const ENTRY: [u8; 5] = [0x53, 0x48, 0x83, 0xEC, 0x20];
const COUNTS: usize = 0x22_A494;
const COUNTS_BYTES: [u8; 39] = [
    0x8B, 0x0D, 0x8A, 0xFC, 0x53, 0x08, 0x41, 0xB8, 0xFF, 0xFF, 0x00, 0x00, 0xBA, 0x1F, 0x00, 0x00, 0x00, 0xFF, 0xC1, 0x84,
    0xC0, 0x41, 0x0F, 0x45, 0xD0, 0x21, 0xCA, 0x89, 0x15, 0x6F, 0xFC, 0x53, 0x08, 0x89, 0x15, 0x05, 0xFD, 0x53, 0x08,
];
const COUNT: usize = 0x876_A124;
const COUNTED: usize = 0x876_A1C0;
const SHORT: u32 = 0x1F;
const LONG: u32 = 0xFFFF;
const LINES: u8 = 16;

static BODY: AtomicUsize = AtomicUsize::new(0);
static BASE: OnceLock<usize> = OnceLock::new();
static TURNS: Turns = Turns::of(SWITCH);
static SAID: AtomicU8 = AtomicU8::new(0);

fn longer(before: u32, after: u32) -> Option<u32> {
    let next = before.wrapping_add(1);
    (after == next & SHORT).then_some(next & LONG)
}

unsafe fn count(base: usize, gathers: extern "system" fn(), long: bool) -> Option<u32> {
    let at = (base + COUNT) as *mut u32;
    let before = unsafe { at.read_volatile() };
    gathers();
    let next = longer(before, unsafe { at.read_volatile() }).filter(|_| long)?;
    unsafe {
        at.write_volatile(next);
        ((base + COUNTED) as *mut u32).write_volatile(next);
    }
    Some(next)
}

extern "system" fn gathers() {
    let original: extern "system" fn() = unsafe { std::mem::transmute(BODY.load(Acquire)) };
    let Some(&base) = BASE.get() else { return original() };
    let next = unsafe { count(base, original, rr_denoising() && TURNS.on()) };
    let said = SAID.load(Relaxed);
    if said < LINES && (said % 2 == 1) != next.is_some() {
        SAID.store(said + 1, Relaxed);
        match next {
            Some(next) => tracing::info!(
                "the light the rays gather: its pictures are counted to 65536 from this one on, number {next}: Ray Reconstruction \
                 denoises ({SWITCH}=1)"
            ),
            None => tracing::info!("the light the rays gather: its pictures are counted as the title counts them again ({SWITCH}=1)"),
        }
    }
}

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &[(GATHERS, &ENTRY), (COUNTS, &COUNTS_BYTES)])? };
    let _ = BASE.set(base);
    unsafe { coroq_loader::detour(base + GATHERS, &ENTRY, &[], gathers as *const () as usize, &BODY) }
        .map_err(|e| format!("title+{GATHERS:#x}: {e}"))
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.trim() == "1")
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if !asked(std::env::var(SWITCH).ok().as_deref()) && !TURNS.takes_turns() {
        return;
    }
    const WITHOUT: &str = "the title counts the pictures of the light the rays gather to 32";
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("the light the rays gather: no site for this build: {WITHOUT} ({SWITCH})");
        return;
    }
    match unsafe { place(base) } {
        Ok(()) => tracing::info!(
            "the light the rays gather: while Ray Reconstruction denoises, its pictures are counted to 65536 as the title does \
             itself elsewhere, not to 32 ({SWITCH}=1)"
        ),
        Err(why) => tracing::warn!("the light the rays gather: {why}: {WITHOUT} ({SWITCH})"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image::{assert_aims, assert_holds, with_code, write};
    use super::*;

    const LENGTH: usize = 0x111;
    const RAYS: usize = 0x22_9B60;
    const LONG_COUNT: usize = 0x520_53D0;
    const YES: [usize; 1] = [0x22_9B80];
    const NO: [usize; 4] = [0x202_E660, 0x522_0E10, 0x4F8_62F0, 0x4F8_62D0];
    const REFUSED: usize = 0x6B4_DD00;
    const NOWHERE: usize = 0x98C_1460;

    fn answers(base: usize, at: usize, answer: u8) {
        write(base + at, &[0xB0, answer, 0xC3]);
    }

    fn title(from: u32) -> Option<usize> {
        let data = [&[RAYS, LONG_COUNT, COUNT, REFUSED, NOWHERE], &YES[..], &NO].concat();
        let base = with_code(&[(GATHERS, LENGTH)], &data)?;
        [RAYS].into_iter().chain(YES).for_each(|at| answers(base, at, 1));
        [LONG_COUNT].into_iter().chain(NO).for_each(|at| answers(base, at, 0));
        write(base + COUNT, &from.to_le_bytes());
        Some(base)
    }

    fn numbers(base: usize) -> [u32; 2] {
        [COUNT, COUNTED].map(|at| unsafe { ((base + at) as *const u32).read() })
    }

    fn body(base: usize) -> extern "system" fn() {
        unsafe { std::mem::transmute(base + GATHERS) }
    }

    #[test]
    fn it_is_off_unless_asked() {
        assert_eq!([None, Some(""), Some("0"), Some("1"), Some(" 1 ")].map(asked), [false, false, false, true, true]);
    }

    #[test]
    fn the_title_is_as_it_was_read() {
        assert_holds(GATHERS, &ENTRY);
        assert_holds(COUNTS, &COUNTS_BYTES);
        assert_aims(&[(COUNT, COUNTS + 2, 0), (COUNT, COUNTS + 29, 0), (COUNTED, COUNTS + 35, 0), (LONG_COUNT, COUNTS - 4, 0)]);
    }

    #[test]
    fn the_title_starts_again_after_32_pictures_and_ours_after_65536_with_the_same_last_five_bits() {
        let Some(base) = title(20) else { return };
        for picture in 21..200u32 {
            assert_eq!(unsafe { count(base, body(base), false) }, None);
            assert_eq!(numbers(base), [picture % 32; 2]);
        }
        let Some(base) = title(20) else { return };
        for picture in 21..70_000u32 {
            assert_eq!(unsafe { count(base, body(base), true) }, Some(picture % 65_536));
            assert_eq!(numbers(base), [picture % 65_536; 2]);
        }
        let short = (69_999 % 65_536 + 1) % 32;
        assert_eq!(unsafe { count(base, body(base), false) }, None);
        assert_eq!(numbers(base), [short; 2], "back to the title's own number, one picture later");
    }

    #[test]
    fn a_title_that_counts_long_by_itself_or_traces_no_ray_is_left_alone() {
        let Some(base) = title(1000) else { return };
        answers(base, LONG_COUNT, 1);
        assert_eq!(unsafe { count(base, body(base), true) }, None);
        assert_eq!(numbers(base), [1001; 2]);
        answers(base, RAYS, 0);
        for from in [1001, 31, 0] {
            write(base + COUNT, &u32::to_le_bytes(from));
            assert_eq!(unsafe { count(base, body(base), true) }, None);
            assert_eq!(numbers(base), [from, 1001]);
        }
    }

    #[test]
    fn once_placed_it_changes_nothing_while_ray_reconstruction_does_not_denoise() {
        let (Some(plain), Some(placed)) = (title(7), title(7)) else { return };
        assert_eq!(unsafe { place(placed) }, Ok(()));
        for _ in 0..100 {
            body(plain)();
            body(placed)();
            assert_eq!(numbers(plain), numbers(placed));
        }
    }

    #[test]
    fn other_code_is_left_alone() {
        let Some(base) = title(7) else { return };
        let code = || unsafe { std::slice::from_raw_parts((base + GATHERS) as *const u8, LENGTH) }.to_vec();
        for at in [GATHERS + 1, COUNTS + 13, COUNTS + COUNTS_BYTES.len() - 1] {
            let was = unsafe { ((base + at) as *const u8).read() };
            write(base + at, &[was ^ 1]);
            let before = code();
            assert!(unsafe { place(base) }.is_err());
            assert_eq!(code(), before);
            write(base + at, &[was]);
        }
    }
}
