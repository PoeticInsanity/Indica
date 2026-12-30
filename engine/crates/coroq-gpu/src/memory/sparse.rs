// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::{GUID, Interface};

use crate::host::queue_trail::{self, Mapping};

pub(crate) mod by_use;
pub(crate) mod gives_way;
pub(crate) mod to_card;

const TILE: u64 = D3D12_TILED_RESOURCE_TILE_SIZE_IN_BYTES as u64;

const RESERVED_KEY: GUID = GUID::from_u128(0x2f6b_91d4_c07e_4a53_b8e6_147a_d25c_903f);

pub(crate) fn reserved_buffer(
    device: &ID3D12Device,
    desc: &D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> windows::core::Result<ID3D12Resource> {
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateReservedResource(desc, state, None, &mut made)? };
    let made = made.ok_or_else(windows::core::Error::empty)?;
    let yes = 1u32;
    let _ = unsafe { made.SetPrivateData(&RESERVED_KEY, size_of_val(&yes) as u32, Some((&raw const yes).cast())) };
    Ok(made)
}

pub(crate) fn is_reserved(resource: &ID3D12Resource, desc: &D3D12_RESOURCE_DESC) -> bool {
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER {
        return desc.Layout == D3D12_TEXTURE_LAYOUT_64KB_UNDEFINED_SWIZZLE;
    }
    let (mut size, mut yes) = (size_of::<u32>() as u32, 0u32);
    unsafe { resource.GetPrivateData(&RESERVED_KEY, &mut size, Some((&raw mut yes).cast())) }.is_ok()
}

const NORMAL_IDLE_US: u64 = 2_000_000;
const PRESSURE_IDLE_US: u64 = 500_000;

fn idle_timeout_for(tier: u8, over_budget: impl FnOnce() -> bool) -> u64 {
    if tier >= crate::memory::card_budget::trim::Tier::Critical as u8 || over_budget() { PRESSURE_IDLE_US } else { NORMAL_IDLE_US }
}

fn idle_timeout_us() -> u64 {
    idle_timeout_for(crate::memory::card_budget::trim::tier() as u8, || {
        thread_local! {
            static CALM: std::cell::Cell<Option<(u64, u64)>> = const { std::cell::Cell::new(None) };
        }
        let frame = crate::submission::frame::current();
        let now = crate::host::now_us();
        if CALM.get().is_some_and(|(last, until)| frame == last && now < until) {
            return false;
        }
        let over = crate::memory::card_budget::figures().is_some_and(|f| f.over_budget());
        if !over {
            CALM.set(Some((frame, now + 50_000)));
        }
        over
    })
}

fn idle_cutoff(now: u64, oldest: u64, timeout: impl FnOnce() -> u64) -> Option<u64> {
    if now.saturating_sub(oldest) < PRESSURE_IDLE_US {
        return None;
    }
    now.checked_sub(timeout()).filter(|&cutoff| oldest <= cutoff)
}

static NEXT_IDLE_US: AtomicU64 = AtomicU64::new(u64::MAX);

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Class {
    Positions = 0,
    Structures = 1,
    Geometry = 2,
    DepthTwins = 3,
}

const CLASSES: usize = 4;

impl Class {
    fn pool(self) -> crate::memory::host_pools::Pool {
        match self {
            Class::Positions | Class::Structures => crate::memory::host_pools::Pool::RayTracing,
            Class::Geometry => crate::memory::host_pools::Pool::Geometry,
            Class::DepthTwins => crate::memory::host_pools::Pool::Textures,
        }
    }

    fn heaps(self) -> crate::memory::heaps::Kind {
        match self {
            Class::Positions | Class::Structures | Class::Geometry => crate::memory::heaps::Kind::Card,
            Class::DepthTwins => crate::memory::heaps::Kind::CardTextureTiles,
        }
    }

    fn tier(self) -> i32 {
        match self {
            Class::Positions | Class::Structures => D3D12_TILED_RESOURCES_TIER_1.0,
            Class::Geometry | Class::DepthTwins => D3D12_TILED_RESOURCES_TIER_2.0,
        }
    }
}

pub(crate) struct Sparse {
    id: u64,
    resource: ID3D12Resource,
    width: u64,
    chunk: u64,
    class: Class,
}

unsafe impl Send for Sparse {}
unsafe impl Sync for Sparse {}

pub(crate) struct Span {
    sparse: Arc<Sparse>,
    first: u32,
    last: u32,
    fresh: bool,
}

struct Chunk {
    users: u32,
    tiles: crate::memory::heaps::Tiles,
    mapped: bool,
    idle_at: Option<u64>,
}

struct Entry {
    resource: ID3D12Resource,
    chunk: u64,
    width: u64,
    class: Class,
    chunks: BTreeMap<u32, Chunk>,
    dead: bool,
    copied: u64,
    named_from: Option<u64>,
}

struct Registry {
    buffers: BTreeMap<u64, Entry>,
    next: u64,
    to_map: BTreeSet<(u64, u32)>,
    idle: VecDeque<(u64, u64, u32)>,
    dead: Vec<u64>,
}

unsafe impl Send for Registry {}

static SPARSE: Mutex<Registry> =
    Mutex::new(Registry { buffers: BTreeMap::new(), next: 0, to_map: BTreeSet::new(), idle: VecDeque::new(), dead: Vec::new() });

fn registry() -> std::sync::MutexGuard<'static, Registry> {
    SPARSE.lock().unwrap_or_else(|e| e.into_inner())
}

static PENDING: AtomicBool = AtomicBool::new(false);

static TIER: AtomicI32 = AtomicI32::new(-1);

static BUFFERS: [AtomicU64; CLASSES] = [const { AtomicU64::new(0) }; CLASSES];
static RESERVED: [AtomicU64; CLASSES] = [const { AtomicU64::new(0) }; CLASSES];
static HELD: [AtomicU64; CLASSES] = [const { AtomicU64::new(0) }; CLASSES];
static MOST: [AtomicU64; CLASSES] = [const { AtomicU64::new(0) }; CLASSES];
static EVER: [AtomicU64; CLASSES] = [const { AtomicU64::new(0) }; CLASSES];
static MAPPED: [AtomicU64; CLASSES] = [const { AtomicU64::new(0) }; CLASSES];
static WHOLE: [AtomicU64; CLASSES] = [const { AtomicU64::new(0) }; CLASSES];
static REFUSED: [AtomicU64; CLASSES] = [const { AtomicU64::new(0) }; CLASSES];
static MAPS: [AtomicU64; CLASSES] = [const { AtomicU64::new(0) }; CLASSES];
static UNMAPS: [AtomicU64; CLASSES] = [const { AtomicU64::new(0) }; CLASSES];

fn reported_tier(device: &ID3D12Device) -> i32 {
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
    let asked = unsafe {
        device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS, (&raw mut options).cast(), size_of_val(&options) as u32)
    };
    if asked.is_ok() {
        options.TiledResourcesTier.0
    } else {
        0
    }
}

fn effective_tier(compat: bool, vendor: u32, setting: Option<&str>, reported: i32) -> i32 {
    if compat && vendor == crate::platform::compat::NVIDIA && setting.map(str::trim) != Some("1") {
        0
    } else {
        reported
    }
}

pub(crate) fn configure_compat(device: &ID3D12Device, vendor: u32) {
    let compat = crate::platform::compat::active();
    if !compat {
        return;
    }
    let reported = reported_tier(device);
    let setting = std::env::var("COROQ_WINE_TILED").ok();
    let tier = effective_tier(compat, vendor, setting.as_deref(), reported);
    TIER.store(tier, Ordering::Relaxed);
    tracing::info!(
        vendor,
        reported,
        tier,
        "Host compatibility: tiled resources {} (COROQ_WINE_TILED)",
        if tier > 0 { "enabled" } else { "disabled" }
    );
}

pub(crate) fn host_tier() -> i32 {
    crate::host::host().map_or(0, |host| tier(&host.device))
}

fn tier(device: &ID3D12Device) -> i32 {
    let known = TIER.load(Ordering::Relaxed);
    if known >= 0 {
        return known;
    }
    let tier = reported_tier(device);
    TIER.store(tier, Ordering::Relaxed);
    if tier < D3D12_TILED_RESOURCES_TIER_1.0 {
        tracing::warn!(
            tier,
            "no tiled resources on the host device: ray tracing's structure memory and positions' pool and the buffers of \
             streamed geometry are made whole"
        );
    } else {
        tracing::info!(
            tier,
            "tiled resources on the host device: ray tracing's structure memory and positions' pool are reserved buffers, \
             mapped where they are used; the buffers of streamed geometry too from tier 2"
        );
    }
    tier
}

pub(crate) fn reserves(device: &ID3D12Device, class: Class) -> bool {
    tier(device) >= class.tier() && !(class.pool() == crate::memory::host_pools::Pool::RayTracing && rays_whole())
}

fn rays_whole() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_RAY_MEMORY_WHOLE").is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            on,
            "ray tracing's structure memory and positions' pool: {} (COROQ_RAY_MEMORY_WHOLE=1: made whole)",
            if on { "made whole, none of their pages is mapped or taken back in play" } else { "mapped where they are used" }
        );
        on
    })
}

fn geometry_on_copy_queue() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_GEOMETRY_TILES_ON_COPY").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            "reserved buffers: the streamed geometry's tile mappings go out on the {} queue \
             (COROQ_GEOMETRY_TILES_ON_COPY: unset or 1 the copy queue, 0 the graphics queue)",
            if on { "copy" } else { "graphics" }
        );
        on
    })
}

fn uses_copy_queue(class: Class) -> bool {
    class == Class::Geometry && geometry_on_copy_queue()
}

pub(crate) fn whole(class: Class) {
    WHOLE[class as usize].fetch_add(1, Ordering::Relaxed);
}

fn round_up_to_chunk(size: u64, chunk: u64) -> Option<u64> {
    if chunk == 0 {
        return None;
    }
    let size = size.max(1);
    match size % chunk {
        0 => Some(size),
        rest => size.checked_add(chunk - rest),
    }
}

fn span_chunks(width: u64, chunk: u64, at: u64, len: u64) -> Option<(u32, u32)> {
    if chunk == 0 || at >= width {
        return None;
    }
    let end = at.saturating_add(len.max(1)).min(width);
    Some(((at / chunk) as u32, ((end - 1) / chunk) as u32))
}

#[cfg(test)]
#[test]
fn twins_go_back_eight_at_a_time_unless_the_switch_gives_another_number() {
    for (setting, most) in [(None, 8), (Some("0"), usize::MAX), (Some(" 24 "), 24), (Some("words"), 8)] {
        assert_eq!(twins_back_from(setting), most, "{setting:?}");
    }
}

#[cfg(test)]
#[test]
fn sparse_widths_and_spans_saturate_instead_of_wrapping() {
    assert_eq!(round_up_to_chunk(0, 4), Some(4));
    assert_eq!(round_up_to_chunk(5, 4), Some(8));
    assert_eq!(round_up_to_chunk(u64::MAX, 4), None);
    assert_eq!(round_up_to_chunk(1, 0), None);
    assert_eq!(span_chunks(16, 4, 3, 0), Some((0, 0)));
    assert_eq!(span_chunks(16, 4, 12, 100), Some((3, 3)));
    assert_eq!(span_chunks(16, 4, 16, 1), None);
    assert_eq!(span_chunks(16, 4, 8, u64::MAX), Some((2, 3)));
}

const GEOMETRY_WHOLE_VRAM: u64 = 14 << 30;

const GEOMETRY_WHOLE_RAM: u64 = 20 << 30;

fn geometry_whole_fits(vram: u64, ram: u64) -> bool {
    vram >= GEOMETRY_WHOLE_VRAM && ram >= GEOMETRY_WHOLE_RAM
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Whole {
    Nowhere,
    WhereItFits,
    Everywhere,
}

impl Whole {
    fn asked(value: Option<&str>) -> Whole {
        match value.map(str::trim) {
            Some("0") => Whole::Nowhere,
            Some("all") => Whole::Everywhere,
            _ => Whole::WhereItFits,
        }
    }

    fn of(class: Class) -> Whole {
        static GEOMETRY: std::sync::OnceLock<Whole> = std::sync::OnceLock::new();
        match class {
            Class::Geometry => *GEOMETRY.get_or_init(|| Whole::asked(std::env::var("COROQ_GEOMETRY_WHOLE").ok().as_deref())),
            _ => Whole::Nowhere,
        }
    }
}

impl Sparse {
    pub(crate) fn new(size: u64, chunk: u64, state: D3D12_RESOURCE_STATES, class: Class) -> Option<Arc<Sparse>> {
        let host = crate::host::host()?;
        let whole = Whole::of(class);
        let (vram, ram) = match whole {
            Whole::Nowhere => (0, 0),
            _ => (crate::memory::ballast::own_size(), crate::memory::commit::room().total_mb << 20),
        };
        if whole == Whole::Everywhere || geometry_whole_fits(vram, ram) {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::info!(
                    vram_mb = vram >> 20,
                    ram_mb = ram >> 20,
                    "streamed geometry: buffers committed whole, not tile-mapped (COROQ_GEOMETRY_WHOLE: unset with 14 GiB \
                     of dedicated VRAM and 20 GiB of physical RAM or more, =all on any card, =0 on none)"
                );
            });
            return None;
        }
        if !reserves(&host.device, class) || chunk == 0 || !chunk.is_multiple_of(TILE) {
            return None;
        }
        let width = round_up_to_chunk(size, chunk)?;
        if width / chunk > u64::from(u32::MAX) {
            return None;
        }
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: width,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let resource = match reserved_buffer(&host.device, &desc, state) {
            Ok(resource) => resource,
            Err(e) => {
                static SAID: std::sync::Once = std::sync::Once::new();
                SAID.call_once(|| {
                    tracing::warn!(error = ?e, size, "a reserved buffer could not be made: made whole instead (said once)");
                });
                return None;
            }
        };
        Some(Self::registered(resource, width, chunk, class))
    }

    pub(crate) fn texture(desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES, class: Class) -> Option<Arc<Sparse>> {
        let host = crate::host::host()?;
        if !reserves(&host.device, class) {
            return None;
        }
        let desc = crate::memory::alias_pool::tiles::reserved(desc);
        let mut made: Option<ID3D12Resource> = None;
        unsafe { host.device.CreateReservedResource(&desc, state, None, &mut made) }.ok()?;
        let resource = made?;
        let (mut tiles, mut packed) = (0, D3D12_PACKED_MIP_INFO::default());
        unsafe {
            host.device.GetResourceTiling(&resource, Some(&mut tiles), Some(&mut packed), None, None, 0, std::ptr::null_mut());
        }
        let width = u64::from(tiles) * TILE;
        let fits = (1..=crate::memory::heaps::TEXTURE_TILE_HEAP).contains(&width) && packed.NumPackedMips == 0;
        fits.then(|| Self::registered(resource, width, width, class))
    }

    fn registered(resource: ID3D12Resource, width: u64, chunk: u64, class: Class) -> Arc<Sparse> {
        let id = {
            let mut r = registry();
            let id = r.next;
            r.next += 1;
            r.buffers.insert(
                id,
                Entry {
                    resource: resource.clone(),
                    chunk,
                    width,
                    class,
                    chunks: BTreeMap::new(),
                    dead: false,
                    copied: 0,
                    named_from: None,
                },
            );
            id
        };
        BUFFERS[class as usize].fetch_add(1, Ordering::Relaxed);
        RESERVED[class as usize].fetch_add(width, Ordering::Relaxed);
        Arc::new(Sparse { id, resource, width, chunk, class })
    }

    pub(crate) fn size(&self) -> u64 {
        self.width
    }

    pub(crate) fn whole(self: &Arc<Self>) -> Option<Span> {
        self.span(0, self.width)
    }

    pub(crate) fn held(&self) -> u64 {
        registry().buffers.get(&self.id).map_or(0, |entry| entry.chunks.len() as u64 * self.chunk)
    }

    pub(crate) fn resource(&self) -> &ID3D12Resource {
        &self.resource
    }

    pub(crate) fn named_from(&self, address: u64) {
        if let Some(entry) = registry().buffers.get_mut(&self.id) {
            entry.named_from = Some(address);
        }
    }

    pub(crate) fn span(self: &Arc<Self>, at: u64, len: u64) -> Option<Span> {
        let (first, last) = span_chunks(self.width, self.chunk, at, len)?;
        let host = crate::host::host()?;
        let taken = span_in(self.id, first, last, self.chunk, self.class, || {
            crate::memory::heaps::tiles(&host.device, self.class.heaps(), self.class.pool(), self.chunk)
        });
        let Some(fresh) = taken else {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::warn!(
                    bytes = self.chunk,
                    "no heap memory for a chunk of a reserved buffer: what would use it is refused (said once, \
                     counted)"
                );
            });
            return None;
        };
        Some(Span { sparse: self.clone(), first, last, fresh })
    }
}

fn span_in(
    id: u64,
    first: u32,
    last: u32,
    chunk: u64,
    class: Class,
    mut alloc: impl FnMut() -> Option<crate::memory::heaps::Tiles>,
) -> Option<bool> {
    enum Step {
        Done(bool),
        Alloc(Vec<u32>),
        Refused,
    }
    let span_len = (last - first) as usize + 1;
    let mut allocated: BTreeMap<u32, crate::memory::heaps::Tiles> = BTreeMap::new();
    let mut discard: Vec<crate::memory::heaps::Tiles> = Vec::new();
    let mut failed: Option<u32> = None;
    let mut retries = 0usize;
    loop {
        let step = {
            let mut r = registry();
            let Registry { buffers, to_map, .. } = &mut *r;
            match buffers.get_mut(&id).filter(|e| !e.dead) {
                None => Step::Refused,
                Some(entry) => {
                    let raced: Vec<u32> = allocated.keys().copied().filter(|c| entry.chunks.contains_key(c)).collect();
                    for c in raced {
                        discard.extend(allocated.remove(&c));
                    }
                    let missing: Vec<u32> =
                        (first..=last).filter(|c| !entry.chunks.contains_key(c) && !allocated.contains_key(c)).collect();
                    if missing.is_empty() {
                        let mut fresh = false;
                        for c in first..=last {
                            if let Some(k) = entry.chunks.get_mut(&c) {
                                k.users += 1;
                                k.idle_at = None;
                            } else if let Some(tiles) = allocated.remove(&c) {
                                entry.chunks.insert(c, Chunk { users: 1, tiles, mapped: false, idle_at: None });
                                to_map.insert((id, c));
                                fresh = true;
                                let held = HELD[class as usize].fetch_add(chunk, Ordering::Relaxed) + chunk;
                                MOST[class as usize].fetch_max(held, Ordering::Relaxed);
                            }
                        }
                        if !to_map.is_empty() {
                            PENDING.store(true, Ordering::Release);
                        }
                        Step::Done(fresh)
                    } else if let Some(c) = failed.take() {
                        let progressed = !discard.is_empty() || entry.chunks.contains_key(&c);
                        if progressed && retries < span_len {
                            retries += 1;
                            Step::Alloc(missing)
                        } else {
                            Step::Refused
                        }
                    } else {
                        Step::Alloc(missing)
                    }
                }
            }
        };
        discard.clear();
        match step {
            Step::Done(fresh) => return Some(fresh),
            Step::Refused => {
                drop(allocated);
                REFUSED[class as usize].fetch_add(1, Ordering::Relaxed);
                return None;
            }
            Step::Alloc(missing) => {
                for c in missing {
                    match alloc() {
                        Some(tiles) => {
                            allocated.insert(c, tiles);
                        }
                        None => {
                            failed = Some(c);
                            break;
                        }
                    }
                }
            }
        }
    }
}

impl Drop for Sparse {
    fn drop(&mut self) {
        let ended = {
            let mut r = registry();
            let Some(entry) = r.buffers.get_mut(&self.id) else { return };
            let before = entry.chunks.len() as u64;
            entry.chunks.retain(|_, k| k.mapped);
            let freed = before - entry.chunks.len() as u64;
            HELD[self.class as usize].fetch_sub(freed * self.chunk, Ordering::Relaxed);
            if entry.chunks.is_empty() {
                RESERVED[self.class as usize].fetch_sub(self.width, Ordering::Relaxed);
                BUFFERS[self.class as usize].fetch_sub(1, Ordering::Relaxed);
                r.buffers.remove(&self.id).map(|e| e.resource)
            } else {
                entry.dead = true;
                r.dead.push(self.id);
                PENDING.store(true, Ordering::Release);
                None
            }
        };
        if let Some(resource) = ended {
            crate::host::retire(resource);
        }
    }
}

impl Span {
    pub(crate) fn chunks(&self) -> (u64, u32, u32) {
        (self.sparse.id, self.first, self.last)
    }

    pub(crate) fn fresh(&self) -> bool {
        self.fresh
    }

    #[cfg(test)]
    pub(crate) fn in_pc(&self) -> bool {
        let registry = registry();
        let Some(entry) = registry.buffers.get(&self.sparse.id) else { return false };
        entry.chunks.range(self.first..=self.last).any(|(_, chunk)| chunk.tiles.in_pc())
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        let freed = release(&mut registry(), self.sparse.id, self.first, self.last);
        drop(freed);
    }
}

fn release(r: &mut Registry, id: u64, first: u32, last: u32) -> Vec<crate::memory::heaps::Tiles> {
    let mut freed = Vec::new();
    let Registry { buffers, to_map, idle, .. } = r;
    let Some(entry) = buffers.get_mut(&id) else { return freed };
    let mut stamp = None;
    for c in first..=last {
        let Some(k) = entry.chunks.get_mut(&c) else { continue };
        k.users = k.users.saturating_sub(1);
        if k.users > 0 {
            continue;
        }
        if k.mapped {
            let now = *stamp.get_or_insert_with(crate::host::now_us);
            k.idle_at = Some(now);
            idle.push_back((now, id, c));
            if idle.len() == 1 {
                NEXT_IDLE_US.store(now, Ordering::Release);
            }
            PENDING.store(true, Ordering::Release);
        } else if let Some(removed) = entry.chunks.remove(&c) {
            to_map.remove(&(id, c));
            HELD[entry.class as usize].fetch_sub(entry.chunk, Ordering::Relaxed);
            freed.push(removed.tiles);
        }
    }
    freed
}

pub(crate) fn copied<'a>(resources: impl IntoIterator<Item = &'a ID3D12Resource>, value: u64) {
    let mut raws: Vec<usize> = resources.into_iter().map(|r| r.as_raw() as usize).collect();
    raws.sort_unstable();
    raws.dedup();
    let mut r = registry();
    for e in r.buffers.values_mut() {
        if raws.binary_search(&(e.resource.as_raw() as usize)).is_ok() {
            e.copied = e.copied.max(value);
        }
    }
}

fn twins_back_from(setting: Option<&str>) -> usize {
    match setting.and_then(|most| most.trim().parse().ok()) {
        Some(0) => usize::MAX,
        Some(most) => most,
        None => 8,
    }
}

fn twins_back_at_once() -> usize {
    static MOST: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *MOST.get_or_init(|| twins_back_from(std::env::var("COROQ_TWIN_PAGES_BACK").ok().as_deref()))
}

struct Op {
    resource: ID3D12Resource,
    tile: u32,
    tiles: u32,
    heap: Option<(ID3D12Heap, u32)>,
}

unsafe impl Send for Op {}

pub(crate) fn send(host: &crate::host::Host) {
    if !PENDING.load(Ordering::Acquire) {
        return;
    }
    let now = crate::host::now_us();
    let cutoff = idle_cutoff(now, NEXT_IDLE_US.load(Ordering::Acquire), idle_timeout_us);
    let (mut maps, mut unmaps, mut geometry_maps, mut geometry_unmaps) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut geometry = false;
    let mut copies = 0;
    let mut twins_left = twins_back_at_once();
    let mut back: Vec<crate::memory::heaps::Tiles> = Vec::new();
    let mut ended: Vec<ID3D12Resource> = Vec::new();
    {
        let mut r = registry();
        let Registry { buffers, to_map, idle, dead, .. } = &mut *r;
        for (id, c) in std::mem::take(to_map) {
            let Some(e) = buffers.get_mut(&id) else { continue };
            let Some(k) = e.chunks.get_mut(&c) else { continue };
            if k.mapped {
                continue;
            }
            k.mapped = true;
            let tiles = (e.chunk / TILE) as u32;
            let op = Op {
                resource: e.resource.clone(),
                tile: c * tiles,
                tiles,
                heap: Some((k.tiles.heap().clone(), (k.tiles.at() / TILE) as u32)),
            };
            if uses_copy_queue(e.class) {
                geometry_maps.push(op);
            } else {
                geometry |= e.class == Class::Geometry;
                copies = copies.max(e.copied);
                maps.push(op);
            }
            MAPPED[e.class as usize].fetch_add(1, Ordering::Relaxed);
            MAPS[e.class as usize].fetch_add(1, Ordering::Relaxed);
            EVER[e.class as usize].fetch_add(1, Ordering::Relaxed);
        }
        while let Some(&(at, id, c)) = idle.front() {
            if cutoff.is_none_or(|cutoff| at > cutoff) {
                break;
            }
            idle.pop_front();
            let Some(e) = buffers.get_mut(&id).filter(|e| !e.dead) else { continue };
            if !e.chunks.get(&c).is_some_and(|k| k.mapped && k.users == 0 && k.idle_at == Some(at)) {
                continue;
            }
            if e.class == Class::DepthTwins {
                if twins_left == 0 {
                    idle.push_front((at, id, c));
                    break;
                }
                twins_left -= 1;
            }
            let Some(k) = e.chunks.remove(&c) else { continue };
            let tiles = (e.chunk / TILE) as u32;
            let op = Op { resource: e.resource.clone(), tile: c * tiles, tiles, heap: None };
            if uses_copy_queue(e.class) {
                geometry_unmaps.push(op);
            } else {
                geometry |= e.class == Class::Geometry;
                copies = copies.max(e.copied);
                unmaps.push(op);
            }
            back.push(k.tiles);
            let class = e.class as usize;
            MAPPED[class].fetch_sub(1, Ordering::Relaxed);
            UNMAPS[class].fetch_add(1, Ordering::Relaxed);
            HELD[class].fetch_sub(e.chunk, Ordering::Relaxed);
        }
        for id in std::mem::take(dead) {
            let Some(e) = buffers.remove(&id) else { continue };
            let (tiles, class) = ((e.chunk / TILE) as u32, e.class as usize);
            let to_copy = uses_copy_queue(e.class);
            if !e.chunks.is_empty() && !to_copy {
                geometry |= e.class == Class::Geometry;
                copies = copies.max(e.copied);
            }
            for (c, k) in e.chunks {
                let op = Op { resource: e.resource.clone(), tile: c * tiles, tiles, heap: None };
                if to_copy {
                    geometry_unmaps.push(op);
                } else {
                    unmaps.push(op);
                }
                back.push(k.tiles);
                MAPPED[class].fetch_sub(1, Ordering::Relaxed);
                UNMAPS[class].fetch_add(1, Ordering::Relaxed);
                HELD[class].fetch_sub(e.chunk, Ordering::Relaxed);
            }
            RESERVED[class].fetch_sub(e.width, Ordering::Relaxed);
            BUFFERS[class].fetch_sub(1, Ordering::Relaxed);
            ended.push(e.resource);
        }
        PENDING.store(!to_map.is_empty() || !idle.is_empty() || !dead.is_empty(), Ordering::Release);
        NEXT_IDLE_US.store(idle.front().map_or(u64::MAX, |&(at, _, _)| at), Ordering::Release);
    }
    if !unmaps.is_empty() || !maps.is_empty() {
        host.tiles_behind_copies(copies);
    }
    if !unmaps.is_empty() {
        host.tiles_send(true, Box::new(move |queue| update(queue, &mut unmaps)));
    }
    if !maps.is_empty() {
        host.tiles_send(false, Box::new(move |queue| update(queue, &mut maps)));
    }
    if geometry {
        host.geometry_tiles_sent();
    }
    if !geometry_unmaps.is_empty() {
        host.geometry_tiles_send(true, Box::new(move |queue| update(queue, &mut geometry_unmaps)));
    }
    if !geometry_maps.is_empty() {
        host.geometry_tiles_send(false, Box::new(move |queue| update(queue, &mut geometry_maps)));
    }
    if !back.is_empty() || !ended.is_empty() {
        crate::host::retire((ended, back));
    }
}

fn joins(prev: &Op, next: &Op) -> bool {
    if prev.resource.as_raw() != next.resource.as_raw()
        || prev.tile.checked_add(prev.tiles) != Some(next.tile)
        || prev.tiles.checked_add(next.tiles).is_none()
    {
        return false;
    }
    match (&prev.heap, &next.heap) {
        (None, None) => true,
        (Some((ph, at)), Some((nh, next_at))) => ph.as_raw() == nh.as_raw() && at.checked_add(prev.tiles) == Some(*next_at),
        _ => false,
    }
}

fn coalesce(ops: &mut Vec<Op>) {
    if ops.is_empty() {
        return;
    }
    ops.sort_by_key(|o| (o.resource.as_raw() as usize, o.heap.as_ref().map(|h| h.0.as_raw() as usize), o.tile));
    let mut write = 0;
    for read in 1..ops.len() {
        if joins(&ops[write], &ops[read]) {
            ops[write].tiles += ops[read].tiles;
        } else {
            write += 1;
            ops.swap(write, read);
        }
    }
    ops.truncate(write + 1);
}

fn update(queue: &ID3D12CommandQueue, ops: &mut Vec<Op>) {
    coalesce(ops);
    let key = |o: &Op| (o.resource.as_raw() as usize, o.heap.as_ref().map_or(0, |h| h.0.as_raw() as usize));
    let mapping = if ops.first().is_some_and(|o| o.heap.is_none()) { Mapping::Unmap } else { Mapping::Map };
    let (mut calls, mut regions, mut tiles) = (0u32, 0u32, 0u32);
    let (mut coords, mut sizes, mut flags, mut offsets, mut counts) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for group in ops.chunk_by(|a, b| key(a) == key(b)) {
        calls += 1;
        regions = regions.saturating_add(group.len() as u32);
        coords.clear();
        sizes.clear();
        flags.clear();
        offsets.clear();
        counts.clear();
        for o in group {
            tiles = tiles.saturating_add(o.tiles);
            coords.push(D3D12_TILED_RESOURCE_COORDINATE { X: o.tile, Y: 0, Z: 0, Subresource: 0 });
            sizes.push(D3D12_TILE_REGION_SIZE { NumTiles: o.tiles, UseBox: false.into(), ..Default::default() });
            flags.push(if o.heap.is_some() { D3D12_TILE_RANGE_FLAG_NONE } else { D3D12_TILE_RANGE_FLAG_NULL });
            offsets.push(o.heap.as_ref().map_or(0, |h| h.1));
            counts.push(o.tiles);
        }
        let n = group.len() as u32;
        unsafe {
            queue.UpdateTileMappings(
                &group[0].resource,
                n,
                Some(coords.as_ptr()),
                Some(sizes.as_ptr()),
                group[0].heap.as_ref().map(|h| &h.0),
                n,
                Some(flags.as_ptr()),
                Some(offsets.as_ptr()),
                Some(counts.as_ptr()),
                D3D12_TILE_MAPPING_FLAG_NONE,
            );
        }
    }
    queue_trail::tiles(queue, mapping, [calls, regions, tiles]);
}

pub(crate) fn held(class: Class) -> [u64; 3] {
    [&HELD, &MOST, &EVER].map(|each| each[class as usize].load(Ordering::Relaxed))
}

#[cfg(feature = "diagnostics")]
pub(crate) struct Counts {
    pub(crate) tier: i32,
    pub(crate) buffers: u64,
    pub(crate) reserved: u64,
    pub(crate) held: u64,
    pub(crate) mapped: u64,
    pub(crate) whole: u64,
    pub(crate) refused: u64,
    pub(crate) maps: u64,
    pub(crate) unmaps: u64,
}

#[cfg(feature = "diagnostics")]
pub(crate) fn counts(class: Class) -> Counts {
    let i = class as usize;
    let get = |a: &[AtomicU64; CLASSES]| a[i].load(Ordering::Relaxed);
    Counts {
        tier: TIER.load(Ordering::Relaxed).max(0),
        buffers: get(&BUFFERS),
        reserved: get(&RESERVED),
        held: get(&HELD),
        mapped: get(&MAPPED),
        whole: get(&WHOLE),
        refused: get(&REFUSED),
        maps: MAPS[i].swap(0, Ordering::Relaxed),
        unmaps: UNMAPS[i].swap(0, Ordering::Relaxed),
    }
}

#[cfg(test)]
mod geometry_whole_tests {
    use super::{Class, Whole, geometry_whole_fits};

    #[test]
    fn the_switch_keeps_the_geometry_whole_on_no_card_or_on_any() {
        assert_eq!([None, Some("1"), Some("")].map(Whole::asked), [const { Whole::WhereItFits }; 3]);
        assert_eq!([Some("0"), Some(" all ")].map(Whole::asked), [Whole::Nowhere, Whole::Everywhere]);
        assert_eq!([Class::Positions, Class::Structures, Class::DepthTwins].map(Whole::of), [Whole::Nowhere; 3]);
    }

    #[test]
    fn sixteen_gb_cards_in_24_gb_pcs_commit_whole() {
        const GIB: u64 = 1 << 30;
        assert!(!geometry_whole_fits(12 * GIB, 32 * GIB));
        assert!(!geometry_whole_fits(14 * GIB - 1, 32 * GIB));
        assert!(geometry_whole_fits(16_338 << 20, 24 * GIB));
        assert!(!geometry_whole_fits(16_338 << 20, 16 * GIB));
        assert!(!geometry_whole_fits(24 * GIB, 0));
        assert!(geometry_whole_fits(24 * GIB, 20 * GIB));
    }
}

#[cfg(test)]
mod idle_tests {
    use super::{idle_cutoff, idle_timeout_for};

    #[test]
    fn sparse_idle_timeout_shortens_under_over_budget_pressure() {
        assert_eq!(idle_timeout_for(0, || false), 2_000_000);
        assert_eq!(idle_timeout_for(2, || false), 2_000_000);
        assert_eq!(idle_timeout_for(0, || true), 500_000);
        assert_eq!(idle_timeout_for(3, || unreachable!()), 500_000);
        assert_eq!(idle_timeout_for(4, || unreachable!()), 500_000);
    }

    #[test]
    fn pending_idle_wake_tracks_pressure_without_requeueing() {
        let at = 100;
        assert_eq!(idle_cutoff(at + 499_999, at, || unreachable!()), None);
        assert_eq!(idle_cutoff(at + 2_000_000, u64::MAX, || unreachable!()), None);
        let cutoff = |age, over| idle_cutoff(at + age, at, || idle_timeout_for(2, || over));
        assert_eq!(cutoff(500_000, false), None);
        assert_eq!(cutoff(500_000, true), Some(at));
        assert_eq!(cutoff(1_999_999, false), None);
        assert_eq!(cutoff(2_000_000, false), Some(at));
        assert_eq!(cutoff(2_000_000, true), Some(at + 1_500_000));
    }
}
