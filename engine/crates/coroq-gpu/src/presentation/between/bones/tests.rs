// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use super::super::Table;
use super::*;
use crate::submission::descriptor::create_cbv;
use crate::submission::tablefill::Described;

const KEPT: &str = "COROQ_TEST_BONES";
const ROOM: u64 = 0x4000_0000;
const CARDS: u64 = 0x1000_0000;
const POSES: u64 = 0x2000_0000;
const CARD: u32 = 128;
const NEXT: u32 = 1_000;
const HIP: Vector = [0.1, -0.05, 0.95];
const UP: Vector = [0.0, 0.0, 1.0];
const STANDS: Bone = Bone([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

type Card = [u32; CARD as usize / 4];

struct Title {
    pieces: Vec<Range<u64>>,
    room: Vec<Bone>,
    cards: Vec<(Card, u32)>,
    poses: Vec<[u8; POSE]>,
}

fn card(told: [u32; 4]) -> (Card, u32) {
    (from_fn(|n| n.checked_sub(TOLD_AT as usize / 4).and_then(|n| told.get(n)).copied().unwrap_or(0xDEAD_BEEF)), CARD)
}

fn read_with(piece: impl Fn(u64, &mut [u8]) -> bool, asked: &[(u64, usize)], mut into: &mut [u8]) -> bool {
    asked.iter().all(|&(at, len)| {
        let (part, rest) = std::mem::take(&mut into).split_at_mut(len);
        into = rest;
        piece(at, part)
    }) && into.is_empty()
}

fn nothing() -> Steps {
    Steps { only_its_own: true, ..Steps::default() }
}

fn steps(by: impl IntoIterator<Item = (u32, f32)>) -> Steps {
    Steps { by: by.into_iter().collect(), ..Steps::default() }
}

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

impl Title {
    fn new() -> Title {
        Title { pieces: Vec::new(), room: vec![STANDS; 4 * NEXT as usize], cards: Vec::new(), poses: Vec::new() }
    }

    fn puts(&mut self, at: u32, bones: &[Bone]) {
        self.room[at as usize..][..bones.len()].copy_from_slice(bones);
    }

    fn body(&mut self, at: u32, now: &[Bone], before: &[Bone]) {
        self.puts(NEXT + at, now);
        self.puts(at, before);
        self.cards.push(card([NEXT + at, at, now.len() as u32, now.len() as u32]));
    }

    fn seen(&self) -> Seen {
        let room = Block { at: ROOM, len: size_of_val(&self.room[..]) as u32 };
        let other = Block { at: ROOM + (1 << 32), len: 4 * BONE as u32 };
        let place = |n: usize| CARDS + (n * CARD as usize) as u64;
        let of = |n: usize| self.poses.get(n).map_or(0, |_| POSES + (n * POSE) as u64);
        let cards = self.cards.iter().enumerate().map(|(n, &(_, len))| (BODY, Block { at: place(n), len }, of(n)));
        Seen { bodies: [(BONES, other, 0), (BONES, room, 0)].into_iter().chain(cards).collect(), ..Seen::default() }
    }

    fn read<T>(&self, lost: impl Fn(u64) -> bool, of: impl FnOnce(&Image<'_>) -> T) -> T {
        let mut room = self.room.clone();
        let cards: Vec<u8> = self.cards.iter().flat_map(|(card, _)| card).flat_map(|word| word.to_le_bytes()).collect();
        let room = &*bytes_of(&mut room);
        let read = |at: u64, into: &mut [u8]| {
            let bytes = match at {
                ROOM.. => &room[(at - ROOM) as usize..],
                POSES.. => &self.poses.as_flattened()[(at - POSES) as usize..],
                _ => &cards[(at - CARDS) as usize..],
            };
            into.copy_from_slice(&bytes[..into.len()]);
            !lost(at)
        };
        let read_all = |asked: &[(u64, usize)], into: &mut [u8]| read_with(read, asked, into);
        of(&Image { tables: &[], blocks: &[], read_tables: &|_, _| false, read_all: &read_all, lends: None })
    }

    fn goes_on(&self, ahead: f32, known: Option<&Steps>) -> (Vec<Patch>, Steps) {
        self.goes_on_but(ahead, known, |_| false)
    }

    fn goes_on_but(&self, ahead: f32, known: Option<&Steps>, lost: impl Fn(u64) -> bool) -> (Vec<Patch>, Steps) {
        let mut out = Vec::new();
        let own = (&self.pieces[..], true);
        let steps = self.read(lost, |image| patches_among(image, &self.seen(), ahead, (known, None), own, &mut out));
        assert!(out.iter().all(Patch::stays), "nothing is to be put back");
        (out, steps)
    }

    fn told(&self, shown: &mut Steps) -> Vec<Patch> {
        let mut out = Vec::new();
        self.read(|_| false, |image| before(image, &self.seen(), shown, &mut out));
        out
    }

    fn drawn(&self, ahead: f32, known: &Steps) -> Vec<Bone> {
        let mut room = self.room.clone();
        for Patch { at, now, .. } in self.goes_on(ahead, Some(known)).0 {
            bytes_of(&mut room)[(at - ROOM) as usize..][..now.len()].copy_from_slice(&now);
        }
        room
    }

    fn moved_before(&self) -> Steps {
        steps(self.cards.iter().map(|(card, _)| (card[TOLD_AT as usize / 4 + 1], 1.0)))
    }
}

fn about(joint: Vector, axis: Vector, degrees: f64, slides: f64) -> Bone {
    let axis = axis.map(|n| n / length(axis));
    let turn = turned(axis, degrees.to_radians());
    Motion { push: from_fn(|row| joint[row] - dot(turn[row], joint) + axis[row] * slides), turn }.bone()
}

fn gap(one: &Bone, other: &Bone) -> f64 {
    one.0.iter().zip(other.0).map(|(a, b)| f64::from((a - b).abs())).fold(0.0, f64::max)
}

#[test]
fn a_limb_goes_on_about_its_joint() {
    let sized = |bone: Bone| Bone(from_fn(|n| if n % 4 == 3 { bone.0[n] } else { bone.0[n] * 1.04 }));
    for (degrees, off) in [(0.02, 1e-6), (1.0, 2e-4), (5.0, 4e-3), (8.0, 1e-5), (45.0, 1e-5), (110.0, 1e-5)] {
        let at = |step: f64| sized(about(HIP, [0.3, 1.0, -0.2], 20.0 + degrees * step, 0.01 * step));
        let mut title = Title::new();
        title.body(5, &[STANDS, at(1.0), at(1.0)], &[STANDS, at(0.0), at(1.0)]);
        for (ahead, off) in [(0.25_f32, off), (0.5, off), (1.0, 3.0 * off)] {
            let drawn = title.drawn(ahead, &title.moved_before());
            let found = gap(&drawn[NEXT as usize + 6], &at(1.0 + f64::from(ahead)));
            assert!(found <= off, "{degrees} degrees, {ahead} ahead: off by {found}");
            assert_eq!([drawn[NEXT as usize + 5], drawn[NEXT as usize + 7]], [STANDS, at(1.0)]);
            assert_eq!(drawn[..NEXT as usize], title.room[..NEXT as usize], "the pose before is not touched");
        }
    }
}

#[test]
fn what_stands_still_is_not_copied() {
    let mut title = Title::new();
    let pose = [about(HIP, UP, 30.0, 0.0); 4];
    let mut trembles = pose;
    trembles[2].0[3] += 2e-6;
    title.body(0, &pose, &pose);
    title.body(20, &trembles, &pose);
    title.cards.push(card([NEXT, NEXT, 4, 4]));
    let known = title.moved_before();
    assert!(title.goes_on(0.5, Some(&known)).0.is_empty());
    assert_eq!(title.goes_on(0.0, Some(&known)), (Vec::new(), nothing()));
}

#[test]
fn a_body_goes_on_only_when_it_goes_as_it_went_before() {
    let at = |degrees: f64| [about(HIP, [1.0, 0.0, 0.0], degrees, 0.0); 3];
    let turns = [0.0, 1.0, 2.5, 4.0, 4.0, 6.0, 7.0, 60.0, 61.0];
    let mut known: Option<Steps> = None;
    let mut went = Vec::new();
    for step in turns.windows(2) {
        let mut title = Title::new();
        title.body(10, &at(step[1]), &at(step[0]));
        let (patches, shown) = title.goes_on(0.5, known.as_ref());
        went.push(!patches.is_empty());
        known = Some(steps(shown.by.into_iter().map(|(now, step)| (now - NEXT, step))));
    }
    assert_eq!(went, [false, true, true, false, false, true, false, true]);
}

#[test]
fn bones_that_all_change_places_at_once_do_not_go_on() {
    let limb = |n: u32, step: f64| {
        about([0.03 * f64::from(n % 16), 0.0, 0.05 * f64::from(n)], [0.2, 1.0, 0.0], 3.0 * f64::from(n) + step, 0.0)
    };
    let worn = |step: f64, change: u32| from_fn::<Bone, 24, _>(|n| limb((n as u32 + change) % 24, step));
    let last = step(&worn(0.0, 0), &worn(-1.0, 0));
    let went = |now: [Bone; 24]| {
        let mut title = Title::new();
        title.body(0, &now, &worn(0.0, 0));
        let mut goes = false;
        let count = counted(|| goes = !title.goes_on(0.5, Some(&steps([(0, last)]))).0.is_empty());
        (step(&now, &worn(0.0, 0)) / 24.0, goes, count[Went::Leapt as usize])
    };
    let (moves, goes, _) = went(worn(8.0, 0));
    assert!(moves < AT_ONCE && moves > LEAP * last / 24.0 && goes, "a quick gesture goes on: {moves}");
    let (moves, goes, leaps) = went(worn(1.0, 5));
    assert!((AT_ONCE..FAR).contains(&moves) && !goes && leaps >= 1, "what he wears changes places: {moves}");
}

#[test]
fn bodies_that_touch_go_up_together_and_what_lies_between_is_the_title_s() {
    let at = |step: f64| about(HIP, [0.0, 1.0, 0.0], 9.0 * step, 0.0);
    let mut title = Title::new();
    title.room.fill(about([5.0; 3], [1.0, 1.0, 0.0], 77.0, 3.0));
    let bodies = [(300, 20), (0, 6), (6, 4), (10 + BRIDGED, 3), (14 + 2 * BRIDGED, 2)];
    for (from, bones) in bodies {
        title.body(from, &vec![at(1.0); bones], &vec![at(0.0); bones]);
    }
    let known = title.moved_before();
    title.cards.push(title.cards[0]);
    title.cards.push(card([NEXT + 302, 2, 5, 5]));
    let (patches, steps) = title.goes_on(0.5, Some(&known));
    let place = |from: u32, to: u32| (ROOM + u64::from(NEXT + from) * BONE as u64, (to - from) as usize * BONE);
    let found: Vec<_> = patches.iter().map(|patch| (patch.at, patch.now.len())).collect();
    assert_eq!(found, [place(0, 13 + BRIDGED), place(14 + 2 * BRIDGED, 16 + 2 * BRIDGED), place(300, 320)]);
    assert_eq!(steps.by.len(), bodies.len(), "each body is moved once, however many times it is drawn");
    let drawn = title.drawn(0.5, &known);
    for (n, bone) in drawn.iter().enumerate().skip(NEXT as usize) {
        let moves = bodies.iter().any(|&(from, bones)| ((NEXT + from) as usize..).take(bones).any(|bone| bone == n));
        assert!(if moves { gap(bone, &at(1.5)) < 1e-5 } else { *bone == title.room[n] }, "bone {n}");
    }
}

#[test]
fn a_bone_that_cannot_go_on_goes_with_the_one_that_moves_most_as_it_does() {
    let at = |step: f64| about(HIP, UP, 2.0 * step, 0.0);
    let flat = |step: f64| Bone(from_fn(|n| if n / 4 == 2 { 0.0 } else { about(HIP, UP, 30.0 * step, 0.0).0[n] }));
    let mirrored = |step: f64| Bone(from_fn(|n| at(step).0[n] * if n / 4 == 0 && step > 0.5 { -1.0 } else { 1.0 }));
    let leaves = |step: f64| about(HIP, UP, 0.0, 9.0 * step);
    let spins = |step: f64| about(HIP, UP, 150.0 * step, 0.0);
    let bones: [&dyn Fn(f64) -> Bone; 6] = [&at, &flat, &mirrored, &leaves, &spins, &at];
    let mut lost = at(1.0);
    lost.0[3] = f32::NAN;
    let mut title = Title::new();
    title.body(0, &bones.map(|bone| bone(1.0)), &bones.map(|bone| bone(0.0)));
    title.body(100, &[at(1.0), lost], &[at(0.0); 2]);
    let known = steps([(0, 1e3), (100, 1e3)]);
    let drawn = title.drawn(0.5, &known);
    let next = NEXT as usize;
    assert!([0, 5].iter().all(|n| gap(&drawn[next + n], &at(1.5)) < 1e-3));
    let on = Motion::of(&at(1.0)).undone().unwrap().then(&Motion::of(&at(1.5)));
    let beside = |bone: &Bone| Motion::of(bone).then(&on).bone();
    for n in 1..5 {
        let off = gap(&drawn[next + n], &beside(&title.room[next + n]));
        assert!(off < 1e-3, "bone {n} is {off} away from where those beside it take it");
    }
    assert_eq!(drawn[next + 100], title.room[next + 100], "a body with a bone that is nowhere is left alone");
}

#[test]
fn a_wheel_too_fast_to_follow_stays_on_its_axle_as_another_one_rolls() {
    let rolls = |axle: Vector, degrees: f64| about(axle, [1.0, 0.0, 0.0], -degrees, 0.0);
    let mut too_fast = 0;
    for (front, rear) in [([0.8, 1.4, 0.3], [-0.8, -1.5, 0.35]), ([1.1, 4.4, 0.5], [1.1, 5.7, 0.5])] {
        for (slow, fast) in [(10.0, 125.0), (45.0, 125.0), (45.0, 180.0), (80.0, 150.0), (110.0, 110.0), (110.0, 172.0)] {
            for start in (0..360).step_by(30).map(f64::from) {
                let pose = |step: f64| [STANDS, rolls(front, start + slow * step), rolls(rear, 2.0 * start + fast * step)];
                let mut title = Title::new();
                title.body(0, &pose(1.0), &pose(0.0));
                let drawn = title.drawn(0.5, &steps([(0, 1e3)]));
                for (n, axle) in [(1, front), (2, rear)] {
                    let off = length(from_fn(|k| Motion::of(&drawn[NEXT as usize + n]).carries(axle)[k] - axle[k]));
                    assert!(off < 1e-3, "wheel {n}, {slow} and {fast} degrees from {start}: {off} m off its axle");
                }
                too_fast += usize::from(drawn[NEXT as usize + 2] == title.room[NEXT as usize + 2]);
            }
        }
    }
    assert!(too_fast > 0, "none was too fast to follow");
}

#[test]
fn a_bone_too_fast_to_follow_goes_with_one_that_turns_as_it_does_or_stays() {
    let drawn = |now: &[Bone], before: &[Bone]| {
        let mut title = Title::new();
        title.body(0, now, before);
        title.drawn(0.5, &steps([(0, 1e3)]))[NEXT as usize..][..now.len()].to_vec()
    };
    let arm = |degrees: f64| about(HIP, UP, degrees, 0.0);
    let arms = drawn(&[STANDS, arm(114.0), arm(116.0)], &[STANDS, STANDS, STANDS]);
    let off = gap(&arms[2], &arm(116.0 + 57.0));
    assert!(off < 1e-3, "the end of the arm is {off} away from where the arm takes it");

    let rolls = |axle: Vector, degrees: f64| about(axle, [1.0, 0.0, 0.0], -degrees, 0.0);
    let [front, rear] = [[0.8, 1.4, 0.3], [-0.8, -1.5, 0.35]];
    let wheels = [rolls(front, 10.0), rolls(rear, 125.0)];
    assert_eq!(drawn(&wheels, &[STANDS, STANDS])[1], wheels[1], "no bone says where its axle goes");
}

#[test]
fn a_body_the_next_image_draws_from_the_same_place_is_put_back_for_it() {
    let at = |step: f64| about(HIP, UP, 2.0 * step, 0.0);
    let mut title = Title::new();
    title.body(0, &[at(1.0); 3], &[at(0.0); 3]);
    title.body(9, &[at(1.0); 2], &[at(0.0); 2]);
    title.body(40, &[at(1.0); 5], &[at(0.0); 5]);
    title.body(90, &[at(1.0); 4], &[at(1.0); 4]);
    let (patches, mut shown) = title.goes_on(0.5, Some(&title.moved_before()));
    assert_eq!((patches.len(), shown.left.len()), (1, 3));
    title.cards[0] = card([2 * NEXT, NEXT, 3, 3]);
    title.cards.swap_remove(2);
    title.cards.push(title.cards[1]);
    let place = |from: u32| ROOM + u64::from(NEXT + from) * BONE as u64;
    let as_drawn = bytes_of(&mut [at(1.0); 2]).to_vec();
    assert_eq!(title.told(&mut shown), [Patch { at: place(9), was: Bytes::default(), now: as_drawn.into() }]);
    assert!(title.told(&mut shown).is_empty(), "once is enough");
    title.cards = vec![card([NEXT + 40, NEXT + 40, 5, 5])];
    assert_eq!(title.told(&mut shown).len(), 1, "whatever it says of the pose before");
    assert!(title.told(&mut Steps::default()).is_empty());
}

#[test]
fn bones_the_title_writes_for_another_image_are_not_written_over() {
    let at = |step: f64| about(HIP, UP, 2.0 * step, 0.01 * step);
    let limbs = |step: f64| [at(step), about(HIP, [1.0, 0.0, 0.0], 40.0, step), at(-step), STANDS];
    let place = |piece: u32, bone: u32| piece * NEXT + bone;
    let lies = |piece: u32| ROOM + u64::from(place(piece, 0)) * BONE as u64..ROOM + u64::from(place(piece + 1, 0)) * BONE as u64;
    let (before, own, next, kept) = (0, 1, 2, 3);
    let shown = |pieces: Vec<Range<u64>>| {
        let mut title = Title { pieces, ..Title::new() };
        for bone in [0, 10, 20] {
            title.body(bone, &limbs(1.0), &limbs(0.0));
        }
        title.puts(place(next, 6), &limbs(5.0));
        let elsewhere = [((before, 40), (next, 40)), ((next, 4), (own, 40)), ((kept, 7), (before, 60))];
        for (now, was) in elsewhere.map(|(now, was)| (place(now.0, now.1), place(was.0, was.1))) {
            title.cards.push(card([now, was, 4, 4]));
        }
        title.puts(place(before, 40), &limbs(3.0));
        title.puts(place(kept, 7), &limbs(4.0));
        let known = steps(title.cards.iter().flat_map(|(card, _)| [card[12], card[13]]).map(|bone| (bone, 1e3)));
        let mut drawn = Vec::new();
        let counted = counted(|| drawn = title.drawn(0.5, &known));
        let goes = |bone: &u32| drawn[*bone as usize] != title.room[*bone as usize];
        let moved = [place(own, 0), place(own, 10), place(own, 20)].iter().all(goes);
        assert!(moved, "what this image poses goes half a step on");
        let torn = (0..4).any(|bone| goes(&place(next, 6 + bone)));
        let others = [place(before, 40), place(kept, 7)].iter().any(goes);
        let remembered = title.goes_on(0.5, Some(&known)).1.by;
        let known_next = title.cards.iter().all(|(card, _)| remembered.contains_key(&card[12]));
        assert!(known_next, "how each went is known for the next image");
        (torn, others, from_fn::<u64, 3, _>(|n| counted[NOT_ITS_OWN + n]))
    };
    assert_eq!(shown(Vec::new()), (true, true, [0; 3]), "a body of the next image drawn from there is torn");
    assert_eq!(shown((0..3).map(lies).collect()), (false, false, [1; 3]));
}

#[test]
fn the_place_of_an_image_is_the_one_most_of_its_bones_lie_in() {
    let at = |step: f64| about(HIP, UP, 2.0 * step, 0.0);
    let mut title = Title::new();
    title.body(0, &[at(1.0); 3], &[at(0.0); 3]);
    title.puts(2 * NEXT, &[at(1.0)]);
    title.cards.push(card([2 * NEXT, 20, 1, 1]));
    let from = |piece: u32| ROOM + u64::from(piece * NEXT) * BONE as u64;
    title.pieces = (0..3).map(|piece| from(piece)..from(piece + 1)).collect();
    let known = steps([(0, 1e3), (20, 1e3)].into_iter());
    let moved: Vec<_> = title.goes_on(0.5, Some(&known)).0.iter().map(|patch| patch.at).collect();
    assert_eq!(moved, [from(1)], "one body each, and the longer one tells");
}

#[test]
fn an_image_that_draws_little_of_its_own_still_knows_its_place() {
    const LONG: usize = 40;
    let at = |step: f64| about(HIP, UP, 2.0 * step, 0.0);
    let from = |piece: u32| ROOM + u64::from(piece * NEXT) * BONE as u64;
    let late = |image: u32| match image { 8 | 9 => 1, 10 => 2, _ => 0 };
    let told_by_those_before = Cell::new(0);
    let shown = |remembers: bool, late: &dyn Fn(u32) -> u32, images: &[u32]| {
        let (mut known, mut places) = (Steps::default(), Vec::new());
        for &image in images {
            let mut title = Title::new();
            title.pieces = (0..3).map(|piece| (image + 1 + piece) % 3).map(|piece| from(piece)..from(piece + 1)).collect();
            let before = |images: u32| (image - images) % 3 * NEXT;
            for (bone, bones, late) in [(0, 2, 0), (100, LONG, late(image))] {
                title.puts(before(late) + bone, &vec![at(f64::from(image - late)); bones]);
                title.puts(before(late + 1) + bone, &vec![at(f64::from(image - late) - 1.0); bones]);
                title.cards.push(card([before(late) + bone, before(late + 1) + bone, bones as u32, bones as u32]));
            }
            known.by = title.moved_before().by;
            if !remembers {
                known.filled.clear();
            }
            let mut goes = Default::default();
            let counted = counted(|| goes = title.goes_on(0.5, Some(&known)));
            let (moved, steps) = goes;
            told_by_those_before.update(|images| images + counted[TOLD_BY_THOSE_BEFORE]);
            let piece = |patch: &Patch| ((patch.at - ROOM) / (u64::from(NEXT) * BONE as u64)) as u32;
            let mut there: Vec<_> = moved.iter().map(|patch| (image + 3 - piece(patch)) % 3).collect();
            there.dedup();
            places.push((image, there));
            known = steps;
        }
        places.retain(|(_, there)| there != &[0]);
        places
    };
    let images: Vec<u32> = (3..13).collect();
    for remembers in [false, true] {
        assert!(shown(remembers, &|_| 0, &images).is_empty(), "each image moves what is posed in its own place");
    }
    let misled = [(8, vec![1]), (9, vec![1]), (10, vec![2])];
    assert_eq!(shown(false, &late, &images), misled, "the longest body drawn, posed for an image before, misleads");
    assert_eq!(told_by_those_before.get(), 0);
    assert!(shown(true, &late, &images).is_empty(), "the images before tell where this one lies");
    assert_eq!(told_by_those_before.get(), 3, "each of the three is counted");
    let one_left_out: Vec<u32> = (3..60).chain(61..80).collect();
    assert!(shown(false, &|_| 0, &one_left_out).is_empty());
    let lost: Vec<_> = shown(true, &|_| 0, &one_left_out).into_iter().map(|(image, there)| (image, there.is_empty())).collect();
    let known_again = lost.iter().all(|&(image, none)| none && (61..68).contains(&image));
    assert!(!lost.is_empty() && known_again, "a place left out holds the bodies back for a few images: {lost:?}");
}

#[test]
fn a_body_posed_in_no_piece_of_the_title_s_images_stays() {
    let at = |step: f64| about(HIP, UP, 2.0 * step, 0.0);
    let mut title = Title::new();
    title.body(0, &[at(1.0); 3], &[at(0.0); 3]);
    let known = title.moved_before();
    assert_eq!(title.goes_on(0.5, Some(&known)).0.len(), 1);
    title.pieces = vec![0..1, ROOM..ROOM + u64::from(NEXT) * BONE as u64];
    assert!(title.goes_on(0.5, Some(&known)).0.is_empty());
}

const READ_BACK_FROM: [&str; 2] = ["the card", "the title"];

#[test]
fn a_step_is_taken_from_the_title_s_own_pose_not_from_the_one_shown_between() {
    let at = |step: f64| about(HIP, UP, 0.5 * step, 0.05 * step);
    for from in READ_BACK_FROM {
        let mut title = Title::new();
        title.body(0, &[at(1.0); 3], &[at(0.0); 3]);
        let mut known = title.moved_before();
        for image in 1..4 {
            let place = |image: u32| (image % 4) * NEXT;
            let shown = title.drawn(0.5, &known);
            let there = &shown[place(image) as usize..][..3];
            there.iter().for_each(|bone| assert!(gap(bone, &at(f64::from(image) + 0.5)) < 1e-4, "image {image}: {bone:?}"));
            let counted = counted(|| known = title.goes_on(0.5, Some(&known)).1);
            let blurs = counted[BLURRED] as f64 / counted[BLURRED + 1] as f64;
            let as_blurred = image == 1 && counted[FROM_THE_TITLE] == 0 || (blurs - 1.0).abs() < 0.02;
            assert!(as_blurred, "image {image}, read back from {from}: {blurs} of the title's blur");
            if from == READ_BACK_FROM[0] {
                title.room = shown;
            }
            title.puts(place(image + 1), &[at(f64::from(image + 1)); 3]);
            title.cards = vec![card([place(image + 1), place(image), 3, 3])];
        }
    }
}

#[test]
fn a_body_that_sets_off_is_counted_when_it_is_less_blurred_than_in_both_images_beside() {
    let at = |step: f64| about(HIP, UP, 0.1 * step, 0.02 * step);
    for (steps, sharper) in [([0.0, 1.0, 2.0, 3.0], 0), ([0.0, 1.0, 3.0, 7.0], 1), ([0.0, 4.0, 7.0, 9.0], 0)] {
        for from in READ_BACK_FROM {
            let mut title = Title::new();
            title.body(0, &[at(steps[1]); 3], &[at(steps[0]); 3]);
            let mut known = title.moved_before();
            let told = [1, 2, 3].map(|image| {
                let place = |image: usize| (image % 4) as u32 * NEXT;
                let shown = title.drawn(0.5, &known);
                let counted = counted(|| known = title.goes_on(0.5, Some(&known)).1);
                if from == READ_BACK_FROM[0] {
                    title.room = shown;
                }
                if image < 3 {
                    title.puts(place(image + 1), &[at(steps[image + 1]); 3]);
                    title.cards = vec![card([place(image + 1), place(image), 3, 3])];
                }
                counted[SHARPER]
            });
            assert_eq!(told, [0, 0, sharper], "{steps:?}, read back from {from}");
        }
    }
}

#[test]
fn a_card_that_tells_of_no_body_is_left_alone() {
    let at = |step: f64| about(HIP, UP, 2.0 * step, 0.0);
    let mut title = Title::new();
    title.body(0, &[at(1.0)], &[at(0.0)]);
    title.body(50, &[at(1.0)], &[at(0.0)]);
    title.cards[1].1 = TOLD_AT as u32 + TOLD as u32 - 1;
    let last = title.room.len() as u32;
    title.cards.extend([[last - 1, 3, 2, 2], [3, last - 1, 2, 2], [u32::MAX, 3, u32::MAX, 1], [8, 9, 0, 0]].map(card));
    let known = title.moved_before();
    let (patches, steps) = title.goes_on(0.5, Some(&known));
    assert_eq!((patches.len(), steps.by.len()), (1, 1));
    let mut boneless = title.seen();
    boneless.bodies.retain(|(name, ..)| *name == BODY);
    let read_all = |_: &[(u64, usize)], _: &mut [u8]| unreachable!("there are no bones to read");
    let image = Image { tables: &[], blocks: &[], read_tables: &|_, _| false, read_all: &read_all, lends: None };
    assert_eq!(super::patches(&image, &boneless, 0.5, Some(&known), None, &mut Vec::new()), nothing());
}

#[test]
fn bones_that_cannot_be_read_stay_and_are_told() {
    let at = |step: f64| about(HIP, UP, 2.0 * step, 0.0);
    let mut title = Title::new();
    title.body(0, &[at(1.0)], &[at(0.0)]);
    let known = title.moved_before();
    let told = counted(|| {
        for lost in [CARDS + TOLD_AT, ROOM, ROOM + u64::from(NEXT) * BONE as u64] {
            assert_eq!(title.goes_on_but(0.5, Some(&known), |at| at == lost), (Vec::new(), nothing()));
        }
    });
    assert!(told[UNREAD] >= 3 && told[IMAGES] >= 3);
    assert!(!title.goes_on(0.5, Some(&known)).0.is_empty());
}

#[test]
fn the_bones_are_looked_for_only_when_asked() {
    let layout = [0, 0, 3 << 24, 0, 0, 0, BONES, 1 << 16 | BODY, 2 << 16 | 282];
    let mut table = [[0u64; 4]; 3];
    for (record, at) in table.iter_mut().zip([0x4000, 0x5000, 0x6000]) {
        create_cbv(std::ptr::null_mut(), &[at, 1 << 9, 0x200, 0], record.as_mut_ptr() as u64);
    }
    let tables = [Table { at: table.as_ptr() as u64, described: Described::Transient(layout.as_ptr() as u64) }];
    let read = |at: u64, into: &mut [u8]| {
        into.copy_from_slice(unsafe { std::slice::from_raw_parts(at as *const u8, into.len()) });
        true
    };
    let read_tables = |asked: &[(u64, usize)], into: &mut [u8]| read_with(read, asked, into);
    let image = Image { tables: &tables, blocks: &[], read_tables: &read_tables, read_all: &|_, _| false, lends: None };
    let seen = image.seen().expect("the table is read");
    let names: Vec<u32> = seen.bodies.iter().map(|(name, ..)| *name).collect();
    assert_eq!(seen.objects.len(), 1);
    assert_eq!(names, if middle_image::brings(SWITCH) { NAMES } else { &[] });
}

#[test]
fn the_bones_of_kept_images() {
    let Ok(file) = std::env::var(KEPT) else { return };
    let kept = std::fs::read(file).expect("the bones of some images");
    let word = |at: usize| u32::from_le_bytes(from_fn(|n| kept[at + n]));
    let (mut at, bones, mut shown) = (8, word(4) as usize, None);
    for _ in 0..word(0) {
        let cards = word(at) as usize;
        let told = |n: usize| card(from_fn(|k| word(at + 4 + 16 * n + 4 * k)));
        let mut title = Title { room: vec![STANDS; bones], cards: (0..cards).map(told).collect(), ..Title::new() };
        at += 4 + 16 * cards;
        bytes_of(&mut title.room).copy_from_slice(&kept[at..][..bones * BONE]);
        at += bones * BONE;
        let (seen, everything) = (title.seen(), title.moved_before());
        for (which, known) in [("what is known", shown.as_ref()), ("all as if they moved before", Some(&everything))] {
            let (mut spent, mut out) = (Vec::new(), Vec::new());
            let told = title.read(
                |_| false,
                |image| {
                    counted(|| {
                        for _ in 0..200 {
                            out.clear();
                            let start = Instant::now();
                            patches(image, &seen, 0.5, known, None, &mut out);
                            spent.push(start.elapsed().as_secs_f64() * 1e6);
                        }
                    })
                },
            );
            spent.sort_by(f64::total_cmp);
            let [on, nowhere, unknown, leapt, bones, places, bytes, ..] = told.map(|sum| sum as f64 / 200.0);
            println!(
                "{cards} cards, {which}: {on} bodies go on ({bones} bones, {:.1} KB in {places} places), {nowhere} stand \
                 still, {unknown} did not move before, {leapt} leap; {:.0} us",
                bytes / 1024.0,
                spent[100],
            );
        }
        let mut next = title.goes_on(0.5, shown.as_ref()).1;
        let left = next.left.len();
        let start = Instant::now();
        let back = title.told(&mut next).len();
        println!("{left} bodies left as drawn, {back} put back were they drawn again; {:?}", start.elapsed());
        shown = Some(next);
    }
}

#[test]
fn a_bone_that_stretches_as_it_turns_does_not_stay_behind_the_others() {
    let joint = [0.18, -0.04, 1.42];
    for (degrees, wider) in [(6.0, 0.02), (14.0, 0.06), (14.0, -0.06), (30.0, 0.1), (70.0, 0.05)] {
        let turns = |step: f64| about(joint, [0.2, 1.0, 0.1], 10.0 + degrees * step, 0.0);
        let stretches = |step: f64| {
            let wide = 1.0 + wider * step;
            let stretch = Motion { turn: [[wide, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], push: [joint[0] * (1.0 - wide), 0.0, 0.0] };
            stretch.then(&Motion::of(&turns(step))).bone()
        };
        let mut title = Title::new();
        title.body(0, &[turns(1.0), stretches(1.0), turns(1.0)], &[turns(0.0), stretches(0.0), turns(0.0)]);
        let drawn = title.drawn(0.5, &steps([(0, 1e3)]));
        let skin = [joint[0] + 0.06, joint[1] + 0.05, joint[2] + 0.04];
        let at = |bone: &Bone| Motion::of(&STANDS).then(&Motion::of(bone)).carries(skin);
        let [beside, found, wanted, before] = [&drawn[NEXT as usize], &drawn[NEXT as usize + 1], &stretches(1.5), &stretches(1.0)].map(at);
        let apart = |one: Vector, other: Vector| length(from_fn(|n| one[n] - other[n]));
        assert!(apart(found, wanted) < 2.5e-3, "{degrees} degrees, {wider} wider: {} m from where it goes", apart(found, wanted));
        assert!(apart(found, before) > 0.5 * apart(wanted, before), "it does not stay");
        assert!(apart(found, beside) < 0.02, "the skin does not open: {} m", apart(found, beside));
    }
}

#[test]
fn the_parts_of_a_character_go_on_together_or_not_at_all() {
    let at = |degrees: f64| [about(HIP, [1.0, 0.0, 0.0], degrees, 0.0); 3];
    let pose = |(n, seen_from): (u8, u8)| from_fn(|at| if at < POSE - 16 { n } else { seen_from });
    let mixed = |of_the_first: [f64; 4]| {
        let mut title = Title::new();
        for (n, degrees) in of_the_first.into_iter().chain([2.0]).enumerate() {
            title.body(20 * n as u32, &at(degrees), &at(0.0));
        }
        title.poses = [(1, 1), (1, 7), (1, 1), (1, 9), (2, 1)].map(pose).to_vec();
        let known = steps([(0, 0.01), (20, 0.01), (40, 0.01), (60, 0.01), (80, 0.01)]);
        let mut told = Vec::new();
        let count = counted(|| told = (0..5).filter(|n| title.goes_on(0.5, Some(&known)).1.left.contains_key(&(NEXT + 20 * n))).collect());
        (told, count[AS_ONE])
    };
    assert_eq!(mixed([2.0; 4]).0, [0, 1, 2, 3, 4]);
    for quicker in 0..4 {
        let (told, apart) = mixed(from_fn(|n| if n == quicker { 14.0 } else { 2.0 }));
        assert_eq!(told, [0, 1, 2, 3, 4], "part {quicker} sets off at once and the others with it");
        let (told, again) = mixed(from_fn(|n| if n == quicker { 80.0 } else { 2.0 }));
        assert_eq!(told, [4], "part {quicker} is thrown elsewhere: none of them guesses, and the other character does not mind");
        assert!(again >= 1 && apart < 1 << 20);
    }
}

pub(crate) fn a_body_that_walks() -> (Seen, [Vec<u32>; 2]) {
    let at = |step: f64| [about(HIP, UP, 3.0 * step, 0.0); 4];
    let words = |bones: [Bone; 4]| bones.into_iter().flat_map(|bone| bone.0).map(f32::to_bits);
    let (room, (told, len)) = (words(at(0.0)).chain(words(at(1.0))).collect::<Vec<u32>>(), card([4, 0, 4, 4]));
    let memory = [room, told.to_vec()];
    let [room, told] = memory.each_ref().map(|words| words.as_ptr() as u64);
    let room = Block { at: room, len: size_of_val(&memory[0][..]) as u32 };
    (Seen { bodies: vec![(BONES, room, 0), (BODY, Block { at: told, len }, 0)], ..Seen::default() }, memory)
}

#[test]
fn how_each_body_strode_is_known_even_when_no_image_was_drawn() {
    let at = |step: f64| about(HIP, UP, 3.0 * step, 0.0);
    let mut title = Title::new();
    title.body(0, &[at(1.0); 4], &[at(0.0); 4]);
    title.body(30, &[at(1.0); 2], &[at(1.0); 2]);
    let alone = title.read(|_| false, |image| strode(image, &title.seen(), None)).unwrap();
    let drawn = title.goes_on(0.5, Some(&title.moved_before())).1;
    assert_eq!(alone.by, drawn.by);
    assert!(alone.left.is_empty() && alone.by[&NEXT] > 0.0);
    let mut after = Title::new();
    after.puts(NEXT, &[at(1.0); 4]);
    after.puts(2 * NEXT, &[at(2.0); 4]);
    after.cards.push(card([2 * NEXT, NEXT, 4, 4]));
    assert!(after.goes_on(0.5, None).0.is_empty());
    assert!(!after.goes_on(0.5, Some(&alone)).0.is_empty(), "the image after goes on with it");
    assert!(title.read(|at| at == ROOM, |image| strode(image, &title.seen(), None)).is_none());
}
