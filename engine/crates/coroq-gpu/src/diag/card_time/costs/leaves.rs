// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::network::card_of;
use super::*;
use crate::diag::card_time::drawn::{Made, Queries};

const SIZE: [u32; 2] = [856, 480];
const SHEETS: u32 = 8;
const WORK: u32 = 64;
const REFUSED: u32 = 0x80;
const COLOURS: [DXGI_FORMAT; 3] = [DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R16G16_FLOAT];
const DEPTHS: DXGI_FORMAT = DXGI_FORMAT_D32_FLOAT_S8X24_UINT;
const ORDERS: [&str; 3] = ["the nearest first", "the farthest first", "in no order"];

const SOURCE: &str = "
cbuffer Words : register(b0) { uint4 words[2]; };
struct Leaf { float4 at : SV_Position; float2 on : ON; nointerpolation uint card : CARD; };
struct Painted { float4 a : SV_Target0; float4 b : SV_Target1; float2 c : SV_Target2; };
uint mixed(uint a) { a ^= a >> 16; a *= 0x7feb352du; a ^= a >> 15; a *= 0x846ca68bu; return a ^ (a >> 16); }
Leaf leaf(uint id : SV_VertexID) {
    uint card = id / 6, corner = id % 6, sheet = words[1].x;
    uint2 side = uint2(0x32u >> corner, 0x2cu >> corner) & 1u, place = uint2(card % words[0].x, card / words[0].x);
    Leaf o;
    o.on = side;
    o.card = card * 64 + sheet;
    uint far = words[0].z == 0 ? words[1].y - 1 - sheet : words[0].z == 1 ? sheet : mixed(o.card) % words[1].y;
    o.at = float4((place + side) * 2.0f / words[0].xy - 1.0f, (far + 1.0f) / (words[1].y + 1.0f), 1.0f);
    o.at.y = -o.at.y;
    return o;
}
bool hole(Leaf i) {
    uint2 cell = uint2(i.on * words[1].w);
    return (mixed(i.card * 289u + cell.y * 17u + cell.x) & 255u) < words[1].z;
}
Painted painted(Leaf i) {
    float4 v = float4(i.at.xy, i.card & 255u, 2.0f) * 0.01f;
    [loop] for (uint k = 0; k < words[0].w; k++) { v = mad(v.yzwx, 0.7f, v.wxyz * 0.3f); }
    Painted o;
    o.a = frac(v * 7.0f);
    o.b = float4((i.card & 63u) / 63.0f, i.on, 1.0f);
    o.c = v.xy;
    return o;
}
Painted last(Leaf i) { Painted o = painted(i); if (hole(i)) { discard; } return o; }
Painted soon(Leaf i) { if (hole(i)) { discard; } return painted(i); }
void only(Leaf i) { if (hole(i)) { discard; } }
";

#[derive(Clone, Copy)]
enum Way {
    AsTheTitle,
    HolesFirst,
    DepthThenTheTitle,
    DepthThenEqual,
    ItsDepthThenEqual,
}

const WAYS: [(Way, &str); 5] = [
    (Way::AsTheTitle, "one pass, the hole known at the end, as the title draws"),
    (Way::HolesFirst, "one pass, the hole known first"),
    (Way::DepthThenTheTitle, "a pass of depth alone, then the title's pass as it is"),
    (Way::DepthThenEqual, "a pass of depth alone, then the title's pass where the depth is equal"),
    (Way::ItsDepthThenEqual, "the title's pass without its colours, then the title's pass where the depth is equal"),
];

struct Leaves<'a> {
    bench: &'a Bench,
    last: ID3D12PipelineState,
    soon: ID3D12PipelineState,
    only: ID3D12PipelineState,
    plain: ID3D12PipelineState,
    bare: ID3D12PipelineState,
    equal: ID3D12PipelineState,
    colours: [ID3D12Resource; 3],
    depth: ID3D12Resource,
    drawn_on: ID3D12DescriptorHeap,
    depth_on: ID3D12DescriptorHeap,
}

#[derive(Clone, Copy)]
struct Asked {
    side: u32,
    order: u32,
    way: Way,
}

impl<'a> Leaves<'a> {
    fn new(bench: &'a Bench) -> Self {
        let device = &bench.device;
        let code = |entry, target| compile(SOURCE, entry, target).expect("a shader");
        let vs = code(s!("leaf"), s!("vs_5_1"));
        let [last, soon, only] = [s!("last"), s!("soon"), s!("only")].map(|entry| code(entry, s!("ps_5_1")));
        let shader = |code: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() };
        let made = |ps: &[u8], colours: usize, equal: bool, stencil: u8| {
            let face = D3D12_DEPTH_STENCILOP_DESC {
                StencilFailOp: D3D12_STENCIL_OP_KEEP,
                StencilDepthFailOp: D3D12_STENCIL_OP_KEEP,
                StencilPassOp: if stencil == 0 { D3D12_STENCIL_OP_KEEP } else { D3D12_STENCIL_OP_REPLACE },
                StencilFunc: D3D12_COMPARISON_FUNC_NOT_EQUAL,
            };
            let mut formats = [DXGI_FORMAT_UNKNOWN; 8];
            formats[..colours].copy_from_slice(&COLOURS[..colours]);
            let mut blend = D3D12_BLEND_DESC::default();
            blend.RenderTarget.iter_mut().for_each(|t| t.RenderTargetWriteMask = 15);
            let desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: unsafe { std::mem::transmute_copy(&bench.root) },
                VS: shader(&vs),
                PS: shader(ps),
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
                    StencilWriteMask: stencil,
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
            unsafe { device.CreateGraphicsPipelineState::<ID3D12PipelineState>(&desc) }.expect("a pipeline")
        };
        let views = |kind, count| -> ID3D12DescriptorHeap {
            let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: count, ..Default::default() };
            unsafe { device.CreateDescriptorHeap(&desc) }.expect("a heap")
        };
        let drawn_on = views(D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 3);
        let depth_on = views(D3D12_DESCRIPTOR_HEAP_TYPE_DSV, 1);
        let [wide, high] = SIZE;
        let colours = COLOURS.map(|format| {
            let (flags, state) = (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
            texture(device, [wide, high, 1], format, flags, state)
        });
        let depth = texture(device, [wide, high, 1], DEPTHS, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, DEPTH);
        let leaves = Self {
            bench,
            soon: made(&soon, 3, false, !REFUSED as u8),
            only: made(&only, 0, false, !REFUSED as u8),
            plain: made(&only, 0, false, 0),
            bare: made(&last, 0, false, !REFUSED as u8),
            equal: made(&last, 3, true, 0),
            last: made(&last, 3, false, !REFUSED as u8),
            colours,
            depth,
            drawn_on,
            depth_on,
        };
        unsafe {
            for (i, colour) in leaves.colours.iter().enumerate() {
                device.CreateRenderTargetView(colour, None, leaves.colour_view(i));
            }
            device.CreateDepthStencilView(&leaves.depth, None, leaves.depth_on.GetCPUDescriptorHandleForHeapStart());
        }
        leaves
    }

    fn colour_view(&self, i: usize) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        unsafe {
            let step = self.bench.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize;
            D3D12_CPU_DESCRIPTOR_HANDLE { ptr: self.drawn_on.GetCPUDescriptorHandleForHeapStart().ptr + i * step }
        }
    }

    fn clear(&self, l: &ID3D12GraphicsCommandList7) {
        let [wide, high] = SIZE.map(|n| n as i32);
        let depth = unsafe { self.depth_on.GetCPUDescriptorHandleForHeapStart() };
        let aside = [RECT { left: wide / 4, top: high / 4, right: wide / 3, bottom: high / 3 }];
        unsafe {
            (0..3).for_each(|i| l.ClearRenderTargetView(self.colour_view(i), &[0.0; 4], None));
            l.ClearDepthStencilView(depth, D3D12_CLEAR_FLAG_DEPTH | D3D12_CLEAR_FLAG_STENCIL, 0.0, 0, None);
            l.ClearDepthStencilView(depth, D3D12_CLEAR_FLAG_STENCIL, 0.0, REFUSED as u8, Some(&aside));
        }
    }

    fn sheets(&self, l: &ID3D12GraphicsCommandList7, asked: Asked, pipeline: &ID3D12PipelineState, colours: bool) {
        let across = SIZE.map(|n| n.div_ceil(asked.side));
        let [wide, high] = SIZE;
        let views = [0, 1, 2].map(|i| self.colour_view(i));
        unsafe {
            let depth = self.depth_on.GetCPUDescriptorHandleForHeapStart();
            l.SetGraphicsRootSignature(&self.bench.root);
            l.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            let view = D3D12_VIEWPORT { Width: wide as f32, Height: high as f32, MaxDepth: 1.0, ..Default::default() };
            l.RSSetViewports(&[view]);
            l.RSSetScissorRects(&[RECT { left: 0, top: 0, right: wide as i32, bottom: high as i32 }]);
            l.OMSetRenderTargets(if colours { 3 } else { 0 }, colours.then_some(views.as_ptr()), false, Some(&depth));
            l.SetPipelineState(pipeline);
            for sheet in 0..SHEETS {
                let words = [across[0], across[1], asked.order, WORK, sheet, SHEETS, 128, 8];
                l.SetGraphicsRoot32BitConstants(0, WORDS, words.as_ptr().cast(), 0);
                l.OMSetStencilRef(REFUSED | (sheet + 1));
                l.DrawInstanced(6 * across[0] * across[1], 1, 0, 0);
            }
        }
    }

    fn draw(&self, l: &ID3D12GraphicsCommandList7, asked: Asked, mut between: impl FnMut(usize)) {
        match asked.way {
            Way::AsTheTitle => self.sheets(l, asked, &self.last, true),
            Way::HolesFirst => self.sheets(l, asked, &self.soon, true),
            Way::DepthThenTheTitle => {
                self.sheets(l, asked, &self.plain, false);
                between(1);
                self.sheets(l, asked, &self.last, true);
            }
            Way::DepthThenEqual | Way::ItsDepthThenEqual => {
                let first = if matches!(asked.way, Way::DepthThenEqual) { &self.only } else { &self.bare };
                self.sheets(l, asked, first, false);
                between(1);
                self.sheets(l, asked, &self.equal, true);
            }
        }
    }

    fn ms(&self, asked: Asked) -> f64 {
        let bench = self.bench;
        bench.median(|| {
            bench.run(|l| {
                self.clear(l);
                bench.mark(l, 0);
                self.draw(l, asked, |_| ());
                bench.mark(l, 1);
            });
            bench.ns()
        }) / 1e6
    }

    fn made(&self, asked: Asked) -> Vec<Made> {
        let list: ID3D12GraphicsCommandList = self.bench.list.cast().expect("a list");
        let mut counted = Queries::new(&self.bench.device).expect("queries");
        self.bench.run(|l| {
            self.clear(l);
            counted.turn(&list, Some(0));
            self.draw(l, asked, |part| counted.turn(&list, Some(part)));
            counted.resolve(&list);
        });
        counted.read().map(|(_, made)| made).collect()
    }

    fn picture(&self, asked: Asked) -> Vec<u8> {
        let device = &self.bench.device;
        let parts = [(&self.colours[0], 0), (&self.colours[1], 0), (&self.colours[2], 0), (&self.depth, 0), (&self.depth, 1)];
        let kept: Vec<_> = parts
            .iter()
            .map(|&(from, part)| {
                let (mut place, mut row, mut bytes) = (D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(), 0u64, 0u64);
                let (desc, sizes) = (unsafe { from.GetDesc() }, (Some(&raw mut row), Some(&raw mut bytes)));
                unsafe { device.GetCopyableFootprints(&desc, part, 1, 0, Some(&mut place), None, sizes.0, sizes.1) };
                (place, row as usize, bytes as usize, buffer(device, D3D12_HEAP_TYPE_READBACK, bytes))
            })
            .collect();
        let (drawn, read) = (D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        self.bench.run(|l| unsafe {
            self.clear(l);
            self.draw(l, asked, |_| ());
            let all = |back: bool| {
                let turn = |r: &ID3D12Resource, state| if back { transition(r, read, state) } else { transition(r, state, read) };
                let mut all: Vec<_> = self.colours.iter().map(|colour| turn(colour, drawn)).collect();
                all.push(turn(&self.depth, DEPTH));
                all
            };
            l.ResourceBarrier(&all(false));
            for (&(from, part), (place, _, _, to)) in parts.iter().zip(&kept) {
                let from = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(from),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: part },
                };
                let to = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(to),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *place },
                };
                l.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            }
            l.ResourceBarrier(&all(true));
        });
        let mut picture = Vec::new();
        for (place, row, bytes, from) in &kept {
            let mut at = std::ptr::null_mut();
            unsafe {
                from.Map(0, None, Some(&mut at)).expect("mapped");
                let all = std::slice::from_raw_parts(at.cast::<u8>(), *bytes);
                all.chunks(place.Footprint.RowPitch as usize).for_each(|line| picture.extend_from_slice(&line[..*row]));
                from.Unmap(0, None);
            }
        }
        picture
    }

    fn seen(&self) -> String {
        let mut said = String::new();
        let all = f64::from(SIZE[0] * SIZE[1]);
        for (side, order) in [64, 8].into_iter().flat_map(|side| [0, 1, 2].map(|order| (side, order))) {
            said += &format!("{SHEETS} sheets of leaves {side} pixels wide, half of them holes, {}\n", ORDERS[order as usize]);
            let today = self.picture(Asked { side, order, way: Way::AsTheTitle });
            for (way, name) in WAYS {
                let asked = Asked { side, order, way };
                let same = self.picture(asked) == today;
                assert!(same, "another picture: {side} pixels, {}, {name}", ORDERS[order as usize]);
                self.bench.warm();
                let ms = self.ms(asked);
                let made = self.made(asked);
                assert!(made[0].kept as f64 > 0.9 * all, "an empty picture: {made:?}");
                let passes: Vec<String> = made
                    .iter()
                    .map(|made| format!("{:.2} run, {:.2} kept", made.pixels as f64 / all, made.kept as f64 / all))
                    .collect();
                said += &format!("  {ms:8.3} ms  {name}; pixel programs, in pictures: {}\n", passes.join(", then "));
            }
        }
        said
    }
}

#[test]
#[ignore = "leaves drawn in one pass or two on the software card, run alone with --ignored --nocapture"]
fn leaves_drawn_in_one_pass_or_two_make_the_same_picture_on_the_software_card() {
    let _alone = crate::host::software_device_alone();
    let (bench, messages) = checked();
    let seen = Leaves::new(&bench).seen();
    println!("{seen}");
    let errors = errors(&messages);
    assert!(errors.is_empty(), "{} errors: {:#?}", errors.len(), &errors[..errors.len().min(8)]);
    assert_eq!(seen.lines().count(), 36, "{seen}");
}

#[test]
#[ignore = "times the card for a few seconds, run alone with --ignored --nocapture"]
fn what_hidden_leaves_cost_the_card() {
    let bench = Bench::new(device(Some(chosen())), Size { items: 16, lists: 4, runs: 9, warm: Duration::from_millis(50) });
    let seen = Leaves::new(&bench).seen();
    let card = crate::diag::card_time::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("{}\n{seen}", card_of(&bench.device));
    println!("right after: {}", card.as_deref().unwrap_or("the card's frequencies were not read"));
}
