// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;

use crate::diag::card_time::{self, QueryHeap};
use crate::diag::snaps::{self, Writer};
use crate::host::{Host, transition};
use crate::presentation::hdr::Curve;

const SWITCH: &str = "COROQ_HDR_PICTURES";
const EVERY: Duration = Duration::from_secs(15);
const SURELY_SENT: Duration = Duration::from_secs(2);
const MOST: u32 = 16;
const DRAWS: usize = 5;

struct Picture {
    name: &'static str,
    curve: Option<Curve>,
    buffer: ID3D12Resource,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
}

pub(crate) struct Pictures {
    number: u32,
    stamps: QueryHeap,
    taken: Vec<Picture>,
}

unsafe impl Send for Pictures {}

fn folder() -> Option<&'static Path> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    let folder = FOLDER.get_or_init(|| {
        let folder = PathBuf::from(std::env::var_os(SWITCH).filter(|folder| !folder.is_empty())?);
        if let Err(e) = std::fs::create_dir_all(&folder) {
            tracing::warn!(error = %e, folder = %folder.display(), "HDR pictures: no folder; none kept");
            return None;
        }
        tracing::info!(
            folder = %folder.display(),
            every_s = EVERY.as_secs(),
            most = MOST,
            "HDR pictures: one image of the world without a curve, in each look, then as shown, for tests only ({SWITCH})"
        );
        Some(folder)
    });
    folder.as_deref()
}

pub(crate) fn due() -> Option<Pictures> {
    if folder().is_none() || !crate::diag::capture::scene_shown() {
        return None;
    }
    static LAST: Mutex<(u32, Option<Instant>)> = Mutex::new((0, None));
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.0 == MOST || last.1.is_some_and(|at| at.elapsed() < EVERY) {
        return None;
    }
    let stamps = card_time::stamps(2 * DRAWS as u32)?;
    *last = (last.0 + 1, Some(Instant::now()));
    Some(Pictures { number: last.0, stamps, taken: Vec::with_capacity(DRAWS) })
}

impl Picture {
    fn texels(&self) -> Option<Vec<u8>> {
        let f = self.footprint.Footprint;
        let (pitch, row) = (f.RowPitch as usize, f.Width as usize * size_of::<u32>());
        let mut data = std::ptr::null_mut();
        unsafe { self.buffer.Map(0, None, Some(&mut data)) }.ok()?;
        let all = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), pitch * (f.Height as usize - 1) + row) };
        let texels = all.chunks(pitch).flat_map(|line| &line[..row]).copied().collect();
        unsafe { self.buffer.Unmap(0, None) };
        Some(texels)
    }
}

impl Pictures {
    pub(crate) fn take(
        &mut self,
        (host, list, target): (&Host, &ID3D12GraphicsCommandList, &ID3D12Resource),
        (name, curve): (&'static str, Option<Curve>),
        draw: impl FnOnce() -> bool,
    ) -> bool {
        let made = snaps::read_back_buffer(&host.device, &crate::host::desc_of(target));
        let Some((buffer, footprint)) = made.filter(|_| self.taken.len() < DRAWS) else { return draw() };
        let (heap, at) = (&self.stamps.heap, 2 * self.taken.len() as u32);
        let stamp = |at| unsafe { list.EndQuery(heap, D3D12_QUERY_TYPE_TIMESTAMP, at) };
        let turn = |from, to| unsafe { list.ResourceBarrier(&[transition(target, from, to)]) };
        stamp(at);
        let drawn = draw();
        turn(D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        stamp(at + 1);
        unsafe {
            snaps::record_copy(list, target, &buffer, footprint);
            list.ResolveQueryData(heap, D3D12_QUERY_TYPE_TIMESTAMP, at, 2, &self.stamps.back, u64::from(at) * 8);
        }
        turn(D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
        self.taken.push(Picture { name, curve, buffer, footprint });
        drawn
    }

    pub(crate) fn kept(self) {
        static WRITER: OnceLock<Option<Writer<Pictures>>> = OnceLock::new();
        if let Some(writer) = WRITER.get_or_init(|| Writer::start("coroq-hdr-pictures", folder()?, write)) {
            let _ = writer.send.lock().unwrap_or_else(|e| e.into_inner()).send(self);
        }
    }

    fn save(&self, host: &Host, folder: &Path) -> std::io::Result<()> {
        let each = 1e6 / unsafe { host.graphics().0.GetTimestampFrequency() }.map_err(std::io::Error::other)? as f64;
        let stamps = unsafe { std::slice::from_raw_parts(self.stamps.at, 2 * DRAWS) };
        let mut list = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("pictures.txt"))?;
        for (picture, times) in self.taken.iter().zip(stamps.chunks(2)) {
            let Some(texels) = picture.texels() else { continue };
            let name = format!("{:02}-{}.rgb10a2", self.number, picture.name);
            std::fs::write(folder.join(&name), texels)?;
            let (size, us) = (picture.footprint.Footprint, times[1].saturating_sub(times[0]) as f64 * each);
            writeln!(list, "{name} {} {} {us:.1} us {:?}", size.Width, size.Height, picture.curve)?;
        }
        Ok(())
    }
}

fn write(receive: Receiver<Pictures>, fence: ID3D12Fence, folder: PathBuf) {
    for (value, pictures) in (1..).zip(receive) {
        std::thread::sleep(SURELY_SENT);
        let number = pictures.number;
        let Some(host) = crate::host::made() else { return };
        if host.signal_own(&fence, value).is_err() || !snaps::passed(&fence, value) {
            tracing::warn!(number, "HDR pictures: their copies have not run; not saved");
        } else if let Err(e) = pictures.save(host, &folder) {
            tracing::warn!(error = %e, number, "HDR pictures: not saved");
        } else {
            tracing::info!(number, "HDR pictures: saved");
        }
    }
}
