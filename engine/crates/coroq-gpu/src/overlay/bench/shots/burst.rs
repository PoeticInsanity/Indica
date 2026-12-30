// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;

use super::{Area, CHECKPOINTS, Wanted, make_buffer, put};
use crate::overlay::bench::{jpeg, now_ns};

const FEWEST: usize = 3;
const MOST: usize = 32;
const MOST_BYTES: u64 = 512 << 20;
const HANDS: usize = 4;

pub(super) fn asked() -> usize {
    static ASKED: OnceLock<usize> = OnceLock::new();
    *ASKED.get_or_init(|| asked_of(std::env::var("COROQ_BENCH_SHOTS_BURST").ok().as_deref()))
}

pub(super) fn generated_too() -> bool {
    static TOO: OnceLock<bool> = OnceLock::new();
    *TOO.get_or_init(|| std::env::var("COROQ_BENCH_SHOTS_GENERATED").is_ok_and(|v| v.trim() == "1"))
}

fn asked_of(value: Option<&str>) -> usize {
    match value.map(str::trim) {
        None | Some("" | "0") => 0,
        Some(value) => match value.parse::<usize>() {
            Ok(n) if (FEWEST..=MOST).contains(&n) => n,
            _ => {
                tracing::warn!(value, "benchmark burst: COROQ_BENCH_SHOTS_BURST takes 0 or {FEWEST} to {MOST}; no burst");
                0
            }
        },
    }
}

fn stride_of(picture: u64) -> u64 {
    picture.next_multiple_of(u64::from(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT))
}

fn that_fit(asked: usize, stride: u64) -> usize {
    asked.min(usize::try_from(MOST_BYTES / stride.max(1)).unwrap_or(usize::MAX))
}

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct Reel {
    buffer: ID3D12Resource,
    bytes: u64,
}

struct Film {
    reel: Reel,
    area: Area,
    white: Option<f32>,
    stride: u64,
    most: usize,
}

struct Taken {
    ns: i64,
    present: u64,
    generated: bool,
    recorded: Duration,
}

pub(super) struct Burst {
    wanted: Wanted,
    asked: usize,
    film: Option<Film>,
    taken: Vec<Taken>,
    again: u32,
}

pub(crate) struct Picture {
    last: bool,
}

pub(super) struct Bursts {
    now: Mutex<Option<Burst>>,
    running: AtomicBool,
    reels: Mutex<Vec<Reel>>,
}

pub(super) static BURSTS: Bursts = Bursts::new();

impl Bursts {
    const fn new() -> Bursts {
        Bursts { now: Mutex::new(None), running: AtomicBool::new(false), reels: Mutex::new(Vec::new()) }
    }

    pub(super) fn prepare(&self, device: &ID3D12Device, picture: u64, asked: usize, reels: usize) {
        let stride = stride_of(picture);
        let bytes = that_fit(asked, stride) as u64 * stride;
        if bytes == 0 {
            return;
        }
        let began = Instant::now();
        let mut spare = held(&self.reels);
        spare.retain(|r| r.bytes >= bytes);
        let missing = reels.saturating_sub(spare.len());
        for _ in 0..missing {
            let Some(buffer) = make_buffer(device, bytes) else { break };
            spare.push(Reel { buffer, bytes });
        }
        if missing > 0 {
            tracing::info!(
                buffers = spare.len(),
                megabytes = bytes >> 20,
                ms = format_args!("{:.1}", began.elapsed().as_secs_f64() * 1e3),
                "benchmark burst: read-back buffers made before the flight"
            );
        }
    }

    pub(super) fn let_go(&self) {
        held(&self.reels).drain(..).for_each(|r| crate::host::retire(r.buffer));
    }

    pub(super) fn begin(&self, wanted: &Wanted, asked: usize) {
        if asked == 0 {
            return;
        }
        let burst = Burst { wanted: wanted.clone(), asked, film: None, taken: Vec::with_capacity(asked), again: 0 };
        let old = held(&self.now).replace(burst);
        if let Some(old) = old {
            tracing::info!("benchmark burst: {} left at {} of {} pictures", old.name(), old.taken.len(), old.asked);
            self.leave(old);
        }
        self.running.store(true, Relaxed);
    }

    pub(super) fn running(&self) -> bool {
        self.running.load(Relaxed)
    }

    pub(super) fn copy(
        &self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        picture: [u32; 4],
        shown: (u64, bool),
    ) -> Option<Picture> {
        let mut now = held(&self.now);
        let copied = now.as_mut().and_then(|burst| self.copy_into(burst, device, list, back, picture, shown));
        self.running.store(copied.as_ref().is_some_and(|p| !p.last), Relaxed);
        if copied.is_none()
            && let Some(burst) = now.take()
        {
            self.leave(burst);
        }
        copied
    }

    fn copy_into(
        &self,
        burst: &mut Burst,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        picture: [u32; 4],
        (present, generated): (u64, bool),
    ) -> Option<Picture> {
        let began = Instant::now();
        let area = Area::of(back, picture)?;
        if burst.film.as_ref().is_some_and(|f| f.area != area) {
            tracing::info!("benchmark burst: the output changed in the middle of {}; begun again", burst.name());
            self.give_back(burst.film.take());
            burst.start_again();
        }
        if burst.film.is_none() {
            let stride = stride_of(area.bytes());
            let most = that_fit(burst.asked, stride);
            if most < burst.asked {
                tracing::info!(asked = burst.asked, most, "benchmark burst: {} MB hold fewer pictures of this size", MOST_BYTES >> 20);
            }
            let reel = (most >= FEWEST).then(|| self.reel(device, most as u64 * stride)).flatten()?;
            burst.film = Some(Film { reel, area, white: crate::diag::capture::pq_white(area.format), stride, most });
        }
        let film = burst.film.as_ref()?;
        area.copy(list, back, &film.reel.buffer, area.footprint(burst.taken.len() as u64 * film.stride));
        burst.taken.push(Taken { ns: now_ns(), present, generated, recorded: began.elapsed() });
        Some(Picture { last: burst.taken.len() == film.most })
    }

    fn reel(&self, device: &ID3D12Device, bytes: u64) -> Option<Reel> {
        let mut spare = held(&self.reels);
        if let Some(i) = spare.iter().position(|r| r.bytes >= bytes) {
            return Some(spare.swap_remove(i));
        }
        drop(spare);
        tracing::info!(megabytes = bytes >> 20, "benchmark burst: no read-back buffer made ahead for this size; one made on the presenting thread");
        Some(Reel { buffer: make_buffer(device, bytes)?, bytes })
    }

    pub(super) fn sent(&self, picture: &Picture) -> Option<Burst> {
        picture.last.then(|| held(&self.now).take()).flatten()
    }

    pub(super) fn not_sent(&self) {
        if let Some(burst) = held(&self.now).as_mut() {
            burst.start_again();
            self.running.store(true, Relaxed);
        }
    }

    pub(super) fn leave(&self, burst: Burst) {
        self.give_back(burst.film);
    }

    fn give_back(&self, film: Option<Film>) {
        held(&self.reels).extend(film.map(|f| f.reel));
    }

    pub(super) fn write(&self, burst: Burst, folder: &Path) {
        burst.write(folder);
        self.leave(burst);
    }
}

impl Burst {
    pub(super) fn name(&self) -> String {
        self.wanted.name()
    }

    fn start_again(&mut self) {
        self.taken.clear();
        self.again += 1;
    }

    fn write(&self, folder: &Path) {
        let began = Instant::now();
        let name = self.name();
        let bytes = match self.pictures(&folder.join("burst").join(&name)) {
            Ok(bytes) => bytes,
            Err(e) => {
                tracing::warn!(error = %e, "benchmark burst: {name} not written");
                return;
            }
        };
        let between = || self.taken.windows(2).map(|w| (w[1].ns - w[0].ns) as f64 / 1e6);
        let recorded = || self.taken.iter().map(|t| t.recorded.as_secs_f64() * 1e6);
        let generated = match self.taken.iter().filter(|t| t.generated).count() {
            0 => String::new(),
            many => format!(", {many} of them generated"),
        };
        tracing::info!(
            "benchmark burst: zone {} at {} h ({}, pass {}): {} pictures in a row{generated} in shots/burst/{name}, {:.1} to {:.1} ms apart; \
             on the presenting thread {:.0} us each and {:.0} us at most; begun again {} times; {} MB written in {:.0} ms after the flight",
            self.wanted.zone,
            self.wanted.hour,
            CHECKPOINTS[self.wanted.mark - 1],
            self.wanted.pass,
            self.taken.len(),
            between().fold(f64::INFINITY, f64::min),
            between().fold(0.0, f64::max),
            recorded().sum::<f64>() / self.taken.len().max(1) as f64,
            recorded().fold(0.0, f64::max),
            self.again,
            bytes >> 20,
            began.elapsed().as_secs_f64() * 1e3
        );
    }

    fn pictures(&self, folder: &Path) -> std::io::Result<usize> {
        use std::io::Error;
        let film = self.film.as_ref().ok_or_else(|| Error::other("no picture"))?;
        let (area, white, stride) = (film.area, film.white, film.stride as usize);
        let pitch = area.footprint(0).Footprint.RowPitch as usize;
        let mut data = std::ptr::null_mut();
        unsafe { film.reel.buffer.Map(0, None, Some(&mut data)) }.map_err(Error::other)?;
        let all = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), self.taken.len() * stride) };
        let one = |i: usize| {
            let rows = &all[i * stride..][..pitch * area.height as usize];
            let picture = super::rgb(area.layout, white, area.width, area.height, pitch, rows)
                .ok_or_else(|| Error::other("the read-back is not a picture"))?;
            let png = crate::diag::capture::png(area.width, area.height, &filtered(&picture));
            put(folder, &file(i), &png).map(|()| png.len())
        };
        let hands = HANDS.min(self.taken.len());
        let written: std::io::Result<usize> = std::thread::scope(|s| {
            let started: Vec<_> = (0..hands)
                .map(|hand| {
                    let one = &one;
                    s.spawn(move || {
                        super::below_normal();
                        (hand..self.taken.len()).step_by(hands).map(one).sum::<std::io::Result<usize>>()
                    })
                })
                .collect();
            started.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(Error::other("a thread that writes stopped")))).sum()
        });
        unsafe { film.reel.buffer.Unmap(0, None) };
        put(folder, "burst.json", self.listing(&area).as_bytes())?;
        written
    }

    fn listing(&self, area: &Area) -> String {
        let pictures: Vec<String> = self
            .taken
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let generated = if t.generated { ",\"generated\":true" } else { "" };
                format!("{{\"file\":\"{}\",\"ns\":{},\"present\":{}{generated}}}", file(i), t.ns, t.present)
            })
            .collect();
        format!(
            "{{\"format\":\"coroq-bench-burst\",\"version\":1,\"zone\":{},\"pass\":{},\"checkpoint\":\"{}\",\"hour\":{},\"position\":{},\
             \"width\":{},\"height\":{},\"again\":{},\"pictures\":[{}]}}\n",
            self.wanted.zone,
            self.wanted.pass,
            CHECKPOINTS[self.wanted.mark - 1],
            self.wanted.hour,
            self.wanted.place(),
            area.width,
            area.height,
            self.again,
            pictures.join(",")
        )
    }
}

fn file(i: usize) -> String {
    format!("{i:02}.png")
}

fn filtered(picture: &jpeg::Rgb) -> Vec<u8> {
    const LEFT: u8 = 1;
    let row = picture.width as usize * 3;
    let mut raw = Vec::with_capacity((row + 1) * picture.height as usize);
    for line in picture.data.chunks_exact(row) {
        raw.push(LEFT);
        raw.extend_from_slice(&line[..3]);
        raw.extend(line[3..].iter().zip(line).map(|(here, left)| here.wrapping_sub(*left)));
    }
    raw
}
