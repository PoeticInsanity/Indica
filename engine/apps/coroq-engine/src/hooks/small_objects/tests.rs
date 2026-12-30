// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::title_image::{self, with_pages, write};
use super::views::{
    A_CONE, A_LAMP, AT, BIT, HALF_WIDTH, HEIGHT, IN_USE, KIND, LAMP, LAMP_AT, LAMPS, LAMPS_OF_THE_VIEWS, Measure, OPENING,
    PERSPECTIVE, PHASES, POINTS, UPRIGHT, View,
};
use super::kept::{A_KEPT_ONE, HOW_MANY, NUMBERS, SEEN_BY};
use super::*;

static ONE_TITLE_AT_A_TIME: Mutex<()> = Mutex::new(());

const COUNT: usize = 8;
const FAR: View = View { kind: PICTURE, measure: Measure::From { at: [100.0, 0.0, 0.0], pixels: 1000.0 }, limit: 1.0 };
const SUN: View = View { kind: SUN_SHADOWS, measure: Measure::Cascades([0.01, 0.1, 0.5, 2.0]), limit: 2.0 };

#[repr(C, align(32))]
struct Memory<const LEN: usize>([u8; LEN]);

impl<const LEN: usize> Memory<LEN> {
    fn empty() -> Box<Self> {
        Box::new(Memory([0; LEN]))
    }

    fn put(&mut self, at: usize, bytes: &[u8]) {
        self.0[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn at(&self) -> usize {
        self.0.as_ptr() as usize
    }

    fn number(&self, at: usize) -> u64 {
        u64::from_le_bytes(self.0[at..at + 8].try_into().expect("eight bytes"))
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Scene {
    middle: [[f32; COUNT]; 3],
    half: [[f32; COUNT]; 3],
    cascades: [u32; COUNT],
    hidden: [u64; COUNT],
    outside: [u64; COUNT],
}

const NO_SHAPE: f32 = f32::INFINITY;

impl Scene {
    fn of(shapes: [(f32, f32); COUNT]) -> Scene {
        let mut scene = Scene {
            middle: [[0.0; COUNT]; 3],
            half: [[0.0; COUNT]; 3],
            cascades: [0xF; COUNT],
            hidden: [0; COUNT],
            outside: [0; COUNT],
        };
        for (k, (away, across)) in shapes.into_iter().enumerate() {
            scene.middle[k % 3][k] = away;
            scene.middle[0][k] += 100.0;
            scene.half[(k + 1) % 3][k] = across / 2.0;
        }
        scene
    }

    fn arrays(&mut self) -> [usize; 0x18] {
        let mut arrays = [0; 0x18];
        for (at, of) in sizes::MIDDLE.into_iter().zip(&self.middle).chain(sizes::HALF.into_iter().zip(&self.half)) {
            arrays[at / 8] = of.as_ptr() as usize;
        }
        arrays[sizes::CASCADES / 8] = self.cascades.as_mut_ptr() as usize;
        arrays[sizes::HIDDEN / 8] = self.hidden.as_ptr() as usize;
        arrays[sizes::OUTSIDE / 8] = self.outside.as_mut_ptr() as usize;
        arrays
    }

    fn looked(&mut self, count: usize, hides: bool, bit: usize, view: &View) -> Met {
        let mut walked = Memory::<0x240>::empty();
        walked.0[sizes::HIDDEN_ONES_ARE_KNOWN] = u8::from(hides);
        let arrays = self.arrays();
        unsafe { Objects::of(walked.at(), arrays.as_ptr() as usize, count as u32).look(bit, view) }
    }
}

const SHAPES: [(f32, f32); COUNT] =
    [(100.0, 0.09), (100.0, 0.11), (1000.0, 0.9), (1000.0, 1.9), (10.0, 0.03), (500.0, 0.0), (500.0, NO_SHAPE), (200.0, 0.1)];

#[test]
fn an_object_under_the_limit_leaves_this_view_alone_and_only_then() {
    let mut scene = Scene::of(SHAPES);
    scene.outside[7] = 1 << 5;
    let before = scene.clone();
    let met = scene.looked(COUNT, false, 5, &FAR);
    assert_eq!(met, Met { seen: 7, under: [2, 4, 5], left_out: 2 });
    assert_eq!(scene.outside, [1 << 5, 0, 1 << 5, 0, 0, 0, 0, 1 << 5]);
    assert_eq!(Scene { outside: before.outside, ..scene.clone() }, before, "nothing else is written");
    assert_eq!(scene.looked(COUNT, false, 5, &FAR), Met { seen: 5, under: [0, 2, 3], left_out: 0 });

    let mut scene = before.clone();
    let counted = scene.looked(COUNT, false, 5, &View { limit: 0.0, ..FAR });
    assert_eq!((counted, scene), (Met { left_out: 0, ..met }, before.clone()), "counted, and left as it was");

    let mut scene = before.clone();
    scene.hidden = [1 << 5, 0, 0, 1 << 5, 0, 0, 0, 0];
    assert_eq!(scene.looked(COUNT, true, 5, &FAR), Met { seen: 5, under: [1, 2, 3], left_out: 1 });
    assert_eq!(scene.outside[..3], [0, 0, 1 << 5], "what hides behind something is not drawn already");

    let mut scene = before.clone();
    assert_eq!(scene.looked(2, false, 5, &FAR), Met { seen: 2, under: [1, 2, 2], left_out: 1 });
    assert_eq!(scene.looked(3, false, 6, &View { measure: Measure::Flat(10.0), ..FAR }).under, [1, 2, 2]);
    scene.half[1][0] = f32::NAN;
    assert_eq!(scene.looked(1, false, 7, &FAR), Met { seen: 1, ..Met::NONE });
}

#[test]
fn a_shadow_too_small_for_a_cascade_stays_in_the_sharper_ones() {
    let across = [0.015, 0.15, 0.9, 1.1, 3.0, 5.0, 0.0, 9.0];
    let mut scene = Scene::of(across.map(|across| (50.0, across)));
    scene.cascades = [0xF, 0xF, 0xF, 0xC, 0x8, 0x8, 0xF, 0x1_0000];
    let met = scene.looked(COUNT, false, 9, &SUN);
    assert_eq!(met, Met { seen: 4 + 4 + 4 + 2 + 1 + 1 + 4, under: [7, 11, 13], left_out: 11 });
    assert_eq!(scene.cascades, [0, 0x1, 0x3, 0x4, 0, 0x8, 0xF, 0x1_0000]);
    assert_eq!(scene.outside, [1 << 9, 0, 0, 0, 1 << 9, 0, 0, 0]);
}

#[test]
fn the_title_makes_these_calls() {
    for Call { at, bytes, to } in [PREPARED].into_iter().chain(KEPT) {
        title_image::assert_holds(at, &bytes);
        title_image::assert_aims(&[(to, at + 1, 0)]);
    }
    assert_eq!(title_image::BUILD, IMAGE);
}

fn a_title() -> usize {
    const SUN_POINTS: usize = 0x84E_27B0;
    let page = |rva: usize| rva & !0xFFF..(rva & !0xFFF) + 0x1000;
    let calls = [&PREPARED, &KEPT[0], &KEPT[1]].into_iter().flat_map(|call| [call.at, call.to]);
    let mut pages: Vec<_> = calls.chain([SUN_POINTS, SUN_POINTS + 0x3360, 0x852_7A90, PHASES]).map(page).collect();
    pages.push(0x84B_E000..0x84C_F000);
    let base = with_pages(PHASES + 0x1000, &pages);
    [PREPARED].iter().chain(&KEPT).for_each(|call| write(base + call.at, &call.bytes));
    write(base + PREPARED.to, &[0xC3]);
    let keep_all_four = [
        0x4C, 0x8B, 0x54, 0x24, 0x28, 0x49, 0x89, 0x0A, 0x49, 0x89, 0x52, 0x08, 0x4D, 0x89, 0x42, 0x10, 0x45, 0x89, 0x4A, 0x18,
        0xC3,
    ];
    KEPT.iter().for_each(|call| write(base + call.to, &keep_all_four));
    for (k, metres) in [0.001f32, 0.008, 0.04, 0.2, 0.002, 0.016, 0.08, 0.4].into_iter().enumerate() {
        write(base + SUN_POINTS + 0x3360 * (k / 4) + 4 * (k % 4), &metres.to_le_bytes());
    }
    base
}

type Phase = Memory<0x1640>;

fn a_phase(kind: usize, bit: u32, at: [f32; 3], lines: f32) -> Box<Phase> {
    let mut phase = Phase::empty();
    phase.put(KIND, &(kind as u32).to_le_bytes());
    phase.put(BIT, &bit.to_le_bytes());
    phase.0[IN_USE] = 1;
    phase.0[PERSPECTIVE] = 1;
    phase.put(OPENING, &90.0f32.to_le_bytes());
    phase.put(HEIGHT, &lines.to_le_bytes());
    phase.put(AT, &at.map(f32::to_le_bytes).concat());
    phase
}

struct Listed {
    _of: Vec<usize>,
    _list: Box<[usize; 2]>,
}

fn list(base: usize, phases: &[&Phase]) -> Listed {
    let of: Vec<usize> = phases.iter().map(|phase| phase.at()).chain([0]).collect();
    let list = Box::new([of.as_ptr() as usize, of.len()]);
    write(base + PHASES, &(list.as_ptr() as usize).to_le_bytes());
    Listed { _of: of, _list: list }
}

fn a_lamp(base: usize, view: usize, which: i32, cone: Option<f32>, at: [f32; 3], points: u16) {
    write(base + LAMPS_OF_THE_VIEWS + 4 * view, &which.to_le_bytes());
    let lamp = base + LAMPS + A_LAMP * which.unsigned_abs() as usize;
    write(lamp, &cone.map_or(1, |_| A_CONE).to_le_bytes());
    write(lamp + HALF_WIDTH, &cone.unwrap_or(0.0).to_le_bytes());
    write(lamp + LAMP_AT, &at.map(f32::to_le_bytes).concat());
    write(lamp + POINTS, &points.to_le_bytes());
}

fn everywhere(under: f32, shown: u32) -> Asked {
    Asked { under, kinds: kinds(None).expect("every view"), shown }
}

#[test]
fn each_view_is_measured_from_where_it_looks() {
    let base = a_title();
    let asked = everywhere(4.0, 2160);
    let cascades = [0.001, 0.008, 0.04, 0.2];
    let picture = a_phase(PICTURE, 3, [1.0, 2.0, 3.0], 1080.0);
    let [mut round, mut cone, mut none] = [7, 8, 9].map(|bit| a_phase(LAMP_SHADOWS, bit, [0.0; 3], 0.0));
    round.put(LAMP, &2u32.to_le_bytes());
    cone.put(LAMP, &5u32.to_le_bytes());
    none.put(LAMP, &6u32.to_le_bytes());
    a_lamp(base, 2, 11, None, [5.0, 6.0, 7.0], 512);
    a_lamp(base, 5, 85, Some(0.5), [8.0, 9.0, 1.0], 256);
    write(base + LAMPS_OF_THE_VIEWS + 4 * 6, &(-1i32).to_le_bytes());
    let sun = a_phase(SUN_SHADOWS, 63, [0.0; 3], 2048.0);
    let mut above = a_phase(42, 12, [0.0; 3], 512.0);
    above.0[PERSPECTIVE] = 0;
    above.put(UPRIGHT, &(-0.25f32).to_le_bytes());
    let mut asleep = a_phase(MIRROR, 13, [0.0; 3], 100.0);
    asleep.0[IN_USE] = 0;
    let (mirror, shapeless) = (a_phase(MIRROR, 14, [0.0; 3], 4320.0), a_phase(REFLECTION, 15, [0.0; 3], 0.0));
    let nowhere = a_phase(PICTURE, 64, [0.0; 3], 100.0);
    let _listed = list(base, &[&picture, &round, &cone, &none, &sun, &above, &asleep, &mirror, &shapeless, &nowhere]);
    let views = unsafe { Held::new().views(base, &asked, cascades) };
    let close = |view: Option<View>, kind: usize, at: [f32; 3], pixels: f32, limit: f32| match view {
        Some(View { kind: of, measure: Measure::From { at: from, pixels: now }, limit: under }) => {
            (of, from, under) == (kind, at, limit) && (now / pixels - 1.0).abs() < 1e-5
        }
        _ => false,
    };
    assert!(close(views[3], PICTURE, [1.0, 2.0, 3.0], 540.0, 0.5), "{:?}", views[3]);
    assert!(close(views[7], LAMP_SHADOWS, [5.0, 6.0, 7.0], 256.0, 4.0), "{:?}", views[7]);
    assert!(close(views[8], LAMP_SHADOWS, [8.0, 9.0, 1.0], 256.0, 4.0), "{:?}", views[8]);
    assert!(close(views[14], MIRROR, [0.0; 3], 2160.0, 2.0), "{:?}", views[14]);
    assert_eq!(views[63], Some(View { kind: SUN_SHADOWS, measure: Measure::Cascades(cascades), limit: 4.0 }));
    assert_eq!(views[12], Some(View { kind: 42, measure: Measure::Flat(64.0), limit: 0.0 }));
    assert_eq!(views.iter().flatten().count(), 6);
    assert_eq!(unsafe { super::super::sun_shadows::points(base) }, cascades);
}

#[test]
fn a_view_that_hardly_moves_measures_from_the_same_place() {
    let base = a_title();
    let asked = everywhere(1.0, 0);
    let mut held = Held::new();
    let mut lamp = a_phase(LAMP_SHADOWS, 7, [0.0; 3], 0.0);
    lamp.put(LAMP, &2u32.to_le_bytes());
    let mut picture = a_phase(PICTURE, 3, [0.0; 3], 0.0);
    let _listed = list(base, &[&picture, &lamp]);
    let mut seen = |x: f32, lines: f32, lamp_at: f32, which: i32| {
        picture.put(AT, &x.to_le_bytes());
        picture.put(HEIGHT, &lines.to_le_bytes());
        a_lamp(base, 2, which, None, [lamp_at, 0.0, 0.0], 512);
        let views = unsafe { held.views(base, &asked, [0.0; 4]) };
        [views[3], views[7]].map(|view| match view.map(|view| view.measure) {
            Some(Measure::From { at: [x, ..], pixels }) => (x, pixels.round()),
            other => panic!("{other:?}"),
        })
    };
    assert_eq!(seen(10.0, 1000.0, 5.0, 11), [(10.0, 500.0), (5.0, 256.0)]);
    assert_eq!(seen(10.9, 1020.0, 5.04, 11), [(10.0, 500.0), (5.0, 256.0)]);
    assert_eq!(seen(9.1, 980.0, 4.96, 11), [(10.0, 500.0), (5.0, 256.0)]);
    assert_eq!(seen(11.1, 1000.0, 5.06, 11), [(11.1, 500.0), (5.06, 256.0)]);
    assert_eq!(seen(11.2, 1100.0, 5.05, 11), [(11.2, 550.0), (5.06, 256.0)]);
    assert_eq!(seen(11.2, 1100.0, 5.05, 12), [(11.2, 550.0), (5.05, 256.0)], "another lamp in the same view");
}

#[test]
fn the_objects_of_a_picture_are_looked_at_with_its_views_then_handed_to_the_title() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let base = a_title();
    unsafe { place(base) }.expect("a title that is as it was read");
    *held(&LEFT_OUT) = (1.0, kinds(Some("Picture, sun")).expect("known views"));
    let [picture, map] = [(PICTURE, 3), (REFLECTION, 4)].map(|(kind, bit)| a_phase(kind, bit, [100.0, 0.0, 0.0], 2000.0));
    let _listed = list(base, &[&picture, &map]);
    unsafe { prepared() };
    held(&NOW).met = [Met::NONE; KINDS];
    let (mut scene, mut walked, told) = (Scene::of(SHAPES), Memory::<0x240>::empty(), Memory::<0x20>::empty());
    let blocks = [3u8, 4, 5].map(|bit| {
        let mut block = Memory::<0x720>::empty();
        block.0[BIT_OF_A_BLOCK] = bit;
        block
    });
    blocks.iter().enumerate().for_each(|(k, block)| walked.put(BLOCKS + 8 * k, &block.at().to_le_bytes()));
    walked.put(BLOCKS_OF_A_WALK, &3u32.to_le_bytes());
    let arrays = scene.arrays();
    let arrays = arrays.as_ptr() as usize;
    unsafe { keep::<1>(walked.at(), 22, arrays, COUNT as u32, told.at()) };
    assert_eq!([0, 8, 0x10, 0x18].map(|at| told.number(at)), [walked.at() as u64, 22, arrays as u64, COUNT as u64]);
    assert_eq!(scene.outside, [8, 0, 8, 0, 0, 0, 0, 8], "under a pixel of the picture alone");
    unsafe { prepared() };
    unsafe { keep::<0>(walked.at(), 22, arrays, 0, told.at()) };
    let met = held(&NOW).met;
    assert_eq!(met[PICTURE], Met { seen: 8, under: [3, 5, 6], left_out: 3 });
    assert_eq!(met[REFLECTION], Met { left_out: 0, ..met[PICTURE] });
    assert_eq!(met.iter().filter(|met| met.seen > 0).count(), 2);
}

#[test]
fn what_stands_near_the_camera_is_read_from_the_titles_own_lists() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let base = a_title();
    unsafe { place(base) }.expect("a title that is as it was read");
    *held(&LEFT_OUT) = (1.0, kinds(None).expect("every view"));
    let picture = a_phase(PICTURE, 3, [100.0, 0.0, 0.0], 2000.0);
    let _listed = list(base, &[&picture]);
    near::ask(20.0);
    unsafe { prepared() };
    let shapes = [(1.0, 0.5), (2.0, 0.5), (3.0, 0.5), (4.0, 0.5), (500.0, 9.0), (6.0, 0.5), (7.0, 0.5), (8.0, 0.0005)];
    let mut scene = Scene::of(shapes);
    (scene.outside[1], scene.hidden[2]) = (1 << 3, 1 << 3);
    let (mut walked, mut block, mut kept) = (Memory::<0x240>::empty(), Memory::<0x720>::empty(), Memory::<0x210>::empty());
    block.0[BIT_OF_A_BLOCK] = 3;
    walked.put(BLOCKS, &block.at().to_le_bytes());
    walked.put(BLOCKS_OF_A_WALK, &1u32.to_le_bytes());
    walked.0[sizes::HIDDEN_ONES_ARE_KNOWN] = 1;
    let numbers: [u32; COUNT] = std::array::from_fn(|k| (COUNT - 1 - k) as u32);
    let objects: [usize; COUNT] = std::array::from_fn(|number| 0x5000 + number);
    let mut keeps = |one: usize, k: usize, seen_by: u64| {
        kept.put(kept::FIRST + A_KEPT_ONE * one, &objects[numbers[k] as usize].to_le_bytes());
        kept.put(kept::FIRST + A_KEPT_ONE * one + SEEN_BY, &seen_by.to_le_bytes());
    };
    let (picture_alone, another_view) = (1 << (8 + 3), 1 << (8 + 4));
    keeps(0, 3, picture_alone | 0xFF);
    keeps(1, 0, picture_alone | another_view | 0x01);
    keeps(2, 5, another_view | 0xFF);
    keeps(3, 6, picture_alone);
    kept.put(HOW_MANY, &1u32.to_le_bytes());
    write(base + KEPT[0].to, &[0xC7, 0x42, HOW_MANY as u8, 4, 0, 0, 0, 0xC3]);
    let (mut as_found, mut arrays) = (scene.clone(), scene.arrays());
    arrays[NUMBERS / 8] = numbers.as_ptr() as usize;
    let of_the_first = [objects.as_ptr() as usize];
    unsafe { keep::<0>(walked.at(), kept.at(), arrays.as_ptr() as usize, 8, of_the_first.as_ptr() as usize) };
    as_found.outside[7] = 1 << 3;
    assert_eq!(scene, as_found, "only what is under a pixel is marked");
    let line = near::ended().expect("seven objects of the eight looked at");
    assert!(line.starts_with("7 objects within 20 m of 100.00 0.00 0.00, 1 kept for the picture; 7 new or changed: "), "{line}");
    for said in [
        "101.00 0.00 0.00 (0.00 x 0.50 x 0.00),",
        "100.00 2.00 0.00 (0.00 x 0.00 x 0.50) not in view",
        "100.00 0.00 3.00 (0.50 x 0.00 x 0.00) not in view",
        "104.00 0.00 0.00 (0.00 x 0.50 x 0.00) left out",
        "100.00 0.00 6.00 (0.50 x 0.00 x 0.00) left out",
        "107.00 0.00 0.00 (0.00 x 0.50 x 0.00) faded out",
        "100.00 8.00 0.00 (0.00 x 0.00 x 0.00) left out by us",
    ] {
        assert!(line.contains(said), "{said}: {line}");
    }
    near::ask(0.0);
}

#[test]
fn nothing_is_placed_in_another_program() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let base = a_title();
    write(base + KEPT[1].at + 1, &[KEPT[1].bytes[1] ^ 1]);
    let sites = || [&PREPARED, &KEPT[0], &KEPT[1]].map(|call| unsafe { ((base + call.at) as *const [u8; 5]).read_unaligned() });
    let before = sites();
    assert_eq!(unsafe { place(base) }, Err(format!("other code at title+{:#x}", KEPT[1].at)));
    assert_eq!(sites(), before);
}

const SETTINGS: usize = 0x2_8690;
const EVERY_LEVEL: usize = 0x2_8680;
const LEVELS: usize = 0x2_8678;
const FADES_OVER: usize = 0x2_85E4;

#[derive(Clone, Copy)]
struct Drawn {
    every_level: bool,
    levels: [u32; COUNT],
    away: [f32; COUNT],
}

const DRAWN: Drawn = Drawn { every_level: true, levels: [0; COUNT], away: [0.0; COUNT] };

fn kept_by_the_title<const WHICH: usize>(base: usize, scene: &mut Scene, views: u64, drawn: Drawn) -> Vec<(u64, u64, u64)> {
    let mut settings = Memory::<SETTINGS>::empty();
    settings.put(EVERY_LEVEL, &if drawn.every_level { u64::MAX } else { 0 }.to_le_bytes());
    settings.put(LEVELS, &1u32.to_le_bytes());
    settings.put(FADES_OVER, &5.0f32.to_le_bytes());
    let (mut walked, mut kept, block) = (Memory::<0x268>::empty(), Memory::<0x210>::empty(), Memory::<0x720>::empty());
    walked.put(BLOCKS, &block.at().to_le_bytes());
    walked.put(BLOCKS_OF_A_WALK, &1u32.to_le_bytes());
    walked.put(0, &settings.at().to_le_bytes());
    walked.put(0x1D8, &block.at().to_le_bytes());
    walked.put(0x210, &views.to_le_bytes());
    let zeroes = [0u32; COUNT];
    let which: [u32; COUNT] = std::array::from_fn(|k| k as u32);
    let mut arrays = scene.arrays();
    for at in [0x28, 0x30, 0x88] {
        arrays[at / 8] = zeroes.as_ptr() as usize;
    }
    let levels = drawn.levels.map(|level| level << 20);
    (arrays[0x20 / 8], arrays[0x90 / 8]) = (levels.as_ptr() as usize, drawn.away.as_ptr() as usize);
    arrays[NUMBERS / 8] = which.as_ptr() as usize;
    let objects: [u64; COUNT] = std::array::from_fn(|k| 0x1000 + k as u64);
    let mut records = Memory::<{ 0x50 * COUNT }>::empty();
    objects.iter().enumerate().for_each(|(k, object)| records.put(0x50 * k, &object.to_le_bytes()));
    let of_the_first = [objects.as_ptr() as usize];
    let with = if WHICH == 0 { of_the_first.as_ptr() as usize } else { records.at() };
    kept.put(0, &(COUNT as u64).to_le_bytes());
    TITLE.store(base, Release);
    unsafe { keep::<WHICH>(walked.at(), kept.at(), arrays.as_ptr() as usize, COUNT as u32, with) };
    let entries = (kept.number(0) >> 32) as usize;
    let entry = |k: usize| [0, 0x10, 0x18].map(|at| kept.number(0x10 + 0x20 * k + at));
    (0..entries).map(entry).map(|[object, seen, flags]| (object, seen >> 8, flags >> 14 & 0xFFFF)).collect()
}

#[test]
fn the_titles_own_code_keeps_an_object_out_of_the_views_it_left() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let Some((base, _title)) = title_image::mapped_without_running() else { return };
    READY.store(false, Release);
    let mut scene = Scene::of(SHAPES);
    scene.outside = [0x2, 0, 0x3, 0, 0, 0, 0, 0x1];
    let as_found = scene.clone();
    let seen = [(0, 1), (1, 3), (3, 3), (4, 3), (5, 3), (6, 3), (7, 2)];
    let every = seen.map(|(k, seen)| (0x1000 + k, seen, 0xF)).to_vec();
    assert_eq!(kept_by_the_title::<0>(base, &mut scene, 3, DRAWN), every);
    assert_eq!(kept_by_the_title::<1>(base, &mut scene, 3, DRAWN), every);
    scene.looked(COUNT, false, 0, &View { limit: 2.0, ..FAR });
    scene.looked(COUNT, false, 1, &SUN);
    let marked = scene.outside.into_iter().zip(scene.cascades).zip(0x1000u64..);
    let marked = marked.map(|((outside, cascades), object)| (object, !outside & 3, u64::from(cascades)));
    let left: Vec<_> = marked.filter(|(_, seen, _)| *seen != 0).collect();
    assert_ne!((left.len(), &scene), (every.len(), &as_found));
    assert_eq!(kept_by_the_title::<0>(base, &mut scene, 3, DRAWN), left);
    assert_eq!(kept_by_the_title::<1>(base, &mut scene, 3, DRAWN), left);
}

#[test]
fn the_titles_own_code_says_which_objects_near_the_camera_it_left_out() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let Some((base, _title)) = title_image::mapped_without_running() else { return };
    READY.store(false, Release);
    let mut views = NO_VIEW;
    views[0] = Some(FAR);
    let (mut levels, mut away) = (DRAWN.levels, DRAWN.away);
    (levels[1], away[2], away[3]) = (3, 5.5, 2.5);
    let drawn = Drawn { every_level: false, levels, away };
    let mut scene = Scene::of([1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0].map(|away| (away, 0.5)));
    scene.outside = [0, 0, 0, 0, 0x1, 0x3, 0, 0];
    for apart in [true, false] {
        near::ask(20.0);
        near::picture(&views);
        let kept = match apart {
            true => kept_by_the_title::<0>(base, &mut scene, 3, drawn),
            false => kept_by_the_title::<1>(base, &mut scene, 3, drawn),
        };
        assert_eq!(kept.iter().map(|(object, seen_by, _)| (object - 0x1000, *seen_by)).collect::<Vec<_>>(), [
            (0, 3),
            (2, 3),
            (3, 3),
            (4, 2),
            (6, 3),
            (7, 3)
        ]);
        let line = near::ended().expect("eight objects");
        let begins = "8 objects within 20 m of 100.00 0.00 0.00, 4 kept for the picture; 8 new or changed: ";
        assert!(line.starts_with(begins), "{line}");
        for (said, how_many) in [(" left out", 1), (" faded out", 1), (" not in view", 2)] {
            assert_eq!(line.matches(said).count(), how_many, "{said}: {line}");
        }
        assert!(line.contains("100.00 2.00 0.00 (0.00 x 0.00 x 0.50) left out"), "{line}");
        assert!(line.contains("100.00 0.00 3.00 (0.50 x 0.00 x 0.00) faded out"), "{line}");
    }
    near::ask(0.0);
}

#[test]
fn a_lamp_is_measured_as_the_title_measures_it() {
    const MEASURE: usize = 0x538_6E10;
    let Some((base, _title)) = title_image::mapped_without_running() else { return };
    let measure: unsafe extern "system" fn(i32, *mut [f32; 4]) = unsafe { std::mem::transmute(base + MEASURE) };
    let mut phase = a_phase(LAMP_SHADOWS, 7, [0.0; 3], 0.0);
    let _listed = list(base, &[&phase]);
    let cone = (15, 80, Some(0.25), [-900.5, 71.0, 12.0], 1024);
    for (view, which, cone, at, points) in [(0u32, 3, None, [1.0, 2.0, 3.0], 512), cone, (4, 0, Some(1.5), [4.0; 3], 160)] {
        a_lamp(base, view as usize, which, cone, at, points);
        phase.put(LAMP, &view.to_le_bytes());
        #[repr(align(16))]
        struct Told([f32; 4]);
        let mut told = Told([0.0; 4]);
        unsafe { measure(view as i32, &mut told.0) };
        let [x, y, z, half_a_point] = told.0;
        let views = unsafe { Held::new().views(base, &everywhere(1.0, 0), [0.0; 4]) };
        let Some(View { measure: Measure::From { at, pixels }, .. }) = views[7] else { panic!("{:?}", views[7]) };
        assert!(at == [x, y, z] && (2.0 * pixels * half_a_point - 1.0).abs() < 1e-6, "{at:?} {pixels} {:?}", told.0);
    }
    write(base + PHASES, &0usize.to_le_bytes());
}

#[test]
fn it_is_off_unless_asked_with_views_it_knows() {
    assert_eq!([None, Some("0"), Some(" off "), Some("no")].map(under), [Ok(None), Ok(None), Ok(None), Ok(None)]);
    assert_eq!([Some("count"), Some("2"), Some(" 0.5 ")].map(under), [Ok(Some(0.0)), Ok(Some(2.0)), Ok(Some(0.5))]);
    assert!([Some("-1"), Some("33"), Some("on"), Some("nan"), Some("")].into_iter().all(|asked| under(asked).is_err()));
    let named = |asked: Option<&str>| kinds(asked).map(|kinds| (0..KINDS).filter(|&kind| kinds[kind]).collect::<Vec<_>>());
    assert_eq!(named(None), Ok(vec![REFLECTION, LAMP_SHADOWS, SUN_SHADOWS, PICTURE, MIRROR]));
    assert_eq!(named(Some("sun, Lamps")), Ok(vec![LAMP_SHADOWS, SUN_SHADOWS]));
    assert_eq!(named(Some("sun,moon")), Err("COROQ_SMALL_OBJECTS_IN=sun,moon: no such view as moon".to_owned()));
}
