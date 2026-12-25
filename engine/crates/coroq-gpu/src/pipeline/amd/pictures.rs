// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::validator::Validator;
use coroq_shader::emit::{self, HostShader};
use coroq_shader::native::StageIo;
use coroq_shader::{Container, FourCC, HwStage, NativeProgram, RootParam, UsedResource, io, ir, resource, structure};
use windows::Win32::Foundation::{HANDLE, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL_12_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

pub(in crate::pipeline) const SIDE: u32 = 32;
pub(in crate::pipeline) const CLEARED: f32 = -2.0;
pub(in crate::pipeline) const BEFORE: u8 = 0x12;
pub(in crate::pipeline) const WRITTEN: u8 = 0x35;

const CORNER: [u32; 18] = [
    0x3402_0081, 0x3602_0282, 0x3604_0082, 0x7E02_0B01, 0x7E04_0B02, 0x1002_02F4, 0x0602_02F3, 0x1004_04F5, 0x0604_04F2,
    0x1006_02FF, 0x3E00_0000, 0x5606_04FF, 0x3D80_0000, 0x0606_06F0, 0x7E08_02F2, 0xF800_08CF, 0x0403_0201, 0xBF81_0000,
];

pub(in crate::pipeline) fn part(elements: &[(&str, u32, u32, u8)]) -> Vec<u8> {
    let mut out: Vec<u8> = [elements.len() as u32, 8].iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut name = 8 + 32 * elements.len() as u32;
    for (row, &(text, index, system, mask)) in elements.iter().enumerate() {
        for word in [0, name, index, system, 3, row as u32, u32::from(mask), 0] {
            out.extend(word.to_le_bytes());
        }
        name += text.len() as u32 + 1;
    }
    for (text, ..) in elements {
        out.extend(text.bytes().chain([0]));
    }
    out
}

pub(in crate::pipeline) fn container(parts: [(FourCC, Vec<u8>); 2]) -> Vec<u8> {
    let mut body = Vec::new();
    let mut offsets = Vec::new();
    for (name, data) in &parts {
        offsets.push(40 + body.len() as u32);
        body.extend(name.0);
        body.extend((data.len() as u32).to_le_bytes());
        body.extend(data);
    }
    let mut out = b"DXBC".to_vec();
    out.extend([0; 16]);
    for word in [1, 40 + body.len() as u32, 2].into_iter().chain(offsets) {
        out.extend(word.to_le_bytes());
    }
    out.extend(body);
    out
}

pub(in crate::pipeline) type Resources = (Vec<RootParam>, Vec<UsedResource>);

pub(in crate::pipeline) fn made(stage: HwStage, io: StageIo, code: &[u32], inputs: Vec<u8>, outputs: Vec<u8>, leave: bool) -> HostShader {
    made_with((Vec::new(), Vec::new()), stage, io, code, [inputs, outputs], leave)
}

pub(in crate::pipeline) fn made_with(
    (layout, used): Resources,
    stage: HwStage,
    io: StageIo,
    code: &[u32],
    [inputs, outputs]: [Vec<u8>; 2],
    leave: bool,
) -> HostShader {
    let native = NativeProgram {
        stage,
        wave64: true,
        vgprs: 8,
        layout,
        used,
        io,
        code: code.iter().flat_map(|w| w.to_le_bytes()).collect(),
    };
    let bytes = container([(FourCC::ISG1, inputs), (FourCC::OSG1, outputs)]);
    let c = Container::parse(&bytes).expect("a container");
    let make = || {
        let p = ir::build(&native.code, native.wave64, native.vgprs).expect("a program");
        let st = structure::structure(&p).expect("a structure");
        let res = resource::track(&p, &native.layout, native.stage, Some(&st)).expect("resources");
        let io = io::raise(&p, &native).expect("inputs and outputs");
        emit::emit(&c, &native, &p, &st, &io, &res).expect("a translation")
    };
    let shader = if leave { structure::without_live_quads(make) } else { make() };
    if let Ok(mut validator) = Validator::load(Validator::default_path().as_deref()) {
        validator.validate(&mut shader.dxil.clone()).expect("a valid module");
    }
    shader
}

pub(in crate::pipeline) struct Copied {
    read: ID3D12Resource,
    pitch: usize,
    row: usize,
}

pub(in crate::pipeline) struct Targets {
    pub(in crate::pipeline) pictures: [ID3D12Resource; 2],
    pub(in crate::pipeline) views: [D3D12_CPU_DESCRIPTOR_HANDLE; 2],
    _heap: ID3D12DescriptorHeap,
}

pub(in crate::pipeline) fn bytecode(s: &HostShader) -> D3D12_SHADER_BYTECODE {
    D3D12_SHADER_BYTECODE { pShaderBytecode: s.dxil.as_ptr().cast(), BytecodeLength: s.dxil.len() }
}

pub(in crate::pipeline) struct Pictures {
    pub(in crate::pipeline) device: ID3D12Device,
    root: ID3D12RootSignature,
    corner: HostShader,
}

impl Pictures {
    pub(in crate::pipeline) fn new() -> Self {
        let mut device: Option<ID3D12Device> = None;
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("a factory");
            let adapter = crate::host::adapter::of_the_tests(&factory);
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device");
        }
        let device = device.expect("a device");
        let root = crate::host::root_signature_from_params(&device, &[]).expect("a root signature");
        let io = StageIo::Vs { inputs: Vec::new(), outputs: Vec::new() };
        let corner = made(HwStage::Vs, io, &CORNER, part(&[]), part(&[("SV_Position", 0, 1, 15)]), false);
        Self { device, root, corner }
    }

    fn resource(&self, heap: D3D12_HEAP_TYPE, desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let mut made: Option<ID3D12Resource> = None;
        let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
        unsafe { self.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }.expect("memory");
        made.expect("a resource")
    }

    pub(in crate::pipeline) fn texture(&self, format: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(SIDE),
            Height: SIDE,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: flags,
            ..Default::default()
        };
        self.resource(D3D12_HEAP_TYPE_DEFAULT, &desc, state)
    }

    pub(in crate::pipeline) fn heap(&self, kind: D3D12_DESCRIPTOR_HEAP_TYPE, count: u32) -> (ID3D12DescriptorHeap, usize, usize) {
        let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: count, ..Default::default() };
        unsafe {
            let heap: ID3D12DescriptorHeap = self.device.CreateDescriptorHeap(&desc).expect("a heap");
            let (first, step) = (heap.GetCPUDescriptorHandleForHeapStart(), self.device.GetDescriptorHandleIncrementSize(kind));
            (heap, first.ptr, step as usize)
        }
    }

    pub(in crate::pipeline) fn pipeline(
        &self,
        root: &ID3D12RootSignature,
        pixel: &HostShader,
        state: D3D12_DEPTH_STENCIL_DESC,
    ) -> ID3D12PipelineState {
        let mut desc = self.described(pixel, state);
        desc.pRootSignature = unsafe { std::mem::transmute_copy(root) };
        unsafe { self.device.CreateGraphicsPipelineState(&desc) }.expect("a pipeline")
    }

    pub(in crate::pipeline) fn described(
        &self,
        pixel: &HostShader,
        state: D3D12_DEPTH_STENCIL_DESC,
    ) -> D3D12_GRAPHICS_PIPELINE_STATE_DESC {
        let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&self.root) },
            VS: bytecode(&self.corner),
            PS: bytecode(pixel),
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC {
                FillMode: D3D12_FILL_MODE_SOLID,
                CullMode: D3D12_CULL_MODE_NONE,
                DepthClipEnable: true.into(),
                ..Default::default()
            },
            DepthStencilState: state,
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 2,
            DSVFormat: DXGI_FORMAT_D32_FLOAT_S8X24_UINT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        for n in 0..2 {
            desc.RTVFormats[n] = DXGI_FORMAT_R32G32B32A32_FLOAT;
            desc.BlendState.RenderTarget[n].RenderTargetWriteMask = 15;
        }
        desc
    }

    pub(in crate::pipeline) fn list(&self, pipeline: &ID3D12PipelineState) -> (ID3D12CommandAllocator, ID3D12GraphicsCommandList) {
        unsafe {
            let allocator = self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
            let list = self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, pipeline).expect("a list");
            (allocator, list)
        }
    }

    pub(in crate::pipeline) fn whole(list: &ID3D12GraphicsCommandList, near: f32, far: f32) {
        let side = SIDE as f32;
        let view = D3D12_VIEWPORT { Width: side, Height: side, MinDepth: near, MaxDepth: far, ..Default::default() };
        unsafe {
            list.RSSetViewports(&[view]);
            list.RSSetScissorRects(&[RECT { left: 0, top: 0, right: SIDE as i32, bottom: SIDE as i32 }]);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        }
    }

    pub(in crate::pipeline) fn copied(
        &self,
        list: &ID3D12GraphicsCommandList,
        from: &ID3D12Resource,
        plane: u32,
        state: D3D12_RESOURCE_STATES,
    ) -> Copied {
        unsafe {
            let mut barrier = crate::host::transition(from, state, D3D12_RESOURCE_STATE_COPY_SOURCE);
            (*barrier.Anonymous.Transition).Subresource = plane;
            list.ResourceBarrier(&[barrier]);
            let mut layout = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
            let (mut row, mut bytes) = (0u64, 0u64);
            let desc = from.GetDesc();
            self.device.GetCopyableFootprints(&desc, plane, 1, 0, Some(&mut layout), None, Some(&mut row), Some(&mut bytes));
            let into = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: bytes,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            };
            let read = self.resource(D3D12_HEAP_TYPE_READBACK, &into, D3D12_RESOURCE_STATE_COPY_DEST);
            let source = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(from),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: plane },
            };
            let place = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&read),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: layout },
            };
            list.CopyTextureRegion(&place, 0, 0, 0, &source, None);
            Copied { read, pitch: layout.Footprint.RowPitch as usize, row: row as usize }
        }
    }

    pub(in crate::pipeline) fn finished<const N: usize>(&self, list: &ID3D12GraphicsCommandList, copies: [Copied; N]) -> [Vec<u32>; N] {
        unsafe {
            list.Close().expect("closed");
            let queue: ID3D12CommandQueue = self.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue");
            let fence: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            queue.ExecuteCommandLists(&[Some(windows::core::Interface::cast(list).expect("a list"))]);
            queue.Signal(&fence, 1).expect("a signal");
            fence.SetEventOnCompletion(1, HANDLE::default()).expect("done");
        }
        crate::host::adapter::stop_when_lost(&self.device);
        copies.map(|Copied { read, pitch, row }| {
            let mut at = std::ptr::null_mut();
            let bytes: Vec<u8> = unsafe {
                read.Map(0, None, Some(&mut at)).expect("mapped");
                let rows = (0..SIDE as usize).flat_map(|y| std::slice::from_raw_parts(at.cast::<u8>().add(y * pitch), row));
                let bytes = rows.copied().collect();
                read.Unmap(0, None);
                bytes
            };
            if row == SIDE as usize {
                bytes.into_iter().map(u32::from).collect()
            } else {
                bytes.chunks_exact(4).map(|w| u32::from_le_bytes(w.try_into().expect("4 bytes"))).collect()
            }
        })
    }

    pub(in crate::pipeline) fn targets(&self) -> Targets {
        let (format, target) = (DXGI_FORMAT_R32G32B32A32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
        let pictures = [(); 2].map(|()| self.texture(format, target, D3D12_RESOURCE_STATE_RENDER_TARGET));
        let (heap, first, step) = self.heap(D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 2);
        let views = [first, first + step].map(|ptr| D3D12_CPU_DESCRIPTOR_HANDLE { ptr });
        for (picture, &view) in pictures.iter().zip(&views) {
            unsafe { self.device.CreateRenderTargetView(picture, None, view) };
        }
        Targets { pictures, views, _heap: heap }
    }

    pub(in crate::pipeline) fn drawn(&self, pixel: &HostShader, state: D3D12_DEPTH_STENCIL_DESC, depth: f32) -> [Vec<u32>; 4] {
        self.drawn_with(&self.pipeline(&self.root, pixel, state), depth)
    }

    pub(in crate::pipeline) fn drawn_with(&self, pipeline: &ID3D12PipelineState, depth: f32) -> [Vec<u32>; 4] {
        let device = &self.device;
        let Targets { pictures: targets, views, .. } = &self.targets();
        unsafe {
            let colour = D3D12_RESOURCE_STATE_RENDER_TARGET;
            let written = D3D12_RESOURCE_STATE_DEPTH_WRITE;
            let surface = self.texture(DXGI_FORMAT_R32G8X24_TYPELESS, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, written);
            let (_depths, deep, _) = self.heap(D3D12_DESCRIPTOR_HEAP_TYPE_DSV, 1);
            let deep = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: deep };
            let view = D3D12_DEPTH_STENCIL_VIEW_DESC {
                Format: DXGI_FORMAT_D32_FLOAT_S8X24_UINT,
                ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            device.CreateDepthStencilView(&surface, Some(&view), deep);
            let (_allocator, list) = self.list(pipeline);
            for &view in views {
                list.ClearRenderTargetView(view, &[CLEARED; 4], None);
            }
            list.ClearDepthStencilView(deep, D3D12_CLEAR_FLAG_DEPTH | D3D12_CLEAR_FLAG_STENCIL, depth, BEFORE, None);
            list.SetGraphicsRootSignature(&self.root);
            list.OMSetRenderTargets(2, Some(views.as_ptr()), false, Some(&deep));
            list.OMSetStencilRef(u32::from(WRITTEN));
            Self::whole(&list, 0.0, 1.0);
            list.DrawInstanced(3, 1, 0, 0);
            let planes = [(&targets[0], 0, colour), (&targets[1], 0, colour), (&surface, 0, written), (&surface, 1, written)];
            let copies = planes.map(|(from, plane, state)| self.copied(&list, from, plane, state));
            self.finished(&list, copies)
        }
    }
}

pub(in crate::pipeline) fn state(depth: D3D12_COMPARISON_FUNC, fails: D3D12_STENCIL_OP) -> D3D12_DEPTH_STENCIL_DESC {
    let face = D3D12_DEPTH_STENCILOP_DESC {
        StencilFailOp: D3D12_STENCIL_OP_KEEP,
        StencilDepthFailOp: fails,
        StencilPassOp: D3D12_STENCIL_OP_REPLACE,
        StencilFunc: D3D12_COMPARISON_FUNC_ALWAYS,
    };
    D3D12_DEPTH_STENCIL_DESC {
        DepthEnable: true.into(),
        DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ALL,
        DepthFunc: depth,
        StencilEnable: true.into(),
        StencilReadMask: 0xFF,
        StencilWriteMask: 0xFF,
        FrontFace: face,
        BackFace: face,
    }
}
