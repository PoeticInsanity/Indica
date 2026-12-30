// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::not_unsafe_ptr_arg_deref)]

pub(crate) mod ages;
pub(crate) mod cold;
pub(crate) mod recorded;
mod target_heap;
pub(crate) mod twin_pages;

use std::alloc::Layout;
use std::ffi::c_void;
use std::ptr::NonNull;

use coroq_formats::texture;

use crate::device::object::{
    self, E_INVALIDARG, E_OUTOFMEMORY, HEAP, HRESULT, Iid, Object, RESOURCE, S_OK, Table, This,
    guid,
};
use crate::submission::list::Place;

pub(crate) const PAGEABLE_IIDS: [Iid; 3] = [
    guid(
        0x63ee58fb,
        0x1268,
        0x4835,
        [0x86, 0xda, 0xf0, 0x08, 0xce, 0x62, 0xf0, 0xd6],
    ),
    guid(
        0x905db94b,
        0xa00c,
        0x4140,
        [0x9d, 0xf5, 0x2b, 0x64, 0xca, 0x9e, 0xa3, 0x57],
    ),
    guid(
        0xc4fec28f,
        0x7966,
        0x4e95,
        [0x9f, 0x94, 0xf4, 0x31, 0xcb, 0x56, 0xc3, 0xb8],
    ),
];
const HEAP_IIDS: [Iid; 4] = [
    guid(
        0x6b3b2502,
        0x6e51,
        0x45b3,
        [0x90, 0xee, 0x98, 0x84, 0x26, 0x5e, 0x8d, 0xf3],
    ),
    PAGEABLE_IIDS[0],
    PAGEABLE_IIDS[1],
    PAGEABLE_IIDS[2],
];
const RESOURCE_IIDS: [Iid; 4] = [
    guid(
        0x696442be,
        0xa72e,
        0x4059,
        [0xbc, 0x79, 0x5b, 0x5c, 0x98, 0x04, 0x0f, 0xad],
    ),
    PAGEABLE_IIDS[0],
    PAGEABLE_IIDS[1],
    PAGEABLE_IIDS[2],
];

const KIB_64: u64 = 64 << 10;
const MIB_4: u64 = 4 << 20;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct HeapProperties {
    kind: u32,
    cpu_pages: u32,
    pool: u32,
    creation_nodes: u32,
    visible_nodes: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct HeapDesc {
    size: u64,
    properties: HeapProperties,
    alignment: u64,
    flags: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct ResourceDesc {
    dimension: u32,
    alignment: u64,
    width: u64,
    height: u32,
    depth_or_array_size: u16,
    mip_levels: u16,
    format: u32,
    sample_count: u32,
    sample_quality: u32,
    layout: u32,
    flags: u32,
}

impl ResourceDesc {
    #[cfg(feature = "diagnostics")]
    pub(crate) fn brief(&self) -> (u64, u32, u32, u32, u32) {
        (self.width, self.height, u32::from(self.depth_or_array_size), u32::from(self.mip_levels), self.format)
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn brief_of(desc: &[u32; 14]) -> (u64, u32, u32, u32, u32) {
        unsafe { desc.as_ptr().cast::<ResourceDesc>().read_unaligned() }.brief()
    }

    pub(crate) fn flags(&self) -> u32 {
        self.flags
    }

    pub(crate) fn samples(&self) -> u32 {
        self.sample_count
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AllocationInfo {
    size: u64,
    alignment: u64,
}

const _: () = assert!(size_of::<HeapProperties>() == 20);
const _: () = assert!(size_of::<HeapDesc>() == 48);
const _: () = assert!(size_of::<ResourceDesc>() == 56);

const BUFFER: u32 = 1;
const TEXTURE_3D: u32 = 4;

pub(crate) fn element(format: u32) -> Option<(u64, u64)> {
    Some(match format {
        1..=4 => (16, 1),
        5..=8 => (12, 1),
        9..=22 => (8, 1),
        23..=47 | 67 | 87..=93 | 116 | 117 | 189 | 191 => (4, 1),
        118..=120 => (3, 1),
        48..=59 | 68 | 69 | 85 | 86 | 115 => (2, 1),
        60..=65 | 190 => (1, 1),
        70..=72 | 79..=81 => (8, 4),
        73..=78 | 82..=84 | 94..=99 => (16, 4),
        _ => return None,
    })
}

pub(crate) fn texture_layout(desc: &ResourceDesc) -> Option<texture::Texture> {
    if layout_cache_on() {
        return shared_texture_layout(desc).map(|t| (*t).clone());
    }
    texture::Texture::new(&layout_key(desc)?).ok()
}

fn layout_key(desc: &ResourceDesc) -> Option<texture::TextureDesc> {
    use texture::{Dimension, Swizzle, TextureDesc};
    const TEXTURE_1D: u32 = 2;
    const TEXTURE_2D: u32 = 3;
    const RENDER_TARGET: u32 = 1;
    const DEPTH: u32 = 2;
    let dimension = match desc.dimension {
        TEXTURE_1D => Dimension::Tex1d,
        TEXTURE_2D => Dimension::Tex2d,
        TEXTURE_3D => Dimension::Tex3d,
        _ => return None,
    };
    let swizzle = match desc.layout {
        0 if dimension == Dimension::Tex1d => Swizzle::LINEAR,
        0 if desc.flags & DEPTH != 0 => Swizzle::SW_64KB_Z_X,
        0 if desc.flags & RENDER_TARGET != 0 => Swizzle::SW_64KB_R_X,
        0 => Swizzle::SW_4KB_S,
        1 => Swizzle::LINEAR,
        l if l & !0xff == 0x100 => Swizzle(l & 0xff),
        _ => return None,
    };
    Some(TextureDesc {
        dimension,
        width: u32::try_from(desc.width).ok()?,
        height: desc.height,
        depth_or_array: u32::from(desc.depth_or_array_size),
        mips: mip_count(desc),
        format: desc.format,
        samples: desc.sample_count.max(1),
        swizzle,
    })
}

const LAYOUT_SHARDS: usize = 1024;
const LAYOUT_WAYS: usize = 4;

type LayoutEntry = (texture::TextureDesc, Option<std::sync::Arc<texture::Texture>>);

struct LayoutShard {
    entries: [Option<LayoutEntry>; LAYOUT_WAYS],
    next: usize,
}

impl LayoutShard {
    const fn new() -> Self {
        Self { entries: [const { None }; LAYOUT_WAYS], next: 0 }
    }

    fn find(&self, key: &texture::TextureDesc) -> Option<&Option<std::sync::Arc<texture::Texture>>> {
        self.entries.iter().flatten().find(|(k, _)| k == key).map(|(_, value)| value)
    }
}

fn layout_cache_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !matches!(
            std::env::var("COROQ_TEXTURE_LAYOUT_CACHE").ok().as_deref().map(str::trim),
            Some("0" | "off" | "false")
        );
        tracing::info!(
            on,
            "texture layouts: {} (COROQ_TEXTURE_LAYOUT_CACHE)",
            if on { "kept in 1,024 shards of 4 and shared" } else { "computed at every use" }
        );
        on
    })
}

fn layout_shard(key: &texture::TextureDesc) -> usize {
    let words = [
        key.dimension as u64,
        u64::from(key.width),
        u64::from(key.height),
        u64::from(key.depth_or_array),
        u64::from(key.mips),
        u64::from(key.format),
        u64::from(key.samples),
        u64::from(key.swizzle.0),
    ];
    let hash = words
        .iter()
        .fold(0xCBF2_9CE4_8422_2325u64, |h, &w| (h ^ w).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(27));
    (hash.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - LAYOUT_SHARDS.trailing_zeros())) as usize
}

fn cached_layout(
    shard: &std::sync::RwLock<LayoutShard>,
    key: texture::TextureDesc,
) -> Option<std::sync::Arc<texture::Texture>> {
    if let Some(hit) = shard.read().unwrap_or_else(|e| e.into_inner()).find(&key) {
        return hit.clone();
    }
    let made = texture::Texture::new(&key).ok().map(std::sync::Arc::new);
    let mut shard = shard.write().unwrap_or_else(|e| e.into_inner());
    if let Some(hit) = shard.find(&key) {
        return hit.clone();
    }
    let next = shard.next;
    let old = shard.entries[next].replace((key, made.clone()));
    shard.next = (next + 1) % LAYOUT_WAYS;
    drop(shard);
    drop(old);
    made
}

pub(crate) fn shared_texture_layout(desc: &ResourceDesc) -> Option<std::sync::Arc<texture::Texture>> {
    static LAYOUTS: [std::sync::RwLock<LayoutShard>; LAYOUT_SHARDS] =
        [const { std::sync::RwLock::new(LayoutShard::new()) }; LAYOUT_SHARDS];
    let key = layout_key(desc)?;
    if !layout_cache_on() {
        return texture::Texture::new(&key).ok().map(std::sync::Arc::new);
    }
    cached_layout(&LAYOUTS[layout_shard(&key)], key)
}

fn footprint(desc: &ResourceDesc) -> Option<AllocationInfo> {
    if desc.dimension != BUFFER
        && let Some(t) = shared_texture_layout(desc)
    {
        let alignment = desc.alignment.max(t.alignment);
        if !alignment.is_power_of_two() {
            return None;
        }
        return Some(AllocationInfo {
            size: t.size.checked_next_multiple_of(alignment)?,
            alignment,
        });
    }
    let bytes = if desc.dimension == BUFFER {
        desc.width
    } else {
        let (element, block) = element(desc.format)?;
        let (depth, slices) = if desc.dimension == TEXTURE_3D {
            (u64::from(desc.depth_or_array_size), 1)
        } else {
            (1, u64::from(desc.depth_or_array_size))
        };
        let height = u64::from(desc.height);
        let mips = mip_count(desc);
        let mut chain = 0u64;
        for mip in 0..mips.min(64) {
            let w = (desc.width >> mip).max(1).div_ceil(block);
            let h = (height >> mip).max(1).div_ceil(block);
            let d = (depth >> mip).max(1);
            chain = chain.checked_add(w.checked_mul(h)?.checked_mul(d)?.checked_mul(element)?)?;
        }
        chain
            .checked_mul(slices)?
            .checked_mul(u64::from(desc.sample_count.max(1)))?
    };
    if bytes == 0 {
        return None;
    }
    let minimum = if desc.sample_count > 1 { MIB_4 } else { KIB_64 };
    let alignment = desc.alignment.max(minimum);
    if !alignment.is_power_of_two() {
        return None;
    }
    Some(AllocationInfo {
        size: bytes.checked_next_multiple_of(KIB_64)?,
        alignment,
    })
}

pub(crate) fn pc_format(format: u32) -> u32 {
    match format {
        118 => 45,
        119 => 46,
        120 => 47,
        other => other,
    }
}

pub(crate) fn target_format(format: u32) -> u32 {
    let Some(i) = STAND_INS.iter().position(|&(f, _)| f == format) else {
        return format;
    };
    let assumed = ASSUMED.load(std::sync::atomic::Ordering::Relaxed);
    if assumed != ASK_THE_HOST {
        return if assumed >> i & 1 != 0 { STAND_INS[i].1 } else { format };
    }
    use windows::Win32::Graphics::Direct3D12::*;
    static REFUSED: std::sync::OnceLock<[bool; 3]> = std::sync::OnceLock::new();
    let refused = REFUSED.get_or_init(|| {
        STAND_INS.map(|(f, stand_in)| {
            let Some(host) = crate::host::host() else {
                return false;
            };
            let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT {
                Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT(f as i32),
                ..Default::default()
            };
            let asked = unsafe {
                host.device.CheckFeatureSupport(
                    D3D12_FEATURE_FORMAT_SUPPORT,
                    (&raw mut support).cast(),
                    size_of_val(&support) as u32,
                )
            };
            let both = D3D12_FORMAT_SUPPORT1_RENDER_TARGET.0
                | D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0;
            let refused = asked.is_err() || support.Support1.0 & both != both;
            if refused {
                tracing::debug!(
                    format = f,
                    stand_in,
                    "formats: the host does not render to this one: another stands in (28: 8-bit RGBA, 10: 16-bit float RGBA)"
                );
            }
            refused
        })
    });
    if refused[i] {
        return STAND_INS[i].1;
    }
    format
}

pub(crate) const STAND_INS: [(u32, u32); 3] = [(86, 28), (115, 28), (67, 10)];

const ASK_THE_HOST: u8 = u8::MAX;

static ASSUMED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(ASK_THE_HOST);

pub(crate) fn assume_refused(refused: Option<u8>) {
    let value = refused.map_or(ASK_THE_HOST, |bits| bits & 0b111);
    ASSUMED.store(value, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn stands_in(this: This) -> bool {
    if this.is_null() {
        return false;
    }
    let own = pc_format(resource(this).desc.format);
    target_format(own) != own
        && host_resource(this)
            .is_some_and(|host| unsafe { host.GetDesc() }.Format.0 as u32 == target_format(own))
}

pub(crate) static DEPTH_UNORDERED: [std::sync::atomic::AtomicU64; 4] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 4];

pub(crate) fn depth_and_unordered(this: This) -> bool {
    !this.is_null() && resource(this).desc.flags & 6 == 6
}

pub(crate) struct Twin {
    pub(crate) colour: std::sync::Arc<HostTexture>,
    pub(crate) through: Option<windows::Win32::Graphics::Direct3D12::ID3D12Resource>,
    plane: std::sync::OnceLock<Option<std::sync::Arc<HostTexture>>>,
    plane_desc: Option<ResourceDesc>,
    views: TwinViews,
    used: std::sync::atomic::AtomicU64,
    pages: Option<std::sync::Arc<twin_pages::Pages>>,
}

#[derive(Default)]
pub(crate) struct TwinViews {
    colour: std::sync::atomic::AtomicBool,
    plane: std::sync::atomic::AtomicBool,
    copies_before: std::sync::atomic::AtomicU32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TwinCopy {
    Wanted,
    LastForNoView,
    ForNoView,
}

impl TwinViews {
    const COPIES_FOR_NO_VIEW: u32 = 256;

    pub(crate) fn next_copy(&self) -> TwinCopy {
        use std::sync::atomic::Ordering::Relaxed;
        if self.colour.load(Relaxed) || self.plane.load(Relaxed) {
            return TwinCopy::Wanted;
        }
        if self.copies_before.load(Relaxed) >= Self::COPIES_FOR_NO_VIEW {
            return TwinCopy::ForNoView;
        }
        match self.copies_before.fetch_add(1, Relaxed) + 1 {
            Self::COPIES_FOR_NO_VIEW => TwinCopy::LastForNoView,
            _ => TwinCopy::Wanted,
        }
    }

    fn note_view(&self, plane: bool) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let first = !self.colour.load(Relaxed) && !self.plane.load(Relaxed);
        if plane { &self.plane } else { &self.colour }.store(true, Relaxed);
        first && self.copies_before.load(Relaxed) >= Self::COPIES_FOR_NO_VIEW
    }
}

#[cfg(test)]
mod twin_view_tests {
    use super::{TwinCopy, TwinViews};

    #[test]
    fn a_twin_is_copied_until_enough_copies_went_by_without_a_view() {
        let views = TwinViews::default();
        for _ in 1..TwinViews::COPIES_FOR_NO_VIEW {
            assert_eq!(views.next_copy(), TwinCopy::Wanted);
        }
        assert_eq!(views.next_copy(), TwinCopy::LastForNoView);
        for _ in 0..1000 {
            assert_eq!(views.next_copy(), TwinCopy::ForNoView);
        }
    }

    #[test]
    fn a_view_of_either_plane_brings_the_copies_back_for_good() {
        for plane in [false, true] {
            let views = TwinViews::default();
            for _ in 0..2 * TwinViews::COPIES_FOR_NO_VIEW {
                views.next_copy();
            }
            assert_eq!(views.next_copy(), TwinCopy::ForNoView);
            assert!(views.note_view(plane), "copies were left out before this view");
            for again in [plane, !plane] {
                assert!(!views.note_view(again));
            }
            for _ in 0..2 * TwinViews::COPIES_FOR_NO_VIEW {
                assert_eq!(views.next_copy(), TwinCopy::Wanted);
            }
            let views = TwinViews::default();
            for _ in 1..TwinViews::COPIES_FOR_NO_VIEW {
                views.next_copy();
            }
            assert!(!views.note_view(plane), "every copy was made before this view");
        }
    }
}

impl Twin {
    pub(crate) fn views(&self) -> &TwinViews {
        &self.views
    }

    pub(crate) fn bytes(&self) -> u64 {
        let through = self.through.as_ref().map_or(0, |buffer| unsafe { buffer.GetDesc() }.Width.next_multiple_of(KIB_64));
        self.colour.bytes + self.plane_if_made().map_or(0, |plane| plane.bytes) + through
    }

    pub(crate) fn has_plane(&self) -> bool {
        self.plane_desc.is_some()
    }

    pub(crate) fn note_used(&self) {
        crate::host::note_used(&self.used);
    }

    pub(crate) fn pages(&self) -> Option<&std::sync::Arc<twin_pages::Pages>> {
        self.pages.as_ref()
    }

    fn held(&self) -> u64 {
        self.pages.as_ref().map_or_else(|| self.bytes(), |pages| pages.held())
    }

    pub(crate) fn plane_if_made(&self) -> Option<&std::sync::Arc<HostTexture>> {
        self.plane.get().and_then(Option::as_ref)
    }

    fn plane_or_make(&self) -> Option<&std::sync::Arc<HostTexture>> {
        use windows::Win32::Graphics::Direct3D12::*;
        const UNORDERED_ACCESS: u32 = 0x8;
        let d = self.plane_desc?;
        self.plane
            .get_or_init(|| {
                let host = crate::host::host()?;
                let heap = D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_DEFAULT,
                    ..Default::default()
                };
                let mut texture: Option<ID3D12Resource> = None;
                let made = unsafe {
                    host.device.CreateCommittedResource(
                        &heap,
                        D3D12_HEAP_FLAG_NONE,
                        (&raw const d).cast(),
                        D3D12_RESOURCE_STATES(UNORDERED_ACCESS as i32),
                        None,
                        &mut texture,
                    )
                };
                if let Err(e) = made {
                    tracing::warn!(error = %e, desc = ?d, "no twin for a depth plane");
                    return None;
                }
                let texture = texture?;
                crate::memory::host_pools::committed(crate::memory::host_pools::Pool::Textures, &heap, &texture);
                crate::host::name(&texture, || {
                    format!("depth plane twin {}x{} f{}", d.width, d.height, d.format)
                });
                Some(std::sync::Arc::new(HostTexture::own(texture, UNORDERED_ACCESS)))
            })
            .as_ref()
    }
}

impl Drop for Twin {
    fn drop(&mut self) {
        TWINS[0].fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(crate) static TWINS: [std::sync::atomic::AtomicU64; 4] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 4];

pub(crate) static PLANES: [std::sync::atomic::AtomicU64; 2] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 2];

pub(crate) fn twin_view<'a, V>(
    this: This,
    view: impl Fn(&windows::Win32::Graphics::Direct3D12::ID3D12Resource) -> Option<V>,
) -> Option<(&'a windows::Win32::Graphics::Direct3D12::ID3D12Resource, V)> {
    if this.is_null() {
        return None;
    }
    let (_, twin) = hosted(this, true)?;
    let twin = twin?;
    let of = |texture: &HostTexture, plane: bool| {
        let view = view(&texture.texture)?;
        if twin.views.note_view(plane) {
            crate::submission::barriers::twin_scope::viewed_late();
        }
        Some((unsafe { &*std::ptr::from_ref(&texture.texture) }, view))
    };
    of(&twin.colour, false).or_else(|| of(twin.plane_or_make()?, true))
}

pub(crate) fn make_twin_plane(this: This) {
    if let Some((_, Some(twin))) = (!this.is_null()).then(|| hosted(this, true)).flatten()
        && twin.plane_or_make().is_some()
    {
        twin.views.note_view(true);
    }
}

fn twin_plane_format(format: u32) -> Option<u32> {
    match family(pc_format(format)) {
        19 | 44 => Some(if (118..=120).contains(&format) { 53 } else { 39 }),
        _ => None,
    }
}

fn twin_texture(
    desc: &ResourceDesc,
    depth: &windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    open: bool,
) -> Option<std::sync::Arc<Twin>> {
    use std::sync::atomic::Ordering::Relaxed;
    use windows::Win32::Graphics::Direct3D12::*;
    const DEPTH_AND_UNORDERED: u32 = 6;
    const UNORDERED: u32 = 4;
    const UNORDERED_ACCESS: u32 = 0x8;
    const ONE_PLANE: [u32; 2] = [39, 53];
    if desc.dimension == BUFFER || desc.flags & DEPTH_AND_UNORDERED != DEPTH_AND_UNORDERED {
        return None;
    }
    const R8_TYPELESS: u32 = 60;
    let typeless = family(pc_format(desc.format));
    let plane_format = twin_plane_format(desc.format);
    let stencil = plane_format.is_some();
    if !(stencil || ONE_PLANE.contains(&typeless)) || desc.sample_count > 1 {
        TWINS[1].fetch_add(1, Relaxed);
        return None;
    }
    let host = crate::host::host()?;
    let mut d = *desc;
    d.layout = 0;
    d.alignment = 0;
    d.flags = UNORDERED;
    d.format = if stencil { R8_TYPELESS } else { typeless };
    let state = D3D12_RESOURCE_STATES(UNORDERED_ACCESS as i32);
    let paged = if stencil {
        None
    } else {
        twin_pages::Pages::make(unsafe { &*(&raw const d).cast::<D3D12_RESOURCE_DESC>() }, state, open)
    };
    let (texture, pages) = match paged {
        Some((texture, pages)) => (texture, Some(pages)),
        None => {
            let heap = D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_DEFAULT,
                ..Default::default()
            };
            let committed = |flags| {
                let mut texture: Option<ID3D12Resource> = None;
                unsafe { host.device.CreateCommittedResource(&heap, flags, (&raw const d).cast(), state, None, &mut texture) }
                    .map(|()| texture)
            };
            let later = crate::memory::heaps::later::target(host, |flags| committed(flags).ok().flatten());
            let made = later.map_or_else(|| committed(D3D12_HEAP_FLAG_NONE), |texture| Ok(Some(texture)));
            if let Err(e) = &made {
                tracing::warn!(error = %e, desc = ?d, "no colour twin for a depth texture");
            }
            let Ok(Some(texture)) = made else {
                TWINS[1].fetch_add(1, Relaxed);
                return None;
            };
            crate::memory::host_pools::committed(crate::memory::host_pools::Pool::Textures, &heap, &texture);
            (texture, None)
        }
    };
    crate::host::name(&texture, || {
        format!("depth twin {}x{} f{}", d.width, d.height, d.format)
    });
    crate::host::note_texture("depth twin", &texture);
    let through = if stencil {
        let of = unsafe { depth.GetDesc() };
        let planes = u32::from(of.MipLevels) * u32::from(of.DepthOrArraySize);
        let mut bytes = 0;
        unsafe {
            host.device.GetCopyableFootprints(
                &of,
                planes,
                planes,
                0,
                None,
                None,
                None,
                Some(&mut bytes),
            );
        }
        let Some(buffer) = host.uav_buffer(crate::memory::host_pools::Pool::Textures, bytes) else {
            TWINS[1].fetch_add(1, Relaxed);
            return None;
        };
        Some(buffer)
    } else {
        None
    };
    TWINS[0].fetch_add(1, Relaxed);
    let made = if pages.is_some() { HostTexture::at_handle } else { HostTexture::own };
    Some(std::sync::Arc::new(Twin {
        colour: std::sync::Arc::new(made(texture, UNORDERED_ACCESS)),
        through,
        plane: std::sync::OnceLock::new(),
        plane_desc: plane_format.map(|format| ResourceDesc { format, ..d }),
        views: TwinViews::default(),
        used: std::sync::atomic::AtomicU64::new(0),
        pages,
    }))
}

pub(crate) fn family(format: u32) -> u32 {
    const FAMILIES: [(u32, u32); 22] = [
        (1, 4),
        (5, 8),
        (9, 14),
        (15, 18),
        (19, 22),
        (23, 25),
        (27, 32),
        (33, 38),
        (39, 43),
        (44, 47),
        (48, 52),
        (53, 59),
        (60, 65),
        (70, 72),
        (73, 75),
        (76, 78),
        (79, 81),
        (82, 84),
        (90, 91),
        (92, 93),
        (94, 96),
        (97, 99),
    ];
    match format {
        87 => 90,
        88 => 92,
        f => FAMILIES
            .iter()
            .find(|&&(first, last)| (first..=last).contains(&f))
            .map_or(f, |&(first, _)| first),
    }
}

pub(crate) const SRGB: [(u32, u32); 3] = [(29, 28), (91, 87), (93, 88)];

pub(crate) fn view_format(this: This) -> Option<u32> {
    let host = host_resource(this)?;
    let own = pc_format(resource(this).desc.format);
    let format = unsafe { host.GetDesc() }.Format.0 as u32;
    (format != own && format != target_format(own)).then_some(own)
}

pub(crate) const DEPTH_FORMATS: [(u32, u32); 4] = [(20, 19), (40, 39), (45, 44), (55, 53)];

fn mip_count(desc: &ResourceDesc) -> u32 {
    let depth = if desc.dimension == TEXTURE_3D {
        u64::from(desc.depth_or_array_size)
    } else {
        1
    };
    match desc.mip_levels {
        0 => {
            64 - desc
                .width
                .max(u64::from(desc.height))
                .max(depth)
                .max(1)
                .leading_zeros()
        }
        n => u32::from(n),
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PlacedFootprint {
    pub(crate) offset: u64,
    format: u32,
    width: u32,
    height: u32,
    depth: u32,
    row_pitch: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct ReadbackRows {
    pub(crate) row: usize,
    first_line: usize,
    column: usize,
    rows: usize,
    slices: usize,
    slice_rows: usize,
    host_pitch: usize,
    title_pitch: usize,
}

impl ReadbackRows {
    pub(crate) fn offsets(self) -> impl Iterator<Item = (usize, usize)> {
        (0..self.slices).flat_map(move |slice| {
            (0..self.rows).map(move |line| {
                let index = self.first_line + slice * self.slice_rows + line;
                (index * self.host_pitch + self.column, index * self.title_pitch + self.column)
            })
        })
    }

    fn last_line(self) -> usize {
        self.first_line + (self.slices - 1) * self.slice_rows + self.rows - 1
    }

    pub(crate) fn span(self) -> usize {
        self.last_line() * self.title_pitch + self.column + self.row
    }

    pub(crate) fn host_span(self) -> usize {
        self.last_line() * self.host_pitch + self.column + self.row
    }
}

impl PlacedFootprint {
    pub(crate) fn bytes(&self) -> Option<u64> {
        let (element, block) = element(self.format)?;
        let lines = u64::from(self.height).div_ceil(block) * u64::from(self.depth);
        let last = u64::from(self.width).div_ceil(block) * element;
        Some(u64::from(self.row_pitch) * lines.saturating_sub(1) + last)
    }

    pub(crate) fn row_pitch(&self) -> u32 {
        self.row_pitch
    }

    pub(crate) fn host_rows(&self, [x, y, z]: [u32; 3], [w, h, d]: [u32; 3]) -> Option<(PlacedFootprint, u64, ReadbackRows)> {
        let (element, block) = element(self.format)?;
        if w == 0
            || h == 0
            || d == 0
            || z.checked_add(d)? > self.depth
            || !u64::from(x).is_multiple_of(block)
            || !u64::from(y).is_multiple_of(block)
            || u64::from(x.checked_add(w)?).div_ceil(block) > u64::from(self.width).div_ceil(block)
            || u64::from(y.checked_add(h)?).div_ceil(block) > u64::from(self.height).div_ceil(block)
        {
            return None;
        }
        let slice_rows = u64::from(self.height).div_ceil(block);
        let lines = slice_rows * u64::from(self.depth);
        let row = u64::from(self.width).div_ceil(block) * element;
        if lines > 1 && row > u64::from(self.row_pitch) {
            return None;
        }
        let pitch = row.max(1).next_multiple_of(256);
        let host = PlacedFootprint {
            offset: 0,
            row_pitch: u32::try_from(pitch).ok()?,
            ..*self
        };
        let size = pitch.checked_mul(lines)?;
        u64::from(self.row_pitch).checked_mul(lines)?;
        let rows = ReadbackRows {
            row: (u64::from(w).div_ceil(block) * element) as usize,
            first_line: (u64::from(z) * slice_rows + u64::from(y) / block) as usize,
            column: (u64::from(x) / block * element) as usize,
            rows: u64::from(h).div_ceil(block) as usize,
            slices: d as usize,
            slice_rows: slice_rows as usize,
            host_pitch: pitch as usize,
            title_pitch: self.row_pitch as usize,
        };
        Some((host, size, rows))
    }
}
const _: () = assert!(size_of::<PlacedFootprint>() == 32);

const NO_FOOTPRINT: PlacedFootprint = PlacedFootprint {
    offset: u64::MAX,
    format: 0,
    width: 0,
    height: 0,
    depth: 0,
    row_pitch: 0,
};

fn subresource(desc: &ResourceDesc, index: u32) -> Option<(PlacedFootprint, u32, u64)> {
    const PITCH: u64 = 256;
    if desc.dimension == BUFFER {
        let footprint = PlacedFootprint {
            offset: 0,
            format: 0,
            width: u32::try_from(desc.width).ok()?,
            height: 1,
            depth: 1,
            row_pitch: u32::try_from(desc.width.next_multiple_of(PITCH)).ok()?,
        };
        return (index == 0).then_some((footprint, 1, desc.width));
    }
    let mips = mip_count(desc);
    let slices = if desc.dimension == TEXTURE_3D {
        1
    } else {
        u32::from(desc.depth_or_array_size).max(1)
    };
    let (mip, slice) = (index % mips, index / mips);
    if slice >= slices {
        return None;
    }
    let (element, block) = element(desc.format)?;
    let width = (desc.width >> mip).max(1).next_multiple_of(block);
    let height = (u64::from(desc.height) >> mip)
        .max(1)
        .next_multiple_of(block);
    let depth = if desc.dimension == TEXTURE_3D {
        (u32::from(desc.depth_or_array_size) >> mip).max(1)
    } else {
        1
    };
    let row_size = width / block * element;
    let footprint = PlacedFootprint {
        offset: 0,
        format: desc.format,
        width: u32::try_from(width).ok()?,
        height: u32::try_from(height).ok()?,
        depth,
        row_pitch: u32::try_from(row_size.next_multiple_of(PITCH)).ok()?,
    };
    Some((footprint, u32::try_from(height / block).ok()?, row_size))
}

pub(crate) extern "system" fn copyable_footprints(
    _: This,
    desc: *const ResourceDesc,
    first: u32,
    count: u32,
    base: u64,
    layouts: *mut PlacedFootprint,
    rows: *mut u32,
    row_sizes: *mut u64,
    total: *mut u64,
) {
    const PLACEMENT: u64 = 512;
    let desc = unsafe { desc.as_ref() };
    let mut end = base;
    let mut known = desc.is_some();
    for i in 0..count {
        let one = desc.and_then(|d| subresource(d, first + i));
        let (layout, row_count, row_size) = match one {
            Some((mut footprint, row_count, row_size)) => {
                footprint.offset = end.next_multiple_of(PLACEMENT);
                let pitch = u64::from(footprint.row_pitch);
                let lines = u64::from(row_count) * u64::from(footprint.depth);
                end = footprint.offset + pitch * lines.saturating_sub(1) + row_size;
                (footprint, row_count, row_size)
            }
            None => {
                known = false;
                (NO_FOOTPRINT, u32::MAX, u64::MAX)
            }
        };
        let i = i as usize;
        unsafe {
            if !layouts.is_null() {
                layouts.add(i).write(layout);
            }
            if !rows.is_null() {
                rows.add(i).write(row_count);
            }
            if !row_sizes.is_null() {
                row_sizes.add(i).write(row_size);
            }
        }
    }
    if !known {
        tracing::warn!(?desc, "no footprint for this resource");
    }
    if !total.is_null() {
        unsafe { total.write(if known { end - base } else { u64::MAX }) };
    }
}

pub(crate) extern "system" fn allocation_info(
    out: *mut AllocationInfo,
    _: This,
    _visible: u32,
    count: u32,
    descs: *const ResourceDesc,
) -> *mut AllocationInfo {
    let descs = if descs.is_null() {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(descs, count as usize) }
    };
    unsafe { out.write(place(descs.iter().copied(), |_, _| ())) };
    out
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct ResourceDesc1 {
    dimension: u32,
    alignment: u64,
    width: u64,
    height: u32,
    depth_or_array_size: u16,
    mip_levels: u16,
    format: u32,
    sample_count: u32,
    sample_quality: u32,
    layout: u32,
    flags: u32,
    mip_region: [u32; 3],
}
const _: () = assert!(size_of::<ResourceDesc1>() == 64);
const _: () = assert!(std::mem::offset_of!(ResourceDesc1, mip_region) == 52);

impl ResourceDesc1 {
    fn plain(&self) -> ResourceDesc {
        ResourceDesc {
            dimension: self.dimension,
            alignment: self.alignment,
            width: self.width,
            height: self.height,
            depth_or_array_size: self.depth_or_array_size,
            mip_levels: self.mip_levels,
            format: self.format,
            sample_count: self.sample_count,
            sample_quality: self.sample_quality,
            layout: self.layout,
            flags: self.flags,
        }
    }
}

fn newer_descs(descs: *const ResourceDesc1, count: u32, stride: usize) -> impl Iterator<Item = ResourceDesc> {
    let count = if descs.is_null() { 0 } else { count as usize };
    (0..count).map(move |i| {
        unsafe { descs.cast::<u8>().add(i * stride).cast::<ResourceDesc1>().read_unaligned() }.plain()
    })
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AllocationInfo1 {
    offset: u64,
    alignment: u64,
    size: u64,
}

pub(crate) extern "system" fn allocation_info2(
    out: *mut AllocationInfo,
    _: This,
    _visible: u32,
    count: u32,
    descs: *const ResourceDesc1,
    each: *mut AllocationInfo1,
) -> *mut AllocationInfo {
    let total = place(newer_descs(descs, count, size_of::<ResourceDesc1>()), |i, info| {
        if !each.is_null() {
            unsafe { each.add(i).write(info) };
        }
    });
    unsafe { out.write(total) };
    out
}

fn place(
    descs: impl Iterator<Item = ResourceDesc>,
    mut each: impl FnMut(usize, AllocationInfo1),
) -> AllocationInfo {
    let mut total = AllocationInfo {
        size: 0,
        alignment: KIB_64,
    };
    for (i, desc) in descs.enumerate() {
        let Some(one) = footprint(&desc) else {
            tracing::warn!(?desc, "no size for this resource");
            each(
                i,
                AllocationInfo1 {
                    offset: u64::MAX,
                    alignment: 0,
                    size: u64::MAX,
                },
            );
            return AllocationInfo {
                size: u64::MAX,
                alignment: 0,
            };
        };
        tracing::trace!(?desc, ?one, "allocation info");
        let offset = total.size.next_multiple_of(one.alignment);
        each(
            i,
            AllocationInfo1 {
                offset,
                alignment: one.alignment,
                size: one.size,
            },
        );
        total.size = offset + one.size;
        total.alignment = total.alignment.max(one.alignment);
    }
    total
}

pub(crate) struct Memory {
    ptr: NonNull<u8>,
    of: Source,
}

enum Source {
    Title(u64),
    Room(#[allow(dead_code)] crate::tape::Room),
}

pub type AllocRoutine = extern "system" fn(usize, u64) -> *mut c_void;
pub type FreeRoutine = extern "system" fn(*mut c_void, u64);
static ALLOCATOR: std::sync::OnceLock<(AllocRoutine, FreeRoutine)> = std::sync::OnceLock::new();

pub fn use_allocator(alloc: AllocRoutine, free: FreeRoutine) {
    let _ = ALLOCATOR.set((alloc, free));
}

fn resource_attributes(info: AllocationInfo, heap_kind: u32) -> u64 {
    const GRAPHICS_ALLOCATOR: u64 = 128 << 16;
    const DEFAULT_HEAP: u32 = 1;
    let pages: u64 = if info.size >= 2 << 20 { 2 } else { 1 };
    let memory: u64 = if heap_kind == DEFAULT_HEAP { 1 } else { 3 };
    let alignment = u64::from(info.alignment.max(1).trailing_zeros());
    GRAPHICS_ALLOCATOR | pages << 14 | alignment << 24 | memory << 29
}

impl Memory {
    fn for_resource(info: AllocationInfo, heap_kind: u32) -> Result<Memory, HRESULT> {
        let Some(&(alloc, _)) = ALLOCATOR.get() else {
            return Memory::new(info);
        };
        let layout = Layout::from_size_align(info.size as usize, info.alignment as usize)
            .map_err(|_| E_INVALIDARG)?;
        let attributes = resource_attributes(info, heap_kind);
        let ptr =
            NonNull::new(alloc(layout.size(), attributes).cast::<u8>()).ok_or(E_OUTOFMEMORY)?;
        unsafe { ptr.as_ptr().write_bytes(0, layout.size()) };
        crate::tape::of_the_title(ptr, info.size);
        Ok(Memory { ptr, of: Source::Title(attributes) })
    }

    pub(crate) fn zeroed(size: u64, alignment: u64) -> Result<Memory, HRESULT> {
        Memory::new(AllocationInfo { size, alignment })
    }

    pub(crate) fn address(&self) -> u64 {
        self.ptr.as_ptr() as u64
    }

    fn new(info: AllocationInfo) -> Result<Memory, HRESULT> {
        let layout = usize::try_from(info.size)
            .ok()
            .zip(usize::try_from(info.alignment).ok())
            .filter(|&(size, _)| size > 0)
            .and_then(|(size, align)| Layout::from_size_align(size, align).ok())
            .ok_or(E_INVALIDARG)?;
        let room = crate::tape::Room::zeroed(layout).ok_or(E_OUTOFMEMORY)?;
        let ptr = room.start();
        if info.size >= 32 << 20 {
            tracing::debug!(mb = info.size >> 20, at = ?ptr, "memory for the title from our allocator (a heap or a descriptor heap)");
        }
        Ok(Memory { ptr, of: Source::Room(room) })
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        if let (Source::Title(attributes), Some(&(_, free))) = (&self.of, ALLOCATOR.get()) {
            crate::tape::given_back(self.ptr);
            free(self.ptr.as_ptr().cast(), *attributes);
        }
    }
}

#[repr(C)]
struct Heap {
    object: Object,
    desc: HeapDesc,
    memory: Memory,
}

pub(crate) extern "system" fn create_heap(
    _: This,
    desc: *const HeapDesc,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    let Some(&desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    tracing::debug!(
        size = desc.size,
        kind = desc.properties.kind,
        flags = format_args!("{:#x}", desc.flags),
        "heaps: the title makes one"
    );
    if desc.alignment != 0 && !desc.alignment.is_power_of_two() {
        return E_INVALIDARG;
    }
    let info = AllocationInfo {
        size: desc.size,
        alignment: desc.alignment.max(KIB_64),
    };
    let memory = match Memory::new(info) {
        Ok(memory) => memory,
        Err(hr) => return hr,
    };
    let heap = Box::new(Heap {
        object: Object::new(&HEAP_FUNCTIONS),
        desc,
        memory,
    });
    object::hand_out(HEAP, heap, iid, &HEAP_IIDS, out)
}

extern "system" fn heap_query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    object::answer(HEAP, iid, object::is(iid, &HEAP_IIDS).then_some(this), out)
}
extern "system" fn heap_release(this: This) -> u32 {
    object::release_boxed::<Heap>(this)
}
extern "system" fn heap_desc(this: This, out: *mut HeapDesc) {
    if !out.is_null() {
        unsafe { out.write((*this.cast::<Heap>()).desc) };
    }
}

enum Backing {
    Committed(Memory),
    Placed { heap: This, offset: u64 },
    Address(*mut u8),
    Handle(u64),
}

impl Backing {
    fn is_given_by_the_title(&self) -> bool {
        matches!(self, Backing::Committed(Memory { of: Source::Title(_), .. }))
    }
}

impl Drop for Backing {
    fn drop(&mut self) {
        if let Backing::Placed { heap, .. } = *self {
            object::release_boxed_held::<Heap, ()>(heap, || ());
        }
    }
}

#[repr(C)]
struct Resource {
    object: Object,
    desc: ResourceDesc,
    heap: HeapProperties,
    heap_flags: u32,
    backing: Backing,
    host: Hosted,
    address: *mut u8,
    born: u64,
    left: std::sync::atomic::AtomicBool,
}

pub(crate) struct HostTexture {
    pub(crate) texture: windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    pub(crate) hair_trace: Option<Box<crate::diag::hair_trace::Texture>>,
    layouts: std::sync::Mutex<Layouts>,
    shape: [u32; 3],
    size: [u32; 2],
    bytes: u64,
    flags: u32,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    filled: bool,
    fed: std::sync::atomic::AtomicBool,
    #[cfg(feature = "diagnostics")]
    list_wrote: std::sync::atomic::AtomicBool,
    casts: Box<[u32]>,
    cast_viewed: std::sync::atomic::AtomicBool,
    rest: Option<u32>,
    own_priority: bool,
    shared: bool,
    seat: Option<crate::memory::alias_pool::seats::Seat>,
    keeps_on_shared_pages: bool,
    stated_before: std::sync::atomic::AtomicBool,
    keeper: std::sync::atomic::AtomicBool,
    history_on_card: bool,
    touch: crate::memory::alias_pool::rules::Touch,
    lowered: cold::Lowered,
    shown: std::sync::atomic::AtomicU64,
    reads_through: std::sync::atomic::AtomicBool,
    named_in: std::sync::atomic::AtomicU64,
    taken_again: std::sync::atomic::AtomicBool,
    in_the_middle: std::sync::atomic::AtomicU8,
}

const FILLED_ONCE: u8 = 1;
const GOES_ASIDE: u8 = 2;
const SAID_TO_STAY: u8 = 4;

pub(crate) struct Layouts {
    all: u32,
    each: Vec<u32>,
}

impl Layouts {
    pub(crate) fn all_in(layout: u32) -> Layouts {
        Layouts { all: layout, each: Vec::new() }
    }

    pub(crate) fn one(&self) -> Option<u32> {
        self.each.is_empty().then_some(self.all)
    }

    pub(crate) fn at(&self, index: u32) -> Option<u32> {
        self.one().or_else(|| self.each.get(index as usize).copied())
    }

    pub(crate) fn state(&mut self, shape: [u32; 3], sub: [u32; 6], layout: u32) {
        let [mips, slices, planes] = shape;
        if sub[1] == 0 && sub[0] == u32::MAX {
            self.all = layout;
            self.each.clear();
            return;
        }
        if self.each.is_empty() {
            if self.all == layout {
                return;
            }
            self.each = vec![self.all; (mips * slices * planes) as usize];
        }
        if sub[1] == 0 {
            if let Some(l) = self.each.get_mut(sub[0] as usize) {
                *l = layout;
            }
        } else {
            for plane in sub[4]..sub[4].saturating_add(sub[5]).min(planes) {
                for slice in sub[2]..sub[2].saturating_add(sub[3]).min(slices) {
                    for mip in sub[0]..sub[0].saturating_add(sub[1]).min(mips) {
                        self.each[(mip + slice * mips + plane * mips * slices) as usize] = layout;
                    }
                }
            }
        }
        if self.each.iter().all(|&l| l == layout) {
            self.all = layout;
            self.each.clear();
        }
    }
}

#[cfg(test)]
mod layout_tests {
    use super::Layouts;
    use crate::submission::barriers::WHOLE;

    #[test]
    fn stated_ranges_match_barrier_membership_even_when_ends_overflow() {
        const M: u32 = u32::MAX;
        let shape = [4, 3, 2];
        for sub in [
            [2, M, 1, M, 1, M],
            [2, M, 0, 1, 0, 1],
            [0, 1, 1, M, 0, 1],
            [0, 1, 0, 1, 1, M],
            [3, M - 1, 2, M - 1, 0, 2],
            [M, 2, 0, 3, 0, 2],
            [0, 4, M, 2, 0, 2],
            [0, 4, 0, 3, M, 2],
            [0, 4, 0, 0, 0, 2],
            [0, 4, 0, 3, 0, 0],
            [23, 0, M, M, M, M],
            [24, 0, 0, 0, 0, 0],
            [0, M, 0, M, 0, M],
            WHOLE,
        ] {
            let mut layouts = Layouts {
                all: 3,
                each: Vec::new(),
            };
            layouts.state(shape, sub, 7);
            for i in 0..24 {
                let changed = layouts.each.get(i as usize).copied().unwrap_or(layouts.all) == 7;
                assert_eq!(
                    changed,
                    crate::host::range_names(sub, shape, i),
                    "{sub:?} at {i}"
                );
                if sub == [2, M, 1, M, 1, M] {
                    assert_eq!(changed, [18, 19, 22, 23].contains(&i));
                }
            }
        }
    }

    #[test]
    fn flat_and_whole_updates_return_to_a_single_layout() {
        let mut layouts = Layouts {
            all: 0,
            each: Vec::new(),
        };
        let shape = [4, 3, 2];
        layouts.state(shape, [7, 0, 0, 0, 0, 0], 1);
        assert_eq!(layouts.each[7], 1);
        assert_eq!(layouts.one(), None);
        layouts.state(shape, WHOLE, 2);
        assert!(layouts.each.is_empty());
        assert_eq!(layouts.one(), Some(2));
        layouts.state(shape, [0, 4, 0, 3, 0, 2], 3);
        assert!(layouts.each.is_empty());
        assert_eq!(layouts.all, 3);
    }
}

pub(crate) type Made = (std::sync::Arc<HostTexture>, Option<std::sync::Arc<Twin>>);

struct Hosted {
    made: std::sync::Mutex<Option<Made>>,
    unmade: std::sync::Mutex<Layouts>,
    clear: Option<[u32; 5]>,
    refused: crate::memory::ask_again::Refusal,
    placed: std::sync::atomic::AtomicBool,
    placed_aliases: std::sync::OnceLock<std::sync::Mutex<Vec<std::sync::Arc<PlacedEntry>>>>,
    evented: std::sync::atomic::AtomicBool,
    host_written: std::sync::atomic::AtomicBool,
    locked: std::sync::atomic::AtomicBool,
    casts: Box<[u32]>,
    used: std::sync::atomic::AtomicU64,
    trimmed: std::sync::atomic::AtomicU64,
    back: std::sync::atomic::AtomicBool,
}

impl Hosted {
    fn layout_to_make_in(&self) -> Option<u32> {
        let unmade = self.unmade.lock().unwrap_or_else(|e| e.into_inner());
        unmade.one().or_else(|| self.refused.overdue().then_some(unmade.all))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Creation {
    Address,
    Committed,
    Heap,
    PlacedView,
}

impl Creation {
    pub(crate) fn index(self) -> usize {
        self as usize
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Creation::Address => "the title's object at an address",
            Creation::Committed => "committed",
            Creation::Heap => "placed in a heap",
            Creation::PlacedView => "made for placed views at an object's memory",
        }
    }
}

pub(crate) fn creation(this: This) -> Creation {
    let r = resource(this);
    match r.backing {
        Backing::Committed(_) => Creation::Committed,
        Backing::Placed { .. } => Creation::Heap,
        Backing::Address(_) if r.host.placed.load(std::sync::atomic::Ordering::Relaxed) => Creation::PlacedView,
        Backing::Address(_) | Backing::Handle(_) => Creation::Address,
    }
}

pub(crate) fn evented(this: This) -> bool {
    !this.is_null() && resource(this).host.evented.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn addressed(this: This) -> bool {
    !this.is_null() && matches!(resource(this).backing, Backing::Address(_)) && creation(this) == Creation::Address
}

fn evented_from_creation(this: This, kind: Creation) {
    use std::sync::atomic::Ordering::Relaxed;
    if this.is_null() {
        return;
    }
    let r = resource(this);
    if r.desc.dimension == BUFFER {
        return;
    }
    crate::textures::events::object_created(this, kind);
    if !fills(&r.desc) {
        return;
    }
    r.host.evented.store(true, Relaxed);
    if kind != Creation::Address {
        return;
    }
    let address = r.data() as u64;
    let size = footprint(&r.desc).map_or(0, |f| f.size);
    for entry in placed_at(address) {
        let Some(p) = entry.get() else { continue };
        if !within(p, size) {
            continue;
        }
        resource(p).host.evented.store(true, Relaxed);
        if let Some(host) = host_copy_made(p) {
            crate::textures::events::object_made(p, &host);
        }
    }
}

fn within(placed: This, size: u64) -> bool {
    footprint(&resource(placed).desc).is_some_and(|f| f.size <= size)
}

const COLD_MS: u64 = 10_000;
const COLD_FRAMES: u64 = 120;
const GIVE_BACK_MOST: usize = 64;

static GIVEN_BACK: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

pub(crate) fn give_back_pass(goal: u64) -> [u64; 5] {
    use std::sync::atomic::Ordering::Relaxed;
    let pool = crate::memory::regions::pool_ranges();
    let (mut alike, mut alike_bytes) = (0u64, 0u64);
    let candidates;
    let mut gone: Vec<Made> = Vec::new();
    let mut gone_bytes = 0u64;
    {
        let all = textures();
        let mut cold: Vec<(u64, usize, u64)> = Vec::new();
        for &at in all.objects.iter() {
            let r = unsafe { &*(at as *const Resource) };
            if !made_again_whole(r, &pool) {
                continue;
            }
            let Ok(made) = r.host.made.try_lock() else { continue };
            let Some((host, None)) = made.as_ref() else { continue };
            alike += 1;
            alike_bytes += host.bytes;
            let used = last_used(r, host);
            if crate::host::long_ago(used, COLD_MS, COLD_FRAMES) {
                cold.push((used, at, host.bytes));
            }
        }
        candidates = cold.len() as u64;
        cold.sort_unstable_by_key(|c| c.0);
        for (_, at, bytes) in cold {
            if gone_bytes >= goal || gone.len() >= GIVE_BACK_MOST {
                break;
            }
            let r = unsafe { &*(at as *const Resource) };
            let Ok(mut made) = r.host.made.try_lock() else { continue };
            if !matches!(made.as_ref(), Some((host, None)) if !copy_held(host)) {
                continue;
            }
            if let Some(m) = made.take() {
                gone_bytes += bytes;
                gone.push(m);
            }
        }
    }
    let n = gone.len() as u64;
    GIVEN_BACK[0].fetch_add(n, Relaxed);
    GIVEN_BACK[1].fetch_add(gone_bytes, Relaxed);
    for m in gone {
        crate::host::retire(m);
    }
    [n, gone_bytes, alike, alike_bytes, candidates]
}

fn made_again_whole(r: &Resource, pool: &[(usize, usize)]) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    if !fills(&r.desc) || !r.host.evented.load(Relaxed) || r.host.host_written.load(Relaxed) || r.host.placed.load(Relaxed)
    {
        return false;
    }
    match r.backing {
        Backing::Handle(_) => false,
        Backing::Address(a) => !pool.iter().any(|&(s, e)| s <= a as usize && (a as usize) < e),
        _ => true,
    }
}

fn copy_held(host: &std::sync::Arc<HostTexture>) -> bool {
    std::sync::Arc::strong_count(host) > 1 || crate::host::references(&host.texture) > 1
}

pub(crate) fn trim_offer(ms: u64, frames: u64, out: &mut Vec<crate::memory::card_budget::trim::Candidate>) {
    use std::sync::atomic::Ordering::Relaxed;
    let pool = crate::memory::regions::pool_ranges();
    let all = textures();
    for &at in all.objects.iter() {
        let r = unsafe { &*(at as *const Resource) };
        if !made_again_whole(r, &pool) {
            continue;
        }
        if !crate::host::long_ago(r.host.used.load(Relaxed), ms, frames) {
            continue;
        }
        let Ok(made) = r.host.made.try_lock() else { continue };
        let Some((host, None)) = made.as_ref().filter(|(host, _)| host.own_priority) else { continue };
        let used = last_used(r, host);
        if !crate::host::long_ago(used, ms, frames) {
            continue;
        }
        out.push(crate::memory::card_budget::trim::Candidate {
            kind: crate::memory::card_budget::trim::Kind::Texture,
            key: [at as u64, 0],
            used,
            bytes: host.bytes,
            held: copy_held(host),
            back: r.host.back.load(Relaxed),
        });
    }
}

pub(crate) fn trim_let_go(chosen: &[crate::memory::card_budget::trim::Candidate]) -> crate::memory::card_budget::trim::Gone {
    use std::sync::atomic::Ordering::Relaxed;
    let pool = crate::memory::regions::pool_ranges();
    let now = crate::host::moment().max(1);
    let mut gone = crate::memory::card_budget::trim::Gone::none();
    let all = textures();
    for c in chosen {
        let at = c.key[0] as usize;
        if !all.objects.contains(&at) {
            continue;
        }
        let r = unsafe { &*(at as *const Resource) };
        if !made_again_whole(r, &pool) {
            continue;
        }
        let Ok(mut made) = r.host.made.try_lock() else { continue };
        if !matches!(made.as_ref(), Some((host, None)) if !copy_held(host) && last_used(r, host) == c.used) {
            continue;
        }
        if let Some(m) = made.take() {
            r.host.trimmed.store(now, Relaxed);
            gone.push(m.0.bytes, m);
        }
    }
    gone
}

pub(crate) fn given_back() -> [u64; 2] {
    std::array::from_fn(|i| GIVEN_BACK[i].load(std::sync::atomic::Ordering::Relaxed))
}

pub(crate) fn living(all: &mut crate::memory::host_pools::Living) {
    let textures = textures();
    for &at in &textures.objects {
        let r = unsafe { &*(at as *const Resource) };
        let Ok(made) = r.host.made.try_lock() else { continue };
        let Some((host, twin)) = made.as_ref() else { continue };
        let twin = twin.as_ref();
        let own = Some(host).filter(|h| h.own_priority);
        for h in own.into_iter().chain(twin.map(|t| &t.colour)).chain(twin.and_then(|t| t.plane_if_made())) {
            all.add(&h.texture, h.bytes);
        }
    }
}

pub(crate) static COPIES_MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

struct Textures {
    objects: std::collections::BTreeSet<usize>,
    anchors: std::collections::BTreeMap<u64, usize>,
}

impl Textures {
    fn anchor(&mut self, address: u64) {
        *self.anchors.entry(address).or_default() += 1;
    }

    fn last_anchor_gone(&mut self, address: u64) -> bool {
        let std::collections::btree_map::Entry::Occupied(mut owners) = self.anchors.entry(address) else {
            return false;
        };
        *owners.get_mut() -= 1;
        if *owners.get() > 0 {
            return false;
        }
        owners.remove();
        true
    }
}

static TEXTURES: std::sync::Mutex<Textures> = std::sync::Mutex::new(Textures {
    objects: std::collections::BTreeSet::new(),
    anchors: std::collections::BTreeMap::new(),
});

fn textures() -> std::sync::MutexGuard<'static, Textures> {
    TEXTURES.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn every_texture() -> Vec<usize> {
    textures().objects.iter().copied().collect()
}

fn drop_evict() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_PLACED_DROP_EVICT").ok().is_none_or(|v| !matches!(v.trim(), "0" | "off" | "false"));
        tracing::info!(
            on,
            "placed textures: the textures made for views of a title texture's memory are {} (COROQ_PLACED_DROP_EVICT)",
            if on {
                "let go once the last title texture there is released"
            } else {
                "kept after the title's textures there are released"
            }
        );
        on
    })
}

static TARGETS_AT: std::sync::RwLock<std::collections::BTreeMap<u64, usize>> =
    std::sync::RwLock::new(std::collections::BTreeMap::new());

fn current_target(
    targets: &std::collections::BTreeMap<u64, usize>,
    address: u64,
) -> Option<(This, Option<std::sync::Arc<PlacedEntry>>)> {
    let Some(&this) = targets.get(&address) else {
        crate::submission::list::looked_for_at(address);
        return None;
    };
    let this = this as This;
    if !made_for_views(this) {
        return Some((this, None));
    }
    Some((this, Some(placed_entry_of(address, this)?)))
}

fn placed_entry_of(address: u64, this: This) -> Option<std::sync::Arc<PlacedEntry>> {
    let map = PLACED_TEXTURES.read().unwrap_or_else(|e| e.into_inner());
    map.get(&address)?.values().find(|entry| entry.get() == Some(this)).cloned()
}

pub(crate) fn alias_of(this: This) -> Option<This> {
    use std::sync::atomic::Ordering::Relaxed;
    if this.is_null() {
        return None;
    }
    let r = resource(this);
    if !r.host.placed.load(Relaxed) || !fills(&r.desc) || !one_texture(&r.desc) {
        return None;
    }
    let (other, pin) = {
        let targets = TARGETS_AT.read().unwrap_or_else(|e| e.into_inner());
        let (other, pin) = current_target(&targets, r.data() as u64)?;
        if !same_shape(&resource(other).desc, &r.desc) {
            return None;
        }
        (other, pin)
    };
    if let Some(pin) = pin {
        let aliases = r.host.placed_aliases.get_or_init(Default::default);
        let mut aliases = aliases.lock().unwrap_or_else(|e| e.into_inner());
        if !aliases.iter().any(|old| std::sync::Arc::ptr_eq(old, &pin)) {
            aliases.push(pin);
        }
    }
    Some(other)
}

pub(crate) fn readback_writer(source: This, reader: This) -> Option<std::sync::Arc<HostTexture>> {
    let all = textures();
    if !all.objects.contains(&(source as usize)) {
        return None;
    }
    let written = &resource(source).desc;
    let read = &resource(reader).desc;
    if fills(written) || !one_texture(read) || !same_shape(written, read) {
        return None;
    }
    host_copy_made(source)
}

fn one_texture(d: &ResourceDesc) -> bool {
    d.dimension != BUFFER && d.mip_levels >= 1 && d.depth_or_array_size >= 1 && d.sample_count <= 1
}

fn same_shape(written: &ResourceDesc, read: &ResourceDesc) -> bool {
    const DEPTH: u32 = 0x2;
    one_texture(written)
        && written.dimension == read.dimension
        && written.width == read.width
        && written.height == read.height
        && written.mip_levels == read.mip_levels
        && written.depth_or_array_size == read.depth_or_array_size
        && written.flags & DEPTH == 0
        && target_format(written.format) == written.format
        && element(written.format).is_some_and(|e| e.1 == 1 && Some(e) == element(read.format))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Left {
    Shape,
    NotCastable,
}

pub(crate) fn cast_at(
    address: u64,
    desc: &[u32; 14],
    format: u32,
) -> Option<Result<(This, std::sync::Arc<HostTexture>), Left>> {
    let read = unsafe { desc.as_ptr().cast::<ResourceDesc>().read_unaligned() };
    let (written, placed) = {
        let (written, placed) = target_at(address)?;
        let w = &resource(written).desc;
        if !crate::textures::views::format::pair(w.format, format) {
            return None;
        }
        if !fills(&read) || !one_texture(&read) || !same_shape(w, &read) {
            return Some(Err(Left::Shape));
        }
        (written, placed)
    };
    match hosted(written, true) {
        Some((copy, _)) if copy.casts().contains(&format) => {
            if let Some(entry) = placed {
                placed_pin(entry)?;
            }
            Some(Ok((written, copy)))
        }
        _ => Some(Err(Left::NotCastable)),
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn trace_address(this: This) -> u64 {
    resource(this).data() as u64
}

#[cfg(feature = "diagnostics")]
pub(crate) fn trace_placed(
    address: u64,
    desc: &[u32; 14],
    shown: usize,
) -> Option<(usize, bool, std::sync::Arc<HostTexture>)> {
    use windows::core::Interface;
    let matches = |object: usize, placed| {
        let made = resource(object as This).host.made.try_lock().ok()?;
        let copy = made.as_ref()?.0.clone();
        (copy.texture.as_raw() as usize == shown).then_some((object, placed, copy))
    };
    {
        let targets = TARGETS_AT.read().unwrap_or_else(|e| e.into_inner());
        if let Some(&object) = targets.get(&address)
            && let Some(found) = matches(object, false)
        {
            return Some(found);
        }
    }
    let entry = PLACED_TEXTURES
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(&address)
        .and_then(|entries| entries.get(&placed_desc_key(desc)))
        .cloned()?;
    matches(entry.get()? as usize, true)
}

pub(crate) fn made_for_views(this: This) -> bool {
    !this.is_null() && resource(this).host.placed.load(std::sync::atomic::Ordering::Relaxed)
}

fn fills(desc: &ResourceDesc) -> bool {
    const TARGET_DEPTH_UNORDERED: u32 = 0x7;
    desc.dimension != BUFFER && desc.flags & TARGET_DEPTH_UNORDERED == 0
}

pub(crate) fn title_fills(this: This) -> bool {
    !this.is_null() && fills(&resource(this).desc)
}

pub(crate) fn follow_locks(this: This) -> bool {
    !this.is_null() && !resource(this).host.locked.swap(true, std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn lock_excluded(this: This) -> Option<&'static str> {
    const DEPTH: u32 = 0x2;
    let d = &resource(this).desc;
    if d.flags & DEPTH != 0 {
        Some("depth")
    } else if d.sample_count > 1 {
        Some("multisampled")
    } else {
        None
    }
}

pub(crate) fn shape(this: This) -> String {
    let d = &resource(this).desc;
    let dimension = match d.dimension {
        2 => "1D",
        3 => "2D",
        TEXTURE_3D => "3D",
        _ => "?",
    };
    format!(
        "{dimension} {}x{}x{} levels {} format {} flags {:#x} samples {}",
        d.width, d.height, d.depth_or_array_size, d.mip_levels, d.format, d.flags, d.sample_count
    )
}

fn split_uav_registered(this: This, desc: &ResourceDesc) -> bool {
    desc.flags & 6 == 6
        && desc.sample_count <= 1
        && twin_plane_format(desc.format).is_some()
        && crate::submission::descriptor::registered_uav(this as usize, |_| true)
}

pub(crate) fn host_waits(this: This) -> bool {
    if this.is_null() {
        return false;
    }
    let r = resource(this);
    r.desc.dimension != BUFFER
        && !r.host.refused.stands()
        && r.host.made.lock().unwrap_or_else(|e| e.into_inner()).is_none()
        && !split_uav_registered(this, &r.desc)
}

pub(crate) fn pool_key(this: This) -> Option<crate::memory::alias_pool::rules::Key> {
    let r = resource(this);
    match r.backing {
        Backing::Address(at) if !r.host.placed.load(std::sync::atomic::Ordering::Relaxed) => pool_key_of(at as usize, &r.desc),
        _ => None,
    }
}

pub(crate) fn place_of(this: This) -> u64 {
    resource(this).data() as u64
}

pub(crate) fn address_of(this: This) -> usize {
    let r = resource(this);
    match r.backing {
        Backing::Address(at) if !r.host.placed.load(std::sync::atomic::Ordering::Relaxed) => at as usize,
        _ => 0,
    }
}

fn pool_key_of(at: usize, d: &ResourceDesc) -> Option<crate::memory::alias_pool::rules::Key> {
    if at == 0 {
        return None;
    }
    let range = crate::memory::regions::pool_range_of(at)?;
    Some(crate::memory::alias_pool::rules::Key {
        offset: at - range.0,
        shape: [
            d.width,
            u64::from(d.height),
            u64::from(d.depth_or_array_size),
            u64::from(d.mip_levels),
            u64::from(d.format),
            u64::from(d.flags),
        ],
    })
}

fn hosted(this: This, make: bool) -> Option<Made> {
    use std::sync::atomic::Ordering::Relaxed;
    let r = resource(this);
    if r.desc.dimension == BUFFER {
        return None;
    }
    if make {
        crate::host::note_used(&r.host.used);
    }
    let mut made = r.host.made.lock().unwrap_or_else(|e| e.into_inner());
    if made.is_none() {
        if !make {
            return None;
        }
        let layout = r.host.layout_to_make_in()?;
        if !r.host.refused.asks() {
            return None;
        }
        let clear = r
            .host
            .clear
            .as_ref()
            .map_or(std::ptr::null(), |c| std::ptr::from_ref(c).cast::<c_void>());
        let open = crate::submission::barriers::unordered_layout(layout);
        let layout = crate::submission::barriers::made_in(layout, r.desc.flags & 6 == 6);
        let at = match r.backing {
            Backing::Address(at) if !r.host.placed.load(Relaxed) => at as usize,
            _ => 0,
        };
        let touch = crate::memory::alias_pool::rules::now();
        let mut kept_out = crate::memory::alias_pool::rules::at_making(at, pool_key_of(at, &r.desc));
        let keeps = kept_out.is_some();
        if keeps
            && crate::memory::alias_pool::seats::lets_a_keeper_in(at, r.desc.flags)
            && let Some(kept) = kept_out.take()
        {
            kept.let_go();
        }
        let (texture, casts, on_card, shared, seat) =
            match host_texture(&r.desc, layout, clear, Some(&r.host.casts), if kept_out.is_some() { 0 } else { at }) {
                Ok(made) => made,
                Err(code) => {
                    if let Some(kept) = kept_out {
                        kept.let_go();
                    }
                    r.host.refused.refused(crate::memory::ask_again::short_code(code));
                    if r.host.refused.waits() {
                        crate::submission::descriptor::ask_again(this as usize);
                    }
                    return None;
                }
            };
        r.host.refused.met();
        crate::host::name(&texture, || {
            format!(
                "title texture {this:p} {}x{} f{} flags {:#x}{}",
                r.desc.width,
                r.desc.height,
                r.desc.format,
                r.desc.flags,
                crate::device::object::title_name(this).map(|n| format!(" \"{n}\"")).unwrap_or_default()
            )
        });
        let twin = twin_texture(&r.desc, &texture, open);
        if r.desc.flags & 6 == 6 {
            tracing::debug!(
                resource = ?this,
                desc = ?r.desc,
                twin = twin.is_some(),
                "depth textures: one with unordered access made"
            );
        }
        let mut host = HostTexture::new(texture, layout);
        host.filled = fills(&r.desc);
        host.own_priority = on_card;
        host.shared = shared;
        host.keeper = std::sync::atomic::AtomicBool::new(keeps);
        host.keeps_on_shared_pages = keeps && seat.is_some();
        host.seat = seat;
        if host.keeps_on_shared_pages {
            host.stated(crate::submission::barriers::WHOLE, crate::submission::barriers::LAYOUT_UNDEFINED);
        }
        host.touch = touch;
        host.reads_through = std::sync::atomic::AtomicBool::new(
            at != 0 && crate::memory::alias_pool::rules::copy_other_layout() && crate::memory::alias_pool::read_source(at),
        );
        if let Some(kept) = kept_out {
            if on_card && kept.why == crate::memory::alias_pool::rules::Refusal::History {
                crate::memory::alias_pool::rules::history::CARD.add(host.bytes);
                host.history_on_card = true;
            }
            let offset = crate::memory::regions::pool_range_of(at).map_or(0, |range| at - range.0);
            crate::memory::alias_pool::rules::made(kept.why, host.bytes, offset, || {
                format!(
                    "title texture {this:p} at {at:#x}, {}x{}x{} {} mips f{} flags {:#x}",
                    r.desc.width, r.desc.height, r.desc.depth_or_array_size, r.desc.mip_levels, r.desc.format, r.desc.flags
                )
            });
        }
        if !casts.is_empty() {
            use crate::textures::views::format::{N, add};
            add(N::Made, 1);
            add(N::Alive, 1);
            add(N::AliveBytes, host.bytes);
            host.casts = casts;
        }
        COPIES_MADE.fetch_add(1, Relaxed);
        let trimmed = r.host.trimmed.swap(0, Relaxed);
        if trimmed != 0 {
            r.host.back.store(true, Relaxed);
            crate::memory::card_budget::trim::made_again(crate::memory::card_budget::trim::Kind::Texture, trimmed);
        }
        let host = std::sync::Arc::new(host);
        if host.keeps_on_shared_pages()
            && let Some(seat) = host.seat()
        {
            seat.taken_by(&host, host.bytes);
        }
        if r.host.evented.load(Relaxed) || r.host.locked.load(Relaxed) {
            crate::textures::events::object_made(this, &host);
        }
        *made = Some((host, twin));
        crate::submission::descriptor::texture_made(this as usize);
    }
    if make && let Some((host, _)) = made.as_ref() {
        cold::raise_again(host);
    }
    made.clone()
}

pub(crate) fn shown_again(host: &HostTexture) {
    crate::host::note_used(&host.shown);
    cold::raise_again(host);
}

fn last_used(r: &Resource, host: &HostTexture) -> u64 {
    use std::sync::atomic::Ordering::Relaxed;
    r.host.used.load(Relaxed).max(host.shown.load(Relaxed))
}

#[cfg(test)]
pub(crate) fn last_used_for_test(this: This) -> Option<u64> {
    let r = resource(this);
    let made = r.host.made.lock().unwrap_or_else(|e| e.into_inner());
    made.as_ref().map(|(host, _)| last_used(r, host))
}

pub(crate) fn host_asked_again(resource: This) -> bool {
    let all = textures();
    if !all.objects.contains(&(resource as usize)) {
        return false;
    }
    hosted(resource, true).is_none() && host_waits(resource)
}

pub(crate) fn moved_unmade(this: This, sub: [u32; 6], layout: u32) {
    if this.is_null() {
        return;
    }
    let r = resource(this);
    if r.desc.dimension != BUFFER && r.host.refused.waits() {
        r.host.unmade.lock().unwrap_or_else(|e| e.into_inner()).state(title_shape(&r.desc), sub, layout);
    }
}

fn title_shape(desc: &ResourceDesc) -> [u32; 3] {
    let slices = if desc.dimension == TEXTURE_3D { 1 } else { u32::from(desc.depth_or_array_size) };
    let planes = if twin_plane_format(desc.format).is_some() { 2 } else { 1 };
    [mip_count(desc), slices.max(1), planes]
}

pub(crate) fn host_copy_stated(resource: This) -> bool {
    let all = textures();
    all.objects.contains(&(resource as usize))
        && crate::submission::descriptor::waits(resource as usize)
        && host_waits(resource)
        && hosted(resource, true).is_some()
}

#[cfg(feature = "diagnostics")]
pub(crate) fn host_made<'a>(
    this: This,
) -> Option<&'a windows::Win32::Graphics::Direct3D12::ID3D12Resource> {
    if this.is_null() {
        return None;
    }
    let (host, _) = hosted(this, false)?;
    Some(unsafe { &*std::ptr::from_ref(&host.texture) })
}

#[cfg(feature = "diagnostics")]
pub(crate) const KINDS: [&str; 4] = ["depth", "render target", "unordered access only", "none of these"];

#[cfg(feature = "diagnostics")]
pub(crate) const SIZES: [&str; 5] = ["under 1 MiB", "1 to 4 MiB", "4 to 16 MiB", "16 to 64 MiB", "64 MiB and over"];

#[cfg(feature = "diagnostics")]
pub(crate) struct Census {
    pub(crate) counts: [u64; 10],
    pub(crate) by: [[[[u64; 2]; SIZES.len()]; KINDS.len()]; 2],
    pub(crate) unmade: [[u64; 2]; 2],
    pub(crate) largest: Vec<(u64, String)>,
    pub(crate) twins: [u64; 12],
    pub(crate) in_pool: Vec<(usize, usize, u64)>,
    pub(crate) pool_all: Vec<(usize, usize, u64, usize)>,
}

#[cfg(feature = "diagnostics")]
pub(crate) fn census() -> Census {
    use std::sync::atomic::Ordering::Relaxed;
    const EVERY: u64 = 16;
    const LARGEST: usize = 10;
    const MIB: u64 = 1 << 20;
    let mut c = Census {
        counts: [0; 10],
        by: [[[[0; 2]; SIZES.len()]; KINDS.len()]; 2],
        unmade: [[0; 2]; 2],
        largest: Vec::new(),
        twins: [0; 12],
        in_pool: Vec::new(),
        pool_all: Vec::new(),
    };
    let count = &mut c.counts;
    let mut placed_filled = 0u64;
    let pool = crate::memory::regions::pool_ranges();
    let mut sizes: Vec<(u64, usize)> = Vec::new();
    let all = textures();
    for &at in all.objects.iter() {
        let r = unsafe { &*(at as *const Resource) };
        let start = r.data() as usize;
        let place = usize::from(!(matches!(r.backing, Backing::Address(_)) && pool.iter().any(|&(s, e)| s <= start && start < e)));
        let made = r.host.made.lock().unwrap_or_else(|e| e.into_inner());
        if place == 0 {
            let kind = match r.desc.flags {
                f if f & 2 != 0 => 0,
                f if f & 1 != 0 => 1,
                f if f & 4 != 0 => 2,
                _ => 3,
            };
            let title = footprint(&r.desc).map_or(0, |f| f.size) as usize;
            c.pool_all.push((start, start + title, made.as_ref().map_or(0, |(host, _)| host.bytes), kind));
        }
        match made.as_ref() {
            Some((host, twin)) => {
                let kind = if host.filled { 4 } else { 0 };
                count[kind] += 1;
                count[kind + 1] += host.bytes + twin.as_ref().map_or(0, |t| t.colour.bytes);
                count[7] += twin.as_ref().map_or(0, |t| t.colour.bytes);
                let placed = r.host.placed.load(Relaxed);
                if placed {
                    count[6] += 1;
                }
                if placed && host.filled {
                    placed_filled += 1;
                    if placed_filled.is_multiple_of(EVERY) && !crate::textures::host_copies::committed(r.data().cast_const(), 1) {
                        count[8] += host.bytes * EVERY;
                        if crate::host::references(&host.texture) > 1 {
                            count[9] += host.bytes * EVERY;
                        }
                    }
                }
                let kind = match r.desc.flags {
                    f if f & 2 != 0 => 0,
                    f if f & 1 != 0 => 1,
                    f if f & 4 != 0 => 2,
                    _ => 3,
                };
                let size = match host.bytes {
                    b if b < MIB => 0,
                    b if b < 4 * MIB => 1,
                    b if b < 16 * MIB => 2,
                    b if b < 64 * MIB => 3,
                    _ => 4,
                };
                let cell = &mut c.by[place][kind][size];
                cell[0] += 1;
                cell[1] += host.bytes;
                sizes.push((host.bytes, at));
                if place == 0 {
                    let title = footprint(&r.desc).map_or(0, |f| f.size) as usize;
                    c.in_pool.push((start, start + title, host.bytes));
                }
                if let Some(t) = twin {
                    let mut all_bytes = t.colour.bytes;
                    c.twins[0] += 1;
                    c.twins[1] += t.colour.bytes;
                    let colour_viewed = t.views.colour.load(Relaxed);
                    if colour_viewed {
                        c.twins[6] += 1;
                        c.twins[7] += t.colour.bytes;
                    }
                    let mut plane_viewed = false;
                    if let Some(p) = t.plane_if_made() {
                        all_bytes += p.bytes;
                        c.twins[2] += 1;
                        c.twins[3] += p.bytes;
                        plane_viewed = t.views.plane.load(Relaxed);
                        if plane_viewed {
                            c.twins[8] += 1;
                            c.twins[9] += p.bytes;
                        }
                    }
                    if let Some(through) = &t.through {
                        let bytes = unsafe { through.GetDesc() }.Width.next_multiple_of(KIB_64);
                        all_bytes += bytes;
                        c.twins[4] += 1;
                        c.twins[5] += bytes;
                    }
                    if !colour_viewed && !plane_viewed {
                        c.twins[10] += 1;
                        c.twins[11] += all_bytes;
                    }
                }
            }
            None => {
                let bytes = footprint(&r.desc).map_or(0, |f| f.size);
                count[2] += 1;
                count[3] += bytes;
                c.unmade[place][0] += 1;
                c.unmade[place][1] += bytes;
            }
        }
    }
    sizes.sort_unstable_by_key(|&(bytes, _)| std::cmp::Reverse(bytes));
    for &(bytes, at) in sizes.iter().take(LARGEST) {
        let r = unsafe { &*(at as *const Resource) };
        let (width, height, slices, mips, format) = r.desc.brief();
        let start = r.data() as usize;
        let in_pool = matches!(r.backing, Backing::Address(_)) && pool.iter().any(|&(s, e)| s <= start && start < e);
        let twin = r
            .host
            .made
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|(_, t)| t.as_ref().map(|t| t.colour.bytes + t.plane_if_made().map_or(0, |p| p.bytes)));
        c.largest.push((
            bytes,
            format!(
                "{width}x{height}x{slices} {mips} mips f{format}{} flags {:#x}, {:.1} MiB{} ({:.1} MiB of title memory), {}, \
                 {} at {start:#x}",
                if r.desc.sample_count > 1 { format!(" {} samples", r.desc.sample_count) } else { String::new() },
                r.desc.flags,
                bytes as f64 / MIB as f64,
                twin.map_or(String::new(), |t| format!(" and twins {:.1} MiB", t as f64 / MIB as f64)),
                footprint(&r.desc).map_or(0, |f| f.size) as f64 / MIB as f64,
                creation(at as This).name(),
                if in_pool { "in the alias pool" } else { "outside the alias pool" },
            ),
        ));
    }
    c
}

pub(crate) static HOST_TEXTURES: [std::sync::atomic::AtomicU64; 2] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 2];

fn host_bytes(desc: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC) -> u64 {
    let Some(host) = crate::host::host() else {
        return 0;
    };
    unsafe { host.device.GetResourceAllocationInfo(0, &[desc]).SizeInBytes }
}

impl HostTexture {
    fn new(texture: windows::Win32::Graphics::Direct3D12::ID3D12Resource, layout: u32) -> HostTexture {
        let desc = crate::host::desc_of(&texture);
        let bytes = host_bytes(desc);
        HostTexture::of_bytes(texture, desc, layout, bytes)
    }

    fn of_bytes(
        texture: windows::Win32::Graphics::Direct3D12::ID3D12Resource,
        desc: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC,
        layout: u32,
        bytes: u64,
    ) -> HostTexture {
        use std::sync::atomic::Ordering::Relaxed;
        HOST_TEXTURES[0].fetch_add(1, Relaxed);
        HOST_TEXTURES[1].fetch_add(bytes, Relaxed);
        HostTexture {
            hair_trace: crate::diag::hair_trace::created(),
            layouts: std::sync::Mutex::new(Layouts { all: layout, each: Vec::new() }),
            shape: shape_of(&texture, &desc),
            size: [desc.Width as u32, desc.Height],
            texture,
            bytes,
            flags: desc.Flags.0 as u32,
            filled: false,
            fed: std::sync::atomic::AtomicBool::new(false),
            #[cfg(feature = "diagnostics")]
            list_wrote: std::sync::atomic::AtomicBool::new(false),
            casts: Box::default(),
            cast_viewed: std::sync::atomic::AtomicBool::new(false),
            rest: None,
            own_priority: false,
            shared: false,
            seat: None,
            keeps_on_shared_pages: false,
            stated_before: std::sync::atomic::AtomicBool::new(false),
            keeper: std::sync::atomic::AtomicBool::new(false),
            history_on_card: false,
            touch: crate::memory::alias_pool::rules::Touch::Unknown,
            lowered: cold::Lowered::default(),
            shown: std::sync::atomic::AtomicU64::new(0),
            reads_through: std::sync::atomic::AtomicBool::new(false),
            named_in: std::sync::atomic::AtomicU64::new(0),
            taken_again: std::sync::atomic::AtomicBool::new(false),
            in_the_middle: std::sync::atomic::AtomicU8::new(0),
        }
    }

    pub(crate) fn own(texture: windows::Win32::Graphics::Direct3D12::ID3D12Resource, rest: u32) -> HostTexture {
        let mut own = HostTexture::new(texture, crate::submission::barriers::LAYOUT_COMMON);
        own.rest = Some(rest);
        own
    }

    fn at_handle(texture: windows::Win32::Graphics::Direct3D12::ID3D12Resource, rest: u32) -> HostTexture {
        use std::sync::atomic::Ordering::Relaxed;
        let mut own = HostTexture::own(texture, rest);
        HOST_TEXTURES[1].fetch_sub(own.bytes, Relaxed);
        own.bytes = 0;
        own
    }

    pub(crate) fn rest(&self) -> Option<u32> {
        self.rest
    }

    pub(crate) fn shared(&self) -> bool {
        self.shared
    }

    fn is_known_to_be(&self, what: u8) -> bool {
        self.in_the_middle.load(std::sync::atomic::Ordering::Relaxed) & what != 0
    }

    fn is_from_now_on(&self, what: u8) -> bool {
        !self.is_known_to_be(what) && self.in_the_middle.fetch_or(what, std::sync::atomic::Ordering::Relaxed) & what == 0
    }

    pub(crate) fn is_filled_once(&self) -> bool {
        self.is_known_to_be(FILLED_ONCE)
    }

    pub(crate) fn is_filled_once_from_now_on(&self) -> bool {
        self.is_from_now_on(FILLED_ONCE)
    }

    pub(crate) fn goes_aside(&self) -> bool {
        self.is_known_to_be(GOES_ASIDE)
    }

    pub(crate) fn goes_aside_from_now_on(&self) -> bool {
        self.is_from_now_on(GOES_ASIDE)
    }

    pub(crate) fn is_said_to_stay(&self) -> bool {
        !self.is_from_now_on(SAID_TO_STAY)
    }

    pub(crate) fn host_bytes(&self) -> u64 {
        self.bytes
    }

    pub(crate) fn keeper(&self) -> bool {
        self.keeper.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn touch(&self) -> crate::memory::alias_pool::rules::Touch {
        self.touch
    }

    pub(crate) fn reads_through(&self) -> bool {
        self.reads_through.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn seat(&self) -> Option<&crate::memory::alias_pool::seats::Seat> {
        self.seat.as_ref()
    }

    pub(crate) fn keeps_on_shared_pages(&self) -> bool {
        self.keeps_on_shared_pages
    }

    pub(crate) fn mark_keeper(&self) -> bool {
        !self.keeper.swap(true, std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn layouts(&self) -> Vec<([u32; 6], u32)> {
        let layouts = self.layouts.lock().unwrap_or_else(|e| e.into_inner());
        if layouts.each.is_empty() {
            vec![(crate::submission::barriers::WHOLE, layouts.all)]
        } else {
            layouts.each.iter().enumerate().map(|(i, &layout)| ([i as u32, 0, 0, 0, 0, 0], layout)).collect()
        }
    }

    pub(crate) fn stated(&self, sub: [u32; 6], layout: u32) {
        let mut layouts = self.layouts.lock().unwrap_or_else(|e| e.into_inner());
        layouts.state(self.shape, sub, layout);
    }

    pub(crate) fn stated_for_the_first_time(&self) -> bool {
        !self.stated_before.swap(true, std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn stated_where_held(&self, sub: [u32; 6], layout: u32) {
        use crate::submission::barriers::LAYOUT_UNDEFINED;
        let mut layouts = self.layouts.lock().unwrap_or_else(|e| e.into_inner());
        match layouts.one() {
            Some(LAYOUT_UNDEFINED) => {}
            Some(_) => layouts.state(self.shape, sub, layout),
            None => {
                for index in crate::submission::keep_contents::subresources(self.shape, sub) {
                    if layouts.at(index) != Some(LAYOUT_UNDEFINED) {
                        layouts.state(self.shape, [index, 0, 0, 0, 0, 0], layout);
                    }
                }
            }
        }
    }

    pub(crate) fn named_in(&self) -> u64 {
        self.named_in.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn note_named(&self, submission: u64) {
        self.named_in.store(submission, std::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) fn taken_again(&self) -> bool {
        self.taken_again.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn note_taken_again(&self) {
        self.taken_again.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) fn shape(&self) -> [u32; 3] {
        self.shape
    }

    pub(crate) fn size(&self) -> [u32; 2] {
        self.size
    }

    pub(crate) fn whole_size(&self) -> [u32; 3] {
        use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DIMENSION_TEXTURE3D;
        let desc = unsafe { self.texture.GetDesc() };
        let volume = desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D;
        [self.size[0], self.size[1], if volume { u32::from(desc.DepthOrArraySize) } else { 1 }]
    }

    pub(crate) fn casts(&self) -> &[u32] {
        &self.casts
    }

    pub(crate) fn note_cast_view(&self) {
        if !self.cast_viewed.swap(true, std::sync::atomic::Ordering::Relaxed) {
            crate::textures::views::format::add(crate::textures::views::format::N::AliveViewed, 1);
        }
    }

    pub(crate) fn flags(&self) -> u32 {
        self.flags
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn title_written(&self) -> bool {
        const TARGET_DEPTH_UNORDERED: u32 = 0x7;
        self.flags & TARGET_DEPTH_UNORDERED == 0
    }

    pub(crate) fn fed(&self) -> bool {
        self.fed.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn feed(&self) -> bool {
        self.fed.swap(true, std::sync::atomic::Ordering::Relaxed)
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn note_list_write(&self) {
        self.list_wrote.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn take_list_write(&self) -> bool {
        self.list_wrote.swap(false, std::sync::atomic::Ordering::Relaxed)
    }
}

impl Drop for HostTexture {
    fn drop(&mut self) {
        use std::sync::atomic::Ordering::Relaxed;
        HOST_TEXTURES[0].fetch_sub(1, Relaxed);
        HOST_TEXTURES[1].fetch_sub(self.bytes, Relaxed);
        cold::gone(self);
        if self.history_on_card {
            crate::memory::alias_pool::rules::history::CARD.remove(self.bytes);
        }
        if !self.casts.is_empty() {
            use crate::textures::views::format::{N, sub};
            sub(N::Alive, 1);
            sub(N::AliveBytes, self.bytes);
            if self.cast_viewed.load(Relaxed) {
                sub(N::AliveViewed, 1);
            }
        }
    }
}

fn shape_of(
    texture: &windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    desc: &windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC,
) -> [u32; 3] {
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_FEATURE_DATA_FORMAT_INFO, D3D12_FEATURE_FORMAT_INFO, D3D12_RESOURCE_DIMENSION_TEXTURE3D, ID3D12Device,
    };
    let mut info = D3D12_FEATURE_DATA_FORMAT_INFO { Format: desc.Format, PlaneCount: 1 };
    let mut device: Option<ID3D12Device> = None;
    unsafe {
        if texture.GetDevice(&mut device).is_ok()
            && let Some(device) = &device
        {
            let asked =
                device.CheckFeatureSupport(D3D12_FEATURE_FORMAT_INFO, (&raw mut info).cast(), size_of_val(&info) as u32);
            if asked.is_err() {
                info.PlaneCount = 1;
            }
        }
    }
    let slices = if desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D { 1 } else { u32::from(desc.DepthOrArraySize) };
    [u32::from(desc.MipLevels).max(1), slices.max(1), u32::from(info.PlaneCount).max(1)]
}

#[cfg(feature = "diagnostics")]
pub(crate) fn placed_textures() -> u64 {
    let map = PLACED_TEXTURES.read().unwrap_or_else(|e| e.into_inner());
    map.values().map(|entries| entries.len() as u64).sum()
}

pub(crate) fn host_resource<'a>(
    this: This,
) -> Option<&'a windows::Win32::Graphics::Direct3D12::ID3D12Resource> {
    if this.is_null() {
        return None;
    }
    let (host, _) = hosted(this, true)?;
    Some(unsafe { &*std::ptr::from_ref(&host.texture) })
}

pub(crate) fn host_copy(this: This) -> Option<std::sync::Arc<HostTexture>> {
    if this.is_null() {
        return None;
    }
    hosted(this, true).map(|made| made.0)
}

pub(crate) fn host_side(this: This) -> Option<Made> {
    if this.is_null() {
        return None;
    }
    let made = hosted(this, true)?;
    if made_for_views(this) {
        placed_handed_off(this);
    }
    Some(made)
}

pub(crate) fn made_side(this: This) -> Option<Made> {
    if this.is_null() {
        return None;
    }
    hosted(this, false)
}

pub(crate) fn stop_reading_through(this: This) {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    let Some((copy, _)) = made_side(this) else { return };
    if copy.reads_through.swap(false, Relaxed) {
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) < 16 {
            tracing::info!(
                "alias pool rules: a member read under another layout ({}) was written by a copy of the title's: its \
                 reads take the other member's texels no more (said for the first 16)",
                shape(this)
            );
        }
    }
}

pub(crate) fn host_wrote(this: This) -> bool {
    !this.is_null() && resource(this).host.host_written.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn note_host_written(this: This) -> bool {
    !this.is_null() && !resource(this).host.host_written.swap(true, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(feature = "diagnostics")]
pub(crate) fn host_copy_fed(this: This) -> Option<bool> {
    if this.is_null() {
        return None;
    }
    resource(this).host.made.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(h, _)| h.fed())
}

pub(crate) fn host_copy_made(this: This) -> Option<std::sync::Arc<HostTexture>> {
    if this.is_null() {
        return None;
    }
    hosted(this, false).map(|made| made.0)
}

pub(crate) fn is_resource(this: This) -> bool {
    !this.is_null() && unsafe { (*this).table() } == RESOURCE_FUNCTIONS.0.as_ptr()
}

fn host_desc(desc: &ResourceDesc) -> ResourceDesc {
    const PC_FLAGS: u32 = 0xf;
    let mut d = *desc;
    d.layout = 0;
    d.alignment = 0;
    d.flags &= PC_FLAGS;
    const DEPTH: u32 = 2;
    const UNORDERED: u32 = 4;
    if d.flags & DEPTH != 0 {
        d.flags &= !UNORDERED;
    }
    d.format = pc_format(d.format);
    const TARGET: u32 = 1;
    if d.flags & (TARGET | UNORDERED) != 0 {
        d.format = target_format(d.format);
    }
    const DENY_SHADER_RESOURCE: u32 = 8;
    if d.flags & DENY_SHADER_RESOURCE == 0
        && let Some(&(_, typeless)) = DEPTH_FORMATS.iter().find(|&&(f, _)| f == d.format)
    {
        d.format = typeless;
    }
    if d.flags & UNORDERED != 0 && SRGB.iter().any(|&(srgb, _)| srgb == d.format) {
        d.format = family(d.format);
    }
    d
}

fn clearable_desc(mut d: ResourceDesc) -> ResourceDesc {
    const TARGET: u32 = 1;
    if crate::submission::barriers::discard::clearable(d.flags, d.format, d.sample_count) {
        d.flags |= TARGET;
    }
    d
}

fn pool_clear_value(title: Option<[u32; 5]>, d: &ResourceDesc) -> Option<[u32; 5]> {
    const TARGET: u32 = 1;
    title.or_else(|| {
        crate::submission::barriers::discard::zeroed_by_clear(d.flags & TARGET != 0, d.format, d.sample_count)
            .then_some([d.format, 0, 0, 0, 0])
    })
}

type HostMade = (
    windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    Box<[u32]>,
    bool,
    bool,
    Option<crate::memory::alias_pool::seats::Seat>,
);

fn host_texture(
    desc: &ResourceDesc,
    state: u32,
    clear: *const c_void,
    title: Option<&[u32]>,
    at: usize,
) -> Result<HostMade, windows::core::HRESULT> {
    use windows::Win32::Foundation::E_FAIL;
    use windows::Win32::Graphics::Direct3D12::*;
    if desc.dimension == BUFFER {
        return Err(E_FAIL);
    }
    let host = crate::host::host().ok_or(E_FAIL)?;
    let d = host_desc(desc);
    const TARGET: u32 = 1;
    const DEPTH: u32 = 2;
    const UNORDERED: u32 = 4;
    if desc.flags & DEPTH != 0 && desc.flags & UNORDERED != 0 {
        DEPTH_UNORDERED[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    let clear_value = (!clear.is_null()).then(|| {
        let mut value = unsafe { clear.cast::<[u32; 5]>().read_unaligned() };
        value[0] = pc_format(value[0]);
        if d.flags & (TARGET | UNORDERED) != 0 {
            value[0] = target_format(value[0]);
        }
        value
    });
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        ..Default::default()
    };
    let what = if title.is_some() { "texture" } else { "placed texture" };
    let name = |t: &ID3D12Resource, castable: bool| {
        crate::host::name(t, || {
            format!(
                "texture {}x{} f{} flags {:#x}{}",
                d.width,
                d.height,
                d.format,
                d.flags,
                if castable { " castable" } else { "" }
            )
        });
    };
    let Some(title) = title else {
        let _zone = coroq_telemetry::zone!("host texture: placed in a heap");
        let state = D3D12_RESOURCE_STATES(crate::host::legal_for(d.flags, crate::host::texture_state(state)) as i32);
        let texture = crate::textures::heap::texture(host, (&raw const d).cast(), state)?;
        name(&texture, false);
        crate::host::note_texture(what, &texture);
        return Ok((texture, Box::default(), false, false, None));
    };
    let device = host.device10().ok_or(E_FAIL)?;
    let mut casts = crate::textures::views::format::casts_for(d.format, d.flags, d.sample_count, title);
    if !casts.is_empty() && crate::textures::views::format::casting().is_none() {
        crate::textures::views::format::add(crate::textures::views::format::N::NoCap, 1);
        casts.clear();
    }
    let plain = unsafe { std::ptr::from_ref(&d).cast::<D3D12_RESOURCE_DESC>().read() };
    let desc1 = D3D12_RESOURCE_DESC1 {
        Dimension: plain.Dimension,
        Alignment: plain.Alignment,
        Width: plain.Width,
        Height: plain.Height,
        DepthOrArraySize: plain.DepthOrArraySize,
        MipLevels: plain.MipLevels,
        Format: plain.Format,
        SampleDesc: plain.SampleDesc,
        Layout: plain.Layout,
        Flags: plain.Flags,
        SamplerFeedbackMipRegion: D3D12_MIP_REGION::default(),
    };
    let pooled = std::cell::Cell::new(false);
    let private_heap = std::cell::Cell::new(false);
    let pool_d = if at != 0 { clearable_desc(d) } else { d };
    let pool_plain = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAGS(pool_d.flags as i32), ..plain };
    let pool_desc1 = D3D12_RESOURCE_DESC1 { Flags: pool_plain.Flags, ..desc1 };
    let pool_clear = pool_clear_value(clear_value, &pool_d);
    let in_pool = if at != 0 { crate::memory::alias_pool::texture(at, &pool_plain) } else { None };
    let make = |casts: &[u32]| {
        let formats: Vec<windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT> =
            casts.iter().map(|&f| windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT(f as i32)).collect();
        let mut texture: Option<ID3D12Resource> = None;
        if let Some((place, _)) = &in_pool {
            let layout = D3D12_BARRIER_LAYOUT(state as i32);
            let clear = pool_clear.as_ref().map(|v| std::ptr::from_ref(v).cast());
            let castable = (!formats.is_empty()).then_some(formats.as_slice());
            let made = match place {
                crate::memory::alias_pool::Where::Placed(pool_heap, offset) => {
                    let _zone = coroq_telemetry::zone!("host texture: CreatePlacedResource2");
                    unsafe {
                        device.CreatePlacedResource2(pool_heap, *offset, &pool_desc1, layout, clear, castable, &mut texture)
                    }
                }
                crate::memory::alias_pool::Where::Mapped(_) => {
                    let _zone = coroq_telemetry::zone!("host texture: CreateReservedResource2");
                    let desc = crate::memory::alias_pool::tiles::reserved(&pool_plain);
                    unsafe {
                        device.CreateReservedResource2(
                            &desc,
                            layout,
                            clear,
                            None::<&ID3D12ProtectedResourceSession>,
                            castable,
                            &mut texture,
                        )
                    }
                }
            };
            match (made, texture.take()) {
                (Ok(()), Some(t)) if place.hold(&t) => {
                    pooled.set(true);
                    return Ok(Some(t));
                }
                (made, _) => {
                    crate::memory::alias_pool::refused();
                    static SAID: std::sync::Once = std::sync::Once::new();
                    SAID.call_once(|| {
                        tracing::warn!(
                            error = ?made.err(),
                            desc = ?d,
                            in_tiles = matches!(place, crate::memory::alias_pool::Where::Mapped(_)),
                            "a texture of the alias pool could not be placed in the pool's heap: committed instead (said \
                             once; counted)"
                        );
                    });
                }
            }
        }
        if in_pool.is_none() && target_heap::wanted(&desc1)
            && let Some((resource, target)) = target_heap::place(
                device, &desc1, D3D12_BARRIER_LAYOUT(state as i32), clear_value.as_ref(), &formats,
            )
        {
            crate::memory::host_pools::heap(crate::memory::host_pools::Pool::Textures, &target);
            private_heap.set(true);
            return Ok(Some(resource));
        }
        let _zone = coroq_telemetry::zone!("host texture: CreateCommittedResource3");
        let started = crate::host::create_times::start();
        let committed = |flags| {
            let mut texture: Option<ID3D12Resource> = None;
            unsafe {
                device.CreateCommittedResource3(
                    &heap,
                    flags,
                    &desc1,
                    D3D12_BARRIER_LAYOUT(state as i32),
                    clear_value.as_ref().map(|v| std::ptr::from_ref(v).cast()),
                    None::<&ID3D12ProtectedResourceSession>,
                    (!formats.is_empty()).then_some(formats.as_slice()),
                    &mut texture,
                )
            }
            .map(|()| texture)
        };
        let later = crate::memory::heaps::later::target(host, |flags| committed(flags).ok().flatten());
        let made = later.map_or_else(|| committed(D3D12_HEAP_FLAG_NONE), |texture| Ok(Some(texture)));
        crate::host::create_times::end(crate::host::create_times::Kind::TextureCommitted, started);
        made
    };
    let mut made = make(&casts);
    if !casts.is_empty() && !matches!(made, Ok(Some(_))) {
        crate::textures::views::format::add(crate::textures::views::format::N::Failed, 1);
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                error = ?made.as_ref().err(),
                desc = ?d,
                ?casts,
                "format views: the host refused a castable texture; made without the list, its views in another \
                 format copied into (said once; counted)"
            );
        });
        casts.clear();
        made = make(&casts);
    }
    let mut in_pc = None;
    if !matches!(made, Ok(Some(_))) {
        let pc = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        };
        let mut texture: Option<ID3D12Resource> = None;
        let again = unsafe {
            device.CreateCommittedResource3(
                &pc,
                D3D12_HEAP_FLAG_NONE,
                &desc1,
                D3D12_BARRIER_LAYOUT(state as i32),
                clear_value.as_ref().map(|v| std::ptr::from_ref(v).cast()),
                None::<&ID3D12ProtectedResourceSession>,
                None,
                &mut texture,
            )
        };
        if let (Ok(()), Some(t)) = (again, texture) {
            static IN_PC: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];
            let bytes = unsafe { host.device.GetResourceAllocationInfo(0, &[plain]).SizeInBytes };
            let n = IN_PC[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            let all = IN_PC[1].fetch_add(bytes, std::sync::atomic::Ordering::Relaxed) + bytes;
            if n.is_power_of_two() {
                tracing::warn!(
                    refused = ?made.as_ref().err(),
                    desc = ?d,
                    "no host texture on the card: made in the PC's memory, which the card reads over the bus ({n} so \
                     since the start, {} MB; said at each power of two)",
                    all >> 20
                );
            }
            casts.clear();
            made = Ok(Some(t));
            in_pc = Some(pc);
        }
    }
    match made {
        Ok(Some(t)) => {
            if !pooled.get() && !private_heap.get() {
                let at = in_pc.as_ref().unwrap_or(&heap);
                crate::memory::host_pools::committed(crate::memory::host_pools::Pool::Textures, at, &t);
            }
            name(&t, !casts.is_empty());
            crate::host::note_texture(what, &t);
            let on_card = !pooled.get() && !private_heap.get() && in_pc.is_none();
            let seat = in_pool.filter(|_| pooled.get()).and_then(|(_, seat)| seat);
            Ok((t, casts.into_boxed_slice(), on_card, pooled.get(), seat))
        }
        made => {
            static REFUSED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = REFUSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            let code = made.as_ref().err().map_or(E_FAIL, |e| e.code());
            if n <= 16 || n.is_power_of_two() {
                tracing::warn!(
                    error = ?made.err(),
                    desc = ?d,
                    layout = state,
                    n,
                    "no host texture (the first 16 said, then each that doubles the count)"
                );
            }
            Err(code)
        }
    }
}

pub(crate) fn texture_memory(this: This) -> Option<(*const u8, ResourceDesc)> {
    if this.is_null() {
        return None;
    }
    let r = resource(this);
    (r.desc.dimension != BUFFER && !matches!(r.backing, Backing::Handle(_))).then(|| (r.data().cast_const(), r.desc))
}

pub(crate) fn buffer_bytes(this: This) -> Option<(*mut u8, u64)> {
    if this.is_null() {
        return None;
    }
    let r = resource(this);
    (r.desc.dimension == BUFFER).then(|| (r.data(), r.desc.width))
}

impl Resource {
    #[inline]
    fn data(&self) -> *mut u8 {
        self.address
    }
}

impl Backing {
    fn data(&self) -> *mut u8 {
        match *self {
            Backing::Committed(ref memory) => memory.ptr.as_ptr(),
            Backing::Placed { heap, offset } => unsafe {
                (*heap.cast::<Heap>())
                    .memory
                    .ptr
                    .as_ptr()
                    .add(offset as usize)
            },
            Backing::Address(at) => at,
            Backing::Handle(handle) => handle as *mut u8,
        }
    }
}

fn resource<'a>(this: This) -> &'a Resource {
    unsafe { &*this.cast::<Resource>() }
}

#[allow(clippy::too_many_arguments)]
fn hand_out_resource(
    desc: ResourceDesc,
    heap: HeapProperties,
    heap_flags: u32,
    backing: Backing,
    state: u32,
    clear: *const c_void,
    casts: &[u32],
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    let resource = new_resource(desc, heap, heap_flags, backing, state, clear, casts);
    register_resource(resource, iid, out)
}

fn register_resource(resource: Box<Resource>, iid: *const Iid, out: *mut This) -> HRESULT {
    let desc = resource.desc;
    if desc.dimension != BUFFER {
        let at = std::ptr::from_ref::<Resource>(&resource) as usize;
        let anchor = !resource.host.placed.load(std::sync::atomic::Ordering::Relaxed) && drop_evict();
        {
            let mut all = textures();
            all.objects.insert(at);
            if anchor {
                all.anchor(resource.data() as u64);
            }
        }
        if !fills(&desc) && !resource.host.placed.load(std::sync::atomic::Ordering::Relaxed) {
            TARGETS_AT
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .insert(resource.data() as u64, at);
            object_changed(resource.data() as u64);
        }
    }
    if desc.dimension == BUFFER && !crate::memory::streamed::card_pieces::holds(resource.data() as u64, desc.width) {
        let at = std::ptr::from_ref::<Resource>(&resource) as usize;
        crate::submission::list::another_buffer_over(resource.data() as u64, desc.width);
        crate::memory::shadow::register(at, resource.data() as u64, desc.width);
    }
    object::hand_out(RESOURCE, resource, iid, &RESOURCE_IIDS, out)
}

fn new_resource(
    desc: ResourceDesc,
    heap: HeapProperties,
    heap_flags: u32,
    backing: Backing,
    layout: u32,
    clear: *const c_void,
    casts: &[u32],
) -> Box<Resource> {
    let address = backing.data();
    Box::new(Resource {
        object: Object::new(&RESOURCE_FUNCTIONS),
        desc,
        heap,
        heap_flags,
        backing,
        address,
        born: crate::submission::frame::current(),
        left: std::sync::atomic::AtomicBool::new(false),
        host: Hosted {
            made: std::sync::Mutex::new(None),
            unmade: std::sync::Mutex::new(Layouts { all: layout, each: Vec::new() }),
            clear: (!clear.is_null()).then(|| unsafe { clear.cast::<[u32; 5]>().read_unaligned() }),
            refused: crate::memory::ask_again::Refusal::none(crate::memory::ask_again::Of::Title),
            placed: std::sync::atomic::AtomicBool::new(false),
            placed_aliases: std::sync::OnceLock::new(),
            evented: std::sync::atomic::AtomicBool::new(false),
            host_written: std::sync::atomic::AtomicBool::new(false),
            locked: std::sync::atomic::AtomicBool::new(false),
            casts: casts.into(),
            used: std::sync::atomic::AtomicU64::new(0),
            trimmed: std::sync::atomic::AtomicU64::new(0),
            back: std::sync::atomic::AtomicBool::new(false),
        },
    })
}

impl Resource {
    fn leave(&self) -> Place {
        let this = std::ptr::from_ref::<Resource>(self) as usize;
        let at = self.data() as u64;
        if self.backing.is_given_by_the_title() {
            return Place::OnThisThread;
        }
        crate::memory::copy_back::buffers::forget(this);
        if self.desc.dimension == BUFFER {
            return Place::Buffer(at, at.saturating_add(self.desc.width));
        }
        let batch = {
            let mut all = textures();
            if all.objects.contains(&this) { self.last_there(&mut all) } else { None }
        };
        self.not_there_any_more();
        drop(batch);
        self.left.store(true, std::sync::atomic::Ordering::Relaxed);
        Place::Left(at)
    }

    fn last_there(&self, all: &mut Textures) -> Option<PlacedEvicted> {
        if !self.host.placed.load(std::sync::atomic::Ordering::Relaxed) && all.last_anchor_gone(self.data() as u64) {
            return PlacedEvicted::take_address(self.data() as u64);
        }
        None
    }

    fn not_there_any_more(&self) {
        if !fills(&self.desc) {
            let mut targets = TARGETS_AT.write().unwrap_or_else(|e| e.into_inner());
            let at = self.data() as u64;
            if targets.get(&at) == Some(&(std::ptr::from_ref::<Resource>(self) as usize)) {
                targets.remove(&at);
                object_changed(at);
            }
        }
        if let Backing::Address(at) = self.backing
            && !self.host.placed.load(std::sync::atomic::Ordering::Relaxed)
        {
            let mut addressed = ADDRESSED.write().unwrap_or_else(|e| e.into_inner());
            if let Some(objects) = addressed.get_mut(&(at as u64)) {
                let this = std::ptr::from_ref::<Resource>(self) as usize;
                objects.retain(|&o| o != this);
                if objects.is_empty() {
                    addressed.remove(&(at as u64));
                    object_changed(at as u64);
                }
            }
        }
    }
}

impl Drop for Resource {
    fn drop(&mut self) {
        if self.desc.dimension != BUFFER {
            let left = *self.left.get_mut();
            let mut batch = None;
            {
                let mut all = textures();
                if all.objects.remove(&(std::ptr::from_ref::<Resource>(self) as usize)) && !left {
                    batch = self.last_there(&mut all);
                }
            }
            crate::textures::events::object_released(std::ptr::from_ref::<Resource>(self).cast());
            if !left {
                self.not_there_any_more();
            }
            drop(batch);
        }
        crate::memory::copy_back::buffers::forget(std::ptr::from_ref::<Resource>(self) as usize);
        let mut made = self
            .host
            .made
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        #[cfg(feature = "diagnostics")]
        if made
            .as_ref()
            .is_some_and(|(h, _)| std::sync::Arc::strong_count(h) > 1)
        {
            static OUTLIVED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = OUTLIVED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if n.is_power_of_two() {
                tracing::debug!(
                    n,
                    desc = ?self.desc,
                    "a title texture was released while a list not yet reset, or a staged view not yet let go, \
                     holds its host copy"
                );
            }
        }
        use crate::memory::alias_pool::{self, left};
        let pooled = match self.backing {
            Backing::Address(at) => alias_pool::gone(std::ptr::from_ref::<Resource>(self) as usize, at as usize),
            _ => None,
        };
        let at_reset = !fills(&self.desc) && crate::presentation::upscale::reset::letting_go(self.born);
        if let Some((host, twin)) = &made
            && (at_reset || pooled.is_some())
        {
            left::add(pooled.filter(|_| !at_reset), copies_of(host, twin.as_deref()));
        }
        if at_reset && let Some(made) = made.take() {
            left::let_go(left::Thing::Texture(Box::new(made)));
        }
        if let Some((host, twin)) = made {
            let made = if !fills(&self.desc) {
                let mut bytes = host.bytes;
                if let Some(twin) = &twin
                    && crate::presentation::upscale::reset::title_aa_guard()
                {
                    bytes += twin.colour.bytes + twin.plane_if_made().map_or(0, |p| p.bytes);
                }
                crate::presentation::upscale::reset::hold((host, twin), bytes).err()
            } else {
                Some((host, twin))
            };
            if let Some((host, twin)) = made {
                crate::host::retire(host);
                if let Some(twin) = twin {
                    crate::host::retire(twin);
                }
            }
        }
        crate::textures::host_copies::forget(std::ptr::from_ref::<Resource>(self) as usize);
        crate::submission::descriptor::forget(std::ptr::from_ref::<Resource>(self) as usize);
        crate::textures::hair_tables::forget(std::ptr::from_ref::<Resource>(self) as usize);
        if self.desc.dimension == BUFFER {
            crate::memory::shadow::unregister(
                std::ptr::from_ref::<Resource>(self) as usize,
                self.data() as u64,
            );
        }
        if let Backing::Handle(handle) = self.backing {
            crate::textures::mips::object_gone(handle);
        }
    }
}

fn copies_of<'a>(
    host: &'a HostTexture,
    twin: Option<&'a Twin>,
) -> impl Iterator<Item = (windows::Win32::Graphics::Direct3D12::ID3D12Resource, u64)> + 'a {
    [Some(host), twin.map(|t| &*t.colour), twin.and_then(Twin::plane_if_made).map(|p| &**p)]
        .into_iter()
        .flatten()
        .map(|copy| (copy.texture.clone(), copy.bytes))
}

pub(crate) extern "system" fn create_committed(
    _: This,
    heap: *const HeapProperties,
    heap_flags: u32,
    desc: *const ResourceDesc,
    state: u32,
    clear: *const c_void,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    committed(heap, heap_flags, desc, crate::submission::barriers::state_layout(state), clear, &[], iid, out)
}

#[allow(clippy::too_many_arguments)]
fn committed(
    heap: *const HeapProperties,
    heap_flags: u32,
    desc: *const ResourceDesc,
    layout: u32,
    clear: *const c_void,
    casts: &[u32],
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    let (Some(&heap), Some(&desc)) = (unsafe { (heap.as_ref(), desc.as_ref()) }) else {
        return E_INVALIDARG;
    };
    let Some(info) = footprint(&desc) else {
        tracing::warn!(?desc, "no size for this resource");
        return E_INVALIDARG;
    };
    tracing::trace!(
        dimension = desc.dimension,
        size = info.size,
        heap = heap.kind,
        "committed resource"
    );
    let memory = match Memory::for_resource(info, heap.kind) {
        Ok(memory) => memory,
        Err(hr) => return hr,
    };
    let made = hand_out_resource(
        desc,
        heap,
        heap_flags,
        Backing::Committed(memory),
        layout,
        clear,
        casts,
        iid,
        out,
    );
    if made == S_OK {
        evented_from_creation(unsafe { out.read() }, Creation::Committed);
    }
    made
}

#[allow(clippy::too_many_arguments)]
pub(crate) extern "system" fn create_committed3(
    _: This,
    heap: *const HeapProperties,
    heap_flags: u32,
    desc: *const ResourceDesc,
    layout: u32,
    clear: *const c_void,
    _protected: This,
    castable_count: u32,
    castable: *const u32,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    let casts: &[u32] = if castable_count == 0 || castable.is_null() {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(castable, castable_count as usize) }
    };
    if !casts.is_empty() {
        crate::textures::views::format::add(crate::textures::views::format::N::TitleLists, 1);
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            let desc = unsafe { desc.as_ref() }.copied();
            tracing::debug!(?desc, ?casts, "format views: the title made a committed resource with a castable list (said once; counted)");
        });
    }
    committed(heap, heap_flags, desc, layout, clear, casts, iid, out)
}

pub(crate) extern "system" fn create_at_address(
    this: This,
    address: u64,
    desc: *const ResourceDesc,
    layout: u32,
    clear: *const c_void,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    let Some(&desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    if address == 0 {
        return E_INVALIDARG;
    }
    if crate::textures::mips::is_handle(address) {
        return at_handle(address, desc, layout, clear, iid, out);
    }
    if !this.is_null() && desc.dimension != BUFFER && crate::memory::pager::in_arena(address as usize, 1) {
        let words = unsafe { std::ptr::from_ref(&desc).cast::<[u32; 14]>().read_unaligned() };
        crate::textures::mips::arena_texture(address, false, &words);
    }
    let made = register_resource(new_address_resource(address, desc, layout, clear), iid, out);
    if made == S_OK && !this.is_null() && !out.is_null() {
        let object = unsafe { out.read() } as usize;
        if desc.dimension == BUFFER {
            let size = desc.width.next_multiple_of(1 << 16);
            let member = crate::memory::alias_pool::Member {
                object,
                end: (address + desc.width) as usize,
                desc: crate::memory::alias_pool::buffer_desc(size),
                casts: Box::default(),
                title: None,
            };
            crate::memory::alias_pool::member(address as usize, member);
        } else if let Some(title) = footprint(&desc) {
            let d = clearable_desc(host_desc(&desc));
            let plain = unsafe { std::ptr::from_ref(&d).cast::<windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC>().read() };
            let casts = if crate::textures::views::format::casting().is_some() {
                crate::textures::views::format::casts_for(d.format, d.flags, d.sample_count, &[])
            } else {
                Vec::new()
            };
            let member = crate::memory::alias_pool::Member {
                object,
                end: (address + title.size) as usize,
                desc: plain,
                casts: casts.into_boxed_slice(),
                title: shared_texture_layout(&desc),
            };
            crate::memory::alias_pool::member(address as usize, member);
        }
    }
    if made == S_OK && !this.is_null() && desc.dimension != BUFFER {
        let object = unsafe { out.read() } as usize;
        ADDRESSED.write().unwrap_or_else(|e| e.into_inner()).entry(address).or_default().push(object);
        object_changed(address);
        evented_from_creation(object as This, Creation::Address);
    }
    made
}

fn new_address_resource(address: u64, desc: ResourceDesc, layout: u32, clear: *const c_void) -> Box<Resource> {
    tracing::trace!(
        address = format_args!("{address:#x}"),
        dimension = desc.dimension,
        width = desc.width,
        layout,
        "resource at an address"
    );
    const DEFAULT: HeapProperties = HeapProperties {
        kind: 1,
        cpu_pages: 0,
        pool: 0,
        creation_nodes: 1,
        visible_nodes: 1,
    };
    new_resource(desc, DEFAULT, 0, Backing::Address(address as *mut u8), layout, clear, &[])
}

fn at_handle(handle: u64, desc: ResourceDesc, layout: u32, clear: *const c_void, iid: *const Iid, out: *mut This) -> HRESULT {
    let words = unsafe { std::ptr::from_ref(&desc).cast::<[u32; 14]>().read_unaligned() };
    let (texture, rest) = match crate::textures::mips::object_asked(handle, &words, layout) {
        crate::textures::mips::AtHandle::Mip => {
            if !out.is_null() {
                unsafe { out.write(std::ptr::null()) };
            }
            return S_OK;
        }
        crate::textures::mips::AtHandle::Refused => return E_OUTOFMEMORY,
        crate::textures::mips::AtHandle::Loaded(texture, rest) => (texture, rest),
    };
    const COMMON: u32 = 0;
    const DEFAULT: HeapProperties = HeapProperties {
        kind: 1,
        cpu_pages: 0,
        pool: 0,
        creation_nodes: 1,
        visible_nodes: 1,
    };
    let mut resource = new_resource(desc, DEFAULT, 0, Backing::Handle(handle), COMMON, clear, &[]);
    let host = std::sync::Arc::new(HostTexture::at_handle(texture, rest));
    *resource.host.made.get_mut().unwrap_or_else(|e| e.into_inner()) = Some((host, None));
    resource.host.host_written.store(true, std::sync::atomic::Ordering::Relaxed);
    object::hand_out(RESOURCE, resource, iid, &RESOURCE_IIDS, out)
}

static ADDRESSED: std::sync::RwLock<std::collections::BTreeMap<u64, Vec<usize>>> =
    std::sync::RwLock::new(std::collections::BTreeMap::new());

pub(crate) struct AtAddress {
    pub(crate) resource: This,
    pub(crate) placed: bool,
    pub(crate) desc: ResourceDesc,
    pub(crate) host: Option<std::sync::Arc<HostTexture>>,
}

pub(crate) fn with_textures_at<T>(address: u64, feed: impl FnOnce(Vec<AtAddress>) -> T) -> T {
    let at = |this: This, placed: bool| {
        let r = resource(this);
        let host = r.host.made.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(h, _)| h.clone());
        AtAddress { resource: this, placed, desc: r.desc, host }
    };
    let pins = placed_at(address);
    let mut found: Vec<AtAddress> = pins.iter().filter_map(|entry| entry.get().map(|p| at(p, true))).collect();
    let addressed = ADDRESSED.read().unwrap_or_else(|e| e.into_inner());
    found.extend(addressed.get(&address).into_iter().flatten().map(|&r| at(r as This, false)));
    drop(addressed);
    found.retain(|t| fills(&t.desc));
    feed(found)
}

const CHANGE_BUCKETS: usize = 1 << 12;
static CHANGES: [std::sync::atomic::AtomicU64; CHANGE_BUCKETS] =
    [const { std::sync::atomic::AtomicU64::new(0) }; CHANGE_BUCKETS];

fn change_bucket(address: u64) -> usize {
    (address.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - CHANGE_BUCKETS.trailing_zeros())) as usize
}

fn object_at_cache() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !matches!(
            std::env::var("COROQ_OBJECT_AT_CACHE").ok().as_deref().map(str::trim),
            Some("0" | "off" | "false")
        );
        tracing::info!(
            on,
            "textures: what object lies at an address is {} (COROQ_OBJECT_AT_CACHE)",
            if on { "kept by each thread until an object there is made or let go" } else { "looked up each time" }
        );
        on
    })
}

const KEPT_ANSWERS: usize = 512;

#[derive(Clone, Copy)]
struct KeptAnswer {
    address: u64,
    changes: u64,
    answer: Option<ObjectAt>,
}

thread_local! {
    static ANSWERS: std::cell::RefCell<Vec<KeptAnswer>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) fn object_at(address: u64) -> Option<ObjectAt> {
    if !object_at_cache() {
        return object_looked_up(address);
    }
    let changes = CHANGES[change_bucket(address)].load(std::sync::atomic::Ordering::Acquire);
    let at = (address.wrapping_mul(0xD6E8_FEB8_6659_FD93) >> 32) as usize % KEPT_ANSWERS;
    let kept = ANSWERS.with_borrow(|answers| {
        answers.get(at).filter(|k| k.address == address && k.changes == changes).map(|k| k.answer)
    });
    if let Some(answer) = kept {
        return answer;
    }
    let answer = object_looked_up(address);
    ANSWERS.with_borrow_mut(|answers| {
        if answers.is_empty() {
            answers.resize(KEPT_ANSWERS, KeptAnswer { address: u64::MAX, changes: 0, answer: None });
        }
        answers[at] = KeptAnswer { address, changes, answer };
    });
    answer
}

thread_local! {
    static TARGETS: std::cell::RefCell<Vec<(u64, u64, usize)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn target_at(address: u64) -> Option<(This, Option<std::sync::Arc<PlacedEntry>>)> {
    let looked_up = || {
        let targets = TARGETS_AT.read().unwrap_or_else(|e| e.into_inner());
        current_target(&targets, address)
    };
    if !object_at_cache() {
        return looked_up();
    }
    let changes = CHANGES[change_bucket(address)].load(std::sync::atomic::Ordering::Acquire);
    let at = (address.wrapping_mul(0xD6E8_FEB8_6659_FD93) >> 32) as usize % KEPT_ANSWERS;
    let kept = TARGETS.with_borrow(|targets| {
        targets.get(at).filter(|k| k.0 == address && k.1 == changes).map(|k| k.2)
    });
    let target = match kept {
        Some(target) => target,
        None => {
            let found = looked_up();
            let target = found.as_ref().map_or(0, |(this, _)| *this as usize);
            TARGETS.with_borrow_mut(|targets| {
                if targets.is_empty() {
                    targets.resize(KEPT_ANSWERS, (u64::MAX, 0, 0));
                }
                targets[at] = (address, changes, target);
            });
            return found;
        }
    };
    if target == 0 {
        return None;
    }
    let this = target as This;
    if !made_for_views(this) {
        return Some((this, None));
    }
    Some((this, Some(placed_entry_of(address, this)?)))
}

fn object_looked_up(address: u64) -> Option<ObjectAt> {
    let target = {
        let targets = TARGETS_AT.read().unwrap_or_else(|e| e.into_inner());
        current_target(&targets, address).is_some()
    };
    if target {
        return Some(ObjectAt::HostWritten);
    }
    ADDRESSED
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .contains_key(&address)
        .then_some(ObjectAt::Created)
}

#[cfg(feature = "diagnostics")]
pub(crate) fn describe_at(address: u64, viewed: Option<This>) -> String {
    use std::fmt::Write;
    let one = |this: This| {
        let r = resource(this);
        let d = &r.desc;
        let fed = r.host.made.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(h, _)| h.fed());
        let host = match fed {
            None => "none",
            Some(true) => "fed",
            Some(false) => "not fed",
        };
        format!(
            "{this:?} {}x{}x{} format {} levels {} flags {:#x} ({}; {}), contents {}, host copy {host}, the host wrote \
             it {}, {}",
            d.width,
            d.height,
            d.depth_or_array_size,
            d.format,
            d.mip_levels,
            d.flags,
            creation(this).name(),
            if fills(d) { "the title fills it" } else { "the host writes it" },
            if evented(this) { "from the title's events" } else { "not from the title's events" },
            crate::textures::host_copies::host_wrote(this as usize),
            crate::textures::events::seen(this),
        )
    };
    let mut out = String::new();
    let _ = write!(
        out,
        "{}",
        match object_at(address) {
            Some(ObjectAt::Created) => "the title's object lies there",
            Some(ObjectAt::HostWritten) => "a texture the host writes lies there",
            None => "no texture object lies there",
        }
    );
    if let Some(v) = viewed {
        let all = textures();
        if all.objects.contains(&(v as usize)) {
            let _ = write!(out, "; the slot's view names {}", one(v));
        }
    }
    {
        let addressed = ADDRESSED.read().unwrap_or_else(|e| e.into_inner());
        for &o in addressed.get(&address).into_iter().flatten().filter(|&&o| Some(o as This) != viewed) {
            let _ = write!(out, "; object {}", one(o as This));
        }
    }
    for entry in placed_at(address) {
        if let Some(p) = entry.get().filter(|&p| Some(p) != viewed) {
            let _ = write!(out, "; for placed views {}", one(p));
        }
    }
    out
}

fn object_changed(address: u64) {
    CHANGES[change_bucket(address)].fetch_add(1, std::sync::atomic::Ordering::Release);
    crate::submission::descriptor::stage::placed_texture_changed(address);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ObjectAt {
    HostWritten,
    Created,
}

pub(crate) fn placed_desc_from(desc: &[u32; 14], first: u32, mips: u32) -> [u32; 14] {
    let mut d = unsafe { desc.as_ptr().cast::<ResourceDesc>().read_unaligned() };
    d.width = (d.width >> first.min(63)).max(1);
    d.height = (d.height >> first.min(31)).max(1);
    if d.dimension == TEXTURE_3D && super::volume::enabled() {
        d.depth_or_array_size = (d.depth_or_array_size >> first.min(15)).max(1);
    }
    d.mip_levels = mips.saturating_sub(first).clamp(1, u32::from(u16::MAX)) as u16;
    let mut out = [0u32; 14];
    unsafe { out.as_mut_ptr().cast::<ResourceDesc>().write_unaligned(d) };
    out
}

pub(crate) fn placed_layout(desc: &[u32; 14]) -> Option<texture::Layout> {
    let d = unsafe { desc.as_ptr().cast::<ResourceDesc>().read_unaligned() };
    if d.dimension == BUFFER {
        return None;
    }
    let t = shared_texture_layout(&d)?;
    Some(t.planes.first()?.layout.clone())
}

pub(crate) fn placed_host_desc(desc: &[u32; 14]) -> Option<windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC> {
    let d = unsafe { desc.as_ptr().cast::<ResourceDesc>().read_unaligned() };
    if d.dimension == BUFFER {
        return None;
    }
    let d = host_desc(&d);
    Some(unsafe { std::ptr::from_ref(&d).cast::<windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC>().read() })
}

pub(crate) fn placed_host_texture(
    desc: &[u32; 14],
) -> Result<windows::Win32::Graphics::Direct3D12::ID3D12Resource, windows::core::HRESULT> {
    const COPY_DEST: u32 = 0x400;
    let d = unsafe { desc.as_ptr().cast::<ResourceDesc>().read_unaligned() };
    host_texture(&d, COPY_DEST, std::ptr::null(), None, 0).map(|(t, ..)| t)
}

#[derive(Default)]
struct PlacedEntry {
    object: std::sync::OnceLock<usize>,
    evicted: std::sync::atomic::AtomicBool,
}

impl PlacedEntry {
    fn get(&self) -> Option<This> {
        self.object.get().copied().filter(|&p| p != 0).map(|p| p as This)
    }

    fn live(&self) -> bool {
        !self.evicted.load(std::sync::atomic::Ordering::Acquire)
    }

    fn initialize(&self, address: u64, make: impl FnOnce() -> Option<This>) -> bool {
        let mut publish_target = false;
        let object = *self.object.get_or_init(|| {
            if !self.live() {
                return 0;
            }
            let Some(this) = make() else { return 0 };
            let r = resource(this);
            publish_target = matches!(r.backing, Backing::Address(_)) && !fills(&r.desc);
            this as usize
        });
        if publish_target {
            let mut targets = TARGETS_AT.write().unwrap_or_else(|e| e.into_inner());
            if self.live() {
                targets.insert(address, object);
                drop(targets);
                object_changed(address);
            }
        }
        object != 0
    }
}

impl Drop for PlacedEntry {
    fn drop(&mut self) {
        if let Some(this) = self.get() {
            let mut queue = EVICTED_HELD.lock().unwrap_or_else(|e| e.into_inner());
            queue.push(HeldResource(this));
            EVICTED_PENDING.store(true, std::sync::atomic::Ordering::Release);
        }
    }
}

struct HeldResource(This);

unsafe impl Send for HeldResource {}

impl Drop for HeldResource {
    fn drop(&mut self) {
        object::release_boxed_held::<Resource, ()>(self.0, || ());
    }
}

type PlacedDescriptions = std::collections::HashMap<[u32; 14], std::sync::Arc<PlacedEntry>>;
type PlacedTable = std::collections::BTreeMap<u64, PlacedDescriptions>;

static PLACED_TEXTURES: std::sync::RwLock<PlacedTable> = std::sync::RwLock::new(PlacedTable::new());

static EVICTED_HELD: std::sync::Mutex<Vec<HeldResource>> = std::sync::Mutex::new(Vec::new());
static EVICTED_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PLACED_EVICTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn placed_at(address: u64) -> Vec<std::sync::Arc<PlacedEntry>> {
    let map = PLACED_TEXTURES.read().unwrap_or_else(|e| e.into_inner());
    map.get(&address).map_or_else(Vec::new, |entries| entries.values().cloned().collect())
}

fn texture_memory_summary() -> [u64; 5] {
    let bytes = |this: This| {
        resource(this)
            .host
            .made
            .try_lock()
            .ok()
            .and_then(|made| {
                made.as_ref().map(|(copy, twin)| {
                    copy.bytes + twin.as_ref().map_or(0, |t| t.colour.bytes + t.plane_if_made().map_or(0, |p| p.bytes))
                })
            })
            .unwrap_or(0)
    };
    let mut counts = [HOST_TEXTURES[1].load(std::sync::atomic::Ordering::Relaxed), 0, 0, 0, 0];
    {
        let map = PLACED_TEXTURES.read().unwrap_or_else(|e| e.into_inner());
        for entry in map.values().flat_map(|entries| entries.values()) {
            counts[1] += 1;
            counts[2] += entry.get().map_or(0, bytes);
        }
    }
    let queue = EVICTED_HELD.lock().unwrap_or_else(|e| e.into_inner());
    counts[3] = queue.len() as u64;
    counts[4] = queue.iter().map(|held| bytes(held.0)).sum();
    counts
}

pub(crate) fn placed_memory_text() -> String {
    let [live, placed, placed_bytes, held, held_bytes] = texture_memory_summary();
    format!(
        "; the title textures' host copies {}, of them {placed} made for placed views ({}) and {held} let go, waiting \
         for the card to finish with them ({})",
        live >> 20,
        placed_bytes >> 20,
        held_bytes >> 20
    )
}

pub(crate) fn reap_evicted_held() {
    use std::sync::atomic::Ordering::{Acquire, Release};
    if !EVICTED_PENDING.load(Acquire) {
        return;
    }
    let mut pending = {
        let mut queue = EVICTED_HELD.lock().unwrap_or_else(|e| e.into_inner());
        EVICTED_PENDING.store(false, Release);
        std::mem::take(&mut *queue)
    };
    if pending.is_empty() {
        return;
    }
    pending.retain(|held| {
        resource(held.0).host.made.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(copy, _)| copy_held(copy))
    });
    if !pending.is_empty() {
        let mut queue = EVICTED_HELD.lock().unwrap_or_else(|e| e.into_inner());
        queue.append(&mut pending);
        EVICTED_PENDING.store(true, Release);
    }
}

fn unmap_evict() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_PLACED_UNMAP_EVICT").ok().is_none_or(|v| !matches!(v.trim(), "0" | "off" | "false"));
        tracing::info!(
            on,
            "placed textures: the textures made for views of streamed memory are {} (COROQ_PLACED_UNMAP_EVICT)",
            if on { "let go once the title gives that memory back" } else { "kept for the run" }
        );
        on
    })
}

#[cfg(feature = "diagnostics")]
pub(crate) fn placed_evicted() -> u64 {
    PLACED_EVICTED.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) struct PlacedEvicted {
    enabled: bool,
    changed: Vec<u64>,
    removed: Vec<std::sync::Arc<PlacedEntry>>,
}

impl PlacedEvicted {
    pub(crate) fn new() -> Self {
        Self { enabled: unmap_evict(), changed: Vec::new(), removed: Vec::new() }
    }

    fn take_address(address: u64) -> Option<Self> {
        let mut map = PLACED_TEXTURES.write().unwrap_or_else(|e| e.into_inner());
        let entries = map.remove(&address)?;
        for entry in entries.values() {
            entry.evicted.store(true, std::sync::atomic::Ordering::Release);
        }
        Some(Self { enabled: true, changed: vec![address], removed: entries.into_values().collect() })
    }

    pub(crate) fn take_batch(&mut self, ranges: &[(u64, u64)]) {
        if ranges.is_empty() || !self.enabled {
            return;
        }
        let mut map = PLACED_TEXTURES.write().unwrap_or_else(|e| e.into_inner());
        for &(at, len) in ranges {
            self.take_from(&mut map, at, len);
        }
    }

    fn take_from(&mut self, map: &mut PlacedTable, at: u64, len: u64) {
        if len == 0 {
            return;
        }
        let start = self.changed.len();
        self.changed.extend(map.range(at..at.saturating_add(len)).map(|(&address, _)| address));
        for address in &self.changed[start..] {
            if let Some(entries) = map.remove(address) {
                for entry in entries.into_values() {
                    entry.evicted.store(true, std::sync::atomic::Ordering::Release);
                    self.removed.push(entry);
                }
            }
        }
    }

    fn finish(&mut self, retire: impl FnOnce(Vec<std::sync::Arc<PlacedEntry>>)) {
        if !self.enabled {
            return;
        }
        if !self.changed.is_empty() {
            for &address in &self.changed {
                CHANGES[change_bucket(address)].fetch_add(1, std::sync::atomic::Ordering::Release);
            }
            crate::submission::descriptor::stage::placed_textures_changed(&self.changed);
            self.changed.clear();
        }
        if !self.removed.is_empty() {
            PLACED_EVICTED.fetch_add(self.removed.len() as u64, std::sync::atomic::Ordering::Relaxed);
            retire(std::mem::take(&mut self.removed));
        }
        reap_evicted_held();
    }
}

impl Drop for PlacedEvicted {
    fn drop(&mut self) {
        self.finish(crate::host::retire);
    }
}

const PLACED_KEPT_MOST: usize = 16_384;

type PlacedKept = std::collections::HashMap<(u64, [u32; 14]), std::sync::Weak<PlacedEntry>>;

thread_local! {
    static PLACED_KEPT: std::cell::RefCell<PlacedKept> = std::cell::RefCell::new(PlacedKept::new());
    static PLACED_PIN: std::cell::RefCell<Option<std::sync::Arc<PlacedEntry>>> = const { std::cell::RefCell::new(None) };
}

fn placed_kept_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_TEXTURE_AT_CACHE").ok().is_some_and(|v| matches!(v.trim(), "1" | "on" | "true"));
        tracing::info!(
            on,
            "placed textures: each thread {} (COROQ_TEXTURE_AT_CACHE)",
            if on { "keeps the textures it found for placed views" } else { "looks placed views up in the shared table" }
        );
        on
    })
}

fn placed_resolve(
    address: u64,
    key: &[u32; 14],
    table: impl FnOnce(u64, &[u32; 14]) -> Option<std::sync::Arc<PlacedEntry>>,
) -> Option<std::sync::Arc<PlacedEntry>> {
    let hit = PLACED_KEPT
        .try_with(|map| map.borrow().get(&(address, *key)).and_then(std::sync::Weak::upgrade))
        .ok()
        .flatten();
    if let Some(entry) = hit.filter(|entry| entry.live()) {
        return Some(entry);
    }
    let found = table(address, key)?;
    let _ = PLACED_KEPT.try_with(|map| {
        let mut map = map.borrow_mut();
        if map.len() >= PLACED_KEPT_MOST {
            map.clear();
        }
        map.insert((address, *key), std::sync::Arc::downgrade(&found));
    });
    Some(found)
}

fn placed_lookup(
    address: u64,
    key: &[u32; 14],
    table: impl Fn(u64, &[u32; 14]) -> Option<std::sync::Arc<PlacedEntry>>,
) -> Option<This> {
    loop {
        let found = if placed_kept_on() { placed_resolve(address, key, &table)? } else { table(address, key)? };
        if !found.live() {
            continue;
        }
        return placed_pin(found);
    }
}

fn placed_pin(found: std::sync::Arc<PlacedEntry>) -> Option<This> {
    let this = found.get()?;
    let previous = PLACED_PIN.try_with(|pin| pin.replace(Some(found))).ok()?;
    drop(previous);
    Some(this)
}

fn placed_handed_off(this: This) {
    let previous = PLACED_PIN.try_with(|pin| {
        let mut pin = pin.borrow_mut();
        if pin.as_ref().and_then(|p| p.get()) == Some(this) { pin.take() } else { None }
    });
    drop(previous);
}

static PLACED_RAW: std::sync::Mutex<std::collections::BTreeSet<(u64, [u32; 14])>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

static PLACED_TWINS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(feature = "diagnostics")]
pub(crate) fn placed_filler_twins() -> u64 {
    PLACED_TWINS.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn placed_bytes(desc: &[u32; 14]) -> Option<u64> {
    let d = unsafe { desc.as_ptr().cast::<ResourceDesc>().read_unaligned() };
    if d.dimension == BUFFER {
        return None;
    }
    footprint(&d).map(|f| f.size)
}

pub(crate) fn placed_desc_key(desc: &[u32; 14]) -> [u32; 14] {
    let mut key = *desc;
    key[1] = 0;
    key[13] = 0;
    key
}

pub(crate) fn placed_bytes_from(desc: &[u32; 14], first: u32) -> Option<u64> {
    let d = unsafe { desc.as_ptr().cast::<ResourceDesc>().read_unaligned() };
    if first == 0 || d.dimension == BUFFER {
        return placed_bytes(desc);
    }
    let whole = placed_bytes(desc)?;
    let Some(t) = shared_texture_layout(&d).filter(|t| t.planes.len() == 1) else {
        return Some(whole);
    };
    let bytes = t.planes[0].layout.bytes_from(first);
    Some(bytes.next_multiple_of(t.alignment.max(1)).min(whole))
}

pub(crate) fn first_mip(view: &[u32]) -> u32 {
    const TEXTURE_2D: u32 = 4;
    const TEXTURE_2D_ARRAY: u32 = 5;
    const TEXTURE_3D: u32 = 8;
    const TEXTURE_CUBE: u32 = 9;
    const TEXTURE_CUBE_ARRAY: u32 = 10;
    match *view {
        [_, TEXTURE_2D | TEXTURE_2D_ARRAY | TEXTURE_3D | TEXTURE_CUBE | TEXTURE_CUBE_ARRAY, _, _, first, ..] => {
            first.min(15)
        }
        _ => 0,
    }
}

pub(crate) fn texture_at(address: u64, desc: &[u32; 14]) -> Option<This> {
    let raw = *desc;
    let key = placed_desc_key(desc);
    if raw != key {
        let mut seen = PLACED_RAW.lock().unwrap_or_else(|e| e.into_inner());
        if seen.insert((address, raw)) {
            let others = seen.range((address, [0; 14])..=(address, [u32::MAX; 14])).filter(|(_, r)| {
                let mut blank = *r;
                blank[1] = 0;
                blank[13] = 0;
                blank == key
            });
            if others.count() > 1 {
                PLACED_TWINS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
    placed_lookup(address, &key, texture_at_table)
}

fn texture_at_table(address: u64, desc: &[u32; 14]) -> Option<std::sync::Arc<PlacedEntry>> {
    texture_at_table_with(address, desc, || make_placed(address, desc))
}

fn texture_at_table_with(
    address: u64,
    desc: &[u32; 14],
    mut make: impl FnMut() -> Option<This>,
) -> Option<std::sync::Arc<PlacedEntry>> {
    for _ in 0..3 {
        let found = PLACED_TEXTURES
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&address)
            .and_then(|entries| entries.get(desc))
            .cloned();
        let entry = found.unwrap_or_else(|| {
            let mut map = PLACED_TEXTURES.write().unwrap_or_else(|e| e.into_inner());
            map.entry(address).or_default().entry(*desc).or_default().clone()
        });
        let initialized = entry.initialize(address, &mut make);
        if !entry.live() {
            continue;
        }
        if initialized {
            return Some(entry);
        }
        let mut map = PLACED_TEXTURES.write().unwrap_or_else(|e| e.into_inner());
        if let Some(entries) = map.get_mut(&address)
            && entries.get(desc).is_some_and(|current| std::sync::Arc::ptr_eq(current, &entry))
        {
            entries.remove(desc);
            if entries.is_empty() {
                map.remove(&address);
            }
        }
        return None;
    }
    None
}

fn make_placed(address: u64, desc: &[u32; 14]) -> Option<This> {
    use std::sync::atomic::Ordering::Relaxed;
    let d = unsafe { desc.as_ptr().cast::<ResourceDesc>().read_unaligned() };
    if address == 0 || d.dimension == BUFFER {
        return None;
    }
    crate::submission::list::looked_for_at(address);
    let mut out = std::ptr::null();
    let handle = crate::textures::mips::is_handle(address);
    let made = if handle {
        at_handle(address, d, 0, std::ptr::null(), &RESOURCE_IIDS[0], &mut out)
    } else {
        let r = new_address_resource(address, d, 0, std::ptr::null());
        r.host.placed.store(true, Relaxed);
        register_resource(r, &RESOURCE_IIDS[0], &mut out)
    };
    if made != S_OK || out.is_null() {
        return None;
    }
    if handle {
        resource(out).host.placed.store(true, Relaxed);
    }
    crate::textures::host_copies::placed_in_host_written(address, desc);
    if fills(&d) {
        let covered = ADDRESSED
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&address)
            .into_iter()
            .flatten()
            .any(|&o| evented(o as This) && footprint(&resource(o as This).desc).is_some_and(|f| within(out, f.size)));
        if covered {
            resource(out).host.evented.store(true, Relaxed);
            crate::textures::events::object_created(out, Creation::PlacedView);
        }
    }
    Some(out)
}

pub(crate) extern "system" fn create_placed(
    _: This,
    heap: This,
    offset: u64,
    desc: *const ResourceDesc,
    state: u32,
    clear: *const c_void,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    let Some(&desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    if heap.is_null() {
        return E_INVALIDARG;
    }
    let h = unsafe { &*heap.cast::<Heap>() };
    let fits = footprint(&desc).is_some_and(|info| {
        offset.is_multiple_of(info.alignment)
            && offset
                .checked_add(info.size)
                .is_some_and(|end| end <= h.desc.size)
    });
    if !fits {
        tracing::warn!(
            ?desc,
            offset,
            heap = h.desc.size,
            "placed resource does not fit"
        );
        return E_INVALIDARG;
    }
    object::add_ref(heap);
    let backing = Backing::Placed { heap, offset };
    let made = hand_out_resource(
        desc,
        h.desc.properties,
        h.desc.flags,
        backing,
        crate::submission::barriers::state_layout(state),
        clear,
        &[],
        iid,
        out,
    );
    if made == S_OK {
        evented_from_creation(unsafe { out.read() }, Creation::Heap);
    }
    made
}

extern "system" fn resource_query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    object::answer(
        RESOURCE,
        iid,
        object::is(iid, &RESOURCE_IIDS).then_some(this),
        out,
    )
}
extern "system" fn resource_release(this: This) -> u32 {
    object::release_boxed_leaving(this, Resource::leave)
}
extern "system" fn map(this: This, _sub: u32, read: *const c_void, out: *mut *mut u8) -> HRESULT {
    crate::host::ahead::map_observed();
    if let Backing::Handle(handle) = resource(this).backing {
        crate::textures::mips::object_mapped(handle);
        if !out.is_null() {
            unsafe { out.write(handle as *mut u8) };
        }
        return S_OK;
    }
    if !out.is_null() {
        let data = resource(this).data();
        if resource(this).desc.dimension == BUFFER {
            crate::host::ahead::mapped_buffer(data as usize, resource(this).desc.width as usize);
        }
        let data = if resource(this).desc.dimension == BUFFER && crate::memory::streamed::card_pieces::holds(data as u64, 1) {
            crate::memory::streamed::card_pieces::readable(data as u64, resource(this).desc.width, crate::memory::streamed::card_pieces::Reader::Map) as *mut u8
        } else {
            data
        };
        unsafe { out.write(data) };
        if resource(this).desc.dimension != BUFFER {
            crate::textures::events::object_mapped(this);
        }
        if resource(this).desc.dimension != BUFFER
            && let Some(buffer) = crate::memory::copy_back::mapped(this, read, out)
        {
            unsafe { out.write(buffer) };
        }
    }
    S_OK
}
extern "system" fn unmap(this: This, _sub: u32, _written: *const c_void) {
    if resource(this).desc.dimension != BUFFER && !matches!(resource(this).backing, Backing::Handle(_)) {
        crate::textures::events::object_unmapped(this);
    }
}
extern "system" fn resource_desc(this: This, out: *mut ResourceDesc) {
    if !out.is_null() {
        unsafe { out.write(resource(this).desc) };
    }
}
pub(crate) extern "system" fn custom_heap_properties(
    out: *mut HeapProperties,
    _: This,
    nodes: u32,
    kind: u32,
) -> *mut HeapProperties {
    const CUSTOM: u32 = 4;
    const NOT_AVAILABLE: u32 = 1;
    const WRITE_BACK: u32 = 3;
    const L0: u32 = 1;
    let nodes = nodes.max(1);
    let cpu_pages = match kind {
        1 => NOT_AVAILABLE,
        2 | 3 => WRITE_BACK,
        _ => 0,
    };
    let properties = HeapProperties {
        kind: CUSTOM,
        cpu_pages,
        pool: if cpu_pages == 0 { 0 } else { L0 },
        creation_nodes: nodes,
        visible_nodes: nodes,
    };
    if let Some(out) = unsafe { out.as_mut() } {
        *out = properties;
    }
    out
}

extern "system" fn gpu_address(this: This) -> u64 {
    let r = resource(this);
    let at = r.data() as u64;
    #[cfg(feature = "diagnostics")]
    if at >> 40 != 0 && !matches!(r.backing, Backing::Handle(_)) {
        static ONCE: [std::sync::Once; 2] = [std::sync::Once::new(), std::sync::Once::new()];
        let backing = match r.backing {
            Backing::Committed(Memory { of: Source::Title(attributes), .. }) => format!("committed, attributes {attributes:#x}"),
            Backing::Committed(_) => "committed in our own room".into(),
            Backing::Placed { offset, .. } => format!("placed in a heap at {offset:#x}"),
            Backing::Address(_) => "at a title address".into(),
            Backing::Handle(_) => "at a loaded handle".into(),
        };
        ONCE[usize::from(r.desc.dimension == BUFFER)].call_once(|| {
            tracing::warn!(address = format_args!("{at:#x}"), backing, desc = ?r.desc, "a GPU address above 40 bits")
        });
    }
    at
}
extern "system" fn heap_properties(
    this: This,
    properties: *mut HeapProperties,
    flags: *mut u32,
) -> HRESULT {
    let r = resource(this);
    unsafe {
        if let Some(p) = properties.as_mut() {
            *p = r.heap;
        }
        if let Some(f) = flags.as_mut() {
            *f = r.heap_flags;
        }
    }
    S_OK
}

static HEAP_FUNCTIONS: Table<24> = {
    let mut f = object::d3d12_object(object::missing_table::<HEAP, 24>());
    f[0] = heap_query as *const ();
    f[2] = heap_release as *const ();
    f[7] = object::parent_device as *const ();
    f[8] = heap_desc as *const ();
    Table(f)
};

static RESOURCE_FUNCTIONS: Table<32> = {
    let mut f = object::d3d12_object(object::missing_table::<RESOURCE, 32>());
    f[0] = resource_query as *const ();
    f[2] = resource_release as *const ();
    f[7] = object::parent_device as *const ();
    f[8] = map as *const ();
    f[9] = unmap as *const ();
    f[10] = resource_desc as *const ();
    f[11] = gpu_address as *const ();
    f[14] = heap_properties as *const ();
    Table(f)
};

#[cfg(test)]
mod late_end_tests {
    use super::*;
    use crate::submission::list::notes::for_test::{Owed, alone, ends, until};

    const PLACE: u64 = 0x35_0000_0000;

    fn texture(flags: u32) -> ResourceDesc {
        ResourceDesc {
            dimension: 3,
            alignment: 0,
            width: 64,
            height: 64,
            depth_or_array_size: 1,
            mip_levels: 1,
            format: 28,
            sample_count: 1,
            sample_quality: 0,
            layout: 0,
            flags,
        }
    }

    fn at_the_place(flags: u32) -> This {
        let (desc, mut made) = (texture(flags), std::ptr::null());
        let device = std::ptr::dangling();
        assert_eq!(create_at_address(device, PLACE, &desc, 0, std::ptr::null(), &RESOURCE_IIDS[0], &mut made), S_OK);
        made
    }

    #[test]
    fn a_texture_let_go_while_noted_calls_are_owed_is_no_longer_found_at_its_address_and_ends_after_them() {
        if !alone(module_path!(), "a_texture_let_go_while_noted_calls_are_owed_is_no_longer_found_at_its_address_and_ends_after_them") {
            return;
        }
        let owners = || textures().anchors.get(&PLACE).copied();
        for flags in [0, 1] {
            let (owed, [_, later]) = (Owed::new(), ends());
            let first = at_the_place(flags);
            assert!(object_at(PLACE).is_some() && owners() == Some(1));
            assert_eq!(resource_release(first), 0);
            assert!(object_at(PLACE).is_none() && owners().is_none(), "the title let it go, and it is found at its address");
            assert!(every_texture().contains(&(first as usize)), "it ended before the calls noted before it");
            let second = at_the_place(flags);
            assert!(second != first && object_at(PLACE).is_some() && owners() == Some(1));
            owed.carried_out();
            assert!(until(|| ends()[1] > later), "it never ended");
            assert!(object_at(PLACE).is_some() && owners() == Some(1), "its end took another from the address they shared");
            assert_eq!(resource_release(second), 0);
            assert!(object_at(PLACE).is_none() && owners().is_none());
        }
    }

    #[test]
    fn a_buffer_let_go_is_found_until_its_end_or_until_another_is_made_over_it() {
        if !alone(module_path!(), "a_buffer_let_go_is_found_until_its_end_or_until_another_is_made_over_it") {
            return;
        }
        use crate::memory::shadow::registered_around;
        let layout = Layout::from_size_align(1 << 16, 1 << 16).unwrap();
        let ptr = NonNull::new(unsafe { std::alloc::alloc_zeroed(layout) }).unwrap();
        let start = ptr.as_ptr() as u64;
        let buffer = |width: u64| {
            let (desc, mut made) = (texture(0), std::ptr::null());
            let desc = ResourceDesc { dimension: BUFFER, width, height: 1, format: 0, layout: 1, ..desc };
            let device = std::ptr::dangling();
            let iid = &RESOURCE_IIDS[0];
            assert_eq!(create_at_address(device, start, &desc, 0, std::ptr::null(), iid, &mut made), S_OK);
            made
        };
        for over in (0..16).map(|round| round % 4 != 0) {
            let (owed, [_, later], first) = (Owed::new(), ends(), buffer(1 << 14));
            assert_eq!(resource_release(first), 0);
            assert_eq!(registered_around(start, 256), Some((start, 1 << 14)), "a call noted before no longer finds it");
            let second = over.then(|| buffer(1 << 10));
            if over {
                assert_eq!(registered_around(start, 256), Some((start, 1 << 10)), "the one let go hides the one made since");
            }
            owed.carried_out();
            let left = over.then_some((start, 1 << 10));
            assert!(until(|| ends()[1] > later && registered_around(start, 256) == left), "it never ended");
            assert_eq!(second.map(|second| resource_release(second)), over.then_some(0));
            assert_eq!(registered_around(start, 256), None);
        }
        unsafe { std::alloc::dealloc(ptr.as_ptr(), layout) };
    }

    #[test]
    fn what_holds_memory_of_the_title_ends_on_the_thread_that_lets_it_go() {
        if !alone(module_path!(), "what_holds_memory_of_the_title_ends_on_the_thread_that_lets_it_go") {
            return;
        }
        let layout = Layout::from_size_align(1 << 20, 1 << 16).unwrap();
        let ptr = NonNull::new(unsafe { std::alloc::alloc_zeroed(layout) }).unwrap();
        let backing = Backing::Committed(Memory { ptr, of: Source::Title(0) });
        let heap = HeapProperties { kind: 1, cpu_pages: 0, pool: 0, creation_nodes: 0, visible_nodes: 0 };
        let (iid, mut made) = (&RESOURCE_IIDS[0], std::ptr::null());
        assert_eq!(hand_out_resource(texture(1), heap, 0, backing, 0, std::ptr::null(), &[], iid, &mut made), S_OK);
        let (there, [waited, _]) = (made as usize, ends());
        let owed = Owed::new();
        let letting_go = std::thread::spawn(move || resource_release(there as This));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!letting_go.is_finished(), "a thread of the layer would free the title's memory");
        assert!(every_texture().contains(&there) && object_at(ptr.as_ptr() as u64).is_some());
        owed.carried_out();
        assert_eq!(letting_go.join().unwrap(), 0);
        assert!(!every_texture().contains(&there) && ends()[0] > waited);
        unsafe { std::alloc::dealloc(ptr.as_ptr(), layout) };
    }
}

#[cfg(test)]
mod anchor_tests {
    use super::Textures;

    fn table() -> Textures {
        Textures { objects: std::collections::BTreeSet::new(), anchors: std::collections::BTreeMap::new() }
    }

    #[test]
    fn only_the_last_owner_at_an_address_lets_its_views_go() {
        let mut all = table();
        all.anchor(0x1000);
        all.anchor(0x1000);
        all.anchor(0x2000);
        assert!(!all.last_anchor_gone(0x1000));
        assert!(all.last_anchor_gone(0x1000));
        assert!(!all.last_anchor_gone(0x1000));
        assert!(all.last_anchor_gone(0x2000));
        assert!(all.anchors.is_empty());
    }

    #[test]
    fn an_address_without_owners_lets_nothing_go() {
        let mut all = table();
        assert!(!all.last_anchor_gone(0x3000));
        assert!(all.anchors.is_empty());
    }
}

#[cfg(test)]
mod readback_rows_tests {
    use super::PlacedFootprint;

    #[test]
    fn boxed_readback_preserves_row_tails_and_slice_gaps() {
        let dst = PlacedFootprint { offset: 32, format: 28, width: 80, height: 4, depth: 3, row_pitch: 336 };
        let (host, size, rows) = dst.host_rows([0; 3], [2, 2, 2]).unwrap();
        assert_eq!((host.offset, host.row_pitch, size), (0, 512, 6144));
        assert_eq!(rows.row, 8);
        assert_eq!(rows.span(), 1688);
        assert_eq!(rows.host_span(), 2568);
        assert_eq!(rows.offsets().collect::<Vec<_>>(), [(0, 0), (512, 336), (2048, 1344), (2560, 1680)]);
        let mut title = vec![0xff; 336 * 12];
        for (_, at) in rows.offsets() {
            title[at..at + rows.row].fill(0);
        }
        assert_eq!(title.iter().filter(|&&v| v == 0).count(), 32);
        assert_eq!(title[8], 0xff);
        assert_eq!(title[672], 0xff);
        assert_eq!(title[1688], 0xff);
    }

    #[test]
    fn smaller_mip_lands_only_at_the_requested_destination() {
        let dst = PlacedFootprint { offset: 512, format: 28, width: 80, height: 4, depth: 3, row_pitch: 336 };
        let (_, size, rows) = dst.host_rows([78, 2, 1], [2, 2, 2]).unwrap();
        assert_eq!(rows.offsets().collect::<Vec<_>>(), [(3384, 2328), (3896, 2664), (5432, 3672), (5944, 4008)]);
        assert_eq!(rows.span() as u64, dst.bytes().unwrap());
        assert!(rows.host_span() as u64 <= size);
        let mut title = vec![0xff; rows.span()];
        let mut staging = vec![0; size as usize];
        for (src, dst) in rows.offsets() {
            staging[src..src + 8].fill(42);
            title[dst..dst + rows.row].copy_from_slice(&staging[src..src + rows.row]);
        }
        assert_eq!(title.iter().filter(|&&b| b == 42).count(), 32);
        assert!(!title.contains(&0));
        for origin in [[79, 2, 1], [78, 3, 1], [78, 2, 2], [u32::MAX, 0, 0]] {
            assert!(dst.host_rows(origin, [2, 2, 2]).is_none());
        }
    }

    #[test]
    fn readback_uses_block_rows_and_checks_box_extents() {
        let dst = PlacedFootprint { offset: 0, format: 71, width: 16, height: 12, depth: 1, row_pitch: 48 };
        let (_, _, full) = dst.host_rows([0; 3], [16, 12, 1]).unwrap();
        assert_eq!((full.row, full.span()), (32, 128));
        let (_, _, part) = dst.host_rows([0; 3], [8, 8, 1]).unwrap();
        assert_eq!((part.row, part.span()), (16, 64));
        assert_eq!(part.offsets().collect::<Vec<_>>(), [(0, 0), (256, 48)]);
        assert!(dst.host_rows([0; 3], [20, 8, 1]).is_none());
        assert!(dst.host_rows([0; 3], [4, 4, 0]).is_none());
        let (_, _, shifted) = dst.host_rows([4, 4, 0], [8, 8, 1]).unwrap();
        assert_eq!(shifted.offsets().collect::<Vec<_>>(), [(264, 56), (520, 104)]);
        assert_eq!(shifted.span(), 120);
        assert!(dst.host_rows([2, 4, 0], [8, 8, 1]).is_none());
    }
}
