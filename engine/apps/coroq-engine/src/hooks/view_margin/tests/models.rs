// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::AtomicU32;

use super::super::models;
use super::*;

const DRAWS_A_MODEL: usize = 0x4F3_6C40;
const DRAWS_A_PART: usize = 0x4E7_EE50;
const IN_SIGHT_OF_THE_SUN: usize = 0x4F3_6FD0;
const SLICES_OF_THE_SUN: usize = 0x84D_DF10;
const TELLS_THE_CARD: [usize; 2] = [0x4E3_D940, 0x4E3_D950];
const SLOT_OF_THE_TITLE: usize = 0x6E0_8B2C;
const DRAWN_THROUGH: usize = 0x12B8;
const SORTS_BY: usize = 0x1200;
const HALF: f32 = 0.02;

static GIVEN: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];
static HOW_MANY: AtomicUsize = AtomicUsize::new(0);
static ITS_SLOT: AtomicUsize = AtomicUsize::new(0);
static OURSELVES: AtomicUsize = AtomicUsize::new(0);
static THE_TITLE: AtomicUsize = AtomicUsize::new(0);

extern "system" fn gives_a_part(_: usize, part: u32) {
    GIVEN[HOW_MANY.fetch_add(1, Relaxed)].store(part, Relaxed);
}

#[test]
fn the_parts_of_a_model_beyond_the_edge_are_drawn_unless_refused() {
    assert_eq!([None, Some("1"), Some("auto"), Some(" ")].map(with_models), [true; 4]);
    assert_eq!([Some("0"), Some(" Off "), Some("false"), Some("no")].map(with_models), [false; 4]);
}

#[inline(never)]
fn becomes(who: &AtomicUsize) {
    unsafe { (ITS_SLOT.load(Relaxed) as *mut usize).write_volatile(who.load(Relaxed)) };
}

#[inline(never)]
fn as_ourselves(view: usize, corners: [Point; 2]) -> bool {
    unsafe { models::is_drawn_all_the_same(view, corners) }
}

unsafe fn kept(view: usize, corners: [Point; 2]) -> bool {
    becomes(&OURSELVES);
    let kept = as_ourselves(view, corners);
    becomes(&THE_TITLE);
    kept
}

unsafe extern "system" fn in_sight(corners: *const [Point; 2]) -> u32 {
    unsafe { models::sorted(corners, kept) }
}

type DrawsAModel = unsafe extern "system" fn(usize, usize, i32, i32, *const [Point; 4], *const [Point; 4], u32);

#[inline(never)]
fn as_the_title(draws: DrawsAModel, model: usize, parts: i32, rows: *const [Point; 4]) {
    becomes(&THE_TITLE);
    unsafe { draws(0, model, 0, parts, rows, rows, u32::MAX) };
    becomes(&OURSELVES);
}

struct AThreadOfTheTitle(usize);

impl AThreadOfTheTitle {
    fn new() -> AThreadOfTheTitle {
        let slot: *const usize;
        unsafe { std::arch::asm!("mov {}, gs:[0x58]", out(reg) slot, options(nostack, readonly, preserves_flags)) };
        let block = {
            let mut empty = [0; 0x2000];
            empty[8] = 1;
            title_image::runnable(&empty)
        };
        OURSELVES.store(unsafe { slot.read() }, Relaxed);
        THE_TITLE.store(block, Relaxed);
        ITS_SLOT.store(slot as usize, Relaxed);
        AThreadOfTheTitle(block)
    }

    fn has(&self, at: usize, what: usize) {
        unsafe { ((self.0 + at) as *mut usize).write(what) };
    }
}

struct Sorts(usize);

impl Sorts {
    fn on(base: usize) -> Sorts {
        unsafe { models::place_as(base, in_sight as *const () as usize) }.expect("the title as it was read");
        MODELS_ASKED.store(true, Relaxed);
        Sorts(base)
    }
}

impl Drop for Sorts {
    fn drop(&mut self) {
        MODELS_ASKED.store(false, Relaxed);
        lent(self.0, models::IN_SIGHT, &models::IN_SIGHT_ENTRY);
    }
}

struct Stands {
    rows: Aligned<[Point; 4]>,
}

impl Stands {
    fn turned() -> Stands {
        let Camera { right, up, back, .. } = Camera::turned();
        let row = |[x, y, z]: Vector| [x, y, z, 0.0];
        Stands { rows: Aligned([row(up), row(back), row(right), [131.0, -322.5, 27.0, 0.0]]) }
    }

    fn sees(&self, point: Vector) -> Vector {
        let [x, y, z, at] = self.rows.0;
        let from: Vector = std::array::from_fn(|k| point[k] - at[k]);
        [x, y, z].map(|[a, b, c, _]| dot([a, b, c], from))
    }
}

struct Model {
    boxes: Aligned<[[Point; 2]; 256]>,
    looks: [u16; 256],
    block: Box<Memory>,
    parts: i32,
}

impl Model {
    fn of(stands: &Stands, at: &[Vector]) -> Box<Model> {
        let mut boxes = Aligned([[[0.0; 4]; 2]; 256]);
        let mut whole = [[f32::MAX; 3], [f32::MIN; 3]];
        for (k, &point) in at.iter().enumerate() {
            let middle = stands.sees(point);
            let corners = [middle.map(|one| one - HALF), middle.map(|one| one + HALF)];
            boxes.0[k + 1] = corners.map(|[x, y, z]| [x, y, z, 0.0]);
            whole = [std::array::from_fn(|k| whole[0][k].min(corners[0][k])), std::array::from_fn(|k| whole[1][k].max(corners[1][k]))];
        }
        boxes.0[0] = whole.map(|[x, y, z]| [x, y, z, 0.0]);
        let mut model = Box::new(Model { boxes, looks: [0; 256], block: Memory::empty(), parts: at.len() as i32 });
        let [boxes, looks] = [&raw const model.boxes as usize, &raw const model.looks as usize];
        model.block.0[0x18..0x20].copy_from_slice(&boxes.to_le_bytes());
        model.block.0[0x20..0x28].copy_from_slice(&looks.to_le_bytes());
        model.block.0[0x36..0x38].copy_from_slice(&(at.len() as u16).to_le_bytes());
        model
    }
}

struct Draws {
    base: usize,
    thread: AThreadOfTheTitle,
    stands: Stands,
}

impl Draws {
    fn of(base: usize) -> Draws {
        TELLS_THE_CARD.into_iter().for_each(|tells| lent(base, tells, &[0xC3]));
        lent(base, SLOT_OF_THE_TITLE, &0u32.to_le_bytes());
        lent(base, SLICES_OF_THE_SUN, &0u32.to_le_bytes());
        let ours = (gives_a_part as *const () as usize).to_le_bytes();
        lent(base, DRAWS_A_PART, &[&[0x48, 0xB8][..], &ours, &[0xFF, 0xE0]].concat());
        Draws { base, thread: AThreadOfTheTitle::new(), stands: Stands::turned() }
    }

    fn given(&self, camera: &Camera, by: usize, at: &[Vector]) -> (Vec<usize>, Vec<u8>) {
        let draws: DrawsAModel = unsafe { std::mem::transmute(self.base + DRAWS_A_MODEL) };
        let phase = camera.phase();
        let view = phase.at() + IN_A_PHASE;
        unsafe { compute(view, 0.0, 0.0) };
        self.thread.has(DRAWN_THROUGH, view);
        self.thread.has(SORTS_BY, self.base + by);
        let model = Model::of(&self.stands, at);
        HOW_MANY.store(0, Relaxed);
        as_the_title(draws, model.block.at(), model.parts, &raw const self.stands.rows.0);
        let given = GIVEN[..HOW_MANY.load(Relaxed)].iter().map(|part| part.load(Relaxed) as usize).collect();
        (given, phase.0[..COPY].to_vec())
    }
}

#[test]
fn a_part_of_a_model_just_beyond_the_picture_is_drawn_by_the_functions_of_the_title_itself() {
    use models::{IN_SIGHT, since_the_last_line};
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let Some((base, _title)) = title_image::mapped_without_running() else { return };
    what_the_title_calls_is_lent(base);
    let _placed = Placed::on(base);
    let mut card = Card::of(base);
    let draws = Draws::of(base);
    let camera = Camera::turned();
    let height = LENS.opening / 2.0;
    let width = (height.to_radians().tan() * LENS.shape).atan().to_degrees();
    let along = |across: f32, above: f32, from: f32| -> Vec<(f32, Vector)> {
        let at = |k: u8| from + 0.25 * f32::from(k);
        (0..200).map(|k| (at(k), camera.sees_at(across * at(k), above * at(k)))).collect()
    };
    let sides = [(-1.0, 0.0, width), (1.0, 0.0, width), (0.0, 1.0, height), (0.0, -1.0, height)];
    let looked = |parts: &[(f32, Vector)]| parts.iter().map(|&(_, at)| at).collect::<Vec<_>>();
    let as_before: Vec<_> =
        sides.iter().map(|&(across, above, edge)| draws.given(&camera, IN_SIGHT, &looked(&along(across, above, edge - 5.1)))).collect();
    for ((given, _), (across, above, edge)) in as_before.iter().zip(sides) {
        let parts = along(across, above, edge - 5.1);
        let own: Vec<usize> = (0..parts.len()).filter(|&k| parts[k].0 < edge).collect();
        assert_eq!(given, &own, "{across} {above}: the picture alone");
    }

    let sorts = Sorts::on(base);
    since_the_last_line();
    for by in [[0.0; 4], [1.5, 0.0, 0.0, 0.0], [2.0, 6.5, 12.0, 21.0], [21.0, 12.0, 6.5, 2.0], [10.0; 4]] {
        let [left, right, up, down] = by;
        set(left, right, up, down);
        MODELS_ASKED.store(true, Relaxed);
        card.begins(&camera);
        for ((&(across, above, edge), before), further) in sides.iter().zip(&as_before).zip([left, right, up, down]) {
            let parts = along(across, above, edge - 5.1);
            let (given, view) = draws.given(&camera, IN_SIGHT, &looked(&parts));
            let wanted: Vec<usize> = (0..parts.len()).filter(|&k| parts[k].0 < edge + further).collect();
            assert_eq!(given, wanted, "{by:?} {across} {above}");
            assert!(view == before.1, "{by:?}: the view the title draws with, to the bit");
        }
        let another = Camera { at: camera.at, right: camera.back.map(|one| -one), up: camera.up, back: camera.right };
        let beside: Vec<_> = (0..200u8).map(|k| another.sees_at(width - 5.1 + 0.25 * f32::from(k), 0.0)).collect();
        assert_eq!(draws.given(&another, IN_SIGHT, &beside), {
            MODELS_ASKED.store(false, Relaxed);
            card.begins(&camera);
            draws.given(&another, IN_SIGHT, &beside)
        });
        for (&(across, above, edge), before) in sides.iter().zip(&as_before) {
            let now = draws.given(&camera, IN_SIGHT, &looked(&along(across, above, edge - 5.1)));
            assert!(now == *before, "{by:?} {across} {above}: as before, to the bit");
        }
    }

    set(6.0, 6.0, 6.0, 6.0);
    let door: Vec<Vector> = [1.0, 2.0, 3.0].map(|beyond| camera.sees_at(-width - beyond, 1.0)).to_vec();
    for by in [IN_SIGHT, IN_SIGHT_OF_THE_SUN] {
        for (asked, wanted) in [(false, vec![]), (true, vec![0, 1, 2])] {
            MODELS_ASKED.store(asked, Relaxed);
            card.begins(&camera);
            assert_eq!(draws.given(&camera, by, &door).0, wanted, "a door that stands wholly beyond the edge");
        }
    }
    let another = Camera { at: camera.at, right: camera.back.map(|one| -one), up: camera.up, back: camera.right };
    draws.given(&another, IN_SIGHT, &door);
    since_the_last_line();
    for asked in [false, true] {
        MODELS_ASKED.store(asked, Relaxed);
        card.begins(&camera);
        draws.given(&camera, IN_SIGHT, &door);
    }
    draws.given(&another, IN_SIGHT, &door);
    let [left_out, kept] = since_the_last_line().map(|line| line.to_string());
    assert!(left_out.starts_with("1 pictures, 1.0 beyond each and 1.00 of them"), "{left_out}");
    assert!(kept.starts_with("1 pictures, 4.0 beyond each and 4.00 of them"), "{kept}");
    drop(sorts);
    let now = draws.given(&camera, IN_SIGHT, &door);
    assert_eq!(now.0, [0usize; 0], "the title as it was");
}
