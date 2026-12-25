// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::network::card_of;
use super::places::TILE;
use super::*;

const DRAWN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_RENDER_TARGET;
const SHOWN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const TIMES: u32 = 8;
const RUN: u32 = 8;
const LONGEST_MS: f64 = 500.0;
const NAMED: &str = "COROQ_COST_CARD_NAMED";

const FORMATS: [(DXGI_FORMAT, &str, u32); 3] = [
    (DXGI_FORMAT_R8G8B8A8_UNORM, "8 bits a channel", 4),
    (DXGI_FORMAT_R11G11B10_FLOAT, "11 bits a channel", 4),
    (DXGI_FORMAT_R16G16B16A16_FLOAT, "16 bits a channel", 8),
];
const USES: [(bool, &str); 2] = [(false, "a target alone"), (true, "a target that programs write too")];
const CONTENTS: [&str; 3] = ["one colour", "a gradient", "noise"];
const NOISE: usize = 2;

const SOURCE: &str = "
cbuffer Words : register(b0) { uint4 words[2]; };
Texture2D<float4> shown : register(t0);
RWTexture2D<float4> stored : register(u0);
RWByteAddressBuffer said : register(u1);
uint mixed(uint a) { a ^= a >> 16; a *= 0x7feb352du; a ^= a >> 15; a *= 0x846ca68bu; return a ^ (a >> 16); }
float4 colour(uint2 at) {
    uint n = mixed(at.x + at.y * 4096);
    float4 slope = float4(at / 2048.0f, (at.x + at.y) / 4096.0f, 0.5f);
    float4 grains = (uint4(n, n >> 8, n >> 16, n >> 24) & 255) / 255.0f;
    return words[0].x == 0 ? float4(0.25f, 0.5f, 0.75f, 0.5f) : words[0].x == 1 ? slope : grains;
}
float4 whole(uint id : SV_VertexID) : SV_Position {
    return float4(float2((id << 1) & 2, id & 2) * float2(2.0f, -2.0f) + float2(-1.0f, 1.0f), 0.5f, 1.0f);
}
float4 painted(float4 at : SV_Position) : SV_Target { return colour(uint2(at.xy)); }
[numthreads(8, 8, 1)]
void put(uint2 at : SV_DispatchThreadID) { stored[at] = colour(at); }
[numthreads(8, 8, 1)]
void read(uint2 at : SV_DispatchThreadID) { if (dot(shown[at], 1.0f) == 12345.0f) { said.Store(0, 1); } }
";

#[derive(Clone, Copy, PartialEq)]
enum Lies {
    InABlock,
    InPages,
    InRuns,
    OutOfOrder,
}

const LIES: [Lies; 4] = [Lies::InABlock, Lies::InPages, Lies::InRuns, Lies::OutOfOrder];

#[derive(Clone, Copy, PartialEq)]
enum Pass {
    Cleared,
    Drawn,
    Blended,
    Read,
    Written,
}

const PASSES: [(Pass, &str); 5] = [
    (Pass::Cleared, "cleared"),
    (Pass::Drawn, "drawn over"),
    (Pass::Blended, "blended over"),
    (Pass::Read, "read"),
    (Pass::Written, "written by a program"),
];

struct Canvas {
    picture: ID3D12Resource,
    _heap: Option<ID3D12Heap>,
    bytes: u64,
}

struct Easel<'a> {
    bench: &'a Bench,
    size: [u32; 2],
    guarded: bool,
    root: ID3D12RootSignature,
    drawing: [[ID3D12PipelineState; 2]; FORMATS.len()],
    put: ID3D12PipelineState,
    read: ID3D12PipelineState,
    targets: ID3D12DescriptorHeap,
    views: ID3D12DescriptorHeap,
}

fn table(range: &D3D12_DESCRIPTOR_RANGE) -> D3D12_ROOT_PARAMETER {
    D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: range },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}

fn out_of_order(count: u32) -> Vec<u32> {
    let shares = |mut a: u32, mut b: u32| {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a != 1
    };
    let mut step = count * 5 / 8 | 1;
    while shares(step, count) {
        step += 2;
    }
    (0..count).map(|i| (u64::from(i) * u64::from(step) % u64::from(count)) as u32).collect()
}

fn in_runs_of(run: u32, tiles: u32) -> (Vec<u32>, Vec<u32>) {
    let runs = tiles.div_ceil(run);
    (out_of_order(runs).into_iter().map(|at| at * run).collect(), (0..runs).map(|i| run.min(tiles - i * run)).collect())
}

impl<'a> Easel<'a> {
    fn new(bench: &'a Bench, size: [u32; 2], guarded: bool) -> Self {
        let device = &bench.device;
        let range = |kind| D3D12_DESCRIPTOR_RANGE { RangeType: kind, NumDescriptors: 1, ..Default::default() };
        let (read, written) = (range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV));
        let said = root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 1);
        let parts = [root_param_constants(0, WORDS), table(&read), table(&written), said];
        let root = root_signature_from_params(device, &parts).expect("a root signature");
        let code = |entry, target| compile(SOURCE, entry, target).expect("a shader");
        let (vs, ps) = (code(s!("whole"), s!("vs_5_1")), code(s!("painted"), s!("ps_5_1")));
        let drawing = |format, blended| {
            crate::presentation::planes::make_pipeline(device, &root, format, blended, &vs, &ps).expect("a pipeline")
        };
        let program = |entry| {
            let code = code(entry, s!("cs_5_1"));
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: unsafe { std::mem::transmute_copy(&root) },
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            unsafe { device.CreateComputePipelineState::<ID3D12PipelineState>(&desc) }.expect("a pipeline")
        };
        let heap = |kind, count, flags| {
            let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: count, Flags: flags, NodeMask: 0 };
            unsafe { device.CreateDescriptorHeap::<ID3D12DescriptorHeap>(&desc) }.expect("a heap")
        };
        Self {
            bench,
            size,
            guarded,
            drawing: FORMATS.map(|(format, ..)| [false, true].map(|blended| drawing(format, blended))),
            put: program(s!("put")),
            read: program(s!("read")),
            targets: heap(D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_NONE),
            views: heap(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 2, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE),
            root,
        }
    }

    fn canvas(&self, format: DXGI_FORMAT, stored: bool, lies: Lies) -> Canvas {
        let canvas = self.made(format, stored, lies);
        self.viewed(&canvas, stored);
        self.bench.run(|l| self.cleared(l));
        canvas
    }

    fn made(&self, format: DXGI_FORMAT, stored: bool, lies: Lies) -> Canvas {
        let device = &self.bench.device;
        let [width, height] = self.size;
        let too = if stored { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE };
        let flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | too;
        if lies == Lies::InABlock {
            let picture = texture(device, [width, height, 1], format, flags, DRAWN);
            let bytes = unsafe { device.GetResourceAllocationInfo(0, &[picture.GetDesc()]) }.SizeInBytes;
            return Canvas { picture, _heap: None, bytes };
        }
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(width),
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_64KB_UNDEFINED_SWIZZLE,
            Flags: flags,
            ..Default::default()
        };
        let (mut made, mut heap): (Option<ID3D12Resource>, Option<ID3D12Heap>) = (None, None);
        let (mut tiles, mut levels, mut level) = (0, 1, D3D12_SUBRESOURCE_TILING::default());
        unsafe {
            device.CreateReservedResource(&desc, DRAWN, None, &mut made).expect("a reserved texture");
            let picture = made.as_ref().expect("a reserved texture");
            device.GetResourceTiling(picture, Some(&mut tiles), None, None, Some(&mut levels), 0, &mut level);
            let run = match lies {
                Lies::InABlock | Lies::InPages => tiles,
                Lies::InRuns => RUN,
                Lies::OutOfOrder => 1,
            };
            let room = D3D12_HEAP_DESC {
                SizeInBytes: u64::from(tiles.next_multiple_of(run)) * TILE,
                Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES,
                ..Default::default()
            };
            device.CreateHeap(&room, &mut heap).expect("a heap");
            let (from, counts) = in_runs_of(run, tiles);
            self.bench.queue.UpdateTileMappings(
                picture,
                1,
                None,
                None,
                heap.as_ref().expect("a heap"),
                from.len() as u32,
                None,
                Some(from.as_ptr()),
                Some(counts.as_ptr()),
                D3D12_TILE_MAPPING_FLAG_NONE,
            );
        }
        Canvas { picture: made.expect("a reserved texture"), _heap: heap, bytes: u64::from(tiles) * TILE }
    }

    fn viewed(&self, canvas: &Canvas, stored: bool) {
        let device = &self.bench.device;
        unsafe {
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
            let first = self.views.GetCPUDescriptorHandleForHeapStart();
            device.CreateRenderTargetView(&canvas.picture, None, self.targets.GetCPUDescriptorHandleForHeapStart());
            device.CreateShaderResourceView(&canvas.picture, None, first);
            if stored {
                let second = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first.ptr + step };
                device.CreateUnorderedAccessView(&canvas.picture, None, None, second);
            }
        }
    }

    fn state(&self, l: &ID3D12GraphicsCommandList7, content: usize) {
        let [width, height] = self.size;
        let words = [content as u32; WORDS as usize];
        unsafe {
            let step = self.bench.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            let first = self.views.GetGPUDescriptorHandleForHeapStart();
            let second = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: first.ptr + u64::from(step) };
            l.SetDescriptorHeaps(&[Some(self.views.clone())]);
            l.SetGraphicsRootSignature(&self.root);
            l.SetComputeRootSignature(&self.root);
            l.SetGraphicsRoot32BitConstants(0, WORDS, words.as_ptr().cast(), 0);
            l.SetComputeRoot32BitConstants(0, WORDS, words.as_ptr().cast(), 0);
            l.SetComputeRootDescriptorTable(1, first);
            l.SetComputeRootDescriptorTable(2, second);
            l.SetComputeRootUnorderedAccessView(3, self.bench.written.GetGPUVirtualAddress());
            l.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            l.RSSetViewports(&[D3D12_VIEWPORT { Width: width as f32, Height: height as f32, MaxDepth: 1.0, ..Default::default() }]);
            l.RSSetScissorRects(&[RECT { left: 0, top: 0, right: width as i32, bottom: height as i32 }]);
            l.OMSetRenderTargets(1, Some(&self.targets.GetCPUDescriptorHandleForHeapStart()), false, None);
        }
    }

    fn cleared(&self, l: &ID3D12GraphicsCommandList7) {
        unsafe { l.ClearRenderTargetView(self.targets.GetCPUDescriptorHandleForHeapStart(), &[0.0; 4], None) };
    }

    fn painted(&self, l: &ID3D12GraphicsCommandList7, format: usize, blended: bool) {
        unsafe {
            l.SetPipelineState(&self.drawing[format][usize::from(blended)]);
            l.DrawInstanced(3, 1, 0, 0);
        }
    }

    fn over_all(&self, l: &ID3D12GraphicsCommandList7, program: &ID3D12PipelineState) {
        unsafe {
            l.SetPipelineState(program);
            l.Dispatch(self.size[0].div_ceil(8), self.size[1].div_ceil(8), 1);
        }
    }

    fn passed(&self, canvas: &Canvas, format: usize, content: usize, pass: Pass) -> f64 {
        let into = match pass {
            Pass::Cleared | Pass::Drawn | Pass::Blended => DRAWN,
            Pass::Read => SHOWN,
            Pass::Written => WRITTEN,
        };
        let again = waits(SYNC_COMPUTE_SHADING, SYNC_COMPUTE_SHADING, ACCESS_UNORDERED_ACCESS, ACCESS_UNORDERED_ACCESS);
        self.bench.run(|l| {
            self.state(l, content);
            self.painted(l, format, false);
            self.bench.mark(l, 0);
            if into != DRAWN {
                unsafe { l.ResourceBarrier(&[transition(&canvas.picture, DRAWN, into)]) };
            }
            for _ in 0..TIMES {
                match pass {
                    Pass::Cleared => self.cleared(l),
                    Pass::Drawn | Pass::Blended => self.painted(l, format, pass == Pass::Blended),
                    Pass::Read => self.over_all(l, &self.read),
                    Pass::Written => {
                        self.over_all(l, &self.put);
                        record_global(l, again);
                    }
                }
            }
            self.bench.mark(l, 1);
            if into != DRAWN {
                unsafe { l.ResourceBarrier(&[transition(&canvas.picture, into, DRAWN)]) };
            }
        });
        let ns = self.bench.ns();
        assert!(!self.guarded || ns < LONGEST_MS * 1e6, "one list took {:.0} ms", ns / 1e6);
        ns / f64::from(TIMES)
    }

    fn passed_in_turn(&self, canvases: &[Canvas; LIES.len()], stored: bool, format: usize, content: usize, pass: Pass) -> [f64; LIES.len()] {
        let mut all = LIES.map(|_| Vec::new());
        for _ in 0..self.bench.size.runs {
            for (canvas, all) in canvases.iter().zip(&mut all) {
                self.viewed(canvas, stored);
                all.push(self.passed(canvas, format, content, pass) / 1000.0);
            }
        }
        all.map(|mut us| {
            us.sort_by(f64::total_cmp);
            us[us.len() / 2]
        })
    }

    fn bytes(&self, canvas: &Canvas, format: usize, written: bool) -> Vec<u8> {
        let [width, height] = self.size;
        let (kind, _, texel) = FORMATS[format];
        let row = (width * texel).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT);
        let len = u64::from(row) * u64::from(height);
        let back = buffer(&self.bench.device, D3D12_HEAP_TYPE_READBACK, len);
        let source = D3D12_RESOURCE_STATE_COPY_SOURCE;
        self.bench.run(|l| unsafe {
            self.state(l, NOISE);
            if written {
                l.ResourceBarrier(&[transition(&canvas.picture, DRAWN, WRITTEN)]);
                self.over_all(l, &self.put);
                l.ResourceBarrier(&[transition(&canvas.picture, WRITTEN, source)]);
            } else {
                self.painted(l, format, false);
                l.ResourceBarrier(&[transition(&canvas.picture, DRAWN, source)]);
            }
            let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: 0,
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: kind, Width: width, Height: height, Depth: 1, RowPitch: row },
            };
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&back),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&canvas.picture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            l.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            l.ResourceBarrier(&[transition(&canvas.picture, source, DRAWN)]);
        });
        let mut bytes = vec![0u8; len as usize];
        unsafe {
            let mut mapped = std::ptr::null_mut();
            back.Map(0, None, Some(&mut mapped)).expect("mapped");
            std::ptr::copy_nonoverlapping(mapped.cast::<u8>(), bytes.as_mut_ptr(), bytes.len());
            back.Unmap(0, None);
        }
        bytes
    }

    fn told(&self) -> String {
        let mut text = String::new();
        for (f, &(format, depth, _)) in FORMATS.iter().enumerate() {
            for (stored, used) in USES {
                let canvases = LIES.map(|lies| self.canvas(format, stored, lies));
                for written in [false, true].into_iter().filter(|written| stored || !written) {
                    let shown = canvases.each_ref().map(|canvas| {
                        self.viewed(canvas, stored);
                        self.bytes(canvas, f, written)
                    });
                    assert!(shown[0].iter().any(|&byte| byte != 0), "{depth}, {used}: nothing drawn");
                    assert!(shown.iter().all(|one| *one == shown[0]), "{depth}, {used}: pages show something else");
                }
                let [block, pages, ..] = canvases.each_ref().map(|canvas| canvas.bytes >> 10);
                text += &format!("{depth}, {used}: {block} KB in one block, {pages} KB in pages\n");
                for (content, holds) in CONTENTS.iter().enumerate() {
                    for (pass, done) in PASSES.into_iter().filter(|&(pass, _)| stored || pass != Pass::Written) {
                        let [block, pages, runs, alone] = self.passed_in_turn(&canvases, stored, f, content, pass);
                        let more = |us: f64| (us / block - 1.0) * 100.0;
                        text += &format!(
                            "{block:9.1} us in one block, {:+6.1} % in pages, {:+6.1} % by runs of {RUN}, {:+6.1} % out of order  \
                             {depth}, {used}, {holds}, {done}\n",
                            more(pages),
                            more(runs),
                            more(alone)
                        );
                    }
                }
            }
        }
        text
    }
}

fn times(runs: usize) -> Size {
    Size { items: 1, lists: 1, runs, warm: Duration::ZERO }
}

#[test]
fn every_page_has_a_place_of_its_own() {
    for tiles in [1, 7, 8, 9, 100, 208, 416] {
        for run in [1, RUN, tiles] {
            let (from, counts) = in_runs_of(run, tiles);
            let mut places: Vec<u32> = from.iter().zip(&counts).flat_map(|(&at, &count)| at..at + count).collect();
            places.sort_unstable();
            places.dedup();
            assert_eq!(places.len(), tiles as usize, "{tiles} pages by runs of {run}");
            assert!(places.last().is_some_and(|&last| last < tiles.next_multiple_of(run)));
        }
    }
    let (from, _) = in_runs_of(1, 416);
    assert!(from.windows(2).all(|two| two[0].abs_diff(two[1]) > 1), "{from:?}");
}

#[test]
fn a_target_in_pages_shows_what_one_in_a_block_shows() {
    let _alone = crate::host::software_device_alone();
    let bench = Bench::new(device(None), times(1));
    let told = Easel::new(&bench, [320, 200], false).told();
    assert_eq!(told.lines().count(), FORMATS.len() * (USES.len() + CONTENTS.len() * (PASSES.len() * 2 - 1)), "{told}");
}

#[test]
#[ignore = "the same with Direct3D's control layer, run alone with --ignored"]
fn the_control_layer_says_nothing_of_targets_in_pages() {
    let _alone = crate::host::software_device_alone();
    let (bench, messages) = checked_at(times(1));
    Easel::new(&bench, [320, 200], false).told();
    let errors = errors(&messages);
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
#[ignore = "times the card COROQ_COST_CARD names for some seconds, or the software card, run alone with --ignored --nocapture"]
fn what_a_target_in_pages_costs_the_card() {
    let card = std::env::var_os(CARD).map(|_| chosen());
    let device = device(card);
    let (name, asked) = (card_of(&device), std::env::var(NAMED).unwrap_or_default());
    assert!(name.contains(&asked), "this card is {name}, not {asked}");
    let bench = Bench::new(device, times(if card.is_some() { 9 } else { 1 }));
    println!("{name}\n{}", Easel::new(&bench, [PICTURE[0], PICTURE[1]], card.is_some()).told());
}
