// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::run::{Event, Run};
use super::shots::put;
use crate::host::transition;
use crate::presentation::display::Layout;

const CELL: u32 = 8;
const SLOTS: usize = 12;
const LEVEL: u8 = 5;
const TOGETHER: u8 = 3;
const MANY: f32 = 5.0;
const WORST: usize = 12;
const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

static LOOKING: AtomicBool = AtomicBool::new(false);

pub(crate) fn due() -> bool {
    LOOKING.load(Ordering::Relaxed)
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_BENCH_FLICKER").is_ok_and(|v| v.trim() == "1"))
}

struct Pictures {
    small: ID3D12Resource,
    read: ID3D12Resource,
    bytes: usize,
    size: [u32; 2],
    busy: AtomicU32,
}

unsafe impl Send for Pictures {}
unsafe impl Sync for Pictures {}

fn pitch(width: u32) -> u32 {
    (4 * width).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT)
}

impl Pictures {
    fn new(device: &ID3D12Device, own: [u32; 2]) -> Option<Pictures> {
        let size = own.map(|side| side.div_ceil(CELL));
        let bytes = (pitch(size[0]) * size[1]).next_multiple_of(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT) as usize;
        let desc = |dimension, width, height, format, layout, flags| D3D12_RESOURCE_DESC {
            Dimension: dimension,
            Width: width,
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: layout,
            Flags: flags,
            ..Default::default()
        };
        let make = |kind, desc: &D3D12_RESOURCE_DESC, state| {
            let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
            let mut made: Option<ID3D12Resource> = None;
            if let Err(e) = unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) } {
                tracing::warn!(error = %e, "benchmark flicker: no memory for the small pictures; not measured");
            }
            let made = made?;
            crate::memory::host_pools::committed(crate::memory::host_pools::Pool::Diagnostics, &heap, &made);
            Some(made)
        };
        let texture = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
        let target = desc(texture, size[0].into(), size[1], FORMAT, D3D12_TEXTURE_LAYOUT_UNKNOWN, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
        let row_major = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
        let buffer = desc(D3D12_RESOURCE_DIMENSION_BUFFER, (bytes * SLOTS) as u64, 1, DXGI_FORMAT_UNKNOWN, row_major, D3D12_RESOURCE_FLAG_NONE);
        Some(Pictures {
            small: make(D3D12_HEAP_TYPE_DEFAULT, &target, D3D12_RESOURCE_STATE_COPY_SOURCE)?,
            read: make(D3D12_HEAP_TYPE_READBACK, &buffer, D3D12_RESOURCE_STATE_COPY_DEST)?,
            bytes,
            size,
            busy: AtomicU32::new(0),
        })
    }

    fn take(&self) -> Option<usize> {
        let free = (!self.busy.load(Ordering::Acquire)).trailing_zeros() as usize;
        (free < SLOTS).then(|| {
            self.busy.fetch_or(1 << free, Ordering::AcqRel);
            free
        })
    }

    fn give_back(&self, slot: usize) {
        self.busy.fetch_and(!(1 << slot), Ordering::AcqRel);
    }

    fn footprint(&self, slot: usize) -> D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
        let [width, height] = self.size;
        let row = D3D12_SUBRESOURCE_FOOTPRINT { Format: FORMAT, Width: width, Height: height, Depth: 1, RowPitch: pitch(width) };
        D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: (slot * self.bytes) as u64, Footprint: row }
    }

    fn copy(&self, list: &ID3D12GraphicsCommandList, slot: usize) {
        unsafe {
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&self.read),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: self.footprint(slot) },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&self.small),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        }
    }

    fn cells(&self, slot: usize) -> Option<Vec<u8>> {
        let [width, height] = self.size.map(|side| side as usize);
        let pitch = pitch(self.size[0]) as usize;
        let mut data = std::ptr::null_mut();
        unsafe { self.read.Map(0, None, Some(&mut data)) }.ok()?;
        let rows = unsafe { std::slice::from_raw_parts(data.cast::<u8>().add(slot * self.bytes), pitch * height) };
        let cells = rows.chunks_exact(pitch).flat_map(|row| row[..4 * width].chunks_exact(4).map(brightness)).collect();
        unsafe { self.read.Unmap(0, None) };
        Some(cells)
    }
}

fn brightness(p: &[u8]) -> u8 {
    ((u32::from(p[0]) * 54 + u32::from(p[1]) * 183 + u32::from(p[2]) * 19 + 128) >> 8) as u8
}

pub(crate) struct Picture {
    pictures: std::sync::Arc<Pictures>,
    slot: usize,
    present: u64,
    ns: i64,
}

pub(crate) fn record(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    shown: &ID3D12Resource,
    viewed: DXGI_FORMAT,
    own: [u32; 2],
    present: u64,
) -> Option<Picture> {
    static PICTURES: Mutex<Option<(std::sync::Arc<Pictures>, [u32; 2])>> = Mutex::new(None);
    let pictures = {
        let mut kept = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
        if kept.as_ref().is_none_or(|(_, size)| *size != own) {
            match Pictures::new(&host.device, own) {
                Some(made) => *kept = Some((std::sync::Arc::new(made), own)),
                None => LOOKING.store(false, Ordering::Relaxed),
            }
        }
        kept.as_ref().filter(|(_, size)| *size == own)?.0.clone()
    };
    let slot = pictures.take()?;
    let small = &pictures.small;
    unsafe { list.ResourceBarrier(&[transition(small, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET)]) };
    crate::presentation::planes::record(host, list, small, &Layout::whole(pictures.size), FORMAT, shown, viewed, false);
    unsafe { list.ResourceBarrier(&[transition(small, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE)]) };
    pictures.copy(list, slot);
    Some(Picture { pictures, slot, present, ns: super::now_ns() })
}

enum Said {
    Shown(Picture, u64),
    Part { zone: usize, name: &'static str, ns: i64 },
    Over { ns: i64 },
}

fn reader() -> Option<&'static Mutex<Sender<Said>>> {
    static READER: OnceLock<Option<Mutex<Sender<Said>>>> = OnceLock::new();
    READER
        .get_or_init(|| {
            let (send, receive) = std::sync::mpsc::channel();
            let started = std::thread::Builder::new().name("coroq-bench-flicker".into()).spawn(move || read(&receive));
            started.map_err(|e| tracing::warn!(error = %e, "benchmark flicker: no thread; not measured")).ok()?;
            Some(Mutex::new(send))
        })
        .as_ref()
}

fn say(said: Said) {
    if let Some(reader) = reader() {
        let _ = reader.lock().unwrap_or_else(|e| e.into_inner()).send(said);
    }
}

pub(crate) fn sent(picture: Picture) {
    say(Said::Shown(picture, crate::host::started()));
}

pub(super) fn event(run: &Run, e: &Event) {
    if !on() || run.warmup_pass {
        return;
    }
    let part = |name| say(Said::Part { zone: run.zone, name, ns: e.ns });
    match (e.kind.as_str(), e.name.as_str()) {
        ("phase", "warmup") => {
            part("before the flight, camera still");
            LOOKING.store(true, Ordering::Relaxed);
        }
        ("phase", "flight") => part("first half of the flight"),
        ("checkpoint", "half") => part("second half of the flight"),
        ("finish", _) | ("error", _) => {
            LOOKING.store(false, Ordering::Relaxed);
            say(Said::Over { ns: e.ns });
        }
        _ => {}
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Seen {
    ns: i64,
    present: u64,
    share: f32,
}

#[derive(Default)]
struct Follow {
    last: Vec<(i64, u64, Vec<u8>)>,
    seen: Vec<Seen>,
    worst: Vec<(Seen, Vec<u8>)>,
    parts: Vec<(usize, &'static str, i64)>,
}

#[derive(Default)]
struct Flight {
    told: Vec<String>,
    rows: String,
    pictures: Vec<(String, Vec<u8>)>,
}

impl Follow {
    fn picture(&mut self, ns: i64, present: u64, cells: Vec<u8>, width: usize) {
        if self.last.last().is_some_and(|(_, _, c)| c.len() != cells.len()) {
            self.worst.clear();
            self.last.clear();
        }
        if self.last.last().is_some_and(|(_, before, _)| before + 1 != present) {
            self.last.clear();
        }
        self.last.push((ns, present, cells));
        if let [before, now, after] = self.last.as_slice() {
            let alone = changed_alone(&before.2, &now.2, &after.2, width);
            let seen = Seen { ns: now.0, present: now.1, share: 1000.0 * alone as f32 / now.2.len().max(1) as f32 };
            self.seen.push(seen);
            if seen.share >= MANY {
                self.worst.push((seen, beside([&before.2, &now.2, &after.2], width)));
                self.worst.sort_by(|a, b| b.0.share.total_cmp(&a.0.share));
                self.worst.truncate(WORST);
            }
            self.last.remove(0);
        }
    }

    fn over(&mut self, ns: i64) -> Flight {
        let mut flight = Flight::default();
        let ends = self.parts.iter().skip(1).map(|p| p.2).chain([ns]);
        for (part, (&(zone, name, start), end)) in self.parts.iter().zip(ends).enumerate() {
            let inside = |s: &Seen| (start..end).contains(&s.ns);
            let seconds = |s: &Seen| (s.ns - start) as f64 / 1e9;
            let seen: Vec<Seen> = self.seen.iter().copied().filter(inside).collect();
            flight.told.push(format!("zone {zone}, {name}: {}", told(&seen, start)));
            flight.rows.extend(seen.iter().map(|s| format!("{zone},{part},{:.3},{},{:.2}\n", seconds(s), s.present, s.share)));
            let worst = self.worst.iter().filter(|w| inside(&w.0));
            flight.pictures.extend(worst.map(|(s, raw)| (format!("zone{zone}-{part}-{}.png", s.present), raw.clone())));
        }
        *self = Follow::default();
        flight
    }
}

fn beside(pictures: [&[u8]; 3], width: usize) -> Vec<u8> {
    let rows = pictures[0].len() / width;
    let row = |y: usize| pictures.iter().flat_map(move |p| p[y * width..][..width].iter().flat_map(|&v| [v; 3]));
    (0..rows).flat_map(|y| std::iter::once(0).chain(row(y))).collect()
}

fn write(folder: &Path, rows: &str, pictures: &[(String, Vec<u8>)], width: usize) -> std::io::Result<()> {
    for (name, raw) in pictures {
        let height = raw.len() / (9 * width + 1);
        put(&folder.join("flicker"), name, &crate::diag::capture::png(3 * width as u32, height as u32, raw))?;
    }
    put(folder, "flicker.csv", ["zone,part,seconds,present,per_mille\n", rows].concat().as_bytes())
}

fn told(seen: &[Seen], start: i64) -> String {
    if seen.is_empty() {
        return "no pictures in a row".to_owned();
    }
    let mut shares: Vec<f32> = seen.iter().map(|s| s.share).collect();
    shares.sort_by(f32::total_cmp);
    let at = |part: f64| shares[((part * shares.len() as f64).ceil() as usize).clamp(1, shares.len()) - 1];
    let most = seen.iter().max_by(|a, b| a.share.total_cmp(&b.share)).map_or((0, 0.0), |s| (s.present, (s.ns - start) as f64 / 1e9));
    let many: Vec<&Seen> = seen.iter().filter(|s| s.share >= MANY).collect();
    let first: Vec<String> = many.iter().take(8).map(|s| format!("{:.2} s ({:.0})", (s.ns - start) as f64 / 1e9, s.share)).collect();
    format!(
        "{} rendered pictures; the part of a picture that changes for that picture alone: {:.2} per mille at the median, {:.2} at the \
         99th percentile, {:.1} at most (present {}, {:.2} s); {} pictures at {MANY:.0} or more{}{}",
        seen.len(),
        at(0.5),
        at(0.99),
        shares[shares.len() - 1],
        most.0,
        most.1,
        many.len(),
        if many.is_empty() { "" } else { ": " },
        first.join(", ")
    )
}

fn changed_alone(before: &[u8], now: &[u8], after: &[u8], width: usize) -> usize {
    let height = now.len() / width.max(1);
    let wide = |of: fn(u8, u8) -> u8| -> Vec<u8> {
        let both: Vec<u8> = before.iter().zip(after).map(|(&a, &b)| of(a, b)).collect();
        spread(&both, width, height, of)
    };
    let (low, high) = (wide(u8::min), wide(u8::max));
    let sides: [Vec<u8>; 2] = [
        now.iter().zip(&high).map(|(&n, &h)| u8::from(n >= h.saturating_add(LEVEL) && n > h)).collect(),
        now.iter().zip(&low).map(|(&n, &l)| u8::from(n.saturating_add(LEVEL) <= l)).collect(),
    ];
    sides
        .iter()
        .map(|side| {
            let near = |x: usize, y: usize| -> u8 {
                (y.saturating_sub(1)..(y + 2).min(height)).flat_map(|y| &side[y * width + x.saturating_sub(1)..y * width + (x + 2).min(width)]).sum()
            };
            (0..side.len()).filter(|&i| side[i] == 1 && near(i % width, i / width) >= TOGETHER).count()
        })
        .sum()
}

fn spread(cells: &[u8], width: usize, height: usize, of: fn(u8, u8) -> u8) -> Vec<u8> {
    let mut across = cells.to_vec();
    for (row, out) in cells.chunks_exact(width).zip(across.chunks_exact_mut(width)) {
        for (o, pair) in out.iter_mut().zip(row.windows(2)) {
            *o = of(*o, pair[1]);
        }
        for (o, pair) in out[1..].iter_mut().zip(row.windows(2)) {
            *o = of(*o, pair[0]);
        }
    }
    let mut both = across.clone();
    for y in 0..height {
        for beside in [y.wrapping_sub(1), y + 1] {
            if beside < height {
                for x in 0..width {
                    both[y * width + x] = of(both[y * width + x], across[beside * width + x]);
                }
            }
        }
    }
    both
}

fn read(receive: &Receiver<Said>) {
    {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    }
    let mut follow = Follow::default();
    let (mut took, mut read) = (Duration::ZERO, 0u32);
    let (mut rows, mut width) = (String::new(), 1);
    for said in receive {
        match said {
            Said::Part { zone, name, ns } => follow.parts.push((zone, name, ns)),
            Said::Over { ns } => {
                let flight = follow.over(ns);
                for line in &flight.told {
                    tracing::info!("benchmark flicker: {line}");
                }
                rows += &flight.rows;
                if !flight.rows.is_empty()
                    && let Some(run) = super::run_dir()
                    && let Err(e) = write(&run.join("shots"), &rows, &flight.pictures, width)
                {
                    tracing::warn!(error = %e, "benchmark flicker: not written to the run's folder");
                }
                tracing::debug!(read, "benchmark flicker: {:.3} ms a picture on its thread", took.as_secs_f64() * 1e3 / f64::from(read.max(1)));
            }
            Said::Shown(picture, batch) => {
                let until = Instant::now() + Duration::from_secs(10);
                while crate::host::finished() < batch && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(1));
                }
                if crate::host::finished() < batch {
                    std::mem::forget(picture);
                    continue;
                }
                let began = Instant::now();
                let cells = picture.pictures.cells(picture.slot);
                picture.pictures.give_back(picture.slot);
                if let Some(cells) = cells {
                    width = picture.pictures.size[0] as usize;
                    follow.picture(picture.ns, picture.present, cells, width);
                }
                (took, read) = (took + began.elapsed(), read + 1);
            }
        }
    }
}
