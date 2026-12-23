// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use super::places::TILE;
use super::structures::{
    ALIGNED, COMPACTED, FAST_BUILD, Flags, KINDS, REFIT, Shapes, USUAL, Work, builds, bytes, object, patch, structures,
};
use super::*;
use crate::submission::barriers::structure_chain;

const BLOCK: u64 = 2 << 20;
const HEAP: u64 = crate::memory::heaps::FIXED_TILE_HEAP;
const COLUMNS: u32 = 113;
const TEN: u64 = 10;
const APART: u64 = 64 << 10;
const HITS: u64 = (32 << 10) + 4096;
const SWEPT_STEPS: u64 = 64;

#[derive(Clone, Copy)]
struct Form {
    piece: u64,
    shuffled: bool,
    small_heaps: bool,
}

const fn form(piece: u64, shuffled: bool, small_heaps: bool) -> Option<Form> {
    Some(Form { piece, shuffled, small_heaps })
}

const FORMS: [(&str, Option<Form>); 7] = [
    ("made whole", None),
    ("tiles in order, one heap, one call", form(TILE, false, false)),
    ("tiles in order", form(TILE, false, true)),
    ("pieces of 2 MB in disorder, one heap, one call", form(BLOCK, true, false)),
    ("pieces of 2 MB in disorder", form(BLOCK, true, true)),
    ("pieces of 256 KB in disorder", form(256 << 10, true, true)),
    ("tiles of 64 KB in disorder", form(TILE, true, true)),
];

const SWEPT: &str = "
cbuffer Words : register(b0) { uint4 words[2]; };
ByteAddressBuffer far : register(t0);
RWByteAddressBuffer written : register(u0);
[numthreads(64, 1, 1)]
void swept(uint lane : SV_GroupIndex, uint group : SV_GroupID) {
    uint4 sum = 0;
    [loop] for (uint i = 0; i < words[0].y; i++) { sum ^= far.Load4(((group * words[0].y + i) * 64u + lane) * 16u); }
    written.Store(lane * 4u, sum.x ^ sum.y ^ sum.z ^ sum.w);
}
";

struct Programs {
    scattered: ID3D12PipelineState,
    picture: ID3D12PipelineState,
    swept: ID3D12PipelineState,
}

struct World {
    pool: ID3D12Resource,
    _heaps: Vec<ID3D12Heap>,
    bottoms: u64,
    top: u64,
    objects: u32,
}

struct Sources {
    all: ID3D12Resource,
    count: u64,
    indices: u64,
    next: Cell<u64>,
}

fn order(bytes: u64, piece: u64, shuffled: bool) -> Vec<u32> {
    let each = (piece / TILE) as u32;
    let mut pieces: Vec<u32> = (0..(bytes / piece) as u32).collect();
    if shuffled {
        let mut seed = 0x2545_f491_u32;
        for i in (1..pieces.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            pieces.swap(i, seed as usize % (i + 1));
        }
    }
    pieces.iter().flat_map(|&p| (0..each).map(move |t| p * each + t)).collect()
}

impl World {
    fn at(&self, i: u64) -> u64 {
        unsafe { self.pool.GetGPUVirtualAddress() + i }
    }

    fn among(&self, i: u64) -> u64 {
        self.at(i * (self.top / TEN) / ALIGNED * ALIGNED)
    }
}

impl Sources {
    fn new(bench: &Bench, count: u64) -> Self {
        let (points, indices) = patch(super::structures::SIDES[USUAL]);
        let at = (size_of_val(&*points) as u64).next_multiple_of(ALIGNED);
        assert!(at + size_of_val(&*indices) as u64 <= APART, "a source takes more than its place");
        let all = buffer(&bench.device, D3D12_HEAP_TYPE_DEFAULT, count * APART);
        let mut content = vec![0u8; (count * APART) as usize];
        for one in content.chunks_exact_mut(APART as usize) {
            one[..size_of_val(&*points)].copy_from_slice(bytes(&points));
            one[at as usize..][..size_of_val(&*indices)].copy_from_slice(bytes(&indices));
        }
        bench.sent_to(&all, 0, &content);
        Self { all, count, indices: at, next: Cell::new(0) }
    }

    fn another(&self, s: &Shapes) -> D3D12_RAYTRACING_GEOMETRY_DESC {
        let place = self.next.get();
        self.next.set(place + 1);
        let from = unsafe { self.all.GetGPUVirtualAddress() } + place * 37 % self.count * APART;
        let mut geometry = s.geometry(USUAL);
        geometry.Anonymous.Triangles.IndexBuffer = from + self.indices;
        geometry.Anonymous.Triangles.VertexBuffer.StartAddress = from;
        geometry
    }
}

impl Bench {
    pub(super) fn sent_to(&self, to: &ID3D12Resource, at: u64, content: &[u8]) {
        let upload = buffer(&self.device, D3D12_HEAP_TYPE_UPLOAD, content.len() as u64);
        unsafe {
            let mut mapped = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut mapped)).expect("mapped");
            std::ptr::copy_nonoverlapping(content.as_ptr(), mapped.cast(), content.len());
            upload.Unmap(0, None);
        }
        self.run(|l| unsafe { l.CopyBufferRegion(to, at, &upload, 0, content.len() as u64) });
    }

    fn compute(&self, code: &[u8]) -> ID3D12PipelineState {
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&self.root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        unsafe { self.device.CreateComputePipelineState(&desc) }.expect("a pipeline")
    }

    fn world(&self, s: &Shapes, bytes_held: u64, form: Option<Form>, stride: u64) -> World {
        let state = D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE;
        let (pool, heaps) = match form {
            None => (structures(&self.device, bytes_held), Vec::new()),
            Some(Form { piece, shuffled, small_heaps }) => {
                let from = order(bytes_held, piece, shuffled);
                let (at_once, a_heap) = if small_heaps { (1, HEAP) } else { (from.len(), from.len() as u64 * TILE) };
                self.tiled(state, &from, (piece / TILE) as u32, at_once, (a_heap / TILE) as u32)
            }
        };
        let objects = COLUMNS * (self.size.lists / 120).clamp(6, 53);
        let [room, _] = s.sized(&s.top(objects, FAST_BUILD));
        let top = (bytes_held - room) / ALIGNED * ALIGNED;
        let world = World { pool, _heaps: heaps, bottoms: top / stride, top, objects };
        let bottom = |i: u64| world.at(i % world.bottoms * stride);
        let all: Vec<_> = (0..objects).map(|i| object(i, bottom(u64::from(i) * 7919))).collect();
        self.sent_to(&s.given, s.place, bytes(&all));
        let model = unsafe { s.bottoms.GetGPUVirtualAddress() };
        self.run(|l| {
            (0..world.bottoms).for_each(|i| unsafe { l.CopyRaytracingAccelerationStructure(bottom(i), model, COMPACTED) });
            record_global(l, structure_chain::AFTER);
            self.top_level(l, s, &world);
        });
        world
    }

    fn top_level(&self, l: &ID3D12GraphicsCommandList7, s: &Shapes, world: &World) {
        let desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
            DestAccelerationStructureData: world.at(world.top),
            Inputs: s.top(world.objects, FAST_BUILD),
            SourceAccelerationStructureData: 0,
            ScratchAccelerationStructureData: unsafe { s.scratch.GetGPUVirtualAddress() },
        };
        unsafe { l.BuildRaytracingAccelerationStructure(&desc, None) };
    }

    fn ten(&self, l: &ID3D12GraphicsCommandList7, s: &Shapes, world: &World, from: &Sources, flags: Flags) {
        for i in 0..TEN {
            let geometry = from.another(s);
            let dest = world.among(i);
            let desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                DestAccelerationStructureData: dest,
                Inputs: Shapes::bottom(std::slice::from_ref(&geometry), flags),
                SourceAccelerationStructureData: if flags.contains(REFIT) { dest } else { 0 },
                ScratchAccelerationStructureData: unsafe { s.scratch.GetGPUVirtualAddress() } + i * s.room,
            };
            unsafe { l.BuildRaytracingAccelerationStructure(&desc, None) };
        }
    }

    fn follow(&self, l: &ID3D12GraphicsCommandList7, program: &ID3D12PipelineState, world: &World, words: [u32; 2]) {
        let side = 8 * self.size.lists.isqrt();
        let given = [words[0], words[1], side, world.objects / COLUMNS];
        self.ready(l, true);
        unsafe {
            l.SetComputeRoot32BitConstants(0, 4, given.as_ptr().cast(), 0);
            l.SetComputeRootShaderResourceView(2, world.at(world.top));
            l.SetPipelineState(program);
        }
    }

    fn scattered(&self, l: &ID3D12GraphicsCommandList7, programs: &Programs, world: &World, words: [u32; 2]) {
        self.follow(l, &programs.scattered, world, words);
        unsafe { l.Dispatch(self.size.lists, 1, 1) };
    }

    fn picture(&self, l: &ID3D12GraphicsCommandList7, programs: &Programs, world: &World, words: [u32; 2]) {
        self.follow(l, &programs.picture, world, words);
        unsafe { l.Dispatch(self.size.lists.isqrt(), self.size.lists.isqrt(), 1) };
    }

    fn hits(&self, work: Work) -> u32 {
        let none = D3D12_WRITEBUFFERIMMEDIATE_PARAMETER {
            Dest: unsafe { self.written.GetGPUVirtualAddress() } + HITS,
            Value: 0,
        };
        self.run(|l| unsafe { l.WriteBufferImmediate(1, &none, None) });
        self.run(work);
        self.run(|l| unsafe { l.CopyBufferRegion(&self.read, 0, &self.written, HITS, 8) });
        let [count] = self.answer();
        count as u32
    }

    fn swept(&self, l: &ID3D12GraphicsCommandList7, programs: &Programs, far: &ID3D12Resource) {
        self.ready(l, true);
        unsafe {
            l.SetComputeRoot32BitConstant(0, SWEPT_STEPS as u32, 1);
            l.SetComputeRootShaderResourceView(2, far.GetGPUVirtualAddress());
            l.SetPipelineState(&programs.swept);
            l.Dispatch((far.GetDesc().Width / (SWEPT_STEPS << 10)) as u32, 1, 1);
        }
    }

    fn behind(&self, before: Work, work: Work) -> f64 {
        self.warm();
        self.median(|| {
            self.run(|l| {
                before(l);
                self.mark(l, 0);
                work(l);
                record_global(l, structure_chain::AFTER);
                self.mark(l, 1);
            });
            self.ns()
        })
    }

    fn rays(&self) -> Vec<(String, f64)> {
        let shapes = Shapes::new(self);
        let s = &shapes;
        let programs = Programs {
            scattered: self.compute(include_bytes!("rays/scattered.dxil")),
            picture: self.compute(include_bytes!("rays/picture.dxil")),
            swept: self.compute(&compile(SWEPT, s!("swept"), s!("cs_5_1")).expect("a shader")),
        };
        let (fast_rays, updated) = (KINDS[1].1, KINDS[2].1);
        self.run(|l| s.build(l, 0, USUAL, fast_rays, true));
        self.run(|l| unsafe { l.CopyBufferRegion(&self.read, 0, &s.sizes, 0, 8) });
        let [packed] = self.answer();
        assert!(packed > 0 && packed <= s.room, "a bottom level packed to {packed} bytes of {}", s.room);
        let stride = packed.next_multiple_of(ALIGNED);
        let [largest, _] = s.sized(&Shapes::bottom(&[s.geometry(USUAL)], updated));
        let much = u64::from(self.size.items).div_ceil(10);
        let sources = Sources::new(self, much * 256);
        let far = buffer(&self.device, D3D12_HEAP_TYPE_DEFAULT, much * (32 << 20));
        let seed = Cell::new(1u32);
        let fresh = || {
            seed.set(seed.get().wrapping_mul(0x9e37_79b1));
            [seed.get(), 0]
        };
        let cold = |l: &ID3D12GraphicsCommandList7| self.swept(l, &programs, &far);
        let mut rows = Vec::new();
        for tenths in [3, 6, 10] {
            let held = u64::from(self.size.items * tenths / 10) * BLOCK;
            let mut seen = None;
            for (form, how) in FORMS {
                let world = self.world(s, held, how, stride);
                let w = &world;
                assert!(largest <= w.top / TEN, "{largest} bytes for each of ten bottom levels of {}", w.top);
                let found = [
                    self.hits(&|l| self.scattered(l, &programs, w, [7, 1])),
                    self.hits(&|l| self.picture(l, &programs, w, [7, 1])),
                ];
                let rays = self.size.lists * 64;
                let first = *seen.get_or_insert(found);
                let same = found.iter().zip(first).all(|(&n, one)| n > 0 && n.abs_diff(one) <= rays / 1000);
                assert!(same, "{form}: {found:?} rays hit, {first:?} in memory made whole");
                let mut put = |what: String, ns: f64| {
                    assert!(ns.is_finite() && ns >= 0.0, "{what}: {ns}");
                    println!("{:10.1} us  {what}", ns / 1000.0);
                    rows.push((what, ns));
                };
                let at = format!("{} MB of structures, {form}", held >> 20);
                put(
                    format!("{at}: {rays} scattered rays, {} hit", found[0]),
                    self.behind(&cold, &|l| self.scattered(l, &programs, w, fresh())),
                );
                put(
                    format!("{at}: a picture of {rays} rays, {} hit", found[1]),
                    self.behind(&cold, &|l| self.picture(l, &programs, w, fresh())),
                );
                put(format!("{at}: a top level of {}", w.objects), self.behind(&cold, &|l| self.top_level(l, s, w)));
                let ten = |l: &ID3D12GraphicsCommandList7| self.ten(l, s, w, &sources, fast_rays);
                put(format!("{at}: 10 bottom levels, nothing at hand"), self.behind(&cold, &ten));
                let again = |l: &ID3D12GraphicsCommandList7| {
                    sources.next.set(0);
                    self.ten(l, s, w, &sources, fast_rays);
                };
                let both = |l: &ID3D12GraphicsCommandList7| {
                    again(l);
                    record_global(l, structure_chain::AFTER);
                };
                put(format!("{at}: 10 bottom levels just built, built again"), self.behind(&both, &again));
                self.run(|l| self.ten(l, s, w, &sources, updated));
                put(
                    format!("{at}: 10 bottom levels updated, nothing at hand"),
                    self.behind(&cold, &|l| self.ten(l, s, w, &sources, updated | REFIT)),
                );
            }
        }
        rows
    }
}

#[test]
#[ignore = "follows rays on the software card, run alone with --ignored --nocapture"]
fn every_form_of_memory_is_followed_on_the_software_card() {
    let _alone = crate::host::software_device_alone();
    let (bench, messages) = checked_at(Size { items: 10, lists: 16, runs: 1, warm: Duration::ZERO });
    assert!(builds(&bench.device), "the software card builds no structure");
    let rows = bench.rays();
    let errors = errors(&messages);
    assert!(errors.is_empty(), "{} errors: {:#?}", errors.len(), &errors[..errors.len().min(8)]);
    assert_eq!(rows.len(), 126, "{}", text(&rows));
}

#[test]
#[ignore = "times the card for a few seconds, run alone with --ignored --nocapture"]
fn what_the_form_of_memory_costs_rays_and_builds() {
    let device = device(Some(chosen()));
    if !builds(&device) {
        println!("this card builds no structure");
        return;
    }
    let bench = Bench::new(device, Size { items: 40, lists: 6400, runs: 9, warm: Duration::from_millis(60) });
    bench.rays();
    let card = crate::diag::card_time::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("right after: {}", card.as_deref().unwrap_or("the card's frequencies were not read"));
}
