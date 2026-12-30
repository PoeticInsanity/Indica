// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use crate::host::HostList;
use crate::presentation::asked_again::{self, Rest};
use crate::presentation::upscale::dlss;
use crate::submission::barriers::{
    ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, LAYOUT_COMMON, LAYOUT_UNORDERED_ACCESS,
};

mod cas;
#[cfg(test)]
mod drawn_tests;
mod hdr;
mod rcas;

static STRENGTH_BITS: AtomicU32 = AtomicU32::new(0);
static TRIM_DISABLED: AtomicBool = AtomicBool::new(false);

pub fn ask(strength: f64) {
    let s = if strength.is_finite() && strength > 0.0 {
        strength.min(1.0) as f32
    } else {
        0.0
    };
    if STRENGTH_BITS.swap(s.to_bits(), AcqRel) != 0 && s == 0.0 && trim_when_off() {
        TRIM_DISABLED.store(true, Release);
    }
}

pub fn strength() -> f32 {
    f32::from_bits(STRENGTH_BITS.load(Relaxed))
}

fn trim_when_off() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_SHARPEN_TRIM").map_or(true, |v| v.trim() != "0");
        tracing::info!(
            on,
            "sharpening: the copy of the output let go once sharpening is turned off (COROQ_SHARPEN_TRIM)"
        );
        on
    })
}

pub(crate) fn trim_disabled() {
    if TRIM_DISABLED.load(Relaxed)
        && TRIM_DISABLED.swap(false, AcqRel)
        && let Some(Some(pass)) = PASS.get()
    {
        drop(take_disabled_copy(&STRENGTH_BITS, &pass.copy));
    }
}

fn take_disabled_copy<T>(asked: &AtomicU32, copy: &Mutex<Option<T>>) -> Option<T> {
    let mut copy = copy.lock().unwrap_or_else(|e| e.into_inner());
    if asked.load(Acquire) == 0 { copy.take() } else { None }
}

pub const SWITCH: &str = "COROQ_SHARPEN_MODE";

pub const WORDS: [&str; 3] = ["nis", "cas", "rcas"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sharpener {
    #[default]
    Nis,
    Cas,
    Rcas,
}

impl Sharpener {
    pub const ALL: [Sharpener; WORDS.len()] = [Sharpener::Nis, Sharpener::Cas, Sharpener::Rcas];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn word(self) -> &'static str {
        WORDS[self.index()]
    }

    pub fn of_word(word: &str) -> Option<Sharpener> {
        Sharpener::ALL
            .into_iter()
            .find(|s| s.word().eq_ignore_ascii_case(word.trim()))
    }

    fn name(self) -> &'static str {
        match self {
            Sharpener::Nis => "NVIDIA Image Scaling",
            Sharpener::Cas => "AMD FidelityFX CAS",
            Sharpener::Rcas => "AMD FidelityFX RCAS",
        }
    }

    fn pipeline(self, hdr: bool) -> usize {
        self.index() * 2 + usize::from(hdr)
    }

    fn of_index(i: u8) -> Sharpener {
        Sharpener::ALL
            .get(usize::from(i))
            .copied()
            .unwrap_or_default()
    }
}

fn forced_of(value: Option<&str>) -> Option<Sharpener> {
    let value = value?.trim();
    if value == "0" {
        return Some(Sharpener::Nis);
    }
    Sharpener::of_word(value)
}

pub fn forced() -> Option<Sharpener> {
    static FORCED: OnceLock<Option<Sharpener>> = OnceLock::new();
    *FORCED.get_or_init(|| {
        let value = std::env::var(SWITCH).ok().filter(|v| !v.trim().is_empty());
        let forced = forced_of(value.as_deref());
        match (&value, forced) {
            (Some(v), None) => {
                tracing::warn!("sharpening: {SWITCH}={v} is none of {} or 0; the file's sharpener is used", WORDS.join(", "));
            }
            (_, Some(s)) => tracing::info!(sharpener = s.word(), "sharpening: DLSS's sharpener fixed by {SWITCH}"),
            _ => {}
        }
        forced
    })
}

static SETTING: AtomicU8 = AtomicU8::new(0);

pub fn set(sharpener: Sharpener) {
    let before = Sharpener::of_index(SETTING.swap(sharpener.index() as u8, Relaxed));
    if before == sharpener {
        return;
    }
    match forced() {
        Some(fixed) => tracing::info!(
            asked = sharpener.word(),
            kept = fixed.word(),
            "sharpening: {SWITCH} fixes DLSS's sharpener; the file's choice waits"
        ),
        None => tracing::info!(
            sharpener = sharpener.word(),
            "sharpening: DLSS's sharpener from the next frame"
        ),
    }
}

pub fn setting() -> Sharpener {
    Sharpener::of_index(SETTING.load(Relaxed))
}

pub fn wanted() -> Sharpener {
    forced().unwrap_or_else(setting)
}

fn pass_for(by: u32, strength: f32, wanted: Sharpener) -> Option<Sharpener> {
    if strength.is_nan() || strength <= 0.0 {
        return None;
    }
    match by {
        dlss::DLSS => Some(wanted),
        dlss::XESS => Some(Sharpener::Nis),
        dlss::FSR if fsr_takes_nis() => Some(Sharpener::Nis),
        _ => None,
    }
}

pub const FSR_SWITCH: &str = "COROQ_FSR_SHARPENER";

fn fsr_nis_of(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim().eq_ignore_ascii_case("nis"))
}

pub fn fsr_takes_nis() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = fsr_nis_of(std::env::var(FSR_SWITCH).ok().as_deref());
        tracing::info!(
            "sharpening: FSR's picture sharpened by {} ({FSR_SWITCH})",
            if on {
                "NVIDIA Image Scaling in place of FSR's own RCAS, never both"
            } else {
                "FSR's own RCAS"
            }
        );
        on
    })
}

pub(super) const NIS_MAIN: &str = include_str!("nis/NIS_Main.hlsl");
pub(super) const NIS_SCALER: &str = include_str!("nis/NIS_Scaler.h");

const BLOCK: u32 = 32;
const THREADS: u32 = 128;

const VIEW_RING_SIZE: u32 = 64;

const MIP0_RANGE: [u32; 6] = [0; 6];

const PIPELINES: usize = 2 * WORDS.len();

static DISABLED: [OnceLock<String>; WORDS.len()] = [const { OnceLock::new() }; WORDS.len()];
static LAST_REQUEST: AtomicU64 = AtomicU64::new(0);
static HDR: AtomicBool = AtomicBool::new(false);
static RECORDED_PASSES: AtomicU64 = AtomicU64::new(0);
static COPIES_CREATED: AtomicU64 = AtomicU64::new(0);

pub(in crate::presentation) fn recorded() -> u64 {
    RECORDED_PASSES.load(Relaxed)
}

fn disable_pass(sharpener: Sharpener, why: String) {
    if DISABLED[sharpener.index()].set(why.clone()).is_ok() {
        tracing::warn!(
            "sharpening: {} given up for the run; the upscaled picture is not sharpened by it: {why}",
            sharpener.name()
        );
    }
}

fn disabled(sharpener: Sharpener) -> Option<&'static String> {
    DISABLED[sharpener.index()].get()
}

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)]
struct Config {
    detect_ratio: f32,
    detect_thres: f32,
    min_contrast_ratio: f32,
    ratio_norm: f32,
    contrast_boost: f32,
    eps: f32,
    sharp_start_y: f32,
    sharp_scale_y: f32,
    sharp_strength_min: f32,
    sharp_strength_scale: f32,
    sharp_limit_min: f32,
    sharp_limit_scale: f32,
    scale: [f32; 2],
    dst_norm: [f32; 2],
    src_norm: [f32; 2],
    input_viewport: [u32; 4],
    output_viewport: [u32; 4],
    reserved: [f32; 2],
}

const ROOT_CONSTANT_COUNT: u32 = (size_of::<Config>() / 4) as u32;
const _: () = assert!(ROOT_CONSTANT_COUNT == 28);

type Words = [u32; ROOT_CONSTANT_COUNT as usize];

impl Config {
    fn words(&self) -> Words {
        unsafe { std::mem::transmute::<Config, Words>(*self) }
    }
}

fn compute_constants(sharpness: f32, width: u32, height: u32, hdr: bool) -> Config {
    let slider = sharpness.clamp(0.0, 1.0) - 0.5;
    let (max_scale, min_scale, limit_scale) = if slider >= 0.0 {
        (1.25, 1.25, 1.25)
    } else {
        (1.75, 1.0, 1.0)
    };
    let (detect_thres, min_contrast, max_contrast, start_y, end_y) = if hdr {
        (32.0 / 1024.0, 1.5, 5.0, 0.3, 0.5)
    } else {
        (64.0 / 1024.0, 2.0, 10.0, 0.45, 0.9)
    };
    let (strength_min, strength_max, limit_min, limit_max) = if hdr {
        (
            (0.4 + slider * min_scale * 1.1f32).max(0.0),
            2.2 + slider * max_scale * 1.8,
            (0.10 + slider * limit_scale * 0.28f32).max(0.06),
            0.6 + slider * limit_scale * 0.6,
        )
    } else {
        (
            (0.4 + slider * min_scale * 1.2f32).max(0.0),
            1.6 + slider * max_scale * 1.8,
            (0.14 + slider * limit_scale * 0.32f32).max(0.1),
            0.5 + slider * limit_scale * 0.6,
        )
    };
    let norm = [1.0 / width as f32, 1.0 / height as f32];
    Config {
        detect_ratio: 2.0 * 1127.0 / 1024.0,
        detect_thres,
        min_contrast_ratio: min_contrast,
        ratio_norm: 1.0 / (max_contrast - min_contrast),
        contrast_boost: 1.0,
        eps: 1.0 / 255.0,
        sharp_start_y: start_y,
        sharp_scale_y: 1.0 / (end_y - start_y),
        sharp_strength_min: strength_min,
        sharp_strength_scale: strength_max - strength_min,
        sharp_limit_min: limit_min,
        sharp_limit_scale: limit_max - limit_min,
        scale: [1.0, 1.0],
        dst_norm: norm,
        src_norm: norm,
        input_viewport: [0, 0, width, height],
        output_viewport: [0, 0, width, height],
        reserved: [0.0; 2],
    }
}

fn assemble_hlsl(hdr: bool) -> String {
    let options = format!(
        "#define NIS_SCALER 0\n#define NIS_VIEWPORT_SUPPORT 1\n#define NIS_HDR_MODE {}\n#define NIS_CLAMP_OUTPUT {}\n\
         #define NIS_BLOCK_WIDTH {BLOCK}\n#define NIS_BLOCK_HEIGHT {BLOCK}\n#define NIS_THREAD_GROUP_SIZE {THREADS}\n",
        u8::from(hdr),
        u8::from(!hdr)
    );
    options + &NIS_MAIN.replacen("#include \"NIS_Scaler.h\"", NIS_SCALER, 1)
}

fn shader_source(sharpener: Sharpener, hdr: bool) -> String {
    match sharpener {
        Sharpener::Nis => assemble_hlsl(hdr),
        Sharpener::Cas => cas::source(hdr),
        Sharpener::Rcas => rcas::source(hdr),
    }
}

fn constants_for(
    sharpener: Sharpener,
    strength: f32,
    width: u32,
    height: u32,
    hdr: bool,
) -> (Words, u32) {
    match sharpener {
        Sharpener::Nis => (
            compute_constants(strength, width, height, hdr).words(),
            BLOCK,
        ),
        Sharpener::Cas => (cas::setup(strength, width, height), cas::TILE),
        Sharpener::Rcas => (rcas::setup(strength, width, height), rcas::TILE),
    }
}

type Shape = (u64, u32, DXGI_FORMAT);

struct SharpenPass {
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    root: ID3D12RootSignature,
    pipelines: [OnceLock<Option<ID3D12PipelineState>>; PIPELINES],
    copy: Mutex<Option<Scratch>>,
    refused: Mutex<Option<(Shape, Rest)>>,
}

struct Scratch {
    texture: ID3D12Resource,
    shape: Shape,
}

unsafe impl Send for SharpenPass {}
unsafe impl Sync for SharpenPass {}

static PASS: OnceLock<Option<SharpenPass>> = OnceLock::new();

const IDLE_FRAMES: u64 = 240;
static TRIMMED_AT: AtomicU64 = AtomicU64::new(0);

fn idle_since(last: u64, now: u64) -> bool {
    last != 0 && now.saturating_sub(last) > IDLE_FRAMES
}

pub(crate) fn trim_idle() {
    let last = LAST_REQUEST.load(Relaxed);
    if TRIMMED_AT.load(Relaxed) == last || !idle_since(last, crate::submission::frame::current()) {
        return;
    }
    TRIMMED_AT.store(last, Relaxed);
    let Some(Some(pass)) = PASS.get() else { return };
    let mut copy = pass.copy.lock().unwrap_or_else(|e| e.into_inner());
    if idle_since(LAST_REQUEST.load(Relaxed), crate::submission::frame::current())
        && let Some(target) = copy.take()
    {
        drop(copy);
        drop(target);
        tracing::debug!("sharpening: no request for {IDLE_FRAMES} frames; its copy of the output released");
    }
}

fn ensure_sharpener(device: &ID3D12Device) -> Option<&'static SharpenPass> {
    PASS.get_or_init(|| {
        SharpenPass::new(device)
            .map_err(|e| {
                for sharpener in Sharpener::ALL {
                    disable_pass(sharpener, format!("its heap or root signature ({e})"));
                }
            })
            .ok()
    })
    .as_ref()
}

struct Prepared<'a> {
    pipeline: &'a ID3D12PipelineState,
    copy: ID3D12Resource,
    desc: D3D12_RESOURCE_DESC,
    constants: Words,
    tile: u32,
}

impl SharpenPass {
    fn new(device: &ID3D12Device) -> windows::core::Result<SharpenPass> {
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let range = |kind, at| D3D12_DESCRIPTOR_RANGE {
            RangeType: kind,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: at,
        };
        let ranges = [
            range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 0),
            range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 1),
        ];
        let params = [
            crate::host::root_param_constants(0, ROOT_CONSTANT_COUNT),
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
        let sampler =
            crate::pipeline::sampler_order::layer_linear_clamp(D3D12_SHADER_VISIBILITY_ALL);
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
            let blob = blob.ok_or_else(windows::core::Error::empty)?;
            let bytes = std::slice::from_raw_parts(
                blob.GetBufferPointer().cast::<u8>(),
                blob.GetBufferSize(),
            );
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes)?;
            let views: ID3D12DescriptorHeap =
                device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: VIEW_RING_SIZE,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })?;
            crate::memory::host_pools::descriptor_heap(device, &views);
            Ok(SharpenPass {
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                views,
                next: AtomicU32::new(0),
                root,
                pipelines: [const { OnceLock::new() }; PIPELINES],
                copy: Mutex::new(None),
                refused: Mutex::new(None),
            })
        }
    }

    fn select_pipeline(
        &self,
        device: &ID3D12Device,
        sharpener: Sharpener,
        hdr: bool,
    ) -> Option<&ID3D12PipelineState> {
        let at = sharpener.pipeline(hdr);
        if PREWARMING[at].load(Acquire) {
            return self.pipelines[at].get().and_then(Option::as_ref);
        }
        self.pipelines[at]
            .get_or_init(|| {
                let made = self.build_pipeline(device, sharpener, hdr);
                made.map_err(|e| disable_pass(sharpener, format!("its pipeline, HDR {hdr} ({e})")))
                    .ok()
            })
            .as_ref()
    }

    fn build_pipeline(
        &self,
        device: &ID3D12Device,
        sharpener: Sharpener,
        hdr: bool,
    ) -> windows::core::Result<ID3D12PipelineState> {
        use windows::core::s;
        let code = crate::host::compile(&shader_source(sharpener, hdr), s!("main"), s!("cs_5_1"))?;
        unsafe {
            crate::diag::start_memory::watch(
                crate::diag::start_memory::Made::Own,
                || "the sharpening pass's pipeline".to_owned(),
                || {
                    device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                        pRootSignature: std::mem::transmute_copy(&self.root),
                        CS: D3D12_SHADER_BYTECODE {
                            pShaderBytecode: code.as_ptr().cast(),
                            BytecodeLength: code.len(),
                        },
                        ..Default::default()
                    })
                },
            )
        }
    }

    fn ensure_copy_texture(
        &self,
        device: &ID3D12Device,
        desc: &D3D12_RESOURCE_DESC,
        sharpener: Sharpener,
        hdr: bool,
    ) -> Option<ID3D12Resource> {
        let mut copy = self.copy.lock().unwrap_or_else(|e| e.into_inner());
        if STRENGTH_BITS.load(Acquire) == 0 {
            return None;
        }
        let shape = (desc.Width, desc.Height, desc.Format);
        if let Some(c) = copy.as_ref()
            && c.shape == shape
        {
            return Some(c.texture.clone());
        }
        let mut refused = self.refused.lock().unwrap_or_else(|e| e.into_inner());
        let before = refused.filter(|(what, _)| *what == shape).map(|(_, rest)| rest);
        if before.is_some_and(|rest| !rest.over(Instant::now())) {
            return None;
        }
        if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
            || desc.DepthOrArraySize != 1
            || desc.SampleDesc.Count != 1
        {
            disable_pass(
                sharpener,
                format!("the output is no plain 2D texture ({desc:?})"),
            );
            return None;
        }
        if !supports_sample_and_store(device, desc.Format) {
            disable_pass(
                sharpener,
                format!(
                    "the output's format {} cannot be sampled and stored by shaders on this host",
                    desc.Format.0
                ),
            );
            return None;
        }
        let made_desc = D3D12_RESOURCE_DESC {
            MipLevels: 1,
            Alignment: 0,
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_NONE,
            ..*desc
        };
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        let result = unsafe {
            device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &made_desc,
                D3D12_RESOURCE_STATE_COMMON,
                None,
                &mut made,
            )
        };
        let made = match (result, made) {
            (Ok(()), Some(t)) => t,
            (result, _) => {
                let why = format!(
                    "a copy of the output ({}x{}, format {}: {result:?})",
                    desc.Width, desc.Height, desc.Format.0
                );
                if asked_again::on() {
                    let rest = Rest::after(before, Instant::now());
                    tracing::warn!(refusals = rest.times(), "sharpening: {why} could not be made, it is asked for again later");
                    *refused = Some((shape, rest));
                } else {
                    disable_pass(sharpener, why);
                }
                return None;
            }
        };
        *refused = None;
        crate::memory::host_pools::committed(
            crate::memory::host_pools::Pool::Sharpen,
            &heap,
            &made,
        );
        COPIES_CREATED.fetch_add(1, Relaxed);
        tracing::info!(
            size = format_args!("{}x{}", desc.Width, desc.Height),
            format = desc.Format.0,
            mode = if hdr { "linear HDR" } else { "SDR" },
            strength = strength(),
            "sharpening: {} on the upscaled picture; a copy of the output made for its size and format",
            sharpener.name()
        );
        let old = copy.replace(Scratch { texture: made.clone(), shape });
        drop(copy);
        drop(old);
        Some(made)
    }

    fn prepare(
        &self,
        device: &ID3D12Device,
        sharpener: Sharpener,
        hdr: bool,
        strength: f32,
        output: &ID3D12Resource,
    ) -> Option<Prepared<'_>> {
        let pipeline = self.select_pipeline(device, sharpener, hdr)?;
        let desc = unsafe { output.GetDesc() };
        let copy = self.ensure_copy_texture(device, &desc, sharpener, hdr)?;
        let (constants, tile) =
            constants_for(sharpener, strength, desc.Width as u32, desc.Height, hdr);
        Some(Prepared {
            pipeline,
            copy,
            desc,
            constants,
            tile,
        })
    }

    fn encode(
        &self,
        device: &ID3D12Device,
        l: &ID3D12GraphicsCommandList,
        output: &ID3D12Resource,
        p: &Prepared<'_>,
    ) {
        let slot = self.next.fetch_add(1, Relaxed) % (VIEW_RING_SIZE / 2) * 2;
        let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: self.cpu + ((slot + at) * self.step) as usize,
        };
        let read = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: p.desc.Format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                    ..Default::default()
                },
            },
        };
        let write = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: p.desc.Format,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_UAV {
                    MipSlice: 0,
                    PlaneSlice: 0,
                },
            },
        };
        let location = |texture: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(texture) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                SubresourceIndex: 0,
            },
        };
        let copy = &p.copy;
        let [output_there, output_back] = crate::submission::barriers::around(
            output,
            MIP0_RANGE,
            LAYOUT_UNORDERED_ACCESS,
            ACCESS_COPY_SOURCE,
        );
        let [copy_there, copy_back] =
            crate::submission::barriers::around(copy, MIP0_RANGE, LAYOUT_COMMON, ACCESS_COPY_DEST);
        let (width, height) = (p.desc.Width as u32, p.desc.Height);
        unsafe {
            device.CreateShaderResourceView(copy, Some(&read), cpu(0));
            crate::diag::view_targets::record_descriptor_write(
                cpu(0),
                Some(copy),
                "as the sharpener's view of its copy of the upscaled picture",
            );
            device.CreateUnorderedAccessView(output, None::<&ID3D12Resource>, Some(&write), cpu(1));
            crate::diag::view_targets::record_descriptor_write(
                cpu(1),
                Some(output),
                "as the sharpener's view of the upscaled picture",
            );
            crate::submission::barriers::record_textures(l, &[output_there, copy_there]);
            l.CopyTextureRegion(&location(copy), 0, 0, 0, &location(output), None);
            crate::submission::barriers::record_textures(l, &[output_back, copy_back]);
            l.SetDescriptorHeaps(&[Some(self.views.clone())]);
            l.SetComputeRootSignature(&self.root);
            l.SetPipelineState(p.pipeline);
            l.SetComputeRoot32BitConstants(0, ROOT_CONSTANT_COUNT, p.constants.as_ptr().cast(), 0);
            l.SetComputeRootDescriptorTable(
                1,
                D3D12_GPU_DESCRIPTOR_HANDLE {
                    ptr: self.gpu + u64::from(slot * self.step),
                },
            );
            l.Dispatch(width.div_ceil(p.tile), height.div_ceil(p.tile), 1);
        }
    }
}

pub(crate) fn supports_sample_and_store(device: &ID3D12Device, format: DXGI_FORMAT) -> bool {
    let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT {
        Format: format,
        ..Default::default()
    };
    let asked = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_FORMAT_SUPPORT,
            (&raw mut support).cast(),
            size_of_val(&support) as u32,
        )
    };
    asked.is_ok()
        && support.Support1.0 & D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE.0 != 0
        && support.Support1.0 & D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0 != 0
        && support.Support2.0 & D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE.0 != 0
}

pub(crate) struct Ready {
    pass: &'static SharpenPass,
    prepared: Prepared<'static>,
    output: ID3D12Resource,
    sharpener: Sharpener,
}

static PREWARMING: [AtomicBool; PIPELINES] = [const { AtomicBool::new(false) }; PIPELINES];

fn prewarm_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_SHARPEN_PREWARM").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "sharpening: its pipeline prepared on a thread of its own when the title makes its upscaler, so its shader \
             is never compiled on the thread that records the frame (COROQ_SHARPEN_PREWARM: on unless 0)"
        );
        on
    })
}

pub(crate) fn prewarm_in_background(by: u32, hdr: bool) {
    static STARTED: [AtomicBool; PIPELINES] = [const { AtomicBool::new(false) }; PIPELINES];
    let strength = strength();
    let Some(sharpener) = pass_for(by, strength, wanted()) else { return };
    if disabled(sharpener).is_some() || !prewarm_on() {
        return;
    }
    let at = sharpener.pipeline(hdr);
    if STARTED[at].swap(true, Relaxed) {
        return;
    }
    PREWARMING[at].store(true, Release);
    let spawned = std::thread::Builder::new().name("coroq-sharpen-prewarm".into()).spawn(move || {
        let began = std::time::Instant::now();
        let ready = crate::host::host()
            .and_then(|host| ensure_sharpener(&host.device).map(|pass| (host, pass)))
            .and_then(|(host, pass)| {
                pass.pipelines[at]
                    .get_or_init(|| {
                        let made = pass.build_pipeline(&host.device, sharpener, hdr);
                        made.map_err(|e| disable_pass(sharpener, format!("its pipeline, HDR {hdr} ({e})"))).ok()
                    })
                    .as_ref()
            })
            .is_some();
        PREWARMING[at].store(false, Release);
        tracing::info!(
            ready,
            sharpener = sharpener.name(),
            hdr,
            ms = began.elapsed().as_millis() as u64,
            "sharpening: pipeline prepared ahead of the first pass"
        );
    });
    if spawned.is_err() {
        PREWARMING[at].store(false, Release);
        STARTED[at].store(false, Relaxed);
    }
}

fn prepare_pass(output: *mut c_void, hdr: bool, strength: f32, sharpener: Sharpener) -> Option<Ready> {
    if disabled(sharpener).is_some() {
        return None;
    }
    let output = unsafe { ID3D12Resource::from_raw_borrowed(&output) }?;
    let host = crate::host::host()?;
    let pass = ensure_sharpener(&host.device)?;
    let prepared = pass.prepare(&host.device, sharpener, hdr, strength, output)?;
    Some(Ready { pass, prepared, output: output.clone(), sharpener })
}

pub(crate) fn prepare_for_fsr(output: *mut c_void, hdr: bool) -> Option<Ready> {
    LAST_REQUEST.store(crate::submission::frame::current().max(1), Relaxed);
    HDR.store(hdr, Relaxed);
    let strength = strength();
    let sharpener = pass_for(dlss::FSR, strength, wanted())?;
    prepare_pass(output, hdr, strength, sharpener)
}

pub(crate) fn record_ready(list: &HostList, state: &mut crate::submission::draw::State, ready: Ready) {
    let _native = list.list.native_section();
    let Some(host) = crate::host::host() else {
        return;
    };
    crate::diag::card_time::own(
        list,
        match ready.sharpener {
            Sharpener::Nis => "layer: NIS sharpening of the upscaled picture",
            Sharpener::Cas => "layer: CAS sharpening of the upscaled picture",
            Sharpener::Rcas => "layer: RCAS sharpening of the upscaled picture",
        },
    );
    #[cfg(feature = "diagnostics")]
    list.note_op(|| {
        format!(
            "{} sharpening (ours): the upscaled output copied, sharpened back into it",
            ready.sharpener.name()
        )
    });
    ready.pass.encode(&host.device, &list.list, &ready.output, &ready.prepared);
    list.keep(&ready.prepared.copy);
    state.after_foreign(list);
    RECORDED_PASSES.fetch_add(1, Relaxed);
}

pub(crate) fn record(
    list: &HostList,
    state: &mut crate::submission::draw::State,
    output: *mut c_void,
    hdr: bool,
    by: u32,
) {
    LAST_REQUEST.store(crate::submission::frame::current().max(1), Relaxed);
    HDR.store(hdr, Relaxed);
    let strength = strength();
    let Some(sharpener) = pass_for(by, strength, wanted()) else {
        return;
    };
    if let Some(ready) = prepare_pass(output, hdr, strength, sharpener) {
        record_ready(list, state, ready);
    }
}

#[cfg(test)]
pub(super) fn draw_on(list: &ID3D12GraphicsCommandList, output: &ID3D12Resource, sharpener: Sharpener, hdr: bool, strength: f32) {
    ask(strength.into());
    let ready = prepare_pass(output.as_raw(), hdr, strength, sharpener).expect("the pass is ready");
    let host = crate::host::host().expect("a card");
    ready.pass.encode(&host.device, list, &ready.output, &ready.prepared);
}

pub fn status() -> String {
    let strength = strength();
    if strength <= 0.0 {
        return "Off.".to_owned();
    }
    let upscaler = dlss::upscaler();
    let Some(s) = pass_for(upscaler, strength, wanted()) else {
        return match upscaler {
            dlss::FSR => "FSR's own sharpening (RCAS).".to_owned(),
            _ => "The title's own upscaler is not sharpened.".to_owned(),
        };
    };
    if let Some(why) = disabled(s) {
        let fallback = if upscaler == dlss::FSR { " Using FSR's own RCAS." } else { "" };
        return format!("{} failed: {why}.{fallback}", s.name());
    }
    let backend = match upscaler {
        dlss::DLSS => "DLSS",
        dlss::FSR => "FSR",
        _ => "XeSS",
    };
    if LAST_REQUEST.load(Relaxed) != 0 {
        let mode = if HDR.load(Relaxed) { "linear HDR" } else { "SDR" };
        format!("{} on {backend}'s picture ({mode}).", s.name())
    } else {
        format!("{} on {backend}'s picture.", s.name())
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) {
    if LAST_REQUEST.load(Relaxed) == 0 {
        return;
    }
    let sharpener = wanted();
    tracing::debug!(
        "  sharpening ({} on the upscaled picture) per frame: {:.2} passes; strength {:.2}; since the start {} copies of \
         the output made{}",
        sharpener.name(),
        RECORDED_PASSES.swap(0, Relaxed) as f64 / frames,
        strength(),
        COPIES_CREATED.load(Relaxed),
        disabled(sharpener).map_or(String::new(), |why| format!("; given up: {why}")),
    );
}

#[cfg(test)]
mod idle_tests {
    use super::{IDLE_FRAMES, idle_since};

    #[test]
    fn an_idle_copy_goes_only_after_the_idle_frames() {
        assert!(!idle_since(0, 10_000));
        assert!(!idle_since(100, 100 + IDLE_FRAMES));
        assert!(idle_since(100, 101 + IDLE_FRAMES));
        assert!(!idle_since(500, 100));
    }
}

#[cfg(test)]
mod refused_tests {
    use std::time::Duration;

    use super::*;
    use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

    fn plays() {
        crate::host::install_warp();
        let host = crate::host::host().expect("the software card");
        STRENGTH_BITS.store(0.5f32.to_bits(), Release);
        let desc = |side: u32| D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: side.into(),
            Height: side,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let output = crate::presentation::framegen::dlssfg::texture(&desc(64), D3D12_RESOURCE_STATE_COMMON).expect("an output");
        let pass = ensure_sharpener(&host.device).expect("the pass");
        let refused = || pass.ensure_copy_texture(&host.device, &desc(0), Sharpener::Nis, false).is_none();
        let times = || pass.refused.lock().unwrap().map_or(0, |(_, rest)| rest.times());
        let on = asked_again::on();
        assert!(refused() && refused(), "a picture without a side");
        assert_eq!(times(), u32::from(on), "it is not asked for at each frame");
        std::thread::sleep(Duration::from_millis(250));
        assert!(refused());
        assert_eq!(times(), 2 * u32::from(on));
        assert_eq!(prepare_pass(output.as_raw(), false, 0.5, Sharpener::Nis).is_some(), on, "the picture is sharpened");
    }

    #[test]
    fn a_copy_that_could_not_be_made_does_not_end_the_sharpening() {
        if is_the_child() {
            return plays();
        }
        for first in ["200", "0"] {
            let name = "a_copy_that_could_not_be_made_does_not_end_the_sharpening";
            let output = a_process_for(module_path!(), name, true).env("COROQ_REFUSED_AGAIN_MS", first).output().expect("a process of its own");
            let [said, failed] = [&output.stdout, &output.stderr].map(|s| String::from_utf8_lossy(s).into_owned());
            assert!(output.status.success() && said.contains("1 passed"), "{first}: {said}{failed}");
        }
    }
}
