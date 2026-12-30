// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

use crate::host::vendor_profile::{self, Lever};
use crate::memory::commit::{Judge, judge};

const HEAP: u64 = 128 << 20;
const MOST: u64 = 32 << 20;
const STEP: u64 = 64 << 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
pub(crate) enum Kind {
    Card = 0,
    Upload = 1,
    ReadBack = 2,
    Shared = 3,
    PcTiles = 4,
    CardTilesFixed = 5,
    CardGeometryTiles = 6,
    CardTextureTiles = 7,
    CardWindow = 8,
}

const KINDS: usize = 9;

pub(crate) const FIXED_TILE_HEAP: u64 = 4 << 20;
pub(crate) const TEXTURE_TILE_HEAP: u64 = 8 << 20;

pub(crate) fn geometry_tight() -> bool {
    if crate::memory::card_budget::figures().is_some() {
        crate::memory::card_budget::tight_budget()
    } else {
        crate::memory::card_budget::small_grain()
    }
}

fn geometry_heap_size(chunk: u64, tight: bool) -> u64 {
    chunk * if tight { 4 } else { 8 }
}

fn geometry_heap_now() -> u64 {
    let (chunk, tight) = crate::memory::streamed::card_pieces::geometry_sizing();
    geometry_heap_size(chunk, tight)
}

fn fixed_heap_size(kind: Kind) -> Option<u64> {
    match kind {
        Kind::CardTilesFixed => Some(FIXED_TILE_HEAP),
        Kind::CardGeometryTiles => Some(geometry_heap_now()),
        Kind::CardTextureTiles => Some(TEXTURE_TILE_HEAP),
        _ => None,
    }
}

impl Kind {
    fn mapped(self) -> bool {
        matches!(self, Self::Upload | Self::ReadBack | Self::Shared)
    }

    fn on_card(self) -> bool {
        matches!(self, Self::Card | Self::CardTilesFixed | Self::CardGeometryTiles | Self::CardTextureTiles)
    }

    fn fixed(self) -> bool {
        matches!(self, Self::CardTilesFixed | Self::CardGeometryTiles | Self::CardTextureTiles)
    }

    fn place(self) -> crate::memory::host_pools::Place {
        place_of_kind(self as usize)
    }

    fn in_card_upload(self) -> bool {
        self == Kind::Upload && crate::host::gpu_upload::chosen()
    }
}

fn place_of_kind(kind: usize) -> crate::memory::host_pools::Place {
    let card = kind == Kind::Card as usize
        || kind == Kind::CardTilesFixed as usize
        || kind == Kind::CardGeometryTiles as usize
        || kind == Kind::CardTextureTiles as usize
        || kind == Kind::CardWindow as usize
        || (kind == Kind::Upload as usize && crate::host::gpu_upload::chosen());
    if card {
        crate::memory::host_pools::Place::Card
    } else {
        crate::memory::host_pools::Place::Pc
    }
}

mod activity;
mod ahead;
mod allocation;
#[cfg(test)]
pub(crate) mod costs;
mod demand;
mod full_card;
mod growth;
mod idle_uploads;
pub(crate) mod later;
mod pool;
mod seldom;
mod stock;
pub(crate) mod tried;
pub(crate) mod window;
mod zeros;
pub(crate) use activity::{dedicated, dedicated_back, tracking};
use allocation::{take, take_existing};
pub(crate) use growth::{Wait, enabled as join_uploads};
use pool::{Heap, Keep, Pool};
pub(crate) use zeros::zeroed;

static POOLS: Mutex<[Pool; KINDS]> = Mutex::new([const { Pool::EMPTY }; KINDS]);

static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn pools() -> std::sync::MutexGuard<'static, [Pool; KINDS]> {
    POOLS.lock().unwrap_or_else(|e| e.into_inner())
}

const PLACED_CARD_KINDS: [Kind; 3] = [Kind::Card, Kind::CardTilesFixed, Kind::CardGeometryTiles];

fn free_mb<H>(heaps: &[Option<Heap<H>>]) -> u64 {
    heaps.iter().flatten().map(|h| h.free_bytes).sum::<u64>() >> 20
}

pub(crate) fn living(all: &mut crate::memory::host_pools::Living) {
    {
        let pools = pools();
        let on_card = (0..KINDS).filter(|&kind| place_of_kind(kind) == crate::memory::host_pools::Place::Card);
        for h in on_card.flat_map(|kind| pools[kind].heaps.iter().flatten()) {
            all.add(h.made(), h.size);
        }
    }
    fresh::living(all);
    slabs::SLABS.living(all);
    slabs::MAPPED_SLABS.living(all);
}

pub(crate) fn card_free_mb() -> Option<[u64; 3]> {
    let pools = POOLS.try_lock().ok()?;
    Some(PLACED_CARD_KINDS.map(|kind| free_mb(&pools[kind as usize].heaps)))
}

static PC_TILES_REFUSED: AtomicU64 = AtomicU64::new(0);

fn pc_tiles_refused(len: u64) {
    if PC_TILES_REFUSED.fetch_add(1, Ordering::Relaxed) == 0 {
        let room = crate::memory::commit::room();
        tracing::info!(
            piece_mb = len >> 20,
            available_mb = room.available_mb,
            margin_mb = room.margin_mb,
            "PC heaps: no heap of the PC's tiles, the PC's room leaves too little; the card grows past its target instead \
             (said once)"
        );
    }
}

fn pc_tiles_heap() -> D3D12_HEAP_PROPERTIES {
    D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_CUSTOM,
        CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE,
        MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
        ..Default::default()
    }
}

fn geometry_in_pc() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = geometry_in_pc_for(std::env::var("COROQ_CARD_CAP_GEOMETRY_PC").ok().as_deref());
        tracing::info!(
            on,
            "card heaps: refused by the growth gate, geometry's tiles {} (COROQ_CARD_CAP_GEOMETRY_PC=0 keeps them \
             on the card)",
            if on { "go to a heap in the PC's memory" } else { "stay on the card" }
        );
        on
    })
}

fn geometry_in_pc_for(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn give(kind: usize, heap: usize, at: u64, len: u64) {
    put_back(kind, heap, at, len);
    COUNT[1].fetch_add(1, Ordering::Relaxed);
}

fn put_back(kind: usize, heap: usize, at: u64, len: u64) {
    let released = {
        let mut pools = pools();
        let pool = &mut pools[kind];
        let gives_way = kind == Kind::CardGeometryTiles as usize && crate::memory::sparse::gives_way::now();
        let keep = if gives_way { 0 } else { ahead::keep_on_put(pool, kind) };
        pool.put_keeping(heap, at, len, crate::host::now_ms, keep)
    };
    if let Some(h) = released {
        let_go(kind, h);
    }
}

fn let_go(kind: usize, h: Heap) {
    if crate::host::list_fence::on() {
        crate::host::retire(Fenced { kind, heap: Some(h) });
    } else {
        retire(kind, h);
    }
}

struct Fenced {
    kind: usize,
    heap: Option<Heap>,
}

impl Drop for Fenced {
    fn drop(&mut self) {
        if let Some(heap) = self.heap.take() {
            retire(self.kind, heap);
        }
    }
}

pub(crate) fn released_heap_bytes(object: &dyn std::any::Any) -> Option<u64> {
    if let Some(fenced) = object.downcast_ref::<Fenced>() {
        return Some(fenced.heap.as_ref().map_or(0, |h| h.size));
    }
    fresh::released_bytes(object)
}

fn release(kind: usize, h: Heap) {
    crate::memory::host_pools::heap_of_pieces_gone(place_of_kind(kind), h.size);
    if kind == Kind::Upload as usize && crate::host::gpu_upload::chosen() {
        crate::memory::host_pools::gpu_upload(h.size, false);
    }
    activity::released(kind, h.size);
    COUNT[3].fetch_add(1, Ordering::Relaxed);
    drop(h);
}

const RELEASE_WAITING_MOST: u64 = 256 << 20;

static RELEASE_WAITING: AtomicU64 = AtomicU64::new(0);

const RELEASE_QUEUE: usize = 32;

fn release_thread() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = release_thread_for(
            std::env::var(Lever::HeapReleaseThread.switch()).ok().as_deref(),
            vendor_profile::vendor(),
        );
        tracing::info!(
            on,
            waiting_most_mb = RELEASE_WAITING_MOST >> 20,
            "placed buffer heaps: an empty heap is released {} (COROQ_HEAP_RELEASE_THREAD=0 releases it where it \
             empties)",
            if on {
                "on a thread of its own (where it empties with the card's use at or past the target)"
            } else {
                "on the thread that empties it"
            }
        );
        on
    })
}

fn release_thread_for(value: Option<&str>, vendor: u32) -> bool {
    vendor_profile::state(Lever::HeapReleaseThread, value, vendor) == Some(true)
}

fn release_at_normal_priority() -> bool {
    let on = release_at_normal_priority_for(std::env::var("COROQ_HEAP_RELEASE_PRIORITY").ok().as_deref());
    tracing::info!(
        on,
        "placed buffer heaps: their release thread runs {} (COROQ_HEAP_RELEASE_PRIORITY{})",
        if on { "at normal priority" } else { "below normal" },
        if on { "=0: below normal, as before" } else { "=0" }
    );
    on
}

fn release_at_normal_priority_for(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

struct Waiting {
    total: &'static AtomicU64,
    bytes: u64,
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.total.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

fn reserve(total: &'static AtomicU64, bytes: u64, pressed: bool) -> Option<Waiting> {
    if pressed {
        return None;
    }
    total
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            n.checked_add(bytes).filter(|&sum| sum <= RELEASE_WAITING_MOST)
        })
        .ok()
        .map(|_| Waiting { total, bytes })
}

struct Retired {
    kind: usize,
    heap: Heap,
    waiting: Waiting,
}

impl Retired {
    fn release_here(self) {
        let Retired { kind, heap, waiting } = self;
        release(kind, heap);
        drop(waiting);
    }
}

fn start_release_thread<T: Send + 'static>(at_normal: bool, release: fn(T)) -> std::io::Result<SyncSender<T>> {
    let (queue, handed) = sync_channel(RELEASE_QUEUE);
    std::thread::Builder::new().name("coroq-heap-release".to_owned()).spawn(move || {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        if !at_normal {
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
        }
        handed.into_iter().for_each(release);
    })?;
    Ok(queue)
}

fn release_queue() -> Option<&'static SyncSender<Retired>> {
    static QUEUE: std::sync::OnceLock<Option<SyncSender<Retired>>> = std::sync::OnceLock::new();
    QUEUE
        .get_or_init(|| {
            match start_release_thread(release_at_normal_priority(), Retired::release_here) {
                Ok(queue) => Some(queue),
                Err(error) => {
                    tracing::warn!(
                        %error,
                        "placed buffer heaps: no release thread, an empty heap is released where it empties"
                    );
                    None
                }
            }
        })
        .as_ref()
}

fn release_pressed(kind: usize) -> bool {
    place_of_kind(kind) == crate::memory::host_pools::Place::Card
        && crate::memory::card_budget::figures().is_some_and(|f| f.used >= f.target())
}

fn retire(kind: usize, h: Heap) {
    let Some(queue) = release_thread().then(release_queue).flatten() else {
        release(kind, h);
        return;
    };
    let Some(waiting) = reserve(&RELEASE_WAITING, h.size, release_pressed(kind)) else {
        release(kind, h);
        return;
    };
    if let Err(TrySendError::Full(retired) | TrySendError::Disconnected(retired)) =
        queue.try_send(Retired { kind, heap: h, waiting })
    {
        retired.release_here();
    }
}

const SPARE_IDLE_MS: u64 = 5_000;

const MADE_AGAIN_MS: u64 = 10_000;

static SPARE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
const SPARE_MADE: usize = 0;
const SPARE_MADE_AGAIN: usize = 1;
const SPARE_GONE: usize = 2;
const SPARE_GONE_EVER: usize = 3;
static SPARE_GONE_MS: AtomicU64 = AtomicU64::new(0);

fn spare_let_go() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_CARD_SPARE_LET_GO").ok().is_none_or(|v| v.trim() != "0"))
}

fn spare_pressed(f: Option<crate::memory::card_budget::Figures>) -> bool {
    use crate::memory::card_budget::trim::{Tier, tier};
    f.is_some_and(|f| f.used >= f.target() || tier() >= Tier::Expected)
}

fn card_heap_made() {
    SPARE[SPARE_MADE].fetch_add(1, Ordering::Relaxed);
    let gone = SPARE_GONE_MS.load(Ordering::Relaxed);
    if gone != 0 && (crate::host::now_ms() + 1).saturating_sub(gone) < MADE_AGAIN_MS {
        SPARE[SPARE_MADE_AGAIN].fetch_add(1, Ordering::Relaxed);
    }
}

pub(crate) fn second() {
    activity::sample();
    pc_spares();
    idle_uploads::second();
    crate::textures::detile_gpu::second();
    crate::pipeline::driver_cache_second();
    crate::memory::commit::low_ram::second();
    full_card::second();
    if !spare_let_go() {
        return;
    }
    let figures = crate::memory::card_budget::figures();
    let now = crate::host::now_ms();
    let pressed = spare_pressed(figures);
    let past_cap = crate::memory::card_budget::past_cap();
    for kind in [Kind::CardTilesFixed, Kind::CardGeometryTiles, Kind::CardTextureTiles] {
        let gone = if past_cap {
            pools()[kind as usize].idle_spares_after(now, pressed, 0)
        } else {
            pools()[kind as usize].idle_spares(now, pressed)
        };
        for h in gone {
            release(kind as usize, h);
        }
    }
    let gone = if past_cap {
        pools()[Kind::Card as usize].idle_spares_after(now, pressed, 0)
    } else {
        pools()[Kind::Card as usize].idle_spares(now, pressed)
    };
    for h in gone {
        SPARE[SPARE_GONE].fetch_add(1, Ordering::Relaxed);
        let ever = SPARE[SPARE_GONE_EVER].fetch_add(1, Ordering::Relaxed) + 1;
        SPARE_GONE_MS.store(now + 1, Ordering::Relaxed);
        tracing::info!(
            empty_s = now.saturating_sub(h.empty_ms.unwrap_or(now)) / 1000,
            used_mb = figures.map_or(0, |f| f.used >> 20),
            target_mb = figures.map_or(0, |f| f.target() >> 20),
            budget_mb = figures.map_or(0, |f| f.budget >> 20),
            since_the_start = ever,
            "card heaps: the spare heap of placed buffers ({} MB) goes back, empty that long with the card's use at or \
             past the target, at once past the ceiling (COROQ_CARD_SPARE_LET_GO=0 keeps it)",
            h.size >> 20
        );
        release(Kind::Card as usize, h);
    }
}

pub(crate) fn spare_line() {
    pc_spare_line();
    idle_uploads::line();
    full_card::line();
    let s: [u64; 3] = std::array::from_fn(|i| SPARE[i].swap(0, Ordering::Relaxed));
    if s.iter().all(|&n| n == 0) {
        return;
    }
    let now = crate::host::now_ms();
    let (held, spare) = {
        let pools = pools();
        let heaps = pools[Kind::Card as usize].heaps.iter().flatten();
        let held = heaps.clone().count();
        (held, heaps.filter(|h| h.empty()).filter_map(|h| h.empty_ms).map(|since| now.saturating_sub(since) / 1000).max())
    };
    tracing::info!(
        "card heaps of placed buffers since the last line (COROQ_CARD_SPARE_LET_GO {}): {held} held now ({}), made {} \
         (of them within {} s of a spare let go {}), spares let go {} ({} since the start)",
        if spare_let_go() { "on" } else { "off" },
        spare.map_or_else(|| "no spare".to_owned(), |s| format!("the spare empty for {s} s")),
        s[SPARE_MADE],
        MADE_AGAIN_MS / 1000,
        s[SPARE_MADE_AGAIN],
        s[SPARE_GONE],
        SPARE[SPARE_GONE_EVER].load(Ordering::Relaxed),
    );
}

const PC_KINDS: [Kind; 4] = [Kind::Upload, Kind::ReadBack, Kind::Shared, Kind::PcTiles];

fn mapped_heap_size(kind: Kind, small: impl FnOnce() -> bool) -> u64 {
    if seldom::small(kind) || (kind.mapped() && small()) { MOST } else { HEAP }
}

pub(crate) fn pc_occupancy() -> [[u64; 3]; 4] {
    let pools = pools();
    PC_KINDS.map(|kind| pools[kind as usize].occupancy())
}

const PC_SPARE_IDLE_MS: u64 = 10_000;

static PC_SPARE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static PC_SPARE_GONE_MS: AtomicU64 = AtomicU64::new(0);

fn pc_spare_let_go() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_PC_SPARE_LET_GO").ok().is_none_or(|v| v.trim() != "0"))
}

fn pc_sweep<H: Clone>(
    pools: &mut [Pool<H>; KINDS],
    now: u64,
    idle_ms: u64,
    keep: [Keep; PC_KINDS.len()],
) -> Vec<(Kind, Heap<H>)> {
    let mut out = Vec::new();
    for (kind, keep) in PC_KINDS.into_iter().zip(keep) {
        let idle = pools[kind as usize].idle_spares_past(now, idle_ms, keep);
        out.extend(idle.into_iter().map(|h| (kind, h)));
    }
    out
}

fn pc_spare_hold() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_PC_SPARE_HOLD").ok().is_none_or(|v| v.trim() != "0"))
}

const PC_SHORT_AVAILABLE_MB: u64 = 4096;
const PC_SHORT_MARGIN_MB: u64 = 2048;
const PC_SPARE_IDLE_MOST_MS: u64 = 160_000;
static PC_SPARE_IDLE_NOW: AtomicU64 = AtomicU64::new(PC_SPARE_IDLE_MS);

fn pc_tight(small: bool, pressed: bool, available_mb: u64, margin_mb: u64, hold: bool) -> bool {
    let short = available_mb < PC_SHORT_AVAILABLE_MB || margin_mb < PC_SHORT_MARGIN_MB;
    small || if hold { short } else { pressed }
}

fn pc_roomy(judge: Judge, pressed: bool, margin_mb: u64) -> bool {
    judge == Judge::Commit && !pressed && margin_mb >= PC_SHORT_MARGIN_MB
}

fn pc_idle_after_made_again(idle_ms: u64) -> u64 {
    idle_ms.saturating_mul(2).min(PC_SPARE_IDLE_MOST_MS)
}

fn pc_spare_idle_ms() -> u64 {
    if pc_spare_hold() { PC_SPARE_IDLE_NOW.load(Ordering::Relaxed) } else { PC_SPARE_IDLE_MS }
}

fn made_again(gone: &AtomicU64, now_ms: u64) -> bool {
    let gone = gone.swap(0, Ordering::Relaxed);
    gone != 0 && (now_ms + 1).saturating_sub(gone) < MADE_AGAIN_MS
}

fn pc_heap_made() {
    PC_SPARE[SPARE_MADE].fetch_add(1, Ordering::Relaxed);
    if made_again(&PC_SPARE_GONE_MS, crate::host::now_ms()) {
        PC_SPARE[SPARE_MADE_AGAIN].fetch_add(1, Ordering::Relaxed);
        if pc_spare_hold() {
            let _ = PC_SPARE_IDLE_NOW.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |idle| {
                Some(pc_idle_after_made_again(idle))
            });
        }
    }
}

fn pc_spares() {
    if !pc_spare_let_go() {
        return;
    }
    let room = crate::memory::commit::room();
    let tight = pc_tight(
        room.small(crate::memory::commit::physical_budgets_on()),
        room.pressed(),
        room.available_mb,
        room.margin_mb,
        pc_spare_hold(),
    );
    if !tight {
        return;
    }
    let roomy = pc_roomy(judge(), room.pressed(), room.margin_mb);
    let keep = PC_KINDS.map(|kind| if roomy { ahead::wanted(kind) } else { Keep::NONE });
    let now = crate::host::now_ms();
    let gone = pc_sweep(&mut pools(), now, pc_spare_idle_ms(), keep);
    for (kind, h) in gone {
        PC_SPARE[SPARE_GONE].fetch_add(1, Ordering::Relaxed);
        let ever = PC_SPARE[SPARE_GONE_EVER].fetch_add(1, Ordering::Relaxed) + 1;
        PC_SPARE_GONE_MS.store(now + 1, Ordering::Relaxed);
        tracing::info!(
            kind = kind as usize,
            empty_s = now.saturating_sub(h.empty_ms.unwrap_or(now)) / 1000,
            margin_mb = room.margin_mb,
            available_mb = room.available_mb,
            since_the_start = ever,
            kept = keep[PC_KINDS.iter().position(|&k| k == kind).unwrap_or(0)].heaps,
            "PC heaps: a spare heap of placed buffers ({} MB) goes back, empty that long (COROQ_PC_SPARE_LET_GO=0 keeps it)",
            h.size >> 20
        );
        release(kind as usize, h);
    }
}

fn pc_spare_line() {
    let s: [u64; 3] = std::array::from_fn(|i| PC_SPARE[i].swap(0, Ordering::Relaxed));
    let made = ahead::pc_made();
    if s.iter().all(|&n| n == 0) && made.refused == 0 {
        return;
    }
    let (held, empty, (tiles, tiles_bytes, _, tiles_free)) = {
        let pools = pools();
        let heaps = PC_KINDS.iter().flat_map(|&k| pools[k as usize].heaps.iter().flatten());
        let empty = heaps.clone().filter(|h| h.empty()).map(|h| h.size).sum::<u64>();
        (heaps.count(), empty, pools[Kind::PcTiles as usize].held())
    };
    tracing::info!(
        "PC heaps of placed buffers since the last line: {held} held now ({} MB empty), made ahead {}, made with the \
         game waiting {} ({:.1} ms, longest {:.1} ms), not made ahead for lack of memory {}; made {} in all (within \
         {} s of a spare let go {}), spares let go {} ({} since the start); {tiles} of those held ({} MB, {} MB free) \
         have the geometry's tiles that found no room on the card",
        empty >> 20,
        made.ahead,
        made.waited,
        made.waited_ms,
        made.longest_ms,
        made.refused,
        s[SPARE_MADE],
        MADE_AGAIN_MS / 1000,
        s[SPARE_MADE_AGAIN],
        s[SPARE_GONE],
        PC_SPARE[SPARE_GONE_EVER].load(Ordering::Relaxed),
        tiles_bytes >> 20,
        tiles_free >> 20,
    );
}

pub(super) mod census;
mod fresh;
mod mapped;
mod packed;
mod slabs;
use fresh::fresh_back;
pub(crate) use fresh::{committed_small, copy_slab_kept, copy_slab_reserved, fresh_buffer, fresh_line, slab_sweep};
pub(crate) use packed::{committed_bytes, copy_width, flags as copy_flags};
#[cfg(test)]
pub(crate) use packed::packed as packed_width;
pub(crate) use mapped::buffer as card_mapped_piece;
pub(crate) use slabs::Producer as CopyProducer;

#[repr(C)]
struct Piece {
    methods: &'static Methods,
    refs: AtomicU32,
    pool: crate::memory::host_pools::Pool,
    kind: Kind,
    heap: usize,
    at: u64,
    len: u64,
    origin: Origin,
}

enum Origin {
    Ordinary,
    Fresh,
    Slab(slabs::Slot<std::sync::Arc<slabs::SlabHeap>>),
}

#[repr(C)]
struct Methods {
    query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

static METHODS: Methods = Methods { query: Piece::query, add_ref: Piece::add_ref, release: Piece::release };

const KEY: GUID = GUID::from_u128(0x8f3a_2c51_6d0b_4e7a_9c14_5b2e_71d8_a6f3);

pub(crate) fn is_piece(object: &ID3D12Object) -> bool {
    let mut size = 0u32;
    let result = unsafe { object.GetPrivateData(&KEY, &mut size, None) };
    size != 0 && (result.is_ok() || result.is_err_and(|e| e.code() == windows::Win32::Graphics::Dxgi::DXGI_ERROR_MORE_DATA))
}

#[cfg(test)]
std::thread_local! {
    pub(crate) static FAIL_PIECE_MARK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FAIL_PLACEMENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static LAST_PLACEMENT: std::cell::Cell<Option<(usize, u64)>> = const { std::cell::Cell::new(None) };
}

fn mark_piece(buffer: &ID3D12Resource, owner: &IUnknown) -> windows::core::Result<()> {
    #[cfg(test)]
    if FAIL_PIECE_MARK.replace(false) {
        return Err(windows::Win32::Foundation::E_FAIL.into());
    }
    unsafe { buffer.SetPrivateDataInterface(&KEY, owner) }
}

impl Piece {
    fn attach(self, buffer: ID3D12Resource) -> Option<ID3D12Resource> {
        crate::memory::host_pools::piece(self.pool, self.kind.place(), self.len);
        let owner = unsafe { IUnknown::from_raw(Box::into_raw(Box::new(self)).cast()) };
        if mark_piece(&buffer, &owner).is_err() {
            if std::env::var("COROQ_PLACED_MARK_FALLBACK").as_deref() != Ok("0") {
                drop(buffer);
                drop(owner);
                return None;
            }
            std::mem::forget(owner);
            COUNT[2].fetch_add(1, Ordering::Relaxed);
        }
        Some(buffer)
    }

    unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        if out.is_null() {
            return windows::Win32::Foundation::E_POINTER;
        }
        unsafe {
            if !iid.is_null() && *iid == IUnknown::IID {
                Piece::add_ref(this);
                *out = this;
                return windows::Win32::Foundation::S_OK;
            }
            *out = std::ptr::null_mut();
        }
        windows::Win32::Foundation::E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        unsafe { &*this.cast::<Piece>() }.refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let left = unsafe { &*this.cast::<Piece>() }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            let piece = unsafe { Box::from_raw(this.cast::<Piece>()) };
            crate::memory::host_pools::piece_back(piece.pool, piece.kind.place(), piece.len);
            match piece.origin {
                Origin::Fresh => fresh_back(piece.kind, piece.heap, piece.len),
                Origin::Slab(slot) => crate::host::retire(slot),
                Origin::Ordinary => give(piece.kind as usize, piece.heap, piece.at, piece.len),
            }
        }
        left
    }
}

#[track_caller]
pub(crate) fn buffer(
    device: &ID3D12Device,
    kind: Kind,
    pool: crate::memory::host_pools::Pool,
    size: u64,
    state: D3D12_RESOURCE_STATES,
    flags: D3D12_RESOURCE_FLAGS,
) -> Option<ID3D12Resource> {
    buffer_with(device, kind, pool, size, state, flags, Wait::Immediate)
}

#[track_caller]
pub(crate) fn buffer_with(
    device: &ID3D12Device,
    kind: Kind,
    pool: crate::memory::host_pools::Pool,
    size: u64,
    state: D3D12_RESOURCE_STATES,
    flags: D3D12_RESOURCE_FLAGS,
    wait: Wait,
) -> Option<ID3D12Resource> {
    place_buffer(device, pool, size, state, flags, |len| take(device, kind, len, false, wait))
}

#[track_caller]
pub(crate) fn card_buffer_if_available(
    device: &ID3D12Device,
    pool: crate::memory::host_pools::Pool,
    size: u64,
    state: D3D12_RESOURCE_STATES,
    flags: D3D12_RESOURCE_FLAGS,
) -> Option<ID3D12Resource> {
    place_buffer(device, pool, size, state, flags, |len| take_existing(Kind::Card, len))
}

#[track_caller]
fn place_buffer(
    device: &ID3D12Device,
    pool: crate::memory::host_pools::Pool,
    size: u64,
    state: D3D12_RESOURCE_STATES,
    flags: D3D12_RESOURCE_FLAGS,
    reserve: impl FnOnce(u64) -> Option<(ID3D12Heap, usize, u64, Kind)>,
) -> Option<ID3D12Resource> {
    let len = size.max(1).next_multiple_of(STEP);
    if len > MOST {
        return None;
    }
    let (heap, number, at, kind) = reserve(len)?;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size.max(1),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: flags,
        ..Default::default()
    };
    let placed = place(device, &heap, at, &desc, state);
    let Ok(buffer) = placed else {
        give(kind as usize, number, at, len);
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                error = ?placed.err(),
                size,
                kind = kind as usize,
                "a buffer could not be placed in a heap of ours: committed instead (said once)"
            );
        });
        return None;
    };
    let buffer = Piece {
        methods: &METHODS,
        refs: AtomicU32::new(1),
        pool,
        kind,
        heap: number,
        at,
        len,
        origin: Origin::Ordinary,
    }
    .attach(buffer)?;
    #[cfg(test)]
    LAST_PLACEMENT.set(Some((number, at)));
    COUNT[0].fetch_add(1, Ordering::Relaxed);
    Some(buffer)
}

fn place(
    device: &ID3D12Device,
    heap: &ID3D12Heap,
    at: u64,
    desc: &D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> windows::core::Result<ID3D12Resource> {
    #[cfg(test)]
    if FAIL_PLACEMENT.replace(false) {
        return Err(windows::Win32::Foundation::E_OUTOFMEMORY.into());
    }
    let mut made = None;
    unsafe { device.CreatePlacedResource(heap, at, desc, state, None, &mut made) }?;
    made.ok_or_else(windows::core::Error::empty)
}

pub(crate) struct Tiles {
    heap: ID3D12Heap,
    number: usize,
    at: u64,
    len: u64,
    kind: Kind,
    pool: crate::memory::host_pools::Pool,
}

unsafe impl Send for Tiles {}
unsafe impl Sync for Tiles {}

impl Tiles {
    pub(crate) fn heap(&self) -> &ID3D12Heap {
        &self.heap
    }

    pub(crate) fn at(&self) -> u64 {
        self.at
    }

    pub(crate) fn in_pc(&self) -> bool {
        self.kind.place() == crate::memory::host_pools::Place::Pc
    }

    pub(crate) fn buffer(&self, device: &ID3D12Device) -> Option<ID3D12Resource> {
        slabs::placed(device, &self.heap, self.at, self.len)
    }
}

impl Drop for Tiles {
    fn drop(&mut self) {
        crate::memory::host_pools::piece_back(self.pool, self.kind.place(), self.len);
        put_back(self.kind as usize, self.number, self.at, self.len);
    }
}

pub(crate) fn tiles(device: &ID3D12Device, kind: Kind, pool: crate::memory::host_pools::Pool, len: u64) -> Option<Tiles> {
    if len == 0 || !len.is_multiple_of(STEP) || len > MOST {
        return None;
    }
    let geometry = pool == crate::memory::host_pools::Pool::Geometry;
    if geometry
        && kind.on_card()
        && (crate::memory::sparse::gives_way::keeps_off() || crate::memory::sparse::by_use::keeps_off())
        && let Some(in_pc) = tiles(device, Kind::PcTiles, pool, len)
    {
        return Some(in_pc);
    }
    let kind = if fixed_heaps() { fixed_kind(kind, pool, len) } else { kind };
    let (heap, number, at, kind) = take(device, kind, len, geometry, Wait::Immediate)?;
    crate::memory::host_pools::piece(pool, kind.place(), len);
    Some(Tiles { heap, number, at, len, kind, pool })
}

fn geometry_kind(len: u64) -> Kind {
    if fixed_heaps() { fixed_kind(Kind::Card, crate::memory::host_pools::Pool::Geometry, len) } else { Kind::Card }
}

fn of_geometry((heap, number, at, kind): (ID3D12Heap, usize, u64, Kind), len: u64) -> Tiles {
    let pool = crate::memory::host_pools::Pool::Geometry;
    crate::memory::host_pools::piece(pool, kind.place(), len);
    Tiles { heap, number, at, len, kind, pool }
}

pub(crate) fn geometry_on_card(device: &ID3D12Device, len: u64) -> Option<Tiles> {
    allocation::take_on_card(device, geometry_kind(len), len).map(|taken| of_geometry(taken, len))
}

pub(crate) fn geometry_where_some_left(len: u64) -> Option<Tiles> {
    allocation::take_existing(geometry_kind(len), len).map(|taken| of_geometry(taken, len))
}

pub(crate) fn geometry_off_card(len: u64) -> Option<Tiles> {
    allocation::take_ready(Kind::PcTiles, len).map(|taken| of_geometry(taken, len))
}

pub(crate) fn made_of(kind: Kind) -> u64 {
    pools()[kind as usize].heaps.iter().flatten().map(|heap| heap.size).sum()
}

pub(crate) fn counts() -> [u64; 5] {
    let heaps = pools().iter().map(|p| p.heaps.iter().flatten().count() as u64).sum();
    [
        COUNT[0].load(Ordering::Relaxed),
        COUNT[1].load(Ordering::Relaxed),
        COUNT[2].load(Ordering::Relaxed),
        heaps,
        COUNT[3].load(Ordering::Relaxed),
    ]
}

fn fixed_heaps() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = fixed_heaps_for(std::env::var("COROQ_FIXED_TILE_HEAPS").ok().as_deref());
        tracing::info!(
            on,
            tile_heap_mb = FIXED_TILE_HEAP >> 20,
            geometry_heap_mb = geometry_heap_now() >> 20,
            "card heaps: ray tracing's chunks and streamed geometry's chunks {} (COROQ_FIXED_TILE_HEAPS=0 puts them \
             in the frame's buffer heaps)",
            if on { "go to heaps of their own" } else { "share the frame's buffer heaps" }
        );
        on
    })
}

fn fixed_heaps_for(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn fixed_kind(kind: Kind, pool: crate::memory::host_pools::Pool, len: u64) -> Kind {
    fixed_kind_with(kind, pool, len, crate::memory::streamed::card_pieces::chunk_size)
}

fn fixed_kind_with(kind: Kind, pool: crate::memory::host_pools::Pool, len: u64, geometry_chunk: impl FnOnce() -> u64) -> Kind {
    match kind {
        Kind::Card if pool == crate::memory::host_pools::Pool::RayTracing && len <= FIXED_TILE_HEAP => {
            Kind::CardTilesFixed
        }
        Kind::Card if pool == crate::memory::host_pools::Pool::Geometry && len == geometry_chunk() => {
            Kind::CardGeometryTiles
        }
        kind => kind,
    }
}

pub(crate) fn rt_slab_kind(size: u64, own: bool) -> Option<Kind> {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let on = *ON.get_or_init(|| {
        let on = std::env::var("COROQ_RT_SLAB_HEAPS").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "host ray tracing: structure slabs {} (COROQ_RT_SLAB_HEAPS)",
            if on {
                "shared by several structures go to heaps of 4 MB of their own (two slabs of 2 MB to a heap), a slab of \
                 one structure is a buffer of its own"
            } else {
                "share the frame's buffer heaps"
            }
        );
        on
    });
    slab_kind(size, own, on)
}

fn slab_kind(size: u64, own: bool, on: bool) -> Option<Kind> {
    if !on {
        Some(Kind::Card)
    } else if own {
        None
    } else if size == FIXED_TILE_HEAP {
        Some(fixed_kind(Kind::Card, crate::memory::host_pools::Pool::RayTracing, size))
    } else {
        Some(Kind::Card)
    }
}

#[cfg(test)]
mod release_tests {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, GetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_NORMAL,
    };

    use super::*;

    #[test]
    fn a_heap_is_released_at_normal_priority_unless_the_priority_of_before_is_asked_for() {
        fn say_priority(said: SyncSender<(i32, Option<String>)>) {
            let priority = unsafe { GetThreadPriority(GetCurrentThread()) };
            said.send((priority, std::thread::current().name().map(str::to_owned))).unwrap();
        }
        let released_at = |value| {
            let queue = start_release_thread(release_at_normal_priority_for(value), say_priority).unwrap();
            let (said, heard) = sync_channel(1);
            queue.send(said).unwrap();
            heard.recv().unwrap()
        };
        let its_name = || Some("coroq-heap-release".to_owned());
        for value in [None, Some(""), Some("1")] {
            assert_eq!(released_at(value), (THREAD_PRIORITY_NORMAL, its_name()), "{value:?}");
        }
        for value in [Some("0"), Some(" 0 ")] {
            assert_eq!(released_at(value), (THREAD_PRIORITY_BELOW_NORMAL, its_name()), "{value:?}");
        }
    }
}

#[cfg(test)]
mod pc_spare_tests {
    use super::*;
    use crate::memory::commit::pcs::{CASES, Case};

    #[test]
    fn a_pc_that_is_not_pressed_keeps_the_heaps_made_ahead() {
        for Case { name, room, pressed, .. } in CASES {
            let roomy = |judge| pc_roomy(judge, room.pressed_by(judge), room.margin_mb);
            assert_eq!(roomy(Judge::Commit), !pressed, "{name}");
            assert!(!roomy(Judge::Physical), "{name}, on free RAM");
        }
    }

    #[test]
    fn a_heap_given_back_lengthens_the_wait_once_whatever_is_made_after_it() {
        let gone = AtomicU64::new(0);
        assert!(!made_again(&gone, 5_000));
        gone.store(5_001, Ordering::Relaxed);
        assert!(made_again(&gone, 6_000));
        assert!((0..4).all(|n| !made_again(&gone, 6_000 + n)));
        gone.store(5_001, Ordering::Relaxed);
        assert!(!made_again(&gone, 5_000 + MADE_AGAIN_MS), "too late to have been needed");
        assert!(!made_again(&gone, 5_001));
    }

    #[test]
    fn the_sweep_keeps_the_heaps_wanted_and_lets_the_others_go_once_idle() {
        let mut pools: [Pool<u8>; KINDS] = std::array::from_fn(|_| Pool::EMPTY);
        let upload = Kind::Upload as usize;
        for heap in 0..3 {
            pools[upload].install_empty(0, heap, 64, 0);
        }
        let keep = |n: usize| [Keep::heaps(n), Keep::NONE, Keep::NONE, Keep::NONE];
        assert!(pc_sweep(&mut pools, PC_SPARE_IDLE_MS - 1, PC_SPARE_IDLE_MS, keep(1)).is_empty());
        let gone = pc_sweep(&mut pools, PC_SPARE_IDLE_MS, PC_SPARE_IDLE_MS, keep(1));
        assert_eq!(gone.iter().map(|(kind, _)| *kind).collect::<Vec<_>>(), [Kind::Upload; 2]);
        assert!(pools[upload].heaps[0].is_some());
        assert!(pc_sweep(&mut pools, 10 * PC_SPARE_IDLE_MS, PC_SPARE_IDLE_MS, keep(1)).is_empty());
        assert_eq!(pc_sweep(&mut pools, 10 * PC_SPARE_IDLE_MS, PC_SPARE_IDLE_MS, keep(0)).len(), 1);
    }

    #[test]
    fn small_heaps_are_kept_for_as_many_bytes_as_a_large_one_and_no_more() {
        let upload = Kind::Upload as usize;
        let left_after = |sizes: &[u64]| {
            let mut pools: [Pool<usize>; KINDS] = std::array::from_fn(|_| Pool::EMPTY);
            for (heap, &size) in sizes.iter().enumerate() {
                pools[upload].install_empty(0, heap, size, 0);
            }
            let keep = Keep { heaps: 4, bytes: HEAP };
            pc_sweep(&mut pools, PC_SPARE_IDLE_MS, PC_SPARE_IDLE_MS, [keep, Keep::NONE, Keep::NONE, Keep::NONE]);
            pools[upload].heaps.iter().flatten().map(|h| h.size).collect::<Vec<_>>()
        };
        assert_eq!(left_after(&[MOST; 6]), [MOST; 4]);
        assert_eq!(left_after(&[HEAP, HEAP, MOST]), [HEAP], "one large heap is enough");
        assert_eq!(left_after(&[MOST, HEAP, MOST]), [MOST, HEAP]);
    }
}

#[cfg(test)]
mod fixed_tests {
    use super::*;
    use crate::memory::host_pools::Pool;

    #[test]
    fn ray_tracing_chunks_and_geometry_chunks_take_heaps_of_their_own() {
        assert_eq!(fixed_kind(Kind::Card, Pool::RayTracing, 64 << 10), Kind::CardTilesFixed);
        assert_eq!(fixed_kind(Kind::Card, Pool::RayTracing, 1 << 20), Kind::CardTilesFixed);
        assert_eq!(fixed_kind(Kind::Card, Pool::RayTracing, FIXED_TILE_HEAP), Kind::CardTilesFixed);
        assert_eq!(fixed_kind(Kind::Card, Pool::RayTracing, FIXED_TILE_HEAP + STEP), Kind::Card);
        use crate::memory::streamed::card_pieces::{CHUNK_NORMAL, CHUNK_TIGHT};
        for chunk in [1 << 20, CHUNK_TIGHT, CHUNK_NORMAL] {
            assert_eq!(fixed_kind_with(Kind::Card, Pool::Geometry, chunk, || chunk), Kind::CardGeometryTiles);
            assert_eq!(fixed_kind_with(Kind::Card, Pool::Geometry, chunk / 2, || chunk), Kind::Card);
            assert_eq!(fixed_kind_with(Kind::PcTiles, Pool::Geometry, chunk, || chunk), Kind::PcTiles);
        }
        assert_eq!(fixed_kind(Kind::Card, Pool::Copies, FIXED_TILE_HEAP), Kind::Card);
    }

    #[test]
    fn only_shared_structure_slabs_go_to_the_fixed_heaps() {
        assert_eq!(slab_kind(FIXED_TILE_HEAP, false, true), Some(Kind::CardTilesFixed));
        assert_eq!(slab_kind(FIXED_TILE_HEAP, true, true), None);
        assert_eq!(slab_kind(3 << 20, true, true), None);
        assert_eq!(slab_kind(1 << 20, false, true), Some(Kind::Card));
        assert_eq!(slab_kind(FIXED_TILE_HEAP, false, false), Some(Kind::Card));
        assert_eq!(slab_kind(3 << 20, true, false), Some(Kind::Card));
    }

    #[test]
    fn the_fixed_heaps_hold_whole_chunks_on_card() {
        assert!(FIXED_TILE_HEAP.is_multiple_of(STEP) && FIXED_TILE_HEAP < HEAP);
        use crate::memory::streamed::card_pieces::{CHUNK_NORMAL, CHUNK_TIGHT};
        assert_eq!(geometry_heap_size(CHUNK_TIGHT, true), 8 << 20);
        assert_eq!(geometry_heap_size(CHUNK_NORMAL, false), 32 << 20);
        assert!(geometry_heap_size(CHUNK_NORMAL, false) <= MOST);
        for kind in [Kind::CardTilesFixed, Kind::CardGeometryTiles, Kind::CardTextureTiles] {
            assert!(kind.on_card() && kind.fixed() && !kind.mapped());
            assert_eq!(kind.place(), crate::memory::host_pools::Place::Card);
        }
        assert!(Kind::Card.on_card() && !Kind::Card.fixed());
        assert!(fixed_heaps_for(None) && fixed_heaps_for(Some("1")) && !fixed_heaps_for(Some(" 0 ")));
    }
}
