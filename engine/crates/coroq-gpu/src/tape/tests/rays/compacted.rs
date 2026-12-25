// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;

use super::super::title::{CLOSE, Scene};
use super::super::{Has, a_card, on_windows_own_software_card, played_by_a_process_of_its_own, role, the_card_traces, without_a_fault};
use super::*;

const SWITCH: &str = "COROQ_RT_COMPACT_PREBUILT";
const ROUNDS: &str = "COROQ_TEST_ROUNDS";
const COMPACTED: &str = "build many levels and compact them";
const LEFT_WHOLE: &str = "build many levels and leave them whole";

pub(in super::super) fn switched(child: &mut std::process::Command, role: &str) {
    if let Some((_, on)) = [(COMPACTED, "1"), (LEFT_WHOLE, "0")].into_iter().find(|(name, _)| *name == role) {
        child.env(SWITCH, on);
        if std::env::var_os(super::super::CARD).is_none() {
            child.env(structures::compaction::ANYWAY, "1");
        }
    }
}

const SIDE: usize = 8;
const LEVELS: usize = SIDE * SIDE;
const RENEWED: usize = 16;
const RAYS_ACROSS: u32 = 192;
const FRAMES_A_ROUND: usize = 14;
const MOST_IN_A_ROW: usize = 3;

const CELLS_ACROSS: [usize; 8] = [1, 2, 3, 8, 16, 32, 64, 100];
const LOOSE_AT_MOST: usize = 32;
const WORDS: u32 = 42;
const SHORTS4: u32 = 13;
const PLACES: usize = 16;
const PLACE: usize = 48;

const MEMORY: u64 = 8 << 20;
const SCRATCHES: u64 = 2 << 20;
const SHAPES: u64 = 4 << 20;
const OF_THE_TOP: u64 = SCRATCHES / 2;
const ANSWERED: u64 = SCRATCHES - 0x100;
const IN_A_SLAB: u64 = 0x100;
const OF_THE_TITLE: u64 = 0x1000;

#[derive(Clone, Copy)]
struct Shape {
    cells: usize,
    loose: usize,
    points: usize,
    packed: usize,
    halves: usize,
    words: usize,
}

fn point(cells: usize, x: usize, y: usize) -> [f32; 3] {
    let [u, v] = [x, y].map(|n| n as f32 / cells as f32 - 0.5);
    [u, v, 0.2 * (u * 9.0).sin() * (v * 7.0).cos() + ((x * 7 + y * 3) % 5) as f32 * 0.01]
}

fn corners(cells: usize) -> Vec<u32> {
    let row = cells + 1;
    let first = (0..cells * cells).map(|n| n / cells * row + n % cells);
    first.flat_map(|a| [a, a + 1, a + row, a + 1, a + row + 1, a + row].map(|n| n as u32)).collect()
}

fn turned(n: usize) -> [f32; 12] {
    let (sin, cos) = (n as f32 * 0.4).sin_cos();
    [cos, -sin, 0.0, 0.0, sin, cos, 0.0, 0.0, 0.0, 0.0, 1.0, n as f32 * 0.01]
}

#[derive(Default)]
struct Kept(Vec<u8>);

impl Kept {
    fn put<const N: usize>(&mut self, values: impl Iterator<Item = [u8; N]>) -> usize {
        self.0.resize(self.0.len().next_multiple_of(256), 0);
        let at = self.0.len();
        values.for_each(|value| self.0.extend_from_slice(&value));
        at
    }

    fn shape(&mut self, cells: usize) -> Shape {
        let points: Vec<[f32; 3]> = (0..=cells).flat_map(|y| (0..=cells).map(move |x| point(cells, x, y))).collect();
        let corners = corners(cells);
        let loose = if cells > LOOSE_AT_MOST { &[] } else { corners.as_slice() };
        let short = |v: f32| ((v * 32767.0) as i16).to_le_bytes();
        Shape {
            cells,
            loose: self.put(loose.iter().flat_map(|&n| points[n as usize]).map(f32::to_le_bytes)),
            points: self.put(points.iter().flatten().map(|v| v.to_le_bytes())),
            packed: self.put(points.iter().flat_map(|&[x, y, z]| [x, y, z, 1.0]).map(short)),
            halves: self.put(corners.iter().map(|&n| (n as u16).to_le_bytes())),
            words: self.put(corners.iter().map(|n| n.to_le_bytes())),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Level {
    at: u64,
    shape: usize,
    by_the_title: bool,
}

struct Fleet {
    scene: Scene,
    memory: Buffer,
    scratch: Buffer,
    placed: Buffer,
    shapes: [Shape; CELLS_ACROSS.len()],
    places: usize,
    top: u64,
    levels: RefCell<Vec<Level>>,
    sent: Cell<u64>,
    tracer: Tracer,
}

fn waits(list: This) {
    call(list, 26, [1, at(&[2u64, 0, 0, 0])]);
}

fn small_block(bytes: u64) -> u64 {
    let at = structures::create_guest_allocation(bytes, |_| 0);
    assert_ne!(at, 0, "memory for a structure");
    at
}

impl Fleet {
    fn new(scene: Scene) -> Fleet {
        crate::raytracing::bvh::now_hooked(0);
        let (heap, _) = reserved(MEMORY, WRITE_COMBINED);
        let mut kept = Kept::default();
        let shapes = CELLS_ACROSS.map(|cells| kept.shape(cells));
        let places = kept.put((0..PLACES).flat_map(turned).map(f32::to_le_bytes));
        assert!(kept.0.len() as u64 <= SHAPES, "{} bytes of shapes", kept.0.len());
        let memory = Buffer::made(heap, SCRATCHES, SHAPES, VERTICES, false);
        memory.written(&kept.0);
        Fleet {
            scene,
            memory,
            scratch: Buffer::made(heap, 0, SCRATCHES, STORED, true),
            placed: Buffer::made(heap, SCRATCHES + SHAPES, INPUTS, VERTICES, false),
            shapes,
            places,
            top: block(),
            levels: RefCell::new(Vec::new()),
            sent: Cell::new(0),
            tracer: Tracer::new(RAYS_ACROSS),
        }
    }

    fn at(&self, offset: usize) -> u64 {
        self.memory.at() + offset as u64
    }

    fn geometries(&self, n: usize) -> Vec<Geometry> {
        let shape = self.shapes[n * 5 % self.shapes.len()];
        let [corners, points] = [shape.cells * shape.cells * 6, (shape.cells + 1) * (shape.cells + 1)].map(|n| n as u32);
        let plain = Geometry { flags: (n % 2) as u32, vertices: points, stride: POINT as u64, ..Default::default() };
        let loose = Geometry { vertex_format: FLOATS3, vertices: corners, vertex_at: self.at(shape.loose), ..plain };
        let shared = Geometry {
            transform: self.at(self.places + n % PLACES * PLACE),
            index_format: HALVES,
            vertex_format: FLOATS3,
            indices: corners,
            index_at: self.at(shape.halves),
            vertex_at: self.at(shape.points),
            ..plain
        };
        let packed = Geometry {
            index_format: WORDS,
            vertex_format: SHORTS4,
            indices: corners,
            index_at: self.at(shape.words),
            vertex_at: self.at(shape.packed),
            stride: 8,
            ..plain
        };
        match n / 3 % 4 {
            0 if shape.cells <= LOOSE_AT_MOST => vec![loose],
            0 | 1 => vec![packed],
            2 => vec![shared],
            _ => vec![shared, packed],
        }
    }

    fn renewed(&self, round: usize) -> Vec<usize> {
        let made = |n: usize| {
            let by_the_title = (round + n) % 5 == 0;
            let at = small_block(if by_the_title { OF_THE_TITLE } else { IN_A_SLAB });
            Level { at, shape: round * 31 + n, by_the_title }
        };
        let mut levels = self.levels.borrow_mut();
        if levels.is_empty() {
            levels.extend((0..LEVELS).map(made));
            return (0..LEVELS).collect();
        }
        let gone: Vec<usize> = (0..RENEWED).map(|n| (round * 5 + n * 4) % LEVELS).collect();
        gone.iter().for_each(|&n| freed(std::mem::replace(&mut levels[n], made(n)).at));
        gone
    }

    fn built(&self, list: This, new: &[usize]) {
        let levels = self.levels.borrow();
        let new: Vec<(Level, Vec<Geometry>)> = new.iter().map(|&n| (levels[n], self.geometries(levels[n].shape))).collect();
        let inputs = |flags: u32, geometries: &[Geometry]| Inputs {
            kind: BOTTOM,
            flags,
            count: geometries.len() as u32,
            layout: 0,
            at: at(geometries),
        };
        let given: Vec<Rehydrate> = new
            .iter()
            .filter(|(level, _)| !level.by_the_title)
            .map(|(level, geometries)| Rehydrate { dest: level.at, inputs: inputs(UPDATED | TRACED_FAST, geometries), rest: [0; 2] })
            .collect();
        structures::rehydrate_structures(list as usize, given.len() as u32, given.as_ptr().cast(), std::ptr::null());
        for (level, geometries) in new.iter().filter(|(level, _)| level.by_the_title) {
            waits(list);
            let request = [self.scratch.at() + ANSWERED, 0];
            let build = Build {
                dest: level.at,
                inputs: inputs(COMPACTABLE | TRACED_FAST, geometries),
                scratch: self.scratch.at(),
                requests: 1,
                requests_at: at(&request),
                ..Default::default()
            };
            structures::build_structures(list as usize, 1, at(&build) as *const u8);
        }
    }

    fn frame(&self, record: impl FnOnce(This)) -> Vec<u8> {
        let placed = |(n, level): (usize, &Level)| {
            let [x, y] = [n % SIDE, n / SIDE].map(|cell| (cell as f32 + 0.5) / SIDE as f32 * 2.4 - 1.2);
            let transform = [[0.28, 0.0, 0.0, x], [0.0, 0.28, 0.0, y], [0.0, 0.0, 1.0, 0.6]];
            Instance { transform, id: n as u32 | 0xff << 24, flags: 0, at: level.at }
        };
        crate::submission::frame::begun_for_test(1);
        self.placed.written(&self.levels.borrow().iter().enumerate().map(placed).collect::<Vec<Instance>>());
        let list = self.scene.opened(0);
        record(list);
        waits(list);
        let inputs = Inputs { kind: TOP, flags: TRACED_FAST, count: LEVELS as u32, layout: 0, at: self.placed.at() };
        let top = Build { dest: self.top, inputs, scratch: self.scratch.at() + OF_THE_TOP, ..Default::default() };
        structures::build_structures(list as usize, 1, at(&top) as *const u8);
        call(list, CLOSE, []);
        call(self.scene.queue, 10, [1, at(&[list])]);
        self.sent.set(self.sent.get() + 1);
        self.scene.ended(self.sent.get());
        self.scene.presented();
        self.tracer.traced(self.top)
    }

    fn copied(&self, list: This, n: usize) -> u64 {
        let level = &mut self.levels.borrow_mut()[n];
        let copy = small_block(IN_A_SLAB);
        structures::copy_structure(list as usize, copy, level.at, CLONE);
        std::mem::replace(&mut level.at, copy)
    }

    fn round(&self, round: usize) -> usize {
        let new = self.renewed(round);
        let mut before = self.frame(|list| self.built(list, &new));
        let hits = hits(&before);
        assert!(hits * 4 > before.len() / RAY_BYTES, "round {round}: {hits} rays hit");
        let one = |by_the_title: bool| new.iter().copied().find(|&n| self.levels.borrow()[n].by_the_title == by_the_title);
        let copied = [true, false].map(|by_the_title| one(by_the_title).expect("levels of both kinds"));
        let (mut alike, mut in_a_row, mut astray, mut frame) = (false, 0, 0, 0);
        while frame < FRAMES_A_ROUND || in_a_row > 0 {
            let mut left = Vec::new();
            let now = self.frame(|list| {
                if frame == round % 2 {
                    left.extend(copied.map(|n| self.copied(list, n)));
                }
            });
            left.into_iter().for_each(freed);
            let (_, elsewhere) = unlike(&before, &now);
            if elsewhere.is_empty() {
                (alike, in_a_row) = (true, 0);
            } else {
                astray += 1;
                println!("round {round}, frame {frame}: {} rays end elsewhere", elsewhere.len());
                for ends in elsewhere.iter().take(4) {
                    let level = ends.iter().filter(|end| end.hit).map(|end| self.levels.borrow()[end.instance as usize]).next();
                    println!("    {level:?}: {ends:?}");
                }
                if alike {
                    in_a_row += 1;
                    assert!(in_a_row < MOST_IN_A_ROW, "round {round}, frame {frame}: a level is not what it was");
                } else {
                    before = now;
                }
            }
            frame += 1;
        }
        let memory = structures::memory();
        println!(
            "round {round}: {hits} rays hit, {} levels compacted so far, {} KB to {} KB, {} given up, {astray} frames astray",
            memory.prebuilt_compacted,
            memory.compacted_from >> 10,
            memory.compacted_to >> 10,
            memory.abandoned
        );
        astray
    }
}

fn played(compacted: bool) {
    a_card();
    let scene = Scene::new(Has::Nothing);
    scene.filled();
    assert!(crate::host::idle());
    let fleet = Fleet::new(scene);
    let rounds = std::env::var(ROUNDS).map_or(3, |rounds| rounds.parse().expect("a number of rounds"));
    let astray: usize = (0..rounds).map(|round| fleet.round(round)).sum();
    crate::host::host().expect("a card").log_messages();
    assert!(astray == 0 || on_windows_own_software_card(), "{astray} frames astray");
    let (made, smaller) = (LEVELS + (rounds - 1) * RENEWED, structures::memory().prebuilt_compacted as usize);
    assert!(if compacted { smaller > made / 2 } else { smaller == 0 }, "{smaller} of {made} levels compacted");
}

#[test]
fn levels_compacted_once_built_are_traced_as_before() {
    const TEST: &str = "rays::compacted::levels_compacted_once_built_are_traced_as_before";
    if let Some((role, _)) = role() {
        return played(role == COMPACTED);
    }
    if !the_card_traces() {
        return;
    }
    let folder = std::env::temp_dir().join(format!("coroq-levels-{}", std::process::id()));
    for role in [LEFT_WHOLE, COMPACTED] {
        without_a_fault(&played_by_a_process_of_its_own(TEST, role, &folder));
    }
    std::fs::remove_dir_all(&folder).expect("the test's own folder");
}
