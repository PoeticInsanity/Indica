// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

use super::unsent_bottoms::{Check, Kept, Unsent};
use super::{
    BLAS_GENERATION, HostList, LATEST_SNAPSHOT, NO_POSITION_COPY, Range, SNAPSHOTS_BUILT, SlabRange, Span,
    StructureRecord, Underlying, host, lock_records,
};

struct Switches {
    chunked: bool,
    lean: bool,
    cache: bool,
}

fn switches() -> &'static Switches {
    static SWITCHES: OnceLock<Switches> = OnceLock::new();
    SWITCHES.get_or_init(|| {
        let s = Switches {
            chunked: wanted(std::env::var("COROQ_RT_LIVE_CHUNKED").ok().as_deref()),
            lean: wanted(std::env::var("COROQ_RT_LIVE_LEAN").ok().as_deref()),
            cache: wanted(std::env::var("COROQ_RT_LIVE_CACHE").ok().as_deref()),
        };
        tracing::info!(
            chunked = s.chunked,
            lean = s.lean,
            cache = s.cache,
            "host ray tracing: the table of the bottom levels {}, {} (COROQ_RT_LIVE_CHUNKED, COROQ_RT_LIVE_LEAN, \
             COROQ_RT_LIVE_CACHE)",
            match (s.chunked, s.lean) {
                (true, _) => "is kept in pieces of 4 MiB of names and only the changed pieces are made again",
                (false, true) => "is made in one pass, each buffer held once",
                (false, false) => "is made whole after every change",
            },
            if s.cache {
                "written once into a buffer the card reads, which every top-level build of the table binds"
            } else {
                "copied into each top-level build's upload memory"
            }
        );
        s
    })
}

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

#[derive(Default)]
pub(super) struct BlasKeepAlive {
    #[allow(dead_code)]
    buffers: Vec<ID3D12Resource>,
    #[allow(dead_code)]
    leases: Vec<Arc<SlabRange>>,
    #[allow(dead_code)]
    spans: Vec<Arc<Span>>,
    #[allow(dead_code)]
    ranges: Vec<Arc<Range>>,
    pieces: Vec<Arc<Piece>>,
    #[allow(dead_code)]
    earlier: Vec<Arc<Kept>>,
    #[allow(dead_code)]
    whole: Option<Arc<BlasKeepAlive>>,
}
unsafe impl Send for BlasKeepAlive {}
unsafe impl Sync for BlasKeepAlive {}

pub(super) struct BlasSnapshot {
    pub(super) table: Vec<u64>,
    pub(super) offsets: Vec<u32>,
    pub(super) entries: u32,
    upload: Option<(Arc<LiveBuffer>, u64)>,
    pub(super) holds: Arc<BlasKeepAlive>,
    pub(super) ranges: Arc<Vec<Arc<Range>>>,
    pub(super) under: Underlying,
    unsent: Vec<(u32, Arc<Unsent>)>,
}
unsafe impl Send for BlasSnapshot {}
unsafe impl Sync for BlasSnapshot {}

static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
const LEAN: usize = 0;
const PIECES: usize = 1;
const UPLOADED: usize = 2;

#[cfg(feature = "diagnostics")]
pub(super) fn taken() -> [u64; 3] {
    COUNTS.each_ref().map(|c| c.swap(0, Ordering::Relaxed))
}

pub(super) fn snapshot(pool: u64) -> Arc<BlasSnapshot> {
    let s = switches();
    if s.chunked {
        return snapshot_pieces(pool, s.cache);
    }
    if s.lean {
        return snapshot_lean(pool, s.cache);
    }
    snapshot_whole(pool, s.cache)
}

pub(super) fn copy_spans(pool: u64, s: &StructureRecord, spans: &mut Vec<(u64, u64)>) {
    spans.push((s.gpu, s.size));
    if let Some(r) = &s.range {
        spans.push((pool + r.at, r.len));
    }
}

fn under_of(spans: Vec<(u64, u64)>) -> Underlying {
    if spans.is_empty() { Arc::from([]) } else { crate::host::structure_access::underlying(spans) }
}

fn publish(
    mut kept: std::sync::MutexGuard<'_, Option<(u64, Arc<BlasSnapshot>)>>,
    at: u64,
    live: BlasSnapshot,
) -> Arc<BlasSnapshot> {
    let live = Arc::new(live);
    SNAPSHOTS_BUILT.fetch_add(1, Ordering::Relaxed);
    let old = kept.replace((at, live.clone()));
    drop(kept);
    drop(old);
    live
}

fn snapshot_whole(pool: u64, cache: bool) -> Arc<BlasSnapshot> {
    let kept = LATEST_SNAPSHOT.lock().unwrap_or_else(|e| e.into_inner());
    #[allow(clippy::type_complexity)]
    let (at, live, unsent): (
        u64,
        Vec<(u64, u64, ID3D12Resource, Option<Arc<Range>>, Option<Arc<SlabRange>>, Option<Arc<Span>>, u64)>,
        Option<Arc<Unsent>>,
    ) = {
        let m = lock_records();
        let at = BLAS_GENERATION.load(Ordering::Relaxed);
        if let Some((made_at, live)) = kept.as_ref()
            && *made_at == at
        {
            return live.clone();
        }
        let mut unsent = Unsent::default();
        for (n, (_, s)) in m.iter().flat_map(|m| m.iter()).filter(|(_, s)| !s.top).enumerate() {
            unsent.note(n, &s.first);
        }
        let live = m
            .as_ref()
            .map(|m| {
                m.iter()
                    .filter(|(_, s)| !s.top)
                    .map(|(&a, s)| (a, s.gpu, s.resource.clone(), s.range.clone(), s.lease.clone(), s.span.clone(), s.size))
                    .collect()
            })
            .unwrap_or_default();
        (at, live, unsent.kept())
    };
    let mut buffers: Vec<ID3D12Resource> = live.iter().map(|e| e.2.clone()).collect();
    buffers.sort_unstable_by_key(|r| r.as_raw() as usize);
    buffers.dedup_by_key(|r| r.as_raw() as usize);
    let leases = live.iter().filter_map(|e| e.4.clone()).collect();
    let spans = live.iter().filter_map(|e| e.5.clone()).collect();
    let under = if crate::host::structure_access::ordered() {
        let copies = live.iter().filter_map(|e| e.3.as_ref().map(|r| (pool + r.at, r.len)));
        crate::host::structure_access::underlying(live.iter().map(|e| (e.1, e.6)).chain(copies))
    } else {
        Arc::from([])
    };
    let table: Vec<u64> = live.iter().flat_map(|e| [e.0, e.1]).collect();
    let offsets: Vec<u32> = live.iter().map(|e| e.3.as_ref().map_or(NO_POSITION_COPY, |r| r.at as u32)).collect();
    let ranges = Arc::new(live.iter().filter_map(|e| e.3.clone()).collect());
    let holds = BlasKeepAlive { buffers, leases, spans, ..Default::default() };
    let snapshot = finish(table, offsets, holds, ranges, under, unsent, cache);
    publish(kept, at, snapshot)
}

fn snapshot_lean(pool: u64, cache: bool) -> Arc<BlasSnapshot> {
    let kept = LATEST_SNAPSHOT.lock().unwrap_or_else(|e| e.into_inner());
    let ordered = crate::host::structure_access::ordered();
    let m = lock_records();
    let at = BLAS_GENERATION.load(Ordering::Relaxed);
    if let Some((made_at, live)) = kept.as_ref()
        && *made_at == at
    {
        return live.clone();
    }
    let n = kept.as_ref().map_or(0, |k| k.1.entries as usize + 64);
    let mut table = Vec::with_capacity(2 * n);
    let mut offsets = Vec::with_capacity(n);
    let mut ranges = Vec::with_capacity(n);
    let mut leases = Vec::new();
    let mut spans = Vec::with_capacity(n);
    let mut covered = Vec::with_capacity(if ordered { 2 * n } else { 0 });
    let mut buffers: Vec<ID3D12Resource> = Vec::new();
    let mut seen = HashSet::new();
    let mut unsent = Unsent::default();
    let mut last = 0usize;
    for (&name, s) in m.iter().flat_map(|m| m.iter()).filter(|(_, s)| !s.top) {
        unsent.note(offsets.len(), &s.first);
        table.push(name);
        table.push(s.gpu);
        offsets.push(s.range.as_ref().map_or(NO_POSITION_COPY, |r| r.at as u32));
        if let Some(r) = &s.range {
            ranges.push(r.clone());
        }
        if let Some(l) = &s.lease {
            leases.push(l.clone());
        }
        if let Some(p) = &s.span {
            spans.push(p.clone());
        }
        if ordered {
            copy_spans(pool, s, &mut covered);
        }
        let raw = s.resource.as_raw() as usize;
        if raw != last && seen.insert(raw) {
            buffers.push(s.resource.clone());
        }
        last = raw;
    }
    drop(m);
    buffers.sort_unstable_by_key(|r| r.as_raw() as usize);
    COUNTS[LEAN].fetch_add(1, Ordering::Relaxed);
    let holds = BlasKeepAlive { buffers, leases, spans, ..Default::default() };
    let snapshot = finish(table, offsets, holds, Arc::new(ranges), under_of(covered), unsent.kept(), cache);
    publish(kept, at, snapshot)
}

fn finish(
    table: Vec<u64>,
    offsets: Vec<u32>,
    holds: BlasKeepAlive,
    ranges: Arc<Vec<Arc<Range>>>,
    under: Underlying,
    unsent: Option<Arc<Unsent>>,
    cache: bool,
) -> BlasSnapshot {
    let entries = offsets.len() as u32;
    let upload = cache.then(|| upload(entries as usize, |t, o| write_parts(t, o, &[(&table, &offsets)]))).flatten();
    let (table, offsets) = if upload.is_some() && unsent.is_none() && !cfg!(feature = "diagnostics") {
        (Vec::new(), Vec::new())
    } else {
        (table, offsets)
    };
    let unsent = unsent.into_iter().map(|unsent| (0, unsent)).collect();
    BlasSnapshot { table, offsets, entries, upload, holds: Arc::new(holds), ranges, under, unsent }
}

const PIECE_SHIFT: u32 = 22;

pub(super) struct Piece {
    table: Vec<u64>,
    offsets: Vec<u32>,
    covered: Vec<(u64, u64)>,
    unsent: Option<Arc<Unsent>>,
    #[allow(dead_code)]
    holds: Arc<BlasKeepAlive>,
}
unsafe impl Send for Piece {}
unsafe impl Sync for Piece {}

struct Pieces {
    whole: bool,
    changed: BTreeSet<u64>,
    made: BTreeMap<u64, Arc<Piece>>,
}

static PIECES_KEPT: Mutex<Pieces> = Mutex::new(Pieces { whole: true, changed: BTreeSet::new(), made: BTreeMap::new() });

fn pieces() -> std::sync::MutexGuard<'static, Pieces> {
    PIECES_KEPT.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn changed(at: u64) {
    if !switches().chunked {
        return;
    }
    let mut p = pieces();
    if !p.whole {
        p.changed.insert(at >> PIECE_SHIFT);
    }
}

fn make_piece<'a>(pool: u64, ordered: bool, records: impl Iterator<Item = (&'a u64, &'a StructureRecord)>) -> Option<Arc<Piece>> {
    let mut table = Vec::new();
    let mut offsets = Vec::new();
    let mut covered = Vec::new();
    let mut buffers: Vec<ID3D12Resource> = Vec::new();
    let mut seen: Vec<usize> = Vec::new();
    let (mut leases, mut spans, mut ranges) = (Vec::new(), Vec::new(), Vec::new());
    let mut unsent = Unsent::default();
    for (&name, s) in records.filter(|(_, s)| !s.top) {
        unsent.note(offsets.len(), &s.first);
        table.push(name);
        table.push(s.gpu);
        offsets.push(s.range.as_ref().map_or(NO_POSITION_COPY, |r| r.at as u32));
        if let Some(r) = &s.range {
            ranges.push(r.clone());
        }
        if let Some(l) = &s.lease {
            leases.push(l.clone());
        }
        if let Some(p) = &s.span {
            spans.push(p.clone());
        }
        if ordered {
            copy_spans(pool, s, &mut covered);
        }
        let raw = s.resource.as_raw() as usize;
        if !seen.contains(&raw) {
            seen.push(raw);
            buffers.push(s.resource.clone());
        }
    }
    if offsets.is_empty() {
        return None;
    }
    let covered = if covered.is_empty() {
        covered
    } else {
        crate::memory::shadow::joined(covered.into_iter().map(span).collect()).into_iter().map(unspan).collect()
    };
    Some(Arc::new(Piece {
        table,
        offsets,
        covered,
        unsent: unsent.kept(),
        holds: Arc::new(BlasKeepAlive { buffers, leases, spans, ranges, ..Default::default() }),
    }))
}

fn span((at, len): (u64, u64)) -> (usize, usize) {
    (at as usize, at.saturating_add(len) as usize)
}

fn unspan((from, to): (usize, usize)) -> (u64, u64) {
    (from as u64, (to - from) as u64)
}

fn changed_pieces(p: &mut Pieces) -> Option<BTreeSet<u64>> {
    if std::mem::replace(&mut p.whole, false) {
        p.changed.clear();
        return None;
    }
    Some(std::mem::take(&mut p.changed))
}

fn snapshot_pieces(pool: u64, cache: bool) -> Arc<BlasSnapshot> {
    let kept = LATEST_SNAPSHOT.lock().unwrap_or_else(|e| e.into_inner());
    let ordered = crate::host::structure_access::ordered();
    let (at, made) = {
        let m = lock_records();
        let at = BLAS_GENERATION.load(Ordering::Relaxed);
        if let Some((made_at, live)) = kept.as_ref()
            && *made_at == at
        {
            return live.clone();
        }
        let mut p = pieces();
        let mut rebuilt = 0u64;
        match (changed_pieces(&mut p), m.as_ref()) {
            (_, None) => p.made.clear(),
            (None, Some(m)) => {
                p.made.clear();
                let mut from = 0usize;
                let names: Vec<(&u64, &StructureRecord)> = m.iter().filter(|(_, s)| !s.top).collect();
                while from < names.len() {
                    let piece = *names[from].0 >> PIECE_SHIFT;
                    let to = from + names[from..].iter().take_while(|(n, _)| **n >> PIECE_SHIFT == piece).count();
                    if let Some(made) = make_piece(pool, ordered, names[from..to].iter().copied()) {
                        p.made.insert(piece, made);
                        rebuilt += 1;
                    }
                    from = to;
                }
            }
            (Some(changed), Some(m)) => {
                for piece in changed {
                    let lo = piece << PIECE_SHIFT;
                    let remade = match (piece + 1).checked_mul(1 << PIECE_SHIFT) {
                        Some(hi) => make_piece(pool, ordered, m.range(lo..hi)),
                        None => make_piece(pool, ordered, m.range(lo..)),
                    };
                    match remade {
                        Some(made) => {
                            p.made.insert(piece, made);
                            rebuilt += 1;
                        }
                        None => {
                            p.made.remove(&piece);
                        }
                    }
                }
            }
        }
        COUNTS[PIECES].fetch_add(rebuilt, Ordering::Relaxed);
        (at, p.made.values().cloned().collect::<Vec<_>>())
    };
    let entries: usize = made.iter().map(|c| c.offsets.len()).sum();
    let parts: Vec<(&[u64], &[u32])> = made.iter().map(|c| (c.table.as_slice(), c.offsets.as_slice())).collect();
    let upload = cache.then(|| upload(entries, |t, o| write_parts(t, o, &parts))).flatten();
    let (table, offsets) = if upload.is_none() || cfg!(feature = "diagnostics") {
        let mut table = Vec::with_capacity(2 * entries);
        let mut offsets = Vec::with_capacity(entries);
        for c in &made {
            table.extend_from_slice(&c.table);
            offsets.extend_from_slice(&c.offsets);
        }
        (table, offsets)
    } else {
        (Vec::new(), Vec::new())
    };
    let under = if ordered {
        under_of(made.iter().flat_map(|c| c.covered.iter().copied()).collect())
    } else {
        Arc::from([])
    };
    drop(parts);
    let mut base = 0;
    let mut unsent = Vec::new();
    for piece in &made {
        unsent.extend(piece.unsent.clone().map(|unsent| (base, unsent)));
        base += piece.offsets.len() as u32;
    }
    let holds = BlasKeepAlive { pieces: made, ..Default::default() };
    let snapshot = BlasSnapshot {
        table,
        offsets,
        entries: entries as u32,
        upload,
        holds: Arc::new(holds),
        ranges: Arc::new(Vec::new()),
        under,
        unsent,
    };
    publish(kept, at, snapshot)
}

pub(super) fn drop_changed_pieces() -> Vec<Arc<Piece>> {
    if !switches().chunked {
        return Vec::new();
    }
    let Ok(mut p) = PIECES_KEPT.try_lock() else { return Vec::new() };
    if p.whole {
        return std::mem::take(&mut p.made).into_values().collect();
    }
    let changed: Vec<u64> = p.changed.iter().copied().collect();
    changed.into_iter().filter_map(|piece| p.made.remove(&piece)).collect()
}

pub(super) struct LiveBuffer {
    resource: Option<ID3D12Resource>,
    gpu: u64,
    data: *mut u8,
    cap: u64,
}
unsafe impl Send for LiveBuffer {}
unsafe impl Sync for LiveBuffer {}

struct Spare {
    resource: ID3D12Resource,
    gpu: u64,
    data: *mut u8,
    cap: u64,
}
unsafe impl Send for Spare {}

const SPARES_MOST: usize = 8;
static SPARES: Mutex<Vec<Spare>> = Mutex::new(Vec::new());

impl Drop for LiveBuffer {
    fn drop(&mut self) {
        let Some(resource) = self.resource.take() else { return };
        let excess = {
            let mut spares = SPARES.lock().unwrap_or_else(|e| e.into_inner());
            if spares.len() < SPARES_MOST {
                spares.push(Spare { resource, gpu: self.gpu, data: self.data, cap: self.cap });
                None
            } else {
                Some(resource)
            }
        };
        if let Some(resource) = excess {
            crate::host::retire(resource);
        }
    }
}

fn layout(entries: usize) -> (u64, u64) {
    let table = (entries as u64 * 16).max(16).next_multiple_of(256);
    let offsets = (entries as u64 * 4).max(16);
    (table, (table + offsets).next_multiple_of(256))
}

fn write_parts(table: *mut u64, offsets: *mut u32, parts: &[(&[u64], &[u32])]) {
    let (mut t, mut o) = (table, offsets);
    for (pt, po) in parts {
        unsafe {
            std::ptr::copy_nonoverlapping(pt.as_ptr(), t, pt.len());
            std::ptr::copy_nonoverlapping(po.as_ptr(), o, po.len());
            t = t.add(pt.len());
            o = o.add(po.len());
        }
    }
}

fn upload(entries: usize, write: impl FnOnce(*mut u64, *mut u32)) -> Option<(Arc<LiveBuffer>, u64)> {
    let (offsets_at, need) = layout(entries);
    let most = need.saturating_mul(4).max(256 << 10);
    let reused = {
        let mut spares = SPARES.lock().unwrap_or_else(|e| e.into_inner());
        let found = spares
            .iter()
            .enumerate()
            .filter(|(_, s)| s.cap >= need && s.cap <= most)
            .min_by_key(|(_, s)| s.cap)
            .map(|(i, _)| i);
        found.map(|i| spares.swap_remove(i))
    };
    let Spare { resource, gpu, data, cap } = match reused {
        Some(s) => s,
        None => {
            let host = host()?;
            let cap = need.next_power_of_two().max(64 << 10);
            let (resource, data) = host
                .card_mapped_buffer(crate::memory::host_pools::Pool::RayTracing, cap)
                .or_else(|| host.upload_buffer(crate::memory::host_pools::Pool::RayTracing, cap))?;
            crate::host::name(&resource, || "host ray tracing: table of the bottom levels".into());
            let gpu = unsafe { resource.GetGPUVirtualAddress() };
            Spare { resource, gpu, data, cap }
        }
    };
    unsafe {
        std::ptr::write_bytes(data, 0, 16);
        std::ptr::write_bytes(data.add(offsets_at as usize), 0, 16);
        write(data.cast::<u64>(), data.add(offsets_at as usize).cast::<u32>());
    }
    COUNTS[UPLOADED].fetch_add(1, Ordering::Relaxed);
    Some((Arc::new(LiveBuffer { resource: Some(resource), gpu, data, cap }), offsets_at))
}

impl BlasSnapshot {
    fn parts(&self) -> Vec<(&[u64], &[u32])> {
        if self.holds.pieces.is_empty() {
            vec![(&self.table, &self.offsets)]
        } else {
            self.holds.pieces.iter().map(|c| (c.table.as_slice(), c.offsets.as_slice())).collect()
        }
    }
}

struct OwnTable {
    of: Arc<BlasSnapshot>,
    check: Arc<Check>,
    bound: Named,
}

pub(super) type Named = ([u64; 2], Arc<BlasKeepAlive>, Underlying);

#[derive(Default)]
pub(super) struct Bound {
    copied: Option<(Arc<BlasSnapshot>, [u64; 2])>,
    own: Option<OwnTable>,
}

fn own_table(l: &HostList, pool: u64, live: &Arc<BlasSnapshot>, mut check: Check) -> Option<OwnTable> {
    let begun = std::time::Instant::now();
    let entries = live.entries as u64;
    let (table_gpu, table) = l.scratch((entries * 16).max(16))?;
    let (offsets_gpu, offsets) = l.scratch((entries * 4).max(16))?;
    write_parts(table.cast(), offsets.cast(), &live.parts());
    let earlier = check.keeps();
    let under = if crate::host::structure_access::ordered() && !earlier.is_empty() {
        let mut spans: Vec<(u64, u64)> = live.under.iter().copied().map(unspan).collect();
        earlier.iter().for_each(|kept| kept.spans(pool, &mut spans));
        under_of(spans)
    } else {
        live.under.clone()
    };
    let holds = BlasKeepAlive { earlier, whole: Some(live.holds.clone()), ..Default::default() };
    check.reads([table, offsets], begun.elapsed());
    Some(OwnTable { of: live.clone(), check: Arc::new(check), bound: ([table_gpu, offsets_gpu], Arc::new(holds), under) })
}

pub(super) fn bound(l: &HostList, pool: u64, live: &Arc<BlasSnapshot>, last: &mut Bound) -> Option<Named> {
    if let Some(own) = last.own.as_ref().filter(|own| Arc::ptr_eq(&own.of, live)) {
        own.check.runs_with(l);
        return Some(own.bound.clone());
    }
    match Check::of(l, &live.unsent) {
        Some(check) if check.wants_its_own() => {
            let own = last.own.insert(own_table(l, pool, live, check)?);
            own.check.runs_with(l);
            Some(own.bound.clone())
        }
        check => {
            if let Some(check) = check {
                Arc::new(check).runs_with(l);
            }
            addresses(l, live, &mut last.copied).map(|at| (at, live.holds.clone(), live.under.clone()))
        }
    }
}

fn addresses(
    l: &HostList,
    live: &Arc<BlasSnapshot>,
    last: &mut Option<(Arc<BlasSnapshot>, [u64; 2])>,
) -> Option<[u64; 2]> {
    if let Some((upload, offsets_at)) = &live.upload {
        if l.first(Arc::as_ptr(upload) as usize) {
            l.hold(Box::new(upload.clone()));
        }
        return Some([upload.gpu, upload.gpu + offsets_at]);
    }
    if let Some((old, at)) = last.as_ref()
        && Arc::ptr_eq(old, live)
    {
        return Some(*at);
    }
    let (table, offsets) = (&live.table, &live.offsets);
    let bytes = (table.len() as u64 * 8).max(16);
    let (table_gpu, data) = l.scratch(bytes)?;
    unsafe { std::ptr::copy_nonoverlapping(table.as_ptr().cast::<u8>(), data, table.len() * 8) };
    let bytes = (offsets.len() as u64 * 4).max(16);
    let (offsets_gpu, data) = l.scratch(bytes)?;
    unsafe { std::ptr::copy_nonoverlapping(offsets.as_ptr().cast::<u8>(), data, offsets.len() * 4) };
    *last = Some((live.clone(), [table_gpu, offsets_gpu]));
    Some([table_gpu, offsets_gpu])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_table_keeps_both_parts_on_256_bytes() {
        assert_eq!(layout(0), (256, 512));
        assert_eq!(layout(16), (256, 512));
        assert_eq!(layout(17), (512, 768));
        assert_eq!(layout(1000), (16_128, 20_224));
    }

    #[test]
    fn pieces_are_parted_once_whole_then_by_change() {
        let mut p = Pieces { whole: true, changed: BTreeSet::new(), made: BTreeMap::new() };
        p.changed.insert(3);
        assert!(changed_pieces(&mut p).is_none());
        assert!(p.changed.is_empty() && !p.whole);
        p.changed.insert(0x40_0000 >> PIECE_SHIFT);
        p.changed.insert(0x7f_ffff >> PIECE_SHIFT);
        let changed = changed_pieces(&mut p).unwrap();
        assert_eq!(changed.len(), 1);
        assert!(changed.contains(&1));
        assert!(changed_pieces(&mut p).unwrap().is_empty());
    }

    #[test]
    fn parts_are_written_one_after_the_other() {
        let mut table = [0u64; 6];
        let mut offsets = [0u32; 3];
        let parts: [(&[u64], &[u32]); 2] = [(&[1, 2], &[7]), (&[3, 4, 5, 6], &[8, 9])];
        write_parts(table.as_mut_ptr(), offsets.as_mut_ptr(), &parts);
        assert_eq!(table, [1, 2, 3, 4, 5, 6]);
        assert_eq!(offsets, [7, 8, 9]);
    }
}
