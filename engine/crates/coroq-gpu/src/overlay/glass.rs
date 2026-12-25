// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use super::design::{self, Tone, tokens};
use super::panel::draw::{Rect, Rgba};
use super::panel::gpu::{Buffer, made_here, memory_ahead};
use super::{memory, step};
use crate::host::{Host, compile, transition};

const SHADER: &str = r#"
cbuffer Constants : register(b0) {
    uint2 src; uint pitch; uint format;
    uint2 dst; uint transfer; float white;
    float sigma; float saturation; uint stride; uint unused;
}
ByteAddressBuffer from : register(t0);
RWByteAddressBuffer to : register(u0);
static const float3x3 BT2020_TO_BT709 = {
    1.6604910, -0.5876411, -0.0728499,
    -0.1245505, 1.1328999, -0.0083494,
    -0.0181508, -0.1005789, 1.1187297
};
float3 pq_decode(float3 e) {
    float3 p = pow(saturate(e), 1.0 / 78.84375);
    return pow(max(p - 0.8359375, 0) / (18.8515625 - 18.6875 * p), 1.0 / 0.1593017578125);
}
float3 soft(float3 x) {
    return x <= 0.8 ? x : 0.8 + 0.2 * (1 - exp(-(x - 0.8) / 0.2));
}
float3 encode(float3 l) {
    l = saturate(l);
    return l <= 0.0031308 ? l * 12.92 : 1.055 * pow(l, 1.0 / 2.4) - 0.055;
}
float3 grabbed(uint x, uint y) {
    uint at = y * pitch;
    if (format == 3) {
        uint2 v = from.Load2(at + x * 8);
        return float3(f16tof32(v.x), f16tof32(v.x >> 16), f16tof32(v.y));
    }
    uint v = from.Load(at + x * 4);
    if (format == 2) {
        return float3(v & 1023, (v >> 10) & 1023, (v >> 20) & 1023) / 1023.0;
    }
    float3 c = float3(v & 255, (v >> 8) & 255, (v >> 16) & 255) / 255.0;
    return format == 1 ? c.bgr : c;
}
float3 working(float3 c) {
    if (transfer == 1) {
        return encode(soft(max(c, 0)));
    }
    if (transfer == 2) {
        float3 l = mul(BT2020_TO_BT709, pq_decode(c) / max(white, 1e-4));
        return encode(soft(max(l, 0)));
    }
    return c;
}
float3 fetch(int x, int y) {
    uint2 v = from.Load2((y * stride + x) * 8);
    return float3(f16tof32(v.x), f16tof32(v.x >> 16), f16tof32(v.y));
}
void put(uint2 p, float3 c) {
    to.Store2((p.y * stride + p.x) * 8, uint2(f32tof16(c.r) | (f32tof16(c.g) << 16), f32tof16(c.b) | (f32tof16(1.0) << 16)));
}
[numthreads(8, 8, 1)]
void down(uint3 id : SV_DispatchThreadID) {
    if (id.x >= dst.x || id.y >= dst.y) {
        return;
    }
    float3 sum = 0;
    [unroll] for (uint j = 0; j < 4; j++) {
        [unroll] for (uint i = 0; i < 4; i++) {
            sum += grabbed(min(id.x * 4 + i, src.x - 1), min(id.y * 4 + j, src.y - 1));
        }
    }
    put(id.xy, working(sum / 16.0));
}
float3 blur(int2 at, int2 step, int last) {
    int r = (int)ceil(3.0 * sigma);
    float k = -0.5 / (sigma * sigma);
    float3 sum = 0;
    float total = 0;
    for (int d = -r; d <= r; d++) {
        int2 p = at + step * d;
        p = clamp(p, int2(0, 0), int2(dst) - 1);
        float w = exp(d * d * k);
        sum += w * fetch(p.x, p.y);
        total += w;
    }
    return sum / total;
}
[numthreads(8, 8, 1)]
void across(uint3 id : SV_DispatchThreadID) {
    if (id.x >= dst.x || id.y >= dst.y) {
        return;
    }
    put(id.xy, blur(int2(id.xy), int2(1, 0), dst.x - 1));
}
[numthreads(8, 8, 1)]
void along(uint3 id : SV_DispatchThreadID) {
    if (id.x >= dst.x || id.y >= dst.y) {
        return;
    }
    float3 c = blur(int2(id.xy), int2(0, 1), dst.y - 1);
    float g = dot(c, float3(0.2126, 0.7152, 0.0722));
    put(id.xy, saturate(g + (c - g) * saturation));
}
"#;

const FACTOR: u32 = 4;
const CONSTANTS: u32 = 12;
pub(super) const IDLE: Duration = Duration::from_secs(2);

pub(crate) const PANEL: u32 = 0;
pub(crate) const SMALL: u32 = 1;
pub(crate) const PLAIN: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pane {
    pub rect: Rect,
    pub blur: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Look {
    pub saturate: f32,
    pub blur: f32,
    pub refraction: f32,
    pub bevel: f32,
    pub tint: Tone,
    pub sheen: u32,
    pub ridge: u32,
    pub glow: u32,
    pub dense: u32,
    pub rim: [u32; 4],
    pub rim_opacity: f32,
    pub near: [f32; 3],
    pub near_tone: Tone,
    pub far: [f32; 3],
    pub far_tone: Tone,
    pub opaque: u32,
    pub scrim: u32,
}

const fn packed(t: Tone) -> u32 {
    Rgba::hex(t.rgb, t.alpha).0
}

const RIM_OPACITY: f32 = 0.85;

macro_rules! look_of {
    ($m:ident) => {{
        use tokens::glass::$m as g;
        Look {
            saturate: g::SATURATE,
            blur: g::frosted::BLUR,
            refraction: g::REFRACTION,
            bevel: g::BEVEL,
            tint: g::frosted::TINT,
            sheen: packed(g::SHEEN),
            ridge: packed(g::TOP),
            glow: packed(g::GLOW),
            dense: packed(g::DENSE),
            rim: [packed(g::RIM[0]), packed(g::RIM[1]), packed(g::RIM[2]), packed(g::RIM[4])],
            rim_opacity: RIM_OPACITY,
            near: [g::shadow::near::Y, g::shadow::near::BLUR, 0.0],
            near_tone: g::shadow::near::COLOR,
            far: [g::shadow::far::Y, g::shadow::far::BLUR, g::shadow::far::SPREAD],
            far_tone: g::shadow::far::COLOR,
            opaque: packed(g::OPAQUE),
            scrim: packed(tokens::color::$m::SCRIM),
        }
    }};
}

const DARK: Look = look_of!(dark);
const LIGHT: Look = look_of!(light);

pub(crate) fn look() -> &'static Look {
    if design::light() { &LIGHT } else { &DARK }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PlainLook {
    pub blur: f32,
    pub tint: Tone,
    pub rim: u32,
    pub top: u32,
    pub near: [f32; 3],
    pub near_tone: Tone,
    pub far: [f32; 3],
    pub far_tone: Tone,
}

const PLAIN_DARK: PlainLook = PlainLook {
    blur: 9.0,
    tint: Tone { rgb: 0x1A0E26, alpha: 0.74 },
    rim: packed(Tone { rgb: 0xF4ECFF, alpha: 0.10 }),
    top: packed(Tone { rgb: 0xF4ECFF, alpha: 0.26 }),
    near: [1.0, 2.0, 0.0],
    near_tone: Tone { rgb: 0x000000, alpha: 0.35 },
    far: [16.0, 40.0, -12.0],
    far_tone: Tone { rgb: 0x000000, alpha: 0.55 },
};

const PLAIN_LIGHT: PlainLook = PlainLook {
    tint: Tone { rgb: 0xFBF9FF, alpha: 0.80 },
    rim: packed(Tone { rgb: 0x120B1D, alpha: 0.08 }),
    top: packed(Tone { rgb: 0xFFFFFF, alpha: 0.80 }),
    ..PLAIN_DARK
};

pub(crate) fn pane() -> &'static PlainLook {
    if design::light() { &PLAIN_LIGHT } else { &PLAIN_DARK }
}

struct Kit {
    root: ID3D12RootSignature,
    down: ID3D12PipelineState,
    across: ID3D12PipelineState,
    along: ID3D12PipelineState,
}

unsafe impl Send for Kit {}
unsafe impl Sync for Kit {}

static KIT: OnceLock<Option<Kit>> = OnceLock::new();

fn kit(host: &Host) -> Option<&'static Kit> {
    KIT.get_or_init(|| match make(host) {
        Ok(kit) => Some(kit),
        Err(e) => {
            tracing::warn!(error = %e, "overlay: no glass passes, the panels are drawn opaque");
            None
        }
    })
    .as_ref()
}

pub(crate) fn warm(host: &Host) {
    let _ = kit(host);
}

fn make(host: &Host) -> windows::core::Result<Kit> {
    let constants = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: CONSTANTS },
        },
    };
    let view = |kind: D3D12_ROOT_PARAMETER_TYPE| D3D12_ROOT_PARAMETER {
        ParameterType: kind,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } },
    };
    let root = crate::host::root_signature_from_params(
        &host.device,
        &[constants, view(D3D12_ROOT_PARAMETER_TYPE_SRV), view(D3D12_ROOT_PARAMETER_TYPE_UAV)],
    )?;
    let pipeline = |entry: windows::core::PCSTR| -> windows::core::Result<ID3D12PipelineState> {
        let code = compile(SHADER, entry, s!("cs_5_1"))?;
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        unsafe { host.device.CreateComputePipelineState(&desc) }
    };
    Ok(Kit { down: pipeline(s!("down"))?, across: pipeline(s!("across"))?, along: pipeline(s!("along"))?, root })
}

struct Set {
    grab: Arc<Buffer>,
    a: Arc<Buffer>,
    b: Arc<Buffer>,
    used: Instant,
    lent: Instant,
    own_queue: bool,
}

impl Set {
    fn new(host: &Host, grab: u64, side: u64, used: Instant) -> Option<Set> {
        let card = |bytes: u64| Buffer::card(host, room(bytes)).map(Arc::new);
        Some(Set { grab: card(grab)?, a: card(side)?, b: card(side)?, used, lent: used, own_queue: false })
    }

    fn serves(&self, wanted: [u64; 2]) -> bool {
        serves([self.grab.bytes(), self.a.bytes()], wanted)
    }

    fn free(&self) -> bool {
        Arc::strong_count(&self.grab) == 1 && Arc::strong_count(&self.a) == 1 && Arc::strong_count(&self.b) == 1
    }
}

const RING: usize = 4;
const MOST: usize = 4 * RING;

thread_local! {
    static OWN_QUEUE: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn drawn_on(own_queue: bool) {
    OWN_QUEUE.set(own_queue);
}

static POOL: Mutex<Vec<Set>> = Mutex::new(Vec::new());
static HELD: AtomicBool = AtomicBool::new(false);

fn room(bytes: u64) -> u64 {
    (bytes + bytes / 4).next_multiple_of(64 << 10)
}

fn serves(made: [u64; 2], wanted: [u64; 2]) -> bool {
    made.into_iter().zip(wanted).all(|(made, wanted)| (wanted..=2 * room(wanted)).contains(&made))
}

fn take(host: &Host, grab: u64, side: u64) -> Option<(Arc<Buffer>, Arc<Buffer>, Arc<Buffer>)> {
    let _step = step("the memory of its glass");
    let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if memory_ahead() {
        let ready = if memory::ring() { RING } else { usize::MAX };
        pool.iter_mut().filter(|s| s.serves([grab, side])).take(ready).for_each(|s| s.used = now);
    }
    pool.retain(|s| !s.free() || now.duration_since(s.used) < IDLE);
    let own_queue = OWN_QUEUE.get();
    let at = match lent(&pool, [grab, side], own_queue) {
        Some(at) => at,
        None => {
            if memory::ring() && pool.len() >= MOST {
                let free = pool.iter().enumerate().filter(|(_, s)| s.free());
                let idle = free.min_by_key(|(_, s)| s.lent).map(|(i, _)| i)?;
                pool.swap_remove(idle);
            }
            pool.push(made_here(|| Set::new(host, grab, side, now))?);
            pool.len() - 1
        }
    };
    let set = &mut pool[at];
    (set.used, set.lent, set.own_queue) = (now, now, own_queue);
    HELD.store(true, Ordering::Release);
    Some((set.grab.clone(), set.a.clone(), set.b.clone()))
}

fn lent(pool: &[Set], wanted: [u64; 2], own_queue: bool) -> Option<usize> {
    let sized = || pool.iter().enumerate().filter(|(_, s)| s.serves(wanted));
    let ring = || sized().filter(|(_, s)| s.own_queue == own_queue);
    let free = sized().filter(|(_, s)| s.free()).min_by_key(|(_, s)| s.grab.bytes());
    let again = || ring().min_by_key(|(_, s)| s.lent).filter(|_| memory::ring() && ring().count() >= RING);
    free.or_else(again).map(|(i, _)| i)
}

pub(crate) fn rest() {
    if !HELD.load(Ordering::Acquire) {
        return;
    }
    let Ok(mut pool) = POOL.try_lock() else { return };
    let now = Instant::now();
    pool.retain(|s| !s.free() || now.duration_since(s.used) < IDLE);
    HELD.store(!pool.is_empty(), Ordering::Release);
}

#[cfg(feature = "overlay-shot")]
static TAKEN: Mutex<Vec<[u64; 3]>> = Mutex::new(Vec::new());

#[cfg(feature = "overlay-shot")]
pub(super) fn taken() -> Vec<[u64; 3]> {
    std::mem::take(&mut *TAKEN.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn held() -> [u64; 2] {
    let pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
    [pool.len() as u64, pool.iter().flat_map(|set| [&set.grab, &set.a, &set.b]).map(|buffer| buffer.bytes()).sum()]
}

pub(crate) struct Backdrop {
    grab: Arc<Buffer>,
    a: Arc<Buffer>,
    b: Arc<Buffer>,
    pub origin: [f32; 2],
    pub step: f32,
    pub stride: u32,
    pub size: [u32; 2],
}

impl Backdrop {
    pub(crate) fn address(&self) -> u64 {
        self.a.address()
    }

    pub(crate) fn finish(&self, list: &ID3D12GraphicsCommandList) {
        unsafe {
            list.ResourceBarrier(&[
                transition(self.a.resource(), D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COMMON),
                transition(self.b.resource(), D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COMMON),
                transition(self.grab.resource(), D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COMMON),
            ]);
        }
    }

    pub(crate) fn kept(&self) -> [Arc<Buffer>; 3] {
        [self.grab.clone(), self.a.clone(), self.b.clone()]
    }
}

fn layout(format: DXGI_FORMAT) -> Option<(u32, u32)> {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM => Some((0, 4)),
        DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8X8_UNORM => Some((1, 4)),
        DXGI_FORMAT_R10G10B10A2_UNORM => Some((2, 4)),
        DXGI_FORMAT_R16G16B16A16_FLOAT => Some((3, 8)),
        _ => None,
    }
}

pub(crate) fn prepare(
    host: &Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    size: [u32; 2],
    panes: &[Pane],
) -> Option<Backdrop> {
    if panes.is_empty() || design::reduced() {
        return None;
    }
    let (code, bpp) = layout(format)?;
    let _step = step("the list of its glass");
    let kit = kit(host)?;
    let blur = panes.iter().map(|p| p.blur).fold(0.0f32, f32::max).max(1.0);
    let reach = (3.0 * blur).ceil() + FACTOR as f32;
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in panes {
        x0 = x0.min(p.rect.x - reach);
        y0 = y0.min(p.rect.y - reach);
        x1 = x1.max(p.rect.right() + reach);
        y1 = y1.max(p.rect.bottom() + reach);
    }
    let x0 = x0.floor().clamp(0.0, size[0] as f32) as u32;
    let y0 = y0.floor().clamp(0.0, size[1] as f32) as u32;
    let x1 = x1.ceil().clamp(0.0, size[0] as f32) as u32;
    let y1 = y1.ceil().clamp(0.0, size[1] as f32) as u32;
    let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    if w < FACTOR || h < FACTOR {
        return None;
    }
    let (qw, qh) = (w.div_ceil(FACTOR), h.div_ceil(FACTOR));
    let pitch = (w * bpp).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT);
    let (grab, a, b) = take(host, u64::from(pitch) * u64::from(h), u64::from(qw) * u64::from(qh) * 8)?;
    let (mode, white) = crate::presentation::hdr::painting(format);
    let look = look();
    let constants: [u32; CONSTANTS as usize] = [
        w,
        h,
        pitch,
        code,
        qw,
        qh,
        mode,
        (white / 10_000.0).to_bits(),
        (blur / FACTOR as f32).max(0.5).to_bits(),
        look.saturate.to_bits(),
        qw,
        0,
    ];
    let groups = [qw.div_ceil(8), qh.div_ceil(8)];
    #[cfg(feature = "overlay-shot")]
    TAKEN.lock().unwrap_or_else(|e| e.into_inner()).push([a.address(), a.bytes(), u64::from(qw)]);
    unsafe {
        list.ResourceBarrier(&[
            transition(back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE),
            transition(grab.resource(), D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST),
        ]);
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(grab.resource()),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: w, Height: h, Depth: 1, RowPitch: pitch },
                },
            },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(back),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        let area = D3D12_BOX { left: x0, top: y0, front: 0, right: x1, bottom: y1, back: 1 };
        list.CopyTextureRegion(&to, 0, 0, 0, &from, Some(&area));
        list.ResourceBarrier(&[
            transition(back, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST),
            transition(grab.resource(), D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
            transition(a.resource(), D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
            transition(b.resource(), D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
        ]);
        list.SetComputeRootSignature(&kit.root);
        list.SetComputeRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
        let pass = |pipeline: &ID3D12PipelineState, from: &Buffer, to: &Buffer| {
            list.SetPipelineState(pipeline);
            list.SetComputeRootShaderResourceView(1, from.address());
            list.SetComputeRootUnorderedAccessView(2, to.address());
            list.Dispatch(groups[0], groups[1], 1);
        };
        pass(&kit.down, &grab, &a);
        list.ResourceBarrier(&[transition(a.resource(), D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)]);
        pass(&kit.across, &a, &b);
        list.ResourceBarrier(&[
            transition(b.resource(), D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
            transition(a.resource(), D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
        ]);
        pass(&kit.along, &b, &a);
        list.ResourceBarrier(&[transition(a.resource(), D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE)]);
    }
    Some(Backdrop { grab, a, b, origin: [x0 as f32, y0 as f32], step: FACTOR as f32, stride: qw, size: [qw, qh] })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Sender, channel};

    use windows::Win32::Graphics::Direct3D::ID3DDestructionNotifier;
    use windows::core::Interface;

    use super::*;
    use crate::overlay::panel::gpu::made_since;
    use crate::submission::draw::title_for_test::{a_process_for, in_a_process_of_its_own, is_the_child};

    fn wanted(width: u64, height: u64) -> [u64; 2] {
        [(width * 4).next_multiple_of(256) * height, width.div_ceil(4) * height.div_ceil(4) * 8]
    }

    #[test]
    fn the_memory_of_a_large_glass_is_not_lent_to_a_small_one() {
        let [menu, advanced, simple] = [wanted(1384, 862), wanted(394, 246), wanted(188, 187)];
        let made = |glass: [u64; 2]| glass.map(room);
        for glass in [menu, advanced, simple] {
            assert!(serves(made(glass), glass), "{glass:?}");
            assert!(serves(made(glass), glass.map(|bytes| bytes * 5 / 4)), "{glass:?}: a little larger");
            assert!(serves(made(glass), glass.map(|bytes| bytes * 3 / 4)), "{glass:?}: a little smaller");
        }
        assert!(!serves(made(menu), advanced) && !serves(made(menu), simple));
        assert!(!serves(made(advanced), menu) && !serves(made(simple), advanced));
    }

    fn aged() -> usize {
        let mut pool = POOL.lock().unwrap();
        pool.iter_mut().for_each(|s| s.used -= 2 * IDLE);
        pool.len()
    }

    #[test]
    fn a_glass_keeps_the_memory_of_its_late_pictures_as_long_as_it_shows() {
        const NAME: &str = "a_glass_keeps_the_memory_of_its_late_pictures_as_long_as_it_shows";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        let [menu, simple] = [wanted(1384, 862), wanted(188, 187)];
        let made = |[grab, side]: [u64; 2]| {
            made_since();
            let set = take(host, grab, side).expect("a glass");
            (set, made_since()[0])
        };
        let late: Vec<_> = [menu; 4].map(made).into();
        assert_eq!(late.iter().map(|(_, n)| n).sum::<u64>(), 4);
        drop(late);
        for _ in 0..3 {
            assert_eq!(aged(), 4);
            assert_eq!(made(menu).1, 0);
        }
        assert_eq!(aged(), 4);
        assert_eq!(made(simple).1, 1);
        assert_eq!(aged(), 1, "the menu is closed: only the panel's is left");
    }

    #[test]
    fn a_glass_stands_in_a_heap_of_the_card_already_made() {
        const NAME: &str = "a_glass_stands_in_a_heap_of_the_card_already_made";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        let placed = || crate::memory::heaps::counts()[0];
        let [grab, side] = wanted(394, 246);
        let committed = take(host, grab, side).expect("a glass");
        assert_eq!(placed(), 0, "no heap yet: memory of its own");
        let other = crate::memory::heaps::buffer(
            &host.device,
            crate::memory::heaps::Kind::Card,
            crate::memory::host_pools::Pool::Copies,
            1 << 20,
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_FLAG_NONE,
        );
        assert!(other.is_some() && placed() == 1);
        let mut glasses = Vec::new();
        let beside = (0..50).any(|_| {
            let before = placed();
            glasses.push(take(host, grab, side).expect("a glass"));
            placed() - before == 3
        });
        assert!(beside, "never its three buffers beside the other one: {} glasses", glasses.len());
        drop((committed, glasses));
    }

    #[test]
    fn a_glass_still_in_use_is_lent_again_on_its_own_queue_only() {
        const NAME: &str = "a_glass_still_in_use_is_lent_again_on_its_own_queue_only";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        let [grab, side] = wanted(394, 246);
        let lend = |own_queue: bool| {
            drawn_on(own_queue);
            take(host, grab, side).expect("a glass").0
        };
        let [title, own] = [false, true].map(|queue| (0..RING).map(|_| lend(queue)).collect::<Vec<_>>());
        assert_eq!(held()[0] as usize, 2 * RING, "none of the other queue's");
        for (queue, first) in [(false, &title[0]), (true, &own[0]), (false, &title[1])] {
            assert!(Arc::ptr_eq(&lend(queue), first), "the one lent there longest ago");
        }
        assert_eq!(held()[0] as usize, 2 * RING);
        drop((title, own));
        assert_eq!(aged(), 2 * RING);
        lend(true);
        assert_eq!(held()[0] as usize, RING, "a change of queue is over");
    }

    type By = Sender<Option<String>>;

    const SLOW: Duration = Duration::from_millis(300);

    unsafe extern "system" fn taken_back_slowly(told: *mut std::ffi::c_void) {
        std::thread::sleep(SLOW);
        let _ = unsafe { &*told.cast::<By>() }.send(std::thread::current().name().map(str::to_owned));
    }

    #[test]
    fn a_card_slow_to_take_memory_back_does_not_hold_the_picture() {
        const NAME: &str = "a_card_slow_to_take_memory_back_does_not_hold_the_picture";
        const SWITCH: &str = "COROQ_OVERLAY_MEMORY_BACK";
        if !is_the_child() {
            in_a_process_of_its_own(module_path!(), NAME, true);
            let before = a_process_for(module_path!(), NAME, true).env(SWITCH, "0").output().expect("a process");
            let said = String::from_utf8_lossy(&before.stdout);
            assert!(before.status.success() && said.contains("1 passed"), "{said}");
            return print!("{said}");
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        let apart = std::env::var_os(SWITCH).is_none();
        let (tell, told) = channel();
        let tell: &'static By = Box::leak(Box::new(tell));
        let [menu, simple] = [wanted(1384, 862), wanted(188, 187)];
        let closed = |[grab, side]: [u64; 2]| {
            let (grab, a, b) = take(host, grab, side).expect("a glass");
            for buffer in [&grab, &a, &b] {
                let watched: ID3DDestructionNotifier = buffer.resource().cast().expect("a notifier");
                let tell = (&raw const *tell).cast();
                unsafe { watched.RegisterDestructionCallback(Some(taken_back_slowly), tell) }.expect("told");
            }
        };
        let held = |way: &str, next: &dyn Fn()| {
            aged();
            let began = Instant::now();
            next();
            let held = began.elapsed();
            let by: Vec<_> = (0..3).map(|_| told.recv_timeout(100 * SLOW).expect("given back")).collect();
            let ms = held.as_secs_f64() * 1e3;
            println!("{way}: the presenting thread held {ms:.1} ms, the memory given back by {by:?}");
            assert_eq!(held < SLOW, apart);
            assert!(by.iter().all(|by| (by.as_deref() == Some("coroq-overlay")) == apart));
        };
        closed(menu);
        held("the panel drawn after the menu", &|| closed(simple));
        held("nothing shown", &rest);
    }
}
