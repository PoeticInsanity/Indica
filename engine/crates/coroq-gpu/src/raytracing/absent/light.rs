// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_R32_UINT};
use windows::core::s;

use crate::host::HostList;
use crate::submission::barriers::{ACCESS_UNORDERED_ACCESS, GlobalBarrier, SYNC_COMPUTE_SHADING};

const RING: u32 = 64;

const GROUP: u32 = 8;

const SOURCE: &str = r"
cbuffer Light : register(b0) { uint word; uint width; uint height; float part; };
RWTexture2D<uint> image : register(u0);
float3 unpacked(uint light)
{
    return float3(light & 511, light >> 9 & 511, light >> 18 & 511) * asfloat(((light >> 27) + 103) << 23);
}
uint packed(float3 light)
{
    const uint exponent = max(asuint(max(light.r, max(light.g, light.b))) >> 23, 111) - 111;
    const uint3 m = min(uint3(light * asfloat((151 - exponent) << 23) + 0.5), 511);
    return m.r | m.g << 9 | m.b << 18 | exponent << 27;
}
[numthreads(8, 8, 1)]
void main(uint3 at : SV_DispatchThreadID)
{
    if (at.x >= width || at.y >= height)
        return;
    if (part >= 1)
    {
        image[at.xy] = word;
        return;
    }
    const float3 own = unpacked(image[at.xy]);
    const float3 least = unpacked(word);
    const float3 light = lerp(max(own, least), least, part);
    if (any(light != own))
        image[at.xy] = packed(light);
}
";

struct Pass {
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

static RECORDED: AtomicU64 = AtomicU64::new(0);
static LEFT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn left(why: &str) {
    if LEFT.fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::warn!(
            why,
            "uniform light: the title's resolve left as it was (said once)"
        );
    }
}

fn pass() -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| {
        let device = &crate::host::host()?.device;
        make(device)
            .inspect_err(|e| tracing::warn!(error = %e, "uniform light: no pass"))
            .ok()
    })
    .as_ref()
}

fn make(device: &ID3D12Device) -> windows::core::Result<Pass> {
    let range = D3D12_DESCRIPTOR_RANGE {
        RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
        NumDescriptors: 1,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: 0,
    };
    let table = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                NumDescriptorRanges: 1,
                pDescriptorRanges: &range,
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let root = crate::host::root_signature_from_params(
        device,
        &[crate::host::root_param_constants(0, 4), table],
    )?;
    let code = crate::host::compile(SOURCE, s!("main"), s!("cs_5_1"))?;
    let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
    unsafe {
        let pipeline = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            CS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: code.as_ptr().cast(),
                BytecodeLength: code.len(),
            },
            ..Default::default()
        })?;
        let views: ID3D12DescriptorHeap =
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: RING,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
        crate::host::name(&views, || "uniform light views".into());
        crate::memory::host_pools::descriptor_heap(device, &views);
        Ok(Pass {
            cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
            gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
            step: device.GetDescriptorHandleIncrementSize(kind),
            views,
            root,
            pipeline,
            next: AtomicU32::new(0),
        })
    }
}

pub(crate) fn writable(desc: &D3D12_RESOURCE_DESC) -> bool {
    desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && matches!(desc.Format, DXGI_FORMAT_R32_UINT | DXGI_FORMAT_R32_TYPELESS)
        && desc.SampleDesc.Count == 1
        && desc.DepthOrArraySize == 1
        && desc.Width > 0
        && desc.Width <= u64::from(u32::MAX)
        && desc.Height > 0
        && desc.Flags.0 & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS.0 != 0
}

pub(crate) fn record(list: &HostList, images: &[ID3D12Resource], word: u32, part: f32) -> bool {
    let images: Vec<(&ID3D12Resource, D3D12_RESOURCE_DESC)> = images
        .iter()
        .map(|i| (i, unsafe { i.GetDesc() }))
        .filter(|(_, d)| writable(d))
        .collect();
    if images.is_empty() {
        left("the image is not a 2D texture of 32-bit words open to unordered access");
        return false;
    }
    let Some(pass) = pass() else {
        left("no pass");
        return false;
    };
    let Some(host) = crate::host::host() else {
        return false;
    };
    list.list7.global_barrier(GlobalBarrier {
        sync: [SYNC_COMPUTE_SHADING, SYNC_COMPUTE_SHADING],
        access: [ACCESS_UNORDERED_ACCESS, ACCESS_UNORDERED_ACCESS],
    });
    let _native = list.list.native_section();
    let l: &ID3D12GraphicsCommandList = &list.list;
    for (image, desc) in &images {
        encode(&host.device, l, pass, image, desc, word, part);
        list.keep(*image);
    }
    list.keep(&pass.views);
    if RECORDED.fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::info!(
            word = format_args!("{word:#010x}"),
            part,
            "uniform light: first pass recorded"
        );
    }
    true
}

fn encode(
    device: &ID3D12Device,
    l: &ID3D12GraphicsCommandList,
    pass: &Pass,
    image: &ID3D12Resource,
    desc: &D3D12_RESOURCE_DESC,
    word: u32,
    part: f32,
) {
    let slot = pass.next.fetch_add(1, Ordering::Relaxed) % RING;
    let cpu = D3D12_CPU_DESCRIPTOR_HANDLE {
        ptr: pass.cpu + (slot * pass.step) as usize,
    };
    let gpu = D3D12_GPU_DESCRIPTOR_HANDLE {
        ptr: pass.gpu + u64::from(slot * pass.step),
    };
    let view = D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: DXGI_FORMAT_R32_UINT,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_UAV {
                MipSlice: 0,
                PlaneSlice: 0,
            },
        },
    };
    let (width, height) = (desc.Width as u32, desc.Height);
    let constants = [word, width, height, part.to_bits()];
    unsafe {
        device.CreateUnorderedAccessView(image, None::<&ID3D12Resource>, Some(&view), cpu);
        crate::diag::view_targets::record_descriptor_write(
            cpu,
            Some(image),
            "as the uniform light's image",
        );
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(&pass.pipeline);
        l.SetComputeRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, gpu);
        l.Dispatch(width.div_ceil(GROUP), height.div_ceil(GROUP), 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raytracing::absent::rgb9e5;

    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::core::Interface;

    const LEAST: [f32; 3] = [1.5, 1.425, 1.32];
    const SKY: [f32; 3] = [14.0, 17.0, 23.0];
    const SIDE: [u32; 2] = [21, 9];

    fn unpacked(word: u32) -> [f32; 3] {
        [0, 9, 18].map(|from| (word >> from & 511) as f32 * 2f32.powi((word >> 27) as i32 - 24))
    }

    fn lights() -> Vec<u32> {
        let some = [[0.0; 3], SKY, LEAST, [0.2, 0.3, 0.6], [0.1, 9.0, 0.2], [1e-5, 0.0, 2e-5], [60_000.0, 0.0, 3.0], [1.5, 1.4, 1.4]];
        let count = (SIDE[0] * SIDE[1]) as usize;
        some.map(rgb9e5).into_iter().chain([u32::MAX, 1, 0x07ff_ffff]).cycle().take(count).collect()
    }

    #[test]
    fn the_titles_light_stays_where_it_is_brighter_and_is_never_under_the_uniform_one() {
        let own = lights();
        let least = rgb9e5(LEAST);
        let [outdoors, between, indoors] = [0.0, 0.5, 1.0].map(|part| on_warp(&own, least, part));
        for (at, (&was, &is)) in own.iter().zip(&outdoors).enumerate() {
            let [was_light, light, half, floor] = [was, is, between[at], least].map(unpacked);
            if was_light.iter().zip(floor).all(|(own, floor)| *own >= floor) {
                assert_eq!(is, was, "{at}: {was_light:?} is brighter and stays as it is");
            }
            let wanted = [0, 1, 2].map(|c| was_light[c].max(floor[c]));
            let step = wanted[0].max(wanted[1]).max(wanted[2]) / 256.0;
            let near = |light: [f32; 3], wanted: [f32; 3]| light.iter().zip(wanted).all(|(is, wanted)| (is - wanted).abs() <= step);
            assert!(near(light, wanted), "{at}: {was_light:?} gives {light:?}, not {wanted:?}");
            let middle = [0, 1, 2].map(|c| (wanted[c] + floor[c]) / 2.0);
            assert!(near(half, middle), "{at}: {was_light:?} gives {half:?} on the doorstep, not {middle:?}");
        }
        assert_eq!(outdoors[..3], [least, rgb9e5(SKY), least], "black, the sky, the uniform light itself");
        assert!(indoors.iter().all(|&word| word == least), "indoors, or with the switch at 0, the uniform light is alone");
        assert_eq!(on_warp(&own, 0, 0.0), own, "at night the uniform light is none");
        assert!(on_warp(&own, 0, 1.0).iter().all(|&word| word == 0), "a room at night stays as it was");
    }

    fn on_warp(own: &[u32], word: u32, part: f32) -> Vec<u32> {
        const PITCH: u32 = D3D12_TEXTURE_DATA_PITCH_ALIGNMENT;
        let _alone = crate::host::software_device_alone();
        let [width, height] = SIDE;
        let sizes = DXGI_SAMPLE_DESC { Count: 1, Quality: 0 };
        let of_bytes = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: u64::from(PITCH * height),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: sizes,
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let of_light = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(width),
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R32_TYPELESS,
            SampleDesc: sizes,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        assert!(writable(&of_light));
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("WARP device");
            let device = device.expect("WARP device");
            let pass = make(&device).expect("the pass");
            let made = |heap, desc: &D3D12_RESOURCE_DESC, state| -> ID3D12Resource {
                let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
                let mut made: Option<ID3D12Resource> = None;
                device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made).expect("a resource");
                made.expect("a resource")
            };
            let upload = made(D3D12_HEAP_TYPE_UPLOAD, &of_bytes, D3D12_RESOURCE_STATE_GENERIC_READ);
            let back = made(D3D12_HEAP_TYPE_READBACK, &of_bytes, D3D12_RESOURCE_STATE_COPY_DEST);
            let image = made(D3D12_HEAP_TYPE_DEFAULT, &of_light, D3D12_RESOURCE_STATE_COPY_DEST);
            let rows = |of: &ID3D12Resource| {
                let mut at = std::ptr::null_mut();
                of.Map(0, None, Some(&mut at)).expect("mapped");
                (0..height as usize).map(move |row| at.cast::<u32>().add(row * PITCH as usize / 4)).collect::<Vec<_>>()
            };
            for (to, row) in rows(&upload).into_iter().zip(own.chunks_exact(width as usize)) {
                to.copy_from_nonoverlapping(row.as_ptr(), row.len());
            }
            let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: 0,
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                    Format: DXGI_FORMAT_R32_TYPELESS,
                    Width: width,
                    Height: height,
                    Depth: 1,
                    RowPitch: PITCH,
                },
            };
            let bytes = |of: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(of),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
            };
            let light = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&image),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("allocator");
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("list");
            let turn = |before, after| list.ResourceBarrier(&[crate::host::transition(&image, before, after)]);
            list.CopyTextureRegion(&light, 0, 0, 0, &bytes(&upload), None);
            turn(D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            encode(&device, &list, &pass, &image, &of_light, word, part);
            turn(D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            list.CopyTextureRegion(&bytes(&back), 0, 0, 0, &light, None);
            list.Close().expect("closed");
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("queue");
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
            queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            queue.Signal(&fence, 1).expect("signal");
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).expect("done");
            device.GetDeviceRemovedReason().expect("the device is still there");
            rows(&back).into_iter().flat_map(|row| std::slice::from_raw_parts(row, width as usize).to_vec()).collect()
        }
    }
}
