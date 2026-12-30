// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::host::{root_param_constants, transition};
use crate::presentation::upscale::rr::bench::Bench;

macro_rules! stored {
    ($folder:literal, $hash:literal) => {
        include_bytes!(concat!("../../../../../shaders/replace-dxil/", $folder, $hash, ".compute.dxil"))
    };
}

struct Program {
    hash: &'static str,
    source: &'static str,
    code: &'static [u8],
    before: &'static [u8],
}

macro_rules! program {
    ($hash:literal) => {
        Program {
            hash: $hash,
            source: include_str!(concat!("../../../../../shaders/replace/", $hash, ".compute.hlsl")),
            code: stored!("", $hash),
            before: stored!("cut/COROQ_LOOP_ENDS/", $hash),
        }
    };
}

impl Program {
    fn both(&self) -> [(&'static str, &'static [u8]); 2] {
        [("with the limit", self.code), ("as before", self.before)]
    }
}

const JOBS: Program = program!("b1317a69b11072be");
const RAY_TILES: Program = program!("a1bf269d5b19f025");
const WATER_PIXELS: [Program; 2] = [program!("07fb4c723c4241ed"), program!("d72397c79be4bd1a")];
const WATER_TILES: [Program; 2] = [program!("d3c330847c597f3c"), program!("ecbdc68c0c21db6f")];
const LIT_TILES: Program = program!("1aa247ed3653b616");
const PARTICLES: Program = program!("2561af9577c47289");

const NO_LIST_HAS: [u32; 2] = [u32::MAX, 0x3F80_0000];
const LONGEST: u32 = 4096;
const GROUP: u32 = 256;
const UNTOUCHED: u32 = 0x2A2A_2A2A;

const VIEWS: u32 = 32;
const TABLES: usize = 256;
const SECOND: u32 = 4096;
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITTEN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

#[derive(Clone, Copy, PartialEq)]
enum As {
    Bytes,
    Numbers,
}

struct Card {
    bench: Bench,
    views: ID3D12DescriptorHeap,
    table: Vec<u32>,
    made: u32,
    kept: Vec<ID3D12Resource>,
}

impl Card {
    fn new() -> Card {
        let bench = Bench::new();
        let desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: VIEWS,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        };
        let views = unsafe { bench.device.CreateDescriptorHeap(&desc) }.expect("a heap");
        Card { bench, views, table: vec![0; TABLES], made: 0, kept: Vec::new() }
    }

    fn memory(&mut self, words: &[u32]) -> ID3D12Resource {
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: size_of_val(words) as u64,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        let (device, state) = (&self.bench.device, D3D12_RESOURCE_STATE_COMMON);
        unsafe {
            device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made)
                .expect("a buffer");
            let made = made.expect("a buffer");
            let mut to = std::ptr::null_mut();
            made.Map(0, None, Some(&mut to)).expect("mapped");
            to.cast::<u32>().copy_from_nonoverlapping(words.as_ptr(), words.len());
            made.Unmap(0, None);
            self.kept.push(made.clone());
            made
        }
    }

    fn slot(&mut self, place: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        let at = self.made;
        self.made += 1;
        self.table[place as usize / 32] = at;
        unsafe {
            let step = self.bench.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            let first = self.views.GetCPUDescriptorHandleForHeapStart().ptr;
            D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + (at * step) as usize }
        }
    }

    fn read(&mut self, place: u32, kind: As, words: &[u32]) {
        let raw = kind == As::Bytes;
        let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: if raw { DXGI_FORMAT_R32_TYPELESS } else { DXGI_FORMAT_R32_FLOAT },
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV {
                    NumElements: words.len() as u32,
                    Flags: if raw { D3D12_BUFFER_SRV_FLAG_RAW } else { D3D12_BUFFER_SRV_FLAG_NONE },
                    ..Default::default()
                },
            },
        };
        let (buffer, at) = (self.memory(words), self.slot(place));
        unsafe { self.bench.device.CreateShaderResourceView(&buffer, Some(&desc), at) };
    }

    fn written(&mut self, place: u32, kind: As, words: &[u32]) -> ID3D12Resource {
        let raw = kind == As::Bytes;
        let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: if raw { DXGI_FORMAT_R32_TYPELESS } else { DXGI_FORMAT_R32_FLOAT },
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_UAV {
                    NumElements: words.len() as u32,
                    Flags: if raw { D3D12_BUFFER_UAV_FLAG_RAW } else { D3D12_BUFFER_UAV_FLAG_NONE },
                    ..Default::default()
                },
            },
        };
        let (buffer, at) = (self.memory(words), self.slot(place));
        unsafe { self.bench.device.CreateUnorderedAccessView(&buffer, None, Some(&desc), at) };
        buffer
    }

    fn picture<T: Copy>(&mut self, place: u32, format: DXGI_FORMAT, size: [u32; 2], texel: impl Fn(u32, u32) -> T) {
        let (picture, at) = (self.bench.picture(format, size, texel), self.slot(place));
        unsafe { self.bench.device.CreateShaderResourceView(&picture, None, at) };
    }

    fn drawn(&mut self, place: u32, format: DXGI_FORMAT, size: [u32; 2]) -> ID3D12Resource {
        let (picture, at) = (self.bench.picture(format, size, |_, _| 0u32), self.slot(place));
        unsafe {
            self.bench.device.CreateUnorderedAccessView(&picture, None, None, at);
            self.bench.list.ResourceBarrier(&[transition(&picture, READ, WRITTEN)]);
        }
        picture
    }

    fn run(mut self, code: &[u8], user: [u32; 12], groups: u32, drawn: &[&ID3D12Resource]) -> Vec<Vec<u32>> {
        let table = std::mem::take(&mut self.table);
        let (table, shifts) = (self.memory(&table), self.memory(&[0; VIEWS as usize]));
        let view = |register| D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_SRV,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: register, RegisterSpace: 1 },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let parameters = [root_param_constants(0, user.len() as u32), view(252), view(253)];
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: parameters.len() as u32,
            pParameters: parameters.as_ptr(),
            Flags: D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED,
            ..Default::default()
        };
        let (device, list) = (&self.bench.device, &self.bench.list);
        unsafe {
            let mut blob = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).expect("a layout");
            let blob = blob.expect("a layout");
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let layout: ID3D12RootSignature = device.CreateRootSignature(0, bytes).expect("a layout");
            let program = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&layout),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            let program: ID3D12PipelineState = device.CreateComputePipelineState(&program).expect("the program");
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&layout);
            list.SetPipelineState(&program);
            list.SetComputeRoot32BitConstants(0, user.len() as u32, user.as_ptr().cast(), 0);
            list.SetComputeRootShaderResourceView(1, table.GetGPUVirtualAddress());
            list.SetComputeRootShaderResourceView(2, shifts.GetGPUVirtualAddress());
            list.Dispatch(groups, 1, 1);
            drawn.iter().for_each(|picture| list.ResourceBarrier(&[transition(picture, WRITTEN, READ)]));
            self.bench.read(drawn)
        }
    }
}

fn words_of(buffer: &ID3D12Resource) -> Vec<u32> {
    unsafe {
        let mut from = std::ptr::null_mut();
        buffer.Map(0, None, Some(&mut from)).expect("mapped");
        let words = std::slice::from_raw_parts(from.cast::<u32>(), buffer.GetDesc().Width as usize / 4).to_vec();
        buffer.Unmap(0, None);
        words
    }
}

fn words<const N: usize>(given: &[(usize, u32)]) -> Vec<u32> {
    let mut words = vec![0; N];
    given.iter().for_each(|&(at, word)| words[at] = word);
    words
}

fn user(given: &[(usize, u32)]) -> [u32; 12] {
    words::<12>(given).try_into().expect("twelve words")
}

fn number(n: u32) -> u32 {
    0x2000_0000 + (n.wrapping_mul(0x9E37_79B1) & 0x3FFF_FFFF)
}

fn in_order(mut words: Vec<u32>) -> Vec<u32> {
    words.sort_unstable();
    words
}

fn sorted_jobs(code: &[u8], count: u32, jobs: &[u32]) -> Vec<u32> {
    let mut card = Card::new();
    card.read(0x0, As::Numbers, jobs);
    let sorted = card.written(0x20, As::Numbers, &vec![UNTOUCHED; jobs.len()]);
    card.written(0x40, As::Numbers, &[0, count]);
    card.run(code, user(&[(6, 1)]), 1, &[]);
    words_of(&sorted)
}

fn sorted_ray_tiles(code: &[u8], count: u32, tiles: &[u32]) -> Vec<u32> {
    let mut card = Card::new();
    card.read(0xca0, As::Bytes, &words::<608>(&[(604, 1), (605, 1)]));
    card.written(SECOND, As::Bytes, &[count, 0, 0, 0, 0, 0, 0, 0]);
    card.written(SECOND + 0x20, As::Numbers, &vec![UNTOUCHED; tiles.len()]);
    let sorted = card.written(SECOND + 0x40, As::Numbers, tiles);
    card.run(code, user(&[(5, SECOND)]), 1, &[]);
    words_of(&sorted)
}

fn kinds(words: &[u32]) -> Vec<u32> {
    words.iter().map(|word| word >> 24).collect()
}

const LENGTHS: [u32; 6] = [0, 1, GROUP - 1, GROUP + 1, 5000, LONGEST * GROUP];

#[test]
fn the_jobs_of_the_light_probes_are_sorted_to_the_last_and_none_with_a_count_no_list_has() {
    for length in LENGTHS {
        let jobs: Vec<u32> = (0..length + 3).map(number).collect();
        let (told, beyond) = jobs.split_at(length as usize);
        for (form, code) in JOBS.both() {
            let sorted = sorted_jobs(code, length, &jobs);
            let (sorted, rest) = sorted.split_at(length as usize);
            assert!(kinds(sorted).is_sorted(), "{form}, {length} jobs: out of order");
            assert!(in_order(sorted.to_vec()) == in_order(told.to_vec()), "{form}, {length} jobs: not the same");
            assert_eq!(rest, vec![UNTOUCHED; beyond.len()], "{form}, {length} jobs");
        }
    }
    let jobs: Vec<u32> = (0..5000).map(number).collect();
    for count in NO_LIST_HAS {
        assert_eq!(sorted_jobs(JOBS.code, count, &jobs), vec![UNTOUCHED; jobs.len()], "{count:#x} jobs");
    }
}

#[test]
fn the_tiles_of_the_rays_are_sorted_to_the_last_and_none_with_a_count_no_list_has() {
    for length in LENGTHS {
        let tiles: Vec<u32> = (0..length + 3).map(number).collect();
        let (told, beyond) = tiles.split_at(length as usize);
        for (form, code) in RAY_TILES.both() {
            let sorted = sorted_ray_tiles(code, length, &tiles);
            let (sorted, rest) = sorted.split_at(length as usize);
            assert!(kinds(sorted).is_sorted_by(|a, b| a >= b), "{form}, {length} tiles: out of order");
            assert!(in_order(sorted.to_vec()) == in_order(told.to_vec()), "{form}, {length} tiles: not the same");
            assert_eq!(rest, beyond, "{form}, {length} tiles");
        }
    }
    let tiles: Vec<u32> = (0..5000).map(number).collect();
    for count in NO_LIST_HAS {
        assert_eq!(sorted_ray_tiles(RAY_TILES.code, count, &tiles), tiles, "{count:#x} tiles");
    }
}

const RECORD: usize = 11;
const HALF_ONE: u32 = 0x3C00;
const HALF_LESS_ONE: u32 = 0xBC00;
const LEFT_OF_THE_MIDDLE: f32 = -1.0 / 128.0;

fn water(count: u32, last: u32) -> Vec<u32> {
    let record = |to: f32| {
        words::<RECORD>(&[
            (3, (-1f32).to_bits()),
            (4, (-1f32).to_bits()),
            (5, HALF_ONE << 16),
            (6, (-to).to_bits()),
            (7, HALF_LESS_ONE << 16),
            (8, (-2f32).to_bits()),
            (10, (-1f32).to_bits()),
        ])
    };
    let head = words::<RECORD>(&[(0, count), (2, (-0.5f32).to_bits()), (3, (-1f32).to_bits()), (4, 1f32.to_bits())]);
    let empty = (1..last).flat_map(|_| record(-10.0));
    head.into_iter().chain(empty).chain(record(LEFT_OF_THE_MIDDLE)).chain(record(10.0)).collect()
}

fn as_seen() -> Vec<u32> {
    let one = 1f32.to_bits();
    words::<16>(&[(0, one), (5, one), (15, one)])
}

fn water_pixels(code: &[u8], count: u32, last: u32) -> [Vec<u32>; 2] {
    let mut card = Card::new();
    card.read(0x0, As::Bytes, &water(count, last));
    card.picture(0x20, DXGI_FORMAT_R32_FLOAT, [32, 16], |_, _| 0u32);
    card.written(0x40, As::Numbers, &[0, 1]);
    let covered = card.drawn(0x60, DXGI_FORMAT_R32_FLOAT, [32, 1]);
    let marked = card.drawn(0x80, DXGI_FORMAT_R32_FLOAT, [32, 1]);
    card.read(0xa0, As::Bytes, &[0; 8]);
    card.read(0xc0, As::Bytes, &as_seen());
    let seen = card.run(code, user(&[]), 2, &[&covered, &marked]);
    seen.try_into().expect("two pictures")
}

#[test]
fn a_pixel_is_under_the_last_of_the_waters_and_under_none_with_a_count_no_list_has() {
    let left = [[0xFFFF; 16], [0; 16]].concat();
    for program in &WATER_PIXELS {
        for last in [1, 2, 100, LONGEST] {
            for (form, code) in program.both() {
                let seen = water_pixels(code, last, last);
                assert_eq!(seen, [left.clone(), left.clone()], "{} {form}, {last} waters", program.hash);
            }
        }
        for count in NO_LIST_HAS {
            let seen = water_pixels(program.code, count, 3);
            assert_eq!(seen, [vec![0; 32], vec![0; 32]], "{}, {count:#x} waters", program.hash);
        }
    }
}

const TILES: [u32; 2] = [8, 4];
const ROOM: u32 = 64;

fn water_tiles(code: &[u8], deep: bool, count: u32, last: u32) -> [Vec<u32>; 4] {
    let mut card = Card::new();
    let [wide, high] = TILES;
    card.read(0x0, As::Bytes, &water(count, last));
    let counts = card.written(0x20, As::Bytes, &[0; 64]);
    let list = card.written(0x40, As::Numbers, &[UNTOUCHED; 4 * ROOM as usize]);
    card.read(0x60, As::Bytes, &[0, 0, wide, high, 16 * wide, 16 * high, ROOM, u32::from(deep)]);
    card.read(0x80, As::Bytes, &as_seen());
    card.run(code, user(&[]), 1, &[]);
    let (counts, list) = (words_of(&counts), words_of(&list));
    std::array::from_fn(|kind| {
        let listed = &list[kind * ROOM as usize..][..ROOM as usize];
        let told = counts[16 * kind] + counts[16 * kind + 8];
        let (listed, rest) = listed.split_at(told as usize);
        assert!(rest.iter().all(|&tile| tile == UNTOUCHED));
        in_order(listed.to_vec())
    })
}

#[test]
fn a_tile_is_under_the_last_of_the_waters_and_under_none_with_a_count_no_list_has() {
    let [wide, high] = TILES;
    let of = |columns: std::ops::Range<u32>| -> Vec<u32> {
        (0..high).flat_map(|y| columns.clone().map(move |x| y << 16 | x)).collect()
    };
    let (left, right) = (of(0..wide / 2), of(wide / 2..wide));
    for program in &WATER_TILES {
        for deep in [false, true] {
            let expected = if deep {
                [right.clone(), left.clone(), Vec::new(), Vec::new()]
            } else {
                [right.clone(), Vec::new(), left.clone(), Vec::new()]
            };
            for last in [1, 2, 100, LONGEST] {
                for (form, code) in program.both() {
                    let seen = water_tiles(code, deep, last, last);
                    assert_eq!(seen, expected, "{} {form}, {last} waters, in depth: {deep}", program.hash);
                }
            }
            for count in NO_LIST_HAS {
                let seen = water_tiles(program.code, deep, count, 3);
                let none = [of(0..wide), Vec::new(), Vec::new(), Vec::new()];
                assert_eq!(seen, none, "{}, {count:#x} waters, in depth: {deep}", program.hash);
            }
        }
    }
}

fn lit_tiles(code: &[u8], slices: u32, lit: u32) -> [u32; 2] {
    const CELL: usize = 13;
    let one = 1f32.to_bits();
    let mut card = Card::new();
    let mut cells = vec![0; (lit as usize + 2) * CELL];
    cells[lit as usize * CELL] = 1;
    cells[(lit as usize + 1) * CELL] = 1;
    card.read(0xc0, As::Numbers, &words::<1025>(&[(1024, HALF_ONE)]));
    card.read(0x1e0, As::Bytes, &words::<328>(&[(324, 1), (325, slices), (326, 1)]));
    card.read(0x2c0, As::Numbers, &cells);
    card.picture(0x5a0, DXGI_FORMAT_R32G32_FLOAT, [1, 1], |_, _| [0f32, 1.0]);
    card.read(SECOND, As::Bytes, &words::<20>(&[(13, one)]));
    card.picture(SECOND + 0x20, DXGI_FORMAT_R32_FLOAT, [1, 2], |_, _| 0x0F0F_0F0Fu32);
    card.picture(SECOND + 0x40, DXGI_FORMAT_R32_FLOAT, [8, 8], |x, _| [1f32, 0.5, 0.25, 0.0][x as usize & 3]);
    let counts = card.written(SECOND + 0x60, As::Bytes, &[0; 16]);
    card.written(SECOND + 0x80, As::Numbers, &[UNTOUCHED; ROOM as usize]);
    let marked = card.drawn(SECOND + 0xa0, DXGI_FORMAT_R32_UINT, [1, 2]);
    card.read(SECOND + 0xc0, As::Bytes, &words::<48>(&[(6, one), (7, one), (36, 1), (37, 2), (47, ROOM)]));
    let marked = card.run(code, user(&[(5, SECOND)]), 1, &[&marked]);
    assert_eq!(marked, [vec![0x0F0F_0F0F; 2]]);
    let counts = words_of(&counts);
    [counts[0], counts[8]]
}

#[test]
fn light_in_the_last_slice_of_a_tile_is_seen_and_a_count_no_grid_has_looks_at_the_first_alone() {
    for slices in [1, 64, 1000, LONGEST] {
        for (form, code) in LIT_TILES.both() {
            let lit = if slices == 1 { 32 } else { 8 };
            assert_eq!(lit_tiles(code, slices, slices - 1), [32 - lit, lit], "{form}, {slices} slices");
        }
    }
    for slices in NO_LIST_HAS {
        assert_eq!(lit_tiles(LIT_TILES.code, slices, 1), [32, 0], "{slices:#x} slices");
        assert_eq!(lit_tiles(LIT_TILES.code, slices, 0), [0, 32], "{slices:#x} slices");
    }
}

#[test]
fn each_program_that_reads_a_count_takes_it_through_the_limit_and_keeps_its_form_of_before() {
    let all = [&JOBS, &RAY_TILES, &LIT_TILES, &PARTICLES].into_iter().chain(&WATER_PIXELS).chain(&WATER_TILES);
    for Program { hash, source, code, before } in all {
        assert!(source.contains("#include \"counted.hlsli\"") && source.contains(" = counted"), "{hash}");
        assert_ne!(code, before, "{hash}");
    }
}
