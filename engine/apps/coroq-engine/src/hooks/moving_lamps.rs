// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{
    AtomicUsize,
    Ordering::{Acquire, Release},
};

use coroq_hle::{Stance, TitleLamp};

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_MIDDLE_IMAGE_LAMPS";

const TAKE: usize = 0x35C_9840;
const ROOM: usize = 0x517_A290;

struct Call {
    at: usize,
    bytes: [u8; 5],
    to: usize,
}

const TAKEN: Call = Call { at: 0x224_69FC, bytes: [0xE8, 0x3F, 0x2E, 0x38, 0x01], to: TAKE };
const HALOS: [Call; 2] = [
    Call { at: 0x146_CF9B, bytes: [0xE8, 0xF0, 0xD2, 0xD0, 0x03], to: ROOM },
    Call { at: 0x146_D1F6, bytes: [0xE8, 0x95, 0xD0, 0xD0, 0x03], to: ROOM },
];

const LAMPS: usize = 0x6B4_D758;
const COUNT: usize = 0x88C_D81C;
const MOST: usize = 384;
const LAMP: usize = 0x3D0;
const NOW: [usize; 3] = [0x00, 0x20, 0x30];
const BEFORE: [usize; 3] = [0x90, 0xA0, 0xB0];
const RANK: usize = 0x30C;

type Take = unsafe extern "system" fn();
type Room = unsafe extern "system" fn(usize, u32, u32, usize) -> usize;

static TITLE: AtomicUsize = AtomicUsize::new(0);

unsafe fn lamp(at: usize) -> TitleLamp {
    let row = |field: usize| unsafe { ((at + field) as *const [f32; 3]).read_unaligned() };
    let stance = |[place, aim, across]: [usize; 3]| Stance { place: row(place), aim: row(aim), across: row(across) };
    let rank = unsafe { ((at + RANK) as *const u32).read_unaligned() } as usize;
    TitleLamp { rank, now: stance(NOW), before: stance(BEFORE) }
}

unsafe fn taken(lamps: usize, count: i32) -> Vec<TitleLamp> {
    let count = usize::try_from(count).unwrap_or(0).min(MOST);
    (0..count).map(|n| unsafe { lamp(lamps + LAMP * n) }).collect()
}

unsafe extern "system" fn take() {
    let title = TITLE.load(Acquire);
    let original: Take = unsafe { std::mem::transmute(title + TAKE) };
    unsafe { original() };
    let (lamps, count) = unsafe { (((title + LAMPS) as *const usize).read(), ((title + COUNT) as *const i32).read()) };
    coroq_hle::title_took_its_lamps(unsafe { taken(lamps, count) });
}

unsafe extern "system" fn room_for_halos(list: usize, corners: u32, size: u32, first: usize) -> usize {
    let original: Room = unsafe { std::mem::transmute(TITLE.load(Acquire) + ROOM) };
    let at = unsafe { original(list, corners, size, first) };
    coroq_hle::title_drew_halos(at, corners);
    at
}

unsafe fn place(base: usize) -> Result<(), String> {
    let calls = [(&TAKEN, take as *const ()), (&HALOS[0], room_for_halos as _), (&HALOS[1], room_for_halos as _)];
    unsafe { title_has(base, &calls.map(|(call, _)| (call.at, &call.bytes[..])))? };
    TITLE.store(base, Release);
    for (Call { at, bytes, .. }, ours) in calls {
        unsafe { coroq_loader::call_site(base + at, bytes, ours as usize) }.map_err(|e| format!("title+{at:#x}: {e}"))?;
    }
    Ok(())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const AS_BEFORE: &str = "in the image in the middle, lamps stay where the title has them";
    if !coroq_hle::middle_image_moves_lamps() {
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        return tracing::warn!("moving lamps: not known for this build: {AS_BEFORE} ({SWITCH})");
    }
    match unsafe { place(base) } {
        Ok(()) => tracing::info!(
            "moving lamps: in the image in the middle, the title's moving lamps and the halos around them go on with what \
             carries them ({SWITCH}=0: they stay where the title has them)"
        ),
        Err(why) => tracing::warn!("moving lamps: {why}: {AS_BEFORE} ({SWITCH})"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image;
    use super::*;

    #[test]
    fn the_title_makes_these_calls() {
        for Call { at, bytes, to } in [&TAKEN, &HALOS[0], &HALOS[1]] {
            title_image::assert_holds(*at, bytes);
            title_image::assert_aims(&[(*to, at + 1, 0)]);
        }
        assert_eq!(title_image::BUILD, IMAGE);
    }

    fn put<const N: usize>(list: &mut [u8], at: usize, values: [f32; N]) {
        for (n, value) in values.into_iter().enumerate() {
            list[at + 4 * n..][..4].copy_from_slice(&value.to_le_bytes());
        }
    }

    fn list(steps: &[f32]) -> Vec<u8> {
        let mut list = vec![0; LAMP * steps.len()];
        for (n, step) in steps.iter().enumerate() {
            let at = LAMP * n;
            for (field, place) in [(NOW[0], 10.0 + step), (BEFORE[0], 10.0)] {
                put(&mut list, at + field, [place, n as f32, 3.0]);
            }
            for fields in [NOW, BEFORE] {
                put(&mut list, at + fields[1], [0.0, 1.0, 0.0]);
                put(&mut list, at + fields[2], [0.0, 0.0, 1.0]);
            }
            list[at + RANK..][..4].copy_from_slice(&(7 + n as u32).to_le_bytes());
        }
        list
    }

    #[test]
    fn every_lamp_is_told_with_its_step_before() {
        let list = list(&[0.0, 0.5, -2.0]);
        let told = |count: i32| unsafe { taken(list.as_ptr() as usize, count) };
        let lamp = |rank: usize, step: f32| {
            let stance = |x: f32| Stance { place: [x, rank as f32 - 7.0, 3.0], aim: [0.0, 1.0, 0.0], across: [0.0, 0.0, 1.0] };
            TitleLamp { rank, now: stance(10.0 + step), before: stance(10.0) }
        };
        assert_eq!(told(3), [lamp(7, 0.0), lamp(8, 0.5), lamp(9, -2.0)]);
        assert_eq!(told(2), told(3)[..2]);
        assert!(told(0).is_empty() && told(-1).is_empty());
    }
}
