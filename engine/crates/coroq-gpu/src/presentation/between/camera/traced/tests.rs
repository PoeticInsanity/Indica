// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::turn::{Wide, narrow};
use super::*;

const STREET: [Wide; 5] =
    [[655.0, -1_262.0, 36.0], [672.5, -1_290.25, 9.5], [560.0, -1_100.0, 3.0], [871.0, -1_266.0, 12.0], [394.0, -1_505.0, 60.0]];
const DOORWAYS: [Wide; 2] = [[650.0, -1_270.0, 31.0], [700.5, -1_240.0, 24.0]];
const LEFT_OVER: usize = 9;

fn from_the_eye(place: Wide, eye: Wide) -> V {
    narrow(from_fn(|n| place[n] - eye[n]))
}

fn rows(each: usize, most: usize, places: &[Wide], eye: Wide, told: impl Fn(&mut [u8])) -> Vec<u8> {
    let mut bytes = vec![0; each * most];
    for (row, place) in bytes.chunks_exact_mut(each).zip(places) {
        told(row);
        put(row, 0x00, &from_the_eye(*place, eye));
    }
    put(&mut bytes, each * LEFT_OVER, &[3.0, 4.0, 5.0]);
    bytes
}

pub(in crate::presentation::between) fn own_cell(place: Wide, eye: Wide) -> [isize; 3] {
    let flat = |n: usize| ((place[n] - 8.0 - 16.0 * (eye[n] / 16.0).trunc()) / 16.0).ceil() as isize + 15;
    [flat(0), flat(1), (place[2] / 16.0).ceil() as isize + 1]
}

pub(in crate::presentation::between) fn cell_at([x, y, z]: [isize; 3]) -> Option<usize> {
    let within = (0..30).contains(&x) && (0..30).contains(&y) && (0..15).contains(&z);
    within.then_some((z * 900 + y * 30 + x) as usize)
}

fn cells_from(eye: Wide) -> Vec<u8> {
    let mut all = vec![[0u16; CELL / 2]; LAYERS * LAYER];
    for (n, place) in STREET.iter().enumerate() {
        let middle = own_cell(*place, eye);
        for near in 0..27 {
            let beside = [near % 3, near / 3 % 3, near / 9];
            if let Some(at) = cell_at(from_fn(|k| middle[k] + beside[k] - 1)) {
                let cell = &mut all[at];
                cell[usize::from(cell[8])] = n as u16;
                cell[8] += 1;
            }
        }
    }
    all.into_iter().flatten().flat_map(u16::to_le_bytes).collect()
}

pub(in crate::presentation::between) fn blocks(eye: Wide) -> [(u32, Vec<u8>); 3] {
    let doors = rows(DOOR, MOST_DOORS, &DOORWAYS, eye, |door| door[FACES..].fill(0x7F));
    let lamps = rows(LAMP, MOST_LAMPS, &STREET, eye, |lamp| put(lamp, REACH, &[16.0]));
    [(DOORS, doors), (LAMPS, lamps), (CELLS, cells_from(eye))]
}

#[test]
fn cells_go_over_with_the_camera_and_new_ones_are_empty() {
    let from = [655.6, -1_266.3, 27.3];
    let moves = [
        ([655.9, -1_264.1, 90.0], None),
        ([656.3, -1_266.3, 27.3], Some([1, 0])),
        ([655.6, -1_280.1, 27.3], Some([0, -1])),
        ([639.9, -1_263.9, 27.3], Some([-1, 1])),
        ([700.0, -1_266.3, 27.3], Some([3, 0])),
    ];
    for (to, over) in moves {
        assert_eq!(crossed(narrow(from), narrow(to)), over);
        let (mut made, wanted) = (cells_from(from), cells_from(to));
        cells(&mut made, over.unwrap_or_default());
        let [along, across] = over.unwrap_or_default();
        let known = |n: usize| cell_at([(n % 30) as isize + along, (n / 30 % 30) as isize + across, 0]).is_some();
        let mut lit = 0;
        for (n, (made, wanted)) in made.chunks(CELL).zip(wanted.chunks(CELL)).enumerate() {
            assert_eq!(made, if known(n) { wanted } else { &[0; CELL] }, "cell {n} from {from:?} to {to:?}");
            lit += usize::from(made != [0; CELL]);
        }
        assert!(lit > 50, "{lit} cells");
    }
}

#[test]
fn only_lamps_that_light_and_doors_that_face_somewhere_are_moved() {
    let (eye, shift) = ([655.6, -1_266.3, 27.3], [0.5, -0.25, 0.125]);
    let changed = |was: &[u8], now: &[u8], each: usize| -> Vec<usize> {
        was.chunks(each).zip(now.chunks(each)).enumerate().filter(|(_, (was, now))| was != now).map(|(n, _)| n).collect()
    };
    let [(_, was_doors), (_, was_lamps), _] = blocks(eye);
    let (mut doors, mut lamps) = (was_doors.clone(), was_lamps.clone());
    let left_over: [(V, u32, u32); 5] =
        [([f32::NAN, 1.0, 2.0], 3, 1), ([1.0, 2.0, 1e9], 3, 1), ([1e-6, 0.0, 0.0], 3, 1), ([1.0; 3], 1 << 13, 1), ([1.0; 3], 3, 0)];
    for (door, (place, zone, faces)) in doors.chunks_exact_mut(DOOR).skip(2).zip(left_over) {
        put(door, 0x00, &place);
        door[ZONE..FACES].copy_from_slice(&zone.to_le_bytes());
        door[FACES..].copy_from_slice(&faces.to_le_bytes());
    }
    let was_doors = doors.clone();
    for (name, bytes) in [(DOORS, &mut doors), (LAMPS, &mut lamps)] {
        for one in bytes.chunks_exact_mut(each(name).expect("its rows are as long")) {
            stays_in_the_world(name, one, shift).iter().for_each(|place| put(one, 0x00, place));
        }
    }
    assert_eq!(changed(&was_doors, &doors, DOOR), [0, 1]);
    assert_eq!(changed(&was_lamps, &lamps, LAMP), [0, 1, 2, 3, 4]);
    let [now, was]: [V; 2] = [&lamps, &was_lamps].map(|bytes| row(bytes, 2 * LAMP));
    assert_eq!(now, from_fn(|n| was[n] - shift[n]));
    assert_eq!(lamps[2 * LAMP + 12..3 * LAMP], was_lamps[2 * LAMP + 12..3 * LAMP]);
}
