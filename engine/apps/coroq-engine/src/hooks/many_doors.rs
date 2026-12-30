// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{
    AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_MANY_DOORS";

const IN_A_BYTE: u32 = 255;
pub(super) const DOORS_SEEN: usize = 0x753_28B8;
const VIEWS: usize = 0xA94_BBB0;
const VIEW_LEN: usize = 0x730;
const PLACE: usize = 0xF0;
const VIEW_OF_THE_PICTURE: usize = 0xA21_0D10;
const STEPS: [u32; 6] = [64, 128, 192, 256, 300, 350];
const DOORS_READ: usize = 0x4D_B3BC;
const DOORS_READ_BYTES: [u8; 7] = [0x44, 0x8B, 0x25, 0xF5, 0x74, 0x05, 0x07];
const FROM_THE_FIRST: usize = 0x4D_B448;
const FROM_THE_FIRST_BYTES: [u8; 3] = [0x45, 0x31, 0xF6];
const TAKES_ONE: usize = 0x4D_B4E2;
const TAKES_ONE_BYTES: [u8; 4] = [0x41, 0x0F, 0xB6, 0xC6];
const TAKES_ONE_WHOLE: [u8; 4] = [0x44, 0x89, 0xF0, 0x90];
const KEEPS_ITS_NUMBER: usize = 0x4D_B549;
const KEEPS_ITS_NUMBER_BYTES: [u8; 5] = [0x44, 0x89, 0x74, 0x24, 0x58];
const GOES_ON: usize = 0x4D_BD4E;
const GOES_ON_BYTES: [u8; 7] = [0x41, 0xFE, 0xC6, 0x41, 0x0F, 0xB6, 0xC6];
const GOES_ON_WHOLE: [u8; 7] = [0x41, 0xFF, 0xC6, 0x44, 0x89, 0xF0, 0x90];

static TITLE: AtomicUsize = AtomicUsize::new(0);
static SAID: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];

fn requested(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

fn is_more(said: &AtomicUsize, doors: u32) -> bool {
    let step = STEPS.partition_point(|&step| step <= doors);
    said.fetch_max(step, Relaxed) < step
}

pub(super) fn drawn() {
    let base = TITLE.load(Acquire);
    if base == 0 {
        return;
    }
    let doors = unsafe { ((base + DOORS_SEEN) as *const u32).read_volatile() };
    let titles = doors.saturating_sub(super::view_margin::doors_added());
    let more = [doors, titles].iter().zip(&SAID).filter(|&(&doors, said)| is_more(said, doors)).count();
    if more == 0 {
        return;
    }
    let view = unsafe { ((base + VIEW_OF_THE_PICTURE) as *const u32).read_volatile() } as usize & 1;
    let [x, y, z] = unsafe { ((base + VIEWS + VIEW_LEN * view + PLACE) as *const [f32; 3]).read_volatile() };
    let past = if doors > IN_A_BYTE { ", past the 255 the title's own count can reach: it goes through each once" } else { "" };
    tracing::info!(
        "doors in sight: {doors}, more than in any picture before, {titles} of them the title's own, from {x:.1} {y:.1} \
         {z:.1}{past}"
    );
}

unsafe fn place(base: usize) -> Result<(), String> {
    let known: [(usize, &[u8]); 3] = [
        (DOORS_READ, &DOORS_READ_BYTES),
        (FROM_THE_FIRST, &FROM_THE_FIRST_BYTES),
        (KEEPS_ITS_NUMBER, &KEEPS_ITS_NUMBER_BYTES),
    ];
    unsafe {
        title_has(base, &known)?;
        coroq_loader::patch_all(&[
            (base + TAKES_ONE, &TAKES_ONE_BYTES, &TAKES_ONE_WHOLE),
            (base + GOES_ON, &GOES_ON_BYTES, &GOES_ON_WHOLE),
        ])
        .map_err(|e| e.to_string())
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "with more than 255 doors in sight, the title may go through them for ever, and stop";
    if !requested(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("doors in sight: {WITHOUT} ({SWITCH}=0)");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("doors in sight: not placed for this build; {WITHOUT}");
        return;
    }
    match unsafe { place(base) } {
        Ok(()) => {
            TITLE.store(base, Release);
            tracing::info!(
                "doors in sight: the title goes through each of them once, however many there are, at title+{GOES_ON:#x} \
                 ({SWITCH}=0: as before)"
            );
        }
        Err(e) => tracing::warn!("doors in sight: not placed: {e}; {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, OnceLock, PoisonError};

    use super::super::title_image::{self, jump, write};
    use super::*;

    const GOES_THROUGH_THEM: usize = 0x4D_B220;
    const ITS_LEN: usize = 0x4D_C2DB - GOES_THROUGH_THEM;
    const NUMBERS: (usize, usize) = (0x5FC_6ED8, 0xA8);
    const DOORS: usize = 0x753_1DC8;
    const MOST_DOORS: usize = 0x15E;
    const OF_THE_PICTURE: [std::ops::Range<usize>; 8] = [
        0x855_2260..0x855_8000,
        0x855_A368..0x855_A370,
        0x8D5_9C60..0x8D6_A300,
        0x753_1000..0x753_3000,
        0x99F_ECF8..0x99F_ED00,
        0xA21_0D10..0xA21_0D14,
        0xA94_BBB0..0xA94_C2E0,
        0x614_F000..0x615_E000,
    ];
    const KEPT: usize = 0x8D6_A2F0;
    const COPIES: usize = 0x8D5_9C70;
    const COPY_LEN: usize = 0xC0;
    const LISTED: usize = 0x855_7700;
    const FOR_EVER: usize = 4 * MOST_DOORS;

    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    static GONE_THROUGH: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    static STAYS_OPEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    static BASE: AtomicUsize = AtomicUsize::new(0);

    #[repr(C, align(16))]
    struct Place([u8; 0x400]);

    fn number(at: usize) -> *mut u32 {
        (BASE.load(Relaxed) + at) as *mut u32
    }

    fn an_open_one() -> usize {
        static OPEN: OnceLock<usize> = OnceLock::new();
        *OPEN.get_or_init(|| {
            let place = Box::leak(Box::new(Place([0; 0x400])));
            let at = &raw const *place as usize;
            place.0[0x20..0x28].copy_from_slice(&at.to_le_bytes());
            place.0[0x3FC] = 0x10;
            at
        })
    }

    extern "system" fn is_known(_: u32, _: u32) -> u32 {
        1
    }

    extern "system" fn is_a_door(handle: u32) -> u32 {
        let mut gone_through = GONE_THROUGH.lock().unwrap_or_else(PoisonError::into_inner);
        gone_through.push(handle >> 16);
        if gone_through.len() >= FOR_EVER {
            unsafe { number(KEPT).write_volatile(MOST_DOORS as u32) };
            return 0;
        }
        1
    }

    extern "system" fn object_of(handle: u32) -> usize {
        let open = STAYS_OPEN.lock().unwrap_or_else(PoisonError::into_inner).contains(&(handle >> 16));
        if open { an_open_one() } else { 0 }
    }

    extern "system" fn frame_of_a_door(frame: *mut u8) {
        unsafe { std::ptr::write_bytes(frame.add(0x40), 0, 0x50) };
    }

    extern "system" fn nothing() -> u32 {
        0
    }

    extern "system" fn at_the_middle(point: *mut [f32; 4]) {
        unsafe { point.write([0.0; 4]) };
    }

    extern "system" fn is_seen() -> u32 {
        1
    }

    extern "system" fn first_room(_: u32, room: *mut u32) {
        unsafe { room.write(0) };
    }

    extern "system" fn copied(to: *mut u8, from: *const u8, len: usize) -> *mut u8 {
        unsafe { std::ptr::copy(from, to, len) };
        to
    }

    #[derive(Debug, PartialEq)]
    struct Went {
        through: Vec<u32>,
        kept: Vec<u32>,
        listed: Vec<u8>,
    }

    fn a_title() -> Option<usize> {
        let calls: [(usize, usize); 13] = [
            (0x51A_1110, at_the_middle as *const () as usize),
            (0x4F2_B0E0, at_the_middle as *const () as usize),
            (0x4D9_D7A0, is_known as *const () as usize),
            (0x4D_C2E0, is_a_door as *const () as usize),
            (0x4F5_7850, object_of as *const () as usize),
            (0x4D9_D8D0, first_room as *const () as usize),
            (0x4F5_78F0, nothing as *const () as usize),
            (0x4E3_AF40, nothing as *const () as usize),
            (0x505_1BC0, nothing as *const () as usize),
            (0x4D_C3F0, frame_of_a_door as *const () as usize),
            (0x4E3_BFD0, is_seen as *const () as usize),
            (0x4D9_D8A0, first_room as *const () as usize),
            (0x5F4_0560, copied as *const () as usize),
        ];
        let data: Vec<usize> = OF_THE_PICTURE.into_iter().flat_map(|part| (part.start & !0xFFF..part.end).step_by(0x1000)).collect();
        let data = [data, calls.iter().map(|&(at, _)| at).collect()].concat();
        let mut pages: Vec<usize> = data.iter().map(|at| at & !0xFFF).collect();
        pages.sort_unstable();
        pages.dedup();
        let base = title_image::with_code(&[(GOES_THROUGH_THEM, ITS_LEN), NUMBERS], &pages)?;
        calls.into_iter().for_each(|(at, to)| jump(base + at, to));
        Some(base)
    }

    fn goes_through(base: usize, doors: usize, open: &[u32]) -> Went {
        let held: Vec<Place> = (0..doors as u32)
            .map(|door| {
                let mut place = Place([0; 0x400]);
                place.0[8..12].copy_from_slice(&(door << 16 | 1).to_le_bytes());
                place.0[0x10..0x14].copy_from_slice(&(door as f32).to_le_bytes());
                place
            })
            .collect();
        BASE.store(base, Relaxed);
        write(base + KEPT, &[0; 4]);
        write(base + COPIES, &[0; COPY_LEN * MOST_DOORS]);
        write(base + DOORS_SEEN, &(doors as u32).to_le_bytes());
        held.iter().enumerate().for_each(|(k, door)| write(base + DOORS + 8 * k, &(&raw const *door as usize).to_le_bytes()));
        GONE_THROUGH.lock().unwrap_or_else(PoisonError::into_inner).clear();
        *STAYS_OPEN.lock().unwrap_or_else(PoisonError::into_inner) = open.to_vec();
        let title: extern "system" fn() = unsafe { std::mem::transmute(base + GOES_THROUGH_THEM) };
        title();
        let through = GONE_THROUGH.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let kept = unsafe { number(KEPT).read_volatile() } as usize;
        let kept = if through.len() >= FOR_EVER { 0 } else { kept };
        let door = |k: usize| f32::from_bits(unsafe { number(COPIES + COPY_LEN * k).read_volatile() }) as u32;
        let listed = unsafe { number(LISTED + 0x160).read_volatile() } as usize;
        let listed = (0..listed).map(|k| unsafe { ((base + LISTED + k) as *const u8).read_volatile() }).collect();
        Went { through, kept: (0..kept).map(door).collect(), listed }
    }

    #[test]
    fn the_title_counts_its_doors_there() {
        title_image::assert_holds(DOORS_READ, &DOORS_READ_BYTES);
        title_image::assert_aims(&[(DOORS_SEEN, DOORS_READ + 3, 0)]);
        title_image::assert_holds(FROM_THE_FIRST, &FROM_THE_FIRST_BYTES);
        title_image::assert_holds(TAKES_ONE, &TAKES_ONE_BYTES);
        title_image::assert_holds(KEEPS_ITS_NUMBER, &KEEPS_ITS_NUMBER_BYTES);
        title_image::assert_holds(GOES_ON, &GOES_ON_BYTES);
        assert_eq!(title_image::BUILD, IMAGE);
    }

    #[test]
    fn the_title_goes_through_each_door_once_however_many_there_are() {
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(base) = a_title() else { return };
        let some = |doors: usize| [0, 1, 100, 254, 255, 300, 349].into_iter().filter(|&door| door < doors as u32).collect::<Vec<_>>();
        let few = [0usize, 1, 2, 255];
        let alone: Vec<_> = few.iter().map(|&doors| [goes_through(base, doors, &[]), goes_through(base, doors, &some(doors))]).collect();
        for doors in [256, MOST_DOORS] {
            let went = goes_through(base, doors, &[]);
            assert_eq!(went.through.len(), FOR_EVER, "alone, the title never comes out of {doors} doors");
            assert_eq!(went.through[255..258], [255, 0, 1]);
        }
        let again = goes_through(base, MOST_DOORS, &[7]);
        assert!(again.through.len() >= FOR_EVER, "alone, it keeps one door over and over");

        unsafe { place(base) }.expect("a title that is as it was read");
        for (&doors, alone) in few.iter().zip(&alone) {
            let each: Vec<u32> = (0..doors as u32).collect();
            let [none, with] = alone;
            assert_eq!([&none.through, &with.through], [&each; 2], "{doors}");
            assert_eq!((&none.kept, &with.kept), (&vec![], &some(doors)), "{doors}");
            assert_eq!([&goes_through(base, doors, &[]), &goes_through(base, doors, &some(doors))], [none, with], "{doors}, as before");
        }
        for doors in [256, 257, 300, MOST_DOORS] {
            let each: Vec<u32> = (0..doors as u32).collect();
            for open in [vec![], some(doors), each.clone()] {
                let went = goes_through(base, doors, &open);
                assert_eq!((&went.through, &went.kept, went.listed.len()), (&each, &open, open.len()), "{doors}");
            }
        }
    }

    #[test]
    fn the_most_doors_are_said_a_few_times_at_the_most() {
        let said = AtomicUsize::new(0);
        let more = [12, 63, 64, 80, 300, 256, 299, 350, 350].map(|doors| u8::from(is_more(&said, doors)));
        assert_eq!(more, [0, 0, 1, 0, 1, 0, 0, 1, 0]);
        assert_eq!([None, Some("1"), Some(" OFF "), Some("0")].map(requested), [true, true, false, false]);
    }

    #[test]
    fn another_program_is_left_alone() {
        let code = title_image::with_pages(GOES_ON + 0x1000, &[0x4D_B000..0x4D_C000]);
        assert!(unsafe { place(code) }.is_err());
    }
}
