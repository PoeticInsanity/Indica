// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::File;
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use coroq_base::logging::title_log_dir;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::middle_image::this_pc;
use crate::host::vendor_profile::{self, Lever};

#[cfg(test)]
mod tests;

const STOP: &str = "COROQ_LOOKS_STOP_AFTER_LOSS";
const MARK: &str = "picture-looks-lost.txt";
const LATELY: Duration = Duration::from_secs(10);
const REST: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    Pieces,
    Whole,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lost {
    SessionBefore,
    Looking,
}

fn lock<T>(kept: &Mutex<T>) -> MutexGuard<'_, T> {
    kept.lock().unwrap_or_else(|e| e.into_inner())
}

fn stops(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn whole(value: Option<&str>, vendor: u32) -> bool {
    vendor_profile::state(Lever::WholePictureLooks, value, vendor) == Some(true)
}

fn form_of(lost: Option<Lost>, whole: bool) -> Form {
    match (lost, whole) {
        (Some(_), _) => Form::None,
        (None, true) => Form::Whole,
        (None, false) => Form::Pieces,
    }
}

pub(crate) fn form() -> Form {
    static FORM: OnceLock<Form> = OnceLock::new();
    *FORM.get_or_init(|| {
        let value = |name: &str| std::env::var(name).ok();
        let lost = || {
            let before = crate::host::lost_before().then_some(Lost::SessionBefore);
            title_log_dir().filter(|dir| left(dir, this_pc)).map(|_| Lost::Looking).or(before)
        };
        let switch = Lever::WholePictureLooks.switch();
        let lost = if stops(value(STOP).as_deref()) { lost() } else { None };
        let form = form_of(lost, whole(value(switch).as_deref(), vendor_profile::vendor()));
        let how = match form {
            Form::Pieces => format!("a look copies 80 or 48 small pieces of it ({switch}=1: all of it at once)"),
            Form::Whole => format!("a look copies all of it at once ({switch}=0: 80 or 48 small pieces of it)"),
            Form::None => format!(
                "none is taken, the card was lost {} ({STOP}=0: they are taken all the same)",
                match lost {
                    Some(Lost::Looking) => "just after one, with this version and this driver",
                    _ => "in the session before",
                }
            ),
        };
        tracing::info!("looks at the title's picture, by the launch window and by the world curtain: {how}");
        form
    })
}

static TAKEN: Mutex<Option<Instant>> = Mutex::new(None);

fn left(dir: &Path, pc: impl FnOnce() -> &'static str) -> bool {
    let path = dir.join(MARK);
    let Ok(mark) = std::fs::read_to_string(&path) else { return false };
    let same = mark.trim() == pc();
    if !same {
        let _ = std::fs::remove_file(path);
    }
    same
}

fn leave(dir: &Path, pc: &'static str) -> io::Result<()> {
    let mut file = File::create(dir.join(MARK))?;
    writeln!(file, "{pc}")?;
    file.sync_all()
}

pub(crate) fn card_lost() {
    static TOLD: AtomicBool = AtomicBool::new(false);
    if lock(&TAKEN).is_none_or(|at| at.elapsed() >= LATELY) || TOLD.swap(true, Relaxed) {
        return;
    }
    let Some(dir) = title_log_dir() else { return };
    match leave(dir, this_pc()) {
        Ok(()) => tracing::warn!(
            target: "coroq_gpu::host",
            "the card was lost within {} s of a look at the title's picture: the launch window and the world curtain take none \
             until the version or the driver changes ({STOP}=0: they do)",
            LATELY.as_secs()
        ),
        Err(error) => tracing::warn!(
            target: "coroq_gpu::host",
            %error,
            "the card was lost just after a look at the title's picture, and the mark that says so was not written"
        ),
    }
}

pub(crate) struct Kept {
    size: u64,
    buffer: ID3D12Resource,
    made: Instant,
}

pub(crate) struct Taken {
    buffer: ID3D12Resource,
    size: usize,
    pub(crate) starts: Vec<usize>,
}

impl Taken {
    pub(crate) fn read<T>(&self, with: impl FnOnce(&[u8]) -> T) -> Option<T> {
        let mut data = std::ptr::null_mut();
        unsafe {
            self.buffer.Map(0, None, Some(&mut data)).ok()?;
            let read = with(std::slice::from_raw_parts(data.cast::<u8>(), self.size));
            self.buffer.Unmap(0, None);
            Some(read)
        }
    }
}

pub(crate) fn bytes_per_texel(format: DXGI_FORMAT) -> Option<u64> {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_R10G10B10A2_UNORM => Some(4),
        DXGI_FORMAT_R16G16B16A16_FLOAT => Some(8),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Piece {
    offset: u64,
    pitch: u64,
    at: [u32; 2],
    size: [u32; 2],
}

fn pieces(form: Form, picture: [u32; 2], texel: u64, spans: &[[u32; 3]]) -> Vec<Piece> {
    let row = |width: u32, step: u32| (u64::from(width) * texel).next_multiple_of(u64::from(step));
    match form {
        Form::None => Vec::new(),
        Form::Whole => {
            vec![Piece { offset: 0, pitch: row(picture[0], D3D12_TEXTURE_DATA_PITCH_ALIGNMENT), at: [0; 2], size: picture }]
        }
        Form::Pieces => {
            let mut offset = 0;
            let piece = |&[x, y, width]: &[u32; 3]| {
                let pitch = row(width, D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT);
                let piece = Piece { offset, pitch, at: [x, y], size: [width, 1] };
                offset += pitch;
                piece
            };
            spans.iter().map(piece).collect()
        }
    }
}

pub(crate) fn take(
    form: Form,
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    spans: &[[u32; 3]],
    kept: &Mutex<Option<Kept>>,
) -> Option<Taken> {
    let d = unsafe { back.GetDesc() };
    let texel = bytes_per_texel(d.Format)?;
    let pieces = pieces(form, [d.Width as u32, d.Height], texel, spans);
    let last = pieces.last()?;
    let size = last.offset + last.pitch * u64::from(last.size[1]);
    let buffer = {
        let mut kept = lock(kept);
        if kept.as_ref().is_none_or(|kept| kept.size < size) {
            *kept = read_back_buffer(device, size).map(|buffer| Kept { size, buffer, made: Instant::now() });
        }
        kept.as_ref().filter(|kept| form != Form::Whole || kept.made.elapsed() >= REST)?.buffer.clone()
    };
    for piece in &pieces {
        let [width, height] = piece.size;
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(&buffer) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: piece.offset,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: d.Format, Width: width, Height: height, Depth: 1, RowPitch: piece.pitch as u32 },
                },
            },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(back) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        let [left, top] = piece.at;
        let texels = D3D12_BOX { left, top, front: 0, right: left + width, bottom: top + height, back: 1 };
        let texels = (form == Form::Pieces).then_some(&raw const texels);
        unsafe { list.CopyTextureRegion(&to, 0, 0, 0, &from, texels) };
    }
    this_pc();
    *lock(&TAKEN) = Some(Instant::now());
    let start = |&[x, y, _]: &[u32; 3]| u64::from(y) * last.pitch + u64::from(x) * texel;
    let starts = match form {
        Form::Whole => spans.iter().map(|span| start(span) as usize).collect(),
        _ => pieces.iter().map(|piece| piece.offset as usize).collect(),
    };
    Some(Taken { buffer, size: size as usize, starts })
}

fn read_back_buffer(device: &ID3D12Device, size: u64) -> Option<ID3D12Resource> {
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
            .map_err(|e| tracing::warn!(error = %e, size, "no read-back buffer to look at the title's picture"))
            .ok()?;
    }
    let buffer = buffer?;
    crate::memory::host_pools::committed(crate::memory::host_pools::Pool::ReadBack, &heap, &buffer);
    Some(buffer)
}
