// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later


use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::*;

use super::super::Run;
use super::super::card::{Part, Taker};
use super::stock::{Buffer, STORED, VERTICES, WRITE_COMBINED, reserved};
use super::title::{at, call};
use crate::device::object::This;
use crate::host::{root_param_constants, root_param_descriptor, root_signature_from_params};
use crate::memory::host_pools::Pool;
use crate::raytracing::structures;

pub(super) mod compacted;
pub(super) mod copied;
pub(super) mod one_lot;
pub(super) mod two_lists;
mod unsent_top;

const PROGRAM: &[u8] = include_bytes!("../../raytracing/structures/trace_preference/trace_both.dxil");
const ACROSS: u32 = 64;
const RAYS: usize = (ACROSS * ACROSS) as usize;
const RAY_BYTES: usize = 32;

struct Tracer {
    across: u32,
    root: ID3D12RootSignature,
    program: ID3D12PipelineState,
}

impl Tracer {
    fn new(across: u32) -> Tracer {
        let device = &crate::host::host().expect("a card").device;
        let parts = [
            root_param_constants(0, 4),
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
        ];
        let root = root_signature_from_params(device, &parts).expect("a root signature");
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: PROGRAM.as_ptr().cast(), BytecodeLength: PROGRAM.len() },
            ..Default::default()
        };
        let program = unsafe { device.CreateComputePipelineState(&desc) }.expect("ray queries");
        Tracer { across, root, program }
    }

    fn traced(&self, top: u64) -> Vec<u8> {
        let host = crate::host::host().expect("a card");
        let rays = self.across * self.across;
        let len = u64::from(rays) * RAY_BYTES as u64;
        let ends = host.uav_buffer(Pool::Diagnostics, len).expect("memory for the rays' ends");
        let list = host.new_list().expect("a list");
        let gpu = structures::recorded::place_of(top).expect("the top level stands");
        let constants = [self.across, 0.5f32.to_bits(), 4.0f32.to_bits(), 0];
        unsafe {
            list.list.SetComputeRootSignature(&self.root);
            list.list.SetPipelineState(&self.program);
            list.list.SetComputeRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
            list.list.SetComputeRootShaderResourceView(1, gpu);
            list.list.SetComputeRootUnorderedAccessView(2, ends.GetGPUVirtualAddress());
            list.list.Dispatch(rays.div_ceil(64), 1, 1);
        }
        list.close();
        host.execute(&[&list]);
        assert!(crate::host::idle());
        read_back(&ends, 0, len)
    }
}

fn read_back(buffer: &ID3D12Resource, offset: u64, len: u64) -> Vec<u8> {
    let read = Mutex::new(Vec::new());
    let keep = |_: &Part, _: u64, bytes: &[u8]| {
        read.lock().expect("the bytes").extend_from_slice(Part::read(bytes).expect("the bytes").1);
    };
    let mut taker = Taker::new(crate::host::host().expect("a card"), 0, &keep).expect("room");
    let run = Run { owner: 0, class: 16, flags: 0, at: 0, len, buffer: buffer.clone(), offset, unlike: false, kept: Arc::new(()) };
    taker.run(&run).expect("copied");
    taker.finished().expect("read back");
    read.into_inner().expect("the bytes")
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Geometry {
    kind: u32,
    flags: u32,
    transform: u64,
    index_format: u32,
    vertex_format: u32,
    indices: u32,
    vertices: u32,
    index_at: u64,
    vertex_at: u64,
    stride: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Inputs {
    kind: u32,
    flags: u32,
    count: u32,
    layout: u32,
    at: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Build {
    dest: u64,
    inputs: Inputs,
    source: u64,
    scratch: u64,
    requests: u32,
    requests_at: u64,
    rest: [u64; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rehydrate {
    dest: u64,
    inputs: Inputs,
    rest: [u64; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Instance {
    transform: [[f32; 4]; 3],
    id: u32,
    flags: u32,
    at: u64,
}

const TOP: u32 = 0;
const BOTTOM: u32 = 1;
const UPDATABLE: u32 = 1;
const COMPACTABLE: u32 = 2;
const TRACED_FAST: u32 = 4;
const UPDATED: u32 = 0x20;
const CLONE: u32 = 0;
const COMPACT: u32 = 1;

const FLOATS3: u32 = 6;
const HALVES: u32 = 57;
const POINT: usize = 12;

const CELLS: usize = 4;
const CORNERS: usize = CELLS * CELLS * 6;
const POINTS: usize = (CELLS + 1) * (CELLS + 1);

const TURNS: u64 = 8;
const APART: usize = 4;

const INPUTS: u64 = 0x1_0000;
const SHEET: usize = 0;
const GRID: usize = 0x1000;
const GRID_INDICES: usize = 0x1800;
const GRID_PLACE: usize = 0x1c00;
const LEDGE: usize = 0x2000;
const WAVES: usize = 0x3000;
const WAVE: usize = 0x800;
const SIZE_ANSWERED: u64 = 3 * SCRATCH_EACH;
const INSTANCES: usize = 0x6000;
const FRAME_INSTANCES: usize = 0x100;
const LEFT_INSTANCE: usize = INSTANCES + APART * FRAME_INSTANCES;
const MIDDLE_INSTANCES: usize = 0x7000;
const LEFT_BUILT: u64 = 2;
const SCRATCH: u64 = 0x4_0000;
const SCRATCH_EACH: u64 = 0x1_0000;
const HEAP: u64 = 1 << 20;
const BLOCK: u64 = 0x2_0000;

fn place(cell: usize) -> f32 {
    cell as f32 / CELLS as f32 - 0.5
}

fn height(x: usize, y: usize, seed: u64) -> f32 {
    ((x as u64 * 3 + y as u64 * 5 + seed * 7) % 16) as f32 / 64.0
}

fn points(seed: u64) -> Vec<[f32; 3]> {
    let across = CELLS + 1;
    (0..POINTS).map(|n| (n % across, n / across)).map(|(x, y)| [place(x), place(y), height(x, y, seed)]).collect()
}

fn indices() -> Vec<u16> {
    let across = CELLS + 1;
    let cell = |n: usize| {
        let first = n / CELLS * across + n % CELLS;
        [first, first + 1, first + across, first + 1, first + across + 1, first + across].map(|n| n as u16)
    };
    (0..CELLS * CELLS).flat_map(cell).collect()
}

fn sheet(seed: u64) -> Vec<[f32; 3]> {
    let points = points(seed);
    indices().into_iter().map(|n| points[n as usize]).collect()
}

fn put<T: Copy>(bytes: &mut [u8], at: usize, values: &[T]) {
    let len = size_of_val(values);
    bytes[at..at + len].copy_from_slice(unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), len) });
}

const NOWHERE: Instance = Instance { transform: [[0.0; 4]; 3], id: 0, flags: 0, at: 0 };

type Transform = [[f32; 4]; 3];

const GONE_ON: [f32; 3] = [0.0625, -0.03125, 0.125];
const MOVING: [(usize, Transform); 2] = [
    (1, [[1.0, 0.0, 0.0, 0.09375], [0.0, 1.0, 0.0, 0.03125], [0.0, 0.0, 1.0, -0.0625]]),
    (2, [[0.0, -1.0, 0.0, -0.0625], [1.0, 0.0, 0.0, 0.125], [0.0, 0.0, 1.0, 0.03125]]),
];
const OBJECTS: [usize; 4] = [0, 1, 2, 2];

fn placed(frame: u64) -> [Transform; 4] {
    let turned = |n: u64| ((frame * 5 + n * 11) % 32) as f32 / 64.0 - 0.25;
    std::array::from_fn(|n| {
        let (x, y) = ((n % 2) as f32 - 0.5, (n / 2) as f32 - 0.5);
        [[1.0, 0.0, 0.0, x], [0.0, 1.0, 0.0, y], [0.0, 0.0, 1.0, 0.5 + turned(n as u64)]]
    })
}

fn in_the_middle(of: usize, all: &[Instance; 4]) -> Transform {
    let [was, whole] = [of, OBJECTS[of]].map(|n| all[n].transform);
    let step = MOVING.iter().find(|(n, _)| *n == OBJECTS[of]).map(|(_, step)| step);
    std::array::from_fn(|row| {
        let turned = |k: usize| step.map_or(was[row][k], |step| (0..3).map(|n| step[row][n] * was[n][k]).sum());
        let around = |step: &Transform| (0..3).map(|n| step[row][n] * (was[n][3] - whole[n][3])).sum::<f32>();
        let place = step.map_or(was[row][3], |step| whole[row][3] + around(step) + step[row][3]) - GONE_ON[row];
        [turned(0), turned(1), turned(2), place]
    })
}

pub(super) fn told_ahead(frame: u64) -> Vec<u8> {
    let places = placed(frame);
    let pieces = MOVING.iter().flat_map(|&(n, step)| {
        let place = std::array::from_fn(|k| if k < 3 { places[n][k][3] } else { 0.0 });
        step.into_iter().chain([place]).flatten()
    });
    let head = [1 + MOVING.len() as u32].into_iter().chain(GONE_ON.map(f32::to_bits)).chain([0; 4]);
    head.chain(pieces.map(f32::to_bits)).flat_map(u32::to_le_bytes).collect()
}

pub(super) const MOVED_ON: u64 = MOVING.len() as u64 + 1;

pub(super) struct Rays {
    inputs: Buffer,
    scratch: Buffer,
    top: u64,
    sheet: u64,
    copy: Cell<u64>,
    ledge: Cell<u64>,
    waves: u64,
    left: Cell<Option<u64>>,
    left_top: u64,
    beside: Cell<Option<u64>>,
    instances: Cell<[[Instance; 4]; APART]>,
    begun: Cell<bool>,
    tracer: Tracer,
}

fn block() -> u64 {
    let at = structures::create_guest_allocation(BLOCK, |_| 0);
    assert_ne!(at, 0, "memory for a structure");
    at
}

fn freed(at: u64) {
    assert!(!structures::free_guest_allocation(at), "a block of ours");
}

fn before(frame: u64, slot: usize) -> u64 {
    (0..APART as u64).filter_map(|back| frame.checked_sub(back)).find(|frame| *frame as usize % APART == slot).unwrap_or(slot as u64)
}

fn kept(folder: &Path, frame: u64) -> PathBuf {
    folder.join(format!("rays-{frame}"))
}

pub(super) fn beside_of(folder: &Path) -> PathBuf {
    folder.join("beside")
}

pub(super) const STANDING: usize = 5;

pub(super) fn top_of(folder: &Path, frame: u64) -> u64 {
    let bytes = std::fs::read(kept(folder, frame)).expect("the rays' ends of the recording");
    u64::from_le_bytes(bytes[..8].try_into().expect("a name"))
}

pub(super) fn kept_too(folder: &Path, to: &Path) {
    for frame in 0..64 {
        if let Ok(bytes) = std::fs::read(kept(folder, frame)) {
            std::fs::write(kept(to, frame), bytes).expect("the rays' ends");
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct End {
    hit: bool,
    met: bool,
    at: f32,
    instance: u32,
    geometry: u32,
    triangle: u32,
    across: [f32; 3],
}

const ON_AN_EDGE: f32 = 1e-4;
const AS_FAR: f32 = 1e-5;
const OF_THE_SHEET: [u32; 2] = [0, 3];

impl End {
    fn read(bytes: &[u8; RAY_BYTES]) -> End {
        let word = |n: usize| u32::from_le_bytes(bytes[n * 4..n * 4 + 4].try_into().expect("a word"));
        let [at, u, v] = [1, 4, 5].map(|n| f32::from_bits(word(n)));
        let [instance, triangle, geometry] = [2, 3, 6].map(word);
        End { hit: word(0) == 1, met: word(7) == 1, at, instance, geometry, triangle, across: [1.0 - u - v, u, v] }
    }

    fn on_an_edge(&self) -> bool {
        self.hit && self.across.iter().any(|part| part.abs() < ON_AN_EDGE)
    }

    fn structure(&self) -> Option<u32> {
        self.hit.then(|| if OF_THE_SHEET.contains(&self.instance) { OF_THE_SHEET[0] } else { self.instance })
    }

    fn beside(&self, other: &End) -> bool {
        let edges = self.on_an_edge() && other.on_an_edge();
        edges && self.met == other.met && self.instance == other.instance && (self.at - other.at).abs() < AS_FAR
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ends {
    Alike,
    Astray,
    Elsewhere,
}

fn judged(unlike: &[[End; 2]]) -> Ends {
    let met: BTreeSet<u32> = unlike.iter().flatten().filter_map(End::structure).collect();
    let touches = |ends: &[End; 2], by: [u32; 2]| ends.iter().filter_map(End::structure).any(|one| by.contains(&one));
    let explained = |by: [u32; 2]| unlike.iter().all(|ends| touches(ends, by));
    match unlike {
        [] => Ends::Alike,
        _ if met.iter().any(|&then| met.iter().any(|&now| explained([then, now]))) => Ends::Astray,
        _ => Ends::Elsewhere,
    }
}

fn hits(ends: &[u8]) -> usize {
    ends.as_chunks::<RAY_BYTES>().0.iter().filter(|end| End::read(end).hit).count()
}

fn unlike(then: &[u8], now: &[u8]) -> (usize, Vec<[End; 2]>) {
    let [then, now] = [then, now].map(|ends| ends.as_chunks::<RAY_BYTES>().0);
    let differing = then.iter().zip(now).filter(|(then, now)| then != now).map(|(then, now)| [then, now].map(End::read));
    let (on_an_edge, elsewhere): (Vec<_>, Vec<_>) = differing.partition(|[then, now]| then.beside(now));
    (on_an_edge.len(), elsewhere)
}

#[test]
fn a_structure_astray_when_recorded_and_one_when_played_are_told_from_the_rest() {
    let on = |instance: u32| End { hit: true, met: true, at: 0.5, instance, geometry: 0, triangle: 6, across: [0.5, 0.25, 0.25] };
    let gone = End { hit: false, met: false, at: 4.0, instance: u32::MAX, geometry: u32::MAX, triangle: u32::MAX, across: [1.0, 0.0, 0.0] };
    let (seen_behind, lost) = ([on(2), on(1)], [on(2), gone]);
    assert_eq!(judged(&[]), Ends::Alike);
    assert_eq!(judged(&[seen_behind, lost]), Ends::Astray);
    assert_eq!(judged(&[[on(0), gone], [on(1), on(3)]]), Ends::Astray, "two instances of the same sheet");
    assert_eq!(judged(&[lost, [on(1), gone]]), Ends::Astray, "one in the recording, another now");
    assert_eq!(judged(&[lost, [on(1), gone], [on(3), gone]]), Ends::Elsewhere, "every structure at once");
    assert_eq!(judged(&[lost, [on(1), gone], [on(3), on(1)]]), Ends::Astray, "seen through the one that is gone");
    assert_eq!(judged(&[[gone, gone]]), Ends::Elsewhere);
}

pub(super) struct Again(Tracer);

impl Again {
    pub(super) fn new() -> Again {
        Again(Tracer::new(ACROSS))
    }

    pub(super) fn ends(&self, folder: &Path, frame: u64) -> Ends {
        let bytes = std::fs::read(kept(folder, frame)).expect("the rays' ends of the recording");
        let now = self.0.traced(top_of(folder, frame));
        let hits = hits(&bytes[8..]);
        let (on_an_edge, unlike) = unlike(&bytes[8..], &now);
        let (all, ends) = (on_an_edge + unlike.len(), judged(&unlike));
        println!("rays of frame {frame}: {all} of {RAYS} end elsewhere, {on_an_edge} of them on an edge of two triangles, {hits} hit: {ends:?}");
        unlike.iter().take(4).for_each(|[then, now]| println!("    {then:?} is now {now:?}"));
        ends
    }
}

pub(super) fn traced_alike(then: &Path, now: &Path, frame: u64) -> Ends {
    let [then, now] = [then, now].map(|folder| std::fs::read(kept(folder, frame)).expect("the rays' ends"));
    let (on_an_edge, unlike) = unlike(&then[8..], &now[8..]);
    let ends = judged(&unlike);
    println!("rays of image {frame}: {} of {RAYS} end elsewhere, {on_an_edge} of them on an edge: {ends:?}", on_an_edge + unlike.len());
    ends
}

impl Rays {
    pub(super) fn new() -> Rays {
        crate::raytracing::bvh::now_hooked(0);
        let (heap, memory) = reserved(HEAP, WRITE_COMBINED);
        let scratch = Buffer::made(heap, 0, SCRATCH, STORED, true);
        assert_eq!(scratch.at(), memory);
        Rays {
            inputs: Buffer::made(heap, SCRATCH, INPUTS, VERTICES, false),
            scratch,
            top: block(),
            sheet: block(),
            copy: Cell::new(block()),
            ledge: Cell::new(block()),
            waves: block(),
            left: Cell::new(Some(block())),
            left_top: block(),
            beside: Cell::new(None),
            instances: Cell::new([[NOWHERE; 4]; APART]),
            begun: Cell::new(false),
            tracer: Tracer::new(ACROSS),
        }
    }

    pub(super) fn builds_another_beside(&self) {
        self.beside.set(Some(block()));
    }

    pub(super) fn top(&self) -> u64 {
        self.top
    }

    pub(super) fn kept(&self, folder: &Path, frame: u64) {
        if let Some(beside) = self.beside.get() {
            let folder = beside_of(folder);
            std::fs::create_dir_all(&folder).expect("a folder");
            let ends = self.tracer.traced(beside);
            std::fs::write(kept(&folder, frame), [&beside.to_le_bytes()[..], &ends].concat()).expect("the rays' ends");
        }
        let ends = self.tracer.traced(self.top);
        let hits = hits(&ends);
        assert!((RAYS / 4..RAYS * 3 / 4).contains(&hits), "frame {frame}: {hits} rays hit");
        let before = frame.checked_sub(1).and_then(|frame| std::fs::read(kept(folder, frame)).ok());
        assert!(before.is_none_or(|before| before[8..] != ends), "frame {frame} shows the same again");
        std::fs::write(kept(folder, frame), [&self.top.to_le_bytes()[..], &ends].concat()).expect("the rays' ends");
    }

    fn at(&self, inputs: usize) -> u64 {
        self.inputs.at() + inputs as u64
    }

    fn placed(&self, frame: u64) -> [Instance; 4] {
        let transforms = placed(frame);
        let of = [if frame % TURNS < 2 { self.sheet } else { self.copy.get() }, self.waves, self.ledge.get(), self.sheet];
        let id = |n: usize| 0xff << 24 | (OBJECTS[n] as u32) << 10 | n as u32;
        std::array::from_fn(|n| Instance { transform: transforms[n], id: id(n), flags: 0, at: of[n] })
    }

    fn written(&self, frame: u64) {
        let mut bytes = vec![0u8; INPUTS as usize];
        let turn = frame - frame % TURNS;
        put(&mut bytes, SHEET, &sheet(turn));
        put(&mut bytes, GRID, &points(turn + 1));
        put(&mut bytes, GRID_INDICES, &indices());
        put(&mut bytes, GRID_PLACE, &[[0.5f32, 0.0, 0.0, 0.25], [0.0, 0.5, 0.0, -0.25], [0.0, 0.0, 1.0, 0.125]]);
        put(&mut bytes, LEDGE, &sheet(frame / TURNS + 2));
        let mut instances = self.instances.get();
        instances[frame as usize % APART] = self.placed(frame);
        self.instances.set(instances);
        for (slot, instances) in instances.iter().enumerate() {
            put(&mut bytes, WAVES + slot * WAVE, &sheet(before(frame, slot) + 3));
            put(&mut bytes, INSTANCES + slot * FRAME_INSTANCES, instances);
            let on = |n: usize| Instance { transform: in_the_middle(n, instances), ..instances[n] };
            put(&mut bytes, MIDDLE_INSTANCES + slot * FRAME_INSTANCES, &std::array::from_fn::<_, 4, _>(on));
        }
        put(&mut bytes, LEFT_INSTANCE, &[Instance { at: self.left.get().unwrap_or(0), id: 0xff << 24, ..NOWHERE }]);
        self.inputs.written(&bytes);
    }

    fn loose(&self, vertices: usize) -> Geometry {
        let (count, at) = (CORNERS as u32, self.at(vertices));
        Geometry { flags: 1, vertex_format: FLOATS3, vertices: count, vertex_at: at, stride: POINT as u64, ..Default::default() }
    }

    fn indexed(&self) -> Geometry {
        Geometry {
            transform: self.at(GRID_PLACE),
            index_format: HALVES,
            indices: CORNERS as u32,
            vertices: POINTS as u32,
            index_at: self.at(GRID_INDICES),
            ..self.loose(GRID)
        }
    }

    fn bottom(&self, list: This, dest: u64, flags: u32, geometries: &[Geometry], scratch: u64) {
        let inputs = Inputs { kind: BOTTOM, flags, count: geometries.len() as u32, layout: 0, at: at(geometries) };
        let source = if flags & UPDATED != 0 { dest } else { 0 };
        let scratch = self.scratch.at() + scratch * SCRATCH_EACH;
        let request = [self.scratch.at() + SIZE_ANSWERED, 0];
        let (requests, requests_at) = (u32::from(flags & COMPACTABLE != 0), at(&request));
        let build = Build { dest, inputs, source, scratch, requests, requests_at, ..Default::default() };
        structures::build_structures(list as usize, 1, at(&build) as *const u8);
    }

    pub(super) fn built(&self, frame: u64, list: This) {
        let (turn, first) = (frame % TURNS, !self.begun.replace(true));
        if frame > LEFT_BUILT && let Some(left) = self.left.take() {
            freed(left);
        }
        if turn == 4 {
            freed(self.ledge.replace(block()));
        }
        if turn == 6 {
            freed(self.copy.replace(block()));
        }
        self.written(frame);
        if first || turn == 0 {
            self.bottom(list, self.sheet, COMPACTABLE | TRACED_FAST, &[self.loose(SHEET), self.indexed()], 0);
        }
        if first || turn == 4 {
            let geometry = [self.loose(LEDGE)];
            let inputs = Inputs { kind: BOTTOM, flags: UPDATED | TRACED_FAST, count: 1, layout: 0, at: at(&geometry) };
            let given = Rehydrate { dest: self.ledge.get(), inputs, rest: [0; 2] };
            structures::rehydrate_structures(list as usize, 1, at(&given) as *const u8, std::ptr::null());
        }
        let updated = if first || turn == 5 { UPDATABLE } else { UPDATABLE | UPDATED };
        self.bottom(list, self.waves, updated, &[self.loose(WAVES + frame as usize % APART * WAVE)], 1);
        call(list, 26, [1, at(&[2u64, 0, 0, 0])]);
        if matches!(turn, 2 | 6) {
            structures::copy_structure(list as usize, self.copy.get(), self.sheet, if turn == 2 { CLONE } else { COMPACT });
            call(list, 26, [1, at(&[2u64, 0, 0, 0])]);
        }
        self.tops(list, INSTANCES + frame as usize % APART * FRAME_INSTANCES);
        if let Some(left) = self.left.get().filter(|_| first) {
            call(list, 26, [1, at(&[2u64, 0, 0, 0])]);
            self.bottom(list, left, TRACED_FAST, &[self.loose(LEDGE)], 0);
            call(list, 26, [1, at(&[2u64, 0, 0, 0])]);
            self.one_top(list, self.left_top, LEFT_INSTANCE, 1);
        }
    }

    pub(super) fn built_on(&self, frame: u64, list: This) {
        call(list, 26, [1, at(&[2u64, 0, 0, 0])]);
        self.tops(list, MIDDLE_INSTANCES + frame as usize % APART * FRAME_INSTANCES);
    }

    fn tops(&self, list: This, instances: usize) {
        let Some(beside) = self.beside.get() else { return self.one_top(list, self.top, instances, 4) };
        let builds = [(beside, 3 * SCRATCH_EACH + SCRATCH_EACH / 2), (self.top, 2 * SCRATCH_EACH)];
        let builds = builds.map(|(dest, scratch)| self.of_the_top(dest, instances, 4, scratch));
        structures::build_structures(list as usize, 2, at(&builds) as *const u8);
    }

    fn one_top(&self, list: This, dest: u64, instances: usize, count: u32) {
        let top = self.of_the_top(dest, instances, count, 2 * SCRATCH_EACH);
        structures::build_structures(list as usize, 1, at(&top) as *const u8);
    }

    fn of_the_top(&self, dest: u64, instances: usize, count: u32, scratch: u64) -> Build {
        let inputs = Inputs { kind: TOP, flags: TRACED_FAST, count, layout: 0, at: self.at(instances) };
        Build { dest, inputs, scratch: self.scratch.at() + scratch, ..Default::default() }
    }
}
