// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;

use super::super::{MAP, UNIT};
use super::*;
use crate::hooks::title_image::{self, aims_at, assert_holds, jump, write};

const LAYS_THE_BLOCK_OUT: usize = 0xCC_8170;
const CODE: [(usize, usize); 18] = [
    (LAYS_THE_BLOCK_OUT, 0x84C),
    (0x4DA_8E10, 0xB),
    (0x55B_0890, 0x40),
    (0x4DA_2350, 4),
    (0x4E3_33C0, 8),
    (0x5AC_F0E0, 0x78),
    (0x552_0620, 0x6F),
    (0x1D2_C900, 0x50),
    (0x571_FE80, 0x61),
    (0x5CB_FC90, 0x66),
    (0x5CB_FD00, 0xF),
    (0x4D9_C140, 0x25),
    (0x4F9_7130, 0xA),
    (0x5FC_6ED8, 4),
    (0x614_F7F0, 16),
    (0x615_9BC0, 8),
    (0x616_1460, 16),
    (0x616_1470, 16),
];
const ALLOCATES: usize = 0x4D9_C170;
const COPIES: usize = 0x5F4_0560;
const SETS: usize = 0x5F4_0580;
const NOTHING: [usize; 8] = [0x142_0E90, 0x596_34C0, 0xF8_3C30, 0x5B6_3F50, 0x58F_4F30, 0x8E_8930, 0x4E4_B670, 0x4D9_C130];
const BLOCK: usize = 0x75D_F140;
const HALVES: usize = 0x77A_EB08;
const PLACES: usize = 0x77A_E310;
const RECORDS: usize = 0x77A_E2F8;
const HEAP: usize = 0x77A_E380;

const HALF_A: usize = 51 << 20;
const HALF_B: usize = 104 << 20;
const BEFORE: usize = 27 << 20;
const TITLE_S: Settings = [0, 18 << 10, 2560, 10 << 10, 16 << 10, 1 << 10, 20_000, 18 << 10];

thread_local! {
    static HELD: RefCell<Vec<Box<[u128]>>> = const { RefCell::new(Vec::new()) };
}

extern "system" fn allocates(bytes: usize, _: usize) -> usize {
    let mut block = vec![0u128; bytes.div_ceil(16).max(1)].into_boxed_slice();
    let at = block.as_mut_ptr() as usize;
    HELD.with_borrow_mut(|held| held.push(block));
    at
}

extern "system" fn copies(to: *mut u8, from: *const u8, bytes: usize) -> *mut u8 {
    unsafe { std::ptr::copy(from, to, bytes) };
    to
}

extern "system" fn sets(to: *mut u8, value: u8, bytes: usize) -> *mut u8 {
    unsafe { std::ptr::write_bytes(to, value, bytes) };
    to
}

fn read<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_unaligned() }
}

struct Laid {
    settings: Settings,
    pieces: [usize; 2],
    heap: [usize; 2],
    units: u32,
    records: usize,
}

fn laid_out(records: u32, enlarged: Option<Option<u32>>) -> Option<Laid> {
    let data = [BLOCK, HALVES, MAP, ALLOCATES, COPIES, SETS].into_iter().chain(NOTHING);
    let base = title_image::with_code(&CODE, &data.collect::<Vec<_>>())?;
    jump(base + ALLOCATES, allocates as *const () as usize);
    jump(base + COPIES, copies as *const () as usize);
    jump(base + SETS, sets as *const () as usize);
    for nothing in NOTHING {
        write(base + nothing, &[0x31, 0xC0, 0xC3]);
    }
    let block = title_image::roomy(BEFORE + HALF_A + HALF_B);
    let start = block.as_ptr() as usize;
    write(base + BLOCK, &start.to_le_bytes());
    for (k, value) in [start + BEFORE, start + BEFORE + HALF_A, HALF_A, HALF_B].into_iter().enumerate() {
        write(base + HALVES + 8 * k, &value.to_le_bytes());
    }
    let kinds = [1u32, 1];
    let mut asked = [0u32; 12];
    asked[..8].copy_from_slice(&TITLE_S);
    asked[6] = records;
    asked[8..10].copy_from_slice(&[kinds.as_ptr() as usize as u32, (kinds.as_ptr() as usize >> 32) as u32]);
    asked[10] = 1;
    if let Some(kb) = enlarged {
        let [old, new] = unsafe { enlarge(base, asked.as_mut_ptr() as usize, kb) };
        assert_eq!([old, new], [TITLE_S[CONSTANTS], asked[CONSTANTS]]);
    }
    let lay_out: extern "system" fn(*const u32, usize, i32) = unsafe { std::mem::transmute(base + LAYS_THE_BLOCK_OUT) };
    lay_out(asked.as_ptr(), 20 << 20, 1);
    let place = |rva: usize| read::<usize>(base + rva) - start;
    Some(Laid {
        settings: std::array::from_fn(|k| asked[k]),
        pieces: [place(PLACES + 8 * 4), place(PLACES + 8 * 5)],
        heap: [place(HEAP), read(base + HEAP + 8)],
        units: read(base + MAP + 12),
        records: place(RECORDS),
    })
}

#[test]
fn the_title_lays_its_block_out_with_the_heap_as_large_as_it_holds() {
    for (records, enlarged, constants) in [
        (20_000, None, 18 << 10),
        (0xFFFF, None, 18 << 10),
        (20_000, Some(None), 32_832),
        (40_000, Some(None), 31_872),
        (0xFFFF, Some(None), 30_528),
        (0xFFFF, Some(Some(50_000)), 30_528),
        (0xFFFF, Some(Some(10_250)), 10_176),
    ] {
        let Some(laid) = laid_out(records, enlarged) else { return };
        assert_eq!(laid.settings[CONSTANTS], constants, "{records}");
        assert_eq!(laid.settings[..6], TITLE_S[..6]);
        let bytes = (constants as usize) << 10;
        assert_eq!(laid.pieces, [BEFORE, BEFORE + (16 << 20)]);
        assert_eq!(laid.heap, [BEFORE + (18 << 20), bytes]);
        assert_eq!(laid.units as usize, bytes / UNIT);
        assert_eq!(laid.records, laid.heap[0] + bytes);
        assert_eq!([laid.records % RECORD as usize, laid.records % (64 << 10)], [0, 0]);
        let end = laid.records + RECORD as usize * records as usize;
        assert!(end <= BEFORE + HALF_A);
        assert!(
            enlarged != Some(None) || BEFORE + HALF_A - end < (STEP_KB as usize + 1) << 10,
            "{} bytes left",
            BEFORE + HALF_A - end
        );
    }
}

#[test]
fn the_heap_grows_by_what_is_left_and_never_past_the_room_of_its_half() {
    let with = |records: u32, constants: u32| {
        let mut settings = TITLE_S;
        settings[6] = records;
        settings[CONSTANTS] = constants;
        settings
    };
    assert!(STEP_KB.is_multiple_of(64) && (STEP_KB << 10).is_multiple_of(RECORD));
    for room_mb in [0u64, 16, 36, 37, 38, 47, 51, 64] {
        for records in [0, 20_000, 40_000, 65_535] {
            let new = u64::from(larger(with(records, 18 << 10), room_mb << 20));
            let taken = |constants: u64| ((18 << 10) + constants << 10) + RECORD * (u64::from(records) + 1) + LINE;
            assert!(new >= 18 << 10 && new % STEP_KB == 0, "{room_mb} MB, {records} records: {new} KB");
            assert!(new == 18 << 10 || taken(new) <= room_mb << 20);
            assert!(taken(new + STEP_KB) > room_mb << 20);
        }
    }
    let settled = with(65_535, larger(with(65_535, 18 << 10), 51 << 20));
    assert_eq!(larger(settled, 51 << 20), settled[CONSTANTS]);
}

#[test]
fn the_heap_is_enlarged_where_the_title_reads_its_size() {
    for (rva, bytes) in [
        (READS_THE_SIZE.0, &READS_THE_SIZE.1[..]),
        (TURNS_IT_INTO_BYTES.0, &TURNS_IT_INTO_BYTES.1),
        (COUNTS_THE_PIECES.0, &COUNTS_THE_PIECES.1),
        (READS_THE_ROOM.0, &READS_THE_ROOM.1),
    ] {
        assert_holds(rva, bytes);
        assert!((LAYS_THE_BLOCK_OUT..LAYS_THE_BLOCK_OUT + CODE[0].1).contains(&rva));
    }
    assert_eq!(usize::from(READS_THE_SIZE.1[2]), 4 * CONSTANTS);
    assert_eq!(aims_at(READS_THE_ROOM.0, &READS_THE_ROOM.1, 3, 0), ROOM);
}

#[test]
fn a_size_can_be_asked_for_in_kilobytes() {
    for (value, kb) in [
        (None, None),
        (Some("0"), None),
        (Some("1"), None),
        (Some("off"), None),
        (Some("1023"), None),
        (Some(" 10240 "), Some(10_240)),
    ] {
        assert_eq!(asked_kb(value), kb, "{value:?}");
    }
}
