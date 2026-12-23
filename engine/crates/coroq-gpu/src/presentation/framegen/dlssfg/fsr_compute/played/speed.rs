// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;

use windows::Win32::Foundation::{HANDLE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::core::s;

use super::*;
use crate::host::{compile, root_param_constants, root_signature_from_params};

const SIZE_ASKED: &str = "COROQ_TEST_FSR_SIZE";
const FRAMES_ASKED: &str = "COROQ_TEST_FSR_FRAMES";
const ARMS_ASKED: &str = "COROQ_TEST_FSR_ARMS";
const LOADS_FOUND: &str = "COROQ_TEST_FSR_LOADS";
const NONE: &str = "-";

const LOAD_MS: f64 = 10.0;
const MOST: u32 = 1 << 14;
const ROUNDS: u32 = 4;
const SCENES: usize = 4;
const MAP: u32 = 2048;
const MAP_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_DEPTH_WRITE;
const TARGET_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_RENDER_TARGET;

const SOURCE: &str = "
cbuffer Words : register(b0) { uint which; };
float4 small(uint id : SV_VertexID) : SV_Position {
    uint cell = id / 6, corner = id % 6;
    uint2 at = uint2(cell % 64, cell / 64) + uint2(corner == 1 || corner > 3, corner == 2 || corner == 3 || corner == 5);
    return float4(at / 32.0f - 1.0f, 0.9f - 0.00005f * which, 1.0f);
}
float4 whole(uint id : SV_VertexID) : SV_Position {
    return float4(float2((id << 1) & 2, id & 2) * float2(2.0f, -2.0f) + float2(-1.0f, 1.0f), 0.5f, 1.0f);
}
float4 long_maths(float4 at : SV_Position) : SV_Target {
    float4 v = float4(at.xy, which, 2.0f) * 0.01f;
    [loop] for (uint i = 0; i < 64; i++) { v = mad(v.yzwx, 0.7f, v.wxyz * 0.3f); }
    return v;
}
";

struct Load {
    root: ID3D12RootSignature,
    triangles: ID3D12PipelineState,
    pixels: ID3D12PipelineState,
    views: [ID3D12DescriptorHeap; 2],
    map: ID3D12Resource,
    _target: ID3D12Resource,
    times: ID3D12QueryHeap,
    read: ID3D12Resource,
    size: [u32; 2],
}

impl Load {
    fn new(host: &Host, size: [u32; 2]) -> Load {
        let device = &host.device;
        let code = |entry, target| compile(SOURCE, entry, target).expect("a shader");
        let (small, whole) = (code(s!("small"), s!("vs_5_1")), code(s!("whole"), s!("vs_5_1")));
        let root = root_signature_from_params(device, &[root_param_constants(0, 1)]).expect("a root signature");
        let maths = code(s!("long_maths"), s!("ps_5_1"));
        let pixels = crate::presentation::planes::make_pipeline(device, &root, FORMAT, false, &whole, &maths).expect("a pipeline");
        let kept = |size, format, flags, rest| {
            let desc = D3D12_RESOURCE_DESC { Flags: flags, ..flat(size, format) };
            texture(&desc, rest).expect("a texture")
        };
        let map = kept([MAP; 2], DXGI_FORMAT_D32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, MAP_REST);
        let target = kept(size, FORMAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, TARGET_REST);
        unsafe {
            let triangles = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                VS: D3D12_SHADER_BYTECODE { pShaderBytecode: small.as_ptr().cast(), BytecodeLength: small.len() },
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                DepthStencilState: D3D12_DEPTH_STENCIL_DESC {
                    DepthEnable: true.into(),
                    DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ALL,
                    DepthFunc: D3D12_COMPARISON_FUNC_LESS,
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                DSVFormat: DXGI_FORMAT_D32_FLOAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            let views = [D3D12_DESCRIPTOR_HEAP_TYPE_DSV, D3D12_DESCRIPTOR_HEAP_TYPE_RTV].map(|kind| {
                let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: 1, ..Default::default() };
                device.CreateDescriptorHeap::<ID3D12DescriptorHeap>(&desc).expect("a heap")
            });
            device.CreateDepthStencilView(&map, None, views[0].GetCPUDescriptorHandleForHeapStart());
            device.CreateRenderTargetView(&target, None, views[1].GetCPUDescriptorHandleForHeapStart());
            let mut times: Option<ID3D12QueryHeap> = None;
            let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 };
            device.CreateQueryHeap(&desc, &mut times).expect("a query heap");
            Load {
                triangles: device.CreateGraphicsPipelineState(&triangles).expect("a pipeline"),
                read: host.read_back_buffer(Pool::FrameGen, 16).expect("a buffer"),
                times: times.expect("a query heap"),
                _target: target,
                root,
                pixels,
                views,
                map,
                size,
            }
        }
    }

    fn record(&self, list: &ID3D12GraphicsCommandList, [triangles, pixels]: [u32; 2]) {
        let part = |all: u32, round: u32| all * round / ROUNDS..all * (round + 1) / ROUNDS;
        let [depth, target] = self.views.each_ref().map(|views| unsafe { views.GetCPUDescriptorHandleForHeapStart() });
        let onto = |[width, height]: [u32; 2]| unsafe {
            list.RSSetViewports(&[D3D12_VIEWPORT { Width: width as f32, Height: height as f32, MaxDepth: 1.0, ..Default::default() }]);
            list.RSSetScissorRects(&[RECT { left: 0, top: 0, right: width as i32, bottom: height as i32 }]);
        };
        let read = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
        unsafe {
            list.SetGraphicsRootSignature(&self.root);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            for round in 0..ROUNDS {
                list.SetPipelineState(&self.triangles);
                onto([MAP; 2]);
                list.OMSetRenderTargets(0, None, false, Some(&depth));
                list.ClearDepthStencilView(depth, D3D12_CLEAR_FLAG_DEPTH, 1.0, 0, None);
                for which in part(triangles, round) {
                    list.SetGraphicsRoot32BitConstant(0, which, 0);
                    list.DrawInstanced(6 * 64 * 64, 1, 0, 0);
                }
                list.ResourceBarrier(&[transition(&self.map, MAP_REST, read)]);
                list.SetPipelineState(&self.pixels);
                onto(self.size);
                list.OMSetRenderTargets(1, Some(&target), false, None);
                for which in part(pixels, round) {
                    list.SetGraphicsRoot32BitConstant(0, which, 0);
                    list.DrawInstanced(3, 1, 0, 0);
                }
                list.ResourceBarrier(&[transition(&self.map, read, MAP_REST)]);
            }
        }
    }

    fn ms(&self, title: &mut Title, amounts: [u32; 2]) -> f64 {
        title.sends(|list| unsafe {
            list.EndQuery(&self.times, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            self.record(list, amounts);
            list.EndQuery(&self.times, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            list.ResolveQueryData(&self.times, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &self.read, 0);
            Vec::new()
        });
        title.landed();
        unsafe {
            let mut at = std::ptr::null_mut();
            self.read.Map(0, None, Some(&mut at)).expect("mapped");
            let [start, end] = at.cast::<[u64; 2]>().read_volatile();
            end.saturating_sub(start) as f64 / title.ticks_per_ms
        }
    }

    fn found(&self, title: &mut Title) -> [u32; 2] {
        std::array::from_fn(|kind| {
            let mut amounts = [0; 2];
            amounts[kind] = ROUNDS;
            loop {
                let ms = self.ms(title, amounts);
                if ms >= LOAD_MS / 2.0 || amounts[kind] >= MOST {
                    return ((f64::from(amounts[kind]) * LOAD_MS / ms).round() as u32).clamp(ROUNDS, 2 * MOST);
                }
                amounts[kind] *= 2;
            }
        })
    }
}

fn asked<T: std::str::FromStr>(name: &str, between: char) -> Option<Vec<T>> {
    std::env::var(name).ok()?.split(between).map(|one| one.trim().parse().ok()).collect()
}

struct Shown {
    pictures: [[ID3D12Resource; 2]; SCENES],
    generating: bool,
    next: u32,
}

impl Shown {
    fn new(title: &mut Title, generating: bool) -> Shown {
        let rest = D3D12_RESOURCE_STATE_COPY_SOURCE;
        let made = || texture(&flat(title.size, FORMAT), rest).expect("a texture");
        let pictures: [[ID3D12Resource; 2]; SCENES] = std::array::from_fn(|_| std::array::from_fn(|_| made()));
        for (n, [shown, bare]) in pictures.iter().enumerate() {
            let moved = STEP * n as i32;
            title.writes(&[
                (shown, rest, &|x, y| if interface(x, y) { u32::MAX } else { world(x - moved, y) }),
                (bare, rest, &|x, y| world(x - moved, y)),
            ]);
            title.landed();
        }
        let copies = title.copies.clone();
        title.writes(&[(&copies.depth, INPUT_REST, &depth), (&copies.vectors, INPUT_REST, &vectors)]);
        title.landed();
        Shown { pictures, generating, next: 0 }
    }

    fn frame(&mut self, title: &mut Title, load: &Load, amounts: [u32; 2]) -> bool {
        let n = self.next;
        self.next += 1;
        let [with, without] = &self.pictures[n as usize % SCENES];
        let shown = title.shown[n as usize % 2].clone();
        let bare = if self.generating { hudless::given_for_test(&shown.texture, title.size, FORMAT) } else { None };
        title.sends(|list| {
            load.record(list, amounts);
            let copy = |from: &ID3D12Resource, to: &ID3D12Resource, rest| unsafe {
                list.ResourceBarrier(&[transition(to, rest, D3D12_RESOURCE_STATE_COPY_DEST)]);
                list.CopyResource(to, from);
                list.ResourceBarrier(&[transition(to, D3D12_RESOURCE_STATE_COPY_DEST, rest)]);
            };
            copy(with, &shown.texture, COMMON);
            if let Some(bare) = &bare {
                copy(without, &bare.texture, hudless::REST);
            }
            bare.iter().map(|bare| bare.texture.clone()).collect()
        });
        *held(&SUBMITTED) = Some(Some(title.inputs()));
        let generated = title.presents(n);
        let before = title.sent - 1;
        unsafe { title.fence.SetEventOnCompletion(before, HANDLE::default()) }.expect("the frame before");
        assert!(generated || !self.generating || n < ROUNDS, "frame {n}");
        bare.is_some()
    }
}

fn clock_from_zero() {
    if let Some(clock) = held(&PRESENTING).as_mut().and_then(|p| p.side.clock.as_mut()) {
        (clock.pictures, clock.sum_ms, clock.longest_ms) = (0, 0.0, 0.0);
    }
}

fn plays() {
    let host = card();
    let size = asked(SIZE_ASKED, 'x').and_then(|size| <[u32; 2]>::try_from(size).ok()).unwrap_or([2560, 1440]);
    let frames = asked(FRAMES_ASKED, ' ').map_or(240, |frames: Vec<u32>| frames[0]);
    let generating = std::env::var(SWITCH).is_ok_and(|arm| arm != NONE);
    let mut title = Title::new(host, size, size.map(|side| side * 2 / 3));
    let load = Load::new(host, size);
    let [triangles, pixels] = asked(LOADS_FOUND, ' ')
        .and_then(|found| <[u32; 2]>::try_from(found).ok())
        .unwrap_or_else(|| load.found(&mut title));
    println!("loads: {triangles} {pixels}");
    let mut shown = Shown::new(&mut title, generating);
    set_camera_source(|| None);
    ask_generator(Some(2));
    ask(u32::from(generating));
    if generating {
        prepare().iter().for_each(|line| println!("{line}"));
        until("the first generated picture", || {
            assert!(can(Generator::Fsr), "{:?}", offered_by(Generator::Fsr));
            shown.next = 0;
            shown.frame(&mut title, &load, [0; 2]);
            held(&PRESENTING).as_ref().is_some_and(|p| p.feature.is_some()).then_some(())
        });
    }
    for (what, amounts) in [("small triangles", [triangles, 0]), ("long pixels", [0, pixels]), ("half of each", [triangles / 2, pixels / 2])] {
        let alone = load.ms(&mut title, amounts);
        for _ in 0..frames.div_ceil(8) {
            shown.frame(&mut title, &load, amounts);
        }
        title.landed();
        clock_from_zero();
        let since = Instant::now();
        let bare = (0..frames).filter(|_| shown.frame(&mut title, &load, amounts)).count();
        title.landed();
        let ms = since.elapsed().as_secs_f64() * 1e3 / f64::from(frames);
        let beside = held(&PRESENTING)
            .as_ref()
            .and_then(|p| p.side.clock.as_ref())
            .filter(|clock| clock.pictures > 0)
            .map_or(String::new(), |clock| format!(", {:.2} of the compute queue", clock.sum_ms / f64::from(clock.pictures)));
        println!("frame, {what}: {ms:.2} ms, for {alone:.2} of the title's{beside}, {bare} of {frames} with a bare picture");
    }
    title.ends();
}

#[test]
#[ignore = "times a frame of a made-up title on a card of this PC, the one of COROQ_PREFERRED_PCI=vendor:device (COROQ_D3D12_WARP=1: on the software card)"]
fn a_frame_beside_the_compute_queue_on_a_card_of_this_pc() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let arms = asked::<String>(ARMS_ASKED, ',').unwrap_or_else(|| [NONE, "0", "1", "normal", "0", "1", "normal", NONE].map(str::to_owned).into());
    let (mut loads, mut table) = (None::<String>, BTreeMap::<String, Vec<String>>::new());
    for arm in &arms {
        let found = loads.as_deref().map(|loads| (LOADS_FOUND, loads));
        let more: Vec<_> = [("COROQ_D3D12_DRED", "1")].into_iter().chain(found).collect();
        let (said, ended_well) = in_a_process_of_its_own(module_path!(), "a_frame_beside_the_compute_queue_on_a_card_of_this_pc", arm, &more);
        assert!(ended_well, "nothing more on this card");
        let told = |start: &str| said.lines().filter_map(|line| line.strip_prefix(start)).map(str::to_owned).collect::<Vec<_>>();
        loads = loads.or(told("loads: ").pop());
        for line in told("frame, ") {
            let (what, ms) = line.split_once(": ").expect("a time");
            table.entry(what.to_owned()).or_default().push(format!("{arm} {}", ms.split_once(" ms").expect("a time").0));
        }
    }
    for (what, times) in table {
        println!("{what}, ms a frame ({NONE}: nothing generated): {}", times.join(", "));
    }
}
