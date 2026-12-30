// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::File;
use std::io::BufReader;
use std::mem::ManuallyDrop;
use std::sync::Mutex;

use coroq_shader::emit::emulated as forms;
use coroq_shader::emit::emulated::drawable::{self, Ahead, Corners, Drawable, Lists, Written};
use coroq_shader::emit::emulated::samples::{Meshes, Pixels, TRIANGLES};
use coroq_shader::emit::key;
use coroq_shader::HwStage;
use windows::Win32::Foundation::{HANDLE, RECT};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

use super::super::{Form, HostPipeline, Lacks, MADE, lock, pipeline_without};
use super::title::{PROGRAMS, Programs, as_the_card_asked_for, seeds_asked_for, slice_asked_for};
use super::{Asked, Geometry, derived, install_the_card, reason, shader};

const ADAPTER: &str = "COROQ_TEST_ADAPTER";
const SIDE: u32 = 128;
const PIXEL: u32 = 16;
const PLANE: u64 = (SIDE * SIDE * PIXEL) as u64;
const TARGETS: usize = 8;
const WARP: &str = "warp";
const WAYS: [(Corners, &str); 3] =
    [(Corners::Alike, "corners alike"), (Corners::Apart, "corners apart"), (Corners::InDepth, "corners in depth")];
const ROUNDED: f32 = 1.0 / 256.0;
const GROUPS: u32 = 8;
const STACK: usize = 64 << 20;

fn in_software() -> bool {
    std::env::var(ADAPTER).map_or(true, |asked| asked == WARP)
}

fn adapter() -> (IDXGIAdapter1, ID3D12Device, String) {
    let asked = std::env::var(ADAPTER).unwrap_or_else(|_| WARP.to_owned());
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let adapter: IDXGIAdapter1 = if asked == WARP {
            factory.EnumWarpAdapter().expect("WARP")
        } else {
            let (vendor, device) = asked.split_once(':').expect("vendor:device");
            let [vendor, device] = [vendor, device].map(|n| u32::from_str_radix(n, 16).expect("a number in base 16"));
            (0..)
                .map_while(|n| factory.EnumAdapters1(n).ok())
                .find(|a| a.GetDesc1().is_ok_and(|d| (d.VendorId, d.DeviceId) == (vendor, device)))
                .expect("the card asked for")
        };
        let desc = adapter.GetDesc1().expect("its name");
        let name = String::from_utf16_lossy(&desc.Description).trim_end_matches('\0').to_owned();
        if std::env::var("COROQ_D3D12_DRED").as_deref() == Ok("1") {
            crate::host::keep_a_trail();
        }
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device");
        (adapter, device.expect("a device"), name)
    }
}

struct Board<'a> {
    warp: bool,
    device: &'a ID3D12Device,
    queue: ID3D12CommandQueue,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    fence: ID3D12Fence,
    sent: u64,
    root: ID3D12RootSignature,
    targets: Vec<ID3D12Resource>,
    depth: ID3D12Resource,
    views: [ID3D12DescriptorHeap; 2],
    step: usize,
    read: ID3D12Resource,
}

enum Drawn<'a> {
    Triangles(&'a ID3D12PipelineState),
    Groups(&'a HostPipeline),
}

struct Picture {
    targets: Vec<(Written, Vec<u32>)>,
    depth: Vec<u32>,
}

fn format(written: Written) -> DXGI_FORMAT {
    match written {
        Written::Floats => DXGI_FORMAT_R32G32B32A32_FLOAT,
        Written::Words => DXGI_FORMAT_R32G32B32A32_UINT,
        Written::Numbers => DXGI_FORMAT_R32G32B32A32_SINT,
    }
}

fn code(dxil: &[u8]) -> D3D12_SHADER_BYTECODE {
    D3D12_SHADER_BYTECODE { pShaderBytecode: dxil.as_ptr().cast(), BytecodeLength: dxil.len() }
}

fn barrier(of: &ID3D12Resource, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    crate::host::transition(of, from, to)
}

impl<'a> Board<'a> {
    fn new(device: &'a ID3D12Device) -> Self {
        let made = |desc: &D3D12_RESOURCE_DESC, heap, state| unsafe {
            let mut made: Option<ID3D12Resource> = None;
            let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made).expect("a resource");
            made.expect("a resource")
        };
        let plane = |format, flags| D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: SIDE.into(),
            Height: SIDE,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: flags,
            ..Default::default()
        };
        let bytes = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: PLANE * (TARGETS as u64 + 1),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let colour = plane(DXGI_FORMAT_R32G32B32A32_TYPELESS, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
        let depth = plane(DXGI_FORMAT_D32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL);
        unsafe {
            let views = [(D3D12_DESCRIPTOR_HEAP_TYPE_RTV, TARGETS as u32), (D3D12_DESCRIPTOR_HEAP_TYPE_DSV, 1)].map(|(kind, many)| {
                let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: many, ..Default::default() };
                device.CreateDescriptorHeap::<ID3D12DescriptorHeap>(&desc).expect("a heap")
            });
            let depth = made(&depth, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_DEPTH_WRITE);
            device.CreateDepthStencilView(&depth, None, views[1].GetCPUDescriptorHandleForHeapStart());
            let mut blob = None;
            D3D12SerializeRootSignature(&D3D12_ROOT_SIGNATURE_DESC::default(), D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)
                .expect("an empty root signature");
            let blob: ID3DBlob = blob.expect("an empty root signature");
            let blob = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let allocator: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("a list");
            list.Close().expect("closed");
            Board {
                warp: in_software(),
                device,
                queue: device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue"),
                allocator,
                list,
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence"),
                sent: 0,
                root: device.CreateRootSignature(0, blob).expect("a root signature"),
                targets: (0..TARGETS)
                    .map(|_| made(&colour, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_RENDER_TARGET))
                    .collect(),
                depth,
                views,
                step: device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize,
                read: made(&bytes, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST),
            }
        }
    }

    fn pipeline(&self, ahead: &Ahead, pixel: &Drawable) -> Result<ID3D12PipelineState, String> {
        let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&self.root) },
            VS: code(&ahead.vertex.dxil),
            GS: ahead.geometry.as_deref().map_or_else(Default::default, code),
            PS: code(&pixel.dxil),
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
                DepthFunc: D3D12_COMPARISON_FUNC_ALWAYS,
                ..Default::default()
            },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            DSVFormat: DXGI_FORMAT_D32_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        for target in &mut desc.BlendState.RenderTarget {
            target.RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
        }
        for &(row, written) in &pixel.targets {
            desc.RTVFormats[row as usize] = format(written);
            desc.NumRenderTargets = desc.NumRenderTargets.max(row + 1);
        }
        unsafe { self.device.CreateGraphicsPipelineState(&desc) }.map_err(|e| format!("{:#010x}", e.code().0))
    }

    fn drawn(&mut self, drawn: Drawn, pixel: &Drawable) -> Result<Picture, String> {
        let (pipeline, root) = match &drawn {
            Drawn::Triangles(pipeline) => (*pipeline, &self.root),
            Drawn::Groups(p) => (&p.pso, &p.root),
        };
        let views = unsafe { self.views.each_ref().map(|heap| heap.GetCPUDescriptorHandleForHeapStart()) };
        let view = |row: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: views[0].ptr + row as usize * self.step };
        let many = pixel.targets.iter().map(|t| t.0 + 1).max().unwrap_or(0);
        let used: Vec<&ID3D12Resource> = pixel.targets.iter().map(|&(row, _)| &self.targets[row as usize]).collect();
        let list = &self.list;
        unsafe {
            self.allocator.Reset().expect("an allocator");
            list.Reset(&self.allocator, pipeline).expect("a list");
            for row in 0..many {
                let written = pixel.targets.iter().find(|t| t.0 == row).map_or(Written::Floats, |t| t.1);
                let desc = D3D12_RENDER_TARGET_VIEW_DESC {
                    Format: format(written),
                    ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                };
                self.device.CreateRenderTargetView(&self.targets[row as usize], Some(&desc), view(row));
                list.ClearRenderTargetView(view(row), &[0.0; 4], None);
            }
            list.ClearDepthStencilView(views[1], D3D12_CLEAR_FLAG_DEPTH, 1.0, 0, None);
            list.OMSetRenderTargets(many, (many > 0).then_some(&raw const views[0]), true, Some(&views[1]));
            list.RSSetViewports(&[D3D12_VIEWPORT { Width: SIDE as f32, Height: SIDE as f32, MaxDepth: 1.0, ..Default::default() }]);
            list.RSSetScissorRects(&[RECT { left: 0, top: 0, right: SIDE as i32, bottom: SIDE as i32 }]);
            list.SetGraphicsRootSignature(root);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            match drawn {
                Drawn::Triangles(_) => list.DrawInstanced(3 * TRIANGLES, 1, 0, 0),
                Drawn::Groups(HostPipeline { emulated: Some(corners), .. }) => list.DrawInstanced(*corners, GROUPS, 0, 0),
                Drawn::Groups(_) => list.cast::<ID3D12GraphicsCommandList6>().expect("mesh shaders").DispatchMesh(GROUPS, 1, 1),
            }
            let swaps = |back: bool| -> Vec<D3D12_RESOURCE_BARRIER> {
                let of = |used: &ID3D12Resource, state| {
                    let (from, to) = if back { (D3D12_RESOURCE_STATE_COPY_SOURCE, state) } else { (state, D3D12_RESOURCE_STATE_COPY_SOURCE) };
                    barrier(used, from, to)
                };
                let colours = used.iter().map(|&t| of(t, D3D12_RESOURCE_STATE_RENDER_TARGET));
                colours.chain([of(&self.depth, D3D12_RESOURCE_STATE_DEPTH_WRITE)]).collect()
            };
            list.ResourceBarrier(&swaps(false));
            let all = used.iter().map(|&t| (t, DXGI_FORMAT_R32G32B32A32_TYPELESS, PIXEL)).chain([(&self.depth, DXGI_FORMAT_R32_FLOAT, 4)]);
            for (n, (from, format, pixel)) in all.enumerate() {
                self.copied(from, format, pixel, n as u64 * PLANE);
            }
            list.ResourceBarrier(&swaps(true));
            list.Close().map_err(|e| e.message())?;
            self.queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            self.sent += 1;
            self.queue.Signal(&self.fence, self.sent).expect("signal");
            self.fence.SetEventOnCompletion(self.sent, HANDLE::default()).expect("done");
            self.device.GetDeviceRemovedReason().map_err(|e| format!("the card was lost: {}", e.message()))?;
        }
        let words = |at: usize, many: usize| unsafe {
            let mut map = std::ptr::null_mut();
            self.read.Map(0, None, Some(&mut map)).expect("mapped");
            let words = std::slice::from_raw_parts(map.cast::<u8>().add(at * PLANE as usize).cast::<u32>(), many).to_vec();
            self.read.Unmap(0, None);
            words
        };
        let pixels = (SIDE * SIDE) as usize;
        Ok(Picture {
            targets: pixel.targets.iter().enumerate().map(|(n, &(_, written))| (written, words(n, 4 * pixels))).collect(),
            depth: words(used.len(), pixels),
        })
    }

    unsafe fn copied(&self, from: &ID3D12Resource, format: DXGI_FORMAT, pixel: u32, at: u64) {
        let place = |of: &ID3D12Resource, kind, anonymous| D3D12_TEXTURE_COPY_LOCATION {
            pResource: ManuallyDrop::new(unsafe { std::mem::transmute_copy(of) }),
            Type: kind,
            Anonymous: anonymous,
        };
        let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
            Offset: at,
            Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: SIDE, Height: SIDE, Depth: 1, RowPitch: SIDE * pixel },
        };
        let from = place(from, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 });
        let to = place(
            &self.read,
            D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
        );
        unsafe { self.list.CopyTextureRegion(&to, 0, 0, 0, &from, None) };
    }
}

#[derive(Clone, Copy)]
struct Seen {
    pixel: usize,
    target: usize,
    values: [[u32; 4]; 2],
}

#[derive(Default, Clone, Copy)]
struct Unlike {
    kept: usize,
    thrown: usize,
    values: usize,
    furthest: f32,
    first: Option<Seen>,
}

impl Unlike {
    fn add(&mut self, other: Unlike) {
        self.kept += other.kept;
        self.thrown += other.thrown;
        self.values += other.values;
        self.furthest = self.furthest.max(other.furthest);
        self.first = self.first.or(other.first);
    }

    fn apart(&self) -> usize {
        self.thrown + self.values
    }

    fn text(&self) -> String {
        let first = self.first.map_or(String::new(), |Seen { pixel, target, values: [a, b] }| {
            if target == TARGETS { format!(", first at {pixel}") } else { format!(", first at {pixel}, target {target}: {a:08x?} {b:08x?}") }
        });
        format!("{} kept, {} thrown by one, {} unlike by {:e} at most{first}", self.kept, self.thrown, self.values, self.furthest)
    }
}

fn distance(written: Written, a: u32, b: u32) -> f32 {
    if a == b {
        return 0.0;
    }
    if written != Written::Floats {
        return f32::INFINITY;
    }
    let [a, b] = [a, b].map(f32::from_bits);
    match (a - b).abs() / (1.0 + a.abs().max(b.abs())) {
        apart if apart.is_nan() && a.is_nan() != b.is_nan() => f32::INFINITY,
        apart if apart.is_nan() => 0.0,
        apart => apart,
    }
}

fn unlike(a: &Picture, b: &Picture, apart: f32) -> Unlike {
    let mut out = Unlike::default();
    let far = 1.0f32.to_bits();
    for pixel in 0..a.depth.len() {
        let kept = [a, b].map(|p| p.depth[pixel] != far);
        out.kept += usize::from(kept[0]);
        if kept[0] != kept[1] {
            out.thrown += 1;
            out.first.get_or_insert(Seen { pixel, target: TARGETS, values: [[0; 4]; 2] });
            continue;
        }
        let mut furthest = 0.0f32;
        for (target, ((written, a), (_, b))) in a.targets.iter().zip(&b.targets).enumerate() {
            let values = [a, b].map(|of| [0, 1, 2, 3].map(|col| of[4 * pixel + col]));
            let own = (0..4).map(|col| distance(*written, values[0][col], values[1][col])).fold(0.0, f32::max);
            if own > apart {
                out.first.get_or_insert(Seen { pixel, target, values });
            }
            furthest = furthest.max(own);
        }
        out.values += usize::from(furthest > apart);
        out.furthest = out.furthest.max(furthest);
    }
    out
}

#[derive(Default)]
struct Sums {
    programs: usize,
    failed: usize,
    unlike: usize,
    empty: usize,
    ways: [Unlike; 3],
}

#[test]
#[ignore = "draws the pixel programs of the file named by COROQ_TEST_PROGRAMS, with and without the card's weights"]
fn every_pixel_program_of_a_file_draws_alike_without_the_cards_weights() {
    let file = File::open(std::env::var_os(PROGRAMS).expect(PROGRAMS)).expect("the programs");
    let (_adapter, device, name) = adapter();
    println!("drawn by {name}");
    let programs = Mutex::new(Programs { file: BufReader::new(file), next: 0, slice: slice_asked_for() });
    let seeds = seeds_asked_for();
    let sums = Mutex::new(Sums::default());
    let one = || {
        as_the_card_asked_for();
        let mut board = Board::new(&device);
        loop {
            let Some(container) = programs.lock().expect("the programs").next() else { return };
            let name = crate::pipeline::containers::short_hash(blake3::hash(&container)).to_string();
            let said = compared(&mut board, &container, seeds);
            crate::host::stop_if_lost(&device, &format!("{name}\t{:?}", said.as_ref().err()));
            let mut sums = sums.lock().expect("sums");
            match said {
                Ok(None) => {}
                Ok(Some((corners, ways))) => {
                    sums.programs += 1;
                    let wrong = ways.iter().zip(WAYS).any(|(u, (way, _))| way != Corners::InDepth && u.apart() > 0);
                    let empty = ways.iter().any(|u| u.kept == 0);
                    sums.unlike += usize::from(wrong);
                    sums.empty += usize::from(empty);
                    let said = if wrong { "UNLIKE" } else if empty { "blank" } else { "same" };
                    println!("{name}\t{said}\t{}{}", if corners { "corners" } else { "none" }, told(&ways));
                    ways.into_iter().zip(&mut sums.ways).for_each(|(own, all)| all.add(own));
                }
                Err(why) => {
                    sums.failed += 1;
                    println!("{name}\tFAILED\t{}", why.replace('\n', " | "));
                }
            }
        }
    };
    on_threads(threads_asked_for(), one);
    let Sums { programs, failed, unlike, empty, ways } = sums.into_inner().expect("sums");
    println!("{programs} programs drawn, {unlike} of them unlike, {empty} without a pixel one way, {failed} not drawn{}", told(&ways));
    assert_ne!(programs, 0);
    assert_eq!(unlike, 0);
}

#[test]
#[ignore = "draws the pixel programs of the file named by COROQ_TEST_PROGRAMS that go through lists, helper pixels waiting or not"]
fn every_pixel_program_with_lists_draws_alike_when_its_helper_pixels_do_not_wait() {
    let file = File::open(std::env::var_os(PROGRAMS).expect(PROGRAMS)).expect("the programs");
    let (_adapter, device, name) = adapter();
    println!("drawn by {name}");
    let programs = Mutex::new(Programs { file: BufReader::new(file), next: 0, slice: slice_asked_for() });
    let seeds = seeds_asked_for();
    let sums = Mutex::new([0usize; 4]);
    let one = || {
        as_the_card_asked_for();
        let mut board = Board::new(&device);
        loop {
            let Some(container) = programs.lock().expect("the programs").next() else { return };
            if key::translation_stage(&container) != Some(HwStage::Ps) || drawable::has_lists(&container) != Ok(true) {
                continue;
            }
            let name = crate::pipeline::containers::short_hash(blake3::hash(&container));
            let said = drawn_with_lists(&mut board, &container, seeds);
            crate::host::stop_if_lost(&device, &format!("{name}\t{:?}", said.as_ref().err()));
            let kind = match &said {
                Ok([waiting, _]) if waiting.apart() > 0 => 1,
                Ok([_, cut]) if cut.apart() == 0 => 2,
                Ok(_) => 0,
                Err(_) => 3,
            };
            sums.lock().expect("sums")[kind] += 1;
            let said = said.map_or_else(
                |why| why.replace('\n', " | "),
                |[waiting, cut]| format!("helper pixels waiting: {}\tlists cut short: {}", waiting.text(), cut.text()),
            );
            println!("{name}\t{}\t{said}", ["same", "UNLIKE", "LISTS NOT SEEN", "FAILED"][kind]);
        }
    };
    on_threads(if in_software() { 1 } else { threads_asked_for() }, one);
    let [same, apart, unseen, failed] = sums.into_inner().expect("sums");
    println!("programs with lists: {same} alike, {apart} unlike, {unseen} whose lists do not show, {failed} not drawn");
    assert_ne!(same, 0);
    assert_eq!([apart, unseen, failed], [0; 3]);
}

fn drawn_with_lists(board: &mut Board, container: &[u8], seeds: u32) -> Result<[Unlike; 2], String> {
    let mut sums = [Unlike::default(); 2];
    for seed in 0..seeds {
        let own = drawable::with_lists(container, Lists::OfEachPixel, seed)?;
        if !own.ends && !board.warp {
            return Err("a loop that nothing of ours ends: for WARP alone".to_owned());
        }
        let mut drawn = |pixel: &Drawable| {
            let ahead = drawable::ahead_of(&own, pixel, seed, Corners::Apart)?;
            let pipeline = board.pipeline(&ahead, pixel).map_err(|e| format!("no pipeline: {e}"))?;
            board.drawn(Drawn::Triangles(&pipeline), pixel)
        };
        let picture = drawn(&own)?;
        for (lists, sum) in [Lists::WaitedFor, Lists::CutShort].into_iter().zip(&mut sums) {
            let other = drawn(&drawable::with_lists(container, lists, seed)?)?;
            sum.add(unlike(&picture, &other, 0.0));
        }
    }
    Ok(sums)
}

fn told(ways: &[Unlike; 3]) -> String {
    ways.iter().zip(WAYS).map(|(u, (_, way))| format!("\t{way}: {}", u.text())).collect()
}

fn threads_asked_for() -> usize {
    std::env::var("COROQ_TEST_THREADS").map_or(4, |n| n.parse().expect("a number of threads"))
}

fn on_threads(threads: usize, one: impl Fn() + Sync) {
    std::thread::scope(|scope| {
        for _ in 0..threads {
            std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, &one).expect("a thread");
        }
    });
}

fn compared(board: &mut Board, container: &[u8], seeds: u32) -> Result<Option<(bool, [Unlike; 3])>, String> {
    let mut ways = [Unlike::default(); 3];
    let mut corners = false;
    for seed in 0..seeds {
        let native = drawable::pixel(container, false, seed)?;
        if !forms::reads_barycentrics(&native.dxil) {
            return Ok(None);
        }
        let without = drawable::pixel(container, true, seed)?;
        if native.targets != without.targets {
            return Err("other targets".to_owned());
        }
        if !native.ends && !board.warp {
            return Err("a loop that nothing of ours ends: for WARP alone".to_owned());
        }
        corners |= forms::wants_corners(&without.dxil);
        for ((way, _), sum) in WAYS.into_iter().zip(&mut ways) {
            let most = if board.warp && way != Corners::InDepth { 0.0 } else { ROUNDED };
            let mut drawn = Vec::new();
            for (pixel, which) in [(&native, "with its weights"), (&without, "without them")] {
                let ahead = drawable::ahead_of(&native, pixel, seed, way)?;
                let pipeline = board.pipeline(&ahead, pixel).map_err(|e| format!("no pipeline: {e}"))?;
                drawn.push(board.drawn(Drawn::Triangles(&pipeline), pixel).map_err(|e| format!("{which}, {e}"))?);
            }
            sum.add(unlike(&drawn[0], &drawn[1], most));
        }
    }
    Ok(Some((corners, ways)))
}

pub(super) const FULL: Meshes = Meshes {
    threads: 128,
    vertices: 128,
    primitives: 128,
    counted: false,
    clipped: false,
    of_primitives: false,
    first_lane: false,
    cut_short: false,
    quads: false,
    shared: false,
    voted: false,
    in_parts: false,
};

fn drawn_as_vertices(board: &mut Board, container: &[u8]) -> Result<Unlike, String> {
    let own = drawable::mesh(container, false)?;
    let vertices = drawable::mesh(container, true)?;
    let after = drawable::after(&own)?;
    let primitives = forms::groups(container).map_err(|e| e.to_string())?.primitives;
    let ms = shader("mesh", blake3::hash(container).to_hex().to_string(), own);
    let shaders = [ms.clone(), shader("pixel", "after".to_owned(), after)];
    derived(&ms, Form::Corner, 3 * primitives, || vertices);
    let g = Asked { geometry: Geometry::Groups(FULL), pixel: Pixels::Bits }.state();
    let made = [
        HostPipeline::of_stages(&shaders, Some(&g), false),
        pipeline_without(Lacks { meshes: true, weights: false }, &shaders, &g, false).expect("a form of its own"),
    ];
    if let Some(made) = lock(&MADE).as_mut() {
        made.remove(&(ms.hash.clone(), None, Form::Corner));
    }
    let [own, vertices] = made.map(|made| made.map_err(reason));
    let words = Drawable { dxil: Vec::new(), targets: vec![(0, Written::Words)], depth: false, ends: true };
    let own = board.drawn(Drawn::Groups(&own?), &words).map_err(|e| format!("as it is, {e}"))?;
    let vertices = board.drawn(Drawn::Groups(&vertices?), &words).map_err(|e| format!("as vertices, {e}"))?;
    Ok(unlike(&own, &vertices, 0.0))
}

#[test]
#[ignore = "draws the mesh programs of the file named by COROQ_TEST_PROGRAMS, as they are and as vertices"]
fn every_mesh_program_of_a_file_draws_alike_as_vertices() {
    let file = File::open(std::env::var_os(PROGRAMS).expect(PROGRAMS)).expect("the programs");
    install_the_card();
    println!("drawn by {}", crate::host::adapter_name().expect("a card"));
    let device = &crate::host::host().expect("a device").device;
    let programs = Mutex::new(Programs { file: BufReader::new(file), next: 0, slice: slice_asked_for() });
    let sums = Mutex::new(([0usize; 4], Unlike::default()));
    let one = || {
        let mut board = Board::new(device);
        loop {
            let Some(container) = programs.lock().expect("the programs").next() else { return };
            if key::translation_stage(&container) != Some(HwStage::Ms) {
                continue;
            }
            let name = crate::pipeline::containers::short_hash(blake3::hash(&container));
            let said = drawn_as_vertices(&mut board, &container);
            crate::host::stop_if_lost(device, &format!("{name}\t{:?}", said.as_ref().err()));
            let (programs, all) = &mut *sums.lock().expect("sums");
            match said {
                Ok(u) => {
                    let kind = if u.apart() > 0 { 1 } else if u.kept == 0 { 2 } else { 0 };
                    programs[kind] += 1;
                    all.add(u);
                    println!("{name}\t{}\t{}", ["same", "UNLIKE", "blank"][kind], u.text());
                }
                Err(why) => {
                    programs[3] += 1;
                    println!("{name}\tNOT DRAWN\t{}", why.replace('\n', " | "));
                }
            }
        }
    };
    on_threads(threads_asked_for(), one);
    let ([same, apart, blank, not_drawn], all) = sums.into_inner().expect("sums");
    println!(
        "mesh programs drawn both ways: {same} alike, {apart} unlike, {blank} without a pixel, {not_drawn} not drawn; {}",
        all.text()
    );
    assert_ne!(same, 0);
    assert_eq!(apart, 0);
}
