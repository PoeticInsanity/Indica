// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::Mutex;

use windows::Win32::Foundation::{E_ACCESSDENIED, E_NOINTERFACE};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};
use windows::core::{BOOL, Error, GUID, HRESULT, Interface};
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

use super::program;
use super::sheet::{Feature, Features, Offer, Sheet};
use crate::submission::indirect::GROUPS_PER_PART;

type Table = ID3D12Device10_Vtbl;

const TIGHT_ALIGNMENT: D3D12_FEATURE = D3D12_FEATURE(54);
const OPTIONS22: D3D12_FEATURE = D3D12_FEATURE(65);
const BYTE_OFFSET_VIEWS: usize = 1;
const MOST_GROUPS: usize = 2;
const HIGHEST_MODEL: i32 = 0x69;
const LOWEST_MODEL: i32 = 0x60;
const RAY_TRACING: i32 = 10;
const RAYS_IN_ORDERS: i32 = 11;
const VOLUME_TILES: i32 = 3;

#[derive(Clone, Copy)]
struct Kept {
    table: usize,
    real: &'static Table,
    offer: Offer,
}

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

fn kept(this: *mut c_void) -> Kept {
    let table = unsafe { *(this as *const usize) };
    let all = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    *all.iter().find(|kept| kept.table == table).or(all.first()).expect("a posed device")
}

fn eighth(table: &Table) -> &ID3D12Device8_Vtbl {
    &table.base__.base__
}

fn fifth(table: &Table) -> &ID3D12Device5_Vtbl {
    &eighth(table).base__.base__.base__
}

fn fourth(table: &Table) -> &ID3D12Device4_Vtbl {
    &fifth(table).base__
}

fn second(table: &Table) -> &ID3D12Device2_Vtbl {
    &fourth(table).base__.base__
}

fn first(table: &Table) -> &ID3D12Device_Vtbl {
    &second(table).base__.base__
}

pub(super) unsafe fn replace<T: 'static>(object: *mut c_void, change: impl FnOnce(&mut T, &'static T)) -> windows::core::Result<()> {
    let table = unsafe { *(object as *const *mut T) };
    let words = size_of::<T>() / size_of::<usize>();
    let copy: &'static mut [usize] = Box::leak(vec![0usize; words].into_boxed_slice());
    let mut old = 0;
    unsafe {
        std::ptr::copy_nonoverlapping(table as *const usize, copy.as_mut_ptr(), words);
        if VirtualProtect(table.cast(), size_of::<T>(), PAGE_READWRITE, &mut old) == 0 {
            return Err(Error::new(E_ACCESSDENIED, "card simulation: a method table cannot be written"));
        }
        change(&mut *table, &*copy.as_ptr().cast::<T>());
        VirtualProtect(table.cast(), size_of::<T>(), old, &mut old);
    }
    Ok(())
}

fn told<T: Default>(device: &ID3D12Device, feature: D3D12_FEATURE) -> T {
    let mut data = T::default();
    let asked = unsafe { device.CheckFeatureSupport(feature, (&raw mut data).cast(), size_of::<T>() as u32) };
    if asked.is_ok() { data } else { T::default() }
}

fn shader_model(device: &ID3D12Device) -> i32 {
    (LOWEST_MODEL..=HIGHEST_MODEL)
        .rev()
        .find_map(|model| {
            let mut data = D3D12_FEATURE_DATA_SHADER_MODEL { HighestShaderModel: D3D_SHADER_MODEL(model) };
            let asked = unsafe {
                device.CheckFeatureSupport(D3D12_FEATURE_SHADER_MODEL, (&raw mut data).cast(), size_of_val(&data) as u32)
            };
            asked.is_ok().then_some(data.HighestShaderModel.0)
        })
        .unwrap_or(0)
}

pub(super) fn offered(device: &ID3D12Device) -> Offer {
    let base: D3D12_FEATURE_DATA_D3D12_OPTIONS = told(device, D3D12_FEATURE_D3D12_OPTIONS);
    let waves: D3D12_FEATURE_DATA_D3D12_OPTIONS1 = told(device, D3D12_FEATURE_D3D12_OPTIONS1);
    let third: D3D12_FEATURE_DATA_D3D12_OPTIONS3 = told(device, D3D12_FEATURE_D3D12_OPTIONS3);
    let half: D3D12_FEATURE_DATA_D3D12_OPTIONS4 = told(device, D3D12_FEATURE_D3D12_OPTIONS4);
    let rays: D3D12_FEATURE_DATA_D3D12_OPTIONS5 = told(device, D3D12_FEATURE_D3D12_OPTIONS5);
    let rates: D3D12_FEATURE_DATA_D3D12_OPTIONS6 = told(device, D3D12_FEATURE_D3D12_OPTIONS6);
    let mesh: D3D12_FEATURE_DATA_D3D12_OPTIONS7 = told(device, D3D12_FEATURE_D3D12_OPTIONS7);
    let atomics: D3D12_FEATURE_DATA_D3D12_OPTIONS9 = told(device, D3D12_FEATURE_D3D12_OPTIONS9);
    let heap_atomics: D3D12_FEATURE_DATA_D3D12_OPTIONS11 = told(device, D3D12_FEATURE_D3D12_OPTIONS11);
    let barriers: D3D12_FEATURE_DATA_D3D12_OPTIONS12 = told(device, D3D12_FEATURE_D3D12_OPTIONS12);
    let textures: D3D12_FEATURE_DATA_D3D12_OPTIONS14 = told(device, D3D12_FEATURE_D3D12_OPTIONS14);
    let upload: D3D12_FEATURE_DATA_D3D12_OPTIONS16 = told(device, D3D12_FEATURE_D3D12_OPTIONS16);
    let heaps: D3D12_FEATURE_DATA_D3D12_OPTIONS19 = told(device, D3D12_FEATURE_D3D12_OPTIONS19);
    let memory: D3D12_FEATURE_DATA_ARCHITECTURE = told(device, D3D12_FEATURE_ARCHITECTURE);
    let [tight]: [i32; 1] = told(device, TIGHT_ALIGNMENT);
    let views: [i32; 4] = told(device, OPTIONS22);
    let features = [
        (Feature::Barriers, barriers.EnhancedBarriersSupported.as_bool()),
        (Feature::Casts, barriers.RelaxedFormatCastingSupported.as_bool()),
        (Feature::Mesh, mesh.MeshShaderTier != D3D12_MESH_SHADER_TIER_NOT_SUPPORTED),
        (Feature::Barycentrics, third.BarycentricsSupported.as_bool()),
        (Feature::Doubles, base.DoublePrecisionFloatShaderOps.as_bool()),
        (Feature::Native16, half.Native16BitShaderOpsSupported.as_bool()),
        (Feature::Small16, base.MinPrecisionSupport != D3D12_SHADER_MIN_PRECISION_SUPPORT_NONE),
        (Feature::StencilRef, base.PSSpecifiedStencilRefSupported.as_bool()),
        (Feature::OrderedViews, base.ROVsSupported.as_bool()),
        (Feature::TypedAtomics, atomics.AtomicInt64OnTypedResourceSupported.as_bool()),
        (Feature::GroupAtomics, atomics.AtomicInt64OnGroupSharedSupported.as_bool()),
        (Feature::HeapAtomics, heap_atomics.AtomicInt64OnDescriptorHeapResourceSupported.as_bool()),
        (Feature::TextureOps, textures.AdvancedTextureOpsSupported.as_bool()),
        (Feature::MsaaWrites, textures.WriteableMSAATexturesSupported.as_bool()),
        (Feature::UploadHeaps, upload.GPUUploadHeapSupported.as_bool()),
        (Feature::ByteOffsets, views[BYTE_OFFSET_VIEWS] != 0),
        (Feature::TightAlignment, tight != 0),
        (Feature::MoreRates, rates.AdditionalShadingRatesSupported.as_bool()),
    ];
    Offer {
        features: features.into_iter().fold(Features::NONE, |all, (feature, there)| all.with(feature, there)),
        shader_model: shader_model(device),
        ray_tracing: rays.RaytracingTier.0,
        resource_heaps: base.ResourceHeapTier.0,
        tiled: base.TiledResourcesTier.0,
        conservative: base.ConservativeRasterizationTier.0,
        shading_rates: rates.VariableShadingRateTier.0,
        feedback: mesh.SamplerFeedbackTier.0,
        waves: [waves.WaveLaneCountMin, waves.WaveLaneCountMax],
        samplers: [heaps.MaxSamplerDescriptorHeapSize, heaps.MaxSamplerDescriptorHeapSizeWithStaticSamplers],
        views: heaps.MaxViewDescriptorHeapSize,
        shared_memory: memory.UMA.as_bool(),
    }
}

pub(super) fn pose(device: &ID3D12Device, sheet: &Sheet) -> windows::core::Result<Option<(Offer, Offer)>> {
    let table = unsafe { *(device.as_raw() as *const usize) };
    let mut all = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if all.iter().any(|kept| kept.table == table) {
        return Ok(None);
    }
    if device.cast::<ID3D12Device10>()?.as_raw() != device.as_raw() {
        return Err(Error::new(E_NOINTERFACE, "card simulation: the device's newest interface is another object"));
    }
    let real = offered(device);
    let offer = real.met_by(&sheet.offer);
    unsafe {
        replace::<Table>(device.as_raw(), |posed, real| {
            all.push(Kept { table, real, offer });
            pose_calls(posed);
        })
    }?;
    Ok(Some((real, offer)))
}

fn pose_calls(posed: &mut Table) {
    posed.CreateCommittedResource3 = committed3;
    posed.CreatePlacedResource2 = placed2;
    posed.CreateReservedResource2 = reserved2;
    let eighth = &mut posed.base__.base__;
    eighth.CreateCommittedResource2 = committed2;
    eighth.CreatePlacedResource1 = placed1;
    let fifth = &mut eighth.base__.base__.base__;
    fifth.CreateStateObject = state_object;
    fifth.GetRaytracingAccelerationStructurePrebuildInfo = prebuild_info;
    let fourth = &mut fifth.base__;
    fourth.CreateCommittedResource1 = committed1;
    fourth.CreateHeap1 = heap1;
    fourth.CreateReservedResource1 = reserved1;
    let second = &mut fourth.base__.base__;
    second.CreatePipelineState = stream;
    let first = &mut second.base__.base__;
    first.CheckFeatureSupport = check_feature_support;
    first.CreateGraphicsPipelineState = graphics;
    first.CreateComputePipelineState = compute;
    first.CreateDescriptorHeap = descriptor_heap;
    first.CreateRootSignature = roots;
    first.CreateCommandSignature = orders;
    first.CreateHeap = heap;
    first.CreateCommittedResource = committed;
    first.CreatePlacedResource = placed;
    first.CreateReservedResource = reserved;
    first.GetCustomHeapProperties = custom_heap;
}

unsafe extern "system" fn check_feature_support(this: *mut c_void, feature: D3D12_FEATURE, data: *mut c_void, size: u32) -> HRESULT {
    let kept = kept(this);
    let told = unsafe { (first(kept.real).CheckFeatureSupport)(this, feature, data, size) };
    if told.is_ok() && !data.is_null() {
        unsafe { reduce(&kept.offer, feature, data, size as usize) };
    }
    told
}

unsafe fn reduce(offer: &Offer, feature: D3D12_FEATURE, data: *mut c_void, size: usize) {
    unsafe fn at<'a, T>(data: *mut c_void, size: usize) -> Option<&'a mut T> {
        if size >= size_of::<T>() { unsafe { data.cast::<T>().as_mut() } } else { None }
    }
    let has = |feature: Feature| BOOL::from(offer.features.has(feature));
    match feature {
        D3D12_FEATURE_D3D12_OPTIONS => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_D3D12_OPTIONS>(data, size) }) else { return };
            o.DoublePrecisionFloatShaderOps = has(Feature::Doubles);
            if !offer.features.has(Feature::Small16) {
                o.MinPrecisionSupport = D3D12_SHADER_MIN_PRECISION_SUPPORT_NONE;
            }
            o.TiledResourcesTier.0 = offer.tiled;
            o.PSSpecifiedStencilRefSupported = has(Feature::StencilRef);
            o.ROVsSupported = has(Feature::OrderedViews);
            o.ConservativeRasterizationTier.0 = offer.conservative;
            o.ResourceHeapTier.0 = offer.resource_heaps;
        }
        D3D12_FEATURE_D3D12_OPTIONS1 => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_D3D12_OPTIONS1>(data, size) }) else { return };
            [o.WaveLaneCountMin, o.WaveLaneCountMax] = offer.waves;
        }
        D3D12_FEATURE_D3D12_OPTIONS3 => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_D3D12_OPTIONS3>(data, size) }) else { return };
            o.BarycentricsSupported = has(Feature::Barycentrics);
        }
        D3D12_FEATURE_D3D12_OPTIONS4 => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_D3D12_OPTIONS4>(data, size) }) else { return };
            o.Native16BitShaderOpsSupported = has(Feature::Native16);
        }
        D3D12_FEATURE_D3D12_OPTIONS5 => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_D3D12_OPTIONS5>(data, size) }) else { return };
            o.RaytracingTier.0 = offer.ray_tracing;
        }
        D3D12_FEATURE_D3D12_OPTIONS6 => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_D3D12_OPTIONS6>(data, size) }) else { return };
            o.AdditionalShadingRatesSupported = has(Feature::MoreRates);
            o.VariableShadingRateTier.0 = offer.shading_rates;
            if offer.shading_rates < D3D12_VARIABLE_SHADING_RATE_TIER_2.0 {
                o.ShadingRateImageTileSize = 0;
            }
        }
        D3D12_FEATURE_D3D12_OPTIONS7 => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_D3D12_OPTIONS7>(data, size) }) else { return };
            if !offer.features.has(Feature::Mesh) {
                o.MeshShaderTier = D3D12_MESH_SHADER_TIER_NOT_SUPPORTED;
            }
            o.SamplerFeedbackTier.0 = offer.feedback;
        }
        D3D12_FEATURE_D3D12_OPTIONS9 => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_D3D12_OPTIONS9>(data, size) }) else { return };
            o.AtomicInt64OnTypedResourceSupported = has(Feature::TypedAtomics);
            o.AtomicInt64OnGroupSharedSupported = has(Feature::GroupAtomics);
            if !offer.features.has(Feature::Mesh) {
                o.MeshShaderPipelineStatsSupported = false.into();
                o.MeshShaderSupportsFullRangeRenderTargetArrayIndex = false.into();
                o.DerivativesInMeshAndAmplificationShadersSupported = false.into();
            }
        }
        D3D12_FEATURE_D3D12_OPTIONS11 => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_D3D12_OPTIONS11>(data, size) }) else { return };
            o.AtomicInt64OnDescriptorHeapResourceSupported = has(Feature::HeapAtomics);
        }
        D3D12_FEATURE_D3D12_OPTIONS12 => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_D3D12_OPTIONS12>(data, size) }) else { return };
            o.EnhancedBarriersSupported = has(Feature::Barriers);
            o.RelaxedFormatCastingSupported = has(Feature::Casts);
        }
        D3D12_FEATURE_D3D12_OPTIONS14 => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_D3D12_OPTIONS14>(data, size) }) else { return };
            o.AdvancedTextureOpsSupported = has(Feature::TextureOps);
            o.WriteableMSAATexturesSupported = has(Feature::MsaaWrites);
        }
        D3D12_FEATURE_D3D12_OPTIONS16 => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_D3D12_OPTIONS16>(data, size) }) else { return };
            o.GPUUploadHeapSupported = has(Feature::UploadHeaps);
        }
        D3D12_FEATURE_D3D12_OPTIONS19 => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_D3D12_OPTIONS19>(data, size) }) else { return };
            [o.MaxSamplerDescriptorHeapSize, o.MaxSamplerDescriptorHeapSizeWithStaticSamplers] = offer.samplers;
            o.MaxViewDescriptorHeapSize = offer.views;
        }
        D3D12_FEATURE_ARCHITECTURE | D3D12_FEATURE_ARCHITECTURE1 => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_ARCHITECTURE>(data, size) }) else { return };
            o.UMA = offer.shared_memory.into();
            o.CacheCoherentUMA = (offer.shared_memory && o.CacheCoherentUMA.as_bool()).into();
        }
        D3D12_FEATURE_SHADER_MODEL => {
            let Some(o) = (unsafe { at::<D3D12_FEATURE_DATA_SHADER_MODEL>(data, size) }) else { return };
            o.HighestShaderModel.0 = o.HighestShaderModel.0.min(offer.shader_model);
        }
        TIGHT_ALIGNMENT if !offer.features.has(Feature::TightAlignment) => {
            let Some(tier) = (unsafe { at::<i32>(data, size) }) else { return };
            *tier = 0;
        }
        OPTIONS22 => {
            let Some(o) = (unsafe { at::<[u32; MOST_GROUPS + 1]>(data, size) }) else { return };
            if !offer.features.has(Feature::ByteOffsets) {
                o[BYTE_OFFSET_VIEWS] = 0;
            }
            o[MOST_GROUPS] = o[MOST_GROUPS].min(GROUPS_PER_PART);
        }
        _ => {}
    }
}

unsafe fn code(offer: &Offer, program: &D3D12_SHADER_BYTECODE) -> Option<String> {
    if program.pShaderBytecode.is_null() || program.BytecodeLength == 0 {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(program.pShaderBytecode.cast::<u8>(), program.BytecodeLength) };
    program::missing(offer, bytes)
}

fn raster(offer: &Offer, mode: D3D12_CONSERVATIVE_RASTERIZATION_MODE) -> Option<String> {
    (mode == D3D12_CONSERVATIVE_RASTERIZATION_MODE_ON && offer.conservative == 0)
        .then(|| "conservative rasterization".to_owned())
}

unsafe fn graphics_why(offer: &Offer, desc: *const D3D12_GRAPHICS_PIPELINE_STATE_DESC) -> Option<String> {
    let desc = unsafe { desc.as_ref() }?;
    [&desc.VS, &desc.PS, &desc.DS, &desc.HS, &desc.GS]
        .into_iter()
        .find_map(|program| unsafe { code(offer, program) })
        .or_else(|| raster(offer, desc.RasterizerState.ConservativeRaster))
}

unsafe fn compute_why(offer: &Offer, desc: *const D3D12_COMPUTE_PIPELINE_STATE_DESC) -> Option<String> {
    unsafe { code(offer, &desc.as_ref()?.CS) }
}

fn part_shape(kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE) -> Option<(usize, usize)> {
    fn of<T>() -> Option<(usize, usize)> {
        Some((size_of::<T>(), align_of::<T>()))
    }
    match kind {
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE => of::<*const c_void>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_HS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_GS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_AS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS => of::<D3D12_SHADER_BYTECODE>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_STREAM_OUTPUT => of::<D3D12_STREAM_OUTPUT_DESC>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND => of::<D3D12_BLEND_DESC>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER => of::<D3D12_RASTERIZER_DESC>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER1 => of::<D3D12_RASTERIZER_DESC1>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER2 => of::<D3D12_RASTERIZER_DESC2>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL => of::<D3D12_DEPTH_STENCIL_DESC>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL1 => of::<D3D12_DEPTH_STENCIL_DESC1>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL2 => of::<D3D12_DEPTH_STENCIL_DESC2>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_INPUT_LAYOUT => of::<D3D12_INPUT_LAYOUT_DESC>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS => of::<D3D12_RT_FORMAT_ARRAY>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_DESC => of::<DXGI_SAMPLE_DESC>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CACHED_PSO => of::<D3D12_CACHED_PIPELINE_STATE>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VIEW_INSTANCING => of::<D3D12_VIEW_INSTANCING_DESC>(),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_MASK
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_IB_STRIP_CUT_VALUE
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PRIMITIVE_TOPOLOGY
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL_FORMAT
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_NODE_MASK
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_FLAGS => of::<u32>(),
        _ => None,
    }
}

pub(crate) unsafe fn parts(
    desc: &D3D12_PIPELINE_STATE_STREAM_DESC,
) -> impl Iterator<Item = (D3D12_PIPELINE_STATE_SUBOBJECT_TYPE, *mut u8)> + use<> {
    let (start, len) = (desc.pPipelineStateSubobjectStream.cast::<u8>(), desc.SizeInBytes);
    let mut at = 0;
    std::iter::from_fn(move || {
        if at + size_of::<i32>() > len {
            return None;
        }
        let kind = D3D12_PIPELINE_STATE_SUBOBJECT_TYPE(unsafe { start.add(at).cast::<i32>().read() });
        let (size, align) = part_shape(kind)?;
        let from = (at + size_of::<i32>()).next_multiple_of(align);
        at = (from + size).next_multiple_of(align_of::<*const c_void>());
        (from + size <= len).then(|| (kind, unsafe { start.add(from) }))
    })
}

unsafe fn stream_why(offer: &Offer, desc: *const D3D12_PIPELINE_STATE_STREAM_DESC) -> Option<String> {
    unsafe { parts(desc.as_ref()?) }.find_map(|(kind, inner)| match kind {
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_AS | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS
            if !offer.features.has(Feature::Mesh) =>
        {
            Some(Feature::Mesh.name().to_owned())
        }
        _ if is_program(kind) => unsafe { code(offer, &*inner.cast::<D3D12_SHADER_BYTECODE>()) },
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER => {
            raster(offer, unsafe { &*inner.cast::<D3D12_RASTERIZER_DESC>() }.ConservativeRaster)
        }
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER1 => {
            raster(offer, unsafe { &*inner.cast::<D3D12_RASTERIZER_DESC1>() }.ConservativeRaster)
        }
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER2 => {
            raster(offer, unsafe { &*inner.cast::<D3D12_RASTERIZER_DESC2>() }.ConservativeRaster)
        }
        _ => None,
    })
}

pub(crate) fn is_program(kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE) -> bool {
    matches!(
        kind,
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS
            | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS
            | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DS
            | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_HS
            | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_GS
            | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS
            | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_AS
            | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS
    )
}

unsafe fn state_object_why(offer: &Offer, desc: *const D3D12_STATE_OBJECT_DESC) -> Option<String> {
    let desc = unsafe { desc.as_ref() }?;
    let rays = [D3D12_STATE_OBJECT_TYPE_COLLECTION, D3D12_STATE_OBJECT_TYPE_RAYTRACING_PIPELINE];
    if rays.contains(&desc.Type) && offer.ray_tracing < RAY_TRACING {
        return Some("ray tracing".to_owned());
    }
    (0..desc.NumSubobjects as usize).find_map(|i| unsafe {
        let part = &*desc.pSubobjects.add(i);
        let library = (part.Type == D3D12_STATE_SUBOBJECT_TYPE_DXIL_LIBRARY).then(|| part.pDesc.cast::<D3D12_DXIL_LIBRARY_DESC>())?;
        code(offer, &library.as_ref()?.DXILLibrary)
    })
}

unsafe fn descriptors_why(offer: &Offer, desc: *const D3D12_DESCRIPTOR_HEAP_DESC) -> Option<String> {
    let desc = unsafe { desc.as_ref() }?;
    let (most, what) = match desc.Type {
        D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER => (offer.samplers[0], "samplers"),
        D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV => (offer.views, "views"),
        _ => return None,
    };
    let shown = desc.Flags.contains(D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE);
    (shown && most != 0 && desc.NumDescriptors > most)
        .then(|| format!("a heap of {} {what}, over the card's {most}", desc.NumDescriptors))
}

fn mesh_stages(offer: &Offer) -> Option<String> {
    (!offer.features.has(Feature::Mesh)).then(|| Feature::Mesh.name().to_owned())
}

unsafe fn roots_why(offer: &Offer, blob: *const c_void, length: usize) -> Option<String> {
    let why = mesh_stages(offer).filter(|_| !blob.is_null())?;
    let blob = unsafe { std::slice::from_raw_parts(blob.cast::<u8>(), length) };
    program::roots_name_mesh_stages(blob).then_some(why)
}

unsafe fn orders_why(offer: &Offer, desc: *const D3D12_COMMAND_SIGNATURE_DESC) -> Option<String> {
    let desc = unsafe { desc.as_ref() }?;
    (0..desc.NumArgumentDescs as usize).find_map(|i| match unsafe { &*desc.pArgumentDescs.add(i) }.Type {
        D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH_MESH => mesh_stages(offer),
        D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH_RAYS => (offer.ray_tracing < RAYS_IN_ORDERS).then(|| "ray tracing".to_owned()),
        _ => None,
    })
}

fn memory(offer: &Offer, kind: D3D12_HEAP_TYPE) -> Option<String> {
    (kind == D3D12_HEAP_TYPE_GPU_UPLOAD && !offer.features.has(Feature::UploadHeaps))
        .then(|| Feature::UploadHeaps.name().to_owned())
}

unsafe fn heap_why(offer: &Offer, desc: *const D3D12_HEAP_DESC) -> Option<String> {
    let desc = unsafe { desc.as_ref() }?;
    let denied = [D3D12_HEAP_FLAG_DENY_BUFFERS, D3D12_HEAP_FLAG_DENY_RT_DS_TEXTURES, D3D12_HEAP_FLAG_DENY_NON_RT_DS_TEXTURES]
        .into_iter()
        .filter(|&kind| desc.Flags.contains(kind))
        .count();
    let mixed = offer.resource_heaps < D3D12_RESOURCE_HEAP_TIER_2.0 && denied < 2;
    memory(offer, desc.Properties.Type)
        .or_else(|| mixed.then(|| "a heap for more than one kind of resource, with heaps of tier 1".to_owned()))
}

unsafe fn resource_why(offer: &Offer, heap: *const D3D12_HEAP_PROPERTIES, desc: *const D3D12_RESOURCE_DESC, casts: u32) -> Option<String> {
    if let Some(why) = unsafe { heap.as_ref() }.and_then(|heap| memory(offer, heap.Type)) {
        return Some(why);
    }
    let desc = unsafe { desc.as_ref() }?;
    if desc.SampleDesc.Count > 1
        && desc.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
        && !offer.features.has(Feature::MsaaWrites)
    {
        return Some(Feature::MsaaWrites.name().to_owned());
    }
    (casts > 0 && !offer.features.has(Feature::Casts)).then(|| Feature::Casts.name().to_owned())
}

unsafe fn reserved_why(offer: &Offer, desc: *const D3D12_RESOURCE_DESC, casts: u32) -> Option<String> {
    let volume = unsafe { desc.as_ref() }.is_some_and(|desc| desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D);
    if offer.tiled == 0 || volume && offer.tiled < VOLUME_TILES {
        return Some(format!("a tiled {}, with tiled resources of tier {}", if volume { "volume" } else { "resource" }, offer.tiled));
    }
    unsafe { resource_why(offer, std::ptr::null(), desc, casts) }
}

unsafe extern "system" fn custom_heap(this: *mut c_void, heap: *mut D3D12_HEAP_PROPERTIES, node: u32, kind: D3D12_HEAP_TYPE) {
    let kept = kept(this);
    unsafe { (first(kept.real).GetCustomHeapProperties)(this, heap, node, kind) };
    if kind == D3D12_HEAP_TYPE_GPU_UPLOAD
        && !kept.offer.shared_memory
        && let Some(heap) = unsafe { heap.as_mut() }
    {
        heap.MemoryPoolPreference = D3D12_MEMORY_POOL_L1;
    }
}

unsafe extern "system" fn prebuild_info(
    this: *mut c_void,
    inputs: *const D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS,
    info: *mut D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO,
) {
    let kept = kept(this);
    if kept.offer.ray_tracing >= RAY_TRACING {
        unsafe { (fifth(kept.real).GetRaytracingAccelerationStructurePrebuildInfo)(this, inputs, info) };
        return;
    }
    let _ = super::refused("the size of a ray tracing structure", "ray tracing");
    if let Some(info) = unsafe { info.as_mut() } {
        *info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
    }
}

macro_rules! refusing {
    ($($name:ident($($arg:ident: $ty:ty),*), $what:literal, |$offer:ident| $why:expr, |$real:ident| $call:expr;)*) => {$(
        unsafe extern "system" fn $name(this: *mut c_void, $($arg: $ty,)* iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
            let kept = kept(this);
            let ($offer, $real) = (&kept.offer, kept.real);
            let why: Option<String> = unsafe { $why };
            let Some(why) = why else { return unsafe { ($call)(this, $($arg,)* iid, out) } };
            if !out.is_null() {
                unsafe { out.write(std::ptr::null_mut()) };
            }
            super::refused($what, &why)
        }
    )*};
}

type Heap = *const D3D12_HEAP_PROPERTIES;
type Shape = *const D3D12_RESOURCE_DESC;
type Shape1 = *const D3D12_RESOURCE_DESC1;
type Clear = *const D3D12_CLEAR_VALUE;
type Formats = *const DXGI_FORMAT;

refusing! {
    graphics(desc: *const D3D12_GRAPHICS_PIPELINE_STATE_DESC), "a graphics pipeline",
        |offer| graphics_why(offer, desc), |real| first(real).CreateGraphicsPipelineState;
    compute(desc: *const D3D12_COMPUTE_PIPELINE_STATE_DESC), "a compute pipeline",
        |offer| compute_why(offer, desc), |real| first(real).CreateComputePipelineState;
    stream(desc: *const D3D12_PIPELINE_STATE_STREAM_DESC), "a pipeline",
        |offer| stream_why(offer, desc), |real| second(real).CreatePipelineState;
    state_object(desc: *const D3D12_STATE_OBJECT_DESC), "a state object",
        |offer| state_object_why(offer, desc), |real| fifth(real).CreateStateObject;
    descriptor_heap(desc: *const D3D12_DESCRIPTOR_HEAP_DESC), "descriptors",
        |offer| descriptors_why(offer, desc), |real| first(real).CreateDescriptorHeap;
    roots(node: u32, blob: *const c_void, length: usize), "a root signature",
        |offer| roots_why(offer, blob, length), |real| first(real).CreateRootSignature;
    orders(desc: *const D3D12_COMMAND_SIGNATURE_DESC, root: *mut c_void), "the signature of indirect orders",
        |offer| orders_why(offer, desc), |real| first(real).CreateCommandSignature;
    heap(desc: *const D3D12_HEAP_DESC), "memory",
        |offer| heap_why(offer, desc), |real| first(real).CreateHeap;
    heap1(desc: *const D3D12_HEAP_DESC, session: *mut c_void), "memory",
        |offer| heap_why(offer, desc), |real| fourth(real).CreateHeap1;
    committed(heap: Heap, flags: D3D12_HEAP_FLAGS, desc: Shape, state: D3D12_RESOURCE_STATES, clear: Clear), "a resource",
        |offer| resource_why(offer, heap, desc, 0), |real| first(real).CreateCommittedResource;
    committed1(heap: Heap, flags: D3D12_HEAP_FLAGS, desc: Shape, state: D3D12_RESOURCE_STATES, clear: Clear,
        session: *mut c_void), "a resource",
        |offer| resource_why(offer, heap, desc, 0), |real| fourth(real).CreateCommittedResource1;
    committed2(heap: Heap, flags: D3D12_HEAP_FLAGS, desc: Shape1, state: D3D12_RESOURCE_STATES, clear: Clear,
        session: *mut c_void), "a resource",
        |offer| resource_why(offer, heap, desc.cast(), 0), |real| eighth(real).CreateCommittedResource2;
    committed3(heap: Heap, flags: D3D12_HEAP_FLAGS, desc: Shape1, layout: D3D12_BARRIER_LAYOUT, clear: Clear,
        session: *mut c_void, casts: u32, formats: Formats), "a resource",
        |offer| resource_why(offer, heap, desc.cast(), casts), |real| real.CreateCommittedResource3;
    placed(heap: *mut c_void, at: u64, desc: Shape, state: D3D12_RESOURCE_STATES, clear: Clear), "a placed resource",
        |offer| resource_why(offer, std::ptr::null(), desc, 0), |real| first(real).CreatePlacedResource;
    placed1(heap: *mut c_void, at: u64, desc: Shape1, state: D3D12_RESOURCE_STATES, clear: Clear), "a placed resource",
        |offer| resource_why(offer, std::ptr::null(), desc.cast(), 0), |real| eighth(real).CreatePlacedResource1;
    placed2(heap: *mut c_void, at: u64, desc: Shape1, layout: D3D12_BARRIER_LAYOUT, clear: Clear, casts: u32,
        formats: Formats), "a placed resource",
        |offer| resource_why(offer, std::ptr::null(), desc.cast(), casts), |real| real.CreatePlacedResource2;
    reserved(desc: Shape, state: D3D12_RESOURCE_STATES, clear: Clear), "a tiled resource",
        |offer| reserved_why(offer, desc, 0), |real| first(real).CreateReservedResource;
    reserved1(desc: Shape, state: D3D12_RESOURCE_STATES, clear: Clear, session: *mut c_void), "a tiled resource",
        |offer| reserved_why(offer, desc, 0), |real| fourth(real).CreateReservedResource1;
    reserved2(desc: Shape, layout: D3D12_BARRIER_LAYOUT, clear: Clear, session: *mut c_void, casts: u32,
        formats: Formats), "a tiled resource",
        |offer| reserved_why(offer, desc, casts), |real| real.CreateReservedResource2;
}
