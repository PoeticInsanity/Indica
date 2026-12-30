// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::Ordering::Relaxed;

use windows::Win32::Foundation::{HANDLE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use super::super::*;
use super::choice::Way;
use super::{CUTS, Counts, Mark, Twins, clock, proof, taken};
use crate::diag::card_time::named::TURNED;
use crate::host::middle::Word;
use crate::host::{compile, root_param_constants, root_signature_from_params, transition};

const CHILD: &str = "COROQ_TEST_DEPTH_FIRST_CHILD";
const SIZE: [u32; 2] = [96, 64];
const REFUSED: u32 = 0x80;
const COLOURS: [DXGI_FORMAT; 3] = [DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R16G16_FLOAT];
const DEPTHS: DXGI_FORMAT = DXGI_FORMAT_D32_FLOAT_S8X24_UINT;
const DEPTH: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_DEPTH_WRITE;
const DRAWN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_RENDER_TARGET;
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_SOURCE;
const DRAWS: u32 = 300;
const LEAVES: &str = "leaves";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Marked {
    No,
    Title,
    Twice,
    Proves,
}

const SOURCE: &str = "
cbuffer Words : register(b0) { uint which; };
struct Leaf { float4 at : SV_Position; float2 on : ON; nointerpolation uint leaf : LEAF; };
struct Painted { float4 a : SV_Target0; float4 b : SV_Target1; float2 c : SV_Target2; };
uint mixed(uint a) { a ^= a >> 16; a *= 0x7feb352du; a ^= a >> 15; a *= 0x846ca68bu; return a ^ (a >> 16); }
Leaf leaf(uint id : SV_VertexID) {
    uint corner = id % 6, seed = mixed(which + 1);
    uint2 side = uint2(0x32u >> corner, 0x2cu >> corner) & 1u;
    Leaf o;
    o.on = side;
    o.leaf = which;
    float2 place = float2(seed & 255u, (seed >> 8) & 255u) / 128.0f - 1.2f, wide = float2(0.3f, 0.5f);
    o.at = float4(place + side * wide, (1.0f + ((seed >> 16) & 7u)) / 10.0f + side.x * 0.05f, 1.0f);
    return o;
}
Leaf nearly(uint id : SV_VertexID) { Leaf o = leaf(id); o.at.z = asfloat(asuint(o.at.z) + 1u); return o; }
Leaf level(uint id : SV_VertexID) { Leaf o = leaf(id); o.at.z = 0.5f; return o; }
bool hole(Leaf i) { uint2 cell = uint2(i.on * 9.0f); return (mixed(i.leaf * 289u + cell.y * 17u + cell.x) & 255u) < 100u; }
Painted painted(Leaf i, float k) {
    Painted o;
    o.a = frac(float4(i.on, i.leaf * 0.37f, 1.0f) * k);
    o.b = float4(frac(i.leaf * 0.61f), i.on.yx, k * 0.1f);
    o.c = i.on * k + i.leaf;
    return o;
}
Painted first(Leaf i) { Painted o = painted(i, 1.0f); if (hole(i)) { discard; } return o; }
Painted second(Leaf i) { if (hole(i)) { discard; } return painted(i, 3.0f); }
";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    First,
    Second,
    Narrow,
    Alone,
    Nearly,
    Level,
}

struct Drawn {
    pso: ID3D12PipelineState,
    twins: Option<Arc<Twins>>,
}

struct Scene {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    root: ID3D12RootSignature,
    pipelines: [Drawn; 6],
    colours: [ID3D12Resource; 3],
    depth: ID3D12Resource,
    indices: ID3D12Resource,
    records: ID3D12Resource,
    left_out: Word,
    signature: &'static ID3D12CommandSignature,
}

#[derive(Clone, Copy)]
enum Step {
    From,
    Leaves(u32, u32, &'static [Kind]),
    Followed(u32, u32, &'static [Kind]),
    Barrier,
    ThereAndBack,
    Targets(bool),
    Coarse(u32),
    LeftOut(bool),
    Section,
    Raw,
    Named,
}

fn committed(device: &ID3D12Device, heap: D3D12_HEAP_TYPE, desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }.expect("a resource");
    made.expect("a resource")
}

fn buffer(device: &ID3D12Device, heap: D3D12_HEAP_TYPE, bytes: u64, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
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
    committed(device, heap, &desc, state)
}

fn filled(device: &ID3D12Device, words: &[u32]) -> ID3D12Resource {
    let buffer = buffer(device, D3D12_HEAP_TYPE_UPLOAD, 4 * words.len() as u64, D3D12_RESOURCE_STATE_GENERIC_READ);
    unsafe {
        let mut at = std::ptr::null_mut();
        buffer.Map(0, None, Some(&mut at)).expect("mapped");
        std::ptr::copy_nonoverlapping(words.as_ptr(), at.cast(), words.len());
        buffer.Unmap(0, None);
    }
    buffer
}

fn texture(device: &ID3D12Device, format: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(SIZE[0]),
        Height: SIZE[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: flags,
        ..Default::default()
    };
    committed(device, D3D12_HEAP_TYPE_DEFAULT, &desc, state)
}

fn pipeline(device: &ID3D12Device, root: &ID3D12RootSignature, codes: [&[u8]; 2], colours: usize, equal: bool) -> ID3D12PipelineState {
    let shader = |code: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() };
    let face = D3D12_DEPTH_STENCILOP_DESC {
        StencilFailOp: D3D12_STENCIL_OP_KEEP,
        StencilDepthFailOp: D3D12_STENCIL_OP_KEEP,
        StencilPassOp: if equal { D3D12_STENCIL_OP_KEEP } else { D3D12_STENCIL_OP_REPLACE },
        StencilFunc: D3D12_COMPARISON_FUNC_NOT_EQUAL,
    };
    let mut formats = [DXGI_FORMAT_UNKNOWN; 8];
    formats[..colours].copy_from_slice(&COLOURS[..colours]);
    let mut blend = D3D12_BLEND_DESC::default();
    blend.RenderTarget.iter_mut().for_each(|t| t.RenderTargetWriteMask = 15);
    let desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
        pRootSignature: unsafe { std::mem::transmute_copy(root) },
        VS: shader(codes[0]),
        PS: shader(codes[1]),
        BlendState: blend,
        SampleMask: u32::MAX,
        RasterizerState: D3D12_RASTERIZER_DESC {
            FillMode: D3D12_FILL_MODE_SOLID,
            CullMode: D3D12_CULL_MODE_NONE,
            DepthClipEnable: true.into(),
            ..Default::default()
        },
        DepthStencilState: D3D12_DEPTH_STENCIL_DESC {
            DepthEnable: true.into(),
            DepthWriteMask: if equal { D3D12_DEPTH_WRITE_MASK_ZERO } else { D3D12_DEPTH_WRITE_MASK_ALL },
            DepthFunc: if equal { D3D12_COMPARISON_FUNC_EQUAL } else { D3D12_COMPARISON_FUNC_GREATER_EQUAL },
            StencilEnable: true.into(),
            StencilReadMask: REFUSED as u8,
            StencilWriteMask: if equal { 0 } else { !REFUSED as u8 },
            FrontFace: face,
            BackFace: face,
        },
        PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        NumRenderTargets: colours as u32,
        RTVFormats: formats,
        DSVFormat: DEPTHS,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    unsafe { device.CreateGraphicsPipelineState(&desc) }.expect("a pipeline")
}

impl Scene {
    fn new(device: ID3D12Device) -> Self {
        let root = root_signature_from_params(&device, &[root_param_constants(0, 1)]).expect("a root signature");
        let code = |entry, target| compile(SOURCE, entry, target).expect("a shader");
        let [leaf, nearly, level] = [s!("leaf"), s!("nearly"), s!("level")].map(|entry| code(entry, s!("vs_5_1")));
        let programs = [code(s!("first"), s!("ps_5_1")), code(s!("second"), s!("ps_5_1"))];
        let made = |program: usize, colours: usize, [leaf, first]: [&[u8]; 2], writes: Option<u32>| {
            let made = |leaf: &[u8], colours, equal| pipeline(&device, &root, [leaf, &programs[program]], colours, equal);
            let pso = made(leaf, colours, false);
            let twins = writes.map(|writes| {
                let made = [made(first, 0, false), made(leaf, colours, true), made(first, 0, true)];
                Arc::new(Twins::new(&pso, made, writes, "a leaf"))
            });
            Drawn { pso, twins }
        };
        let signature = {
            let argument = D3D12_INDIRECT_ARGUMENT_DESC { Type: D3D12_INDIRECT_ARGUMENT_TYPE_DRAW, ..Default::default() };
            let desc = D3D12_COMMAND_SIGNATURE_DESC { ByteStride: 16, NumArgumentDescs: 1, pArgumentDescs: &argument, NodeMask: 0 };
            let mut signature: Option<ID3D12CommandSignature> = None;
            unsafe { device.CreateCommandSignature(&desc, None, &mut signature) }.expect("a signature");
            Box::leak(Box::new(signature.expect("a signature")))
        };
        let target = |format| texture(&device, format, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, DRAWN);
        Scene {
            queue: unsafe { device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()) }.expect("a queue"),
            pipelines: [
                made(0, 3, [&leaf; 2], Some(0xfff)),
                made(1, 3, [&leaf; 2], Some(0xfff)),
                made(1, 2, [&leaf; 2], Some(0xff)),
                made(1, 3, [&leaf; 2], None),
                made(0, 3, [&leaf, &nearly], Some(0xfff)),
                made(0, 3, [&level; 2], Some(0xfff)),
            ],
            colours: COLOURS.map(target),
            depth: texture(&device, DEPTHS, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, DEPTH),
            indices: filled(&device, &[0, 1, 2, 3, 4, 5]),
            records: filled(&device, &[6, 1, 0, 0]),
            left_out: Word::two_for_test(filled(&device, &[0, 0, 1, 0]))[1],
            signature,
            root,
            device,
        }
    }

    fn set(&self, coloured: bool) -> TargetSet {
        TargetSet {
            colours: if coloured { self.colours.iter().map(|c| (Some(c.clone()), None)).collect() } else { Vec::new() },
            depth: Some((self.depth.clone(), None)),
        }
    }

    fn state(&self, l: &Recording<ID3D12GraphicsCommandList>) {
        let [wide, high] = SIZE;
        l.set_graphics_root(KeptByList::new(&self.root));
        l.topology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST.0);
        l.viewports(&[D3D12_VIEWPORT { Width: wide as f32, Height: high as f32, MaxDepth: 1.0, ..Default::default() }]);
        l.scissors(&[RECT { left: 0, top: 0, right: wide as i32, bottom: high as i32 }]);
        l.index_buffer(&D3D12_INDEX_BUFFER_VIEW {
            BufferLocation: unsafe { self.indices.GetGPUVirtualAddress() },
            SizeInBytes: 24,
            Format: DXGI_FORMAT_R32_UINT,
        });
    }

    fn from_here(&self, l: &Recording<ID3D12GraphicsCommandList>, marked: Marked, stencil: u32) {
        if marked != Marked::No {
            let (twice, proves) = (marked == Marked::Twice, marked == Marked::Proves);
            assert!(l.depth_first_from_here(|| Mark { twice, proves, tick: clock::tick(LEAVES, Way::always(twice)) }));
        }
        self.state(l);
        l.targets(self.set(true));
        l.stencil_ref(stencil);
    }

    fn record(&self, l: &Recording<ID3D12GraphicsCommandList>, marked: Marked, story: &[Step]) {
        let (mut bound, mut stencil, mut named) = (None, 3, false);
        for step in story {
            match *step {
                Step::From => {
                    stencil = 3;
                    self.from_here(l, marked, stencil);
                    bound = None;
                }
                Step::Leaves(from, count, kinds) | Step::Followed(from, count, kinds) => {
                    for leaf in from..from + count {
                        let kind = kinds[leaf as usize / 3 % kinds.len()];
                        let Drawn { pso, twins } = &self.pipelines[kind as usize];
                        let begins = match marked {
                            _ if matches!(step, Step::Leaves(..)) => false,
                            Marked::No => leaf == 0,
                            _ => !twins.as_ref().is_some_and(|twins| l.depth_first_takes(twins)),
                        };
                        if begins {
                            self.from_here(l, marked, stencil);
                            bound = None;
                        }
                        if bound.replace(kind) != Some(kind) {
                            if marked != Marked::No && let Some(twins) = twins {
                                l.twins(twins.clone());
                            }
                            l.graphics_pipeline(KeptByList::new(pso));
                        }
                        l.set_graphics_word(0, leaf, 0);
                        if leaf % 5 == 0 {
                            stencil = 1 + leaf % 100 + REFUSED * u32::from(leaf % 25 == 0);
                            l.stencil_ref(stencil);
                        }
                        let (signature, once) = (self.signature, Execution::once(0));
                        match leaf % 4 {
                            0 => l.draw(6, 1, 0, 0),
                            1 => l.draw_indexed(6, 1, 0, 0, 0),
                            2 => l.execute_indirect(false, signature, &self.records, None, once),
                            _ => l.execute_indirect_kept(false, signature, KeptByList::new(&self.records), None, once),
                        }
                    }
                }
                Step::Barrier => l.transition(&self.colours[2], DRAWN, READ),
                Step::ThereAndBack => {
                    l.transition(&self.colours[2], DRAWN, READ);
                    l.transition(&self.colours[2], READ, DRAWN);
                }
                Step::Targets(coloured) => {
                    l.targets(self.set(coloured));
                }
                Step::Coarse(rate) => l.shading_rate(rate),
                Step::LeftOut(true) => l.leaves_out(self.left_out, 0),
                Step::LeftOut(false) => l.leaves_out_to_here(),
                Step::Section => drop(l.native_section()),
                Step::Raw => {
                    let _own: &ID3D12GraphicsCommandList = l;
                }
                Step::Named => l.names_pass(std::mem::replace(&mut named, true), Some(b"a pass\0")),
            }
        }
        if story.iter().any(|step| matches!(step, Step::Barrier)) {
            l.transition(&self.colours[2], READ, DRAWN);
        }
        if named {
            l.names_pass(true, None);
        }
    }

    fn cleared(&self, l: &Recording<ID3D12GraphicsCommandList>) {
        let (set, [wide, high]) = (self.set(true), SIZE.map(|n| n as i32));
        l.call(move |l| unsafe {
            let host = crate::host::made().expect("a device");
            for (i, (colour, _)) in set.colours.iter().enumerate() {
                l.ClearRenderTargetView(host.rtv(i as u32, colour.as_ref(), None), &[0.25; 4], None);
            }
            let (depth, _) = set.depth.as_ref().expect("a depth");
            let depth = host.dsv(depth, None);
            l.ClearDepthStencilView(depth, D3D12_CLEAR_FLAG_DEPTH | D3D12_CLEAR_FLAG_STENCIL, 0.2, 9, None);
            let aside = [RECT { left: wide / 4, top: high / 4, right: wide / 3, bottom: high / 2 }];
            l.ClearDepthStencilView(depth, D3D12_CLEAR_FLAG_STENCIL, 0.0, REFUSED as u8, Some(&aside));
        });
    }

    fn run(&self, lists: &[Option<ID3D12CommandList>]) {
        unsafe {
            let fence: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            self.queue.ExecuteCommandLists(lists);
            self.queue.Signal(&fence, 1).expect("a signal");
            fence.SetEventOnCompletion(1, HANDLE::default()).expect("done");
            self.device.GetDeviceRemovedReason().expect("the device is there");
        }
    }

    fn picture(&self, marked: Marked, story: &[Step]) -> (Vec<Vec<u8>>, Counts) {
        taken();
        unsafe {
            let direct = D3D12_COMMAND_LIST_TYPE_DIRECT;
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(direct).expect("an allocator");
            let native: ID3D12GraphicsCommandList = self.device.CreateCommandList(0, direct, &allocator, None).expect("a list");
            let (list, _seven) = Recording::with_deferred(native.clone(), native.cast().expect("a list 7"), None, true);
            list.begin(false);
            self.cleared(&list);
            self.record(&list, marked, story);
            list.lifecycle().Close().expect("closed");
            self.run(&[Some(native.cast().expect("a list"))]);
            let counts = taken();
            list.clear();
            (self.read(&allocator), counts)
        }
    }

    unsafe fn read(&self, allocator: &ID3D12CommandAllocator) -> Vec<Vec<u8>> {
        let parts = [(&self.colours[0], 0), (&self.colours[1], 0), (&self.colours[2], 0), (&self.depth, 0), (&self.depth, 1)];
        unsafe {
            let copies: ID3D12GraphicsCommandList =
                self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, allocator, None).expect("a list");
            let all = |back: bool| {
                let turn = |r: &ID3D12Resource, state| if back { transition(r, READ, state) } else { transition(r, state, READ) };
                let mut all: Vec<_> = self.colours.iter().map(|colour| turn(colour, DRAWN)).collect();
                all.push(turn(&self.depth, DEPTH));
                all
            };
            copies.ResourceBarrier(&all(false));
            let kept = parts.map(|(from, part)| {
                let (mut place, mut row, mut bytes) = (D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(), 0u64, 0u64);
                self.device.GetCopyableFootprints(
                    &from.GetDesc(),
                    part,
                    1,
                    0,
                    Some(&mut place),
                    None,
                    Some(&mut row),
                    Some(&mut bytes),
                );
                let to = buffer(&self.device, D3D12_HEAP_TYPE_READBACK, bytes, D3D12_RESOURCE_STATE_COPY_DEST);
                copies.CopyTextureRegion(
                    &D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(&to),
                        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: place },
                    },
                    0,
                    0,
                    0,
                    &D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(from),
                        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: part },
                    },
                    None,
                );
                (to, place.Footprint.RowPitch as usize, row as usize, bytes as usize)
            });
            copies.ResourceBarrier(&all(true));
            copies.Close().expect("closed");
            self.run(&[Some(copies.cast().expect("a list"))]);
            kept.iter()
                .map(|(from, pitch, row, bytes)| {
                    let mut at = std::ptr::null_mut();
                    from.Map(0, None, Some(&mut at)).expect("mapped");
                    let lines = std::slice::from_raw_parts(at.cast::<u8>(), *bytes).chunks(*pitch);
                    let part = lines.flat_map(|line| line[..*row].iter().copied()).collect();
                    from.Unmap(0, None);
                    part
                })
                .collect()
        }
    }
}

fn drawn(runs: u64, empty: u64, draws: u32, by: &[&str]) -> Counts {
    assert!(by.iter().all(|by| CUTS.contains(by)), "{by:?}");
    let cut = CUTS.map(|cut| by.iter().filter(|by| **by == cut).count() as u64);
    Counts { runs, empty, draws: u64::from(draws), cut }
}

#[test]
fn leaves_whose_depth_goes_first_make_the_same_picture_to_the_byte() {
    if std::env::var_os(CHILD).is_none() {
        let name = concat!(module_path!(), "::leaves_whose_depth_goes_first_make_the_same_picture_to_the_byte");
        let output = std::process::Command::new(std::env::current_exe().expect("test executable"))
            .args(["--exact", name.split_once("::").expect("a module").1, "--nocapture", "--test-threads=1"])
            .envs([(CHILD, "1"), ("COROQ_D3D12_WARP", "1"), ("COROQ_DEFERRED_CHUNK", "64")])
            .output()
            .expect("the test in a process of its own");
        let said = String::from_utf8_lossy(&output.stdout);
        let wrong = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success() && said.contains("1 passed"), "{}\n{said}\n{wrong}", output.status);
        return;
    }
    crate::host::install_warp();
    let scene = Scene::new(crate::host::made().expect("a device").device.clone().into());
    use Kind::*;
    use Step::*;
    const BOTH: &[Kind] = &[First, Second];
    const HALF: u32 = DRAWS / 2;
    const WITHOUT: &[&str] = &["a draw without twins"];
    let stories: [(&str, Counts, Vec<Step>); 21] = [
        ("one run to the end", drawn(1, 0, DRAWS, &[]), vec![From, Leaves(0, DRAWS, BOTH)]),
        ("a barrier in the middle", drawn(1, 0, HALF, &["a barrier"]), vec![From, Leaves(0, HALF, BOTH), Barrier]),
        (
            "a pipeline without twins in the middle",
            drawn(1, 0, HALF, WITHOUT),
            vec![From, Leaves(0, HALF, BOTH), Leaves(HALF, 3, &[Alone]), Leaves(HALF + 3, HALF, BOTH)],
        ),
        (
            "two targets instead of three in the middle",
            drawn(1, 0, HALF, WITHOUT),
            vec![From, Leaves(0, HALF, BOTH), Leaves(HALF, 9, &[Narrow]), Leaves(HALF + 9, HALF, BOTH)],
        ),
        ("two targets all along", drawn(1, 0, DRAWS, &[]), vec![From, Leaves(0, DRAWS, &[Narrow])]),
        ("two runs", drawn(2, 0, DRAWS, &["another run"]), vec![From, Leaves(0, HALF, BOTH), From, Leaves(HALF, HALF, BOTH)]),
        ("nothing drawn in the first run", drawn(2, 1, HALF, &["another run"]), vec![From, From, Leaves(0, HALF, BOTH)]),
        ("the first pipeline has no twins", drawn(1, 1, 0, WITHOUT), vec![From, Leaves(0, 3, &[Alone]), Leaves(3, HALF, BOTH)]),
        ("a coarse rate", drawn(1, 0, HALF, &["another call"]), vec![From, Leaves(0, HALF, BOTH), Coarse(5), Leaves(HALF, 9, BOTH), Coarse(0)]),
        (
            "draws left out at the end",
            drawn(1, 0, HALF, &["another call"]),
            vec![From, Leaves(0, HALF, BOTH), LeftOut(true), Leaves(HALF, 9, BOTH), LeftOut(false), Barrier],
        ),
        ("the same targets again", drawn(1, 0, HALF, &["other targets"]), vec![From, Leaves(0, HALF, BOTH), Targets(true), Leaves(HALF, HALF, BOTH)]),
        ("other targets before the first draw", drawn(1, 0, HALF, &[]), vec![From, Targets(false), Targets(true), Leaves(0, HALF, BOTH)]),
        ("a section of the layer's own", drawn(1, 0, HALF, &[]), vec![From, Leaves(0, HALF, BOTH), Section, Leaves(HALF, HALF, BOTH)]),
        ("the list itself is asked for", drawn(1, 0, HALF, &[]), vec![From, Leaves(0, HALF, BOTH), Raw, Leaves(HALF, HALF, BOTH)]),
        (
            "passes named on the way",
            drawn(1, 0, DRAWS, &[]),
            vec![Named, From, Named, Leaves(0, HALF, BOTH), Named, Leaves(HALF, HALF, BOTH), Named],
        ),
        ("a list without a mark", Counts::default(), Vec::new()),
        ("one run, followed", drawn(1, 0, DRAWS, &[]), vec![Followed(0, DRAWS, BOTH)]),
        (
            "another run after what ends the first one",
            drawn(3, 0, DRAWS, &["a barrier"; 2]),
            vec![Followed(0, 3, BOTH), ThereAndBack, Followed(3, HALF, BOTH), ThereAndBack, Followed(HALF + 3, HALF - 3, BOTH)],
        ),
        (
            "another run after draws without twins",
            drawn(2, 0, DRAWS, WITHOUT),
            vec![Followed(0, HALF, BOTH), Leaves(HALF, 3, &[Alone]), Followed(HALF + 3, HALF, BOTH)],
        ),
        (
            "another run where the draws write two targets instead of three",
            drawn(3, 0, DRAWS + 9, &["another run"; 2]),
            vec![Followed(0, HALF, BOTH), Followed(HALF, 9, &[Narrow]), Followed(HALF + 9, HALF, BOTH)],
        ),
        (
            "another run after targets set again and after a section",
            drawn(2, 0, DRAWS, &["other targets"]),
            vec![Followed(0, HALF, BOTH), Targets(true), Followed(HALF, 9, BOTH), Followed(HALF + 9, HALF - 9, BOTH), Section],
        ),
    ];
    let mut looks = 0;
    let empty = scene.picture(Marked::No, &[]).0;
    let marked = stories.iter().filter(|(_, counts, _)| counts.runs > 0).count() as u64;
    for (what, counts, story) in stories {
        let (today, none) = scene.picture(Marked::No, &story);
        assert_eq!(none, Counts::default(), "{what}");
        assert!(story.is_empty() || today.iter().zip(&empty).all(|(a, b)| a != b), "{what}: an empty picture");
        let none = Counts::default();
        for (marked, counts) in [(Marked::Title, none), (Marked::Proves, none), (Marked::Twice, counts)] {
            TURNED.iter().for_each(|turned| turned.store(0, Relaxed));
            let (made, seen) = scene.picture(marked, &story);
            looks += usize::from(proof::read());
            assert_eq!(seen, counts, "{what}: {marked:?}");
            let names = story.iter().filter(|step| matches!(step, Named)).count() as u64;
            assert_eq!(TURNED.each_ref().map(|turned| turned.load(Relaxed)), [names; 2], "{what}: names begun and ended, {marked:?}");
            for (part, (made, today)) in ["colour", "colour", "colour", "depth", "stencil"].iter().zip(made.iter().zip(&today)) {
                assert!(made == today, "{what}: another {part}, {marked:?}");
            }
        }
    }
    let times = clock::all_read();
    println!("{times:?}, {looks} looks");
    let [clock::Times { phase, as_the_title, twice }] = times[..] else { panic!("one phase: {times:?}") };
    assert_eq!((phase, [as_the_title.frames, twice.frames].map(u64::from)), (LEAVES, [2 * marked, marked]));
    assert!(as_the_title.ms > 0.0 && twice.ms > 0.0);
    let twins = |kind: Kind| scene.pipelines[kind as usize].twins.as_ref().expect("twins");
    let every = [From, Leaves(0, DRAWS, BOTH), From, Leaves(0, DRAWS, &[Narrow])];
    while ![First, Second, Narrow].iter().all(|&kind| twins(kind).proven()) {
        let today = scene.picture(Marked::No, &every).0;
        assert!(scene.picture(Marked::Proves, &every).0 == today, "look {looks}");
        looks += usize::from(proof::read());
        assert!(looks < 100, "never enough pixels");
    }
    println!("proven after {looks} looks");
    let with_another = [From, Leaves(0, DRAWS, &[Nearly, First])];
    let today = scene.picture(Marked::No, &with_another).0;
    assert!(scene.picture(Marked::Twice, &with_another).0 != today, "a depth of its own shows");
    assert!(scene.picture(Marked::Proves, &with_another).0 == today, "a look changes nothing");
    assert!(proof::read() && twins(Nearly).differ() && !twins(Nearly).proven() && !twins(First).differ());
    let at_one_depth = [From, Leaves(0, DRAWS, &[Level])];
    let today = scene.picture(Marked::No, &at_one_depth).0;
    assert!(scene.picture(Marked::Proves, &at_one_depth).0 == today, "of leaves at one depth, the last stays");
    assert!(proof::read() && !twins(Level).differ());
}

#[test]
fn a_command_takes_no_more_room_than_before() {
    assert!(size_of::<Command>() <= 48, "{} bytes", size_of::<Command>());
}
