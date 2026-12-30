// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex, RwLock};

use windows::Win32::Graphics::Direct3D12::*;

use crate::host::HostList;
use crate::textures::resource::HostTexture;

macro_rules! once {
    ($($arg:tt)*) => {{
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::warn!($($arg)*));
    }};
}

macro_rules! once_by {
    ($case:expr, $($arg:tt)*) => {{
        static ONCE: [std::sync::Once; CASES] = [const { std::sync::Once::new() }; CASES];
        ONCE[$case as usize].call_once(|| tracing::warn!($($arg)*));
    }};
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Case {
    RegionMap = 0,
    QueryTarget = 1,
    WaterTarget = 2,
    Item = 3,
    ReadMap = 4,
}

const CASES: usize = 5;

struct Block {
    buffer: ID3D12Resource,
    data: usize,
    at: u64,
    size: u64,
}

impl Block {
    fn make(size: u64) -> Option<Block> {
        let (buffer, data) = committed(size)?;
        Some(Block::given(buffer, data, 0, size))
    }

    fn beside_others(size: u64) -> Option<Block> {
        let mut row = ROW.lock().unwrap_or_else(|e| e.into_inner());
        let (buffer, data, at) = row.next(size, committed)?;
        Some(Block::given(buffer, data, at, size))
    }

    fn given(buffer: ID3D12Resource, data: usize, at: u64, size: u64) -> Block {
        add(MADE, 1);
        add(MADE_BYTES, size);
        Block { buffer, data, at, size }
    }
}

fn committed(size: u64) -> Option<(ID3D12Resource, usize)> {
    let host = crate::host::host()?;
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size.max(1),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut buffer: Option<ID3D12Resource> = None;
    let made = unsafe {
        host.device.CreateCommittedResource(
            &heap,
            D3D12_HEAP_FLAG_NONE,
            &desc,
            D3D12_RESOURCE_STATE_COPY_DEST,
            None,
            &mut buffer,
        )
    };
    if let Err(e) = made {
        once!(error = %e, size, "readback buffers: none could be made for a texture the card writes and the CPU reads (said once)");
        return None;
    }
    let buffer = buffer?;
    crate::memory::host_pools::committed(crate::memory::host_pools::Pool::ReadBack, &heap, &buffer);
    let mut data = std::ptr::null_mut();
    unsafe {
        if buffer.Map(0, None, Some(&mut data)).is_err() || data.is_null() {
            return None;
        }
        std::ptr::write_bytes(data.cast::<u8>(), 0, size as usize);
    }
    Some((buffer, data as usize))
}

const PLACE: u64 = D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT as u64;

fn places(size: u64) -> u64 {
    size.max(1).next_multiple_of(PLACE)
}

struct Row<B> {
    whole: Option<(B, usize)>,
    size: u64,
    taken: u64,
}

static ROW: Mutex<Row<ID3D12Resource>> = Mutex::new(Row::of(0));

impl<B: Clone> Row<B> {
    const fn of(size: u64) -> Row<B> {
        Row { whole: None, size, taken: 0 }
    }

    fn next(&mut self, size: u64, make: impl FnOnce(u64) -> Option<(B, usize)>) -> Option<(B, usize, u64)> {
        let (at, end) = (self.taken, self.taken + places(size));
        if end > self.size {
            return None;
        }
        if self.whole.is_none() {
            self.whole = make(self.size);
        }
        let Some((buffer, data)) = &self.whole else {
            self.size = 0;
            return None;
        };
        self.taken = end;
        Some((buffer.clone(), data + at as usize, at))
    }
}

fn in_a_row() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_READBACKS_IN_A_ROW").ok().as_deref());
        tracing::info!(
            on,
            "readback buffers: those the title makes again at a change of mode are made {} (COROQ_READBACKS_IN_A_ROW)",
            if on { "side by side in one buffer" } else { "one by one" }
        );
        on
    })
}

pub(crate) fn made_again() {
    let size = if in_a_row() { kept().by_resource.values().map(|k| places(k.size)).sum() } else { 0 };
    let former = std::mem::replace(&mut *ROW.lock().unwrap_or_else(|e| e.into_inner()), Row::of(size));
    if let Some((buffer, _)) = former.whole {
        crate::host::retire_aside(buffer);
    }
}

fn release(buffer: ID3D12Resource, size: u64) {
    add(RELEASED, 1);
    add(RELEASED_BYTES, size);
    crate::host::retire(buffer);
}

pub(crate) struct Kept {
    case: Case,
    buffer: ID3D12Resource,
    data: usize,
    size: u64,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    rows: u32,
    row_bytes: u64,
    in_air: Mutex<VecDeque<u64>>,
    ran_sent: AtomicU64,
    #[cfg(feature = "diagnostics")]
    checked: AtomicU64,
}

struct ItemBlock {
    block: Block,
    visibility: Option<Arc<super::item::Visibility>>,
    source: super::source::Source,
    subresource: u32,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    rows: u32,
}

#[derive(Default)]
struct Kepts {
    by_resource: HashMap<usize, Arc<Kept>>,
    #[cfg(feature = "diagnostics")]
    by_data: HashMap<usize, Arc<Kept>>,
    first: Vec<(Arc<Kept>, Arc<HostTexture>)>,
    items: HashMap<usize, ItemBlock>,
}

static KEPT: LazyLock<RwLock<Kepts>> = LazyLock::new(RwLock::default);

fn kept() -> std::sync::RwLockReadGuard<'static, Kepts> {
    KEPT.read().unwrap_or_else(|e| e.into_inner())
}

fn kept_mut() -> std::sync::RwLockWriteGuard<'static, Kepts> {
    KEPT.write().unwrap_or_else(|e| e.into_inner())
}

const ASKED: usize = 0;
const AGAIN: usize = ASKED + CASES;
const MADE_BY: usize = AGAIN + 1;
const MADE_BYTES_BY: usize = MADE_BY + CASES;
const MADE: usize = MADE_BYTES_BY + CASES;
const MADE_BYTES: usize = MADE + 1;
const RELEASED: usize = MADE + 2;
const RELEASED_BYTES: usize = MADE + 3;
const REFUSED: usize = MADE + 4;
const PITCH_DIFFERS: usize = MADE + 5;
const MORE_PARTS: usize = PITCH_DIFFERS + CASES;
const ITEM_PITCH: usize = MORE_PARTS + CASES;
const COPIES_BY: usize = ITEM_PITCH + 1;
const COPY_BYTES_BY: usize = COPIES_BY + CASES;
const FIRST_COPIES: usize = COPY_BYTES_BY + CASES;
const RAN: usize = FIRST_COPIES + 1;
const LATENCY_FRAMES: usize = FIRST_COPIES + 2;
const LATENCY_MOST: usize = FIRST_COPIES + 3;
const NOT_RECORDED: usize = FIRST_COPIES + 4;
const ITEMS: usize = FIRST_COPIES + 5;
const ITEM_COPIES: usize = FIRST_COPIES + 6;
const ITEM_NOT_COPIED: usize = FIRST_COPIES + 7;
const ITEMS_FREED: usize = FIRST_COPIES + 8;
const HELD_FOR_LAST: usize = FIRST_COPIES + 9;
const TAKEN_AT_LAST: usize = FIRST_COPIES + 10;
#[cfg(feature = "diagnostics")]
const READS_BY: usize = FIRST_COPIES + 11;
#[cfg(feature = "diagnostics")]
const READ_BEFORE_ANY: usize = READS_BY + CASES;
#[cfg(feature = "diagnostics")]
const READ_LATE: usize = READ_BEFORE_ANY + CASES;
#[cfg(feature = "diagnostics")]
const READ_NO_BUFFER: usize = READ_LATE + CASES;
#[cfg(feature = "diagnostics")]
const N: usize = READ_NO_BUFFER + 1;
#[cfg(not(feature = "diagnostics"))]
const N: usize = FIRST_COPIES + 11;

pub(crate) fn whole_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_READBACKS_WHOLE").ok().as_deref());
        tracing::info!(
            on,
            "readback buffers: the textures a submission cut at waits writes are copied back {} (COROQ_READBACKS_WHOLE=0: \
             behind each part)",
            if on { "once, behind its last part" } else { "behind each part" }
        );
        on
    })
}

fn switch_on(value: Option<&str>) -> bool {
    value.map(|v| v.trim().to_ascii_lowercase()).is_none_or(|v| !["0", "off", "false", "no"].contains(&v.as_str()))
}

pub(crate) struct CutHold<K, T>(Mutex<Vec<(Arc<K>, T)>>);

impl<K, T> Default for CutHold<K, T> {
    fn default() -> Self {
        CutHold(Mutex::new(Vec::new()))
    }
}

pub(crate) type CutReadbacks = CutHold<Kept, Arc<HostTexture>>;

fn for_cut_parts(runs: &[&HostList], work: Vec<(Arc<Kept>, Arc<HostTexture>)>) -> Vec<(Arc<Kept>, Arc<HostTexture>)> {
    let mut ending: Vec<Arc<CutReadbacks>> = Vec::new();
    let mut going_on: Vec<Arc<CutReadbacks>> = Vec::new();
    for run in runs {
        let Some((cut, last)) = run.cut_readbacks() else { continue };
        let into = if last { &mut ending } else { &mut going_on };
        if !into.iter().any(|c| Arc::ptr_eq(c, &cut)) {
            into.push(cut);
        }
    }
    if ending.is_empty() && going_on.is_empty() {
        return work;
    }
    going_on.retain(|c| !ending.iter().any(|e| Arc::ptr_eq(e, c)));
    settle_cut(&ending, going_on.first(), work)
}

fn settle_cut<K, T>(ending: &[Arc<CutHold<K, T>>], going_on: Option<&Arc<CutHold<K, T>>>, mut work: Vec<(Arc<K>, T)>) -> Vec<(Arc<K>, T)> {
    for cut in ending {
        let stashed = std::mem::take(&mut *cut.0.lock().unwrap_or_else(|e| e.into_inner()));
        for (kept, copy) in stashed {
            if work.iter().all(|(own, _)| !Arc::ptr_eq(own, &kept)) {
                add(TAKEN_AT_LAST, 1);
                work.push((kept, copy));
            }
        }
    }
    let Some(cut) = going_on else {
        return work;
    };
    let mut stash = cut.0.lock().unwrap_or_else(|e| e.into_inner());
    for (kept, copy) in work {
        add(HELD_FOR_LAST, 1);
        if let Some(slot) = stash.iter_mut().find(|(known, _)| Arc::ptr_eq(known, &kept)) {
            slot.1 = copy;
        } else {
            stash.push((kept, copy));
        }
    }
    Vec::new()
}

static EVER: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];

fn add(i: usize, n: u64) {
    EVER[i].fetch_add(n, Relaxed);
}

pub fn texture_buffer(resource: usize, case: Case) -> Result<usize, &'static str> {
    add(ASKED + case as usize, 1);
    if let Some(k) = kept().by_resource.get(&resource) {
        add(AGAIN, 1);
        return Ok(k.data);
    }
    make_kept(resource, case).or_else(|why| {
        add(REFUSED, 1);
        refused(why)
    })
}

fn refused(why: &'static str) -> Result<usize, &'static str> {
    crate::host::ends_if_the_card_is_gone(format_args!("a texture was read back ({why})"));
    Err(why)
}

fn make_kept(resource: usize, case: Case) -> Result<usize, &'static str> {
    let this = resource as crate::device::object::This;
    if !crate::textures::resource::is_resource(this) {
        return Err("the texture's resource object is not one of the layer's");
    }
    let Some((_, desc)) = crate::textures::resource::texture_memory(this) else {
        return Err("the resource object is no texture, or one at a handle");
    };
    const DEPTH: u32 = 0x2;
    if desc.flags() & DEPTH != 0 || desc.samples() > 1 {
        return Err("a depth or multisampled texture");
    }
    let before = crate::textures::resource::host_copy_made(this);
    let Some(copy) = before.clone().or_else(|| crate::textures::resource::host_copy(this)) else {
        return Err("no host copy of the texture");
    };
    let host = crate::host::host().ok_or("no host")?;
    let d = crate::host::desc_of(&copy.texture);
    let parts = u32::from(d.MipLevels).max(1)
        * if d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D { 1 } else { u32::from(d.DepthOrArraySize).max(1) };
    if parts > 1 {
        add(MORE_PARTS + case as usize, 1);
        once_by!(
            case,
            ?case,
            ?desc,
            parts,
            "a texture the card writes and the CPU reads has more than one subresource: its first alone is copied"
        );
    }
    let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
    let mut rows = 0u32;
    let mut row_bytes = 0u64;
    let mut total = 0u64;
    unsafe {
        host.device.GetCopyableFootprints(
            &d,
            0,
            1,
            0,
            Some(&raw mut footprint),
            Some(&raw mut rows),
            Some(&raw mut row_bytes),
            Some(&raw mut total),
        )
    };
    if total == 0 || total == u64::MAX {
        return Err("no copyable footprint");
    }
    let total = total.max(
        u64::from(footprint.Footprint.RowPitch) * u64::from(rows) * u64::from(footprint.Footprint.Depth.max(1)),
    );
    let console = crate::textures::resource::texture_layout(&desc).and_then(|texture| {
        let plane = texture.planes.first()?;
        let mip = plane.layout.mips.first()?;
        Some((plane.layout.desc.swizzle.0 == 0, u64::from(mip.pitch) * u64::from(plane.layout.desc.element_bytes)))
    });
    if console != Some((true, u64::from(footprint.Footprint.RowPitch))) {
        add(PITCH_DIFFERS + case as usize, 1);
        once_by!(
            case,
            ?case,
            ?desc,
            ?console,
            buffer = footprint.Footprint.RowPitch,
            "a texture the card writes and the CPU reads is not in the plain layout with rows at its buffer's pitch \
             (console: plain, row pitch): its readers find texels elsewhere than the console's"
        );
    }
    let block = Block::beside_others(total).or_else(|| Block::make(total)).ok_or("no read-back buffer")?;
    footprint.Offset = block.at;
    let k = Arc::new(Kept {
        case,
        buffer: block.buffer,
        data: block.data,
        size: block.size,
        footprint,
        rows,
        row_bytes,
        in_air: Mutex::default(),
        ran_sent: AtomicU64::new(0),
        #[cfg(feature = "diagnostics")]
        checked: AtomicU64::new(0),
    });
    let data = k.data;
    {
        let mut kepts = kept_mut();
        if let Some(other) = kepts.by_resource.get(&resource) {
            let data = other.data;
            drop(kepts);
            release(k.buffer.clone(), k.size);
            return Ok(data);
        }
        kepts.by_resource.insert(resource, k.clone());
        #[cfg(feature = "diagnostics")]
        kepts.by_data.insert(data, k.clone());
        if before.is_some() {
            kepts.first.push((k.clone(), copy));
        }
    }
    add(MADE_BY + case as usize, 1);
    add(MADE_BYTES_BY + case as usize, total);
    tracing::debug!(
        resource,
        ?case,
        ?desc,
        bytes = total,
        row_pitch = footprint.Footprint.RowPitch,
        "readback buffers: made for a texture the card writes and the CPU reads"
    );
    Ok(data)
}

pub(crate) fn forget(resource: usize) {
    if !kept().by_resource.contains_key(&resource) {
        return;
    }
    let k = {
        let mut kepts = kept_mut();
        let Some(k) = kepts.by_resource.remove(&resource) else {
            return;
        };
        #[cfg(feature = "diagnostics")]
        kepts.by_data.remove(&k.data);
        kepts.first.retain(|(f, _)| !Arc::ptr_eq(f, &k));
        k
    };
    add(RELEASED, 1);
    add(RELEASED_BYTES, k.size);
    crate::host::retire_aside(k);
}

pub(super) fn written(runs: &[&HostList]) -> Vec<(Arc<Kept>, Arc<HostTexture>)> {
    let mut work: Vec<(Arc<Kept>, Arc<HostTexture>)> = Vec::new();
    let any_first = {
        let kepts = kept();
        if kepts.by_resource.is_empty() {
            return work;
        }
        for run in runs {
            for (resource, copy) in run.wrote() {
                if let Some(k) = kepts.by_resource.get(&resource)
                    && !work.iter().any(|(w, _)| Arc::ptr_eq(w, k))
                {
                    work.push((k.clone(), copy));
                }
            }
        }
        !kepts.first.is_empty()
    };
    if any_first {
        let mut first = std::mem::take(&mut kept_mut().first);
        first.retain(|(f, _)| !work.iter().any(|(w, _)| Arc::ptr_eq(w, f)));
        add(FIRST_COPIES, first.len() as u64);
        work.extend(first);
    }
    for_cut_parts(runs, work)
}

const RUNS_AT_MOST: u64 = 1_024;

#[derive(Clone, Copy)]
pub(super) struct Lines<'a> {
    pub(super) buffer: &'a ID3D12Resource,
    pub(super) offset: u64,
    pitch: u64,
    row: u64,
    rows: u64,
}

impl Lines<'_> {
    pub(super) fn bytes(&self) -> u64 {
        self.pitch * (self.rows - 1) + self.row
    }

    pub(super) fn runs(&self) -> impl Iterator<Item = [u64; 2]> {
        let whole = self.row == self.pitch;
        let (runs, step, bytes) = if whole { (1, 0, self.pitch * self.rows) } else { (self.rows, self.pitch, self.row) };
        (0..runs).map(move |run| [run * step, bytes])
    }
}

impl Kept {
    pub(super) fn lines(&self) -> Option<Lines<'_>> {
        let rows = u64::from(self.rows) * u64::from(self.footprint.Footprint.Depth.max(1));
        let pitch = u64::from(self.footprint.Footprint.RowPitch);
        let fits = rows > 0 && self.row_bytes > 0 && self.row_bytes <= pitch;
        (fits && (self.row_bytes == pitch || rows <= RUNS_AT_MOST)).then_some(Lines {
            buffer: &self.buffer,
            offset: self.footprint.Offset,
            pitch,
            row: self.row_bytes,
            rows,
        })
    }
}

pub(super) fn record(
    list: &ID3D12GraphicsCommandList,
    work: &[(Arc<Kept>, Arc<HostTexture>)],
    beside: Option<(&ID3D12Resource, &[u64])>,
) {
    for (n, (k, copy)) in work.iter().enumerate() {
        let (buffer, offset) = beside.map_or((&k.buffer, k.footprint.Offset), |(stage, at)| (stage, at[n]));
        let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: offset, ..k.footprint };
        unsafe {
            let dst = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(buffer),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
            };
            let src = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&copy.texture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
        }
    }
}

pub(super) fn sent(work: &[(Arc<Kept>, Arc<HostTexture>)], frame: u64) {
    for (k, _) in work {
        add(COPIES_BY + k.case as usize, 1);
        add(COPY_BYTES_BY + k.case as usize, k.size);
        k.in_air.lock().unwrap_or_else(|e| e.into_inner()).push_back(frame);
    }
}

pub(super) fn not_recorded(work: &[(Arc<Kept>, Arc<HostTexture>)]) {
    add(NOT_RECORDED, work.len() as u64);
    let mut kepts = kept_mut();
    for (k, copy) in work {
        if kepts.by_resource.values().any(|live| Arc::ptr_eq(live, k)) && !kepts.first.iter().any(|(f, _)| Arc::ptr_eq(f, k)) {
            kepts.first.push((k.clone(), copy.clone()));
        }
    }
}

pub(super) fn ran(k: &Kept, frame: u64) {
    k.in_air.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
    k.ran_sent.store(frame + 1, Relaxed);
    let waited = crate::submission::frame::current().saturating_sub(frame);
    add(RAN, 1);
    add(LATENCY_FRAMES, waited);
    EVER[LATENCY_MOST].fetch_max(waited, Relaxed);
}

pub struct ItemSource {
    source: super::source::Source,
    copy: Arc<HostTexture>,
}

pub fn item_source(resource: usize) -> Option<ItemSource> {
    let this = resource as crate::device::object::This;
    if !crate::textures::resource::is_resource(this) {
        return None;
    }
    let (_, desc) = crate::textures::resource::texture_memory(this)?;
    const DEPTH: u32 = 0x2;
    if desc.flags() & DEPTH == 0
        && desc.samples() <= 1
        && let Some((source, copy)) = super::source::Source::for_item(this)
    {
        return Some(ItemSource { source, copy });
    }
    if super::item::enabled() {
        tracing::info!(texture = %crate::textures::resource::shape(this), "readback item uses guest memory");
    }
    None
}

pub fn item_block(
    item: ItemSource,
    level: u32,
    slice: u32,
    pitch: u32,
    size: u32,
) -> Result<usize, &'static str> {
    let ItemSource { source, copy } = item;
    let host = crate::host::host().ok_or("no host")?;
    let d = crate::host::desc_of(&copy.texture);
    let mips = u32::from(d.MipLevels).max(1);
    let subresource =
        if d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D { level } else { level + slice * mips };
    let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
    let mut rows = 0u32;
    let mut row_bytes = 0u64;
    unsafe {
        host.device.GetCopyableFootprints(
            &d, subresource, 1, 0, Some(&raw mut footprint), Some(&raw mut rows), Some(&raw mut row_bytes), None,
        )
    };
    if footprint.Footprint.RowPitch == 0 || rows == 0 {
        return Err("no copyable footprint of the item's level");
    }
    if pitch >= footprint.Footprint.RowPitch && pitch.is_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT) {
        footprint.Footprint.RowPitch = pitch;
    } else {
        add(ITEM_PITCH, 1);
        once!(pitch, host = footprint.Footprint.RowPitch, "a readback item's row pitch is not one the host's copy can write: its block's rows are at the host's");
    }
    let bytes = u64::from(footprint.Footprint.RowPitch) * u64::from(rows) * u64::from(footprint.Footprint.Depth.max(1));
    let Some(block) = Block::make(bytes.max(u64::from(size))) else {
        return refused("no read-back buffer");
    };
    let data = block.data;
    add(MADE_BY + Case::Item as usize, 1);
    add(MADE_BYTES_BY + Case::Item as usize, block.size);
    add(ITEMS, 1);
    let visibility = super::item::Visibility::new(&block.buffer, footprint.Footprint, rows, row_bytes);
    kept_mut().items.insert(data, ItemBlock { block, visibility, source, subresource, footprint, rows });
    Ok(data)
}

pub fn item_copy(list: usize, block: usize) -> bool {
    let found = kept().items.get(&block).map(|b| {
        (b.block.buffer.clone(), b.source.clone(), b.subresource, b.footprint, b.rows, b.visibility.clone())
    });
    let Some((buffer, source, subresource, footprint, rows, visibility)) = found else {
        return false;
    };
    if crate::submission::list::copy_into_block(
        list as crate::device::object::This,
        &source,
        subresource,
        &buffer,
        footprint,
        visibility.map(|v| v.record()),
    ) {
        add(ITEM_COPIES, 1);
        add(COPIES_BY + Case::Item as usize, 1);
        add(COPY_BYTES_BY + Case::Item as usize, u64::from(footprint.Footprint.RowPitch) * u64::from(rows));
    } else {
        add(ITEM_NOT_COPIED, 1);
        once!(subresource, "a readback item's copy into its block was not recorded");
    }
    true
}

pub(super) fn item_visibility(data: usize) -> Option<(Arc<super::item::Visibility>, u64)> {
    let items = kept();
    let item = items.items.get(&data)?;
    Some((item.visibility.clone()?, item.block.size))
}

pub fn item_pitch_and_rows(block: usize) -> Option<(u32, u32)> {
    if block == 0 {
        return None;
    }
    kept().items.get(&block).map(|b| (b.footprint.Footprint.RowPitch, b.rows))
}

pub fn item_free(block: usize) -> bool {
    let Some(b) = kept_mut().items.remove(&block) else {
        return false;
    };
    add(ITEMS_FREED, 1);
    release(b.block.buffer, b.block.size);
    true
}

#[cfg(feature = "diagnostics")]
pub(super) fn judge_read(address: usize) {
    if address == 0 {
        return;
    }
    let Some(k) = kept().by_data.get(&address).cloned() else {
        add(READ_NO_BUFFER, 1);
        return;
    };
    let frame = crate::submission::frame::current();
    if k.checked.swap(frame + 1, Relaxed) == frame + 1 {
        return;
    }
    let case = k.case as usize;
    add(READS_BY + case, 1);
    if k.ran_sent.load(Relaxed) == 0 {
        add(READ_BEFORE_ANY + case, 1);
    }
    let oldest = k.in_air.lock().unwrap_or_else(|e| e.into_inner()).front().copied();
    if oldest.is_some_and(|sent| frame >= sent + 2) {
        add(READ_LATE + case, 1);
    }
}

#[cfg(feature = "diagnostics")]
pub(super) fn report(frames: f64) {
    static LAST: Mutex<[u64; N]> = Mutex::new([0; N]);
    let ever: [u64; N] = std::array::from_fn(|i| EVER[i].load(Relaxed));
    let d: [u64; N] = {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::array::from_fn(|i| ever[i] - last[i]);
        *last = ever;
        d
    };
    let per = |i: usize| d[i] as f64 / frames;
    let mb = |i: usize| d[i] as f64 / 1e6 / frames;
    let (now, now_bytes, by_case) = {
        let kepts = kept();
        let mut by_case = [0u64; CASES];
        for k in kepts.by_resource.values() {
            by_case[k.case as usize] += 1;
        }
        by_case[Case::Item as usize] = kepts.items.len() as u64;
        let bytes = kepts.by_resource.values().map(|k| k.size).sum::<u64>()
            + kepts.items.values().map(|b| b.block.size).sum::<u64>();
        (by_case.iter().sum::<u64>(), bytes, by_case)
    };
    let sum = |at: usize| (0..CASES).map(|c| ever[at + c]).sum::<u64>();
    tracing::debug!(
        "  readback buffers of textures the card writes and the CPU reads: now {now} ({:.2} MB): region maps {}, query \
         targets {}, water set targets {}, item blocks {}, read-Mapped textures {}; made since the start {} ({:.2} MB): \
         region maps {}, query targets {}, water set targets {}, item blocks {}, read-Mapped textures {}; released {} \
         ({:.2} MB); asked again {}, refused {}; asked by region views {}, the query step {}, water targets {}, read \
         Maps {}; premises: rows at another pitch than the console's {} (of read-Mapped textures {}), more than one \
         subresource {} (of read-Mapped textures {}), an item's pitch the host cannot write {}",
        now_bytes as f64 / 1e6,
        by_case[0],
        by_case[1],
        by_case[2],
        by_case[3],
        by_case[4],
        ever[MADE],
        ever[MADE_BYTES] as f64 / 1e6,
        ever[MADE_BY],
        ever[MADE_BY + 1],
        ever[MADE_BY + 2],
        ever[MADE_BY + 3],
        ever[MADE_BY + 4],
        ever[RELEASED],
        ever[RELEASED_BYTES] as f64 / 1e6,
        ever[AGAIN],
        ever[REFUSED],
        ever[ASKED],
        ever[ASKED + 1],
        ever[ASKED + 2],
        ever[ASKED + 4],
        sum(PITCH_DIFFERS),
        ever[PITCH_DIFFERS + Case::ReadMap as usize],
        sum(MORE_PARTS),
        ever[MORE_PARTS + Case::ReadMap as usize],
        ever[ITEM_PITCH],
    );
    let ran = d[RAN];
    tracing::debug!(
        "  readback buffers' copies per frame: region maps {:.1} ({:.2} MB), query targets {:.1} ({:.2} MB), water \
         set targets {:.1} ({:.2} MB), read-Mapped textures {:.1} ({:.3} MB), item blocks in the title's lists {:.2} \
         ({:.2} MB); of them first copies at an ask {:.2}; held for a cut submission's last part {:.2}, taken there {:.2}; \
         not recorded (no list behind) {:.2}; run {:.1}, frames from \
         send to run mean {:.2} (most since the start {}); items given a block since the start {}, their copies {}, \
         not recorded {}, freed {}",
        per(COPIES_BY),
        mb(COPY_BYTES_BY),
        per(COPIES_BY + 1),
        mb(COPY_BYTES_BY + 1),
        per(COPIES_BY + 2),
        mb(COPY_BYTES_BY + 2),
        per(COPIES_BY + 4),
        mb(COPY_BYTES_BY + 4),
        per(COPIES_BY + 3),
        mb(COPY_BYTES_BY + 3),
        per(FIRST_COPIES),
        per(HELD_FOR_LAST),
        per(TAKEN_AT_LAST),
        per(NOT_RECORDED),
        per(RAN),
        if ran > 0 { d[LATENCY_FRAMES] as f64 / ran as f64 } else { 0.0 },
        ever[LATENCY_MOST],
        ever[ITEMS],
        ever[ITEM_COPIES],
        ever[ITEM_NOT_COPIED],
        ever[ITEMS_FREED],
    );
    tracing::debug!(
        "  readback buffers' reads checked per frame (the water samplers, the query step \
         and the read Maps; once a frame per buffer): region maps {:.1}, water set targets {:.1}, query targets \
         {:.1}, read-Mapped textures {:.1}; of them before any copy had run {:.2} / {:.2} / {:.2} / {:.2}, with a \
         copy sent two frames ago or more not yet run {:.2} / {:.2} / {:.2} / {:.2}; reads at no buffer {:.2}; \
         since the start before any copy {} / {} / {} / {}, with a late copy {} / {} / {} / {}",
        per(READS_BY),
        per(READS_BY + 2),
        per(READS_BY + 1),
        per(READS_BY + 4),
        per(READ_BEFORE_ANY),
        per(READ_BEFORE_ANY + 2),
        per(READ_BEFORE_ANY + 1),
        per(READ_BEFORE_ANY + 4),
        per(READ_LATE),
        per(READ_LATE + 2),
        per(READ_LATE + 1),
        per(READ_LATE + 4),
        per(READ_NO_BUFFER),
        ever[READ_BEFORE_ANY],
        ever[READ_BEFORE_ANY + 2],
        ever[READ_BEFORE_ANY + 1],
        ever[READ_BEFORE_ANY + 4],
        ever[READ_LATE],
        ever[READ_LATE + 2],
        ever[READ_LATE + 1],
        ever[READ_LATE + 4],
    );
}

#[cfg(test)]
mod cut_tests {
    use std::sync::Arc;

    use super::{CutHold, PLACE, Row, settle_cut, switch_on};

    #[test]
    fn a_cut_submission_copies_back_once_behind_its_last_part() {
        assert!(switch_on(None) && switch_on(Some("1")) && !switch_on(Some(" 0")) && !switch_on(Some("Off")));
        let (a, b) = (Arc::new(1u32), Arc::new(2u32));
        let cut = Arc::new(CutHold::<u32, u32>::default());
        assert!(settle_cut(&[], Some(&cut), vec![(a.clone(), 10), (b.clone(), 20)]).is_empty());
        assert!(settle_cut(&[], Some(&cut), vec![(a.clone(), 11)]).is_empty());
        let last = settle_cut(std::slice::from_ref(&cut), None, vec![(a.clone(), 12)]);
        assert_eq!(last.len(), 2);
        assert!(last.iter().any(|(k, v)| Arc::ptr_eq(k, &a) && *v == 12));
        assert!(last.iter().any(|(k, v)| Arc::ptr_eq(k, &b) && *v == 20));
        assert!(cut.0.lock().unwrap().is_empty());
        let plain = settle_cut::<u32, u32>(&[], None, vec![(a.clone(), 1)]);
        assert_eq!(plain.len(), 1);
    }

    #[test]
    fn what_is_made_again_lies_side_by_side_in_one_buffer_made_once() {
        let mut row = Row::<u32>::of(4 * PLACE);
        let mut made = 0;
        let sizes = [1, PLACE, PLACE + 1, 1];
        let given = sizes.map(|size| {
            row.next(size, |whole| {
                made += 1;
                (whole == 4 * PLACE).then_some((7, 0x1000))
            })
        });
        let at = |place: u64| Some((7, 0x1000 + (place * PLACE) as usize, place * PLACE));
        assert_eq!(given, [at(0), at(1), at(2), None], "one that was not there before finds no place left");
        assert_eq!(made, 1);
        let mut refused = Row::<u32>::of(4 * PLACE);
        assert_eq!(refused.next(1, |_| None), None);
        assert_eq!(refused.next(1, |_| panic!("asked again")), None);
        assert_eq!(Row::<u32>::of(0).next(1, |_| panic!("nothing is made again")), None);
    }
}
