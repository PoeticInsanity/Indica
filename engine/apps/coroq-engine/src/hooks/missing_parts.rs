// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const WITHOUT: &str = "an entity without its part ends the run there, as in the title";

const EMPTY_BYTES: usize = 0x1000;

static EMPTY: [AtomicU64; EMPTY_BYTES / 8] = [const { AtomicU64::new(0) }; EMPTY_BYTES / 8];

struct Search {
    at: usize,
    code: &'static [u8],
    call: usize,
    title: AtomicUsize,
    missing: AtomicU64,
}

static ACTIVITY: Search = Search {
    at: 0x69_AF10,
    code: &[
        0x48, 0x83, 0xEC, 0x28, 0x48, 0x83, 0xE1, 0xF0, 0x8B, 0x89, 0x9C, 0x00, 0x00, 0x00, 0xE8, 0xCD, 0xFC, 0xCC, 0x04,
        0xF6, 0x40, 0x20, 0x01, 0x0F, 0x94, 0xC0, 0x48, 0x83, 0xC4, 0x28, 0xC3,
    ],
    call: 14,
    title: AtomicUsize::new(0),
    missing: AtomicU64::new(0),
};

static FLAGS: Search = Search {
    at: 0x44F_4190,
    code: &[
        0x48, 0x83, 0xEC, 0x28, 0x48, 0x85, 0xC9, 0x74, 0x1B, 0x8B, 0x89, 0x9C, 0x00, 0x00, 0x00, 0xE8, 0xBC, 0xD6, 0xAA,
        0x00, 0x8A, 0x80, 0x5D, 0x0E, 0x00, 0x00, 0x24, 0x40, 0xC0, 0xE8, 0x06, 0x48, 0x83, 0xC4, 0x28, 0xC3, 0x31, 0xC0,
        0xEB, 0xF7,
    ],
    call: 15,
    title: AtomicUsize::new(0),
    missing: AtomicU64::new(0),
};

static DRAWN: Search = Search {
    at: 0x542_FC00,
    code: &[
        0x48, 0x83, 0xEC, 0x28, 0xE8, 0x47, 0x85, 0xA3, 0xFF, 0x48, 0x83, 0xC0, 0x10, 0x48, 0x83, 0xC4, 0x28, 0xC3,
    ],
    call: 4,
    title: AtomicUsize::new(0),
    missing: AtomicU64::new(0),
};

const FADE: usize = 0x8_F25B;
const FADE_CODE: [u8; 25] = [
    0x45, 0x84, 0xFF, 0x4C, 0x8D, 0xAF, 0xC4, 0x00, 0x00, 0x00, 0x4C, 0x0F, 0x44, 0xE3, 0x49, 0x8B, 0x44, 0x24, 0x28,
    0x8B, 0x88, 0xC4, 0x00, 0x00, 0x00,
];
const FADE_REPLACED: usize = 19;
const NO_FADE: usize = 0x8_F2CD;
const NO_FADE_CODE: [u8; 9] = [0x48, 0x85, 0xF6, 0x0F, 0x84, 0xEC, 0x00, 0x00, 0x00];
const CALL_LEN: usize = 5;

const BOUNDS: usize = 0x50E_7321;
const BOUNDS_CODE: [u8; 27] = [
    0x4A, 0x8B, 0x8C, 0x2B, 0x88, 0x01, 0x00, 0x00, 0xE8, 0xE2, 0x02, 0x00, 0x00, 0xC5, 0xF8, 0x28, 0x08, 0xC5, 0xF8,
    0x28, 0x50, 0x10, 0xC5, 0xF0, 0xC2, 0xC2, 0x02,
];
const BOUNDS_CALL: usize = 8;
const BOUNDS_OF: usize = 0x50E_7610;
const BOUNDS_OF_CODE: [u8; 5] = [0x48, 0x8D, 0x41, 0x70, 0xC3];
const BOUNDS_FIELD: usize = 0x70;

#[repr(C, align(16))]
struct Bounds([[f32; 4]; 2]);

static NOWHERE: Bounds = Bounds([[1.0, 1.0, 1.0, 0.0], [-1.0, -1.0, -1.0, 0.0]]);

static FADES: AtomicU64 = AtomicU64::new(0);
static INTERIORS: AtomicU64 = AtomicU64::new(0);

#[cold]
fn note(count: &AtomicU64, at: usize, what: &str) {
    let times = count.fetch_add(1, Ordering::Relaxed) + 1;
    if times.is_power_of_two() {
        tracing::warn!(times, "missing part: {what} (title+{at:#x}); the title reads through an empty pointer there");
    }
}

unsafe fn part_or_empty(search: &Search, entity: u32) -> usize {
    let title: unsafe extern "system" fn(u32) -> usize =
        unsafe { std::mem::transmute(search.title.load(Ordering::Acquire)) };
    let part = unsafe { title(entity) };
    if part != 0 {
        return part;
    }
    note(&search.missing, search.at + search.call, "an entity does not have the part looked for: it reads as zeros");
    EMPTY.as_ptr() as usize
}

unsafe extern "system" fn activity_part(entity: u32) -> usize {
    unsafe { part_or_empty(&ACTIVITY, entity) }
}

unsafe extern "system" fn flags_part(entity: u32) -> usize {
    unsafe { part_or_empty(&FLAGS, entity) }
}

unsafe extern "system" fn drawn_part(entity: u32) -> usize {
    unsafe { part_or_empty(&DRAWN, entity) }
}

extern "system" fn no_fade() {
    note(&FADES, FADE, "an entity, or the one that carries it, has no drawing data: it takes no fade from it");
}

extern "system" fn bounds_of(interior: usize) -> usize {
    if interior != 0 {
        return interior + BOUNDS_FIELD;
    }
    note(&INTERIORS, BOUNDS + BOUNDS_CALL, "an interior has no bounds yet: the search for the nearest passes it over");
    (&raw const NOWHERE) as usize
}

fn fade_stub(none: usize) -> Vec<u8> {
    let mut code = vec![
        0x45, 0x84, 0xFF, 0x4C, 0x0F, 0x44, 0xE3, 0x49, 0x8B, 0x44, 0x24, 0x28, 0x48, 0x85, 0xC0, 0x74, 0x08, 0x4C, 0x8D,
        0xAF, 0xC4, 0x00, 0x00, 0x00, 0xC3,
    ];
    code.extend([0x48, 0x83, 0x04, 0x24, (NO_FADE - FADE - CALL_LEN) as u8]);
    code.extend([0xFF, 0x25, 0, 0, 0, 0]);
    code.extend((none as u64).to_le_bytes());
    code
}

unsafe fn place_fade(at: usize) -> Result<(), coroq_loader::DetourError> {
    unsafe { coroq_loader::call_stub(at, &FADE_CODE[..FADE_REPLACED], &fade_stub(no_fade as *const () as usize)) }
}

unsafe fn holds(base: usize, rva: usize, bytes: &[u8]) -> bool {
    unsafe { std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) == bytes }
}

fn call_at(code: &[u8], call: usize) -> [u8; CALL_LEN] {
    std::array::from_fn(|i| code[call + i])
}

fn called(at: usize, call: &[u8; CALL_LEN]) -> usize {
    let distance = i32::from_le_bytes([call[1], call[2], call[3], call[4]]);
    (at + CALL_LEN).wrapping_add_signed(distance as isize)
}

unsafe fn place(base: usize, search: &Search, hook: usize) -> Result<(), String> {
    if !unsafe { holds(base, search.at, search.code) } {
        return Err("other code".to_owned());
    }
    let call = call_at(search.code, search.call);
    let at = base + search.at + search.call;
    search.title.store(called(at, &call), Ordering::Release);
    unsafe { coroq_loader::call_site(at, &call, hook) }.map_err(|e| e.to_string())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("missing part: not placed for this build; {WITHOUT}");
        return;
    }
    let hooks: [(&Search, usize); 3] = [
        (&ACTIVITY, activity_part as *const () as usize),
        (&FLAGS, flags_part as *const () as usize),
        (&DRAWN, drawn_part as *const () as usize),
    ];
    let mut placed = hooks.map(|(search, hook)| (search.at, unsafe { place(base, search, hook) })).to_vec();
    let fade = match unsafe { holds(base, FADE, &FADE_CODE) && holds(base, NO_FADE, &NO_FADE_CODE) } {
        true => unsafe { place_fade(base + FADE) }.map_err(|e| e.to_string()),
        false => Err("other code".to_owned()),
    };
    placed.push((FADE, fade));
    let bounds = match unsafe { holds(base, BOUNDS, &BOUNDS_CODE) && holds(base, BOUNDS_OF, &BOUNDS_OF_CODE) } {
        true => {
            let call = call_at(&BOUNDS_CODE, BOUNDS_CALL);
            unsafe { coroq_loader::call_site(base + BOUNDS + BOUNDS_CALL, &call, bounds_of as *const () as usize) }
                .map_err(|e| e.to_string())
        }
        false => Err("other code".to_owned()),
    };
    placed.push((BOUNDS, bounds));
    let ok = placed.iter().filter(|(_, r)| r.is_ok()).count();
    for (at, error) in placed.iter().filter_map(|(at, r)| r.as_ref().err().map(|e| (at, e))) {
        tracing::warn!("missing part: title+{at:#x} not guarded: {error}; {WITHOUT}");
    }
    tracing::info!("missing part: {ok} of {} places of the title check for an entity without the part they read", placed.len());
}

#[cfg(test)]
mod tests {
    use super::super::title_image;
    use super::*;

    #[test]
    fn the_bytes_are_those_of_the_title_image_on_this_machine() {
        for search in [&ACTIVITY, &FLAGS, &DRAWN] {
            title_image::assert_holds(search.at, search.code);
        }
        title_image::assert_holds(FADE, &FADE_CODE);
        title_image::assert_holds(NO_FADE, &NO_FADE_CODE);
        title_image::assert_holds(BOUNDS, &BOUNDS_CODE);
        title_image::assert_holds(BOUNDS_OF, &BOUNDS_OF_CODE);
    }

    #[test]
    fn each_call_replaced_is_the_search_for_the_part() {
        for (search, title) in [(&ACTIVITY, 0x536_ABF0), (&FLAGS, 0x4FA_1860), (&DRAWN, 0x4E6_8150)] {
            assert_eq!(search.code[search.call], 0xE8);
            assert_eq!(called(search.at + search.call, &call_at(search.code, search.call)), title);
        }
        let far = u32::from_le_bytes([FLAGS.code[22], FLAGS.code[23], FLAGS.code[24], FLAGS.code[25]]) as usize;
        assert!(far == 0xE5D && far < EMPTY_BYTES);
        assert_eq!(called(BOUNDS + BOUNDS_CALL, &call_at(&BOUNDS_CODE, BOUNDS_CALL)), BOUNDS_OF);
        assert_eq!(usize::from(BOUNDS_OF_CODE[3]), BOUNDS_FIELD);
    }

    unsafe extern "system" fn found_unless_zero(entity: u32) -> usize {
        entity as usize * 0x100
    }

    fn relocated(search: &Search, hook: usize) -> usize {
        let mut code = search.code.to_vec();
        code[search.call..search.call + CALL_LEN].copy_from_slice(&[0xE8, 0, 0, 0, 0]);
        let at = title_image::runnable(&code);
        search.title.store(found_unless_zero as *const () as usize, Ordering::Release);
        unsafe { coroq_loader::call_site(at + search.call, &[0xE8, 0, 0, 0, 0], hook) }.expect("placed");
        at
    }

    #[test]
    fn an_entity_without_its_part_reads_as_zeros_in_the_title_s_own_code() {
        #[repr(align(16))]
        struct Entity([u32; 64]);
        let without = Entity([0; 64]);
        let at = relocated(&ACTIVITY, activity_part as *const () as usize);
        let idle: unsafe extern "system" fn(usize) -> u8 = unsafe { std::mem::transmute(at) };
        assert_eq!(unsafe { idle(without.0.as_ptr() as usize) }, 1);
        let at = relocated(&FLAGS, flags_part as *const () as usize);
        let flag: unsafe extern "system" fn(usize) -> u8 = unsafe { std::mem::transmute(at) };
        assert_eq!(unsafe { (flag(without.0.as_ptr() as usize), flag(0)) }, (0, 0));
        let at = relocated(&DRAWN, drawn_part as *const () as usize);
        let drawn: unsafe extern "system" fn(u32) -> usize = unsafe { std::mem::transmute(at) };
        assert_eq!(unsafe { drawn(7) }, 7 * 0x100 + 0x10);
        let empty = unsafe { drawn(0) };
        assert_eq!(empty, EMPTY.as_ptr() as usize + 0x10);
        let read = unsafe { std::slice::from_raw_parts(empty as *const u8, EMPTY_BYTES - 0x10) };
        assert!(read.iter().all(|&b| b == 0));
    }

    #[test]
    fn an_interior_without_bounds_is_never_the_nearest() {
        assert_eq!(bounds_of(0x5000), 0x5070);
        let at = bounds_of(0);
        assert_eq!(at % 16, 0);
        let [least, most] = unsafe { (at as *const [[f32; 4]; 2]).read() };
        assert!((0..3).all(|axis| least[axis] > most[axis]));
    }

    #[test]
    fn the_fade_takes_the_title_s_way_without_one_when_the_drawing_data_is_missing() {
        assert_eq!(FADE_CODE[FADE_REPLACED..][..2], [0x8B, 0x88]);
        assert!(NO_FADE - FADE - CALL_LEN <= 0x7F);
        let mut code = vec![0x53, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x57, 0x48, 0x83, 0xEC, 0x20];
        code.extend([0x48, 0x89, 0xCB, 0x49, 0x89, 0xD4, 0x45, 0x89, 0xC7, 0x4C, 0x89, 0xCF, 0x41, 0xBD, 7, 0, 0, 0]);
        let leave = [0x4C, 0x89, 0x2F, 0x48, 0x83, 0xC4, 0x20, 0x41, 0x5F, 0x41, 0x5D, 0x41, 0x5C, 0x5F, 0x5B, 0xC3];
        let start = code.len();
        code.extend(&FADE_CODE[..FADE_REPLACED]);
        code.extend(leave);
        code.resize(start + NO_FADE - FADE, 0xCC);
        code.extend([0x31, 0xC0]);
        code.extend(leave);
        let at = title_image::runnable(&code);
        unsafe { place_fade(at + start) }.expect("placed");
        let run: unsafe extern "system" fn(*const usize, *const usize, u32, *mut usize) -> usize =
            unsafe { std::mem::transmute(at) };
        let entity = |data: usize| [0usize, 0, 0, 0, 0, data, 0, 0];
        let mut kept = [0usize; 1];
        let data_at = kept.as_mut_ptr();
        let answer = |own: usize, carrier: usize, use_carrier: u32| {
            let result = unsafe { run(entity(own).as_ptr(), entity(carrier).as_ptr(), use_carrier, data_at) };
            (result, unsafe { data_at.read() })
        };
        let passed = data_at as usize + 0xC4;
        assert_eq!(answer(0x1111, 0x2222, 0), (0x1111, passed));
        assert_eq!(answer(0x1111, 0x2222, 1), (0x2222, passed));
        assert_eq!(answer(0, 0x2222, 0), (0, 7));
        assert_eq!(answer(0x1111, 0, 1), (0, 7));
        assert_eq!(answer(0x1111, 0, 0), (0x1111, passed));
    }
}
