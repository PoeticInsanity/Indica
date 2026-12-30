// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::core::Interface;

use super::dlss::{Ngx, Params};
use crate::host::transition;
use crate::presentation::framegen::dlssfg::texture;

const SUPER: i32 = 1;
const RECONSTRUCTION: i32 = 13;
const MODEL: i32 = 18;
const DONE: u32 = 1;
const ABSENT: u32 = 0xBAD0_000D;
const NOT_SUPPORTED: u32 = 0xBAD0_0001;
const NO_MEMORY: u32 = 0xBAD0_000D;
const WRONG: u32 = 0xBAD0_0005;

const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITTEN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
const READ: u32 = 7;
const VIEWS: u32 = READ + 2;
const RING: u32 = 64;
const PIXELS_A_UNIT: f32 = 8.0;

const SHADER: &str = "
cbuffer Of : register(b0) { uint2 size; uint2 guides; uint reset; uint kind; float2 to_pixels; float2 jitter; float2 seen; float weight; uint guided; };
Texture2D<float4> colour : register(t0);
Texture2D<float> depth : register(t1);
Texture2D<float2> moved : register(t2);
Texture2D<float4> before : register(t3);
Texture2D<float4> lit[3] : register(t4);
RWTexture2D<float4> made : register(u0);
RWTexture2D<float4> after : register(u1);
[numthreads(8, 8, 1)]
void main(uint3 at : SV_DispatchThreadID) {
    if (any(at.xy >= size)) return;
    uint2 guide = at.xy * guides / size;
    float4 now = colour[kind == 2 ? clamp(int2(guide) + int2(round(jitter * 2)), 0, int2(guides) - 1) : int2(at.xy)];
    float2 way = moved[guide] * to_pixels * size / guides;
    int2 from = clamp(int2(at.xy) + int2(round(way)) + int2(round(seen)), 0, int2(size) - 1);
    float4 past = reset ? now : before[from];
    float far = frac(depth[guide] * 37);
    float4 mixed = float4(lerp(now.rgb, past.rgb, weight) * (0.75 + 0.25 * far), now.a);
    if (guided) mixed.rgb *= 0.5 + (lit[0][guide].rgb + lit[1][guide].rgb + abs(lit[2][guide].rgb)) / 6;
    after[at.xy] = kind == 1 ? now : mixed;
    made[at.xy] = mixed;
}";

static MODELS_REFUSED: AtomicBool = AtomicBool::new(false);
static TO_REFUSE: AtomicU32 = AtomicU32::new(0);
static UNTIL_REFUSED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static MOST_AT_ONCE: AtomicU32 = AtomicU32::new(u32::MAX);
static MOST_OFFERED: AtomicU32 = AtomicU32::new(1);
static TAKES_MS: AtomicU32 = AtomicU32::new(0);
static FIRST_TAKES_MS: AtomicU32 = AtomicU32::new(0);
static FIRST_BY: OnceLock<String> = OnceLock::new();
static FIRST_HELD: AtomicBool = AtomicBool::new(false);
static FIRST_UNDER_WAY: AtomicBool = AtomicBool::new(false);
static MADE_IN_MS: AtomicU32 = AtomicU32::new(0);
static STILL_MADE: AtomicBool = AtomicBool::new(false);
const MADE_AT_LAST: Duration = Duration::from_secs(20);
static GENERATORS: AtomicU32 = AtomicU32::new(0);
static EVALUATED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static NOT_LET_THROUGH: AtomicU32 = AtomicU32::new(0);
static EYES: Mutex<Vec<Eye>> = Mutex::new(Vec::new());

#[derive(Clone, Copy, Debug)]
pub(crate) struct Eye {
    pub(crate) to_previous: [[f32; 4]; 4],
    pub(crate) to_current: [[f32; 4]; 4],
    pub(crate) stands: [f32; 3],
    pub(crate) looks: [f32; 3],
    pub(crate) reset: bool,
    pub(crate) depth: usize,
}

impl Eye {
    fn of(sheet: &Sheet) -> Eye {
        let [to_previous, to_current] =
            ["DLSSG.ClipToPrevClip", "DLSSG.PrevClipToClip"].map(|name| unsafe { (sheet.word(name) as usize as *const [[f32; 4]; 4]).read() });
        let three = |names: [&str; 3]| names.map(|name| f32::from_bits(sheet.word(name) as u32));
        let stands = three(["DLSSG.CameraPosX", "DLSSG.CameraPosY", "DLSSG.CameraPosZ"]);
        let looks = three(["DLSSG.CameraFwdX", "DLSSG.CameraFwdY", "DLSSG.CameraFwdZ"]);
        Eye { to_previous, to_current, stands, looks, reset: sheet.word("DLSSG.Reset") as u32 != 0, depth: sheet.word("DLSSG.Depth") as usize }
    }
}

pub(crate) fn eyes_told() -> Vec<Eye> {
    std::mem::take(&mut *held(&EYES))
}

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

pub(crate) fn generates_at_most(at_once: u32) {
    MOST_AT_ONCE.store(at_once, Relaxed);
}

pub(crate) fn takes_to_generate(ms: u32) {
    TAKES_MS.store(ms, Relaxed);
}

pub(crate) fn takes_to_generate_first(ms: u32) {
    FIRST_TAKES_MS.store(ms, Relaxed);
}

pub(crate) fn holds_the_first_call() {
    FIRST_HELD.store(true, Relaxed);
}

pub(crate) fn the_first_call_may_end() {
    FIRST_HELD.store(false, Relaxed);
}

pub(crate) fn the_first_call_is_under_way() -> bool {
    FIRST_UNDER_WAY.load(Relaxed)
}

pub(crate) fn first_generated_by() -> Option<&'static str> {
    FIRST_BY.get().map(String::as_str)
}

pub(crate) fn takes_to_make_a_generator(at_least_ms: u32) {
    MADE_IN_MS.store(at_least_ms, Relaxed);
    STILL_MADE.store(true, Relaxed);
}

pub(crate) fn the_generator_may_be_made() {
    STILL_MADE.store(false, Relaxed);
}

pub(crate) fn offers_to_generate(each: u32) {
    MOST_OFFERED.store(each, Relaxed);
}

pub(crate) fn generators_made() -> u32 {
    GENERATORS.load(Relaxed)
}

pub(crate) fn evaluated_without_being_let_through() -> u32 {
    NOT_LET_THROUGH.load(Relaxed)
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

pub(crate) unsafe extern "C" fn allocate(out: *mut *mut Params) -> u32 {
    let words = [
        ("DLSSNR.Available", 1),
        ("DLSSNR.NeedsUpdatedDriver", 0),
        ("FrameGeneration.Available", 1),
        ("FrameGeneration.NeedsUpdatedDriver", 0),
        ("DLSSG.MultiFrameCountMax", MOST_OFFERED.load(Relaxed).into()),
    ];
    let values = Mutex::new(words.map(|(name, value)| (name.to_owned(), value)).into());
    unsafe { out.write(Box::into_raw(Box::new(Sheet { table: TABLE.as_ptr(), values })).cast()) };
    DONE
}

pub(crate) unsafe extern "C" fn destroy(params: *mut Params) -> u32 {
    drop(unsafe { Box::from_raw(params.cast::<Sheet>()) });
    DONE
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Model,
    Generation,
    Super,
    Reconstruction,
}

impl Part {
    fn of(feature: i32) -> Part {
        match feature {
            MODEL => Part::Model,
            SUPER => Part::Super,
            RECONSTRUCTION => Part::Reconstruction,
            _ => Part::Generation,
        }
    }

    fn upscales(self) -> bool {
        matches!(self, Part::Super | Part::Reconstruction)
    }

    fn size(self) -> [&'static str; 2] {
        match self {
            Part::Model => ["DLSSNR.Width", "DLSSNR.Height"],
            Part::Generation => ["Width", "Height"],
            Part::Super | Part::Reconstruction => ["OutWidth", "OutHeight"],
        }
    }

    fn textures(self) -> [&'static str; 4] {
        match self {
            Part::Model => ["DLSSNR.Color", "DLSSNR.Depth", "DLSSNR.MVec", "DLSSNR.Output"],
            Part::Generation => ["DLSSG.Backbuffer", "DLSSG.Depth", "DLSSG.MVecs", "DLSSG.OutputInterpolated"],
            Part::Super | Part::Reconstruction => ["Color", "Depth", "MotionVectors", "Output"],
        }
    }

    fn words(self) -> [&'static str; 3] {
        match self {
            Part::Model => ["DLSSNR.Reset", "DLSSNR.MVecScaleX", "DLSSNR.MVecScaleY"],
            Part::Generation => ["DLSSG.Reset", "DLSSG.MvecScaleX", "DLSSG.MvecScaleY"],
            Part::Super | Part::Reconstruction => ["Reset", "MV.Scale.X", "MV.Scale.Y"],
        }
    }
}

struct Made {
    part: Part,
    lists: D3D12_COMMAND_LIST_TYPE,
    size: [u32; 2],
    device: ID3D12Device,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    views: ID3D12DescriptorHeap,
    before: [ID3D12Resource; 2],
    states: Mutex<[D3D12_RESOURCE_STATES; 2]>,
    turn: AtomicU32,
    recorded: AtomicU32,
    seen_from: Mutex<Option<[f32; 2]>>,
}

impl Made {
    fn new(list: &ID3D12GraphicsCommandList, part: Part, size: [u32; 2]) -> Made {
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
                Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { Num32BitValues: 14, ..Default::default() } },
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
                part,
                lists: list.GetType(),
                size,
                root,
                pipeline: device.CreateComputePipelineState(&pipeline).expect("its pipeline"),
                views: device.CreateDescriptorHeap(&views).expect("its views"),
                before: std::array::from_fn(|_| texture(&kept, REST).expect("its history")),
                states: Mutex::new([REST; 2]),
                turn: AtomicU32::new(0),
                recorded: AtomicU32::new(0),
                seen_from: Mutex::new(None),
                device,
            }
        }
    }

    fn turns(&self, list: &ID3D12GraphicsCommandList, of: [usize; 2], to: [D3D12_RESOURCE_STATES; 2]) {
        let mut states = held(&self.states);
        for (of, to) in of.into_iter().zip(to) {
            let from = std::mem::replace(&mut states[of], to);
            if from != to {
                unsafe { list.ResourceBarrier(&[transition(&self.before[of], from, to)]) };
            }
        }
    }

    fn gone_since(&self, sheet: &Sheet) -> [u32; 2] {
        if self.part != Part::Reconstruction {
            return [0; 2];
        }
        let world_to_view = unsafe { (sheet.word("WorldToViewMatrix") as usize as *const [[f32; 4]; 4]).read() };
        let now = [world_to_view[3][0], world_to_view[3][1]];
        let before = held(&self.seen_from).replace(now).unwrap_or(now);
        std::array::from_fn(|n| ((now[n] - before[n]) * PIXELS_A_UNIT).to_bits())
    }

    fn records(&self, list: &ID3D12GraphicsCommandList, sheet: &Sheet) {
        let [colour, depth, vectors, made] = self.part.textures().map(|name| sheet.resource(name));
        let recorded = self.recorded.fetch_add(1, Relaxed);
        let [nth, of_them] = match self.part {
            Part::Generation => ["DLSSG.MultiFrameIndex", "DLSSG.MultiFrameCount"].map(|name| sheet.word(name) as u32),
            _ => [1; 2],
        };
        let turn = if nth == 1 { self.turn.fetch_add(1, Relaxed) } else { self.turn.load(Relaxed) - 1 };
        let in_place = self.part.upscales();
        let of = if in_place { [0, 1] } else { [turn as usize % 2, (turn as usize + 1) % 2] };
        let [before, after] = of.map(|of| &self.before[of]);
        let guided = self.part == Part::Reconstruction;
        let lit = match guided {
            true => ["DLSS.Input.DiffuseAlbedo", "DLSS.Input.SpecularAlbedo", "GBuffer.Normals"].map(|name| sheet.resource(name)),
            false => std::array::from_fn(|_| colour.clone()),
        };
        let guides = crate::host::desc_of(&depth);
        let [reset, x, y] = self.part.words().map(|name| sheet.word(name) as u32);
        let [jitter_x, jitter_y] = match self.part {
            Part::Super | Part::Reconstruction => ["Jitter.Offset.X", "Jitter.Offset.Y"].map(|name| sheet.word(name) as u32),
            _ => [0; 2],
        };
        let [gone_x, gone_y] = self.gone_since(sheet);
        let kind = match self.part {
            Part::Model => 0,
            Part::Generation => 1,
            Part::Super | Part::Reconstruction => 2,
        };
        let sizes = [self.size[0], self.size[1], guides.Width as u32, guides.Height];
        let weight = match self.part {
            Part::Model => 0.25,
            Part::Generation => 1.0 - nth as f32 / (of_them + 1) as f32,
            Part::Super | Part::Reconstruction => 0.125 + f32::from_bits(sheet.word("FrameTimeDeltaInMsec") as u32) / 128.0,
        };
        let constants = [sizes, [reset, kind, x, y], [jitter_x, jitter_y, gone_x, gone_y]];
        unsafe {
            let step = self.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            let first = recorded % RING * VIEWS * step;
            let start = self.views.GetCPUDescriptorHandleForHeapStart().ptr;
            let view = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start + (first + at * step) as usize };
            for (at, read) in (0..).zip([&colour, &depth, &vectors, before].into_iter().chain(&lit)) {
                self.device.CreateShaderResourceView(read, None, view(at));
            }
            for (at, written) in (READ..).zip([&made, after]) {
                self.device.CreateUnorderedAccessView(written, None, None, view(at));
            }
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pipeline);
            list.SetComputeRoot32BitConstants(0, constants.as_flattened().len() as u32, constants.as_ptr().cast(), 0);
            let rest = [weight.to_bits(), guided.into()];
            list.SetComputeRoot32BitConstants(0, rest.len() as u32, rest.as_ptr().cast(), constants.as_flattened().len() as u32);
            let table = self.views.GetGPUDescriptorHandleForHeapStart().ptr + u64::from(first);
            list.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: table });
            self.turns(list, of, [REST, WRITTEN]);
            list.Dispatch(self.size[0].div_ceil(8), self.size[1].div_ceil(8), 1);
            if in_place {
                self.turns(list, of, [D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE]);
                list.CopyResource(before, after);
            }
            self.turns(list, of, [REST; 2]);
        }
    }
}

unsafe extern "C" fn create(list: *mut c_void, feature: i32, params: *mut Params, handle: *mut *mut c_void) -> u32 {
    let part = Part::of(feature);
    let model = part == Part::Model;
    let sheet = unsafe { Sheet::of(params) };
    let list = unsafe { ID3D12GraphicsCommandList::from_raw_borrowed(&list) }.expect("a list");
    let on_compute = unsafe { list.GetType() } == D3D12_COMMAND_LIST_TYPE_COMPUTE;
    if model && on_compute && MODELS_REFUSED.load(Relaxed) {
        return NOT_SUPPORTED;
    }
    if TO_REFUSE.fetch_update(Relaxed, Relaxed, |left| left.checked_sub(1)).is_ok() {
        return NO_MEMORY;
    }
    if part == Part::Generation {
        GENERATORS.fetch_add(1, Relaxed);
        std::thread::sleep(Duration::from_millis(MADE_IN_MS.load(Relaxed).into()));
        let since = Instant::now();
        while STILL_MADE.load(Relaxed) && since.elapsed() < MADE_AT_LAST {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let made = Made::new(list, part, part.size().map(|side| sheet.word(side) as u32));
    unsafe { handle.write(Box::into_raw(Box::new(made)).cast()) };
    DONE
}

unsafe extern "C" fn evaluate(list: *mut c_void, handle: *const c_void, params: *const Params, _: *const c_void) -> u32 {
    let (made, sheet) = unsafe { (&*handle.cast::<Made>(), Sheet::of(params)) };
    let list = unsafe { ID3D12GraphicsCommandList::from_raw_borrowed(&list) }.expect("a list");
    if unsafe { list.GetType() } != made.lists {
        return WRONG;
    }
    if made.part == Part::Generation && sheet.word("DLSSG.MultiFrameCount") as u32 > MOST_AT_ONCE.load(Relaxed) {
        return WRONG;
    }
    let of = usize::from(made.part == Part::Model);
    let left = UNTIL_REFUSED[of].load(Relaxed);
    if left != 0 {
        UNTIL_REFUSED[of].store(left - 1, Relaxed);
        if left == 1 {
            return NOT_SUPPORTED;
        }
    }
    EVALUATED[of].fetch_add(1, Relaxed);
    NOT_LET_THROUGH.fetch_add(u32::from(!super::ngx_lock::one_passes()), Relaxed);
    if made.part == Part::Generation && sheet.word("DLSSG.MultiFrameIndex") as u32 == 1 {
        held(&EYES).push(Eye::of(sheet));
        FIRST_BY.get_or_init(|| std::thread::current().name().unwrap_or_default().to_owned());
        let first = FIRST_TAKES_MS.swap(0, Relaxed);
        FIRST_UNDER_WAY.store(first > 0, Relaxed);
        std::thread::sleep(Duration::from_millis((TAKES_MS.load(Relaxed) + first).into()));
        let since = Instant::now();
        while first > 0 && FIRST_HELD.load(Relaxed) && since.elapsed() < MADE_AT_LAST {
            std::thread::sleep(Duration::from_millis(1));
        }
        FIRST_UNDER_WAY.store(false, Relaxed);
    }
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
