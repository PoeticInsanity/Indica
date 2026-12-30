// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;
use std::collections::BTreeMap;

use super::super::objects::{less, tests as objects_shown};
use super::*;

const WHEELS: u64 = 0x1000;
const LOT: u64 = 0x3000;
const LOT_BEFORE: u64 = 0x5000;
const NEXT_WHEELS: u64 = 0x7000;
const NEXT_LOT: u64 = 0x9000;
const ELSEWHERE: u64 = 0xB000;
const ALONE: u64 = 0xD000;
const ANGLES: u64 = 0xF000;
const SIZES: [f64; 3] = [0.44, 0.56, 0.58];
const REST: u8 = 0x5A;

type Matrix = [[f64; 3]; 3];

fn times(a: &Matrix, b: &Matrix) -> Matrix {
    from_fn(|row| from_fn(|n| (0..3).map(|k| a[row][k] * b[k][n]).sum()))
}

fn placed(rolled: f64, yaw: f64, place: [f64; 3]) -> Rows {
    let ((s, c), (sine, cosine)) = (rolled.sin_cos(), yaw.sin_cos());
    let sizes = from_fn(|row| from_fn(|n| if row == n { SIZES[n] } else { 0.0 }));
    let rolls = [[1.0, 0.0, 0.0], [0.0, c, s], [0.0, -s, c]];
    let turns = [[cosine, sine, 0.0], [-sine, cosine, 0.0], [0.0, 0.0, 1.0]];
    let axes = times(&times(&sizes, &rolls), &turns);
    let floats: [f32; 12] = from_fn(|n| if n % 4 == 3 { place[n / 4] } else { axes[n / 4][n % 4] } as f32);
    from_fn(|n| floats[n / 4].to_le_bytes()[n % 4])
}

fn at(step: f64, lane: f64) -> Rows {
    placed(0.3 + 1.2 * step, 0.7, [-765.6 + 0.5 * step, -744.2 + 3.0 * lane - 0.2 * step, 8.9])
}

fn turning(step: f64) -> Rows {
    placed(0.3 + 1.2 * step, 0.7 + 0.04 * step, [12.0 + 0.5 * step, 7.0 - 0.2 * step, 0.4])
}

fn apart_by(one: &[u8], other: &[u8]) -> f32 {
    let floats = |rows: &[u8]| rows.as_chunks::<4>().0.iter().map(|&n| f32::from_le_bytes(n)).collect::<Vec<_>>();
    assert_eq!(one.len(), other.len());
    floats(one).iter().zip(floats(other)).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

fn close(one: &[u8], other: &[u8]) -> bool {
    apart_by(one, other) < 2e-4
}

fn both(wheels: &[(Rows, Rows)]) -> Vec<u8> {
    wheels.iter().flat_map(|(now, held)| [&now[..], &held[..], &[REST; 2 * POSE - 2 * ROWS]].concat()).collect()
}

fn lot(places: &[Rows]) -> Vec<u8> {
    places.iter().flat_map(|now| [&now[..], &[REST; POSE - ROWS]].concat()).collect()
}

#[derive(Default)]
struct Title {
    memory: BTreeMap<u64, Vec<u8>>,
    seen: Seen,
}

impl Title {
    fn has(&mut self, at: u64, bytes: Vec<u8>) -> Block {
        let block = Block { at, len: bytes.len() as u32 };
        self.memory.insert(at, bytes);
        block
    }

    fn wheels(mut self, at: u64, wheels: &[(Rows, Rows)]) -> Title {
        let block = self.has(at, both(wheels));
        self.seen.instances.push((BOTH, block, 0));
        self
    }

    fn lot(mut self, at: u64, now: &[Rows], held: u64, before: &[Rows]) -> Title {
        let block = self.has(at, lot(now));
        self.has(held, lot(before));
        self.seen.instances.push((NOW, block, held));
        self
    }

    fn turns(mut self, at: u64, angles: &[f32], wheels: u64) -> Title {
        let block = self.has(at, angles.iter().flat_map(|angle| angle.to_le_bytes()).collect());
        self.seen.turns.push((TURNS, block, wheels));
        self
    }

    fn alone(mut self, at: u64, now: &[Rows]) -> Title {
        let block = self.has(at, lot(now));
        self.seen.alone.push((NOW, block, 0));
        self
    }

    fn goes_on_alone(&self, shown: &Shown, objects: &objects::Shown) -> Vec<Patch> {
        let mut out = Vec::new();
        self.shows(|image| alone(image, &self.seen, shown, (objects, false), &mut out));
        assert!(out.iter().all(|patch| patch.was[..] == *self.read(patch.at, ROWS) && patch.now != patch.was));
        out
    }

    fn read(&self, at: u64, len: usize) -> &[u8] {
        let (from, bytes) = self.memory.range(..=at).next_back().expect("memory of the title");
        &bytes[(at - from) as usize..][..len]
    }

    fn shows<T>(&self, look: impl FnOnce(&Image<'_>) -> Result<T, Why>) -> T {
        let read_all = |pieces: &[(u64, usize)], into: &mut [u8]| {
            into.copy_from_slice(&pieces.iter().flat_map(|&(at, len)| self.read(at, len).to_vec()).collect::<Vec<_>>());
            true
        };
        let read_tables = |_: &[(u64, usize)], _: &mut [u8]| unreachable!("the tables of views are read before");
        look(&Image { tables: &[], blocks: &[], read_tables: &read_tables, read_all: &read_all, lends: None }).expect("all of it is read")
    }

    fn goes_on(&self, ahead: f32, flown: [f32; 3], own: Option<&Own>) -> (Vec<Patch>, Shown) {
        let mut out = Vec::new();
        let shown = self.shows(|image| patches(image, &self.seen, ahead, flown, own, &mut out));
        assert!(out.iter().all(|patch| patch.was[..] == *self.read(patch.at, ROWS) && patch.now != patch.was && patch.now.len() == ROWS));
        (out, shown)
    }

    fn follows(&self, shown: &Shown) -> (Vec<Patch>, Own) {
        let mut out = Vec::new();
        let own = self.shows(|image| before(image, &self.seen, shown, 0.5, &mut out));
        assert!(out.iter().all(|patch| patch.was[..] == *self.read(patch.at, ROWS)));
        (out, own)
    }

    fn takes(&mut self, patches: &[Patch]) {
        for Patch { at, now, .. } in patches {
            let (from, bytes) = self.memory.range_mut(..=at).next_back().expect("memory of the title");
            bytes[(at - from) as usize..][..now.len()].copy_from_slice(now);
        }
    }
}

const STANDS: [f32; 3] = [0.0; 3];

#[test]
fn a_wheel_rolls_on_as_its_car_drives_on() {
    let title =
        Title::default().wheels(WHEELS, &[(at(1.0, 0.0), at(0.0, 0.0)), (at(1.0, 1.0), at(1.0, 1.0)), (at(1.0, 2.0), at(0.0, 2.0))]);
    let (patches, shown) = title.goes_on(0.5, STANDS, None);
    let there: Vec<u64> = patches.iter().map(|patch| patch.at).collect();
    assert_eq!(there, [WHEELS, WHEELS + 256], "a wheel that stands still stays, and so do the places before");
    assert!(close(&patches[0].now, &at(1.5, 0.0)) && close(&patches[1].now, &at(1.5, 2.0)));
    assert!((0.7..3.0).contains(&shown.widest_step()));
    let (back, _) = title.goes_on(-1.0, STANDS, None);
    assert!(back[0].now[..] == at(0.0, 0.0) && back[1].now[..] == at(0.0, 2.0));
    assert!(title.goes_on(0.0, STANDS, None).0.is_empty());

    let turns = Title::default().wheels(WHEELS, &[(turning(1.0), turning(0.0))]).goes_on(0.5, STANDS, None).0;
    assert!(apart_by(&turns[0].now, &turning(1.5)) < 0.01 && apart_by(&turns[0].now, &turning(1.0)) > 0.2);
}

#[test]
fn what_moves_among_things_drawn_together_goes_on_alone() {
    let now: Vec<Rows> = (0..5).map(|lane| at(if lane % 3 == 1 { 1.0 } else { 0.0 }, lane.into())).collect();
    let before: Vec<Rows> = (0..5).map(|lane| at(0.0, lane.into())).collect();
    let title = Title::default().lot(LOT, &now, LOT_BEFORE, &before);
    let (patches, _) = title.goes_on(0.5, STANDS, None);
    assert_eq!(patches.iter().map(|patch| patch.at).collect::<Vec<_>>(), [LOT + 64, LOT + 256]);
    assert!(close(&patches[0].now, &at(1.5, 1.0)) && close(&patches[1].now, &at(1.5, 4.0)));
}

#[test]
fn what_is_drawn_once_more_alone_goes_on_with_the_thing_it_belongs_to() {
    let stands = at(0.0, 9.0);
    let title = Title::default()
        .wheels(WHEELS, &[(at(1.0, 0.0), at(0.0, 0.0))])
        .lot(LOT, &[stands, at(1.0, 5.0)], LOT_BEFORE, &[stands, at(0.0, 5.0)])
        .alone(ALONE, &[stands, at(1.0, 5.0), at(1.0, 7.0), at(1.0, 0.0)])
        .alone(LOT, &[stands, at(1.0, 5.0)]);
    let (moved, shown) = title.goes_on(0.5, STANDS, None);
    let drawn = |at: u64| moved.iter().find(|patch| patch.at == at).expect("it moves").now.to_vec();
    let none = objects::Shown::default();
    let told: Vec<(u64, Vec<u8>)> = title.goes_on_alone(&shown, &none).into_iter().map(|patch| (patch.at, patch.now.to_vec())).collect();
    assert_eq!(told, [(ALONE + 64, drawn(LOT + 64)), (ALONE + 192, drawn(WHEELS))]);
    assert!(title.goes_on_alone(&Shown::default(), &none).is_empty());

    let scene = objects_shown::scene();
    let in_the_world = |instance: &objects_shown::Instance, shift: [f32; 3]| {
        let bytes: Vec<u8> = instance.iter().flat_map(|n| n.to_le_bytes()).collect();
        Pose::of_rows(&bytes).pushed(from_fn(|n| f64::from(shift[n]) - f64::from(scene.camera.minus[n]))).axes()
    };
    let places: Vec<Rows> = scene.moving.iter().chain(&scene.still).map(|[now, _]| in_the_world(now, [0.0; 3])).collect();
    let title = Title::default().alone(ALONE, &places);
    let told = title.goes_on_alone(&Shown::default(), &scene.shown);
    assert_eq!(told.len(), scene.moving.len(), "what stands still is left alone");
    for (n, (patch, [_, next])) in told.iter().zip(&scene.moving).enumerate() {
        assert_eq!(patch.at, ALONE + 64 * n as u64);
        assert!(close(&patch.now, &in_the_world(next, scene.camera.shift)), "a body placed by a card of its own");
    }
}

#[test]
fn what_leaps_or_is_no_place_at_all_stays_as_the_title_has_it() {
    let far = |step: f64| placed(0.0, 0.4, [40.0 + 14.0 * step, 5.0, 1.0]);
    let leaps = Title::default().wheels(WHEELS, &[(far(1.0), far(0.0))]);
    assert!(leaps.goes_on(0.5, STANDS, None).0.is_empty());
    let beside = leaps.goes_on(0.5, [13.5, 0.2, 0.0], None).0;
    assert!(close(&beside[0].now, &far(1.5)), "it flies with the camera");

    let words = |word: fn(u32) -> u32| (0..4 * POSE as u32 / 4).flat_map(|n| word(n).to_le_bytes()).collect::<Vec<_>>();
    for (what, table) in [
        ("zeros", words(|_| 0)),
        ("counts", words(|n| n % 7)),
        ("nothing at all", words(|_| u32::MAX)),
        ("any words", words(|n| n.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995)),
        ("a wheel that was nowhere", both(&[(at(1.0, 0.0), [0; ROWS]), ([0; ROWS], at(1.0, 0.0))])),
    ] {
        let mut title = Title::default();
        let block = title.has(WHEELS, table);
        title.seen.instances = vec![(BOTH, block, 0), (NOW, Block { len: 2 * POSE as u32, ..block }, WHEELS + 2 * POSE as u64)];
        assert!(title.goes_on(0.5, STANDS, None).0.is_empty(), "{what}");
    }
    let empty = Title {
        seen: Seen {
            instances: vec![(BOTH, Block { at: WHEELS, len: 96 }, 0), (NOW, Block { at: LOT, len: 0 }, LOT_BEFORE)],
            ..Seen::default()
        },
        ..Title::default()
    };
    assert!(empty.goes_on(0.5, STANDS, None).0.is_empty(), "less than one instance is not read");
}

#[test]
fn the_image_after_holds_each_where_the_one_in_the_middle_showed_it() {
    let first = Title::default().wheels(WHEELS, &[(at(1.0, 0.0), at(0.0, 0.0)), (at(1.0, 1.0), at(1.0, 1.0))]).lot(
        LOT,
        &[at(1.0, 5.0), at(1.0, 6.0), at(0.0, 7.0)],
        LOT_BEFORE,
        &[at(0.0, 5.0), at(0.0, 6.0), at(0.0, 7.0)],
    );
    let (middle, shown) = first.goes_on(0.5, STANDS, None);
    assert_eq!(middle.len(), 3);
    let drawn = |at: u64| &middle.iter().find(|patch| patch.at == at).expect("it moves").now[..];

    let mut next = Title::default()
        .wheels(NEXT_WHEELS, &[(at(2.0, 1.0), at(1.0, 1.0)), (at(2.0, 0.0), at(1.0, 0.0)), (at(2.0, 9.0), at(1.0, 9.0))])
        .lot(NEXT_LOT, &[at(2.0, 5.0), at(1.0, 6.0), at(0.0, 7.0)], LOT, &[at(1.0, 5.0), at(1.0, 6.0), at(0.0, 7.0)])
        .lot(ELSEWHERE, &[at(1.0, 8.0), at(2.0, 6.0)], ELSEWHERE + 0x1000, &[at(1.0, 8.0), at(1.0, 6.0)]);
    let (told, own) = next.follows(&shown);
    let places: Vec<(u64, &[u8])> = told.iter().map(|patch| (patch.at, &patch.now[..])).collect();
    let wanted = [
        (NEXT_WHEELS + 128 + 48, drawn(WHEELS)),
        (LOT, drawn(LOT)),
        (LOT + 64, drawn(LOT + 64)),
        (ELSEWHERE + 0x1000 + 64, drawn(LOT + 64)),
    ];
    assert_eq!(places, wanted);

    let alone = next.goes_on(0.5, STANDS, None).0;
    next.takes(&told);
    assert!(next.follows(&shown).0.is_empty(), "what two sendings give is told once");
    let (again, _) = next.goes_on(0.5, STANDS, Some(&own));
    assert_eq!(again, alone, "it goes on by its own step, not by what is left of it");
    assert!(
        again.iter().any(|patch| patch.at == NEXT_LOT) && !again.iter().any(|patch| patch.at == NEXT_LOT + 64),
        "one of them has stopped"
    );
}

fn drawn_by_the_title(rows: &[u8], angle: f64, corner: [f64; 3]) -> [f64; 3] {
    let floats: Vec<f64> = rows.as_chunks::<4>().0.iter().map(|&n| f32::from_le_bytes(n).into()).collect();
    let (s, c) = angle.sin_cos();
    let corner = [corner[0], c * corner[1] - s * corner[2], c * corner[2] + s * corner[1]];
    from_fn(|n| floats[4 * n + 3] + (0..3).map(|axis| corner[axis] * floats[4 * axis + n]).sum::<f64>())
}

#[test]
fn a_wheel_is_blurred_over_the_part_of_the_step_that_is_left() {
    let a_fifth = std::f32::consts::TAU / 5.0;
    let angles = [1.71, 1.71 - 2.0 * a_fifth, 0.0, 1.71 + a_fifth];
    let wheels = |step: f64| -> Vec<(Rows, Rows)> { (0..4).map(|lane| (at(step, lane.into()), at(step - 1.0, lane.into()))).collect() };
    let shown = Title::default().wheels(WHEELS, &wheels(1.0)).goes_on(0.5, STANDS, None).1;
    let mut next = Title::default().wheels(NEXT_WHEELS, &wheels(2.0)).turns(ANGLES, &angles, NEXT_WHEELS);
    let of = |title: &Title, n: usize, from: usize| title.read(NEXT_WHEELS + (128 * n + from) as u64, ROWS).to_vec();
    let of_the_title: Vec<_> = (0..4).map(|n| [0, ROWS].map(|from| of(&next, n, from))).collect();
    let (told, own) = next.follows(&shown);
    next.takes(&told);
    for (n, ([now, before], angle)) in of_the_title.iter().zip(angles.map(f64::from)).enumerate() {
        let (held, there) = (of(&next, n, ROWS), at(1.5, n as f64));
        if angle == 0.0 {
            assert!(close(&held, &there), "nothing is blurred: where the image in the middle showed it");
            continue;
        }
        let hub = |rows: &[u8]| drawn_by_the_title(rows, 0.0, [0.0; 3]);
        let most = |apart: [f64; 3]| apart.map(f64::abs).into_iter().fold(0.0, f64::max);
        assert!(most(less(hub(&held), hub(&there))) < 2e-4, "wheel {n}: its hub is where the image in the middle showed it");
        for corner in [[0.3, 1.0, 0.0], [0.3, -0.4, 0.8], [0.0, 0.6, -0.7]] {
            let from_the_hub = |rows: &[u8], angle: f64| less(drawn_by_the_title(rows, angle, corner), hub(rows));
            let [now, before, held] = [from_the_hub(now, 0.0), from_the_hub(before, angle), from_the_hub(&held, angle)];
            let off = most(from_fn(|n| held[n] - (now[n] + before[n]) / 2.0));
            assert!(off < 2e-4, "wheel {n}, corner {corner:?}: {off} m from half of its blur");
        }
    }
    let again = next.goes_on(0.5, STANDS, Some(&own)).0;
    next.takes(&again);
    for n in 0..4 {
        assert!(close(&of(&next, n, ROWS), &at(1.5, n as f64)), "the image in the middle goes a whole step from the one before");
        assert!(close(&of(&next, n, 0), &at(2.5, n as f64)));
    }
}

#[test]
fn a_wheel_drawn_first_where_its_angle_is_not_said_waits_for_the_lists_that_say_it() {
    let wheels = |step: f64| -> Vec<(Rows, Rows)> { (0..2).map(|lane| (at(step, lane.into()), at(step - 1.0, lane.into()))).collect() };
    let title = |step: f64, at: u64| Title::default().wheels(at, &wheels(step));
    let angled = |step: f64, at: u64| title(step, at).turns(ANGLES, &[1.71; 2], at);
    let [turn, only_move] = [angled(1.0, WHEELS), title(1.0, WHEELS)].map(|title| title.goes_on(0.5, STANDS, None).1);
    let in_the_shadows = title(2.0, NEXT_WHEELS);
    let (told, own) = in_the_shadows.follows(&turn);
    assert!(told.is_empty() && own.is_empty(), "their place before would be told without the angle, and not again");
    assert_eq!(in_the_shadows.follows(&only_move).0.len(), 2, "what has no angle is told at once");
    let [told, wanted] = [&turn, &only_move].map(|shown| angled(2.0, NEXT_WHEELS).follows(shown).0);
    assert_eq!(told, wanted);
    assert!(!close(&told[0].now, &at(1.5, 0.0)), "the part of the angle that is left is in it");
}

#[test]
fn a_lot_in_which_nothing_went_on_is_not_read_again() {
    let stand = [at(1.0, 5.0), at(1.0, 6.0)];
    let first = Title::default().wheels(WHEELS, &[(at(1.0, 0.0), at(0.0, 0.0))]).lot(LOT, &stand, LOT_BEFORE, &stand);
    let shown = first.goes_on(0.5, STANDS, None).1;
    let mut next = Title::default().wheels(NEXT_WHEELS, &[(at(2.0, 0.0), at(1.0, 0.0))]).lot(NEXT_LOT, &stand, LOT, &stand);
    let told = next.follows(&shown).0;
    assert_eq!(told.iter().map(|patch| patch.at).collect::<Vec<_>>(), [NEXT_WHEELS + ROWS as u64]);
    next.memory.remove(&LOT);
    assert_eq!(next.follows(&shown).0, told);
}

#[test]
fn a_lot_that_cannot_be_read_leaves_the_image_out() {
    let title = Title::default().wheels(WHEELS, &[(at(1.0, 0.0), at(0.0, 0.0))]);
    let shown = title.goes_on(0.5, STANDS, None).1;
    let none = |_: &[(u64, usize)], _: &mut [u8]| false;
    let image = Image { tables: &[], blocks: &[], read_tables: &none, read_all: &none, lends: None };
    let mut out = Vec::new();
    assert_eq!(patches(&image, &title.seen, 0.5, STANDS, None, &mut out).err(), Some(Why::Unread));
    assert_eq!(before(&image, &title.seen, &shown, 0.5, &mut out).err(), Some(Why::Unread));
    assert!(patches(&image, &Seen::default(), 0.5, STANDS, None, &mut out).is_ok());
    assert!(before(&image, &title.seen, &Shown::default(), 0.5, &mut out).is_ok() && out.is_empty());
}

#[test]
fn the_lots_of_an_image_are_those_in_the_piece_most_of_them_lie_in() {
    let pieces = [0x1000..0x2000, 0x2000..0x3000, 0x8000..0x8800, 0x8800..0x9000];
    let mut seen = Seen::default();
    for at in [0x2000, 0x2100, 0x1100, 0x8100, 0x2100, 0x7000] {
        seen.instances.push((NOW, Block { at, len: 2 * POSE as u32 }, 0));
    }
    seen.alone.push((NOW, Block { at: 0x8180, len: POSE as u32 }, 0));
    let lots = in_its_own_places(&seen, &pieces);
    assert_eq!(lots.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [0x2000, 0x2100, 0x8100, 0x8180]);
    assert_eq!(places_of_others(&seen, &pieces), [0x1000..0x2000, 0x8800..0x9000]);
    assert!(places_of_others(&Seen::default(), &pieces).is_empty(), "whose they are is not known where nothing is drawn");
}
