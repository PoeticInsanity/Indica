// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;

use super::super::{Block, Goes, objects};
use super::*;

const VIEW: u64 = 0x1000;
const BODY: u64 = 0x2000;
const HAIR: u64 = 0x5000;
const SHIFT: [f32; 3] = [0.06, -0.02, 0.01];

fn placed(yaw: f64, place: [f64; 3]) -> Pose {
    let (s, c) = (0.94 * yaw.sin(), 0.94 * yaw.cos());
    let rows = [[c, -s, 0.0, place[0]], [s, c, 0.0, place[1]], [0.0, 0.0, 0.94, place[2]]];
    Pose::of_rows(&rows.iter().flatten().flat_map(|&n| (n as f32).to_le_bytes()).collect::<Vec<_>>())
}

fn record(now: &Pose, held: &Pose) -> Vec<u8> {
    let mut record: Vec<u8> = (0..RECORD).map(|n| n as u8).collect();
    record[NOW..HELD].copy_from_slice(&now.rows());
    record[HELD..HELD + ROWS].copy_from_slice(&held.rows());
    record
}

fn camera() -> Camera {
    Camera { moved: SHIFT.map(|n| 2.0 * n), shift: SHIFT, blocks: FromIterator::from_iter([VIEW]), ..Camera::default() }
}

struct Title(BTreeMap<u64, Vec<u8>>);

impl Title {
    fn of(hair: &[(Pose, Pose)], bodies: &[(Pose, Pose)]) -> Title {
        Title::with(hair.iter().flat_map(|(now, held)| record(now, held)).collect(), bodies)
    }

    fn with(hair: Vec<u8>, bodies: &[(Pose, Pose)]) -> Title {
        let body = |(n, (now, held)): (usize, &(Pose, Pose))| (BODY + 0x100 * n as u64, [now.bytes(), held.bytes()].concat());
        let others = [(VIEW, vec![0; 480]), (HAIR, hair)];
        Title(bodies.iter().enumerate().map(body).chain(others).collect())
    }

    fn seen(&self) -> Seen {
        let block = |at: u64| Block { at, len: self.0[&at].len() as u32 };
        Seen {
            objects: self.0.range(BODY..HAIR).map(|(&at, _)| (objects::NAMES[0], block(at), VIEW)).collect(),
            strands: vec![(NAME, block(HAIR), 0)],
            ..Seen::default()
        }
    }

    fn looks<T>(&self, look: impl FnOnce(&Image<'_>, &mut Vec<Patch>) -> T) -> (T, Vec<Patch>) {
        let read_all = |pieces: &[(u64, usize)], into: &mut [u8]| {
            let held: Vec<u8> = pieces.iter().flat_map(|&(at, len)| self.read(at, len)).collect();
            into.copy_from_slice(&held);
            true
        };
        let mut out = Vec::new();
        (look(&Image { tables: &[], blocks: &[], read_tables: &read_all, read_all: &read_all, lends: None }, &mut out), out)
    }

    fn takes(mut self, patches: Vec<Patch>) -> Title {
        for Patch { at, was, now } in patches {
            assert_eq!(self.read(at, was.len())[..], was[..], "what is put back is what the title wrote");
            let (from, bytes) = self.0.range_mut(..=at).next_back().expect("memory of the title");
            bytes[(at - from) as usize..][..now.len()].copy_from_slice(&now);
        }
        self
    }

    fn shows(self, ahead: f32, camera: &Camera, own: Option<&(objects::Own, Own)>) -> (Title, Shown) {
        let seen = self.seen();
        let (shown, moved) = self.looks(|image, out| {
            let shown = objects::patches(image, &seen, ahead, camera, own.map(|(own, _)| own), out).expect("the body is read");
            patches(image, &seen, ahead, camera, own.map(|(_, own)| own), 0, out).expect("the hair is read");
            shown
        });
        (self.takes(moved), shown)
    }

    fn goes_on(self, ahead: f32) -> Title {
        self.goes_with(ahead, &camera())
    }

    fn goes_with(self, ahead: f32, camera: &Camera) -> Title {
        self.shows(ahead, camera, None).0
    }

    fn follows(self, shown: &Shown, own: &mut (objects::Own, Own)) -> Title {
        let (seen, camera) = (self.seen(), camera());
        let (all, told) = self.looks(|image, out| {
            let body = objects::before(image, &seen, &camera, shown, Some(&own.0), out).expect("the body is read");
            (body, before(image, &seen, &camera, shown, Some(&own.1), out).expect("the hair is read"))
        });
        own.0.extend(all.0);
        own.1.extend(all.1);
        self.takes(told)
    }

    fn read(&self, at: u64, len: usize) -> Vec<u8> {
        let (from, bytes) = self.0.range(..=at).next_back().expect("memory of the title");
        bytes[(at - from) as usize..][..len].to_vec()
    }

    fn hair(&self, n: usize) -> [Pose; 2] {
        [NOW, HELD].map(|from| Pose::of_rows(&self.read(HAIR + (n * RECORD + from) as u64, ROWS)))
    }
}

fn close(one: &Pose, other: &Pose) -> bool {
    let floats = |pose: &Pose| pose.rows().as_chunks::<4>().0.iter().map(|&n| f32::from_le_bytes(n)).collect::<Vec<_>>();
    floats(one).iter().zip(floats(other)).all(|(a, b)| (a - b).abs() < 1e-5)
}

#[test]
fn the_hair_goes_where_the_one_who_wears_it_goes() {
    let (now, held) = (placed(0.42, [1.5, 3.25, -0.5]), placed(0.35, [1.44, 3.2, -0.51]));
    for ahead in [0.5, -1.0] {
        let title = Title::of(&[(now, held), (now, held)], &[(now, held)]).goes_on(ahead);
        let body = title.read(BODY, 128);
        let body = [Pose::of(&body), Pose::of(&body[64..])];
        assert!(!close(&body[0], &now), "the body goes on");
        for n in 0..2 {
            let hair = title.hair(n);
            assert!(close(&hair[0], &body[0]) && close(&hair[1], &body[1]), "{ahead}: {hair:?} is not where {body:?} is");
        }
    }
}

#[test]
fn the_hair_goes_with_a_head_that_the_camera_holds() {
    let looks = |yaw: f64| {
        let (s, c) = yaw.sin_cos();
        [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]].map(|row| row.map(|n| n as f32))
    };
    let before_it = |yaw: f64| {
        let (s, c) = yaw.sin_cos();
        placed(yaw + 0.3, [1.5 * c - 0.4 * s, 1.5 * s + 0.4 * c, -0.5])
    };
    let [former, from, now] = [0.7, 0.76, 0.82].map(looks);
    let next = Camera { former, from, now, goes: Goes::ToTheNext, ..camera() };
    let head = (before_it(0.76), before_it(0.7).pushed(next.moved.map(|n| -f64::from(n))));
    let title = Title::of(&[head], &[head]).goes_with(0.5, &next);
    let body = title.read(BODY, 128);
    let (body, hair) = ([Pose::of(&body), Pose::of(&body[64..])], title.hair(0));
    assert!(close(&body[0], &before_it(0.82)), "the head stays where the camera holds it: {:?}", body[0]);
    assert!(close(&hair[0], &body[0]) && close(&hair[1], &body[1]), "{hair:?} is not where {body:?} is");
    let as_it_went = Title::of(&[head], &[head]).goes_with(0.5, &Camera { goes: Goes::AsItWent, ..next });
    assert!(!close(&as_it_went.hair(0)[0], &body[0]), "the camera of the next image makes the difference");
}

#[test]
fn the_place_before_is_the_one_the_image_in_the_middle_showed() {
    let step = |n: f64| placed(0.35 + 0.07 * n, [1.44 + 0.06 * n, 3.2 + 0.05 * n, -0.5 - 0.01 * n]);
    let [first, second, third] = [0.0, 1.0, 2.0].map(step);
    let still = placed(1.2, [4.0, 5.0, 0.25]);
    let title = |now: Pose, held: Pose, old: Pose| Title::of(&[(now, held), (still, still), (held, old)], &[(now, held), (still, still)]);
    let (middle, shown) = title(second, first, first).shows(0.5, &camera(), None);

    let mut own = Default::default();
    let next = title(third, second, first).follows(&shown, &mut own);
    let body = [0, POSE].map(|from| Pose::of(&next.read(BODY + from as u64, POSE)));
    let seen_from_there = SHIFT.map(f64::from);
    let hair = next.hair(0);
    assert!(close(&hair[0], &third) && close(&hair[1], &body[1]), "the hair and whoever wears it were at the same place");
    assert!(close(&hair[1], &middle.hair(0)[0].pushed(seen_from_there)), "where the image in the middle showed them");
    assert!(!close(&hair[1], &second));
    assert!(next.hair(1).iter().all(|hair| close(hair, &still)), "what stands still is left alone");
    assert!(close(&next.hair(2)[0], &second) && close(&next.hair(2)[1], &first), "an old record is left alone");

    let again = next.follows(&shown, &mut own);
    assert!(close(&again.hair(0)[1], &hair[1]), "told once");
    let (after, _) = again.shows(0.5, &camera(), Some(&own));
    let whole = title(third, second, first).goes_on(0.5);
    assert!(close(&after.hair(0)[0], &whole.hair(0)[0]), "it goes on by the title's own step, not by what is left of it");
    assert!(close(&after.hair(0)[1], &hair[1].pushed(less(STILL, seen_from_there))));
}

#[test]
fn nothing_but_the_two_places_is_written() {
    let (now, held) = (placed(0.42, [1.5, 3.25, -0.5]), placed(0.35, [1.44, 3.2, -0.51]));
    let title = Title::of(&[(now, held)], &[(now, held)]).goes_on(0.5);
    let (after, before) = (title.read(HAIR, RECORD), record(&now, &held));
    assert_ne!(after[NOW..HELD + ROWS], before[NOW..HELD + ROWS]);
    assert_eq!((&after[..NOW], &after[HELD + ROWS..]), (&before[..NOW], &before[HELD + ROWS..]));
}

#[test]
fn who_stands_still_or_leaps_is_only_seen_from_the_new_place_of_the_camera() {
    let still = placed(1.2, [4.0, 5.0, 0.25]);
    let leaps = placed(1.2, [40.0, 5.0, 0.25]);
    let both = [(still, still), (leaps, still)];
    let title = Title::of(&both, &both).goes_on(0.5);
    let seen = |pose: &Pose| pose.pushed(SHIFT.map(|n| -f64::from(n)));
    assert!(close(&title.hair(0)[0], &seen(&still)) && close(&title.hair(0)[1], &seen(&still)));
    assert!(close(&title.hair(1)[0], &seen(&leaps)) && close(&title.hair(1)[1], &seen(&still)));
}

#[test]
fn hair_that_is_not_read_leaves_the_image_out() {
    let title = Title::of(&[(placed(0.0, [1.0; 3]), placed(0.1, [1.0; 3]))], &[(placed(0.0, [1.0; 3]), placed(0.0, [1.0; 3]))]);
    let none = |_: &[(u64, usize)], _: &mut [u8]| false;
    let image = Image { tables: &[], blocks: &[], read_tables: &none, read_all: &none, lends: None };
    let mut out = Vec::new();
    assert_eq!(patches(&image, &title.seen(), 0.5, &camera(), None, 0, &mut out), Err(Why::Unread));
    assert_eq!(patches(&image, &Seen::default(), 0.5, &camera(), None, 0, &mut out), Ok(Vec::new()));
    assert!(out.is_empty());
}

#[test]
fn an_old_table_in_a_page_the_title_uses_again_is_left_alone() {
    let (now, held) = (placed(0.42, [1.5, 3.25, -0.5]), placed(0.35, [1.44, 3.2, -0.51]));
    let words = |word: fn(u32) -> u32| (0..3 * RECORD as u32 / 4).flat_map(|n| word(n).to_le_bytes()).collect::<Vec<_>>();
    let moved = |pose: &Pose, by: f64| pose.pushed([by, 0.0, 0.0]);
    let only_one = |good: usize| {
        let mut one = record(&now, &held);
        one[if good == NOW { HELD } else { NOW }..][..ROWS].fill(0);
        one
    };
    let mut endless = record(&now, &held).repeat(MOST / RECORD + 1);
    let last = endless.len() - 1;
    endless[last] = 0;
    for (what, table) in [
        ("zeros", words(|_| 0)),
        ("counts", words(|n| n % 7)),
        ("ones", words(|_| 1.0f32.to_bits())),
        ("nothing at all", words(|_| u32::MAX)),
        ("any words", words(|n| n.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995)),
        ("places without a turn", words(|n| if n % 4 == 3 { 2.5f32.to_bits() } else { 0 })),
        ("the hair of an image before", record(&moved(&now, 0.01), &moved(&held, 0.01))),
        ("half a record", only_one(NOW)),
        ("the other half", only_one(HELD)),
        ("a table without an end", endless),
    ] {
        for ahead in [0.5, -1.0] {
            let title = Title::with(table.clone(), &[(now, held)]).goes_on(ahead);
            assert_ne!(title.read(BODY, POSE), now.bytes(), "the body goes on");
            assert!(title.read(HAIR, table.len()) == table, "{what} written over, {ahead} ahead");
        }
    }
}
