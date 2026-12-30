// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::dlss::lighting::pass::{compute, typed_views};
use super::super::sharpen::supports_sample_and_store;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

pub(super) struct Pass {
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
}

pub(super) struct Held {
    _root: ID3D12RootSignature,
    _pipeline: ID3D12PipelineState,
    _heap: ID3D12DescriptorHeap,
    _textures: [ID3D12Resource; 2],
}

fn view(desc: D3D12_RESOURCE_DESC, [w, h]: [u32; 2]) -> Option<DXGI_FORMAT> {
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || desc.DepthOrArraySize != 1
        || desc.SampleDesc.Count != 1
        || w == 0
        || h == 0
        || u64::from(w) > desc.Width
        || h > desc.Height
    {
        return None;
    }
    Some(match desc.Format {
        DXGI_FORMAT_R16G16B16A16_FLOAT | DXGI_FORMAT_R16G16B16A16_TYPELESS => {
            DXGI_FORMAT_R16G16B16A16_FLOAT
        }
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_TYPELESS => DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_R10G10B10A2_UNORM | DXGI_FORMAT_R10G10B10A2_TYPELESS => {
            DXGI_FORMAT_R10G10B10A2_UNORM
        }
        DXGI_FORMAT_R11G11B10_FLOAT => DXGI_FORMAT_R11G11B10_FLOAT,
        _ => return None,
    })
}

impl Pass {
    pub(super) fn new(device: &ID3D12Device) -> windows::core::Result<Self> {
        let (root, pipeline) = compute(device, include_str!("resolve.hlsl"), 6, 1, 1)?;
        Ok(Self { root, pipeline })
    }

    pub(super) fn record(
        &self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        (source, target): (&ID3D12Resource, &ID3D12Resource),
        render: [u32; 2],
        upscale: [u32; 2],
        jitter: [f32; 2],
    ) -> Option<Held> {
        let (src, dst) = unsafe { (source.GetDesc(), target.GetDesc()) };
        let read = view(src, render)?;
        let write = view(dst, upscale)?;
        if source == target
            || src.Flags.contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
            || !dst
                .Flags
                .contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
            || !supports_sample_and_store(device, write)
        {
            return None;
        }
        let heap = typed_views(device, [source], [read], [(target, Some(write))]).ok()?;
        let words = [render[0], render[1], upscale[0], upscale[1], jitter[0].to_bits(), jitter[1].to_bits()];
        unsafe {
            list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                ..Default::default()
            }]);
            list.SetDescriptorHeaps(&[Some(heap.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pipeline);
            list.SetComputeRoot32BitConstants(0, words.len() as u32, words.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, heap.GetGPUDescriptorHandleForHeapStart());
            list.Dispatch(upscale[0].div_ceil(8), upscale[1].div_ceil(8), 1);
        }
        Some(Held {
            _root: self.root.clone(),
            _pipeline: self.pipeline.clone(),
            _heap: heap,
            _textures: [source.clone(), target.clone()],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{Host, transition};
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    const RENDER: [u32; 2] = [32, 24];
    const OUTPUT: [u32; 2] = [64, 48];
    const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
    const STORED: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

    fn half(value: f32) -> u16 {
        if value == 0.0 { 0 } else { ((value.to_bits() >> 13) - (112 << 10)) as u16 }
    }

    fn whole(half: u16) -> f32 {
        if half == 0 { 0.0 } else { f32::from_bits((u32::from(half) + (112 << 10)) << 13) }
    }

    fn seen_by_the_processor(device: &ID3D12Device, [width, height]: [u32; 2]) -> ID3D12Resource {
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: width.into(),
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        let made_so = unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made)
        };
        made_so.expect("a texture of the software card");
        let made = made.expect("a texture");
        unsafe { made.Map(0, None, None) }.expect("mapped");
        made
    }

    fn resolved(host: &Host, jitter: [f32; 2], told: [f32; 2]) -> Vec<[f32; 2]> {
        let device = &host.device;
        let (source, target) = (seen_by_the_processor(device, RENDER), seen_by_the_processor(device, OUTPUT));
        let at = |x: u32, side: usize| x as f32 + 0.5 - jitter[side];
        let texels = (0..RENDER[1]).flat_map(|y| (0..RENDER[0]).map(move |x| [half(at(x, 0)), half(at(y, 1)), 0, half(1.0)]));
        let texels: Vec<[u16; 4]> = texels.collect();
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let mut shown = vec![[0u16; 4]; (OUTPUT[0] * OUTPUT[1]) as usize];
        unsafe {
            source.WriteToSubresource(0, None, texels.as_ptr().cast(), 8 * RENDER[0], 0).expect("written");
            let queue: ID3D12CommandQueue =
                device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() }).expect("a queue");
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            list.ResourceBarrier(&[
                transition(&source, D3D12_RESOURCE_STATE_COMMON, READ),
                transition(&target, D3D12_RESOURCE_STATE_COMMON, STORED),
            ]);
            let pass = Pass::new(device).expect("the pass");
            let _held = pass.record(device, &list, (&source, &target), RENDER, OUTPUT, told).expect("recorded");
            list.ResourceBarrier(&[transition(&target, STORED, D3D12_RESOURCE_STATE_COMMON)]);
            list.Close().expect("closed");
            queue.ExecuteCommandLists(&[Some(windows::core::Interface::cast(&list).expect("a list"))]);
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            queue.Signal(&fence, 1).expect("signalled");
            fence.SetEventOnCompletion(1, Default::default()).expect("over");
            target.ReadFromSubresource(shown.as_mut_ptr().cast(), 8 * OUTPUT[0], 0, 0, None).expect("read");
        }
        shown.into_iter().map(|[x, y, ..]| [whole(x), whole(y)]).collect()
    }

    fn off_by(shown: &[[f32; 2]]) -> f32 {
        let inside = |x: u32, y: u32| (4..OUTPUT[0] - 4).contains(&x) && (4..OUTPUT[1] - 4).contains(&y);
        let places = (0..OUTPUT[1]).flat_map(|y| (0..OUTPUT[0]).map(move |x| [x, y]));
        let off = |([x, y], shown): ([u32; 2], &[f32; 2])| {
            let own = [x, y].map(|side| (side as f32 + 0.5) / 2.0);
            (shown[0] - own[0]).abs().max((shown[1] - own[1]).abs())
        };
        places.zip(shown).filter(|&([x, y], _)| inside(x, y)).map(off).fold(0.0, f32::max)
    }

    #[test]
    fn what_stands_still_does_not_move_with_the_titles_jitter() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "what_stands_still_does_not_move_with_the_titles_jitter", true);
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("the software card");
        for jitter in [[0.0f32, 0.0], [0.25, -0.375], [-0.5, 0.125], [0.375, 0.5]] {
            let apart = jitter[0].abs().max(jitter[1].abs());
            let [told, untold] = [jitter, [0.0; 2]].map(|told| off_by(&resolved(host, jitter, told)));
            assert!(told < 0.02, "{jitter:?}: {told} of a texel away");
            assert!((untold - apart).abs() < 0.02, "{jitter:?}: {untold} without it");
        }
    }
}
