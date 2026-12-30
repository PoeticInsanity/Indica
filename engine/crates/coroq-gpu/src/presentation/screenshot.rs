// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::overlay::bench::jpeg::{self, Layout};

static ASKED: AtomicBool = AtomicBool::new(false);

pub fn request(by: &str) {
    if !ASKED.swap(true, Relaxed) {
        tracing::info!(by, "screenshot: asked for; the next picture shown is saved");
    }
}

type Waiter = Sender<String>;

static WAITER: Mutex<Option<(u64, Waiter)>> = Mutex::new(None);
static WAITS: AtomicU64 = AtomicU64::new(0);
static PRESENTER: AtomicU32 = AtomicU32::new(0);

const SHOWN_WITHIN: Duration = Duration::from_secs(2);
const SAVED_WITHIN: Duration = Duration::from_secs(15);

fn thread_now() -> u32 {
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotWaited {
    Later(&'static str),
    Failed(&'static str),
}

pub fn take_and_wait(by: &str) -> Result<String, NotWaited> {
    if thread_now() == PRESENTER.load(Relaxed) {
        request(by);
        return Err(NotWaited::Later("asked on the presenting thread"));
    }
    let (id, receive) = {
        let mut waiter = WAITER.lock().unwrap_or_else(|e| e.into_inner());
        if waiter.is_some() {
            return Err(NotWaited::Failed("another screenshot is waited for"));
        }
        let id = WAITS.fetch_add(1, Relaxed);
        let (send, receive) = std::sync::mpsc::channel();
        *waiter = Some((id, send));
        (id, receive)
    };
    request(by);
    let given = match receive.recv_timeout(SHOWN_WITHIN) {
        Err(RecvTimeoutError::Timeout) => {
            let mut waiter = WAITER.lock().unwrap_or_else(|e| e.into_inner());
            if waiter.as_ref().is_some_and(|(waiting, _)| *waiting == id) {
                *waiter = None;
                return Err(NotWaited::Later("no picture shown within two seconds"));
            }
            drop(waiter);
            receive.recv_timeout(SAVED_WITHIN)
        }
        given => given,
    };
    match given {
        Ok(name) => Ok(name),
        Err(RecvTimeoutError::Timeout) => Err(NotWaited::Failed("not saved within the time given")),
        Err(RecvTimeoutError::Disconnected) => Err(NotWaited::Failed("not saved")),
    }
}

pub fn folder() -> Option<&'static Path> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER
        .get_or_init(|| {
            if let Some(asked) = std::env::var_os("COROQ_SCREENSHOTS").filter(|v| !v.to_string_lossy().trim().is_empty()) {
                return Some(PathBuf::from(asked));
            }
            pictures().map(|p| p.join("Indica"))
        })
        .as_deref()
}

fn beside_the_logs() -> Option<PathBuf> {
    if std::env::var_os("COROQ_SCREENSHOTS_KEPT").is_some_and(|v| v == "0") {
        return None;
    }
    let named = std::env::var_os("COROQ_LOG_DIR")
        .filter(|named| !named.is_empty())
        .map(PathBuf::from);
    let appdata = std::env::var_os("APPDATA")
        .filter(|base| !base.is_empty())
        .map(PathBuf::from);
    beside_logs(named.as_deref(), appdata.as_deref())
}

fn beside_logs(log_dir: Option<&Path>, appdata: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = log_dir {
        return Some(dir.join("screenshots"));
    }
    appdata.map(fallback_under)
}

fn fallback_under(appdata: &Path) -> PathBuf {
    appdata.join("Indica").join("screenshots")
}

fn pictures() -> Option<PathBuf> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::w;
    let mut buffer = [0u16; 1024];
    let mut bytes = (buffer.len() * 2) as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders"),
            w!("My Pictures"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    let shell = read.is_ok().then(|| {
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        PathBuf::from(String::from_utf16_lossy(&buffer[..len]))
    });
    shell
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Pictures")))
}

pub(crate) fn due() -> bool {
    PRESENTER.store(thread_now(), Relaxed);
    asked()
}

pub(crate) fn asked() -> bool {
    ASKED.load(Relaxed)
}

fn layout_of(format: DXGI_FORMAT) -> Option<Layout> {
    Some(match format {
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => Layout::Rgba8,
        DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => Layout::Bgra8,
        DXGI_FORMAT_R10G10B10A2_UNORM => Layout::Rgb10a2,
        DXGI_FORMAT_R16G16B16A16_FLOAT => Layout::Rgba16f,
        _ => return None,
    })
}

fn pitch_for(width: u32, layout: Layout) -> u32 {
    (width * layout.bytes() as u32).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT)
}

pub(crate) struct Shot {
    buffer: ID3D12Resource,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    layout: Layout,
    pq_white: Option<f32>,
    waiter: Option<Waiter>,
}

fn readback(device: &ID3D12Device, bytes: u64) -> Option<ID3D12Resource> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    if let Err(e) = unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut made) } {
        tracing::warn!(error = %e, bytes, "screenshot: no read-back buffer; not taken");
        return None;
    }
    let buffer = made?;
    crate::memory::host_pools::committed(crate::memory::host_pools::Pool::ReadBack, &heap, &buffer);
    Some(buffer)
}

pub(crate) fn record(device: &ID3D12Device, list: &ID3D12GraphicsCommandList, back: &ID3D12Resource, picture: [u32; 4]) -> Option<Shot> {
    ASKED.store(false, Relaxed);
    let waiter = WAITER.lock().unwrap_or_else(|e| e.into_inner()).take().map(|(_, send)| send);
    if waiter.is_some() {
        ASKED.store(false, Relaxed);
    }
    let desc = unsafe { back.GetDesc() };
    let Some(layout) = layout_of(desc.Format) else {
        tracing::warn!(format = desc.Format.0, "screenshot: the output's format is not read; not taken");
        return None;
    };
    let (bw, bh) = (desc.Width as u32, desc.Height);
    let left = picture[0].min(bw.saturating_sub(1));
    let top = picture[1].min(bh.saturating_sub(1));
    let width = picture[2].clamp(1, bw - left);
    let height = picture[3].clamp(1, bh - top);
    let buffer = readback(device, u64::from(pitch_for(width, layout)) * u64::from(height))?;
    let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
        Offset: 0,
        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: desc.Format, Width: width, Height: height, Depth: 1, RowPitch: pitch_for(width, layout) },
    };
    unsafe {
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&buffer),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(back),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        let area = D3D12_BOX { left, top, front: 0, right: left + width, bottom: top + height, back: 1 };
        list.CopyTextureRegion(&to, 0, 0, 0, &from, Some(&area));
    }
    Some(Shot { buffer, footprint, layout, pq_white: crate::diag::capture::pq_white(desc.Format), waiter })
}

pub(crate) fn sent(host: &crate::host::Host, shot: Shot) {
    let Some(writer) = writer() else { return };
    let value = writer.signalled.fetch_add(1, Relaxed) + 1;
    if let Err(e) = host.signal_own(&writer.fence, value) {
        tracing::warn!(error = %e, "screenshot: our fence not signalled; not taken");
        return;
    }
    let _ = writer.send.lock().unwrap_or_else(|e| e.into_inner()).send((shot, value));
}

struct Writer {
    fence: ID3D12Fence,
    signalled: AtomicU64,
    send: Mutex<Sender<(Shot, u64)>>,
}

fn writer() -> Option<&'static Writer> {
    static WRITER: OnceLock<Option<Writer>> = OnceLock::new();
    WRITER
        .get_or_init(|| {
            let host = crate::host::host()?;
            let fence: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.ok()?;
            let (send, receive) = std::sync::mpsc::channel();
            let waited = fence.clone();
            let spawned = std::thread::Builder::new().name("coroq-screenshots".into()).spawn(move || write(&receive, &waited));
            if let Err(e) = spawned {
                tracing::warn!(error = %e, "screenshot: no thread to write them; none taken");
                return None;
            }
            Some(Writer { fence, signalled: AtomicU64::new(0), send: Mutex::new(send) })
        })
        .as_ref()
}

fn write(receive: &Receiver<(Shot, u64)>, fence: &ID3D12Fence) {
    for (shot, value) in receive {
        let until = Instant::now() + Duration::from_secs(10);
        while unsafe { fence.GetCompletedValue() } < value && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        if unsafe { fence.GetCompletedValue() } < value {
            tracing::warn!("screenshot: the card did not copy the picture within 10 s; not taken");
            continue;
        }
        let f = shot.footprint.Footprint;
        let mut data = std::ptr::null_mut();
        let picture = unsafe {
            if shot.buffer.Map(0, None, Some(&mut data)).is_ok() {
                let rows = std::slice::from_raw_parts(data.cast::<u8>(), f.RowPitch as usize * f.Height as usize);
                let picture = match (shot.layout, shot.pq_white) {
                    (Layout::Rgb10a2, Some(white)) => {
                        let tone = crate::presentation::hdr::PhotoTone::new(white);
                        let code = |texel: u32, shift: u32| ((texel >> shift) & 0x3ff) as u16;
                        crate::diag::capture::pq_rows_to_rgba8_with(f.Width, f.Height, f.RowPitch as usize, rows, |texel| {
                            tone.sdr([code(texel, 0), code(texel, 10), code(texel, 20)])
                        })
                        .and_then(|rgba| jpeg::rgb(Layout::Rgba8, f.Width, f.Height, 4 * f.Width as usize, &rgba))
                    }
                    (layout, _) => jpeg::rgb(layout, f.Width, f.Height, f.RowPitch as usize, rows),
                };
                shot.buffer.Unmap(0, None);
                picture
            } else {
                None
            }
        };
        let Some(picture) = picture else {
            tracing::warn!("screenshot: the picture not read back; not taken");
            continue;
        };
        let Some(folder) = folder() else {
            tracing::warn!("screenshot: no folder (COROQ_SCREENSHOTS, Pictures); not taken");
            continue;
        };
        let bytes = crate::diag::capture::png(picture.width, picture.height, &filtered(&picture));
        match keep(folder, beside_the_logs().as_deref(), &stamp(), &bytes) {
            Ok((folder, name)) => {
                tracing::info!(
                    file = %folder.join(&name).display(),
                    width = picture.width,
                    height = picture.height,
                    kb = bytes.len() / 1024,
                    "screenshot: saved"
                );
                if let Some(waiter) = shot.waiter {
                    let _ = waiter.send(name.trim_end_matches(".png").to_owned());
                }
            }
            Err(e) => tracing::warn!(error = %e, folder = %folder.display(), "screenshot: not written"),
        }
    }
}

fn filtered(picture: &jpeg::Rgb) -> Vec<u8> {
    let row = picture.width as usize * 3;
    let mut raw = Vec::with_capacity((row + 1) * picture.height as usize);
    for line in picture.data.chunks_exact(row.max(1)) {
        raw.push(0);
        raw.extend_from_slice(line);
    }
    raw
}

fn free_name(folder: &Path, stamp: &str) -> String {
    let first = format!("Indica {stamp}.png");
    if !folder.join(&first).exists() {
        return first;
    }
    (2..100).map(|n| format!("Indica {stamp} ({n}).png")).find(|name| !folder.join(name).exists()).unwrap_or(first)
}

fn keep<'a>(folder: &'a Path, otherwise: Option<&'a Path>, stamp: &str, bytes: &[u8]) -> std::io::Result<(&'a Path, String)> {
    let name = free_name(folder, stamp);
    let refused = match put(folder, &name, bytes) {
        Ok(()) => return Ok((folder, name)),
        Err(e) => e,
    };
    let Some(other) = otherwise.filter(|other| *other != folder) else {
        return Err(refused);
    };
    tracing::warn!(
        error = %refused,
        folder = %folder.display(),
        "screenshot: this folder cannot be written; kept beside the logs (COROQ_SCREENSHOTS_KEPT=0: not kept)"
    );
    let name = free_name(other, stamp);
    put(other, &name, bytes).map(|()| (other, name))
}

fn put(folder: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let part = folder.join(format!("{name}.part"));
    std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, folder.join(name))).inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })
}

fn stamp() -> String {
    let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_kept_beside_the_logs_when_its_folder_refuses_it() {
        let home = std::env::temp_dir().join(format!("coroq-screenshot-{}", std::process::id()));
        let (closed, other) = (home.join("Pictures"), home.join("screenshots"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(&closed, "a file stands where the folder should be").unwrap();
        let inside = closed.join("Indica");
        assert!(keep(&inside, None, "2026-12-24 03.00.00", b"png").is_err());
        for expected in ["Indica 2026-12-24 03.00.00.png", "Indica 2026-12-24 03.00.00 (2).png"] {
            let (folder, name) = keep(&inside, Some(&other), "2026-12-24 03.00.00", b"png").unwrap();
            assert_eq!((folder, name.as_str()), (other.as_path(), expected));
            assert_eq!(std::fs::read(other.join(expected)).unwrap(), b"png");
        }
        let open = home.join("open");
        let (folder, name) = keep(&open, Some(&other), "2026-12-24 03.00.00", b"png").unwrap();
        assert_eq!((folder, name.as_str()), (open.as_path(), "Indica 2026-12-24 03.00.00.png"));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn png_rows_start_with_their_filter_byte() {
        let picture = jpeg::Rgb { width: 2, height: 2, data: vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] };
        assert_eq!(filtered(&picture), vec![0, 1, 2, 3, 4, 5, 6, 0, 7, 8, 9, 10, 11, 12]);
    }

    #[test]
    fn screenshots_go_under_indica_and_never_touch_legacy_folders() {
        let home = std::env::temp_dir().join(format!("indica-screenshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for legacy in ["Coroq", "Kelvaroq", "VODKA"] {
            let dir = home.join(legacy).join("screenshots");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("Indica old.png"), b"legacy").unwrap();
        }
        let fallback = fallback_under(&home);
        assert_eq!(fallback, home.join("Indica").join("screenshots"));
        let (folder, name) = keep(&fallback, Some(&fallback), "2026-12-24 03.00.00", b"png").unwrap();
        assert_eq!((folder, name.as_str()), (fallback.as_path(), "Indica 2026-12-24 03.00.00.png"));
        assert_eq!(std::fs::read(fallback.join(&name)).unwrap(), b"png");
        for legacy in ["Coroq", "Kelvaroq", "VODKA"] {
            let dir = home.join(legacy).join("screenshots");
            assert_eq!(std::fs::read(dir.join("Indica old.png")).unwrap(), b"legacy");
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "{legacy} gained a screenshot");
        }
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn screenshots_beside_logs_use_the_log_folder_without_doubling_indica() {
        let root = std::env::temp_dir().join(format!("indica-screenshot-logs-{}", std::process::id()));
        let logs = root.join("Indica");
        assert_eq!(beside_logs(Some(&logs), Some(&root)), Some(logs.join("screenshots")));
        assert_eq!(beside_logs(Some(&logs), None), Some(logs.join("screenshots")));
        assert_eq!(beside_logs(None, Some(&root)), Some(root.join("Indica").join("screenshots")));
        assert_eq!(beside_logs(None, None), None);
        assert!(!logs.join("screenshots").ends_with("Indica/Indica/screenshots"));
    }
}
