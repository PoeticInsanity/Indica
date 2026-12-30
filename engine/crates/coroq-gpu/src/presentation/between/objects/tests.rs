// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

use super::super::{Block, Goes};
use super::*;

const CARDS: &str = "COROQ_TEST_OBJECT_CARDS";
const HERE: Vector = [410.25, -96.5, 21.75];
const NEXT: Vector = [412.5, -95.75, 21.625];
const SUN: Vector = [395.0, -120.0, 60.5];
const VIEWS: [(Vector, u64); 3] = [(HERE, 0x1000), (NEXT, 0x2000), (SUN, 0x3000)];
const ONE: Vector = [1.0; 3];
const UP: Vector = [0.0, 0.0, 1.0];
const LEVEL: Turn = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]];
const VIEW: u32 = 18;

type Moves = BTreeMap<u64, (Vec<Pose>, Vec<Pose>)>;

#[derive(Default)]
struct Title {
    memory: BTreeMap<u64, Vec<u8>>,
    seen: Seen,
    own: Option<Own>,
}

fn seen_by<T>(read: &dyn Fn(u64, &mut [u8]) -> bool, look: impl FnOnce(&Image<'_>) -> T) -> T {
    let read_all = |pieces: &[(u64, usize)], mut into: &mut [u8]| {
        pieces.iter().all(|&(at, len)| {
            let (piece, rest) = std::mem::take(&mut into).split_at_mut(len);
            into = rest;
            read(at, piece)
        }) && into.is_empty()
    };
    look(&Image { tables: &[], blocks: &[], read_tables: &read_all, read_all: &read_all, lends: None })
}

fn view_of(eye: Vector) -> u64 {
    VIEWS.iter().find(|(of, _)| *of == eye).expect("one of the two eyes").1
}

fn camera(moved: [f32; 3], shift: [f32; 3]) -> Camera {
    Camera { moved, shift, blocks: FromIterator::from_iter([view_of(HERE), view_of(NEXT)]), ..Camera::default() }
}

impl Title {
    fn new() -> Title {
        let mut title = Title::default();
        for (eye, at) in VIEWS {
            let mut view = vec![0u8; 480];
            for (n, value) in eye.into_iter().enumerate() {
                view[0xC0 + 4 * n..][..4].copy_from_slice(&(-value as f32).to_le_bytes());
            }
            title.memory.insert(at, view);
        }
        title
    }

    fn gives(&mut self, eye: Vector, poses: &[Pose]) -> u64 {
        let at = 0x10_0000 * self.memory.len() as u64;
        let bytes: Vec<u8> = poses.iter().flat_map(Pose::bytes).collect();
        self.seen.objects.push((NAMES[0], Block { at, len: bytes.len() as u32 }, view_of(eye)));
        self.memory.insert(at, bytes);
        at
    }

    fn object(&mut self, now: Pose, before: Pose) -> u64 {
        self.gives(HERE, &[now, before])
    }

    fn ahead(&self, ahead: f32) -> BTreeMap<u64, (Pose, Pose)> {
        let moves = self.with(ahead, &camera([0.0; 3], [0.0; 3]));
        moves.into_iter().map(|(at, (was, now))| (at, (was[0], now[0]))).collect()
    }

    fn with(&self, ahead: f32, camera: &Camera) -> Moves {
        let (out, _) = self.goes_on(ahead, camera);
        let poses = |bytes: &[u8]| bytes.chunks_exact(POSE).map(Pose::of).collect::<Vec<_>>();
        let (many, moves) = (out.len(), out.into_iter());
        let moves: Moves = moves
            .map(|Patch { at, was, now }| {
                assert_eq!(was, self.read(at, was.len()), "what is put back is what the title wrote");
                assert!(was.len() == now.len() && was != now);
                (at, (poses(&was), poses(&now)))
            })
            .collect();
        assert_eq!(moves.len(), many, "each card is written once");
        moves
    }

    fn goes_on(&self, ahead: f32, camera: &Camera) -> (Vec<Patch>, Shown) {
        let mut out = Vec::new();
        let shown = self.shows(|image| patches(image, &self.seen, ahead, camera, self.own.as_ref(), &mut out));
        (out, shown)
    }

    fn follows(&self, shown: &Shown, camera: &Camera) -> (Vec<Patch>, Own) {
        let mut out = Vec::new();
        let own = self.shows(|image| before(image, &self.seen, camera, shown, self.own.as_ref(), &mut out));
        (out, own)
    }

    fn shows<T>(&self, look: impl FnOnce(&Image<'_>) -> Result<T, Why>) -> T {
        let read = |at: u64, into: &mut [u8]| {
            into.copy_from_slice(&self.read(at, into.len()));
            true
        };
        match seen_by(&read, look) {
            Ok(shown) => shown,
            Err(why) => panic!("every card is read: {why:?}"),
        }
    }

    fn takes(&mut self, patches: &[Patch]) {
        for Patch { at, was, now } in patches {
            let (from, bytes) = self.memory.range_mut(..=at).next_back().expect("memory of the title");
            let held = &mut bytes[(at - from) as usize..][..now.len()];
            assert_eq!(held, was);
            held.copy_from_slice(now);
        }
    }

    fn read(&self, at: u64, len: usize) -> Vec<u8> {
        let (from, bytes) = self.memory.range(..=at).next_back().expect("memory of the title");
        bytes[(at - from) as usize..][..len].to_vec()
    }
}

fn about(axis: Vector, angle: f64) -> Turn {
    let [x, y, z] = axis.map(|n| n / length(axis));
    let (s, c) = angle.sin_cos();
    let k = 1.0 - c;
    [
        [c + x * x * k, x * y * k + z * s, x * z * k - y * s],
        [x * y * k - z * s, c + y * y * k, y * z * k + x * s],
        [x * z * k + y * s, y * z * k - x * s, c + z * z * k],
    ]
}

fn posed(turn: &Turn, sizes: Vector, place: Vector, eye: Vector) -> Pose {
    let mut pose = Pose([0.0; 16]);
    pose.0[15] = 1.0;
    for row in 0..3 {
        (0..3).for_each(|n| pose.0[4 * row + n] = (turn[row][n] * sizes[row]) as f32);
        pose.0[12 + row] = (place[row] - eye[row]) as f32;
    }
    pose
}

fn gap(one: &Pose, other: &Pose) -> f64 {
    one.0.iter().zip(other.0).map(|(a, b)| f64::from((a - b).abs())).fold(0.0, f64::max)
}

fn back_by(pose: &Pose, shift: [f32; 3]) -> Pose {
    Pose(from_fn(|n| if (12..15).contains(&n) { pose.0[n] - shift[n - 12] } else { pose.0[n] }))
}

pub(crate) type Instance = [f32; 12];

pub(in crate::presentation::between) struct Scene {
    pub(in crate::presentation::between) camera: Camera,
    pub(in crate::presentation::between) shown: Shown,
    pub(in crate::presentation::between) moving: Vec<[Instance; 2]>,
    pub(in crate::presentation::between) still: Vec<[Instance; 2]>,
}

pub(in crate::presentation::between) fn scene() -> Scene {
    let shift = [0.37f32, -0.021, 0.004];
    let camera = Camera { minus: HERE.map(|n| -n as f32), ..camera([0.74, -0.042, 0.008], shift) };
    let instance = |pose: &Pose| from_fn(|n| pose.0[n % 4 * 4 + n / 4]);
    let mut title = Title::new();
    let at = |sizes: Vector, place: Vector, angle: f64, step: f64| {
        posed(&about([0.05, -0.02, 1.0], 0.7 + angle * step), sizes, [place[0] + 0.6 * step, place[1] - 0.1 * step, place[2]], HERE)
    };
    let objects = [([1.25, 0.9, 2.0], [400.0, -80.0, 20.0], 0.08), ([1.0, -1.0, 1.0], [430.0, -99.0, 22.0], -0.3), (ONE, [395.0, -110.0, 25.0], 0.0)];
    let cars = objects.map(|(sizes, place, angle)| {
        let [before, now] = [0.0, 1.0].map(|step| at(sizes, place, angle, step));
        title.object(now, before);
        (title.object(now, before), now)
    });
    let house = posed(&about(UP, 0.4), ONE, [512.3, -80.7, 20.1], HERE);
    title.object(house, house);
    let (patches, shown) = title.goes_on(0.5, &camera);
    let drawn = |card: u64| Pose::of(&patches.iter().find(|patch| patch.at == card).expect("it moves").now);
    let beside = at(objects[0].0, [400.02, -80.0, 20.0], objects[0].2, 1.0);
    let still = [house, beside, posed(&about(UP, 2.0), ONE, [-900.0, 12.5, 3.0], HERE)];
    Scene {
        camera,
        shown,
        moving: cars.map(|(card, now)| [instance(&now), instance(&drawn(card))]).to_vec(),
        still: still.map(|pose| [instance(&pose), instance(&back_by(&pose, shift))]).to_vec(),
    }
}

#[test]
fn an_object_that_stands_still_is_left_alone() {
    let mut title = Title::new();
    let house = posed(&about(UP, 0.4), ONE, [400.0, -80.0, 20.0], HERE);
    title.object(house, house);
    title.gives(HERE, &[house]);
    for ahead in [-1.0, -0.5, 0.0, 0.5, 1.0] {
        assert!(title.ahead(ahead).is_empty());
    }
}

#[test]
fn no_step_is_the_title_s_own_and_one_step_back_is_the_pose_before() {
    let mut title = Title::new();
    let before = posed(&about(UP, 0.4), ONE, [400.0, -80.0, 20.0], HERE);
    let now = posed(&about(UP, 0.43), ONE, [400.5, -79.75, 20.01], HERE);
    let far = posed(&about(UP, 0.43), ONE, [900.0, -79.75, 20.01], HERE);
    let (car, jumps) = (title.object(now, before), title.object(now, far));
    assert!(title.ahead(0.0).is_empty());
    let back = title.ahead(-1.0);
    assert!(back[&car].1.same(&before) && back[&jumps].1.same(&far));
}

#[test]
fn a_car_that_drives_straight_only_goes_on() {
    let mut title = Title::new();
    let turn = about(UP, 1.1);
    let at = |step: f64| posed(&turn, ONE, [400.0 + 0.6 * step, -80.0 - 0.1 * step, 20.0], HERE);
    let car = title.object(at(1.0), at(0.0));
    let (was, now) = title.ahead(0.5)[&car];
    assert_eq!(was.turn_bits(), now.turn_bits());
    assert!(gap(&now, &at(1.5)) < 1e-4);
    assert!(gap(&title.ahead(-0.5)[&car].1, &at(0.5)) < 1e-4);
}

#[test]
fn a_car_in_a_bend_turns_as_it_goes_on_and_keeps_its_size() {
    let mut title = Title::new();
    let turn = |step: f64| about([0.05, -0.02, 1.0], 0.7 + 0.08 * step);
    let at = |step: f64| posed(&turn(step), [1.25, 0.9, 2.0], [400.0 + 0.6 * step, -80.0, 20.0], HERE);
    let car = title.object(at(1.0), at(0.0));
    for ahead in [-0.75f32, -0.25, 0.25, 0.5, 1.0] {
        assert!(gap(&title.ahead(ahead)[&car].1, &at(1.0 + f64::from(ahead))) < 1e-4, "{ahead}");
    }
}

#[test]
fn a_mirrored_door_opens_too() {
    let mut title = Title::new();
    let at = |step: f64| posed(&about(UP, 0.1 * step), [1.0, -1.0, 1.0], [400.0, -80.0, 20.0], HERE);
    let door = title.object(at(1.0), at(0.0));
    assert!(gap(&title.ahead(0.5)[&door].1, &at(1.5)) < 1e-4);
}

#[test]
fn what_appears_or_jumps_stays_where_the_title_put_it() {
    let mut title = Title::new();
    let turn = about(UP, 0.4);
    let now = posed(&turn, ONE, [400.0, -80.0, 20.0], HERE);
    title.object(now, posed(&about(UP, 0.0), ONE, [0.0; 3], HERE));
    title.object(now, posed(&turn, ONE, [400.0, -89.0, 20.0], HERE));
    title.object(now, posed(&turn, ONE, [f64::NAN; 3], HERE));
    title.gives(SUN, &[posed(&turn, ONE, [400.0, -80.0, 20.0], SUN)]);
    assert!(title.ahead(0.5).is_empty());
}

#[test]
fn what_appears_near_the_middle_of_the_world_stays_too() {
    let mut title = Title::default();
    title.memory.insert(view_of(HERE), vec![0; 480]);
    let now = posed(&about(UP, 0.4), ONE, [2.0, 1.0, 0.5], [0.0; 3]);
    title.gives(HERE, &[now, posed(&about(UP, 0.0), ONE, [0.0; 3], [0.0; 3])]);
    assert!(title.ahead(0.5).is_empty());
}

#[test]
fn what_flies_with_the_camera_does_not_jump() {
    let mut title = Title::new();
    let turn = about(UP, 0.4);
    let at = |step: f64| posed(&turn, ONE, [400.0 + 14.0 * step, -80.0, 20.0], HERE);
    let plane = title.object(at(1.0), at(0.0));
    assert!(title.ahead(0.5).is_empty());
    let beside = title.with(0.5, &camera([13.5, 0.2, 0.0], [0.0; 3]));
    assert!(gap(&beside[&plane].1[0], &at(1.5)) < 1e-4);
}

#[test]
fn a_wheel_too_fast_to_follow_goes_on_without_a_turn_of_its_own() {
    let mut title = Title::new();
    let wheel = |step: f64, angle: f64| posed(&about([1.0, 0.0, 0.0], angle), ONE, [400.0 + 1.2 * step, -80.0, 20.0], HERE);
    let slow = title.object(wheel(1.0, 1.4), wheel(0.0, 0.0));
    let fast = title.object(wheel(1.0, 2.9), wheel(0.0, 0.0));
    let ahead = title.ahead(0.5);
    assert!(gap(&ahead[&slow].1, &wheel(1.5, 2.1)) < 1e-4);
    assert!(gap(&ahead[&fast].1, &wheel(1.5, 2.9)) < 1e-4);
}

#[test]
fn a_flat_or_skewed_object_goes_on_without_a_turn() {
    let mut title = Title::new();
    let at = |step: f64| [400.0 + step, -80.0, 20.0];
    let flat = |step: f64| posed(&about(UP, 0.1 * step), [1.0, 1.0, 0.0], at(step), HERE);
    let skewed = |step: f64| {
        let mut pose = posed(&about(UP, 0.1 * step), ONE, at(step), HERE);
        pose.0[0] += 0.3;
        pose
    };
    let objects = [title.object(flat(1.0), flat(0.0)), title.object(skewed(1.0), skewed(0.0))];
    let ahead = title.ahead(0.5);
    for (was, now) in objects.map(|at| ahead[&at]) {
        assert_eq!(was.turn_bits(), now.turn_bits());
        assert!((now.place()[0] - was.place()[0] - 0.5).abs() < 1e-4);
    }
}

#[test]
fn a_shadow_goes_with_its_object_and_no_other() {
    let mut title = Title::new();
    let wheel = [2.0, 0.5, -0.4];
    let part = |step: f64, part: Vector, eye: Vector| {
        let turn = about(UP, 0.9 + 0.02 * step);
        posed(&turn, ONE, [400.0 + 0.6 * step + part[0], -80.0 + part[1], 20.0 + part[2]], eye)
    };
    let shadow = title.gives(SUN, &[part(1.0, [0.0; 3], SUN)]);
    let under_the_wheel = title.gives(SUN, &[part(1.0, wheel, SUN)]);
    title.gives(SUN, &[part(1.0, [3.0, 0.0, 0.0], SUN)]);
    title.gives(SUN, &[posed(&about(UP, 0.91), ONE, [400.6, -80.0, 20.0], SUN)]);
    title.object(part(1.0, [0.0; 3], HERE), part(0.0, [0.0; 3], HERE));
    title.object(part(1.0, wheel, HERE), part(0.0, wheel, HERE));
    let ahead = title.ahead(0.5);
    assert_eq!(ahead.len(), 4);
    assert!(gap(&ahead[&shadow].1, &part(1.5, [0.0; 3], SUN)) < 1e-4);
    assert!(gap(&ahead[&under_the_wheel].1, &part(1.5, wheel, SUN)) < 1e-4);
}

#[test]
fn what_the_camera_sees_goes_back_as_the_camera_goes_on() {
    let mut title = Title::new();
    let shift = [0.37f32, -0.021, 0.004];
    let house = posed(&about(UP, 0.4), ONE, [512.3, -80.7, 20.1], HERE);
    let world = posed(&about(UP, 0.0), ONE, [0.0; 3], HERE);
    let car = |step: f64, eye: Vector| posed(&about(UP, 0.7 + 0.01 * step), ONE, [400.0 + 0.6 * step, -80.0, 20.0], eye);
    let (stands, holds_the_world) = (title.object(house, house), title.object(world, world));
    let (drives, in_depth) = (title.object(car(1.0, HERE), car(0.0, HERE)), title.gives(HERE, &[car(1.0, HERE)]));
    let shadow = title.gives(SUN, &[car(1.0, SUN)]);
    title.gives(SUN, &[posed(&about(UP, 0.4), ONE, [512.3, -80.7, 20.1], SUN)]);

    let stopped = title.with(0.0, &camera([0.74, -0.042, 0.008], shift));
    assert_eq!(stopped.len(), 4);
    for (at, (was, now)) in &stopped {
        assert!(was.iter().zip(now).all(|(was, now)| back_by(was, shift).same(now)), "{at:#x}");
    }

    let ahead = title.with(0.5, &camera([0.74, -0.042, 0.008], shift));
    assert_eq!(ahead.len(), 5);
    for at in [stands, holds_the_world] {
        let [now, before] = ahead[&at].1[..] else { panic!("two poses") };
        assert!(now.same(&before) && now.same(&back_by(&ahead[&at].0[0], shift)));
    }
    let [now, before] = ahead[&drives].1[..] else { panic!("two poses") };
    assert!(gap(&now, &back_by(&car(1.5, HERE), shift)) < 1e-4);
    assert!(before.same(&back_by(&car(0.0, HERE), shift)));
    assert!(ahead[&in_depth].1[0].same(&now), "the depth pass draws it where the other passes do");
    assert!(gap(&ahead[&shadow].1[0], &car(1.5, SUN)) < 1e-4, "a shadow does not go back");
}

struct Turning {
    eyes: [Vector; 3],
    turns: [Turn; 3],
}

impl Turning {
    fn new(turned: f64, turns: f64, flown: Vector, shift: Vector) -> Turning {
        let looks = |degrees: f64| product(&about([0.1, -0.2, 1.0], degrees.to_radians()), &LEVEL);
        let from = |by: Vector, sign: f64| from_fn(|n| HERE[n] + sign * by[n]);
        Turning { eyes: [from(flown, -1.0), HERE, from(shift, 1.0)], turns: [30.0 - turned, 30.0, 30.0 + turns].map(looks) }
    }

    fn camera(&self, goes: Goes) -> Camera {
        let [former, from, now] = self.turns.map(|turn| turn.map(|row| row.map(|n| n as f32)));
        let [flown, shift] = [(1, 0), (2, 1)].map(|(to, from): (usize, usize)| less(self.eyes[to], self.eyes[from]).map(|n| n as f32));
        Camera { former, from, now, goes, ..camera(flown, shift) }
    }

    fn held(&self, image: usize, turn: &Turn, at: Vector, eye: Vector) -> Pose {
        let back: Turn = from_fn(|row| from_fn(|n| self.turns[image][n][row]));
        posed(&product(turn, &back), ONE, from_fn(|n| self.eyes[image][n] + through(at, &back)[n]), eye)
    }
}

#[test]
fn what_turns_with_the_camera_stays_in_its_hand() {
    let hold = about([0.3, 1.0, -0.2], 0.8);
    let sways = |step: f64| (product(&hold, &about([1.0, 0.0, 0.0], 0.002 * step)), [0.3, -0.22 + 0.001 * step, -0.9]);
    for (turned, turns, flown, shift) in [
        (3.0, 1.5, [0.02, 0.01, 0.0], [0.01, 0.005, 0.0]),
        (3.0, 0.0, [0.02, 0.01, 0.0], [0.0; 3]),
        (3.0, 6.0, [0.0; 3], [0.0; 3]),
        (3.0, -2.0, [0.4, -0.2, 0.0], [0.1, 0.1, 0.02]),
        (0.5, 4.0, [0.0; 3], [0.0; 3]),
    ] {
        let turning = Turning::new(turned, turns, flown, shift);
        let at = |image: usize, step: f64, eye: Vector| {
            let (turn, place) = sways(step);
            turning.held(image, &turn, place, eye)
        };
        let mut title = Title::new();
        let hand = title.object(at(1, 1.0, HERE), at(0, 0.0, HERE));
        let (in_depth, shadow) = (title.gives(HERE, &[at(1, 1.0, HERE)]), title.gives(SUN, &[at(1, 1.0, SUN)]));
        let there = turning.eyes[2];
        for (goes, ahead) in [(Goes::ToTheNext, 0.5), (Goes::ShortOfTheNext { part: 0.4, left: 1.0 }, 0.4)] {
            let moves = title.with(ahead, &turning.camera(goes));
            let step = 1.0 + f64::from(ahead);
            assert!(gap(&moves[&hand].1[0], &at(2, step, there)) < 2e-5, "{turned} then {turns}: {:?} {:?}", moves[&hand].1[0], at(2, step, there));
            assert!(moves[&hand].1[1].same(&back_by(&moves[&hand].0[1], shift.map(|n| n as f32))), "the pose before is still that of the title");
            assert!(moves[&in_depth].1[0].same(&moves[&hand].1[0]), "the depth pass draws it where the other passes do");
            assert!(gap(&moves[&shadow].1[0], &at(2, step, SUN)) < 2e-5, "its shadow goes with it");
        }
    }
}

#[test]
fn what_does_not_turn_with_the_camera_goes_on_in_the_world() {
    let turning = Turning::new(3.0, 0.0, [0.5, 0.0, 0.0], [0.1, 0.0, 0.0]);
    let straight = |step: f64| posed(&about(UP, 0.7), ONE, [HERE[0] + 6.0 + 0.5 * step, HERE[1] + 1.0, 20.0], HERE);
    let followed = |step: f64| {
        let image = step as usize;
        let place = turning.held(image, &about(UP, 0.0), [0.0, 0.0, -60.0], HERE).place();
        Pose::at(posed(&about(UP, 0.7), ONE, [0.0; 3], [0.0; 3]), &posed(&about(UP, 0.0), ONE, place, [0.0; 3]))
    };
    let mut title = Title::new();
    let car = title.object(straight(1.0), straight(0.0));
    let plane = title.object(followed(1.0), followed(0.0));
    let moves = title.with(0.5, &turning.camera(Goes::ToTheNext));
    let shift = turning.camera(Goes::ToTheNext).shift;
    assert!(gap(&moves[&car].1[0], &back_by(&straight(1.5), shift)) < 1e-4);
    let step = less(followed(1.0).place(), followed(0.0).place());
    assert!(length(step) > 2.0 && gap(&moves[&plane].1[0], &back_by(&followed(1.0).pushed(step.map(|n| 0.5 * n)), shift)) < 1e-4);
    let as_it_went = Camera { goes: Goes::AsItWent, ..turning.camera(Goes::ToTheNext) };
    let held = |image: usize| turning.held(image, &about(UP, 0.3), [0.3, -0.2, -0.9], HERE);
    let hand = title.object(held(1), held(0));
    assert!(title.with(0.5, &as_it_went)[&car].1[0].same(&moves[&car].1[0]));
    assert!(!title.with(0.5, &as_it_went)[&hand].1[0].same(&title.with(0.5, &turning.camera(Goes::ToTheNext))[&hand].1[0]), "only half way to the next camera");
}

#[test]
fn the_pose_before_is_the_one_the_image_in_the_middle_showed() {
    let still = camera([0.0; 3], [0.0; 3]);
    let shifted = camera([2.25, 0.75, -0.125], [1.125, 0.375, -0.0625]);
    let pose = |lane: f64, step: f64, angle: f64, eye: Vector| {
        posed(&about(UP, angle), [1.0, 1.5, 1.0], [400.0 + 0.6 * step, -80.0 + 3.0 * lane, 20.0], eye)
    };
    let turn = 10f64.to_radians();
    let first = |lane: f64, step: f64| pose(lane, step, 0.3 + turn * step, HERE);
    let mut title = Title::new();
    let (brakes, goes_on) = (title.object(first(0.0, 1.0), first(0.0, 0.0)), title.object(first(1.0, 1.0), first(1.0, 0.0)));
    let wheel = title.object(pose(2.0, 1.0, 2.9, HERE), pose(2.0, 0.0, 0.0, HERE));
    title.object(first(3.0, 1.0), first(3.0, 1.0));
    title.object(first(4.0, 1.0), first(4.0, 40.0));
    let (middle, shown) = title.goes_on(0.5, &shifted);
    let drawn = |card: u64| middle.iter().find(|patch| patch.at == card).map(|patch| Pose::of(&patch.now)).expect("it moves");

    let second = |lane: f64, step: f64| pose(lane, step, 0.3 + turn * step, NEXT);
    let mut next = Title::new();
    let brakes_now = next.gives(NEXT, &[second(0.0, 1.0), second(0.0, 1.0)]);
    let goes_on_now = next.gives(NEXT, &[second(1.0, 2.0), second(1.0, 1.0)]);
    let wheel_now = next.gives(NEXT, &[pose(2.0, 2.0, 1.2, NEXT), pose(2.0, 1.0, 2.9, NEXT)]);
    next.gives(NEXT, &[second(3.0, 2.0), second(3.0, 1.0)]);
    next.gives(NEXT, &[second(4.0, 1.0), second(4.0, 1.0)]);
    next.gives(NEXT, &[second(5.0, 1.0), posed(&about(UP, 0.0), ONE, [0.0; 3], NEXT)]);
    next.gives(NEXT, &[second(1.0, 1.0)]);
    next.gives(SUN, &[pose(1.0, 2.0, 0.3 + 2.0 * turn, SUN), pose(1.0, 1.0, 0.3 + turn, SUN)]);

    let (patches, own) = next.follows(&shown, &still);
    let cards = [(brakes_now, brakes), (goes_on_now, goes_on), (wheel_now, wheel)];
    assert_eq!(patches.len(), cards.len());
    for (patch, (now, card)) in patches.iter().zip(cards) {
        assert_eq!(patch.at, now + POSE as u64, "the pose now never changes");
        assert_eq!(patch.was, next.read(patch.at, POSE));
        let (before, drawn) = (Pose::of(&patch.now), drawn(card));
        assert_eq!(before.turn_bits(), drawn.turn_bits());
        let place = |pose: &Pose, eye: Vector, shift: [f32; 3]| from_fn(|n| pose.place()[n] + eye[n] + f64::from(shift[n]));
        assert!(length(less(place(&before, NEXT, [0.0; 3]), place(&drawn, HERE, shifted.shift))) < 1e-4);
    }

    let wanted = next.with(0.5, &shifted);
    next.takes(&patches);
    next.own = Some(own);
    assert!(next.follows(&shown, &still).0.is_empty(), "a card given by two sendings is written once");
    let again = next.with(0.5, &shifted);
    assert!(again.keys().eq(wanted.keys()));
    for (card, (was, now)) in &again {
        assert!(now[0].same(&wanted[card].1[0]), "an object goes on by its own step, not by what is left of it");
        assert!(now.len() == 1 || now[1].same(&back_by(&was[1], if *card == next.seen.objects[7].1.at { [0.0; 3] } else { shifted.shift })));
    }
}

#[test]
fn a_card_that_cannot_be_read_stops_the_image() {
    let mut title = Title::new();
    let at = |step: f64| posed(&about(UP, 0.3), ONE, [400.0 + step, -80.0, 20.0], HERE);
    title.object(at(1.0), at(0.0));
    let still = camera([0.0; 3], [0.0; 3]);
    let (_, shown) = title.goes_on(0.5, &still);
    for lost in [view_of(HERE), title.seen.objects[0].1.at] {
        let read = |at: u64, _: &mut [u8]| !(lost..lost + 0x1000).contains(&at);
        let mut out = Vec::new();
        let middle = seen_by(&read, |image| patches(image, &title.seen, 0.5, &still, None, &mut out).err());
        let next = seen_by(&read, |image| before(image, &title.seen, &still, &shown, None, &mut out).err());
        assert!(middle == Some(Why::Unread) && next == Some(Why::Unread) && out.is_empty());
    }
}

struct Kept {
    title: Title,
    camera: Camera,
}

impl Kept {
    fn of(file: &str) -> Kept {
        let kept = std::fs::read(file).expect("the cards of an image");
        let word = |at: usize| u32::from_le_bytes(from_fn(|n| kept[at + n]));
        let long = |at: usize| u64::from(word(at)) | u64::from(word(at + 4)) << 32;
        let (mut title, mut at) = (Title::default(), 4);
        for _ in 0..word(0) {
            let (name, len) = (word(at), word(at + 4));
            let (place, view) = (long(at + 8), long(at + 16));
            if name != VIEW {
                title.seen.objects.push((name, Block { at: place, len }, view));
            }
            title.memory.insert(place, kept[at + 24..][..len as usize].to_vec());
            at += 24 + len as usize;
        }
        let eye = |view: u64| title.read(view + EYE, PLACE);
        let main = eye(title.seen.objects.iter().find(|card| poses(&card.1) == POSES).expect("an object of two poses").2);
        let blocks = title.seen.objects.iter().map(|card| card.2).filter(|&view| eye(view) == main).collect();
        Kept { title, camera: Camera { blocks, ..Camera::default() } }
    }

    fn eye(&self) -> Vector {
        let main = *self.camera.blocks.iter().next().expect("the main camera");
        let bytes = self.title.read(main + EYE, PLACE);
        from_fn(|n| f32::from_le_bytes(from_fn(|k| bytes[4 * n + k])).into())
    }

    fn took<T>(&self, work: impl Fn(&Image<'_>) -> Result<T, Why>) -> f64 {
        let flat: HashMap<u64, &[u8]> = self.title.memory.iter().map(|(&at, bytes)| (at, &bytes[..])).collect();
        let read = |at: u64, into: &mut [u8]| {
            let from = |back: usize| flat.get(&(at - back as u64)).map(|bytes| &bytes[back..][..into.len()]);
            let bytes = from(0).or_else(|| from(POSE)).or_else(|| from(EYE as usize)).expect("a card or an eye");
            into.copy_from_slice(bytes);
            true
        };
        let start = Instant::now();
        (0..200).for_each(|_| assert!(seen_by(&read, |image| work(image).is_ok())));
        start.elapsed().as_secs_f64() * 1e6 / 200.0
    }
}

#[test]
fn the_cards_of_kept_images() {
    let Ok(files) = std::env::var(CARDS) else { return };
    let mut last: Option<(Shown, HashMap<[u32; 9], Vec<Vector>>)> = None;
    for file in files.split(';') {
        let mut kept = Kept::of(file);
        let shift = [0.55, 2.938, -0.0094];
        let (title, eye) = (&kept.title, kept.eye());
        let cards = &title.seen.objects;
        let moves: HashSet<u64> = cards.iter().filter(|card| poses(&card.1) == POSES).map(|card| card.1.at)
            .filter(|&at| title.read(at, POSE) != title.read(at + POSE as u64, POSE)).collect();
        let of_the_camera = cards.iter().filter(|card| kept.camera.blocks.contains(&card.2)).count();

        if let Some((shown, places)) = last.take() {
            let (patches, own) = title.follows(&shown, &kept.camera);
            let start = kept.took(|image| before(image, &title.seen, &kept.camera, &shown, None, &mut Vec::new()));
            for patch in &patches {
                let pose = Pose::of(&patch.now);
                let from = less(pose.place(), eye);
                assert!(places[&pose.turn_bits()].iter().any(|place| length(less(from, *place)) < 1e-3), "not where it was shown");
            }
            let missed = moves.iter().filter(|at| !own.contains_key(at)).count();
            println!("{} poses before are those shown, {missed} moving objects without one, {start:.1} us", patches.len());
        }

        assert!(title.with(0.0, &kept.camera).is_empty());
        let back = title.with(-1.0, &kept.camera);
        for at in &moves {
            assert_eq!(title.read(at + POSE as u64, POSE), back[at].1[0].bytes());
        }
        let ahead = title.with(0.5, &kept.camera);
        let mut farthest = 0.0f64;
        let mut places: HashMap<_, Vec<Vector>> = HashMap::new();
        for (at, (was, now)) in &ahead {
            assert!(was.len() == 1 || moves.contains(at) && was[1].same(&now[1]), "a still object or a pose before changes");
            farthest = farthest.max(length(less(now[0].place(), was[0].place())));
            if was.len() == 2 {
                places.entry(now[0].turn_bits()).or_default().push(less(now[0].place(), eye));
            }
        }
        let (_, shown) = title.goes_on(0.5, &kept.camera);
        kept.camera.shift = shift;
        let gone = kept.title.with(0.0, &kept.camera);
        assert_eq!(gone.len(), of_the_camera);
        assert!(gone.values().all(|(was, now)| was.iter().zip(now).all(|(was, now)| back_by(was, shift).same(now))));
        let all = kept.title.with(0.5, &kept.camera);
        let took = kept.took(|image| patches(image, &kept.title.seen, 0.5, &kept.camera, None, &mut Vec::new()));
        let lone = |of: &Moves| of.values().filter(|(was, _)| was.len() == 1).count();
        println!(
            "{} cards, {} that move, {of_the_camera} of the main camera; one step back: {} written, {} of one pose; half a \
             step ahead: {} written, {} of one pose, up to {farthest:.3} m; with a shift: {} written, {took:.1} us",
            kept.title.seen.objects.len(), moves.len(), back.len(), lone(&back), ahead.len(), lone(&ahead), all.len(),
        );
        last = Some((shown, places));
    }
}
