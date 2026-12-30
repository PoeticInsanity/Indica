// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, OnceLock, TryLockError};

use windows::Win32::Graphics::Direct3D12::*;

use crate::diag::hitch::{self, Activity};
use crate::diag::{lock_waits, submit_zones};
use crate::memory::ask_again::{Of, Refusal};
use crate::submission::descriptor::View;

mod by_place;
pub(crate) use by_place::slots_by_place;
mod capture;
mod shown;
mod written;
pub(crate) use capture::{Detile, enabled as defer_detile};
pub(crate) mod recorded;
pub(crate) mod retry;

const DIMENSION_BUFFER: u32 = 1;
const READ_AHEAD_CAP: u64 = 256 << 20;

fn read_ahead_cap() -> u64 {
    let caps = crate::memory::commit::caps();
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        crate::memory::commit::say_cap(
            "the texture thread's read and detiling ahead",
            &match caps {
                Some(c) => format!(
                    "{} MB (an eighth of the least of the available memory and the commit margin, 16 to 256 MB)",
                    c.read_ahead >> 20
                ),
                None => "256 MB, the fixed bound".to_owned(),
            },
        );
    });
    caps.map_or(READ_AHEAD_CAP, |c| c.read_ahead)
}

fn read_refund_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_TEXTURE_READ_REFUND").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "texture events: a read the title's release or a panic ends while the texture thread reads it {} \
             (COROQ_TEXTURE_READ_REFUND: on unless 0)",
            if on {
                "gives its bytes back to the read-ahead bound, and one released before its upload is not detiled"
            } else {
                "keeps its bytes counted against the read-ahead bound until the next drain"
            }
        );
        on
    })
}

static WAIT_LOG: OnceLock<bool> = OnceLock::new();

fn wait_log_setting() -> bool {
    *WAIT_LOG.get_or_init(|| {
        let on = std::env::var("COROQ_TEXEVENTS_WAIT_LOG").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "texture events: a drain that waits 2 s for one texture thread's read {} (COROQ_TEXEVENTS_WAIT_LOG: on \
             unless 0)",
            if on { "says so once" } else { "says nothing" }
        );
        on
    })
}

fn read_by_address() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_TEXEVENTS_DEFER_BLOCKED").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "texture events: a texture thread that meets a read left to the drain {} \
             (COROQ_TEXEVENTS_DEFER_BLOCKED: on unless 0)",
            if on {
                "sets that address aside, its later reads in order behind it, and goes on with the other addresses"
            } else {
                "waits for the drain before its next read"
            }
        );
        on
    })
}

#[derive(Clone, Copy, Default)]
struct UploadCharge {
    bytes: u64,
    epoch: u64,
}

fn refund(charged: &std::cell::Cell<UploadCharge>) {
    let charge = charged.take();
    if charge.bytes != 0 {
        with_drain_work(|q| q.refund_bytes(charge));
    }
}

const SHARED_UPLOAD_SIZE: u64 = 32 << 20;
const DEDICATED_UPLOAD_ABOVE: u64 = 8 << 20;
const PLACEMENT_ALIGNMENT: u64 = 512;
const ALL_SHADER_RESOURCE: D3D12_RESOURCE_STATES =
    D3D12_RESOURCE_STATES(D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE.0 | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0);

fn address(desc: &[u32; 16]) -> u64 {
    u64::from(desc[10]) | u64::from(desc[11]) << 32
}

pub(crate) fn shows_handle(view: &View) -> bool {
    matches!(view, View::Placed(false, r, d) if r[0] != DIMENSION_BUFFER && crate::textures::mips::is_handle(address(d)))
}

pub(crate) fn takes(view: &View) -> bool {
    matches!(view, View::Placed(false, r, d) if r[0] != DIMENSION_BUFFER
        && (crate::textures::mips::is_handle(address(d)) || crate::textures::resource::object_at(address(d)).is_none()))
}

pub(crate) struct Shape {
    layout: coroq_formats::texture::Layout,
    base: u32,
    held: u32,
    levels: u32,
    size: usize,
    runs: Vec<(u64, u64)>,
    len: u64,
    desc: [u32; 14],
    footprints: OnceLock<Option<SubresourceCopies>>,
}

struct SubresourceCopies {
    parts: Vec<crate::textures::host_copies::Part>,
    subresources: Vec<u32>,
    total: u64,
}

impl Shape {
    pub(crate) fn layout(&self) -> &coroq_formats::texture::Layout {
        &self.layout
    }

    pub(crate) fn levels(&self) -> (u32, u32) {
        (self.base, self.held)
    }

    fn footprints(&self, host: &D3D12_RESOURCE_DESC) -> Option<&SubresourceCopies> {
        self.footprints.get_or_init(|| footprints(host, self.held - self.base, self.base)).as_ref()
    }

    fn overlaps_range(&self, start: u64, from: u64, to: u64) -> bool {
        if self.runs.len() > 1 {
            self.runs.iter().any(|&(at, len)| start + at < to && start + at + len > from)
        } else {
            start < to && start + self.len.max(1) > from
        }
    }
}

fn footprints(d: &D3D12_RESOURCE_DESC, first: u32, base: u32) -> Option<SubresourceCopies> {
    let host = crate::host::host()?;
    let mips = u32::from(d.MipLevels).max(1);
    let three_d = d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D;
    let slices = if three_d { 1 } else { u32::from(d.DepthOrArraySize).max(1) };
    let subresources = mips * slices;
    let ranges: Vec<(u32, u32)> = if first == 0 || slices == 1 {
        let first = first.min(subresources - 1);
        vec![(first, subresources - first)]
    } else {
        let first = first.min(mips - 1);
        (0..slices).map(|s| (s * mips + first, mips - first)).collect()
    };
    let mut parts = Vec::with_capacity(subresources as usize);
    let mut subs = Vec::with_capacity(subresources as usize);
    let mut total = 0u64;
    for (start, count) in ranges {
        total = total.next_multiple_of(PLACEMENT_ALIGNMENT);
        let mut footprints = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); count as usize];
        let mut rows = vec![0u32; count as usize];
        let mut bytes = 0;
        unsafe {
            host.device.GetCopyableFootprints(
                d,
                start,
                count,
                0,
                Some(footprints.as_mut_ptr()),
                Some(rows.as_mut_ptr()),
                None,
                Some(&mut bytes),
            );
        }
        for (i, (mut footprint, rows)) in footprints.into_iter().zip(rows).enumerate() {
            footprint.Offset += total;
            let sub = start + i as u32;
            let (mip, slice) = if three_d { (sub, 0) } else { (sub % mips, sub / mips) };
            parts.push(crate::textures::host_copies::Part { mip: base + mip, slice, footprint, rows });
            subs.push(sub);
        }
        total += bytes;
    }
    Some(SubresourceCopies { parts, subresources: subs, total })
}

fn runs(layout: &coroq_formats::texture::Layout, first: u32) -> Option<Vec<(u64, u64)>> {
    let d = &layout.desc;
    if first == 0 || first >= d.mips {
        return Some(vec![(0, layout.size)]);
    }
    if super::volume::active(layout) {
        return Some(super::volume::runs(layout, first));
    }
    if layout.slices == 1 {
        return Some(vec![(0, layout.bytes_from(first))]);
    }
    if layout.thick || d.dimension == coroq_formats::texture::Dimension::Tex3d || d.samples != 1 {
        return None;
    }
    let end = layout.mips[first as usize..]
        .iter()
        .map(|m| match m.tail {
            Some(_) => layout.alignment,
            None => m.offset + u64::from(m.pitch) * u64::from(m.rows) * u64::from(d.element_bytes),
        })
        .max()
        .unwrap_or(layout.slice_size)
        .min(layout.slice_size);
    Some((0..u64::from(layout.slices)).map(|s| (s * layout.slice_size, end)).collect())
}

pub(crate) fn placed_in(base: u64, len: u64) -> (u64, u64, u64) {
    fn pages((start, end): (u64, u64)) -> u64 {
        (end & !0xFFF).saturating_sub((start + 0xFFF) & !0xFFF)
    }
    with_tracker(|r| {
        let (mut textures, mut bytes, mut whole) = (0u64, 0u64, 0u64);
        let mut run: Option<(u64, u64)> = None;
        for (&at, e) in r.entries.in_memory().range(base..base.saturating_add(len)) {
            let end = at + e.shape.size as u64;
            textures += 1;
            bytes += e.shape.size as u64;
            run = match run {
                Some((start, reached)) if at <= reached => Some((start, reached.max(end))),
                Some(closed) => {
                    whole += pages(closed);
                    Some((at, end))
                }
                None => Some((at, end)),
            };
        }
        whole += run.map_or(0, pages);
        (textures, bytes, whole)
    })
}

pub(crate) fn handle_shape(key: &[u32; 14], first: u32) -> Option<Arc<Shape>> {
    cached_shape(key, first, true)
}

fn union(mut all: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    all.sort_unstable();
    all.dedup_by(|next, prev| {
        if prev.0 + prev.1 < next.0 {
            return false;
        }
        prev.1 = prev.1.max(next.0 + next.1 - prev.0);
        true
    });
    all
}

fn hash_spans(bytes: &[u8], runs: &[(u64, u64)]) -> blake3::Hash {
    if let [(0, len)] = runs {
        return blake3::hash(&bytes[..*len as usize]);
    }
    let mut h = blake3::Hasher::new();
    for &(at, len) in runs {
        h.update(&bytes[at as usize..(at + len) as usize]);
    }
    h.finalize()
}

fn supports_unaligned_blocks() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let Some(host) = crate::host::host() else { return false };
        let mut o = D3D12_FEATURE_DATA_D3D12_OPTIONS8::default();
        let asked = unsafe {
            host.device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS8, (&raw mut o).cast(), size_of_val(&o) as u32)
        };
        let on = asked.is_ok() && o.UnalignedBlockTexturesSupported.as_bool();
        tracing::debug!(
            unaligned_blocks = on,
            "texture events: block-compressed host textures that start at a level smaller than the block{}",
            if on { " are made with that level on top" } else { " keep the title's top level" }
        );
        on
    })
}

mod layouts;
use layouts::cached_shape;
pub(crate) use layouts::layout_counts;

fn make_shape(key: &[u32; 14], first: u32, handle: bool) -> Option<Shape> {
    let layout = crate::textures::resource::placed_layout(key)?;
    let mips = layout.desc.mips;
    if layout.desc.swizzle.xor() || mips == 0 {
        return None;
    }
    let shown = first > 0 && first < mips;
    let held = if shown && (layout.bytes_from(first) < layout.size || handle) { first } else { 0 };
    let block = layout.desc.block.max(1);
    let top = |n: u32| (n >> held).max(1);
    let unaligned = block > 1 && (top(layout.desc.width) % block != 0 || top(layout.desc.height) % block != 0);
    let base = if held > 0 && unaligned && !supports_unaligned_blocks() { 0 } else { held };
    let size = layout.bytes_from(held);
    let (size, runs) = (size as usize, vec![(0, size)]);
    let len = crate::textures::resource::placed_bytes_from(key, first).unwrap_or(size as u64);
    Some(Shape {
        base,
        held,
        levels: mips - base,
        size,
        runs,
        len,
        desc: crate::textures::resource::placed_desc_from(key, base, mips),
        footprints: OnceLock::new(),
        layout,
    })
}

const NEW: usize = 0;
const SHIFTED_LEVELS: usize = 1;
const REPLACED: usize = 2;
const REPEATED: usize = 3;
pub(in crate::textures) const HANDLE_KIND: usize = 3;

struct Made {
    texture: ID3D12Resource,
    bytes: u64,
    as_described: bool,
}

pub(crate) struct Hosted {
    desc: D3D12_RESOURCE_DESC,
    title: [u32; 14],
    made: OnceLock<Option<Made>>,
    making: MakeGate,
    refused: Refusal,
    kind: usize,
    ready: AtomicBool,
    in_pc: AtomicBool,
    sent: AtomicU64,
    queued: std::sync::atomic::AtomicU32,
    left: AtomicBool,
    told: AtomicBool,
    entries: std::sync::atomic::AtomicU32,
    rest: D3D12_RESOURCE_STATES,
    #[cfg(feature = "diagnostics")]
    present: std::sync::atomic::AtomicU32,
}
unsafe impl Send for Hosted {}
unsafe impl Sync for Hosted {}

static LIVE_TEXTURES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static LIVE_BY_FOOTPRINT: [[AtomicU64; 2]; FOOTPRINT_CLASS_BOUNDS.len() + 1] = [const { [AtomicU64::new(0), AtomicU64::new(0)] }; FOOTPRINT_CLASS_BOUNDS.len() + 1];
const FOOTPRINT_CLASS_BOUNDS: [u64; 7] = [16 << 10, 32 << 10, 64 << 10, 128 << 10, 256 << 10, 1 << 20, 4 << 20];

fn footprint_class(bytes: u64) -> usize {
    FOOTPRINT_CLASS_BOUNDS.iter().position(|&most| bytes <= most).unwrap_or(FOOTPRINT_CLASS_BOUNDS.len())
}
static CREATED_BY_KIND: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static DESTROYED_BY_KIND: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static CREATED_BY_USER: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static CREATE_FAILED: AtomicU64 = AtomicU64::new(0);
static AHEAD: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static CREATED_MISMATCHED: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "diagnostics")]
fn ahead() -> [u64; 3] {
    AHEAD.each_ref().map(|c| c.load(Relaxed))
}

#[derive(Clone, Copy)]
pub(crate) enum Maker {
    Thread = 0,
    Drain = 1,
    Slot = 2,
}

fn drain_takeover_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_DRAIN_TAKEOVER").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "texture events: a drain that finds a host texture being made by another thread {} \
             (COROQ_DRAIN_TAKEOVER: on unless 0)",
            if on {
                "makes one of its own at once, the first made kept, and waits only behind a second such race or \
                 after its own was refused"
            } else {
                "waits for that thread's"
            }
        );
        on
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Attempt {
    Demand,
    Ahead,
    Takeover,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Failed {
    ForNow,
    ForGood,
}

#[derive(Default)]
struct Attempts {
    active: u8,
    rescued: bool,
    required_failed: bool,
    refused: bool,
    refusals: u32,
}

impl Attempts {
    fn settle<T>(&mut self, by: Attempt, failed: Failed, made: &OnceLock<Option<T>>) {
        if by != Attempt::Ahead {
            self.required_failed |= failed == Failed::ForGood;
            self.refused |= failed == Failed::ForNow;
        }
        if self.active != 0 {
            return;
        }
        if self.required_failed {
            let _ = made.set(None);
        } else if std::mem::take(&mut self.refused) {
            self.rescued = false;
            self.refusals += 1;
        }
    }
}

#[derive(Default)]
struct MakeGate {
    state: Mutex<Attempts>,
    changed: Condvar,
}

impl MakeGate {
    fn run<T>(
        &self,
        made: &OnceLock<Option<T>>,
        by: Attempt,
        allocate: impl FnOnce() -> Result<T, Failed>,
        lost: impl FnOnce(T),
    ) -> bool {
        let lock = || self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut state = lock();
        let refusals = state.refusals;
        while state.active != 0 && made.get().is_none() {
            match by {
                Attempt::Takeover if !state.rescued => {
                    state.rescued = true;
                    break;
                }
                Attempt::Demand => state = self.changed.wait(state).unwrap_or_else(|e| e.into_inner()),
                _ => return false,
            }
        }
        if made.get().is_some() || state.refusals != refusals {
            return false;
        }
        state.active += 1;
        drop(state);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(allocate));
        let mut state = lock();
        state.active -= 1;
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                drop(state);
                self.changed.notify_all();
                std::panic::resume_unwind(error);
            }
        };
        let won = match result {
            Ok(value) => {
                let published = made.set(Some(value));
                drop(state);
                match published {
                    Ok(()) => true,
                    Err(Some(value)) => {
                        lost(value);
                        false
                    }
                    Err(None) => false,
                }
            }
            Err(failed) => {
                state.settle(by, failed, made);
                while by == Attempt::Demand && made.get().is_none() && state.active != 0 {
                    state = self.changed.wait(state).unwrap_or_else(|e| e.into_inner());
                }
                false
            }
        };
        self.changed.notify_all();
        won
    }
}

#[cfg(test)]
#[test]
fn a_takeover_races_once_and_the_first_made_is_kept() {
    for (primary, rescue) in [(None, Some(2)), (Some(1), None), (Some(1), Some(2)), (None, None)] {
        let gate = MakeGate::default();
        let made = OnceLock::new();
        let lost = std::cell::Cell::new(0);
        assert!(!gate.run(&made, Attempt::Ahead, || Err(Failed::ForGood), |_| {}));
        assert!(made.get().is_none());
        let won = gate.run(
            &made,
            Attempt::Demand,
            || {
                assert!(!gate.run(&made, Attempt::Ahead, || panic!("an ahead make raced"), |_| {}));
                let rescued = gate.run(&made, Attempt::Takeover, || rescue.ok_or(Failed::ForGood), |_| {});
                assert_eq!(rescued, rescue.is_some());
                if rescue.is_none() {
                    assert!(made.get().is_none());
                }
                assert!(!gate.run(&made, Attempt::Takeover, || panic!("a second takeover"), |_| {}));
                primary.ok_or(Failed::ForGood)
            },
            |_| lost.set(lost.get() + 1),
        );
        assert_eq!(won, rescue.is_none() && primary.is_some());
        assert_eq!(made.get(), Some(&rescue.or(primary)));
        assert_eq!(lost.get(), u32::from(rescue.is_some() && primary.is_some()));
    }
}

#[cfg(test)]
#[test]
fn a_refusal_for_now_leaves_the_texture_to_be_made_later() {
    let gate = MakeGate::default();
    let made = OnceLock::new();
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let won = gate.run(
            &made,
            Attempt::Demand,
            || {
                let (begun, begins) = std::sync::mpsc::channel();
                let (gate, made) = (&gate, &made);
                scope.spawn(move || {
                    let rescue = || {
                        begun.send(()).unwrap();
                        told.recv().unwrap();
                        Err(Failed::ForNow)
                    };
                    assert!(!gate.run(made, Attempt::Takeover, rescue, |_| {}));
                });
                begins.recv().unwrap();
                tell.send(()).unwrap();
                Err(Failed::ForNow)
            },
            |_| {},
        );
        assert!(!won);
    });
    assert!(made.get().is_none());
    assert_eq!(gate.state.lock().unwrap().refusals, 1);
    assert!(gate.run(&made, Attempt::Takeover, || Ok(7), |_| {}));
    assert_eq!(made.get(), Some(&Some(7)));
}

#[cfg(test)]
#[test]
fn a_refused_texture_is_made_again_by_whoever_is_given_the_turn() {
    for by in [Maker::Thread, Maker::Slot, Maker::Drain] {
        let hosted = Hosted::unallocated_handle();
        hosted.refused.refused(true);
        assert!(hosted.waits(by) && hosted.lacking());
        assert!(hosted.texture_within(by, std::time::Duration::from_secs(20)).is_none());
        assert!(hosted.unmade(), "a second attempt took place, and without a device it is the last");
    }
}

impl Hosted {
    fn from_shape(shape: &Shape, kind: usize) -> Option<Hosted> {
        crate::host::host()?;
        let desc = crate::textures::resource::placed_host_desc(&shape.desc)?;
        Some(Self::described(desc, shape.desc, kind))
    }

    fn described(desc: D3D12_RESOURCE_DESC, title: [u32; 14], kind: usize) -> Self {
        Self {
            desc,
            title,
            made: OnceLock::new(),
            making: MakeGate::default(),
            refused: Refusal::none(Of::Streamed),
            kind,
            ready: AtomicBool::new(false),
            in_pc: AtomicBool::new(false),
            sent: AtomicU64::new(0),
            queued: Default::default(),
            left: AtomicBool::new(false),
            told: AtomicBool::new(false),
            entries: Default::default(),
            rest: ALL_SHADER_RESOURCE,
            #[cfg(feature = "diagnostics")]
            present: std::sync::atomic::AtomicU32::new(crate::diag::texture_faults::LEVEL_NEVER_READ),
        }
    }

    #[cfg(test)]
    pub(in crate::textures) fn unallocated_handle() -> Arc<Self> {
        Arc::new(Self::described(Default::default(), [0; 14], HANDLE_KIND))
    }

    pub(crate) fn for_handle(shape: &Shape) -> Option<Arc<Hosted>> {
        Hosted::from_shape(shape, HANDLE_KIND).map(Arc::new)
    }

    pub(crate) fn for_loaded(shape: &Shape) -> Option<Arc<Hosted>> {
        let mut hosted = Hosted::from_shape(shape, HANDLE_KIND)?;
        hosted.rest = D3D12_RESOURCE_STATES(ALL_SHADER_RESOURCE.0 | D3D12_RESOURCE_STATE_COPY_SOURCE.0);
        Some(Arc::new(hosted))
    }

    pub(crate) fn rest(&self) -> D3D12_RESOURCE_STATES {
        self.rest
    }

    pub(crate) fn desc(&self) -> &D3D12_RESOURCE_DESC {
        &self.desc
    }

    pub(crate) fn drained(&self) {
        self.ready.store(true, Relaxed);
    }

    #[cfg(feature = "diagnostics")]
    fn note_present_levels(&self, address: u64, shape: &Shape, missing: u64) {
        let present = if missing == 0 { shape.held } else { lowest_mapped_level(address, shape) };
        self.present.store(present, Relaxed);
    }

    pub(crate) fn texture(&self, by: Maker) -> Option<&ID3D12Resource> {
        if self.made.get().is_none() {
            let again = self.refused.waits();
            if self.refused.asks() {
                self.attempt(by, again);
            }
        }
        self.made()
    }

    fn attempt(&self, by: Maker, again: bool) {
        let takeover = matches!(by, Maker::Drain) && drain_takeover_on();
        if takeover {
            self.allocate(by, Attempt::Takeover);
        }
        let demand = if again { !takeover } else { !self.refused.waits() };
        if demand && self.made.get().is_none() {
            self.allocate(by, Attempt::Demand);
        }
    }

    fn allocate(&self, by: Maker, attempt: Attempt) -> (bool, bool) {
        let mut ran = false;
        let won = self.making.run(
            &self.made,
            attempt,
            || {
                ran = true;
                let _zone = coroq_telemetry::zone!("texture events: a host texture for the placement");
                self.make().map_err(|code| {
                    if attempt == Attempt::Ahead || crate::textures::heap::is_moving() {
                        return Failed::ForNow;
                    }
                    CREATE_FAILED.fetch_add(1, Relaxed);
                    self.refused.refused(crate::memory::ask_again::short_code(code));
                    if self.refused.waits() { Failed::ForNow } else { Failed::ForGood }
                })
            },
            |lost| crate::host::retire(lost.texture),
        );
        if won {
            self.refused.met();
            self.in_pc.store(self.made().is_some_and(crate::textures::heap::is_in_pc), Relaxed);
        }
        if won && let Some(bytes) = self.bytes() {
            Self::count_made(bytes, self.kind, if attempt == Attempt::Ahead { Maker::Thread } else { by });
        }
        (won, ran)
    }

    pub(crate) fn make_ahead(&self) -> bool {
        if crate::host::host().is_none() || self.made.get().is_some() || self.refused.waits() {
            return false;
        }
        let (won, ran) = self.allocate(Maker::Thread, Attempt::Ahead);
        if won {
            AHEAD[0].fetch_add(1, Relaxed);
        } else if ran && self.made.get().is_none() {
            AHEAD[2].fetch_add(1, Relaxed);
        }
        won
    }

    fn make(&self) -> Result<Made, windows::core::HRESULT> {
        let host = crate::host::host().ok_or(windows::Win32::Foundation::E_FAIL)?;
        let texture = crate::textures::resource::placed_host_texture(&self.title)?;
        let (made, bytes) = unsafe {
            let made = texture.GetDesc();
            (made, host.device.GetResourceAllocationInfo(0, &[made]).SizeInBytes)
        };
        let d = &self.desc;
        let unlike = (made.Dimension, made.Width, made.Height, made.DepthOrArraySize, made.MipLevels)
            != (d.Dimension, d.Width, d.Height, d.DepthOrArraySize, d.MipLevels)
            || (made.Format, made.SampleDesc.Count) != (d.Format, d.SampleDesc.Count);
        if unlike && CREATED_MISMATCHED.fetch_add(1, Relaxed) == 0 {
            tracing::error!(
                ?made,
                described = ?d,
                "texture events: a host texture was made with another description than the one its levels'                  footprints were worked out from (said once; counted)"
            );
        }
        Ok(Made { texture, bytes, as_described: slots_by_place() && !unlike && made.Flags == d.Flags })
    }

    fn count_made(bytes: u64, kind: usize, by: Maker) {
        LIVE_TEXTURES[0].fetch_add(1, Relaxed);
        LIVE_TEXTURES[1].fetch_add(bytes, Relaxed);
        let sized = &LIVE_BY_FOOTPRINT[footprint_class(bytes)];
        sized[0].fetch_add(1, Relaxed);
        sized[1].fetch_add(bytes, Relaxed);
        CREATED_BY_KIND[kind].fetch_add(1, Relaxed);
        CREATED_BY_USER[by as usize].fetch_add(1, Relaxed);
    }

    pub(crate) fn made(&self) -> Option<&ID3D12Resource> {
        self.made.get()?.as_ref().map(|made| &made.texture)
    }

    pub(crate) fn made_desc(&self) -> Option<D3D12_RESOURCE_DESC> {
        let made = self.made.get()?.as_ref()?;
        Some(if made.as_described { self.desc } else { unsafe { made.texture.GetDesc() } })
    }

    pub(crate) fn bytes(&self) -> Option<u64> {
        self.made.get()?.as_ref().map(|made| made.bytes)
    }

    pub(crate) fn in_pc(&self) -> bool {
        self.in_pc.load(Relaxed)
    }

    pub(crate) fn unmade(&self) -> bool {
        matches!(self.made.get(), Some(None))
    }

    pub(crate) fn lacking(&self) -> bool {
        self.made.get().map_or_else(|| self.refused.waits(), Option::is_none)
    }

    pub(crate) fn waits(&self, by: Maker) -> bool {
        self.texture(by).is_none() && !self.unmade()
    }

    pub(crate) fn texture_within(&self, by: Maker, most: std::time::Duration) -> Option<&ID3D12Resource> {
        let began = std::time::Instant::now();
        while self.waits(by) && began.elapsed() < most {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        self.texture(by)
    }

    pub(crate) fn left(&self) -> bool {
        self.left.load(Relaxed)
    }

    fn attach_entry(&self) {
        self.entries.fetch_add(1, Relaxed);
        self.left.store(false, Relaxed);
    }

    fn detach_entry(&self) {
        if self.entries.fetch_sub(1, Relaxed) <= 1 {
            self.entries.store(0, Relaxed);
            self.left.store(true, Relaxed);
        }
    }

    pub(crate) fn ready(&self) -> bool {
        self.ready.load(Relaxed)
    }

    pub(crate) fn sent(&self) -> bool {
        self.sent.load(Relaxed) != 0
    }

    pub(crate) fn sent_number(&self) -> u64 {
        self.sent.load(Relaxed)
    }

    pub(crate) fn set_sent(&self, number: u64) {
        if self.sent.compare_exchange(0, number, Relaxed, Relaxed).is_err() {
            recorded::written_over(self);
        }
        self.ready.store(true, Relaxed);
    }

    fn copy_precedes_readers(&self) -> bool {
        let sent = self.sent.load(Relaxed);
        let precedes = sent != 0 && crate::host::finished() + 1 >= sent;
        if precedes {
            recorded::readied(self);
        }
        precedes
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        let Some(Some(Made { texture, bytes, .. })) = self.made.take() else { return };
        LIVE_TEXTURES[0].fetch_sub(1, Relaxed);
        LIVE_TEXTURES[1].fetch_sub(bytes, Relaxed);
        let by = &LIVE_BY_FOOTPRINT[footprint_class(bytes)];
        by[0].fetch_sub(1, Relaxed);
        by[1].fetch_sub(bytes, Relaxed);
        DESTROYED_BY_KIND[self.kind].fetch_add(1, Relaxed);
        crate::host::retire(texture);
    }
}

static EVENT_SEQUENCE: AtomicU64 = AtomicU64::new(1);

struct Entry {
    key: [u32; 14],
    retry_source: bool,
    first: u32,
    serial: u64,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    kind: usize,
    shape: Arc<Shape>,
    hosted: Arc<Hosted>,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    hash: Option<blake3::Hash>,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    frame: u64,
    #[cfg(feature = "diagnostics")]
    chain: [u64; crate::diag::title_writers::DEPTH],
}

const ROOM_FOR_SLOTS: usize = 7 << 13;

#[derive(Default)]
struct TextureTracker {
    entries: by_place::ByPlace<Entry>,
    retries: retry::Pending,
    by_handle: shown::Counted<SlotView>,
    by_address: by_place::ByPlace<shown::Slots>,
    lingering: shown::Counted<SlotView>,
    waiting: BTreeMap<u64, Vec<Entry>>,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    cursor: u64,
}

impl TextureTracker {
    fn counted(filter: &'static shown::Filter, by_place: bool) -> Self {
        Self {
            entries: by_place::ByPlace::new(by_place),
            by_handle: shown::Counted::new(filter, by_place, ROOM_FOR_SLOTS),
            by_address: by_place::ByPlace::new(by_place),
            lingering: shown::Counted::new(filter, by_place, 0),
            ..Self::default()
        }
    }

    fn record_shown(&mut self, handle: u64, view: &View, found: &Found) {
        let (Ok((hosted, _)), View::Placed(_, resource, desc)) = (&found.texture, view) else {
            return self.clear_slot(handle);
        };
        let mut words = [0; 10];
        words.copy_from_slice(&desc[..10]);
        let key = crate::textures::resource::placed_desc_key(resource);
        self.shows(handle, SlotView { address: address(desc), hosted: hosted.clone(), key, view: words });
    }

    fn shows(&mut self, handle: u64, shown: SlotView) {
        let at = shown.address;
        let before = self.by_handle.insert(handle, shown);
        self.lingering.remove(&handle);
        if let Some(before) = before {
            self.leaves_the_slots_of(before.address, handle);
        }
        self.by_address.change(at, |slots| slots.push(handle));
    }

    fn showed(&self, handle: u64) -> (Option<&SlotView>, bool) {
        match self.by_handle.get(&handle) {
            Some(shown) => (Some(shown), false),
            None => (self.lingering.get(&handle), true),
        }
    }

    fn clear_slot(&mut self, handle: u64) {
        self.lingering.remove(&handle);
        if let Some(shown) = self.by_handle.remove(&handle) {
            self.leaves_the_slots_of(shown.address, handle);
        }
    }

    fn leaves_the_slots_of(&mut self, address: u64, handle: u64) {
        if let Some(slots) = self.by_address.get_mut(&address) {
            walks(slots.all().len());
            slots.remove(handle);
            if slots.all().is_empty() {
                self.by_address.remove(&address);
            }
        }
    }

    fn clear_address(&mut self, address: u64) {
        self.remove_at(address);
        crate::submission::descriptor::stage::left(address, address + 1);
    }

    fn remove_at(&mut self, address: u64) {
        self.retries.forget(address);
        if let Some(e) = self.entries.remove(&address) {
            e.hosted.detach_entry();
        }
        if !self.waiting.is_empty()
            && let Some(waiting) = self.waiting.remove(&address)
        {
            for e in waiting {
                e.hosted.detach_entry();
            }
        }
    }

    fn unbind_at(&mut self, address: u64, unbind: &mut Vec<(u64, Arc<Hosted>)>) {
        for &handle in self.by_address.remove(&address).unwrap_or_default().all() {
            unbind.extend(self.by_handle.get(&handle).map(|shown| (handle, shown.hosted.clone())));
            self.by_handle.hand_over(handle, &mut self.lingering);
        }
    }

    fn slots_behind(&self, address: u64) -> Vec<u64> {
        let now = self.entries.get(&address).map(|e| &e.hosted);
        let shows = |slot| self.by_handle.get(slot).map(|shown| &shown.hosted);
        let up_to_date = |slot| shows(slot).zip(now).is_some_and(|(shown, now)| Arc::ptr_eq(shown, now));
        let slots = self.by_address.get(&address).map_or(&[][..], shown::Slots::all);
        slots.iter().filter(|&slot| !up_to_date(slot)).copied().collect()
    }

    fn overlaps_from_before(&self, start: u64, end: u64) -> Option<(u64, &Entry)> {
        let (&at, e) = self.entries.in_memory().range(..start.min(crate::textures::mips::HANDLE)).next_back()?;
        e.shape.overlaps_range(at, start, end).then_some((at, e))
    }

    fn overlapping_starts(&self, start: u64, end: u64) -> Vec<u64> {
        let before = self.overlaps_from_before(start, end).map(|(at, _)| at);
        before.into_iter().chain(self.entries.within(start, end)).collect()
    }
}

static TRACKER: Mutex<Option<TextureTracker>> = Mutex::new(None);

const MANY_SLOTS: usize = 64;

fn walks(slots: usize) {
    if slots >= MANY_SLOTS {
        hitch::note(Activity::LongSlotLists, slots as u64);
    }
}

static SHOWN: shown::Filter = shown::Filter::new();

fn with_tracker<R>(f: impl FnOnce(&mut TextureTracker) -> R) -> R {
    let mut g = match TRACKER.try_lock() {
        Ok(g) => g,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => {
            let _waiting = submit_zones::enter_inner_zone(submit_zones::Kind::ShownTextures);
            lock_waits::lock(lock_waits::Lock::ShownTextures, &TRACKER)
        }
    };
    f(g.get_or_insert_with(|| TextureTracker::counted(&SHOWN, slots_by_place())))
}

fn forget_shown(handle: u64) {
    if SHOWN.may_have(handle) {
        with_tracker(|r| r.clear_slot(handle));
    }
}

struct QueuedUpload {
    late: Arc<DeferredRead>,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    frame: u64,
}

struct DeferredRead {
    hosted: Arc<Hosted>,
    shape: Arc<Shape>,
    address: u64,
    state: Mutex<ReadState>,
    settled: std::sync::Condvar,
    parked: OnceLock<std::sync::Weak<Shard>>,
}
unsafe impl Send for DeferredRead {}
unsafe impl Sync for DeferredRead {}

enum ReadState {
    Waiting,
    Reading,
    Read(Option<(ID3D12Resource, u64)>, u64, bool, Option<Box<WideRead>>),
    Refused(retry::Cause),
    Captured(Box<Detile>, bool),
    Dropped,
}

impl ReadState {
    fn pending(&self) -> bool {
        matches!(self, ReadState::Waiting | ReadState::Reading)
    }
}

struct WideRead {
    prepared: Vec<crate::textures::detile_gpu::Prepared>,
    on_card: Vec<bool>,
}

fn wide_read(layout: &coroq_formats::texture::Layout, tiled: &[u8], f: &SubresourceCopies) -> Option<Box<WideRead>> {
    use crate::textures::detile_gpu as gpu;
    if !gpu::wide() || !gpu::wide_eligible(layout) {
        return None;
    }
    let (from, levels): (Vec<usize>, Vec<gpu::Level>) = f
        .parts
        .iter()
        .zip(&f.subresources)
        .enumerate()
        .filter_map(|(i, (p, &sub))| {
            let m = layout.mips.get(p.mip as usize)?;
            let row_bytes = u64::from(m.width) * u64::from(layout.desc.element_bytes);
            let s = p.footprint.Footprint;
            let n = u64::from(s.RowPitch) * u64::from(p.rows) * u64::from(s.Depth);
            Some((i, gpu::level(layout, (p.mip, p.slice), 0, true, (p.footprint, p.rows, row_bytes, n), sub)?))
        })
        .unzip();
    let mut on_card = vec![false; f.parts.len()];
    let mut prepared = Vec::new();
    for plan in gpu::plan_wide(layout, &levels) {
        let Some(batch) = gpu::prepare_wide(&plan, &levels, tiled) else { continue };
        for &member in &plan.members {
            on_card[from[member]] = true;
        }
        prepared.push(batch);
    }
    (!prepared.is_empty()).then(|| Box::new(WideRead { prepared, on_card }))
}

fn detile_read(
    layout: &coroq_formats::texture::Layout,
    tiled: &[u8],
    at: *mut u8,
    f: &SubresourceCopies,
) -> (bool, Option<Box<WideRead>>) {
    let Some(wide) = wide_read(layout, tiled, f) else {
        return (crate::textures::host_copies::detile_into(layout, tiled, at, &f.parts), None);
    };
    let detiled = f
        .parts
        .iter()
        .zip(&wide.on_card)
        .filter(|&(_, &card)| !card)
        .all(|(p, _)| crate::textures::host_copies::detile_into(layout, tiled, at, std::slice::from_ref(p)));
    (detiled, Some(wide))
}

fn cpu_copies(
    f: &SubresourceCopies,
    offset: u64,
    wide: Option<&WideRead>,
) -> Vec<(u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)> {
    f.parts
        .iter()
        .zip(&f.subresources)
        .enumerate()
        .filter(|&(i, _)| !wide.is_some_and(|w| w.on_card[i]))
        .map(|(_, (p, &sub))| {
            let mut footprint = p.footprint;
            footprint.Offset += offset;
            (sub, footprint)
        })
        .collect()
}

impl DeferredRead {
    fn new(hosted: Arc<Hosted>, shape: Arc<Shape>, address: u64) -> Arc<DeferredRead> {
        Arc::new(DeferredRead {
            hosted,
            shape,
            address,
            state: Mutex::new(ReadState::Waiting),
            settled: std::sync::Condvar::new(),
            parked: OnceLock::new(),
        })
    }

    fn state(&self) -> std::sync::MutexGuard<'_, ReadState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn pending(&self) -> bool {
        self.state().pending()
    }

    fn settle(&self, to: ReadState) -> bool {
        let mut state = self.state();
        let kept = matches!(*state, ReadState::Reading);
        let done = kept && !to.pending();
        if kept {
            *state = to;
        }
        drop(state);
        self.settled.notify_all();
        if done {
            self.resume();
        }
        kept
    }

    fn release(&self) -> Option<u64> {
        let before = std::mem::replace(&mut *self.state(), ReadState::Dropped);
        let freed = match before {
            ReadState::Dropped => return None,
            ReadState::Read(_, bytes, ..) => bytes,
            _ => 0,
        };
        self.settled.notify_all();
        if before.pending() {
            self.resume();
        }
        Some(freed)
    }

    fn park(&self, shard: &Arc<Shard>) -> bool {
        let state = self.state();
        let pending = state.pending();
        if pending {
            self.parked.get_or_init(|| Arc::downgrade(shard));
        }
        pending
    }

    fn resume(&self) {
        if let Some(shard) = self.parked.get().and_then(std::sync::Weak::upgrade) {
            shard.resume(self.address);
        }
    }

    fn wait_for_reader<'a>(
        &'a self,
        state: std::sync::MutexGuard<'a, ReadState>,
        after: Option<std::time::Duration>,
        say: impl FnOnce(),
    ) -> std::sync::MutexGuard<'a, ReadState> {
        let reading = |state: &mut ReadState| matches!(state, ReadState::Reading);
        let state = match after {
            Some(after) => {
                let (state, waited) =
                    self.settled.wait_timeout_while(state, after, reading).unwrap_or_else(|e| e.into_inner());
                if !waited.timed_out() {
                    return state;
                }
                drop(state);
                say();
                self.state()
            }
            None => state,
        };
        self.settled.wait_while(state, reading).unwrap_or_else(|e| e.into_inner())
    }
}

const LONG_READ: std::time::Duration = std::time::Duration::from_secs(2);

fn read_deferred(late: &DeferredRead, by_drain: bool, defer: bool) {
    let charged = std::cell::Cell::new(UploadCharge::default());
    read_with_refund(
        late,
        by_drain,
        || read_bytes(late, by_drain, defer, &charged),
        || {
            if read_refund_on() {
                refund(&charged);
            }
        },
    );
}

#[cfg(test)]
fn read_with(late: &DeferredRead, by_drain: bool, read: impl FnOnce()) {
    read_with_refund(late, by_drain, read, || {});
}

fn read_with_refund(late: &DeferredRead, by_drain: bool, read: impl FnOnce(), refunded: impl FnOnce()) {
    {
        let mut state = late.state();
        if by_drain && matches!(*state, ReadState::Reading) {
            state = late.wait_for_reader(state, (WAIT_LOG.get() == Some(&true)).then_some(LONG_READ), || {
                tracing::warn!(
                    address = format_args!("{:#x}", late.address),
                    level = late.shape.base,
                    "texture events: a drain still waits for a texture thread's read after 2 s"
                );
            });
        }
        if !matches!(*state, ReadState::Waiting) {
            return;
        }
        *state = ReadState::Reading;
    }
    if let Err(error) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)) {
        refunded();
        let mut state = late.state();
        if matches!(*state, ReadState::Reading) {
            *state = ReadState::Waiting;
        }
        drop(state);
        late.settled.notify_all();
        if by_drain {
            std::panic::resume_unwind(error);
        }
        tracing::warn!("texture events: reader panicked, leaving unread bytes to the drain");
    }
}

fn read_bytes(late: &DeferredRead, by_drain: bool, defer: bool, charged: &std::cell::Cell<UploadCharge>) {
    let _zone = coroq_telemetry::zone!("texture events: detile");
    #[cfg(feature = "diagnostics")]
    let began = std::time::Instant::now();
    if late.hosted.texture(if by_drain { Maker::Drain } else { Maker::Thread }).is_none() {
        if late.settle(ReadState::Refused(retry::Cause::Creation)) {
            add(REFUSED, 1);
            if retry::enabled() {
                return;
            }
            let gone = with_tracker(|r| {
                let its = r.entries.get(&late.address).is_some_and(|e| Arc::ptr_eq(&e.hosted, &late.hosted));
                if its {
                    r.clear_address(late.address);
                }
                its
            });
            if gone {
                invalidate_views(late.address);
            }
        }
        return;
    }
    let refunds = read_refund_on();
    let reading = || !refunds || matches!(*late.state(), ReadState::Reading);
    if !reading() {
        add(READ_RELEASED, 1);
        return;
    }
    let footprints = late.shape.footprints(&late.hosted.desc);
    let ahead = if by_drain { READ_AHEAD_CAP } else { read_ahead_cap() };
    let memory = footprints.and_then(|f| {
        with_carved_upload(
            f.total,
            |q| reading() && (by_drain || q.bytes == 0 || q.bytes + f.total <= ahead),
            |q, cut| {
                if !by_drain {
                    charged.set(q.charge_bytes(f.total));
                }
                cut
            },
        )
    });
    let (Some(f), Some((buffer, offset, at))) = (footprints, memory) else {
        if !late.settle(if by_drain { ReadState::Refused(retry::Cause::Upload) } else { ReadState::Waiting }) {
            add(READ_RELEASED, 1);
        }
        return;
    };
    let mut hash = None;
    let reader = if by_drain { ReadCaller::Drain } else { ReadCaller::Thread };
    let snapshot = if defer && by_drain { capture::reserve(&late.shape, f) } else { None };
    let (result, detiled, _missing) = if let Some(mut bytes) = snapshot {
        let (missing, incomplete) = read_spans(late.address, bytes.write(), &late.shape.runs, reader);
        if checks_enabled() {
            hash = Some(hash_spans(bytes.read(), &late.shape.runs));
        }
        let job = Detile::new(bytes, late.shape.clone(), (buffer, offset, at));
        (ReadState::Captured(Box::new(job), incomplete), true, missing)
    } else {
        let ((detiled, wide), (missing, incomplete)) = with_guest_spans(late.address, late.shape.size, &late.shape.runs, reader, |tiled| {
            if checks_enabled() {
                hash = Some(hash_spans(tiled, &late.shape.runs));
            }
            detile_read(&late.shape.layout, tiled, at, f)
        });
        let counted = if by_drain { 0 } else { f.total };
        (ReadState::Read(detiled.then_some((buffer, offset)), counted, incomplete, wide.filter(|_| detiled)), detiled, missing)
    };
    if !late.settle(result) {
        if refunds {
            refund(charged);
        }
        add(READ_RELEASED, 1);
        return;
    }
    #[cfg(feature = "diagnostics")]
    add(if by_drain { DRAIN_READ_US } else { LATE_US }, began.elapsed().as_micros() as u64);
    if !detiled {
        add(NOT_DETILED, 1);
        return;
    }
    add(if by_drain { BYTES_AT_DRAIN } else { BYTES_AT_EVENT }, f.total);
    if by_drain {
        add(DEFERRED, 1);
    }
    #[cfg(feature = "diagnostics")]
    late.hosted.note_present_levels(late.address, &late.shape, _missing);
    if hash.is_some() || _missing > 0 {
        with_tracker(|r| {
            if let Some(e) = r.entries.get_mut(&late.address)
                && Arc::ptr_eq(&e.hosted, &late.hosted)
            {
                if hash.is_some() {
                    e.hash = hash;
                }
                #[cfg(feature = "diagnostics")]
                {
                    let serial = e.serial;
                    note_missing_levels(r, (late.address, serial), &late.shape, _missing, by_drain, crate::submission::frame::current());
                }
            }
        });
    }
}

enum ShardWork {
    Read(Arc<DeferredRead>),
    Resume(u64),
    #[cfg(test)]
    Stop,
}

#[derive(Default)]
struct Shard {
    waiting: Mutex<VecDeque<ShardWork>>,
    ready: Condvar,
}

impl Shard {
    fn waiting(&self) -> std::sync::MutexGuard<'_, VecDeque<ShardWork>> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push(&self, late: Arc<DeferredRead>) {
        self.waiting().push_back(ShardWork::Read(late));
        self.ready.notify_one();
    }

    fn resume(&self, address: u64) {
        self.waiting().push_front(ShardWork::Resume(address));
        self.ready.notify_one();
    }

    fn pop(&self) -> ShardWork {
        let mut waiting = self.waiting();
        loop {
            if let Some(work) = waiting.pop_front() {
                return work;
            }
            waiting = self.ready.wait(waiting).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn run(self: &Arc<Self>, by_address: bool, read: impl Fn(&DeferredRead)) {
        let mut parked = crate::host::FastMap::<u64, VecDeque<Arc<DeferredRead>>>::default();
        let parks = |late: &DeferredRead| {
            read(late);
            if by_address {
                return late.park(self);
            }
            drop(late.settled.wait_while(late.state(), |state| state.pending()).unwrap_or_else(|e| e.into_inner()));
            false
        };
        loop {
            match self.pop() {
                ShardWork::Read(late) => {
                    if let Some(followers) = parked.get_mut(&late.address) {
                        followers.push_back(late);
                    } else if parks(&late) {
                        parked.insert(late.address, VecDeque::new());
                    }
                }
                ShardWork::Resume(address) => {
                    let Some(followers) = parked.get_mut(&address) else { continue };
                    let mut again = false;
                    while !again && let Some(late) = followers.pop_front() {
                        again = parks(&late);
                    }
                    if !again {
                        parked.remove(&address);
                    }
                }
                #[cfg(test)]
                ShardWork::Stop => return,
            }
        }
    }
}

fn texture_threads(logical: usize, setting: Option<&str>) -> usize {
    setting
        .and_then(|s| s.trim().parse().ok())
        .filter(|n| (1..=8).contains(n))
        .unwrap_or(if logical <= 16 { 2 } else { (logical / 6).clamp(3, 4) })
}

fn shard_index(address: u64, count: usize) -> usize {
    if count <= 1 {
        return 0;
    }
    let mut x = address >> 12;
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (x ^ (x >> 31)) as usize % count
}

fn texture_shards() -> &'static [Arc<Shard>] {
    static POOL: OnceLock<Vec<Arc<Shard>>> = OnceLock::new();
    POOL.get_or_init(|| {
        let logical = crate::platform::processors::usable();
        let count = texture_threads(logical, std::env::var("COROQ_TEXEVENT_THREADS").ok().as_deref());
        let by_address = read_by_address();
        wait_log_setting();
        let mut shards = Vec::with_capacity(count);
        for i in 0..count {
            let shard = Arc::new(Shard::default());
            let reader = shard.clone();
            let name = format!("coroq-textures-{i}");
            let builder = std::thread::Builder::new().name(name);
            let run = move || {
                if std::panic::catch_unwind(crate::host::frame_thread).is_err() {
                    tracing::warn!("texture events: reader setup failed, continuing");
                }
                reader.run(by_address, |late| read_deferred(late, false, false));
            };
            match builder.spawn(run) {
                Ok(_) => shards.push(shard),
                Err(error) => tracing::warn!(%error, i, "texture events: reader unavailable"),
            }
        }
        tracing::info!(started = shards.len(), count, "texture readers (COROQ_TEXEVENT_THREADS)");
        shards
    })
}

fn send_to_texture_thread(late: &Arc<DeferredRead>) {
    let shards = texture_shards();
    if let Some(shard) = shards.get(shard_index(late.address, shards.len())) {
        shard.push(late.clone());
    }
}

struct SharedUploadBuffer {
    buffer: ID3D12Resource,
    data: *mut u8,
    used: u64,
}

#[derive(Default)]
struct DrainWork {
    uploads: Vec<QueuedUpload>,
    mirrors: Vec<u64>,
    mirrors_ahead: usize,
    unbind: Vec<(u64, Arc<Hosted>)>,
    bytes: u64,
    bytes_epoch: u64,
    arena: Option<SharedUploadBuffer>,
    objects: Vec<MirrorUpload>,
}
unsafe impl Send for DrainWork {}

impl DrainWork {
    fn charge_bytes(&mut self, bytes: u64) -> UploadCharge {
        self.bytes = self.bytes.saturating_add(bytes);
        UploadCharge { bytes, epoch: self.bytes_epoch }
    }

    fn refund_bytes(&mut self, charge: UploadCharge) {
        if charge.bytes != 0 && self.bytes_epoch == charge.epoch {
            self.bytes = self.bytes.saturating_sub(charge.bytes);
        }
    }

    fn clear_bytes(&mut self) {
        self.bytes = 0;
        self.bytes_epoch = self.bytes_epoch.wrapping_add(1);
    }
}

#[cfg(test)]
#[test]
fn a_refund_gives_back_its_charge_only_within_its_drain() {
    let mut q = DrainWork::default();
    let first = q.charge_bytes(64);
    let second = q.charge_bytes(32);
    q.refund_bytes(first);
    assert_eq!(q.bytes, 32);
    q.clear_bytes();
    let third = q.charge_bytes(16);
    q.refund_bytes(second);
    assert_eq!(q.bytes, 16);
    q.refund_bytes(third);
    assert_eq!(q.bytes, 0);
}

enum UploadNeed {
    Own(u64),
    Arena,
}

enum CreatedUpload {
    Own(ID3D12Resource, *mut u8),
    Arena(SharedUploadBuffer),
}

type Cut = (ID3D12Resource, u64, *mut u8);

fn create_upload(want: UploadNeed) -> Option<CreatedUpload> {
    let host = crate::host::host()?;
    Some(match want {
        UploadNeed::Own(len) => {
            let (buffer, data) = host.upload_buffer(crate::memory::host_pools::Pool::Upload, len)?;
            CreatedUpload::Own(buffer, data)
        }
        UploadNeed::Arena => {
            let (buffer, data) = host.upload_buffer(crate::memory::host_pools::Pool::Upload, SHARED_UPLOAD_SIZE)?;
            crate::host::name(&buffer, || "texture events' upload memory".into());
            CreatedUpload::Arena(SharedUploadBuffer { buffer, data, used: 0 })
        }
    })
}

impl DrainWork {
    fn after_read(&self, read: &Option<(usize, Arc<DeferredRead>)>) -> &[QueuedUpload] {
        if let Some((last, late)) = read
            && self.uploads.get(*last).is_some_and(|p| Arc::ptr_eq(&p.late, late))
        {
            return &self.uploads[last + 1..];
        }
        &self.uploads
    }

    fn cut(&mut self, len: u64, made: Option<CreatedUpload>) -> Result<(Cut, Option<CreatedUpload>), UploadNeed> {
        if len > DEDICATED_UPLOAD_ABOVE {
            return match made {
                Some(CreatedUpload::Own(buffer, data)) => Ok(((buffer, 0, data), None)),
                _ => Err(UploadNeed::Own(len)),
            };
        }
        let len = len.next_multiple_of(PLACEMENT_ALIGNMENT);
        let spare = if self.arena.as_ref().is_none_or(|a| a.used + len > SHARED_UPLOAD_SIZE) {
            match made {
                Some(CreatedUpload::Arena(a)) => self.arena.replace(a).map(CreatedUpload::Arena),
                _ => return Err(UploadNeed::Arena),
            }
        } else {
            made
        };
        let a = self.arena.as_mut().ok_or(UploadNeed::Arena)?;
        let at = a.used;
        a.used += len;
        Ok(((a.buffer.clone(), at, unsafe { a.data.add(at as usize) }), spare))
    }
}

fn with_carved_upload<R>(len: u64, may: impl Fn(&DrainWork) -> bool, then: impl FnOnce(&mut DrainWork, Cut) -> R) -> Option<R> {
    let want = {
        let mut g = DRAIN_WORK.lock().unwrap_or_else(|e| e.into_inner());
        let q = g.get_or_insert_with(DrainWork::default);
        if !may(q) {
            return None;
        }
        match q.cut(len, None) {
            Ok((cut, _)) => return Some(then(q, cut)),
            Err(want) => want,
        }
    };
    let made = create_upload(want)?;
    let mut g = DRAIN_WORK.lock().unwrap_or_else(|e| e.into_inner());
    let q = g.get_or_insert_with(DrainWork::default);
    if !may(q) {
        drop(g);
        drop(made);
        return None;
    }
    let (cut, spare) = q.cut(len, Some(made)).ok()?;
    let r = then(q, cut);
    drop(g);
    drop(spare);
    Some(r)
}

static DRAIN_WORK: Mutex<Option<DrainWork>> = Mutex::new(None);

fn with_drain_work<R>(f: impl FnOnce(&mut DrainWork) -> R) -> R {
    let mut g = DRAIN_WORK.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(DrainWork::default))
}

static EVENT_LOCK: Mutex<()> = Mutex::new(());

thread_local! {
    static READ_BUFFER: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy)]
enum ReadCaller {
    Thread,
    Drain,
    Object,
    #[cfg(feature = "diagnostics")]
    Check,
}

fn with_guest_spans<R>(address: u64, size: usize, runs: &[(u64, u64)], reader: ReadCaller, f: impl FnOnce(&[u8]) -> R) -> (R, (u64, bool)) {
    READ_BUFFER.with(|read| {
        let mut read = read.borrow_mut();
        if read.len() < size {
            read.resize(size, 0);
        }
        let bytes = &mut read[..size];
        let missing = read_spans(address, bytes, runs, reader);
        (f(bytes), missing)
    })
}

fn read_spans(address: u64, bytes: &mut [u8], runs: &[(u64, u64)], reader: ReadCaller) -> (u64, bool) {
    let mut incomplete = false;
    #[cfg_attr(not(feature = "diagnostics"), allow(unused_mut))]
    let mut missing = 0;
    for &(at, len) in runs {
        let (at, len) = (at as usize, len as usize);
        let Some(piece) = bytes.get_mut(at..at + len) else { continue };
        let from = address + at as u64;
        if !crate::host::read_title(from as *const u8, piece) {
            incomplete = true;
            add(UNREADABLE + reader as usize, 1);
            #[cfg(feature = "diagnostics")]
            {
                missing += (len as u64).saturating_sub(crate::textures::host_copies::mapped_bytes(from as *const u8, len));
            }
            piece.fill(0);
            crate::host::copy_mapped(piece.as_mut_ptr(), from as *const u8, len, false);
        }
    }
    (missing, incomplete)
}

#[cfg(feature = "diagnostics")]
fn note_missing_levels(r: &TextureTracker, entry: (u64, u64), shape: &Shape, missing: u64, at_drain: bool, frame: u64) {
    if missing == 0 {
        return;
    }
    add(MISSING_READS, 1);
    add(MISSING_BYTES, missing);
    let shown: u64 = shape.runs.iter().map(|r| r.1).sum();
    let seen = format!(
        "{missing:#x} of the {shown:#x} bytes of its shown levels not there at its {} read",
        if at_drain { "drain's" } else { "event's" },
    );
    static SAID: AtomicU64 = AtomicU64::new(0);
    if SAID.fetch_add(1, Relaxed) < 16 {
        tracing::warn!(
            entry = %describe_entry(r, entry.0, frame),
            seen = %seen,
            "texture events: the levels an entry shows were not all there at its read (zeros shown until a later \
             event at its address or its release; followed)"
        );
    }
    open_doubt(DOUBT_UNMAPPED, entry, None, frame, seen);
}

#[cfg(feature = "diagnostics")]
fn lowest_mapped_level(address: u64, shape: &Shape) -> u32 {
    let there = |pieces: &[(u64, u64)]| {
        pieces.iter().all(|&(at, len)| crate::textures::host_copies::mapped_bytes((address + at) as *const u8, len as usize) >= len)
    };
    (shape.held..shape.layout.desc.mips.max(shape.held + 1))
        .find(|&level| match runs(&shape.layout, level) {
            Some(pieces) => there(&pieces),
            None => level == shape.held && there(&shape.runs),
        })
        .unwrap_or(crate::diag::texture_faults::LEVEL_NONE_COMPLETE)
}

#[cfg(feature = "diagnostics")]
fn check_bound_levels(view: &View, e: &Entry) {
    let View::Placed(_, _, desc) = view else { return };
    let mips = e.shape.layout.desc.mips;
    let first = crate::textures::resource::first_mip(desc);
    let end = if desc[5] == u32::MAX { mips } else { first.saturating_add(desc[5]).min(mips) };
    let held = e.shape.held;
    let shown = first.max(held);
    let present = e.hosted.present.load(Relaxed);
    let kind = if present == crate::diag::texture_faults::LEVEL_NEVER_READ {
        if e.hosted.ready() { crate::diag::texture_faults::BIND_NEVER_COPIED } else { crate::diag::texture_faults::BIND_COPY_UNDRAINED }
    } else if present > shown {
        crate::diag::texture_faults::BIND_PAGES_MISSING
    } else if e.hosted.ready() {
        crate::diag::texture_faults::BIND_COMPLETE
    } else {
        crate::diag::texture_faults::BIND_COPY_UNDRAINED
    };
    let tex = || {
        let (width, height, slices, levels, format) = crate::textures::resource::ResourceDesc::brief_of(&e.key);
        crate::diag::texture_faults::Tex {
            address: address(desc),
            bytes: e.shape.len,
            width,
            height,
            slices,
            mips: levels,
            format,
            registry: true,
        }
    };
    crate::diag::texture_faults::record_texture_bind(kind, first < held, tex, (first, end), held, present);
}

#[cfg(feature = "diagnostics")]
pub(crate) fn drawn_object(resource: crate::device::object::This) {
    if resource.is_null() || !crate::textures::resource::evented(resource) {
        return;
    }
    let Some((memory, desc)) = crate::textures::resource::texture_memory(resource) else { return };
    let missing = with_objects(|o| o.seen.get(&(resource as usize)).map_or(0, |s| s.missing));
    let kind = match crate::textures::resource::host_copy_fed(resource) {
        Some(true) if missing > 0 => crate::diag::texture_faults::BIND_OBJECT_PAGES_MISSING,
        Some(true) => crate::diag::texture_faults::BIND_OBJECT_FED,
        _ => return,
    };
    let (width, height, slices, mips, format) = desc.brief();
    let tex = || crate::diag::texture_faults::Tex {
        address: memory as u64,
        bytes: crate::textures::resource::shared_texture_layout(&desc).and_then(|t| t.planes.first().map(|p| p.layout.size)).unwrap_or(0),
        width,
        height,
        slices,
        mips,
        format,
        registry: false,
    };
    crate::diag::texture_faults::record_texture_bind(kind, false, tex, (0, mips), 0, 0);
}

pub(crate) fn placed(view: &View) {
    let View::Placed(false, resource, desc) = view else { return };
    let _zone = coroq_telemetry::zone!("texture events: a view placed");
    let _one = EVENT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(feature = "diagnostics")]
    let began = std::time::Instant::now();
    let address = address(desc);
    if address == 0 {
        add(NO_MEMORY, 1);
        return;
    }
    if crate::textures::mips::is_handle(address) {
        return;
    }
    if crate::memory::pager::in_arena(address as usize, 1) {
        crate::textures::mips::arena_texture(address, true, resource);
    }
    let key = crate::textures::resource::placed_desc_key(resource);
    let first = crate::textures::resource::first_mip(desc);
    let serial = EVENT_SEQUENCE.fetch_add(1, Relaxed);
    let Some(shape) = cached_shape(&key, first, false) else {
        add(NO_LAYOUT, 1);
        with_tracker(|r| r.clear_address(address));
        invalidate_views(address);
        return;
    };
    let (kind, refill, others) = with_tracker(|r| {
        let found = match r.entries.get(&address) {
            Some(e) if e.key == key && e.first == first && !(e.hosted.unmade() && retry::enabled()) => {
                (REPEATED, Some(e.hosted.clone()))
            }
            Some(e) if e.key == key => (SHIFTED_LEVELS, None),
            Some(_) => (REPLACED, None),
            None => (NEW, None),
        };
        let others: Vec<(u64, u64)> = r
            .overlapping_starts(address, address + shape.len.max(1))
            .into_iter()
            .filter(|&a| a != address)
            .filter_map(|a| r.entries.get(&a).map(|e| (a, e.serial)))
            .collect();
        if !others.is_empty() {
            add(OVERLAPS, 1);
        }
        (found.0, found.1, others)
    });
    add(EVENTS + kind, 1);
    let refilled = refill.is_some();
    let hosted = match refill {
        Some(h) => h,
        None => match Hosted::from_shape(&shape, kind) {
            Some(h) => Arc::new(h),
            None => {
                add(REFUSED, 1);
                with_tracker(|r| r.clear_address(address));
                invalidate_views(address);
                return;
            }
        },
    };
    if shape.footprints(&hosted.desc).is_none() {
        add(REFUSED, 1);
        with_tracker(|r| r.clear_address(address));
        invalidate_views(address);
        return;
    }
    let hash = None;
    let frame = crate::submission::frame::current();
    #[cfg(feature = "diagnostics")]
    let chain = if checks_enabled() { crate::diag::title_writers::title_chain() } else { Default::default() };
    with_tracker(|r| {
        r.retries.forget(address);
        if !refilled {
            hosted.attach_entry();
            let replaced = r.entries.insert(
                address,
                Entry {
                    key,
                    retry_source: true,
                    first,
                    serial,
                    kind,
                    shape: shape.clone(),
                    hosted: hosted.clone(),
                    hash,
                    frame,
                    #[cfg(feature = "diagnostics")]
                    chain,
                },
            );
            if let Some(old) = replaced {
                old.hosted.detach_entry();
            }
            invalidate_views(address);
        } else if let Some(e) = r.entries.get_mut(&address)
            && Arc::ptr_eq(&e.hosted, &hosted)
        {
            (e.hash, e.frame, e.serial, e.kind) = (hash, frame, serial, kind);
            e.retry_source = true;
            #[cfg(feature = "diagnostics")]
            {
                e.chain = chain;
            }
        }
        #[cfg(feature = "diagnostics")]
        {
            for &other in &others {
                open_doubt(DOUBT_OVERLAP, other, Some((address, serial)), frame, String::new());
            }
        }
        hosted.queued.fetch_add(1, Relaxed);
        let late = DeferredRead::new(hosted, shape, address);
        with_drain_work(|q| q.uploads.push(QueuedUpload { late: late.clone(), frame }));
        let _zone = coroq_telemetry::zone!("texture events: the placement handed to the reader");
        send_to_texture_thread(&late);
    });
    #[cfg(not(feature = "diagnostics"))]
    let _ = others;
    #[cfg(feature = "diagnostics")]
    add(EVENT_US, began.elapsed().as_micros() as u64);
}

pub(crate) fn slot_writing(handle: u64, key: u64) {
    written::note(handle, key);
}

pub(crate) fn slot_written(handle: u64) {
    let left = with_drain_work(|q| {
        q.mirrors.push(handle);
        q.mirrors.len() - q.mirrors_ahead
    });
    crate::submission::descriptor::written_ahead::written(left);
}

pub(crate) fn written_left() -> usize {
    with_drain_work(|q| q.mirrors.len() - q.mirrors_ahead)
}

pub(crate) fn written_part(most: usize) -> Vec<u64> {
    with_drain_work(|q| {
        let from = q.mirrors_ahead;
        q.mirrors_ahead = q.mirrors.len().min(from + most);
        q.mirrors[from..q.mirrors_ahead].to_vec()
    })
}

#[cfg(feature = "diagnostics")]
pub(crate) fn left(view: &View) {
    if let View::Placed(false, resource, desc) = view
        && resource[0] != DIMENSION_BUFFER
    {
        match crate::textures::resource::object_at(address(desc)) {
            Some(crate::textures::resource::ObjectAt::HostWritten) => add(LEFT_HOST_WRITTEN, 1),
            Some(crate::textures::resource::ObjectAt::Created) => add(LEFT_CREATED, 1),
            None => {}
        }
    }
}

fn invalidate_views(address: u64) {
    if crate::textures::mips::is_handle(address) {
        crate::submission::descriptor::stage::mips_changed(&[address]);
    } else {
        crate::submission::descriptor::stage::placed_texture_changed(address);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Miss {
    NoEntry,
    Other,
    NoMemory,
    Creation,
}

#[cfg(feature = "diagnostics")]
static DRAIN_DELAYS: [[AtomicU64; 6]; 2] = [const { [const { AtomicU64::new(0) }; 6] }; 2];
#[cfg(feature = "diagnostics")]
static DRAIN_DELAY_MAX: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "diagnostics")]
static QUEUED_COPY_BINDS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

#[cfg(feature = "diagnostics")]
fn record_drain_delay(frames: u64, later: bool) {
    let bucket = match frames {
        0..=2 => frames as usize,
        3..=4 => 3,
        5..=8 => 4,
        _ => 5,
    };
    DRAIN_DELAYS[usize::from(later)][bucket].fetch_add(1, Relaxed);
    DRAIN_DELAY_MAX.fetch_max(frames, Relaxed);
}

pub(crate) fn timing_picked(view: &View) {
    if !crate::textures::mips::timing::tracking() {
        return;
    }
    let View::Placed(false, resource, desc) = view else { return };
    let handle = address(desc);
    if resource[0] == DIMENSION_BUFFER
        || !crate::textures::mips::is_handle(handle)
        || !crate::textures::mips::timing::awaits_a_draw(handle)
    {
        return;
    }
    let key = crate::textures::resource::placed_desc_key(resource);
    with_tracker(|r| {
        if let Some(e) = r.entries.get(&handle).filter(|e| e.key == key) {
            crate::textures::mips::timing::drawn(
                handle, e.first, crate::submission::frame::current(), Arc::as_ptr(&e.hosted) as usize,
            );
        }
    });
}

#[cfg(feature = "diagnostics")]
pub(crate) fn picked(view: &View) {
    let View::Placed(false, resource, desc) = view else { return };
    if resource[0] == DIMENSION_BUFFER {
        return;
    }
    let key = crate::textures::resource::placed_desc_key(resource);
    let Some((ready, queued)) = with_tracker(|r| {
        r.entries.get(&address(desc)).filter(|e| e.key == key).map(|e| {
            check_bound_levels(view, e);
            (e.hosted.ready(), e.hosted.queued.load(Relaxed))
        })
    }) else {
        return;
    };
    QUEUED_COPY_BINDS[2].fetch_add(1, Relaxed);
    if queued > 0 {
        QUEUED_COPY_BINDS[usize::from(ready)].fetch_add(1, Relaxed);
    }
}

#[cfg(feature = "diagnostics")]
fn report_drain_delays(frames: f64) {
    let w = DRAIN_DELAYS.each_ref().map(|k| k.each_ref().map(|n| n.swap(0, Relaxed) as f64 / frames));
    let most = DRAIN_DELAY_MAX.swap(0, Relaxed);
    let picks = QUEUED_COPY_BINDS.each_ref().map(|n| n.swap(0, Relaxed) as f64 / frames);
    let row = |k: &[f64; 6]| format!("{:.1}/{:.1}/{:.1}/{:.1}/{:.1}/{:.1}", k[0], k[1], k[2], k[3], k[4], k[5]);
    tracing::debug!(
        "  texture events' copies per frame by frames from the event to the drain (0/1/2/3-4/5-8/more): an entry's \
         first {}, a later one {}; the most {most} frames; stage binds' picks of a registry texture {:.1}, of them \
         with a copy queued and not drained: its first {:.1}, a later one {:.1}",
        row(&w[0]),
        row(&w[1]),
        picks[2],
        picks[0],
        picks[1],
    );
}

#[cfg(feature = "diagnostics")]
pub(crate) fn peek_ready(view: &View) -> Option<bool> {
    let View::Placed(false, resource, desc) = view else { return None };
    let key = crate::textures::resource::placed_desc_key(resource);
    with_tracker(|r| r.entries.get(&address(desc)).filter(|e| e.key == key).map(|e| e.hosted.ready()))
}

pub(crate) fn lookup(view: &View) -> Result<(Arc<Hosted>, [u32; 10]), Miss> {
    with_tracker(|r| resolve_view(r, view)).take()
}

pub(crate) struct Found {
    texture: Result<(Arc<Hosted>, [u32; 10]), Miss>,
    miss: Option<usize>,
    clamped: bool,
}

impl Found {
    fn absent(miss: Miss, count: Option<usize>) -> Found {
        Found { texture: Err(miss), miss: count, clamped: false }
    }

    pub(crate) fn take(self) -> Result<(Arc<Hosted>, [u32; 10]), Miss> {
        if self.clamped {
            add(CLAMPED, 1);
        }
        if let Some(count) = self.miss {
            add(count, 1);
        }
        self.texture
    }
}

fn resolve_view(r: &TextureTracker, view: &View) -> Found {
    let View::Placed(false, resource, desc) = view else { return Found::absent(Miss::Other, None) };
    let address = address(desc);
    if address == 0 {
        return Found::absent(Miss::NoMemory, None);
    }
    let key = crate::textures::resource::placed_desc_key(resource);
    let e = match r.entries.get(&address) {
        Some(e) if e.key == key => e,
        Some(_) => return Found::absent(Miss::Other, Some(NO_TEXTURE_OTHER)),
        None if crate::textures::mips::is_handle(address) => return Found::absent(Miss::Creation, Some(CREATION_NULL)),
        None => return Found::absent(Miss::NoEntry, Some(NO_TEXTURE_NONE)),
    };
    let clamped = e.first != crate::textures::resource::first_mip(desc);
    let Ok(mut words) = <[u32; 10]>::try_from(&desc[..10]) else {
        return Found { texture: Err(Miss::Other), miss: None, clamped };
    };
    if e.shape.held > 0 && !rebase_view_levels(&mut words, e.shape.base, e.shape.held, e.shape.levels) {
        return Found { texture: Err(Miss::Other), miss: Some(NO_TEXTURE_OTHER), clamped };
    }
    Found { texture: Ok((e.hosted.clone(), words)), miss: None, clamped }
}

fn rebase_view_levels(w: &mut [u32; 10], base: u32, held: u32, levels: u32) -> bool {
    let clamp_at = match w[1] {
        2 | 8 | 9 => 6,
        3 | 10 => 8,
        4 => 7,
        5 => 9,
        _ => return false,
    };
    let levels = levels.max(1);
    let (first, count) = (w[4], w[5]);
    let host_first = first.max(held).saturating_sub(base).min(levels - 1);
    w[5] = if count == u32::MAX {
        u32::MAX
    } else {
        first.saturating_add(count).saturating_sub(base).saturating_sub(host_first).clamp(1, levels - host_first)
    };
    w[4] = host_first;
    let clamp = f32::from_bits(w[clamp_at]);
    w[clamp_at] = (clamp - base as f32).max(0.0).to_bits();
    true
}

pub(crate) fn unshown(handle: u64) {
    forget_shown(handle);
}

pub(crate) fn hold_refused(handle: u64, key: u64, view: &View) {
    let Ok((hosted, _)) = lookup(view) else { return };
    if !hosted.lacking() || hosted.unmade() {
        return;
    }
    let hold = SlotHold {
        key,
        hosted,
        started: crate::host::started(),
        frame: crate::submission::frame::current(),
        due: false,
        nothing: true,
    };
    if lock_holds().insert(handle, hold).is_none() {
        HOLD_COUNT.fetch_add(1, Relaxed);
    }
}

pub(crate) fn not_shown(handle: u64) {
    forget_shown(handle);
    not_held(handle);
}

pub(crate) fn not_held(handle: u64) {
    if HOLD_COUNT.load(Relaxed) > 0
        && let Some(h) = lock_holds().remove(&handle)
    {
        HOLD_COUNT.fetch_sub(1, Relaxed);
        h.record_abandon(HOLD_END_UNTRACKED_VIEW);
    }
}

struct SlotView {
    address: u64,
    hosted: Arc<Hosted>,
    key: [u32; 14],
    view: [u32; 10],
}

const PRIOR_SAME: usize = 0;
const PRIOR_EMPTY: usize = 1;
const PRIOR_COPIED: usize = 2;
const PRIOR_OTHER: usize = 3;
const PRIOR_IN_PLACE: usize = 4;
const PRIOR_MOVED: usize = 5;
#[cfg(feature = "diagnostics")]
const PRIOR_CLASSES: usize = 6;

const HOLD_END_EMPTIED: usize = 0;
const HOLD_END_OTHER_RECORD: usize = 1;
const HOLD_END_UNTRACKED_VIEW: usize = 2;
const HOLD_END_TEXTURE_LEFT: usize = 3;
const HOLD_END_RESTORED: usize = 4;
const HOLD_END_UNBUILT: usize = 5;

struct SlotHold {
    key: u64,
    hosted: Arc<Hosted>,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    started: u64,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    frame: u64,
    due: bool,
    nothing: bool,
}

impl SlotHold {
    fn record_flip(&self) {
        add(FLIPS, 1);
        #[cfg(feature = "diagnostics")]
        {
            let subs = crate::host::started().saturating_sub(self.started);
            let frames = crate::submission::frame::current().saturating_sub(self.frame);
            add(HELD_SUBMISSIONS, subs);
            add(HELD_FRAMES, frames);
            HOLD_LONGEST[0].fetch_max(subs, Relaxed);
            HOLD_LONGEST[1].fetch_max(frames, Relaxed);
        }
    }

    fn record_abandon(&self, why: usize) {
        add(GIVEN_UP + why, 1);
    }
}

static HOLDS: Mutex<BTreeMap<u64, SlotHold>> = Mutex::new(BTreeMap::new());
static HOLD_COUNT: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "diagnostics")]
static HOLD_LONGEST: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn lock_holds() -> std::sync::MutexGuard<'static, BTreeMap<u64, SlotHold>> {
    HOLDS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) enum Hold {
    Keep,
    Leave,
    Make(Option<Making>, Found),
}

#[derive(Clone, Copy)]
pub(crate) struct Making {
    class: usize,
    early: Option<bool>,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    diag: ExposureDetail,
}

#[cfg(not(feature = "diagnostics"))]
type ExposureDetail = ();
#[cfg(feature = "diagnostics")]
#[derive(Clone, Copy)]
struct ExposureDetail {
    handle: u64,
    before_sub: u64,
    moved: Option<bool>,
    before: u8,
    address: u64,
    first: u32,
    key: [u32; 14],
    old_address: Option<u64>,
}

fn assess_exposure(new: &Hosted) -> Option<bool> {
    (!new.copy_precedes_readers()).then(|| crate::host::finished() >= crate::host::started())
}

fn count_exposure(class: usize, early: Option<bool>) {
    match early {
        Some(false) => add(EXPOSED + class, 1),
        Some(true) => add(IDLE + class, 1),
        None => {}
    }
}

pub(crate) fn slot_made(m: Making) {
    add(SLOT_MADE + m.class, 1);
    count_exposure(m.class, m.early);
    #[cfg(feature = "diagnostics")]
    if m.early == Some(false) && m.class != PRIOR_SAME {
        let d = m.diag;
        let in_flight = crate::diag::texture_faults::in_flight(d.handle, d.before_sub);
        let name = || {
            let (width, height, slices, mips, format) = crate::textures::resource::ResourceDesc::brief_of(&d.key);
            format!(
                "{:#x} first level {} of {width}x{height}x{slices} format {format} levels {mips}; the slot showed {}",
                d.address,
                d.first,
                d.old_address.map_or("nothing of the registry".to_owned(), |a| format!("a texture at {a:#x}")),
            )
        };
        crate::diag::texture_faults::record_exposed_slot(m.class, false, d.moved, d.before, in_flight, name);
    }
}

#[cfg(feature = "diagnostics")]
fn first_reader_submission(new: &Hosted) -> u64 {
    match new.sent.load(Relaxed) {
        0 => crate::host::started() + 1,
        sent => sent,
    }
}

fn same_view_elsewhere(old_key: &[u32; 14], old: &[u32; 10], new_key: &[u32; 14], new: &[u32; 16]) -> bool {
    old_key == new_key
        && old[0] == new[0]
        && old[1] == new[1]
        && matches!(new[1], 4 | 5 | 8 | 9 | 10)
        && (!matches!(new[1], 5 | 10) || (old[6], old[7]) == (new[6], new[7]))
        && crate::textures::resource::first_mip(old) == crate::textures::resource::first_mip(new)
}

const A_FEW: usize = 2;

type Holds = BTreeMap<u64, SlotHold>;

fn holds_if_any() -> Option<std::sync::MutexGuard<'static, Holds>> {
    (HOLD_COUNT.load(Relaxed) > 0).then(lock_holds)
}

fn due_now(handle: u64, key: u64, for_draw: bool, ahead: bool, holds: Option<&Holds>) -> Option<bool> {
    let Some(h) = holds.and_then(|holds| holds.get(&handle)).filter(|h| h.key == key) else { return Some(false) };
    let by_the_submission = !ahead && !for_draw && !crate::host::slots_shown_apart();
    let due = h.due || by_the_submission && h.hosted.copy_precedes_readers();
    if !due && for_draw {
        add(HELD_BINDS, 1);
    }
    due.then_some(true)
}

pub(crate) fn hold(handle: u64, key: u64, view: &View, for_draw: bool, ahead: bool) -> Hold {
    let due = due_now(handle, key, for_draw, ahead, holds_if_any().as_deref());
    match Look::at((handle, key, view), for_draw, ahead, due) {
        Ok(look) => settle(with_tracker(|r| r.judge(look)), &mut holds_if_any()),
        Err(told) => told,
    }
}

pub(crate) fn hold_together(slots: &[(u64, u64, &View)]) -> Vec<Hold> {
    let due: Vec<Option<bool>> = {
        let holds = holds_if_any();
        slots.iter().map(|&(handle, key, _)| due_now(handle, key, false, false, holds.as_deref())).collect()
    };
    let looks: Vec<Result<Look<'_>, Hold>> =
        slots.iter().zip(due).map(|(&slot, due)| Look::at(slot, false, false, due)).collect();
    let judged: Vec<Result<Judged, Hold>> = with_tracker(|r| {
        if looks.len() > A_FEW {
            r.ask_for(&looks);
        }
        looks.into_iter().map(|look| look.map(|look| r.judge(look))).collect()
    });
    let mut holds = holds_if_any();
    judged.into_iter().map(|judged| judged.map_or_else(|told| told, |judged| settle(judged, &mut holds))).collect()
}

struct Look<'a> {
    handle: u64,
    key: u64,
    view: &'a View,
    resource: &'a [u32; 14],
    desc: &'a [u32; 16],
    for_draw: bool,
    ahead: bool,
    due: bool,
    own: bool,
    claim: shown::Claim<'static>,
}

struct Judged {
    handle: u64,
    key: u64,
    for_draw: bool,
    ahead: bool,
    texture: Found,
    found: Result<(Arc<Hosted>, usize, Option<bool>, bool, ExposureDetail), bool>,
    claim: shown::Claim<'static>,
}

impl<'a> Look<'a> {
    fn at(
        (handle, key, view): (u64, u64, &'a View),
        for_draw: bool,
        ahead: bool,
        due: Option<bool>,
    ) -> Result<Self, Hold> {
        let View::Placed(false, resource, desc) = view else {
            return Err(Hold::Make(None, Found::absent(Miss::Other, None)));
        };
        let due = due.ok_or(Hold::Keep)?;
        let own = written::is(handle, key);
        Ok(Self { handle, key, view, resource, desc, for_draw, ahead, due, own, claim: SHOWN.claim(handle) })
    }
}

impl TextureTracker {
    fn ask_for(&self, looks: &[Result<Look<'_>, Hold>]) {
        use crate::submission::draw::{prefetch, prefetch_all};
        let looks = || looks.iter().filter_map(|look| look.as_ref().ok());
        let counts_of = |hosted: &Arc<Hosted>| Arc::as_ptr(hosted) as u64 - 16;
        for look in looks() {
            self.entries.ask_for(address(look.desc));
            self.by_address.ask_for(address(look.desc));
        }
        for look in looks() {
            if let Some(shown) = self.by_handle.get(&look.handle) {
                self.by_address.ask_for(shown.address);
                prefetch(counts_of(&shown.hosted));
            }
        }
        for look in looks() {
            if let Some(e) = self.entries.get(&address(look.desc)) {
                prefetch(counts_of(&e.hosted));
                prefetch_all(&*e.hosted);
                prefetch(Arc::as_ptr(&e.shape) as u64);
            }
        }
    }

    fn judge(&mut self, look: Look<'_>) -> Judged {
        let r = self;
        let Look { handle, key, view, resource, desc, for_draw, ahead, due, own, claim } = look;
        let judged = |texture, found| Judged { handle, key, for_draw, ahead, texture, found, claim };
        let address = address(desc);
        let new_key = crate::textures::resource::placed_desc_key(resource);
        let texture = resolve_view(r, view);
        let (showing, released) = r.showed(handle);
        let new = match &texture.texture {
            Ok((hosted, _)) => Some(hosted.clone()),
            Err(_) => r.entries.get(&address).filter(|e| e.key == new_key).map(|e| e.hosted.clone()),
        };
        let Some(new) = new else {
            let released = released && showing.is_some();
            if !released && !ahead {
                r.record_shown(handle, view, &texture);
            }
            return judged(texture, Err(released));
        };
        let same_mip_handle = |s: &SlotView| s.address == address && crate::textures::mips::is_handle(address);
        let class = match showing {
            None => PRIOR_EMPTY,
            Some(s) if Arc::ptr_eq(&s.hosted, &new) => PRIOR_SAME,
            Some(s) if !own && !same_mip_handle(s) => PRIOR_COPIED,
            Some(s) if is_residency_change(&s.key, &s.view, &new_key, desc) => {
                if s.address == address { PRIOR_IN_PLACE } else { PRIOR_MOVED }
            }
            Some(s) if same_view_elsewhere(&s.key, &s.view, &new_key, desc) => {
                if s.address == address { PRIOR_IN_PLACE } else { PRIOR_MOVED }
            }
            Some(_) => PRIOR_OTHER,
        };
        if released && showing.is_some() {
            add(LINGER_MADE + usize::from(matches!(class, PRIOR_IN_PLACE | PRIOR_MOVED)), 1);
        }
        #[cfg(feature = "diagnostics")]
        if !r.waiting.is_empty() && r.waiting.contains_key(&address) {
            add(HANDLE_MADE_WAITING, 1);
        }
        if desc[1] == 8 && matches!(class, PRIOR_IN_PLACE | PRIOR_MOVED) {
            add(VOLUME_SAME, 1);
        }
        #[cfg(feature = "diagnostics")]
        let diag = {
            let moved = matches!(class, PRIOR_OTHER | PRIOR_MOVED).then_some(showing).flatten().and_then(|s| {
                (s.address != address && same_view_elsewhere(&s.key, &s.view, &new_key, desc))
                    .then(|| r.entries.get(&s.address).is_some_and(|e| Arc::ptr_eq(&s.hosted, &e.hosted)))
            });
            ExposureDetail {
                handle,
                before_sub: first_reader_submission(&new),
                moved,
                before: if own { crate::diag::texture_faults::SOURCE_OWN_RECORD } else { crate::diag::texture_faults::SOURCE_COPIED_RECORD },
                address,
                first: crate::textures::resource::first_mip(desc),
                key: new_key,
                old_address: showing.map(|s| s.address),
            }
        };
        #[cfg(not(feature = "diagnostics"))]
        let diag = ();
        let early = if class == PRIOR_SAME { None } else { assess_exposure(&new) };
        let unfilled = early.is_some() && matches!(class, PRIOR_IN_PLACE | PRIOR_MOVED | PRIOR_EMPTY);
        let later = !due && !(ahead && early.is_none());
        let apart = later && matches!(class, PRIOR_IN_PLACE | PRIOR_MOVED) && crate::host::slots_shown_apart();
        let keep = unfilled || apart;
        let leave = ahead && !keep && early.is_some();
        if !keep && !leave {
            r.record_shown(handle, view, &texture);
        }
        judged(texture, Ok((new, class, early, keep, diag)))
    }
}

fn settle(judged: Judged, held: &mut Option<std::sync::MutexGuard<'static, Holds>>) -> Hold {
    let Judged { handle, key, for_draw, ahead, texture, found, claim } = judged;
    drop(claim);
    if ahead && !matches!(found, Ok((_, _, None, ..) | (_, _, _, true, _))) {
        return Hold::Leave;
    }
    let (new, class, early, keep, diag) = match found {
        Ok(found) => found,
        Err(released) => {
            if let Some(h) = held.as_mut().and_then(|h| h.remove(&handle)) {
                HOLD_COUNT.fetch_sub(1, Relaxed);
                h.record_abandon(HOLD_END_TEXTURE_LEFT);
            }
            if released {
                add(LINGER_KEPT, 1);
                return Hold::Keep;
            }
            return Hold::Make(None, texture);
        }
    };
    if keep {
        let held = held.get_or_insert_with(self::lock_holds);
        match held.get_mut(&handle) {
            Some(h) => {
                if !Arc::ptr_eq(&h.hosted, &new) {
                    add(HELD_NEWER, 1);
                }
                (h.key, h.hosted, h.due) = (key, new, false);
                h.nothing &= class == PRIOR_EMPTY;
            }
            None => {
                held.insert(
                    handle,
                    SlotHold {
                        key,
                        hosted: new,
                        started: crate::host::started(),
                        frame: crate::submission::frame::current(),
                        due: false,
                        nothing: class == PRIOR_EMPTY,
                    },
                );
                HOLD_COUNT.fetch_add(1, Relaxed);
                count_exposure(class, early);
                #[cfg(feature = "diagnostics")]
                if early == Some(false) {
                    let in_flight = crate::diag::texture_faults::in_flight(handle, diag.before_sub);
                    crate::diag::texture_faults::record_exposed_slot(class, true, diag.moved, 0, in_flight, String::new);
                }
            }
        }
        if for_draw {
            add(HELD_BINDS, 1);
        }
        return Hold::Keep;
    }
    if let Some(h) = held.as_mut().and_then(|h| h.remove(&handle)) {
        HOLD_COUNT.fetch_sub(1, Relaxed);
        match class {
            PRIOR_IN_PLACE | PRIOR_MOVED => h.record_flip(),
            PRIOR_EMPTY if h.nothing => h.record_flip(),
            PRIOR_EMPTY => h.record_abandon(HOLD_END_EMPTIED),
            PRIOR_SAME => h.record_flip(),
            _ => h.record_abandon(HOLD_END_OTHER_RECORD),
        }
    }
    Hold::Make(Some(Making { class, early, diag }), texture)
}

fn is_residency_change(old_key: &[u32; 14], old: &[u32; 10], new_key: &[u32; 14], new: &[u32; 16]) -> bool {
    let dimension = new[1];
    if old[0] != new[0] || old[1] != dimension || !matches!(dimension, 4 | 5 | 8 | 9 | 10) {
        return false;
    }
    if matches!(dimension, 5 | 10) && (old[6], old[7]) != (new[6], new[7]) {
        return false;
    }
    if [0, 2, 3, 8, 9, 10, 11, 12].iter().any(|&i| old_key[i] != new_key[i]) || old_key[7] & 0xFFFF != new_key[7] & 0xFFFF {
        return false;
    }
    if old_key == new_key {
        return crate::textures::resource::first_mip(old) != crate::textures::resource::first_mip(new);
    }
    let (old_levels, new_levels) = (old_key[7] >> 16, new_key[7] >> 16);
    let (big, small, shift) = if old_levels > new_levels {
        (old_key, new_key, old_levels - new_levels)
    } else {
        (new_key, old_key, new_levels.saturating_sub(old_levels))
    };
    (1..16).contains(&shift)
        && big[5] == 0
        && small[5] == 0
        && (big[4] >> shift).max(1) == small[4]
        && (big[6] >> shift).max(1) == small[6]
}

pub(crate) fn slots_wait() -> bool {
    HOLD_COUNT.load(Relaxed) > 0 || KEPT_RELEASED_COUNT.load(Relaxed) > 0
}

pub(crate) fn due() -> Vec<u64> {
    due_among(|_| true)
}

pub(crate) fn due_unshown() -> Vec<u64> {
    due_among(|h| h.nothing)
}

fn due_among(wanted: impl Fn(&SlotHold) -> bool) -> Vec<u64> {
    let mut due = Vec::new();
    if HOLD_COUNT.load(Relaxed) > 0 {
        let mut held = lock_holds();
        let ready = |h: &SlotHold| h.hosted.left.load(Relaxed) || h.hosted.copy_precedes_readers();
        due.extend(held.iter_mut().filter(|(_, h)| wanted(h) && ready(h)).map(|(&handle, h)| {
            h.due = true;
            handle
        }));
    }
    due
}

struct KeptReleased {
    number: u64,
    since: u64,
    stamp: u64,
    handle: u64,
    hosted: Arc<Hosted>,
}

impl KeptReleased {
    fn step(&mut self, frame: u64, started: u64, finished: u64, wait: u64) -> bool {
        if self.stamp == 0 {
            if self.since.saturating_add(wait) <= frame {
                self.stamp = started.saturating_add(1).max(self.number);
            }
            return false;
        }
        self.stamp <= finished
    }
}

static KEPT_RELEASED: Mutex<Vec<KeptReleased>> = Mutex::new(Vec::new());
static KEPT_RELEASED_COUNT: AtomicU64 = AtomicU64::new(0);

fn keep_released_frames_for(buffers: u64) -> u64 {
    buffers.max(3)
}

fn keep_released_frames() -> u64 {
    keep_released_frames_for(crate::submission::slotfree::swap_buffers())
}

pub(crate) fn linger(handle: u64, hosted: Arc<Hosted>, number: u64) {
    add(LINGER_BEGUN, 1);
    KEPT_RELEASED.lock().unwrap_or_else(|e| e.into_inner()).push(KeptReleased {
        number,
        since: crate::submission::frame::current(),
        stamp: 0,
        handle,
        hosted,
    });
    KEPT_RELEASED_COUNT.fetch_add(1, Relaxed);
}

pub(crate) fn lingered(finished: u64) -> Vec<(u64, Arc<Hosted>)> {
    if KEPT_RELEASED_COUNT.load(Relaxed) == 0 {
        return Vec::new();
    }
    let frame = crate::submission::frame::current();
    let started = crate::host::started();
    let wait = keep_released_frames();
    let holding = (HOLD_COUNT.load(Relaxed) > 0).then(lock_holds);
    let mut over = Vec::new();
    {
        let mut all = KEPT_RELEASED.lock().unwrap_or_else(|e| e.into_inner());
        let freed_holding = (WITHHELD_COUNT.load(Relaxed) > 0).then(lock_withheld);
        let freed_held = |handle: &u64| freed_holding.as_ref().is_some_and(|f| f.contains_key(handle));
        let mut i = 0;
        while i < all.len() {
            let one = &mut all[i];
            if one.step(frame, started, finished, wait)
                && !holding.as_ref().is_some_and(|h| h.contains_key(&one.handle))
                && !freed_held(&one.handle)
            {
                let KeptReleased { handle, hosted, .. } = all.swap_remove(i);
                over.push((handle, hosted));
            } else {
                i += 1;
            }
        }
    }
    drop(holding);
    if over.is_empty() {
        return over;
    }
    KEPT_RELEASED_COUNT.fetch_sub(over.len() as u64, Relaxed);
    with_tracker(|r| {
        over.retain(|(handle, hosted)| {
            if r.lingering.get(handle).is_some_and(|shown| Arc::ptr_eq(&shown.hosted, hosted)) {
                r.lingering.remove(handle);
            }
            !r.by_handle.contains_key(handle)
        });
    });
    over
}

pub(crate) fn linger_over(handle: u64) -> bool {
    with_tracker(|r| {
        !r.by_handle.contains_key(&handle)
            && !(HOLD_COUNT.load(Relaxed) > 0 && lock_holds().contains_key(&handle))
            && !(WITHHELD_COUNT.load(Relaxed) > 0 && lock_withheld().contains_key(&handle))
    })
}

pub(crate) fn record_as_made(handle: u64) {
    if HOLD_COUNT.load(Relaxed) > 0
        && let Some(h) = lock_holds().remove(&handle)
    {
        HOLD_COUNT.fetch_sub(1, Relaxed);
        h.record_abandon(HOLD_END_RESTORED);
    }
}

pub(crate) fn tried(handle: u64) {
    let mut held = lock_holds();
    if held.get(&handle).is_some_and(|h| h.due)
        && let Some(h) = held.remove(&handle)
    {
        HOLD_COUNT.fetch_sub(1, Relaxed);
        h.record_abandon(HOLD_END_UNBUILT);
    }
}

pub(crate) fn flips_took(_us: u64) {
    add(FLIP_US, _us);
}

pub(crate) fn released(start: usize, len: usize) {
    let _ = release_range(start as u64, len as u64, RELEASES);
}

pub fn unmapped(at: usize, len: usize) {
    let _ = release_range(at as u64, len as u64, UNMAPS);
}

pub(crate) fn slot_freed(handle: u64) {
    let began = crate::host::started();
    let frame = crate::submission::frame::current();
    let claim = SHOWN.claim(handle);
    let showed = with_tracker(|r| {
        let lingering = r.lingering.get(&handle).map(|shown| shown.hosted.clone());
        let shows = r.by_handle.get(&handle).map(|shown| shown.hosted.clone());
        r.clear_slot(handle);
        written::forget(handle);
        if let Some(hosted) = &shows {
            with_drain_work(|q| q.unbind.push((handle, hosted.clone())));
        }
        let showed = shows.or(lingering);
        let mut freed = lock_withheld();
        if freed.contains_key(&handle) {
            add(FREED_RENEWED, 1);
        } else if let Some(hosted) = &showed {
            freed.insert(handle, WithheldSlot { began, frame, showed: hosted.clone() });
            WITHHELD_COUNT.fetch_add(1, Relaxed);
            add(FREED_BEGUN, 1);
        }
        showed.is_some()
    });
    drop(claim);
    if showed {
        add(FREED_SHOWING, 1);
    }
    if HOLD_COUNT.load(Relaxed) > 0
        && let Some(h) = lock_holds().remove(&handle)
    {
        HOLD_COUNT.fetch_sub(1, Relaxed);
        h.record_abandon(HOLD_END_UNTRACKED_VIEW);
        add(FREED_HELD, 1);
    }
}

pub(crate) fn slot_returning(handle: u64) {
    if WITHHELD_COUNT.load(Relaxed) == 0 {
        return;
    }
    let Some(f) = lock_withheld().remove(&handle) else { return };
    WITHHELD_COUNT.fetch_sub(1, Relaxed);
    add(FREED_ENDED, 1);
    #[cfg(feature = "diagnostics")]
    {
        let subs = crate::host::started().saturating_sub(f.began);
        let frames = crate::submission::frame::current().saturating_sub(f.frame);
        add(FREED_SUBMISSIONS, subs);
        add(FREED_FRAMES, frames);
        WITHHELD_LONGEST[0].fetch_max(subs, Relaxed);
        WITHHELD_LONGEST[1].fetch_max(frames, Relaxed);
    }
    crate::submission::descriptor::mirror_now(handle);
    drop(f);
}

struct WithheldSlot {
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    began: u64,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    frame: u64,
    #[allow(dead_code)]
    showed: Arc<Hosted>,
}

static WITHHELD: Mutex<BTreeMap<u64, WithheldSlot>> = Mutex::new(BTreeMap::new());
static WITHHELD_COUNT: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "diagnostics")]
static WITHHELD_LONGEST: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn lock_withheld() -> std::sync::MutexGuard<'static, BTreeMap<u64, WithheldSlot>> {
    WITHHELD.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn freed_held(handle: u64, view: Option<&View>, for_draw: bool) -> bool {
    if WITHHELD_COUNT.load(Relaxed) == 0 {
        return false;
    }
    let mut all = lock_withheld();
    if !all.contains_key(&handle) {
        return false;
    }
    if view.is_some() {
        all.remove(&handle);
        WITHHELD_COUNT.fetch_sub(1, Relaxed);
        add(FREED_WRITTEN, 1);
        return false;
    }
    if for_draw {
        add(FREED_BINDS, 1);
    }
    true
}

pub(crate) fn handle_released(handle: u64) {
    let _ = release_range(handle, 1, HANDLE_RELEASES);
}

pub(crate) fn handles_released(handles: &[u64]) {
    if handles.is_empty() {
        return;
    }
    add(HANDLE_RELEASES, handles.len() as u64);
    for &handle in handles {
        crate::tape::note(crate::tape::Hook::TextureLeft, &[handle, 1], &[]);
    }
    crate::submission::descriptor::stage::places_left(handles);
    let gone = with_tracker(|r| {
        let (mut gone, mut unbind) = (Vec::with_capacity(handles.len()), Vec::new());
        for &handle in handles {
            if r.entries.contains_key(&handle) {
                r.remove_at(handle);
                gone.push(handle);
            }
            r.unbind_at(handle, &mut unbind);
        }
        if !unbind.is_empty() {
            with_drain_work(|q| q.unbind.extend(unbind));
        }
        gone
    });
    add(REMOVED, gone.len() as u64);
    crate::submission::descriptor::stage::mips_changed(&gone);
}

pub(crate) fn handle_shows(handle: u64, key: [u32; 14], first: u32, shape: Arc<Shape>, hosted: Arc<Hosted>) {
    let serial = EVENT_SEQUENCE.fetch_add(1, Relaxed);
    let frame = crate::submission::frame::current();
    let replaced = with_tracker(|r| {
        let waits = hosted.sent.load(Relaxed) == 0 && r.entries.contains_key(&handle);
        hosted.attach_entry();
        let entry = Entry {
            key,
            retry_source: false,
            first,
            serial,
            kind: SHIFTED_LEVELS,
            shape,
            hosted,
            hash: None,
            frame,
            #[cfg(feature = "diagnostics")]
            chain: Default::default(),
        };
        if waits {
            r.waiting.entry(handle).or_default().push(entry);
            add(HANDLE_WAITED, 1);
            return false;
        }
        if let Some(old) = r.entries.insert(handle, entry) {
            old.hosted.detach_entry();
        }
        if let Some(passed) = r.waiting.remove(&handle) {
            add(HANDLE_PASSED, passed.len() as u64);
            for e in passed {
                e.hosted.detach_entry();
            }
        }
        true
    });
    if replaced {
        recorded::noted(handle);
        invalidate_views(handle);
    }
}

pub(crate) fn handles_sent(sent: &[(u64, Option<u64>, Arc<Hosted>)]) {
    if sent.is_empty() {
        return;
    }
    let mut changed = with_tracker(|r| {
        let mut changed = Vec::with_capacity(sent.len().min(r.waiting.len()));
        for (handle, _, hosted) in sent {
            if r.waiting.is_empty() {
                break;
            }
            if handle_sent_in(r, *handle, hosted) {
                changed.push(*handle);
            }
        }
        changed
    });
    if changed.len() > 1 {
        let mut seen = std::collections::HashSet::with_capacity(changed.len());
        changed.retain(|h| seen.insert(*h));
    }
    changed.iter().for_each(|&handle| recorded::noted(handle));
    crate::submission::descriptor::stage::mips_changed(&changed);
}

fn handle_sent_in(r: &mut TextureTracker, handle: u64, hosted: &Arc<Hosted>) -> bool {
    let Some(waiting) = r.waiting.get_mut(&handle) else { return false };
    let Some(at) = waiting.iter().position(|e| Arc::ptr_eq(&e.hosted, hosted)) else { return false };
    let mut ahead: Vec<Entry> = waiting.drain(..=at).collect();
    if waiting.is_empty() {
        r.waiting.remove(&handle);
    }
    let Some(entry) = ahead.pop() else { return false };
    add(HANDLE_PASSED, ahead.len() as u64);
    for e in ahead {
        e.hosted.detach_entry();
    }
    let Some(shown) = r.entries.get_mut(&handle) else {
        entry.hosted.detach_entry();
        return false;
    };
    std::mem::replace(shown, entry).hosted.detach_entry();
    add(HANDLE_SENT, 1);
    true
}

pub(crate) fn handle_refused(handle: u64, hosted: &Arc<Hosted>) -> bool {
    with_tracker(|r| {
        let Some(waiting) = r.waiting.get_mut(&handle) else { return false };
        let Some(at) = waiting.iter().position(|e| Arc::ptr_eq(&e.hosted, hosted)) else { return false };
        let entry = waiting.remove(at);
        if waiting.is_empty() {
            r.waiting.remove(&handle);
        }
        entry.hosted.detach_entry();
        true
    })
}

#[cfg(test)]
pub(crate) fn slots_showing(address: u64) -> Vec<u64> {
    with_tracker(|r| r.by_address.get(&address).map(|slots| slots.all().to_vec()).unwrap_or_default())
}

pub(crate) fn slots_to_remake(address: u64) -> Vec<u64> {
    with_tracker(|r| r.slots_behind(address))
}

pub(crate) fn slots_for_handles(addresses: impl Iterator<Item = u64>) -> Vec<u64> {
    with_tracker(|r| {
        let mut slots = Vec::new();
        for address in addresses {
            slots.extend(r.by_address.get(&address).into_iter().flat_map(|slots| slots.all()));
        }
        slots
    })
}

pub(crate) fn upload_memory(len: u64) -> Option<(ID3D12Resource, u64, *mut u8)> {
    with_carved_upload(len, |_| true, |_, cut| cut)
}

fn release_range(start: u64, len: u64, why: usize) -> u64 {
    if len == 0 {
        return 0;
    }
    add(why, 1);
    let end = start.saturating_add(len);
    crate::tape::note(crate::tape::Hook::TextureLeft, &[start, len], &[]);
    crate::submission::descriptor::stage::left(start, end);
    with_tracker(|r| {
        let gone = r.entries.within(start, end);
        for a in &gone {
            r.remove_at(*a);
            invalidate_views(*a);
        }
        add(REMOVED, gone.len() as u64);
        let mut cancelled = None;
        if let Some((at, e)) = r.overlaps_from_before(start, end) {
            add(OVERLAP_LEFT, 1);
            if at.saturating_add(e.shape.size as u64) > start && retry::enabled() {
                cancelled = r.stop_retry(at);
            }
        }
        let mut unbind = Vec::new();
        for a in r.by_address.within(start, end) {
            r.unbind_at(a, &mut unbind);
        }
        with_drain_work(|q| {
            let mut freed = 0;
            for p in q.uploads.iter().filter(|p| (start..end).contains(&p.late.address) || cancelled == Some(p.late.address)) {
                let Some(bytes) = p.late.release() else { continue };
                freed += bytes;
                add(DROPPED, 1);
            }
            q.bytes = q.bytes.saturating_sub(freed);
            q.unbind.extend(unbind);
        });
        gone.len() as u64
    })
}

pub(crate) fn ours(at: usize, len: usize) {
    if len == 0 {
        return;
    }
    for from in [Some(at), crate::memory::streamed::chunks::alias(at)].into_iter().flatten() {
        let (start, end) = (from as u64, (from as u64).saturating_add(len as u64));
        with_tracker(|r| {
            let hit = r.overlapping_starts(start, end);
            if hit.is_empty() {
                return;
            }
            with_drain_work(|q| {
                for a in hit {
                    let Some(e) = r.entries.get(&a) else { continue };
                    add(OWN_WRITES, 1);
                    #[cfg(feature = "diagnostics")]
                    open_doubt(
                        DOUBT_ENGINE_WRITE,
                        (a, e.serial),
                        None,
                        crate::submission::frame::current(),
                        format!("write {start:#x}+{:#x}", end - start),
                    );
                    e.hosted.queued.fetch_add(1, Relaxed);
                    q.uploads.push(QueuedUpload {
                        late: DeferredRead::new(e.hosted.clone(), e.shape.clone(), a),
                        frame: crate::submission::frame::current(),
                    });
                }
            });
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoSkip {
    NoTextures,
    NotPlaying,
    SetIndex,
}

pub fn video_skipped(why: VideoSkip) {
    add(
        match why {
            VideoSkip::NoTextures => VIDEO_SKIP_NO_TEXTURES,
            VideoSkip::NotPlaying => VIDEO_SKIP_NOT_PLAYING,
            VideoSkip::SetIndex => VIDEO_SKIP_SET,
        },
        1,
    );
}

pub(crate) struct MirrorUpload {
    pub(crate) host: Arc<crate::textures::resource::HostTexture>,
    pub(crate) buffer: ID3D12Resource,
    pub(crate) copies: Vec<(u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)>,
    pub(crate) on_card: Vec<crate::textures::detile_gpu::Prepared>,
}
unsafe impl Send for MirrorUpload {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
enum FillCause {
    #[default]
    Made,
    Unmap,
    Video {
        plane: u32,
        set: u32,
    },
}

#[derive(Default)]
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
struct AddressFill {
    fill: FillCause,
    told: bool,
    from: u32,
    runs: Vec<(u64, u64)>,
    events: u64,
    size: usize,
    hash: Option<blake3::Hash>,
    frame: u64,
    checked: u64,
}

struct Fed {
    host: std::sync::Weak<crate::textures::resource::HostTexture>,
    layout: Arc<coroq_formats::texture::Layout>,
    footprints: Vec<(u32, Arc<SubresourceCopies>)>,
}

#[derive(Default)]
struct OpenMaps {
    maps: smallvec::SmallVec<[u64; 2]>,
    written: bool,
    stated: bool,
}

impl OpenMaps {
    fn newest_map_recent(&self, frame: u64) -> bool {
        self.maps.last().is_some_and(|&f| f + LONG_LIVED_MAP_AGE >= frame)
    }
}

const LONG_LIVED_MAP_AGE: u64 = 2;

#[derive(Default)]
struct GuestObjects {
    filled: BTreeMap<u64, AddressFill>,
    fed: std::collections::HashMap<usize, Fed>,
    open: std::collections::HashMap<usize, OpenMaps>,
    last_set: std::collections::HashMap<usize, u32>,
    #[cfg(feature = "diagnostics")]
    seen: std::collections::HashMap<usize, ObjectHistory>,
}

static GUEST_OBJECTS: Mutex<Option<GuestObjects>> = Mutex::new(None);

fn with_objects<R>(f: impl FnOnce(&mut GuestObjects) -> R) -> R {
    let mut g = GUEST_OBJECTS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(GuestObjects::default))
}

static ANY_MIRROR_FED: AtomicBool = AtomicBool::new(false);

const LOCK_MODE_READ: u8 = 1;

thread_local! {
    static UNLOCK_MODE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

pub fn unlocking(mode: Option<u8>) {
    let mode = mode.unwrap_or(0);
    if UNLOCK_MODE.replace(mode) != mode {
        crate::tape::note(crate::tape::Hook::Unlocking, &[u64::from(mode)], &[]);
    }
}

#[cfg(feature = "diagnostics")]
#[derive(Default)]
struct ObjectHistory {
    creation: Option<crate::textures::resource::Creation>,
    chain: [u64; crate::diag::title_writers::DEPTH],
    maps: u64,
    unmaps: [u64; 3],
    fills: u64,
    filled: u64,
    missing: u64,
}

#[cfg(feature = "diagnostics")]
pub(crate) fn seen(resource: crate::device::object::This) -> String {
    let frame = crate::submission::frame::current();
    with_objects(|o| match o.seen.get(&(resource as usize)) {
        None => "nothing seen of it".into(),
        Some(s) => format!(
            "created {} (the title's return chain {}), maps {} ({} open), unmaps of a read lock {}, of a lock that \
             may write {}, with no lock mode {}, uploads at its events {} (the last {} frames ago)",
            s.creation.map_or("before the texture events", |c| c.name()),
            crate::diag::title_writers::chain_text(&s.chain),
            s.maps,
            o.open.get(&(resource as usize)).map_or(0, |e| e.maps.len()),
            s.unmaps[0],
            s.unmaps[1],
            s.unmaps[2],
            s.fills,
            if s.fills > 0 { frame.saturating_sub(s.filled) } else { 0 },
        ),
    })
}

pub(crate) fn object_created(resource: crate::device::object::This, kind: crate::textures::resource::Creation) {
    if crate::textures::resource::title_fills(resource) {
        add(OBJECT_CREATED + kind.index(), 1);
    }
    if kind != crate::textures::resource::Creation::PlacedView {
        if let Some((memory, _)) = crate::textures::resource::texture_memory(resource) {
            with_objects(|o| {
                o.filled.remove(&(memory as u64));
            });
        }
    }
    #[cfg(feature = "diagnostics")]
    {
        let chain = crate::diag::title_writers::title_chain();
        with_objects(|o| {
            o.seen.insert(resource as usize, ObjectHistory { creation: Some(kind), chain, ..ObjectHistory::default() });
        });
    }
}

pub(crate) fn object_released(resource: crate::device::object::This) {
    with_objects(|o| {
        let key = resource as usize;
        o.fed.remove(&key);
        o.open.remove(&key);
        #[cfg(feature = "diagnostics")]
        o.seen.remove(&key);
    });
}

pub(crate) fn object_mapped(resource: crate::device::object::This) {
    let frame = crate::submission::frame::current();
    with_objects(|o| {
        o.open.entry(resource as usize).or_default().maps.push(frame);
        #[cfg(feature = "diagnostics")]
        if let Some(s) = o.seen.get_mut(&(resource as usize)) {
            s.maps += 1;
        }
    });
}

pub(crate) fn object_unmapped(resource: crate::device::object::This) {
    let mode = UNLOCK_MODE.get();
    let flagged = !crate::textures::resource::title_fills(resource);
    let wrote = crate::textures::host_copies::host_wrote(resource as usize);
    let host_side = flagged || wrote;
    add(UNMAPS_SEEN, 1);
    match mode {
        0 => add(UNMAP_NO_MODE + usize::from(host_side), 1),
        LOCK_MODE_READ => add(UNMAP_READ, 1),
        _ => {}
    }
    let written = mode != LOCK_MODE_READ;
    let stated = mode != 0 && mode != LOCK_MODE_READ;
    let frame = crate::submission::frame::current();
    let last = with_objects(|o| {
        #[cfg(feature = "diagnostics")]
        if let Some(s) = o.seen.get_mut(&(resource as usize)) {
            s.unmaps[match mode {
                LOCK_MODE_READ => 0,
                0 => 2,
                _ => 1,
            }] += 1;
        }
        let key = resource as usize;
        match o.open.get_mut(&key) {
            None => Some((written, stated)),
            Some(e) => {
                e.maps.pop();
                e.written |= written;
                e.stated |= stated;
                let w = (e.written, e.stated);
                if e.maps.is_empty() {
                    o.open.remove(&key);
                    Some(w)
                } else if w.0 && !e.newest_map_recent(frame) {
                    add(UNMAP_KEPT_OPEN, 1);
                    e.written = false;
                    e.stated = false;
                    Some(w)
                } else {
                    None
                }
            }
        }
    });
    let Some((written, stated)) = last else {
        add(UNMAP_NOT_LAST, 1);
        return;
    };
    if !written {
        return;
    }
    if host_side {
        add(UNMAP_HOST, 1);
        if stated {
            lock_written(resource, mode, flagged, wrote);
        }
        return;
    }
    if !crate::textures::resource::evented(resource) {
        add(UNMAP_NOT_EVENTED, 1);
        return;
    }
    let Some((memory, desc)) = crate::textures::resource::texture_memory(resource) else { return };
    add(UNMAPS_WRITTEN, 1);
    let address = memory as u64;
    let upload =
        |found: Vec<crate::textures::resource::AtAddress>| feed(address, found, FillCause::Unmap, &UNMAP_FILL_COUNTERS, 0);
    let uploaded = if crate::textures::resource::addressed(resource) {
        crate::textures::resource::with_textures_at(address, upload)
    } else {
        upload(vec![crate::textures::resource::AtAddress {
            resource,
            placed: false,
            desc,
            host: crate::textures::resource::host_copy_made(resource),
        }])
    };
    if uploaded == 0 {
        add(UNMAP_NO_HOST, 1);
    }
}

fn lock_written(resource: crate::device::object::This, mode: u8, flagged: bool, wrote: bool) {
    let Some((memory, desc)) = crate::textures::resource::texture_memory(resource) else { return };
    if let Some(why) = crate::textures::resource::lock_excluded(resource) {
        add(LOCK_EXCLUDED, 1);
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) < 16 {
            tracing::debug!(
                resource = ?resource,
                shape = %crate::textures::resource::shape(resource),
                mode,
                "texture events: a lock wrote a {why} texture the host writes; not uploaded (left out by design)"
            );
        }
        return;
    }
    let first = crate::textures::resource::follow_locks(resource);
    let address = memory as u64;
    with_objects(|o| {
        let p = o.filled.entry(address).or_default();
        p.fill = FillCause::Unmap;
        p.told = true;
    });
    let host = crate::textures::resource::host_copy_made(resource);
    if wrote {
        add(LOCK_OF_HOST_WROTE, 1);
    }
    #[cfg(feature = "diagnostics")]
    let list_wrote = host.as_ref().is_some_and(|h| h.take_list_write());
    #[cfg(not(feature = "diagnostics"))]
    let list_wrote = false;
    if first {
        static FIRST_LOCKS_NAMED: AtomicU64 = AtomicU64::new(0);
        if FIRST_LOCKS_NAMED.fetch_add(1, Relaxed) < 64 {
            #[cfg(feature = "diagnostics")]
            let seen = seen(resource);
            #[cfg(not(feature = "diagnostics"))]
            let seen = "(its creation chain: diagnostics builds)";
            tracing::debug!(
                resource = ?resource,
                at = format_args!("{address:#x}"),
                shape = %crate::textures::resource::shape(resource),
                condition = match (flagged, wrote) {
                    (true, true) => "its flags (target or unordered access) and a host copy or resolve into it",
                    (true, false) => "its flags (target or unordered access)",
                    _ => "a host copy or resolve into it (host_wrote)",
                },
                mode,
                host_copy = %host.as_ref().map_or_else(
                    || "none yet (its making fills it)".to_string(),
                    |h| format!("made, in host layouts {:?}", h.layouts())
                ),
                seen = %seen,
                "texture events: the first lock that writes a texture the host writes or wrote: its lock writes go into \
                 its host copy from now on"
            );
        }
    }
    if list_wrote {
        add(LOCK_GPU_WROTE, 1);
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) < 16 {
            tracing::warn!(
                resource = ?resource,
                shape = %crate::textures::resource::shape(resource),
                host_wrote = wrote,
                mode,
                "texture events: a lock wrote a texture a list recorded in a write state since its last upload at a \
                 lock (or since its host copy was made): what a GPU writer left where the lock did not write is \
                 replaced by title memory's bytes"
            );
        }
    }
    let Some(host) = host else {
        add(LOCK_NO_HOST, 1);
        return;
    };
    let t = crate::textures::resource::AtAddress { resource, placed: false, desc, host: Some(host) };
    feed(address, [t], FillCause::Unmap, &LOCK_FILL_COUNTERS, 0);
}

pub(crate) fn object_made(resource: crate::device::object::This, host: &Arc<crate::textures::resource::HostTexture>) {
    if crate::textures::host_copies::host_wrote(resource as usize) {
        add(MADE_HOST_WROTE, 1);
        return;
    }
    let Some((memory, desc)) = crate::textures::resource::texture_memory(resource) else { return };
    let Some(from) = with_objects(|o| o.filled.get(&(memory as u64)).filter(|p| p.told).map(|p| p.from)) else {
        return;
    };
    let kind = crate::textures::resource::creation(resource);
    add(OBJECT_MADE + kind.index(), 1);
    let t = crate::textures::resource::AtAddress {
        resource,
        placed: kind == crate::textures::resource::Creation::PlacedView,
        desc,
        host: Some(host.clone()),
    };
    feed(memory as u64, [t], FillCause::Made, &CREATION_FILL_COUNTERS, from);
    crate::submission::descriptor::stage::note_published();
}

struct FillCounters {
    textures: usize,
    bytes: usize,
    left: usize,
    host_wrote: bool,
}

const VIDEO_FILL_COUNTERS: FillCounters =
    FillCounters { textures: VIDEO_TEXTURES, bytes: VIDEO_BYTES, left: VIDEO_LEFT, host_wrote: false };
const UNMAP_FILL_COUNTERS: FillCounters =
    FillCounters { textures: UNMAP_TEXTURES, bytes: UNMAP_BYTES, left: UNMAP_LEFT, host_wrote: false };
const CREATION_FILL_COUNTERS: FillCounters = FillCounters { textures: MADE_TEXTURES, bytes: MADE_BYTES, left: MADE_LEFT, host_wrote: false };
const LOCK_FILL_COUNTERS: FillCounters = FillCounters { textures: LOCK_TEXTURES, bytes: LOCK_BYTES, left: LOCK_LEFT, host_wrote: true };

fn feed(
    address: u64,
    found: impl IntoIterator<Item = crate::textures::resource::AtAddress>,
    fill: FillCause,
    counts: &FillCounters,
    from: u32,
) -> usize {
    let mut unmade = Vec::new();
    let uploaded = fill_mirrors_with_copies(address, found, fill, counts, from, &mut unmade);
    for resource in unmade {
        if crate::textures::resource::host_copy_stated(resource) {
            #[cfg(feature = "diagnostics")]
            crate::submission::descriptor::MAKINGS[crate::submission::descriptor::COPY_AT_STATEMENT].fetch_add(1, Relaxed);
        }
    }
    uploaded
}

fn fill_mirrors_with_copies(
    address: u64,
    found: impl IntoIterator<Item = crate::textures::resource::AtAddress>,
    fill: FillCause,
    counts: &FillCounters,
    from: u32,
    unmade: &mut Vec<crate::device::object::This>,
) -> usize {
    let mut jobs = smallvec::SmallVec::<[_; 1]>::new();
    let mut all_runs = Vec::new();
    for t in found {
        let kind = usize::from(!t.placed);
        let Some(host) = t.host else {
            add(counts.left + kind, 1);
            unmade.push(t.resource);
            continue;
        };
        if !counts.host_wrote && crate::textures::host_copies::host_wrote(t.resource as usize)
            || t.placed && !crate::textures::resource::evented(t.resource)
        {
            add(counts.left + kind, 1);
            continue;
        }
        let key = t.resource as usize;
        let known = with_objects(|o| {
            let fed = o.fed.get(&key)?;
            if !std::ptr::eq(fed.host.as_ptr(), Arc::as_ptr(&host)) {
                return None;
            }
            let cached = fed.footprints.iter().find(|(at, _)| *at == from).map(|(_, f)| f.clone());
            Some((fed.layout.clone(), cached))
        });
        let (layout, cached) = if let Some(known) = known {
            known
        } else {
            let Some(plane) = crate::textures::resource::texture_layout(&t.desc)
                .and_then(|texture| texture.planes.into_iter().next())
                .filter(|p| !p.layout.desc.swizzle.xor())
            else {
                add(counts.left + kind, 1);
                continue;
            };
            let layout = Arc::new(plane.layout);
            with_objects(|o| {
                o.fed.insert(key, Fed { host: Arc::downgrade(&host), layout: layout.clone(), footprints: Vec::new() })
            });
            (layout, None)
        };
        if from >= layout.desc.mips {
            add(counts.left + kind, 1);
            continue;
        }
        let (first, runs) = match runs(&layout, from) {
            Some(r) => (from, r),
            None => (0, vec![(0, layout.size)]),
        };
        let cached = if first == from {
            cached
        } else {
            with_objects(|o| {
                let fed = o.fed.get(&key).filter(|f| Arc::ptr_eq(&f.layout, &layout))?;
                fed.footprints.iter().find(|(at, _)| *at == first).map(|(_, f)| f.clone())
            })
        };
        let footprints = cached.or_else(|| {
            let f = Arc::new(footprints(&crate::host::desc_of(&host.texture), first, 0)?);
            with_objects(|o| {
                if let Some(fed) = o.fed.get_mut(&key).filter(|f| Arc::ptr_eq(&f.layout, &layout)) {
                    fed.footprints.push((first, f.clone()));
                }
            });
            Some(f)
        });
        let Some(footprints) = footprints else {
            add(counts.left + kind, 1);
            continue;
        };
        if all_runs.is_empty() {
            all_runs = runs;
        } else {
            all_runs.extend(runs);
        }
        jobs.push((t.resource, kind, host, layout, footprints));
    }
    if jobs.is_empty() {
        record_statement(address, fill, from);
        return 0;
    }
    let size = jobs.iter().map(|(_, _, _, layout, _)| layout.size as usize).max().unwrap_or(0);
    let runs = union(all_runs);
    let mut hash = None;
    let mut fed = smallvec::SmallVec::<[_; 1]>::with_capacity(jobs.len());
    let ((), (_missing, _)) = with_guest_spans(address, size, &runs, ReadCaller::Object, |tiled| {
        if checks_enabled() {
            hash = Some(hash_spans(tiled, &runs));
        }
        for (resource, kind, host, layout, f) in jobs {
            let Some((buffer, offset, data)) = with_carved_upload(f.total, |_| true, |_, cut| cut) else {
                add(if host.fed() { EVENT_LOST } else { counts.left + kind }, 1);
                continue;
            };
            let (detiled, wide) = detile_read(&layout, &tiled[..layout.size as usize], data, &f);
            if !detiled {
                add(NOT_DETILED, 1);
                if host.fed() {
                    add(EVENT_LOST, 1);
                }
                continue;
            }
            let copies = cpu_copies(&f, offset, wide.as_deref());
            let on_card = wide.map_or_else(Vec::new, |w| w.prepared);
            add(counts.textures + kind, 1);
            add(counts.bytes + kind, f.total);
            with_drain_work(|q| q.objects.push(MirrorUpload { host: host.clone(), buffer, copies, on_card }));
            fed.push((resource, host));
        }
    });
    let uploaded = fed.len();
    if uploaded == 0 {
        record_statement(address, fill, from);
        return 0;
    }
    for (_resource, host) in fed {
        if !host.feed() {
            ANY_MIRROR_FED.store(true, Relaxed);
        }
        #[cfg(feature = "diagnostics")]
        {
            let frame = crate::submission::frame::current();
            with_objects(|o| {
                if let Some(s) = o.seen.get_mut(&(_resource as usize)) {
                    s.fills += 1;
                    s.filled = frame;
                    s.missing = _missing;
                }
            });
        }
    }
    let frame = crate::submission::frame::current();
    with_objects(|o| {
        let p = o.filled.entry(address).or_default();
        p.fill = fill;
        p.told |= !matches!(fill, FillCause::Made);
        p.from = from;
        p.runs = runs;
        p.events += 1;
        p.size = size;
        p.hash = hash;
        p.frame = frame;
        p.checked = 0;
    });
    uploaded
}

pub(crate) fn object_told(resource: crate::device::object::This) -> bool {
    crate::textures::resource::texture_memory(resource)
        .is_some_and(|(memory, _)| with_objects(|o| o.filled.get(&(memory as u64)).is_some_and(|p| p.told)))
}

fn record_statement(address: u64, fill: FillCause, from: u32) {
    if matches!(fill, FillCause::Made) {
        return;
    }
    let frame = crate::submission::frame::current();
    with_objects(|o| {
        let p = o.filled.entry(address).or_default();
        p.fill = fill;
        p.told = true;
        p.from = from;
        p.runs.clear();
        p.events += 1;
        p.size = 0;
        p.hash = None;
        p.frame = frame;
        p.checked = 0;
    });
}

pub fn video_written(windows: crate::memory::streamed::chunks::Windows, player: usize, set: u32, planes: &[(u32, usize)]) {
    let _zone = coroq_telemetry::zone!("texture events: video planes written back");
    #[cfg(feature = "diagnostics")]
    let began = std::time::Instant::now();
    add(VIDEO_WRITEBACKS, 1);
    if with_objects(|o| o.last_set.insert(player, set)) == Some(set) {
        add(VIDEO_SAME_SET, 1);
    }
    for &(plane, at) in planes {
        let address = windows.bound(at) as u64;
        fill_video_plane(address, at, plane, set);
    }
    #[cfg(feature = "diagnostics")]
    add(VIDEO_US, began.elapsed().as_micros() as u64);
}

fn fill_video_plane(address: u64, at: usize, plane: u32, set: u32) {
    crate::tape::note(crate::tape::Hook::VideoPlane, &[address, at as u64, u64::from(plane), u64::from(set)], &[]);
    crate::textures::resource::with_textures_at(address, |found| {
        if found.is_empty() {
            add(VIDEO_NO_TEXTURE, 1);
            static SAID: AtomicU64 = AtomicU64::new(0);
            if SAID.fetch_add(1, Relaxed) < 16 {
                tracing::warn!(
                    window_b = format_args!("{address:#x}"),
                    window_a = format_args!("{at:#x}"),
                    plane,
                    set,
                    object_at_window_a = crate::textures::resource::with_textures_at(at as u64, |v| !v.is_empty()),
                    "texture events: a video plane written back with no texture the title fills at its address"
                );
            }
            return;
        }
        if feed(address, found, FillCause::Video { plane, set }, &VIDEO_FILL_COUNTERS, 0) > 0 {
            add(VIDEO_PLANES, 1);
        }
    });
}

#[cfg(feature = "diagnostics")]
pub(crate) fn serves(resource: crate::device::object::This) -> bool {
    if !ANY_MIRROR_FED.load(Relaxed) || !crate::textures::resource::host_copy_made(resource).is_some_and(|h| h.fed()) {
        return false;
    }
    add(SERVED, 1);
    if checks_enabled() {
        check_fed_mirror(resource);
    }
    true
}

#[cfg(feature = "diagnostics")]
static CHANGED_SINCE_START: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

#[cfg(feature = "diagnostics")]
fn check_fed_mirror(resource: crate::device::object::This) {
    const HASH_BUDGET_PER_FRAME: u64 = 64 << 20;
    static FRAME: AtomicU64 = AtomicU64::new(u64::MAX);
    static HASHED_THIS_FRAME: AtomicU64 = AtomicU64::new(0);
    let Some((memory, _)) = crate::textures::resource::texture_memory(resource) else { return };
    let address = memory as u64;
    let frame = crate::submission::frame::current();
    if FRAME.swap(frame, Relaxed) != frame {
        HASHED_THIS_FRAME.store(0, Relaxed);
    }
    let Some((size, runs, hash, events, fill)) = with_objects(|o| {
        if o.open.get(&(resource as usize)).is_some_and(|e| e.newest_map_recent(frame)) {
            add(CHECK_MAPPED, 1);
            return None;
        }
        let p = o.filled.get_mut(&address)?;
        if p.checked == frame {
            return None;
        }
        let video = matches!(p.fill, FillCause::Video { .. });
        if !video && HASHED_THIS_FRAME.load(Relaxed) + p.size as u64 > HASH_BUDGET_PER_FRAME {
            add(CHECK_OVER, 1);
            return None;
        }
        p.checked = frame;
        let runs = if p.runs.is_empty() { vec![(0, p.size as u64)] } else { p.runs.clone() };
        Some((p.size, runs, p.hash?, p.events, p.fill))
    }) else {
        return;
    };
    let video = matches!(fill, FillCause::Video { .. });
    if !video {
        HASHED_THIS_FRAME.fetch_add(size as u64, Relaxed);
    }
    let began = std::time::Instant::now();
    let (now, _) = with_guest_spans(address, size, &runs, ReadCaller::Check, |b| hash_spans(b, &runs));
    add(CHECK_BYTES, runs.iter().map(|r| r.1).sum());
    add(if video { VIDEO_CHECKED } else { OBJECT_CHECKED }, 1);
    if now != hash {
        let since = with_objects(|o| {
            let p = o.filled.get_mut(&address)?;
            (p.events == events).then(|| {
                p.hash = Some(now);
                frame.saturating_sub(p.frame)
            })
        });
        if let Some(since) = since {
            add(if video { VIDEO_CHANGED } else { OBJECT_CHANGED }, 1);
            CHANGED_SINCE_START[usize::from(!video)].fetch_add(1, Relaxed);
            static SAID: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
            if SAID[usize::from(!video)].fetch_add(1, Relaxed) < 16 {
                match fill {
                    FillCause::Video { plane, set } => tracing::warn!(
                        address = format_args!("{address:#x}"),
                        size,
                        plane,
                        set,
                        frames_since_event = since,
                        "texture events: a video plane changed after its event (its bytes at a use differ from those \
                         its last write-back uploaded, and no write-back came since)"
                    ),
                    _ => tracing::warn!(
                        address = format_args!("{address:#x}"),
                        size,
                        event = ?fill,
                        frames_since_event = since,
                        texture = %crate::textures::resource::describe_at(address, Some(resource)),
                        "texture events: a texture object changed after its event (its bytes at a use differ from \
                         those its last event uploaded, and no event came since: a writer with no event)"
                    ),
                }
            }
        }
    }
    add(CHECK_US, began.elapsed().as_micros() as u64);
}

#[cfg(test)]
pub(crate) fn object_goes_up(upload: MirrorUpload) {
    with_drain_work(|q| q.objects.push(upload));
}

pub(crate) fn take_objects() -> Vec<MirrorUpload> {
    let mut uploads = with_drain_work(|q| std::mem::take(&mut q.objects));
    if uploads.len() > 1 && superseded_skip_on() {
        discard_superseded(uploads.iter_mut().map(|u| (Arc::as_ptr(&u.host) as usize, &mut u.copies)));
    }
    uploads
}

fn superseded_skip_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_OBJECT_COPY_SUPERSEDED").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "texture events: a whole level's copy into a texture object that a later copy of the same drain covers \
             {} (COROQ_OBJECT_COPY_SUPERSEDED: on unless 0)",
            if on { "is left out, its upload memory still retired with the drain" } else { "is made all the same" }
        );
        on
    })
}

fn discard_superseded<'a>(uploads: impl DoubleEndedIterator<Item = (usize, &'a mut Vec<(u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)>)>) {
    thread_local! {
        static SEEN: std::cell::RefCell<std::collections::HashSet<(usize, u32)>> = Default::default();
    }
    SEEN.with_borrow_mut(|seen| {
        seen.clear();
        for (host, copies) in uploads.rev() {
            copies.retain(|&(subresource, _)| seen.insert((host, subresource)));
        }
        seen.clear();
    });
}

#[cfg(test)]
#[test]
fn only_the_last_copy_of_a_level_into_one_texture_object_stays() {
    let copy = |subresource| (subresource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default());
    let mut batch =
        [(1usize, vec![copy(0)]), (1, vec![copy(3), copy(0), copy(1)]), (2, vec![copy(0)]), (1, vec![copy(1)])];
    discard_superseded(batch.iter_mut().map(|(host, copies)| (*host, copies)));
    let left: Vec<Vec<u32>> = batch.iter().map(|(_, c)| c.iter().map(|c| c.0).collect()).collect();
    assert_eq!(left, [vec![], vec![3, 0], vec![0], vec![1]]);
}

pub(crate) struct Upload {
    pub(crate) hosted: Arc<Hosted>,
    from: Option<(ID3D12Resource, u64, Arc<Shape>)>,
    wide: Option<Box<WideRead>>,
}
unsafe impl Send for Upload {}

impl Upload {
    pub(crate) fn buffer(&self) -> Option<ID3D12Resource> {
        self.from.as_ref().map(|(buffer, _, _)| buffer.clone())
    }

    pub(crate) fn copies(&self) -> Option<(&ID3D12Resource, Vec<(u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)>)> {
        let (buffer, offset, shape) = self.from.as_ref()?;
        let f = shape.footprints.get()?.as_ref()?;
        Some((buffer, cpu_copies(f, *offset, self.wide.as_deref())))
    }

    pub(crate) fn on_card(&self) -> &[crate::textures::detile_gpu::Prepared] {
        self.wide.as_ref().map_or(&[], |w| &w.prepared)
    }
}

fn distinct_handles(handles: &mut Vec<u64>) {
    if handles.len() <= 1 {
        return;
    }
    if handles.is_sorted() {
        handles.dedup();
        return;
    }
    if handles.len() <= 8 {
        let mut seen = [0; 8];
        let mut n = 0;
        handles.retain(|h| {
            if seen[..n].contains(h) {
                return false;
            }
            seen[n] = *h;
            n += 1;
            true
        });
        return;
    }
    let mut seen = crate::host::FastSet::with_capacity_and_hasher(handles.len(), Default::default());
    handles.retain(|&h| seen.insert(h));
}

pub(crate) struct Drained {
    pub(crate) unbind: Vec<(u64, Arc<Hosted>)>,
    pub(crate) uploads: Vec<Upload>,
    pub(crate) mirrors: Vec<u64>,
}

pub(crate) fn take(defer: bool, mut issue: impl FnMut(Box<Detile>)) -> Option<Drained> {
    let _zone = coroq_telemetry::zone!("texture events: take for a submission");
    retry::schedule();
    #[cfg(feature = "diagnostics")]
    {
        static FRAME: AtomicU64 = AtomicU64::new(u64::MAX);
        let frame = crate::submission::frame::current();
        if FRAME.swap(frame, Relaxed) != frame {
            review_doubts(frame);
            recheck_entries(frame);
            mips::frame();
        }
    }
    #[cfg(feature = "diagnostics")]
    let began = std::time::Instant::now();
    let mut read: Option<(usize, Arc<DeferredRead>)> = None;
    let (pending, mirrors, unbind) = loop {
        let (unread, through): (Vec<Arc<DeferredRead>>, _) = with_drain_work(|q| {
            let unread = |p: &&QueuedUpload| p.late.pending();
            let through = q.uploads.last().map(|p| (q.uploads.len() - 1, p.late.clone()));
            (q.after_read(&read).iter().filter(unread).map(|p| p.late.clone()).collect(), through)
        });
        read_unread(&unread, defer);
        read = through;
        let taken = with_drain_work(|q| {
            if q.after_read(&read).iter().any(|p| p.late.pending()) {
                return None;
            }
            if q.uploads.is_empty() && q.mirrors.is_empty() && q.unbind.is_empty() {
                return Some(None);
            }
            q.clear_bytes();
            q.mirrors_ahead = 0;
            Some(Some((std::mem::take(&mut q.uploads), std::mem::take(&mut q.mirrors), std::mem::take(&mut q.unbind))))
        });
        match taken {
            Some(taken) => break taken?,
            None => continue,
        }
    };
    add(DRAINS, 1);
    let mut mirrors = mirrors;
    distinct_handles(&mut mirrors);
    let mut uploads = Vec::with_capacity(pending.len());
    #[cfg(feature = "diagnostics")]
    let now = crate::submission::frame::current();
    for p in pending {
        let late = p.late;
        let last = late.hosted.queued.fetch_sub(1, Relaxed) == 1;
        #[cfg(feature = "diagnostics")]
        record_drain_delay(now.saturating_sub(p.frame), late.hosted.ready());
        let ready = std::mem::replace(&mut *late.state(), ReadState::Dropped);
        if last {
            retry::finished(&late, &ready);
        }
        let (from, wide) = match ready {
            ReadState::Captured(job, _) => {
                let from = job.source();
                issue(job);
                (Some(from), None)
            }
            ReadState::Read(Some((buffer, offset)), _, _, wide) => (Some((buffer, offset, late.shape.clone())), wide),
            _ => (None, None),
        };
        if let Some((_, _, shape)) = &from
            && let Some(Some(f)) = shape.footprints.get()
        {
            add(COPIES, f.parts.len() as u64);
        }
        uploads.push(Upload { hosted: late.hosted.clone(), from, wide });
    }
    #[cfg(feature = "diagnostics")]
    add(DRAIN_US, began.elapsed().as_micros() as u64);
    Some(Drained { unbind, uploads, mirrors })
}

fn read_unread(unread: &[Arc<DeferredRead>], defer: bool) {
    let groups = if crate::host::texture_send_lean() && unread.len() > 1 { by_texture(unread) } else { Vec::new() };
    if groups.len() < 2 {
        for late in unread {
            read_deferred(late, true, defer);
        }
        return;
    }
    WIDE_READS[0].fetch_add(1, Relaxed);
    WIDE_READS[1].fetch_add(groups.len() as u64, Relaxed);
    let jobs: Vec<Box<dyn FnOnce() + Send + '_>> = groups
        .into_iter()
        .map(|group| {
            Box::new(move || {
                for late in group {
                    read_deferred(late, true, defer);
                }
            }) as Box<dyn FnOnce() + Send + '_>
        })
        .collect();
    crate::memory::shadow::wide_scoped(jobs);
}

static WIDE_READS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn by_texture(unread: &[Arc<DeferredRead>]) -> Vec<Vec<&Arc<DeferredRead>>> {
    by_key(unread, |late| (late.address >> 12) as usize)
}

fn by_key<T>(items: &[T], key: impl Fn(&T) -> usize) -> Vec<Vec<&T>> {
    let mut at: crate::host::FastMap<usize, usize> = crate::host::FastMap::default();
    let mut groups: Vec<Vec<&T>> = Vec::new();
    for item in items {
        let i = *at.entry(key(item)).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[i].push(item);
    }
    groups
}

pub(crate) fn shader_read() -> D3D12_RESOURCE_STATES {
    ALL_SHADER_RESOURCE
}

const fn checks_enabled() -> bool {
    cfg!(feature = "diagnostics")
}

#[cfg(feature = "diagnostics")]
fn recheck_entries(frame: u64) {
    let _zone = coroq_telemetry::zone!("texture events: check");
    const RECHECK_BYTES_PER_FRAME: usize = 64 << 20;
    if !checks_enabled() {
        return;
    }
    let batch: Vec<(u64, Arc<Shape>, blake3::Hash, u64)> = with_tracker(|r| {
        let mut batch = Vec::new();
        let mut sum = 0;
        let cursor = r.cursor;
        let mut last = None;
        for (&a, e) in r.entries.in_memory().range(cursor..).chain(r.entries.in_memory().range(..cursor)) {
            if sum >= RECHECK_BYTES_PER_FRAME {
                break;
            }
            last = Some(a);
            if let Some(hash) = e.hash {
                sum += e.shape.size;
                batch.push((a, e.shape.clone(), hash, e.serial));
            }
        }
        r.cursor = last.map_or(0, |a| a + 1);
        batch
    });
    let began = std::time::Instant::now();
    for (address, shape, hash, serial) in batch {
        let (now, _) = with_guest_spans(address, shape.size, &shape.runs, ReadCaller::Check, |b| hash_spans(b, &shape.runs));
        add(CHECK_BYTES, shape.runs.iter().map(|r| r.1).sum());
        if now == hash {
            continue;
        }
        with_tracker(|r| {
            if let Some(e) = r.entries.get_mut(&address)
                && e.serial == serial
            {
                e.hash = Some(now);
                let seen = format!("changed {} frames after its event", frame.saturating_sub(e.frame));
                open_doubt(DOUBT_CHANGED, (address, serial), None, frame, seen);
            }
        });
    }
    add(CHECK_US, began.elapsed().as_micros() as u64);
}

#[cfg(feature = "diagnostics")]
const DOUBT_CHANGED: usize = 0;
#[cfg(feature = "diagnostics")]
const DOUBT_OVERLAP: usize = 1;
#[cfg(feature = "diagnostics")]
const DOUBT_ENGINE_WRITE: usize = 2;
#[cfg(feature = "diagnostics")]
const DOUBT_UNMAPPED: usize = 3;
#[cfg(feature = "diagnostics")]
const DOUBT_KINDS: usize = 4;

#[cfg(feature = "diagnostics")]
const WAIT: u64 = 120;

#[cfg(feature = "diagnostics")]
struct EntryDoubt {
    kind: usize,
    entry: (u64, u64),
    other: Option<(u64, u64)>,
    found: u64,
    seen: String,
}

#[cfg(feature = "diagnostics")]
#[derive(Default)]
struct DoubtBook {
    open: Vec<EntryDoubt>,
    known: std::collections::HashSet<(usize, (u64, u64), Option<(u64, u64)>)>,
}

#[cfg(feature = "diagnostics")]
static DOUBT_BOOK: Mutex<Option<DoubtBook>> = Mutex::new(None);

#[cfg(feature = "diagnostics")]
static DOUBT_TOTALS: [[AtomicU64; 7]; DOUBT_KINDS] = [const { [const { AtomicU64::new(0) }; 7] }; DOUBT_KINDS];
#[cfg(feature = "diagnostics")]
const OPENED: usize = 0;
#[cfg(feature = "diagnostics")]
const ANSWERED_BY_EVENT: usize = 1;
#[cfg(feature = "diagnostics")]
const ANSWERED_BY_RELEASE: usize = 2;
#[cfg(feature = "diagnostics")]
const STOOD: usize = 3;
#[cfg(feature = "diagnostics")]
const OVER_CAP: usize = 4;
#[cfg(feature = "diagnostics")]
const LONGEST_FRAMES: usize = 5;
#[cfg(feature = "diagnostics")]
const TOTAL_FRAMES: usize = 6;

#[cfg(feature = "diagnostics")]
const OPEN_DOUBT_CAP: usize = 1 << 16;

#[cfg(feature = "diagnostics")]
fn open_doubt(kind: usize, entry: (u64, u64), other: Option<(u64, u64)>, found: u64, seen: String) {
    let mut d = DOUBT_BOOK.lock().unwrap_or_else(|e| e.into_inner());
    let d = d.get_or_insert_with(DoubtBook::default);
    if !d.known.insert((kind, entry, other)) {
        return;
    }
    DOUBT_TOTALS[kind][OPENED].fetch_add(1, Relaxed);
    if d.open.len() >= OPEN_DOUBT_CAP {
        d.known.remove(&(kind, entry, other));
        DOUBT_TOTALS[kind][OVER_CAP].fetch_add(1, Relaxed);
        return;
    }
    d.open.push(EntryDoubt { kind, entry, other, found, seen });
}

#[cfg(feature = "diagnostics")]
fn doubt_answer(r: &TextureTracker, (address, serial): (u64, u64)) -> Option<bool> {
    match r.entries.get(&address) {
        Some(e) if e.serial == serial => None,
        Some(_) => Some(true),
        None => Some(false),
    }
}

#[cfg(feature = "diagnostics")]
fn describe_entry(r: &TextureTracker, address: u64, frame: u64) -> String {
    const EVENT_KIND_NAMES: [&str; 4] = ["new address", "same address other levels", "same address another texture", "same texture again"];
    match r.entries.get(&address) {
        Some(e) => format!(
            "{address:#x}+{:#x} (read {:#x}) first level {} of {}, by a {} event {} frames ago (the title's return \
             chain {}), description {:x?}",
            e.shape.len,
            e.shape.size,
            e.first,
            e.shape.layout.desc.mips,
            EVENT_KIND_NAMES[e.kind],
            frame.saturating_sub(e.frame),
            crate::diag::title_writers::chain_text(&e.chain),
            e.key,
        ),
        None => format!("{address:#x} (no entry)"),
    }
}

#[cfg(feature = "diagnostics")]
fn review_doubts(frame: u64) {
    let _zone = coroq_telemetry::zone!("texture events: settle");
    const STANDING_LOG_CAP: u64 = 32;
    static SAID: [AtomicU64; DOUBT_KINDS] = [const { AtomicU64::new(0) }; DOUBT_KINDS];
    let open = {
        let mut d = DOUBT_BOOK.lock().unwrap_or_else(|e| e.into_inner());
        match d.as_mut() {
            Some(d) if !d.open.is_empty() => std::mem::take(&mut d.open),
            _ => return,
        }
    };
    with_tracker(|r| {
        let mut kept = Vec::with_capacity(open.len());
        let mut done = Vec::new();
        for doubt in open {
            let answer = match doubt.other {
                Some(other) if doubt.kind == DOUBT_OVERLAP => {
                    let range = |a: u64| r.entries.get(&a).map(|e| (a, a + e.shape.len.max(1)));
                    match (range(doubt.entry.0), range(other.0)) {
                        (Some(a), Some(b)) => (a.1 <= b.0 || b.1 <= a.0).then_some(true),
                        _ => Some(false),
                    }
                }
                _ => doubt_answer(r, doubt.entry),
            };
            let took = frame.saturating_sub(doubt.found);
            let count = &DOUBT_TOTALS[doubt.kind];
            match answer {
                Some(superseded) => {
                    count[if superseded { ANSWERED_BY_EVENT } else { ANSWERED_BY_RELEASE }].fetch_add(1, Relaxed);
                    count[LONGEST_FRAMES].fetch_max(took, Relaxed);
                    count[TOTAL_FRAMES].fetch_add(took, Relaxed);
                    done.push((doubt.kind, doubt.entry, doubt.other));
                }
                None if took >= WAIT => {
                    count[STOOD].fetch_add(1, Relaxed);
                    if SAID[doubt.kind].fetch_add(1, Relaxed) < STANDING_LOG_CAP {
                        let what = [
                            "an entry's bytes changed after its event and no later event came at its address (a class \
                             with no event)",
                            "an event named memory an entry of another start holds and neither has had a later event \
                             or left (a release with no event, or shown ranges that overlap)",
                            "a write of ours landed in an entry's range and it has had no later event (a level shown \
                             before its bytes, or a release with no event)",
                            "the levels an entry shows were not all there at its read and it has had no later event \
                             or release (zeros shown where the bytes were missing)",
                        ][doubt.kind];
                        tracing::warn!(
                            entry = %describe_entry(r, doubt.entry.0, frame),
                            other = %doubt.other.map_or(String::new(), |(a, _)| describe_entry(r, a, frame)),
                            seen = %doubt.seen,
                            frames_since_found = took,
                            "texture events: {what}, {WAIT} frames on"
                        );
                    }
                }
                None => kept.push(doubt),
            }
        }
        let mut d = DOUBT_BOOK.lock().unwrap_or_else(|e| e.into_inner());
        let d = d.get_or_insert_with(DoubtBook::default);
        for key in done {
            d.known.remove(&key);
        }
        kept.append(&mut d.open);
        d.open = kept;
    });
}

#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
mod at {
    pub(super) const EVENTS: usize = 0;
    pub(super) const LEFT_HOST_WRITTEN: usize = 4;
    pub(super) const LEFT_CREATED: usize = 5;
    pub(super) const NO_LAYOUT: usize = 6;
    pub(super) const REFUSED: usize = 7;
    pub(super) const BYTES_AT_EVENT: usize = 8;
    pub(super) const BYTES_AT_DRAIN: usize = 9;
    pub(super) const DEFERRED: usize = 10;
    pub(super) const MISSING_READS: usize = 11;
    pub(super) const NOT_DETILED: usize = 12;
    pub(super) const DRAINS: usize = 13;
    pub(super) const COPIES: usize = 14;
    pub(super) const NO_TEXTURE_OTHER: usize = 15;
    pub(super) const NO_TEXTURE_NONE: usize = 16;
    pub(super) const CLAMPED: usize = 17;
    pub(super) const OVERLAPS: usize = 18;
    pub(super) const OWN_WRITES: usize = 19;
    pub(super) const RELEASES: usize = 20;
    pub(super) const UNMAPS: usize = 21;
    pub(super) const REMOVED: usize = 22;
    pub(super) const OVERLAP_LEFT: usize = 23;
    pub(super) const DROPPED: usize = 24;
    pub(super) const NULLED: usize = 25;
    pub(super) const CHECK_BYTES: usize = 26;
    pub(super) const EVENT_US: usize = 27;
    pub(super) const DRAIN_US: usize = 28;
    pub(super) const CHECK_US: usize = 29;
    pub(super) const NO_MEMORY: usize = 30;
    pub(super) const CREATION_NULL: usize = 34;
    pub(super) const HANDLE_RELEASES: usize = 35;
    pub(super) const VIDEO_WRITEBACKS: usize = 39;
    pub(super) const VIDEO_SAME_SET: usize = 40;
    pub(super) const VIDEO_PLANES: usize = 41;
    pub(super) const VIDEO_TEXTURES: usize = 42;
    pub(super) const VIDEO_BYTES: usize = 44;
    pub(super) const VIDEO_LEFT: usize = 46;
    pub(super) const VIDEO_NO_TEXTURE: usize = 48;
    pub(super) const VIDEO_SKIP_NO_TEXTURES: usize = 49;
    pub(super) const VIDEO_SKIP_NOT_PLAYING: usize = 50;
    pub(super) const VIDEO_SKIP_SET: usize = 51;
    pub(super) const SERVED: usize = 52;
    pub(super) const VIDEO_US: usize = 53;
    pub(super) const VIDEO_CHECKED: usize = 54;
    pub(super) const VIDEO_CHANGED: usize = 55;
    pub(super) const OBJECT_CREATED: usize = 56;
    pub(super) const OBJECT_MADE: usize = 60;
    pub(super) const MADE_TEXTURES: usize = 64;
    pub(super) const MADE_BYTES: usize = 66;
    pub(super) const MADE_LEFT: usize = 68;
    pub(super) const MADE_HOST_WROTE: usize = 70;
    pub(super) const UNMAPS_SEEN: usize = 71;
    pub(super) const UNMAP_READ: usize = 72;
    pub(super) const UNMAP_NO_MODE: usize = 73;
    pub(super) const UNMAP_NOT_LAST: usize = 75;
    pub(super) const UNMAP_HOST: usize = 76;
    pub(super) const UNMAP_NOT_EVENTED: usize = 77;
    pub(super) const UNMAPS_WRITTEN: usize = 78;
    pub(super) const UNMAP_NO_HOST: usize = 79;
    pub(super) const UNMAP_TEXTURES: usize = 80;
    pub(super) const UNMAP_BYTES: usize = 82;
    pub(super) const UNMAP_LEFT: usize = 84;
    pub(super) const OBJECT_CHECKED: usize = 86;
    pub(super) const OBJECT_CHANGED: usize = 87;
    pub(super) const CHECK_MAPPED: usize = 88;
    pub(super) const CHECK_OVER: usize = 89;
    pub(super) const UNMAP_KEPT_OPEN: usize = 90;
    pub(super) const EVENT_LOST: usize = 91;
    pub(super) const HANDLE_WAITED: usize = 92;
    pub(super) const HANDLE_SENT: usize = 93;
    pub(super) const HANDLE_PASSED: usize = 94;
    pub(super) const HANDLE_MADE_WAITING: usize = 95;
    pub(super) const VOLUME_SAME: usize = 96;
    pub(super) const LOCK_TEXTURES: usize = 107;
    pub(super) const LOCK_BYTES: usize = 109;
    pub(super) const LOCK_LEFT: usize = 111;
    pub(super) const LOCK_NO_HOST: usize = 113;
    pub(super) const LOCK_EXCLUDED: usize = 114;
    pub(super) const LOCK_OF_HOST_WROTE: usize = 115;
    pub(super) const LOCK_GPU_WROTE: usize = 116;
    pub(super) const SLOT_MADE: usize = 117;
    pub(super) const EXPOSED: usize = 123;
    pub(super) const IDLE: usize = 129;
    pub(super) const HELD_NEWER: usize = 135;
    pub(super) const FLIPS: usize = 136;
    pub(super) const HELD_SUBMISSIONS: usize = 137;
    pub(super) const HELD_FRAMES: usize = 138;
    pub(super) const GIVEN_UP: usize = 139;
    pub(super) const HELD_BINDS: usize = 145;
    pub(super) const FLIP_US: usize = 146;
    pub(super) const LINGER_BEGUN: usize = 155;
    pub(super) const LINGER_MADE: usize = 156;
    pub(super) const LINGER_KEPT: usize = 158;
    pub(super) const UNREADABLE: usize = 147;
    pub(super) const MISSING_BYTES: usize = 151;
    pub(super) const READ_RELEASED: usize = 152;
    pub(super) const LATE_US: usize = 153;
    pub(super) const DRAIN_READ_US: usize = 154;
    pub(super) const FREED_SHOWING: usize = 159;
    pub(super) const FREED_HELD: usize = 160;
    pub(super) const FREED_BEGUN: usize = 161;
    pub(super) const FREED_RENEWED: usize = 162;
    pub(super) const FREED_ENDED: usize = 163;
    pub(super) const FREED_SUBMISSIONS: usize = 164;
    pub(super) const FREED_FRAMES: usize = 165;
    pub(super) const FREED_WRITTEN: usize = 166;
    pub(super) const FREED_BINDS: usize = 168;
    pub(super) const NULLED_NAMING: usize = 169;
    pub(super) const COUNTS: usize = 170;
}
use at::*;

static FRAME: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

#[inline]
fn add(i: usize, n: u64) {
    #[cfg(feature = "diagnostics")]
    FRAME[i].fetch_add(n, Relaxed);
    #[cfg(not(feature = "diagnostics"))]
    let _ = (i, n, &FRAME);
}

pub(crate) fn nulled() {
    add(NULLED, 1);
}

#[cfg(feature = "diagnostics")]
pub(crate) fn nulled_naming(view: Option<&View>) {
    if let Some(view) = view
        && let View::Placed(false, _, desc) = view
        && crate::textures::mips::is_handle(address(desc))
        && peek_ready(view).is_some()
    {
        add(NULLED_NAMING, 1);
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) {
    mips::report(frames);
    report_drain_delays(frames);
    tracing::debug!(
        "  texture events since the start: drains that read uploads the texture thread had not reached on the wide \
         pool {}, in {} jobs; mip handles' looks at the card's memory left to the next submission, their lock held \
         elsewhere, {} (COROQ_TEXTURE_SEND_LEAN)",
        WIDE_READS[0].load(Relaxed),
        WIDE_READS[1].load(Relaxed),
        crate::textures::mips::looks_left(),
    );
    crate::diag::texture_faults::log_texture_faults(frames);
    let c: [u64; COUNTS] = std::array::from_fn(|i| FRAME[i].swap(0, Relaxed));
    let per = |i: usize| c[i] as f64 / frames;
    let mb = |i: usize| c[i] as f64 / 1e6 / frames;
    let (entries, slots) = with_tracker(|r| (r.entries.len(), r.by_handle.len()));
    let (waiting, mb_waiting) = with_drain_work(|q| (q.uploads.len(), q.bytes as f64 / 1e6));
    tracing::debug!(
        "  texture events per frame, placed views: new address {:.1}, same address other \
         levels {:.1}, same address another texture {:.1}, same texture again {:.1}; read and detiled {:.2} MB by the \
         texture thread in {:.2} ms, {:.2} MB by a drain in {:.2} ms ({:.1} uploads a drain reached first or over \
         the upload bound), {:.2} reads thrown away (their memory released meanwhile); {:.2} ms in events; left to \
         the texture object at their address: {:.1} of a texture the host writes, {:.1} of a resource object's memory; no \
         console layout {:.2}, host texture refused {:.2}, not detiled {:.2}; reads of pieces not all there: an entry's \
         by the texture thread {:.2}, by a drain {:.2}, a texture object's host copy's {:.2}, the check's {:.2}; entries read \
         with bytes of their shown levels not there {:.2}, {:.3} MB of them (zeros shown until a later event: \
         followed, the line \"texture events followed\"); views of no \
         memory (address 0: a mip slot's texture before its first levels), no entry, their slots null {:.2}",
        per(EVENTS + NEW),
        per(EVENTS + SHIFTED_LEVELS),
        per(EVENTS + REPLACED),
        per(EVENTS + REPEATED),
        mb(BYTES_AT_EVENT),
        c[LATE_US] as f64 / 1e3 / frames,
        mb(BYTES_AT_DRAIN),
        c[DRAIN_READ_US] as f64 / 1e3 / frames,
        per(DEFERRED),
        per(READ_RELEASED),
        c[EVENT_US] as f64 / 1e3 / frames,
        per(LEFT_HOST_WRITTEN),
        per(LEFT_CREATED),
        per(NO_LAYOUT),
        per(REFUSED),
        per(NOT_DETILED),
        per(UNREADABLE),
        per(UNREADABLE + 1),
        per(UNREADABLE + 2),
        per(UNREADABLE + 3),
        per(MISSING_READS),
        mb(MISSING_BYTES),
        per(NO_MEMORY),
    );
    tracing::debug!(
        "  texture events per frame: drains {:.2} ({:.1} subresource copies, {:.2} ms); records made with no host \
         texture: another description {:.1}, no entry {:.1} (expected 0 in a settled frame), a mip handle with no \
         texture yet (its creation view) {:.1} (null by design, not counted with them); views of another first level, clamped to the levels held \
         {:.1}; events naming memory an entry of another start holds {:.2}, writes of ours into an entry's range \
         {:.2} (each followed: the line \"texture events followed\")",
        per(DRAINS),
        per(COPIES),
        c[DRAIN_US] as f64 / 1e3 / frames,
        per(NO_TEXTURE_OTHER),
        per(NO_TEXTURE_NONE),
        per(CREATION_NULL),
        per(CLAMPED),
        per(OVERLAPS),
        per(OWN_WRITES),
    );
    let by = |at: usize, n: usize| (0..n).map(|i| format!("{:.1}", per(at + i))).collect::<Vec<_>>().join("/");
    let flips = c[FLIPS].max(1) as f64;
    let most = HOLD_LONGEST.each_ref().map(|n| n.swap(0, Relaxed));
    tracing::debug!(
        "  texture events per frame, host slots made from a record of the registry (by what the slot showed: the \
         same texture/nothing/a texture, the record copied into the slot/another texture/the same texture in place, \
         at other levels or the same (dropped and loaded again)/at another address, at other levels or the same (a \
         fresh range's swap-in)): {}; of them and of the holds begun, written while a list that may run \
         before the new texture's copy was unfinished (the copy not sent, or sent behind a submission not finished: \
         a list could read the texture unfilled; the exposure without holds; the last two are held): {}; written \
         with the copy not sent and nothing running on the card (no list could read it early; the last two held all \
         the same): {}; holds begun again for a later texture {:.2}; \
         flips {:.1}, held for {:.1} submissions (the most {}) and {:.2} frames (the most {}) on average; binds that \
         found their slot held (the old texture shown, the record naming the new) {:.1}; given up: the slot made \
         null (its old texture released; made from its record then) {:.2}, its record copied or of another texture \
         now {:.2}, of a view not the registry's {:.2}, the texture left the registry {:.2}, its record written back \
         to the view shown {:.2}, nothing made at the drain {:.2} (expected 0); held now {}; {:.3} ms of the drain's \
         makings of due slots",
        by(SLOT_MADE, PRIOR_CLASSES),
        by(EXPOSED, PRIOR_CLASSES),
        by(IDLE, PRIOR_CLASSES),
        per(HELD_NEWER),
        per(FLIPS),
        c[HELD_SUBMISSIONS] as f64 / flips,
        most[0],
        c[HELD_FRAMES] as f64 / flips,
        most[1],
        per(HELD_BINDS),
        per(GIVEN_UP + HOLD_END_EMPTIED),
        per(GIVEN_UP + HOLD_END_OTHER_RECORD),
        per(GIVEN_UP + HOLD_END_UNTRACKED_VIEW),
        per(GIVEN_UP + HOLD_END_TEXTURE_LEFT),
        per(GIVEN_UP + HOLD_END_RESTORED),
        per(GIVEN_UP + HOLD_END_UNBUILT),
        HOLD_COUNT.load(Relaxed),
        c[FLIP_US] as f64 / 1e3 / frames,
    );
    let handles_waiting = with_tracker(|r| r.waiting.values().map(Vec::len).sum::<usize>());
    tracing::debug!(
        "  texture events per frame, mip handles' textures exchanged before any drain sent them (waiting behind the \
         handle's entry, which makings show until the drain that sends them) {:.2}: made the entry by that drain \
         {:.2}, passed over for a later one {:.2}; makings judged on the entry while one waited {:.2}; waiting now \
         {handles_waiting}; makings of a volume's view judged the same texture at another residency {:.2}",
        per(HANDLE_WAITED),
        per(HANDLE_SENT),
        per(HANDLE_PASSED),
        per(HANDLE_MADE_WAITING),
        per(VOLUME_SAME),
    );
    tracing::debug!(
        "  texture events per frame, slots showing a texture whose memory the title released (the console's slot \
         names it until the title writes the slot): kept on it at the drain {:.2}; made from a record with a texture \
         while they showed it: at once (another texture) {:.2}, held on it until the new copy runs first (the same \
         texture) {:.2}; left on it by a record with no texture yet {:.2}; made null once the lists sent by then \
         had finished and two frames gone by {:.2}, of them with a record naming a mip handle the registry has a \
         texture for {:.2} (expected 0); showing one now {}",
        per(LINGER_BEGUN),
        per(LINGER_MADE),
        per(LINGER_MADE + 1),
        per(LINGER_KEPT),
        per(NULLED),
        per(NULLED_NAMING),
        KEPT_RELEASED_COUNT.load(Relaxed),
    );
    let ended = c[FREED_ENDED].max(1) as f64;
    let freed_most = WITHHELD_LONGEST.each_ref().map(|n| n.swap(0, Relaxed));
    let freed_held_now = lock_withheld().len();
    tracing::debug!(
        "  texture events per frame, view slots the title freed while they showed a texture of the registry or a \
         released one (shown nothing of it from there on: the next record there is another view's) {:.2}; slots \
         freed while held on their old texture for a record (among the holds given up for a view not the \
         registry's) {:.2}; freed slots kept on what they showed until the title's pool has them back: begun \
         {:.2}, freed again while held {:.2} (expected 0), ended made null as the slot went back to the pool {:.2}, \
         held for {:.1} submissions (the most {}) and {:.2} frames (the most {}) on average; ended by a view \
         written there while held {:.2} (expected 0); binds that found their slot so held (the old texture shown) \
         {:.2}; held now {freed_held_now}",
        per(FREED_SHOWING),
        per(FREED_HELD),
        per(FREED_BEGUN),
        per(FREED_RENEWED),
        per(FREED_ENDED),
        c[FREED_SUBMISSIONS] as f64 / ended,
        freed_most[0],
        c[FREED_FRAMES] as f64 / ended,
        freed_most[1],
        per(FREED_WRITTEN),
        per(FREED_BINDS),
    );
    let three = |a: &[AtomicU64; 3]| format!("{}/{}/{}", a[0].load(Relaxed), a[1].load(Relaxed), a[2].load(Relaxed));
    let kinds = |a: &[AtomicU64; 4]| a.iter().map(|n| n.load(Relaxed).to_string()).collect::<Vec<_>>().join("/");
    let by_size = LIVE_BY_FOOTPRINT
        .iter()
        .map(|by| format!("{} ({:.0} MB)", by[0].load(Relaxed), by[1].load(Relaxed) as f64 / 1e6))
        .collect::<Vec<_>>()
        .join(", ");
    tracing::debug!(
        "  texture events per frame, releases: chunk releases {:.1}, pager unmaps {:.1}, mip handles released {:.1}; \
         entries removed by all {:.2}, entries meeting a released range from before it left {:.2}, queued uploads \
         dropped {:.2}, slots made null {:.2}; now {entries} entries (mip handles' among them), {slots} slots \
         showing entries, {} host textures alive ({:.1} MB; by what each takes of its heap, up to 16/32/64/128/256 \
         KiB/1/4 MiB/more: {by_size}), {waiting} uploads waiting ({mb_waiting:.1} MB); since \
         the start host textures made by new address/other levels/another texture/a mip handle {}, retired {}; made \
         by who needed them \
         first, the texture thread/a drain/a bind or copy making a slot {}, of the mip handles' made ahead of their drain/let go (made by another first)/left to the drain {:?}, the host had no memory for {}, made with \
         another description than their footprints' {} (expected 0)",
        per(RELEASES),
        per(UNMAPS),
        per(HANDLE_RELEASES),
        per(REMOVED),
        per(OVERLAP_LEFT),
        per(DROPPED),
        per(NULLED),
        LIVE_TEXTURES[0].load(Relaxed),
        LIVE_TEXTURES[1].load(Relaxed) as f64 / 1e6,
        kinds(&CREATED_BY_KIND),
        kinds(&DESTROYED_BY_KIND),
        three(&CREATED_BY_USER),
        ahead(),
        CREATE_FAILED.load(Relaxed),
        CREATED_MISMATCHED.load(Relaxed),
    );
    tracing::debug!(
        "  texture events per frame, video planes (tex_bink_writeback_frame_planes): write-backs {:.2}, of them of the \
         same set as the player's last {:.2}; planes uploaded {:.2}, into the textures placed views show {:.2} \
         ({:.2} MB) and into the title's own objects {:.2} ({:.2} MB), {:.2} ms in the write-backs; planes with no \
         texture at their address {:.2} (expected 0); textures at a plane not uploaded (no host copy yet, \
         no console layout, or written by the host): placed views' {:.2}, the title's objects' {:.2}; write-backs \
         that did nothing: no plane textures of its own (player+408) {:.2}, not playing (player+452) {:.2}, set \
         index past the sets {:.2}",
        per(VIDEO_WRITEBACKS),
        per(VIDEO_SAME_SET),
        per(VIDEO_PLANES),
        per(VIDEO_TEXTURES),
        mb(VIDEO_BYTES),
        per(VIDEO_TEXTURES + 1),
        mb(VIDEO_BYTES + 1),
        c[VIDEO_US] as f64 / 1e3 / frames,
        per(VIDEO_NO_TEXTURE),
        per(VIDEO_LEFT),
        per(VIDEO_LEFT + 1),
        per(VIDEO_SKIP_NO_TEXTURES),
        per(VIDEO_SKIP_NOT_PLAYING),
        per(VIDEO_SKIP_SET),
    );
    let four = |i: usize| format!("{:.2}/{:.2}/{:.2}/{:.2}", per(i), per(i + 1), per(i + 2), per(i + 3));
    tracing::debug!(
        "  texture events per frame, texture objects the title fills (created at an address/committed/in a \
         heap/for placed views at an object's memory): created {}; host copies made, filled from memory {} \
         ({:.2} into the title's objects, {:.2} MB; {:.2} for placed views, {:.2} MB; not filled: \
         the title's {:.2}, placed views' {:.2}; written by the host {:.2}); unmaps of textures {:.2}: of read \
         locks {:.2}, with no lock mode (not through tex_unlock) of title-filled textures {:.2} (taken as writes) \
         and of textures the host writes or wrote {:.2} (expected 0), not the last open map {:.2}; the last after \
         a lock that may write {:.2} (of them with older maps kept open {:.2}): of a texture the host writes or \
         wrote {:.2} (uploaded into its own host copy at the lock {:.2}, {:.2} MB; no host copy yet, its making \
         fills it {:.2}; not uploaded: no console layout or upload memory {:.2}, depth or multisampled {:.2}, no \
         lock mode stated: the count above; of them of a texture the host wrote by a copy {:.2}, of a texture a \
         list recorded in a write state since its last such upload {:.2}: a GPU writer's bytes the lock did not \
         write again are replaced), of one not \
         following events {:.2}, uploaded {:.2} into the title's objects ({:.2} MB) and {:.2} into the \
         textures placed views show ({:.2} MB), with no host copy (its making fills it) {:.2}; textures at its \
         memory not uploaded (no host copy yet: its making fills it; no console layout, written by the host, or \
         a texture for placed views that does not follow the object's events): the title's {:.2}, placed views' \
         {:.2}; uses of a texture served by its \
         events, video planes included {:.1}; events a fed texture missed \
         (no upload memory, not detiled) {:.2} (expected 0)",
        four(OBJECT_CREATED),
        four(OBJECT_MADE),
        per(MADE_TEXTURES + 1),
        mb(MADE_BYTES + 1),
        per(MADE_TEXTURES),
        mb(MADE_BYTES),
        per(MADE_LEFT + 1),
        per(MADE_LEFT),
        per(MADE_HOST_WROTE),
        per(UNMAPS_SEEN),
        per(UNMAP_READ),
        per(UNMAP_NO_MODE),
        per(UNMAP_NO_MODE + 1),
        per(UNMAP_NOT_LAST),
        per(UNMAPS_WRITTEN) + per(UNMAP_HOST) + per(UNMAP_NOT_EVENTED),
        per(UNMAP_KEPT_OPEN),
        per(UNMAP_HOST),
        per(LOCK_TEXTURES + 1),
        mb(LOCK_BYTES + 1),
        per(LOCK_NO_HOST),
        per(LOCK_LEFT + 1),
        per(LOCK_EXCLUDED),
        per(LOCK_OF_HOST_WROTE),
        per(LOCK_GPU_WROTE),
        per(UNMAP_NOT_EVENTED),
        per(UNMAP_TEXTURES + 1),
        mb(UNMAP_BYTES + 1),
        per(UNMAP_TEXTURES),
        mb(UNMAP_BYTES),
        per(UNMAP_NO_HOST),
        per(UNMAP_LEFT + 1),
        per(UNMAP_LEFT),
        per(SERVED),
        per(EVENT_LOST),
    );
    if checks_enabled() {
        tracing::debug!(
            "  texture events checked per frame: {:.1} MB hashed again in {:.2} ms on the \
             submitting thread and at uses of fed textures (the check's own cost); video planes checked at a use \
             {:.2}, changed after their event {:.2} (expected 0; {} since the start, the first 16 named); other \
             texture objects checked at a use {:.2}, changed after their event {:.2} (expected 0: a writer with no \
             event; {} since the start, the first 16 named), not looked at with a map open {:.2}, over the bytes a \
             frame {:.2}",
            mb(CHECK_BYTES),
            c[CHECK_US] as f64 / 1e3 / frames,
            per(VIDEO_CHECKED),
            per(VIDEO_CHANGED),
            CHANGED_SINCE_START[0].load(Relaxed),
            per(OBJECT_CHECKED),
            per(OBJECT_CHANGED),
            CHANGED_SINCE_START[1].load(Relaxed),
            per(CHECK_MAPPED),
            per(CHECK_OVER),
        );
    }
    let f = |k: usize| {
        let n = |i: usize| DOUBT_TOTALS[k][i].load(Relaxed);
        let settled = n(ANSWERED_BY_EVENT) + n(ANSWERED_BY_RELEASE);
        format!(
            "found {}, settled by a later event at the address {} or by a release {} (the longest after {} frames, \
             {:.1} on average), standing {} (expected 0), not followed {}",
            n(OPENED),
            n(ANSWERED_BY_EVENT),
            n(ANSWERED_BY_RELEASE),
            n(LONGEST_FRAMES),
            if settled > 0 { n(TOTAL_FRAMES) as f64 / settled as f64 } else { 0.0 },
            n(STOOD),
            n(OVER_CAP)
        )
    };
    let open = DOUBT_BOOK.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, |d| d.open.len());
    tracing::debug!(
        "  texture events followed since the start (an entry doubted is settled by a later event at its address or \
         by its release, or stands after {WAIT} frames; the first 32 standing of each kind are logged): bytes changed \
         after the event (the check) {}; events naming memory another entry holds (settled when the two ranges no \
         longer meet, or one entry left) {}; writes of ours into an entry \
         {}; shown levels not there at the entry's read (zeros shown until it is settled) {}; {open} followed now",
        f(DOUBT_CHANGED),
        f(DOUBT_OVERLAP),
        f(DOUBT_ENGINE_WRITE),
        f(DOUBT_UNMAPPED),
    );
}

#[cfg(feature = "diagnostics")]
pub mod mips {
    use std::collections::{HashMap, VecDeque};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    const REVERSAL: u64 = 120;
    const HISTORY_LEN: usize = 12;

    #[derive(Clone, Copy, Debug)]
    pub struct Globals {
        pub slots: usize,
        pub classes: usize,
        pub limits: usize,
        pub starved: usize,
        pub pressure: usize,
        pub reserve: usize,
        pub used: usize,
        pub budget: usize,
        pub step: usize,
        pub view: usize,
        pub scales: usize,
        pub mip_bias: usize,
        pub motion: usize,
    }

    static AT: std::sync::OnceLock<Globals> = std::sync::OnceLock::new();

    pub fn hooked(at: Globals) {
        let _ = AT.set(at);
    }

    unsafe fn read<T: Copy>(at: usize) -> T {
        unsafe { std::ptr::read_volatile(at as *const T) }
    }

    fn read_mip_slot(at: &Globals, index: u16) -> Option<(usize, u8, u8, u8)> {
        unsafe {
            let base = read::<usize>(at.slots);
            if base == 0 {
                return None;
            }
            let s = base + 16 * usize::from(index);
            Some((read::<usize>(s), read::<u8>(s + 12), read::<u8>(s + 13), read::<u8>(s + 14)))
        }
    }

    #[derive(Default)]
    struct MipSlotHistory {
        history: VecDeque<(u64, char, u8)>,
        level: Option<u8>,
        direction: i8,
        changed: u64,
        swaps: u32,
        reversals: u32,
        reversals_all: u64,
        shape: (u16, u16, u8, u8),
    }

    impl MipSlotHistory {
        fn push_event(&mut self, frame: u64, what: char, level: u8) {
            if self.history.len() == HISTORY_LEN {
                self.history.pop_front();
            }
            self.history.push_back((frame, what, level));
        }
    }

    static MIP_SLOTS: Mutex<Option<HashMap<u16, MipSlotHistory>>> = Mutex::new(None);

    fn with_mip_slot<R>(index: u16, f: impl FnOnce(&mut MipSlotHistory) -> R) -> R {
        let mut g = MIP_SLOTS.lock().unwrap_or_else(|e| e.into_inner());
        f(g.get_or_insert_with(HashMap::new).entry(index).or_default())
    }

    #[derive(Clone, Copy)]
    #[repr(usize)]
    enum N {
        Asked,
        Added,
        AskPages,
        AskRing,
        AskMore,
        AskFewer,
        Eligible,
        RefusedFresh,
        RefusedEntries,
        RefusedPages,
        RefusedOneJob,
        RefusedForced,
        Loads,
        Drops,
        Same,
        Reversals,
        LowerCalls,
        LowerShortfall,
        LowerSaved,
        Expired,
        ReleasedElsewhere,
        RecordsMade,
        BandFiner,
        BandCoarser,
        Frames,
        StarvedFrames,
        PressureFrames,
        Count,
    }

    static C: [AtomicU64; N::Count as usize] = [const { AtomicU64::new(0) }; N::Count as usize];
    static STEP_RANGE: [AtomicU64; 2] = [AtomicU64::new(u64::MAX), AtomicU64::new(0)];
    static SPEED_SAMPLES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

    fn add(n: N, v: u64) {
        C[n as usize].fetch_add(v, Relaxed);
    }

    pub fn asked(texinfo: usize, target: u8, queued: u8, outcome: u32) {
        add(N::Asked, 1);
        add(
            match outcome {
                0 => N::Added,
                1 => N::AskPages,
                _ => N::AskRing,
            },
            1,
        );
        if target > queued {
            add(N::AskMore, 1);
        } else if target < queued {
            add(N::AskFewer, 1);
        }
        let index = unsafe { read::<u16>(texinfo + 6) };
        let frame = crate::submission::frame::current();
        with_mip_slot(index, |s| s.push_event(frame, '?', target));
    }

    pub fn queued(texinfo: usize) -> u8 {
        let Some(at) = AT.get() else { return 0 };
        let index = unsafe { read::<u16>(texinfo + 6) };
        read_mip_slot(at, index).map_or(0, |s| s.2)
    }

    pub fn eligible(class: u32, index: u16, job: usize, target: u8, force: bool, passed: bool) {
        add(N::Eligible, 1);
        if passed {
            return;
        }
        if force {
            add(N::RefusedForced, 1);
            return;
        }
        let Some(at) = AT.get() else { return };
        let (fresh_n, entries, pages, limits, n) = unsafe {
            let job = |o: usize| read::<u32>(job + o);
            let limits = [read::<u32>(at.limits), read::<u32>(at.limits + 4), read::<u32>(at.limits + 8)];
            let n = (read::<u32>(at.classes + 56 * (class as usize & 0xFFF) + 4) >> 24) & 7;
            (job(0x90), job(0x70), job(0x74), limits, n)
        };
        let requested = read_mip_slot(at, index).map_or(0, |s| s.1);
        let why = if (requested == 0 || n >= u32::from(target)) && fresh_n >= limits[0] {
            N::RefusedFresh
        } else if entries >= limits[1] {
            N::RefusedEntries
        } else if pages > limits[2] {
            N::RefusedPages
        } else {
            N::RefusedOneJob
        };
        add(why, 1);
    }

    pub fn swapped(texinfo: usize, wanted: u8) {
        let Some(at) = AT.get() else { return };
        let index = unsafe { read::<u16>(texinfo + 6) };
        let Some((texture, _, _, _)) = read_mip_slot(at, index) else { return };
        let shape = (texture != 0).then(|| unsafe {
            let d = texture + 0x38;
            (read::<u16>(d), read::<u16>(d + 2), read::<u8>(d + 7), read::<u8>(d + 10))
        });
        let frame = crate::submission::frame::current();
        let reversed = with_mip_slot(index, |s| {
            if let Some(shape) = shape {
                s.shape = shape;
            }
            s.swaps += 1;
            let direction: i8 = match s.level {
                Some(was) if wanted > was => 1,
                Some(was) if wanted < was => -1,
                _ => 0,
            };
            s.push_event(frame, ['-', '=', '+'][(direction + 1) as usize], wanted);
            s.level = Some(wanted);
            if direction == 0 {
                add(N::Same, 1);
                return false;
            }
            add(if direction > 0 { N::Loads } else { N::Drops }, 1);
            let reversed = s.direction == -direction && frame.saturating_sub(s.changed) <= REVERSAL;
            if reversed {
                s.reversals += 1;
                s.reversals_all += 1;
            }
            (s.direction, s.changed) = (direction, frame);
            reversed
        });
        if reversed {
            add(N::Reversals, 1);
        }
    }

    pub fn lowered(shortfall: i64, delta: i64) {
        if shortfall == 0 {
            return;
        }
        add(N::LowerCalls, 1);
        add(N::LowerShortfall, shortfall.unsigned_abs());
        add(N::LowerSaved, delta.unsigned_abs());
    }

    thread_local! {
        static EXPIRY_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    pub fn expiring(entering: bool) {
        EXPIRY_DEPTH.set(if entering { EXPIRY_DEPTH.get() + 1 } else { EXPIRY_DEPTH.get().saturating_sub(1) });
    }

    pub fn released() {
        add(if EXPIRY_DEPTH.get() > 0 { N::Expired } else { N::ReleasedElsewhere }, 1);
    }

    pub fn record_made() {
        add(N::RecordsMade, 1);
    }

    pub fn band_set(old: u8, new: u8) {
        let rank = |b: u8| if b >= 4 { -1 } else { i32::from(b) };
        match rank(new).cmp(&rank(old)) {
            std::cmp::Ordering::Greater => add(N::BandFiner, 1),
            std::cmp::Ordering::Less => add(N::BandCoarser, 1),
            std::cmp::Ordering::Equal => {}
        }
    }

    pub(crate) fn frame() {
        let Some(at) = AT.get() else { return };
        let (starved, pressure, step) = unsafe { (read::<u8>(at.starved), read::<u8>(at.pressure), read::<u32>(at.step)) };
        add(N::Frames, 1);
        add(N::StarvedFrames, u64::from(starved != 0));
        add(N::PressureFrames, u64::from(pressure != 0));
        STEP_RANGE[0].fetch_min(u64::from(step), Relaxed);
        STEP_RANGE[1].fetch_max(u64::from(step), Relaxed);
        let (speed, lets, from) =
            unsafe { (read::<f32>(at.motion + 0x10), read::<u8>(at.motion + 0x1D), read::<f32>(at.motion + 0x30)) };
        SPEED_SAMPLES[0].fetch_add(u64::from(lets == 1 && speed >= from), Relaxed);
        SPEED_SAMPLES[1].fetch_max((speed.max(0.0) * 1000.0) as u64, Relaxed);
    }

    pub(crate) fn report(frames: f64) {
        let Some(at) = AT.get() else { return };
        let c: [u64; N::Count as usize] = std::array::from_fn(|i| C[i].swap(0, Relaxed));
        let per = |n: N| c[n as usize] as f64 / frames;
        let step = [STEP_RANGE[0].swap(u64::MAX, Relaxed), STEP_RANGE[1].swap(0, Relaxed)];
        let (starved, pressure, reserve, used, budget, step_now) = unsafe {
            (
                read::<u8>(at.starved),
                read::<u8>(at.pressure),
                read::<u64>(at.reserve),
                read::<u64>(at.used),
                read::<u64>(at.budget),
                read::<u32>(at.step),
            )
        };
        let mb = |b: u64| b as f64 / (1 << 20) as f64;
        let (changed, reversing, reversals, mut top) = {
            let mut g = MIP_SLOTS.lock().unwrap_or_else(|e| e.into_inner());
            let slots = g.get_or_insert_with(HashMap::new);
            let changed = slots.values().filter(|s| s.swaps > 0).count();
            let reversing = slots.values().filter(|s| s.reversals > 0).count();
            let reversals: u64 = slots.values().map(|s| u64::from(s.reversals)).sum();
            let mut top: Vec<(u16, u32, u64, (u16, u16, u8, u8), String)> = slots
                .iter()
                .filter(|(_, s)| s.reversals > 0)
                .map(|(&i, s)| {
                    let history: Vec<String> = s.history.iter().map(|&(f, w, l)| format!("{w}{l}@{f}")).collect();
                    (i, s.reversals, s.reversals_all, s.shape, history.join(" "))
                })
                .collect();
            for s in slots.values_mut() {
                s.swaps = 0;
                s.reversals = 0;
            }
            (changed, reversing, reversals, std::mem::take(&mut top))
        };
        top.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.cmp(&b.0)));
        tracing::debug!(
            "  mip slots: changed {changed} (swap-ins per frame: loads {:.1}, drops {:.1}, no change {:.1}); reversed \
             within {REVERSAL} frames {reversing} slots, {reversals} times; asks per frame {:.1} (added {:.1}, refused \
             for the job's pages {:.2}, its ring {:.2}; for more levels than last queued {:.1}, fewer {:.1}); \
             eligibility per frame {:.1}, refused unforced by the fresh-load limit {:.2}, the entry limit {:.2}, the \
             page limit {:.2}, one job per texture {:.2}, forced {:.2}",
            per(N::Loads),
            per(N::Drops),
            per(N::Same),
            per(N::Asked),
            per(N::Added),
            per(N::AskPages),
            per(N::AskRing),
            per(N::AskMore),
            per(N::AskFewer),
            per(N::Eligible),
            per(N::RefusedFresh),
            per(N::RefusedEntries),
            per(N::RefusedPages),
            per(N::RefusedOneJob),
            per(N::RefusedForced),
        );
        let (view, scales, bias) = unsafe {
            (read::<[f32; 2]>(at.view), read::<[f32; 4]>(at.scales), read::<f32>(at.mip_bias))
        };
        let width = unsafe { read::<u32>(at.view + 8) };
        {
            static LAST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);
            if LAST.swap(bias.to_bits(), Relaxed) != bias.to_bits() {
                tracing::info!(bias = format_args!("{bias:.3}"), "textures: the title's global mip bias (its samplers')");
            }
        }
        tracing::debug!(
            "  mip stream scales, as the title holds them now: viewport {width} wide, aspect {:.3}, field of view \
             {:.2}; projected scale {:.4} against {:.4} at 3840x2160 (the scan's distance scale {:.3}); the \
             samplers' global mip bias {bias:.3}, so the bands' scale {:.3}; the title's speed at or over the \
             one it lowers rising bands from ({:.2}) in {} of {} frames, the greatest {:.2}",
            view[1],
            view[0],
            scales[1],
            scales[0],
            if scales[0] != 0.0 { scales[1] / scales[0] } else { 0.0 },
            scales[3],
            unsafe { read::<f32>(at.motion + 0x30) },
            SPEED_SAMPLES[0].swap(0, Relaxed),
            c[N::Frames as usize],
            SPEED_SAMPLES[1].swap(0, Relaxed) as f64 / 1000.0,
        );
        tracing::debug!(
            "  mip stream memory: starved now {starved}, in {} of {} frames; pressure now {pressure}, in {} frames; \
             reserve {:.1} MB; pool used {:.1} MB of a budget of {:.1} MB; frame step {step_now} ms (least {}, most \
             {}); budget lowering per frame {:.2} calls, shortfall {:.2} MB, saved {:.2} MB; records timed out per \
             frame {:.1}, other handle releases {:.1}, records made {:.1}; owner band changes per frame finer {:.1}, \
             coarser {:.1}",
            c[N::StarvedFrames as usize],
            c[N::Frames as usize],
            c[N::PressureFrames as usize],
            mb(reserve),
            mb(used),
            mb(budget),
            if step[0] == u64::MAX { 0 } else { step[0] },
            step[1],
            per(N::LowerCalls),
            mb(c[N::LowerShortfall as usize]) / frames,
            mb(c[N::LowerSaved as usize]) / frames,
            per(N::Expired),
            per(N::ReleasedElsewhere),
            per(N::RecordsMade),
            per(N::BandFiner),
            per(N::BandCoarser),
        );
        for (index, reversals, all, (w, h, format, levels), history) in top.iter().take(16) {
            tracing::debug!(
                "  mip slot {index} reversed {reversals} times ({all} since the start): {w}x{h} format {format} {levels} \
                 levels; last events (+n load to n levels, -n drop, =n no change, ?n asked, @frame) {history}"
            );
        }
    }
}

#[cfg(test)]
mod registry_tests;
#[cfg(test)]
mod released_tests;

#[cfg(test)]
pub(in crate::textures) fn a_crowd_for_test(shown: impl Iterator<Item = (u64, u64)>) {
    let key = [3, 0, 0, 0, 64, 0, 64, 0x10001, 28, 1, 0, 1, 0, 0];
    let shape = Arc::new(make_shape(&key, 0, true).unwrap());
    for (address, slot) in shown {
        let hosted = Hosted::unallocated_handle();
        handle_shows(address, key, 0, shape.clone(), hosted.clone());
        with_tracker(|r| {
            r.shows(slot, SlotView { address, hosted, key, view: [0; 10] });
        });
    }
}

#[cfg(test)]
mod reader_tests {
    use super::*;

    #[test]
    fn stable_pages_and_aligned_strides() {
        assert_eq!(texture_threads(64, None), 4);
        assert_eq!(texture_threads(12, None), 2);
        assert_eq!(texture_threads(16, Some("auto")), 2);
        assert_eq!(texture_threads(18, Some("auto")), 3);
        assert_eq!(texture_threads(48, Some("auto")), 4);
        assert_eq!(texture_threads(16, Some("8")), 8);
        assert_eq!(texture_threads(16, Some("1")), 1);
        assert_eq!(texture_threads(16, Some("9")), 2);
        for n in 1..=8 {
            let mut seen = vec![false; n];
            for i in 0..1024 {
                let addr = i * 65536;
                let shard = shard_index(addr, n);
                assert_eq!(shard_index(addr + 4095, n), shard);
                seen[shard] = true;
            }
            assert!(seen.into_iter().all(|v| v));
        }
    }

    #[test]
    fn panic_hands_back_to_drain_without_reviving_a_cancelled_read() {
        let key = [3, 0, 0, 0, 64, 0, 64, 0x10001, 28, 1, 0, 1, 0, 0];
        let shape = Arc::new(make_shape(&key, 0, true).unwrap());
        let late = DeferredRead::new(Hosted::unallocated_handle(), shape, 0x1000);
        read_with(&late, false, || panic!("simulated reader failure"));
        assert!(matches!(*late.state(), ReadState::Waiting));
        read_with(&late, true, || *late.state() = ReadState::Dropped);
        read_with(&late, false, || panic!("must stay cancelled"));
        assert!(matches!(*late.state(), ReadState::Dropped));
    }

    const LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

    fn queued(address: u64, level: u32) -> Arc<DeferredRead> {
        let key = [3, 0, 0, 0, 64, 0, 64, 0x70001, 28, 1, 0, 1, 0, 0];
        DeferredRead::new(Hosted::unallocated_handle(), Arc::new(make_shape(&key, level, true).unwrap()), address)
    }

    fn read_empty(late: &DeferredRead, by_drain: bool) {
        read_with(late, by_drain, || {
            late.settle(ReadState::Read(None, 0, false, None));
        });
    }

    fn stop(shard: &Shard) {
        shard.waiting().push_back(ShardWork::Stop);
        shard.ready.notify_one();
    }

    #[test]
    fn a_read_left_to_the_drain_holds_back_only_its_own_address() {
        for by_address in [true, false] {
            let shard = Arc::new(Shard::default());
            let events = [queued(0x1000, 2), queued(0x1000, 1), queued(0x1000, 0), queued(0x2000, 0)];
            for late in &events {
                shard.push(late.clone());
            }
            let (tell, told) = std::sync::mpsc::channel();
            let reader = shard.clone();
            let thread = std::thread::spawn(move || {
                reader.run(by_address, |late| {
                    if late.shape.base == 2 {
                        read_with(late, false, || {
                            late.settle(ReadState::Waiting);
                            tell.send((late.address, 2)).unwrap();
                        });
                        return;
                    }
                    read_empty(late, false);
                    tell.send((late.address, late.shape.base)).unwrap();
                });
            });
            let next = || told.recv_timeout(LIMIT).unwrap();
            assert_eq!(next(), (0x1000, 2));
            if by_address {
                assert_eq!(next(), (0x2000, 0));
            } else {
                assert!(told.recv_timeout(std::time::Duration::from_millis(50)).is_err());
            }
            assert!(events[1].pending() && events[2].pending());
            read_empty(&events[0], true);
            assert_eq!(next(), (0x1000, 1));
            assert_eq!(next(), (0x1000, 0));
            if !by_address {
                assert_eq!(next(), (0x2000, 0));
            }
            stop(&shard);
            thread.join().unwrap();
            assert!(events.iter().all(|late| matches!(*late.state(), ReadState::Read(..))));
            assert!(shard.waiting().is_empty());
        }
    }

    #[test]
    fn a_parked_read_wakes_its_address_once_when_the_drain_or_a_release_ends_it() {
        let shard = Arc::new(Shard::default());
        let resumed = || {
            let mut waiting = shard.waiting();
            let work = waiting.pop_front();
            assert!(waiting.is_empty());
            work.map(|work| match work {
                ShardWork::Resume(address) => address,
                _ => panic!("not a wake"),
            })
        };
        let late = queued(0x1000, 0);
        assert!(late.park(&shard));
        read_with(&late, true, || {
            late.settle(ReadState::Waiting);
        });
        assert_eq!(resumed(), None);
        read_empty(&late, true);
        assert_eq!(resumed(), Some(0x1000));
        assert_eq!(late.release(), Some(0));
        assert_eq!(late.release(), None);
        assert_eq!(resumed(), None);

        let released = queued(0x2000, 0);
        read_with(&released, true, || {
            assert!(released.park(&shard));
            assert_eq!(released.release(), Some(0));
            assert!(!released.settle(ReadState::Read(None, 0, false, None)));
        });
        assert_eq!(resumed(), Some(0x2000));
        assert!(!released.park(&shard));

        let never_parked = queued(0x3000, 0);
        assert_eq!(never_parked.release(), Some(0));
        assert_eq!(resumed(), None);
    }

    #[test]
    fn a_resumed_address_goes_on_to_the_next_read_left_to_the_drain() {
        let shard = Arc::new(Shard::default());
        let [first, second, last] = [queued(0x1000, 2), queued(0x1000, 1), queued(0x1000, 0)];
        for late in [&first, &second, &last] {
            shard.push(late.clone());
        }
        shard.push(queued(0x2000, 0));
        shard.push(queued(0x3000, 0));
        stop(&shard);
        let reads = std::cell::RefCell::new(Vec::new());
        shard.run(true, |late| {
            if late.shape.base != 0 {
                return;
            }
            reads.borrow_mut().push(late.address);
            read_empty(late, false);
            match late.address {
                0x2000 => drop(first.release()),
                0x3000 => drop(second.release()),
                _ => {}
            }
        });
        assert_eq!(*reads.borrow(), [0x2000, 0x3000, 0x1000]);
        assert!(matches!(*last.state(), ReadState::Read(..)));
    }

    #[test]
    fn a_reader_that_ends_leaves_its_parked_reads_to_the_drain() {
        let shard = Arc::new(Shard::default());
        let [head, follower] = [queued(0x1000, 1), queued(0x1000, 0)];
        shard.push(head.clone());
        shard.push(follower.clone());
        stop(&shard);
        shard.run(true, |_| {});
        assert_eq!(Arc::strong_count(&follower), 1);
        let ended = Arc::downgrade(&shard);
        drop(shard);
        assert!(ended.upgrade().is_none());
        read_empty(&head, true);
        read_empty(&follower, true);
        assert!(matches!(*follower.state(), ReadState::Read(..)));
    }

    #[test]
    fn a_long_wait_is_said_once_and_still_waits_for_the_read() {
        let late = queued(0x1000, 0);
        *late.state() = ReadState::Reading;
        let drain = late.clone();
        let (tell, told) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let state = drain.wait_for_reader(drain.state(), Some(std::time::Duration::ZERO), || {
                assert!(drain.state.try_lock().is_ok());
                tell.send(()).unwrap();
            });
            matches!(*state, ReadState::Read(..))
        });
        told.recv_timeout(LIMIT).unwrap();
        late.settle(ReadState::Read(None, 0, false, None));
        assert!(thread.join().unwrap());
        assert!(told.recv().is_err());
        drop(late.wait_for_reader(late.state(), Some(std::time::Duration::ZERO), || panic!("nothing to wait for")));
    }
}
