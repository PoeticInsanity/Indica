// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;

use super::super::Goes;
use super::*;

mod recorded;

type Memory = BTreeMap<u64, Vec<u8>>;

const TABLES: [u64; 2] = [0x1_0000, 0x2_0000];
const PROXIES: u64 = 0x3_0000;
const HALOS: u64 = 0x4_0000;
const LIGHTS: u64 = 0x5_0000;
const TRACED: u64 = 0x6_0000;
const EYE: V = [100.0, -200.0, 12.5];
const STEP: V = [0.5, -0.25, 0.125];
const SHIFT: V = [0.25, 0.5, 0.0];
const ANGLE: f64 = 0.1;
const WIDTH: f32 = 4.0;

fn look<T>(memory: &Memory, with: impl FnOnce(&Image<'_>) -> T) -> T {
    let read = |pieces: &[(u64, usize)], mut into: &mut [u8]| {
        pieces.iter().all(|&(at, len)| {
            let (piece, rest) = std::mem::take(&mut into).split_at_mut(len);
            into = rest;
            let held = memory.range(..=at).next_back().and_then(|(from, bytes)| bytes.get((at - from) as usize..)?.get(..len));
            held.map(|held| piece.copy_from_slice(held)).is_some()
        })
    };
    with(&Image { tables: &[], blocks: &[], read_tables: &read, read_all: &read, lends: None })
}

fn applied(memory: &Memory, patches: &[Patch]) -> Memory {
    let mut memory = memory.clone();
    for Patch { at, was, now } in patches {
        let (from, bytes) = memory.range_mut(..=at).next_back().expect("a block that is there");
        let held = &mut bytes[(at - from) as usize..][..was.len()];
        assert_eq!(held[..], was[..], "what is put back is what the title wrote");
        held.copy_from_slice(now);
    }
    memory
}

fn about(axis: usize, angle: f64) -> [Wide; 3] {
    let (sine, cosine) = angle.sin_cos();
    let mut turn = [[0.0; 3]; 3];
    let [a, b, c] = [axis, (axis + 1) % 3, (axis + 2) % 3];
    (turn[a][a], turn[b][b], turn[c][c], turn[c][b], turn[b][c]) = (1.0, cosine, cosine, sine, -sine);
    turn
}

fn stance(place: V, angle: f64) -> Stance {
    let turn = about(2, angle);
    Stance { place, aim: turn.map(|row| row[0] as f32), across: turn.map(|row| row[1] as f32) }
}

fn moving(rank: usize, place: V) -> TitleLamp {
    let before = from_fn(|n| place[n] - STEP[n]);
    TitleLamp { rank, now: stance(place, 0.4), before: stance(before, 0.4 - ANGLE) }
}

fn still(rank: usize, place: V) -> TitleLamp {
    let stance = stance(place, 0.4);
    TitleLamp { rank, now: stance, before: stance }
}

fn table(lamps: &[Stance]) -> Vec<u8> {
    let mut bytes = vec![0xA5; LAMP * lamps.len()];
    for (entry, lamp) in bytes.chunks_exact_mut(LAMP).zip(lamps) {
        put(entry, 0, &lamp.place);
        put(entry, AIM, &lamp.aim);
    }
    bytes
}

fn camera(ahead: f32) -> Camera {
    let turn = |angle: f64| about(0, angle).map(|row| row.map(|x| x as f32));
    let shift = SHIFT.map(|x| 2.0 * ahead * x);
    let (from, now) = (turn(1.2), turn(1.2 + 0.05 * f64::from(ahead)));
    Camera { ahead, minus: EYE.map(|x| -x), shift, from, now, ..Camera::default() }
}

fn volume(lamp: &Stance, camera: &Camera, shift: V, now: bool) -> Vec<u8> {
    let turn = if now { camera.now } else { camera.from };
    let place: V = from_fn(|n| lamp.place[n] - EYE[n] - shift[n]);
    let deep = dot(wide(place), turn.map(|row| -f64::from(row[2]))) as f32;
    let mut bytes = vec![0; VOLUME];
    put(&mut bytes, 0, &place);
    put(&mut bytes, AIM, &lamp.aim);
    put(&mut bytes, ACROSS, &lamp.across);
    put(&mut bytes, DEPTHS, &[deep - WIDTH, deep + WIDTH]);
    bytes
}

fn light(lamp: &Stance, shift: V) -> Vec<u8> {
    let mut bytes = vec![0x5A; LIGHT];
    put(&mut bytes, 0, &from_fn::<_, 3, _>(|n| lamp.place[n] - EYE[n] - shift[n]));
    for (at, axis) in [(LIGHT_AIM, lamp.aim), (LIGHT_ACROSS, lamp.across)] {
        for (n, x) in axis.into_iter().enumerate() {
            bytes[at + 2 * n..][..2].copy_from_slice(&to_half(x).to_le_bytes());
        }
    }
    bytes
}

fn traced_light(lamp: &Stance, shift: V) -> Vec<u8> {
    let mut bytes = vec![0x5A; traced::LAMP];
    put(&mut bytes, 0, &from_fn::<_, 3, _>(|n| lamp.place[n] - EYE[n] - shift[n]));
    put(&mut bytes, traced::REACH, &[16.0]);
    put(&mut bytes, AIM, &lamp.aim);
    put(&mut bytes, ACROSS, &lamp.across);
    bytes
}

fn halo_at(centre: V) -> Vec<u8> {
    let (right, up) = ([0.3, 0.1, 0.0], [0.0, 0.0, 0.25]);
    let mut bytes = vec![0x3C; HALO];
    for (corner, [x, y]) in bytes.chunks_exact_mut(CORNER).zip([[-1.0, 1.0], [1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]]) {
        put(corner, 0, &from_fn::<_, 3, _>(|n| centre[n] + x * right[n] + y * up[n]));
        put(corner, CENTRE, &centre);
    }
    bytes
}

struct Scene {
    memory: Memory,
    seen: Seen,
    lamps: Lamps,
}

const PLACES: [V; 4] = [[90.0, -180.0, 14.0], [104.0, -210.0, 13.0], [120.0, -190.0, 15.0], [96.0, -207.5, 13.5]];

fn scene() -> Scene {
    let taken = vec![still(0, PLACES[0]), moving(1, PLACES[1]), still(2, PLACES[2]), moving(3, PLACES[3])];
    let lamps: Vec<Stance> = taken.iter().map(|lamp| lamp.now).collect();
    let block = |at: u64, bytes: &Vec<u8>| Block { at, len: bytes.len() as u32 };
    let mut memory: Memory = TABLES.into_iter().map(|at| (at, table(&lamps))).collect();
    memory.insert(PROXIES, [3, 0, 1].into_iter().flat_map(|n: usize| volume(&lamps[n], &camera(0.5), [0.0; 3], false)).collect());
    let near = |place: V, by: f32| [place[0] + by, place[1], place[2]];
    let halos = [near(PLACES[1], 0.3), near(PLACES[3], -0.1), near(PLACES[1], 0.7), near(PLACES[0], 0.1)];
    memory.insert(HALOS, halos.into_iter().flat_map(halo_at).chain([0xEE; HALO]).collect());
    let mut sun = vec![0x5A; LIGHT];
    put(&mut sun, 0, &[0.411, -0.521, 0.556]);
    let lit = [sun, light(&lamps[3], [0.0; 3]), vec![0; LIGHT], light(&lamps[0], [0.0; 3]), light(&lamps[1], [0.0; 3])];
    memory.insert(LIGHTS, lit.concat());
    let mut out = traced_light(&lamps[1], [0.0; 3]);
    put(&mut out, traced::REACH, &[0.0]);
    let rays = [traced_light(&lamps[2], [0.0; 3]), traced_light(&lamps[1], [0.0; 3]), out, traced_light(&lamps[3], [0.0; 3])];
    memory.insert(TRACED, rays.concat());
    let views = TABLES.map(|at| (TABLE, at)).into_iter().chain([(VOLUMES, PROXIES), (LAMPS, LIGHTS), (traced::LAMPS, TRACED)]);
    let seen = Seen { views: views.map(|(name, at)| (name, block(at, &memory[&at]), 0)).collect(), ..Seen::default() };
    let lamps = Lamps { taken, halos: vec![block(HALOS, &memory[&HALOS])] };
    Scene { memory, seen, lamps }
}

impl Scene {
    fn goes_on(&self, ahead: f32, pictures: &[Lamps], patches: Vec<Patch>) -> (Memory, Option<Count>) {
        self.goes_with(camera(ahead), pictures, patches)
    }

    fn goes_with(&self, camera: Camera, pictures: &[Lamps], patches: Vec<Patch>) -> (Memory, Option<Count>) {
        self.goes_as_held(camera, pictures, patches, true)
    }

    fn goes_as_held(&self, camera: Camera, pictures: &[Lamps], patches: Vec<Patch>, as_held: bool) -> (Memory, Option<Count>) {
        let drawn =
            Drawn { camera, objects: Default::default(), instances: Default::default(), bones: Default::default(), blurs_less: false, body: None, with_the_body: Seen::default() };
        let (patches, count) = look(&self.memory, |image| drawn.with_lamps(image, &self.seen, pictures, patches, as_held));
        assert!(patches.windows(2).all(|pair| pair[0].at + pair[0].was.len() as u64 <= pair[1].at), "each byte is given once");
        (applied(&self.memory, &patches), count)
    }
}

fn close(a: V, b: V, within: f64) -> bool {
    length(less(wide(a), wide(b))) <= within
}

#[test]
fn a_lamp_goes_half_a_step_on_in_every_table() {
    let scene = scene();
    let (memory, count) = scene.goes_on(0.5, &[scene.lamps.clone()], Vec::new());
    assert_eq!(count, Some(Count { lamps: 2, halos: 2, traced: 2, ..Count::default() }));
    for at in TABLES {
        let (was, now) = (&scene.memory[&at], &memory[&at]);
        for rank in [0, 2] {
            assert_eq!(was[LAMP * rank..][..LAMP], now[LAMP * rank..][..LAMP]);
        }
        for rank in [1, 3] {
            let wanted = stance(from_fn(|n| PLACES[rank][n] + 0.5 * STEP[n]), 0.4 + 0.5 * ANGLE);
            assert!(close(row(now, LAMP * rank), wanted.place, 1e-5));
            assert!(close(row(now, LAMP * rank + AIM), wanted.aim, 1e-6));
            assert_eq!(was[LAMP * rank + AIM + 12..][..LAMP - AIM - 12], now[LAMP * rank + AIM + 12..][..LAMP - AIM - 12]);
        }
    }
}

const IN_EACH: [(u32, u64); 4] = [(TABLE, TABLES[0]), (VOLUMES, PROXIES), (LAMPS, LIGHTS), (traced::LAMPS, TRACED)];

struct InTheHand {
    scene: Scene,
    camera: Camera,
    half_way: Stance,
}

fn in_the_hand() -> InTheHand {
    let (turns, moved, shift): ([f64; 3], V, V) = ([0.35, 0.4, 0.41], [0.02, 0.01, 0.0], [0.005, 0.01, 0.0]);
    let eyes: [V; 3] = [from_fn(|n| EYE[n] - moved[n]), EYE, from_fn(|n| EYE[n] + shift[n])];
    let held = |image: usize| {
        let turn = about(2, turns[image]);
        let back = |v: Wide| -> V { turn.map(|row| dot(v, row) as f32) };
        let at = back([0.3, 0.9, -0.2]);
        Stance { place: from_fn(|n| eyes[image][n] + at[n]), aim: back([0.0, 1.0, 0.0]), across: back([0.0, 0.0, 1.0]) }
    };
    let [former, from, now] = turns.map(|angle| about(2, angle).map(|row| row.map(|x| x as f32)));
    let camera = Camera { ahead: 0.5, goes: Goes::ToTheNext, moved, shift, minus: EYE.map(|x| -x), former, from, now, ..Camera::default() };
    let lamps = Lamps { taken: vec![TitleLamp { rank: 0, now: held(1), before: held(0) }], halos: Vec::new() };
    let memory: Memory = IN_EACH.iter().map(|&(_, at)| at).zip(in_each(&held(1), &camera, [0.0; 3], false)).collect();
    let view = |&(name, at): &(u32, u64)| (name, Block { at, len: memory[&at].len() as u32 }, 0);
    let seen = Seen { views: IN_EACH.iter().map(view).collect(), ..Seen::default() };
    InTheHand { scene: Scene { memory, seen, lamps }, camera, half_way: held(2) }
}

fn in_each(lamp: &Stance, camera: &Camera, shift: V, now: bool) -> [Vec<u8>; 4] {
    [table(&[*lamp]), volume(lamp, camera, shift, now), light(lamp, shift), traced_light(lamp, shift)]
}

fn off_in_each(memory: &Memory, wanted: &[Vec<u8>; 4]) -> [f64; 4] {
    from_fn(|n| {
        let (held, wanted) = (&memory[&IN_EACH[n].1], &wanted[n]);
        let axes: [V; 2] = if n == 2 { [held, wanted].map(|of| halves(of, LIGHT_AIM)) } else { [held, wanted].map(|of| row(of, AIM)) };
        let deep: [V; 2] = if n == 1 { [held, wanted].map(|of| [row::<1>(of, DEPTHS)[0], 0.0, 0.0]) } else { [[0.0; 3]; 2] };
        let pairs = [[row(held, 0), row(wanted, 0)], axes, deep];
        pairs.map(|[one, other]| length(less(wide(one), wide(other)))).into_iter().fold(0.0, f64::max)
    })
}

#[test]
fn a_lamp_in_the_hand_turns_as_the_camera_does() {
    let InTheHand { scene, camera, half_way } = in_the_hand();
    let goes = |goes: Goes| scene.goes_with(Camera { goes, ..camera.clone() }, &[scene.lamps.clone()], Vec::new()).0;
    let wanted = in_each(&half_way, &camera, camera.shift, true);
    let [shown, as_it_went] = [Goes::ToTheNext, Goes::AsItWent].map(|to| off_in_each(&goes(to), &wanted));
    assert!(shown.iter().all(|off| *off <= 1e-3), "where the hand is half way to the next camera: {shown:?}");
    assert!(as_it_went.iter().all(|off| *off > 5e-3), "no camera to go to, on as it went: {as_it_went:?}");
}

#[test]
fn a_lamp_in_the_hand_does_not_follow_the_mouse_in_any_table() {
    for (arm, by_hand) in [[0.0; 3], [0.4, -0.05, 2.7]].into_iter().flat_map(|arm| [[0.03, -0.01], [-0.05, 0.02]].map(|by_hand| (arm, by_hand))) {
        let InTheHand { scene, mut camera, half_way } = in_the_hand();
        camera.turns_by_hand(by_hand, arm);
        let wanted = in_each(&half_way, &camera, camera.shift, true);
        let goes = |as_held: bool| scene.goes_as_held(camera.clone(), &[scene.lamps.clone()], Vec::new(), as_held);
        let [(shown, count), (with_the_view, _)] = [true, false].map(goes);
        assert_eq!(count.map(|count| (count.lamps, count.held, count.turned, count.on_him)), Some((1, 1, 1, 0)));
        let [shown, with_the_view] = [shown, with_the_view].map(|memory| off_in_each(&memory, &wanted));
        assert!(shown.iter().all(|off| *off <= 1e-3), "{arm:?} {by_hand:?}: {shown:?}");
        assert!(with_the_view.iter().all(|off| *off > 0.01), "{arm:?} {by_hand:?}: {with_the_view:?}");
    }
}

#[test]
fn a_view_that_stops_where_the_title_looked_is_not_counted_as_turned_by_the_mouse() {
    let InTheHand { scene, mut camera, .. } = in_the_hand();
    let mut count = |by_the_mouse: bool| {
        let drawn = Camera { by_the_mouse, alone: Some(camera.now), now: camera.from, ..camera.clone() };
        let (_, count) = scene.goes_with(drawn, &[scene.lamps.clone()], Vec::new());
        count.map(|count| (count.held, count.turned))
    };
    assert_eq!([false, true].map(&mut count), [Some((1, 0)), Some((1, 1))]);
    assert!(!camera.by_the_mouse);
    camera.turns_by_hand([0.0; 2], [0.0; 3]);
    assert!(!camera.by_the_mouse, "a mouse that does not move turns nothing");
    camera.turns_by_hand([0.01, 0.0], [0.0; 3]);
    assert!(camera.by_the_mouse);
}

#[test]
fn a_step_back_is_the_step_before_to_the_bit() {
    let scene = scene();
    let (memory, _) = scene.goes_on(-1.0, &[scene.lamps.clone()], Vec::new());
    for lamp in &scene.lamps.taken {
        let entry = &memory[&TABLES[1]][LAMP * lamp.rank..];
        assert!(same(row(entry, 0), lamp.before.place) && same(row(entry, AIM), lamp.before.aim));
    }
}

#[test]
fn the_table_tells_which_lamps_its_image_took() {
    let scene = scene();
    let other = |change: &dyn Fn(&mut TitleLamp)| {
        let mut lamps = Lamps { halos: Vec::new(), ..scene.lamps.clone() };
        lamps.taken.iter_mut().for_each(change);
        lamps
    };
    let before = other(&|lamp| lamp.now = lamp.before);
    let after = other(&|lamp| lamp.now.place = lamp.now.place.map(|x| x + f32::from(lamp.now != lamp.before)));
    let turned = other(&|lamp| (lamp.now.aim, lamp.now.across) = (lamp.now.across, lamp.now.aim));
    let mut fewer = other(&|_| ());
    fewer.taken.pop();
    let (wanted, count) = scene.goes_on(0.5, &[scene.lamps.clone()], Vec::new());
    assert_eq!(count, Some(Count { lamps: 2, halos: 2, traced: 2, ..Count::default() }));
    let all = [before.clone(), scene.lamps.clone(), after.clone(), turned.clone(), fewer.clone()];
    assert_eq!(scene.goes_on(0.5, &all, Vec::new()), (wanted, count));
    for pictures in [&[][..], &[before, after, turned, fewer], &[Lamps::default()]] {
        assert_eq!(scene.goes_on(0.5, pictures, Vec::new()), (scene.memory.clone(), None));
    }
}

#[test]
fn lamps_that_have_just_stopped_stay() {
    let scene = scene();
    let mut stopped = scene.lamps.clone();
    stopped.taken.iter_mut().for_each(|lamp| lamp.before = lamp.now);
    let shown = scene.goes_on(0.5, &[scene.lamps.clone(), stopped], Vec::new());
    assert_eq!(shown, (scene.memory, Some(Count::default())));
}

#[test]
fn a_lamp_that_jumps_stays_with_its_halos() {
    let mut scene = scene();
    scene.lamps.taken[1].before.place[1] += 9.0;
    scene.lamps.taken[3].before.place[0] = f32::NAN;
    let (memory, count) = scene.goes_on(0.5, &[scene.lamps.clone()], Vec::new());
    assert_eq!((memory, count), (scene.memory, Some(Count::default())));
}

#[test]
fn a_long_step_is_a_jump_unless_the_camera_flies_along() {
    let mut lamp = still(1, PLACES[1]);
    lamp.before.place[1] -= 9.0;
    assert!(lamp.shown(0.5, [0.0; 3]).is_none());
    let along = lamp.shown(0.5, [0.0, 7.0, 0.0]).unwrap();
    assert_eq!(along.now.place[1], lamp.now.place[1] + 4.5);
}

#[test]
fn a_lamp_that_turns_round_in_one_step_keeps_its_direction() {
    let turned = |angle: f64| TitleLamp { rank: 0, now: stance(PLACES[0], angle), before: stance(PLACES[0], 0.0) };
    let shown = |lamp: TitleLamp| lamp.shown(0.5, [0.0; 3]).unwrap().now;
    assert_eq!(shown(turned(2.5)), turned(2.5).now);
    assert!(close(shown(turned(1.5)).aim, stance(PLACES[0], 2.25).aim, 1e-6));
}

#[test]
fn a_lamp_without_a_direction_only_moves() {
    let mut scene = scene();
    let lamp = &mut scene.lamps.taken[1];
    (lamp.now.aim, lamp.before.aim) = ([0.0; 3], [0.0; 3]);
    for at in TABLES {
        put(scene.memory.get_mut(&at).unwrap(), LAMP + AIM, &[0.0; 3]);
    }
    let (memory, _) = scene.goes_on(0.5, &[scene.lamps.clone()], Vec::new());
    let entry = &memory[&TABLES[0]][LAMP..];
    assert!(close(row(entry, 0), from_fn(|n| PLACES[1][n] + 0.5 * STEP[n]), 1e-5));
    assert!(same(row(entry, AIM), [0.0; 3]));
}

#[test]
fn a_volume_keeps_what_the_camera_changed_in_it() {
    let (scene, camera) = (scene(), camera(0.5));
    let was = &scene.memory[&PROXIES];
    let stood = [stance(PLACES[3], 0.4), stance(PLACES[0], 0.4), stance(PLACES[1], 0.4)];
    let now: Vec<u8> = stood.iter().flat_map(|lamp| volume(lamp, &camera, camera.shift, true)).collect();
    let patches = vec![Patch { at: PROXIES, was: was.clone().into(), now: now.clone().into() }];
    let (memory, _) = scene.goes_on(0.5, &[scene.lamps.clone()], patches);
    let shown = &memory[&PROXIES];
    assert_eq!(shown[VOLUME..2 * VOLUME], now[VOLUME..2 * VOLUME], "a lamp that stands has what the camera gave it");
    for (n, rank) in [(0, 3), (2, 1)] {
        let lamp = stance(from_fn(|k| PLACES[rank][k] + 0.5 * STEP[k]), 0.4 + 0.5 * ANGLE);
        let wanted = volume(&lamp, &camera, camera.shift, true);
        let shown = &shown[VOLUME * n..][..VOLUME];
        for at in [0, AIM, ACROSS, DEPTHS - 4] {
            assert!(close(row(shown, at), row(&wanted, at), 1e-4), "volume {n} at {at:#x}");
        }
        assert!((row::<2>(shown, DEPTHS)[1] - row::<2>(&wanted, DEPTHS)[1]).abs() < 1e-4);
    }
}

#[test]
fn a_light_goes_on_with_its_lamp() {
    let (scene, camera) = (scene(), camera(0.5));
    let (memory, _) = scene.goes_on(0.5, &[scene.lamps.clone()], Vec::new());
    let of = |memory: &Memory, n: usize| memory[&LIGHTS][LIGHT * n..][..LIGHT].to_vec();
    for (n, rank) in [(1, 3), (4, 1)] {
        let lamp = stance(from_fn(|k| PLACES[rank][k] + 0.5 * STEP[k]), 0.4 + 0.5 * ANGLE);
        let (was, now, wanted) = (of(&scene.memory, n), of(&memory, n), light(&lamp, camera.shift));
        assert!(close(row(&now, 0), row(&wanted, 0), 1e-4));
        for at in [LIGHT_AIM, LIGHT_ACROSS] {
            assert!(close(halves(&now, at), halves(&wanted, at), 1e-3));
            assert!(!close(halves(&now, at), halves(&was, at), 1e-2));
        }
        for rest in [12..LIGHT_AIM, LIGHT_AIM + 6..LIGHT_ACROSS, LIGHT_ACROSS + 6..LIGHT] {
            assert_eq!(was[rest.clone()], now[rest]);
        }
    }
    for n in [0, 2, 3] {
        assert_eq!(of(&scene.memory, n), of(&memory, n), "the sun, no lamp at all, and a lamp that stands");
    }
}

#[test]
fn a_light_of_the_rays_goes_on_with_its_lamp() {
    let (scene, camera) = (scene(), camera(0.5));
    let (memory, _) = scene.goes_on(0.5, &[scene.lamps.clone()], Vec::new());
    let of = |memory: &Memory, n: usize| memory[&TRACED][traced::LAMP * n..][..traced::LAMP].to_vec();
    for (n, rank) in [(1, 1), (3, 3)] {
        let lamp = stance(from_fn(|k| PLACES[rank][k] + 0.5 * STEP[k]), 0.4 + 0.5 * ANGLE);
        let (was, now, wanted) = (of(&scene.memory, n), of(&memory, n), traced_light(&lamp, camera.shift));
        assert!(close(row(&now, 0), row(&wanted, 0), 1e-4));
        for at in [AIM, ACROSS] {
            assert!(close(row(&now, at), row(&wanted, at), 1e-6));
            assert!(!close(row(&now, at), row(&was, at), 1e-2));
        }
        for rest in [traced::REACH..AIM, AIM + 12..ACROSS, ACROSS + 12..traced::LAMP] {
            assert_eq!(was[rest.clone()], now[rest]);
        }
    }
    for n in [0, 2] {
        assert_eq!(of(&scene.memory, n), of(&memory, n), "a lamp that stands, and one that lights nothing");
    }
}

#[test]
fn a_half_is_the_nearest_one() {
    assert!((0..0x3C00).chain(0x8000..0xBC00).all(|bits| to_half(from_half(bits)) == bits));
    assert_eq!([0.0, -0.1807, 1.0, 1e-8, 5.96e-8, 0.99999].map(to_half), [0, 0xB1C8, 0x3C00, 0, 1, 0x3C00]);
}

#[test]
fn halos_go_with_the_lamp_beside_them() {
    let scene = scene();
    let (memory, _) = scene.goes_on(0.5, &[scene.lamps.clone()], Vec::new());
    let (was, now) = (&scene.memory[&HALOS], &memory[&HALOS]);
    for corner in 0..8 {
        for at in [0, CENTRE] {
            let at = CORNER * corner + at;
            let moved = less(wide(row(now, at)), wide(row(was, at)));
            assert!(length(less(moved, STEP.map(|x| 0.5 * f64::from(x)))) < 2e-5);
        }
        let rest = CORNER * corner + 2 * CENTRE..CORNER * (corner + 1);
        assert_eq!(was[rest.clone()], now[rest]);
    }
    assert_eq!(was[2 * HALO..], now[2 * HALO..], "one too far, one by a lamp that stands, and what is no halo");
}

#[test]
fn nothing_goes_on_where_nothing_is_ahead_or_can_be_read() {
    let mut scene = scene();
    let camera = vec![Patch { at: PROXIES, was: (&scene.memory[&PROXIES][..4]).into(), now: [1, 2, 3, 4].into() }];
    let (memory, count) = scene.goes_on(0.0, &[scene.lamps.clone()], camera.clone());
    assert_eq!((memory[&PROXIES][..4].to_vec(), count), (vec![1, 2, 3, 4], None));
    scene.lamps.halos.push(Block { at: 0x10, len: 0x100 });
    assert_eq!(scene.goes_on(0.5, &[scene.lamps.clone()], Vec::new()).1, Some(Count { lamps: 2, traced: 2, ..Count::default() }));
    scene.seen.views.push((VOLUMES, Block { at: 0x10, len: 0x100 }, 0));
    let (memory, count) = scene.goes_on(0.5, &[scene.lamps.clone()], camera);
    assert_eq!((memory[&PROXIES][..4].to_vec(), count), (vec![1, 2, 3, 4], None));
}

#[test]
fn own_patches_win_where_two_meet() {
    let patch = |at: u64, len: usize, was: u8, now: u8| Patch { at, was: vec![was; len].into(), now: vec![now; len].into() };
    let given = vec![patch(0x00, 4, 1, 2), patch(0x10, 16, 1, 3), patch(0x40, 8, 1, 4), patch(0x60, 4, 1, 5)];
    let own = vec![patch(0x44, 8, 1, 9), patch(0x14, 4, 1, 7), patch(0x1C, 2, 1, 8), patch(0x5E, 8, 1, 6)];
    let mut middle = patch(0x10, 16, 1, 3);
    middle.now.is_told(4, &[7; 4]);
    middle.now.is_told(12, &[8; 2]);
    let mut first = patch(0x40, 8, 1, 4);
    first.now.is_told(4, &[9; 4]);
    let last = [patch(0x5E, 2, 1, 6), patch(0x60, 4, 1, 6), patch(0x64, 2, 1, 6)];
    let wanted: Vec<Patch> = [patch(0x00, 4, 1, 2), middle, first, patch(0x48, 4, 1, 9)].into_iter().chain(last).collect();
    assert_eq!(over(given.clone(), own, Told::All), wanted);
    assert_eq!(over(given.clone(), Vec::new(), Told::All), given);
}

#[test]
fn what_goes_with_the_camera_stays_where_the_title_wrote_it() {
    let patch = |at: u64, len: usize, was: u8, now: u8| Patch { at, was: vec![was; len].into(), now: vec![now; len].into() };
    let given = vec![patch(0x10, 8, 1, 3), patch(0x30, 4, 1, 4), patch(0x40, 4, 1, 5)];
    let own = vec![patch(0x0C, 16, 1, 1), patch(0x38, 4, 1, 1), patch(0x40, 4, 1, 1), patch(0x44, 4, 1, 7)];
    let wanted = [patch(0x10, 8, 1, 1), patch(0x30, 4, 1, 4), patch(0x40, 4, 1, 1), patch(0x44, 4, 1, 7)];
    assert_eq!(over(given.clone(), own, Told::All), wanted);
    let back = || vec![patch(0x20, 4, 1, 1)];
    assert_eq!(over(given.clone(), back(), Told::All), given);
    let told = [&given[..1], &back(), &given[1..]].concat();
    assert_eq!(over(given, back(), Told::OnHim), told, "what is told again is told even where it is as the title wrote it");
    let mut scene = scene();
    let camera = camera(0.5);
    let along = &mut scene.lamps.taken[3];
    along.before.place = from_fn(|n| along.now.place[n] - 2.0 * camera.shift[n]);
    (along.before.aim, along.before.across) = (along.now.aim, along.now.across);
    let back = |n: usize| {
        let was = scene.memory[&LIGHTS][LIGHT * n..][..12].to_vec();
        let now: V = from_fn(|k| row::<3>(&was, 0)[k] - camera.shift[k]);
        Patch { at: LIGHTS + (LIGHT * n) as u64, was: was.into(), now: now.into_iter().flat_map(f32::to_le_bytes).collect() }
    };
    let patches: Vec<Patch> = [1, 3, 4].map(back).into_iter().collect();
    let (memory, _) = scene.goes_on(0.5, &[scene.lamps.clone()], patches);
    let place = |memory: &Memory, n: usize| row::<3>(&memory[&LIGHTS], LIGHT * n);
    assert!(close(place(&memory, 1), place(&scene.memory, 1), 1e-5), "the lamp of a car the camera follows");
    assert!(close(place(&memory, 3), from_fn(|n| place(&scene.memory, 3)[n] - camera.shift[n]), 1e-5), "one that stands");
}

#[test]
fn a_lamp_is_found_by_where_it_stands_as_it_is_among_them_all() {
    let mut last = 7u64;
    let mut place = || -> V {
        from_fn(|n| {
            last = last.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((last >> 33) % [40, 3, 3][n]) as f32 * 0.004
        })
    };
    let lamp = |(rank, place)| {
        let was = Stance { place, ..Stance::default() };
        Shown { rank, was, now: was, push: [0.0; 3], on_him: false }
    };
    let places: Vec<V> = (0..60).map(|n| if n == 7 { [f32::NAN; 3] } else { place() }).collect();
    let shown: Vec<Shown> = places.into_iter().enumerate().map(lamp).collect();
    let (placed, mut found) = (Placed::of(&shown), [0; 2]);
    for _ in 0..500 {
        let at = wide(place());
        for reach in [0.25 * SAME_PLACE, SAME_PLACE, REACH] {
            let is_there = |lamp: &&Shown| length(less(at, wide(lamp.was.place))) <= reach;
            let one = shown.iter().find(is_there).map(|lamp| lamp.rank);
            assert_eq!(placed.near(at, reach).find(is_there).map(|lamp| lamp.rank), one, "{at:?} within {reach}");
            found[usize::from(one.is_some())] += 1;
        }
    }
    assert!(found.iter().all(|many| *many > 100), "{found:?}");
}
