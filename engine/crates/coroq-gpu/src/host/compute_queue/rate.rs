// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::deferred_record::Command;
use super::*;
use std::panic::Location;
use std::sync::atomic::AtomicU32;

#[derive(Default)]
pub(super) struct HostRate(AtomicU32);

impl HostRate {
    pub(super) fn forget(&self) {
        self.0.store(0, Ordering::Relaxed);
    }
}

impl<T> Recording<T> {
    #[inline]
    #[track_caller]
    pub(crate) fn shading_rate(&self, rate: u32) {
        if self.rate.0.load(Ordering::Relaxed) != rate {
            self.rate_becomes(rate);
        }
    }

    #[track_caller]
    fn rate_becomes(&self, rate: u32) {
        self.rate.0.store(rate, Ordering::Relaxed);
        self.spend(crate::host::arc::commands::STATE);
        if !self.capture_wide(|_| Command::ShadingRate(rate)) {
            let _kept = self.keep_contents();
            issue(self.seven(Location::caller()), rate);
        }
    }
}

pub(super) fn issue(list: &ID3D12GraphicsCommandList7, rate: u32) {
    #[cfg(test)]
    tests::ISSUED.with_borrow_mut(|issued| issued.push(rate));
    unsafe { list.RSSetShadingRate(D3D12_SHADING_RATE(rate as i32), None) };
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Graphics::Dxgi::*;

    thread_local! {
        pub(super) static ISSUED: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    const SIDE: u32 = 64;
    const SHADERS: &str = "
        RWByteAddressBuffer runs : register(u0);
        float4 corner(uint id : SV_VertexID) : SV_Position { return float4(id == 1 ? 1 : -1, id == 2 ? -1 : 1, 0, 1); }
        float4 pixel(uniform uint at) { runs.InterlockedAdd(at, 1); return 1; }
        float4 first() : SV_Target { return pixel(0); }
        float4 second() : SV_Target { return pixel(4); }
        float4 third() : SV_Target { return pixel(8); }";

    pub(in crate::host::compute_queue) fn device() -> ID3D12Device {
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("WARP device");
            device.expect("WARP device")
        }
    }

    pub(in crate::host::compute_queue) struct Lists {
        allocator: ID3D12CommandAllocator,
        pub(in crate::host::compute_queue) list: Recording<ID3D12GraphicsCommandList>,
        list7: Recording<ID3D12GraphicsCommandList7>,
    }

    pub(in crate::host::compute_queue) fn lists(device: &ID3D12Device, deferred: bool) -> Lists {
        unsafe {
            let allocator: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("allocator");
            let native: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("list");
            let extended = native.cast::<ID3D12GraphicsCommandList7>().expect("list 7");
            let (list, list7) = Recording::with_deferred(native, extended, None, deferred);
            list.begin(false);
            Lists { allocator, list, list7 }
        }
    }

    #[test]
    fn a_coarse_rate_lasts_until_something_else_than_the_title_records() {
        let _alone = crate::host::software_device_alone();
        let device = device();
        for deferred in [false, true] {
            ISSUED.take();
            let l = lists(&device, deferred);
            l.list.shading_rate(0);
            l.list.shading_rate(5);
            l.list.shading_rate(5);
            let _own: &ID3D12GraphicsCommandList7 = &l.list7;
            let _again: &ID3D12GraphicsCommandList = &l.list;
            l.list.shading_rate(5);
            drop(l.list.native_section());
            l.list.shading_rate(4);
            l.list.shading_rate(5);
            drop(l.list.external_section());
            l.list.shading_rate(5);
            l.list.structure_native();
            l.list.shading_rate(5);
            l.list.shading_rate(0);
            l.list.shading_rate(1);
            unsafe { l.list.lifecycle().Close() }.expect("closed");
            assert_eq!(ISSUED.take(), [5, 0, 5, 0, 4, 5, 0, 5, 0, 5, 0, 1], "deferred {deferred}");
            l.list.clear();
            unsafe { l.list.lifecycle().Reset(&l.allocator, None) }.expect("open again");
            l.list.begin(false);
            l.list.shading_rate(0);
            unsafe { l.list.lifecycle().Close() }.expect("closed again");
            assert_eq!(ISSUED.take(), [0u32; 0], "deferred {deferred}: a list starts at one pixel a run");
        }
    }

    fn buffer(device: &ID3D12Device, heap: D3D12_HEAP_TYPE, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 256,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: flags,
            ..Default::default()
        };
        made(device, heap, &desc, state)
    }

    fn made(device: &ID3D12Device, heap: D3D12_HEAP_TYPE, desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let mut resource: Option<ID3D12Resource> = None;
        let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
        unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut resource) }.expect("resource");
        resource.expect("resource")
    }

    #[test]
    fn a_draw_runs_its_shader_once_for_the_pixels_of_its_rate() {
        let _alone = crate::host::software_device_alone();
        let device = device();
        let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS6::default();
        unsafe {
            device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS6, (&raw mut options).cast(), size_of_val(&options) as u32)
        }
        .expect("options");
        if options.VariableShadingRateTier == D3D12_VARIABLE_SHADING_RATE_TIER_NOT_SUPPORTED && crate::host::card_as::sheet().is_some() {
            return;
        }
        assert!(options.VariableShadingRateTier.0 >= D3D12_VARIABLE_SHADING_RATE_TIER_1.0);
        let root = crate::host::root_signature_from_params(
            &device,
            &[D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
                ..Default::default()
            }],
        )
        .expect("root signature");
        let compiled = |entry, target| crate::host::compile(SHADERS, entry, target).expect("compiled");
        let corner = compiled(windows::core::s!("corner"), windows::core::s!("vs_5_1"));
        let code = |code: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() };
        let pipelines = [windows::core::s!("first"), windows::core::s!("second"), windows::core::s!("third")].map(|entry| {
            let pixel = compiled(entry, windows::core::s!("ps_5_1"));
            let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: unsafe { std::mem::transmute_copy(&root) },
                VS: code(&corner),
                PS: code(&pixel),
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            desc.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
            desc.BlendState.RenderTarget[0].RenderTargetWriteMask = 15;
            unsafe { device.CreateGraphicsPipelineState::<ID3D12PipelineState>(&desc) }.expect("pipeline")
        });
        let runs = buffer(&device, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON);
        let read = buffer(&device, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        let picture = made(
            &device,
            D3D12_HEAP_TYPE_DEFAULT,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: u64::from(SIDE),
                Height: SIDE,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                ..Default::default()
            },
            D3D12_RESOURCE_STATE_RENDER_TARGET,
        );
        let l = lists(&device, true);
        unsafe {
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    NumDescriptors: 1,
                    ..Default::default()
                })
                .expect("heap");
            let view = views.GetCPUDescriptorHandleForHeapStart();
            device.CreateRenderTargetView(&picture, None, view);
            {
                let raw: &ID3D12GraphicsCommandList = &l.list;
                raw.SetGraphicsRootSignature(&root);
                raw.SetGraphicsRootUnorderedAccessView(0, runs.GetGPUVirtualAddress());
                raw.OMSetRenderTargets(1, Some(&view), false, None);
                let side = 2.0 * SIDE as f32;
                raw.RSSetViewports(&[D3D12_VIEWPORT { Width: side, Height: side, MaxDepth: 1.0, ..Default::default() }]);
                raw.RSSetScissorRects(&[RECT { left: 0, top: 0, right: SIDE as i32, bottom: SIDE as i32 }]);
                raw.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            }
            for (pipeline, rate) in pipelines.iter().zip([Some(5), None, Some(4)]) {
                l.list.SetPipelineState(pipeline);
                match rate {
                    Some(rate) => {
                        l.list.shading_rate(rate);
                        l.list.draw(3, 1, 0, 0);
                    }
                    None => l.list.DrawInstanced(3, 1, 0, 0),
                }
            }
            l.list.ResourceBarrier(&[crate::host::transition(&runs, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            l.list.CopyBufferRegion(&read, 0, &runs, 0, 12);
            l.list.lifecycle().Close().expect("closed");
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("queue");
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
            queue.ExecuteCommandLists(&[Some(l.list.lifecycle().cast().expect("a list"))]);
            queue.Signal(&fence, 1).expect("signal");
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).expect("done");
            let mut at = std::ptr::null_mut();
            read.Map(0, None, Some(&mut at)).expect("mapped");
            let counted = std::slice::from_raw_parts(at.cast::<u32>(), 3).to_vec();
            read.Unmap(0, None);
            assert_eq!(counted, [SIDE * SIDE / 4, SIDE * SIDE, SIDE * SIDE / 2], "2x2, our own draw after it, 2x1");
        }
    }
}
