// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::camera::{self, looks_to};
use super::super::camera::tests::{Memory, apply, view};
use super::super::lamps::{self, Lamps, TitleLamp};
use super::super::objects::{self, Shown};
use super::super::{Block, ByHand, Drawn, Patch, bones, instances, joined, points, posed_again, strands};
use super::*;

mod recorded;

const VIEWS: [u64; 2] = [0x1000, 0x2000];
const CARDS: u64 = 0x10_0000;
const BODIES: u64 = 0x20_0000;
const HAIR: u64 = 0x30_0000;
const GROWN: u64 = 0x34_0000;
const ALONE: u64 = 0x38_0000;
const ROOM: u64 = 0x40_0000;
const MANY: u32 = 32;
const WAS: u32 = 4;
const NOW: u32 = 16;
const ELSEWHERE: u32 = 4096;
const CARD: u64 = 0x80;
const LAMPS_AT: u64 = 0x50_0000;
const AIM: usize = 0x10;
const ACROSS: usize = 0x20;
const DEPTHS: usize = 0x80;
const HALO: usize = 0xC0;
const OF_THE_LAMPS: [(u32, u64, usize); 4] = [
    (lamps::TABLE, LAMPS_AT, CARD as usize),
    (930, 0x51_0000, 0x88),
    (camera::LAMPS, 0x52_0000, camera::LAMP),
    (camera::traced::LAMPS, 0x53_0000, camera::traced::LAMP),
];
const HALOS_AT: u64 = 0x54_0000;

const PLACES: [Vector; 3] = [[700.0, -300.0, 20.0], [700.05, -299.98, 20.0], [700.30, -299.85, 20.02]];
const HEADINGS: [f64; 3] = [0.10, 0.20, 0.50];
const LOOKS: [f64; 3] = [0.00, 0.02, 0.20];
const NODS: [f64; 3] = [0.00, 0.05, 0.25];
const SWINGS: [f64; 3] = [0.00, 0.10, 0.60];
const NECK: Vector = [0.0, 0.05, 1.5];
const SHOULDER: Vector = [0.2, 0.0, 1.4];
const CLOSE: f64 = 5e-4;
const SIZE: f64 = 0.942;

fn round(angle: f64) -> Turn {
    let (s, c) = angle.sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

fn nod(angle: f64) -> Turn {
    let (s, c) = angle.sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}

fn about(joint: Vector, turn: Turn) -> Motion {
    let push = less(joint, Motion { turn, push: [0.0; 3] }.carries(joint));
    Motion { turn, push }
}

fn sized(turn: Turn) -> Turn {
    turn.map(|row| row.map(|n| n * SIZE))
}

fn root(n: usize) -> Motion {
    Motion { turn: sized(round(HEADINGS[n])), push: PLACES[n] }
}

fn head(angle: f64) -> Motion {
    about(NECK, nod(angle))
}

fn hand(angle: f64) -> Motion {
    about(SHOULDER, nod(angle))
}

fn eye(n: usize) -> Vector {
    let behind = Motion { turn: round(LOOKS[n]), push: PLACES[n] };
    behind.carries([0.0, -3.0, 1.4])
}

fn middle(of: [f64; 3]) -> f64 {
    (of[1] + of[2]) / 2.0
}

fn eye_in_the_middle() -> Vector {
    from_fn(|n| (eye(1)[n] + eye(2)[n]) / 2.0)
}

fn root_in_the_middle() -> Motion {
    let seen = |n: usize| Motion { turn: round(-LOOKS[n]), push: [0.0; 3] }.carries(less(PLACES[n], eye(n)));
    let half = from_fn(|n| (seen(1)[n] + seen(2)[n]) / 2.0);
    Motion {
        turn: sized(round(middle(HEADINGS))),
        push: Motion { turn: round(middle(LOOKS)), push: eye_in_the_middle() }.carries(half),
    }
}

fn held() -> Motion {
    Motion { turn: round(0.7), push: [0.5, 0.3, 1.3] }
}

fn small(turn: Turn) -> [[f32; 3]; 3] {
    turn.map(|row| row.map(|n| n as f32))
}

fn axes(of: &Motion) -> [[f32; 3]; 3] {
    from_fn(|row| from_fn(|n| of.turn[n][row] as f32))
}

fn seen_as(of: &Motion, eye: Vector) -> Pose {
    Pose::standing(axes(of), less(of.push, eye.map(|n| f64::from(n as f32))))
}

fn apart(pose: &Pose, wanted: &Motion, eye: Vector) -> f64 {
    let turned =
        pose.turn().into_iter().enumerate().map(|(row, axis)| length(from_fn(|n| axis[n] - wanted.turn[n][row])));
    length(less(pose.place(), less(wanted.push, eye))) + turned.fold(0.0, f64::max)
}

fn body(n: usize) -> Body {
    let still = Motion { turn: round(0.0), push: [0.0; 3] };
    let [head, hand] = [head(NODS[n]), hand(SWINGS[n])];
    let from = [WAS, NOW, ELSEWHERE][n];
    let joints = [hand.carries(SHOULDER), head.carries(NECK)].map(|joint| joint.map(|n| n as f32)).to_vec();
    Body {
        who: 7,
        axes: axes(&root(n)),
        place: PLACES[n],
        bones: [still, hand, head, hand, head].iter().map(|bone| bone.bone().0).collect(),
        joints,
        limbs: [0.15, 0.2].iter().enumerate().map(|(n, &wide)| Limb { joints: [n; 2], wide }).collect(),
        head: 4,
        drawn: 640 + n as u32,
        groups: vec![[from, 2], [from + 8, 1]],
        names: Vec::new(),
    }
}

fn next_body(applies: bool) -> NextBody {
    NextBody { bodies: [0, 1, 2].map(|n| Arc::new(body(n))), earlier: None, posed: true, applies }
}

fn next() -> Next {
    let stance = |n: usize| Stance { turn: small(round(LOOKS[n])), place: eye(n).map(|n| n as f32) };
    Next { drawn: stance(1), next: stance(2), scales: None, by_hand: ByHand::NONE, lasts: 1.0 }
}

fn camera() -> Camera {
    Camera {
        ahead: 0.5,
        goes: Goes::ToTheNext,
        shift: from_fn(|n| ((eye(2)[n] as f32) - (eye(1)[n] as f32)) / 2.0),
        moved: from_fn(|n| (eye(1)[n] - eye(0)[n]) as f32),
        minus: eye(1).map(|n| -n as f32),
        former: small(round(LOOKS[0])),
        from: small(round(LOOKS[1])),
        now: small(round(middle(LOOKS))),
        blocks: FromIterator::from_iter([VIEWS[0]]),
        ..Camera::default()
    }
}

struct Scene {
    memory: Memory,
    seen: Seen,
    eye: Vector,
}

struct Shows {
    found: Found,
    shown: Shown,
    out: Vec<Patch>,
}

impl Scene {
    fn of(view: u64, eye: Vector, cards: &[[Motion; 2]]) -> Scene {
        let mut memory = Memory::new();
        let mut block = vec![0; 480];
        for (n, at) in eye.into_iter().enumerate() {
            block[0xC0 + 4 * n..][..4].copy_from_slice(&(-at as f32).to_le_bytes());
        }
        memory.insert(view, block);
        let mut seen = Seen::default();
        for (n, card) in cards.iter().enumerate() {
            let at = CARDS + n as u64 * CARD;
            memory.insert(at, card.iter().flat_map(|motion| seen_as(motion, eye).bytes()).collect());
            seen.objects.push((objects::NAMES[0], Block { at, len: CARD as u32 }, view));
        }
        let mut room = vec![0; MANY as usize * BONE];
        for (n, from) in [(0, WAS), (1, NOW)] {
            let body = body(n);
            for (bone, at) in body.bones.iter().zip([from, from + 1, from + 8]) {
                let bytes: Vec<u8> = bone.iter().flat_map(|n| n.to_le_bytes()).collect();
                room[at as usize * BONE..][..BONE].copy_from_slice(&bytes);
            }
        }
        seen.bodies.push((5, Block { at: ROOM, len: room.len() as u32 }, 0));
        memory.insert(ROOM, room);
        for (n, told) in [[NOW, WAS, 2, 2], [NOW + 8, WAS + 8, 1, 1]].into_iter().enumerate() {
            let at = BODIES + n as u64 * CARD;
            let mut card = vec![0; CARD as usize];
            for (n, word) in told.into_iter().enumerate() {
                card[0x30 + 4 * n..][..4].copy_from_slice(&u32::to_le_bytes(word));
            }
            memory.insert(at, card);
            seen.bodies.push((bones::BODY, Block { at, len: CARD as u32 }, 0));
        }
        Scene { memory, seen, eye }
    }

    fn drawn() -> Scene {
        let things = |n: usize| [root(n), held().then(&hand(SWINGS[n])).then(&root(n)), passer(n), scenery()];
        let [before, now] = [things(0), things(1)];
        Scene::of(VIEWS[0], eye(1), &from_fn::<_, 4, _>(|n| [now[n], before[n]])).with_hair().with_a_piece_alone()
    }

    fn with_hair(mut self) -> Scene {
        let mut hair = vec![0; strands::RECORD];
        let worn = [1, 0].map(|n| seen_as(&root(n), self.eye).rows());
        hair[strands::NOW..][..2 * objects::ROWS].copy_from_slice(&worn.concat());
        self.seen.strands.push((strands::NAME, Block { at: HAIR, len: hair.len() as u32 }, 0));
        self.memory.insert(HAIR, hair);
        self
    }

    fn with_a_piece_alone(mut self) -> Scene {
        let rows = |of: Motion| [&seen_as(&of, [0.0; 3]).axes()[..], &[0; objects::POSE - objects::ROWS]].concat();
        let pieces = [root(1), scenery()].map(rows).concat();
        self.seen.alone.push((instances::NOW, Block { at: ALONE, len: pieces.len() as u32 }, 0));
        self.memory.insert(ALONE, pieces);
        self
    }

    fn goes_on(&self, camera: &mut Camera, body: &NextBody) -> Shows {
        let mut out = Vec::new();
        let (found, shown) = view(&self.memory, &[], |image| {
            let found = follows(image, &self.seen, camera, &next(), body);
            let shown = objects::patches(image, &self.seen, 0.5, &camera.before_the_hand(), None, &mut out).expect("the cards are read");
            _ = bones::patches(image, &self.seen, 0.5, None, camera.body.as_ref(), &mut out);
            (found, shown)
        });
        Shows { found, shown, out }
    }

    fn is_drawn(&self, body: &NextBody) -> (Drawn, Vec<Patch>) {
        let (mut camera, mut out) = (camera(), Vec::new());
        let drawn = view(&self.memory, &[], |image| {
            let found = follows(image, &self.seen, &mut camera, &next(), body);
            let mut objects =
                objects::patches(image, &self.seen, 0.5, &camera, None, &mut out).expect("the cards are read");
            let strands = strands::patches(image, &self.seen, 0.5, &camera, None, 0, &mut out).expect("his hair");
            let instances = instances::Shown::default();
            let alone =
                instances::alone(image, &self.seen, &instances, (&objects, false), &mut out).expect("what is alone");
            out = joined(std::mem::take(&mut out));
            let bones = bones::patches(image, &self.seen, 0.5, None, camera.body.as_ref(), &mut out);
            let with_the_body = Seen { objects: objects.with_the_body(), strands, alone, ..Seen::default() };
            Drawn { camera, objects, instances, bones, blurs_less: false, body: Some(found), with_the_body }
        });
        (drawn, out)
    }

    fn told_of_after(&self, drawn: &Drawn) -> [Option<Vec<u8>>; 4] {
        from_fn(|card| {
            let now = self.pose(card, 0);
            let moved = drawn.objects.of(&now, Some(self.eye.map(|n| f64::from(-n as f32))))?;
            Some(moved.shown(&now, objects::STILL).bytes().to_vec())
        })
    }

    fn pose(&self, card: usize, before: u64) -> Pose {
        Pose::of(&self.memory[&(CARDS + card as u64 * CARD)][64 * before as usize..])
    }

    fn bone(&self, at: u32) -> [f32; 12] {
        let bytes = &self.memory[&ROOM][at as usize * BONE..][..BONE];
        from_fn(|n| f32::from_le_bytes(from_fn(|k| bytes[4 * n + k])))
    }
}

fn passer(n: usize) -> Motion {
    Motion { turn: round(2.0), push: [705.0, -297.0 - 0.04 * n as f64, 20.0] }
}

fn scenery() -> Motion {
    Motion { turn: round(1.0), push: [700.4, -299.0, 20.0] }
}

#[test]
fn a_hand_that_turns_the_camera_once_more_leaves_the_body_half_way_in_the_world() {
    let scene = Scene::drawn();
    let still = scene.goes_on(&mut camera(), &next_body(true));
    let mut turned = camera();
    turned.turns_by_hand([0.05, -0.02], [0.0; 3]);
    assert_ne!(turned.now, camera().now);
    let moved = scene.goes_on(&mut turned, &next_body(true));
    assert_eq!((moved.found.how, moved.shown.has_the_body(), still.out.is_empty()), (How::True, true, false));
    let told = |shows: &Shows| shows.out.iter().map(|patch| (patch.at, patch.now.clone())).collect::<Vec<_>>();
    assert_eq!(told(&moved), told(&still));

    let mut round = camera();
    round.turns_by_hand([0.05, -0.02], [0.4, -0.05, 2.7]);
    let beside = scene.goes_on(&mut round, &next_body(true));
    let goes = |shows: &Shows, card: usize| {
        let moved = shows.shown.of(&scene.pose(card, 0), Some(scene.eye.map(|n| f64::from(-n as f32))));
        moved.map(|moved| (moved.push, moved.with_the_body))
    };
    assert!(beside.found.how == How::True && beside.shown.has_the_body() && length(round.swung) > 0.03);
    let [body, held, ..] = [0, 1, 2].map(|card| {
        let [alone, with] = [&still, &beside].map(|shows| goes(shows, card).expect("it moves"));
        assert!(length(less(alone.0, with.0)) < 1e-6 && alone.1 == with.1, "card {card}: {alone:?} and {with:?}");
        with.1
    });
    assert!(body && held, "an eye that goes round him leaves him where he is in the world");
}

#[test]
fn a_camera_drawn_nearer_at_once_leaves_what_goes_with_it_where_it_goes() {
    let ahead = looks_to(&camera().now);
    let nearer = Camera { nears: 0.25, shift: from_fn(|n| camera().shift[n] + (0.25 * ahead[n]) as f32), ..camera() };
    let thing = |n: usize| {
        let push = Motion { turn: round(LOOKS[n]), push: eye(n) }.carries([0.3, 2.0, -0.5]);
        seen_as(&Motion { turn: round(LOOKS[n]), push }, eye(1))
    };
    let goes = |camera: &Camera| objects::Hand::of(camera).and_then(|hand| hand.holds(&thing(1), &thing(0), 0.5));
    let (alone, with) = (goes(&camera()).expect("it goes with the camera"), goes(&nearer).expect("it still does"));
    assert!(length(less(alone.0, with.0)) < 1e-6, "{:?} and not {:?}", with.0, alone.0);
}

#[test]
fn a_camera_drawn_nearer_at_once_leaves_the_body_where_it_goes() {
    let mut scene = Scene::drawn();
    let mut nearer = camera();
    let ahead = looks_to(&nearer.now);
    (nearer.nears, nearer.shift) = (0.25, from_fn(|n| nearer.shift[n] + (0.25 * ahead[n]) as f32));
    let from = from_fn(|n| eye_in_the_middle()[n] + 0.25 * ahead[n]);
    let Shows { found, shown, out } = scene.goes_on(&mut nearer, &next_body(true));
    assert_eq!((found.how, shown.has_the_body()), (How::True, true));
    apply(&mut scene.memory, &out);
    for (card, wanted, what) in [(0, root_in_the_middle(), "the body"), (3, scenery(), "the scenery")] {
        let apart = apart(&scene.pose(card, 0), &wanted, from);
        assert!(apart < CLOSE, "{what} is {apart} from where it is seen");
    }
}

#[test]
fn a_body_that_speeds_up_stands_half_way_between_two_images_as_its_camera_sees_it() {
    let mut scene = Scene::drawn();
    let Shows { found, shown, out } = scene.goes_on(&mut camera(), &next_body(true));
    assert_eq!((found.how, shown.has_the_body()), (How::True, true));
    apply(&mut scene.memory, &out);
    let root = root_in_the_middle();
    let from = eye_in_the_middle();
    let hand = hand(middle(SWINGS));
    let thing = held().then(&hand).then(&root);
    for (card, wanted, what) in [(0, root, "the body"), (1, thing, "what it holds"), (3, scenery(), "the scenery")] {
        let apart = apart(&scene.pose(card, 0), &wanted, from);
        assert!(apart < CLOSE, "{what} is {apart} from where it is seen");
    }
    let wanted = [Motion { turn: round(0.0), push: [0.0; 3] }, hand, head(middle(NODS))];
    for (at, wanted) in [NOW, NOW + 1, NOW + 8].into_iter().zip(wanted) {
        let gap = scene.bone(at).iter().zip(wanted.bone().0).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(gap < CLOSE as f32, "bone {at}: {gap}");
    }
    let places = [ROOM..ROOM + u64::from(MANY) * BONE as u64];
    assert!(out.iter().filter(|patch| places[0].contains(&patch.at)).all(Patch::stays));
}

fn on_what_he_holds(hand: &Motion, root: &Motion) -> lamps::Stance {
    let lamp = Motion { turn: round(0.3), push: [0.0, 0.2, 0.05] }.then(&held()).then(hand).then(root);
    let axis = |row: usize| from_fn(|n| (lamp.turn[n][row] / SIZE) as f32);
    lamps::Stance { place: lamp.push.map(|n| n as f32), aim: axis(0), across: axis(1) }
}

fn shines(n: usize) -> lamps::Stance {
    on_what_he_holds(&hand(SWINGS[n]), &root(n))
}

fn told_in(len: usize, words: &[(usize, &[f32])]) -> Vec<u8> {
    let mut entry = vec![0xA5; len];
    for &(at, words) in words {
        words.iter().zip(entry[at..].chunks_exact_mut(4)).for_each(|(word, to)| to.copy_from_slice(&word.to_le_bytes()));
    }
    entry
}

fn in_each_table(lamp: &lamps::Stance) -> [Vec<u8>; 5] {
    let camera = camera();
    let (aim, across): (&[f32], &[f32]) = (&lamp.aim, &lamp.across);
    let place: [f32; 3] = from_fn(|n| lamp.place[n] + camera.minus[n]);
    let deep = -(0..3).map(|n| place[n] * camera.from[n][2]).sum::<f32>();
    let [table, volume, light, traced] = OF_THE_LAMPS.map(|(.., len)| len);
    let corner = |[x, y]: [f32; 2]| {
        let at = [lamp.place[0] + 0.3 * x, lamp.place[1], lamp.place[2] + 0.3 * y];
        told_in(HALO / 4, &[(0, &at), (0x0C, &lamp.place)])
    };
    [
        told_in(table, &[(0, &lamp.place), (AIM, aim)]),
        told_in(volume, &[(0, &place), (AIM, aim), (ACROSS, across), (DEPTHS, &[deep - 4.0, deep + 4.0])]),
        told_in(light, &[(0, &place)]),
        told_in(traced, &[(0, &place), (camera::traced::REACH, &[16.0]), (AIM, aim), (ACROSS, across)]),
        [[-1.0, 1.0], [1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]].map(corner).concat(),
    ]
}

#[test]
fn a_lamp_he_holds_ends_where_he_does_when_his_pose_is_told_late() {
    let mut scene = Scene::drawn();
    let passes = |n: usize| lamps::Stance { place: passer(n).push.map(|n| n as f32), aim: [1.0, 0.0, 0.0], across: [0.0, 1.0, 0.0] };
    let each = [in_each_table(&shines(1)), in_each_table(&passes(1))];
    let blocks = OF_THE_LAMPS.map(|(name, at, _)| (name, at)).into_iter().chain([(0, HALOS_AT)]);
    let blocks: Vec<(u32, Block)> = blocks
        .enumerate()
        .map(|(n, (name, at))| {
            let bytes = [&each[0][n][..], &each[1][n]].concat();
            let block = Block { at, len: bytes.len() as u32 };
            scene.memory.insert(at, bytes);
            (name, block)
        })
        .collect();
    scene.seen.views.extend(blocks[..4].iter().map(|&(name, block)| (name, block, 0)));
    let taken = vec![
        TitleLamp { rank: 0, now: shines(1), before: shines(0) },
        TitleLamp { rank: 1, now: passes(1), before: passes(0) },
    ];
    let lamps = [Lamps { taken, halos: vec![blocks[4].1] }];
    let with_lamps = |(drawn, out): (&Drawn, Vec<Patch>)| {
        let (out, count) = view(&scene.memory, &[], |image| drawn.with_lamps(image, &scene.seen, &lamps, out, true));
        assert_eq!(count.map(|count| (count.lamps, count.traced, count.halos, count.on_him)), Some((2, 2, 2, 1)));
        out
    };
    let bodies = [body(0), body(1), body(1).standing_as(&Body { bones: Vec::new(), ..body(2) })];
    let guessed = NextBody { bodies: bodies.map(Arc::new), earlier: None, posed: false, applies: true };
    let (at_once, all) = scene.is_drawn(&next_body(true));
    let (mut drawn, first) = scene.is_drawn(&guessed);
    let [mut wanted, mut late] = [scene.memory.clone(), scene.memory.clone()];
    put(&mut wanted, with_lamps((&at_once, all)));
    put(&mut late, with_lamps((&drawn, first)));
    let his = |memory: &Memory, n: usize| memory[&blocks[n].1.at][..each[0][n].len()].to_vec();
    let others = |memory: &Memory, n: usize| memory[&blocks[n].1.at][each[0][n].len()..].to_vec();
    for n in 0..5 {
        assert!(his(&wanted, n) != his(&late, n), "table {n}: a guess is not where he goes");
        assert!(others(&wanted, n) == others(&late, n) && others(&late, n) != each[1][n], "table {n}: another's lamp goes on alone");
    }
    let next_body = next_body(true);
    let patches = view(&scene.memory, &[], |image| posed_again(image, &scene.seen, &mut drawn, None, (&next(), &next_body)));
    let patches = patches.expect("he is posed");
    let without = [Lamps { taken: lamps[0].taken[1..].to_vec(), halos: Vec::new() }];
    let alone = view(&scene.memory, &[], |image| drawn.with_his_lamps(image, &scene.seen, &without, patches.clone()));
    assert!(alone == (patches.clone(), 0), "nothing more is told where he holds none");
    let (patches, again) = view(&scene.memory, &[], |image| drawn.with_his_lamps(image, &scene.seen, &lamps, patches));
    assert_eq!(again, 1);
    assert!(patches.windows(2).all(|pair| pair[0].at + pair[0].now.len() as u64 <= pair[1].at), "each byte is given once");
    let another_s = |(n, (_, block)): (usize, &(u32, Block)), at: u64| {
        (block.at + each[0][n].len() as u64..block.at + u64::from(block.len)).contains(&at)
    };
    let of_another = |patch: &Patch| blocks.iter().enumerate().any(|block| another_s(block, patch.at));
    assert!(!patches.iter().any(of_another), "his alone is told again");
    put(&mut late, patches);
    assert!(wanted == late, "his lamp shines as if his pose had been known at once");
}

#[test]
fn a_lamp_on_what_he_holds_goes_with_the_bone_that_holds_it() {
    let mut scene = Scene::drawn();
    scene.memory.insert(LAMPS_AT, told_in(CARD as usize, &[(0, &shines(1).place), (AIM, &shines(1).aim)]));
    scene.seen.views.push((lamps::TABLE, Block { at: LAMPS_AT, len: CARD as u32 }, 0));
    let lamps = [Lamps { taken: vec![TitleLamp { rank: 0, now: shines(1), before: shines(0) }], halos: Vec::new() }];
    let wanted = on_what_he_holds(&hand(middle(SWINGS)), &root_in_the_middle());
    let off = |applies: bool, as_held: bool| {
        let (drawn, out) = scene.is_drawn(&next_body(applies));
        let (out, count) = view(&scene.memory, &[], |image| drawn.with_lamps(image, &scene.seen, &lamps, out, as_held));
        let mut memory = scene.memory.clone();
        put(&mut memory, out);
        let row = |at: usize| -> Vector {
            from_fn(|n| f32::from_le_bytes(from_fn(|k| memory[&LAMPS_AT][at + 4 * n + k])).into())
        };
        let apart = [(0, wanted.place), (AIM, wanted.aim)].map(|(at, wanted)| length(less(row(at), wanted.map(f64::from))));
        (apart, count.map(|count| (count.lamps, count.turned, count.on_him)))
    };
    let (with_him, count) = off(true, true);
    assert_eq!(count, Some((1, 0, 1)));
    assert!(with_him.iter().all(|off| *off < CLOSE), "{with_him:?}");
    let (as_it_went, count) = off(true, false);
    assert_eq!(count, Some((1, 0, 1)), "it is counted without the switch too");
    assert!(as_it_went.iter().all(|off| *off > 0.05), "on by its own last step: {as_it_went:?}");
    assert_eq!([off(false, true), off(false, false)].map(|(_, count)| count), [Some((1, 0, 0)); 2], "no body is told");
}

fn put(memory: &mut Memory, patches: Vec<Patch>) {
    for Patch { at, now, .. } in patches {
        for (at, byte) in (at..).zip(now.to_vec()) {
            let (from, bytes) = memory.range_mut(..=at).next_back().expect("a block that is there");
            bytes[(at - from) as usize] = byte;
        }
    }
}

#[test]
fn a_pose_told_once_its_image_is_placed_ends_as_one_told_before() {
    let scene = Scene::drawn();
    let bodies = [body(0), body(1), body(1).standing_as(&Body { bones: Vec::new(), ..body(2) })];
    let guessed = NextBody { bodies: bodies.map(Arc::new), earlier: None, posed: false, applies: true };
    let (at_once, all) = scene.is_drawn(&next_body(true));
    let (mut drawn, first) = scene.is_drawn(&guessed);
    let [mut wanted, mut late] = [scene.memory.clone(), scene.memory.clone()];
    put(&mut wanted, all);
    put(&mut late, first);
    assert!(wanted != late, "a guess is not where he goes");
    let again = |drawn: &mut Drawn, body: &NextBody| {
        view(&scene.memory, &[], |image| posed_again(image, &scene.seen, drawn, None, (&next(), body)))
    };
    assert!(again(&mut drawn, &guessed).is_none(), "nothing more is known of him");
    let patches = again(&mut drawn, &next_body(true)).expect("he is posed");
    let cards = patches.iter().filter(|patch| (CARDS..BODIES).contains(&patch.at));
    let cards: Vec<(u64, usize)> = cards.map(|patch| (patch.at, patch.now.len())).collect();
    assert_eq!(cards, [(CARDS, 2 * CARD as usize)], "his own body and what he holds, and nothing around him");
    let beside: Vec<u64> = patches.iter().map(|patch| patch.at).filter(|at| (HAIR..ROOM).contains(at)).collect();
    assert_eq!(beside, [HAIR + strands::NOW as u64, ALONE], "his hair, and the piece of him that is drawn alone");
    put(&mut late, patches);
    assert!(wanted == late, "all of him stands as if his pose had been known at once");
    assert_eq!(
        scene.told_of_after(&drawn),
        scene.told_of_after(&at_once),
        "the image after is told of where he was seen"
    );
    assert_eq!((drawn.body, drawn.bones == at_once.bones), (at_once.body, true));
    assert!(again(&mut drawn, &next_body(true)).is_none(), "he is posed once");
}

#[test]
fn a_pose_told_late_leaves_the_image_as_it_is_when_it_is_not_his() {
    let scene = Scene::drawn();
    let bodies = [body(0), body(1), body(1).standing_as(&Body { bones: Vec::new(), ..body(2) })];
    let guessed = NextBody { bodies: bodies.map(Arc::new), earlier: None, posed: false, applies: true };
    let (mut drawn, _) = scene.is_drawn(&guessed);
    let other = Body { bones: body(2).bones[..3].to_vec(), ..body(2) };
    let other = NextBody { bodies: [body(0), body(1), other].map(Arc::new), earlier: None, posed: true, applies: true };
    let (before, told) = (drawn.body, scene.told_of_after(&drawn));
    assert!(
        view(&scene.memory, &[], |image| posed_again(image, &scene.seen, &mut drawn, None, (&next(), &other)))
            .is_none()
    );
    assert_eq!((drawn.body, scene.told_of_after(&drawn), drawn.camera.body.is_some()), (before, told, true));
}

#[test]
fn a_body_whose_pose_comes_too_late_goes_to_its_true_place_with_the_pose_it_would_have() {
    let mut scene = Scene::drawn();
    let bodies = [body(0), body(1), body(1).standing_as(&Body { bones: Vec::new(), ..body(2) })];
    let next = NextBody { bodies: bodies.map(Arc::new), earlier: None, posed: false, applies: true };
    let Shows { found, shown, out } = scene.goes_on(&mut camera(), &next);
    assert_eq!((found.how, shown.has_the_body(), found.points), (How::Placed, true, None));
    apply(&mut scene.memory, &out);
    let (root, from) = (root_in_the_middle(), eye_in_the_middle());
    let onward = |n: usize| {
        let mut bones = [Bone(body(1).bones[n])];
        bones::go_on(&mut bones, &[Bone(body(0).bones[n])], 0.5);
        Motion::of(&bones[0])
    };
    let hand = onward(3);
    let thing = held().then(&hand).then(&root);
    for (card, wanted, what) in [(0, root, "the body"), (1, thing, "what it holds"), (3, scenery(), "the scenery")] {
        let apart = apart(&scene.pose(card, 0), &wanted, from);
        assert!(apart < CLOSE, "{what} is {apart} from where it is seen");
    }
    for (at, wanted) in [(NOW + 1, onward(1)), (NOW + 8, onward(2))] {
        let gap = scene.bone(at).iter().zip(wanted.bone().0).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(gap < CLOSE as f32, "bone {at}: {gap}");
    }
}

#[test]
fn a_head_that_nods_is_guessed_closer_from_two_steps_than_from_one() {
    let mut off = [0.0; 2];
    for first in 0..12 {
        let at = |n: f64| head(0.05 * (0.4 * (f64::from(first) + n)).sin()).bone();
        let bodies = [0.0, 1.0, 2.0].map(|n| Body { bones: vec![at(n).0], ..Body::default() });
        let half = Bone(from_fn(|n| (at(2.0).0[n] + at(3.0).0[n]) / 2.0));
        let top = |bone: &Bone| Motion::of(bone).carries(TOP);
        let heads = heads_ahead(bodies.each_ref(), 0.5);
        off = from_fn(|n| off[n] + length(less(top(&heads[n]), top(&half))) / 12.0);
    }
    assert!(off[0] > 5e-4 && off[1] < 0.5 * off[0], "{off:?}");
}

#[test]
fn both_guesses_of_the_head_are_measured_where_he_truly_goes() {
    let next = NextBody { earlier: Some(Arc::new(Body { drawn: 639, ..body(0) })), ..next_body(true) };
    let [straight, bent] = Scene::drawn().goes_on(&mut camera(), &next).found.in_place.expect("they are measured");
    assert!(straight > 5.0 && bent > 5.0 && (straight - bent).abs() > 0.1, "{straight} {bent}");
    let missing = NextBody { earlier: Some(Arc::new(body(0))), ..next_body(true) };
    assert_eq!(Scene::drawn().goes_on(&mut camera(), &missing).found.in_place, None);
}

#[test]
fn what_was_guessed_is_elsewhere() {
    let mut scene = Scene::drawn();
    let Shows { found, shown, out } = scene.goes_on(&mut camera(), &next_body(false));
    assert_eq!((found.how, shown.has_the_body()), (How::TurnedOff, false));
    let [hips, head] = found.points.expect("the guess is measured");
    apply(&mut scene.memory, &out);
    let from = eye_in_the_middle();
    let off = apart(&scene.pose(0, 0), &root_in_the_middle(), from);
    assert!(off > 0.05, "{off}");
    assert!(hips > 20.0 && head > 20.0, "{hips} {head}");
}

#[test]
fn the_step_is_not_counted_twice_in_the_next_image() {
    let Shows { shown, .. } = Scene::drawn().goes_on(&mut camera(), &next_body(true));
    let things = |n: usize| [root(n), held().then(&hand(SWINGS[n])).then(&root(n)), passer(n), scenery()];
    let [before, now] = [things(1), things(2)];
    let mut after = Scene::of(VIEWS[1], eye(2), &from_fn::<_, 4, _>(|n| [now[n], before[n]]));
    let camera = Camera { blocks: FromIterator::from_iter([VIEWS[1]]), ..Camera::default() };
    let mut out = Vec::new();
    view(&after.memory, &[], |image| objects::before(image, &after.seen, &camera, &shown, None, &mut out))
        .expect("the cards are read");
    apply(&mut after.memory, &out);
    let half = root_in_the_middle();
    let thing = held().then(&hand(middle(SWINGS))).then(&half);
    for (card, was, now, what) in [(0, half, root(2), "the body"), (1, thing, now[1], "what it holds")] {
        let [was, now] = [(1, was), (0, now)].map(|(n, wanted)| apart(&after.pose(card, n), &wanted, after.eye));
        assert!(was < CLOSE && now < CLOSE, "{what} was {was} and is {now} from where it stands");
    }
}

#[test]
fn one_doubt_and_the_whole_body_is_guessed() {
    let mut shaken = Scene::drawn();
    let at = (NOW + 1) as usize * BONE + 12;
    shaken.memory.get_mut(&ROOM).unwrap()[at..at + 4].copy_from_slice(&0.5f32.to_le_bytes());
    let changed = |change: &dyn Fn(&mut Body)| {
        let mut body = next_body(true);
        change(Arc::make_mut(&mut body.bodies[2]));
        body
    };
    let not_drawn = changed(&|body| body.drawn += 1);
    let other_bones = changed(&|body| body.groups[0][1] = 1);
    let leapt = changed(&|body| body.place[0] += 5.0);
    let another = changed(&|body| body.who = 8);
    let broken = changed(&|body| body.bones[1][3] = f32::NAN);
    let late = Camera { goes: Goes::AsItWent, ..camera() };
    for (scene, mut camera, body, how) in [
        (shaken, camera(), next_body(true), How::Changed),
        (Scene::drawn(), camera(), not_drawn, How::Undrawn),
        (Scene::drawn(), camera(), other_bones, How::Undrawn),
        (Scene::drawn(), camera(), leapt, How::Leaps),
        (Scene::drawn(), camera(), another, How::Undrawn),
        (Scene::drawn(), camera(), broken, How::Unread),
        (Scene::drawn(), late, next_body(true), How::Leaps),
    ] {
        let Shows { found, shown, .. } = scene.goes_on(&mut camera, &body);
        assert_eq!(found.how, how);
        assert!(camera.body.is_none() && !shown.has_the_body());
    }
    let mut elsewhere = Scene::drawn();
    elsewhere.seen.objects.remove(0);
    let Shows { shown, .. } = elsewhere.goes_on(&mut camera(), &next_body(true));
    assert!(!shown.has_the_body());
}

fn named_in(order: [usize; 3], mut body: Body) -> Body {
    let bones = body.bones.clone();
    order.iter().enumerate().for_each(|(n, &from)| body.bones[n] = bones[from]);
    Body { names: order.map(|n| [48, 5, 13][n]).to_vec(), ..body }
}

fn dressed_as(orders: [[usize; 3]; 3], posed: bool) -> NextBody {
    let bodies = [0, 1, 2].map(|n| Arc::new(named_in(orders[n], body(n))));
    NextBody { bodies, earlier: None, posed, applies: true }
}

#[test]
fn bones_that_come_in_another_order_are_found_by_their_names() {
    const AS_IT_WAS: [usize; 3] = [0, 1, 2];
    const CHANGED: [usize; 3] = [2, 0, 1];
    let scene = Scene::drawn();
    let shows = |body: &NextBody| scene.goes_on(&mut camera(), body);
    let wanted = shows(&dressed_as([AS_IT_WAS; 3], true));
    let found = shows(&dressed_as([AS_IT_WAS, AS_IT_WAS, CHANGED], true));
    assert_eq!((wanted.found.how, wanted.found.renumbered), (How::True, false));
    assert_eq!((found.found.how, found.found.renumbered), (How::True, true));
    assert!(found.out == wanted.out, "two pieces of what he wears change places, and no bone of his does");
    let mut by_number = dressed_as([AS_IT_WAS, AS_IT_WAS, CHANGED], true);
    by_number.bodies.iter_mut().for_each(|body| Arc::make_mut(body).names.clear());
    assert!(shows(&by_number).out != wanted.out, "by their number they would be torn");
    let changed_before = shows(&dressed_as([CHANGED, AS_IT_WAS, AS_IT_WAS], true));
    assert!(changed_before.out == wanted.out && !changed_before.found.renumbered);
    let in_order = |orders: [[usize; 3]; 3]| {
        let mut camera = camera();
        scene.goes_on(&mut camera, &dressed_as(orders, true));
        camera.body.as_ref().map(Follow::keeps_the_order)
    };
    let told = [[AS_IT_WAS; 3], [AS_IT_WAS, AS_IT_WAS, CHANGED], [CHANGED, AS_IT_WAS, AS_IT_WAS]].map(in_order);
    assert_eq!(told, [Some(true), Some(true), Some(false)], "whether his last step can be told bone by bone");
    let [guessed, guessed_after] =
        [AS_IT_WAS, CHANGED].map(|before| shows(&dressed_as([before, AS_IT_WAS, AS_IT_WAS], false)));
    assert_eq!((guessed.found.how, guessed_after.found.how), (How::Placed, How::Placed));
    assert!(guessed.out == guessed_after.out && guessed.out != wanted.out);
}

#[test]
fn an_outfit_whose_pieces_change_places_is_not_torn() {
    const PIECES: [[u16; 2]; 4] = [[0, 206], [206, 27], [233, 163], [396, 94]];
    let bone = |name: u16, step: f64| {
        let at = f64::from(name);
        about([0.2 * (0.7 * at).sin(), 0.1 * (1.3 * at).cos(), 0.003 * at], nod(0.004 * at + 0.02 * step)).bone().0
    };
    let worn = |order: [usize; 4], step: f64| {
        let names: Vec<u16> = order.into_iter().flat_map(|n| PIECES[n][0]..PIECES[n][0] + PIECES[n][1]).collect();
        let bones = names.iter().map(|&name| bone(name, step)).chain([bone(500, step)]).collect();
        Body { bones, names, ..Body::default() }
    };
    let far = |one: &[Bone], other: &[Bone]| {
        let apart = one.iter().zip(other).map(|(one, other)| one.since(other).squares()[1].sqrt());
        apart.fold(0.0, f32::max)
    };
    let (now, same, other) = (worn([0, 1, 2, 3], 0.0), worn([0, 1, 2, 3], 1.0), worn([0, 1, 3, 2], 1.0));
    assert_eq!((now.bones.len(), other.names[233], other.names[327]), (491, 396, 233));
    let wanted = half_way(&now.bones, &same.bones);
    let found = half_way(&now.bones, &other.numbered_as(&now).unwrap());
    assert!(far(&found, &wanted) == 0.0 && far(&found, &bones_of(&now.bones)) < 0.05);
    assert!(far(&half_way(&now.bones, &other.bones), &wanted) > 0.1, "by their number his sleeves stand between two others");
}

#[test]
fn a_body_with_a_bone_without_its_name_keeps_the_pose_it_would_have() {
    let scene = Scene::drawn();
    let shows = |body: &NextBody| scene.goes_on(&mut camera(), body);
    let mut other = dressed_as([[0, 1, 2]; 3], true);
    Arc::make_mut(&mut other.bodies[2]).names[1] = 6;
    let [found, guessed] = [&other, &dressed_as([[0, 1, 2]; 3], false)].map(shows);
    assert_eq!((found.found.how, found.found.renumbered, found.found.points), (How::Unnamed, true, None));
    assert!(found.out == guessed.out, "he goes to his place, and what he wears and holds goes with him");
    let (mut drawn, _) = scene.is_drawn(&dressed_as([[0, 1, 2]; 3], false));
    let again = view(&scene.memory, &[], |image| posed_again(image, &scene.seen, &mut drawn, None, (&next(), &other)));
    assert!(again.is_none() && drawn.camera.body.is_some(), "told late, it changes nothing");
    let mut before = dressed_as([[0, 1, 2]; 3], false);
    Arc::make_mut(&mut before.bodies[0]).names[1] = 6;
    let mut stays = scene.memory.clone();
    put(&mut stays, shows(&before).out);
    let at = (ROOM + u64::from(NOW + 1) * BONE as u64, BONE);
    let bone = |memory: &Memory| {
        let (from, bytes) = memory.range(..=at.0).next_back().unwrap();
        bytes[(at.0 - from) as usize..][..at.1].to_vec()
    };
    assert_eq!(bone(&stays), bone(&scene.memory), "with nothing to go on from, his bones stay");
}

#[test]
fn he_is_found_at_whatever_size_he_was_told() {
    for by in [1.0, 1.0 / SIZE as f32, 1.1] {
        let mut told = next_body(true);
        told.bodies.iter_mut().for_each(|body| Arc::make_mut(body).axes.as_flattened_mut().iter_mut().for_each(|n| *n *= by));
        let mut scene = Scene::drawn();
        let Shows { found, shown, out } = scene.goes_on(&mut camera(), &told);
        assert_eq!((found.how, shown.has_the_body(), shown.nearest_to_the_body()), (How::True, true, None), "{by}");
        apply(&mut scene.memory, &out);
        let off = apart(&scene.pose(0, 0), &root_in_the_middle(), eye_in_the_middle());
        assert!(off < CLOSE, "{off} at {by}");
    }
}

#[test]
fn both_places_are_told_when_nothing_stands_where_he_was_told() {
    let mut told = next_body(true);
    told.bodies.iter_mut().for_each(|body| Arc::make_mut(body).place[2] += 0.25);
    let Shows { shown, .. } = Scene::drawn().goes_on(&mut camera(), &told);
    let near = shown.nearest_to_the_body().expect("the nearest");
    let stands = less(PLACES[1], eye(1));
    assert!(!shown.has_the_body() && near.cards == [4, 4] && near.turned < 1e-6, "{near:?}");
    assert!(length(less(near.found, stands)) < CLOSE, "{near:?} {stands:?}");
    assert!((length(less(near.told, near.found)) - 0.25).abs() < CLOSE, "{near:?}");
    assert!(near.sizes.iter().all(|size| (size - SIZE).abs() < 1e-6), "{near:?}");
}

#[test]
fn what_he_stands_on_goes_on_by_itself() {
    let under = Motion { turn: round(1.1), push: [0.0, 0.0, -0.2] };
    let cards = |n: usize| [root(n), under.then(&root(n))];
    let [before, now] = [cards(0), cards(1)];
    let scene = Scene::of(VIEWS[0], eye(1), &from_fn::<_, 2, _>(|n| [now[n], before[n]]));
    let placed = |applies: bool| {
        let mut scene = Scene::of(VIEWS[0], eye(1), &from_fn::<_, 2, _>(|n| [now[n], before[n]]));
        let Shows { found, out, .. } = scene.goes_on(&mut camera(), &next_body(applies));
        assert_eq!(found.how, if applies { How::True } else { How::TurnedOff });
        apply(&mut scene.memory, &out);
        [scene.pose(0, 0), scene.pose(1, 0)]
    };
    let ([with, floor], [without, plain]) = (placed(true), placed(false));
    assert!(!with.same(&without) && floor.same(&plain));
    assert!(!floor.same(&scene.pose(1, 0)), "it does go on");
}

#[test]
fn hair_is_told_how_each_limb_it_may_grow_on_goes() {
    let mut camera = camera();
    let mut scene = Scene::drawn();
    scene.goes_on(&mut camera, &next_body(true));
    let of_another = seen_as(&passer(1), scene.eye).rows();
    let record = scene.memory.get_mut(&HAIR).unwrap();
    record.extend(vec![0; strands::RECORD]);
    record[strands::RECORD + strands::NOW..][..objects::ROWS].copy_from_slice(&of_another);
    let groups = [0, 1].map(points::tests::worn_as);
    let len = groups[0].len() as u32;
    scene.memory.insert(GROWN, groups.concat());
    let told = |body: Option<&Follow>| {
        [0, 1].map(|group| {
            let held = [Block { at: GROWN + u64::from(group * len), len }, Block { at: 0x9000, len: 0x1000 }];
            let worn = Block { at: HAIR, len: 2 * strands::RECORD as u32 };
            let seen = Seen { grown: vec![(held, Some(worn))], ..Seen::default() };
            view(&scene.memory, &[], |image| points::grown(image, &seen, 0.5, body))
        })
    };
    let worn = |all: &[points::Grown; 2]| all.each_ref().map(|grown| (grown.points[0].worn, grown.limbs.len()));
    assert_eq!(worn(&told(None)), [(false, 0); 2]);
    let all = told(camera.body.as_ref());
    assert_eq!(worn(&all), [(true, 2), (false, 0)], "another's hair goes on by itself");
    let goes = |rows: &[[f32; 4]; 3], at: Vector| -> Vector {
        let rows = rows.map(|row| row.map(f64::from));
        from_fn(|n| at[n] + dot([rows[n][0], rows[n][1], rows[n][2]], at) + rows[n][3])
    };
    let limbs: [(fn(f64) -> Motion, [f64; 3], Vector); 2] = [(hand, SWINGS, SHOULDER), (head, NODS, NECK)];
    for (limb, (goes_by, angles, joint)) in all[0].limbs.iter().zip(limbs) {
        for lock in [[0.0, 0.1, 0.25], [0.1, -0.05, -0.1]] {
            let at: Vector = from_fn(|n| joint[n] + lock[n]);
            let [was, now, wanted] = [angles[0], angles[1], middle(angles)].map(|angle| goes_by(angle).carries(at));
            assert!(length(less(goes(&limb.half, now), wanted)) < 1e-5 && length(less(goes(&limb.back, now), was)) < 1e-5);
        }
        let there = goes_by(angles[1]).carries(joint).map(|n| n as f32);
        assert!([limb.from, limb.to] == [there; 2], "{limb:?} {there:?}");
    }
}

#[test]
fn a_limb_without_its_bones_is_not_believed() {
    let mut scene = next_body(true);
    Arc::make_mut(&mut scene.bodies[1]).limbs[0].joints = [0, 2];
    assert_eq!(Scene::drawn().goes_on(&mut camera(), &scene).found.how, How::Unread);
}
