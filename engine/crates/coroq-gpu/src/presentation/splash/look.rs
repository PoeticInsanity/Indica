// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, MutexGuard};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

const CHECK_PERIOD: u64 = 6;
const GRID_SIDE: u32 = 4;
const SAMPLE_STRIDE: u64 = 512;
const POINTS: u64 = SAMPLE_STRIDE * (GRID_SIDE * GRID_SIDE) as u64;
const ROWS: u32 = 64;
const TEXEL_STEP: usize = 2;
const BRIGHT: u8 = 40;
const LIT: u32 = 2;
const SHOWS: u32 = 24;
const IN_A_ROW: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Picture {
    Unknown,
    Black,
    Shows,
    Lit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    points: u32,
    texels: u32,
}

struct Looks {
    lit: u32,
    showing: u32,
    picture: Picture,
}

impl Looks {
    const fn new() -> Self {
        Looks { lit: 0, showing: 0, picture: Picture::Unknown }
    }

    fn note(&mut self, seen: Seen) -> bool {
        if self.picture == Picture::Lit {
            return false;
        }
        let lit = seen.points >= LIT;
        let shows = lit || seen.texels >= SHOWS;
        self.lit = if lit { self.lit + 1 } else { 0 };
        self.showing = if shows { self.showing + 1 } else { 0 };
        if self.lit >= IN_A_ROW {
            self.picture = Picture::Lit;
        } else if !shows {
            self.picture = Picture::Black;
        } else if self.showing >= IN_A_ROW {
            self.picture = Picture::Shows;
        }
        self.picture == Picture::Lit
    }
}

static READBACK_BUFFER: Mutex<Option<(u64, ID3D12Resource)>> = Mutex::new(None);
static LOOKS: Mutex<Looks> = Mutex::new(Looks::new());

fn looks() -> MutexGuard<'static, Looks> {
    LOOKS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn picture() -> Picture {
    looks().picture
}

pub(crate) fn wanted(frame: u64) -> bool {
    frame.is_multiple_of(CHECK_PERIOD) && super::is_holding() && !crate::pipeline::holding_input() && picture() != Picture::Lit
}

pub(super) fn let_go() {
    READBACK_BUFFER.lock().unwrap_or_else(|e| e.into_inner()).take();
}

pub(crate) struct PictureCheck {
    buffer: ID3D12Resource,
    format: DXGI_FORMAT,
    texel: usize,
    row: usize,
    pitch: usize,
    pq_white: Option<f32>,
}

pub(crate) fn record(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    area: [u32; 4],
) -> Option<PictureCheck> {
    let d = unsafe { back.GetDesc() };
    let texel: u64 = match d.Format {
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_R10G10B10A2_UNORM => 4,
        DXGI_FORMAT_R16G16B16A16_FLOAT => 8,
        _ => return None,
    };
    let [left, top] = [area[0].min(d.Width as u32 - 1), area[1].min(d.Height - 1)];
    let [width, height] = [area[2].clamp(1, d.Width as u32 - left), area[3].clamp(1, d.Height - top)];
    let row = u64::from(width) * texel;
    let pitch = row.next_multiple_of(SAMPLE_STRIDE);
    let size = POINTS + pitch * u64::from(ROWS);
    let buffer = {
        let mut kept = READBACK_BUFFER.lock().unwrap_or_else(|e| e.into_inner());
        if kept.as_ref().is_none_or(|(len, _)| *len < size) {
            *kept = create_readback(device, size).map(|buffer| (size, buffer));
        }
        kept.as_ref()?.1.clone()
    };
    let copy = |offset: u64, pitch: u64, [x, y]: [u32; 2], width: u32| {
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(&buffer) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: offset,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: d.Format, Width: width, Height: 1, Depth: 1, RowPitch: pitch as u32 },
                },
            },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(back) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        let texels = D3D12_BOX { left: x, top: y, front: 0, right: x + width, bottom: y + 1, back: 1 };
        unsafe { list.CopyTextureRegion(&to, 0, 0, 0, &from, Some(&texels)) };
    };
    for i in 0..GRID_SIDE * GRID_SIDE {
        let at = [
            left + ((2 * (i % GRID_SIDE) + 1) as u64 * u64::from(width) / u64::from(2 * GRID_SIDE)) as u32,
            top + (2 * (i / GRID_SIDE) + 1) * height / (2 * GRID_SIDE),
        ];
        copy(SAMPLE_STRIDE * u64::from(i), SAMPLE_STRIDE, at, 1);
    }
    for r in 0..ROWS {
        let y = top + ((2 * r + 1) as u64 * u64::from(height) / u64::from(2 * ROWS)) as u32;
        copy(POINTS + pitch * u64::from(r), pitch, [left, y], width);
    }
    Some(PictureCheck {
        buffer,
        format: d.Format,
        texel: texel as usize,
        row: row as usize,
        pitch: pitch as usize,
        pq_white: crate::diag::capture::pq_white(d.Format),
    })
}

fn create_readback(device: &ID3D12Device, size: u64) -> Option<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    let mut buffer: Option<ID3D12Resource> = None;
    unsafe {
        device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut buffer)
            .map_err(|e| tracing::warn!(error = %e, "launch window: no read-back buffer to look at the title's picture"))
            .ok()?;
    }
    let buffer = buffer?;
    crate::memory::host_pools::committed(crate::memory::host_pools::Pool::ReadBack, &heap, &buffer);
    Some(buffer)
}

impl PictureCheck {
    fn seen(&self) -> Option<Seen> {
        let mut data = std::ptr::null_mut();
        unsafe {
            self.buffer.Map(0, None, Some(&mut data)).ok()?;
            let bytes = std::slice::from_raw_parts(data.cast::<u8>(), POINTS as usize + self.pitch * ROWS as usize);
            let (points, rows) = bytes.split_at(POINTS as usize);
            let bright = |texel: &&[u8]| measure_brightness(texel, self.format, self.pq_white) >= BRIGHT;
            let seen = Seen {
                points: points.chunks(SAMPLE_STRIDE as usize).filter(bright).count() as u32,
                texels: rows
                    .chunks(self.pitch)
                    .flat_map(|row| row[..self.row].chunks_exact(self.texel).step_by(TEXEL_STEP))
                    .filter(|texel| has_colour(texel, self.format) && bright(texel))
                    .take(SHOWS as usize)
                    .count() as u32,
            };
            self.buffer.Unmap(0, None);
            Some(seen)
        }
    }
}

pub(crate) fn read(look: &PictureCheck) {
    let Some(seen) = look.seen() else { return };
    if looks().note(seen) {
        tracing::info!(lit = seen.points, of = GRID_SIDE * GRID_SIDE, "launch window: the title's picture is not black");
    }
}

fn has_colour(texel: &[u8], format: DXGI_FORMAT) -> bool {
    match format {
        DXGI_FORMAT_R10G10B10A2_UNORM => u32::from_le_bytes([texel[0], texel[1], texel[2], texel[3]]) & 0x3fff_ffff != 0,
        DXGI_FORMAT_R16G16B16A16_FLOAT => texel[..6].iter().any(|&b| b != 0),
        _ => texel[..3].iter().any(|&b| b != 0),
    }
}

fn measure_brightness(pixel: &[u8], format: DXGI_FORMAT, pq_white: Option<f32>) -> u8 {
    if let (DXGI_FORMAT_R10G10B10A2_UNORM, Some(white)) = (format, pq_white) {
        let [r, g, b] = crate::diag::capture::pq_texel(u32::from_le_bytes([pixel[0], pixel[1], pixel[2], pixel[3]]), white);
        return r.max(g).max(b);
    }
    match format {
        DXGI_FORMAT_R10G10B10A2_UNORM => {
            let v = u32::from_le_bytes([pixel[0], pixel[1], pixel[2], pixel[3]]);
            let most = (v & 0x3ff).max((v >> 10) & 0x3ff).max((v >> 20) & 0x3ff);
            (most * 255 / 1023) as u8
        }
        DXGI_FORMAT_R16G16B16A16_FLOAT => {
            let most = (0..3)
                .map(|c| decode_half(u16::from_le_bytes([pixel[2 * c], pixel[2 * c + 1]])))
                .fold(0.0f32, f32::max)
                .clamp(0.0, 1.0);
            (most.powf(1.0 / 2.2) * 255.0) as u8
        }
        _ => pixel[0].max(pixel[1]).max(pixel[2]),
    }
}

fn decode_half(h: u16) -> f32 {
    let exp = i32::from((h >> 10) & 0x1f);
    if exp == 0 || exp == 0x1f || h & 0x8000 != 0 {
        return 0.0;
    }
    let mantissa = f32::from(h & 0x3ff) / 1024.0;
    (1.0 + mantissa) * 2f32.powi(exp - 15)
}

#[cfg(test)]
mod tests {
    use windows::Win32::Foundation::{HANDLE, RECT};
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4};
    use windows::core::Interface;

    use super::*;

    const BLACK: Seen = Seen { points: 0, texels: 0 };
    const TEXT: Seen = Seen { points: 0, texels: SHOWS };
    const MENU: Seen = Seen { points: 16, texels: SHOWS };

    #[test]
    fn a_fade_back_to_black_counts_as_black_until_two_looks_in_a_row_are_lit() {
        let mut looks = Looks::new();
        for (seen, picture) in [
            (MENU, Picture::Unknown),
            (BLACK, Picture::Black),
            (MENU, Picture::Black),
            (BLACK, Picture::Black),
            (TEXT, Picture::Black),
            (TEXT, Picture::Shows),
            (BLACK, Picture::Black),
            (TEXT, Picture::Black),
            (MENU, Picture::Shows),
            (MENU, Picture::Lit),
            (BLACK, Picture::Lit),
        ] {
            let before = looks.picture;
            assert_eq!(looks.note(seen), picture == Picture::Lit && before != Picture::Lit);
            assert_eq!(looks.picture, picture, "{seen:?} after {before:?}");
        }
    }

    #[test]
    fn a_black_picture_a_line_of_text_and_a_lit_picture_are_told_apart() {
        let _alone = crate::host::software_device_alone();
        let device: ID3D12Device = unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
            let mut device = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("WARP device");
            device.expect("WARP device")
        };
        let whole = [0, 0, 1280, 720];
        let bars = [160, 0, 960, 720];
        let line = RECT { left: 500, top: 600, right: 780, bottom: 616 };
        let dot = RECT { left: 1200, top: 680, right: 1206, bottom: 686 };
        let beside = RECT { left: 0, top: 0, right: 150, bottom: 720 };
        for format in [DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT] {
            for (ground, spot, area, seen) in [
                (0.0, None, whole, BLACK),
                (0.0, Some(dot), whole, Seen { points: 0, texels: 3 }),
                (0.0, Some(line), whole, TEXT),
                (0.0, Some(beside), bars, BLACK),
                (0.01, None, whole, BLACK),
                (0.6, None, whole, MENU),
            ] {
                let looked = look_at(&device, format, ground, spot, area);
                assert_eq!(looked.points, seen.points, "{format:?} {ground} {spot:?}");
                let [found, wanted] = [looked.texels, seen.texels].map(|texels| texels >= SHOWS);
                assert_eq!(found, wanted, "{format:?} {ground} {spot:?}: {} texels", looked.texels);
            }
        }
        let_go();
        assert!(READBACK_BUFFER.lock().unwrap_or_else(|e| e.into_inner()).is_none());
    }

    fn look_at(device: &ID3D12Device, format: DXGI_FORMAT, ground: f32, spot: Option<RECT>, area: [u32; 4]) -> Seen {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 1280,
            Height: 720,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        unsafe {
            let mut made: Option<ID3D12Resource> = None;
            device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_RENDER_TARGET, None, &mut made)
                .expect("a picture");
            let picture = made.expect("a picture");
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() })
                .expect("a view heap");
            let view = views.GetCPUDescriptorHandleForHeapStart();
            device.CreateRenderTargetView(&picture, None, view);
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("a list");
            list.ClearRenderTargetView(view, &[ground, ground, ground, 1.0], None);
            if let Some(spot) = spot {
                list.ClearRenderTargetView(view, &[1.0; 4], Some(&[spot]));
            }
            list.ResourceBarrier(&[crate::host::transition(&picture, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            let look = record(device, &list, &picture, area).expect("a look");
            list.Close().expect("closed");
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue");
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            queue.Signal(&fence, 1).expect("a signal");
            fence.SetEventOnCompletion(1, HANDLE::default()).expect("done");
            device.GetDeviceRemovedReason().expect("the device is still there");
            look.seen().expect("read")
        }
    }
}
