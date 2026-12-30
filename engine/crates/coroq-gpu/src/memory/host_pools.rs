// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

mod placed_guard;
mod told;
pub(crate) use told::{Living, tell_again};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Pool {
    Streamed = 0,
    Textures,
    Copies,
    FedHeap,
    Geometry,
    RayTracing,
    Bind,
    FrameGen,
    Sharpen,
    Upload,
    ReadBack,
    Diagnostics,
    AliasPool,
}

pub(crate) const POOLS: [Pool; 13] = [
    Pool::Streamed,
    Pool::Textures,
    Pool::Copies,
    Pool::FedHeap,
    Pool::Geometry,
    Pool::RayTracing,
    Pool::Bind,
    Pool::FrameGen,
    Pool::Sharpen,
    Pool::Upload,
    Pool::ReadBack,
    Pool::Diagnostics,
    Pool::AliasPool,
];
const N: usize = POOLS.len();

impl Pool {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Pool::Streamed => "streamed textures",
            Pool::Textures => "texture objects",
            Pool::Copies => "title memory copies",
            Pool::FedHeap => "fed graphics heap",
            Pool::Geometry => "geometry pieces",
            Pool::RayTracing => "ray tracing",
            Pool::Bind => "bind scratch, tables",
            Pool::FrameGen => "frame generation",
            Pool::Sharpen => "sharpening",
            Pool::Upload => "upload, staging",
            Pool::ReadBack => "read-backs",
            Pool::Diagnostics => "diagnostics",
            Pool::AliasPool => "alias pool, shared",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Place {
    Card = 0,
    Pc = 1,
}

pub(crate) fn place_of(heap: &D3D12_HEAP_PROPERTIES) -> Place {
    match heap.Type {
        D3D12_HEAP_TYPE_DEFAULT | D3D12_HEAP_TYPE_GPU_UPLOAD => Place::Card,
        D3D12_HEAP_TYPE_CUSTOM if heap.MemoryPoolPreference == D3D12_MEMORY_POOL_L1 => Place::Card,
        _ => Place::Pc,
    }
}

static BYTES: [[AtomicU64; 2]; N] = [const { [const { AtomicU64::new(0) }; 2] }; N];
static HEAPS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static IN_HEAPS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static UNTAGGED: AtomicU64 = AtomicU64::new(0);
static GPU_UPLOAD: AtomicU64 = AtomicU64::new(0);

fn add(pool: Pool, place: Place, bytes: u64) {
    BYTES[pool as usize][place as usize].fetch_add(bytes, Ordering::Relaxed);
}

fn sub(pool: usize, place: usize, bytes: u64) {
    BYTES[pool][place].fetch_sub(bytes, Ordering::Relaxed);
}

pub(crate) fn committed(pool: Pool, heap: &D3D12_HEAP_PROPERTIES, resource: &ID3D12Resource) {
    committed_as(pool, heap, resource, matches!(heap.Type, D3D12_HEAP_TYPE_UPLOAD | D3D12_HEAP_TYPE_GPU_UPLOAD));
}

pub(crate) fn committed_upload(pool: Pool, heap: &D3D12_HEAP_PROPERTIES, resource: &ID3D12Resource) {
    committed_as(pool, heap, resource, true);
}

fn committed_as(pool: Pool, heap: &D3D12_HEAP_PROPERTIES, resource: &ID3D12Resource, upload: bool) {
    let desc = unsafe { resource.GetDesc() };
    let bytes = if desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
        crate::memory::heaps::committed_bytes(&desc)
    } else {
        let Some(host) = crate::host::host() else { return };
        unsafe { host.device.GetResourceAllocationInfo(0, &[desc]).SizeInBytes }
    };
    let place = place_of(heap);
    tag(resource, pool, place, bytes, upload, heap.Type == D3D12_HEAP_TYPE_GPU_UPLOAD);
    let ordinary = pool == Pool::Textures && desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER
        && (desc.Flags & (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL)).0 == 0;
    prioritize_as(resource, place, Some(pool), ordinary);
}

pub(crate) fn placed_in_pc(pool: Pool, resource: &ID3D12Resource, bytes: u64) {
    tag(resource, pool, Place::Pc, bytes, false, false);
}

pub(crate) fn heap(pool: Pool, made: &ID3D12Heap) {
    heap_at(pool, made, place_of(&unsafe { made.GetDesc() }.Properties));
}

pub(crate) fn heap_at(pool: Pool, heap: &ID3D12Heap, place: Place) {
    let desc = unsafe { heap.GetDesc() };
    let card_upload = desc.Properties.Type == D3D12_HEAP_TYPE_GPU_UPLOAD;
    tag(heap, pool, place, desc.SizeInBytes, false, card_upload);
    prioritize_as(heap, place, Some(pool), false);
}

pub(crate) fn heap_of_pieces(place: Place, bytes: u64) {
    HEAPS[place as usize].fetch_add(bytes, Ordering::Relaxed);
}

pub(crate) fn heap_of_pieces_gone(place: Place, bytes: u64) {
    HEAPS[place as usize].fetch_sub(bytes, Ordering::Relaxed);
}

pub(crate) fn gpu_upload(bytes: u64, made: bool) {
    if made {
        GPU_UPLOAD.fetch_add(bytes, Ordering::Relaxed);
    } else {
        GPU_UPLOAD.fetch_sub(bytes, Ordering::Relaxed);
    }
}

pub(crate) fn piece(pool: Pool, place: Place, bytes: u64) {
    add(pool, place, bytes);
    IN_HEAPS[place as usize].fetch_add(bytes, Ordering::Relaxed);
}

pub(crate) fn piece_back(pool: Pool, place: Place, bytes: u64) {
    sub(pool as usize, place as usize, bytes);
    IN_HEAPS[place as usize].fetch_sub(bytes, Ordering::Relaxed);
}

fn tag(
    object: &ID3D12Object,
    pool: Pool,
    place: Place,
    bytes: u64,
    upload: bool,
    card_upload: bool,
) {
    let upload = upload && crate::memory::heaps::tracking();
    let tag = Box::into_raw(Box::new(Tag {
        methods: &METHODS,
        refs: AtomicU32::new(1),
        pool,
        place,
        bytes,
        upload,
        card_upload,
    }));
    let unknown = unsafe { IUnknown::from_raw(tag.cast()) };
    add(pool, place, bytes);
    if card_upload {
        GPU_UPLOAD.fetch_add(bytes, Ordering::Relaxed);
    }
    if upload {
        crate::memory::heaps::dedicated(bytes);
    }
    if let Err(e) = unsafe { object.SetPrivateDataInterface(&KEY, &unknown) } {
        if UNTAGGED.fetch_add(1, Ordering::Relaxed) == 0 {
            tracing::warn!(error = %e, pool = pool.name(), bytes, "memory account: a host object takes no private data and is not counted (said once; counted)");
        }
    }
}

static PRIORITY: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn prioritize(object: &impl Interface, place: Place) {
    prioritize_as(object, place, None, false);
}

pub(crate) fn prioritize_structures(heap: &ID3D12Heap, place: Place) {
    let pool = crate::memory::card_budget::rays_after_buffers().then_some(Pool::RayTracing);
    prioritize_as(heap, place, pool, false);
}

pub(crate) fn small_priorities() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    if !crate::memory::ballast::small_card() {
        return false;
    }
    *ON.get_or_init(|| {
        crate::memory::hybrid::residency_priority()
            && !std::env::var("COROQ_SMALL_CARD_PRIORITY").is_ok_and(|s| s.trim() == "0")
    })
}

fn at_level(level: crate::memory::card_budget::Level) -> D3D12_RESIDENCY_PRIORITY {
    D3D12_RESIDENCY_PRIORITY(level.priority() as i32)
}

pub(crate) fn shown() -> D3D12_RESIDENCY_PRIORITY {
    use crate::memory::card_budget::{Kind, level_of};
    at_level(level_of(Kind::StreamedLive, true))
}

pub(crate) fn top() -> D3D12_RESIDENCY_PRIORITY {
    at_level(crate::memory::card_budget::Level::Top)
}

fn set_apart(pool: Option<Pool>, ordinary: bool, small: bool, rays_after: bool) -> Option<D3D12_RESIDENCY_PRIORITY> {
    match pool {
        Some(Pool::RayTracing) if rays_after => Some(top()),
        _ if !small => None,
        Some(Pool::Streamed) => Some(shown()),
        Some(Pool::Textures) if ordinary => Some(shown()),
        None if rays_after => None,
        None | Some(Pool::FedHeap) => Some(top()),
        _ => None,
    }
}

#[cfg(test)]
#[test]
fn smallcard_priorities_keep_card_heaps_above_textures() {
    assert_eq!(set_apart(None, false, true, false), Some(top()));
    assert_eq!(set_apart(Some(Pool::RayTracing), false, true, false), None);
    for rays_after in [false, true] {
        assert_eq!(set_apart(Some(Pool::FedHeap), false, true, rays_after), Some(top()));
        assert_eq!(set_apart(Some(Pool::Textures), true, true, rays_after), Some(shown()));
        assert_eq!(set_apart(Some(Pool::Streamed), false, true, rays_after), Some(shown()));
        for pool in [Pool::Textures, Pool::FrameGen, Pool::AliasPool] {
            assert_eq!(set_apart(Some(pool), false, true, rays_after), None);
        }
    }
}

#[cfg(test)]
fn given(pool: Option<Pool>, ordinary: bool, small: bool, rays_after: bool) -> u32 {
    use crate::memory::card_budget::{Kind, level_of};
    set_apart(pool, ordinary, small, rays_after)
        .map_or_else(|| level_of(Kind::Pool(pool), true).priority(), |p| p.0 as u32)
}

#[cfg(test)]
pub(crate) fn under_seven_gigabytes(pool: Option<Pool>, ordinary: bool) -> u32 {
    given(pool, ordinary, true, true)
}

#[cfg(test)]
#[test]
fn every_card_gives_up_what_the_pc_can_hold_before_what_it_cannot() {
    use crate::memory::card_budget::{Kind, Level, level_of};
    let [cold, kept] = [Kind::ColdCopy, Kind::StreamedCold].map(|kind| level_of(kind, true).priority());
    let high = top().0 as u32;
    for small in [true, false] {
        let given = |pool, ordinary| given(pool, ordinary, small, true);
        let streamed = given(Some(Pool::Streamed), false);
        let unnamed = D3D12_RESIDENCY_PRIORITY_NORMAL.0 as u32;
        assert!(cold < kept && kept < streamed, "small {small}");
        assert!(streamed < unnamed, "what the driver keeps on the card leaves after the textures, small {small}");
        assert!(unnamed < Level::Middle.priority() && Level::Middle.priority() < high);
        for pool in [None, Some(Pool::Copies), Some(Pool::Geometry), Some(Pool::Bind)] {
            assert_eq!(given(pool, false), Level::Middle.priority(), "small {small}, {pool:?}");
        }
        for pool in [Pool::RayTracing, Pool::Textures, Pool::AliasPool, Pool::FrameGen] {
            assert_eq!(given(Some(pool), false), high, "small {small}, {pool:?}");
        }
    }
    assert_eq!(given(Some(Pool::Textures), true, true, true), given(Some(Pool::Streamed), false, true, true));
    assert_eq!(given(Some(Pool::FedHeap), false, true, true), high);
}

#[cfg(test)]
#[test]
fn without_the_switch_the_structures_leave_as_readily_as_the_buffers() {
    use crate::memory::card_budget::Level;
    let middle = Level::Middle.priority();
    assert_eq!(given(Some(Pool::RayTracing), false, false, false), middle);
    assert_eq!(given(None, false, false, false), middle);
    assert_eq!(given(Some(Pool::RayTracing), false, true, false), middle);
    assert_eq!(given(None, false, true, false), top().0 as u32);
}

fn priority_of(pool: Option<Pool>, ordinary: bool) -> D3D12_RESIDENCY_PRIORITY {
    use crate::memory::card_budget::{
        Kind, LEVEL_MIDDLE, LEVEL_TOP, Level, add, level_of, levels_on, rays_after_buffers, tiers_on,
    };
    if let Some(priority) = set_apart(pool, ordinary, small_priorities(), rays_after_buffers()) {
        return priority;
    }
    if !levels_on() {
        return D3D12_RESIDENCY_PRIORITY_HIGH;
    }
    let level = level_of(Kind::Pool(pool), tiers_on());
    match level {
        Level::Top => add(LEVEL_TOP, 1),
        Level::Middle => add(LEVEL_MIDDLE, 1),
        _ => {}
    }
    at_level(level)
}

fn prioritize_as(object: &impl Interface, place: Place, pool: Option<Pool>, ordinary: bool) {
    if place != Place::Card || !crate::memory::hybrid::residency_priority() {
        return;
    }
    let (Some(device), Ok(pageable)) = (device1(), object.cast::<ID3D12Pageable>()) else {
        PRIORITY[1].fetch_add(1, Ordering::Relaxed);
        return;
    };
    let objects = [Some(pageable)];
    let priorities = [priority_of(pool, ordinary)];
    let outcome = placed_guard::set(device, &objects, &priorities);
    match outcome.result {
        None => {}
        Some(Ok(())) => {
            if PRIORITY[0].fetch_add(1, Ordering::Relaxed) == 0 {
                tracing::info!(
                    "residency priority: the layer's memory on the card is kept resident ahead of the streamed textures \
                     (COROQ_RESIDENCY_PRIORITY)"
                );
            }
        }
        Some(Err(e)) => {
            if PRIORITY[1].fetch_add(1, Ordering::Relaxed) == 0 {
                tracing::warn!(error = %e, "residency priority: the system refused a priority (said once; counted)");
            }
        }
    }
}

static LOWERED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn cold_tier() -> D3D12_RESIDENCY_PRIORITY {
    let level = if crate::memory::card_budget::pressure::on() {
        crate::memory::card_budget::level_of(crate::memory::card_budget::Kind::ColdCopy, false)
    } else {
        crate::memory::card_budget::Level::Normal
    };
    at_level(level)
}

pub(crate) fn cold_priority(object: &impl Interface, high: bool) -> bool {
    let Ok(pageable) = object.cast::<ID3D12Pageable>() else {
        return false;
    };
    cold_priorities_of(&[Some(pageable)], high)
}

pub(crate) fn cold_priorities_of(objects: &[Option<ID3D12Pageable>], high: bool) -> bool {
    if objects.is_empty() || !crate::memory::hybrid::residency_priority() {
        return false;
    }
    let Some(device) = device1() else {
        return false;
    };
    let warm = if crate::memory::card_budget::levels_on() {
        at_level(crate::memory::card_budget::Level::Middle)
    } else {
        D3D12_RESIDENCY_PRIORITY_HIGH
    };
    let priorities = vec![if high { warm } else { cold_tier() }; objects.len()];
    let outcome = placed_guard::set(device, objects, &priorities);
    let took = outcome.took();
    if took {
        LOWERED[usize::from(high)].fetch_add(outcome.kept as u64, Ordering::Relaxed);
    }
    took
}

pub(crate) fn set_level(objects: &[Option<ID3D12Pageable>], level: crate::memory::card_budget::Level) -> bool {
    if objects.is_empty() || !crate::memory::hybrid::residency_priority() {
        return false;
    }
    let Some(device) = device1() else {
        return false;
    };
    let priorities = vec![at_level(level); objects.len()];
    placed_guard::set(device, objects, &priorities).took()
}

#[cfg(test)]
pub(crate) fn told_for_test(object: &impl Interface) -> Option<u32> {
    told::last(&object.cast().ok()?).map(|priority| priority.0 as u32)
}

pub(crate) fn cold_priorities() -> [u64; 2] {
    std::array::from_fn(|i| LOWERED[i].load(Ordering::Relaxed))
}

pub(crate) fn device1() -> Option<&'static ID3D12Device1> {
    static DEVICE1: OnceLock<Option<ID3D12Device1>> = OnceLock::new();
    if let Some(device) = DEVICE1.get() {
        return device.as_ref();
    }
    let host = crate::host::host()?;
    DEVICE1.get_or_init(|| host.device.cast::<ID3D12Device1>().ok()).as_ref()
}

pub(crate) fn log_priorities() {
    tracing::info!(
        "residency priorities: high priority given to {} objects on the card since the start ({} refused, {} placed buffers kept out)",
        PRIORITY[0].load(Ordering::Relaxed),
        PRIORITY[1].load(Ordering::Relaxed),
        placed_guard::removed()
    );
}

fn priority_text() -> String {
    if !crate::memory::hybrid::residency_priority() {
        return String::new();
    }
    format!(
        "; high residency priority given to {} objects on the card ({} refused)",
        PRIORITY[0].load(Ordering::Relaxed),
        PRIORITY[1].load(Ordering::Relaxed)
    )
}

#[repr(C)]
struct Tag {
    methods: &'static Methods,
    refs: AtomicU32,
    pool: Pool,
    place: Place,
    bytes: u64,
    upload: bool,
    card_upload: bool,
}

#[repr(C)]
struct Methods {
    query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

static METHODS: Methods = Methods { query: Tag::query, add_ref: Tag::add_ref, release: Tag::release };

const KEY: GUID = GUID::from_u128(0x2b7e_41c9_d305_4a86_b1f2_6c0e_93a5_d71b);

impl Tag {
    unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        if out.is_null() {
            return windows::Win32::Foundation::E_POINTER;
        }
        unsafe {
            if !iid.is_null() && *iid == IUnknown::IID {
                Tag::add_ref(this);
                *out = this;
                return windows::Win32::Foundation::S_OK;
            }
            *out = std::ptr::null_mut();
        }
        windows::Win32::Foundation::E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        unsafe { &*this.cast::<Tag>() }.refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let left = unsafe { &*this.cast::<Tag>() }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            let tag = unsafe { Box::from_raw(this.cast::<Tag>()) };
            sub(tag.pool as usize, tag.place as usize, tag.bytes);
            if tag.upload {
                crate::memory::heaps::dedicated_back(tag.bytes);
            }
            if tag.card_upload {
                GPU_UPLOAD.fetch_sub(tag.bytes, Ordering::Relaxed);
            }
        }
        left
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
enum Outside {
    DescriptorHeaps = 0,
    QueryHeaps,
}

const OUTSIDE: [Outside; 2] = [Outside::DescriptorHeaps, Outside::QueryHeaps];

impl Outside {
    fn name(self) -> &'static str {
        match self {
            Outside::DescriptorHeaps => "descriptor heaps the shaders see",
            Outside::QueryHeaps => "query heaps",
        }
    }
}

static OUTSIDE_COUNTS: [[AtomicU64; 2]; 2] = [const { [const { AtomicU64::new(0) }; 2] }; 2];

const OUTSIDE_KEY: GUID = GUID::from_u128(0x6f3c_9a17_e2d4_4b08_8c51_a7e0_3d92_b46f);

#[repr(C)]
struct OutsideTag {
    methods: &'static Methods,
    refs: AtomicU32,
    kind: Outside,
    bytes: u64,
}

static OUTSIDE_METHODS: Methods =
    Methods { query: OutsideTag::query, add_ref: OutsideTag::add_ref, release: OutsideTag::release };

impl OutsideTag {
    unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        if out.is_null() {
            return windows::Win32::Foundation::E_POINTER;
        }
        unsafe {
            if !iid.is_null() && *iid == IUnknown::IID {
                OutsideTag::add_ref(this);
                *out = this;
                return windows::Win32::Foundation::S_OK;
            }
            *out = std::ptr::null_mut();
        }
        windows::Win32::Foundation::E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        unsafe { &*this.cast::<OutsideTag>() }.refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let left = unsafe { &*this.cast::<OutsideTag>() }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            let tag = unsafe { Box::from_raw(this.cast::<OutsideTag>()) };
            let counts = &OUTSIDE_COUNTS[tag.kind as usize];
            counts[0].fetch_sub(tag.bytes, Ordering::Relaxed);
            counts[1].fetch_sub(1, Ordering::Relaxed);
        }
        left
    }
}

fn tag_outside(object: &ID3D12Object, kind: Outside, bytes: u64) {
    let tag = Box::into_raw(Box::new(OutsideTag { methods: &OUTSIDE_METHODS, refs: AtomicU32::new(1), kind, bytes }));
    let unknown = unsafe { IUnknown::from_raw(tag.cast()) };
    let counts = &OUTSIDE_COUNTS[kind as usize];
    counts[0].fetch_add(bytes, Ordering::Relaxed);
    counts[1].fetch_add(1, Ordering::Relaxed);
    if let Err(e) = unsafe { object.SetPrivateDataInterface(&OUTSIDE_KEY, &unknown) }
        && UNTAGGED.fetch_add(1, Ordering::Relaxed) == 0
    {
        tracing::warn!(error = %e, kind = kind.name(), bytes, "memory account: a host object takes no private data and is not counted (said once; counted)");
    }
}

pub(crate) fn descriptor_heap(device: &ID3D12Device, heap: &ID3D12DescriptorHeap) {
    let desc = unsafe { heap.GetDesc() };
    if (desc.Flags & D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE).0 != 0 {
        let step = unsafe { device.GetDescriptorHandleIncrementSize(desc.Type) };
        tag_outside(heap, Outside::DescriptorHeaps, u64::from(desc.NumDescriptors) * u64::from(step));
    }
}

pub(crate) fn query_heap(heap: &ID3D12QueryHeap, count: u32) {
    tag_outside(heap, Outside::QueryHeaps, u64::from(count) * 8);
}

fn outside_now(kind: Outside) -> [u64; 2] {
    let counts = &OUTSIDE_COUNTS[kind as usize];
    [counts[0].load(Ordering::Relaxed), counts[1].load(Ordering::Relaxed)]
}

fn outside_text() -> String {
    let parts: Vec<String> = OUTSIDE
        .iter()
        .filter_map(|&kind| {
            let [bytes, objects] = outside_now(kind);
            let size = if bytes >= 1 << 20 { format!("{} MB", bytes >> 20) } else { format!("{} KB", bytes >> 10) };
            (objects > 0).then(|| format!("{} {size} in {objects}", kind.name()))
        })
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!(" (of it, by their capacity: {})", parts.join(", "))
    }
}

pub(crate) struct Account {
    pub(crate) pools: [[u64; 2]; N],
    pub(crate) free: [u64; 2],
    pub(crate) streamed_free: u64,
    pub(crate) gpu_upload: u64,
}

impl Account {
    pub(crate) fn total(&self, place: Place) -> u64 {
        self.pools.iter().map(|p| p[place as usize]).sum::<u64>() + self.free[place as usize]
    }

    pub(crate) fn largest(&self, place: Place) -> Vec<(Pool, u64)> {
        let mut pools: Vec<(Pool, u64)> =
            POOLS.iter().map(|&p| (p, self.pools[p as usize][place as usize])).filter(|&(_, b)| b > 0).collect();
        pools.sort_by_key(|&(_, b)| std::cmp::Reverse(b));
        pools
    }
}

pub(crate) fn streamed_in_pc() -> u64 {
    BYTES[Pool::Streamed as usize][Place::Pc as usize].load(Ordering::Relaxed)
}

pub(crate) fn geometry_in_pc() -> u64 {
    BYTES[Pool::Geometry as usize][Place::Pc as usize].load(Ordering::Relaxed)
}

pub(crate) fn geometry_on_card() -> u64 {
    BYTES[Pool::Geometry as usize][Place::Card as usize].load(Ordering::Relaxed)
}

pub(crate) fn now() -> Account {
    let mut pools = [[0u64; 2]; N];
    for (p, bytes) in pools.iter_mut().zip(&BYTES) {
        *p = [0, 1].map(|i| bytes[i].load(Ordering::Relaxed));
    }
    let free_of = |i: usize| HEAPS[i].load(Ordering::Relaxed).saturating_sub(IN_HEAPS[i].load(Ordering::Relaxed));
    let mut free = [free_of(0), free_of(1)];
    let [heaps, taken] = crate::textures::heap::bytes().unwrap_or_default();
    let streamed_free = heaps.saturating_sub(taken);
    pools[Pool::Streamed as usize][Place::Card as usize] += taken;
    free[Place::Card as usize] += streamed_free;
    let [_, held, _, taken] = crate::textures::heap::pc::held();
    free[Place::Pc as usize] += held.saturating_sub(taken);
    let gpu_upload = GPU_UPLOAD.load(Ordering::Relaxed);
    Account { pools, free, streamed_free, gpu_upload }
}

static TITLE_WC_HEAP: AtomicU64 = AtomicU64::new(0);

pub fn title_wc_heap(allocator: usize) {
    TITLE_WC_HEAP.store(allocator as u64, Ordering::Relaxed);
}

fn title_wc_heap_use() -> Option<[u64; 3]> {
    let allocator = TITLE_WC_HEAP.load(Ordering::Relaxed) as usize;
    if allocator == 0 {
        return None;
    }
    Some([88, 48, 128].map(|at| unsafe { ((allocator + at) as *const u64).read_volatile() }))
}

static START: OnceLock<Instant> = OnceLock::new();
static OVER: AtomicBool = AtomicBool::new(false);

pub(crate) fn second() {
    crate::memory::census::start();
    START.get_or_init(Instant::now);
    crate::memory::hybrid::start();
    let groups = crate::host::host().and_then(|h| h.video_memory_groups());
    let over = groups.is_some_and(|[own, _]| own[1] > own[0])
        || crate::memory::card_budget::figures().is_some_and(|f| f.used > f.budget);
    if !over || OVER.swap(true, Ordering::Relaxed) {
        return;
    }
    if crate::memory::census::on() {
        tracing::info!("memory pools: {}", text(groups, true));
    } else {
        tracing::info!("{}", text(groups, true));
    }
}

fn unnamed(own: [u64; 4], named: u64) -> i64 {
    own[1] as i64 - named as i64 - crate::memory::ballast::bytes() as i64
}

pub(crate) fn unnamed_on_card() -> Option<i64> {
    let [own, _] = crate::host::made()?.video_memory_groups()?;
    Some(unnamed(own, now().total(Place::Card)))
}

pub(crate) fn census_text() -> String {
    text(crate::host::host().and_then(|h| h.video_memory_groups()), false)
}

fn text(groups: Option<[[u64; 4]; 2]>, passed: bool) -> String {
    let mb = |b: u64| b >> 20;
    let a = now();
    let kept = crate::textures::mips::kept_bytes();
    let list = |place: Place| {
        a.largest(place)
            .iter()
            .map(|&(p, b)| {
                if p == Pool::Streamed {
                    format!("{} {} (kept mip textures {})", p.name(), mb(b), mb(kept))
                } else {
                    format!("{} {}", p.name(), mb(b))
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let card = a.total(Place::Card);
    let ballast = crate::memory::ballast::bytes();
    let system = groups.map_or_else(
        || "the system reports no figures".to_owned(),
        |[own, shared]| {
            format!(
                "the system's count: the card's own memory in use {} of a budget of {}, the PC's shared with the card in \
                 use {} of {}; on the card and in no pool (the runtime's and the driver's, DLSS's, the swap chain, \
                 pipelines, descriptor heaps): {}{}{}",
                mb(own[1]),
                mb(own[0]),
                mb(shared[1]),
                mb(shared[0]),
                unnamed(own, card) / (1 << 20),
                outside_text(),
                if ballast > 0 { format!("; the test ballast on the card {} (left out of the line)", mb(ballast)) } else { String::new() }
            )
        },
    );
    format!(
        "the layer's memory on the host device, MB{}: on the card {}: {}; free in the layer's \
         heaps there {} (of it in the streamed textures' heaps {}){}; in the PC's memory {}: {}; \
         free in the layer's heaps there {}{}; {}{}{}{}",
        if passed { ", as the card's use passes its budget" } else { "" },
        mb(card),
        list(Place::Card),
        mb(a.free[0]),
        mb(a.streamed_free),
        if a.gpu_upload > 0 {
            let upload = mb(a.gpu_upload);
            let [pressed, pressed_bytes, failed, failed_bytes] = crate::host::gpu_upload::fell_back_counts();
            let fell_back = if pressed + failed > 0 {
                format!(
                    ", made in the PC's memory instead since the start: {pressed} past the budget ({}), {failed} \
                     after a failed creation ({})",
                    mb(pressed_bytes),
                    mb(failed_bytes)
                )
            } else {
                String::new()
            };
            format!("; the layer's upload memory there {upload} (COROQ_GPU_UPLOAD_HEAPS{fell_back})")
        } else {
            String::new()
        },
        mb(a.total(Place::Pc)),
        list(Place::Pc),
        mb(a.free[1]),
        match crate::textures::heap::pc::held() {
            [0, ..] => String::new(),
            [heaps, held, textures, taken] => format!(
                " (of it in the streamed textures' heaps {}, {heaps} heaps of {} MB in all with {textures} textures)",
                mb(held.saturating_sub(taken)),
                mb(held)
            ),
        },
        system,
        match title_wc_heap_use() {
            Some([used, size, largest]) if size > 0 => format!(
                "; the title's write-combined heap: {} of {} handed out, its largest allocation {}{}",
                mb(used),
                mb(size),
                mb(largest),
                match crate::memory::wc_heap::commit_on_use::figures() {
                    Some(([now, most, outside, refused], [commits, commit_ms, decommits, decommit_ms])) => {
                        let [deferred, touches, touched, kernel] =
                            crate::memory::wc_heap::commit_on_use::touch_figures();
                        format!(
                            ", the pages of its live allocations {} (at most {}), {outside} pages committed for an \
                             access outside an allocation, {refused} commits refused, {commits:.1} commits \
                             ({commit_ms:.3} ms) and {decommits:.1} decommits ({decommit_ms:.3} ms) a frame; \
                             committed at the first touch (COROQ_WC_COMMIT_ON_TOUCH): {deferred} allocations \
                             handed out uncommitted, {touches} touches committing {} MB, {} MB ahead of the \
                             kernel's writes",
                            mb(now),
                            mb(most),
                            mb(touched),
                            mb(kernel)
                        )
                    }
                    None => ", committed whole".to_owned(),
                }
            ),
            _ => String::new(),
        },
        match UNTAGGED.load(Ordering::Relaxed) {
            0 => String::new(),
            n => format!("; {n} objects not counted (they took no private data)"),
        } + &priority_text()
            + &crate::memory::card_budget::trim::text()
            + &crate::textures::resource::placed_memory_text(),
        crate::memory::card_budget::line(&a, kept)
    )
}
