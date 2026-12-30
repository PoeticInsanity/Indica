// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::time::{Duration, Instant};

use coroq_shader::emit::ROOT_CBV_SPACE;
use coroq_shader::emit::emulated::{Form, with_forms};
use coroq_shader::emit::mesh_fold::probe::{self, IN_VAIN, PACE_HEAD, Pace, RECORD_SLOT, Recorded, Source, Way, ZERO_BYTES};
use coroq_shader::emit::mesh_fold::{active, take_kept, take_said, without};
use coroq_shader::emit::tried::{FORKS, KEEP, trying};
use coroq_shader::emit::validator::{self, Validator};
use coroq_shader::emit::{Vendor, set_host_vendor, was};
use windows::Win32::Foundation::{E_INVALIDARG, HANDLE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, IDXGIAdapter1, IDXGIFactory6,
};
use windows::core::{Interface, Result};

use super::super::super::containers;
use super::super::super::make::for_test::once_there_is_room;
use super::super::{GraphicsState, HostPipeline, mesh_pipeline, root_signature};
use super::{unfolded, unfolds};
use crate::diag::turns;
use crate::host::card_as::{self, Feature};
use crate::host::transition;

mod forks;
mod key;

const GROUPS: u32 = 16;
const SALTS: u32 = 8;
const SIDE: u32 = 128;
const UNWRITTEN: u32 = 0xcdcd_cdcd;
const FOLDER: &str = "COROQ_MESH_PROGRAMS";
const ALONE: &str = "COROQ_MESH_PROGRAM";
const DRED: &str = "COROQ_D3D12_DRED";
const MAKE: &str = "COROQ_TEST_CARD";
const PACED: u32 = 16_384;
const ROUNDS: usize = 15;
const WARM: Duration = Duration::from_secs(3);
const SIZES: [[u32; 2]; 5] = [[8, 8], [24, 30], [56, 62], [88, 94], [120, 126]];
const WAYS: [Way; 3] = [Way::Before, Way::Counted, Way::Folded];
const HEAD: u32 = 256;
const DRAWS: usize = 120;
const NO_VERTEX: &str = "Not all elements of output SV_Position were written";
const TOO_LARGE: &str = "output size is greater than 32768";

struct Card {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    root: ID3D12RootSignature,
    root_blob: Vec<u8>,
    zeros: ID3D12Resource,
    pixel: Vec<u8>,
    lanes: u32,
    widest: u32,
    make: Vendor,
    validator: RefCell<Option<Validator>>,
}

#[derive(Debug, Default)]
struct Tally {
    drawn: u32,
    kept: u32,
    not_folded: u32,
    in_vain: u32,
    no_vertex: u32,
    too_large: u32,
    endless: u32,
    reads_left: u32,
    empty: u32,
    partial: u32,
    full: u32,
    stray: u32,
    foretold: u32,
    dull: u32,
    shown: u64,
    vertices: u64,
    unlike: u64,
    pixels: u64,
}

impl Tally {
    fn passed_over(&self) -> u32 {
        self.dull + self.endless + self.too_large
    }
}

fn buffer(device: &ID3D12Device, size: u64, kind: D3D12_HEAP_TYPE, flags: D3D12_RESOURCE_FLAGS) -> Result<ID3D12Resource> {
    let state = match kind {
        D3D12_HEAP_TYPE_UPLOAD => D3D12_RESOURCE_STATE_GENERIC_READ,
        D3D12_HEAP_TYPE_READBACK => D3D12_RESOURCE_STATE_COPY_DEST,
        _ => D3D12_RESOURCE_STATE_COMMON,
    };
    resource(device, kind, &D3D12_RESOURCE_DESC { Flags: flags, ..crate::memory::alias_pool::buffer_desc(size) }, state)
}

fn resource(
    device: &ID3D12Device,
    kind: D3D12_HEAP_TYPE,
    desc: &D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> Result<ID3D12Resource> {
    let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made)? };
    made.ok_or_else(windows::core::Error::empty)
}

fn made_as_before(source: &Source<'_>) -> std::result::Result<(), String> {
    let [old, new] = probe::with_waves(32, || [false, true].map(|folded| probe::translated(source, folded)));
    if old? == new? { Ok(()) } else { Err("not folded, yet another program".into()) }
}

fn clock() -> String {
    let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!("{:02}:{:02}:{:02}.{:03}", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds)
}

fn keep_a_trail() -> Result<()> {
    let mut settings: Option<ID3D12DeviceRemovedExtendedDataSettings> = None;
    unsafe {
        D3D12GetDebugInterface(&mut settings)?;
        let settings = settings.ok_or_else(windows::core::Error::empty)?;
        settings.SetAutoBreadcrumbsEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
        settings.SetPageFaultEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
    }
    eprintln!("DRED: on");
    Ok(())
}

fn make_asked_for() -> Vendor {
    std::env::var(MAKE).map_or(Vendor::Nvidia, |make| Vendor::parse(&make).expect(MAKE))
}

fn whole_picture() -> D3D12_VIEWPORT {
    D3D12_VIEWPORT { Width: SIDE as f32, Height: SIDE as f32, MaxDepth: 1.0, ..Default::default() }
}

impl Card {
    fn new(warp: bool) -> Result<Card> {
        unsafe {
            let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let adapter: IDXGIAdapter1 = if warp {
                factory.EnumWarpAdapter()?
            } else {
                factory.EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE)?
            };
            if std::env::var(DRED).as_deref() == Ok("1") {
                keep_a_trail()?;
            }
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device)?;
            let device = device.ok_or_else(windows::core::Error::empty)?;
            let mut waves = D3D12_FEATURE_DATA_D3D12_OPTIONS1::default();
            let mut mesh = D3D12_FEATURE_DATA_D3D12_OPTIONS7::default();
            device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS1, (&raw mut waves).cast(), size_of_val(&waves) as u32)?;
            device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS7, (&raw mut mesh).cast(), size_of_val(&mesh) as u32)?;
            assert_ne!(mesh.MeshShaderTier, D3D12_MESH_SHADER_TIER_NOT_SUPPORTED);
            let queue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())?;
            let slots = [D3D12_ROOT_PARAMETER_TYPE_UAV, D3D12_ROOT_PARAMETER_TYPE_SRV].map(root_parameter);
            let (root, root_blob) = root_signature(&device, &slots, &[], false, D3D12_ROOT_SIGNATURE_FLAG_NONE)?;
            let zeros = buffer(&device, ZERO_BYTES.into(), D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_NONE)?;
            let validator = Validator::load(Validator::default_path().as_deref()).ok();
            assert!(validator.is_some() || !validator::required());
            Ok(Card {
                device,
                queue,
                root,
                root_blob,
                zeros,
                pixel: probe::pixel(),
                lanes: waves.WaveLaneCountMin,
                widest: waves.WaveLaneCountMax.max(waves.WaveLaneCountMin),
                make: if warp { make_asked_for() } else { Vendor::from_pci(adapter.GetDesc1()?.VendorId) },
                validator: RefCell::new(validator),
            })
        }
    }

    fn pipeline(&self, mesh: &[u8]) -> Result<ID3D12PipelineState> {
        let code = |b: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: b.as_ptr().cast(), BytecodeLength: b.len() };
        let mut g = GraphicsState::default();
        g.targets.NumRenderTargets = 1;
        g.targets.RTFormats[0] = DXGI_FORMAT_R16_FLOAT;
        g.blend.RenderTarget[0].BlendEnable = true.into();
        g.blend.RenderTarget[0].DestBlend = D3D12_BLEND_ONE;
        g.rasterizer.CullMode = D3D12_CULL_MODE_NONE;
        g.depth.DepthEnable = false.into();
        let name = super::super::super::blobs::name("mesh triangles", &self.root_blob, &[mesh, &self.pixel], "test");
        once_there_is_room(|| mesh_pipeline(&self.device, &self.root, code(mesh), code(&self.pixel), &g, u32::MAX, false, &name))
    }

    fn trail(&self) -> Option<String> {
        let data = self.device.cast::<ID3D12DeviceRemovedExtendedData>().ok()?;
        unsafe {
            self.device.GetDeviceRemovedReason().err()?;
            let fault = data.GetPageFaultAllocationOutput().map_or(0, |f| f.PageFaultVA);
            let mut node = data.GetAutoBreadcrumbsOutput().ok()?.pHeadAutoBreadcrumbNode;
            let mut stopped = Vec::new();
            while let Some(list) = node.as_ref() {
                let done = list.pLastBreadcrumbValue.as_ref().copied().unwrap_or(0);
                if done < list.BreadcrumbCount && !list.pCommandHistory.is_null() {
                    stopped.push((done, list.BreadcrumbCount, (*list.pCommandHistory.add(done as usize)).0));
                }
                node = list.pNext;
            }
            Some(format!("; page fault at {fault:#x}, lists stopped (done, of, next operation): {stopped:?}"))
        }
    }

    fn draw(&self, mesh: &[u8], words: u32) -> Result<(Vec<u32>, Vec<u16>)> {
        let pso = self.pipeline(mesh)?;
        let (device, size) = (&self.device, u64::from(4 * words * GROUPS));
        let pitch = (2 * SIDE).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT);
        let at = size.next_multiple_of(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT.into());
        let whole = at + u64::from(pitch * SIDE);
        let fill = buffer(device, size, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_FLAG_NONE)?;
        let written = buffer(device, size, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)?;
        let back = buffer(device, whole, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE)?;
        let format = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: SIDE.into(),
            Height: SIDE,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R16_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        };
        let picture = resource(device, D3D12_HEAP_TYPE_DEFAULT, &format, D3D12_RESOURCE_STATE_RENDER_TARGET)?;
        unsafe {
            let mut mapped = std::ptr::null_mut();
            fill.Map(0, None, Some(&mut mapped))?;
            std::slice::from_raw_parts_mut(mapped.cast::<u32>(), (words * GROUPS) as usize).fill(UNWRITTEN);
            fill.Unmap(0, None);
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 1,
                ..Default::default()
            })?;
            let view = views.GetCPUDescriptorHandleForHeapStart();
            device.CreateRenderTargetView(&picture, None, view);
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList6 =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, &pso)?;
            list.CopyBufferRegion(&written, 0, &fill, 0, size);
            list.ResourceBarrier(&[transition(
                &written,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )]);
            list.ClearRenderTargetView(view, &[0.0; 4], None);
            list.OMSetRenderTargets(1, Some(&view), false, None);
            list.RSSetViewports(&[whole_picture()]);
            list.RSSetScissorRects(&[RECT { left: 0, top: 0, right: SIDE as i32, bottom: SIDE as i32 }]);
            list.SetGraphicsRootSignature(&self.root);
            list.SetGraphicsRootUnorderedAccessView(0, written.GetGPUVirtualAddress());
            list.SetGraphicsRootShaderResourceView(1, self.zeros.GetGPUVirtualAddress());
            list.DispatchMesh(GROUPS, 1, 1);
            list.ResourceBarrier(&[
                transition(&written, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE),
                transition(&picture, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE),
            ]);
            list.CopyBufferRegion(&back, 0, &written, 0, size);
            let mut to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::ManuallyDrop::new(Some(back.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: at,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: DXGI_FORMAT_R16_FLOAT,
                            Width: SIDE,
                            Height: SIDE,
                            Depth: 1,
                            RowPitch: pitch,
                        },
                    },
                },
            };
            let mut from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::ManuallyDrop::new(Some(picture.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            std::mem::ManuallyDrop::drop(&mut to.pResource);
            std::mem::ManuallyDrop::drop(&mut from.pResource);
            list.Close()?;
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            eprintln!("{} sent", clock());
            self.queue.ExecuteCommandLists(&[Some(list.cast::<ID3D12CommandList>()?)]);
            self.queue.Signal(&fence, 1)?;
            fence.SetEventOnCompletion(1, HANDLE::default())?;
            eprintln!("{} answered", clock());
            device.GetDeviceRemovedReason()?;
            let mut mapped = std::ptr::null_mut();
            back.Map(0, None, Some(&mut mapped))?;
            let bytes = std::slice::from_raw_parts(mapped.cast::<u8>(), whole as usize);
            let outputs = bytes[..size as usize].chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            let pixels = (0..SIDE)
                .flat_map(|y| bytes[at as usize + (y * pitch) as usize..][..2 * SIDE as usize].chunks_exact(2))
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            back.Unmap(0, Some(&D3D12_RANGE::default()));
            Ok((outputs, pixels))
        }
    }

    fn tells(&self, source: &Source<'_>, salt: u32) -> bool {
        let Ok(form) = probe::with_waves(32, || probe::salted(salt, || probe::recorded(source, false))) else { return false };
        let [mut unlike, mut shown] = [0; 2];
        for group in 0..GROUPS {
            let Ok(Some(outputs)) = form.expected(group, self.lanes) else { return false };
            let outputs: Vec<u32> = outputs.into_iter().map(|w| w.unwrap_or(UNWRITTEN)).collect();
            let Ok([.., open]) = form.places.same(&outputs, &outputs, UNWRITTEN) else { return false };
            unlike += form.places.unlike(&outputs);
            shown += open;
        }
        shown > 0 && unlike > 2 * GROUPS
    }

    fn alike(&self, source: &Source<'_>, tally: &mut Tally) -> std::result::Result<(), String> {
        let made_up = !matches!(source, Source::Container(_));
        let salt = if made_up { None } else { (0..SALTS).find(|&salt| self.tells(source, salt)) };
        take_kept();
        let [old, new] = probe::with_waves(32, || {
            probe::salted(salt.unwrap_or(0), || [false, true].map(|folded| probe::recorded(source, folded)))
        });
        let kept = matches!(take_kept(), Some(Ok(_)));
        let in_vain = |form: &std::result::Result<Recorded, String>| form.as_ref().is_err_and(|e| e == IN_VAIN);
        if made_up && in_vain(&old) && in_vain(&new) {
            tally.in_vain += 1;
            return made_as_before(source);
        }
        let (old, new) = (old?, new?);
        let Some(Ok(folded)) = new.folded else {
            tally.not_folded += 1;
            return made_as_before(source);
        };
        if let Some(validator) = &mut *self.validator.borrow_mut() {
            for (folded, recorded) in [(false, &old), (true, &new)] {
                let made = probe::with_waves(32, || probe::translated(source, folded))?;
                for (what, mut dxil) in [("as it is", made), ("recorded", recorded.dxil.clone())] {
                    match validator.validate(&mut dxil) {
                        Err(e) if e.contains(NO_VERTEX) => tally.no_vertex += 1,
                        Err(e) if e.contains(TOO_LARGE) => {
                            tally.too_large += 1;
                            return Ok(());
                        }
                        other => other.map_err(|e| format!("folded: {folded}, {what}: {e}"))?,
                    }
                }
            }
        }
        let words = old.places.words();
        let half = (GROUPS * words) as usize;
        let same = |a: &[u32], b: &[u32]| -> std::result::Result<Vec<[u32; 4]>, String> {
            let groups = a.chunks_exact(words as usize).zip(b.chunks_exact(words as usize)).enumerate();
            groups.map(|(group, (a, b))| old.places.same(a, b, UNWRITTEN).map_err(|e| format!("group {group}: {e}"))).collect()
        };
        let widest = if made_up { self.widest.min(64) } else { self.lanes };
        let mut meant = Vec::new();
        for lanes in (0..7).map(|k| self.lanes << k).filter(|&lanes| lanes <= widest) {
            let mut wanted = Vec::new();
            for form in [&old, &new] {
                for group in 0..GROUPS {
                    let Some(outputs) = form.expected(group, lanes)? else {
                        tally.endless += 1;
                        return Ok(());
                    };
                    wanted.extend(outputs.into_iter().map(|w| w.unwrap_or(UNWRITTEN)));
                }
            }
            let (a, b) = wanted.split_at(half);
            let unlike = same(a, b).err().filter(|_| lanes <= 32);
            unlike.map_or(Ok(()), |e| Err(format!("in the interpreter, waves of {lanes}: {e}")))?;
            meant.push(wanted);
        }
        let draw = |form: &Recorded, which: &str| {
            eprintln!("{} {which}", clock());
            eprintln!("form {which}: {}", containers::short_hash(blake3::hash(&form.dxil)));
            let lost = |e| format!("{which}, not drawn: {e}{}", self.trail().unwrap_or_default());
            self.draw(&form.dxil, words).map_err(lost)
        };
        let ((a, before), (b, after)) = (draw(&old, "as before")?, draw(&new, "folded")?);
        let whole_numbers = |at: usize| (at as u32 % words) < old.places.vertex(0);
        let other = |drawn: &[u32], meant: &[u32]| {
            let mut pairs = drawn.iter().zip(meant).enumerate();
            let (at, (x, w)) = pairs.find(|(at, (x, w))| x != w && (made_up || whole_numbers(*at)))?;
            Some(format!("word {at} of {half} is {x:#x}, not the interpreter's {w:#x}"))
        };
        let mut told = [None; 2];
        for (k, (drawn, which)) in [(&a, "as before"), (&b, "folded")].into_iter().enumerate() {
            let mut others: Vec<_> = meant.iter().map(|m| other(drawn, &m[k * half..][..half])).collect();
            told[k] = others.iter().position(Option::is_none);
            if made_up && told[k].is_none() {
                let said = others.swap_remove(0).unwrap_or_default();
                return Err(format!("{which}, in waves of {} to {widest}: {said}", self.lanes));
            }
        }
        tally.foretold += u32::from(told[0].is_some() && told[1].is_some());
        let one_width = !made_up || told[0] == told[1];
        let beside = if one_width { &a[..] } else { &meant[told[1].unwrap_or(0)][..half] };
        let (mut stray, mut open) = (0, 0);
        for [v, p, beyond, shown] in same(beside, &b)? {
            stray += beyond;
            open += shown;
            match (v.max(p), folded.fixed) {
                (0, _) => tally.empty += 1,
                (128, _) => tally.full += 1,
                _ => tally.partial += 1,
            }
        }
        tally.stray += u32::from(stray != 0);
        if let Some(at) = before.iter().zip(&after).position(|(a, b)| one_width && stray == 0 && a != b) {
            return Err(format!("pixel {}, {}: {:#x}, folded {:#x}", at as u32 % SIDE, at as u32 / SIDE, before[at], after[at]));
        }
        let unlike: u32 = b.chunks_exact(words as usize).map(|group| old.places.unlike(group)).sum();
        tally.dull += u32::from(open == 0 || unlike <= 2 * GROUPS);
        tally.shown += u64::from(open);
        tally.vertices += b.chunks_exact(words as usize).map(|group| u64::from(group[0])).sum::<u64>();
        tally.unlike += u64::from(unlike);
        tally.drawn += 1;
        tally.kept += u32::from(kept);
        tally.reads_left += folded.left;
        tally.pixels += before.iter().filter(|&&x| x != 0).count() as u64;
        Ok(())
    }

    fn all_alike<'a>(&self, sources: impl Iterator<Item = (String, Source<'a>)>) -> Tally {
        let mut tally = Tally::default();
        for (name, source) in sources {
            eprintln!("{name}, waves of {}", self.lanes);
            if let Err(e) = self.alike(&source, &mut tally) {
                panic!("{name}, waves of {}: {e}", self.lanes);
            }
        }
        tally
    }

    fn programs_of_this_machine(&self) -> Tally {
        set_host_vendor(self.make);
        let programs: Vec<_> = programs_of_this_machine().collect();
        self.all_alike(programs.iter().map(|(name, program)| (name.clone(), Source::Container(program))))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Kind {
    sizes: [u32; 2],
    cold: bool,
}

fn kinds() -> impl Iterator<Item = Kind> {
    [true, false].into_iter().flat_map(|cold| SIZES.map(|sizes| Kind { sizes, cold }))
}

struct Timed {
    name: String,
    material: bool,
    ways: Vec<ID3D12PipelineState>,
    times: Vec<[Vec<f64>; WAYS.len()]>,
}

fn root_parameter(kind: D3D12_ROOT_PARAMETER_TYPE) -> D3D12_ROOT_PARAMETER1 {
    D3D12_ROOT_PARAMETER1 {
        ParameterType: kind,
        Anonymous: D3D12_ROOT_PARAMETER1_0 {
            Descriptor: D3D12_ROOT_DESCRIPTOR1 {
                ShaderRegister: RECORD_SLOT.into(),
                RegisterSpace: ROOT_CBV_SPACE,
                ..Default::default()
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_MESH,
    }
}

fn paced_forms(name: &str, program: &[u8]) -> Option<Vec<Pace>> {
    let form = |way: Way| -> std::result::Result<Pace, String> {
        let form = probe::with_waves(32, || probe::pace(program, way))?;
        for sizes in SIZES {
            let counted = form.folded.is_some_and(|f| f.fixed.is_none());
            let most = if counted { sizes[0].max(sizes[1]).next_multiple_of(32) } else { 128 };
            let made = form.of(sizes)?;
            if made.counts != [most; 2] || made.triangles != sizes[1] {
                return Err(format!("{sizes:?}: counts {:?}, {} triangles", made.counts, made.triangles));
            }
        }
        Ok(form)
    };
    WAYS.into_iter().map(|way| form(way).map_err(|why| println!("{name}, {way:?}: {why}")).ok()).collect()
}

fn middle(times: &[f64]) -> [f64; 3] {
    let mut times = times.to_vec();
    times.sort_by(f64::total_cmp);
    [times[times.len() / 4], times[times.len() / 2], times[3 * times.len() / 4]]
}

impl Card {
    fn timed(&self, root: (&ID3D12RootSignature, &[u8]), programs: &[(String, Vec<u8>)]) -> Vec<Timed> {
        let code = |b: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: b.as_ptr().cast(), BytecodeLength: b.len() };
        let mut spent = [Duration::ZERO; WAYS.len()];
        let mut items = Vec::new();
        for (path, program) in programs {
            let name = std::path::Path::new(path).file_stem().map_or_else(|| path.clone(), |s| s.to_string_lossy().into_owned());
            let Some(forms) = paced_forms(&name, program) else { continue };
            for material in [false, true] {
                let mut g = GraphicsState::default();
                g.rasterizer.CullMode = D3D12_CULL_MODE_NONE;
                g.depth_format = DXGI_FORMAT_D32_FLOAT;
                if material {
                    g.targets.NumRenderTargets = 1;
                    g.targets.RTFormats[0] = DXGI_FORMAT_R16_FLOAT;
                }
                let ways = forms.iter().enumerate().map(|(k, form)| {
                    let pixel = if material { code(&form.pixel) } else { D3D12_SHADER_BYTECODE::default() };
                    let tag = format!("pace {k}");
                    let name = super::super::super::blobs::name("mesh triangles", root.1, &[&form.dxil, &form.pixel], &tag);
                    let start = Instant::now();
                    let made = mesh_pipeline(&self.device, root.0, code(&form.dxil), pixel, &g, u32::MAX, false, &name);
                    spent[k] += start.elapsed();
                    made.expect("a pipeline")
                });
                let ways = ways.collect();
                items.push(Timed { name: name.clone(), material, ways, times: vec![Default::default(); 2 * SIZES.len()] });
            }
        }
        for (way, spent) in WAYS.iter().zip(spent) {
            println!("{way:?}: {} pipelines made in {spent:.1?} on one thread", items.len());
        }
        items
    }

    fn pace(&self, programs: &[(String, Vec<u8>)]) -> Result<()> {
        let device = &self.device;
        let (root, blob) = root_signature(
            device,
            &[root_parameter(D3D12_ROOT_PARAMETER_TYPE_SRV)],
            &[],
            false,
            D3D12_ROOT_SIGNATURE_FLAG_NONE,
        )?;
        let mut items = self.timed((&root, &blob), programs);
        let kinds: Vec<Kind> = kinds().collect();
        let heads = u64::from(HEAD) * kinds.len() as u64;
        let served = heads + u64::from(PACE_HEAD) + u64::from(PACED + 1) * u64::from(ZERO_BYTES);
        let zeros = buffer(device, served, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_NONE)?;
        let fill = buffer(device, heads, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_FLAG_NONE)?;
        let texture = |format, flag, state| {
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: SIDE.into(),
                Height: SIDE,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: flag,
                ..Default::default()
            };
            resource(device, D3D12_HEAP_TYPE_DEFAULT, &desc, state)
        };
        let target = texture(
            DXGI_FORMAT_R16_FLOAT,
            D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
        )?;
        let depth = texture(
            DXGI_FORMAT_D32_FLOAT,
            D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
            D3D12_RESOURCE_STATE_DEPTH_WRITE,
        )?;
        let count = DRAWS as u32 + 1;
        let back = buffer(device, u64::from(8 * count), D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE)?;
        let draws: Vec<[usize; 3]> = (0..items.len())
            .flat_map(|i| (0..kinds.len()).flat_map(move |k| (0..WAYS.len()).map(move |w| [i, k, w])))
            .collect();
        unsafe {
            let mut mapped = std::ptr::null_mut();
            fill.Map(0, None, Some(&mut mapped))?;
            let words = std::slice::from_raw_parts_mut(mapped.cast::<u32>(), (heads / 4) as usize);
            words.fill(0);
            for (k, kind) in kinds.iter().enumerate() {
                words[k * HEAD as usize / 4..][..4].copy_from_slice(&probe::pace_words(kind.sizes, kind.cold));
            }
            fill.Unmap(0, None);
            let views = |kind| -> Result<ID3D12DescriptorHeap> {
                device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: 1, ..Default::default() })
            };
            let (colours, depths) = (views(D3D12_DESCRIPTOR_HEAP_TYPE_RTV)?, views(D3D12_DESCRIPTOR_HEAP_TYPE_DSV)?);
            let (colour, near) =
                (colours.GetCPUDescriptorHandleForHeapStart(), depths.GetCPUDescriptorHandleForHeapStart());
            device.CreateRenderTargetView(&target, None, colour);
            device.CreateDepthStencilView(&depth, None, near);
            let mut times: Option<ID3D12QueryHeap> = None;
            let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: count, NodeMask: 0 };
            device.CreateQueryHeap(&desc, &mut times)?;
            let times = times.ok_or_else(windows::core::Error::empty)?;
            let tick = 1e9 / self.queue.GetTimestampFrequency()? as f64 / f64::from(PACED);
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList6 =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
            list.CopyBufferRegion(&zeros, 0, &fill, 0, heads);
            list.Close()?;
            let mut done = 0;
            let mut go = || -> Result<()> {
                self.queue.ExecuteCommandLists(&[Some(list.cast::<ID3D12CommandList>()?)]);
                done += 1;
                self.queue.Signal(&fence, done)?;
                fence.SetEventOnCompletion(done, HANDLE::default())?;
                device.GetDeviceRemovedReason()
            };
            go()?;
            let (start, mut warm, mut turn) = (Instant::now(), 0, 0);
            while turn < warm + ROUNDS {
                let mut order = draws.clone();
                for ways in order.chunks_mut(WAYS.len()) {
                    ways.rotate_left(turn % WAYS.len());
                }
                if turn % 2 == 1 {
                    order.reverse();
                }
                for part in order.chunks(DRAWS) {
                    allocator.Reset()?;
                    list.Reset(&allocator, None)?;
                    list.SetGraphicsRootSignature(&root);
                    list.RSSetViewports(&[whole_picture()]);
                    list.RSSetScissorRects(&[RECT { left: 0, top: 0, right: SIDE as i32, bottom: SIDE as i32 }]);
                    list.EndQuery(&times, D3D12_QUERY_TYPE_TIMESTAMP, 0);
                    for (n, &[i, k, w]) in part.iter().enumerate() {
                        let item = &items[i];
                        let target = item.material.then_some(&raw const colour);
                        list.OMSetRenderTargets(item.material.into(), target, false, Some(&near));
                        list.SetPipelineState(&item.ways[w]);
                        list.SetGraphicsRootShaderResourceView(0, zeros.GetGPUVirtualAddress() + u64::from(HEAD) * k as u64);
                        list.DispatchMesh(PACED, 1, 1);
                        list.EndQuery(&times, D3D12_QUERY_TYPE_TIMESTAMP, n as u32 + 1);
                    }
                    list.ResolveQueryData(&times, D3D12_QUERY_TYPE_TIMESTAMP, 0, part.len() as u32 + 1, &back, 0);
                    list.Close()?;
                    go()?;
                    let mut mapped = std::ptr::null_mut();
                    back.Map(0, None, Some(&mut mapped))?;
                    let read = std::slice::from_raw_parts(mapped.cast::<u64>(), count as usize);
                    for (n, &[i, k, w]) in part.iter().enumerate() {
                        items[i].times[k][w].push(read[n + 1].saturating_sub(read[n]) as f64 * tick);
                    }
                    back.Unmap(0, Some(&D3D12_RANGE::default()));
                }
                turn += 1;
                if start.elapsed() < WARM {
                    warm = turn;
                    items.iter_mut().flat_map(|i| &mut i.times).flatten().for_each(Vec::clear);
                }
            }
        }
        println!("ns a group, {PACED} groups a draw, waves of {}, the middle of {ROUNDS} rounds, then", self.lanes);
        println!("{:52}{}", "", WAYS.map(|w| format!("{:>12}", format!("{w:?}"))).concat());
        let line = |name: &str, material: bool, kind: &Kind, of: [f64; WAYS.len()]| {
            let stage = if material { "material" } else { "depth" };
            let reads = if kind.cold { "own" } else { "same" };
            let rest = of[1..].iter().map(|x| format!("{:+11.1}%", 100.0 * (x / of[0] - 1.0)));
            let start = format!("{name:18} {stage:8} {reads:4} {:3} {:3}", kind.sizes[0], kind.sizes[1]);
            println!("{start:52}{:12.1}{}", of[0], rest.collect::<String>());
        };
        for item in &items {
            for (kind, times) in kinds.iter().zip(&item.times) {
                line(&item.name, item.material, kind, times.each_ref().map(|t| middle(t)[1]));
            }
        }
        let spread: Vec<f64> = items
            .iter()
            .flat_map(|i| &i.times)
            .flatten()
            .map(|t| middle(t))
            .map(|[low, half, high]| 100.0 * (high - low) / half)
            .collect();
        println!("from a quarter to three quarters of the rounds: {:.1} % of the middle", middle(&spread)[1]);
        for material in [false, true] {
            for (k, kind) in kinds.iter().enumerate() {
                let these = items.iter().filter(|i| i.material == material);
                let of: Vec<_> = these.map(|i| i.times[k].each_ref().map(|t| middle(t)[1])).collect();
                let sum = of.iter().fold([0.0; WAYS.len()], |sum, x| std::array::from_fn(|w| sum[w] + x[w]));
                line(&format!("all {}", of.len()), material, kind, sum.map(|x| x / of.len() as f64));
            }
        }
        Ok(())
    }
}

fn programs_of_this_machine() -> impl Iterator<Item = (String, Vec<u8>)> {
    let folder = std::env::var_os(FOLDER).expect(FOLDER);
    let every = std::env::var("COROQ_MESH_PROGRAMS_EVERY").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
    let mut files: Vec<_> = std::fs::read_dir(folder).expect(FOLDER).flatten().map(|e| e.path()).collect();
    let alone = std::env::var_os(ALONE);
    files.retain(|f| alone.as_deref().is_none_or(|name| f.file_stem() == Some(name)));
    files.sort();
    files.into_iter().step_by(every).map(|p| (p.display().to_string(), std::fs::read(p).expect("a program")))
}

fn made_up(seeds: impl Iterator<Item = u64>) -> impl Iterator<Item = (String, Source<'static>)> {
    seeds.map(|seed| (format!("program {seed}"), Source::Random(seed)))
}

fn with_copies(seeds: impl Iterator<Item = u64>) -> impl Iterator<Item = (String, Source<'static>)> {
    seeds.map(|seed| (format!("program {seed} with copies"), Source::Copies(seed)))
}

#[test]
fn groups_fold_only_in_waves_of_32_lanes_at_most_and_never_in_an_emulated_form() {
    for (lanes, folds) in [(0, false), (4, true), (16, true), (32, true), (64, false), (128, false)] {
        assert_eq!(probe::with_waves(lanes, active), folds, "waves of {lanes}");
    }
    assert!(!probe::with_waves(32, || without(active)));
    for form in [Form::Weights, Form::Corner] {
        assert_eq!(probe::with_waves(32, || with_forms(form, active)), form == Form::Weights, "{}", form.name());
    }
}

#[test]
fn a_program_that_must_not_fold_does_not() {
    for r in probe::refusals() {
        assert_eq!(r.said.unwrap_or(""), r.wanted);
    }
}

#[test]
fn a_program_that_does_not_fold_keeps_its_bytes() {
    let mut kept = 0;
    for (name, source) in made_up(0..300) {
        take_said();
        probe::with_waves(32, || probe::translated(&source, true)).unwrap_or_else(|e| panic!("{name}: {e}"));
        if !matches!(take_said(), Some(Ok(_))) {
            made_as_before(&source).unwrap_or_else(|e| panic!("{name}: {e}"));
            kept += 1;
        }
    }
    assert!(kept > 20, "{kept}");
}

#[test]
fn a_program_known_never_to_output_anything_keeps_its_bytes() {
    assert_eq!(probe::with_waves(32, probe::programs_without_outputs_stay_as_before), [true; 2]);
}

#[test]
fn a_program_that_tests_a_value_not_always_defined_keeps_its_bytes() {
    assert!(probe::with_waves(32, probe::a_test_of_an_undefined_value_stays_as_before));
}

#[test]
fn a_program_that_writes_what_it_is_known_not_to_output_is_refused_before_it_is_drawn() {
    for folded in [false, true] {
        let said = probe::with_waves(32, || probe::recorded(&Source::Nothing, folded)).err();
        assert_eq!(said.as_deref(), Some(IN_VAIN));
    }
}

#[test]
fn a_program_that_announces_a_triangle_it_never_writes_is_refused_before_it_is_drawn() {
    for folded in [false, true] {
        let form = probe::with_waves(32, || probe::recorded(&Source::Unwritten, folded)).expect("recorded");
        let said = form.expected(0, 32).expect_err("refused");
        assert_eq!(said, "triangle 127 of 128 is announced and never written");
    }
}

#[test]
fn an_output_written_beyond_the_counts_is_seen() {
    let places = probe::with_waves(32, || probe::recorded(&Source::Unwritten, false)).expect("recorded").places;
    let mut old = vec![0; places.words() as usize];
    (old[0], old[1]) = (128, 128);
    let mut new = old.clone();
    (new[0], new[1]) = (64, 32);
    new[places.triangle(32) as usize..places.vertex(0) as usize].fill(UNWRITTEN);
    new[places.vertex(64) as usize..].fill(UNWRITTEN);
    assert_eq!(places.same(&old, &new, UNWRITTEN), Ok([64, 32, 0, 0]));
    for (at, said) in [
        (places.triangle(127) + 2, "triangle 127 is written, beyond the 32 announced"),
        (places.vertex(64), "vertex 64 is written, beyond the 64 announced"),
    ] {
        let mut more = new.clone();
        more[at as usize] = 0;
        assert_eq!(places.same(&old, &more, UNWRITTEN), Err(said.into()));
    }
}

#[test]
fn folded_programs_write_the_same_outputs_in_waves_of_32_16_8_and_4_lanes() {
    let tried = probe::with_waves(32, || probe::random(0..300)).unwrap_or_else(|e| panic!("{e}"));
    let counted = tried.folded - tried.fixed.values().sum::<u32>();
    assert!(tried.folded > 240 && counted > 100 && tried.first_thread > 0, "{tried:#?}");
    assert!(tried.several_ends > 0 && tried.first_lane > 0 && tried.apart > 0 && tried.lifted > 0, "{tried:#?}");
    assert!(tried.wrong_if_not_refused > 0, "{tried:#?}");
    let seen = &tried.compared;
    assert!(seen.empty > 0 && seen.fewer > 0 && seen.shown > 0 && seen.unlike > seen.vertices / 2, "{tried:#?}");
    assert_eq!(seen.unfinished, 0, "{tried:#?}");
    assert!(tried.compared.waves[1] < tried.compared.waves[0] / 2, "{tried:#?}");
}

#[test]
fn folded_programs_draw_the_same_on_warp() {
    if card_as::sheet().is_some_and(|card| !card.offer.features.has(Feature::Mesh)) {
        return;
    }
    let _alone = crate::host::software_device_alone();
    let tally = Card::new(true).expect("WARP").all_alike(made_up((0..60).chain([96, 97, 122, 205, 265, 277])));
    assert!(tally.drawn > 40 && tally.empty > 0 && tally.partial > 0 && tally.full > 0, "{tally:?}");
    assert!(tally.shown > 0 && tally.unlike > tally.vertices / 2 && tally.pixels > 0, "{tally:?}");
    assert_eq!(tally.endless + tally.too_large, 0, "{tally:?}");
    assert_eq!(tally.in_vain, 1, "{tally:?}");
}

#[test]
fn a_program_with_nothing_to_keep_from_turn_to_turn_keeps_its_bytes() {
    let mut kept = 0;
    for (name, source) in made_up(0..100).chain(with_copies(0..100)) {
        take_kept();
        let [before, after] = [None, Some(0)].map(|least| {
            let made = || probe::translated(&source, true).unwrap_or_else(|e| panic!("{name}: {e}"));
            probe::with_waves(32, || probe::keeping(least, made))
        });
        let keeps = matches!(take_kept(), Some(Ok(_)));
        assert_eq!(before != after, keeps, "{name}");
        kept += u32::from(keeps);
    }
    assert!(kept > 60 && kept < 140, "{kept}");
}

#[test]
fn the_form_that_takes_turns_is_the_one_its_switch_makes() {
    let made = |source: &Source<'_>| probe::with_waves(32, || probe::translated(source, true)).expect("translated");
    let mut moved = [[0; 2]; 2];
    for seed in 0..100 {
        let [copies, parting] = [Source::Copies(seed), Source::Parting(seed)];
        let plain = |source| probe::with_levels(false, || probe::keeping(None, || made(source)));
        let own = || probe::trying_from(0, || [plain(&copies), plain(&parting)]);
        let kept = || probe::trying_from(0, || trying(&[KEEP], || made(&copies)));
        let tried = || [kept(), trying(&[FORKS], || made(&parting))];
        let set = [probe::keeping(Some(0), || made(&copies)), probe::with_levels(true, || made(&parting))];
        assert!(tried() == set, "program {seed}");
        let forms = [(own(), set), was::as_it_was(|| (own(), tried()))];
        for (moved, (own, tried)) in moved.iter_mut().zip(forms) {
            (0..2).for_each(|k| moved[k] += u32::from(own[k] != tried[k]));
        }
    }
    println!("of 100 programs, {:?} have a second form, {:?} as they were kept", moved[0], moved[1]);
    assert!(moved.as_flattened().iter().all(|&moved| moved > 5), "{moved:?}");
}

#[test]
fn values_kept_from_turn_to_turn_write_the_same_outputs_in_waves_of_32_16_8_and_4_lanes() {
    let tried = probe::with_waves(32, || probe::random_kept(0..300)).unwrap_or_else(|e| panic!("{e}"));
    assert!(tried.kept > 200 && tried.again > 0 && tried.loops > 0 && tried.two_keys > 0, "{tried:#?}");
    assert!(tried.wrong_if_blind > 40 && tried.fewer_reads > 20, "{tried:#?}");
    let seen = &tried.compared;
    assert!(seen.empty > 0 && seen.shown > 0 && seen.unlike > seen.vertices / 2, "{tried:#?}");
    assert_eq!(seen.unfinished, 0, "{tried:#?}");
}

#[test]
fn values_kept_from_turn_to_turn_draw_the_same_on_warp() {
    if card_as::sheet().is_some_and(|card| !card.offer.features.has(Feature::Mesh)) {
        return;
    }
    let _alone = crate::host::software_device_alone();
    let card = Card::new(true).expect("WARP");
    let tally = probe::keeping(Some(0), || card.all_alike(with_copies(0..60)));
    assert!(tally.kept > 30 && tally.partial > 0 && tally.full > 0, "{tally:?}");
    assert!(tally.shown > 0 && tally.unlike > tally.vertices / 2 && tally.pixels > 0, "{tally:?}");
    assert_eq!(tally.endless + tally.too_large, 0, "{tally:?}");
}

#[test]
#[ignore = "reads the programs of the folder COROQ_MESH_PROGRAMS"]
fn the_programs_of_this_machine_draw_the_same_on_warp() {
    let _alone = crate::host::software_device_alone();
    let card = Card::new(true).expect("WARP");
    let tally = card.programs_of_this_machine();
    println!("waves of {}, as for {:?}: {tally:?}", card.lanes, card.make);
    assert!(4 * tally.passed_over() <= tally.drawn, "{tally:?}");
}

#[test]
#[ignore = "reads the programs of the folder COROQ_MESH_PROGRAMS, draws with the card of this machine"]
fn the_programs_of_this_machine_draw_the_same_on_the_card() {
    let card = Card::new(false).expect("a card");
    let tally = card.programs_of_this_machine();
    println!("waves of {}, as for {:?}: {tally:?}", card.lanes, card.make);
    assert!(4 * tally.passed_over() <= tally.drawn, "{tally:?}");
}

#[test]
#[ignore = "reads the programs of the folder COROQ_MESH_PROGRAMS, times the card of this machine"]
fn the_pace_of_the_programs_of_this_machine_on_the_card() {
    let programs: Vec<_> = programs_of_this_machine().collect();
    let card = Card::new(false).expect("a card");
    set_host_vendor(card.make);
    card.pace(&programs).expect("the card");
}

#[test]
#[ignore = "reads the programs of the folder COROQ_MESH_PROGRAMS, played with COROQ_TURNS=COROQ_MESH_KEEP:1f"]
fn the_two_forms_of_the_programs_of_this_machine_take_turns_on_warp() {
    let _alone = crate::host::software_device_alone();
    crate::host::install_warp();
    super::super::super::shader_replace::open().expect("the replacement shaders");
    let state = GraphicsState { topology: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE, ..GraphicsState::default() };
    let [mut taking_turns, mut alone] = [0; 2];
    for (name, program) in programs_of_this_machine() {
        let shaders = [containers::shader("mesh", &program)];
        let made = probe::with_waves(32, || HostPipeline::new(&shaders, Some(&state), false));
        let made = made.unwrap_or_else(|| panic!("{name}: no pipeline"));
        let [first, second, third] = [0, 1, 2].map(|turn| {
            turns::of_a_replay(turn);
            made.of_this_turn().bound_pso().as_raw()
        });
        assert_eq!((second, third), (made.pso.as_raw(), first), "{name}");
        *(if first == second { &mut alone } else { &mut taking_turns }) += 1;
    }
    println!("{taking_turns} programs have two forms, {alone} have one");
    assert!(taking_turns > 0);
}

#[test]
#[ignore = "reads the programs of the folder COROQ_MESH_PROGRAMS"]
fn a_refused_pipeline_of_this_machine_is_made_again_as_before() {
    assert!(crate::host::without_device(), "this test runs alone, no card is opened");
    let refused = windows::core::Error::from(E_INVALIDARG);
    super::super::super::shader_replace::open().expect("the replacement shaders");
    let mut folded = 0;
    for (name, program) in programs_of_this_machine() {
        probe::with_waves(32, || {
            let shaders = [containers::shader("mesh", &program)];
            take_said();
            let made = shaders[0].code(false, false).expect("its code");
            let folds = matches!(take_said(), Some(Ok(_)));
            let plain = probe::translated(&Source::Container(&program), false).expect("its code as before");
            assert_eq!(*made != plain, folds, "{name}");
            assert!(unfolds(&shaders, &refused), "{name}");
            let again = unfolded(&shaders, |shaders| {
                assert!(!unfolds(shaders, &refused), "{name}: once only");
                assert!(*shaders[0].code(false, false).expect("its code") == plain, "{name}");
                None
            });
            assert!(again.is_none() && take_said().is_none(), "{name}");
            folded += u32::from(folds);
        });
    }
    assert!(folded > 0);
}
