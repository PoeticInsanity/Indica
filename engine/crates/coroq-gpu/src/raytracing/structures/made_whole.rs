// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessAffinityMask, SetProcessAffinityMask};

use super::*;
use crate::host::{root_param_constants, root_param_descriptor, root_signature_from_params};
use crate::memory::alias_pool::tiles::tests::Card;
use crate::memory::host_pools::Pool;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const STRUCTURE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE;
const POOL: u64 = 8 << 20;
const RANGE: u64 = (300 << 10) + 16;
const RANGES: u64 = 12;
const BLOCK: u64 = 4 << 20;
const SIDE: u32 = 24;
const TRACED: &[u8] = include_bytes!("trace_preference/trace_both.dxil");
const ACROSS: u32 = 4 * SIDE;
const SHAPES: u32 = 3;
const RAY_WORDS: usize = 8;
const AS_FAR: f32 = 1e-4;

struct Bench {
    host: &'static crate::host::Host,
    card: Card,
}

impl Bench {
    fn run(&self, record: impl FnOnce(&ID3D12GraphicsCommandList4)) {
        crate::memory::sparse::send(self.host);
        self.card.run(self.host, |list| record(&list.cast().expect("a list that builds structures")));
    }

    fn upload(&self, words: impl Iterator<Item = u32>, bytes: u64) -> ID3D12Resource {
        let (buffer, data) = self.host.upload_buffer(Pool::Upload, bytes).expect("an upload buffer");
        let to = unsafe { std::slice::from_raw_parts_mut(data.cast::<u32>(), bytes as usize / 4) };
        to.iter_mut().zip(words).for_each(|(to, word)| *to = word);
        buffer
    }

    fn read(&self, from: &ID3D12Resource, at: u64, bytes: u64) -> Vec<u32> {
        let back = self.host.read_back_buffer(Pool::ReadBack, bytes).expect("a read-back buffer");
        self.run(|list| unsafe { list.CopyBufferRegion(&back, 0, from, at, bytes) });
        let mut data = std::ptr::null_mut();
        unsafe {
            back.Map(0, None, Some(&mut data)).expect("the bytes read");
            std::slice::from_raw_parts(data.cast::<u32>(), bytes as usize / 4).to_vec()
        }
    }

    fn room(&self, bytes: u64) -> ID3D12Resource {
        create_rt_buffer_in(bytes, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, "a test's room", None).expect("room")
    }

    fn positions_come_back(&self, pool: &ID3D12Resource) {
        let word = |round: u32, k: u64, i: u64| round << 28 | (k as u32) << 20 | i as u32;
        for round in 1..=3 {
            let ranges: Vec<_> = (0..RANGES).map(|_| claim_pool_range(RANGE, 0, false).expect("a range")).collect();
            for (k, range) in (0..).zip(&ranges) {
                let from = self.upload((0..range.len / 4).map(|i| word(round, k, i)), range.len);
                self.run(|list| unsafe { list.CopyBufferRegion(pool, range.at, &from, 0, range.len) });
            }
            for (k, range) in (0..).zip(&ranges) {
                let read = self.read(pool, range.at, range.len);
                assert!((0..).zip(&read).all(|(i, &read)| read == word(round, k, i)), "round {round}, range {k}");
            }
        }
    }

    fn needed(
        &self,
        inputs: &D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS,
    ) -> D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO {
        let device: ID3D12Device5 = self.host.device.cast().expect("a device with rays");
        let mut needed = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
        unsafe { device.GetRaytracingAccelerationStructurePrebuildInfo(inputs, &mut needed) };
        needed
    }

    fn build(&self, inputs: &D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS, to: u64) {
        let scratch = self.room(self.needed(inputs).ScratchDataSizeInBytes);
        let desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
            DestAccelerationStructureData: to,
            Inputs: *inputs,
            SourceAccelerationStructureData: 0,
            ScratchAccelerationStructureData: unsafe { scratch.GetGPUVirtualAddress() },
        };
        self.run(|list| unsafe {
            list.BuildRaytracingAccelerationStructure(&desc, None);
            list.ResourceBarrier(&[uav_barrier()]);
        });
    }

    fn traced(&self, bottom: u64) -> Vec<u32> {
        let device = &self.host.device;
        let parts = [
            root_param_constants(0, 4),
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
        ];
        let root = root_signature_from_params(device, &parts).expect("a root signature");
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: TRACED.as_ptr().cast(), BytecodeLength: TRACED.len() },
            ..Default::default()
        };
        let program: ID3D12PipelineState = unsafe { device.CreateComputePipelineState(&desc) }.expect("ray queries");

        let as_it_is = (0..12).map(|n| if n % 5 == 0 { 1f32.to_bits() } else { 0 });
        let instance = as_it_is.chain([0xFF << 24, 0, bottom as u32, (bottom >> 32) as u32]);
        let instances = self.upload(instance, 64);
        let inputs = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
            Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL,
            NumDescs: 1,
            DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
            Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 {
                InstanceDescs: unsafe { instances.GetGPUVirtualAddress() },
            },
            ..Default::default()
        };
        let bytes = self.needed(&inputs).ResultDataMaxSizeInBytes;
        let top = create_rt_buffer_in(bytes, STRUCTURE, "a test's top level", None).expect("a top level's own buffer");
        self.build(&inputs, unsafe { top.GetGPUVirtualAddress() });

        let rays = ACROSS * ACROSS;
        let len = u64::from(rays) * RAY_WORDS as u64 * 4;
        let ends = self.room(len);
        let constants = [ACROSS, 0f32.to_bits(), 4f32.to_bits(), 0];
        self.run(|list| unsafe {
            list.SetComputeRootSignature(&root);
            list.SetPipelineState(&program);
            list.SetComputeRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
            list.SetComputeRootShaderResourceView(1, top.GetGPUVirtualAddress());
            list.SetComputeRootUnorderedAccessView(2, ends.GetGPUVirtualAddress());
            list.Dispatch(rays.div_ceil(64), 1, 1);
        });
        self.read(&ends, 0, len)
    }

    fn structures_are_as_shaped(&self, whole: bool) {
        let (block, sparse) = create_structure_buffer(BLOCK, "a test's block", Backing::Block).expect("a block");
        assert_eq!(sparse.is_none(), whole, "what the block is made of");
        let block_at = unsafe { block.GetGPUVirtualAddress() };
        let mut standing = Vec::new();
        let mut at = 256;
        for shape in 0..SHAPES {
            let points: Vec<u32> = triangles(shape).into_iter().flatten().map(f32::to_bits).collect();
            let vertices = self.upload(points.iter().copied(), points.len() as u64 * 4);
            let geometry = D3D12_RAYTRACING_GEOMETRY_DESC {
                Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
                Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE,
                Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
                    Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                        IndexFormat: DXGI_FORMAT_UNKNOWN,
                        VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                        VertexCount: points.len() as u32 / 3,
                        VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE {
                            StartAddress: unsafe { vertices.GetGPUVirtualAddress() },
                            StrideInBytes: 12,
                        },
                        ..Default::default()
                    },
                },
            };
            let inputs = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
                Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
                NumDescs: 1,
                DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
                Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { pGeometryDescs: &geometry },
                ..Default::default()
            };
            let bytes = self.needed(&inputs).ResultDataMaxSizeInBytes;
            assert!((2 * BLOCK_GRANULE..BLOCK / 4).contains(&bytes), "{bytes} bytes: over several pages, and room for each");
            let span = sparse.as_ref().map(|sparse| sparse.span(at, bytes).expect("its memory"));
            self.build(&inputs, block_at + at);
            standing.push((at, span));
            at = (at + bytes).next_multiple_of(256);
        }
        let wanted: Vec<_> = (0..SHAPES).map(met_by_each_ray).collect();
        for (n, (at, _span)) in standing.iter().enumerate() {
            assert!(!wanted[..n].contains(&wanted[n]), "at {at}: a shape of its own");
            let ends = self.traced(block_at + at);
            let other =
                ends.as_chunks::<RAY_WORDS>().0.iter().zip(&wanted[n]).enumerate().find(|(_, (end, met))| !as_met(end, met));
            assert!(other.is_none(), "at {at}: another structure than its shape, first where a ray ends: {other:x?}");
        }
    }
}

fn triangles(shape: u32) -> Vec<[f32; 3]> {
    let corner = |n: u32| {
        let (x, y) = (n % (SIDE + 1), n / (SIDE + 1));
        let place = |n: u32| n as f32 * 2.5 / SIDE as f32 - 1.25;
        [place(x), place(y), 1.0 + ((x * 7 + y * 3 + shape * (x + 1)) % 5) as f32 / 16.0]
    };
    let apart = |of: [u32; 3]| {
        let of = of.map(corner);
        let middle: [f32; 3] = std::array::from_fn(|k| of.iter().map(|point| point[k]).sum::<f32>() / 3.0);
        of.map(|point| std::array::from_fn(|k| middle[k] + (point[k] - middle[k]) * 0.9))
    };
    let square = |n: u32| {
        let a = n % SIDE + (n / SIDE) * (SIDE + 1);
        [[a, a + 1, a + SIDE + 1], [a + 1, a + SIDE + 2, a + SIDE + 1]]
    };
    (0..SIDE * SIDE).flat_map(square).flat_map(apart).collect()
}

fn met_by_each_ray(shape: u32) -> Vec<Option<(u32, f32)>> {
    let triangles = triangles(shape);
    let met = |ray: u32| {
        let (x, y) = (ray % ACROSS, ray / ACROSS);
        let first = 2 * (x / 4 + y / 4 * SIDE);
        let triangle = match x % 4 + y % 4 {
            0..3 => first,
            3 => return None,
            _ => first + 1,
        };
        let [a, b, c] = triangles.as_chunks::<3>().0[triangle as usize];
        let ([ux, uy, uz], [vx, vy, vz]) = (from_to(a, b), from_to(a, c));
        let place = |n: u32| (n as f32 + 0.5) / ACROSS as f32 * 2.5 - 1.25;
        let (px, py) = (place(x) - a[0], place(y) - a[1]);
        let area = ux * vy - uy * vx;
        Some((triangle, a[2] + ((px * vy - py * vx) * uz + (ux * py - uy * px) * vz) / area))
    };
    (0..ACROSS * ACROSS).map(met).collect()
}

fn from_to(from: [f32; 3], to: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| to[k] - from[k])
}

fn as_met(end: &[u32; RAY_WORDS], met: &Option<(u32, f32)>) -> bool {
    match *met {
        None => end[0] == 0 && end[7] == 0,
        Some((triangle, far)) => [end[0], end[3], end[7]] == [1, triangle, 1] && (f32::from_bits(end[1]) - far).abs() <= AS_FAR,
    }
}

fn on_one_core() {
    let (mut ours, mut all) = (0, 0);
    let process = unsafe { GetCurrentProcess() };
    assert_ne!(unsafe { GetProcessAffinityMask(process, &mut ours, &mut all) }, 0, "the cores of this process");
    assert_ne!(unsafe { SetProcessAffinityMask(process, 1 << ours.ilog2()) }, 0, "one core");
}

fn played(name: &str, whole: bool) {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    unsafe {
        if whole {
            std::env::set_var("COROQ_RAY_MEMORY_WHOLE", "1");
        } else {
            std::env::remove_var("COROQ_RAY_MEMORY_WHOLE");
        }
    }
    on_one_core();
    crate::host::install_warp();
    let host = crate::host::host().expect("a device");
    let bench = Bench { host, card: Card::new(host) };
    let store = create_position_store(&host.device, POOL).expect("the positions' pool");
    assert_eq!(lock_allocator().as_ref().map(|pool| pool.sparse.is_none()), Some(whole), "what the pool is made of");
    bench.positions_come_back(&store._pool);
    let [_, most, _] = crate::memory::sparse::held(Class::Positions);
    assert_eq!(most == 0, whole, "{most} bytes in pages of their own");
    if query_rt_tier(&host.device) >= D3D12_RAYTRACING_TIER_1_1.0 {
        bench.structures_are_as_shaped(whole);
    }
    unsafe { host.device.GetDeviceRemovedReason() }.expect("the device is there");
}

#[test]
fn positions_and_structures_are_the_same_where_their_memory_is_mapped() {
    played("positions_and_structures_are_the_same_where_their_memory_is_mapped", false);
}

#[test]
fn positions_and_structures_are_the_same_where_their_memory_is_made_whole() {
    played("positions_and_structures_are_the_same_where_their_memory_is_made_whole", true);
}
