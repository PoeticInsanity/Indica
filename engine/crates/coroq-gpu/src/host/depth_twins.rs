// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use super::compute_queue::first_bind;
use super::lists::ListTexture;
use crate::textures::resource::twin_pages::{Entry, Pages};

pub(crate) const RESTORE_VS: &str = r#"
float4 corner(uint i : SV_VertexID) : SV_Position {
    return float4(float(i & 1) * 4.0 - 1.0, float(i >> 1) * 4.0 - 1.0, 0.0, 1.0);
}
"#;
pub(crate) const RESTORE_PS_UNORM16: &str = r#"
Texture2DArray<uint> twin : register(t0);
float plane(float4 p : SV_Position) : SV_Depth {
    return float(twin.Load(int4(int2(p.xy), 0, 0))) * asfloat(0x37800080);
}
"#;
pub(crate) const RESTORE_PS_FLOAT32: &str = r#"
Texture2DArray<float> twin : register(t0);
float plane(float4 p : SV_Position) : SV_Depth {
    return twin.Load(int4(int2(p.xy), 0, 0));
}
"#;

mod slots;

use slots::{DrawSlot, FirstHeap, SlotPool, plan_draws};

const IN_PACKETS: &str = "COROQ_DEFERRED_TWINS";

#[cfg(test)]
thread_local! {
    pub(crate) static IN_PACKETS_FORCED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

fn in_packets() -> bool {
    use crate::diag::turns::Turns;
    #[cfg(test)]
    if let Some(on) = IN_PACKETS_FORCED.get() {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(IN_PACKETS);
    let on = *ON.get_or_init(|| {
        let on = in_packets_of(std::env::var(IN_PACKETS).ok().as_deref());
        tracing::info!(
            on,
            "depth twins: a copy between a depth texture and its twin {} ({IN_PACKETS}: on by default, 0 off)",
            if on {
                "is written in its place by the stream worker that writes the list"
            } else {
                "waits until the stream workers have written the list up to it"
            }
        );
        on
    });
    on && TURNS.on()
}

fn in_packets_of(asked: Option<&str>) -> bool {
    !matches!(asked.map(str::trim), Some("0" | "off" | "false"))
}

const RESTORE_VIEW_SLOTS: u32 = 256;

pub(super) static RESTORE_OVERFLOW: [std::sync::atomic::AtomicU64; 2] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 2];

struct DepthRestore {
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    slots: std::sync::Arc<SlotPool>,
    made: Mutex<Vec<(bool, i32, Option<RestorePipeline>)>>,
}

type RestorePipeline = (ID3D12RootSignature, ID3D12PipelineState);

unsafe impl Send for DepthRestore {}
unsafe impl Sync for DepthRestore {}

struct OverflowViews {
    heap: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    count: u32,
}

unsafe impl Send for OverflowViews {}

impl Drop for OverflowViews {
    fn drop(&mut self) {
        for i in 0..self.count {
            let cpu = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: self.cpu + (u64::from(i) * u64::from(self.step)) as usize,
            };
            crate::diag::view_targets::record_descriptor_write(cpu, None, "a pass's overflow heap was let go");
        }
    }
}

fn overflow_views(host: &Host, step: u32, count: u32) -> windows::core::Result<OverflowViews> {
    unsafe {
        let heap: ID3D12DescriptorHeap = host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: count,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        })?;
        crate::memory::host_pools::descriptor_heap(&host.device, &heap);
        Ok(OverflowViews {
            cpu: heap.GetCPUDescriptorHandleForHeapStart().ptr,
            gpu: heap.GetGPUDescriptorHandleForHeapStart().ptr,
            step,
            count,
            heap,
        })
    }
}

fn init_depth_restore() -> Option<&'static DepthRestore> {
    static RESTORE: OnceLock<Option<DepthRestore>> = OnceLock::new();
    RESTORE.get_or_init(|| {
        let host = host()?;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        unsafe {
            let views: ID3D12DescriptorHeap = host
                .device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: RESTORE_VIEW_SLOTS,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .ok()?;
            crate::memory::host_pools::descriptor_heap(&host.device, &views);
            Some(DepthRestore {
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: host.device.GetDescriptorHandleIncrementSize(kind),
                views,
                slots: std::sync::Arc::new(SlotPool::new(RESTORE_VIEW_SLOTS, Box::new(|retired| retire(retired)))),
                made: Mutex::default(),
            })
        }
    })
    .as_ref()
}

impl DepthRestore {
    fn pipeline(&self, steps: bool, format: DXGI_FORMAT) -> Option<RestorePipeline> {
        let mut made = self.made.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, _, pipeline)) = made.iter().find(|m| (m.0, m.1) == (steps, format.0)) {
            return pipeline.clone();
        }
        let pipeline = match Self::make(steps, format) {
            Ok(pipeline) => Some(pipeline),
            Err(e) => {
                tracing::warn!(
                    target: "coroq_gpu::host",
                    error = %e,
                    steps,
                    format = format.0,
                    "depth planes: no pipeline to draw one from its twin; such planes stay as they are"
                );
                None
            }
        };
        made.push((steps, format.0, pipeline.clone()));
        pipeline
    }

    fn make(steps: bool, format: DXGI_FORMAT) -> windows::core::Result<RestorePipeline> {
        use windows::core::s;
        let device = &host().ok_or_else(windows::core::Error::empty)?.device;
        let vs = compile(RESTORE_VS, s!("corner"), s!("vs_5_1"))?;
        let source = if steps { RESTORE_PS_UNORM16 } else { RESTORE_PS_FLOAT32 };
        let ps = compile(source, s!("plane"), s!("ps_5_1"))?;
        let code = |bytes: &[u8]| D3D12_SHADER_BYTECODE {
            pShaderBytecode: bytes.as_ptr().cast(),
            BytecodeLength: bytes.len(),
        };
        unsafe {
            let range = D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                NumDescriptors: 1,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND,
            };
            let param = D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: 1,
                        pDescriptorRanges: &range,
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            };
            let root = root_signature_from_params(device, &[param])?;
            let desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                VS: code(&vs[..]),
                PS: code(&ps[..]),
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                DepthStencilState: D3D12_DEPTH_STENCIL_DESC {
                    DepthEnable: true.into(),
                    DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ALL,
                    DepthFunc: D3D12_COMPARISON_FUNC_ALWAYS,
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                DSVFormat: format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                ..Default::default()
            };
            let pipeline: ID3D12PipelineState = crate::diag::start_memory::watch(crate::diag::start_memory::Made::Own, || format!("the depth twins' pipeline (format {})", format.0), || device.CreateGraphicsPipelineState(&desc))?;
            Ok((root, first_bind::born(pipeline)))
        }
    }
}

struct RestoreDraw {
    heap: Option<ID3D12DescriptorHeap>,
    view: D3D12_GPU_DESCRIPTOR_HANDLE,
    target: D3D12_DEPTH_STENCIL_VIEW_DESC,
    size: [u32; 2],
}

struct RestoreDraws {
    depth: ID3D12Resource,
    first: ID3D12DescriptorHeap,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    draws: Vec<RestoreDraw>,
}

impl RestoreDraws {
    fn record(&self, list: &ID3D12GraphicsCommandList) {
        let Some(host) = host() else { return };
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.first.clone())]);
            list.SetGraphicsRootSignature(&self.root);
            first_bind::set(list, &self.pipeline);
            list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
        }
        for draw in &self.draws {
            let target = host.dsv(&self.depth, Some(&draw.target));
            let [width, height] = draw.size;
            unsafe {
                if draw.heap.is_some() {
                    list.SetDescriptorHeaps(std::slice::from_ref(&draw.heap));
                }
                list.SetGraphicsRootDescriptorTable(0, draw.view);
                list.OMSetRenderTargets(0, None, false, Some(&target));
                list.RSSetViewports(&[D3D12_VIEWPORT {
                    TopLeftX: 0.0,
                    TopLeftY: 0.0,
                    Width: width as f32,
                    Height: height as f32,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                }]);
                list.RSSetScissorRects(&[RECT {
                    left: 0,
                    top: 0,
                    right: width as i32,
                    bottom: height as i32,
                }]);
                list.DrawInstanced(3, 1, 0, 0);
            }
        }
    }
}

fn record_depth_restore(
    host_list: &HostList,
    depth: &ID3D12Resource,
    plane: &ID3D12Resource,
) {
    let (Some(host), Some(pass)) = (host(), init_depth_restore()) else {
        return;
    };
    let (of, twin) = unsafe { (depth.GetDesc(), plane.GetDesc()) };
    let steps = twin.Format.0 == 53;
    let format = DXGI_FORMAT(match of.Format.0 {
        44 => 45,
        19 => 20,
        typed => typed,
    });
    let Some((root, pipeline)) = pass.pipeline(steps, format) else {
        return;
    };
    let slices = u32::from(of.DepthOrArraySize);
    let mips = u32::from(of.MipLevels);
    let Some(total) = slices.checked_mul(mips).filter(|&n| n > 0) else {
        return;
    };
    let (lease, overflow_count, refused) = pass.slots.acquire(total, |count| overflow_views(host, pass.step, count));
    if let Some(e) = refused {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                target: "coroq_gpu::host",
                error = %e,
                slots = RESTORE_VIEW_SLOTS,
                "depth planes: every view slot of the pass is in flight and the host refused an overflow heap; \
                 the subresources without a slot are not drawn (said once)"
            );
        });
    }
    if overflow_count > 0 {
        RESTORE_OVERFLOW[0].fetch_add(1, Ordering::Relaxed);
        RESTORE_OVERFLOW[1].fetch_add(u64::from(overflow_count), Ordering::Relaxed);
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::info!(
                target: "coroq_gpu::host",
                slots = RESTORE_VIEW_SLOTS,
                overflow_views = overflow_count,
                "depth planes: every view slot of the pass is in flight; the remaining subresources take their views \
                 from a heap made for the recording (said once; counted)"
            );
        });
    }
    let mut first_heap = None;
    let mut draws = Vec::with_capacity(total as usize);
    plan_draws(
        slices,
        mips,
        &lease.slots,
        overflow_count,
        |first| {
            first_heap = match first {
                FirstHeap::Primary => Some(pass.views.clone()),
                FirstHeap::Overflow => lease.overflow.as_ref().map(|overflow| overflow.heap.clone()),
            };
        },
        |slice, mip, placement| {
            let (heap, cpu, gpu) = match placement {
                DrawSlot::Primary(slot) => {
                    let offset = u64::from(slot) * u64::from(pass.step);
                    (None, pass.cpu + offset as usize, pass.gpu + offset)
                }
                DrawSlot::Overflow { slot, rebind } => {
                    let Some(overflow) = &lease.overflow else { return };
                    let offset = u64::from(slot) * u64::from(overflow.step);
                    let heap = rebind.then(|| overflow.heap.clone());
                    (heap, overflow.cpu + offset as usize, overflow.gpu + offset)
                }
            };
            let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT(if steps { 57 } else { 41 }),
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2DARRAY,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2DArray: D3D12_TEX2D_ARRAY_SRV {
                        MostDetailedMip: mip,
                        MipLevels: 1,
                        FirstArraySlice: slice,
                        ArraySize: 1,
                        ..Default::default()
                    },
                },
            };
            let target = D3D12_DEPTH_STENCIL_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2DARRAY,
                Anonymous: D3D12_DEPTH_STENCIL_VIEW_DESC_0 {
                    Texture2DArray: D3D12_TEX2D_ARRAY_DSV {
                        MipSlice: mip,
                        FirstArraySlice: slice,
                        ArraySize: 1,
                    },
                },
                ..Default::default()
            };
            let cpu = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu };
            unsafe { host.device.CreateShaderResourceView(plane, Some(&view), cpu) };
            crate::diag::view_targets::record_descriptor_write(cpu, Some(plane), "as a pass's view of a plane");
            draws.push(RestoreDraw {
                heap,
                view: D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu },
                target,
                size: [(of.Width >> mip).max(1) as u32, (of.Height >> mip).max(1)],
            });
            crate::textures::resource::PLANES[0].fetch_add(1, Ordering::Relaxed);
        },
    );
    if let Some(first) = first_heap {
        let restore = RestoreDraws { depth: depth.clone(), first, root, pipeline, draws };
        host_list.list.call(move |l| restore.record(l));
    }
    if !lease.slots.is_empty() || lease.overflow.is_some() {
        host_list.hold(Box::new(lease));
    }
}

const fn is_all_subresources(sub: [u32; 6]) -> bool {
    sub[0] == crate::submission::barriers::WHOLE[0] && sub[1] == 0
}

fn record_twin_sync(
    list: &ID3D12GraphicsCommandList,
    depth: &crate::textures::resource::HostTexture,
    twin: &crate::textures::resource::Twin,
    sub: [u32; 6],
    colour: bool,
) {
    let whole = is_all_subresources(sub);
    let [mips, slices, _] = depth.shape();
    let depth = &depth.texture;
    let (from, to) = if colour {
        (depth, &twin.colour.texture)
    } else {
        (&twin.colour.texture, depth)
    };
    let subresource = |texture: &ID3D12Resource, index: u32| D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            SubresourceIndex: index,
        },
    };
    let Some(through) = &twin.through else {
        unsafe {
            if whole {
                list.CopyResource(to, from);
            } else if sub[1] == 0 {
                list.CopyTextureRegion(&subresource(to, sub[0]), 0, 0, 0, &subresource(from, sub[0]), None);
            } else {
                for slice in sub[2]..sub[2].saturating_add(sub[3]).min(slices) {
                    for mip in sub[0]..sub[0].saturating_add(sub[1]).min(mips) {
                        let index = mip + slice * mips;
                        list.CopyTextureRegion(&subresource(to, index), 0, 0, 0, &subresource(from, index), None);
                    }
                }
            }
        }
        return;
    };
    let Some(host) = host() else { return };
    let of = unsafe { depth.GetDesc() };
    let planes = u32::from(of.MipLevels) * u32::from(of.DepthOrArraySize);
    let mut rows = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); planes as usize];
    unsafe {
        host.device.GetCopyableFootprints(
            &of,
            planes,
            planes,
            0,
            Some(rows.as_mut_ptr()),
            None,
            None,
            None,
        );
    }
    let (first_from, first_to) = if colour { (planes, 0) } else { (0, planes) };
    let placed = |row: &D3D12_PLACED_SUBRESOURCE_FOOTPRINT| D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(through) },
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: *row,
        },
    };
    let (common, source, dest) = (
        D3D12_RESOURCE_STATE_COMMON,
        D3D12_RESOURCE_STATE_COPY_SOURCE,
        D3D12_RESOURCE_STATE_COPY_DEST,
    );
    unsafe {
        list.ResourceBarrier(&[transition(through, common, dest)]);
        for (i, row) in rows.iter().enumerate() {
            let index = first_from + i as u32;
            list.CopyTextureRegion(&placed(row), 0, 0, 0, &subresource(from, index), None);
        }
        list.ResourceBarrier(&[transition(through, dest, source)]);
        for (i, row) in rows.iter().enumerate() {
            let index = first_to + i as u32;
            list.CopyTextureRegion(&subresource(to, index), 0, 0, 0, &placed(row), None);
        }
        list.ResourceBarrier(&[transition(through, source, common)]);
    }
}

pub(super) type TwinEntry = (std::sync::Arc<Pages>, [u32; 6], Entry);

pub(super) struct HeldTwin {
    _twin: std::sync::Arc<crate::textures::resource::Twin>,
    _pages: Option<crate::memory::sparse::Span>,
}

impl HeldTwin {
    fn of(twin: &std::sync::Arc<crate::textures::resource::Twin>) -> Self {
        Self { _twin: twin.clone(), _pages: twin.pages().and_then(|pages| pages.for_a_list()) }
    }
}

impl HostList {
    pub(crate) fn holds_twin(&self, twin: &std::sync::Arc<crate::textures::resource::Twin>) {
        self.touch(super::lists::touched::TWINS);
        let mut held = self.twins.lock().unwrap_or_else(|e| e.into_inner());
        held.entry(std::sync::Arc::as_ptr(twin) as usize).or_insert_with(|| HeldTwin::of(twin));
    }

    pub(crate) fn twin_moves(&self, twin: &std::sync::Arc<crate::textures::resource::Twin>, sub: [u32; 6], entry: Entry) {
        let Some(pages) = twin.pages() else { return };
        self.touch(super::lists::touched::TWINS);
        if entry != Entry::OutOf {
            self.holds_twin(twin);
        }
        super::lists::touched::lock(&self.twin_entries).push((pages.clone(), sub, entry));
    }

    fn sync_twin(
        &self,
        depth: &std::sync::Arc<crate::textures::resource::HostTexture>,
        twin: &std::sync::Arc<crate::textures::resource::Twin>,
        sub: [u32; 6],
        colour: bool,
    ) -> bool {
        const UNORDERED_ACCESS: u32 = 0x8;
        const COPY_DEST: u32 = 0x400;
        const COPY_SOURCE: u32 = 0x800;
        if twin.through.is_some() && !is_all_subresources(sub) {
            #[cfg(feature = "diagnostics")]
            crate::submission::barriers::stats::add(crate::submission::barriers::stats::TWINS_NOT, 1);
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::warn!(
                    target: "coroq_gpu::host",
                    ?sub,
                    "title barriers: one takes a range of a depth texture with a stencil plane into or out of \
                     unordered access; the planes' twins are copied whole, and this one is not (said once; counted)"
                );
            });
            return false;
        }
        use crate::submission::barriers::twin_scope::{self, Proof, Seen};
        let scoped = twin_scope::on();
        let shape = depth.shape();
        let depth_raw = depth.texture.as_raw() as usize;
        let trusts = twin.through.is_some() && twin_scope::trusts_a_twin_that_holds_it_all();
        if colour && self.twin_held.takes(depth_raw) && trusts {
            twin_scope::seen(Seen::LeftHeld);
            return false;
        }
        let colour_raw = twin.colour.texture.as_raw() as usize;
        let made = Proof::of_copy((depth_raw, colour_raw), sub, shape, twin.has_plane());
        let (mut proof, mut range) = (made, sub);
        if scoped {
            let mut proofs = self.twin_proofs.lock().unwrap_or_else(|e| e.into_inner());
            if !self.list.contents_unchanged() {
                proofs.clear();
            } else if let Some(next) = made {
                if proofs.covers(next) {
                    twin_scope::seen(Seen::LeftEqual);
                    return false;
                }
                if twin.through.is_none()
                    && shape[2] == 1
                    && let Some((both, past)) = proofs.extend(next)
                {
                    (proof, range) = (Some(both), past);
                    twin_scope::seen(Seen::Strip);
                }
            }
        }
        if scoped && range == sub && made.is_some_and(|p| p.is_whole(shape)) {
            range = crate::submission::barriers::WHOLE;
        }
        let section = self.list.section_unless_in_packets(in_packets());
        if section.is_none() {
            crate::submission::record_workers::twin_in_packets();
        }
        self.holds_twin(twin);
        if !colour {
            self.touch(super::lists::touched::NAMED);
            let mut named = self.named.lock().unwrap_or_else(|e| e.into_inner());
            named.entry(std::sync::Arc::as_ptr(depth) as usize).or_insert_with(|| ListTexture::of(depth)).write = true;
        }
        crate::diag::card_time::own(self, "layer: depth textures and their twins");
        self.own_use(&twin.colour, if colour { COPY_DEST } else { COPY_SOURCE });
        crate::textures::resource::TWINS[2 + usize::from(colour)].fetch_add(1, Ordering::Relaxed);
        if colour && twin.has_plane() {
            crate::textures::resource::PLANES[1].fetch_add(1, Ordering::Relaxed);
        }
        let sides = (depth.clone(), twin.clone());
        self.list.call(move |l| record_twin_sync(l, &sides.0, &sides.1, range, colour));
        self.own_use(&twin.colour, UNORDERED_ACCESS);
        twin_scope::seen(Seen::Copy);
        crate::submission::barriers::twin_kinds::copied(&depth.texture, !colour);
        if trusts && !colour {
            self.twin_held.given(depth_raw);
        }
        if scoped {
            let mut proofs = self.twin_proofs.lock().unwrap_or_else(|e| e.into_inner());
            proofs.forget(if colour { colour_raw } else { depth_raw });
            if let Some(proof) = proof {
                proofs.record(proof);
            }
            if !proofs.is_empty() {
                self.list.mark_contents();
            }
        }
        true
    }

    pub(crate) fn twin_in(
        &self,
        depth: &std::sync::Arc<crate::textures::resource::HostTexture>,
        twin: &std::sync::Arc<crate::textures::resource::Twin>,
        sub: [u32; 6],
    ) {
        let _once = super::middle::a_lamps_twin_moves(self, depth);
        if self.sync_twin(depth, twin, sub, true) {
            #[cfg(feature = "diagnostics")]
            crate::submission::barriers::stats::add(crate::submission::barriers::stats::TWINS_IN, 1);
        }
    }

    pub(crate) fn twin_out(
        &self,
        depth: &std::sync::Arc<crate::textures::resource::HostTexture>,
        twin: &std::sync::Arc<crate::textures::resource::Twin>,
        sub: [u32; 6],
    ) {
        const UNORDERED_ACCESS: u32 = 0x8;
        const PIXEL_SHADER_RESOURCE: u32 = 0x80;
        let _once = super::middle::a_lamps_twin_moves(self, depth);
        let _section = self.list.section_unless_in_packets(in_packets());
        if !self.sync_twin(depth, twin, sub, false) {
            return;
        }
        #[cfg(feature = "diagnostics")]
        crate::submission::barriers::stats::add(crate::submission::barriers::stats::TWINS_OUT, 1);
        let Some(plane) = twin.plane_if_made() else { return };
        let unchanged = self.list.contents_unchanged();
        crate::submission::query::outside(self, || {
            self.depth_written(depth, false);
            self.own_use(plane, PIXEL_SHADER_RESOURCE);
            record_depth_restore(self, &depth.texture, &plane.texture);
            self.own_use(plane, UNORDERED_ACCESS);
            self.depth_written(depth, true);
        });
        if unchanged {
            self.list.mark_contents();
        }
        self.pass_state.store(true, Ordering::Relaxed);
        self.fixed_state_lost();
    }

    fn depth_written(&self, depth: &std::sync::Arc<crate::textures::resource::HostTexture>, back: bool) {
        use crate::submission::barriers::{depth_written, record_groups};
        let depth = depth.clone();
        self.list.call(move |l| record_groups(l, &[], &depth_written(&depth)[usize::from(back)..][..1]));
    }

    pub(crate) fn pass_state_left(&self) -> bool {
        self.pass_state.load(Ordering::Relaxed) && self.pass_state.swap(false, Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::{in_packets_of, is_all_subresources};
    use crate::submission::barriers::WHOLE;

    #[test]
    fn a_copy_takes_its_place_among_the_commands_unless_the_switch_is_put_out() {
        let asked = [None, Some(""), Some("1"), Some(" 1 "), Some("0"), Some(" off "), Some("false")].map(in_packets_of);
        assert_eq!(asked, [true, true, true, true, false, false, false]);
    }

    #[test]
    fn all_subresources_ignores_trailing_array_and_plane_fields() {
        assert!(is_all_subresources(WHOLE));
        assert!(is_all_subresources([u32::MAX, 0, 3, 1, 0, 1]));
        assert!(is_all_subresources([u32::MAX, 0, u32::MAX, u32::MAX, 1, 1]));
    }

    #[test]
    fn explicit_single_subresource_and_plane_ranges_are_not_all_subresources() {
        for sub in [
            [0, 0, 0, 0, 0, 0],
            [1, 0, 0, 0, 0, 0],
            [1, 0, 3, 1, 0, 1],
            [1, 0, 0, 0, 1, 1],
            [0, 1, 0, 1, 0, 1],
            [0, 1, 0, 1, 1, 1],
            [0, 1, 0, 1, 0, 2],
            [0, u32::MAX, 0, u32::MAX, 0, 1],
            [0, u32::MAX, 0, u32::MAX, 1, 1],
            [0, u32::MAX, 0, u32::MAX, 0, 2],
        ] {
            assert!(!is_all_subresources(sub), "{sub:?}");
        }
    }

    #[test]
    fn invalid_or_out_of_bounds_ranges_are_not_all_subresources() {
        for sub in [
            [u32::MAX, 1, 0, 1, 0, 1],
            [u32::MAX, u32::MAX, 0, 1, 0, 1],
            [u32::MAX - 1, 0, 0, 0, 0, 0],
            [4, 1, 0, 1, 0, 1],
            [0, 1, 3, 1, 0, 0],
        ] {
            assert!(!is_all_subresources(sub), "{sub:?}");
        }
    }
}
