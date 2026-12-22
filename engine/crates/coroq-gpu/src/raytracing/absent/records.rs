// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::s;

use crate::host::HostList;
use crate::submission::barriers::{ACCESS_UNORDERED_ACCESS, GlobalBarrier, SYNC_COMPUTE_SHADING, record_global};

const PROGRAM: &str = "b957ea3d24638c72";

const RECORD: u64 = 56;

const GROUP: u32 = 32;

const MULTIPLE: f32 = 3.0;

const MOST: f32 = 65_000.0;

const ORDER: GlobalBarrier = GlobalBarrier {
    sync: [SYNC_COMPUTE_SHADING; 2],
    access: [ACCESS_UNORDERED_ACCESS; 2],
};

const SOURCE: &str = r"
cbuffer Floor : register(b0) { float3 least; uint places; };
RWByteAddressBuffer records : register(u0);
[numthreads(32, 1, 1)]
void main(uint place : SV_DispatchThreadID)
{
    if (place >= places)
        return;
    const uint at = place * 56;
    const uint2 words = records.Load2(at);
    const float3 mean = f16tof32(uint3(words.x, words.x >> 16, words.y));
    const uint3 raised = f32tof16(max(mean, least));
    records.Store2(at, uint2(raised.x | raised.y << 16, raised.z | (words.y & 0xffff0000)));
}
";

struct Pass {
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

static RAISED: AtomicU64 = AtomicU64::new(0);
static LEFT: AtomicU64 = AtomicU64::new(0);

fn multiple() -> Option<f32> {
    static MULTIPLE: OnceLock<Option<f32>> = OnceLock::new();
    *MULTIPLE.get_or_init(|| {
        let multiple = parse_multiple(std::env::var("COROQ_RT_ABSENT_LIGHT_RECORDS").ok().as_deref());
        tracing::info!(
            multiple = multiple.unwrap_or_default(),
            "uniform light: the light the title measures at a few places, for its phone's screen among others, {} \
             (COROQ_RT_ABSENT_LIGHT_RECORDS)",
            if multiple.is_some() { "is at least this many times the uniform light" } else { "stays as the title finds it" }
        );
        multiple
    })
}

fn parse_multiple(value: Option<&str>) -> Option<f32> {
    match value.map(str::trim) {
        Some("0" | "off") => None,
        Some(v) => Some(v.parse::<f32>().ok().filter(|m| (0.05..=16.0).contains(m)).unwrap_or(MULTIPLE)),
        None => Some(MULTIPLE),
    }
}

pub(crate) fn follows(hash: &str) -> bool {
    hash.eq_ignore_ascii_case(PROGRAM) && super::walks_left_out() && multiple().is_some()
}

pub(crate) fn least() -> Option<[f32; 3]> {
    let least = least_of(super::uniform_colour()?, multiple()?);
    least.iter().any(|c| *c > 0.0).then_some(least)
}

fn least_of(colour: [f32; 3], multiple: f32) -> [f32; 3] {
    let mean = 2.0 * std::f32::consts::PI.sqrt() * multiple;
    colour.map(|c| (c * mean).min(MOST))
}

pub(crate) fn places(filled: u32, bytes: u64) -> u32 {
    filled.min(u32::try_from(bytes / RECORD).unwrap_or(u32::MAX))
}

pub(crate) fn left(why: &str) {
    if LEFT.fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::warn!(why, "uniform light: the light the title measures at a few places left as it was (said once)");
    }
}

fn pass() -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| {
        make(&crate::host::host()?.device)
            .inspect_err(|e| tracing::warn!(error = %e, "uniform light: no pass for the light the title measures"))
            .ok()
    })
    .as_ref()
}

fn make(device: &ID3D12Device) -> windows::core::Result<Pass> {
    let root = crate::host::root_signature_from_params(
        device,
        &[
            crate::host::root_param_constants(0, 4),
            crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
        ],
    )?;
    let code = crate::host::compile(SOURCE, s!("main"), s!("cs_5_1"))?;
    let pipeline = unsafe {
        device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            CS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: code.as_ptr().cast(),
                BytecodeLength: code.len(),
            },
            ..Default::default()
        })?
    };
    Ok(Pass { root, pipeline })
}

pub(crate) fn raise(list: &HostList, records: u64, places: u32, least: [f32; 3]) -> bool {
    if places == 0 {
        return false;
    }
    let Some(pass) = pass() else {
        left("no pass");
        return false;
    };
    list.list.call(move |l| {
        record_global(l, ORDER);
        encode(l, pass, records, places, least);
        record_global(l, ORDER);
    });
    if RAISED.fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::info!(places, ?least, "uniform light: the light the title measures at a few places raised for the first time");
    }
    true
}

fn encode(l: &ID3D12GraphicsCommandList, pass: &Pass, records: u64, places: u32, least: [f32; 3]) {
    let [r, g, b] = least.map(f32::to_bits);
    let words = [r, g, b, places];
    unsafe {
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(&pass.pipeline);
        l.SetComputeRoot32BitConstants(0, 4, words.as_ptr().cast(), 0);
        l.SetComputeRootUnorderedAccessView(1, records);
        l.Dispatch(places.div_ceil(GROUP), 1, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::core::Interface;

    const WORDS: usize = RECORD as usize / 4;

    #[test]
    fn the_switch_is_off_a_multiple_or_the_default() {
        assert_eq!(parse_multiple(None), Some(MULTIPLE));
        assert_eq!(parse_multiple(Some(" 0 ")), None);
        assert_eq!(parse_multiple(Some("off")), None);
        assert_eq!(parse_multiple(Some("1.5")), Some(1.5));
        for wrong in ["", "-1", "0.01", "17", "nan", "inf", "more"] {
            assert_eq!(parse_multiple(Some(wrong)), Some(MULTIPLE), "{wrong}");
        }
    }

    #[test]
    fn the_least_is_the_mean_of_a_light_that_comes_from_everywhere() {
        let steps = 2_000;
        let turn = std::f64::consts::PI / f64::from(steps);
        let whole: f64 = (0..steps).map(|i| ((f64::from(i) + 0.5) * turn).sin() * turn * std::f64::consts::TAU).sum();
        let first = 0.5 / std::f64::consts::PI.sqrt();
        let [r, g, b] = least_of([1.0, 0.5, 0.0], 1.0);
        assert!((f64::from(r) - whole * first).abs() < 1e-4, "{r}");
        assert!((r - g * 2.0).abs() < 1e-6 && b == 0.0, "{g} {b}");
        assert_eq!(least_of([1.0; 3], 3.0), [r * 3.0; 3]);
        assert_eq!(least_of([1e6; 3], 3.0), [MOST; 3]);
    }

    #[test]
    fn no_place_past_the_view_is_raised() {
        assert_eq!(places(3, 10 * RECORD), 3);
        assert_eq!(places(12, 10 * RECORD), 10);
        assert_eq!(places(12, RECORD - 1), 0);
        assert_eq!(places(0, 10 * RECORD), 0);
        assert_eq!(places(u32::MAX, u64::MAX), u32::MAX);
    }

    #[test]
    fn only_dark_means_are_raised_and_nothing_else_moves() {
        const DARK: [u16; 3] = [0; 3];
        const BRIGHT: [u16; 3] = [0x4900; 3];
        const MIXED: [u16; 3] = [0x7e00, 0x4900, 0xc900];
        let least = [2.0, 1.0, 0.5];
        let means = [DARK, BRIGHT, MIXED, DARK, DARK];
        let mut records = vec![0u32; means.len() * WORDS];
        for (place, mean) in means.iter().enumerate() {
            for (i, word) in records[place * WORDS..][..WORDS].iter_mut().enumerate() {
                *word = 0x1234_0000 + (place * WORDS + i) as u32;
            }
            records[place * WORDS] = u32::from(mean[0]) | u32::from(mean[1]) << 16;
            records[place * WORDS + 1] = u32::from(mean[2]) | 0x5678_0000;
        }
        let raised = on_warp(&records, 4, least);
        let expected = [[0x4000, 0x3c00, 0x3800], BRIGHT, [0x4000, 0x4900, 0x3800], [0x4000, 0x3c00, 0x3800], DARK];
        for (place, mean) in expected.iter().enumerate() {
            let [now, was] = [&raised, &records].map(|all| &all[place * WORDS..][..WORDS]);
            assert_eq!(now[0], u32::from(mean[0]) | u32::from(mean[1]) << 16, "place {place}");
            assert_eq!(now[1], u32::from(mean[2]) | 0x5678_0000, "place {place}");
            assert_eq!(now[2..], was[2..], "place {place}");
        }
    }

    fn on_warp(records: &[u32], places: u32, least: [f32; 3]) -> Vec<u32> {
        let _alone = crate::host::software_device_alone();
        let bytes = size_of_val(records) as u64;
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("WARP device");
            let device = device.expect("WARP device");
            let pass = make(&device).expect("the pass");
            let buffer = |heap, flags, state| -> ID3D12Resource {
                let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
                let desc = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: bytes,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    Flags: flags,
                    ..Default::default()
                };
                let mut made: Option<ID3D12Resource> = None;
                device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made).expect("a buffer");
                made.expect("a buffer")
            };
            let none = D3D12_RESOURCE_FLAG_NONE;
            let upload = buffer(D3D12_HEAP_TYPE_UPLOAD, none, D3D12_RESOURCE_STATE_GENERIC_READ);
            let back = buffer(D3D12_HEAP_TYPE_READBACK, none, D3D12_RESOURCE_STATE_COPY_DEST);
            let on_card = buffer(D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON);
            let mut to = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut to)).expect("mapped");
            to.cast::<u32>().copy_from_nonoverlapping(records.as_ptr(), records.len());
            upload.Unmap(0, None);
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("allocator");
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("list");
            let turn = |before, after| list.ResourceBarrier(&[crate::host::transition(&on_card, before, after)]);
            list.CopyBufferRegion(&on_card, 0, &upload, 0, bytes);
            turn(D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            encode(&list, &pass, on_card.GetGPUVirtualAddress(), places, least);
            turn(D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            list.CopyBufferRegion(&back, 0, &on_card, 0, bytes);
            list.Close().expect("closed");
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("queue");
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
            queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            queue.Signal(&fence, 1).expect("signal");
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).expect("done");
            device.GetDeviceRemovedReason().expect("the device is still there");
            let mut from = std::ptr::null_mut();
            back.Map(0, None, Some(&mut from)).expect("mapped");
            let raised = std::slice::from_raw_parts(from.cast::<u32>(), records.len()).to_vec();
            back.Unmap(0, None);
            raised
        }
    }
}
