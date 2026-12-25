// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) mod dump;
mod layout;
pub(crate) mod lost;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use coroq_formats::texture::{Dimension, Texture};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_BARRIER_LAYOUT_COMMON, D3D12_CLEAR_VALUE, D3D12_FENCE_FLAG_NONE, D3D12_PACKED_MIP_INFO, D3D12_RESOURCE_DESC,
    D3D12_RESOURCE_DIMENSION_BUFFER, D3D12_RESOURCE_DIMENSION_TEXTURE2D, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
    D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_SUBRESOURCE_TILING,
    D3D12_TEXTURE_LAYOUT_64KB_UNDEFINED_SWIZZLE, D3D12_TILE_MAPPING_FLAG_NONE, D3D12_TILE_RANGE_FLAG_NONE,
    D3D12_TILE_RANGE_FLAG_SKIP, D3D12_TILE_REGION_SIZE, D3D12_TILE_SHAPE, D3D12_TILED_RESOURCE_COORDINATE,
    D3D12_TILED_RESOURCES_TIER_2, ID3D12CommandQueue, ID3D12Device10, ID3D12Fence, ID3D12Heap,
    ID3D12ProtectedResourceSession, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R11G11B10_FLOAT, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R32G32B32A32_FLOAT,
};

use super::blocks::{self, Shape};
use super::{
    COUNT, Console, Facts, Gathered, LAID_OUT, LAST, Layout, One, PAGE, Place, Released, Spot, bytes_of, common_bytes,
    facts_with, formats, half_targets, heap_flags, heaps_for, in_blocks, read_sources, rules, seats,
};
use crate::host::vendor_profile::NVIDIA;
use layout::{Asked, Laid, Part};

const TILE: u64 = PAGE as u64;
const BUFFERS: usize = 2;
const PACKED_TILE: u32 = u32::MAX;

fn on_from(setting: Option<&str>, tier: i32, for_this_card: bool) -> bool {
    tier >= D3D12_TILED_RESOURCES_TIER_2.0 && (setting.map(str::trim) == Some("1") || for_this_card)
}

fn left_to_the_card(setting: Option<&str>) -> bool {
    setting.map(str::trim) == Some("auto")
}

pub(super) fn for_this_card() -> bool {
    let rays_off = crate::raytracing::structures::rays_off();
    left_to_the_card(std::env::var("COROQ_ALIAS_TILES").ok().as_deref())
        && small_and_traces(crate::host::vendor(), crate::memory::card_budget::up_to_ten_gb(), rays_off)
        && !lost::before()
}

fn small_and_traces(vendor: u32, up_to_ten_gb: bool, rays_off: bool) -> bool {
    vendor == NVIDIA && up_to_ten_gb && !rays_off
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Buffers {
    Apart,
    WhereNoneGoesOn,
    Everywhere,
}

fn buffers_from(setting: Option<&str>) -> Buffers {
    match setting.map(str::trim) {
        Some("1") => Buffers::WhereNoneGoesOn,
        Some("2") => Buffers::Everywhere,
        _ => Buffers::Apart,
    }
}

fn buffers() -> Buffers {
    static BUFFERS: OnceLock<Buffers> = OnceLock::new();
    *BUFFERS.get_or_init(|| {
        let setting = std::env::var("COROQ_ALIAS_TILES_BUFFERS").ok();
        let buffers = buffers_from(setting.as_deref());
        tracing::info!(
            asked = setting,
            "alias pool tiles: the buffers {} (COROQ_ALIAS_TILES_BUFFERS: off by default, 1 on the pages of the textures but \
             those the title goes on with, 2 on the pages of all of them)",
            match buffers {
                Buffers::Apart => "lie apart from the textures",
                Buffers::WhereNoneGoesOn =>
                    "share the title's pages with the textures, and one the title goes on with has memory of its own where a \
                     buffer lies over it",
                Buffers::Everywhere => "share the title's pages with the textures, those the title goes on with too",
            },
        );
        buffers
    })
}

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let setting = std::env::var("COROQ_ALIAS_TILES").ok();
        let tier = crate::memory::sparse::host_tier();
        let on = on_from(setting.as_deref(), tier, for_this_card());
        if on {
            lost::in_pages();
        }
        tracing::info!(
            on,
            asked = setting,
            tier,
            "alias pool tiles: the textures that share memory {} (COROQ_ALIAS_TILES: off by default, 1 pages wherever they \
             take less, auto pages on NVIDIA cards up to 10 GB while ray tracing is on, until a card is lost with them)",
            if on {
                "are mapped in pages of 64 KB, each page of the title's memory to one of the card's"
            } else {
                "take one block of a heap each"
            },
        );
        on
    })
}

pub(super) struct Under {
    pub(super) blocks: Vec<u32>,
    pub(super) title: Option<Arc<Texture>>,
    pub(super) casts: Box<[u32]>,
}

struct Tiling {
    tiles: u32,
    shape: [u32; 2],
    levels: Vec<D3D12_SUBRESOURCE_TILING>,
    packed: D3D12_PACKED_MIP_INFO,
}

pub(crate) fn reserved(desc: &D3D12_RESOURCE_DESC) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC { Alignment: 0, Layout: D3D12_TEXTURE_LAYOUT_64KB_UNDEFINED_SWIZZLE, ..*desc }
}

fn tiling_of(device: &ID3D12Device10, desc: &D3D12_RESOURCE_DESC, casts: &[u32]) -> Option<Tiling> {
    let casts: Vec<DXGI_FORMAT> = casts.iter().map(|&f| DXGI_FORMAT(f as i32)).collect();
    let mut made: Option<ID3D12Resource> = None;
    unsafe {
        device.CreateReservedResource2(
            &reserved(desc),
            D3D12_BARRIER_LAYOUT_COMMON,
            None::<*const D3D12_CLEAR_VALUE>,
            None::<&ID3D12ProtectedResourceSession>,
            (!casts.is_empty()).then_some(casts.as_slice()),
            &mut made,
        )
    }
    .ok()?;
    let made = made?;
    let levels = u32::from(unsafe { made.GetDesc() }.MipLevels) * u32::from(desc.DepthOrArraySize);
    let (mut tiles, mut count) = (0, levels);
    let (mut packed, mut shape) = (D3D12_PACKED_MIP_INFO::default(), D3D12_TILE_SHAPE::default());
    let mut there = vec![D3D12_SUBRESOURCE_TILING::default(); levels as usize];
    unsafe {
        device.GetResourceTiling(
            &made,
            Some(&mut tiles),
            Some(&mut packed),
            Some(&mut shape),
            Some(&mut count),
            0,
            there.as_mut_ptr(),
        );
    }
    (tiles != 0 && tiles != u32::MAX && count == levels).then_some(Tiling {
        tiles,
        shape: [shape.WidthInTexels, shape.HeightInTexels],
        levels: there,
        packed,
    })
}

fn blocks_of(tiling: &Tiling, title: &Texture) -> Option<Vec<Option<u32>>> {
    let [plane] = title.planes.as_slice() else { return None };
    let there = &plane.layout;
    let [across, down, _] = there.block;
    let side = there.desc.block;
    let slices = there.slices;
    let mips = u32::try_from(tiling.levels.len()).ok()?.checked_div(slices)?;
    if there.desc.dimension != Dimension::Tex2d
        || there.desc.samples != 1
        || there.desc.swizzle.block_size_log2() != Some(TILE.trailing_zeros())
        || tiling.shape != [across * side, down * side]
        || mips * slices != tiling.levels.len() as u32
        || there.mips.len() < mips as usize
    {
        return None;
    }
    let block = |slice: u32, mip: u32, x: u32, y: u32| {
        let level = &there.mips[mip as usize];
        let base = (u64::from(slice) * there.slice_size / TILE) as u32;
        if level.tail.is_some() {
            return Some(base);
        }
        let row = level.pitch / across;
        (x < row && y < level.rows / down).then(|| base + (level.offset / TILE) as u32 + y * row + x)
    };
    let mut blocks = vec![None; tiling.tiles as usize];
    let mut taken = HashSet::new();
    let mut stands_for = |tile: u32, block: Option<u32>| {
        if let Some(at) = blocks.get_mut(tile as usize)
            && let Some(block) = block.filter(|&block| taken.insert(block))
        {
            *at = Some(block);
        }
    };
    for slice in 0..slices {
        for mip in 0..mips {
            let level = &tiling.levels[(slice * mips + mip) as usize];
            if level.StartTileIndexInOverallResource == PACKED_TILE {
                continue;
            }
            let row = level.WidthInTiles;
            for (x, y) in (0..u32::from(level.HeightInTiles)).flat_map(|y| (0..row).map(move |x| (x, y))) {
                stands_for(level.StartTileIndexInOverallResource + y * row + x, block(slice, mip, x, y));
            }
        }
    }
    let packed = &tiling.packed;
    if slices == 1 && packed.NumTilesForPackedMips == 1 {
        let first = u32::from(packed.NumStandardMips);
        let under: BTreeSet<Option<u32>> = (first..(first + u32::from(packed.NumPackedMips)).min(mips))
            .flat_map(|mip| {
                let level = &there.mips[mip as usize];
                let (wide, high) = (level.width.div_ceil(across), level.height.div_ceil(down));
                (0..high).flat_map(move |y| (0..wide).map(move |x| (mip, x, y)))
            })
            .map(|(mip, x, y)| block(0, mip, x, y))
            .collect();
        if under.len() == 1 {
            stands_for(packed.StartTileIndexInOverallResource, under.into_iter().next().flatten());
        }
    }
    Some(blocks)
}

fn may_be_mapped(desc: &D3D12_RESOURCE_DESC) -> bool {
    desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && desc.SampleDesc.Count == 1
        && !desc.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL)
        && (desc.DepthOrArraySize == 1 || desc.MipLevels == 1)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Whole = 0,
    Paged = 1,
    Exact = 2,
}

fn is_buffer(one: &One) -> bool {
    one.desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER
}

fn class(one: &One, buffers: Buffers) -> usize {
    if is_buffer(one) && buffers == Buffers::Apart { BUFFERS } else { one.heap }
}

fn ask(one: &One, console: &Console, under: &Under, tiling: Option<&Tiling>, buffers: Buffers) -> (Asked, Kind) {
    let at = |k: usize| {
        console.on_pages.get(k).map(|&(page, from, to)| Part { page, from: from as u32, to: to as u32 })
    };
    let class = class(one, buffers);
    let allowed = one.size.max(console.bytes) / 4 * 5;
    let Some(tiling) = tiling.filter(|tiling| u64::from(tiling.tiles) * TILE <= allowed) else {
        let parts = (0..(one.size / TILE) as usize).map(at).collect();
        return (Asked { class, whole: Some((one.alignment / TILE) as u32), parts }, Kind::Whole);
    };
    let exact = under.title.as_deref().filter(|_| one.address % PAGE == 0).and_then(|title| blocks_of(tiling, title));
    match exact {
        Some(blocks) => {
            let page = |block: u32| under.blocks.binary_search(&block).ok().and_then(at);
            (Asked { class, whole: None, parts: blocks.into_iter().map(|block| block.and_then(page)).collect() }, Kind::Exact)
        }
        None => (Asked { class, whole: None, parts: (0..tiling.tiles as usize).map(at).collect() }, Kind::Paged),
    }
}

fn float_pair(a: &D3D12_RESOURCE_DESC, b: &D3D12_RESOURCE_DESC) -> bool {
    let float = |d: &D3D12_RESOURCE_DESC| {
        d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
            && (d.Flags & (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)).0 != 0
            && matches!(
                d.Format,
                DXGI_FORMAT_R11G11B10_FLOAT | DXGI_FORMAT_R16G16B16A16_FLOAT | DXGI_FORMAT_R32G32B32A32_FLOAT
            )
    };
    a.Format != b.Format && float(a) && float(b)
}

fn keep_apart(ones: &[One], console: &[Console], shares: &mut [Vec<bool>]) -> [usize; 2] {
    let common = common_bytes(console);
    let half = if half_targets::enabled() { half_targets::alone(ones) } else { Vec::new() };
    for &i in &half {
        for j in 0..ones.len() {
            (shares[i][j], shares[j][i]) = (false, false);
        }
    }
    let mut torn = 0;
    for i in 0..ones.len() {
        for j in i + 1..ones.len() {
            let (a, b) = (&ones[i].desc, &ones[j].desc);
            if shares[i][j]
                && common[i][j] < console[i].bytes.max(console[j].bytes)
                && (float_pair(a, b) || (rules::isolate_shore() && rules::shore_pair(a, b)))
            {
                (shares[i][j], shares[j][i]) = (false, false);
                torn += 1;
            }
        }
    }
    [half.len(), torn]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    heap: u32,
    at: u32,
    count: u32,
}

fn runs(spots: &[layout::Spot]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for spot in spots {
        match runs.last_mut() {
            Some(run) if run.heap == spot.heap && run.at + run.count == spot.tile => run.count += 1,
            _ => runs.push(Run { heap: spot.heap, at: spot.tile, count: 1 }),
        }
    }
    runs
}

type Description = ([u64; 7], Box<[u32]>);

fn description(desc: &D3D12_RESOURCE_DESC, casts: &[u32]) -> Description {
    let shape = [
        desc.Width,
        u64::from(desc.Height),
        u64::from(desc.DepthOrArraySize),
        u64::from(desc.MipLevels),
        desc.Format.0 as u64,
        desc.Flags.0 as u64,
        u64::from(desc.SampleDesc.Count),
    ];
    (shape, casts.into())
}

fn asked(device: &ID3D12Device10, there: &Gathered, buffers: Buffers) -> (Vec<Asked>, [usize; 3]) {
    let mut tilings: HashMap<Description, Option<Tiling>> = HashMap::new();
    let mut kinds = [0; 3];
    let asked = there
        .ones
        .iter()
        .zip(&there.console)
        .zip(&there.under)
        .map(|((one, console), under)| {
            let tiling = if may_be_mapped(&one.desc) {
                tilings
                    .entry(description(&one.desc, &under.casts))
                    .or_insert_with(|| tiling_of(device, &one.desc, &under.casts))
                    .as_ref()
            } else {
                None
            };
            let (asked, kind) = ask(one, console, under, tiling, buffers);
            kinds[kind as usize] += 1;
            asked
        })
        .collect();
    (asked, kinds)
}

struct Plan {
    shares: Vec<Vec<bool>>,
    by_format: u64,
    half: usize,
    torn: usize,
    laid: Laid,
}

fn plan(there: &Gathered, policy: &formats::Policy, asked: &[Asked], most: usize) -> Plan {
    let Gathered { ones, all, console, table, .. } = there;
    let mut shares = table.shares.clone();
    let formats: Vec<i32> = ones.iter().map(|one| one.desc.Format.0).collect();
    let by_format = policy.restrict(&formats, all, &mut shares);
    let [half, torn] = keep_apart(ones, console, &mut shares);
    let laid = layout::lay(asked, &shares, most);
    Plan { shares, by_format, half, torn, laid }
}

pub(super) fn lay_out(
    there: &Gathered,
    range: (usize, usize),
    placement: u64,
    aside: &mut Vec<ID3D12Heap>,
    released: &mut Released,
    policy: &formats::Policy,
) -> Option<Layout> {
    let began = std::time::Instant::now();
    let host = crate::host::host()?;
    let Gathered { ones, all, console, table, .. } = there;
    let short = policy.automatic.then(|| policy.short_of_room(formats::alike_when_short()).swap_remove(0).0);
    let policy = short.as_ref().unwrap_or(policy);
    let most = usize::try_from(blocks::most() / TILE).unwrap_or(usize::MAX);
    let buffers = buffers();
    let (asked, kinds) = asked(host.device10()?, there, buffers);
    let Plan { shares, by_format, half, torn, laid } = plan(there, policy, &asked, most);
    if !laid.respects(&asked, &shares, most) {
        tracing::error!(
            members = ones.len(),
            "alias pool tiles: the layout of {:#x}+{:#x} breaks its own rules and is not used: blocks instead",
            range.0,
            range.1 - range.0
        );
        return None;
    }
    let bytes = laid.tiles() as u64 * TILE;
    let title = all.iter().flatten().collect::<HashSet<_>>().len() as u64 * TILE;
    let under = under_buffers(ones, &laid);
    let blocks = bytes_of(ones, &in_blocks(there, policy).placed);
    let smaller = bytes <= blocks;
    tracing::info!(
        "alias pool tiles: {:#x}+{:#x}, {} members: {} mapped on the title's own pages, {} page after page, {} in one \
         piece; {} MB in tiles ({} MB of them under buffers, {} MB under textures too, {} MB no page of the title stands \
         for) where blocks take {} MB, \
         over {} MB of the title's pages; kept apart: {by_format} pairs by format, {torn} float pairs that overlap in \
         part, {half} half-size targets; laid out in {:.1} ms{}",
        range.0,
        range.1 - range.0,
        ones.len(),
        kinds[Kind::Exact as usize],
        kinds[Kind::Paged as usize],
        kinds[Kind::Whole as usize],
        bytes >> 20,
        under[0] >> 20,
        under[1] >> 20,
        (laid.without_page() as u64 * TILE) >> 20,
        blocks >> 20,
        title >> 20,
        began.elapsed().as_secs_f64() * 1e3,
        if smaller { "" } else { "; not smaller than blocks, which are used instead" },
    );
    if !smaller {
        return None;
    }
    let flags = heap_flags(there.one_heap);
    let mut alignment = vec![1; laid.heaps.len()];
    for (one, spots) in asked.iter().zip(&laid.spots) {
        if let (Some(align), Some(spot)) = (one.whole, spots.first()) {
            alignment[spot.heap as usize] = align.max(alignment[spot.heap as usize]);
        }
    }
    let wanted: Vec<Shape> = laid
        .heaps
        .iter()
        .zip(&alignment)
        .map(|(heap, &align)| {
            let alignment = u64::from(align) * TILE;
            Shape { bytes: (heap.tiles() as u64 * TILE).next_multiple_of(alignment), alignment, flags: flags[heap.class].0 }
        })
        .collect();
    let (heaps, held) = heaps_for(host, range, &wanted, aside, released).ok()?;
    COUNT[LAID_OUT].fetch_add(1, Ordering::Relaxed);
    LAST[0].store(ones.len() as u64, Ordering::Relaxed);
    LAST[1].store(ones.iter().map(|one| one.size).sum(), Ordering::Relaxed);
    LAST[2].store(held, Ordering::Relaxed);
    let together = laid.together();
    let facts: Vec<Facts> = facts_with(all, &table.any, |i| laid.spots[i].len() as u64 * TILE, |i, j| together[i][j]);
    let seats = seats::on().then(|| seats_of(ones, console, &together, buffers));
    let places = ones
        .iter()
        .zip(&asked)
        .zip(laid.spots.iter().zip(&facts))
        .enumerate()
        .map(|(at, ((one, asked), (spots, &facts)))| {
            let spot = match (asked.whole, spots.first()) {
                (Some(_), Some(first)) => Spot::At { heap: first.heap as usize, offset: u64::from(first.tile) * TILE },
                _ => Spot::Tiles(runs(spots).into()),
            };
            let seat = seats.as_ref().map(|seats| seats::Seat::new(seats, at));
            (one.address, Place { spot, desc: one.desc, facts, seat })
        })
        .collect();
    Some(Layout { range, placement, heaps, places, reads: read_sources(ones, &table.reads) })
}

fn under_buffers(ones: &[One], laid: &Laid) -> [u64; 2] {
    let mut under = [0; 2];
    for by in laid.held() {
        let buffers = by.iter().filter(|&&i| is_buffer(&ones[i])).count();
        under[0] += if buffers > 0 { TILE } else { 0 };
        under[1] += if buffers > 0 && buffers < by.len() { TILE } else { 0 };
    }
    under
}

fn seats_of(ones: &[One], console: &[Console], together: &[Vec<bool>], buffers: Buffers) -> Arc<seats::Seats> {
    let taken_to_be_written = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET
        | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL
        | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    let common = common_bytes(console);
    let whole: Vec<u64> =
        console.iter().map(|c| c.on_pages.iter().map(|&(_, from, to)| (to - from) as u64).sum()).collect();
    let covers = |over: usize, under: usize| common[under][over] >= whole[under];
    let untold = |i: usize| is_buffer(&ones[i]) && buffers != Buffers::Everywhere;
    seats::Seats::of(together, covers, |i| untold(i) || (ones[i].desc.Flags & taken_to_be_written).0 == 0)
}

#[derive(Clone)]
pub(super) struct Runs(Arc<[Run]>);

impl From<Vec<Run>> for Runs {
    fn from(runs: Vec<Run>) -> Self {
        Self(runs.into())
    }
}

#[derive(Clone)]
pub(crate) struct Map {
    heaps: Vec<ID3D12Heap>,
    runs: Runs,
}

impl Map {
    pub(super) fn new(heaps: &[ID3D12Heap], runs: &Runs) -> Self {
        Self { heaps: heaps.to_vec(), runs: runs.clone() }
    }

    fn used(&self) -> impl Iterator<Item = (u32, &ID3D12Heap)> {
        (0..).zip(&self.heaps).filter(|&(n, _)| self.runs.0.iter().any(|run| run.heap == n))
    }

    pub(super) fn take(&self, texture: &ID3D12Resource) -> bool {
        let Some(host) = crate::host::host() else { return false };
        let expected: u32 = self.runs.0.iter().map(|run| run.count).sum();
        let mut tiles = 0;
        unsafe { host.device.GetResourceTiling(texture, Some(&mut tiles), None, None, None, 0, std::ptr::null_mut()) };
        let held = |(n, heap): (u32, &ID3D12Heap)| super::hold_nth(texture, heap, n);
        if tiles != expected || fence(host).is_none() || !self.used().all(held) {
            return false;
        }
        let mut due = lock(&DUE);
        due.push(Due { texture: texture.clone(), tiles, map: self.clone() });
        PENDING.store(true, Ordering::Release);
        true
    }
}

struct Due {
    texture: ID3D12Resource,
    tiles: u32,
    map: Map,
}

unsafe impl Send for Due {}
unsafe impl Sync for Due {}

impl Due {
    fn send(&self, queue: &ID3D12CommandQueue) -> [u32; 3] {
        let runs = &self.map.runs.0;
        let start = D3D12_TILED_RESOURCE_COORDINATE::default();
        let every = D3D12_TILE_REGION_SIZE { NumTiles: self.tiles, UseBox: false.into(), ..Default::default() };
        let at: Vec<u32> = runs.iter().map(|run| run.at).collect();
        let counts: Vec<u32> = runs.iter().map(|run| run.count).collect();
        let mut calls = 0;
        for (n, heap) in self.map.used() {
            calls += 1;
            let flag = |run: &Run| if run.heap == n { D3D12_TILE_RANGE_FLAG_NONE } else { D3D12_TILE_RANGE_FLAG_SKIP };
            let flags: Vec<_> = runs.iter().map(flag).collect();
            unsafe {
                queue.UpdateTileMappings(
                    &self.texture,
                    1,
                    Some(&start),
                    Some(&every),
                    heap,
                    runs.len() as u32,
                    Some(flags.as_ptr()),
                    Some(at.as_ptr()),
                    Some(counts.as_ptr()),
                    D3D12_TILE_MAPPING_FLAG_NONE,
                );
            }
        }
        [calls, runs.len() as u32, self.tiles]
    }
}

fn map(queue: &ID3D12CommandQueue, due: &[Due]) {
    let all = due.iter().map(|due| due.send(queue)).fold([0; 3], |all: [u32; 3], one| [0, 1, 2].map(|n| all[n] + one[n]));
    crate::host::queue_trail::tiles(queue, crate::host::queue_trail::Mapping::Pool, all);
}

static DUE: Mutex<Vec<Due>> = Mutex::new(Vec::new());
static PENDING: AtomicBool = AtomicBool::new(false);
static SENDING: Mutex<()> = Mutex::new(());
static SENT: AtomicU64 = AtomicU64::new(0);
static WAITED: AtomicU64 = AtomicU64::new(0);
static UNDER_WAY: Mutex<Vec<(u64, Arc<[Due]>)>> = Mutex::new(Vec::new());
static HELD: AtomicBool = AtomicBool::new(false);

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(|e| e.into_inner())
}

static FENCE: OnceLock<Option<ID3D12Fence>> = OnceLock::new();

fn fence(host: &crate::host::Host) -> Option<&'static ID3D12Fence> {
    FENCE.get_or_init(|| unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.ok()).as_ref()
}

pub(crate) fn is_its_fence(fence: &ID3D12Fence) -> bool {
    FENCE.get().is_some_and(|own| own.as_ref() == Some(fence))
}

fn send(host: &crate::host::Host, fence: &ID3D12Fence) {
    let _sending = lock(&SENDING);
    let due = std::mem::take(&mut *lock(&DUE));
    if !due.is_empty() {
        let value = SENT.load(Ordering::Relaxed) + 1;
        MAPPED[0].fetch_add(due.len() as u64, Ordering::Relaxed);
        MAPPED[1].fetch_add(due.iter().map(|due| u64::from(due.tiles)).sum(), Ordering::Relaxed);
        let due: Arc<[Due]> = due.into();
        lock(&UNDER_WAY).push((value, due.clone()));
        host.pool_tiles_send(fence, value, Box::new(move |queue| map(queue, &due)));
        SENT.store(value, Ordering::Release);
        HELD.store(true, Ordering::Release);
    }
    let due = lock(&DUE);
    PENDING.store(!due.is_empty(), Ordering::Release);
}

fn let_go(fence: &ID3D12Fence) {
    let passed = unsafe { fence.GetCompletedValue() };
    let gone: Vec<(u64, Arc<[Due]>)> = {
        let mut held = lock(&UNDER_WAY);
        let gone = held.extract_if(.., |sent| sent.0 <= passed).collect();
        HELD.store(!held.is_empty(), Ordering::Release);
        gone
    };
    drop(gone);
}

pub(crate) fn ahead_of(host: &crate::host::Host, compute: bool) {
    let (pending, held) = (PENDING.load(Ordering::Acquire), HELD.load(Ordering::Acquire));
    let sent = SENT.load(Ordering::Acquire);
    let behind = compute && sent > WAITED.load(Ordering::Acquire);
    if !pending && !held && !behind {
        return;
    }
    let Some(fence) = fence(host) else { return };
    if held {
        let_go(fence);
    }
    if pending {
        send(host, fence);
    }
    let sent = SENT.load(Ordering::Acquire);
    if compute && sent > WAITED.load(Ordering::Acquire) {
        host.compute_behind_pool_tiles(fence, sent);
        WAITED.fetch_max(sent, Ordering::Release);
    }
}

static MAPPED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

#[cfg(feature = "diagnostics")]
pub(super) fn mapped() -> [u64; 2] {
    MAPPED.each_ref().map(|n| n.load(Ordering::Relaxed))
}

#[cfg(test)]
pub(crate) mod tests;
