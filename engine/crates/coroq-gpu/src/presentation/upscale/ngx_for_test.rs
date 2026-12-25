// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, MutexGuard};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::core::Interface;

use super::dlss::{Ngx, Params};
use crate::host::transition;
use crate::presentation::framegen::dlssfg::texture;

const MODEL: i32 = 18;
const DONE: u32 = 1;
const ABSENT: u32 = 0xBAD0_000D;
const NOT_SUPPORTED: u32 = 0xBAD0_0001;
const NO_MEMORY: u32 = 0xBAD0_000D;
const WRONG_LIST: u32 = 0xBAD0_0005;

const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITTEN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
const READ: u32 = 4;
const VIEWS: u32 = READ + 2;
const RING: u32 = 64;

const SHADER: &str = "
cbuffer Of : register(b0) { uint2 size; uint2 guides; uint reset; uint kind; float2 to_pixels; };
Texture2D<float4> colour : register(t0);
Texture2D<float> depth : register(t1);
Texture2D<float2> moved : register(t2);
Texture2D<float4> before : register(t3);
RWTexture2D<float4> made : register(u0);
RWTexture2D<float4> after : register(u1);
[numthreads(8, 8, 1)]
void main(uint3 at : SV_DispatchThreadID) {
    if (any(at.xy >= size)) return;
    uint2 guide = at.xy * guides / size;
    float4 now = colour[at.xy];
    float2 way = moved[guide] * to_pixels * size / guides;
    int2 from = clamp(int2(at.xy) + int2(round(way)), 0, int2(size) - 1);
    float4 past = reset ? now : before[from];
    float far = frac(depth[guide] * 37);
    float4 mixed = float4(lerp(now.rgb, past.rgb, kind ? 0.5 : 0.25) * (0.75 + 0.25 * far), now.a);
    after[at.xy] = kind ? now : mixed;
    made[at.xy] = mixed;
}";

static MODELS_REFUSED: AtomicBool = AtomicBool::new(false);
static TO_REFUSE: AtomicU32 = AtomicU32::new(0);
static UNTIL_REFUSED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static EVALUATED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

pub(crate) fn no_model_on_compute() {
    MODELS_REFUSED.store(true, Relaxed);
}

pub(crate) fn refuses_to_make(times: u32) {
    TO_REFUSE.store(times, Relaxed);
}

pub(crate) fn left_to_refuse() -> u32 {
    TO_REFUSE.load(Relaxed)
}

pub(crate) fn refuses_after(evaluations: u32, model: bool) {
    UNTIL_REFUSED[usize::from(model)].store(evaluations + 1, Relaxed);
}

pub(crate) fn evaluated() -> [u32; 2] {
    [0, 1].map(|of| EVALUATED[of].load(Relaxed))
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[repr(C)]
struct Sheet {
    table: *const usize,
    values: Mutex<HashMap<String, u64>>,
}

impl Sheet {
    unsafe fn of<'a>(params: *const Params) -> &'a Sheet {
        unsafe { &*params.cast::<Sheet>() }
    }

    fn word(&self, name: &str) -> u64 {
        held(&self.values).get(name).copied().unwrap_or_else(|| panic!("{name} was not given"))
    }

    fn resource(&self, name: &str) -> ID3D12Resource {
        let given = self.word(name) as usize as *mut c_void;
        unsafe { ID3D12Resource::from_raw_borrowed(&given) }.unwrap_or_else(|| panic!("{name} is empty")).clone()
    }
}

pub(crate) fn told(params: *const Params, name: &str) -> f32 {
    f32::from_bits(unsafe { Sheet::of(params) }.word(name) as u32)
}

unsafe fn put(params: *mut Params, name: *const u8, value: u64) {
    let name = unsafe { CStr::from_ptr(name.cast()) }.to_string_lossy().into_owned();
    held(&unsafe { Sheet::of(params) }.values).insert(name, value);
}

unsafe extern "C" fn set_whole(params: *mut Params, name: *const u8, value: u64) {
    unsafe { put(params, name, value) };
}

unsafe extern "C" fn set_half(params: *mut Params, name: *const u8, value: u32) {
    unsafe { put(params, name, value.into()) };
}

unsafe extern "C" fn set_real(params: *mut Params, name: *const u8, value: f32) {
    unsafe { put(params, name, value.to_bits().into()) };
}

unsafe extern "C" fn get(params: *const Params, name: *const u8, out: *mut u64) -> u32 {
    let name = unsafe { CStr::from_ptr(name.cast()) }.to_string_lossy();
    match held(&unsafe { Sheet::of(params) }.values).get(&*name) {
        Some(value) => {
            unsafe { out.write(*value) };
            DONE
        }
        None => ABSENT,
    }
}

static TABLE: LazyLock<[usize; 16]> = LazyLock::new(|| {
    std::array::from_fn(|at| match at {
        0 | 1 => set_whole as *const () as usize,
        3 | 4 => set_half as *const () as usize,
        6 => set_real as *const () as usize,
        _ => get as *const () as usize,
    })
});

unsafe extern "C" fn allocate(out: *mut *mut Params) -> u32 {
    let words = [
        ("DLSSNR.Available", 1),
        ("DLSSNR.NeedsUpdatedDriver", 0),
        ("FrameGeneration.Available", 1),
        ("FrameGeneration.NeedsUpdatedDriver", 0),
        ("DLSSG.MultiFrameCountMax", 1),
    ];
    let values = Mutex::new(words.map(|(name, value)| (name.to_owned(), value)).into());
    unsafe { out.write(Box::into_raw(Box::new(Sheet { table: TABLE.as_ptr(), values })).cast()) };
    DONE
}

unsafe extern "C" fn destroy(params: *mut Params) -> u32 {
    drop(unsafe { Box::from_raw(params.cast::<Sheet>()) });
    DONE
}

struct Made {
    model: bool,
    lists: D3D12_COMMAND_LIST_TYPE,
    size: [u32; 2],
    device: ID3D12Device,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    views: ID3D12DescriptorHeap,
    before: [ID3D12Resource; 2],
    turn: AtomicU32,
}

impl Made {
    fn new(list: &ID3D12GraphicsCommandList, model: bool, size: [u32; 2]) -> Made {
        let mut device: Option<ID3D12Device> = None;
        unsafe { list.GetDevice(&mut device) }.expect("the list's device");
        let device = device.expect("the list's device");
        let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE {
            RangeType: kind,
            NumDescriptors: count,
            OffsetInDescriptorsFromTableStart: at,
            ..Default::default()
        };
        let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, READ, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, VIEWS - READ, READ)];
        let parameters = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { Num32BitValues: 8, ..Default::default() } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let signature =
            D3D12_ROOT_SIGNATURE_DESC { NumParameters: parameters.len() as u32, pParameters: parameters.as_ptr(), ..Default::default() };
        let code = crate::host::compile(SHADER, windows::core::s!("main"), windows::core::s!("cs_5_1")).expect("its shader");
        let kept = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: size[0].into(),
            Height: size[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        unsafe {
            let mut blob = None;
            D3D12SerializeRootSignature(&signature, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).expect("its root signature");
            let blob = blob.expect("its root signature");
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes).expect("its root signature");
            let pipeline = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            let views = D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: VIEWS * RING,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            };
            Made {
                model,
                lists: list.GetType(),
                size,
                root,
                pipeline: device.CreateComputePipelineState(&pipeline).expect("its pipeline"),
                views: device.CreateDescriptorHeap(&views).expect("its views"),
                before: std::array::from_fn(|_| texture(&kept, REST).expect("its history")),
                turn: AtomicU32::new(0),
                device,
            }
        }
    }

    fn records(&self, list: &ID3D12GraphicsCommandList, sheet: &Sheet) {
        let of = if self.model { "DLSSNR" } else { "DLSSG" };
        let given = |name: &str| sheet.resource(&format!("{of}.{name}"));
        let names = if self.model { ["Color", "Depth", "MVec", "Output"] } else { ["Backbuffer", "Depth", "MVecs", "OutputInterpolated"] };
        let [colour, depth, vectors, made] = names.map(given);
        let turn = self.turn.fetch_add(1, Relaxed);
        let (before, after) = (&self.before[turn as usize % 2], &self.before[(turn as usize + 1) % 2]);
        let guides = crate::host::desc_of(&depth);
        let reset = sheet.word(&format!("{of}.Reset")) as u32;
        let scale = if self.model { "MVecScale" } else { "MvecScale" };
        let [x, y] = ["X", "Y"].map(|axis| sheet.word(&format!("{of}.{scale}{axis}")) as u32);
        let constants =
            [self.size[0], self.size[1], guides.Width as u32, guides.Height, reset, u32::from(!self.model), x, y];
        unsafe {
            let step = self.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            let first = turn % RING * VIEWS * step;
            let start = self.views.GetCPUDescriptorHandleForHeapStart().ptr;
            let view = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start + (first + at * step) as usize };
            for (at, read) in (0..).zip([&colour, &depth, &vectors, before]) {
                self.device.CreateShaderResourceView(read, None, view(at));
            }
            for (at, written) in (READ..).zip([&made, after]) {
                self.device.CreateUnorderedAccessView(written, None, None, view(at));
            }
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pipeline);
            list.SetComputeRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
            let table = self.views.GetGPUDescriptorHandleForHeapStart().ptr + u64::from(first);
            list.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: table });
            list.ResourceBarrier(&[transition(after, REST, WRITTEN)]);
            list.Dispatch(self.size[0].div_ceil(8), self.size[1].div_ceil(8), 1);
            list.ResourceBarrier(&[transition(after, WRITTEN, REST)]);
        }
    }
}

unsafe extern "C" fn create(list: *mut c_void, feature: i32, params: *mut Params, handle: *mut *mut c_void) -> u32 {
    let model = feature == MODEL;
    let sheet = unsafe { Sheet::of(params) };
    let list = unsafe { ID3D12GraphicsCommandList::from_raw_borrowed(&list) }.expect("a list");
    let on_compute = unsafe { list.GetType() } == D3D12_COMMAND_LIST_TYPE_COMPUTE;
    if model && on_compute && MODELS_REFUSED.load(Relaxed) {
        return NOT_SUPPORTED;
    }
    if TO_REFUSE.fetch_update(Relaxed, Relaxed, |left| left.checked_sub(1)).is_ok() {
        return NO_MEMORY;
    }
    let size = if model { ["DLSSNR.Width", "DLSSNR.Height"] } else { ["Width", "Height"] };
    let made = Made::new(list, model, size.map(|side| sheet.word(side) as u32));
    unsafe { handle.write(Box::into_raw(Box::new(made)).cast()) };
    DONE
}

unsafe extern "C" fn evaluate(list: *mut c_void, handle: *const c_void, params: *const Params, _: *const c_void) -> u32 {
    let (made, sheet) = unsafe { (&*handle.cast::<Made>(), Sheet::of(params)) };
    let list = unsafe { ID3D12GraphicsCommandList::from_raw_borrowed(&list) }.expect("a list");
    if unsafe { list.GetType() } != made.lists {
        return WRONG_LIST;
    }
    let of = usize::from(made.model);
    let left = UNTIL_REFUSED[of].load(Relaxed);
    if left != 0 {
        UNTIL_REFUSED[of].store(left - 1, Relaxed);
        if left == 1 {
            return NOT_SUPPORTED;
        }
    }
    EVALUATED[of].fetch_add(1, Relaxed);
    made.records(list, sheet);
    DONE
}

unsafe extern "C" fn release(handle: *mut c_void) -> u32 {
    drop(unsafe { Box::from_raw(handle.cast::<Made>()) });
    DONE
}

pub(crate) fn takes_the_place_of_nvidias() {
    let ngx = Ngx::for_test([allocate, allocate], destroy, create, evaluate, release);
    super::nr::offered_for_test(ngx);
}
