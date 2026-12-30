// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Dxgi::*;

use super::*;

const FOLDER: &str = "COROQ_TEST_TWO_ORDERS";
const LIGHTS: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
const BYTES: [usize; 6] = [8, 8, 8, 4, 8, 1];
const ORDER: [usize; 6] = [0, 1, 2, 2, 1, 0];
const RUNS: u32 = 6;
const ROUNDS: u32 = 40;
const UNREAD_ROUNDS: usize = 8;
const LISTS: usize = 4;

#[derive(Clone, Copy)]
struct Scene {
    name: &'static str,
    size: [u32; 2],
    images: u32,
    two_in_turn: bool,
    mixed: bool,
    post: u32,
    goes: f32,
    coarse: bool,
}

const BITS: Scene = Scene {
    name: "bits",
    size: [256, 64],
    images: 24,
    two_in_turn: false,
    mixed: true,
    post: 5,
    goes: 0.0,
    coarse: true,
};

const SETTLED: Scene =
    Scene { name: "settled", size: [1920, 1080], two_in_turn: true, mixed: false, post: 0, ..BITS };

const GOING: Scene = Scene { name: "going", mixed: true, post: 3, goes: 2.7, ..SETTLED };

fn code(form: &str, order: &str) -> Vec<u8> {
    let folder = std::env::var(FOLDER).expect(FOLDER);
    std::fs::read(Path::new(&folder).join(format!("{form}.{order}.dxil"))).expect("a compiled form")
}

fn roll(what: u32, x: u32, y: u32) -> u32 {
    let place = u64::from(what) << 40 | u64::from(y) << 20 | u64::from(x);
    let mixed = (place + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mixed = (mixed ^ mixed >> 32).wrapping_mul(0xD6E8_FEB8_6659_FD93);
    (mixed >> 32) as u32
}

fn tile(what: u32, x: u32, y: u32) -> u32 {
    roll(what, x / 16, y / 16) % 16
}

fn half(value: f32) -> u16 {
    ((value.to_bits() >> 13) - (112 << 10)) as u16
}

impl Scene {
    fn away(&self, x: u32, y: u32) -> f32 {
        let slope = 8.0 + 4.0 * x as f32 / self.size[0] as f32;
        if self.mixed { slope + 0.5 * (tile(0, x, y) % 4) as f32 } else { slope }
    }

    fn kind(&self, x: u32, y: u32) -> u8 {
        match tile(1, x, y) {
            _ if !self.mixed => 0,
            0 | 1 => 1,
            2 => 2,
            3 => 5,
            4 => 64,
            5 => 3,
            _ => 0,
        }
    }

    fn mark(&self, x: u32, y: u32) -> u8 {
        match tile(2, x, y) % 4 {
            _ if !self.mixed => NOT_TRACED,
            0 => LAYERED,
            1 => NOT_TRACED | LAYERED,
            2 => NOT_TRACED,
            _ => 0,
        }
    }

    fn open(&self, x: u32, y: u32) -> u8 {
        let one = tile(3, x, y) as u8;
        match one {
            _ if !self.mixed => 127,
            0 => 255,
            _ => (one % 8) << 4 | 8 | (one >> 1),
        }
    }

    fn facing(&self, x: u32, y: u32) -> [u8; 4] {
        if self.mixed && tile(4, x, y) < 3 { [128, 8, 128, 255] } else { [255; 4] }
    }
}

struct Played {
    bench: Bench,
    layout: ID3D12RootSignature,
    views: ID3D12DescriptorHeap,
    buffers: [ID3D12Resource; 6],
    all: Vec<[ID3D12Resource; 6]>,
    sets: u32,
    step: u32,
    groups: [u32; 2],
}

fn history(bench: &mut Bench, size: [u32; 2]) -> [ID3D12Resource; 6] {
    let light = [(); 3].map(|()| bench.picture(LIGHTS, size, |_, _| [0u16; 4]));
    let [first, second, third] = light;
    [
        first,
        second,
        third,
        bench.picture(DXGI_FORMAT_R32_FLOAT, size, |_, _| 0f32),
        bench.picture(DXGI_FORMAT_R32G32_FLOAT, size, |_, _| [0f32; 2]),
        bench.picture(DXGI_FORMAT_R8_UINT, size, |_, _| 0u8),
    ]
}

fn inputs(bench: &mut Bench, scene: &Scene, turn: u32) -> [ID3D12Resource; 5] {
    let size = scene.size;
    let far = |x: u32, y: u32| if turn == 1 && x % 64 < scene.post { POST } else { scene.away(x, y) };
    let light = [0, 1, 2].map(|layer| {
        bench.picture(LIGHTS, size, |x, y| {
            let level = if roll(10 + 4 * turn + layer, x, y).is_multiple_of(5) { 4.6 } else { 0.1 };
            [half(level), half(0.9 * level), half(0.7 * level), half(1.0)]
        })
    });
    let [first, second, third] = light;
    let across = scene.goes / size[0] as f32 * WALL;
    [
        first,
        second,
        third,
        bench.picture(DXGI_FORMAT_R32_FLOAT, size, |x, y| 1.0 - 1.0 / far(x, y)),
        bench.picture(DXGI_FORMAT_R32G32_FLOAT, size, |x, y| [across / far(x, y), 0.0]),
    ]
}

impl Played {
    fn of(device: &ID3D12Device, scene: &Scene) -> Played {
        let mut bench = Bench::on(device.clone());
        let count = f32::from_bits;
        let size = scene.size;
        let [width, height] = size.map(|side| side as f32);
        let [x, y] = [1.0, height / width];
        let aside = 2.0 * scene.goes / width;
        let buffers = [
            words(&bench, &[
                (4, &[width, height, 1.0 / width, 1.0 / height]),
                (8, &[count(1)]),
                (31, &[12.0]),
                (33, &[count(MOST_IMAGES), count(MOST_IMAGES), 0.9]),
                (46, &[0.25, 0.75]),
                (55, &[1.0]),
                (66, &[4.0]),
                (84, &[x]),
                (89, &[y]),
                (94, &[1.0]),
                (100, &[0.5, 0.5]),
                (122, &[1.0]),
                (128, &[width / 2.0, height / 2.0, 0.5]),
            ]),
            words(&bench, &[(36, &[1.0])]),
            words(&bench, &[]),
            words(&bench, &[(104, &[1.0 / x]), (109, &[1.0 / y]), (115, &[1.0]), (116, &[aside * WALL])]),
            words(&bench, &[(2, &[1.0, 0.0, x, 0.0, 0.0, 0.0, y, 0.0, 0.0, 0.0, 1.0]), (19, &[1.0, 1.0])]),
            words(&bench, &[(0, &[1.0, 1.0])]),
        ];
        let layout = layout(device);
        let sets = if scene.two_in_turn { 2 } else { scene.images };
        let views: ID3D12DescriptorHeap = unsafe {
            let views = D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: sets * (READS + WRITES),
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            };
            device.CreateDescriptorHeap(&views).expect("a heap")
        };
        let (step, first) = unsafe {
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            (step, views.GetCPUDescriptorHandleForHeapStart().ptr)
        };

        let histories = if scene.two_in_turn { 2 } else { scene.images + 1 };
        let all: Vec<_> = (0..histories).map(|_| history(&mut bench, size)).collect();
        let given = [0, 1].map(|turn| inputs(&mut bench, scene, turn));
        let coarse = bench.picture(DXGI_FORMAT_R32G32_FLOAT, size.map(|side| side / 2), |x, y| {
            let one = roll(5, x, y);
            let apart = if scene.mixed && one.is_multiple_of(10) { 1.2 } else { 1.0 };
            let clear = if scene.coarse { 1.0 - ((one >> 8) % 8) as f32 / 64.0 } else { 0.0 };
            [clear, apart * scene.away(2 * x, 2 * y)]
        });
        let kinds = bench.picture(DXGI_FORMAT_R8G8_UINT, size, |x, y| [0, scene.kind(x, y)]);
        let marks = bench.picture(DXGI_FORMAT_R8G8_UINT, size, |x, y| [0, scene.mark(x, y)]);
        let open = bench.picture(DXGI_FORMAT_R8_UINT, size, |x, y| scene.open(x, y));
        let facing = bench.picture(DXGI_FORMAT_R8G8B8A8_UNORM, size, |x, y| scene.facing(x, y));
        let tone = bench.picture(DXGI_FORMAT_R32_FLOAT, [1, 1], |_, _| TONE);
        let no_number = bench.picture(DXGI_FORMAT_R32_UINT, [1, 1], |_, _| 0u32);
        let unread = bench.picture(DXGI_FORMAT_R32_FLOAT, [1, 1], |_, _| 0f32);
        unsafe { bench.list.ResourceBarrier(&[transition(&unread, READ, WRITTEN)]) };

        for set in 0..sets as usize {
            let [light, coat, gloss, depth, motion] = &given[set % 2];
            let before = &all[set];
            let now = &all[(set + 1) % all.len()];
            let read = [
                &before[REFLECTION],
                &before[LIGHT],
                &before[UNDER_A_LAYER],
                &tone,
                &coarse,
                &before[4],
                &no_number,
                &kinds,
                motion,
                depth,
                &before[3],
                &facing,
                gloss,
                &before[5],
                &open,
                &marks,
                &no_number,
                coat,
                &no_number,
                light,
            ];
            let written = [
                &unread,
                &now[UNDER_A_LAYER],
                &now[3],
                &now[4],
                &now[5],
                &unread,
                &unread,
                &now[REFLECTION],
                &now[LIGHT],
                &unread,
                &unread,
            ];
            let slots = set * (READS + WRITES) as usize;
            let slot = |at: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + (slots + at) * step as usize };
            unsafe {
                for (at, picture) in read.into_iter().enumerate() {
                    device.CreateShaderResourceView(picture, None, slot(at));
                }
                for (at, picture) in written.into_iter().enumerate() {
                    device.CreateUnorderedAccessView(picture, None, None, slot(READS as usize + at));
                }
            }
        }
        let groups = [size[0].div_ceil(8), size[1].div_ceil(4)];
        Played { bench, layout, views, buffers, all, sets, step, groups }
    }

    fn program(&self, code: &[u8]) -> ID3D12PipelineState {
        let program = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&self.layout) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        unsafe { self.bench.device.CreateComputePipelineState(&program) }.expect("the program")
    }

    fn image(&self, image: u32, program: &ID3D12PipelineState) {
        let set = image % self.sets;
        let now = &self.all[(set as usize + 1) % self.all.len()];
        let [rules, scene, camera, past, view, exposure] =
            self.buffers.each_ref().map(|buffer| unsafe { buffer.GetGPUVirtualAddress() });
        let list = &self.bench.list;
        unsafe {
            list.ResourceBarrier(&now.each_ref().map(|picture| transition(picture, READ, WRITTEN)));
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&self.layout);
            list.SetPipelineState(program);
            list.SetComputeRoot32BitConstants(0, 8, [0u32; 8].as_ptr().cast(), 0);
            for (parameter, buffer) in [(1, rules), (2, scene), (3, camera), (4, past)] {
                list.SetComputeRootConstantBufferView(parameter, buffer);
            }
            for (parameter, buffer) in [(5, view), (6, exposure), (7, exposure)] {
                list.SetComputeRootShaderResourceView(parameter, buffer);
            }
            let first = self.views.GetGPUDescriptorHandleForHeapStart().ptr;
            let table = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: first + u64::from(set * (READS + WRITES) * self.step) };
            list.SetComputeRootDescriptorTable(8, table);
            list.Dispatch(self.groups[0], self.groups[1], 1);
            list.ResourceBarrier(&now.each_ref().map(|picture| transition(picture, WRITTEN, READ)));
        }
    }
}

fn images(device: &ID3D12Device, code: &[u8], scene: &Scene) -> Vec<Vec<u8>> {
    let played = Played::of(device, scene);
    let program = played.program(code);
    (0..scene.images).for_each(|image| played.image(image, &program));
    let Played { bench, all, .. } = played;
    let asked: Vec<(&ID3D12Resource, usize)> = all[1..].iter().flat_map(|image| image.iter().zip(BYTES)).collect();
    bench.read_bytes(&asked)
}

fn the_same_in_both_orders(device: &ID3D12Device, on: &str) {
    for form in ["plain", "nofill", "looks"] {
        let [now, late] = ["now", "late"].map(|order| code(form, order));
        for (goes, mixed) in [(0.0, true), (2.7, true), (0.0, false)] {
            let scene = Scene { goes, mixed, ..BITS };
            let [first, second, again] = [&now, &late, &now].map(|code| images(device, code, &scene));
            let apart = |other: &[Vec<u8>]| first.iter().zip(other).filter(|(one, other)| one != other).count();
            let bytes = first.iter().map(Vec::len).sum::<usize>();
            let filled = first.iter().flatten().filter(|&&byte| byte != 0).count();
            println!(
                "{}\t{on}\t{form}\tmixed {mixed}\tgoes {goes}\tlate {} of {} pictures apart\tagain {}\t{bytes} bytes, {filled} not zero",
                scene.name,
                apart(&second),
                first.len(),
                apart(&again)
            );
            assert_eq!((apart(&second), apart(&again)), (0, 0), "{on}, {form}, mixed {mixed}, goes {goes}");
            assert!(bytes / 10 < filled, "{on}, {form}: hardly anything is drawn");
            let hidden = images(device, &now, &Scene { coarse: false, ..scene });
            assert!(0 < apart(&hidden), "{on}, {form}: the coarse picture is not read");
        }
    }
}

fn the_card() -> ID3D12Device {
    let mut device: Option<ID3D12Device> = None;
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let card: IDXGIAdapter1 =
            factory.EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE).expect("a card");
        let name = card.GetDesc1().expect("a description").Description;
        println!("card\t{}", String::from_utf16_lossy(&name[..name.iter().position(|&c| c == 0).unwrap_or(name.len())]));
        D3D12CreateDevice(&card, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device");
    }
    device.expect("a device")
}

fn told(device: &ID3D12Device, bytes: u64) -> ID3D12Resource {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    unsafe {
        device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut made)
            .expect("a buffer");
    }
    made.expect("a buffer")
}

fn driver_s(program: &ID3D12PipelineState) -> Vec<u8> {
    unsafe {
        let blob = program.GetCachedBlob().expect("what the driver made");
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()).to_vec()
    }
}

fn paces(device: &ID3D12Device, codes: &[Vec<u8>; 3], scene: &Scene, first: usize) -> [f64; 3] {
    let played = Played::of(device, scene);
    let mut made = [None, None, None];
    for at in [first, first + 1, first + 2].map(|at| at % 3) {
        made[at] = Some(played.program(&codes[at]));
    }
    let programs = made.map(|program| program.expect("a program"));
    if first == 0 {
        let [now, late, again] = programs.each_ref().map(driver_s);
        let apart = |other: &[u8]| now.iter().zip(other).filter(|(one, other)| one != other).count();
        println!(
            "driver\tnow {} bytes, late {}, again {}\tapart from now: late {}, again {}",
            now.len(),
            late.len(),
            again.len(),
            apart(&late),
            apart(&again)
        );
    }
    (0..scene.images).for_each(|image| played.image(image, &programs[0]));

    let count = 2 * ORDER.len() as u32 * ROUNDS;
    let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: count, NodeMask: 0 };
    let mut heap: Option<ID3D12QueryHeap> = None;
    unsafe { device.CreateQueryHeap(&desc, &mut heap) }.expect("a query heap");
    let heap = heap.expect("a query heap");
    let told = told(device, u64::from(count) * 8);
    let mark = |at: u32| unsafe { played.bench.list.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, at) };
    for (turn, program) in (0..ROUNDS).flat_map(|_| ORDER).enumerate() {
        mark(2 * turn as u32);
        (0..RUNS).for_each(|_| played.image(scene.images, &programs[program]));
        mark(2 * turn as u32 + 1);
    }
    unsafe { played.bench.list.ResolveQueryData(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, count, &told, 0) };
    let Played { bench, .. } = played;
    let _nothing = bench.read_bytes(&[]);

    let mut at = std::ptr::null_mut();
    let (ticks, each) = unsafe {
        told.Map(0, None, Some(&mut at)).expect("mapped");
        let ticks = std::slice::from_raw_parts(at.cast::<u64>(), count as usize).to_vec();
        told.Unmap(0, None);
        let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue");
        (ticks, queue.GetTimestampFrequency().expect("a clock") as f64 / 1000.0)
    };
    let took: Vec<f64> = ticks.chunks_exact(2).map(|two| two[1].wrapping_sub(two[0]) as f64 / each / f64::from(RUNS)).collect();
    [0, 1, 2].map(|program| {
        let of_a_round = |round: &[f64]| {
            let own = ORDER.iter().zip(round).filter(|(of, _)| **of == program).map(|(_, took)| *took);
            own.sum::<f64>() / 2.0
        };
        let mut rounds: Vec<f64> = took.chunks_exact(ORDER.len()).skip(UNREAD_ROUNDS).map(of_a_round).collect();
        rounds.sort_by(f64::total_cmp);
        rounds[rounds.len() / 2]
    })
}

#[test]
#[ignore = "reads the programs of the folder COROQ_TEST_TWO_ORDERS"]
fn both_orders_write_the_same_on_the_software_card() {
    let opened = crate::host::software_device();
    the_same_in_both_orders(&opened.clone(), "software card");
}

#[test]
#[ignore = "reads the programs of the folder COROQ_TEST_TWO_ORDERS, plays them on the card of this machine"]
fn both_orders_write_the_same_on_the_card() {
    the_same_in_both_orders(&the_card(), "card");
}

#[test]
#[ignore = "reads the programs of the folder COROQ_TEST_TWO_ORDERS, times the card of this machine"]
fn the_pace_of_both_orders_on_the_card() {
    let device = the_card();
    let codes = ["now", "late", "now"].map(|order| code("plain", order));
    for scene in [SETTLED, GOING] {
        for list in 0..=LISTS {
            let [now, late, again] = paces(&device, &codes, &scene, list % 3);
            let what = if list == 0 { "warm" } else { "pace" };
            println!("{what}\t{}\t{list}\t{now:.6}\t{late:.6}\t{again:.6}", scene.name);
        }
    }
}
