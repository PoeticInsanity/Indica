// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory, IWICPalette, WICBitmapDitherTypeNone,
    WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::{Interface, PCWSTR};

use super::panel::{given, system};
use crate::diag::snaps;
use crate::host::{Host, transition};
use crate::presentation::upscale::dlss;

pub use super::bench::given::Stage;
pub use super::panel::given::State;
pub use super::panel::ui::View;
pub use super::signs::capture::Sign;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Sdr,
    ScRgb,
    Hdr10,
}

impl Output {
    fn format(self) -> DXGI_FORMAT {
        match self {
            Output::Sdr => DXGI_FORMAT_R8G8B8A8_UNORM,
            Output::ScRgb => DXGI_FORMAT_R16G16B16A16_FLOAT,
            Output::Hdr10 => DXGI_FORMAT_R10G10B10A2_UNORM,
        }
    }

    fn bytes(self) -> u32 {
        if self == Output::ScRgb { 8 } else { 4 }
    }
}

pub struct Panel {
    pub view: View,
    pub state: State,
    pub corner: Option<usize>,
    pub opened: bool,
}

pub struct Shot {
    pub size: [u32; 2],
    pub output: Output,
    pub light: Option<bool>,
    pub reduced: bool,
    pub panel: Option<Panel>,
    pub bench: Option<Stage>,
    pub place: String,
    pub signs: Vec<Sign>,
    pub notice: Option<String>,
    pub at: Option<f32>,
    pub dpi: u32,
    pub repeat: u32,
}

pub struct Taken {
    pub png: Vec<u8>,
    pub glass_ms: Vec<f64>,
    pub flat_ms: Vec<f64>,
    pub adapter: String,
}

pub struct Splash {
    pub png: Vec<u8>,
    pub size: [u32; 2],
    pub adapter: String,
}

pub fn splash(
    light: Option<bool>,
    stage: &str,
    language: &str,
    scale: f32,
    at: f32,
    background: Option<&Path>,
) -> Result<Splash, String> {
    super::design::set_theme(light);
    let (adapter, w, h, card) = crate::presentation::splash::shot(stage, language, scale, at)?;
    let margin = (32.0 * scale).round() as u32;
    let size = [w + 2 * margin, h + 2 * margin];
    let back = match background {
        Some(path) => picture(path, size)?,
        None => vec![0x80; (size[0] * size[1] * 4) as usize],
    };
    let mut raw = Vec::with_capacity((size[0] as usize * 3 + 1) * size[1] as usize);
    for y in 0..size[1] {
        raw.push(0);
        for x in 0..size[0] {
            let under = &back[((y * size[0] + x) * 4) as usize..][..3];
            let (cx, cy) = (x.wrapping_sub(margin), y.wrapping_sub(margin));
            if cx < w && cy < h {
                let p = &card[((cy * w + cx) * 4) as usize..][..4];
                let keep = 1.0 - f32::from(p[3]) / 255.0;
                for (i, &over) in [p[2], p[1], p[0]].iter().enumerate() {
                    raw.push((f32::from(over) + f32::from(under[i]) * keep).round().min(255.0) as u8);
                }
            } else {
                raw.extend_from_slice(under);
            }
        }
    }
    Ok(Splash { png: crate::diag::capture::png(size[0], size[1], &raw), size, adapter })
}

static CLOCK: Mutex<Option<Instant>> = Mutex::new(None);

pub(super) fn clock() -> Option<Instant> {
    *CLOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn set_clock(at: Option<Instant>) {
    *CLOCK.lock().unwrap_or_else(|e| e.into_inner()) = at;
}

pub fn hide_menu() {
    super::hide();
}

pub fn set_output(size: [u32; 2]) {
    crate::presentation::display::set_title_output(size);
    let [_, quality, ..] = dlss::render_by_mode();
    dlss::own_rendered(quality.map(|side| side as i32), size.map(|side| side as i32));
}

pub fn use_warp() {
    crate::host::install_warp();
}

pub fn messages() -> Vec<String> {
    let Some(host) = crate::host::made() else { return Vec::new() };
    let Ok(queue) = host.device.cast::<ID3D12InfoQueue>() else { return Vec::new() };
    let mut said = Vec::new();
    unsafe {
        for i in 0..queue.GetNumStoredMessages() {
            let mut len = 0usize;
            if queue.GetMessage(i, None, &mut len).is_err() || len == 0 {
                continue;
            }
            let mut bytes = vec![0u64; len.div_ceil(8)];
            let message = bytes.as_mut_ptr().cast::<D3D12_MESSAGE>();
            if queue.GetMessage(i, Some(message), &mut len).is_err() {
                continue;
            }
            let m = &*message;
            if m.Severity.0 > D3D12_MESSAGE_SEVERITY_WARNING.0 {
                continue;
            }
            let text = std::slice::from_raw_parts(m.pDescription.cast::<u8>(), m.DescriptionByteLength.saturating_sub(1));
            said.push(format!("{:?}: {}", m.Severity, String::from_utf8_lossy(text)));
        }
    }
    said
}

fn picture(path: &Path, [w, h]: [u32; 2]) -> Result<Vec<u8>, String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let decoder = factory
            .CreateDecoderFromFilename(PCWSTR(wide.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let frame = decoder.GetFrame(0).map_err(|e| e.to_string())?;
        let converter = factory.CreateFormatConverter().map_err(|e| e.to_string())?;
        converter
            .Initialize(&frame, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None::<&IWICPalette>, 0.0, WICBitmapPaletteTypeCustom)
            .map_err(|e| e.to_string())?;
        let (mut sw, mut sh) = (0u32, 0u32);
        converter.GetSize(&mut sw, &mut sh).map_err(|e| e.to_string())?;
        let k = (w as f32 / sw as f32).max(h as f32 / sh as f32);
        let (cw, ch) = (((sw as f32 * k).ceil() as u32).max(w), ((sh as f32 * k).ceil() as u32).max(h));
        let scaler = factory.CreateBitmapScaler().map_err(|e| e.to_string())?;
        scaler.Initialize(&converter, cw, ch, WICBitmapInterpolationModeFant).map_err(|e| e.to_string())?;
        let crop = WICRect { X: ((cw - w) / 2) as i32, Y: ((ch - h) / 2) as i32, Width: w as i32, Height: h as i32 };
        let out = factory.CreateFormatConverter().map_err(|e| e.to_string())?;
        out.Initialize(&scaler, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None::<&IWICPalette>, 0.0, WICBitmapPaletteTypeCustom)
            .map_err(|e| e.to_string())?;
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        out.CopyPixels(&crop, w * 4, &mut pixels).map_err(|e| e.to_string())?;
        Ok(pixels)
    }
}

fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let man = bits & 0x7f_ffff;
    if exp <= 0 {
        return sign;
    }
    if exp >= 31 {
        return sign | 0x7c00;
    }
    sign | ((exp as u16) << 10) | ((man + 0x1000) >> 13) as u16
}

fn float(h: u16) -> f32 {
    let sign = u32::from(h & 0x8000) << 16;
    let exp = u32::from((h >> 10) & 0x1f);
    let man = u32::from(h & 0x3ff);
    match exp {
        0 => {
            let v = man as f32 * 2f32.powi(-24);
            if sign != 0 { -v } else { v }
        }
        31 => f32::from_bits(sign | 0x7f80_0000 | (man << 13)),
        _ => f32::from_bits(sign | ((exp + 127 - 15) << 23) | (man << 13)),
    }
}

fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn encoded(l: f32) -> f32 {
    let l = l.clamp(0.0, 1.0);
    if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 }
}

const TO_2020: [[f32; 3]; 3] = [[0.627_404, 0.329_283, 0.043_313], [0.069_097, 0.919_540, 0.011_362], [0.016_391, 0.088_013, 0.895_595]];
const TO_709: [[f32; 3]; 3] = [[1.660_491, -0.587_641, -0.072_850], [-0.124_550, 1.132_900, -0.008_349], [-0.018_151, -0.100_579, 1.118_730]];

fn times(m: &[[f32; 3]; 3], c: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| m[i][0] * c[0] + m[i][1] * c[1] + m[i][2] * c[2])
}

fn texels(rgba: &[u8], output: Output, [w, h]: [u32; 2], pitch: usize) -> Vec<u8> {
    let white = crate::presentation::hdr::ui_white() / 10_000.0;
    let mut out = vec![0u8; pitch * h as usize];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let p = &rgba[(y * w as usize + x) * 4..][..4];
            let c = [p[0], p[1], p[2]].map(|v| f32::from(v) / 255.0);
            let at = y * pitch + x * output.bytes() as usize;
            match output {
                Output::Sdr => out[at..at + 4].copy_from_slice(&[p[0], p[1], p[2], 255]),
                Output::ScRgb => {
                    for (i, v) in c.iter().map(|&v| linear(v)).chain([1.0]).enumerate() {
                        out[at + 2 * i..at + 2 * i + 2].copy_from_slice(&half(v).to_le_bytes());
                    }
                }
                Output::Hdr10 => {
                    let n = times(&TO_2020, c.map(linear)).map(|v| crate::presentation::hdr::pq_encode(v * white));
                    let q = n.map(|v| (v.clamp(0.0, 1.0) * 1023.0).round() as u32);
                    let word = q[0] | (q[1] << 10) | (q[2] << 20) | (3 << 30);
                    out[at..at + 4].copy_from_slice(&word.to_le_bytes());
                }
            }
        }
    }
    out
}

fn rgb_rows(bytes: &[u8], output: Output, [w, h]: [u32; 2], pitch: usize) -> Vec<u8> {
    let white = crate::presentation::hdr::ui_white() / 10_000.0;
    let mut raw = Vec::with_capacity((w as usize * 3 + 1) * h as usize);
    for y in 0..h as usize {
        raw.push(0);
        for x in 0..w as usize {
            let at = y * pitch + x * output.bytes() as usize;
            let c = match output {
                Output::Sdr => [bytes[at], bytes[at + 1], bytes[at + 2]].map(|v| f32::from(v) / 255.0),
                Output::ScRgb => [0, 1, 2].map(|i| encoded(float(u16::from_le_bytes([bytes[at + 2 * i], bytes[at + 2 * i + 1]])))),
                Output::Hdr10 => {
                    let word = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
                    let e = [word & 1023, (word >> 10) & 1023, (word >> 20) & 1023].map(|v| v as f32 / 1023.0);
                    times(&TO_709, e.map(|v| crate::presentation::hdr::pq_decode(v) / white)).map(encoded)
                }
            };
            raw.extend(c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    raw
}

fn texture(host: &Host, output: Output, [w, h]: [u32; 2], target: bool) -> Result<ID3D12Resource, String> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: w.into(),
        Height: h,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: output.format(),
        Flags: if target { D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET } else { D3D12_RESOURCE_FLAG_NONE },
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    let mut made = None;
    unsafe {
        host.device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut made)
            .map_err(|e| e.to_string())?;
    }
    made.ok_or_else(|| "no texture".to_owned())
}

struct Runner<'a> {
    host: &'a Host,
    queue: ID3D12CommandQueue,
    turns: Vec<Turn>,
    late: u64,
    fence: ID3D12Fence,
    value: u64,
    stamps: ID3D12QueryHeap,
    stamp_back: ID3D12Resource,
    frequency: f64,
    target: ID3D12Resource,
    background: ID3D12Resource,
    output: Output,
    size: [u32; 2],
}

struct Turn {
    alloc: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    value: u64,
    kept: Option<super::Kept>,
}

impl<'a> Runner<'a> {
    fn new(host: &'a Host, output: Output, size: [u32; 2], background: &Path) -> Result<Runner<'a>, String> {
        let device = &host.device;
        let rgba = picture(background, size)?;
        let pitch = (size[0] * output.bytes()).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT) as usize;
        let data = texels(&rgba, output, size, pitch);
        let target = texture(host, output, size, true)?;
        let picture = texture(host, output, size, false)?;
        let (upload, mapped) = host.upload_buffer(crate::memory::host_pools::Pool::Upload, data.len() as u64).ok_or("no upload buffer")?;
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), mapped, data.len()) };
        let direct = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let (queue, alloc, list, fence, stamps, frequency) = unsafe {
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).map_err(|e| e.to_string())?;
            let alloc: ID3D12CommandAllocator = device.CreateCommandAllocator(direct).map_err(|e| e.to_string())?;
            let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, direct, &alloc, None).map_err(|e| e.to_string())?;
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(|e| e.to_string())?;
            let mut stamps: Option<ID3D12QueryHeap> = None;
            device
                .CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 }, &mut stamps)
                .map_err(|e| e.to_string())?;
            let frequency = queue.GetTimestampFrequency().map_err(|e| e.to_string())? as f64;
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&picture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&upload),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: output.format(), Width: size[0], Height: size[1], Depth: 1, RowPitch: pitch as u32 },
                    },
                },
            };
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            list.ResourceBarrier(&[transition(&picture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            list.Close().map_err(|e| e.to_string())?;
            queue.ExecuteCommandLists(&[Some(list.cast().map_err(|e| e.to_string())?)]);
            queue.Signal(&fence, 1).map_err(|e| e.to_string())?;
            if !snaps::passed(&fence, 1) {
                return Err("the picture did not reach the card".into());
            }
            (queue, alloc, list, fence, stamps.ok_or("no timestamps")?, frequency)
        };
        let stamp_back = unsafe {
            let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: 256,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            };
            let mut made: Option<ID3D12Resource> = None;
            device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut made)
                .map_err(|e| e.to_string())?;
            made.ok_or("no read-back buffer for the timestamps")?
        };
        Ok(Runner {
            host,
            queue,
            turns: vec![Turn { alloc, list, value: 1, kept: None }],
            late: 0,
            fence,
            value: 1,
            stamps,
            stamp_back,
            frequency,
            target,
            background: picture,
            output,
            size,
        })
    }

    fn turn(&mut self) -> Result<usize, String> {
        let (done, value, late) = (unsafe { self.fence.GetCompletedValue() }, self.value, self.late);
        let over = |turn: &Turn| turn.value <= done && value - turn.value >= late;
        self.turns.iter_mut().filter(|turn| over(turn)).for_each(|turn| turn.kept = None);
        if let Some(at) = self.turns.iter().position(over) {
            return Ok(at);
        }
        let (device, direct) = (&self.host.device, D3D12_COMMAND_LIST_TYPE_DIRECT);
        let turn = unsafe {
            let alloc: ID3D12CommandAllocator = device.CreateCommandAllocator(direct).map_err(|e| e.to_string())?;
            let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, direct, &alloc, None).map_err(|e| e.to_string())?;
            list.Close().map_err(|e| e.to_string())?;
            Turn { alloc, list, value: 0, kept: None }
        };
        self.turns.push(turn);
        Ok(self.turns.len() - 1)
    }

    fn run(&mut self, timed: bool, read: Option<(&ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)>) -> Result<(bool, Option<f64>), String> {
        let at = self.turn()?;
        let list = self.turns[at].list.clone();
        unsafe {
            self.turns[at].alloc.Reset().map_err(|e| e.to_string())?;
            list.Reset(&self.turns[at].alloc, None).map_err(|e| e.to_string())?;
            list.CopyResource(&self.target, &self.background);
            if timed {
                list.EndQuery(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            }
            let kept = super::record(self.host, &list, &self.target, self.output.format(), self.size[0], self.size[1], false);
            if timed {
                list.EndQuery(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, 1);
                list.ResolveQueryData(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &self.stamp_back, 0);
            }
            if let Some((buffer, footprint)) = read {
                list.ResourceBarrier(&[transition(&self.target, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                snaps::record_copy(&list, &self.target, buffer, footprint);
                list.ResourceBarrier(&[transition(&self.target, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST)]);
            }
            list.Close().map_err(|e| e.to_string())?;
            self.queue.ExecuteCommandLists(&[Some(list.cast().map_err(|e| e.to_string())?)]);
            self.value += 1;
            self.queue.Signal(&self.fence, self.value).map_err(|e| e.to_string())?;
            let drew = kept.is_some();
            (self.turns[at].value, self.turns[at].kept) = (self.value, kept);
            if (self.late == 0 || timed || read.is_some()) && !snaps::passed(&self.fence, self.value) {
                return Err("the card did not finish the frame".into());
            }
            if !timed {
                return Ok((drew, None));
            }
            let mut ptr = std::ptr::null_mut();
            self.stamp_back.Map(0, None, Some(&mut ptr)).map_err(|e| e.to_string())?;
            let ticks = std::slice::from_raw_parts(ptr.cast::<u64>(), 2);
            let ms = ticks[1].saturating_sub(ticks[0]) as f64 / self.frequency * 1000.0;
            self.stamp_back.Unmap(0, None);
            Ok((drew, Some(ms)))
        }
    }

    fn settle(&mut self) -> Result<(), String> {
        self.settled(true, 6)
    }

    fn settled(&mut self, still: bool, times: u32) -> Result<(), String> {
        let until = Instant::now() + Duration::from_secs(30);
        let mut steady = 0;
        while Instant::now() < until {
            self.run(false, None)?;
            let menu = !super::menu_visible() || super::menu::settled(still);
            let panel = !super::corner_shown() || super::panel::settled();
            let bench = !super::SHOWN[super::Place::Bench as usize].load(std::sync::atomic::Ordering::Acquire) || super::bench::settled();
            let signs = super::signs::settled() && super::curtain::whole();
            steady = if menu && panel && bench && signs { steady + 1 } else { 0 };
            if steady >= times {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        Err("the overlay did not settle in 30 s".into())
    }

    fn timed(&mut self, n: u32) -> Result<Vec<f64>, String> {
        let mut all = Vec::with_capacity(n as usize);
        for _ in 0..n {
            if let (_, Some(ms)) = self.run(true, None)? {
                all.push(ms);
            }
        }
        Ok(all)
    }
}

fn figures(state: State, view: View, dpi: (u32, u32)) {
    let sample = given::sample(state, super::panel::words::Words::load());
    super::perf::capture_frames(given::frames(state, view), sample.timing);
    system::capture_sample(system::Sample { dpi: Some(dpi), ..sample }, given::info(state));
}

fn show(panel: &Panel, dpi: (u32, u32)) {
    figures(panel.state, panel.view, dpi);
    super::perf::configure(panel.view == View::Advanced, super::perf::hidden());
    if let Some(corner) = panel.corner {
        super::set_corner(corner);
    }
    super::set_simple_top_center(panel.view == View::Band);
    super::set_simple_rate(panel.view == View::Rate);
    super::show_corner();
}

fn setup(shot: &Shot) -> (u32, u32) {
    super::design::set_theme(shot.light);
    crate::presentation::hdr::shot_output_pq(shot.output == Output::Hdr10);
    let dpi = (shot.dpi, shot.size[1]);
    super::panel::scale::give(dpi);
    dpi
}

pub struct Frame {
    pub ms: u32,
    pub sheet: Option<[i32; 4]>,
    pub strip: Option<[i32; 4]>,
    pub sample: Option<[i32; 4]>,
    pub panel: Option<[i32; 4]>,
    pub menu: u64,
    pub zones: u64,
    pub glasses: Vec<[u64; 3]>,
    pub held: u64,
    pub png: Option<Vec<u8>>,
}

const FRAME_MS: u32 = 16;
const FIGURES_EVERY: u32 = 5;

fn whole(r: super::panel::draw::Rect) -> [i32; 4] {
    [r.x, r.y, r.right(), r.bottom()].map(|side| side.round() as i32)
}

fn hashed(from: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(from, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

pub struct Film<'a> {
    pub steps: usize,
    pub frames: u32,
    pub keep: &'a [u32],
    pub panel: bool,
    pub late: &'a [[u32; 2]],
}

pub fn film(
    shot: &Shot,
    background: &Path,
    film: &Film,
    mut step: impl FnMut(usize),
    mut seen: impl FnMut(u32, Frame),
) -> Result<(), String> {
    let host = crate::host::host().ok_or("no D3D12 device")?;
    let dpi = setup(shot);
    let (size, output) = (shot.size, shot.output);
    let mut runner = Runner::new(host, output, size, background)?;
    let desc = unsafe { runner.target.GetDesc() };
    let (buffer, footprint) = snaps::read_back_buffer(&host.device, &desc).ok_or("no read-back buffer")?;
    let (pitch, bytes) = (footprint.Footprint.RowPitch as usize, output.bytes() as usize);
    let start = Instant::now();
    for at in 0..film.steps as u32 * film.frames {
        set_clock(Some(start + Duration::from_millis(u64::from(at * FRAME_MS))));
        if at % FIGURES_EVERY == 0 {
            figures([State::Generation, State::Processor][(at / FIGURES_EVERY % 2) as usize], View::Advanced, dpi);
        }
        if let Some(&[late, _]) = film.late.iter().rev().find(|[_, from]| *from <= at) {
            runner.late = u64::from(late);
        }
        if at % film.frames == 0 {
            step((at / film.frames) as usize);
            if !film.panel {
                super::hide_corner();
            }
        }
        runner.settled(false, 1)?;
        super::glass::taken();
        runner.run(false, Some((&buffer, footprint)))?;
        let (glasses, held) = (super::glass::taken(), super::glass::held()[1]);
        let stand = if super::menu_visible() { super::menu::stand() } else { Default::default() };
        let [sheet, strip, sample] = [stand.sheet, stand.strip, stand.sample].map(|r| r.map(whole));
        let panel = super::corner_shown().then(super::panel::stood).flatten().map(whole);
        let (mut menu, mut png) = (0xcbf2_9ce4_8422_2325, None);
        unsafe {
            let mut ptr = std::ptr::null_mut();
            buffer.Map(0, None, Some(&mut ptr)).map_err(|e| e.to_string())?;
            let all = std::slice::from_raw_parts(ptr.cast::<u8>(), pitch * size[1] as usize);
            for [left, top, right, bottom] in [sheet, strip].into_iter().flatten() {
                for y in top.max(0)..bottom.min(size[1] as i32) {
                    let [from, to] = [left.max(0), right.min(size[0] as i32)];
                    let row = |from: i32, to: i32| &all[y as usize * pitch + from as usize * bytes..][..(to - from).max(0) as usize * bytes];
                    menu = match sample.filter(|room| (room[1]..room[3]).contains(&y)) {
                        Some(room) => hashed(hashed(menu, row(from, room[0])), row(room[2], to)),
                        None => hashed(menu, row(from, to)),
                    };
                }
            }
            if film.keep.contains(&at) {
                png = Some(crate::diag::capture::png(size[0], size[1], &rgb_rows(all, output, size, pitch)));
            }
            buffer.Unmap(0, None);
        }
        let mut zones = 0xcbf2_9ce4_8422_2325;
        if super::menu_visible() {
            for (y, x) in (0..90).flat_map(|y| (0..160).map(move |x| (y, x))) {
                let hit = super::menu::hit((x as f32 + 0.5) / 160.0, (y as f32 + 0.5) / 90.0);
                zones = hashed(zones, format!("{hit:?}").as_bytes());
            }
        }
        seen(at, Frame { ms: at * FRAME_MS, sheet, strip, sample, panel, menu, zones, glasses, held, png });
    }
    set_clock(None);
    Ok(())
}

pub fn take(shot: &Shot, background: &Path) -> Result<Taken, String> {
    let host = crate::host::host().ok_or("no D3D12 device")?;
    let device = &host.device;
    let dpi = setup(shot);
    if let Some(panel) = &shot.panel {
        show(panel, dpi);
    } else {
        let timing = given::sample(State::Generation, super::panel::words::Words::load()).timing;
        super::perf::capture_frames(given::frames(State::Generation, View::Simple), super::perf::Timing { fps: timing.displayed, ..timing });
        super::hide_corner();
    }
    if let Some(stage) = shot.bench {
        super::bench::capture(stage, &shot.place);
    }
    crate::presentation::splash::set_clock(shot.at);
    super::signs::capture::show(&shot.signs, shot.notice.clone());
    let (size, output) = (shot.size, shot.output);
    let mut runner = Runner::new(host, output, size, background)?;
    let mut flat_ms = Vec::new();
    if !shot.reduced && shot.repeat > 0 {
        super::design::set_reduced(Some(true));
        runner.settle()?;
        flat_ms = runner.timed(shot.repeat)?;
    }
    super::design::set_reduced(Some(shot.reduced));
    runner.settle()?;
    if let Some(panel) = &shot.panel {
        super::panel::set_opened(panel.opened);
        runner.settle()?;
    }
    let glass_ms = runner.timed(shot.repeat)?;
    let desc = unsafe { runner.target.GetDesc() };
    let (buffer, footprint) = snaps::read_back_buffer(device, &desc).ok_or("no read-back buffer")?;
    runner.run(false, Some((&buffer, footprint)))?;
    let row = footprint.Footprint.RowPitch as usize;
    let raw = unsafe {
        let mut ptr = std::ptr::null_mut();
        buffer.Map(0, None, Some(&mut ptr)).map_err(|e| e.to_string())?;
        let bytes = std::slice::from_raw_parts(ptr.cast::<u8>(), row * size[1] as usize);
        let raw = rgb_rows(bytes, output, size, row);
        buffer.Unmap(0, None);
        raw
    };
    Ok(Taken {
        png: crate::diag::capture::png(size[0], size[1], &raw),
        glass_ms,
        flat_ms,
        adapter: crate::host::adapter_name().unwrap_or_default(),
    })
}
