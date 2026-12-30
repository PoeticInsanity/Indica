// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

use super::Has;
use super::mesh::{mesh_program, meshlets};
use super::prepass::{
    BACK_FACES, BOTH_SIDES, D32_S8, GREATER_OR_EQUAL, NOT_EQUAL, R32G8X24_TYPELESS, REPLACE, made_of, pair, rasterizer,
};
use super::program::code::*;
use super::program::{self, PIXEL, POSITION_ELEMENT, Stage, TARGET_ELEMENT};
use super::title::*;
use crate::device::object::This;
use crate::diag::card_time::name_guest_phase;
use crate::host::compute_queue::depth_first::{CUTS, Counts, taken};
use crate::pipeline::prepare::depth_first::told;

const TREES: &str = "phase 76: g-buffer, trees";
const WAYS: [&str; 2] = ["0", "1"];
const EACH_IMAGE_AGAIN: &str = "1, each image drawn again";
const FRAMES: u64 = 40;
const PROVEN_FOR: usize = 3;
const FRAMES_APART: u64 = 40;

const STENCIL: u32 = 2;
const DEPTH_AND_STENCIL: u32 = 3;
const NOT_FOR_LEAVES: u8 = 0x80;
const REFERENCE: u64 = 0x85;
const KEPT_CLEAR: [u32; 2] = [SIDE / 4, SIDE / 8 * 3];
const BEHIND_ALL: [f32; 4] = [0.25, 0.5, 0.75, 1.0];

const LEAVES: u64 = 0x9_0000;
const LEAF: u64 = 0x100;
const CORNERS: u64 = 0xa_0000;
const MESH_CONSTANTS: u64 = 24;
const DISPATCH: usize = 127;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Whole,
    Seen,
    Mesh,
    Mixed,
}
use Kind::*;

const PLACED: [(Kind, f32); 14] = [
    (Whole, 0.3),
    (Whole, 0.6),
    (Seen, 0.2),
    (Whole, 0.6),
    (Mesh, 0.7),
    (Mesh, 0.1),
    (Seen, 0.4),
    (Whole, 0.65),
    (Seen, 0.7),
    (Mixed, 0.5),
    (Mesh, 0.7),
    (Whole, 0.25),
    (Seen, 0.7),
    (Whole, 0.68),
];

const TURNED_BEFORE: usize = 4;

fn leaf_program() -> Vec<u8> {
    const FOUR: u32 = 246;
    let code = [
        interpolate(4, 0, 0),
        interpolate(5, 0, 1),
        v_to_integer(2, 2),
        v_to_integer(3, 3),
        s_mov(4, 0),
        s_mov(5, number(0)),
        s_load8(8, 4, 0),
        image_load(6, 8, 2),
        v_mul(10, FOUR, 4),
        v_add(10, v(8), 10),
        v_fract(10, 10),
        v_only_above(10, HALF),
        v_mul(4, HALF, 4),
        v_mul(5, HALF, 5),
        v_mov(9, ONE),
        export(COLOUR, [4, 5, 8, 9]),
        vec![END],
    ]
    .concat();
    let leaves_pixels_out = 1u32 << 6;
    let stage = Stage {
        at: PIXEL,
        parameters: &[PIXEL_TABLE],
        used: &[view(program::SRV, 0, 2, 0)],
        data: &[
            (0x24, &[6, 1, 15, 0, 0, 0, 0, 0]),
            (0x124, &[1, 0, 0, 0]),
            (0x134, &(2u32 | 3 << 8).to_le_bytes()),
            (0x138, &leaves_pixels_out.to_le_bytes()),
            (0x13c, &0xfu32.to_le_bytes()),
        ],
        code: &code,
    };
    program::container(&[stage], &[POSITION_ELEMENT, VARIED], &[TARGET_ELEMENT])
}

fn added_to_what_is_there() -> Vec<u64> {
    let (one, sum, nothing, all) = (2, 1, 4, 0xf);
    let mut words = [0u32; 84];
    words[0] = 8;
    words[3..13].copy_from_slice(&[1, 0, one, one, sum, one, one, sum, nothing, all]);
    words.as_chunks::<2>().0.iter().map(|&[low, high]| pair(low, high)).collect()
}

fn leaves_pipeline(stages: &[u64], sides: u32, more: &[u64]) -> This {
    let face = [pair(1, 1), pair(REPLACE, NOT_EQUAL)];
    let depth = [pair(21, 1), pair(1, GREATER_OR_EQUAL), pair(1, 0x7f80), face[0], face[1], face[0], face[1], 0];
    let targets = [pair(15, RGBA8), 0, 0, 0, pair(0, 1), pair(14, 3), pair(16, D32_S8)];
    made_of(&[more, stages, &rasterizer(sides), &depth, &targets].concat())
}

struct Trees {
    texture: This,
    target: u64,
    pipelines: [This; 4],
    asked: This,
    shown: Option<This>,
}

fn cleared(list: This, target: u64, planes: u32, stencil: u8, [from, to]: [u32; 2]) {
    type Clear = extern "system" fn(This, u64, u32, f32, u8, u32, *const [u32; 4]);
    let clear = unsafe { std::mem::transmute::<*const (), Clear>((*list).table().add(51).read()) };
    clear(list, target, planes, 0.0, stencil, 1, &[0, from, SIDE, to]);
}

impl Trees {
    fn new(scene: &Scene, presented: bool) -> Trees {
        let texture = committed(&shaped([SIDE, SIDE, 1], 1, R32G8X24_TYPELESS, DEPTH));
        let target = slots(descriptor_heap(3, 1, false));
        call(device(), 21, [texture as u64, at(&[D32_S8, 3, 0, 0, 0, 0]), target]);
        let (vertex, mesh, pixel) = (vertex_program(), mesh_program(), leaf_program());
        let stage = |kind: u64, code: &[u8]| [kind, at(code), code.len() as u64];
        let [plain, meshes] = [stage(1, &vertex), stage(24, &mesh)].map(|first| [first, stage(2, &pixel)].concat());
        for (n, _) in PLACED.iter().enumerate() {
            let (n, turn) = (n as u64, n as f32 * 0.37);
            let [x, y] = [turn.sin() * 0.5 - 0.9, (turn * 1.7).cos() * 0.5 - 0.9];
            let corners: Corners = [[x, y, 0.1, turn % 1.0], [x + 2.2, y, 1.3, 0.2], [x, y + 2.2, turn % 0.9, 1.1]];
            write(scene.memory + LEAVES + n * LEAF, &corners);
        }
        write(scene.memory + CORNERS, &[3u32, 1, 0, 0]);
        Trees {
            texture,
            target,
            pipelines: [
                leaves_pipeline(&plain, BOTH_SIDES, &[]),
                leaves_pipeline(&plain, BACK_FACES, &[]),
                leaves_pipeline(&meshes, BOTH_SIDES, &[]),
                leaves_pipeline(&plain, BOTH_SIDES, &added_to_what_is_there()),
            ],
            asked: command_signature(0, 4),
            shown: presented.then(|| committed(&plane(SIDE, SIDE, TARGET))),
        }
    }

    fn begun(&self, scene: &Scene, list: This, frame: u64, source: This) {
        turned(list, source, COMMON, COPIED_INTO);
        call(list, 16, [at(&[source as u64, 0, 0, 0, 0, 0]), 0, 0, 0, at(&scene.texels()), 0]);
        turned(list, source, COPIED_INTO, READ);
        if frame == 1 {
            turned(list, self.texture, COMMON, DEPTHS);
        }
        call(list, 52, [slots(scene.targets), at(&BEHIND_ALL), 0, 0]);
        cleared(list, self.target, DEPTH_AND_STENCIL, 0, [0, SIDE]);
        cleared(list, self.target, STENCIL, NOT_FOR_LEAVES, KEPT_CLEAR);
        call(list, 50, [1, at(&[slots(scene.targets)]), 0, at(&[self.target])]);
        call(list, 20, [4]);
        call(list, 22, [1, at(&[0u32, 0, SIDE, SIDE])]);
        call(list, 24, [REFERENCE + frame]);
    }

    fn drawn(&self, scene: &Scene, list: This, frame: u64, source: This) {
        let constants = scene.of_frame(frame);
        for (n, (kind, depth)) in PLACED.into_iter().enumerate() {
            if n == TURNED_BEFORE {
                turned(list, source, READ, COPIED_FROM);
                turned(list, source, COPIED_FROM, READ);
            }
            let vertices = scene.memory + LEAVES + n as u64 * LEAF;
            call(list, 25, [self.pipelines[kind as usize] as u64]);
            call(list, 21, [1, at(&[0.0, 0.0, SIDE as f32, SIDE as f32, depth, 1.0])]);
            if kind == Mesh {
                call(list, 44, [1, constants + MESHED + 0x40]);
                call(list, 40, [3, 2, at(&[n as f32 * 0.05, 0.1]), 0]);
                scene.table(list, 36, 4, scene.view(MESH_CONSTANTS + frame % 2), 3);
            } else {
                call(list, 42, [0, constants]);
                call(list, 44, [1, vertices]);
            }
            scene.table(list, 36, 2, scene.slot(frame, 0), 0);
            match (kind, n % 3) {
                (Mesh, _) => listed(list, DISPATCH, [1, 1, 1]),
                (_, 0) => listed(list, 59, [self.asked as u64, 1, scene.buffer as u64, CORNERS, 0, 0]),
                (_, 1) => {
                    call(list, 47, [at(&[scene.memory + INDICES, 6 | 57 << 32])]);
                    call(list, 13, [3, 1, 0, 0, 0])
                }
                _ => call(list, 12, [3, 1, 0, 0]),
            };
        }
    }

    fn frame(&self, scene: &Scene, frame: u64) {
        scene.constants(frame);
        write(scene.of_frame(frame) + MESHED + 0x40, &meshlets(frame));
        call(device(), 17, [at(&[scene.of_frame(frame) + MESHED, 256]), scene.view(MESH_CONSTANTS + frame % 2)]);
        let (list, source) = (scene.opened(0), scene.renewed(frame));
        self.begun(scene, list, frame, source);
        name_guest_phase(Some(TREES));
        self.drawn(scene, list, frame, source);
        name_guest_phase(None);
        call(list, 9, []);
        call(scene.queue, 10, [1, at(&[list])]);
        queued(scene.queue, 14, [scene.fence as u64, 2 * frame]);
        self.shown.into_iter().for_each(|shown| scene.presents(shown));
        waited(scene.fence, 2 * frame);
    }
}

fn twins_made() -> usize {
    let asked = Instant::now();
    loop {
        let told = told();
        if told.waiting == 0 {
            println!("twins: {told:?}");
            return told.ready;
        }
        assert!(asked.elapsed() < Duration::from_secs(60), "{told:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn drawn(way: &str, folder: &Path) {
    use crate::submission::frame::pass_for_test;
    let (first, again) = (way != WAYS[0], way == EACH_IMAGE_AGAIN);
    unsafe { std::env::set_var("COROQ_DEPTH_FIRST", if first { "1" } else { "0" }) };
    if again {
        unsafe { std::env::set_var("COROQ_MIDDLE_IMAGE", "price") };
    }
    super::a_card();
    rooms_of_its_own();
    let scene = Scene::new(Has::Leaves);
    let trees = Trees::new(&scene, again);
    scene.filled();
    assert!(crate::host::idle());
    crate::pipeline::wait_until_all_made();
    let twice = PLACED.iter().filter(|(kind, _)| *kind != Mixed).count() as u64;
    let cut = CUTS.map(|by| u64::from(["a draw without twins", "a barrier"].contains(&by)));
    let (none, all) = (Counts::default(), Counts { runs: 3, empty: 0, draws: twice, cut });
    let (mut seen, mut all_twice) = (Vec::new(), 0);
    for frame in 1..=FRAMES {
        taken();
        let proven = told().proven;
        trees.frame(&scene, frame);
        let counts = taken();
        println!("way {way}, frame {frame}: {proven} proven, {counts:?}");
        match (first, frame) {
            (true, 1) => assert_eq!((twins_made(), told().proven, counts), (3, 0, none)),
            (true, _) if proven == 3 => assert!([none, all].contains(&counts), "all go twice, but where the card proves"),
            (true, _) => assert!(counts == none || told().proven > 0, "a pipeline goes twice once it is proven"),
            _ => assert_eq!((counts, twins_made()), (none, 0)),
        }
        assert_eq!(told().differ, 0);
        all_twice += usize::from(counts == all);
        pass_for_test(FRAMES_APART);
        let picture = super::texels(scene.picture);
        let colours: BTreeSet<&[u8]> = picture.chunks_exact(4).collect();
        let behind = picture.chunks_exact(4).filter(|texel| *texel == [0x40, 0x80, 0xbf, 0xff]).count();
        println!("way {way}, frame {frame}: {} colours, {behind} texels behind every leaf", colours.len());
        assert!(colours.len() > 500 && behind > (SIDE * SIDE / 8) as usize);
        seen.extend_from_slice(&picture);
        seen.extend_from_slice(&super::texels(trees.texture));
    }
    assert_eq!(all_twice > PROVEN_FOR, first, "{all_twice} frames all twice");
    crate::host::host().expect("a card").log_messages();
    std::fs::write(folder.join(way), seen).expect("what was drawn");
}

#[test]
fn trees_drawn_depth_first_are_the_title_s_to_the_byte() {
    const TEST: &str = "leaves::trees_drawn_depth_first_are_the_title_s_to_the_byte";
    if let Some((way, folder)) = super::role() {
        return drawn(&way, &folder);
    }
    seen_alike(TEST, WAYS);
}

#[test]
fn trees_drawn_depth_first_are_the_title_s_in_an_image_drawn_again() {
    const TEST: &str = "leaves::trees_drawn_depth_first_are_the_title_s_in_an_image_drawn_again";
    if let Some((way, folder)) = super::role() {
        return drawn(&way, &folder);
    }
    let [once, again] = seen_alike(TEST, [WAYS[0], EACH_IMAGE_AGAIN]);
    let images = |told: &str| told.matches("the image in the middle: 1 drawn").count() as u64;
    assert_eq!(images(&once), 0);
    assert!(images(&again) > FRAMES / 2, "{} of {FRAMES} images drawn again", images(&again));
}

fn seen_alike(test: &str, ways: [&str; 2]) -> [String; 2] {
    let folder = std::env::temp_dir().join(format!("coroq-leaves-{}-{}", std::process::id(), ways[1].len()));
    std::fs::create_dir_all(&folder).expect("a folder for what is drawn");
    let told = ways.map(|way| super::played_by_a_process_of_its_own(test, way, &folder));
    told.iter().for_each(|told| super::without_a_fault(told));
    let [title, twice] = ways.map(|way| std::fs::read(folder.join(way)).expect("what was drawn"));
    std::fs::remove_dir_all(&folder).expect("the folder");
    let planes = 4 + 4 + 1;
    assert_eq!(title.len(), FRAMES as usize * (SIDE * SIDE) as usize * planes);
    let first = title.iter().zip(&twice).position(|(a, b)| a != b);
    assert!(title.len() == twice.len() && first.is_none(), "first difference at byte {first:?}");
    told
}
