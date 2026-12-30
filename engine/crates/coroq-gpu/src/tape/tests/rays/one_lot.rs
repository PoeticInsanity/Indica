// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::time::Duration;

use super::super::title::{self, CLOSE, COPIED_FROM, COPIED_INTO, Scene, address, bytes, heap, turned};
use super::super::{Has, a_card, ended_in_time, on_windows_own_software_card, role, the_card_traces, tries, without_a_fault};
use super::*;
use structures::one_lot::tests as lots;

pub(in super::super) const SWITCH: &str = "COROQ_RT_ONE_LOT";
const ONE_BY_ONE: &str = "record the calls of a list one by one";
const IN_ONE_GO: &str = "record the calls of a list in one go";
const BACKWARDS: &str = "record the calls of a list in one go, their builds backwards";
pub(in super::super) const NOTED: &str = "record the calls of a list in one go, every list noted";
const PAST_GROUPS: &str = "COROQ_RT_ONE_LOT_GROUPS";
const PAST_A_GROUP: &str = "record the calls of a list in one go, past barriers given in a group";
const ENDED_BY_A_GROUP: &str = "record the calls of a list in one go, a lot ended by barriers given in a group";
const ROLES: [&str; 6] = [ONE_BY_ONE, IN_ONE_GO, BACKWARDS, NOTED, PAST_A_GROUP, ENDED_BY_A_GROUP];

fn plays(which: &str) -> bool {
    role().is_some_and(|(role, _)| role == which)
}

fn in_groups() -> bool {
    plays(PAST_A_GROUP) || plays(ENDED_BY_A_GROUP)
}

pub(in super::super) fn switched(child: &mut std::process::Command, role: &str) {
    if ROLES.contains(&role) {
        child.env(SWITCH, if role == ONE_BY_ONE { "0" } else { "1" });
        child.env(PAST_GROUPS, if role == PAST_A_GROUP { "1" } else { "0" });
    }
    if role == BACKWARDS {
        child.env(lots::BACKWARDS, "1");
    }
}

const FRAMES: u64 = 10;
const RAYS_ACROSS: u32 = 128;
const SIDE: usize = 4;
const LEVELS: usize = SIDE * SIDE;
const BODIES: std::ops::Range<usize> = 0..6;
const BUILT: std::ops::Range<usize> = 6..12;
const GIVEN: std::ops::Range<usize> = 12..16;
const A_CALL: usize = 4;
const FULL_SCRATCH: u64 = 4;
const BUILT_TWICE: u64 = 6;

const CELLS: usize = 8;
const POINTS: usize = (CELLS + 1) * (CELLS + 1);
const TRIANGLES: usize = CELLS * CELLS * 2;
const PACKED_POINTS: u32 = 16;
const PACKED_CORNERS: u32 = 53;
const HEAD: usize = 32;
const PACKED_POINT: usize = 8;
const SHAPE: usize = 0x400;

const BUILT_FAST: u32 = 8;
const OF_A_BODY: u32 = UPDATABLE | COMPACTABLE | BUILT_FAST;

const EACH: u64 = 0x1_0000;
const SCRATCHES: u64 = 24 * EACH;
const OF_THE_TOP: u64 = 22 * EACH;
const SIZES: u64 = 23 * EACH;
const SHAPES: u64 = 0x1_0000;
const PLACES: u64 = 0x1_0000;

fn packed_corners() -> Vec<u8> {
    let row = CELLS + 1;
    let triangles = (0..CELLS * CELLS).map(|n| n / CELLS * row + n % CELLS);
    let triangles = triangles.flat_map(|a| [[a, a + 1, a + row], [a + 1, a + row + 1, a + row]]);
    let triangles = triangles.map(|[a, b, c]| (a | b << 7 | c << 14) as u32);
    let head = [1, TRIANGLES as u32, 0, 0, 0, 0, 0];
    let corners = (0..POINTS as u16).flat_map(u16::to_le_bytes);
    head.into_iter().chain(triangles).flat_map(u32::to_le_bytes).chain(corners).collect()
}

fn packed_points(body: usize, seed: u64) -> Vec<u8> {
    const ALONG: f32 = 1.0 / 65536.0;
    const DEEP: f32 = 1.0 / 16384.0;
    let head = [-0.5f32, -0.5, -0.5].map(f32::to_bits).into_iter().chain([2]);
    let head = head.chain([ALONG, ALONG, DEEP].map(f32::to_bits)).chain([0]);
    let points = (0..POINTS).flat_map(|n| {
        let [x, y] = [n % (CELLS + 1), n / (CELLS + 1)];
        let [a, b] = [x, y].map(|cell| (cell * 65536 / CELLS) as u32);
        let deep = (x as u64 * 3 + y as u64 * 5 + body as u64 * 11 + seed * 7) % 16;
        [a << 8 | b & 0xff, b >> 8 | (deep as u32 * 512) << 16]
    });
    head.chain(points).flat_map(u32::to_le_bytes).collect()
}

#[derive(Clone, Copy)]
struct Level {
    at: u64,
    seed: u64,
    size: Option<u64>,
}

struct Fleet {
    scene: Scene,
    shapes: Buffer,
    scratch: Buffer,
    places: Buffer,
    told: This,
    top: u64,
    levels: RefCell<Vec<Level>>,
    tracer: Tracer,
}

fn waits(list: This) {
    call(list, 26, [1, at(&[2u64, 0, 0, 0])]);
}

fn sizes_turned(list: This, buffer: This, to_be_copied: bool) {
    if !in_groups() {
        let [before, after] = if to_be_copied { [title::STORED, COPIED_FROM] } else { [COPIED_FROM, title::STORED] };
        return turned(list, buffer, before, after);
    }
    let pair = |[shaders, copies]: [u64; 2]| if to_be_copied { shaders | copies << 32 } else { copies | shaders << 32 };
    let barrier: [u64; 5] = [pair([0x1000, 0x200]), pair([0x10, 0x800]), buffer as u64, 0, u64::MAX];
    call(list, 146, [1, at(&[2 | 1 << 32, at(&barrier)])]);
}

fn some_block(bytes: u64) -> u64 {
    let at = structures::create_guest_allocation(bytes, |_| 0);
    assert_ne!(at, 0, "memory for a structure");
    at
}

impl Fleet {
    fn new(scene: Scene) -> Fleet {
        crate::raytracing::bvh::now_hooked(0);
        let (memory, _) = reserved(SCRATCHES + SHAPES + PLACES, WRITE_COMBINED);
        let level = |_| Level { at: some_block(0x1000), seed: 0, size: None };
        Fleet {
            scene,
            scratch: Buffer::made(memory, 0, SCRATCHES, STORED, true),
            shapes: Buffer::made(memory, SCRATCHES, SHAPES, VERTICES, false),
            places: Buffer::made(memory, SCRATCHES + SHAPES, PLACES, VERTICES, false),
            told: title::placed(heap(PLACES), 0, &bytes(PLACES)),
            top: block(),
            levels: RefCell::new((0..LEVELS).map(level).collect()),
            tracer: Tracer::new(RAYS_ACROSS),
        }
    }

    fn written(&self) {
        let mut shapes = vec![0u8; SHAPES as usize];
        put(&mut shapes, LEVELS * SHAPE, &packed_corners());
        let levels = self.levels.borrow();
        for (n, level) in levels.iter().enumerate() {
            put(&mut shapes, n * SHAPE, &packed_points(n, level.seed));
        }
        self.shapes.written(&shapes);
        let place = |(n, level): (usize, &Level)| {
            let [x, y] = [n % SIDE, n / SIDE].map(|cell| (cell as f32 + 0.5) / SIDE as f32 * 2.4 - 1.2);
            let transform = [[0.56, 0.0, 0.0, x], [0.0, 0.56, 0.0, y], [0.0, 0.0, 1.0, 0.75]];
            Instance { transform, id: n as u32 | 0xff << 24, flags: 0, at: level.at }
        };
        self.places.written(&levels.iter().enumerate().map(place).collect::<Vec<Instance>>());
    }

    fn geometry(&self, n: usize) -> Geometry {
        Geometry {
            index_format: PACKED_CORNERS,
            vertex_format: PACKED_POINTS,
            indices: 3 * TRIANGLES as u32,
            vertices: POINTS as u32,
            index_at: self.shapes.at() + (LEVELS * SHAPE) as u64,
            vertex_at: self.shapes.at() + (n * SHAPE + HEAD) as u64,
            stride: PACKED_POINT as u64,
            ..Default::default()
        }
    }

    fn built(&self, list: This, builds: &[(usize, u32)], [scratch_full, twice]: [bool; 2]) {
        let levels = self.levels.borrow();
        let geometries: Vec<Geometry> = builds.iter().map(|&(n, _)| self.geometry(n)).collect();
        let requests: Vec<[u64; 2]> = (0..builds.len() as u64).map(|n| [self.scratch.at() + SIZES + 8 * n, 0]).collect();
        let given: Vec<Build> = (builds.iter().zip(&geometries).zip(&requests).enumerate())
            .map(|(place, ((&(n, flags), geometry), request))| {
                let (dest, updated) = (levels[n].at, flags & UPDATED != 0);
                let place = if scratch_full { place % A_CALL } else { place };
                Build {
                    dest,
                    inputs: Inputs { kind: BOTTOM, flags, count: 1, layout: 0, at: at(geometry) },
                    source: if updated { dest } else { 0 },
                    scratch: self.scratch.at() + place as u64 * EACH,
                    requests: u32::from(!updated),
                    requests_at: at(request),
                    ..Default::default()
                }
            })
            .collect();
        waits(list);
        for (n, call) in given.chunks(A_CALL).enumerate() {
            if (scratch_full || twice) && n != 0 {
                waits(list);
            }
            structures::build_structures(list as usize, call.len() as u32, call.as_ptr().cast());
        }
        let scratch = self.scratch.object();
        sizes_turned(list, scratch, true);
        waits(list);
        for (n, _) in builds.iter().enumerate().filter(|(_, (_, flags))| flags & UPDATED == 0) {
            let at = 8 * n as u64;
            call(list, 15, [self.told as u64, at, scratch as u64, SIZES + at, 8]);
        }
        sizes_turned(list, scratch, false);
        waits(list);
    }

    fn given(&self, list: This, new: &[usize]) {
        let levels = self.levels.borrow();
        let geometries: Vec<Geometry> = new.iter().map(|&n| self.geometry(n)).collect();
        let inputs = |geometry| Inputs { kind: BOTTOM, flags: UPDATED | TRACED_FAST, count: 1, layout: 0, at: at(geometry) };
        let given = new.iter().zip(&geometries).map(|(&n, geometry)| Rehydrate { dest: levels[n].at, inputs: inputs(geometry), rest: [0; 2] });
        let given: Vec<Rehydrate> = given.collect();
        structures::rehydrate_structures(list as usize, given.len() as u32, given.as_ptr().cast(), std::ptr::null());
        waits(list);
    }

    fn compacted(&self, list: This) -> Vec<u64> {
        let mut gone = Vec::new();
        for level in self.levels.borrow_mut().iter_mut() {
            if let Some(size) = level.size.take() {
                let smaller = some_block(size);
                structures::copy_structure(list as usize, smaller, level.at, COMPACT);
                gone.push(std::mem::replace(&mut level.at, smaller));
            }
        }
        if !gone.is_empty() {
            waits(list);
        }
        gone
    }

    fn frame(&self, frame: u64) -> Vec<u8> {
        crate::submission::frame::begun_for_test(1);
        let list = self.scene.opened(0);
        let mut gone = self.compacted(list);
        let anew = |n: usize, every: u64| frame == 0 || (frame + n as u64).is_multiple_of(every);
        let mut builds: Vec<(usize, u32)> = Vec::new();
        if frame == BUILT_TWICE {
            builds.push((BODIES.start, OF_A_BODY));
        }
        builds.extend(BODIES.map(|n| (n, if anew(n, 5) && frame != BUILT_TWICE { OF_A_BODY } else { OF_A_BODY | UPDATED })));
        builds.extend(BUILT.filter(|&n| anew(n, 4)).map(|n| (n, COMPACTABLE | TRACED_FAST)));
        if frame == BUILT_TWICE {
            builds[1..=A_CALL].rotate_left(1);
        }
        let given: Vec<usize> = GIVEN.filter(|&n| anew(n, 3)).collect();
        for (n, level) in self.levels.borrow_mut().iter_mut().enumerate() {
            if !given.contains(&n) && !builds.iter().any(|&(one, _)| one == n) {
                continue;
            }
            level.seed = frame + 1;
            if frame != 0 && !BODIES.contains(&n) {
                gone.push(std::mem::replace(&mut level.at, some_block(if given.contains(&n) { 0x100 } else { 0x1000 })));
            }
        }
        self.written();
        let full = frame % FULL_SCRATCH == FULL_SCRATCH - 1;
        let before = lots::counted();
        self.built(list, &builds, [full, frame == BUILT_TWICE]);
        if !given.is_empty() {
            self.given(list, &given);
        }
        let inputs = Inputs { kind: TOP, flags: TRACED_FAST, count: LEVELS as u32, layout: 0, at: self.places.at() };
        let top = Build { dest: self.top, inputs, scratch: self.scratch.at() + OF_THE_TOP, ..Default::default() };
        structures::build_structures(list as usize, 1, at(&top) as *const u8);
        waits(list);
        call(list, CLOSE, []);
        call(self.scene.queue, 10, [1, at(&[list])]);
        self.scene.ended(frame + 1);
        self.counted(frame, before, (&builds, &given), full);
        self.scene.presented();
        gone.into_iter().for_each(freed);
        self.sizes(frame, &builds);
        self.tracer.traced(self.top)
    }

    fn counted(&self, frame: u64, before: [u64; 5], (builds, given): (&[(usize, u32)], &[usize]), full: bool) {
        let now = lots::counted();
        let [calls, lots, made, apart, past] = std::array::from_fn(|n| now[n] - before[n]);
        let of_the_title = builds.len().div_ceil(A_CALL) as u64;
        println!("frame {frame}: {calls} calls of {made} builds in {lots} lots, {apart} calls apart, {past} past a group");
        if std::env::var(SWITCH).is_ok_and(|on| on == "0") {
            assert_eq!([calls, lots, made, apart, past], [0; 5]);
            return;
        }
        assert_eq!(calls, of_the_title + u64::from(!given.is_empty()), "frame {frame}");
        assert_eq!(made, (builds.len() + given.len()) as u64, "frame {frame}");
        assert_eq!(apart, if full { of_the_title - 1 } else { u64::from(frame == BUILT_TWICE) }, "frame {frame}");
        let follows = u64::from(!given.is_empty());
        assert_eq!(lots, 1 + apart + if plays(ENDED_BY_A_GROUP) { follows } else { 0 }, "frame {frame}");
        assert_eq!(past, if plays(PAST_A_GROUP) { follows } else { 0 }, "frame {frame}");
    }

    fn sizes(&self, frame: u64, builds: &[(usize, u32)]) {
        let mut levels = self.levels.borrow_mut();
        let mut told = Vec::new();
        for (n, &(level, flags)) in builds.iter().enumerate().filter(|(_, (_, flags))| flags & UPDATED == 0) {
            let size = unsafe { (address(self.told) as *const u64).add(n).read_volatile() };
            assert!((0x100..0x1_0000).contains(&size), "frame {frame}, level {level}: a size of {size:#x}");
            if flags & UPDATABLE == 0 {
                levels[level].size = Some(size);
            }
            told.push((level, size));
        }
        println!("sizes of frame {frame}: {told:x?}");
    }
}

fn played(folder: &Path) {
    a_card();
    if in_groups() {
        title::newer_device();
    }
    let scene = Scene::new(Has::Nothing);
    scene.filled();
    assert!(crate::host::idle());
    let fleet = Fleet::new(scene);
    let mut before = Vec::new();
    for frame in 0..FRAMES {
        let ends = fleet.frame(frame);
        let hits = hits(&ends);
        assert!(hits * 2 > ends.len() / RAY_BYTES, "frame {frame}: {hits} rays hit");
        assert!(ends != before, "frame {frame} shows the same again");
        std::fs::write(kept(folder, frame), &ends).expect("the rays' ends");
        before = ends;
    }
    crate::host::host().expect("a card").log_messages();
}

fn played_to_its_end(test: &str, role: &str, folder: &Path) -> String {
    const A_RUN: Duration = Duration::from_secs(45);
    for _ in 0..3 {
        if let (Some(status), text) = ended_in_time(test, role, folder, A_RUN) {
            assert!(status.success() && text.contains("1 passed"), "{role}: {status}");
            return text;
        }
        assert!(on_windows_own_software_card(), "{role}: still under way after {A_RUN:?}");
        println!("{role}: rays that never leave a structure the card itself built astray");
    }
    panic!("{role}: never at its end");
}

fn elsewhere(then: &Path, now: &Path, frame: u64) -> BTreeSet<u32> {
    let [then, now] = [then, now].map(|folder| std::fs::read(kept(folder, frame)).expect("the rays' ends"));
    unlike(&then, &now).1.iter().flatten().filter(|end| end.hit).map(|end| end.instance).collect()
}

#[test]
fn calls_recorded_in_one_go_build_what_they_build_one_by_one() {
    const TEST: &str = "rays::one_lot::calls_recorded_in_one_go_build_what_they_build_one_by_one";
    if let Some((_, folder)) = role() {
        return played(&folder);
    }
    if !the_card_traces() {
        return;
    }
    let folder = std::env::temp_dir().join(format!("coroq-lots-{}", std::process::id()));
    let mut never_alike: Option<BTreeSet<(usize, u64, u32)>> = None;
    for n in 1..=tries(Has::Rays) {
        let folders: [PathBuf; ROLES.len()] = std::array::from_fn(|role| {
            let folder = folder.join(format!("{n}-{role}"));
            std::fs::create_dir_all(&folder).expect("a folder");
            without_a_fault(&played_to_its_end(TEST, ROLES[role], &folder));
            folder
        });
        let [one_by_one, others @ ..] = &folders;
        let mut now = BTreeSet::new();
        for (role, folder) in others.iter().enumerate() {
            for frame in 0..FRAMES {
                now.extend(elsewhere(one_by_one, folder, frame).into_iter().map(|level| (role, frame, level)));
            }
        }
        println!("try {n}: {now:?} end elsewhere");
        let left = never_alike.take().map_or_else(|| now.clone(), |before| &before & &now);
        if never_alike.insert(left).is_empty() {
            break;
        }
    }
    std::fs::remove_dir_all(&folder).expect("the test's own folder");
    assert_eq!(never_alike, Some(BTreeSet::new()), "levels that are never what they are one by one");
}

const COPIED: &str = "copy a buffer to a texture, then build";

fn copied_then_built() {
    use crate::submission::barriers::{Wait, noted};
    const ACROSS: u32 = 64;
    const TEXELS: u64 = 4 * (ACROSS * ACROSS) as u64;
    a_card();
    let fleet = Fleet::new(Scene::new(Has::Nothing));
    fleet.scene.filled();
    fleet.written();
    let picture = |side| title::committed(&title::plane(side, side, 0));
    let (from_the_title, from_the_card) = (picture(title::SIDE), picture(ACROSS));
    let source = Buffer::made(reserved(4 * TEXELS, WRITE_COMBINED).0, 0, TEXELS, STORED, true);
    assert!(crate::memory::regions::owned(source.at() as usize, TEXELS as usize), "a buffer the card writes");
    crate::submission::frame::begun_for_test(1);
    let list = fleet.scene.opened(0);
    let into = |texture: This, from: &[u64; 6]| {
        turned(list, texture, title::COMMON, COPIED_INTO);
        noted::taken();
        call(list, 16, [at(&[texture as u64, 0, 0, 0, 0, 0]), 0, 0, 0, at(from), 0]);
        noted::taken()
    };
    let of_the_title = into(from_the_title, &fleet.scene.texels());
    assert!(of_the_title.is_empty(), "the title's bytes go through a buffer nothing else writes: {of_the_title:?}");
    turned(list, source.object(), title::STORED, COPIED_FROM);
    let size = [u64::from(title::RGBA8) | u64::from(ACROSS) << 32, u64::from(ACROSS) | 1 << 32, u64::from(ACROSS * 4)];
    let copied = into(from_the_card, &[source.object() as u64, 1, 0, size[0], size[1], size[2]]);
    turned(list, source.object(), COPIED_FROM, title::STORED);
    fleet.built(list, &[(0, OF_A_BODY)], [false, false]);
    assert!(crate::submission::list::due(list).is_some_and(|due| due.is_some()), "a lot still open where shaders have the buffer back");
    let waits: Vec<Wait> = copied.into_iter().chain(noted::taken()).collect();
    assert_eq!(waits, [Wait::CopyBefore, Wait::CopyAfter], "what the copy read is waited for before shaders write it again");
    call(list, CLOSE, []);
    call(fleet.scene.queue, 10, [1, at(&[list])]);
    fleet.scene.ended(1);
    crate::host::host().expect("a card").log_messages();
}

#[test]
fn a_copy_to_a_texture_is_waited_for_before_shaders_write_what_it_read() {
    const TEST: &str = "rays::one_lot::a_copy_to_a_texture_is_waited_for_before_shaders_write_what_it_read";
    if role().is_some() {
        return copied_then_built();
    }
    if !the_card_traces() {
        return;
    }
    let folder = std::env::temp_dir().join(format!("coroq-copied-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    without_a_fault(&played_to_its_end(TEST, COPIED, &folder));
    std::fs::remove_dir_all(&folder).expect("the test's own folder");
}
