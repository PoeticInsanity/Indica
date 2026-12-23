// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::process::Command;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

use super::sheet::{Feature, Offer, SHEETS, Sheet};
use super::*;
use crate::pipeline::intel::Texels;

const CHILD: &str = "COROQ_TEST_CARD_CHILD";
const AT_ONCE: usize = 6;

macro_rules! programs {
    ($($name:literal),* $(,)?) => { [$(($name, include_bytes!(concat!("programs/", $name, ".dxil")).as_slice())),*] };
}

pub(crate) fn is_the_child() -> bool {
    std::env::var_os(CHILD).is_some()
}

pub(crate) fn of_each_card(module: &str, name: &str) -> Vec<(&'static Sheet, String)> {
    of_cards(&SHEETS.each_ref(), module, name, &[])
}

pub(crate) fn of_cards(
    cards: &[&'static Sheet],
    module: &str,
    name: &str,
    set: &[(&str, &str)],
) -> Vec<(&'static Sheet, String)> {
    let filter = format!("{}::{name}", module.split_once("::").expect("a module").1);
    let one = |sheet: &'static Sheet| {
        let output = Command::new(std::env::current_exe().expect("test executable"))
            .args(["--exact", &filter, "--nocapture", "--test-threads=1", "--include-ignored"])
            .envs([(CHILD, "1"), ("COROQ_D3D12_WARP", "1"), (SWITCH, sheet.word)])
            .envs(set.iter().copied())
            .output()
            .expect("a card's test in a process of its own");
        let said = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(
            output.status.success() && said.contains("1 passed"),
            "{}: {}\n{said}\n{}",
            sheet.word,
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        (sheet, said)
    };
    cards
        .chunks(AT_ONCE)
        .flat_map(|cards| {
            std::thread::scope(|scope| {
                let running: Vec<_> = cards.iter().map(|&sheet| scope.spawn(move || one(sheet))).collect();
                running.into_iter().map(|run| run.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect::<Vec<_>>()
            })
        })
        .collect()
}

pub(crate) fn missing(sheet: &Sheet, code: &[u8]) -> Option<String> {
    program::missing(&sheet.offer, code)
}

pub(crate) fn has_doubles(sheet: &Sheet) -> bool {
    sheet.offer.features.has(Feature::Doubles)
}

pub(crate) fn has_typed_atomics(sheet: &Sheet) -> bool {
    sheet.offer.features.has(Feature::TypedAtomics)
}

pub(crate) fn that_are(like: impl Fn(&Sheet) -> bool) -> Vec<&'static Sheet> {
    SHEETS.iter().filter(|sheet| like(sheet)).collect()
}

fn warp() -> (IDXGIAdapter1, ID3D12Device) {
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let warp: IDXGIAdapter1 = factory.EnumWarpAdapter().expect("WARP");
        let mut made: Option<ID3D12Device> = None;
        D3D12CreateDevice(&warp, windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0, &mut made).expect("a device");
        (warp, made.expect("a device"))
    }
}

fn root(device: &ID3D12Device) -> ID3D12RootSignature {
    let range = D3D12_DESCRIPTOR_RANGE {
        RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
        NumDescriptors: 2,
        BaseShaderRegister: 2,
        ..Default::default()
    };
    let direct = |kind, register| D3D12_ROOT_PARAMETER {
        ParameterType: kind,
        Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: register, RegisterSpace: 0 } },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let table = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: &range },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let parts = [
        direct(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
        direct(D3D12_ROOT_PARAMETER_TYPE_UAV, 1),
        table,
        direct(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
    ];
    let desc = D3D12_ROOT_SIGNATURE_DESC { NumParameters: parts.len() as u32, pParameters: parts.as_ptr(), ..Default::default() };
    unsafe { made_from(device, &desc) }.expect("a root signature")
}

unsafe fn made_from(device: &ID3D12Device, desc: &D3D12_ROOT_SIGNATURE_DESC) -> windows::core::Result<ID3D12RootSignature> {
    unsafe {
        let mut blob = None;
        D3D12SerializeRootSignature(desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).expect("a root signature");
        let blob = blob.expect("a root signature");
        device.CreateRootSignature(0, std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()))
    }
}

fn takes_roots(device: &ID3D12Device, stage: D3D12_SHADER_VISIBILITY, flags: D3D12_ROOT_SIGNATURE_FLAGS) -> bool {
    let view = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_CBV,
        Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } },
        ShaderVisibility: stage,
    };
    let desc = D3D12_ROOT_SIGNATURE_DESC { NumParameters: 1, pParameters: &view, Flags: flags, ..Default::default() };
    unsafe { made_from(device, &desc) }.is_ok()
}

fn takes_orders(device: &ID3D12Device, kind: D3D12_INDIRECT_ARGUMENT_TYPE) -> bool {
    let argument = D3D12_INDIRECT_ARGUMENT_DESC { Type: kind, ..Default::default() };
    let desc = D3D12_COMMAND_SIGNATURE_DESC {
        ByteStride: size_of::<D3D12_DISPATCH_RAYS_DESC>() as u32,
        NumArgumentDescs: 1,
        pArgumentDescs: &argument,
        NodeMask: 0,
    };
    let mut made: Option<ID3D12CommandSignature> = None;
    unsafe { device.CreateCommandSignature(&desc, None::<&ID3D12RootSignature>, &mut made) }.is_ok() && made.is_some()
}

fn bytecode(code: &[u8]) -> D3D12_SHADER_BYTECODE {
    D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() }
}

#[repr(C, align(8))]
struct Part<T>(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE, T);

fn makes(device: &ID3D12Device, root: &ID3D12RootSignature, name: &str, code: &[u8]) -> bool {
    let vertex = include_bytes!("programs/vertex.dxil");
    let pixel = include_bytes!("programs/pixel.dxil");
    let raw = std::mem::ManuallyDrop::new(Some(root.clone()));
    let raster = D3D12_RASTERIZER_DESC {
        FillMode: D3D12_FILL_MODE_SOLID,
        CullMode: D3D12_CULL_MODE_NONE,
        ConservativeRaster: if name == "conservative" {
            D3D12_CONSERVATIVE_RASTERIZATION_MODE_ON
        } else {
            D3D12_CONSERVATIVE_RASTERIZATION_MODE_OFF
        },
        ..Default::default()
    };
    let made: windows::core::Result<ID3D12PipelineState> = unsafe {
        match name {
            "mesh" => {
                #[repr(C)]
                struct Stream {
                    root: Part<*mut std::ffi::c_void>,
                    mesh: Part<D3D12_SHADER_BYTECODE>,
                    pixel: Part<D3D12_SHADER_BYTECODE>,
                    raster: Part<D3D12_RASTERIZER_DESC>,
                    targets: Part<D3D12_RT_FORMAT_ARRAY>,
                }
                let mut stream = Stream {
                    root: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE, root.as_raw()),
                    mesh: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS, bytecode(code)),
                    pixel: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS, bytecode(pixel)),
                    raster: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER, raster),
                    targets: Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS, {
                        let mut targets = D3D12_RT_FORMAT_ARRAY { NumRenderTargets: 1, ..Default::default() };
                        targets.RTFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
                        targets
                    }),
                };
                device.cast::<ID3D12Device2>().expect("pipeline streams").CreatePipelineState(&D3D12_PIPELINE_STATE_STREAM_DESC {
                    SizeInBytes: size_of::<Stream>(),
                    pPipelineStateSubobjectStream: (&raw mut stream).cast(),
                })
            }
            "vertex" | "pixel" | "barycentrics" | "stencil" | "ordered" | "rate" | "conservative" => {
                let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                    pRootSignature: raw,
                    VS: bytecode(vertex),
                    PS: bytecode(if name == "vertex" { pixel } else { code }),
                    SampleMask: u32::MAX,
                    RasterizerState: raster,
                    PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                    NumRenderTargets: 1,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    ..Default::default()
                };
                desc.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
                desc.BlendState.RenderTarget[0].RenderTargetWriteMask = 15;
                device.CreateGraphicsPipelineState(&desc)
            }
            _ => device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: raw,
                CS: bytecode(code),
                ..Default::default()
            }),
        }
    };
    made.is_ok()
}

fn needed(name: &str) -> Option<Feature> {
    match name {
        "mesh" => Some(Feature::Mesh),
        "barycentrics" => Some(Feature::Barycentrics),
        "stencil" => Some(Feature::StencilRef),
        "ordered" => Some(Feature::OrderedViews),
        "doubles" => Some(Feature::Doubles),
        "halves" => Some(Feature::Native16),
        "typed_atomics" => Some(Feature::TypedAtomics),
        "group_atomics" => Some(Feature::GroupAtomics),
        _ => None,
    }
}

fn holds(offer: &Offer, name: &str) -> bool {
    let waves = |lanes: u32| (offer.waves[0]..=offer.waves[1]).contains(&lanes);
    match name {
        "model67" => offer.shader_model >= 0x67,
        "model68" => offer.shader_model >= 0x68,
        "rays" => offer.ray_tracing >= 11,
        "rate" => offer.shading_rates > 0,
        "conservative" => offer.conservative > 0,
        "wave4" => waves(4),
        "wave16" => waves(16),
        "wave32" => waves(32),
        "wave64" => waves(64),
        _ => needed(name).is_none_or(|feature| offer.features.has(feature)),
    }
}

#[test]
fn a_card_is_named_by_its_word_and_nothing_else() {
    for sheet in &SHEETS {
        assert!(std::ptr::eq(asked_in(Some(sheet.word)).expect("known").expect("a sheet"), sheet));
    }
    assert_eq!(asked_in(Some(" RTX 2060 ")).expect("known").expect("a sheet").device, 0x1f08);
    assert!(asked_in(None).expect("unset").is_none());
    assert!(asked_in(Some("  ")).expect("unset").is_none());
    let unknown = asked_in(Some("voodoo2")).expect_err("no such card");
    assert!(unknown.contains("voodoo2") && unknown.contains("gtx1060") && unknown.contains("140v"), "{unknown}");
}

#[test]
fn a_simulated_card_keeps_nothing_the_real_one_has_not() {
    let rtx = SHEETS.iter().find(|s| s.word == "rtx5080").expect("a sheet").offer;
    let polaris = SHEETS.iter().find(|s| s.word == "rx580").expect("a sheet").offer;
    let met = polaris.met_by(&rtx);
    assert_eq!(met, Offer { waves: polaris.waves, ..rtx.met_by(&polaris) });
    assert!(!met.features.has(Feature::Barriers) && !met.features.has(Feature::StencilRef));
    assert_eq!((met.shader_model, met.ray_tracing, met.tiled), (0x67, 0, 2));
}

#[test]
fn the_memory_a_chip_shares_with_the_pc_is_memory_it_holds() {
    const OFF: &str = "COROQ_CARD_SHARED_MEMORY";
    if !is_the_child() {
        let cards: Vec<_> = SHEETS.iter().filter(|s| s.offer.shared_memory || s.word == "rtx2060").collect();
        assert_eq!(cards.len(), 3);
        for set in [&[][..], &[(OFF, "0")]] {
            of_cards(&cards, module_path!(), "the_memory_a_chip_shares_with_the_pc_is_memory_it_holds", set);
        }
        return;
    }
    let sheet = sheet().expect("the card asked for");
    crate::host::install_warp_or_say_why();
    let shared = if sheet.offer.shared_memory && std::env::var_os(OFF).is_none() { sheet.shared_mb } else { 0 };
    let sizes = [crate::memory::ballast::own_size(), crate::memory::ballast::effective_size()];
    assert_eq!(sizes.map(|bytes| bytes >> 20), [sheet.own_mb, sheet.own_mb + shared], "{}", sheet.word);
}

#[test]
fn direct3d_answers_and_refuses_as_the_card() {
    if !is_the_child() {
        for (sheet, said) in of_each_card(module_path!(), "direct3d_answers_and_refuses_as_the_card") {
            println!("{}: {}", sheet.word, said.lines().filter_map(|l| l.strip_prefix("card| ")).collect::<Vec<_>>().join("; "));
        }
        return;
    }
    let sheet = sheet().expect("the card asked for");
    let (adapter, device) = warp();
    let real = device::offered(&device);
    super::adapter(Some(&adapter)).expect("the adapter posed");
    super::device(&device).expect("the device posed");
    super::device(&device).expect("posed once");
    let offer = device::offered(&device);
    assert_eq!(offer, real.met_by(&sheet.offer));
    let texels = Texels {
        typed_atomics64: offer.features.has(Feature::TypedAtomics),
        ordered_views: offer.features.has(Feature::OrderedViews),
        typed_reads: true,
    };
    assert_eq!(crate::host::capabilities::texels(&device), texels, "{}", sheet.word);
    let desc = unsafe { adapter.GetDesc1() }.expect("a description");
    assert_eq!((desc.VendorId, desc.DeviceId, desc.DedicatedVideoMemory as u64), (sheet.vendor, sheet.device, sheet.own_mb << 20));
    assert_ne!(desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32, 0);
    let mut memory = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    let third = adapter.cast::<IDXGIAdapter3>().expect("its memory");
    unsafe { third.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut memory) }.expect("its memory");
    assert_eq!(memory.Budget, sheet.budget_mb << 20);
    println!("\ncard| {offer:?}");
    let root = root(&device);
    let mut kept_from_it = Vec::new();
    let all = programs![
        "vertex", "pixel", "mesh", "barycentrics", "stencil", "ordered", "rate", "plain", "model67", "model68", "doubles",
        "rays", "raw_atomics", "typed_atomics", "group_atomics", "halves", "wave4", "wave16", "wave32", "wave64",
    ];
    let conservative = ("conservative", include_bytes!("programs/pixel.dxil").as_slice());
    for (name, code) in all.into_iter().chain([conservative]) {
        let made = makes(&device, &root, name, code);
        assert_eq!(made, holds(&offer, name), "{}: {name}; refused: {:?}", sheet.word, refusals());
        if !made {
            kept_from_it.push(name);
        }
    }
    let (meshes, all) = (offer.features.has(Feature::Mesh), D3D12_SHADER_VISIBILITY_ALL);
    for (what, made, there) in [
        ("orders of draws", takes_orders(&device, D3D12_INDIRECT_ARGUMENT_TYPE_DRAW), true),
        ("orders of mesh groups", takes_orders(&device, D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH_MESH), meshes),
        ("orders of rays", takes_orders(&device, D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH_RAYS), offer.ray_tracing >= 11),
        ("roots for all", takes_roots(&device, all, D3D12_ROOT_SIGNATURE_FLAG_DENY_HULL_SHADER_ROOT_ACCESS), true),
        ("roots for meshes", takes_roots(&device, D3D12_SHADER_VISIBILITY_MESH, D3D12_ROOT_SIGNATURE_FLAG_NONE), meshes),
        ("roots kept from meshes", takes_roots(&device, all, D3D12_ROOT_SIGNATURE_FLAG_DENY_MESH_SHADER_ROOT_ACCESS), meshes),
    ] {
        assert_eq!(made, there, "{}: {what}; refused: {:?}", sheet.word, refusals());
        if !made {
            kept_from_it.push(what);
        }
    }
    println!("card| without {kept_from_it:?}");
    for why in refusals() {
        println!("card| {why}");
    }
}
