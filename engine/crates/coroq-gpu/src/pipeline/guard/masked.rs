// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::mem::ManuallyDrop;
use std::sync::{Once, OnceLock};

use coroq_shader::{Container, FourCC};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::BOOL;

use crate::host::card_as::parts;
use crate::host::vendor_profile::{self, Lever};

const LEFT_AS_IT_IS: D3D12_RENDER_TARGET_BLEND_DESC = D3D12_RENDER_TARGET_BLEND_DESC {
    BlendEnable: BOOL(1),
    LogicOpEnable: BOOL(0),
    SrcBlend: D3D12_BLEND_ZERO,
    DestBlend: D3D12_BLEND_ONE,
    BlendOp: D3D12_BLEND_OP_ADD,
    SrcBlendAlpha: D3D12_BLEND_ZERO,
    DestBlendAlpha: D3D12_BLEND_ONE,
    BlendOpAlpha: D3D12_BLEND_OP_ADD,
    LogicOp: D3D12_LOGIC_OP_NOOP,
    RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
};

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let switch = Lever::ArcMaskedTargets.switch();
        let on = on_for(std::env::var(switch).ok().as_deref(), vendor_profile::vendor());
        tracing::info!(
            on,
            "Arc masked targets: a colour target that a shader writes and its pipeline masks is written with what it \
             holds, which Intel's compiler takes beside a pixel left out ({switch}: auto on Intel cards, 0 off, 1 on)"
        );
        on
    })
}

fn on_for(value: Option<&str>, vendor: u32) -> bool {
    vendor_profile::state(Lever::ArcMaskedTargets, value, vendor) == Some(true)
}

fn blends_exactly(format: DXGI_FORMAT) -> bool {
    matches!(
        format,
        DXGI_FORMAT_R16G16B16A16_UNORM
            | DXGI_FORMAT_R10G10B10A2_UNORM
            | DXGI_FORMAT_R8G8B8A8_UNORM
            | DXGI_FORMAT_B8G8R8A8_UNORM
            | DXGI_FORMAT_R16G16_UNORM
            | DXGI_FORMAT_R8G8_UNORM
            | DXGI_FORMAT_R16_UNORM
            | DXGI_FORMAT_R8_UNORM
            | DXGI_FORMAT_A8_UNORM
    )
}

fn kept(blend: &D3D12_BLEND_DESC, targets: &[DXGI_FORMAT], written: impl FnOnce() -> u32) -> Option<D3D12_BLEND_DESC> {
    let given = |n: usize| &blend.RenderTarget[if blend.IndependentBlendEnable.as_bool() { n } else { 0 }];
    let (mut masked, mut coloured) = (0u32, 0u32);
    for (n, &format) in targets.iter().enumerate() {
        let given = given(n);
        if given.RenderTargetWriteMask != 0 {
            coloured |= 1 << n;
        } else if blends_exactly(format) && !given.LogicOpEnable.as_bool() {
            masked |= 1 << n;
        }
    }
    if masked == 0 || coloured == 0 {
        return None;
    }
    let written = written();
    let masked = masked & written;
    let to = |n: usize| if masked >> n & 1 != 0 { LEFT_AS_IT_IS } else { *given(n) };
    (masked != 0 && coloured & written != 0).then(|| D3D12_BLEND_DESC {
        AlphaToCoverageEnable: blend.AlphaToCoverageEnable,
        IndependentBlendEnable: true.into(),
        RenderTarget: std::array::from_fn(to),
    })
}

fn written(pixel: &[u8]) -> Option<u32> {
    const TARGET: u32 = 64;
    let container = Container::parse(pixel).ok()?;
    let outputs = container.part(FourCC::OSG1)?.data;
    let word = |at: usize| Some(u32::from_le_bytes(outputs.get(at..at + 4)?.try_into().ok()?));
    let mut written = 0;
    for n in 0..word(0)? as usize {
        let [index, system] = [8, 12].map(|at| word(8 + 32 * n + at));
        if system? == TARGET {
            written |= 1u32.checked_shl(index?).unwrap_or(0);
        }
    }
    Some(written)
}

unsafe fn written_by(pixel: &D3D12_SHADER_BYTECODE) -> u32 {
    if pixel.pShaderBytecode.is_null() {
        return 0;
    }
    written(unsafe { std::slice::from_raw_parts(pixel.pShaderBytecode.cast(), pixel.BytecodeLength) }).unwrap_or(0)
}

fn formats(targets: &[DXGI_FORMAT; 8], count: u32) -> &[DXGI_FORMAT] {
    &targets[..(count as usize).min(targets.len())]
}

type Graphics = ManuallyDrop<D3D12_GRAPHICS_PIPELINE_STATE_DESC>;

pub(super) unsafe fn graphics(desc: &D3D12_GRAPHICS_PIPELINE_STATE_DESC) -> Option<Graphics> {
    if on() { unsafe { graphics_kept(desc) } } else { None }
}

unsafe fn graphics_kept(desc: &D3D12_GRAPHICS_PIPELINE_STATE_DESC) -> Option<Graphics> {
    let targets = formats(&desc.RTVFormats, desc.NumRenderTargets);
    let blend = kept(&desc.BlendState, targets, || unsafe { written_by(&desc.PS) })?;
    let mut with = ManuallyDrop::new(unsafe { std::ptr::read(desc) });
    with.BlendState = blend;
    Some(with)
}

pub(super) struct Stream {
    _bytes: Vec<u64>,
    pub(super) desc: D3D12_PIPELINE_STATE_STREAM_DESC,
    pub(super) from_blob: bool,
}

pub(super) unsafe fn stream(desc: &D3D12_PIPELINE_STATE_STREAM_DESC) -> Option<Stream> {
    if on() { unsafe { stream_kept(desc) } } else { None }
}

unsafe fn stream_kept(desc: &D3D12_PIPELINE_STATE_STREAM_DESC) -> Option<Stream> {
    let (mut pixel, mut blend, mut targets, mut from_blob) = (None, None, None, false);
    for (kind, part) in unsafe { parts(desc) } {
        match kind {
            D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS => pixel = Some(part.cast::<D3D12_SHADER_BYTECODE>()),
            D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND => blend = Some(part.cast::<D3D12_BLEND_DESC>()),
            D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS => targets = Some(part.cast::<D3D12_RT_FORMAT_ARRAY>()),
            D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CACHED_PSO => from_blob = true,
            _ => {}
        }
    }
    let (Some(pixel), Some(blend), Some(targets)) = (pixel, blend, targets) else { return None };
    let targets = unsafe { &*targets };
    let targets = formats(&targets.RTFormats, targets.NumRenderTargets);
    let with = kept(unsafe { &*blend }, targets, || unsafe { written_by(&*pixel) })?;
    let from = desc.pPipelineStateSubobjectStream.cast::<u8>().cast_const();
    let at = blend.cast::<u8>() as usize - from as usize;
    let mut bytes = vec![0u64; desc.SizeInBytes.div_ceil(size_of::<u64>())];
    unsafe {
        from.copy_to_nonoverlapping(bytes.as_mut_ptr().cast(), desc.SizeInBytes);
        bytes.as_mut_ptr().cast::<u8>().add(at).cast::<D3D12_BLEND_DESC>().write(with);
    }
    let desc = D3D12_PIPELINE_STATE_STREAM_DESC { pPipelineStateSubobjectStream: bytes.as_mut_ptr().cast(), ..*desc };
    Some(Stream { _bytes: bytes, desc, from_blob })
}

type Made = windows::core::Result<ID3D12PipelineState>;

pub(super) fn kept_or_as_asked(
    from_blob: bool,
    kept: impl FnOnce() -> Made,
    as_asked: impl FnOnce() -> Made,
) -> Made {
    static SAID: Once = Once::new();
    let made = kept();
    if !from_blob || made.is_ok() || super::FAULT.get().is_some() {
        return made;
    }
    let as_prepared = as_asked();
    if as_prepared.is_err() {
        super::FAULT.set(None);
        return made;
    }
    SAID.call_once(|| {
        tracing::info!(
            "Arc masked targets: a pipeline prepared by an earlier version, its masked targets left unwritten, is \
             loaded as it was prepared"
        );
    });
    as_prepared
}

#[cfg(test)]
mod tests {
    use std::ffi::c_void;

    use coroq_shader::HwStage;
    use coroq_shader::native::StageIo;
    use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG};
    use windows::core::{HRESULT, Interface};

    use super::*;
    use crate::host::vendor_profile::{AMD, INTEL, NVIDIA};
    use crate::pipeline::amd::pictures::{CLEARED, Pictures, container, made, part, state};
    use crate::pipeline::guard::{self, FAULT, Fault};
    use crate::submission::draw::title_for_test;

    const ALL: u8 = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;

    #[repr(C, align(8))]
    struct Part<T>(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE, T);

    const ONES: [u32; 6] = [0x7E08_02F2, 0xF800_000F, 0x0404_0404, 0xF800_181F, 0x0404_0404, 0xBF81_0000];

    fn writes(masks: &[u8], apart: bool) -> D3D12_BLEND_DESC {
        let mut blend = D3D12_BLEND_DESC { IndependentBlendEnable: apart.into(), ..Default::default() };
        for (target, &mask) in blend.RenderTarget.iter_mut().zip(masks) {
            target.RenderTargetWriteMask = mask;
        }
        blend
    }

    #[test]
    fn only_intel_cards_keep_what_a_target_holds() {
        for (vendor, on) in [(INTEL, true), (AMD, false), (NVIDIA, false), (0, false)] {
            assert_eq!(on_for(None, vendor), on);
            assert!(on_for(Some("1"), vendor) && !on_for(Some("0"), vendor));
        }
    }

    fn pixel(targets: &[u32]) -> Vec<u8> {
        let colours = targets.iter().map(|&n| ("SV_Target", n, 64, 15));
        let outputs: Vec<_> = colours.chain([("SV_Depth", 0, 65, 1)]).collect();
        container([(FourCC::ISG1, part(&[("TEXCOORD", 3, 0, 15)])), (FourCC::OSG1, part(&outputs))])
    }

    #[test]
    fn a_shader_tells_the_targets_it_writes() {
        for (targets, mask) in [(&[][..], 0), (&[0], 1), (&[0, 2, 7], 0b1000_0101)] {
            assert_eq!(written(&pixel(targets)), Some(mask), "{targets:?}");
        }
        assert_eq!(written(b"not a container"), None);
    }

    #[test]
    fn a_target_the_pipeline_masks_is_written_with_what_it_holds() {
        let (colour, whole) = (DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R32_UINT);
        let not_asked = || -> u32 { panic!("the shader is read only beside a masked target and a coloured one") };
        assert_eq!(kept(&writes(&[ALL, ALL], true), &[colour, colour], not_asked), None);
        assert_eq!(kept(&writes(&[0, 0], true), &[colour, colour], not_asked), None, "no colour at all stays as it is");
        for other in [whole, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_FORMAT_UNKNOWN] {
            let host = kept(&writes(&[0, ALL], true), &[other, colour], not_asked);
            assert_eq!(host, None, "{other:?} may not give back what it held");
        }
        assert_eq!(kept(&writes(&[ALL, 0], true), &[colour], not_asked), None, "past the last target");
        assert_eq!(kept(&writes(&[ALL, 0], false), &[colour, colour], not_asked), None, "the first state is everyone's");
        for (written, target) in [(0b01, "masked"), (0b10, "coloured")] {
            let host = kept(&writes(&[ALL, 0], true), &[colour, colour], || written);
            assert_eq!(host, None, "the shader leaves the {target} one");
        }

        let given = writes(&[ALL, 0, 7, 0], true);
        let host = kept(&given, &[colour; 4], || 0b0111).expect("changed");
        assert!(host.IndependentBlendEnable.as_bool());
        assert_eq!(host.RenderTarget[1], LEFT_AS_IT_IS);
        for n in [0, 2, 3, 7] {
            assert_eq!(host.RenderTarget[n], given.RenderTarget[n], "target {n}");
        }

        let mut logic = writes(&[ALL, 0], true);
        logic.RenderTarget[1].LogicOpEnable = true.into();
        assert_eq!(kept(&logic, &[colour, colour], not_asked), None, "a logic operation and a blend do not go together");
    }

    #[test]
    fn a_stream_is_changed_where_its_blend_stands() {
        #[repr(C)]
        struct Parts {
            mask: Part<u32>,
            pixel: Part<D3D12_SHADER_BYTECODE>,
            blend: Part<D3D12_BLEND_DESC>,
            targets: Part<D3D12_RT_FORMAT_ARRAY>,
        }
        let mut targets = D3D12_RT_FORMAT_ARRAY { NumRenderTargets: 2, ..Default::default() };
        targets.RTFormats[..2].fill(DXGI_FORMAT_B8G8R8A8_UNORM);
        let shader = pixel(&[0, 1]);
        let code = D3D12_SHADER_BYTECODE { pShaderBytecode: shader.as_ptr().cast(), BytecodeLength: shader.len() };
        for (pixel, mask, changed) in [(code, 0, true), (code, ALL, false), (D3D12_SHADER_BYTECODE::default(), 0, false)] {
            let mut given = Parts {
                mask: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_MASK, 77),
                pixel: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS, pixel),
                blend: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND, writes(&[mask, ALL], true)),
                targets: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS, targets),
            };
            let desc = D3D12_PIPELINE_STATE_STREAM_DESC {
                SizeInBytes: size_of::<Parts>(),
                pPipelineStateSubobjectStream: std::ptr::from_mut(&mut given).cast(),
            };
            let with = unsafe { stream_kept(&desc) };
            assert_eq!(with.is_some(), changed);
            let Some(with) = with else { continue };
            let host = unsafe { &*with.desc.pPipelineStateSubobjectStream.cast::<Parts>() };
            assert_eq!((with.desc.SizeInBytes, host.mask.1, host.targets.1), (size_of::<Parts>(), 77, targets));
            assert_eq!((host.pixel.1.pShaderBytecode, host.blend.1.RenderTarget[0]), (pixel.pShaderBytecode, LEFT_AS_IT_IS));
            assert_eq!(given.blend.1.RenderTarget[0].RenderTargetWriteMask, 0, "the caller's own is not touched");
        }
    }

    #[test]
    fn both_states_draw_the_same_pictures() {
        let _alone = crate::host::software_device_alone();
        let pictures = Pictures::new();
        let io = StageIo::Ps { inputs: Vec::new(), input_addr: 0, db_shader_control: 0, patches: Vec::new() };
        let targets = part(&[("SV_Target", 0, 64, 15), ("SV_Target", 1, 64, 15)]);
        let ones = made(HwStage::Ps, io, &ONES, part(&[("SV_Position", 0, 1, 15)]), targets, false);
        let mut desc = ManuallyDrop::new(pictures.described(&ones, state(D3D12_COMPARISON_FUNC_ALWAYS, D3D12_STENCIL_OP_KEEP)));
        desc.BlendState = writes(&[ALL, 0], true);
        let second = desc.BlendState.RenderTarget[1];
        let [given, host] = [second, LEFT_AS_IT_IS].map(|second| {
            desc.BlendState.RenderTarget[1] = second;
            let pipeline = unsafe { pictures.device.CreateGraphicsPipelineState(&*desc) }.expect("a pipeline");
            pictures.drawn_with(&pipeline, 0.0)
        });
        assert_eq!(given, host);
        assert!(host[0].iter().all(|&word| word == 1f32.to_bits()));
        assert!(host[1].iter().all(|&word| word == CLEARED.to_bits()));
    }

    #[test]
    fn only_a_pipeline_whose_blob_is_refused_is_made_as_it_was_asked() {
        let refused = |code: HRESULT| Made::Err(code.into());
        let not_asked = || -> Made { panic!("made as it was asked") };
        let fault = Some((Fault::default(), true));
        FAULT.set(None);
        assert_eq!(kept_or_as_asked(false, || refused(E_INVALIDARG), not_asked).unwrap_err().code(), E_INVALIDARG);
        FAULT.set(fault);
        assert_eq!(kept_or_as_asked(true, || refused(E_FAIL), not_asked).unwrap_err().code(), E_FAIL);
        FAULT.set(None);
        let faults = || {
            FAULT.set(fault);
            refused(E_FAIL)
        };
        assert_eq!(kept_or_as_asked(true, || refused(E_INVALIDARG), faults).unwrap_err().code(), E_INVALIDARG);
        assert_eq!(FAULT.get(), None, "it is made once more, without the blob");
    }

    fn blob_of(pipeline: &ID3D12PipelineState) -> Vec<u8> {
        let blob = unsafe { pipeline.GetCachedBlob() }.expect("its blob");
        unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()) }.to_vec()
    }

    fn in_a_stream(
        desc: &D3D12_GRAPHICS_PIPELINE_STATE_DESC,
        make: impl Fn(&D3D12_PIPELINE_STATE_STREAM_DESC) -> Made,
    ) -> Made {
        #[repr(C)]
        struct Parts {
            root: Part<*mut c_void>,
            vertex: Part<D3D12_SHADER_BYTECODE>,
            pixel: Part<D3D12_SHADER_BYTECODE>,
            blend: Part<D3D12_BLEND_DESC>,
            raster: Part<D3D12_RASTERIZER_DESC>,
            depth: Part<D3D12_DEPTH_STENCIL_DESC>,
            topology: Part<D3D12_PRIMITIVE_TOPOLOGY_TYPE>,
            targets: Part<D3D12_RT_FORMAT_ARRAY>,
            deep: Part<DXGI_FORMAT>,
            blob: Part<D3D12_CACHED_PIPELINE_STATE>,
        }
        let root = unsafe { std::mem::transmute_copy(&desc.pRootSignature) };
        let targets = D3D12_RT_FORMAT_ARRAY { RTFormats: desc.RTVFormats, NumRenderTargets: desc.NumRenderTargets };
        let mut parts = Parts {
            root: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE, root),
            vertex: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS, desc.VS),
            pixel: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS, desc.PS),
            blend: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND, desc.BlendState),
            raster: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER, desc.RasterizerState),
            depth: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL, desc.DepthStencilState),
            topology: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PRIMITIVE_TOPOLOGY, desc.PrimitiveTopologyType),
            targets: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS, targets),
            deep: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL_FORMAT, desc.DSVFormat),
            blob: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CACHED_PSO, desc.CachedPSO),
        };
        let left_out = if desc.CachedPSO.pCachedBlob.is_null() { size_of_val(&parts.blob) } else { 0 };
        make(&D3D12_PIPELINE_STATE_STREAM_DESC {
            SizeInBytes: size_of::<Parts>() - left_out,
            pPipelineStateSubobjectStream: std::ptr::from_mut(&mut parts).cast(),
        })
    }

    fn loads_a_blob_as_it_was_prepared(
        asked: &Graphics,
        host: impl Fn(&Graphics) -> Made,
        ours: impl Fn(&Graphics) -> Made,
    ) {
        let kept = unsafe { graphics_kept(asked) }.expect("a target the pipeline masks");
        let with = |desc: &Graphics, blob: &[u8]| {
            let mut desc = ManuallyDrop::new(unsafe { std::ptr::read(&**desc) });
            desc.CachedPSO =
                D3D12_CACHED_PIPELINE_STATE { pCachedBlob: blob.as_ptr().cast(), CachedBlobSizeInBytes: blob.len() };
            desc
        };
        let taken = |blob: &[u8]| [asked, &kept].map(|desc| host(&with(desc, blob)).is_ok());
        let [before, today] = [asked, &kept].map(|desc| blob_of(&host(desc).expect("a pipeline")));
        assert_eq!([taken(&before), taken(&today)], [[true, false], [false, true]], "a blob goes with its own state");
        for (blob, state) in [(&before, [true, false]), (&today, [false, true])] {
            let loaded = ours(&with(asked, blob)).expect("loaded");
            assert_eq!(taken(&blob_of(&loaded)), state, "loaded as it was prepared");
        }
        assert_eq!(taken(&blob_of(&ours(asked).expect("made"))), [false, true], "made in today's state without a blob");
    }

    #[test]
    fn a_pipeline_prepared_by_an_earlier_version_is_loaded_as_it_was_prepared() {
        const NAME: &str = "a_pipeline_prepared_by_an_earlier_version_is_loaded_as_it_was_prepared";
        if !title_for_test::is_the_child() {
            let on = [(Lever::ArcMaskedTargets.switch(), "1")];
            return title_for_test::in_a_process_with(module_path!(), NAME, true, &on);
        }
        let pictures = Pictures::new();
        let io = StageIo::Ps { inputs: Vec::new(), input_addr: 0, db_shader_control: 0, patches: Vec::new() };
        let targets = part(&[("SV_Target", 0, 64, 15), ("SV_Target", 1, 64, 15)]);
        let ones = made(HwStage::Ps, io, &ONES, part(&[("SV_Position", 0, 1, 15)]), targets, false);
        let depth = state(D3D12_COMPARISON_FUNC_ALWAYS, D3D12_STENCIL_OP_KEEP);
        let mut asked = ManuallyDrop::new(pictures.described(&ones, depth));
        asked.RTVFormats[..2].fill(DXGI_FORMAT_R8G8B8A8_UNORM);
        asked.BlendState = writes(&[ALL, 0], true);

        let device = &pictures.device;
        loads_a_blob_as_it_was_prepared(
            &asked,
            |desc| unsafe { device.CreateGraphicsPipelineState(&**desc) },
            |desc| unsafe { guard::graphics(device, desc) },
        );
        let device: ID3D12Device2 = device.cast().expect("a device that takes streams");
        loads_a_blob_as_it_was_prepared(
            &asked,
            |desc| in_a_stream(desc, |stream| unsafe { device.CreatePipelineState(stream) }),
            |desc| in_a_stream(desc, |stream| unsafe { guard::stream(&device, stream) }),
        );
    }
}
