// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod next;

use std::cell::Cell;

use super::super::Block;
use super::super::bones::{Motion, Part};
use super::*;
use crate::device::primitive::{decode_half, encode_half};

const RINGS: [u64; 3] = [0x1000_0000, 0x1028_0000, 0x1050_0000];
const CARDS: u64 = 0x2000_0000;
const POSES: u64 = 0x3000_0000;
const FIRST: u32 = 78;
const MANY: usize = 66;
const AHEAD: f32 = 0.5;
const STANDS: u64 = 0x40;
const HIP: [f64; 3] = [0.1, -0.05, 0.95];

thread_local! {
    static HERE: [Cell<u64>; SUMS_KEPT] = const { [const { Cell::new(0) }; SUMS_KEPT] };
}

pub(super) fn counts(of: usize, many: u64) {
    HERE.with(|here| here[of].update(|sum| sum + many));
}

fn counted(work: impl FnOnce()) -> [u64; SUMS_KEPT] {
    let sums = || HERE.with(|here| here.each_ref().map(Cell::get));
    let before = sums();
    work();
    let after = sums();
    from_fn(|n| after[n] - before[n])
}

fn about(joint: [f64; 3], axis: [f64; 3], degrees: f64, slides: [f64; 3]) -> Bone {
    let size = axis.iter().map(|n| n * n).sum::<f64>().sqrt();
    let [x, y, z] = axis.map(|n| n / size);
    let (s, c) = degrees.to_radians().sin_cos();
    let k = 1.0 - c;
    let turn = [
        [c + x * x * k, x * y * k - z * s, x * z * k + y * s],
        [x * y * k + z * s, c + y * y * k, y * z * k - x * s],
        [x * z * k - y * s, y * z * k + x * s, c + z * z * k],
    ];
    let push = |row: usize| joint[row] + slides[row] - (0..3).map(|n| turn[row][n] * joint[n]).sum::<f64>();
    Bone(from_fn(|n| if n % 4 == 3 { push(n / 4) } else { turn[n / 4][n % 4] } as f32))
}

fn apart(one: &Bone, other: &Bone) -> f32 {
    one.0.iter().zip(&other.0).map(|(one, other)| (one - other).abs()).fold(0.0, f32::max)
}

fn bone_of(node: &Node) -> Option<Bone> {
    Pose::of(&[*node]).map(|pose| pose.bones()[0])
}

fn node(bone: &Bone) -> Node {
    let Rigid([x, y, z, w, a, b, c, d]) = Rigid::of(bone).expect("a turn and a push");
    [(x, a), (y, b), (z, c), (w, d)].map(|(turn, push)| u32::from(encode_half(turn)) | u32::from(encode_half(push)) << 16)
}

fn halves(node: &Node, from: u32) -> [f32; 4] {
    node.map(|word| decode_half((word >> from) as u16))
}

fn onward(now: &Bone, half: &Bone) -> Motion {
    Motion::of(now).undone().expect("not flat").then(&Motion::of(half))
}

fn hangs(t: f64) -> Vec<Bone> {
    let of_one = |n: usize| {
        let part = n as f64 / MANY as f64;
        about(HIP, [0.1 * part, 1.0, 0.0], (14.0 - 6.0 * part) * t, [0.0, 0.0, 0.004 * part * t])
    };
    (0..MANY).map(of_one).collect()
}

#[derive(Clone)]
struct Title {
    rings: [Vec<Node>; 3],
    cards: Vec<[u32; 16]>,
    of: Vec<u64>,
    seen: [usize; 2],
    lost: Option<u64>,
    away: Vec<f32>,
    at_most: usize,
}

fn card(first: u32, many: u32) -> [u32; 16] {
    let mut card = [0; 16];
    card[..4].fill(u32::MAX);
    (card[0], card[4], card[8], card[12]) = (first, 1.0f32.to_bits(), 72, many);
    card
}

impl Title {
    fn new() -> Title {
        let rings = from_fn(|_| vec![[0; 4]; 400]);
        Title {
            rings,
            cards: vec![card(FIRST, MANY as u32)],
            of: vec![POSES],
            seen: [0, 2],
            lost: None,
            away: vec![0.0],
            at_most: usize::MAX,
        }
    }

    fn poses(&mut self, image: usize, bones: &[Bone]) {
        self.seen = [image % 3, (image + 2) % 3];
        let nodes: Vec<Node> = bones.iter().map(node).collect();
        self.rings[image % 3][FIRST as usize..][..nodes.len()].copy_from_slice(&nodes);
    }

    fn told(&self) -> Seen {
        let [now, before] = self.seen.map(|n| RINGS[n]);
        let worn = |n: usize| cloth_of(CARDS + 64 * n as u64, now, self.of[n % self.of.len()]);
        Seen { cloth: (0..self.cards.len()).map(worn).collect(), rings: vec![([now, before], 1)], ..Seen::default() }
    }

    fn read<T>(&self, of: impl FnOnce(&Image<'_>) -> T) -> T {
        let read_one = |at: u64, into: &mut [u8]| {
            if let Some(n) = RINGS.iter().position(|&ring| (ring..ring + RING).contains(&at)) {
                let nodes = &self.rings[n][(at - RINGS[n]) as usize / NODE..][..into.len() / NODE];
                into.copy_from_slice(&bytes_of(nodes));
                return self.lost != Some(at);
            }
            let words: Vec<u32> = if at >= POSES {
                let away = self.away.get(((at - POSES) / STANDS) as usize).copied().unwrap_or(0.0);
                let word = |n: u32| match n {
                    14 if away != 0.0 => away.to_bits(),
                    _ if n % 5 == 0 => 1.0f32.to_bits(),
                    _ => (at - POSES) as u32,
                };
                (0..16).map(word).collect()
            } else {
                self.cards[(at - CARDS) as usize / 64].to_vec()
            };
            into.iter_mut().zip(words.into_iter().flat_map(u32::to_le_bytes)).for_each(|(to, from)| *to = from);
            self.lost != Some(at)
        };
        let read_all = |asked: &[(u64, usize)], mut into: &mut [u8]| {
            asked.iter().all(|&(at, len)| {
                let (part, rest) = std::mem::take(&mut into).split_at_mut(len);
                into = rest;
                read_one(at, part)
            })
        };
        of(&Image { tables: &[], blocks: &[], read_tables: &|_, _| false, read_all: &read_all, lends: None })
    }

    fn goes_on(&self, known: Option<&Steps>, worn_by: &[Whose]) -> (Vec<Patch>, Steps) {
        let (mut out, still) = (Vec::new(), [whose(self.of[0], None)]);
        let whose = Some(if worn_by.is_empty() { &still } else { worn_by });
        let people = People { whose, follows: None, minus: Some([0.0; 3]), nodes_at_most: Some(self.at_most), ..People::default() };
        let steps = self.read(|image| patches(image, &self.told(), AHEAD, known, people, &mut out));
        assert!(out.iter().all(Patch::stays), "nothing is to be put back");
        (out, steps)
    }
}

fn cloth_of(card: u64, nodes: u64, of: u64) -> Worn {
    Worn { card, nodes, of }
}

fn nodes_in(bytes: &[u8]) -> Vec<Bone> {
    let word = |bytes: &[u8]| u32::from_le_bytes(from_fn(|n| bytes[n]));
    bytes.chunks_exact(NODE).map(|node| bone_of(&from_fn(|n| word(&node[4 * n..]))).expect("a turn and a push")).collect()
}

fn after(images: usize) -> (Title, Steps) {
    let (mut title, mut known) = (Title::new(), None);
    for image in 0..images {
        title.poses(image, &hangs(image as f64));
        known = Some(title.goes_on(known.as_ref(), &[]).1);
    }
    (title, known.expect("an image"))
}

fn whose(of: u64, goes: Option<bool>) -> Whose {
    Whose { of, stands: None, first: 1, goes, part: None }
}

fn posed_from(nodes: Arc<[Node]>, [was, now]: [&Pose; 2], beside: Vec<Eight>, hung: Hung) -> Posed {
    let sheet = Sheet { ring: RINGS[0], first: FIRST, many: nodes.len() as u32, holds: 0, of: POSES };
    let (now, was, beside, hung) = (now.clone(), was.clone(), OnceCell::from(beside), OnceCell::from(hung));
    let (mark, holds, wearers, kept, as_next) = (None, None, Vec::new(), Kept::default(), Cell::new(false));
    let [was_read, owed, learns] = [const { Cell::new(false) }; 3];
    Posed { sheet, mark, nodes, holds, now, was, wearers, kept, hung, beside, alone: AHEAD, as_next, was_read, owed, learns }
}

fn people_of(whose: &[Whose]) -> People<'_> {
    People { whose: Some(whose), ..People::default() }
}

#[test]
fn a_node_comes_back_as_it_was_told() {
    let mut worst = 0.0f32;
    for n in 0..2_000 {
        let n = f64::from(n);
        let axis = [(n * 0.7).sin(), (n * 1.3).cos(), (n * 0.31).sin() + 0.01];
        let bone = about([0.4, -0.3, 1.1], axis, (n * 7.7) % 360.0, [(n * 0.11).sin(), 0.2, -0.1]);
        let told = node(&bone);
        worst = worst.max(apart(&bone_of(&told).expect("a turn"), &bone));
        let other_way = told.map(|word| word ^ 0x8000_8000);
        assert!(apart(&bone_of(&other_way).expect("a turn"), &bone) < 6e-3, "the same turn told the other way round");
    }
    assert!(worst < 6e-3, "{worst}");
    assert_eq!(bone_of(&[0; 4]), None, "no turn at all");
    assert_eq!(bone_of(&[0x7C00, 0, 0, 0x3C00]), None);
    assert_eq!(bone_of(&[0x7C00_0000, 0, 0, 0x3C00]), None);
}

#[test]
fn nodes_go_on_by_their_turn_as_bones_do() {
    const AT_ONCE: usize = 13;
    const LEAP: [usize; 2] = [4, 11];
    let stepping = |n: usize, t: f64| {
        let (of, n) = (n, n as f64);
        let axis = [(n * 0.7).sin(), (n * 1.3).cos(), (n * 0.31).sin() + 0.01];
        let turned = (n * 7.7) % 360.0 + 30.0 * (n * 0.17).sin() * t;
        let told = node(&about([0.4, -0.3, 1.1], axis, turned, [0.3 * (n * 0.11).sin() * t, 0.2 * t, 0.0]));
        if of % 5 == 0 && t > 0.0 { told.map(|word| word ^ 0x8000_8000) } else { told }
    };
    let (mut worst, mut least) = ([0.0f32; 3], f32::INFINITY);
    for sheet in 0..240 {
        let ahead = [0.5, 0.35, 0.8][sheet % 3];
        let [was, now]: [Vec<Node>; 2] = [0.0, 1.0].map(|t| (0..AT_ONCE).map(|n| stepping(sheet * AT_ONCE + n, t)).collect());
        let [before, pose] = [&was, &now].map(|nodes| Pose::of(nodes).expect("turns"));
        let (next, steps) = (pose.further(&before, ahead, &now, &LEAP), pose.steps_since(&before));
        assert_eq!((next.len(), steps.len()), (AT_ONCE, AT_ONCE));
        let [from, to] = [&before, &pose].map(Pose::bones);
        for n in 0..AT_ONCE {
            let squares = to[n].since(&from[n]).squares();
            let step = squares.iter().sum::<f32>();
            worst[2] = worst[2].max((steps[n] - step).abs() / step.max(1e-3));
            if LEAP.contains(&n) {
                let off = |other: usize| from[n].since(&from[other]).squares().iter().sum::<f32>();
                let others = (0..AT_ONCE).filter(|other| !LEAP.contains(other));
                let nearest = others.min_by(|&one, &other| off(one).total_cmp(&off(other))).expect("eleven others");
                let taken_along = onward(&to[nearest], &bone_of(&next[nearest]).expect("a turn"));
                let there = Motion::of(&to[n]).then(&taken_along).bone();
                assert!(apart(&bone_of(&next[n]).expect("a turn"), &there) < 1e-2, "it is taken along by the one nearest to it");
                continue;
            }
            let bone = to[n].further(&from[n], ahead).expect("not too far");
            let taken_as_straight = usize::from(squares[0] <= 3.0 * bones::STRAIGHT);
            worst[taken_as_straight] = worst[taken_as_straight].max(apart(&bone_of(&next[n]).expect("a turn"), &bone));
            least = least.min(halves(&next[n], 0).iter().zip(halves(&now[n], 0)).map(|(one, other)| one * other).sum::<f32>());
        }
    }
    println!("== by its turn against by a bone, by a screw, taken as straight, and how far it went: {worst:?}");
    assert!(worst[0] < 6e-3 && worst[1] < 9e-3 && worst[2] < 5e-3, "{worst:?}");
    assert!(least > 0.9, "it stays on the side the title told it from: {least}");
    let mut told: Vec<Node> = (0..AT_ONCE).map(|n| stepping(n, 0.0)).collect();
    told[12] = [0x3C00, 0x7E00_0000, 0, 0];
    assert!(Pose::of(&told).is_none() && Pose::of(&told[..12]).is_some(), "one that is no turn is told of wherever it is");
}

#[test]
fn what_hangs_goes_half_a_step_on() {
    let (mut title, known) = after(4);
    title.poses(4, &hangs(4.0));
    let (patches, _) = title.goes_on(Some(&known), &[whose(POSES, Some(true))]);
    let [Patch { at, now, .. }] = &patches[..] else { panic!("one sheet: {patches:?}") };
    assert_eq!((*at, now.len()), (RINGS[1] + u64::from(FIRST) * 16, MANY * 16));
    let [half, held] = [4.5, 4.0].map(hangs);
    let farthest = |from: &[Bone]| nodes_in(now).iter().zip(from).map(|(one, other)| apart(one, other)).fold(0.0, f32::max);
    assert!(farthest(&half) < 4e-3, "{}", farthest(&half));
    assert!(farthest(&held) > 5e-2, "it does move: {}", farthest(&held));
}

#[test]
fn what_was_shown_between_is_not_taken_for_the_title_s_own() {
    let (mut title, known) = after(4);
    title.rings[0][FIRST as usize..][..MANY].fill([0x3C00, 0, 0, 0]);
    title.poses(4, &hangs(4.0));
    let (patches, _) = title.goes_on(Some(&known), &[]);
    let half = hangs(4.5);
    assert!(nodes_in(&patches[0].now).iter().zip(&half).all(|(one, other)| apart(one, other) < 4e-3));
}

#[test]
fn cloth_that_was_not_there_or_leaps_stays() {
    let sums = |title: &Title, known: Option<&Steps>, whose: &[Whose]| {
        let mut patches = Vec::new();
        let sums = counted(|| patches = title.goes_on(known, whose).0);
        (patches.len(), [Went::On, Went::Nowhere, Went::Unknown, Went::Leapt].map(|went| sums[went as usize]), sums[WITH_ITS_WEARER])
    };
    let (mut title, known) = after(4);
    title.poses(4, &hangs(4.0));
    assert_eq!(sums(&title, Some(&known), &[]), (1, [1, 0, 0, 0], 0));
    assert_eq!(sums(&title, None, &[]), (0, [0, 0, 1, 0], 0), "nothing tells how it moved before");
    let [goes, still, stays] = [Some(true), None, Some(false)].map(|goes| whose(POSES, goes));
    assert_eq!(sums(&title, Some(&known), &[still.clone(), stays.clone()]), (0, [0; 4], 1), "it stays with who wears it");
    assert_eq!(sums(&title, Some(&known), &[still.clone()]), (1, [1, 0, 0, 0], 0), "the wind moves it");
    assert_eq!(sums(&title, Some(&known), &[stays.clone(), goes]), (1, [1, 0, 0, 0], 0), "a part of him drawn late does not hold it");
    let another = |goes: Option<bool>| whose(POSES + 0x40, goes);
    assert_eq!(sums(&title, Some(&known), &[another(Some(false)), still]), (1, [1, 0, 0, 0], 0), "another one stays");
    let nobody = counted(|| assert_eq!(title.goes_on(Some(&known), &[another(Some(true)), another(None)]).0, []));
    assert_eq!((nobody[OF_NOBODY], nobody[WITH_ITS_WEARER]), (1, 0), "nobody known wears it");
    let mut out = Vec::new();
    let unread = title.read(|image| patches(image, &title.told(), AHEAD, Some(&known), People::default(), &mut out));
    assert!(out.is_empty() && !unread.goes_on(), "it stays when the bones are not read");
    assert_eq!(unread.poses.len(), 1, "how it hangs is known all the same");

    let mut finer = title.clone();
    finer.cards = vec![card(FIRST, MANY as u32 / 2)];
    assert_eq!(sums(&finer, Some(&known), &[]), (0, [0, 0, 1, 0], 0), "another garment, or as many nodes as another distance asks");
    let known_as_finer = finer.goes_on(Some(&known), &[]).1;
    finer.poses(5, &hangs(5.0));
    assert_eq!(finer.goes_on(Some(&known_as_finer), &[]).0[0].now.len(), 16 * MANY / 2, "it goes on in the image after");
    let mut elsewhere = title.clone();
    elsewhere.cards = vec![card(FIRST + 144, MANY as u32)];
    elsewhere.rings[1].copy_within(FIRST as usize..FIRST as usize + MANY, FIRST as usize + 144);
    assert_eq!(sums(&elsewhere, Some(&known), &[]), (0, [0, 0, 1, 0], 0), "nothing hung there");
    let mut odd = title.clone();
    odd.rings[1][FIRST as usize + 3] = [0; 4];
    let of_the_odd = counted(|| assert_eq!(odd.goes_on(Some(&known), &[]).0, []));
    assert_eq!((of_the_odd[NO_TURN], of_the_odd[Went::Unknown as usize]), (1, 0));

    let mut leaps = title.clone();
    leaps.poses(4, &hangs(30.0));
    assert_eq!(sums(&leaps, Some(&known), &[]), (0, [0, 0, 0, 1], 0));
    assert_eq!(sums(&leaps, Some(&known), &[whose(POSES, Some(true))]), (0, [0, 0, 0, 1], 0));
    let mut still = title.clone();
    still.poses(4, &hangs(3.0));
    assert_eq!(sums(&still, Some(&known), &[]), (0, [0, 1, 0, 0], 0));

    title.lost = Some(CARDS);
    let mut patches = Vec::new();
    let sums = counted(|| patches = title.goes_on(Some(&known), &[]).0);
    assert_eq!((patches.len(), sums[UNREAD]), (0, 1));
}

#[test]
fn a_node_that_leaps_goes_with_the_one_beside_it() {
    let (mut title, known) = after(4);
    let (mut hung, half) = (hangs(4.0), hangs(4.5));
    let went = onward(&hung[7], &half[7]);
    hung[7] = about(HIP, [0.0, 1.0, 0.0], 170.0, [0.5, 0.0, 0.0]);
    title.poses(4, &hung);
    let mut patches = Vec::new();
    let sums = counted(|| patches = title.goes_on(Some(&known), &[]).0);
    assert_eq!((sums[Went::On as usize], sums[NODES_LEAP], sums[IMAGES_LEAP]), (1, 1, 1));
    let nodes = nodes_in(&patches[0].now);
    assert!((0..MANY).filter(|&n| n != 7).all(|n| apart(&nodes[n], &half[n]) < 4e-3));
    let there = Motion::of(&hung[7]).then(&went).bone();
    assert!(apart(&nodes[7], &there) < 1e-2 && apart(&nodes[7], &hung[7]) > 5e-2, "{:?} for {there:?}", nodes[7]);
}

const TORSO: usize = 0;
const ARM: usize = 1;
const SLEEVE: [usize; 3] = [5, 27, 49];

fn arm_and_torso(turned: [f64; 2]) -> [Bone; 2] {
    let shoulder = [0.2, 0.0, 1.4];
    [about(HIP, [0.0, 0.0, 1.0], turned[TORSO], [0.0; 3]), about(shoulder, [0.0, 1.0, 0.3], turned[ARM], [0.0; 3])]
}

fn dressed_in_a_sleeve() -> Option<Steps> {
    let rests = |n: usize| if SLEEVE.contains(&n) { [0.2, 0.0, 0.9] } else { [0.1, 0.1, 1.2] };
    let kept = [(FIRST, Kept::resting_at((0..MANY).map(rests).collect()))].into_iter().collect();
    Some(Steps { kept, ..Steps::default() })
}

fn wears(
    title: &mut Title, known: &mut Option<Steps>, image: usize, [was, now]: [[f64; 2]; 2], and: impl FnOnce(&mut [Bone]),
) -> [Vec<Bone>; 2] {
    let [stood, stands] = [was, now].map(arm_and_torso);
    let hangs = |n: usize| if SLEEVE.contains(&n) { ARM } else { TORSO };
    let mut hung: Vec<Bone> = (0..MANY).map(|n| stands[hangs(n)].clone()).collect();
    and(&mut hung);
    title.poses(image, &hung);
    let part = Part { now: stands.to_vec().into(), was: stood.to_vec().into() };
    let (patches, steps) = title.goes_on(known.as_ref(), &[Whose { part: Some(part), ..whose(POSES, Some(true)) }]);
    *known = Some(steps);
    let half: [f64; 2] = from_fn(|n| now[n] + f64::from(AHEAD) * (now[n] - was[n]));
    let went: [Motion; 2] = from_fn(|n| onward(&stands[n], &arm_and_torso(half)[n]));
    let there = hung.iter().enumerate().map(|(n, bone)| Motion::of(bone).then(&went[hangs(n)]).bone()).collect();
    [patches.first().map_or(Vec::new(), |patch| nodes_in(&patch.now)), there]
}

#[test]
fn a_sleeve_goes_with_an_arm_that_turns_all_at_once() {
    let (mut title, mut known) = (Title::new(), dressed_in_a_sleeve());
    let turned = |image: usize| [2.0 * image as f64, if image < 5 { 1.0 * image as f64 } else { 4.0 + 60.0 * (image - 4) as f64 }];
    for image in 1..8 {
        let leaps = |hung: &mut [Bone]| {
            if image == 6 {
                hung[10] = Motion::of(&hung[10]).then(&Motion::of(&about([0.1, 0.1, 1.2], [1.0, 0.0, 0.0], 60.0, [0.0; 3]))).bone();
            }
        };
        let mut nodes = [const { Vec::new() }; 2];
        let sums = counted(|| nodes = wears(&mut title, &mut known, image, [image - 1, image].map(turned), leaps));
        if image < 3 {
            continue;
        }
        let [nodes, there] = &nodes;
        assert_eq!(nodes.len(), MANY, "image {image}");
        let off = |n: usize| apart(&nodes[n], &there[n]);
        let beyond = (0..MANY).filter(|&n| !(image == 7 && n == 10)).map(off).fold(0.0, f32::max);
        assert!(beyond < 1.5e-2, "image {image}: {beyond}");
        assert_eq!([sums[NODES_LEAP], sums[IMAGES_LEAP]], [u64::from(image == 6 || image == 7); 2], "image {image}");
    }
}

#[test]
fn where_nodes_rest_is_learnt_again_once_the_sheet_leapt() {
    let (mut title, mut known) = (Title::new(), dressed_in_a_sleeve());
    let goes = |image: usize| [3.0 * image as f64, 5.0 * image as f64];
    for image in 1..4 {
        wears(&mut title, &mut known, image, [image - 1, image].map(goes), |_| ());
    }
    let rests = |known: &Option<Steps>| known.as_ref().expect("an image").kept[&FIRST].rests();
    let before = rests(&known);
    assert_eq!(before, rests(&dressed_in_a_sleeve()));
    let far = Motion::of(&about(HIP, [0.0, 0.0, 1.0], 90.0, [4.0, 0.0, 0.0]));
    wears(&mut title, &mut known, 4, [3, 4].map(goes), |hung| hung.iter_mut().for_each(|bone| *bone = Motion::of(bone).then(&far).bone()));
    assert_ne!(rests(&known), before, "it may rest elsewhere on whoever wears it now");
}

#[test]
fn a_limb_taken_at_rest_is_left_as_soon_as_it_does_not_explain_the_step() {
    let (mut title, mut known) = (Title::new(), dressed_in_a_sleeve());
    for image in 1..5 {
        wears(&mut title, &mut known, image, [[0.0, 3.0]; 2], |_| ());
    }
    let mut nodes = [const { Vec::new() }; 2];
    let sums = counted(|| nodes = wears(&mut title, &mut known, 5, [[0.0, 3.0], [2.0, 28.0]], |_| ()));
    let [nodes, there] = nodes;
    assert!((0..MANY).all(|n| apart(&nodes[n], &there[n]) < 1e-2));
    assert_eq!((sums[CHANGED], sums[NODES_LEAP]), (3, 0), "the three of the sleeve");
}

#[test]
fn a_sleeve_that_comes_after_its_arm_hangs_from_it_by_the_second_image() {
    let (mut title, mut known) = (Title::new(), dressed_in_a_sleeve());
    let arm = |image: usize| 18.0 * image.saturating_sub(4) as f64;
    let sleeve = |image: usize| (5..=image).fold(0.0, |late, image| (late + arm(image)) / 2.0);
    let wrist = |bone: &Bone| Motion::of(bone).carries([0.2, 0.0, 0.9]);
    for image in 1..11 {
        let late = |hung: &mut [Bone]| SLEEVE.iter().for_each(|&n| hung[n] = arm_and_torso([3.0, sleeve(image)])[ARM].clone());
        let [nodes, _] = wears(&mut title, &mut known, image, [image - 1, image].map(|image| [3.0, arm(image)]), late);
        if image < 6 {
            continue;
        }
        let hung = limbs_told(known.as_ref().expect("an image").posed[0].hung());
        let between = wrist(&arm_and_torso([3.0, (sleeve(image) + sleeve(image + 1)) / 2.0])[ARM]);
        for n in SLEEVE {
            assert_eq!(hung[n], Some((1, ARM)), "image {image}, {n}");
            let there = wrist(&nodes[n]);
            let off = (0..3).map(|k| (there[k] - between[k]).powi(2)).sum::<f64>().sqrt();
            assert!(off < 1.5e-2, "image {image}, {n}: {off} m");
        }
    }
}

#[test]
fn cloth_sets_off_at_once_with_who_wears_it() {
    let (mut title, mut known) = after(4);
    title.poses(4, &hangs(3.0));
    known = title.goes_on(Some(&known), &[]).1;
    title.poses(5, &hangs(4.0));
    let sets_off = |goes: Option<bool>| {
        let mut patches = Vec::new();
        let sums = counted(|| patches = title.goes_on(Some(&known), &[whose(POSES, goes)]).0);
        (patches, [Went::On, Went::Leapt].map(|went| sums[went as usize]))
    };
    let (patches, went) = sets_off(Some(true));
    assert_eq!(went, [1, 0]);
    let half = hangs(4.5);
    assert!(nodes_in(&patches[0].now).iter().zip(&half).all(|(one, other)| apart(one, other) < 4e-3));
    assert_eq!(sets_off(None).1, [0, 1], "nothing says that who wears it goes");
}

#[test]
fn the_pose_of_an_older_image_is_not_taken_for_the_last_one() {
    let (mut title, mut known) = after(4);
    title.poses(4, &hangs(4.0));
    title.poses(5, &hangs(5.0));
    known.rings.shares.clear();
    let (patches, _) = title.goes_on(Some(&known), &[]);
    let half = hangs(5.5);
    assert!(nodes_in(&patches[0].now).iter().zip(&half).all(|(one, other)| apart(one, other) < 4e-3));
}

#[test]
fn cloth_drawn_late_goes_on_again_in_the_next_image() {
    let (mut title, known) = after(4);
    title.poses(4, &hangs(4.0));
    let (mut late, still, mut out) = (title.told(), [whose(POSES, None)], Vec::new());
    late.cloth[0].nodes = RINGS[0];
    let known = title.read(|image| patches(image, &late, AHEAD, Some(&known), people_of(&still), &mut out));
    assert_eq!(out, []);
    title.poses(5, &hangs(5.0));
    let (patches, _) = title.goes_on(Some(&known), &[]);
    let half = hangs(5.5);
    assert!(nodes_in(&patches[0].now).iter().zip(&half).all(|(one, other)| apart(one, other) < 4e-3));
}

#[test]
fn a_node_turns_on_about_its_joint_and_is_not_drawn_out() {
    let turned = |t: f64| vec![about(HIP, [0.2, 1.0, 0.1], 40.0 * t, [0.0; 3]); MANY];
    let (mut title, mut known) = (Title::new(), None);
    for image in 0..3 {
        title.poses(image, &turned(image as f64));
        known = Some(title.goes_on(known.as_ref(), &[]).1);
    }
    title.poses(3, &turned(3.0));
    let (patches, _) = title.goes_on(known.as_ref(), &[]);
    let half = turned(3.5);
    let nodes = nodes_in(&patches[0].now);
    assert!(nodes.iter().zip(&half).all(|(one, other)| apart(one, other) < 8e-3), "{:?} for {:?}", nodes[0], half[0]);
}

#[test]
fn a_card_that_names_no_cloth_is_left_alone() {
    let (mut title, known) = after(4);
    title.poses(4, &hangs(4.0));
    let mut none = title.clone();
    none.cards = vec![card(u32::MAX, 66), card(FIRST, 0), card(200_000, 66)];
    assert_eq!(none.goes_on(Some(&known), &[]).0, []);
    let mut twice = title.clone();
    twice.cards.push(card(FIRST + 10, 5));
    assert_eq!(twice.goes_on(Some(&known), &[]).0.len(), 1, "the same nodes are moved once");
}

#[test]
fn a_list_of_another_image_is_never_written() {
    let (mut title, known) = after(4);
    title.poses(4, &hangs(4.0));
    let late = |ring: usize, pairs: &[([usize; 2], u32)]| {
        let mut late = title.told();
        late.cloth[0].nodes = RINGS[ring];
        late.rings = pairs.iter().map(|&(pair, many)| (pair.map(|n| RINGS[n]), many)).collect();
        let mut out = Vec::new();
        let sums = counted(|| {
            let still = [whose(POSES, None)];
            title.read(|image| patches(image, &late, AHEAD, Some(&known), people_of(&still), &mut out));
        });
        (out.len(), sums[OF_ANOTHER])
    };
    assert_eq!(late(0, &[([1, 0], 9)]), (0, 1), "they hang as the image before had them");
    assert_eq!(late(2, &[([1, 0], 9)]), (0, 1), "the title fills it next");
    assert_eq!(late(2, &[([1, 0], 1), ([2, 1], 3)]), (0, 1), "most of what this image draws is late, and those before tell");
    assert_eq!(late(2, &[]), (0, 1), "nothing else tells but those before");
    assert_eq!(late(1, &[([2, 1], 3), ([0, 2], 1)]), (1, 0), "its own is told by those before");
}

#[test]
fn the_list_of_an_image_is_followed_again_after_one_was_left_out() {
    let (mut title, mut known) = after(6);
    title.poses(7, &hangs(7.0));
    let mut left = 0;
    for image in 7..17 {
        title.poses(image, &hangs(image as f64));
        let (patches, steps) = title.goes_on(Some(&known), &[]);
        left += usize::from(patches.is_empty());
        known = steps;
    }
    assert!((1..8).contains(&left), "{left} images");
    assert!(known.goes_on());
    assert!(known.rings.shares.len() <= 3 && known.rings.before.len() <= 3, "{:?}", known.rings);
}

#[test]
fn how_it_hung_is_known_even_when_no_image_was_drawn() {
    let (mut title, _) = after(4);
    title.poses(4, &hangs(4.0));
    let strode = title.read(|image| strode(image, &title.told(), None)).expect("it is read");
    assert!(!strode.goes_on());
    title.poses(5, &hangs(5.0));
    let (patches, steps) = title.goes_on(Some(&strode), &[]);
    assert!(steps.goes_on());
    let half = hangs(5.5);
    assert!(nodes_in(&patches[0].now).iter().zip(&half).all(|(one, other)| apart(one, other) < 4e-3));
}

#[test]
fn cloth_drawn_from_the_same_place_is_put_back_once() {
    let (mut title, known) = after(4);
    title.poses(4, &hangs(4.0));
    let (moved, mut shown) = title.goes_on(Some(&known), &[]);
    let told = |title: &Title, shown: &mut Steps| {
        let mut out = Vec::new();
        title.read(|image| before(image, &title.told(), shown, &mut out));
        out
    };
    let mut next = title.clone();
    next.poses(5, &hangs(5.0));
    assert_eq!(told(&next, &mut shown.clone()), [], "the next image has a place of its own");
    let again = told(&title, &mut shown);
    assert_eq!((again.len(), again[0].at, again[0].stays()), (1, moved[0].at, true));
    let title_s: Vec<u8> = title.rings[1][FIRST as usize..][..MANY].as_flattened().iter().flat_map(|word| word.to_le_bytes()).collect();
    assert_eq!(again[0].now, title_s);
    assert_eq!(told(&title, &mut shown), []);
}

#[test]
fn cloth_goes_with_the_bone_it_hangs_from_once_the_pose_is_known() {
    let [was, now] =
        [3.0, 4.0].map(|t| vec![about(HIP, [0.0, 1.0, 0.0], 14.0 * t, [0.0; 3]), about(HIP, [1.0, 0.0, 0.0], 9.0 * t, [0.0; 3])]);
    let half = [about(HIP, [0.0, 1.0, 0.0], 14.0 * 4.2, [0.0; 3]), about(HIP, [1.0, 0.0, 0.0], 9.0 * 4.9, [0.0; 3])];
    let part = Part { now: now.clone().into(), was: was.clone().into() };
    let worn = [whose(POSES, Some(false)), Whose { part: Some(part), ..whose(POSES, Some(true)) }];
    let limbs = limbs_of(&worn, &[0, 1]);
    let mut nodes: Vec<Node> = now.iter().rev().map(node).collect();
    nodes[1] = nodes[1].map(|word| word ^ 0x8000_8000);
    let before: Vec<Node> = was.iter().rev().map(node).collect();
    let [stands, stood] = [&nodes, &before].map(|nodes| Pose::of(nodes).expect("turns"));
    let hung = limbs.carry(&stood, &stands, &Kept::default());
    assert_eq!(limbs_told(&hung), [Some((1, 1)), Some((1, 0))], "each goes with the limb that explains its step");
    assert_eq!(limbs_told(&limbs_of(&worn, &[0]).carry(&stood, &stands, &Kept::default())), [None, None]);
    let (beside, leap) = stands.beside_their_limbs(&stood, &hung, AHEAD);
    assert_eq!(leap, 0);
    let posed = posed_from(nodes.into(), [&stood, &stands], beside, hung);
    let carried = posed.carried(|(_, n)| Some([now[n].clone(), half[n].clone()]));
    for ((node, told), half) in carried.iter().zip(&*posed.nodes).zip(half.iter().rev()) {
        let off = apart(&bone_of(node).expect("a turn"), half);
        assert!(off < 6e-3, "{off}");
        let along = halves(node, 0).iter().zip(halves(told, 0)).map(|(one, other)| one * other).sum::<f32>();
        assert!(along > 0.9, "it stays on the side the title told it from: {along}");
    }
}

fn dressed(people: usize) -> Title {
    let mut title = Title::new();
    title.rings = from_fn(|_| vec![[0; 4]; FIRST as usize + people * MANY]);
    title.cards = (0..people).map(|n| card(FIRST + (n * MANY) as u32, MANY as u32)).collect();
    title.of = (0..people as u64).map(|n| POSES + STANDS * n).collect();
    title.away = vec![1.0; people];
    title
}

fn who_goes(title: &mut Title, known: &mut Option<Steps>, image: usize, worn_by: &[Whose]) -> (Vec<usize>, [u64; 2]) {
    let each: Vec<Bone> = std::iter::repeat_n(hangs(image as f64), title.cards.len()).flatten().collect();
    title.poses(image, &each);
    let mut goes = Vec::new();
    let sums = counted(|| {
        let (patches, steps) = title.goes_on(known.as_ref(), worn_by);
        goes = patches.iter().map(|patch| (((patch.at - RINGS[0]) % RING) as usize / NODE - FIRST as usize) / MANY).collect();
        *known = Some(steps);
    });
    goes.sort_unstable();
    (goes, [sums[FARTHER], sums[COMES_AND_GOES]])
}

fn all_going(people: usize) -> Vec<Whose> {
    (0..people as u64).map(|n| Whose { first: 1 + n as u32, ..whose(POSES + STANDS * n, Some(true)) }).collect()
}

#[test]
fn only_the_nearest_go_on_and_they_do_not_come_and_go() {
    let (mut title, mut known, worn_by) = (dressed(4), None, all_going(4));
    title.at_most = 2 * MANY;
    let mut goes = |image: usize, away: [f32; 4]| {
        title.away = away.to_vec();
        who_goes(&mut title, &mut known, image, &worn_by)
    };
    (0..2).for_each(|image| assert_eq!(goes(image, [9.0, 3.0, 6.0, 20.0]), (vec![], [2, 0]), "nothing tells its step"));
    assert_eq!(goes(2, [9.0, 3.0, 6.0, 20.0]), (vec![1, 2], [2, 0]));
    assert_eq!(goes(3, [5.5, 3.0, 6.0, 20.0]), (vec![1, 2], [2, 0]), "a little nearer is not enough to take a place");
    assert_eq!(goes(4, [4.0, 3.0, 6.0, 20.0]), (vec![1], [2, 1]), "it takes the place, and waits an image to know its step");
    assert_eq!(goes(5, [4.0, 3.0, 6.0, 20.0]), (vec![0, 1], [2, 0]));
    for image in 6..30 {
        let to_and_fro = 0.5 * (image as f32).sin();
        let away = [5.0 + to_and_fro, 3.0, 5.0 - to_and_fro, 20.0];
        assert_eq!(goes(image, away), (vec![0, 1], [2, 0]), "image {image}: as near as one another");
    }
}

#[test]
fn who_the_camera_follows_goes_on_however_far_and_whatever_it_takes() {
    let (mut title, mut known) = (dressed(3), None);
    title.away = vec![1.0, 2.0, 30.0];
    title.at_most = MANY;
    let mut worn_by = all_going(3);
    let bones: Arc<[Bone]> = vec![about(HIP, [0.0, 1.0, 0.0], 3.0, [0.0; 3]); 2].into();
    let mut stands = [0; POSE];
    assert!(title.read(|image| (image.read_all)(&[(POSES + 2 * STANDS, POSE)], &mut stands)));
    let part = Some(Part { now: bones.clone(), was: bones });
    worn_by[2] = Whose { stands: Some(bones::turn_and_place(&stands)), part, ..worn_by[2].clone() };
    (0..2).for_each(|image| assert_eq!(who_goes(&mut title, &mut known, image, &worn_by), (vec![], [2, 0])));
    assert_eq!(who_goes(&mut title, &mut known, 2, &worn_by), (vec![2], [2, 0]));
    assert_eq!(who_goes(&mut title, &mut known, 3, &all_going(3)), (vec![2], [2, 0]), "his own pose is not known in this image");
    title.at_most = MANY / 2;
    assert_eq!(who_goes(&mut title, &mut known, 4, &worn_by), (vec![2], [2, 0]), "more than all the room there is");
    let mut without = (dressed(3), None);
    without.0.at_most = MANY / 2;
    (0..2).for_each(|image| _ = who_goes(&mut without.0, &mut without.1, image, &all_going(3)));
    assert_eq!(who_goes(&mut without.0, &mut without.1, 2, &all_going(3)), (vec![0], [2, 0]), "the nearest one, when nobody is followed");
}

fn body(many: usize, t: f64) -> Arc<[Bone]> {
    let of_one = |n: usize| {
        let n = n as f64;
        let axis = [(n * 0.7).sin(), (n * 1.3).cos(), (n * 0.31).sin() + 0.01];
        let joint = [0.3 * (n * 0.9).sin(), 0.2 * (n * 0.4).cos(), 0.02 * n];
        about(joint, axis, (n * 7.7) % 360.0 + 11.0 * (n * 0.53).cos() * t, [0.06 * t, 0.02 * (n * 0.11).sin() * t, 0.0])
    };
    (0..many).map(of_one).collect()
}

fn off_by_hand(part: &Part, n: usize, was: &Bone, now: &Bone, at: [f32; 3]) -> f64 {
    let went = Motion::of(&part.was[n]).undone().expect("not flat").then(&Motion::of(&part.now[n]));
    let there = Motion::of(was).then(&went);
    let turned: f64 =
        there.bone().since(now).0.iter().enumerate().filter(|(at, _)| at % 4 < 3).map(|(_, &off)| f64::from(off).powi(2)).sum();
    let [one, other] = [&there, &Motion::of(now)].map(|motion| motion.carries(at.map(f64::from)));
    turned / 2.0 * 0.05 * 0.05 + (0..3).map(|k| (one[k] - other[k]).powi(2)).sum::<f64>()
}

fn limbs_told(hung: &Hung) -> Vec<Option<Limb>> {
    hung.by.iter().map(|&by| hung.limbs[usize::from(by)]).collect()
}

#[test]
fn each_node_hangs_from_the_limb_whose_step_it_took() {
    let parts = [(3, 21), (90, 8), (200, 45)].map(|(first, many)| {
        let shifted = |t: f64| body(first as usize + many, t)[first as usize..].into();
        (first, Part { now: shifted(4.0), was: shifted(3.0) })
    });
    let worn: Vec<Whose> =
        parts.iter().map(|(first, part)| Whose { first: *first, part: Some(part.clone()), ..whose(POSES, Some(true)) }).collect();
    let limbs = limbs_of(&worn, &[0, 1, 2]);
    let part_of = |first: u32| &parts.iter().find(|(known, _)| *known == first).expect("one of them").1;
    let hangs = |n: usize| (parts[n % 3].0, n * 7 % parts[n % 3].1.now.len());
    let loose = |n: usize| about([0.0; 3], [1.0, 0.2, 0.0], 0.4 * (n % 5) as f64, [0.002 * (n % 3) as f64, 0.0, 0.0]);
    let of_one = |n: usize| {
        let (first, limb) = hangs(n);
        let part = part_of(first);
        (part.was[limb].clone(), Motion::of(&part.now[limb]).then(&Motion::of(&loose(n))).bone())
    };
    let (was, now): (Vec<Bone>, Vec<Bone>) = (0..100).map(of_one).unzip();
    let [stood, stands] = [was, now].map(|bones| Pose::of(&bones.iter().map(node).collect::<Vec<Node>>()).expect("turns"));
    let [was, now] = [&stood, &stands].map(Pose::bones);
    let rests = |n: usize| [0.3, -0.2, 0.1].map(|by| 0.01 * (n % 40) as f32 * by + 0.2);
    let kept = Kept::resting_at((0..100).map(rests).collect());
    let all = limbs_told(&limbs.carry(&stood, &stands, &kept));
    let off = |(first, limb): Limb, n: usize| off_by_hand(part_of(first), limb, &was[n], &now[n], rests(n));
    for (n, &limb) in all.iter().enumerate() {
        let least =
            parts.iter().flat_map(|(first, part)| (0..part.now.len()).map(|limb| off((*first, limb), n))).fold(f64::INFINITY, f64::min);
        let off = off(limb.expect("a limb"), n);
        assert!(off <= least * 1.001 + 1e-6, "{n}: {off} for {least}");
    }

    for _ in 0..3 * limbs::TURNS {
        let hung = limbs.carry(&stood, &stands, &kept);
        assert_eq!((limbs_told(&hung), hung.changed), (all.clone(), 0), "they stay where they hung");
    }
    let few = [&stood, &stands].map(|pose| Pose::of(&pose.bones().iter().take(50).map(node).collect::<Vec<Node>>()).expect("turns"));
    let few = [&kept, &Kept::default()].map(|kept| limbs_told(&limbs.carry(&few[0], &few[1], kept)));
    assert_eq!((few[0].len(), &few[0]), (50, &few[1]), "a sheet of another size is learnt from the start");
    let fewer = limbs_of(&worn, &[1, 2]);
    let known = [0, 1, 2].map(|_| limbs_told(&fewer.carry(&stood, &stands, &kept)));
    assert_eq!(known[0], limbs_told(&fewer.carry(&stood, &stands, &Kept::default())), "and so is one that other bones carry");
    assert!(known.iter().all(|told| *told == known[0]));
}

fn a_step_of(degrees: [f64; 2], goes_with: usize, shakes: f64) -> ([Vec<Bone>; 2], [Bone; 2]) {
    let stands = |turned: [f64; 2]| arm_and_torso(turned).to_vec();
    let shaken = Motion::of(&about([0.1, 0.1, 1.2], [1.0, 0.0, 0.0], shakes, [0.0; 3]));
    let [was, now] = [[0.0; 2], degrees].map(stands);
    let went = onward(&was[goes_with], &now[goes_with]);
    let hung = [was[ARM].clone(), Motion::of(&was[ARM]).then(&went).then(&shaken).bone()];
    ([was, now], hung)
}

fn hangs_after(kept: &Kept, goes_with: usize, stood: bool) -> (Vec<Option<Limb>>, usize) {
    let ([was, now], hung) = a_step_of([3.0, 9.0], goes_with, 0.3);
    let was = if stood { was } else { vec![Bone([0.0; 12]); was.len()] };
    let part = Part { now: now.into(), was: was.into() };
    let limbs = limbs_of(&[Whose { part: Some(part), ..whose(POSES, Some(true)) }], &[0]);
    let [was, now] = hung.map(|bone| Pose::of(&vec![node(&bone); 2 * limbs::TURNS]).expect("turns"));
    let hung = limbs.carry(&was, &now, kept);
    (limbs_told(&hung), hung.changed)
}

#[test]
fn bones_that_were_flat_for_one_image_are_not_lost_for_good() {
    let kept = Kept::default();
    let hangs = |limb: usize| hangs_after(&kept, limb, true).0 == vec![Some((1, limb)); 2 * limbs::TURNS];
    assert!((0..4).all(|_| hangs(ARM)));
    let flat = hangs_after(&kept, ARM, false);
    assert_eq!(flat, (vec![None; 2 * limbs::TURNS], 0), "nothing to hang from in this one");
    assert!(hangs(ARM), "and then as before");
    let turned = (0..200 * limbs::TURNS).position(|_| hangs(TORSO));
    assert!(turned.is_some(), "what they do afterwards still counts");
}

#[test]
fn a_node_keeps_its_limb_when_another_explains_one_step_better() {
    let kept = Kept::default();
    let hangs = |goes_with: usize| hangs_after(&kept, goes_with, true);
    let all = |limb: usize| vec![Some((1, limb)); 2 * limbs::TURNS];
    for step in 0..12 {
        assert_eq!(hangs(ARM), (all(ARM), 0), "step {step}");
    }
    for step in 0..12 * limbs::TURNS {
        assert_eq!(hangs(if step % 3 == 0 { TORSO } else { ARM }), (all(ARM), 0), "one step in three is the torso's: {step}");
    }
    let changes: usize = (0..20 * limbs::TURNS).map(|_| hangs(TORSO).1).sum();
    assert_eq!((changes, hangs(TORSO).0), (2 * limbs::TURNS, all(TORSO)), "each goes once to the limb that explains its last steps");
}

const WIDE: usize = 9;
const TALL: usize = 12;

fn rests_at(n: usize) -> [f64; 3] {
    let turned = 0.7 * (n % WIDE) as f64 - 2.8;
    [0.2 + 0.09 * turned.sin(), -0.09 * turned.cos(), 0.5 + 0.05 * (n / WIDE) as f64]
}

fn sleeve_in_the_wind(image: usize, carried: &Bone) -> Vec<Bone> {
    let of_one = |n: usize| {
        let at = rests_at(n);
        let wave = |along: f64, ahead: f64| 14.0 * at[2] + 5.0 * at[0] + along * image as f64 + ahead;
        let [bends, twists] = [wave(0.9, 0.0).cos(), wave(0.6, 1.0).sin()];
        let slides = [0.012 * wave(0.9, 0.0).sin(), 0.01 * wave(0.6, 1.0).cos(), 0.0];
        let own = about(at, [0.0, 1.0, 0.0], 11.0 * bends, slides);
        let own = Motion::of(&own).then(&Motion::of(&about(at, [1.0, 0.0, 0.2], 9.0 * twists, [0.0; 3])));
        own.then(&Motion::of(carried)).bone()
    };
    (0..WIDE * TALL).map(of_one).collect()
}

#[test]
fn where_a_node_rests_is_told_by_the_nodes_around_it() {
    let mut rest = rest::Rest::default();
    let far = |rest: &rest::Rest| {
        let off = |(n, at): (usize, &[f32; 3])| (0..3).map(|k| (f64::from(at[k]) - rests_at(n)[k]).powi(2)).sum::<f64>().sqrt();
        let mut all: Vec<f64> = rest.points().iter().enumerate().map(off).collect();
        all.sort_by(f64::total_cmp);
        [all[all.len() / 2], all[all.len() - 1]]
    };
    let mut told = Vec::new();
    for image in 0..160 {
        let turned = [2.0 * (0.2 * image as f64).sin(), 25.0 * (0.13 * image as f64).sin()];
        let sleeve = sleeve_in_the_wind(image, &arm_and_torso(turned)[ARM]);
        if rest.learns(&Pose::of(&sleeve.iter().map(node).collect::<Vec<Node>>()).expect("turns"), true) || image == 0 {
            told.push((image, far(&rest)));
        }
    }
    println!("{told:?}");
    assert_eq!(told.len(), 3, "at first, then twice more, and never again");
    let [_, [median, farthest]] = [told[0].1, told[2].1];
    assert!(median < 0.05 && farthest < 0.2, "{median} and {farthest} m away");
    assert!(told.is_sorted_by(|(_, one), (_, other)| one[0] > other[0]), "{told:?}");
}

#[test]
fn a_sleeve_that_flaps_hangs_from_the_arm_it_goes_with_and_not_from_what_turns_as_it_does() {
    let limbs_at = |image: usize| {
        let turned = [4.0 * (0.13 * image as f64).sin(), 40.0 * (0.2 * image as f64).sin()];
        let mut bones = arm_and_torso(turned).to_vec();
        let flaps = |n: usize| {
            about([0.0, 0.0, 0.1 * n as f64], [0.1 * n as f64, 1.0, 0.0], 11.0 * (0.9 * image as f64 + n as f64).cos(), [0.0; 3])
        };
        bones.extend((0..14).map(flaps));
        bones
    };
    let not_from_the_arm = |rests: fn(usize) -> [f32; 3]| {
        let kept = Kept::resting_at((0..WIDE * TALL).map(rests).collect());
        let after = |image: usize| {
            let [was, now] = [image - 1, image].map(|image| (limbs_at(image), sleeve_in_the_wind(image, &limbs_at(image)[ARM])));
            let part = Part { now: now.0.into(), was: was.0.into() };
            let limbs = limbs_of(&[Whose { part: Some(part), ..whose(POSES, Some(true)) }], &[0]);
            let [stood, stands] = [was.1, now.1].map(|bones| Pose::of(&bones.iter().map(node).collect::<Vec<Node>>()).expect("turns"));
            limbs_told(&limbs.carry(&stood, &stands, &kept)).iter().filter(|limb| **limb != Some((1, ARM))).count()
        };
        (1..240).map(after).collect::<Vec<usize>>()
    };
    let where_it_rests = not_from_the_arm(|n| rests_at(n).map(|at| at as f32));
    assert!(where_it_rests[60..].iter().all(|&others| others == 0), "{where_it_rests:?}");
    let from_the_hips = not_from_the_arm(|_| [0.0; 3]);
    println!("{where_it_rests:?}\n{from_the_hips:?}");
    assert!(from_the_hips[60..].iter().all(|&others| others > 0), "seen from the hips it would hang elsewhere: {from_the_hips:?}");
}

#[test]
fn nothing_is_learnt_while_nobody_moves() {
    let still = [arm_and_torso([1.0, 2.0]), arm_and_torso([1.0, 2.0])].map(|bones| bones.to_vec());
    let of = |[was, now]: [Vec<Bone>; 2]| {
        let part = Part { now: now.into(), was: was.into() };
        limbs_of(&[Whose { part: Some(part), ..whose(POSES, Some(true)) }], &[0])
    };
    let hung = |[was, now]: [Bone; 2]| [was, now].map(|bone| Pose::of(&vec![node(&bone); 40]).expect("turns"));
    let ([was, now], arm) = a_step_of([1.0, 9.0], ARM, 0.0);
    let (kept, sways) = (Kept::default(), hung(a_step_of([0.0, 0.0], ARM, 3.0).1));
    let first = limbs_told(&of(still.clone()).carry(&sways[0], &sways[1], &kept));
    for _ in 0..100 {
        assert_eq!(limbs_told(&of(still.clone()).carry(&sways[0], &sways[1], &kept)), first, "what sways alone tells nothing");
    }
    let arm = hung(arm);
    let hangs = limbs_told(&of([was, now]).carry(&arm[0], &arm[1], &kept));
    assert_eq!(hangs, vec![Some((1, ARM)); 40], "all are looked at with the first step");
}

#[test]
fn where_nodes_hang_is_learnt_again_when_the_bones_change_places_and_not_where_they_rest() {
    let kept = Kept::resting_at((0..WIDE * TALL).map(|n| rests_at(n).map(|at| at as f32)).collect());
    let step = |image: usize, swapped: bool| {
        let limbs_at = |image: usize| {
            let turned = [4.0 * (0.13 * image as f64).sin(), 40.0 * (0.2 * image as f64).sin()];
            let mut bones = arm_and_torso(turned).to_vec();
            if swapped {
                bones.reverse();
            }
            bones
        };
        let [was, now] = [image - 1, image].map(limbs_at);
        let [stood, stands] = [(image - 1, &was), (image, &now)].map(|(image, limbs)| {
            let arm = &limbs[if swapped { limbs.len() - 1 - ARM } else { ARM }];
            Pose::of(&sleeve_in_the_wind(image, arm).iter().map(node).collect::<Vec<Node>>()).expect("turns")
        });
        let part = Part { now: now.into(), was: was.into() };
        let limbs = limbs_of(&[Whose { part: Some(part), ..whose(POSES, Some(true)) }], &[0]);
        let names = if swapped { [9, 4] } else { [4, 9] };
        limbs_told(&limbs.in_the_order_of(&names).carry(&stood, &stands, &kept))
    };
    let all = |limb: usize| vec![Some((1, limb)); WIDE * TALL];
    let last = (1..200).map(|image| step(image, false)).last();
    assert_eq!(last, Some(all(ARM)));
    let rests = kept.rests();
    let last = (200..240).map(|image| step(image, true)).last();
    assert_eq!(last, Some(all(1 - ARM)), "from the same arm, by its new number");
    assert_eq!(kept.rests(), rests);
}

#[test]
fn all_that_someone_wears_goes_on_or_none_of_it() {
    let (mut title, mut known, worn_by) = (dressed(3), None, all_going(2));
    title.of = vec![POSES, POSES + STANDS, POSES + STANDS];
    title.away = vec![2.0, 4.0];
    title.at_most = 2 * MANY;
    let mut goes = |image: usize| who_goes(&mut title, &mut known, image, &worn_by).0;
    assert_eq!([0, 1, 2, 3].map(&mut goes), [vec![], vec![], vec![0], vec![0]], "not the shirt alone where the trousers find no room");
}

#[test]
fn how_far_someone_is_counts_from_the_eye() {
    let mut pose = [0; POSE];
    let title = Title { away: vec![40.0], ..Title::new() };
    assert!(title.read(|image| (image.read_all)(&[(POSES, POSE)], &mut pose)));
    let from = |minus: Option<[f32; 3]>| People { minus, ..People::default() }.metres_to(&pose);
    assert!((from(Some([0.0, 0.0, -37.0])) - 3.0).abs() < 1e-6);
    assert_eq!([from(None), from(Some([f32::NAN; 3]))], [f64::INFINITY; 2]);
}

#[test]
fn who_wears_it_is_known_from_the_pose_its_bones_were_moved_by() {
    let (mut title, known) = after(4);
    title.poses(4, &hangs(4.0));
    let other = POSES + 0x40;
    title.lost = Some(other);
    let mut pose = [0; POSE];
    assert!(title.read(|image| (image.read_all)(&[(POSES, POSE)], &mut pose)));
    let stands = Some(bones::turn_and_place(&pose));
    let told_apart = [Whose { stands, ..whose(other, Some(true)) }];
    assert_eq!(title.goes_on(Some(&known), &told_apart).0.len(), 1, "the same person, told by another address");
    let not_told = [whose(other, Some(true))];
    assert_eq!(title.goes_on(Some(&known), &not_told).0, [], "it has to be read, and is not");
}

#[test]
fn the_cloth_is_looked_for_only_when_asked() {
    let seen = Seen { cloth: vec![cloth_of(CARDS, RINGS[0], 0)], ..Seen::default() };
    let part = RINGS[0] + 1_248..RINGS[0] + 2_304;
    assert_eq!(seen.number_beside_the_camera(&part), Some(NOW));
    assert_eq!(seen.beside_and_staying(), [RINGS[0]..RINGS[0] + RING]);
    assert!(super::super::may_stay(NOW));
    let other = Seen { views: vec![(711, Block { at: part.start, len: 16 }, 0)], ..seen };
    assert_eq!(other.number_beside_the_camera(&part), Some(711));
}

#[test]
fn cloth_that_several_lists_draw_is_known_once() {
    let list = |worn: &[(u64, usize, u64)]| Seen {
        cloth: worn.iter().map(|&(n, ring, of)| cloth_of(CARDS + 64 * n, RINGS[ring], of)).collect(),
        ..Seen::default()
    };
    let lists = [list(&[(0, 0, 0), (1, 0, 7)]), list(&[(1, 0, 0), (0, 0, 5), (2, 1, 0)]), list(&[(0, 1, 3), (0, 0, 9), (2, 1, 0)])];
    let all = Seen::joined(&lists);
    assert_eq!(all.cloth, list(&[(0, 0, 5), (1, 0, 7), (2, 1, 0), (0, 1, 3)]).cloth, "in turn, and with who wears it once that is told");
    assert_eq!(all.beside_and_staying(), [0, 1].map(|n| RINGS[n]..RINGS[n] + RING), "a list each");
}

#[test]
#[ignore = "times the cloth of a crowd, a second"]
fn what_the_cloth_of_a_crowd_takes() {
    const PEOPLE: usize = 120;
    const DRESSED: usize = 16;
    const EACH: usize = 2 * MANY;
    const DRAWN: usize = 24;
    let limbs = |t: f64| hangs(t).into_iter().cycle().take(PEOPLE).collect::<Vec<_>>().into();
    let mut rings: [Vec<Node>; 3] = from_fn(|_| vec![[0; 4]; RING as usize / NODE]);
    let cards: Vec<[u32; 16]> = (0..DRESSED * DRAWN).map(|n| card(FIRST + (n % DRESSED * EACH) as u32, EACH as u32)).collect();
    let stands = |n: usize| {
        let (one, away) = (1.0f32.to_bits(), (n as f32 + 2.0).to_bits());
        [one, 0, 0, 0, 0, one, 0, 0, 0, 0, one, 0, 0, 0, away, one]
    };
    let poses: Vec<[u32; 16]> = (0..PEOPLE).map(stands).collect();
    let of = |n: usize| poses[n].as_ptr() as u64;
    let bytes = |n: usize| from_fn(|at| poses[n][at / 4].to_le_bytes()[at % 4]);
    for (drawn, at_most) in [(DRESSED, usize::MAX), (DRESSED * DRAWN, usize::MAX), (DRESSED * DRAWN, NODES_AT_MOST)] {
        let (mut known, mut took) = (None, Vec::new());
        for image in 0..300 {
            let t = 2.0 * (image as f64 * 0.21).sin();
            let nodes: Vec<Node> = hangs(t).iter().map(node).cycle().take(DRESSED * EACH).collect();
            rings[image % 3][FIRST as usize..][..nodes.len()].copy_from_slice(&nodes);
            let [now, before] = [image % 3, (image + 2) % 3].map(|n| rings[n].as_ptr() as u64);
            let cloth = (0..drawn).map(|n| cloth_of(cards[n].as_ptr() as u64, now, of(n % DRESSED))).collect();
            let seen = Seen { cloth, rings: vec![([now, before], drawn as u32)], ..Seen::default() };
            let goes = |n: usize| {
                let (first, stands) = (n as u32, Some(bones::turn_and_place(&bytes(n))));
                Whose { first, stands, ..whose(of(n), Some(true)) }
            };
            let mut worn_by: Vec<Whose> = (0..PEOPLE).map(goes).collect();
            worn_by[1].part = Some(Part { now: limbs(t), was: limbs(t - 0.1) });
            let people = People { minus: Some([0.0; 3]), nodes_at_most: Some(at_most), ..people_of(&worn_by) };
            let (mut out, read_all) = (Vec::new(), crate::host::middle::read_all_for_test);
            let image_of = Image { tables: &[], blocks: &[], read_tables: &|_, _| false, read_all: &read_all, lends: None };
            let sums = counted(|| known = Some(patches(&image_of, &seen, AHEAD, known.as_ref(), people, &mut out)));
            if image > 20 && !out.is_empty() {
                took.push([TIME, TO_FIND, TO_CHOOSE, TO_READ, TO_MATCH, TO_WRITE, NODES].map(|of| sums[of] as f64 / 1e3));
            }
        }
        let half = |of: usize| {
            let mut each: Vec<f64> = took.iter().map(|sums| sums[of]).collect();
            each.sort_unstable_by(f64::total_cmp);
            each[each.len() / 2]
        };
        let [whole, find, choose, read, matched, write, nodes] = from_fn(half);
        println!(
            "== {} images, {drawn} cards, {:.0} nodes that go on: {whole:.1} us half the time, {find:.1} to find them, {choose:.1} to \
             choose, {read:.1} to read, {matched:.1} to match, {write:.1} to write",
            took.len(),
            1e3 * nodes
        );
    }
}

#[test]
#[ignore = "times the clothes of who the camera follows, a second"]
fn what_one_s_own_clothes_take() {
    const SHEETS: [usize; 3] = [190, 198, 270];
    const LIMBS: usize = 490;
    const HUNG: usize = 40;
    const IMAGES: usize = 600;
    let parts: Vec<Part> =
        (0..32).map(|t| Part { now: body(LIMBS, 4.0 + t as f64).into(), was: body(LIMBS, 3.0 + t as f64).into() }).collect();
    let told_at = |side: usize| {
        let pick = |t: usize, many: usize| {
            let limbs = if side == 0 { &parts[t].was } else { &parts[t].now };
            let own = |n: usize| about([0.0, 0.0, 1.0], [1.0, 0.2, 0.0], ((t + side + n) as f64).sin(), [0.0; 3]);
            (0..many).map(|n| node(&Motion::of(&limbs[n % HUNG * 7]).then(&Motion::of(&own(n))).bone())).collect::<Arc<[Node]>>()
        };
        (0..parts.len()).map(|t| SHEETS.map(|many| pick(t, many))).collect::<Vec<_>>()
    };
    let told = [told_at(0), told_at(1)];
    let poses =
        told.each_ref().map(|told| told.iter().map(|all| all.each_ref().map(|nodes| Pose::of(nodes).expect("turns"))).collect::<Vec<_>>());
    let half: Vec<Vec<Bone>> = parts
        .iter()
        .map(|part| (0..LIMBS).map(|n| part.now[n].further(&part.was[n], AHEAD).unwrap_or(part.now[n].clone())).collect())
        .collect();
    for round in 0..3 {
        let (mut took, kept) = ([const { Vec::new() }; 6], SHEETS.map(|_| Kept::default()));
        for image in 0..IMAGES {
            let (t, mut sums) = (image % parts.len(), [0.0; 4]);
            let mut since = Instant::now();
            let next = (t + 1) % parts.len();
            for sheet in 0..SHEETS.len() {
                let then = Pose::of(&told[1][next][sheet]).expect("turns");
                let steps = then.steps_since(&poses[1][t][sheet]);
                assert!(!steps.iter().any(|step| step.is_nan()));
                assert_eq!(poses[1][t][sheet].towards(&then, HALF, &told[1][t][sheet]).len(), SHEETS[sheet]);
            }
            took[5].push(since.elapsed().as_nanos() as f64 / 1e3);
            since = Instant::now();
            let mut ends = |of: usize| {
                sums[of] += since.elapsed().as_nanos() as f64 / 1e3;
                since = Instant::now();
            };
            let limbs = limbs_of(&[Whose { part: Some(parts[t].clone()), ..whose(POSES, Some(true)) }], &[0]);
            ends(0);
            for sheet in 0..SHEETS.len() {
                let [was, now] = [0, 1].map(|side| &poses[side][t][sheet]);
                let hung = limbs.carry(was, now, &kept[sheet]);
                ends(1);
                let (beside, _) = now.beside_their_limbs(was, &hung, AHEAD);
                ends(2);
                let posed = posed_from(told[1][t][sheet].clone(), [was, now], beside, hung);
                assert_eq!(posed.carried(|(_, n)| Some([parts[t].now[n].clone(), half[t][n].clone()])).len(), SHEETS[sheet]);
                ends(3);
            }
            (0..4).for_each(|of| took[of].push(sums[of]));
            took[4].push(sums[..4].iter().sum());
        }
        let told = |range: std::ops::Range<usize>| {
            took.each_ref().map(|took| {
                let mut some = took[range.clone()].to_vec();
                some.sort_by(f64::total_cmp);
                (some[some.len() / 2], some[some.len() * 95 / 100])
            })
        };
        for (what, range) in [("the first", 0..1), ("while it learns", 9..200), ("then", 400..IMAGES)] {
            let [limbs, hangs, beside, carried, all, half_way] = told(range);
            println!(
                "== round {round}, {what}: limbs {limbs:.1?}, which {hangs:.1?}, beside {beside:.1?}, carried {carried:.1?}, all {all:.1?} us, \
                 half way to the next {half_way:.1?}, median and 95th"
            );
        }
    }
}
