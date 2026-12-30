// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::borrow::Cow;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_BARRIER_GROUP, D3D12_BARRIER_GROUP_0, D3D12_BARRIER_TYPE_GLOBAL, D3D12_BARRIER_TYPE_TEXTURE,
    ID3D12GraphicsCommandList7, ID3D12Resource,
};
use windows::core::Interface;

use super::{
    ACCESS_COMMON, ACCESS_COPY_SOURCE, ACCESS_INDIRECT_ARGUMENT, ACCESS_NO_ACCESS, ACCESS_SHADER_RESOURCE,
    ALL_SUBRESOURCES, ENTRY_LIMIT, GlobalBarrier, LAYOUT_COMPUTE_GENERIC_READ, LAYOUT_COMPUTE_SHADER_RESOURCE,
    LAYOUT_COPY_SOURCE, LAYOUT_DEPTH_STENCIL_READ, LAYOUT_DIRECT_GENERIC_READ, LAYOUT_DIRECT_SHADER_RESOURCE,
    LAYOUT_GENERIC_READ, LAYOUT_RESOLVE_SOURCE, LAYOUT_SHADER_RESOURCE, LAYOUT_SHADING_RATE_SOURCE, LAYOUT_UNDEFINED,
    ORDER_ALL, SYNC_ALL, SYNC_ALL_SHADING, SYNC_COMPUTE_SHADING, SYNC_DEPTH_STENCIL, SYNC_NONE, SYNC_SPLIT,
    SYNC_VERTEX_SHADING, TextureBarrier, card_copy, compute_side,
};
use crate::host::vendor_profile::{self, Lever};

const SYNC_DRAW: u32 = 0x2;
const SYNC_INDEX_INPUT: u32 = 0x4;
const SYNC_PIXEL_SHADING: u32 = 0x10;
const SYNC_RENDER_TARGET: u32 = 0x40;
const SYNC_NON_PIXEL_SHADING: u32 = 0x2000;
const ACCESS_VERTEX_BUFFER: u32 = 0x1;
const ACCESS_CONSTANT_BUFFER: u32 = 0x2;
const ACCESS_INDEX_BUFFER: u32 = 0x4;
const ACCESS_DEPTH_STENCIL_READ: u32 = 0x40;
const ACCESS_RESOLVE_SOURCE: u32 = 0x2000;
const ACCESS_SHADING_RATE_SOURCE: u32 = 0x1_0000;
const LAYOUT_DIRECT_COPY_SOURCE: u32 = 22;
const LAYOUT_COMPUTE_COPY_SOURCE: u32 = 28;

fn lever_on(lever: Lever) -> bool {
    vendor_profile::state(lever, std::env::var(lever.switch()).ok().as_deref(), vendor_profile::vendor()) == Some(true)
}

pub(crate) fn merge_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| lever_on(Lever::BarrierMerge))
}

pub(crate) fn skip_reads_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| lever_on(Lever::BarrierSkipReads))
}

pub(crate) fn runs_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| lever_on(Lever::TransitionRuns))
}

pub(crate) fn list_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| lever_on(Lever::CoalesceListBarriers))
}

pub(crate) fn layer_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| list_on() && lever_on(Lever::QueueLayerBarriers))
}

pub(crate) fn mixed_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| lever_on(Lever::CoalesceMixedBarriers))
}

pub(crate) fn repeats_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| lever_on(Lever::CoalesceRepeatBarriers))
}

pub(crate) fn skips_read_after_read(before_layout: u32, after_layout: u32, flags: u32, has_transfer: bool) -> bool {
    let skip = skip_reads_on() && is_noop_rar_texture(before_layout, after_layout, flags, has_transfer);
    if skip {
        tally::add(tally::READS_SKIPPED, 1);
    }
    skip
}

fn is_noop_rar_texture(before_layout: u32, after_layout: u32, flags: u32, has_transfer: bool) -> bool {
    flags == 0 && !has_transfer && before_layout == after_layout && read_only_layout(before_layout)
}

pub(super) fn read_only_layout(layout: u32) -> bool {
    matches!(
        layout,
        LAYOUT_GENERIC_READ
            | LAYOUT_DIRECT_GENERIC_READ
            | LAYOUT_SHADER_RESOURCE
            | LAYOUT_DIRECT_SHADER_RESOURCE
            | LAYOUT_DEPTH_STENCIL_READ
            | LAYOUT_COPY_SOURCE
            | LAYOUT_DIRECT_COPY_SOURCE
            | LAYOUT_COMPUTE_GENERIC_READ
            | LAYOUT_COMPUTE_SHADER_RESOURCE
            | LAYOUT_COMPUTE_COPY_SOURCE
            | LAYOUT_RESOLVE_SOURCE
            | LAYOUT_SHADING_RATE_SOURCE
    )
}

fn has_split(g: GlobalBarrier) -> bool {
    g.sync.iter().any(|&s| s & SYNC_SPLIT != 0)
}

fn expand_sync(s: u32) -> u32 {
    let mut bits = s;
    if s & SYNC_DRAW != 0 {
        bits |= SYNC_INDEX_INPUT | SYNC_VERTEX_SHADING | SYNC_PIXEL_SHADING | SYNC_DEPTH_STENCIL | SYNC_RENDER_TARGET;
    }
    if s & SYNC_ALL_SHADING != 0 {
        bits |= SYNC_VERTEX_SHADING | SYNC_PIXEL_SHADING | SYNC_COMPUTE_SHADING;
    }
    bits
}

fn sync_covers(a: u32, b: u32) -> bool {
    a & SYNC_ALL != 0 || expand_sync(a) & expand_sync(b) == expand_sync(b)
}

fn access_covers(a: u32, b: u32) -> bool {
    a == b
        || (a == ACCESS_COMMON && b != ACCESS_NO_ACCESS)
        || (a != ACCESS_NO_ACCESS && b != ACCESS_NO_ACCESS && b != ACCESS_COMMON && a & b == b)
}

fn merge_access(a: u32, b: u32) -> Option<u32> {
    if a == ACCESS_NO_ACCESS || b == ACCESS_NO_ACCESS {
        return None;
    }
    Some(if a == ACCESS_COMMON || b == ACCESS_COMMON { ACCESS_COMMON } else { a | b })
}

fn covers(a: GlobalBarrier, b: GlobalBarrier) -> bool {
    sync_covers(a.sync[0], b.sync[0])
        && sync_covers(a.sync[1], b.sync[1])
        && access_covers(a.access[0], b.access[0])
        && access_covers(a.access[1], b.access[1])
}

pub(crate) fn dedup_globals(kept: &mut Vec<GlobalBarrier>) {
    let before = kept.len();
    dedup_globals_with(kept, merge_on());
    tally::add(tally::GLOBALS_FOLDED, (before - kept.len()) as u64);
}

fn dedup_globals_with(kept: &mut Vec<GlobalBarrier>, merge: bool) {
    if kept.len() <= 1 {
        return;
    }
    if kept.contains(&ORDER_ALL) {
        kept.retain(|&g| has_split(g));
        kept.insert(0, ORDER_ALL);
        return;
    }
    if merge {
        let mut write = 0;
        for read in 0..kept.len() {
            let g = kept[read];
            let mut combined = false;
            if !has_split(g) {
                for prev in &mut kept[..write] {
                    if has_split(*prev) || prev.sync != g.sync {
                        continue;
                    }
                    if let (Some(a0), Some(a1)) =
                        (merge_access(prev.access[0], g.access[0]), merge_access(prev.access[1], g.access[1]))
                    {
                        let candidate = GlobalBarrier { sync: prev.sync, access: [a0, a1] };
                        if candidate.legal_as_global() {
                            *prev = candidate;
                            combined = true;
                            break;
                        }
                    }
                }
            }
            if !combined {
                kept[write] = g;
                write += 1;
            }
        }
        kept.truncate(write);
        let len = kept.len();
        if len <= 1 {
            return;
        }
        let covered = |kept: &[GlobalBarrier], i: usize| {
            let g = kept[i];
            !has_split(g)
                && (0..len).any(|j| {
                    let other = kept[j];
                    i != j && !has_split(other) && covers(other, g) && !(i < j && covers(g, other))
                })
        };
        if len <= 64 {
            let gone = (0..len).filter(|&i| covered(kept, i)).fold(0u64, |gone, i| gone | 1 << i);
            if gone != 0 {
                let mut at = 0;
                kept.retain(|_| {
                    let keep = gone & 1 << at == 0;
                    at += 1;
                    keep
                });
            }
        } else {
            let gone: Vec<bool> = (0..len).map(|i| covered(kept, i)).collect();
            let mut at = 0;
            kept.retain(|_| {
                let keep = !gone[at];
                at += 1;
                keep
            });
        }
        return;
    }
    let mut write = 0;
    for read in 0..kept.len() {
        let g = kept[read];
        if !kept[..write].contains(&g) {
            kept[write] = g;
            write += 1;
        }
    }
    kept.truncate(write);
}

fn texture_boundary(t: &TextureBarrier) -> bool {
    t.flags != 0
        || t.layout.contains(&LAYOUT_UNDEFINED)
        || t.access.contains(&ACCESS_NO_ACCESS)
        || t.sync.iter().any(|s| s & SYNC_SPLIT != 0)
}

fn adjacent_transition(a: &TextureBarrier, b: &TextureBarrier) -> Option<TextureBarrier> {
    if a.resource != b.resource
        || a.sync != b.sync
        || a.layout != b.layout
        || a.access != b.access
        || texture_boundary(a)
        || b.flags != 0
    {
        return None;
    }
    Some(TextureBarrier { sub: adjacent_range(a.sub, b.sub)?, ..*a })
}

pub(crate) fn adjacent_range(a: [u32; 6], b: [u32; 6]) -> Option<[u32; 6]> {
    if a[4..] != b[4..] || a[5] == 0 {
        return None;
    }
    let mut joined = a;
    let mut extended = false;
    for i in [0, 2] {
        let (x, n, y, m) = (a[i], a[i + 1], b[i], b[i + 1]);
        if n == 0 || m == 0 {
            return None;
        }
        if (x, n) == (y, m) {
            continue;
        }
        if extended || x.checked_add(n)? != y {
            return None;
        }
        y.checked_add(m)?;
        joined[i + 1] = n.checked_add(m)?;
        extended = true;
    }
    extended.then_some(joined)
}

fn transition_runs(textures: &[TextureBarrier], enabled: bool) -> Cow<'_, [TextureBarrier]> {
    if !enabled {
        return Cow::Borrowed(textures);
    }
    let Some(start) = textures.windows(2).position(|w| adjacent_transition(&w[0], &w[1]).is_some()) else {
        return Cow::Borrowed(textures);
    };
    let mut runs = Vec::with_capacity(textures.len());
    runs.extend_from_slice(&textures[..=start]);
    for &texture in &textures[start + 1..] {
        let mut next = texture;
        while let Some(joined) = runs.last().and_then(|tail| adjacent_transition(tail, &next)) {
            runs.pop();
            next = joined;
        }
        runs.push(next);
    }
    Cow::Owned(runs)
}

pub(crate) fn record_ordered(
    list: &ID3D12GraphicsCommandList7,
    globals: &[GlobalBarrier],
    textures: &[TextureBarrier],
    prefix: usize,
) {
    record_with_buffers(list, globals, textures, prefix, &[]);
}

fn record_with_buffers(
    list: &ID3D12GraphicsCommandList7,
    globals: &[GlobalBarrier],
    textures: &[TextureBarrier],
    prefix: usize,
    buffers: &[card_copy::BufferBarrier],
) {
    let cleaned = if compute_side::on_compute(list) { compute_side::cleaned(globals, textures) } else { None };
    let (globals, textures) = cleaned.as_ref().map_or((globals, textures), |c| (&c.globals, &c.textures));
    record_ordered_with(globals, textures, prefix, textures.len() > 1 && runs_on(), |groups| {
        if buffers.is_empty() {
            return unsafe { list.Barrier(groups) };
        }
        let mut all = [D3D12_BARRIER_GROUP::default(); 4];
        all[..groups.len()].copy_from_slice(groups);
        all[groups.len()] = card_copy::group(buffers);
        unsafe { list.Barrier(&all[..=groups.len()]) };
    });
}

fn record_ordered_with(
    globals: &[GlobalBarrier],
    textures: &[TextureBarrier],
    prefix: usize,
    runs: bool,
    emit: impl FnOnce(&[D3D12_BARRIER_GROUP]),
) {
    if globals.is_empty() && textures.is_empty() {
        return;
    }
    let (before, after) = textures.split_at(prefix.min(textures.len()));
    let before = transition_runs(before, runs);
    let after = transition_runs(after, runs);
    let joined = textures.len() - before.len() - after.len();
    if joined > 0 {
        tally::add(tally::RUNS_JOINED, joined as u64);
    }
    let texture_group = |run: &[TextureBarrier]| D3D12_BARRIER_GROUP {
        Type: D3D12_BARRIER_TYPE_TEXTURE,
        NumBarriers: run.len() as u32,
        Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: run.as_ptr().cast() },
    };
    let mut groups = [D3D12_BARRIER_GROUP::default(); 3];
    let mut count = 0;
    if !before.is_empty() {
        groups[count] = texture_group(&before);
        count += 1;
    }
    if !globals.is_empty() {
        groups[count] = D3D12_BARRIER_GROUP {
            Type: D3D12_BARRIER_TYPE_GLOBAL,
            NumBarriers: globals.len() as u32,
            Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: globals.as_ptr().cast() },
        };
        count += 1;
    }
    if !after.is_empty() {
        groups[count] = texture_group(&after);
        count += 1;
    }
    tally::add(tally::EMITTED, 1);
    emit(&groups[..count]);
}

#[derive(Clone, Default)]
pub(crate) struct Batch {
    globals: Vec<GlobalBarrier>,
    textures: Vec<TextureBarrier>,
    prefix: usize,
}

unsafe impl Send for Batch {}

fn subresources_overlap(a: [u32; 6], b: [u32; 6]) -> bool {
    if a[1] == 0 || b[1] == 0 {
        return a[1] != b[1] || a[0] == ALL_SUBRESOURCES || b[0] == ALL_SUBRESOURCES || a[0] == b[0];
    }
    let valid = |r: [u32; 6]| [0, 2, 4].into_iter().all(|i| r[i + 1] != 0 && r[i].checked_add(r[i + 1]).is_some());
    !valid(a) || !valid(b) || [0, 2, 4].into_iter().all(|i| a[i] < b[i] + b[i + 1] && b[i] < a[i] + a[i + 1])
}

pub(crate) fn overlap(a: &TextureBarrier, b: &TextureBarrier) -> bool {
    a.resource == b.resource && subresources_overlap(a.sub, b.sub)
}

pub(crate) fn can_move(globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> bool {
    globals.iter().all(|g| !has_split(*g) && !g.sync.contains(&SYNC_NONE) && !g.access.contains(&ACCESS_NO_ACCESS))
        && textures.iter().all(|t| !texture_boundary(t) && !t.sync.contains(&SYNC_NONE))
}

fn ordering_boundary(globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> bool {
    globals.iter().any(|&g| g == ORDER_ALL || has_split(g) || g.access.contains(&ACCESS_NO_ACCESS))
        || textures.iter().any(texture_boundary)
}

fn sync_may_chain(after: u32, before: u32) -> bool {
    const AGGREGATES: u32 = SYNC_ALL | SYNC_DRAW | SYNC_ALL_SHADING | SYNC_NON_PIXEL_SHADING;
    after != SYNC_NONE && before != SYNC_NONE && ((after | before) & AGGREGATES != 0 || after & before != 0)
}

fn repeats_pending(
    pending: &[TextureBarrier],
    prefix: usize,
    globals: bool,
    ahead: &[TextureBarrier],
    b: &TextureBarrier,
) -> bool {
    if b.layout[0] != b.layout[1] || texture_boundary(b) {
        return false;
    }
    let same =
        |a: &TextureBarrier| a.sync == b.sync && a.access == b.access && a.layout == b.layout && a.flags == b.flags;
    let mut last = None;
    for (at, a) in pending.iter().enumerate() {
        if a.resource != b.resource || !subresources_overlap(a.sub, b.sub) {
            continue;
        }
        if !same(a) {
            return false;
        }
        let names = a.sub == b.sub || (a.sub[0] == ALL_SUBRESOURCES && a.sub[1] == 0);
        if names && (!globals || at >= prefix) {
            last = Some(at);
        }
    }
    let Some(last) = last else { return false };
    pending[last + 1..].iter().chain(ahead).all(|c| same(c) || !sync_may_chain(c.sync[1], b.sync[0]))
}

fn mixed_hazard(textures: &[TextureBarrier], globals: &[GlobalBarrier]) -> bool {
    const BUFFER_ONLY: u32 = ACCESS_VERTEX_BUFFER | ACCESS_CONSTANT_BUFFER | ACCESS_INDEX_BUFFER | ACCESS_INDIRECT_ARGUMENT;
    const READS: u32 = BUFFER_ONLY
        | ACCESS_DEPTH_STENCIL_READ
        | ACCESS_SHADER_RESOURCE
        | ACCESS_COPY_SOURCE
        | ACCESS_RESOLVE_SOURCE
        | ACCESS_SHADING_RATE_SOURCE;
    let read = |access: u32| access != ACCESS_COMMON && access & !READS == 0;
    globals.iter().any(|g| {
        if g.access.iter().all(|&a| a != ACCESS_COMMON && a & !BUFFER_ONLY == 0) {
            return false;
        }
        !read(g.access[0]) || textures.iter().any(|t| !read(t.access[1]))
    })
}

impl Batch {
    pub(crate) fn new(globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> Self {
        Self { globals: globals.to_vec(), textures: textures.to_vec(), prefix: 0 }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.globals.is_empty() && self.textures.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        self.globals.clear();
        self.textures.clear();
        self.prefix = 0;
        if self.globals.capacity() > ENTRY_LIMIT as usize {
            self.globals = Vec::new();
        }
        if self.textures.capacity() > ENTRY_LIMIT as usize {
            self.textures = Vec::new();
        }
    }

    pub(crate) fn try_merge(&mut self, globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> bool {
        self.merge(globals, textures, mixed_on(), merge_on(), repeats_on())
    }

    #[cfg(test)]
    fn try_merge_with(&mut self, globals: &[GlobalBarrier], textures: &[TextureBarrier], mixed: bool, merge: bool) -> bool {
        self.merge(globals, textures, mixed, merge, false)
    }

    #[cfg(test)]
    fn try_merge_repeats(&mut self, globals: &[GlobalBarrier], textures: &[TextureBarrier], repeats: bool) -> bool {
        self.merge(globals, textures, false, true, repeats)
    }

    fn merge(
        &mut self,
        globals: &[GlobalBarrier],
        textures: &[TextureBarrier],
        mixed: bool,
        merge: bool,
        repeats: bool,
    ) -> bool {
        if globals.is_empty() && textures.is_empty() {
            return true;
        }
        if !self.is_empty() {
            if self.full() && globals == [ORDER_ALL] && textures.is_empty() {
                return true;
            }
            if ordering_boundary(&self.globals, &self.textures) || ordering_boundary(globals, textures) {
                return false;
            }
            let overlaps = |b: &TextureBarrier| {
                self.textures.iter().any(|a| a.resource == b.resource && subresources_overlap(a.sub, b.sub))
            };
            if textures.iter().any(overlaps) {
                if !repeats
                    || !globals.is_empty()
                    || !textures.iter().enumerate().filter(|(_, b)| overlaps(b)).all(|(at, b)| {
                        repeats_pending(&self.textures, self.prefix, !self.globals.is_empty(), &textures[..at], b)
                    })
                {
                    return false;
                }
                let pending = self.textures.len();
                let mut left_out = 0u64;
                for b in textures {
                    if self.textures[..pending]
                        .iter()
                        .any(|a| a.resource == b.resource && subresources_overlap(a.sub, b.sub))
                    {
                        left_out += 1;
                    } else {
                        self.textures.push(*b);
                    }
                }
                tally::add(tally::REPEATS_LEFT_OUT, left_out);
                return true;
            }
            if !self.textures.is_empty() && !globals.is_empty() {
                if !mixed
                    || (!self.globals.is_empty() && self.prefix != self.textures.len())
                    || mixed_hazard(&self.textures, globals)
                {
                    return false;
                }
                self.prefix = self.textures.len();
            }
        }
        if !globals.is_empty() {
            let had_globals = !self.globals.is_empty();
            self.globals.extend_from_slice(globals);
            if had_globals {
                let before = self.globals.len();
                dedup_globals_with(&mut self.globals, merge);
                tally::add(tally::GLOBALS_FOLDED, (before - self.globals.len()) as u64);
            }
        }
        self.textures.extend_from_slice(textures);
        true
    }

    pub(crate) fn full(&self) -> bool {
        self.textures.is_empty() && self.globals == [ORDER_ALL]
    }

    pub(crate) fn record(&self, list: &ID3D12GraphicsCommandList7) {
        crate::diag::card_time::waited(list, || super::stages::waits(&self.globals, &self.textures));
        record_ordered(list, &self.globals, &self.textures, self.prefix);
    }
}

#[derive(Clone, Default)]
pub(crate) struct Held {
    batch: Batch,
    pins: Vec<ID3D12Resource>,
}

unsafe impl Send for Held {}

impl Held {
    pub(crate) fn new(globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> Self {
        let mut held = Self { batch: Batch::new(globals, textures), pins: Vec::new() };
        held.pin(textures);
        held
    }

    fn pin(&mut self, textures: &[TextureBarrier]) {
        self.pins
            .extend(textures.iter().filter_map(|t| unsafe { ID3D12Resource::from_raw_borrowed(&t.resource) }.cloned()));
    }

    pub(crate) fn merge(&mut self, globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> bool {
        let joined = !self.batch.is_empty();
        if !self.batch.try_merge(globals, textures) {
            return false;
        }
        self.pin(textures);
        if joined {
            tally::add(tally::MERGED, 1);
        }
        true
    }

    pub(crate) fn absorb(&mut self, other: &Held) -> bool {
        if other.batch.prefix != 0 {
            if !self.batch.is_empty() {
                return false;
            }
            self.clone_from(other);
            return true;
        }
        self.merge(&other.batch.globals, &other.batch.textures)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.batch.is_empty()
    }

    pub(crate) fn parts(&self) -> (&[GlobalBarrier], &[TextureBarrier]) {
        (&self.batch.globals, &self.batch.textures)
    }

    pub(crate) fn record(&self, list: &ID3D12GraphicsCommandList7) {
        self.batch.record(list);
    }

    pub(crate) fn record_and_give_back(&self, list: &ID3D12GraphicsCommandList7, written: &[card_copy::BufferBarrier]) {
        let Batch { globals, textures, prefix } = &self.batch;
        crate::diag::card_time::waited(list, || super::stages::waits(globals, textures));
        record_with_buffers(list, globals, textures, *prefix, written);
    }

    pub(crate) fn clear(&mut self) {
        self.batch.clear();
        self.pins.clear();
    }
}

pub(crate) mod tally {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    pub(crate) const TITLE_CALLS: usize = 0;
    pub(crate) const ASKED: usize = 1;
    pub(crate) const EMITTED: usize = 2;
    pub(crate) const MERGED: usize = 3;
    pub(crate) const GLOBALS_FOLDED: usize = 4;
    pub(crate) const READS_SKIPPED: usize = 5;
    pub(crate) const RUNS_JOINED: usize = 6;
    pub(crate) const REPEATS_LEFT_OUT: usize = 7;
    pub(crate) const STAGES_NARROWED: usize = 8;
    pub(crate) const CLAMP_PRELUDES: usize = 9;
    pub(crate) const CLAMP_WAITS_SAVED: usize = 10;
    pub(crate) const KEPT_WAITS: usize = 11;
    const LEN: usize = 12;
    const LINE_EVERY: u64 = 5;

    static TOTALS: [AtomicU64; LEN] = [const { AtomicU64::new(0) }; LEN];

    #[inline]
    pub(crate) fn add(at: usize, n: u64) {
        if n != 0 {
            TOTALS[at].fetch_add(n, Relaxed);
        }
    }

    pub(crate) fn second(frames: f64) {
        static CALLS: AtomicU64 = AtomicU64::new(0);
        static FRAMES: AtomicU64 = AtomicU64::new(0);
        FRAMES.fetch_add(frames as u64, Relaxed);
        if !(CALLS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
            return;
        }
        let frames = FRAMES.swap(0, Relaxed).max(1) as f64;
        let t = TOTALS.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames);
        if t[TITLE_CALLS] == 0.0 && t[EMITTED] == 0.0 {
            return;
        }
        tracing::info!(
            target: "coroq_gpu::host",
            "barriers a frame: {:.1} title barrier calls, {:.1} barrier calls handed to the host lists, {:.1} host Barrier \
             calls recorded; {:.1} calls merged into the call before them, {:.1} global entries folded, {:.1} read-to-read \
             texture entries left out, {:.1} texture entries joined into runs, {:.1} repeats of a pending batch left out, \
             {:.1} title entries given a narrower SyncBefore, {:.1} clamp waits saved in {:.1} clamp preludes, {:.1} \
             title calls that wait for the contents kept alone \
             (merging {}, layer waits {}, mixed groups {}, merge of globals {}, reads left out {}, runs {}, repeats {}, \
             stage prune {}, clamp groups {})",
            t[TITLE_CALLS],
            t[ASKED],
            t[EMITTED],
            t[MERGED],
            t[GLOBALS_FOLDED],
            t[READS_SKIPPED],
            t[RUNS_JOINED],
            t[REPEATS_LEFT_OUT],
            t[STAGES_NARROWED],
            t[CLAMP_WAITS_SAVED],
            t[CLAMP_PRELUDES],
            t[KEPT_WAITS],
            u8::from(super::list_on()),
            u8::from(super::layer_on()),
            u8::from(super::mixed_on()),
            u8::from(super::merge_on()),
            u8::from(super::skip_reads_on()),
            u8::from(super::runs_on()),
            u8::from(super::repeats_on()),
            u8::from(super::super::stages::on()),
            u8::from(crate::submission::indirect::group::on()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        ACCESS_COPY_DEST, ACCESS_UNORDERED_ACCESS, DISPATCH_TO_DISPATCH, LAYOUT_COMMON, LAYOUT_COPY_DEST,
        LAYOUT_DIRECT_COMMON, LAYOUT_RENDER_TARGET, LAYOUT_UNORDERED_ACCESS, SYNC_COPY, SYNC_EXECUTE_INDIRECT, WHOLE,
    };
    use super::*;

    const ACCESS_DEPTH_STENCIL_WRITE: u32 = 0x20;

    fn transition(mip: u32, slice: u32) -> TextureBarrier {
        TextureBarrier {
            sync: [SYNC_COMPUTE_SHADING; 2],
            access: [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE],
            layout: [20, 21],
            resource: std::ptr::null_mut(),
            sub: [mip, 1, slice, 1, 0, 1],
            flags: 0,
        }
    }

    fn in_range(shape: [u32; 3], sub: [u32; 6], index: u32) -> bool {
        let [mips, slices, _] = shape;
        let (mip, slice, plane) = (index % mips, (index / mips) % slices, index / (mips * slices));
        if sub[1] == 0 {
            return sub[0] == ALL_SUBRESOURCES || sub[0] == index;
        }
        (sub[0]..sub[0] + sub[1]).contains(&mip)
            && (sub[2]..sub[2] + sub[3]).contains(&slice)
            && (sub[4]..sub[4] + sub[5]).contains(&plane)
    }

    fn merged(batches: &[Batch], mixed: bool) -> Vec<Batch> {
        let mut out = Vec::new();
        let mut pending = Batch::default();
        for batch in batches.iter().filter(|b| !b.is_empty()) {
            if !pending.try_merge_with(&batch.globals, &batch.textures, mixed, true) {
                out.push(std::mem::take(&mut pending));
                assert!(pending.try_merge_with(&batch.globals, &batch.textures, mixed, true));
            }
        }
        if !pending.is_empty() {
            out.push(pending);
        }
        out
    }

    #[test]
    fn clearing_a_pending_batch_reuses_storage_without_replaying_stale_barriers() {
        let mut batch = Batch::new(&[ORDER_ALL], &[transition(0, 0)]);
        let capacity = (batch.globals.capacity(), batch.textures.capacity());
        batch.clear();
        assert!(batch.is_empty());
        assert_eq!((batch.globals.capacity(), batch.textures.capacity()), capacity);
        assert!(batch.try_merge_with(&[], &[transition(1, 0)], false, true));
        assert!(batch.globals.is_empty());
        assert_eq!(batch.textures.len(), 1);
        assert_eq!(batch.textures[0].sub, transition(1, 0).sub);
        batch.globals.reserve(ENTRY_LIMIT as usize + 1);
        batch.textures.reserve(ENTRY_LIMIT as usize + 1);
        batch.clear();
        assert_eq!((batch.globals.capacity(), batch.textures.capacity()), (0, 0));
    }

    #[test]
    fn transition_runs_join_only_complete_mip_and_slice_rectangles() {
        let input = [transition(1, 2), transition(2, 2), transition(1, 3), transition(2, 3), transition(1, 4)];
        let off = transition_runs(&input, false);
        assert_eq!(off.as_ptr(), input.as_ptr());
        let runs = transition_runs(&input, true);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].sub, [1, 2, 2, 2, 0, 1]);
        assert_eq!(runs[1].sub, input[4].sub);
        for sub in 0..60 {
            let count = |entries: &[TextureBarrier]| entries.iter().filter(|t| in_range([6, 5, 2], t.sub, sub)).count();
            assert_eq!(count(&runs), count(&input));
        }
        let slices = [transition(2, 3), transition(2, 4), transition(2, 5)];
        assert_eq!(transition_runs(&slices, true)[0].sub, [2, 1, 3, 3, 0, 1]);
    }

    #[test]
    fn transition_runs_never_bridge_gaps_scopes_or_ambiguous_ranges() {
        let first = transition(0, 0);
        let next = transition(1, 0);
        for other in [
            first,
            transition(2, 0),
            transition(1, 1),
            TextureBarrier { layout: [20, 22], ..next },
            TextureBarrier { access: [ACCESS_COMMON; 2], ..next },
            TextureBarrier { sync: [SYNC_ALL; 2], ..next },
            TextureBarrier { resource: std::ptr::dangling_mut(), ..next },
            TextureBarrier { flags: 1, ..next },
            TextureBarrier { sub: WHOLE, ..next },
            TextureBarrier { sub: [1, 0, 0, 0, 0, 0], ..next },
            TextureBarrier { sub: [1, 1, 0, 1, 1, 1], ..next },
            TextureBarrier { sub: [1, u32::MAX, 0, 1, 0, 1], ..next },
        ] {
            let input = [first, other];
            let unchanged = transition_runs(&input, true);
            assert_eq!(unchanged.as_ptr(), input.as_ptr());
        }
        let split = [first, next].map(|t| TextureBarrier { sync: [SYNC_COMPUTE_SHADING, SYNC_SPLIT], ..t });
        assert_eq!(transition_runs(&split, true).len(), 2);
    }

    #[test]
    fn consecutive_batches_split_at_any_overlapping_transition_and_keep_order() {
        let first = transition(0, 0);
        let other = TextureBarrier { resource: std::ptr::dangling_mut(), ..first };
        let chained = TextureBarrier { layout: [21, 22], ..first };
        let input = [
            Batch::new(&[], &[first]),
            Batch::default(),
            Batch::new(&[], &[transition(1, 0), other]),
            Batch::new(&[], &[chained]),
            Batch::new(&[], &[transition(0, 1)]),
        ];
        let out = merged(&input, false);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].textures.len(), 3);
        assert_eq!(out[0].textures[2].resource, other.resource);
        assert_eq!(out[1].textures.len(), 2);
        assert_eq!(out[1].textures[0].layout, chained.layout);
        let range = [2, 3, 1, 2, 0, 1];
        for sub in [WHOLE, [0; 6], [4, 2, 2, 2, 0, 1], [7, 1, 5, 0, 0, 1]] {
            assert!(subresources_overlap(range, sub));
            assert!(subresources_overlap(sub, range));
        }
        for sub in [[5, 1, 1, 2, 0, 1], [2, 3, 3, 1, 0, 1], [2, 3, 1, 2, 1, 1]] {
            assert!(!subresources_overlap(range, sub));
        }
        assert!(!subresources_overlap([0; 6], [1, 0, 0, 0, 0, 0]));
        assert!(subresources_overlap([0; 6], [u32::MAX, 0, 0, 1, 0, 1]));
    }

    #[test]
    fn coalescing_deduplicates_globals_without_subsuming_common() {
        let common = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_COMMON; 2] };
        let specific = GlobalBarrier { sync: [SYNC_ALL_SHADING; 2], access: [ACCESS_SHADER_RESOURCE; 2] };
        for order in [[common, specific], [specific, common]] {
            let mut pending = Batch::default();
            for g in [order[0], order[1], order[0]] {
                assert!(pending.try_merge_with(&[g], &[], false, true));
            }
            assert_eq!(pending.globals, order);
        }
        let full = Batch::new(&[ORDER_ALL], &[]);
        let out = merged(&[full.clone(), full], false);
        assert_eq!(out.len(), 1);
        assert!(out[0].full());
    }

    #[test]
    fn split_discard_and_explicit_ordering_boundaries_survive_coalescing() {
        let a = transition(0, 0);
        let b = transition(1, 0);
        let plain = Batch::new(&[], &[a]);
        let global = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS; 2] };
        let split = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING, SYNC_SPLIT], ..global };
        for fence in [
            Batch::new(&[ORDER_ALL], &[]),
            Batch::new(&[split], &[]),
            Batch::new(&[], &[TextureBarrier { sync: split.sync, ..b }]),
            Batch::new(&[], &[TextureBarrier { flags: 1, ..b }]),
            Batch::new(&[], &[TextureBarrier { layout: [LAYOUT_UNDEFINED, 21], ..b }]),
            Batch::new(&[], &[TextureBarrier { access: [ACCESS_NO_ACCESS, ACCESS_SHADER_RESOURCE], ..b }]),
        ] {
            assert_eq!(merged(&[plain.clone(), fence, plain.clone()], true).len(), 3);
        }
        let mut pending = plain;
        assert!(!pending.try_merge_with(&[global], &[b], false, true));
        assert!(pending.globals.is_empty());
        assert_eq!(pending.textures.len(), 1);
        pending.clear();
        assert!(pending.try_merge_with(&[global], &[b], false, true));
    }

    #[test]
    fn mixed_groups_keep_native_order_masks_and_transition_run_boundaries() {
        let a = transition(0, 0);
        let b = transition(1, 0);
        let g = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING, SYNC_PIXEL_SHADING], access: [ACCESS_SHADER_RESOURCE; 2] };
        let mut pending = Batch::new(&[], &[a]);
        assert!(!pending.try_merge_with(&[g], &[], false, true));
        assert!(pending.try_merge_with(&[g], &[], true, true));
        assert!(pending.try_merge_with(&[g], &[], true, true));
        assert_eq!(pending.globals, [g]);
        assert_eq!(pending.prefix, 1);
        record_ordered_with(&pending.globals, &pending.textures, pending.prefix, true, |groups| {
            assert_eq!(groups.len(), 2);
            assert_eq!(groups[0].Type, D3D12_BARRIER_TYPE_TEXTURE);
            assert_eq!(groups[1].Type, D3D12_BARRIER_TYPE_GLOBAL);
        });

        pending.clear();
        assert_eq!(pending.prefix, 0);
        assert!(pending.try_merge_with(&[], &[a], true, true));
        assert!(pending.try_merge_with(&[g], &[b], true, true));
        assert!(!pending.try_merge_with(&[g], &[], true, true), "cannot fold across a second transition");
        record_ordered_with(&pending.globals, &pending.textures, pending.prefix, true, |groups| {
            assert_eq!(groups.len(), 3);
            assert!(groups.iter().all(|group| group.NumBarriers == 1));
            assert_eq!(groups[1].Type, D3D12_BARRIER_TYPE_GLOBAL);
            assert_eq!(unsafe { *groups[1].Anonymous.pGlobalBarriers.cast::<GlobalBarrier>() }, g);
            for (group, expected) in [(&groups[0], a), (&groups[2], b)] {
                assert_eq!(group.Type, D3D12_BARRIER_TYPE_TEXTURE);
                let entry = unsafe { *group.Anonymous.pTextureBarriers.cast::<TextureBarrier>() };
                assert_eq!(
                    (entry.sync, entry.access, entry.layout, entry.sub),
                    (expected.sync, expected.access, expected.layout, expected.sub)
                );
            }
        });
        let read_first = TextureBarrier { access: [ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS], layout: [21, 20], ..a };
        let mut reverse = Batch::new(&[g], &[]);
        assert!(reverse.try_merge_with(&[], &[read_first], true, true));
        record_ordered_with(&reverse.globals, &reverse.textures, reverse.prefix, true, |groups| {
            assert_eq!(groups.len(), 2);
            assert_eq!(groups[0].Type, D3D12_BARRIER_TYPE_GLOBAL);
            assert_eq!(groups[1].Type, D3D12_BARRIER_TYPE_TEXTURE);
        });
        assert!(!reverse.try_merge_with(&[g], &[], true, true));
        let input = [Batch::new(&[], &[a]), Batch::new(&[g], &[])];
        assert_eq!(merged(&input, true).len(), 1);
        assert_eq!(merged(&input, false).len(), 2);
    }

    #[test]
    fn mixed_groups_reject_raw_war_waw_and_unknown_access_in_texture_first_and_preserve_g_then_t() {
        let read = ACCESS_SHADER_RESOURCE;
        let write = ACCESS_UNORDERED_ACCESS;
        for first in [read, write, ACCESS_COMMON, ACCESS_NO_ACCESS, 0x4000_0000] {
            for second in [read, write, ACCESS_COMMON, ACCESS_NO_ACCESS, 0x4000_0000] {
                let mut t = transition(0, 0);
                let mut g = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [read; 2] };
                t.access[1] = first;
                g.access[0] = second;
                let mut pending = Batch::new(&[], &[t]);
                let merged = pending.try_merge_with(&[g], &[], true, true);
                assert_eq!(merged, first == read && second == read, "T->G {first:x} {second:x}");
                if !merged {
                    assert_eq!(pending.prefix, 0);
                    assert!(pending.globals.is_empty());
                    assert!(!pending.textures.is_empty());
                }
            }
        }
        for mixed in [false, true] {
            let g = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [write, read] };
            let mut t = transition(0, 0);
            t.access = [write, read];
            let mut pending = Batch::new(&[g], &[]);
            assert!(pending.try_merge_with(&[], &[t], mixed, true), "G->T parity mixed={mixed}");
            assert_eq!(pending.prefix, 0);
        }
    }

    #[test]
    fn mixed_groups_respect_splits_discard_full_and_overlapping_layouts() {
        let a = transition(0, 0);
        let g = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_CONSTANT_BUFFER; 2] };
        for side in 0..2 {
            let mut split = g;
            split.sync[side] = SYNC_SPLIT;
            let mut no_access = g;
            no_access.access[side] = ACCESS_NO_ACCESS;
            for fence in [ORDER_ALL, split, no_access] {
                assert!(!Batch::new(&[], &[a]).try_merge_with(&[fence], &[], true, true));
                assert!(!Batch::new(&[fence], &[]).try_merge_with(&[], &[a], true, true));
            }
            let mut undefined = a;
            undefined.layout[side] = LAYOUT_UNDEFINED;
            let mut inactive = a;
            inactive.access[side] = ACCESS_NO_ACCESS;
            for fence in [undefined, inactive, TextureBarrier { sync: split.sync, ..a }, TextureBarrier { flags: 1, ..a }] {
                assert!(!Batch::new(&[], &[fence]).try_merge_with(&[g], &[], true, true));
                assert!(!Batch::new(&[g], &[]).try_merge_with(&[], &[fence], true, true));
            }
        }
        let mut pending = Batch::new(&[], &[a]);
        for sub in [a.sub, WHOLE, [0, 2, 0, 1, 0, 1]] {
            assert!(!pending.try_merge_with(&[g], &[TextureBarrier { sub, layout: [21, 20], ..a }], true, true));
            assert!(pending.globals.is_empty() && pending.prefix == 0);
        }
        assert!(pending.try_merge_with(&[g], &[], true, true));
        assert!(!pending.try_merge_with(&[], &[a], true, true));
    }

    #[test]
    fn expand_sync_covers_draw_and_all_shading_aggregates() {
        let draw = expand_sync(SYNC_DRAW);
        for bit in [SYNC_INDEX_INPUT, SYNC_VERTEX_SHADING, SYNC_PIXEL_SHADING, SYNC_DEPTH_STENCIL, SYNC_RENDER_TARGET] {
            assert_ne!(draw & bit, 0, "DRAW must supersede {bit:#x}");
        }
        assert_eq!(draw & SYNC_COMPUTE_SHADING, 0, "DRAW must not claim compute shading");
        let shading = expand_sync(SYNC_ALL_SHADING);
        for bit in [SYNC_VERTEX_SHADING, SYNC_PIXEL_SHADING, SYNC_COMPUTE_SHADING] {
            assert_ne!(shading & bit, 0, "ALL_SHADING must supersede {bit:#x}");
        }
        assert_eq!(shading & SYNC_DEPTH_STENCIL, 0, "ALL_SHADING must not claim depth-stencil");
        assert_eq!(expand_sync(SYNC_COPY), SYNC_COPY);
        assert_ne!(expand_sync(SYNC_SPLIT | SYNC_COMPUTE_SHADING) & SYNC_SPLIT, 0);
    }

    #[test]
    fn sync_and_access_covers_are_conservative() {
        assert!(sync_covers(SYNC_ALL, SYNC_COPY));
        assert!(sync_covers(SYNC_DRAW, SYNC_VERTEX_SHADING));
        assert!(sync_covers(SYNC_ALL_SHADING, SYNC_COMPUTE_SHADING));
        assert!(sync_covers(SYNC_COMPUTE_SHADING, SYNC_COMPUTE_SHADING));
        assert!(!sync_covers(SYNC_COMPUTE_SHADING, SYNC_ALL_SHADING));
        assert!(!sync_covers(SYNC_VERTEX_SHADING | SYNC_PIXEL_SHADING, SYNC_ALL_SHADING));
        assert!(access_covers(ACCESS_COMMON, ACCESS_UNORDERED_ACCESS | ACCESS_SHADER_RESOURCE));
        assert!(access_covers(ACCESS_UNORDERED_ACCESS | ACCESS_SHADER_RESOURCE, ACCESS_SHADER_RESOURCE));
        assert!(!access_covers(ACCESS_COMMON, ACCESS_NO_ACCESS));
        assert!(!access_covers(ACCESS_UNORDERED_ACCESS, ACCESS_NO_ACCESS));
        assert!(access_covers(ACCESS_NO_ACCESS, ACCESS_NO_ACCESS));
        assert!(!access_covers(ACCESS_NO_ACCESS, ACCESS_UNORDERED_ACCESS));
        assert!(!access_covers(ACCESS_SHADER_RESOURCE, ACCESS_COMMON));
        assert!(access_covers(ACCESS_COMMON, ACCESS_COMMON));
        assert_eq!(merge_access(ACCESS_NO_ACCESS, ACCESS_SHADER_RESOURCE), None);
        assert_eq!(merge_access(ACCESS_SHADER_RESOURCE, ACCESS_NO_ACCESS), None);
        assert_eq!(merge_access(ACCESS_COMMON, ACCESS_SHADER_RESOURCE), Some(ACCESS_COMMON));
        assert_eq!(
            merge_access(ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE),
            Some(ACCESS_UNORDERED_ACCESS | ACCESS_SHADER_RESOURCE)
        );
    }

    #[test]
    fn dedup_globals_merges_same_sync_and_prunes_subsumed_safely() {
        let g1 = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE] };
        let g2 = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_SHADER_RESOURCE, ACCESS_COPY_SOURCE] };
        let g3 = GlobalBarrier { sync: [SYNC_ALL_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE] };
        let no_acc = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_NO_ACCESS, ACCESS_SHADER_RESOURCE] };
        let incompatible =
            GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_DEPTH_STENCIL_WRITE, ACCESS_DEPTH_STENCIL_WRITE] };

        let mut mergeable = vec![g1, g2];
        dedup_globals_with(&mut mergeable, true);
        assert_eq!(
            mergeable,
            vec![GlobalBarrier {
                sync: [SYNC_COMPUTE_SHADING; 2],
                access: [ACCESS_UNORDERED_ACCESS | ACCESS_SHADER_RESOURCE, ACCESS_SHADER_RESOURCE | ACCESS_COPY_SOURCE],
            }]
        );

        let mut preserve = vec![g1, no_acc, incompatible];
        dedup_globals_with(&mut preserve, true);
        assert_eq!(preserve, vec![g1, no_acc, incompatible]);

        let mut subsumed = vec![g1, g3];
        dedup_globals_with(&mut subsumed, true);
        assert_eq!(subsumed, vec![g3]);
    }

    #[test]
    fn dedup_globals_subsumes_via_aggregates_and_common() {
        let narrow =
            GlobalBarrier { sync: [SYNC_VERTEX_SHADING, SYNC_PIXEL_SHADING], access: [ACCESS_SHADER_RESOURCE; 2] };
        let draw = GlobalBarrier { sync: [SYNC_DRAW; 2], access: [ACCESS_SHADER_RESOURCE; 2] };
        let mut via_draw = vec![narrow, draw];
        dedup_globals_with(&mut via_draw, true);
        assert_eq!(via_draw, vec![draw]);

        let specific =
            GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE] };
        let common = GlobalBarrier { sync: [SYNC_ALL_SHADING; 2], access: [ACCESS_COMMON; 2] };
        let mut via_common = vec![specific, common];
        dedup_globals_with(&mut via_common, true);
        assert_eq!(via_common, vec![common]);

        let shading = GlobalBarrier { sync: [SYNC_ALL_SHADING; 2], access: [ACCESS_SHADER_RESOURCE; 2] };
        let compute = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_COMMON; 2] };
        for order in [[shading, compute], [compute, shading]] {
            let mut kept = order.to_vec();
            dedup_globals_with(&mut kept, true);
            assert_eq!(kept, order);
        }

        let half = GlobalBarrier { sync: [SYNC_ALL_SHADING, SYNC_COPY], access: [ACCESS_COMMON; 2] };
        let mut not_covered = vec![specific, half];
        dedup_globals_with(&mut not_covered, true);
        assert_eq!(not_covered, vec![specific, half]);
    }

    #[test]
    fn dedup_globals_preserves_no_access_and_split_entries() {
        let no_acc = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_NO_ACCESS, ACCESS_SHADER_RESOURCE] };
        let common = GlobalBarrier { sync: [SYNC_ALL; 2], access: [ACCESS_COMMON, ACCESS_SHADER_RESOURCE] };
        let mut keep_no_access = vec![no_acc, common];
        dedup_globals_with(&mut keep_no_access, true);
        assert_eq!(keep_no_access, vec![no_acc, common]);

        let split_a = GlobalBarrier {
            sync: [SYNC_COMPUTE_SHADING, SYNC_SPLIT],
            access: [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE],
        };
        let split_b =
            GlobalBarrier { sync: [SYNC_COMPUTE_SHADING, SYNC_SPLIT], access: [ACCESS_SHADER_RESOURCE, ACCESS_COPY_SOURCE] };
        let broad = GlobalBarrier { sync: [SYNC_ALL_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE] };
        let narrow =
            GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE] };
        let mut splits = vec![split_a, split_b];
        dedup_globals_with(&mut splits, true);
        assert_eq!(splits, vec![split_a, split_b]);
        let mut split_beside_broad = vec![split_a, broad];
        dedup_globals_with(&mut split_beside_broad, true);
        assert_eq!(split_beside_broad, vec![split_a, broad]);
        let mut split_not_coverer = vec![narrow, split_a];
        dedup_globals_with(&mut split_not_coverer, true);
        assert_eq!(split_not_coverer, vec![narrow, split_a]);
        let mut full_with_split = vec![narrow, ORDER_ALL, split_a];
        dedup_globals_with(&mut full_with_split, true);
        assert_eq!(full_with_split, vec![ORDER_ALL, split_a]);
    }

    #[test]
    fn merge_off_keeps_exact_duplicate_removal_and_full_collapse_beside_splits() {
        let g1 = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE] };
        let g2 = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_SHADER_RESOURCE, ACCESS_COPY_SOURCE] };
        let mut off = vec![g1, g2, g1];
        dedup_globals_with(&mut off, false);
        assert_eq!(off, vec![g1, g2]);
        let split = GlobalBarrier {
            sync: [SYNC_COMPUTE_SHADING, SYNC_SPLIT],
            access: [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE],
        };
        let mut off_full = vec![g1, ORDER_ALL, g2, split];
        dedup_globals_with(&mut off_full, false);
        assert_eq!(off_full, vec![ORDER_ALL, split]);
        let mut off_full_split_first = vec![split, g1, ORDER_ALL];
        dedup_globals_with(&mut off_full_split_first, false);
        assert_eq!(off_full_split_first, vec![ORDER_ALL, split]);
    }

    #[test]
    fn dedup_globals_removes_duplicates_and_collapses_under_full() {
        let a = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE] };
        let b = GlobalBarrier {
            sync: [SYNC_COMPUTE_SHADING, SYNC_EXECUTE_INDIRECT],
            access: [ACCESS_UNORDERED_ACCESS, ACCESS_INDIRECT_ARGUMENT],
        };
        for merge in [false, true] {
            let mut kept = vec![a, a, b, a, b];
            dedup_globals_with(&mut kept, merge);
            assert_eq!(kept, vec![a, b]);
            let mut with_full = vec![a, ORDER_ALL, b];
            dedup_globals_with(&mut with_full, merge);
            assert_eq!(with_full, vec![ORDER_ALL]);
            let mut single = vec![a];
            dedup_globals_with(&mut single, merge);
            assert_eq!(single, vec![a]);
        }
    }

    #[test]
    fn mutual_coverage_globals_keep_earliest_in_both_orders() {
        let a = GlobalBarrier { sync: [0x1000; 2], access: [ACCESS_UNORDERED_ACCESS; 2] };
        let b = GlobalBarrier { sync: [0x1080; 2], access: [ACCESS_UNORDERED_ACCESS; 2] };
        let mut ab = vec![a, b];
        dedup_globals_with(&mut ab, true);
        assert_eq!(ab, vec![a]);
        let mut ba = vec![b, a];
        dedup_globals_with(&mut ba, true);
        assert_eq!(ba, vec![b]);
    }

    #[test]
    fn read_after_read_in_one_read_only_layout_orders_nothing() {
        assert!(is_noop_rar_texture(LAYOUT_GENERIC_READ, LAYOUT_GENERIC_READ, 0, false));
        assert!(is_noop_rar_texture(LAYOUT_SHADER_RESOURCE, LAYOUT_SHADER_RESOURCE, 0, false));
        assert!(is_noop_rar_texture(LAYOUT_DEPTH_STENCIL_READ, LAYOUT_DEPTH_STENCIL_READ, 0, false));
        assert!(is_noop_rar_texture(LAYOUT_COPY_SOURCE, LAYOUT_COPY_SOURCE, 0, false));
        assert!(is_noop_rar_texture(LAYOUT_DIRECT_GENERIC_READ, LAYOUT_DIRECT_GENERIC_READ, 0, false));
        assert!(!is_noop_rar_texture(LAYOUT_COMMON, LAYOUT_COMMON, 0, false));
        assert!(!is_noop_rar_texture(LAYOUT_UNORDERED_ACCESS, LAYOUT_UNORDERED_ACCESS, 0, false));
        assert!(!is_noop_rar_texture(4, 4, 0, false));
        assert!(!is_noop_rar_texture(LAYOUT_COPY_DEST, LAYOUT_COPY_DEST, 0, false));
        assert!(!is_noop_rar_texture(LAYOUT_GENERIC_READ, LAYOUT_GENERIC_READ, 1, false));
        assert!(!is_noop_rar_texture(LAYOUT_GENERIC_READ, LAYOUT_GENERIC_READ, 0, true));
        assert!(!is_noop_rar_texture(LAYOUT_GENERIC_READ, LAYOUT_COPY_SOURCE, 0, false));
        assert!(!is_noop_rar_texture(LAYOUT_UNDEFINED, LAYOUT_UNDEFINED, 0, false));
    }

    fn read_barrier(resource: usize, after: u32) -> TextureBarrier {
        TextureBarrier {
            sync: [SYNC_PIXEL_SHADING, after],
            access: [ACCESS_SHADER_RESOURCE; 2],
            layout: [LAYOUT_SHADER_RESOURCE; 2],
            resource: resource as *mut core::ffi::c_void,
            sub: WHOLE,
            flags: 0,
        }
    }

    #[test]
    fn repeat_barriers_join_the_pending_batch_left_out() {
        let a = read_barrier(1, SYNC_PIXEL_SHADING);
        let mut off = Batch::new(&[], &[a]);
        assert!(!off.try_merge_repeats(&[], &[a], false), "off: the overlap keeps two calls");
        let mut batch = Batch::new(&[], &[a]);
        assert!(batch.try_merge_repeats(&[], &[a], true));
        assert_eq!(batch.textures.len(), 1);
        let one = TextureBarrier { sub: [3, 0, 0, 0, 0, 0], ..a };
        assert!(batch.try_merge_repeats(&[], &[one], true));
        assert_eq!(batch.textures.len(), 1);
        let other = read_barrier(2, SYNC_COMPUTE_SHADING);
        assert!(batch.try_merge_repeats(&[], &[other, a], true));
        assert_eq!(batch.textures.len(), 2);
        assert!(batch.textures[1].resource == other.resource);
    }

    #[test]
    fn repeat_barriers_never_drop_transitions_scopes_or_boundaries() {
        let a = read_barrier(1, SYNC_PIXEL_SHADING);
        let refused = |pending: &[TextureBarrier], incoming: &[TextureBarrier], globals: &[GlobalBarrier]| {
            let mut batch = Batch::new(&[], pending);
            let before = batch.textures.len();
            let joined = batch.try_merge_repeats(globals, incoming, true);
            assert_eq!(batch.textures.len(), before, "a refused merge leaves the batch intact");
            !joined
        };
        let into = TextureBarrier { layout: [super::super::LAYOUT_RENDER_TARGET, LAYOUT_SHADER_RESOURCE], ..a };
        assert!(refused(&[into], &[a], &[]));
        assert!(refused(&[into], &[into], &[]));
        assert!(refused(&[a], &[TextureBarrier { sync: [SYNC_COMPUTE_SHADING, SYNC_PIXEL_SHADING], ..a }], &[]));
        assert!(refused(&[a], &[TextureBarrier { access: [ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS], ..a }], &[]));
        assert!(refused(&[a], &[TextureBarrier { flags: 1, ..a }], &[]));
        assert!(refused(&[TextureBarrier { sub: [3, 0, 0, 0, 0, 0], ..a }], &[a], &[]));
        let wait = GlobalBarrier { sync: [SYNC_PIXEL_SHADING; 2], access: [ACCESS_SHADER_RESOURCE; 2] };
        assert!(refused(&[a], &[a], &[wait]));
    }

    #[test]
    fn repeat_barriers_keep_chains_through_barriers_between() {
        let a = read_barrier(1, SYNC_PIXEL_SHADING);
        for after in [SYNC_PIXEL_SHADING, SYNC_ALL, SYNC_DRAW, SYNC_ALL_SHADING] {
            let chain = TextureBarrier { sync: [SYNC_COMPUTE_SHADING, after], ..read_barrier(2, after) };
            let mut batch = Batch::new(&[], &[a, chain]);
            assert!(!batch.try_merge_repeats(&[], &[a], true), "{after:#x}");
            let mut batch = Batch::new(&[], &[a]);
            assert!(!batch.try_merge_repeats(&[], &[chain, a], true), "{after:#x}");
        }
        let apart = TextureBarrier { sync: [SYNC_PIXEL_SHADING, SYNC_COMPUTE_SHADING], ..read_barrier(2, 0) };
        let mut batch = Batch::new(&[], &[a, apart]);
        assert!(batch.try_merge_repeats(&[], &[a], true));
        assert_eq!(batch.textures.len(), 2);
        let same_elsewhere = read_barrier(3, SYNC_PIXEL_SHADING);
        let mut batch = Batch::new(&[], &[a, same_elsewhere]);
        assert!(batch.try_merge_repeats(&[], &[a], true));
        assert_eq!(batch.textures.len(), 2);
        let mut batch = Batch::new(&[], &[a]);
        batch.globals = vec![GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS; 2] }];
        batch.prefix = 1;
        assert!(!batch.try_merge_repeats(&[], &[a], true));
        batch.prefix = 0;
        assert!(batch.try_merge_repeats(&[], &[a], true));
        assert_eq!(batch.textures.len(), 1);
    }

    #[test]
    fn a_wait_that_stands_for_several_covers_each_of_them() {
        const ACCESS_RENDER_TARGET: u32 = 0x8;
        let wait = |sync, access| GlobalBarrier { sync, access };
        let some = [
            DISPATCH_TO_DISPATCH,
            wait([SYNC_COMPUTE_SHADING; 2], [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE]),
            wait([SYNC_COMPUTE_SHADING, SYNC_PIXEL_SHADING], [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE]),
            wait([SYNC_RENDER_TARGET, SYNC_ALL_SHADING], [ACCESS_RENDER_TARGET, ACCESS_SHADER_RESOURCE]),
            wait([SYNC_DEPTH_STENCIL, SYNC_ALL_SHADING], [ACCESS_DEPTH_STENCIL_WRITE, ACCESS_SHADER_RESOURCE]),
            wait([SYNC_COPY, SYNC_INDEX_INPUT], [ACCESS_COPY_DEST, ACCESS_INDEX_BUFFER]),
            wait([SYNC_ALL_SHADING, SYNC_COPY], [ACCESS_COMMON; 2]),
            ORDER_ALL,
        ];
        let covers = |all: GlobalBarrier, one: GlobalBarrier| {
            (0..2).all(|k| {
                (all.sync[k] & SYNC_ALL != 0 || all.sync[k] & one.sync[k] == one.sync[k])
                    && (all.access[k] == ACCESS_COMMON
                        || one.access[k] != ACCESS_COMMON && all.access[k] & one.access[k] == one.access[k])
            })
        };
        for n in 0..some.len().pow(3) {
            let [a, b, c] = [n % some.len(), n / some.len() % some.len(), n / some.len().pow(2)].map(|n| some[n]);
            let all = a.joined(b).joined(c);
            assert!([a, b, c].into_iter().all(|one| covers(all, one)) && all.legal_as_global(), "{a:?} {b:?} {c:?}: {all:?}");
        }
        assert_eq!(DISPATCH_TO_DISPATCH.joined(DISPATCH_TO_DISPATCH), DISPATCH_TO_DISPATCH);
    }

    #[test]
    fn a_change_of_layout_that_moves_waits_for_the_dispatches_on_both_sides() {
        let change = |sync, access, layout| TextureBarrier { sync, access, layout, ..transition(0, 0) };
        let to_copies = change(
            [SYNC_PIXEL_SHADING, SYNC_COPY],
            [ACCESS_UNORDERED_ACCESS, ACCESS_COPY_SOURCE],
            [LAYOUT_UNORDERED_ACCESS, LAYOUT_GENERIC_READ],
        )
        .beside_dispatches();
        assert_eq!(to_copies.sync, [SYNC_PIXEL_SHADING | SYNC_COMPUTE_SHADING, SYNC_COPY | SYNC_COMPUTE_SHADING]);
        assert_eq!(to_copies.access, [ACCESS_UNORDERED_ACCESS, ACCESS_COPY_SOURCE | ACCESS_SHADER_RESOURCE]);
        assert_eq!(to_copies.layout, [LAYOUT_UNORDERED_ACCESS, LAYOUT_GENERIC_READ]);
        let anything =
            change([SYNC_ALL, SYNC_COPY], [ACCESS_COMMON, ACCESS_COPY_DEST], [LAYOUT_RENDER_TARGET, LAYOUT_DIRECT_COMMON])
                .beside_dispatches();
        assert_eq!(anything.sync, [SYNC_ALL, SYNC_COPY | SYNC_COMPUTE_SHADING]);
        assert_eq!(anything.access, [ACCESS_COMMON, ACCESS_COPY_DEST | ACCESS_UNORDERED_ACCESS | ACCESS_SHADER_RESOURCE]);
        const ACCESS_RENDER_TARGET: u32 = 0x8;
        let drawn = change(
            [SYNC_RENDER_TARGET, SYNC_PIXEL_SHADING],
            [ACCESS_RENDER_TARGET, ACCESS_SHADER_RESOURCE],
            [LAYOUT_RENDER_TARGET, LAYOUT_DIRECT_SHADER_RESOURCE],
        )
        .beside_dispatches();
        assert_eq!(drawn.sync, [SYNC_RENDER_TARGET, SYNC_PIXEL_SHADING | SYNC_COMPUTE_SHADING]);
        assert_eq!(drawn.access, [ACCESS_RENDER_TARGET, ACCESS_SHADER_RESOURCE]);
    }

    #[test]
    fn a_barrier_with_a_side_beyond_the_list_does_not_move() {
        let wait = |sync, access| GlobalBarrier { sync, access };
        let stays = transition(0, 0);
        assert!(can_move(&[ORDER_ALL, DISPATCH_TO_DISPATCH], &[stays]));
        for global in [
            wait([SYNC_NONE, SYNC_COMPUTE_SHADING], [ACCESS_NO_ACCESS, ACCESS_SHADER_RESOURCE]),
            wait([SYNC_COMPUTE_SHADING, SYNC_SPLIT], [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE]),
            wait([SYNC_COMPUTE_SHADING; 2], [ACCESS_UNORDERED_ACCESS, ACCESS_NO_ACCESS]),
        ] {
            assert!(!can_move(&[DISPATCH_TO_DISPATCH, global], &[]), "{global:?}");
        }
        for texture in [
            TextureBarrier { sync: [SYNC_NONE, SYNC_COMPUTE_SHADING], ..stays },
            TextureBarrier { access: [ACCESS_NO_ACCESS, ACCESS_SHADER_RESOURCE], ..stays },
            TextureBarrier { layout: [LAYOUT_UNDEFINED, 21], ..stays },
            TextureBarrier { sync: [SYNC_SPLIT, SYNC_COMPUTE_SHADING], ..stays },
            TextureBarrier { flags: 1, ..stays },
        ] {
            assert!(!can_move(&[], &[stays, texture]));
        }
    }

    #[test]
    fn sync_chaining_is_conservative_for_aggregates() {
        assert!(sync_may_chain(SYNC_PIXEL_SHADING, SYNC_PIXEL_SHADING));
        assert!(!sync_may_chain(SYNC_COMPUTE_SHADING, SYNC_PIXEL_SHADING));
        assert!(!sync_may_chain(SYNC_NONE, SYNC_ALL));
        for aggregate in [SYNC_ALL, SYNC_DRAW, SYNC_ALL_SHADING, SYNC_NON_PIXEL_SHADING] {
            assert!(sync_may_chain(aggregate, SYNC_COPY));
            assert!(sync_may_chain(SYNC_COPY, aggregate));
        }
    }

    #[test]
    fn layer_waits_merge_with_the_title_globals_before_them() {
        let title = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS; 2] };
        let before_copy = GlobalBarrier { sync: [SYNC_ALL_SHADING, SYNC_COPY], access: [ACCESS_COMMON; 2] };
        let after_copy = GlobalBarrier { sync: [SYNC_COPY, SYNC_ALL], access: [ACCESS_COPY_DEST, ACCESS_COMMON] };
        let mut pending = Batch::new(&[title], &[]);
        assert!(pending.try_merge_with(&[before_copy], &[], false, true));
        assert_eq!(pending.globals, [title, before_copy]);
        assert!(pending.try_merge_with(&[after_copy], &[], false, true));
        assert_eq!(pending.globals.len(), 3);
        let mut textures_first = Batch::new(&[], &[transition(0, 0)]);
        assert!(!textures_first.try_merge_with(&[before_copy], &[], false, true));
        assert!(!textures_first.try_merge_with(&[before_copy], &[], true, true));
        let mut full = Batch::new(&[title], &[]);
        assert!(!full.try_merge_with(&[ORDER_ALL], &[], true, true));
    }
}
