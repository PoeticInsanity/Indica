// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::submission::barriers::structure_chain;

pub(super) const SIDES: [u32; 3] = [16, 37, 64];
pub(super) const USUAL: usize = 1;
const MOST: u32 = 40;
const OBJECTS: u32 = 13_000;
pub(super) const ALIGNED: u64 = 256;
const LONG: u32 = 4;
const TEN: u32 = 10;

pub(super) type Flags = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAGS;
pub(super) type Mode = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE;
pub(super) type Inputs = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS;

const COMPACTABLE: Flags = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_COMPACTION;
const UPDATED: Flags = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_UPDATE;
pub(super) const REFIT: Flags = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PERFORM_UPDATE;
pub(super) const FAST_BUILD: Flags = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_BUILD;
const FAST_RAYS: Flags = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE;
const LITTLE: Flags = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_MINIMIZE_MEMORY;

const CLONED: Mode = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE_CLONE;
pub(super) const COMPACTED: Mode = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE_COMPACT;
pub(super) const WRITTEN_OUT: Mode = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE_SERIALIZE;
pub(super) const READ_BACK: Mode = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE_DESERIALIZE;

const fn both(a: Flags, b: Flags) -> Flags {
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAGS(a.0 | b.0)
}

pub(super) const KINDS: [(&str, Flags); 5] = [
    ("for a fast build", both(FAST_BUILD, COMPACTABLE)),
    ("for fast rays", both(FAST_RAYS, COMPACTABLE)),
    ("for a fast build, updates allowed", both(both(FAST_BUILD, COMPACTABLE), UPDATED)),
    ("for fast rays in little memory", both(FAST_RAYS, LITTLE)),
    ("for a fast build in little memory", both(FAST_BUILD, LITTLE)),
];

struct Shape {
    points: u64,
    indices: u64,
    side: u32,
}

pub(super) struct Shapes {
    device: ID3D12Device5,
    pub(super) given: ID3D12Resource,
    shapes: Vec<Shape>,
    pub(super) bottoms: ID3D12Resource,
    tops: ID3D12Resource,
    pub(super) scratch: ID3D12Resource,
    pub(super) sizes: ID3D12Resource,
    filed: ID3D12Resource,
    pub(super) place: u64,
    pub(super) room: u64,
    top_room: u64,
    top_scratch: u64,
}

pub(super) fn structures(device: &ID3D12Device, bytes: u64) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let state = D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE;
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.expect("room");
    made.expect("room")
}

pub(super) fn patch(side: u32) -> (Vec<f32>, Vec<u16>) {
    let mut seed = 0x9e37_79b9_u32;
    let mut points = Vec::new();
    for (y, x) in (0..=side).flat_map(|y| (0..=side).map(move |x| (y, x))) {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        points.extend([x as f32 / side as f32, y as f32 / side as f32, (seed >> 24) as f32 / 1024.0]);
    }
    let mut indices = Vec::new();
    for (y, x) in (0..side).flat_map(|y| (0..side).map(move |x| (y, x))) {
        let corner = (y * (side + 1) + x) as u16;
        let below = corner + side as u16 + 1;
        indices.extend([corner, corner + 1, below, below, corner + 1, below + 1]);
    }
    (points, indices)
}

pub(super) fn triangles(points: u64, indices: u64, side: u32) -> D3D12_RAYTRACING_GEOMETRY_DESC {
    D3D12_RAYTRACING_GEOMETRY_DESC {
        Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
        Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE,
        Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
            Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                IndexFormat: DXGI_FORMAT_R16_UINT,
                VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                IndexCount: 6 * side * side,
                VertexCount: (side + 1) * (side + 1),
                IndexBuffer: indices,
                VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE { StartAddress: points, StrideInBytes: 12 },
                ..Default::default()
            },
        },
    }
}

pub(super) fn sized(device: &ID3D12Device5, inputs: &Inputs) -> [u64; 2] {
    let mut info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
    unsafe { device.GetRaytracingAccelerationStructurePrebuildInfo(inputs, &mut info) };
    let scratch = info.ScratchDataSizeInBytes.max(info.UpdateScratchDataSizeInBytes);
    assert!(info.ResultDataMaxSizeInBytes > 0, "a structure of no size");
    [info.ResultDataMaxSizeInBytes, scratch].map(|b| b.next_multiple_of(ALIGNED))
}

pub(super) fn object(i: u32, bottom: u64) -> D3D12_RAYTRACING_INSTANCE_DESC {
    let at = [(i % 113) as f32, (i / 113) as f32, (i % 7) as f32 * 0.25];
    let row = |k: usize| std::array::from_fn(|c| if c == 3 { at[k] } else { f32::from(u8::from(c == k)) });
    let [a, b, c]: [[f32; 4]; 3] = std::array::from_fn(row);
    let mut transform = [0f32; 12];
    transform[..4].copy_from_slice(&a);
    transform[4..8].copy_from_slice(&b);
    transform[8..].copy_from_slice(&c);
    D3D12_RAYTRACING_INSTANCE_DESC {
        Transform: transform,
        _bitfield1: i | 0xff << 24,
        _bitfield2: 0,
        AccelerationStructure: bottom,
    }
}

pub(super) fn bytes<T: Copy>(all: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(all.as_ptr().cast(), size_of_val(all)) }
}

impl Shapes {
    pub(super) fn geometry(&self, shape: usize) -> D3D12_RAYTRACING_GEOMETRY_DESC {
        let given = unsafe { self.given.GetGPUVirtualAddress() };
        let Shape { points, indices, side } = self.shapes[shape];
        triangles(given + points, given + indices, side)
    }

    pub(super) fn bottom(geometries: &[D3D12_RAYTRACING_GEOMETRY_DESC], flags: Flags) -> Inputs {
        Inputs {
            Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
            Flags: flags,
            NumDescs: geometries.len() as u32,
            DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
            Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { pGeometryDescs: geometries.as_ptr() },
        }
    }

    pub(super) fn top(&self, objects: u32, flags: Flags) -> Inputs {
        Inputs {
            Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL,
            Flags: flags,
            NumDescs: objects,
            DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
            Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 {
                InstanceDescs: unsafe { self.given.GetGPUVirtualAddress() } + self.place,
            },
        }
    }

    pub(super) fn sized(&self, inputs: &Inputs) -> [u64; 2] {
        sized(&self.device, inputs)
    }

    pub(super) fn new(bench: &Bench) -> Self {
        let device: ID3D12Device5 = bench.device.cast().expect("a device that builds");
        let mut content: Vec<u8> = Vec::new();
        let mut put = |all: &[u8]| {
            content.resize(content.len().next_multiple_of(ALIGNED as usize), 0);
            let at = content.len() as u64;
            content.extend_from_slice(all);
            at
        };
        let shapes = SIDES.map(|side| {
            let (points, indices) = patch(side);
            Shape { points: put(bytes(&points)), indices: put(bytes(&indices)), side }
        });
        let small = || structures(&bench.device, ALIGNED);
        let written = |bytes| buffer(&bench.device, D3D12_HEAP_TYPE_DEFAULT, bytes);
        let mut made = Self {
            device,
            given: written((content.len() as u64).next_multiple_of(ALIGNED) + u64::from(OBJECTS) * 64),
            shapes: shapes.into(),
            bottoms: small(),
            tops: small(),
            scratch: small(),
            sizes: written(u64::from(MOST) * 16),
            filed: written(ALIGNED),
            place: (content.len() as u64).next_multiple_of(ALIGNED),
            room: 0,
            top_room: 0,
            top_scratch: 0,
        };
        for (shape, flags) in (0..SIDES.len()).flat_map(|shape| KINDS.map(|(_, flags)| (shape, flags))) {
            let geometry = made.geometry(shape);
            let [size, scratch] = made.sized(&Self::bottom(std::slice::from_ref(&geometry), flags));
            made.room = made.room.max(size).max(scratch);
        }
        for flags in [FAST_BUILD, FAST_RAYS] {
            let [size, scratch] = made.sized(&made.top(OBJECTS, flags));
            made.top_room = made.top_room.max(size);
            made.top_scratch = made.top_scratch.max(scratch);
        }
        made.bottoms = structures(&bench.device, u64::from(MOST) * made.room);
        made.tops = structures(&bench.device, 5 * made.top_room);
        made.scratch = written((u64::from(MOST) * made.room).max(5 * made.top_scratch));
        made.filed = written(u64::from(TEN) * made.room);
        let base = unsafe { made.bottoms.GetGPUVirtualAddress() };
        let objects: Vec<_> = (0..OBJECTS).map(|i| object(i, base + u64::from(i % MOST) * made.room)).collect();
        content.resize(made.place as usize, 0);
        content.extend_from_slice(bytes(&objects));
        let upload = buffer(&bench.device, D3D12_HEAP_TYPE_UPLOAD, content.len() as u64);
        unsafe {
            let mut mapped = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut mapped)).expect("mapped");
            std::ptr::copy_nonoverlapping(content.as_ptr(), mapped.cast(), content.len());
            upload.Unmap(0, None);
        }
        bench.run(|l| unsafe { l.CopyBufferRegion(&made.given, 0, &upload, 0, content.len() as u64) });
        made
    }

    pub(super) fn build(&self, l: &ID3D12GraphicsCommandList7, i: u32, shape: usize, flags: Flags, sized: bool) {
        let geometry = self.geometry(shape);
        unsafe {
            let at = u64::from(i) * self.room;
            let dest = self.bottoms.GetGPUVirtualAddress() + at;
            let desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                DestAccelerationStructureData: dest,
                Inputs: Self::bottom(std::slice::from_ref(&geometry), flags),
                SourceAccelerationStructureData: if flags.contains(REFIT) { dest } else { 0 },
                ScratchAccelerationStructureData: self.scratch.GetGPUVirtualAddress() + at,
            };
            let info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC {
                DestBuffer: self.sizes.GetGPUVirtualAddress() + u64::from(i) * 8,
                InfoType: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_COMPACTED_SIZE,
            };
            l.BuildRaytracingAccelerationStructure(&desc, sized.then_some(std::slice::from_ref(&info)));
        }
    }

    fn copy(&self, l: &ID3D12GraphicsCommandList7, from: u32, to: u32, mode: Mode) {
        unsafe {
            let base = self.bottoms.GetGPUVirtualAddress();
            let [from, to] = [from, to].map(|i| base + u64::from(i) * self.room);
            l.CopyRaytracingAccelerationStructure(to, from, mode);
        }
    }

    fn filed_at(&self, i: u32) -> u64 {
        unsafe { self.filed.GetGPUVirtualAddress() + u64::from(i) * self.room }
    }

    fn file(&self, l: &ID3D12GraphicsCommandList7, i: u32) {
        let from = unsafe { self.bottoms.GetGPUVirtualAddress() } + u64::from(i) * self.room;
        unsafe { l.CopyRaytracingAccelerationStructure(self.filed_at(i), from, WRITTEN_OUT) };
    }

    fn unfile(&self, l: &ID3D12GraphicsCommandList7, i: u32, to: u32) {
        let to = unsafe { self.bottoms.GetGPUVirtualAddress() } + u64::from(to) * self.room;
        unsafe { l.CopyRaytracingAccelerationStructure(to, self.filed_at(i), READ_BACK) };
    }

    fn filed_sizes(&self, bench: &Bench) -> [u64; 2 * TEN as usize] {
        let base = unsafe { self.bottoms.GetGPUVirtualAddress() };
        let from: Vec<u64> = (0..TEN).map(|i| base + u64::from(i) * self.room).collect();
        let asked = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC {
            DestBuffer: unsafe { self.sizes.GetGPUVirtualAddress() },
            InfoType: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_SERIALIZATION,
        };
        bench.run(|l| unsafe { l.EmitRaytracingAccelerationStructurePostbuildInfo(&asked, &from) });
        bench.run(|l| unsafe { l.CopyBufferRegion(&bench.read, 0, &self.sizes, 0, u64::from(TEN) * 16) });
        bench.answer()
    }

    fn build_top(&self, l: &ID3D12GraphicsCommandList7, k: u32, objects: u32, flags: Flags) {
        unsafe {
            let desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                DestAccelerationStructureData: self.tops.GetGPUVirtualAddress() + u64::from(k) * self.top_room,
                Inputs: self.top(objects, flags),
                SourceAccelerationStructureData: 0,
                ScratchAccelerationStructureData: self.scratch.GetGPUVirtualAddress() + u64::from(k) * self.top_scratch,
            };
            l.BuildRaytracingAccelerationStructure(&desc, None);
        }
    }

    fn five_tops(&self, l: &ID3D12GraphicsCommandList7, flags: Flags) {
        [73, 1, 9, 6000, 1700].iter().zip(0..).for_each(|(&objects, k)| self.build_top(l, k, objects, flags));
    }
}

#[derive(Default)]
struct Table(Vec<(String, f64)>);

impl Table {
    fn case(&mut self, name: String, took: impl FnOnce() -> f64) {
        println!("begun: {name}");
        let ns = took();
        assert!(ns.is_finite() && ns >= 0.0, "{name}: {ns}");
        self.0.push((name, ns));
    }

    fn text(&self) -> String {
        self.0.iter().map(|(name, ns)| format!("{:10.1} us  {name}\n", ns / 1000.0)).collect()
    }
}

pub(super) type Work<'a> = &'a dyn Fn(&ID3D12GraphicsCommandList7);

impl Bench {
    pub(super) fn built(&self, record: Work) -> f64 {
        self.warm();
        self.median(|| {
            self.run(|l| {
                self.mark(l, 0);
                record(l);
                record_global(l, structure_chain::AFTER);
                self.mark(l, 1);
            });
            self.ns()
        })
    }

    fn structures(&self) -> Table {
        let shapes = Shapes::new(self);
        let s = &shapes;
        let mut all = Table::default();
        let many = |n: u32, shape: usize, flags: Flags, [apart, sized]: [bool; 2]| {
            self.built(&|l| {
                for i in 0..n {
                    s.build(l, i, shape, flags, sized);
                    if apart {
                        record_global(l, structure_chain::AFTER);
                    }
                }
            })
        };
        for (kind, flags) in KINDS {
            for n in [1, 5, 10, 20, MOST] {
                all.case(format!("{n} bottom levels at once {kind}"), || many(n, USUAL, flags, [false, false]));
            }
            for shape in [0, 2] {
                let triangles = 2 * SIDES[shape] * SIDES[shape];
                all.case(format!("10 of {triangles} triangles {kind}"), || many(10, shape, flags, [false, false]));
            }
            all.case(format!("10 one after the other {kind}"), || many(10, USUAL, flags, [true, false]));
            if flags.contains(COMPACTABLE) {
                all.case(format!("10 at once {kind}, their compacted sizes asked"), || many(10, USUAL, flags, [false, true]));
            }
            if flags.contains(UPDATED) {
                many(MOST, USUAL, flags, [false, false]);
                for n in [1, 10, MOST] {
                    all.case(format!("{n} bottom levels updated at once"), || many(n, USUAL, flags | REFIT, [false, false]));
                }
            }
        }
        for (kind, flags) in [("for a fast build", FAST_BUILD), ("for fast rays", FAST_RAYS)] {
            for objects in [36, 1700, 6000, OBJECTS] {
                all.case(format!("a top level of {objects} {kind}"), || self.built(&|l| s.build_top(l, 0, objects, flags)));
            }
            all.case(format!("five top levels at once {kind}, as in a frame"), || self.built(&|l| s.five_tops(l, flags)));
        }
        self.beside(s, &mut all);
        self.on_two_queues(s, &mut all);
        self.copies(s, &mut all);
        all
    }

    fn on_two_queues(&self, s: &Shapes, all: &mut Table) {
        let ten = |l: &ID3D12GraphicsCommandList7| (0..TEN).for_each(|i| s.build(l, i, USUAL, KINDS[1].1, false));
        let tops = |l: &ID3D12GraphicsCommandList7| s.five_tops(l, FAST_BUILD);
        let frame = |l: &ID3D12GraphicsCommandList7| {
            ten(l);
            record_global(l, structure_chain::AFTER);
            tops(l);
        };
        let draws = |l: &ID3D12GraphicsCommandList7| self.triangles(l);
        let pixels = |l: &ID3D12GraphicsCommandList7| {
            (0..PASSES).for_each(|_| {
                self.some_pixels(l);
                record_global(l, EVERYTHING);
            });
        };
        let passes: [(&str, Work); 2] = [("the small triangles", &draws), ("16 passes of pixels", &pixels)];
        let builds: [(&str, Work); 3] = [
            ("10 bottom levels for fast rays", &ten),
            ("five top levels", &tops),
            ("10 bottom levels, a wait, five top levels", &frame),
        ];
        let passes = passes.map(|(name, work)| (name, self.side(D3D12_COMMAND_LIST_TYPE_DIRECT, work)));
        let builds = builds.map(|(name, work)| (name, self.side(D3D12_COMMAND_LIST_TYPE_COMPUTE, work)));
        let mut took = |name: String, sides: &[&Side]| {
            self.warm();
            all.case(name, || self.at_once(sides) * f64::from(self.size.items));
        };
        for (name, side) in &passes {
            took(format!("two queues: {name} alone on the graphics queue"), &[side]);
        }
        for (name, side) in &builds {
            took(format!("two queues: {name} alone on a compute queue"), &[side]);
            for (pass, drawn) in &passes {
                took(format!("two queues: {name} on a compute queue beside {pass}"), &[drawn, side]);
            }
        }
    }

    fn copies(&self, s: &Shapes, all: &mut Table) {
        let (fast_rays, updated) = (KINDS[1].1, KINDS[2].1);
        self.run(|l| {
            (0..3 * TEN).for_each(|i| s.build(l, i, USUAL, fast_rays, false));
            (3 * TEN..MOST).for_each(|i| s.build(l, i, USUAL, updated, false));
        });
        let ten = |l: &ID3D12GraphicsCommandList7| (0..TEN).for_each(|i| s.build(l, i, USUAL, fast_rays, false));
        let updates = |l: &ID3D12GraphicsCommandList7| {
            (3 * TEN..MOST).for_each(|i| s.build(l, i, USUAL, updated | REFIT, false));
        };
        let copied = |l: &ID3D12GraphicsCommandList7, n: u32, mode: Mode, apart: bool| {
            for i in TEN..TEN + n {
                s.copy(l, i, i + TEN, mode);
                if apart {
                    record_global(l, structure_chain::AFTER);
                }
            }
        };
        for (how, mode) in [("copied", CLONED), ("compacted", COMPACTED)] {
            for n in [1, TEN] {
                all.case(format!("{n} bottom levels {how} at once"), || self.built(&|l| copied(l, n, mode, false)));
            }
        }
        all.case("10 bottom levels compacted one after the other".into(), || self.built(&|l| copied(l, TEN, COMPACTED, true)));
        let compacted = |l: &ID3D12GraphicsCommandList7| copied(l, TEN, COMPACTED, false);
        let others: [(&str, Work); 2] = [("10 others compacted", &compacted), ("10 others updated", &updates)];
        for (what, other) in others {
            for (between, wait) in [("at once", false), ("a wait between", true)] {
                let both = |l: &ID3D12GraphicsCommandList7| {
                    ten(l);
                    if wait {
                        record_global(l, structure_chain::AFTER);
                    }
                    other(l);
                };
                all.case(format!("10 bottom levels for fast rays and {what}, {between}"), || self.built(&both));
            }
        }
        let largest = s.filed_sizes(self).iter().step_by(2).copied().max().unwrap_or(0);
        assert!(largest > 0 && largest <= s.room, "a bottom level takes {largest} bytes in a file, of {} at hand", s.room);
        all.case("10 bottom levels written out for a file at once".into(), || {
            self.built(&|l| (0..TEN).for_each(|i| s.file(l, i)))
        });
        for n in [1, TEN] {
            all.case(format!("{n} bottom levels taken back from a file at once"), || {
                self.built(&|l| (0..n).for_each(|i| s.unfile(l, i, i + 2 * TEN)))
            });
        }
    }

    fn long_pass(&self, l: &ID3D12GraphicsCommandList7) {
        self.ready(l, true);
        unsafe {
            l.SetComputeRoot32BitConstant(0, STEPS, 1);
            l.SetPipelineState(&self.long);
            (0..LONG).for_each(|_| l.Dispatch(2 * self.size.items, 1, 1));
        }
    }

    fn beside(&self, s: &Shapes, all: &mut Table) {
        let ten = |l: &ID3D12GraphicsCommandList7| (0..10).for_each(|i| s.build(l, i, USUAL, KINDS[1].1, false));
        let top = |l: &ID3D12GraphicsCommandList7| s.build_top(l, 0, 6000, FAST_BUILD);
        let draws = |l: &ID3D12GraphicsCommandList7| self.triangles(l);
        let long = |l: &ID3D12GraphicsCommandList7| self.long_pass(l);
        let passes: [(&str, Work); 2] = [("the small triangles", &draws), ("the long dispatches", &long)];
        let builds: [(&str, Work); 2] = [("10 bottom levels for fast rays", &ten), ("a top level of 6000", &top)];
        for (pass, draw) in passes {
            all.case(format!("{pass} alone"), || self.built(draw));
            for (name, build) in builds {
                for (first, then, one, other) in [(pass, name, draw, build), (name, pass, build, draw)] {
                    for (between, wait) in [("no wait between", false), ("a wait between", true)] {
                        let both = |l: &ID3D12GraphicsCommandList7| {
                            one(l);
                            if wait {
                                record_global(l, EVERYTHING);
                            }
                            other(l);
                        };
                        all.case(format!("{first}, then {then}, {between}"), || self.built(&both));
                    }
                }
            }
        }
    }
}

pub(super) fn builds(device: &ID3D12Device) -> bool {
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS5::default();
    let bytes = size_of_val(&options) as u32;
    unsafe { device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS5, (&raw mut options).cast(), bytes) }.is_ok()
        && options.RaytracingTier.0 >= D3D12_RAYTRACING_TIER_1_0.0
}

#[test]
#[ignore = "builds every structure of the table on the software card, run alone with --ignored --nocapture"]
fn every_structure_is_built_on_the_software_card() {
    let _alone = crate::host::software_device_alone();
    let (bench, messages) = checked();
    assert!(builds(&bench.device), "the software card builds no structure");
    let table = bench.structures().text();
    println!("{table}");
    let errors = errors(&messages);
    assert!(errors.is_empty(), "{} errors: {:#?}", errors.len(), &errors[..errors.len().min(8)]);
    assert_eq!(table.lines().count(), 97, "{table}");
}

#[test]
#[ignore = "times the builds of ray tracing on the card for a few seconds, run alone with --ignored --nocapture"]
fn what_ray_tracing_structures_cost_the_card() {
    let device = device(Some(chosen()));
    if !builds(&device) {
        println!("this card builds no structure");
        return;
    }
    let bench = Bench::new(device, Size { items: 1024, lists: 4, runs: 9, warm: Duration::from_millis(150) });
    let table = bench.structures().text();
    let card = crate::diag::card_time::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("{table}right after: {}", card.as_deref().unwrap_or("the card's frequencies were not read"));
}
