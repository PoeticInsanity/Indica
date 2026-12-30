// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Once;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_MARKED_LAST";
const WITHOUT: &str = "a place of the world is marked taken before what it holds is there, and clearing the world at that moment \
                       stops the game";

const POOL: usize = 0xA04_EC10;
const POOL_MARKS: usize = 0x28;
const POOL_MASK: usize = 0x30;

const MARK: usize = 0xE5_0F92;
const MARK_CODE: [u8; 11] = [0x8B, 0x41, 0x30, 0x4C, 0x8B, 0x41, 0x28, 0x43, 0x09, 0x04, 0x88];
const LATER: [u8; 11] = [0x90; 11];

const NUMBER: usize = 0xE5_102B;
const NUMBER_CODE: [u8; 26] = [
    0x48, 0x8D, 0x8F, 0x80, 0x0A, 0x00, 0x00, 0x48, 0x03, 0x05, 0xAF, 0x92, 0x30, 0x09, 0x48, 0x89, 0x87, 0x30, 0x0C, 0x00,
    0x00, 0xE8, 0xBB, 0x2E, 0x05, 0x04,
];
const NUMBER_CALL: usize = 21;
const KEEPS: usize = 0x4EA_3F00;
const KEEPS_CODE: [u8; 4] = [0x48, 0x89, 0x11, 0xC3];

static POOL_AT: AtomicUsize = AtomicUsize::new(0);

fn requested(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

unsafe fn mark(pool: usize, number: usize) {
    let marks = unsafe { ((pool + POOL_MARKS) as *const usize).read() };
    let mask = unsafe { ((pool + POOL_MASK) as *const u32).read() };
    unsafe { AtomicU32::from_ptr((marks + 4 * number) as *mut u32) }.fetch_or(mask, Ordering::Release);
}

unsafe extern "system" fn keeps_its_number(at: *mut u64, number: u64) {
    static SAID: Once = Once::new();
    unsafe {
        at.write(number);
        mark((POOL_AT.load(Ordering::Acquire) as *const usize).read(), number as usize);
    }
    SAID.call_once(|| tracing::info!("places of the world: the first one was marked taken once all of it was there"));
}

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &[(MARK, &MARK_CODE), (NUMBER, &NUMBER_CODE), (KEEPS, &KEEPS_CODE)]) }?;
    let call = std::array::from_fn(|i| NUMBER_CODE[NUMBER_CALL + i]);
    POOL_AT.store(base + POOL, Ordering::Release);
    unsafe {
        coroq_loader::call_site(base + NUMBER + NUMBER_CALL, &call, keeps_its_number as *const () as usize)
            .and_then(|()| coroq_loader::patch(base + MARK, &MARK_CODE, &LATER))
    }
    .map_err(|e| e.to_string())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if !requested(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("places of the world: {WITHOUT} ({SWITCH}=0)");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("places of the world: not placed for this build; {WITHOUT}");
        return;
    }
    match unsafe { place(base) } {
        Ok(()) => tracing::info!(
            "places of the world: each is marked taken once all of it is there, not before, at title+{NUMBER:#x} \
             ({SWITCH}=0: as before)"
        ),
        Err(e) => tracing::warn!("places of the world: not placed: {e}; {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image::{self, jump, write};
    use super::*;

    const MAKES: (usize, usize) = (0xE5_0F40, 0x110);
    const COMMITS: usize = 0x4_C030;
    const FILLS: usize = 0xE5_1050;
    const FLAGS: [usize; 4] = [0xA15_A2C0, 0xA15_A2C8, 0xA15_A2D8, 0xA15_A2E8];
    const ENTRY: usize = 0x1000;
    const MASK: u32 = 0x1_FFFF;
    const FREE: u32 = 0x2A_0000;

    static MARKS_SEEN: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
    static WORD: AtomicUsize = AtomicUsize::new(0);

    fn see(which: usize) {
        MARKS_SEEN[which].store(unsafe { (WORD.load(Ordering::Relaxed) as *const u32).read_volatile() }, Ordering::Relaxed);
    }

    extern "system" fn commits(_: usize) {
        see(0);
    }

    extern "system" fn fills(_: usize) {
        see(1);
    }

    #[repr(C)]
    struct Pool {
        entries: usize,
        size: u32,
        count: u32,
        used: u32,
        _none: u32,
        commit: usize,
        free: u64,
        marks: usize,
        mask: u32,
    }

    #[test]
    fn the_code_is_the_titles() {
        title_image::assert_holds(MARK, &MARK_CODE);
        title_image::assert_holds(NUMBER, &NUMBER_CODE);
        title_image::assert_holds(KEEPS, &KEEPS_CODE);
        assert_eq!(title_image::aims_at(NUMBER, &NUMBER_CODE, NUMBER_CALL + 1, 0), KEEPS);
        assert_eq!(NUMBER + NUMBER_CODE.len(), MAKES.0 + 0x105);
        title_image::assert_aims(&[(POOL, 0xE5_0F4C, 0), (COMMITS, 0xE5_0FBD, 0), (FILLS, 0xE5_0FC5, 0)]);
        let fields = [0xE5_0FE8, 0xE5_0FFE, 0xE5_1016, 0xE5_1035];
        title_image::assert_aims(&std::array::from_fn::<_, 4, _>(|i| (FLAGS[i], fields[i], 0)));
    }

    #[test]
    fn a_place_is_marked_once_all_of_it_is_there_in_the_titles_own_code() {
        let data = [&[POOL][..], &FLAGS].concat();
        let stand_ins = [(COMMITS, 12), (FILLS, 12)];
        let Some(base) = title_image::with_code(&[&[MAKES, (KEEPS, 4)][..], &stand_ins].concat(), &data) else { return };
        jump(base + COMMITS, commits as *const () as usize);
        jump(base + FILLS, fills as *const () as usize);
        let mut entries = vec![0u64; 3 * ENTRY / 8];
        let mut marks = [FREE | 1, FREE | 2, FREE | MASK];
        let mut bytes = [0u64; 64];
        let mut pool = Pool {
            entries: entries.as_mut_ptr() as usize,
            size: ENTRY as u32,
            count: 3,
            used: 0,
            _none: 0,
            commit: 1,
            free: 0,
            marks: marks.as_mut_ptr() as usize,
            mask: MASK,
        };
        let pool_at = &raw mut pool;
        write(base + POOL, &(pool_at as usize).to_le_bytes());
        FLAGS.iter().for_each(|&at| write(base + at, &(bytes.as_mut_ptr() as usize).to_le_bytes()));
        let makes: unsafe extern "system" fn(*mut u32) -> usize = unsafe { std::mem::transmute(base + MAKES.0) };
        let mut made = |number: usize| {
            WORD.store(unsafe { marks.as_mut_ptr().add(number) } as usize, Ordering::Relaxed);
            let mut told = u32::MAX;
            let at = unsafe { makes(&raw mut told) };
            assert_eq!((at, told), (unsafe { entries.as_ptr().byte_add(number * ENTRY) } as usize, number as u32));
            assert_eq!(unsafe { ((at + 0xA80) as *const u64).read() }, number as u64);
            assert!(unsafe { ((at + 0xC38) as *const usize).read() } != 0, "the address the clearing writes through");
            let taken = |word: u32| word & MASK == MASK;
            let seen = MARKS_SEEN.each_ref().map(|seen| taken(seen.load(Ordering::Relaxed)));
            let word = unsafe { (WORD.load(Ordering::Relaxed) as *const u32).read_volatile() };
            assert_eq!(word, FREE | MASK, "marked at the end, the rest of its word kept");
            seen
        };
        assert_eq!(made(0), [true; 2], "the title's own way: marked before there is anything there");
        unsafe { place(base) }.expect("placed");
        assert_eq!(made(1), [false; 2], "nothing walks into what is not there yet");
        assert_eq!(unsafe { (&raw const (*pool_at).used).read() }, 2);
        assert!(unsafe { place(base) }.is_err(), "the code is not the title's any more");
    }

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!([None, Some("1"), Some("")].into_iter().all(requested));
        assert!(!["0", "off", " OFF ", "false", "no"].into_iter().any(|off| requested(Some(off))));
    }
}
