// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use coroq_hle::absent::Room;

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const INDOORS: usize = 0xAB4_BE0C;
const READ: (usize, [u8; 8]) = (0x146_E399, [0xC5, 0xFA, 0x10, 0x1D, 0x6B, 0xDA, 0x6D, 0x09]);
const COMPARED: (usize, [u8; 8]) = (0x328_1F8C, [0xC5, 0xF8, 0x2E, 0x3D, 0x48, 0x4F, 0xD4, 0x02]);

const LAST_ROOM: usize = 0x6CD_979C;
const ROOMS: usize = 0x9E5_76C8;
const ROOM_BYTES: i32 = 0x150;
const PLACE: usize = 0x90;
const NUMBERED: (usize, [u8; 6]) = (0x49_8E0D, [0x89, 0x05, 0x89, 0x09, 0x84, 0x06]);
const LISTED: (usize, [u8; 7]) = (0x49_8DF8, [0x48, 0x8B, 0x05, 0xC9, 0xE8, 0x9B, 0x09]);
const SUN: usize = 0xAB4_A350;
const SUN_SET: (usize, [u8; 8]) = (0x49_97D0, [0xC5, 0xF8, 0x29, 0x05, 0x78, 0x0B, 0x6B, 0x0A]);

static AT: OnceLock<usize> = OnceLock::new();
static BASE: OnceLock<usize> = OnceLock::new();

fn indoors() -> f32 {
    AT.get().map_or(1.0, |&at| unsafe { (at as *const f32).read_volatile() })
}

fn room() -> Option<Room> {
    let &base = BASE.get()?;
    unsafe { room_of(((base + LAST_ROOM) as *const i32).read_volatile(), ((base + ROOMS) as *const *const u8).read_volatile()) }
}

unsafe fn room_of(number: i32, rooms: *const u8) -> Option<Room> {
    if rooms.is_null() {
        return None;
    }
    let first = unsafe { rooms.cast::<*const u8>().read_volatile() };
    let [bytes, count] = [8, 0xC].map(|at| unsafe { rooms.add(at).cast::<i32>().read_volatile() });
    if first.is_null() || bytes != ROOM_BYTES || !(0..count).contains(&number) {
        return None;
    }
    let at = unsafe { first.add(number as usize * ROOM_BYTES as usize + PLACE).cast::<[f32; 3]>().read_unaligned() };
    Some(Room { number: number as u32, at })
}

fn sun_height() -> f32 {
    BASE.get().map_or(f32::NAN, |base| unsafe { ((base + SUN + 8) as *const f32).read_volatile() })
}

fn say_rooms(base: usize) {
    if let Err(why) = unsafe { title_has(base, &[(NUMBERED.0, &NUMBERED.1), (LISTED.0, &LISTED.1), (SUN_SET.0, &SUN_SET.1)]) } {
        tracing::warn!("indoors: {why}: the log names no room and no height of the title's sun");
        return;
    }
    if BASE.set(base).is_ok() {
        coroq_hle::absent::set_room_source(room);
        coroq_hle::absent::set_sun_source(sun_height);
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const ALONE: &str = "without ray tracing, the uniform light stays alone everywhere";
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::info!("indoors: not known for this build: {ALONE}");
        return;
    }
    if let Err(why) = unsafe { title_has(base, &[(READ.0, &READ.1), (COMPARED.0, &COMPARED.1)]) } {
        tracing::warn!("indoors: {why}: {ALONE}");
        return;
    }
    if AT.set(base + INDOORS).is_ok() {
        coroq_hle::absent::set_indoors_source(indoors);
        tracing::debug!("indoors: how much the camera is in a room, at title+{INDOORS:#x}, given to the uniform light");
        say_rooms(base);
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image;
    use super::*;

    #[test]
    fn the_title_compares_it_with_a_half_to_know_a_room() {
        for (rva, bytes) in [(READ.0, &READ.1), (COMPARED.0, &COMPARED.1)] {
            title_image::assert_holds(rva, bytes);
        }
        title_image::assert_aims(&[(INDOORS, READ.0 + 4, 0)]);
    }

    #[test]
    fn the_title_keeps_the_number_of_the_cameras_room_and_where_the_sun_stands() {
        for (rva, bytes) in [(NUMBERED.0, &NUMBERED.1[..]), (LISTED.0, &LISTED.1), (SUN_SET.0, &SUN_SET.1)] {
            title_image::assert_holds(rva, bytes);
        }
        title_image::assert_aims(&[(LAST_ROOM, NUMBERED.0 + 2, 0), (ROOMS, LISTED.0 + 3, 0), (SUN, SUN_SET.0 + 4, 0)]);
        assert_eq!((room(), sun_height().is_nan()), (None, true), "a build that is not known");
    }

    #[test]
    fn a_room_is_read_from_the_titles_list_only_when_its_number_is_in_it() {
        let mut places = [[0u8; ROOM_BYTES as usize]; 3];
        for (number, place) in places.iter_mut().enumerate() {
            for (axis, bytes) in place[PLACE..PLACE + 12].chunks_exact_mut(4).enumerate() {
                bytes.copy_from_slice(&((10 * number + axis) as f32).to_le_bytes());
            }
        }
        const TAKEN: u64 = 1;
        let list = |bytes: i32, count: i32| [places.as_ptr() as u64, bytes as u64 | (count as u64) << 32, TAKEN];
        let known = list(ROOM_BYTES, 3);
        let read = |number, list: &[u64; 3]| unsafe { room_of(number, list.as_ptr().cast()) };
        assert_eq!(read(2, &known), Some(Room { number: 2, at: [20.0, 21.0, 22.0] }));
        for number in [-1, 3, i32::MIN, i32::MAX] {
            assert_eq!(read(number, &known), None, "{number}");
        }
        assert_eq!(read(0, &list(0x140, 3)), None, "places of another size");
        assert_eq!(read(0, &[0; 3]), None, "no list yet");
        assert_eq!(unsafe { room_of(0, std::ptr::null()) }, None);
    }
}
