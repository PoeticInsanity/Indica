// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::diag::capture::{self, Texels};
use crate::diag::snaps::{self, Writer};
use crate::host::transition;

const LONGEST_ROW: u64 = 16;

struct Setup {
    folder: PathBuf,
    every: Duration,
    most: u64,
    in_a_row: u64,
}

fn setup() -> Option<&'static Setup> {
    static SETUP: OnceLock<Option<Setup>> = OnceLock::new();
    SETUP
        .get_or_init(|| {
            let folder = PathBuf::from(std::env::var_os("COROQ_FG_INPUT_SNAPS")?);
            let number = |name: &str, default: u64| {
                std::env::var(name).ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(default)
            };
            let every = Duration::from_millis(number("COROQ_FG_INPUT_SNAPS_MS", 1000).max(100));
            let most = number("COROQ_FG_INPUT_SNAPS_MAX", 40);
            let in_a_row = number("COROQ_FG_INPUT_SNAPS_ROW", 2).clamp(2, LONGEST_ROW);
            if let Err(e) = std::fs::create_dir_all(&folder) {
                tracing::warn!(error = %e, folder = %folder.display(), "generation snapshots: no folder; none taken");
                return None;
            }
            base();
            tracing::info!(
                folder = %folder.display(),
                every_ms = every.as_millis() as u64,
                most,
                in_a_row,
                "generation snapshots: what DLSS or FSR is given to generate from (picture, motion vectors, depth, camera) beside \
                 what it makes, some in a row each time, from the world's first frame (COROQ_FG_INPUT_SNAPS, and _MS, _MAX and _ROW)"
            );
            Some(Setup { folder, every, most, in_a_row })
        })
        .as_ref()
}

fn base() -> Instant {
    static BASE: OnceLock<Instant> = OnceLock::new();
    *BASE.get_or_init(Instant::now)
}

static LAST: AtomicU64 = AtomicU64::new(0);
static TAKEN: AtomicU64 = AtomicU64::new(0);
static FLYING: AtomicU64 = AtomicU64::new(0);

pub(crate) fn due() -> bool {
    let Some(setup) = setup() else { return false };
    let taken = TAKEN.load(Relaxed);
    if !capture::scene_shown() || taken >= setup.most || FLYING.load(Relaxed) >= 2 * setup.in_a_row {
        return false;
    }
    let last = LAST.load(Relaxed);
    !taken.is_multiple_of(setup.in_a_row)
        || last == 0
        || (base().elapsed().as_nanos() as u64).saturating_sub(last) >= setup.every.as_nanos() as u64
}

struct Part {
    name: &'static str,
    buffer: ID3D12Resource,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
}

impl Part {
    fn rows(&self) -> Option<Vec<u8>> {
        let f = self.footprint.Footprint;
        let mut data = std::ptr::null_mut();
        unsafe {
            self.buffer.Map(0, None, Some(&mut data)).ok()?;
            let rows = std::slice::from_raw_parts(data.cast::<u8>(), f.RowPitch as usize * f.Height as usize).to_vec();
            self.buffer.Unmap(0, None);
            Some(rows)
        }
    }

    fn written(&self) -> Option<(&'static str, Vec<u8>)> {
        let f = self.footprint.Footprint;
        let texels = match f.Format {
            DXGI_FORMAT_R8G8B8A8_TYPELESS | DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => Some(Texels::Rgba8),
            DXGI_FORMAT_B8G8R8A8_TYPELESS | DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => Some(Texels::Bgra8),
            other => capture::pq_white(other).map(|white| Texels::Pq10 { white }),
        };
        let rows = self.rows()?;
        Some(match texels {
            Some(texels) => ("png", capture::half_png(f.Width, f.Height, f.RowPitch as usize, texels, &rows)),
            None => ("raw", rows),
        })
    }
}

pub(crate) struct Taken {
    parts: Vec<Part>,
    facts: String,
    at: Duration,
}

pub(crate) type Given<'a> = (&'static str, &'a ID3D12Resource, D3D12_RESOURCE_STATES);

pub(crate) fn record(device: &ID3D12Device, list: &ID3D12GraphicsCommandList, given: &[Given], facts: String) -> Option<Taken> {
    let made: Option<Vec<_>> =
        given.iter().map(|&(_, from, _)| snaps::read_back_buffer(device, &unsafe { from.GetDesc() })).collect();
    let mut parts = Vec::with_capacity(given.len());
    for (&(name, from, rest), (buffer, footprint)) in given.iter().zip(made?) {
        let moved = (rest.0 & D3D12_RESOURCE_STATE_COPY_SOURCE.0) == 0;
        unsafe {
            if moved {
                list.ResourceBarrier(&[transition(from, rest, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            }
            snaps::record_copy(list, from, &buffer, footprint);
            if moved {
                list.ResourceBarrier(&[transition(from, D3D12_RESOURCE_STATE_COPY_SOURCE, rest)]);
            }
        }
        parts.push(Part { name, buffer, footprint });
    }
    let at = base().elapsed();
    LAST.store((at.as_nanos() as u64).max(1), Relaxed);
    TAKEN.fetch_add(1, Relaxed);
    FLYING.fetch_add(1, Relaxed);
    Some(Taken { parts, facts, at })
}

pub(crate) fn sent(host: &crate::host::Host, taken: Taken) {
    let Some(writer) = writer() else { return not_sent(taken) };
    let value = writer.sent.fetch_add(1, Relaxed) + 1;
    if host.signal_graphics(&writer.fence, value).is_err() {
        return not_sent(taken);
    }
    let _ = writer.send.lock().unwrap_or_else(|e| e.into_inner()).send((taken, value));
}

pub(crate) fn not_sent(taken: Taken) {
    drop(taken);
    FLYING.fetch_sub(1, Relaxed);
}

fn writer() -> Option<&'static Writer<(Taken, u64)>> {
    static WRITER: OnceLock<Option<Writer<(Taken, u64)>>> = OnceLock::new();
    WRITER
        .get_or_init(|| Writer::start("coroq-generation-snaps", &setup()?.folder, write))
        .as_ref()
}

pub(crate) fn save(taken: &Taken, n: u64, folder: &std::path::Path) -> String {
    let name = format!("gen-{n:03}-{}", taken.at.as_millis());
    let mut line = format!("{name} {:.3}", taken.at.as_secs_f64());
    for part in &taken.parts {
        let f = part.footprint.Footprint;
        if let Some((kind, bytes)) = part.written()
            && std::fs::write(folder.join(format!("{name}-{}.{kind}", part.name)), bytes).is_ok()
        {
            let _ = write!(line, " {}={}x{},{},{}", part.name, f.Width, f.Height, f.Format.0, f.RowPitch);
        }
    }
    line + " " + &taken.facts
}

fn write(receive: Receiver<(Taken, u64)>, fence: ID3D12Fence, folder: PathBuf) {
    let mut list = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("generations.txt")).ok();
    let mut n = 0u64;
    for (taken, value) in receive {
        if !snaps::passed(&fence, value) {
            tracing::warn!("generation snapshots: a copy not run after 30 s; not saved");
            std::mem::forget(taken);
            FLYING.fetch_sub(1, Relaxed);
            continue;
        }
        n += 1;
        let line = save(&taken, n, &folder);
        if let Some(list) = list.as_mut() {
            let _ = writeln!(list, "{line}");
        }
        not_sent(taken);
    }
}
