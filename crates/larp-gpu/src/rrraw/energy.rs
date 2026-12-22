//! Raw-reflection host passes: the opaque/water/glass energy correction and
//! the shared compute-pass plumbing.
//!
//! Adapted from LMB v0.8.0 (larp-more-better) `rrraw/energy.rs`
//! (GPL-3.0-or-later; LMB credits Beer for raw reflection RR), with root
//! signatures built in code for Indica's D3D12 host.

use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use crate::host::HostList;

pub(crate) struct BufferSlice<'a> {
    pub(crate) resource: &'a ID3D12Resource,
    pub(crate) offset: u64,
    pub(crate) size: u32,
}

pub(crate) enum Constants<'a, T> {
    Cpu(T),
    Gpu(BufferSlice<'a>),
}

pub(crate) struct Inputs<'a> {
    pub(crate) samples: &'a ID3D12Resource,
    pub(crate) rays: &'a ID3D12Resource,
    pub(crate) ray_grid: [u32; 2],
    pub(crate) material: &'a ID3D12Resource,
    pub(crate) material_srv: Option<D3D12_SHADER_RESOURCE_VIEW_DESC>,
    pub(crate) exposure: &'a ID3D12Resource,
    pub(crate) exposure_srv: Option<D3D12_SHADER_RESOURCE_VIEW_DESC>,
}

pub(crate) struct Params<'a> {
    pub(crate) scales: Constants<'a, [f32; 2]>,
    pub(crate) frame: Constants<'a, [f32; 3]>,
    pub(crate) keep_mask: u16,
    pub(crate) force_unit_factor: f32,
    pub(crate) tint: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct PackedTarget<'a> {
    pub(crate) resource: &'a ID3D12Resource,
    pub(crate) format: DXGI_FORMAT,
}

const ROOT_CONSTANTS: u32 = 12;
const ROOT_SRVS: u32 = 6;
const ROOT_UAVS: u32 = 2;

pub(crate) const PACKING: &str = r#"
uint pack_title_rgb9e5(float3 color) {
    color = float3(color.r > 0.0 ? min(color.r, 65408.0) : 0.0,
                   color.g > 0.0 ? min(color.g, 65408.0) : 0.0,
                   color.b > 0.0 ? min(color.b, 65408.0) : 0.0);
    float peak = max(asfloat(0x37800000u), max(color.r, max(color.g, color.b)));
    uint bias_bits = (asuint(peak) + 0x07804000u) & 0x7f800000u;
    precise float3 mantissa = color + asfloat(bias_bits);
    uint3 m = asuint(mantissa) & 511u;
    uint exponent = (bias_bits << 4u) + 0x10000000u;
    return m.r | (m.g << 9u) | (m.b << 18u) | exponent;
}

float tint_scale(uint flags) {
    return asfloat(0x3f800000u | (flags >> 8u));
}
"#;

#[derive(Clone, Copy)]
pub(crate) struct RootSpec {
    pub(crate) constants: u32,
    pub(crate) srvs: u32,
    pub(crate) uavs: u32,
}

pub(crate) const ENERGY_ROOT: RootSpec = RootSpec {
    constants: ROOT_CONSTANTS,
    srvs: ROOT_SRVS,
    uavs: ROOT_UAVS,
};

fn root_ranges(spec: RootSpec) -> [D3D12_DESCRIPTOR_RANGE; 2] {
    let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: count,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: at,
    };
    [
        range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, spec.srvs, 0),
        range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, spec.uavs, spec.srvs),
    ]
}

fn root_params(spec: RootSpec, ranges: &[D3D12_DESCRIPTOR_RANGE; 2]) -> [D3D12_ROOT_PARAMETER; 2] {
    [
        crate::host::root_param_constants(0, spec.constants),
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
    ]
}

fn root_signature(device: &ID3D12Device, spec: RootSpec) -> windows::core::Result<ID3D12RootSignature> {
    let ranges = root_ranges(spec);
    crate::host::root_signature_from_params(device, &root_params(spec, &ranges))
}

static PASS: OnceLock<Result<ComputePass, &'static str>> = OnceLock::new();

fn pass() -> Result<&'static ComputePass, &'static str> {
    cached_pass(&PASS, ENERGY_ROOT, "", SOURCE)
}

fn blended_pass() -> Result<&'static ComputePass, &'static str> {
    static BLENDED: OnceLock<Result<ComputePass, &'static str>> = OnceLock::new();
    cached_pass(&BLENDED, ENERGY_ROOT, "#define RR_BLEND_UNIT 1\n", SOURCE)
}

pub(crate) fn prepare() -> Result<(), &'static str> {
    pass()?;
    blended_pass()?;
    Ok(())
}

fn params<'a, const N: usize>(
    value: Constants<'a, [f32; N]>,
    required: u32,
) -> Result<([u32; N], ReadView<'a>), &'static str> {
    match value {
        Constants::Cpu(values) => Ok((values.map(f32::to_bits), ReadView::Raw(None))),
        Constants::Gpu(slice) => {
            validate_slice(&slice, required)?;
            Ok(([0; N], ReadView::Raw(Some(slice))))
        }
    }
}

pub(crate) struct Plan<'a> {
    pass: &'static ComputePass,
    slot: DescriptorSlot,
    reads: [ReadView<'a>; 6],
    writes: [WriteView<'a>; 2],
    words: [u32; 12],
    groups: [u32; 2],
}

pub(crate) fn plan<'a>(
    inputs: Inputs<'a>,
    targets: [PackedTarget<'a>; 2],
    extent: [u32; 2],
    params: Params<'a>,
) -> Result<Plan<'a>, &'static str> {
    let blend = intermediate_blend(params.force_unit_factor);
    let (reads, writes, words) = bindings(inputs, targets, extent, params)?;
    let groups = groups(extent, 16);
    let pass = if blend { blended_pass()? } else { pass()? };
    let slot = pass.reserve(&reads, &writes)?;
    Ok(Plan {
        pass,
        slot,
        reads,
        writes,
        words,
        groups,
    })
}

impl Plan<'_> {
    pub(crate) fn record(self, list: &HostList) {
        let Self {
            pass,
            slot,
            reads,
            writes,
            words,
            groups,
        } = self;
        pass.record_reserved(list, slot, &reads, &writes, &words, groups, OutputState::Uav);
    }
}

fn opaque_inverse_rate(code: u16) -> f32 {
    match code {
        1..=3 => 4.0 / f32::from(code),
        _ => 1.0,
    }
}

fn intermediate_blend(blend: f32) -> bool {
    blend > 0.0 && blend < 1.0
}

pub(crate) fn tint_flags(scale: f32, enabled_bit: u32) -> Result<u32, &'static str> {
    if !(1.0..=1.3).contains(&scale) {
        return Err("raw reflection tint must be finite and in 1.0..=1.3");
    }
    let mantissa = scale.to_bits() & 0x007f_ffff;
    Ok((mantissa << 8) | (u32::from(mantissa != 0) << enabled_bit))
}

fn bindings<'a>(
    inputs: Inputs<'a>,
    targets: [PackedTarget<'a>; 2],
    extent: [u32; 2],
    settings: Params<'a>,
) -> Result<([ReadView<'a>; 6], [WriteView<'a>; 2], [u32; 12]), &'static str> {
    let blend = settings.force_unit_factor;
    if !(0.0..=1.0).contains(&blend) {
        return Err("raw reflection unit-factor blend must be finite and in 0.0..=1.0");
    }
    let tint = tint_flags(settings.tint, 4)?;
    check_extent(extent)?;
    check_texture(inputs.samples, extent, DXGI_FORMAT_R11G11B10_FLOAT)?;
    let half = inputs.ray_grid != extent;
    if half && inputs.ray_grid != extent.map(|n| n.div_ceil(2)) {
        return Err("raw energy ray grid is neither full nor half size");
    }
    check_texture(inputs.rays, inputs.ray_grid, DXGI_FORMAT_R32_UINT)?;
    let material = title_view(inputs.material, extent, inputs.material_srv)?;
    let exposure = title_view(inputs.exposure, [1, 1], inputs.exposure_srv)?;
    let outputs = packed_outputs(targets, extent)?;
    let gpu_scales = matches!(&settings.scales, Constants::Gpu(_));
    let gpu_frame = matches!(&settings.frame, Constants::Gpu(_));
    let opaque_code = settings.keep_mask & 7;
    let flags = u32::from(gpu_scales)
        | (u32::from(gpu_frame) << 1)
        | (u32::from(matches!(opaque_code, 5 | 6)) << 2)
        | (u32::from(opaque_code == 7) << 3)
        | tint
        | (u32::from(targets[0].resource != targets[1].resource) << 5)
        | (u32::from(blend == 1.0) << 6);
    let ([in_scale, out_scale], scales) = params(settings.scales, 8)?;
    let ([s1, s2, taps], frame) = params(settings.frame, 0x194)?;
    let reads = [
        ReadView::texture(inputs.samples, DXGI_FORMAT_R11G11B10_FLOAT),
        ReadView::texture(inputs.rays, DXGI_FORMAT_R32_UINT),
        material,
        exposure,
        scales,
        frame,
    ];
    let words = [
        flags,
        in_scale,
        out_scale,
        s1,
        s2,
        taps,
        if intermediate_blend(blend) {
            blend.to_bits()
        } else {
            4
        },
        0.1f32.to_bits(),
        opaque_inverse_rate(opaque_code).to_bits(),
        extent[0],
        extent[1],
        u32::from(half),
    ];
    Ok((reads, outputs, words))
}

const SLOTS: usize = 256;
const STRIDE: usize = 12;
struct DescriptorRing {
    heap: ID3D12DescriptorHeap,
    free: Mutex<(usize, [bool; SLOTS])>,
}

impl DescriptorRing {
    fn new(device: &ID3D12Device) -> windows::core::Result<Arc<Self>> {
        let heap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: (SLOTS * STRIDE) as u32,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?
        };
        Ok(Arc::new(Self {
            heap,
            free: Mutex::new((0, [true; SLOTS])),
        }))
    }

    fn take(self: &Arc<Self>) -> Result<DescriptorSlot, &'static str> {
        let mut free = self.free.lock().unwrap_or_else(|e| e.into_inner());
        let index = (0..SLOTS)
            .map(|i| (free.0 + i) % SLOTS)
            .find(|&i| free.1[i])
            .ok_or("raw reflection descriptor ring is full")?;
        free.0 = (index + 1) % SLOTS;
        free.1[index] = false;
        Ok(DescriptorSlot {
            ring: self.clone(),
            index,
        })
    }
}

struct DescriptorSlot {
    ring: Arc<DescriptorRing>,
    index: usize,
}

impl Drop for DescriptorSlot {
    fn drop(&mut self) {
        self.ring.free.lock().unwrap_or_else(|e| e.into_inner()).1[self.index] = true;
    }
}

pub(crate) struct ComputePass {
    device: ID3D12Device,
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    ring: Arc<DescriptorRing>,
}

pub(crate) fn cached_pass(
    pass: &'static OnceLock<Result<ComputePass, &'static str>>,
    root: RootSpec,
    helpers: &str,
    source: &str,
) -> Result<&'static ComputePass, &'static str> {
    static RING: OnceLock<Result<Arc<DescriptorRing>, &'static str>> = OnceLock::new();
    if let Some(pass) = pass.get() {
        return pass.as_ref().map_err(|&why| why);
    }
    let host = crate::host::host().ok_or("no host device for raw reflections")?;
    let ring = RING.get_or_init(|| {
        DescriptorRing::new(&host.device).map_err(|_| "raw reflection descriptor ring creation failed")
    });
    let ring = ring.as_ref().map_err(|&why| why)?;
    pass.get_or_init(|| ComputePass::new(&host.device, ring.clone(), root, helpers, source))
        .as_ref()
        .map_err(|&why| why)
}

#[derive(Clone, Copy)]
pub(crate) enum OutputState {
    Uav,
}

pub(crate) struct Prepared<'a, const I: usize, const O: usize, const C: usize> {
    pass: &'static ComputePass,
    slot: DescriptorSlot,
    reads: [ReadView<'a>; I],
    writes: [WriteView<'a>; O],
    words: [u32; C],
    groups: [u32; 2],
    state: OutputState,
}

impl<const I: usize, const O: usize, const C: usize> Prepared<'_, I, O, C> {
    pub(crate) fn record(self, list: &HostList) {
        self.pass.record_reserved(
            list,
            self.slot,
            &self.reads,
            &self.writes,
            &self.words,
            self.groups,
            self.state,
        );
    }
}

impl ComputePass {
    fn new(
        device: &ID3D12Device,
        ring: Arc<DescriptorRing>,
        spec: RootSpec,
        helpers: &str,
        source: &str,
    ) -> Result<Self, &'static str> {
        let text = format!("{PACKING}\n{helpers}\n{source}");
        let bytecode = crate::host::compile(&text, s!("main"), s!("cs_5_1"))
            .map_err(|_| "raw reflection shader compilation failed")?;
        let root = root_signature(device, spec).map_err(|_| "raw reflection root signature creation failed")?;
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
            CS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: bytecode.as_ptr().cast(),
                BytecodeLength: bytecode.len(),
            },
            ..Default::default()
        };
        let pso = unsafe { device.CreateComputePipelineState(&desc) }
            .map_err(|_| "raw reflection PSO creation failed")?;
        Ok(Self {
            device: device.clone(),
            root,
            pso,
            ring,
        })
    }

    pub(crate) fn plan<'a, const I: usize, const O: usize, const C: usize>(
        &'static self,
        reads: [ReadView<'a>; I],
        writes: [WriteView<'a>; O],
        words: [u32; C],
        groups: [u32; 2],
        state: OutputState,
    ) -> Result<Prepared<'a, I, O, C>, &'static str> {
        let slot = self.reserve(&reads, &writes)?;
        Ok(Prepared {
            pass: self,
            slot,
            reads,
            writes,
            words,
            groups,
            state,
        })
    }

    fn reserve(&self, reads: &[ReadView<'_>], writes: &[WriteView<'_>]) -> Result<DescriptorSlot, &'static str> {
        debug_assert!(reads.len() + writes.len() <= STRIDE);
        for (index, write) in writes.iter().enumerate() {
            if let Some(out) = write.resource {
                if reads.iter().any(|read| read.resource() == Some(out)) {
                    return Err("raw reflection input aliases an output");
                }
                if writes[..index].iter().any(|prior| prior.resource == Some(out)) {
                    return Err("raw reflection outputs alias each other");
                }
            }
        }
        self.ring.take()
    }

    fn record_reserved(
        &self,
        list: &HostList,
        slot: DescriptorSlot,
        reads: &[ReadView<'_>],
        writes: &[WriteView<'_>],
        words: &[u32],
        groups: [u32; 2],
        state: OutputState,
    ) {
        list.flush_pending_barriers();
        // The pass writes UAVs; order the title's preceding writes before ours and
        // our writes before whatever follows. Use resource-scoped UAV barriers.
        let outputs: Vec<&ID3D12Resource> = writes.iter().filter_map(|view| view.resource).collect();
        match state {
            OutputState::Uav => {
                if !outputs.is_empty() {
                    let barriers: Vec<_> = outputs.iter().map(|r| crate::host::uav_barrier_for(r)).collect();
                    list.note_gpu_work();
                    unsafe { list.list.ResourceBarrier(&barriers) };
                    self.encode(list, &slot, reads, writes, words, groups);
                    unsafe { list.list.ResourceBarrier(&barriers) };
                } else {
                    self.encode(list, &slot, reads, writes, words, groups);
                }
            }
        }
        list.note_gpu_work();
        list.keep(&self.ring.heap);
        list.hold(Box::new(slot));
        for resource in reads
            .iter()
            .filter_map(ReadView::resource)
            .chain(writes.iter().filter_map(|view| view.resource))
        {
            list.keep(resource);
        }
    }

    fn encode(
        &self,
        list: &HostList,
        slot: &DescriptorSlot,
        reads: &[ReadView<'_>],
        writes: &[WriteView<'_>],
        words: &[u32],
        groups: [u32; 2],
    ) {
        let heap = &slot.ring.heap;
        let offset = slot.index * STRIDE;
        let device = &self.device;
        unsafe {
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            let cpu = heap.GetCPUDescriptorHandleForHeapStart().ptr + offset * step as usize;
            let gpu = heap.GetGPUDescriptorHandleForHeapStart().ptr + offset as u64 * u64::from(step);
            let at = |index: usize| D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: cpu + index * step as usize,
            };
            for (index, view) in reads.iter().enumerate() {
                view.write(device, at(index));
            }
            for (index, view) in writes.iter().enumerate() {
                view.write(device, at(reads.len() + index));
            }
            let native = &list.list;
            native.SetDescriptorHeaps(&[Some(heap.clone())]);
            native.SetComputeRootSignature(&self.root);
            native.SetPipelineState(&self.pso);
            native.SetComputeRoot32BitConstants(0, words.len() as u32, words.as_ptr().cast(), 0);
            native.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu });
            native.Dispatch(groups[0], groups[1], 1);
        }
    }
}

pub(crate) fn groups(extent: [u32; 2], group: u32) -> [u32; 2] {
    extent.map(|n| n.div_ceil(group))
}

pub(crate) fn check_extent(extent: [u32; 2]) -> Result<(), &'static str> {
    if extent.contains(&0) || extent.iter().any(|&n| n > D3D12_REQ_TEXTURE2D_U_OR_V_DIMENSION) {
        return Err("raw reflection extent is invalid");
    }
    Ok(())
}

pub(crate) fn texture_desc(resource: &ID3D12Resource, extent: [u32; 2]) -> Result<D3D12_RESOURCE_DESC, &'static str> {
    let desc = unsafe { resource.GetDesc() };
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || desc.DepthOrArraySize != 1
        || desc.SampleDesc.Count != 1
        || desc.Width < u64::from(extent[0])
        || desc.Height < extent[1]
    {
        return Err("raw reflection texture layout or extent is invalid");
    }
    Ok(desc)
}

pub(crate) fn check_texture(resource: &ID3D12Resource, extent: [u32; 2], format: DXGI_FORMAT) -> Result<(), &'static str> {
    let desc = texture_desc(resource, extent)?;
    if desc.Format != format && !(desc.Format == DXGI_FORMAT_R32_TYPELESS && format == DXGI_FORMAT_R32_UINT) {
        return Err("raw reflection texture format is invalid");
    }
    Ok(())
}

pub(super) fn title_view<'a>(
    resource: &'a ID3D12Resource,
    extent: [u32; 2],
    desc: Option<D3D12_SHADER_RESOURCE_VIEW_DESC>,
) -> Result<ReadView<'a>, &'static str> {
    let resource_desc = texture_desc(resource, extent)?;
    if let Some(desc) = desc {
        if desc.ViewDimension != D3D12_SRV_DIMENSION_TEXTURE2D {
            return Err("raw reflection SRV must be a Texture2D");
        }
        let tex = unsafe { desc.Anonymous.Texture2D };
        if tex.MostDetailedMip != 0 || tex.PlaneSlice != 0 || tex.MipLevels == 0 {
            return Err("raw reflection SRV is not on mip zero and plane zero");
        }
        return Ok(ReadView::Texture(Some(resource), desc));
    }
    Ok(ReadView::texture(resource, resource_desc.Format))
}

pub(crate) fn validate_slice(slice: &BufferSlice<'_>, required: u32) -> Result<(), &'static str> {
    let desc = unsafe { slice.resource.GetDesc() };
    let valid = desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER
        && slice.size >= required
        && slice.size.is_multiple_of(4)
        && slice.offset.is_multiple_of(4)
        && slice
            .offset
            .checked_add(u64::from(slice.size))
            .is_some_and(|end| end <= desc.Width);
    if !valid {
        return Err("raw reflection constant buffer range is invalid");
    }
    Ok(())
}

pub(crate) enum ReadView<'a> {
    Texture(Option<&'a ID3D12Resource>, D3D12_SHADER_RESOURCE_VIEW_DESC),
    Raw(Option<BufferSlice<'a>>),
}

impl<'a> ReadView<'a> {
    pub(crate) fn texture(resource: &'a ID3D12Resource, format: DXGI_FORMAT) -> Self {
        Self::optional_texture(Some(resource), format)
    }

    pub(crate) fn optional_texture(resource: Option<&'a ID3D12Resource>, format: DXGI_FORMAT) -> Self {
        Self::Texture(
            resource,
            D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV {
                        MipLevels: 1,
                        ..Default::default()
                    },
                },
            },
        )
    }

    fn resource(&self) -> Option<&'a ID3D12Resource> {
        match self {
            Self::Texture(resource, _) => *resource,
            Self::Raw(slice) => slice.as_ref().map(|slice| slice.resource),
        }
    }

    unsafe fn write(&self, device: &ID3D12Device, at: D3D12_CPU_DESCRIPTOR_HANDLE) {
        match self {
            Self::Texture(resource, desc) => unsafe {
                device.CreateShaderResourceView(*resource, Some(desc), at)
            },
            Self::Raw(slice) => {
                let (first, count) = match slice {
                    Some(s) => (s.offset / 4, s.size / 4),
                    None => (0, 1),
                };
                let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: DXGI_FORMAT_R32_TYPELESS,
                    ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                        Buffer: D3D12_BUFFER_SRV {
                            FirstElement: first,
                            NumElements: count,
                            Flags: D3D12_BUFFER_SRV_FLAG_RAW,
                            ..Default::default()
                        },
                    },
                };
                let resource = slice.as_ref().map(|s| s.resource);
                unsafe { device.CreateShaderResourceView(resource, Some(&desc), at) };
            }
        }
    }
}

pub(crate) struct WriteView<'a> {
    resource: Option<&'a ID3D12Resource>,
    format: DXGI_FORMAT,
    elements: Option<(u64, u32)>,
}

impl<'a> WriteView<'a> {
    pub(crate) fn texture(resource: &'a ID3D12Resource, extent: [u32; 2], format: DXGI_FORMAT) -> Result<Self, &'static str> {
        check_texture(resource, extent, format)?;
        if !unsafe { resource.GetDesc() }
            .Flags
            .contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
        {
            return Err("raw reflection texture does not support UAV access");
        }
        Ok(Self {
            resource: Some(resource),
            format,
            elements: None,
        })
    }

    unsafe fn write(&self, device: &ID3D12Device, at: D3D12_CPU_DESCRIPTOR_HANDLE) {
        let (dimension, view) = match self.elements {
            Some((first, elements)) => (
                D3D12_UAV_DIMENSION_BUFFER,
                D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_UAV {
                        FirstElement: first,
                        NumElements: elements,
                        ..Default::default()
                    },
                },
            ),
            None => (
                D3D12_UAV_DIMENSION_TEXTURE2D,
                D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_UAV::default(),
                },
            ),
        };
        let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: self.format,
            ViewDimension: dimension,
            Anonymous: view,
        };
        unsafe {
            device.CreateUnorderedAccessView(self.resource, None::<&ID3D12Resource>, Some(&desc), at);
        }
    }
}

pub(crate) fn packed_outputs(
    targets: [PackedTarget<'_>; 2],
    extent: [u32; 2],
) -> Result<[WriteView<'_>; 2], &'static str> {
    if targets.iter().any(|target| target.format != DXGI_FORMAT_R32_UINT) {
        return Err("raw reflection color output host UAV format is unsupported (expected R32_UINT)");
    }
    let [first, second] = targets;
    let second_view = if first.resource == second.resource {
        WriteView {
            resource: None,
            format: second.format,
            elements: None,
        }
    } else {
        WriteView::texture(second.resource, extent, second.format)?
    };
    Ok([WriteView::texture(first.resource, extent, first.format)?, second_view])
}

const SOURCE: &str = r#"
cbuffer Set : register(b0) {
    uint flags;
    float cpu_in_scale;
    float cpu_out_scale;
    float cpu_s1_const;
    float cpu_s2_const;
    float cpu_spatial_taps;
#ifdef RR_BLEND_UNIT
    float unit_factor_blend;
#else
    uint win_radius;
#endif
    float max_rough_diff;
    float inv_rate;
    uint width;
    uint height;
    uint half_rays;
};
Texture2D<float4> samples : register(t0);
Texture2D<uint> rays : register(t1);
Texture2D<float4> material : register(t2);
Texture2D<float4> exposure : register(t3);
ByteAddressBuffer scales_buf : register(t4);
ByteAddressBuffer frame_buf : register(t5);
RWTexture2D<uint> lit : register(u0);
RWTexture2D<uint> second_lit : register(u1);

static const float3 LUMA = float3(0.2125, 0.7154, 0.0721);

groupshared float2 tile_yr[1024];
groupshared uint tile_n[1024];
groupshared float w2_tile[576];
groupshared float w1m_tile[256];
groupshared uint tile_has_traced;

uint hash_u32(uint x) {
    x ^= x >> 16;
    x *= 0x7feb352du;
    x ^= x >> 15;
    x *= 0x846ca68bu;
    x ^= x >> 16;
    return x;
}

float3 decode_normal(uint p) {
    float2 o = float2(p & 0xfffu, (p >> 12) & 0xfffu) * (2.0 / 4095.0) - 1.0;
    float z = 1.0 - abs(o.x) - abs(o.y);
    float t = saturate(-z);
    o.x += (o.x >= 0.0) ? -t : t;
    o.y += (o.y >= 0.0) ? -t : t;
    return normalize(float3(o.x, o.y, z));
}

uint pack_n10(float3 n) {
    int3 q = int3(round(clamp(n, -1.0, 1.0) * 511.0));
    return (uint(q.x) & 1023u) | ((uint(q.y) & 1023u) << 10) | ((uint(q.z) & 1023u) << 20);
}

int3 unpack_n10(uint p) {
    return int3(int(p << 22) >> 22, int(p << 12) >> 22, int(p << 2) >> 22);
}

static const int NORMAL_DOT_MIN = 235009;

#ifdef RR_BLEND_UNIT
float blend_factor(float factor) {
    return factor * (1.0 - unit_factor_blend) + unit_factor_blend;
}
#endif

void store_sample(uint2 p, float3 rgb) {
    rgb.r = (flags & 16u) != 0u ? rgb.r * tint_scale(flags) : rgb.r;
    uint word = pack_title_rgb9e5(rgb);
    lit[p] = word;
    if ((flags & 32u) != 0u) second_lit[p] = word;
}

[numthreads(16, 16, 1)]
void main(uint3 gid : SV_GroupID, uint3 gtid : SV_GroupThreadID, uint3 dtid : SV_DispatchThreadID) {
    int2 dims = int2(width, height);
    int2 base = int2(gid.xy) * 16 - 8;

    float in_scale = (flags & 1u) != 0u ? asfloat(scales_buf.Load(0u)) : cpu_in_scale;
    float out_scale = (flags & 1u) != 0u ? asfloat(scales_buf.Load(4u)) : cpu_out_scale;
    float s1_const = (flags & 2u) != 0u ? asfloat(frame_buf.Load(0x190u)) : cpu_s1_const;
    float s2_const = (flags & 2u) != 0u ? asfloat(frame_buf.Load(0x90u)) : cpu_s2_const;
    float spatial_taps = (flags & 2u) != 0u ? asfloat(frame_buf.Load(0x74u)) : cpu_spatial_taps;

    float exp_v = exposure[uint2(0, 0)].r;
    bool valid_params = isfinite(exp_v) && exp_v > 0.0
        && isfinite(in_scale) && in_scale > 0.0
        && isfinite(out_scale) && out_scale > 0.0
        && isfinite(s1_const) && s1_const >= 0.0
        && isfinite(s2_const) && s2_const > 0.0;
    valid_params = valid_params && isfinite(in_scale * out_scale)
        && isfinite(s1_const * in_scale * exp_v) && isfinite(s2_const * in_scale * exp_v);
    float s1 = valid_params ? max(s1_const * in_scale * exp_v, 0.0) : 0.0;
    float s2 = valid_params ? max(s2_const * in_scale * exp_v, 0.0) : 0.0;
    float out_mul = valid_params ? (in_scale * out_scale) : 1.0;
    uint group_size = (isfinite(spatial_taps) && spatial_taps >= 1.0)
        ? (1u + min(uint(round(min(spatial_taps, 24.0))), 24u))
        : 3u;

    uint tid = gtid.y * 16u + gtid.x;
    if (tid == 0u) {
        tile_has_traced = 0u;
    }
    GroupMemoryBarrierWithGroupSync();

    uint own_word = 0xffffffffu;
    bool own_inside = all(dtid.xy < uint2(width, height));
    float3 own_rgb = own_inside ? samples[dtid.xy].rgb : 0.0;
    [unroll]
    for (uint oy = 0; oy < 32; oy += 16) {
        [unroll]
        for (uint ox = 0; ox < 32; ox += 16) {
            uint lx = (gtid.x + 8u + ox) & 31u;
            uint ly = (gtid.y + 8u + oy) & 31u;
            int2 coord = base + int2(lx, ly);
            bool inside = coord.x >= 0 && coord.y >= 0 && coord.x < dims.x && coord.y < dims.y;
            float2 yr = float2(0.0, -1.0);
            uint npack = 0u;
            if (inside) {
                uint word = rays[half_rays ? (uint2(coord) >> 1) : uint2(coord)];
                if (ox == 0u && oy == 0u) {
                    own_word = word;
                }
                if (word != 0xffffffffu && (word & 0x20000000u) == 0u) {
                    float4 mat = material[uint2(coord)];
                    if (isfinite(mat.a) && mat.a >= 0.0 && mat.a <= 1.0) {
                        bool own = ox == 0u && oy == 0u;
                        float3 c = own ? own_rgb : samples[uint2(coord)].rgb;
                        c = isfinite(c) ? max(c, 0.0) : 0.0;
                        if (own) {
                            InterlockedOr(tile_has_traced, 1u);
                        }
                        uint3 b = uint3(saturate(mat.rgb) * 255.0 + 0.5);
                        yr = float2(dot(c, LUMA), mat.a);
                        npack = pack_n10(decode_normal(b.r | (b.g << 8) | (b.b << 16)));
                    }
                }
            }
            tile_yr[ly * 32u + lx] = yr;
            tile_n[ly * 32u + lx] = npack;
        }
    }
    GroupMemoryBarrierWithGroupSync();

    bool filled = own_word != 0xffffffffu && (own_word & 0x20000000u) != 0u;
    bool valid_roughness = tile_yr[(gtid.y + 8u) * 32u + gtid.x + 8u].y >= 0.0;
    uint tag = (own_word >> 24u) & 3u;
    float rt_scale = (flags & 4u) != 0u
        ? exp2(float(4u - tag))
        : ((flags & 8u) != 0u ? (4.0 / float(tag + 1u)) : inv_rate);
    float rate_scale = (own_word & 0x80000000u) != 0u ? rt_scale : 1.0;
    bool force_unit_factor = (flags & 64u) != 0u;
    if (tile_has_traced == 0u || !valid_params || force_unit_factor) {
        if (own_inside) {
            float scale = !valid_params && valid_roughness && !force_unit_factor ? rate_scale : 1.0;
            float3 raw = own_rgb;
            if (scale != 1.0) {
#ifdef RR_BLEND_UNIT
                scale = blend_factor(scale);
#endif
                raw = (isfinite(raw) ? max(raw, 0.0) : 0.0) * scale;
            }
            store_sample(dtid.xy, filled ? 0.0 : raw);
        }
        return;
    }

    for (uint idx = tid; idx < 576u; idx += 256u) {
        uint wy = idx / 24u;
        uint wx = idx - wy * 24u;
        uint lx = wx + 4u;
        uint ly = wy + 4u;
        float2 yr0 = tile_yr[ly * 32u + lx];
        if (yr0.y < 0.0) {
            w2_tile[wy * 24u + wx] = -1.0;
            continue;
        }
        float y0 = yr0.x;
        float r0 = yr0.y;
        int3 n0 = unpack_n10(tile_n[ly * 32u + lx]);
        float w1_0 = 1.0 / (1.0 + s1 * y0);
        float sum_wy = w1_0 * y0;
        float sum_w1 = w1_0;
        uint cnt = 1u;

        int2 gpos = base + int2(lx, ly);
        uint h0 = hash_u32(uint(gpos.x) * 1973u ^ uint(gpos.y) * 9277u ^ 17u);
        uint start = h0 % 81u;
        uint stride = 11u + 3u * ((h0 >> 8) & 15u);

        for (uint step = 0u; step < 81u && cnt < group_size; ++step) {
            uint k = (start + step * stride) % 81u;
            if (k == 40u)
                continue;
            int dy = int(k / 9u) - 4;
            int dx = int(k % 9u) - 4;
            uint nx = uint(int(lx) + dx);
            uint ny = uint(int(ly) + dy);
            float2 yrn = tile_yr[ny * 32u + nx];
            if (yrn.y < 0.0 || abs(yrn.y - r0) > max_rough_diff)
                continue;
            if (dot(unpack_n10(tile_n[ny * 32u + nx]), n0) < NORMAL_DOT_MIN)
                continue;
            float w1n = 1.0 / (1.0 + s1 * yrn.x);
            sum_wy += w1n * yrn.x;
            sum_w1 += w1n;
            cnt += 1u;
        }
        float a = sum_wy / sum_w1;
        w2_tile[wy * 24u + wx] = 1.0 / (1.0 + s2 * a);
        if (wx >= 4u && wx < 20u && wy >= 4u && wy < 20u) {
            w1m_tile[(wy - 4u) * 16u + (wx - 4u)] = sum_w1 / float(cnt);
        }
    }
    GroupMemoryBarrierWithGroupSync();

    if (dtid.x >= width || dtid.y >= height)
        return;
    uint lx = gtid.x + 8u;
    uint ly = gtid.y + 8u;
    uint wx = gtid.x + 4u;
    uint wy = gtid.y + 4u;
    float2 yr0 = tile_yr[ly * 32u + lx];
    if (!valid_roughness) {
        store_sample(dtid.xy, filled ? 0.0 : own_rgb);
        return;
    }

    float y0 = yr0.x;
    float r0 = yr0.y;
    int3 n0 = unpack_n10(tile_n[ly * 32u + lx]);
#ifdef RR_BLEND_UNIT
    int wr = 4;
#else
    int wr = int(min(win_radius, 4u));
#endif
    float sum_w2 = 0.0;
    float cnt_w2 = 0.0;
    for (int dy = -wr; dy <= wr; ++dy) {
        for (int dx = -wr; dx <= wr; ++dx) {
            float w2n = w2_tile[(uint(int(wy) + dy)) * 24u + (uint(int(wx) + dx))];
            if (w2n <= 0.0)
                continue;
            uint nx = uint(int(lx) + dx);
            uint ny = uint(int(ly) + dy);
            if (abs(tile_yr[ny * 32u + nx].y - r0) > max_rough_diff)
                continue;
            if (dot(unpack_n10(tile_n[ny * 32u + nx]), n0) < NORMAL_DOT_MIN)
                continue;
            sum_w2 += w2n;
            cnt_w2 += 1.0;
        }
    }
    float w1_0 = 1.0 / (1.0 + s1 * y0);
    float w1_m = w1m_tile[gtid.y * 16u + gtid.x];
    float w2_0 = w2_tile[wy * 24u + wx];
    float w2_m = cnt_w2 > 0.0 ? (sum_w2 / cnt_w2) : w2_0;
    float factor = (w1_0 / w1_m) * (w2_0 / w2_m) * out_mul * rate_scale;
#ifdef RR_BLEND_UNIT
    factor = blend_factor(factor);
#endif
    float3 weighted = isfinite(own_rgb) ? max(own_rgb, 0.0) : 0.0;
    store_sample(dtid.xy, weighted * factor);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_energy_source_uses_rgb9e5_packing_and_no_embedded_root() {
        assert!(SOURCE.contains("pack_title_rgb9e5"));
        assert!(!SOURCE.contains("[RootSignature"));
        assert_eq!(ROOT_CONSTANTS, 12);
        assert_eq!(ROOT_SRVS + ROOT_UAVS, 8);
    }

    /// Synthetic host-pass test: compiles the hand-written HLSL; it does not
    /// validate any translated title shader or real title container.
    #[test]
    fn raw_energy_hlsl_compiles_without_embedded_root_signature() {
        for helpers in ["", "#define RR_BLEND_UNIT 1\n"] {
            let source = format!("{PACKING}\n{helpers}{SOURCE}");
            let code = crate::host::compile(&source, windows::core::s!("main"), windows::core::s!("cs_5_1"))
                .expect("raw energy HLSL must compile under FXC cs_5_1");
            assert!(!code.is_empty());
        }
    }

    #[test]
    fn tint_flags_validate_and_encode() {
        assert!(tint_flags(0.9, 1).is_err());
        assert!(tint_flags(1.31, 1).is_err());
        assert_eq!(tint_flags(1.0, 1).unwrap(), 0);
        assert_eq!(tint_flags(1.125, 1).unwrap(), (0x100000 << 8) | 2);
    }
}
