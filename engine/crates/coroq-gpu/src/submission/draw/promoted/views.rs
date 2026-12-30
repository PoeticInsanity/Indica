// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use coroq_shader::ResourceType;

use crate::device::object::This;
use crate::diag::refresh_asks::{Ask, Who};
use crate::host::HostList;
use crate::submission::descriptor::View;
use crate::submission::descriptor::host::promoted::{Place, RAW_BUFFER, TYPED_BUFFER, UAV_SHAPE, view_shape};
use crate::submission::descriptor::stage::{self, Taken};
use crate::submission::tablefill::{self, N};

#[cfg(feature = "diagnostics")]
use super::super::memo::{Asker, resolved_check};
use super::super::readable::{Readiness, readable, readable_again, still_ready};
use super::super::sheet::Bundle;
use super::super::{Root, State, census};
use super::roots::ConstantSource;
use super::sources::{PromotedNull, hold_fed};
use super::{Promoted, ViewCtx, shift_bits, switch_on};

fn array_views() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on("COROQ_ARRAY_VIEWS");
        tracing::info!(
            on,
            "promoted table views: a 2D view bound where a 2D array is declared {} (COROQ_ARRAY_VIEWS{})",
            if on { "is made again as an array of one slice" } else { "binds a null view" },
            if on { "=0: a null view" } else { "" }
        );
        on
    })
}

pub(super) fn long_constants() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on("COROQ_LONG_CONSTANTS");
        tracing::info!(
            on,
            "promoted views: constants of 16 KB or more, whatever their size, are {} where a program reads them as a \
             buffer (COROQ_LONG_CONSTANTS{})",
            if on { "shown as a buffer" } else { "left as constants" },
            if on { "=0: left as constants" } else { "" }
        );
        on
    })
}

fn bundle_record_cache_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on("COROQ_BUNDLE_RECORD_CACHE");
        tracing::info!(
            on,
            "promoted bundles: a bundle made from the same records is bound again {} (COROQ_BUNDLE_RECORD_CACHE{})",
            if on { "without being made again" } else { "only after being made again" },
            if on { "=0: made at every bind" } else { "" }
        );
        on
    })
}

const BUNDLE_SLOTS_AT_ONCE: u32 = 64;

fn keep_bundle_ranges() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on("COROQ_BUNDLE_KEEP_RANGES");
        tracing::info!(
            on,
            "promoted bundles: a refill {} (COROQ_BUNDLE_KEEP_RANGES{})",
            if on {
                "keeps the larger unused range of the list's slots for the next bundles"
            } else {
                "always takes the fresh range for the next bundles"
            },
            if on { "=0: the fresh range" } else { "" }
        );
        on
    })
}

fn bundle_view_copies() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on("COROQ_BUNDLE_VIEW_COPIES");
        tracing::info!(
            on,
            "promoted bundles: a view a list's bundles show again is {} (COROQ_BUNDLE_VIEW_COPIES{})",
            if on { "copied from the one the list made first" } else { "made again at each slot" },
            if on { "=0: made at each slot" } else { "" }
        );
        on
    })
}

const BUNDLE_VIEWS_FIRST: u32 = 256;
const BUNDLE_VIEW_HEAPS: usize = 5;

#[derive(Clone, Copy)]
struct BundleView {
    at: u32,
    shift: u32,
    address: u64,
    mip: (u64, u64),
    steady: Option<Readiness>,
    asked: Asked,
}

struct CpuHeap {
    _heap: windows::Win32::Graphics::Direct3D12::ID3D12DescriptorHeap,
    start: usize,
    step: usize,
}

#[derive(Default)]
pub(super) struct BundleViews {
    heaps: Vec<CpuHeap>,
    refused: bool,
    made: crate::host::FastMap<(usize, u32, u32, u8), BundleView>,
    next: u32,
}

fn heap_place(at: u32) -> (usize, u32) {
    let k = (at / BUNDLE_VIEWS_FIRST + 1).ilog2();
    (k as usize, at - BUNDLE_VIEWS_FIRST * ((1 << k) - 1))
}

impl BundleViews {
    pub(super) fn clear(&mut self) {
        use crate::host::Reuse;
        self.made.reuse();
        self.next = 0;
    }

    fn cpu(&self, at: u32) -> Option<windows::Win32::Graphics::Direct3D12::D3D12_CPU_DESCRIPTOR_HANDLE> {
        let (k, i) = heap_place(at);
        let heap = self.heaps.get(k)?;
        Some(windows::Win32::Graphics::Direct3D12::D3D12_CPU_DESCRIPTOR_HANDLE { ptr: heap.start + i as usize * heap.step })
    }

    fn take(&mut self) -> Option<(u32, windows::Win32::Graphics::Direct3D12::D3D12_CPU_DESCRIPTOR_HANDLE)> {
        use windows::Win32::Graphics::Direct3D12::*;
        let at = self.next;
        let (k, _) = heap_place(at);
        if k >= BUNDLE_VIEW_HEAPS || self.refused {
            return None;
        }
        if k == self.heaps.len() {
            let made = crate::host::host().and_then(|host| unsafe {
                let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
                let heap: ID3D12DescriptorHeap = host
                    .device
                    .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                        Type: kind,
                        NumDescriptors: BUNDLE_VIEWS_FIRST << k,
                        Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                        NodeMask: 0,
                    })
                    .ok()?;
                let start = heap.GetCPUDescriptorHandleForHeapStart().ptr;
                let step = host.device.GetDescriptorHandleIncrementSize(kind) as usize;
                Some(CpuHeap { _heap: heap, start, step })
            });
            match made {
                Some(heap) => self.heaps.push(heap),
                None => {
                    self.refused = true;
                    return None;
                }
            }
        }
        let cpu = self.cpu(at)?;
        self.next += 1;
        Some((at, cpu))
    }
}

#[derive(Clone, Copy)]
pub(super) struct PromotedTableSlot {
    pub(super) slot: u32,
    pub(super) bias: u32,
    pub(super) mip: (u64, u64),
    pub(super) steady: Option<Readiness>,
    pub(super) asked: Asked,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Asked {
    pub(super) textures: u64,
    pub(super) objects: u64,
}

fn stands(steady: Option<Readiness>, asked: Asked, now: Asked, still_ready: impl FnOnce(usize) -> bool) -> bool {
    match steady {
        None => false,
        Some(Readiness::Texture(texture)) => asked.textures == now.textures || still_ready(texture),
        Some(Readiness::Object) => asked.objects == now.objects,
        Some(_) => true,
    }
}

impl PromotedTableSlot {
    pub(super) fn ready(&self, now: Asked, still_ready: impl FnOnce(usize) -> bool) -> bool {
        stands(self.steady, self.asked, now, still_ready)
    }

    fn reuse(
        &mut self,
        kind: ResourceType,
        now: Asked,
        still_ready: impl FnOnce(usize) -> bool,
        make_readable: impl FnOnce() -> Option<Readiness>,
    ) -> (u32, u32) {
        if kind == ResourceType::Uav || !self.ready(now, still_ready) {
            self.steady = make_readable();
        }
        self.asked = now;
        (self.slot, self.bias)
    }
}

#[derive(Clone, Copy, Default)]
struct FedTableSrvEntry {
    heap: usize,
    at: u64,
    len: u32,
    slot: u32,
    bias: u32,
    epoch: u16,
}

const _: () = assert!(size_of::<FedTableSrvEntry>() == 32);

fn fed_srv_spill() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on("COROQ_FED_SRV_SPILL");
        tracing::info!(
            on,
            "promoted table views: a fed raw view the list's two-way cache let go {} (COROQ_FED_SRV_SPILL{})",
            if on { "keeps its slot in a table of the list's own until the list ends" } else { "takes a new slot" },
            if on { "=0: a new slot" } else { "" }
        );
        on
    })
}

pub(super) struct FedTableSrvCache {
    entries: Box<[[FedTableSrvEntry; 2]; 256]>,
    mru: [u8; 256],
    epoch: u16,
    spill: crate::host::FastMap<(usize, u64, u32), (u32, u32)>,
}

impl Default for FedTableSrvCache {
    fn default() -> Self {
        Self {
            entries: Box::new([[FedTableSrvEntry::default(); 2]; 256]),
            mru: [0; 256],
            epoch: 1,
            spill: Default::default(),
        }
    }
}

impl FedTableSrvCache {
    #[inline]
    fn index((heap, at, len): (usize, u64, u32)) -> usize {
        let key = at ^ (heap as u64).rotate_left(23) ^ u64::from(len).rotate_left(41);
        (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as usize
    }

    #[inline]
    fn get(&mut self, key: (usize, u64, u32)) -> Option<(u32, u32)> {
        let idx = Self::index(key);
        if let Some(way) = self.entries[idx].iter().position(|e| e.epoch == self.epoch && (e.heap, e.at, e.len) == key) {
            self.mru[idx] = way as u8;
            let e = &self.entries[idx][way];
            return Some((e.slot, e.bias));
        }
        if self.spill.is_empty() {
            return None;
        }
        let &(slot, bias) = self.spill.get(&key)?;
        self.front(key, slot, bias);
        Some((slot, bias))
    }

    #[inline]
    fn insert(&mut self, key: (usize, u64, u32), slot: u32, bias: u32) {
        self.front(key, slot, bias);
        if fed_srv_spill() {
            self.spill.insert(key, (slot, bias));
        }
    }

    #[inline]
    fn front(&mut self, key: (usize, u64, u32), slot: u32, bias: u32) {
        let (heap, at, len) = key;
        let idx = Self::index(key);
        let epoch = self.epoch;
        let ways = &mut self.entries[idx];
        let way = if ways[0].epoch == epoch && (ways[0].heap, ways[0].at, ways[0].len) == key {
            0
        } else if ways[1].epoch == epoch && (ways[1].heap, ways[1].at, ways[1].len) == key {
            1
        } else if ways[0].epoch != epoch {
            0
        } else if ways[1].epoch != epoch {
            1
        } else {
            usize::from(self.mru[idx] ^ 1)
        };
        ways[way] = FedTableSrvEntry { heap, at, len, slot, bias, epoch };
        self.mru[idx] = way as u8;
    }

    pub(super) fn clear(&mut self) {
        use crate::host::Reuse;
        if !self.spill.is_empty() {
            self.spill.reuse();
        }
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch == 0 {
            self.entries.fill([FedTableSrvEntry::default(); 2]);
            self.epoch = 1;
        }
    }
}

#[cfg(test)]
#[test]
fn fed_table_srv_cache_keeps_one_slot_per_range_past_the_ways() {
    let mut cache = FedTableSrvCache::default();
    let keys: Vec<_> = (0..4096u64).map(|i| (7usize, 0x10_0000 + i * 256, 64u32)).collect();
    for (n, &key) in keys.iter().enumerate() {
        assert_eq!(cache.get(key), None);
        cache.insert(key, n as u32, 0);
    }
    for (n, &key) in keys.iter().enumerate().rev() {
        assert_eq!(cache.get(key), Some((n as u32, 0)));
    }
    cache.clear();
    assert!(keys.iter().all(|&key| cache.get(key).is_none()));
}

const BUNDLE_RECORDS: usize = 64;
const BUNDLE_SETS: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct BundleScope {
    list_id: u64,
    heap_key: usize,
    stage_seq: u64,
    published: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct BundleProofs {
    refresh_epoch: u64,
    indirect_epoch: u64,
    texture_writes: u64,
    objects_emptied: u64,
}

impl BundleProofs {
    #[inline]
    fn buffers_match(&self, other: &Self) -> bool {
        self.refresh_epoch == other.refresh_epoch
            && (super::indirect_epoch_split() || self.indirect_epoch == other.indirect_epoch)
    }
}

#[derive(Clone, Default)]
pub(super) struct BundleReads {
    textures: Vec<usize>,
    objects: bool,
}

impl BundleReads {
    pub(super) fn clear(&mut self) {
        self.textures.clear();
        self.objects = false;
    }

    pub(super) fn note(&mut self, ready: Option<Readiness>) {
        match ready {
            Some(Readiness::Texture(texture)) => self.textures.push(texture),
            Some(Readiness::Object) => self.objects = true,
            _ => {}
        }
    }

    fn show(&mut self, reads: &BundleReads) {
        self.textures.clear();
        self.textures.extend_from_slice(&reads.textures);
        self.objects = reads.objects;
    }

    fn still_ready(&self, since: &BundleProofs, now: &BundleProofs, still_ready: impl Fn(usize) -> bool) -> bool {
        (since.objects_emptied == now.objects_emptied || !self.objects)
            && (since.texture_writes == now.texture_writes || self.textures.iter().all(|&texture| still_ready(texture)))
    }
}

#[derive(Clone, Default)]
struct BundleRecordWay {
    generation: u32,
    plan: u64,
    records: Vec<[u32; 8]>,
    reads: BundleReads,
    first: u32,
    shifts: u32,
    proofs: BundleProofs,
    steady: bool,
    snapshots: bool,
}

#[derive(Clone, Default)]
struct BundleRecordSet {
    ways: [BundleRecordWay; 2],
    mru: usize,
}

#[derive(Default)]
pub(super) struct BundleRecordCache {
    scope: Option<BundleScope>,
    generation: u32,
    sets: Option<Box<[BundleRecordSet]>>,
}

#[derive(Clone, Copy)]
struct MadeBundle<'a> {
    scope: BundleScope,
    idx: usize,
    proofs: BundleProofs,
    records: &'a [[u32; 8]],
}

impl MadeBundle<'_> {
    fn since(&self) -> [u64; census::again::PROOFS] {
        let (BundleScope { stage_seq, published, .. }, proofs) = (self.scope, self.proofs);
        [stage_seq, published, proofs.refresh_epoch, proofs.texture_writes, proofs.objects_emptied]
    }
}

enum BundleHit {
    Whole(u32, u32),
    Views(u32, u32),
}

impl BundleRecordCache {
    pub(super) fn clear(&mut self) {
        self.scope = None;
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.sets = None;
            self.generation = 1;
        }
    }

    fn sync(&mut self, scope: BundleScope) {
        if self.scope != Some(scope) {
            self.clear();
            self.scope = Some(scope);
        }
    }

    fn set(plan: u64, heap: usize, records: &[[u32; 8]]) -> usize {
        let mut hash = plan ^ (heap as u64).rotate_left(17);
        for r in records {
            for (k, &w) in r.iter().enumerate() {
                hash ^= u64::from(w).rotate_left(k as u32 * 8);
            }
            hash = hash.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        (hash >> (64 - BUNDLE_SETS.trailing_zeros())) as usize
    }

    fn lookup(
        &mut self,
        idx: usize,
        plan: u64,
        records: &[[u32; 8]],
        proofs: BundleProofs,
        still_ready: impl Fn(usize) -> bool,
    ) -> Option<BundleHit> {
        let generation = self.generation;
        let set = &mut self.sets.as_mut()?[idx];
        for (i, way) in set.ways.iter_mut().enumerate() {
            if way.generation == generation && way.plan == plan && way.records == records {
                set.mru = i;
                if way.steady
                    && way.proofs.buffers_match(&proofs)
                    && way.reads.still_ready(&way.proofs, &proofs, still_ready)
                {
                    way.proofs = BundleProofs { indirect_epoch: way.proofs.indirect_epoch, ..proofs };
                    return Some(BundleHit::Whole(way.first, way.shifts));
                }
                if way.snapshots && way.proofs != proofs {
                    return None;
                }
                return Some(BundleHit::Views(way.first, way.shifts));
            }
        }
        None
    }

    fn renew(&mut self, idx: usize, proofs: BundleProofs, steady: bool, reads: &BundleReads) {
        if let Some(set) = self.sets.as_mut().and_then(|sets| sets.get_mut(idx)) {
            let way = &mut set.ways[set.mru];
            way.proofs = proofs;
            way.steady = steady;
            way.reads.show(reads);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn insert(
        &mut self,
        idx: usize,
        plan: u64,
        (records, reads): (&[[u32; 8]], &BundleReads),
        (first, shifts): (u32, u32),
        proofs: BundleProofs,
        steady: bool,
        snapshots: bool,
    ) {
        let generation = self.generation;
        let sets = self.sets.get_or_insert_with(|| vec![BundleRecordSet::default(); BUNDLE_SETS].into_boxed_slice());
        let set = &mut sets[idx];
        set.mru = set.ways.iter().position(|w| w.generation != generation).unwrap_or(set.mru ^ 1);
        let way = &mut set.ways[set.mru];
        way.generation = generation;
        way.plan = plan;
        way.records.clear();
        way.records.extend_from_slice(records);
        way.reads.show(reads);
        way.first = first;
        way.shifts = shifts;
        way.proofs = proofs;
        way.steady = steady;
        way.snapshots = snapshots;
    }
}

#[cfg(test)]
#[test]
fn a_bundle_lapses_only_when_one_of_its_own_textures_is_written() {
    let records = [[1u32, 2, 3, 4, 5, 6, 7, 8]; 3];
    let mut cache = BundleRecordCache::default();
    cache.sync(BundleScope { list_id: 1, ..Default::default() });
    let at = |texture_writes| BundleProofs { texture_writes, ..Default::default() };
    let shown = |textures: &[usize], objects| BundleReads { textures: textures.to_vec(), objects };
    let idx = BundleRecordCache::set(5, 0x40, &records);
    cache.insert(idx, 5, (&records, &shown(&[0x10, 0x20], false)), (300, 9), at(1), true, false);
    let whole = |hit: Option<BundleHit>| matches!(hit, Some(BundleHit::Whole(300, 9)));
    let views = |hit: Option<BundleHit>| matches!(hit, Some(BundleHit::Views(300, 9)));
    assert!(whole(cache.lookup(idx, 5, &records, at(1), |_| panic!("nothing was written"))));
    assert!(views(cache.lookup(idx, 5, &records, at(2), |texture| texture != 0x20)));
    assert!(whole(cache.lookup(idx, 5, &records, at(2), |_| true)));
    assert!(whole(cache.lookup(idx, 5, &records, at(2), |_| panic!("already caught up"))));
    let refreshed = BundleProofs { refresh_epoch: 1, ..at(2) };
    assert!(views(cache.lookup(idx, 5, &records, refreshed, |_| true)));
    cache.renew(idx, refreshed, true, &shown(&[0x30], false));
    assert!(whole(cache.lookup(idx, 5, &records, BundleProofs { texture_writes: 3, ..refreshed }, |texture| texture == 0x30)));
    assert!(cache.lookup(idx, 6, &records, refreshed, |_| true).is_none(), "another program's bundle");
}

#[cfg(test)]
#[test]
fn a_bundle_lapses_at_an_opened_buffer_object_only_when_it_shows_one() {
    let records = [[1u32, 2, 3, 4, 5, 6, 7, 8]; 2];
    let mut cache = BundleRecordCache::default();
    cache.sync(BundleScope { list_id: 1, ..Default::default() });
    let at = |objects_emptied| BundleProofs { objects_emptied, ..Default::default() };
    let idx = BundleRecordCache::set(5, 0x40, &records);
    for (objects, whole) in [(false, true), (true, false)] {
        let mut reads = BundleReads::default();
        reads.note(Some(Readiness::Read));
        reads.note(objects.then_some(Readiness::Object));
        cache.insert(idx, 5, (&records, &reads), (300, 9), at(1), true, false);
        assert!(matches!(cache.lookup(idx, 5, &records, at(1), |_| false), Some(BundleHit::Whole(300, 9))));
        assert_eq!(matches!(cache.lookup(idx, 5, &records, at(2), |_| false), Some(BundleHit::Whole(300, 9))), whole);
        cache.clear();
    }
}

pub(super) fn array_view(view: &View, expected: u8) -> Option<View> {
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_SRV_DIMENSION_TEXTURE2D, D3D12_SRV_DIMENSION_TEXTURE2DARRAY, D3D12_UAV_DIMENSION_TEXTURE2D,
        D3D12_UAV_DIMENSION_TEXTURE2DARRAY,
    };
    match *view {
        View::Shader(resource, Some(mut words)) if expected == 7 && words[1] == D3D12_SRV_DIMENSION_TEXTURE2D.0 as u32 => {
            words[1] = D3D12_SRV_DIMENSION_TEXTURE2DARRAY.0 as u32;
            words.copy_within(6..8, 8);
            words[6] = 0;
            words[7] = 1;
            Some(View::Shader(resource, Some(words)))
        }
        View::Unordered(resource, 0, Some(mut words))
            if expected == (UAV_SHAPE | 7) && words[1] == D3D12_UAV_DIMENSION_TEXTURE2D.0 as u32 =>
        {
            words[1] = D3D12_UAV_DIMENSION_TEXTURE2DARRAY.0 as u32;
            words[5] = words[3];
            words[3] = 0;
            words[4] = 1;
            Some(View::Unordered(resource, 0, Some(words)))
        }
        _ => None,
    }
}

fn note_shape_mismatch(uav: bool, expected: u8, actual: u8) {
    static LOGGED: std::sync::Mutex<Vec<(bool, u8, u8)>> = std::sync::Mutex::new(Vec::new());
    let key = (uav, expected, actual);
    let mut seen = LOGGED.lock().unwrap_or_else(|e| e.into_inner());
    if seen.len() < 16 && !seen.contains(&key) {
        seen.push(key);
        tracing::info!(
            uav,
            expected = format_args!("{expected:#04x}"),
            actual = format_args!("{actual:#04x}"),
            "promoted table view: the view shows another shape than its program declares, a null view is bound"
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Single,
    Slot(u32),
}

#[derive(Clone, Copy, Default)]
struct Made {
    missed: bool,
    snapshot: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fit {
    As,
    Array,
    RawOver,
    Other(u8),
}

pub(super) fn fit(base_shape: u8, actual: u8, uav: bool, raw: bool) -> Fit {
    if actual == base_shape || actual == 0 {
        return Fit::As;
    }
    if matches!((base_shape, actual), (7, 2)) || (base_shape == (UAV_SHAPE | 7) && actual == (UAV_SHAPE | 2)) {
        return if array_views() { Fit::Array } else { Fit::Other(actual) };
    }
    if raw && ((uav && actual == (UAV_SHAPE | TYPED_BUFFER)) || (!uav && actual == TYPED_BUFFER)) {
        return Fit::RawOver;
    }
    Fit::Other(actual)
}

fn kept_copy(taken: &Taken) -> Option<(&std::sync::Arc<crate::memory::shadow::Shadow>, u64, u64)> {
    let (kept, _stamp, _range) = taken.answer()?;
    #[cfg(feature = "diagnostics")]
    {
        let now = crate::submission::descriptor::host::buffer_copy(taken.view());
        resolved_check::compare(
            Asker::TableView.words(),
            "the staged view a bundle's raw view is made over",
            kept.1,
            kept.2,
            _stamp,
            Some(_range),
            Some(kept),
            now.as_ref().map(|(s, a, l)| (&**s, *a, *l)),
        );
    }
    kept.0.used_again();
    Some(kept)
}

impl State {
    fn single_slot(&mut self, ctx: ViewCtx) -> Option<u32> {
        self.single(ctx.heap_key, ctx.host)
    }

    fn null_view_of_shape(&mut self, ctx: ViewCtx, encoded_shape: u8, kind: ResourceType) -> Option<u32> {
        let uav = kind == ResourceType::Uav;
        let key = (ctx.heap_key, if uav { (encoded_shape & 0x3F) | UAV_SHAPE } else { encoded_shape });
        if let Some(&slot) = self.promoted.null_shape_slots.get(&key) {
            return Some(slot);
        }
        let slot = self.single_slot(ctx)?;
        if uav {
            ctx.host.null_uav_of_shape(slot, encoded_shape);
        } else {
            ctx.host.null_srv_of_shape(slot, encoded_shape);
        }
        self.promoted.null_shape_slots.insert(key, slot);
        Some(slot)
    }

    fn promoted_null(
        &mut self,
        ctx: ViewCtx,
        into: Target,
        encoded_shape: u8,
        kind: ResourceType,
        why: PromotedNull,
        steady_out: &mut bool,
        made: &mut Made,
    ) -> Option<(u32, u32)> {
        why.mark(steady_out);
        made.missed |= why == PromotedNull::Missed;
        match into {
            Target::Slot(slot) => {
                if kind == ResourceType::Uav {
                    ctx.host.null_uav_of_shape(slot, encoded_shape);
                } else {
                    ctx.host.null_srv_of_shape(slot, encoded_shape);
                }
                Some((slot, 0))
            }
            Target::Single => Some((self.null_view_of_shape(ctx, encoded_shape, kind)?, 0)),
        }
    }

    pub(super) fn record_shape(&mut self, r: &crate::submission::descriptor::Record, view: &View) -> u8 {
        if let Some(&shape) = self.promoted.shapes.get(&(r.i, r.generation)) {
            return shape;
        }
        let shape = view_shape(view);
        if shape != 0 {
            self.promoted.shapes.insert((r.i, r.generation), shape);
        }
        shape
    }

    pub(super) fn promoted_table_view_slot(
        &mut self,
        list: &HostList,
        ctx: ViewCtx,
        compute: bool,
        spec: (u8, u32, u8),
        kind: ResourceType,
        steady_out: &mut bool,
    ) -> Option<(u32, u32)> {
        tablefill::add(N::Singles, 1);
        if kind == ResourceType::Srv
            && let Some(answer) = self.single_by_place(list, spec)
        {
            return Some(answer);
        }
        self.table_view(list, ctx, compute, spec, kind, Target::Single, steady_out, &mut Made::default())
    }

    #[allow(clippy::too_many_arguments)]
    fn table_view(
        &mut self,
        list: &HostList,
        ctx: ViewCtx,
        compute: bool,
        (table_slot, entry, encoded_shape): (u8, u32, u8),
        kind: ResourceType,
        into: Target,
        steady_out: &mut bool,
        made: &mut Made,
    ) -> Option<(u32, u32)> {
        let uav = kind == ResourceType::Uav;
        let raw = (encoded_shape & 0x3F) == RAW_BUFFER;
        let raw_srv = raw && !uav;
        let base_shape = if uav { (encoded_shape & 0x3F) | UAV_SHAPE } else { encoded_shape & 0x7F };
        let Some(&Root::Table(table)) = self.roots_ref(compute).get(usize::from(table_slot)) else {
            return self.promoted_null(ctx, into, encoded_shape, kind, PromotedNull::Described, steady_out, made);
        };
        let in_heap = u32::try_from(ctx.heap.end().saturating_sub(table).div_ceil(32)).unwrap_or(u32::MAX);
        if !raw_srv && entry >= in_heap {
            return self.promoted_null(ctx, into, encoded_shape, kind, PromotedNull::Described, steady_out, made);
        }
        let handle = table.wrapping_add(u64::from(entry) * 32);
        let Some(r) = crate::submission::descriptor::staged_record(handle) else {
            return match crate::submission::descriptor::view(handle) {
                Some(View::Constant(address, size)) => {
                    self.constants_shown(list, ctx, into, (address, size), (encoded_shape, kind), steady_out, made)
                }
                _ => self.promoted_null(ctx, into, encoded_shape, kind, PromotedNull::Described, steady_out, made),
            };
        };
        if raw_srv && let Some((at, len)) = crate::submission::descriptor::stage::carried_bytes(&r) {
            if len == 0 || !at.is_multiple_of(4) {
                return self.promoted_null(ctx, into, encoded_shape, kind, PromotedNull::Described, steady_out, made);
            }
            let fed_key = (ctx.heap_key, at, len);
            if into == Target::Single
                && let Some(answer) = self.promoted.fed_table_srv_cache.get(fed_key)
            {
                return Some(answer);
            }
            if let Some(copy) = crate::memory::fed_heap::copy_holding(at, u64::from(len)) {
                let offset = copy.offset(at);
                let bias = (offset & 15) as u32;
                let avail = copy.left(at).min(u64::from(len));
                if avail > 0 {
                    hold_fed(list, copy, at, avail, Who::TableSrv);
                    let slot = match into {
                        Target::Slot(slot) => slot,
                        Target::Single => self.single_slot(ctx)?,
                    };
                    self.raw_by_register(ctx.host, slot, &copy.buffer, copy.direct_lease(), offset - u64::from(bias), avail + u64::from(bias));
                    if into == Target::Single {
                        self.promoted.fed_table_srv_cache.insert(fed_key, slot, bias);
                    }
                    return Some((slot, bias));
                }
            }
            return self.promoted_null(ctx, into, encoded_shape, kind, PromotedNull::Missed, steady_out, made);
        }
        if into == Target::Single
            && ctx.staged_here
            && stage::null_source(uav).is_some()
            && self.promoted.placeholder_slots.is_empty()
            && let Some(answer) =
                self.single_from_staged(list, ctx, &r, ((table_slot, entry, encoded_shape), kind), steady_out)
        {
            tablefill::add(N::SingleStaged, 1);
            return Some(answer);
        }
        if crate::submission::descriptor::table_view_again()
            && let Some(answer) = self.table_view_seen(list, ctx, &r, encoded_shape, kind, into, raw)
        {
            return Some(answer);
        }
        let Some(view) = crate::submission::descriptor::view(handle) else {
            return self.promoted_null(ctx, into, encoded_shape, kind, PromotedNull::Missed, steady_out, made);
        };
        if let View::Constant(address, size) = view
            && long_constants()
        {
            tablefill::add(N::LongConstants, 1);
            return self.constants_shown(list, ctx, into, (address, size), (encoded_shape, kind), steady_out, made);
        }
        let mip = crate::submission::descriptor::stage::fallback_mip_stamp(&view);
        let actual = self.record_shape(&r, &view);
        let fit = fit(base_shape, actual, uav, raw);
        if let Fit::Other(actual) = fit {
            note_shape_mismatch(uav, base_shape, actual);
            return self.promoted_null(ctx, into, encoded_shape, kind, PromotedNull::Described, steady_out, made);
        }
        let slot_key = (ctx.heap_key, r.i, r.generation, if uav { base_shape } else { encoded_shape });
        let asked = self.asked_now(list);
        if into == Target::Single {
            let Promoted { table_srv_slot_cache, written, .. } = &mut self.promoted;
            if let Some(cached) = table_srv_slot_cache.get_mut(&slot_key).filter(|c| c.mip == mip) {
                let answer = cached.reuse(
                    kind,
                    asked,
                    |texture| still_ready(list, texture),
                    || readable_again(written, list, kind, &view, (r.i, r.generation)),
                );
                if cached.steady.is_none() || uav {
                    *steady_out = false;
                }
                return Some(answer);
            }
            if let Some(&answer) = self.promoted.placeholder_slots.get(&slot_key) {
                *steady_out = false;
                return Some(answer);
            }
            if fit == Fit::As && ctx.staged_here {
                use crate::submission::descriptor::stage::{self, Got};
                match stage::take(&r, &self.live) {
                    Got::Staged(taken) => {
                        let index = taken.index();
                        let steady = readable(list, kind, taken.view(), Some(&taken));
                        let bias = if raw { u32::from(ctx.host.slot_shift(index)) } else { 0 };
                        let binding = PromotedTableSlot { slot: index, bias, mip, steady, asked };
                        if steady.is_none() || uav {
                            *steady_out = false;
                        }
                        self.promoted.table_srv_slot_cache.insert(slot_key, binding);
                        return Some((index, bias));
                    }
                    Got::Direct(_) | Got::Other(_) => {}
                    Got::Refused(_) | Got::Gone => {
                        return self.promoted_null(ctx, into, encoded_shape, kind, PromotedNull::Missed, steady_out, made);
                    }
                }
            }
        }
        let slot = match into {
            Target::Slot(slot) => slot,
            Target::Single => self.single_slot(ctx)?,
        };
        let over = if fit == Fit::RawOver || raw_srv { self.raw_view_over(list, ctx, slot, &view, kind, None) } else { None };
        if over.is_some() && into == Target::Single {
            *steady_out = false;
        }
        let copied = matches!(into, Target::Slot(_)) && bundle_view_copies();
        let placed = match (fit, over) {
            (_, Some((bias, steady))) => Some((bias, steady, false)),
            (Fit::RawOver, None) => None,
            (Fit::Array, None) => array_view(&view, base_shape).map(|adapted| {
                let (steady, missed) = if copied {
                    self.bundle_view(list, ctx, slot, slot_key, &adapted, &view, kind)
                } else {
                    self.held_view(list, ctx, slot, &adapted, &view, kind)
                };
                (0, steady, missed)
            }),
            (_, None) => {
                let (steady, missed) = if copied {
                    self.bundle_view(list, ctx, slot, slot_key, &view, &view, kind)
                } else {
                    self.held_view(list, ctx, slot, &view, &view, kind)
                };
                let bias = if raw { u32::from(ctx.host.slot_shift(slot)) } else { 0 };
                Some((bias, steady, missed))
            }
        };
        let Some((bias, steady, missed)) = placed else {
            if into == Target::Single && self.singles.0 == ctx.heap_key {
                self.singles.1.push(slot);
            }
            return self.promoted_null(ctx, into, encoded_shape, kind, PromotedNull::Missed, steady_out, made);
        };
        if steady.is_none() || uav {
            *steady_out = false;
        }
        if into != Target::Single {
            self.promoted.bundle_reads.note(steady);
        }
        if missed {
            *steady_out = false;
            made.missed = true;
            if into == Target::Single {
                self.promoted.placeholder_slots.insert(slot_key, (slot, bias));
            }
            return Some((slot, bias));
        }
        if into == Target::Single {
            let binding = PromotedTableSlot { slot, bias, mip, steady, asked };
            self.promoted.table_srv_slot_cache.insert(slot_key, binding);
        }
        Some((slot, bias))
    }

    fn table_view_seen(
        &mut self,
        list: &HostList,
        ctx: ViewCtx,
        r: &crate::submission::descriptor::Record,
        encoded_shape: u8,
        kind: ResourceType,
        into: Target,
        raw: bool,
    ) -> Option<(u32, u32)> {
        if kind == ResourceType::Uav || encoded_shape & UAV_SHAPE != 0 {
            return None;
        }
        let slot_key = (ctx.heap_key, r.i, r.generation, encoded_shape);
        let now = self.asked_now(list);
        match into {
            Target::Single => {
                let cached = self.promoted.table_srv_slot_cache.get(&slot_key)?;
                if !cached.ready(now, |texture| still_ready(list, texture))
                    || !crate::submission::descriptor::stage::fallback_mip_current(cached.mip)
                    || !crate::submission::descriptor::entry_stands(r.i, r.generation)
                {
                    return None;
                }
                Some((cached.slot, cached.bias))
            }
            Target::Slot(slot) => {
                if raw || !bundle_view_copies() {
                    return None;
                }
                let views = &self.promoted.bundle_views;
                let found = views.made.get(&slot_key)?;
                let lapsed = !crate::submission::descriptor::stage::fallback_mip_current(found.mip)
                    || !stands(found.steady, found.asked, now, |texture| still_ready(list, texture));
                let (k, at) = heap_place(found.at);
                let heap = views.heaps.get(k)?;
                if lapsed || !crate::submission::descriptor::entry_stands(r.i, r.generation) {
                    return None;
                }
                let from = windows::Win32::Graphics::Direct3D12::D3D12_CPU_DESCRIPTOR_HANDLE {
                    ptr: heap.start + at as usize * heap.step,
                };
                ctx.host.copy_made(slot, from, found.shift, found.address);
                let steady = found.steady;
                self.promoted.bundle_reads.note(steady);
                Some((slot, 0))
            }
        }
    }

    fn held_view(
        &mut self,
        list: &HostList,
        ctx: ViewCtx,
        slot: u32,
        made_view: &View,
        view: &View,
        kind: ResourceType,
    ) -> (Option<Readiness>, bool) {
        use crate::submission::descriptor::host::Held;
        let made = ctx.host.make_held_once(slot, made_view, &self.held_ptrs);
        let missed = matches!(made, Held::Nothing) && !crate::submission::descriptor::stage::of_nothing(view);
        if let Held::Kept(resource) = made {
            self.hold(resource);
        }
        (readable(list, kind, view, None), missed)
    }

    #[allow(clippy::too_many_arguments)]
    fn bundle_view(
        &mut self,
        list: &HostList,
        ctx: ViewCtx,
        slot: u32,
        key: (usize, u32, u32, u8),
        made_view: &View,
        view: &View,
        kind: ResourceType,
    ) -> (Option<Readiness>, bool) {
        use crate::submission::descriptor::host::Held;
        let asked = self.asked_now(list);
        let mip = crate::submission::descriptor::stage::fallback_mip_stamp(view);
        let views = &mut self.promoted.bundle_views;
        if let Some(found) = views.made.get_mut(&key)
            && found.mip == mip
            && let Some(heap) = views.heaps.get(heap_place(found.at).0)
        {
            let from = windows::Win32::Graphics::Direct3D12::D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: heap.start + heap_place(found.at).1 as usize * heap.step,
            };
            ctx.host.copy_made(slot, from, found.shift, found.address);
            if kind == ResourceType::Uav
                || !stands(found.steady, found.asked, asked, |texture| still_ready(list, texture))
            {
                found.steady = readable(list, kind, view, None);
            }
            found.asked = asked;
            return (found.steady, false);
        }
        let Some((at, cpu)) = self.promoted.bundle_views.take() else {
            return self.held_view(list, ctx, slot, made_view, view, kind);
        };
        let (made, shift, address) = ctx.host.make_held_copied(slot, made_view, cpu, &self.held_ptrs);
        let missed = matches!(made, Held::Nothing) && !crate::submission::descriptor::stage::of_nothing(view);
        if let Held::Kept(resource) = made {
            self.hold(resource);
        }
        let steady = readable(list, kind, view, None);
        if !missed {
            self.promoted.bundle_views.made.insert(key, BundleView { at, shift, address, mip, steady, asked });
        }
        (steady, missed)
    }

    pub(super) fn raw_view_over(
        &mut self,
        list: &HostList,
        ctx: ViewCtx,
        slot: u32,
        view: &View,
        kind: ResourceType,
        staged: Option<&Taken>,
    ) -> Option<(u32, Option<Readiness>)> {
        let uav = kind == ResourceType::Uav;
        if !uav
            && !self.upload_blocks.is_empty()
            && let Some((address, len)) = crate::submission::descriptor::host::buffer_range(view)
            && len >= 4
            && address.is_multiple_of(4)
            && self.upload_blocks.iter().any(|b| b.start <= address && address - b.start < b.len)
            && let Some((buffer, offset, _, block_left)) = self.upload_view(list, address)
        {
            let bias = offset & 15;
            let avail = len.min(block_left);
            if avail >= 4 {
                self.raw_by_register(ctx.host, slot, &buffer, None, offset - bias, avail + bias);
                return Some((bias as u32, Some(Readiness::Read)));
            }
        }
        let found;
        let (shadow, address, len) = match staged.and_then(kept_copy) {
            Some(kept) => kept,
            None => {
                found = crate::submission::descriptor::host::buffer_copy(view)?;
                (&*found.0, found.1, found.2)
            }
        };
        if len < 4 || !address.is_multiple_of(4) || crate::memory::shadow::in_null_page(address) {
            return None;
        }
        let refresh_len = len.min(shadow.left(address));
        if refresh_len < 4 {
            return None;
        }
        let offset = shadow.offset(address);
        let bias = offset & 15;
        let steady = if uav {
            self.raw_uav_by_register(ctx.host, slot, &shadow.buffer, shadow.direct_lease(), offset - bias, refresh_len + bias);
            readable(list, kind, view, staged)
        } else {
            if shadow.only_held() {
                shadow.owned_use(list, address, refresh_len, Ask::sized(Who::TableSrv, refresh_len));
            } else {
                shadow.refresh(list, address, refresh_len, Ask::sized(Who::TableSrv, refresh_len));
            }
            self.raw_by_register(ctx.host, slot, &shadow.buffer, shadow.direct_lease(), offset - bias, refresh_len + bias);
            list.follows_a_read(shadow);
            let ready = if shadow.uploaded() { Readiness::Object } else { Readiness::Read };
            (!crate::host::middle::asks_each_time(shadow.is_filled_once())).then_some(ready)
        };
        Some((bias as u32, steady))
    }

    #[allow(clippy::too_many_arguments)]
    fn constants_shown(
        &mut self,
        list: &HostList,
        ctx: ViewCtx,
        into: Target,
        constants: (u64, u32),
        (encoded_shape, kind): (u8, ResourceType),
        steady_out: &mut bool,
        made: &mut Made,
    ) -> Option<(u32, u32)> {
        let (uav, shape) = (kind == ResourceType::Uav, encoded_shape & 0x3F);
        if shape == RAW_BUFFER && !uav {
            return self.constant_raw_view(list, ctx, into, constants, encoded_shape, steady_out, made);
        }
        note_shape_mismatch(uav, if uav { shape | UAV_SHAPE } else { encoded_shape & 0x7F }, 0);
        self.promoted_null(ctx, into, encoded_shape, kind, PromotedNull::Described, steady_out, made)
    }

    #[allow(clippy::too_many_arguments)]
    fn constant_raw_view(
        &mut self,
        list: &HostList,
        ctx: ViewCtx,
        into: Target,
        (address, size): (u64, u32),
        encoded_shape: u8,
        steady_out: &mut bool,
        made: &mut Made,
    ) -> Option<(u32, u32)> {
        let kind = ResourceType::Srv;
        if address == 0 || size == 0 || !address.is_multiple_of(4) {
            return self.promoted_null(ctx, into, encoded_shape, kind, PromotedNull::Described, steady_out, made);
        }
        *steady_out = false;
        made.snapshot = true;
        let len = u64::from(size);
        match self.constant_source(list, address, len) {
            ConstantSource::Copy(shadow) => {
                let Some((buffer, at)) = list.card_constants_at(&shadow, address, len) else {
                    return self.promoted_null(ctx, into, encoded_shape, kind, PromotedNull::Missed, steady_out, made);
                };
                let slot = match into {
                    Target::Slot(slot) => slot,
                    Target::Single => self.single_slot(ctx)?,
                };
                self.raw_by_register(ctx.host, slot, &buffer, None, at, len);
                Some((slot, 0))
            }
            ConstantSource::Missing => {
                self.promoted_null(ctx, into, encoded_shape, kind, PromotedNull::Missed, steady_out, made)
            }
            ConstantSource::Cpu => {
                self.prepare_cbv_cache(list.refresh_key(), list.indirect_epoch(), crate::submission::descriptor::stage::buffer_seq());
                let key = (ctx.heap_key, address, size);
                if into == Target::Single
                    && let Some(&slot) = self.promoted.const_raw_srv.get(&key)
                {
                    return Some((slot, 0));
                }
                let Some((buffer, offset, _, to)) = list.scratch_view(len) else {
                    return self.promoted_null(ctx, into, encoded_shape, kind, PromotedNull::Missed, steady_out, made);
                };
                let buffer = buffer.to_owned();
                list.defer_fill(to, address as *const u8, size as usize, crate::host::StepFrom::FillTable);
                let slot = match into {
                    Target::Slot(slot) => slot,
                    Target::Single => self.single_slot(ctx)?,
                };
                self.raw_by_register(ctx.host, slot, &buffer, None, offset, len);
                if into == Target::Single {
                    self.promoted.const_raw_srv.insert(key, slot);
                }
                Some((slot, 0))
            }
        }
    }

    pub(super) fn bundle_run(&mut self, ctx: ViewCtx, n: u32) -> Option<u32> {
        if n == 0 {
            return None;
        }
        let (heap, run) = &mut self.promoted.bundle_slots;
        if *heap == ctx.heap_key && run.len() >= n as usize {
            let first = run.start;
            run.start += n;
            return Some(first);
        }
        let batch = if n > BUNDLE_SLOTS_AT_ONCE / 2 { n } else { BUNDLE_SLOTS_AT_ONCE };
        let (first, taken) = ctx.host.dynamic_run(batch, n)?;
        self.dynamic.push(crate::submission::descriptor::DynamicRun::new(ctx.heap_key, ctx.host, first, taken));
        self.hold_bundle_tail(ctx.heap_key, first + n..first + taken);
        Some(first)
    }

    fn hold_bundle_tail(&mut self, heap_key: usize, fresh: std::ops::Range<u32>) {
        let (heap, kept) = &self.promoted.bundle_slots;
        let keep_old = keep_bundle_ranges()
            && (fresh.is_empty() || (*heap == heap_key && kept.len() > fresh.len()));
        let (heap, spare) = if keep_old {
            (heap_key, fresh)
        } else {
            std::mem::replace(&mut self.promoted.bundle_slots, (heap_key, fresh))
        };
        if self.singles.0 == heap && (keep_old || heap == heap_key) {
            self.singles.1.extend(spare.rev());
        }
    }

    #[inline]
    pub(super) fn asked_now(&self, list: &HostList) -> Asked {
        Asked { textures: list.texture_writes(), objects: self.seen.objects_emptied }
    }

    fn bundle_scope(&self, list: &HostList, heap_key: usize) -> (BundleScope, BundleProofs) {
        let (list_id, refresh_epoch) = list.refresh_key();
        let scope = BundleScope {
            list_id,
            heap_key,
            stage_seq: crate::submission::descriptor::stage::seq(),
            published: crate::submission::descriptor::stage::published(),
        };
        let proofs = BundleProofs {
            refresh_epoch,
            indirect_epoch: list.indirect_epoch(),
            texture_writes: list.texture_writes(),
            objects_emptied: self.seen.objects_emptied,
        };
        (scope, proofs)
    }

    fn read_bundle_records<'a>(
        &self,
        compute: bool,
        heap: &crate::submission::descriptor::Heap,
        bundle: Bundle<'_>,
        records: &'a mut [std::mem::MaybeUninit<[u32; 8]>; BUNDLE_RECORDS],
    ) -> Option<&'a [[u32; 8]]> {
        let records = records.get_mut(..bundle.entries.len())?;
        let roots = self.roots_ref(compute);
        for (record, &(_, _, slot, entry, _)) in records.iter_mut().zip(bundle.entries) {
            let &Root::Table(table) = roots.get(usize::from(slot))? else { return None };
            heap.index(table)?;
            let in_heap = u32::try_from(heap.end().saturating_sub(table) / 32).unwrap_or(u32::MAX);
            if entry >= in_heap {
                return None;
            }
            record.write(crate::submission::descriptor::read_record::<8>(table + u64::from(entry) * 32));
        }
        Some(unsafe { std::slice::from_raw_parts(records.as_ptr().cast(), records.len()) })
    }

    fn bundle_views_ready(&mut self, list: &HostList, records: &[[u32; 8]], kind: ResourceType) -> bool {
        let Promoted { bundle_reads, written, .. } = &mut self.promoted;
        bundle_reads.clear();
        let mut steady = true;
        for record in records {
            if let Some(view) = crate::submission::descriptor::recorded_view(record)
                && !matches!(view, View::Constant(..))
            {
                let ready = readable_again(written, list, kind, &view, (record[1], record[2]));
                bundle_reads.note(ready);
                steady &= ready.is_some();
            }
        }
        steady
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn promoted_bundle_slot(
        &mut self,
        list: &HostList,
        ctx: ViewCtx,
        compute: bool,
        bundle: Bundle<'_>,
        kind: ResourceType,
        shifts_out: &mut u32,
        steady_out: &mut bool,
    ) -> Option<u32> {
        let uav = kind == ResourceType::Uav;
        if !uav && let Some(first) = self.bundle_by_place(list, ctx, bundle, steady_out) {
            return Some(first);
        }
        let mut records = [const { std::mem::MaybeUninit::uninit() }; BUNDLE_RECORDS];
        let records =
            if bundle_record_cache_enabled() { self.read_bundle_records(compute, ctx.heap, bundle, &mut records) } else { None };
        let mut pending = None;
        if let Some(records) = records {
            let (scope, proofs) = self.bundle_scope(list, ctx.heap_key);
            let idx = BundleRecordCache::set(bundle.id, ctx.heap_key, records);
            self.promoted.bundle_records.sync(scope);
            match self.promoted.bundle_records.lookup(idx, bundle.id, records, proofs, |texture| still_ready(list, texture)) {
                Some(BundleHit::Whole(first, shifts)) if !uav => {
                    tablefill::add(N::BundlesKept, 1);
                    *shifts_out |= shifts;
                    return Some(first);
                }
                Some(BundleHit::Whole(first, shifts) | BundleHit::Views(first, shifts)) => {
                    tablefill::add(N::BundlesAsked, 1);
                    let ready = self.bundle_views_ready(list, records, kind);
                    if !ready || uav {
                        *steady_out = false;
                    }
                    let Promoted { bundle_records, bundle_reads, .. } = &mut self.promoted;
                    bundle_records.renew(idx, proofs, ready && !uav, bundle_reads);
                    *shifts_out |= shifts;
                    return Some(first);
                }
                None => pending = Some(MadeBundle { scope, idx, proofs, records }),
            }
        }
        self.promoted.bundle_reads.clear();
        let count = u32::from(bundle.count);
        let first = self.bundle_run(ctx, count)?;
        let staged = records.zip(stage::null_source(uav).filter(|_| ctx.staged_here));
        if let Some((_, null)) = staged {
            self.promoted.run.begin(count as usize, Place::copy(null, 0, 0));
        }
        let mut filled = [0u64; 4];
        let mut shifts = 0;
        let mut made = Made::default();
        let mut steady = true;
        let mut counts = [0u64; 3];
        for (k, &(at, shift_idx, table_slot, entry, shape)) in bundle.entries.iter().enumerate() {
            if u32::from(at) >= count {
                return None;
            }
            let slot = first + u32::from(at);
            let shown = staged.and_then(|(records, _)| self.bundle_entry(list, ctx, &records[k], (shape, kind), slot));
            let bias = match shown {
                Some(entry) => {
                    counts[usize::from(entry.place.is_none())] += 1;
                    self.promoted.run.set(usize::from(at), entry.place);
                    steady &= entry.steady.is_some() && !uav;
                    self.promoted.bundle_reads.note(entry.steady);
                    entry.bias
                }
                None => {
                    counts[2] += 1;
                    if staged.is_some() {
                        self.promoted.run.set(usize::from(at), None);
                    }
                    let into = Target::Slot(slot);
                    self.table_view(list, ctx, compute, (table_slot, entry, shape), kind, into, &mut steady, &mut made)?.1
                }
            };
            filled[usize::from(at) / 64] |= 1 << (at % 64);
            shifts |= shift_bits(shift_idx, bias);
        }
        tablefill::add(N::Bundles, 1);
        for (n, by) in [N::BundleStaged, N::BundleRaw, N::BundleMade].into_iter().zip(counts) {
            tablefill::add(n, by);
        }
        if let Some(records) = records {
            let since = pending.as_ref().map_or([0; census::again::PROOFS], MadeBundle::since);
            census::again::bundle(bundle, records, list.id(), since);
        }
        if staged.is_some() {
            ctx.host.copy_run(first, &mut self.promoted.run);
        } else {
            for k in 0..count {
                if filled[k as usize / 64] & 1 << (k % 64) == 0 {
                    if uav {
                        ctx.host.null_uav_of_shape(first + k, 2);
                    } else {
                        ctx.host.null_srv_of_shape(first + k, 2);
                    }
                }
            }
        }
        *shifts_out |= shifts;
        if !steady || uav {
            *steady_out = false;
        }
        if let Some(MadeBundle { scope, idx, proofs, records }) = pending
            && !made.missed
            && let (scope_now, proofs_now) = self.bundle_scope(list, ctx.heap_key)
            && (scope_now, BundleProofs { texture_writes: proofs.texture_writes, ..proofs_now }) == (scope, proofs)
        {
            let Promoted { bundle_records, bundle_reads, .. } = &mut self.promoted;
            let shown = (records, &*bundle_reads);
            bundle_records.insert(idx, bundle.id, shown, (first, shifts), proofs, steady && !uav, made.snapshot);
        }
        Some(first)
    }

    pub(super) fn promoted_sampler_table_gpu(&self, compute: bool, table_slot: u8, first: u32, count: u8) -> Option<u64> {
        let table = match self.roots_ref(compute).get(usize::from(table_slot)) {
            Some(&Root::Table(table)) => Some(table),
            _ => None,
        };
        let of_table = table.and_then(|table| {
            let heap = self.heap_of(table)?;
            heap.samplers().then_some(())?;
            Some((heap.host()?, heap.index(table)?))
        });
        let (host, index) = match of_table {
            Some((host, index)) => (host, index.saturating_add(first)),
            None => {
                let bound = self.heaps[1];
                if bound == 0 {
                    return None;
                }
                let heap = crate::submission::descriptor::heap(bound as This);
                if !heap.samplers() {
                    return None;
                }
                (heap.host()?, first)
            }
        };
        let last = host.count().saturating_sub(u32::from(count));
        Some(host.gpu_handle(index.min(last)).ptr)
    }
}
