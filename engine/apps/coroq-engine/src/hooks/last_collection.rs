// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_LAST_COLLECTION";
const WITHOUT: &str = "an object of the scripts that has work to do at its own end can be left when a session ends, and stops the \
                       game";
const MOST: u32 = 64;

const ENDS: usize = 0x29D_FB55;
const ENDS_CODE: [u8; 35] = [
    0xE8, 0xD6, 0x0B, 0x00, 0x00, 0xB9, 0x08, 0x00, 0x00, 0x00, 0xE8, 0x7C, 0x94, 0x85, 0xFF, 0xE8, 0x77, 0x62, 0xFF, 0xFF,
    0xE8, 0xB2, 0x70, 0x66, 0x01, 0xE8, 0xBD, 0x92, 0x42, 0x01, 0xE8, 0xC8, 0x70, 0x66, 0x01,
];
const ENDS_CALL: usize = 20;
const COLLECTS: usize = 0x404_6C20;
const COLLECTS_CODE: [u8; 12] = [0x48, 0x83, 0xEC, 0x28, 0xB9, 0x01, 0x00, 0x00, 0x00, 0x31, 0xD2, 0xE8];

static TITLE: AtomicUsize = AtomicUsize::new(0);
static LEFT: AtomicU64 = AtomicU64::new(0);

fn requested(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

fn until_none(mut collect: impl FnMut() -> bool) -> (u32, bool) {
    for times in 1..=MOST {
        if !collect() {
            return (times, true);
        }
    }
    (MOST, false)
}

unsafe extern "system" fn collects_until_none() -> u8 {
    let title: unsafe extern "system" fn() -> u8 = unsafe { std::mem::transmute(TITLE.load(Ordering::Acquire)) };
    let (times, none) = until_none(|| unsafe { title() } != 0);
    if times > 1 {
        let sessions = LEFT.fetch_add(1, Ordering::Relaxed) + 1;
        if !none {
            tracing::warn!(times, "scripts: each collection at a session's end still found an object with work to do; the title goes on");
        } else if sessions.is_power_of_two() {
            tracing::info!(
                times,
                sessions,
                "scripts: a session's end left objects with work to do at their own end: they were collected again, until none was left"
            );
        }
    }
    u8::from(!none)
}

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &[(ENDS, &ENDS_CODE), (COLLECTS, &COLLECTS_CODE)]) }?;
    TITLE.store(base + COLLECTS, Ordering::Release);
    let call = std::array::from_fn(|i| ENDS_CODE[ENDS_CALL + i]);
    unsafe { coroq_loader::call_site(base + ENDS + ENDS_CALL, &call, collects_until_none as *const () as usize) }
        .map_err(|e| e.to_string())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if !requested(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("scripts: {WITHOUT} ({SWITCH}=0)");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("scripts: a session's end not placed for this build; {WITHOUT}");
        return;
    }
    match unsafe { place(base) } {
        Ok(()) => tracing::info!(
            "scripts: a session's end collects objects until none has work left to do, at title+{:#x} ({SWITCH}=0: once, as before)",
            ENDS + ENDS_CALL
        ),
        Err(e) => tracing::warn!("scripts: a session's end not placed: {e}; {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image::{self, jump, runnable};
    use super::*;

    const REPEATS: usize = 0x29D_FF17;
    const REPEATS_CODE: [u8; 9] = [0xE8, 0x04, 0x6D, 0x66, 0x01, 0x84, 0xC0, 0x75, 0xF7];

    #[test]
    fn the_code_is_the_titles_which_repeats_the_same_call_elsewhere() {
        title_image::assert_holds(ENDS, &ENDS_CODE);
        title_image::assert_holds(COLLECTS, &COLLECTS_CODE);
        assert_eq!(title_image::aims_at(ENDS, &ENDS_CODE, ENDS_CALL + 1, 0), COLLECTS);
        title_image::assert_holds(REPEATS, &REPEATS_CODE);
        assert_eq!(title_image::aims_at(REPEATS, &REPEATS_CODE, 1, 0), COLLECTS);
        assert_eq!(REPEATS_CODE[5..], [0x84, 0xC0, 0x75, (-9i8) as u8], "until the answer is none");
    }

    #[test]
    fn the_collection_goes_on_until_none_is_left_and_never_for_ever() {
        for left in [0, 1, 3] {
            let mut some = left;
            let more = || {
                some -= 1;
                some >= 0
            };
            assert_eq!(until_none(more), (left as u32 + 1, true));
        }
        assert_eq!(until_none(|| true), (MOST, false));
    }

    static OBJECTS: AtomicU64 = AtomicU64::new(0);

    extern "system" fn collects() -> u8 {
        let left = OBJECTS.load(Ordering::Relaxed);
        OBJECTS.store(left.saturating_sub(1), Ordering::Relaxed);
        u8::from(left > 1)
    }

    extern "system" fn nothing() {}

    #[test]
    fn no_object_is_left_after_the_titles_own_end_of_a_session() {
        const LEN: usize = 0x100;
        const CALLS: [usize; 6] = [0, 10, 15, ENDS_CALL, 25, 30];
        let mut code = vec![0x48, 0x83, 0xEC, 0x28];
        let start = code.len();
        code.extend(ENDS_CODE);
        code.extend([0x48, 0x83, 0xC4, 0x28, 0xC3]);
        code.resize(LEN, 0xCC);
        let (does_nothing, does_collect) = (LEN - 0x20, LEN - 0x10);
        for call in CALLS {
            assert_eq!(code[start + call], 0xE8);
            let to = if call == ENDS_CALL { does_collect } else { does_nothing };
            let distance = to as i32 - (start + call + 5) as i32;
            code[start + call + 1..start + call + 5].copy_from_slice(&distance.to_le_bytes());
        }
        let at = runnable(&code);
        jump(at + does_nothing, nothing as *const () as usize);
        jump(at + does_collect, collects as *const () as usize);
        let ends: unsafe extern "system" fn() = unsafe { std::mem::transmute(at) };
        let left_after = || {
            OBJECTS.store(3, Ordering::Relaxed);
            unsafe { ends() };
            OBJECTS.load(Ordering::Relaxed)
        };
        assert_eq!(left_after(), 2, "the title's own way: once");
        TITLE.store(at + does_collect, Ordering::Release);
        let site = start + ENDS_CALL;
        let call = std::array::from_fn(|i| code[site + i]);
        unsafe { coroq_loader::call_site(at + site, &call, collects_until_none as *const () as usize) }.expect("placed");
        assert_eq!(left_after(), 0);
        assert!(LEFT.load(Ordering::Relaxed) >= 1);
    }

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!([None, Some("1"), Some("")].into_iter().all(requested));
        assert!(!["0", "off", " OFF ", "false", "no"].into_iter().any(|off| requested(Some(off))));
    }
}
