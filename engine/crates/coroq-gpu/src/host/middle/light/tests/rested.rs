// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D::ID3DBlob;

use super::*;

mod mirrors;

const LIT_AGAIN: &[u8] = include_bytes!("../../../../../../../shaders/by-hand/34fb51b8a0312e82.rested.dxil");
const READS: u32 = 20;
const WRITES: u32 = 11;
const WORDS: u32 = 12;
const EXPOSED: [f32; 2] = [0.25, 2.0];
const SHOTS: u8 = 9;
const ROUGH: u8 = 2;
const COATED: f32 = 1.5;
const GLOSSY: f32 = 2.0;
const HDR: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
const SIZE: [u32; 2] = WHOLE;
const HALF_SIZE: [u32; 2] = [SIZE[0] / 2, SIZE[1] / 2];

struct Lit {
    light: Vec<[f32; 3]>,
    gloss: Vec<[f32; 3]>,
    coat: Vec<[f32; 3]>,
    far: Vec<f32>,
    facing: Vec<[u8; 2]>,
    notes: Vec<u8>,
    spread: Vec<u16>,
}

fn declared(kind: D3D12_ROOT_PARAMETER_TYPE, register: u32) -> D3D12_ROOT_PARAMETER {
    let mut parameter = crate::host::shaders::root_param_descriptor(kind, register);
    parameter.Anonymous.Descriptor.RegisterSpace = 1;
    parameter
}

fn root(device: &ID3D12Device) -> ID3D12RootSignature {
    let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: count,
        BaseShaderRegister: 0,
        RegisterSpace: 4,
        OffsetInDescriptorsFromTableStart: at,
    };
    let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, READS, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, WRITES, READS)];
    let table = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: ranges.len() as u32, pDescriptorRanges: ranges.as_ptr() },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let constants = (128..132).map(|register| declared(D3D12_ROOT_PARAMETER_TYPE_CBV, register));
    let buffers = (128..131).map(|register| declared(D3D12_ROOT_PARAMETER_TYPE_SRV, register));
    let words = crate::host::shaders::root_param_constants(0, WORDS);
    let parameters: Vec<_> = [words, table].into_iter().chain(constants).chain(buffers).collect();
    let sampler = |register, filter| D3D12_STATIC_SAMPLER_DESC {
        Filter: filter,
        AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        MaxLOD: f32::MAX,
        ShaderRegister: register,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        ..Default::default()
    };
    let samplers = [sampler(0, D3D12_FILTER_MIN_MAG_MIP_POINT), sampler(1, D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT)];
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: parameters.len() as u32,
        pParameters: parameters.as_ptr(),
        NumStaticSamplers: samplers.len() as u32,
        pStaticSamplers: samplers.as_ptr(),
        Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
    };
    let mut blob: Option<ID3DBlob> = None;
    unsafe {
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).expect("a root signature");
        let blob = blob.expect("a root signature");
        let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        device.CreateRootSignature(0, bytes).expect("a root signature")
    }
}

fn pipeline(device: &ID3D12Device, root: &ID3D12RootSignature, program: &[u8]) -> ID3D12PipelineState {
    let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
        pRootSignature: unsafe { std::mem::transmute_copy(root) },
        CS: D3D12_SHADER_BYTECODE { pShaderBytecode: program.as_ptr().cast(), BytecodeLength: program.len() },
        ..Default::default()
    };
    unsafe { device.CreateComputePipelineState(&desc) }.expect("a pipeline")
}

type Bound<'a> = (u32, &'a ID3D12Resource, DXGI_FORMAT);
type Held = (ID3D12DescriptorHeap, ID3D12RootSignature, ID3D12PipelineState, Vec<ID3D12Resource>);

fn launched(
    bench: &Bench, program: &[u8], (reads, writes): (&[Bound<'_>], &[Bound<'_>]), (constants, buffers): ([Rows; 4], Vec<Vec<u8>>),
    [x, y, z]: [u32; 3],
) -> Held {
    let device = bench.device.clone();
    let heap: ID3D12DescriptorHeap = unsafe {
        device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: READS + WRITES,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            ..Default::default()
        })
    }
    .expect("a heap");
    let each = unsafe { device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) } as usize;
    let first = unsafe { heap.GetCPUDescriptorHandleForHeapStart() }.ptr;
    let place = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + at as usize * each };
    for &(at, texture, format) in reads {
        let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
        };
        unsafe { device.CreateShaderResourceView(texture, Some(&view), place(at)) };
    }
    for &(at, texture, format) in writes {
        let view = D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: format, ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D, ..Default::default() };
        unsafe { device.CreateUnorderedAccessView(texture, None::<&ID3D12Resource>, Some(&view), place(READS + at)) };
    }

    let root = root(&device);
    let made = pipeline(&device, &root, program);
    let constants = constants.map(|rows| uploaded(bench, &rows.0));
    let buffers: Vec<_> = buffers.iter().map(|bytes| uploaded(bench, bytes)).collect();
    let list = bench.list.clone();
    let turned = |from, to| writes.iter().map(|(_, texture, _)| transition(texture, from, to)).collect::<Vec<_>>();
    unsafe {
        list.ResourceBarrier(&turned(REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        list.SetComputeRootSignature(&root);
        list.SetPipelineState(&made);
        list.SetDescriptorHeaps(&[Some(heap.clone())]);
        list.SetComputeRoot32BitConstants(0, WORDS, [0u32; WORDS as usize].as_ptr().cast(), 0);
        list.SetComputeRootDescriptorTable(1, heap.GetGPUDescriptorHandleForHeapStart());
        (2..).zip(&constants).for_each(|(at, buffer)| list.SetComputeRootConstantBufferView(at, buffer.GetGPUVirtualAddress()));
        (6..).zip(&buffers).for_each(|(at, buffer)| list.SetComputeRootShaderResourceView(at, buffer.GetGPUVirtualAddress()));
        list.Dispatch(x, y, z);
        list.ResourceBarrier(&turned(D3D12_RESOURCE_STATE_UNORDERED_ACCESS, REST));
    }
    (heap, root, made, constants.into_iter().chain(buffers).collect())
}

fn bytes_of(values: [f32; 4]) -> Vec<u8> {
    values.map(f32::to_le_bytes).concat()
}

struct Rows(Vec<u8>);

impl Rows {
    fn of(rows: usize) -> Rows {
        Rows(vec![0; 16 * rows])
    }

    fn put(mut self, row: usize, column: usize, values: &[f32]) -> Rows {
        for (k, value) in values.iter().enumerate() {
            self.0[16 * row + 4 * (column + k)..][..4].copy_from_slice(&value.to_le_bytes());
        }
        self
    }

    fn word(self, row: usize, column: usize, value: u32) -> Rows {
        self.put(row, column, &[f32::from_bits(value)])
    }
}

fn gather() -> Rows {
    let [wide, high] = WHOLE.map(|side| side as f32);
    Rows::of(40)
        .put(1, 0, &[wide, high, 1.0 / wide, 1.0 / high])
        .word(2, 0, 1)
        .put(7, 3, &[12.0])
        .put(8, 3, &[0.99])
        .put(16, 0, &[1.0, 0.35, 4.0, 0.0])
        .put(30, 2, &[1.0])
}

fn seen_before(now: &Pose, before: &Pose) -> Rows {
    let clip = |v: V| {
        let along = |n: usize| (LENS.scale[n] * v[n] + LENS.off[n] * v[2]) as f32;
        [along(0), along(1), 0.0, -v[2] as f32]
    };
    let axes = before.axes();
    let of = |n: usize| clip(from_fn(|k| axes[k][n]));
    (0..3).fold(Rows::of(30), |rows, n| rows.put(26 + n, 0, &of(n))).put(29, 0, &clip(before.seen(now.at)))
}

fn folded(n: V) -> [u8; 2] {
    let [x, y, z, _] = turned_to_bits(n);
    let bits = u32::from_le_bytes([x, y, z, 0]);
    [bits & 4095, bits >> 12].map(|v| (f64::from(v) / 4095.0 * 255.0).round() as u8)
}

fn moved(before: &Camera<'_>, now: &Camera<'_>, from: [f64; 2]) -> [f32; 2] {
    let point = now.sees(from).map_or(along(now.pose.at, now.way(from), 1e7), |met| match met.part {
        Part::Card => along(met.at, GOES, -1.0),
        _ => met.at,
    });
    let to = place_of(before.pose, point);
    [0, 1].map(|n| (to[n] - from[n]) as f32)
}

fn lit_again(before: &Camera<'_>, now: &Camera<'_>) -> Lit {
    let mut bench = Bench::new();
    let at = |x, y| centre([x, y], WHOLE);
    let of = |camera: &Camera<'_>, x: u32, y: u32| camera.sees(at(x, y)).filter(|_| inside([x, y]));
    let was = |by: f32, only: Option<Part>| {
        move |x, y| {
            let met = of(before, x, y).filter(|met| only.is_none_or(|part| part == met.part));
            let [r, g, b] = met.map_or([0; 3], |met| before.world.lit(met).map(|v| half_of(by * v)));
            [r, g, b, 0]
        }
    };
    let far = |met: Option<Met>| met.map_or(FARTHEST, |met| if met.part == Part::Card { -met.far as f32 } else { met.far as f32 });

    let past_coat = bench.picture(HDR, SIZE, was(COATED, Some(Part::Card)));
    let past_light = bench.picture(HDR, SIZE, was(1.0, None));
    let past_gloss = bench.picture(HDR, SIZE, was(GLOSSY, Some(Part::Wall)));
    let past_normal = bench.picture(DXGI_FORMAT_R8G8_UNORM, SIZE, |x, y| {
        of(before, x, y).map_or([128; 2], |met| folded(met.part.plane().0))
    });
    let past_depth = bench.picture(DXGI_FORMAT_R16_FLOAT, SIZE, |x, y| half_of(far(of(before, x, y))));
    let past_note = bench.picture(DXGI_FORMAT_R8_UINT, SIZE, |x, y| {
        of(before, x, y).map_or(0, |met| met.part.kind() << 6 | ROUGH << 4 | SHOTS)
    });
    let past_spread = bench.picture(DXGI_FORMAT_R16_UINT, HALF_SIZE, |x, y| (x & 63 | (y & 31) << 6) as u16);
    let hole = bench.picture(DXGI_FORMAT_R8_UINT, [SIZE[0].div_ceil(16), SIZE[1].div_ceil(16)], |_, _| 0u8);
    let kinds = bench.picture(DXGI_FORMAT_R8G8_UINT, SIZE, |x, y| [0, of(now, x, y).map_or(0, |met| met.part.classed())]);
    let marks = bench.picture(DXGI_FORMAT_R8G8_UINT, SIZE, |x, y| [0, of(now, x, y).map_or(0, |met| met.part.marked())]);
    let normal = bench.picture(DXGI_FORMAT_R8G8B8A8_UNORM, SIZE, |x, y| {
        of(now, x, y).map_or([0; 4], |met| turned_to_bits(met.part.plane().0))
    });
    let depth = bench.picture(DXGI_FORMAT_R32_FLOAT, SIZE, |x, y| {
        of(now, x, y).map_or(0.0, |met| (LENS.depth[1] / met.far - LENS.depth[0]) as f32)
    });
    let motion = bench.picture(DXGI_FORMAT_R32G32_FLOAT, WHOLE, |x, y| moved(before, now, at(x, y)));
    let reads = [
        (0, &past_coat, HDR),
        (1, &past_light, HDR),
        (2, &past_gloss, HDR),
        (5, &past_normal, DXGI_FORMAT_R8G8_UNORM),
        (6, &hole, DXGI_FORMAT_R8_UINT),
        (7, &kinds, DXGI_FORMAT_R8G8_UINT),
        (8, &motion, DXGI_FORMAT_R32G32_FLOAT),
        (9, &depth, DXGI_FORMAT_R32_FLOAT),
        (10, &past_depth, DXGI_FORMAT_R16_FLOAT),
        (11, &normal, DXGI_FORMAT_R8G8B8A8_UNORM),
        (13, &past_note, DXGI_FORMAT_R8_UINT),
        (15, &marks, DXGI_FORMAT_R8G8_UINT),
        (16, &past_spread, DXGI_FORMAT_R16_UINT),
    ];

    let garbage = |v: f32| move |_: u32, _: u32| [half_of(v); 4];
    let gloss = bench.picture(HDR, SIZE, garbage(700.0));
    let far_now = bench.picture(DXGI_FORMAT_R16_FLOAT, SIZE, |_, _| half_of(700.0));
    let facing = bench.picture(DXGI_FORMAT_R8G8_UNORM, SIZE, |_, _| [7u8; 2]);
    let notes = bench.picture(DXGI_FORMAT_R8_UINT, SIZE, |_, _| 0xFFu8);
    let coat_kept = bench.picture(HDR, SIZE, garbage(700.0));
    let coat = bench.picture(HDR, SIZE, garbage(700.0));
    let light = bench.picture(HDR, SIZE, garbage(700.0));
    let spread = bench.picture(DXGI_FORMAT_R16_UINT, HALF_SIZE, |_, _| 0xFFFFu16);
    let writes = [
        (1, &gloss, HDR),
        (2, &far_now, DXGI_FORMAT_R16_FLOAT),
        (3, &facing, DXGI_FORMAT_R8G8_UNORM),
        (4, &notes, DXGI_FORMAT_R8_UINT),
        (6, &coat_kept, HDR),
        (7, &coat, HDR),
        (8, &light, HDR),
        (10, &spread, DXGI_FORMAT_R16_UINT),
    ];

    let constants = [gather(), Rows::of(256), Rows::of(256), seen_before(now.pose, before.pose)];
    let exposures = [[EXPOSED[1], 0.0, 0.0, 0.0], [1.0 / EXPOSED[0], EXPOSED[0], 0.0, 0.0]];
    let buffers = [eye(now.pose)].into_iter().chain(exposures.map(bytes_of)).collect();
    let groups = [SIZE[0].div_ceil(8), SIZE[1].div_ceil(4), 1];
    let _held = launched(&bench, LIT_AGAIN, (&reads, &writes), (constants, buffers), groups);
    let made = [(&light, 8), (&gloss, 8), (&coat, 8), (&far_now, 2), (&facing, 2), (&notes, 1), (&spread, 2)];
    let [light, gloss, coat, far, facing, notes, spread] = bench.read_bytes(&made).try_into().expect("seven pictures");
    let halves = |bytes: Vec<u8>| bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>();
    let colours = |bytes| halves(bytes).chunks_exact(4).map(|c| [c[0], c[1], c[2]].map(half)).collect::<Vec<_>>();
    Lit {
        light: colours(light),
        gloss: colours(gloss),
        coat: colours(coat),
        far: halves(far).into_iter().map(half).collect(),
        facing: facing.chunks_exact(2).map(|b| [b[0], b[1]]).collect(),
        notes,
        spread: halves(spread),
    }
}

fn cameras([before, now]: &[Pose; 2]) -> [Camera<'_>; 2] {
    [Camera { pose: before, world: World::on(-1.0) }, Camera { pose: now, world: World::on(0.0) }]
}

fn far_off(what: &str, [before, now]: &[Camera<'_>; 2], part: Part, by: f32, made: &[[f32; 3]]) -> [Off; 2] {
    let (mut all, mut count) = ([Off::default(); 2], 0.0f64);
    for (x, y) in (0..WHOLE[1] - 1).flat_map(|y| (0..WHOLE[0] - 1).map(move |x| (x, y))) {
        let at = centre([x, y], WHOLE);
        let Some(met) = now.sees(at).filter(|met| met.part == part) else { continue };
        let scale = |v: f32| f64::from(by * EXPOSED[0] * EXPOSED[1] * v);
        let left = before.sees(at).map_or([0.0; 3], |met| before.world.lit(met).map(scale));
        let made = made[(y * SIZE[0] + x) as usize].map(f64::from);
        let wanted = now.world.lit(met).map(scale);
        count += 1.0;
        for (all, seen) in all.iter_mut().zip([left, made]) {
            let off = (0..3).map(|n| (seen[n] - wanted[n]).abs() / wanted[n].max(0.05)).fold(0.0, f64::max);
            all.mean += off;
            all.wide += f64::from(u8::from(off > 0.1));
        }
    }
    let all = all.map(|all| Off { mean: 100.0 * all.mean / count.max(1.0), wide: 100.0 * all.wide / count.max(1.0) });
    println!("== {what}, {part:?}: left in place {:.2?}, lit again {:.2?}, over {count} points", all[0], all[1]);
    all
}

#[test]
fn a_picture_at_rest_is_lit_by_what_lit_the_one_before() {
    let still = [at_rest(); 2];
    let moves = steps().map(|(name, step)| (name, [step.former, step.title]));
    for (name, poses) in [("nothing but the card moves", still)].into_iter().chain(moves) {
        let cameras = cameras(&poses);
        let made = lit_again(&cameras[0], &cameras[1]);
        for part in PARTS_OF_IT {
            let [left, lit] = far_off(&format!("the light, {name}"), &cameras, part, 1.0, &made.light);
            assert!(lit.mean < 2.0 && lit.wide < 3.0, "{name}, {part:?}: {lit:?}");
            assert!(name.starts_with("nothing") || lit.mean < left.mean, "{name}, {part:?}: {left:?} {lit:?}");
        }
        for (part, by, made) in [(Part::Wall, GLOSSY, &made.gloss), (Part::Card, COATED, &made.coat)] {
            let [_, lit] = far_off(&format!("what shines, {name}"), &cameras, part, by, made);
            assert!(lit.mean < 2.0 && lit.wide < 3.0, "{name}, {part:?}: {lit:?}");
        }
    }
}

#[test]
fn what_the_next_whole_picture_reads_is_as_the_title_leaves_it() {
    let moves = steps().map(|(name, step)| (name, [step.former, step.title]));
    for (name, poses) in [("still", [at_rest(); 2])].into_iter().chain(moves) {
        let [before, now] = &cameras(&poses);
        let made = lit_again(before, now);
        let (mut uncovered, mut dark, mut apart) = (0u32, 0u32, [0u32; 4]);
        for (x, y) in (0..WHOLE[1] - 1).flat_map(|y| (0..WHOLE[0] - 1).map(move |x| (x, y))) {
            let n = (y * SIZE[0] + x) as usize;
            let Some(met) = now.sees(centre([x, y], WHOLE)) else {
                apart[0] += u32::from(made.far[n] != half(half_of(FARTHEST)) || made.light[n] != [0.0; 3]);
                continue;
            };
            let far = if met.part == Part::Card { -met.far } else { met.far };
            let near = |v: f64, wanted: f64| (v - wanted).abs() <= 2e-3 * wanted.abs();
            apart[1] += u32::from(!near(made.far[n].into(), far));
            apart[2] += u32::from(made.facing[n].iter().zip(folded(met.part.plane().0)).any(|(&made, wanted)| made.abs_diff(wanted) > 1));
            apart[3] += u32::from(made.notes[n] >> 6 != met.part.kind() || made.notes[n] & 15 > SHOTS);
            uncovered += u32::from(made.notes[n] & 15 == 0);
            dark += u32::from(made.light[n].iter().all(|&v| v < 0.01) || made.light[n].iter().any(|v| !v.is_finite() || *v > 4.0));
        }
        println!("== {name}: {uncovered} points uncovered, {dark} dark or too bright, not as the title's {apart:?}");
        assert_eq!((dark, apart), (0, [0; 4]), "{name}");
        if name == "still" {
            assert!(uncovered < 200, "{name}: {uncovered}");
            let all = (0..WHOLE[1] / 2 - 1).flat_map(|y| (0..WHOLE[0] / 2 - 1).map(move |x| (x, y)));
            let still = |&(x, y): &(u32, u32)| {
                now.sees(centre([2 * x, 2 * y], WHOLE)).is_some_and(|met| met.part != Part::Card)
            };
            let lost = all.filter(still).filter(|&(x, y)| made.spread[(y * HALF_SIZE[0] + x) as usize] != (x & 63 | (y & 31) << 6) as u16);
            assert!(lost.count() < 100, "how far the rays of the picture before went");
        }
    }
}
