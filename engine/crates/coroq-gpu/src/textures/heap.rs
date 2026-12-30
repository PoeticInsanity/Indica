// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{E_FAIL, E_OUTOFMEMORY};
use windows::Win32::Graphics::Direct3D12::{D3D12_HEAP_DESC, D3D12_RESOURCE_DESC, D3D12_RESOURCE_STATES, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4};
use windows::core::{HRESULT, Interface};

type HeapMaker = extern "C" fn(*mut c_void, *const D3D12_HEAP_DESC, *mut *mut c_void) -> HRESULT;

unsafe extern "C" {
    fn coroq_d3d12ma_create(
        device: *mut c_void,
        adapter: *mut c_void,
        blocks: *const u64,
        low: i32,
        bound: Option<extern "C" fn(u64, u64, u64) -> i32>,
        heaps: *mut *mut c_void,
    ) -> HRESULT;
    fn coroq_d3d12ma_texture(
        heaps: *mut c_void,
        device: *mut c_void,
        desc: *const D3D12_RESOURCE_DESC,
        state: i32,
        grow: i32,
        texture: *mut *mut c_void,
        bytes: *mut u64,
        how: *mut u32,
        saved: *mut u64,
        heap: *mut *mut c_void,
    ) -> HRESULT;
    fn coroq_d3d12ma_bytes(heaps: *mut c_void, all: *mut u64, taken: *mut u64);
    fn coroq_d3d12ma_drain(heaps: *const *mut c_void, n: u32);
    fn coroq_d3d12ma_leaving(heap: *mut c_void);
    fn coroq_d3d12ma_avoid(sorted: *const usize, n: usize);
    fn coroq_d3d12ma_blocks(heaps: *mut c_void, count: *mut u64, bytes: *mut u64);
    fn coroq_d3d12ma_on_create(callback: Option<extern "C" fn(u32, u64)>);
    fn coroq_d3d12ma_heap_maker(maker: Option<HeapMaker>);
    fn coroq_d3d12ma_pool(heaps: *mut c_void, at: i32, block: *mut u64, held: *mut u64, taken: *mut u64, ahead: *mut i32);
    fn coroq_d3d12ma_room(heaps: *mut c_void, at: i32, free: *mut u64) -> i32;
    fn coroq_d3d12ma_make_ahead(heaps: *mut c_void, at: i32, made: *mut i32) -> HRESULT;
    fn coroq_d3d12ma_drop_ahead(heaps: *mut c_void, at: i32) -> i32;
    fn coroq_d3d12ma_empty_wait(heaps: *mut c_void, at: i32, wait: i32);
    fn coroq_d3d12ma_settle_empty(heaps: *mut c_void, at: i32, keep: i32, most: u32, kept: *mut i32) -> u32;
    fn coroq_d3d12ma_set_narrow_search(on: i32);
    fn coroq_d3d12ma_set_tight(on: i32);
}

pub(crate) mod ahead;
pub(crate) mod pc;
pub(crate) mod refused;
pub(crate) use ahead::line as ahead_line;

const HOW_MADE: u32 = 16;
const HOW_AHEAD: u32 = 32;
const HOW_POOL_SHIFT: u32 = 6;
const HOW_TIGHT: u32 = 512;

fn streamed_low() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_STREAMED_LOW").as_deref().map(str::trim) != Ok("0");
        tracing::info!(
            "streamed textures' heaps: {} (COROQ_STREAMED_LOW)",
            if on {
                "the low residency priority (but the targets'): a full card moves them first"
            } else {
                "the normal residency priority, as DLSS's and the swap chain's memory"
            }
        );
        on
    })
}

fn fast_search() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = fast_search_for(std::env::var("COROQ_TEXHEAP_FAST_SEARCH").ok().as_deref());
        tracing::info!(
            "placed textures' heaps: the allocator's last-resort search {} (COROQ_TEXHEAP_FAST_SEARCH)",
            if on {
                "looks only at the free lists that can hold the texture (unset or =1)"
            } else {
                "walks every free list past the bucket lookups (=0)"
            }
        );
        on
    })
}

fn fast_search_for(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn tight_alignment(host: &crate::host::Host) -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = fast_search_for(std::env::var("COROQ_TIGHT_ALIGNMENT").ok().as_deref());
        let tier = tight_tier(&host.device);
        let on = asked && tier >= 1;
        tracing::info!(
            on,
            tier,
            "placed textures: small textures (up to 256 KiB) {} (COROQ_TIGHT_ALIGNMENT)",
            if on {
                "placed with the tight alignment the card allows, where that takes less memory than on 4 KiB or 64 KiB"
            } else if asked {
                "placed on 4 KiB or 64 KiB: the card or its runtime offers no tight alignment"
            } else {
                "placed on 4 KiB or 64 KiB (=0)"
            }
        );
        on
    })
}

pub(crate) fn tight_tier(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) -> u32 {
    use windows::Win32::Graphics::Direct3D12::D3D12_FEATURE;
    const TIGHT_ALIGNMENT: D3D12_FEATURE = D3D12_FEATURE(54);
    let mut tier = 0u32;
    let asked = unsafe {
        device.CheckFeatureSupport(TIGHT_ALIGNMENT, (&raw mut tier).cast(), size_of::<u32>() as u32)
    };
    if asked.is_ok() { tier } else { 0 }
}

pub(crate) const BLOCK: u64 = 64 << 20;

static BLOCKS: OnceLock<[u64; 5]> = OnceLock::new();

pub(crate) fn block() -> u64 {
    BLOCKS.get().map_or(BLOCK, |b| b.iter().copied().max().unwrap_or(BLOCK))
}

struct Allocator(*mut c_void);
unsafe impl Send for Allocator {}
unsafe impl Sync for Allocator {}

struct AllocatorCell {
    made: OnceLock<Allocator>,
    making: Mutex<()>,
    failed_ms: AtomicU64,
    failures: AtomicU32,
}

const RETRY_AFTER_MS: u64 = 1000;
const RETRY_MOST_MS: u64 = 60_000;

fn retry_delay_ms(failures: u32) -> u64 {
    RETRY_AFTER_MS.saturating_mul(1u64 << failures.saturating_sub(1).min(6)).min(RETRY_MOST_MS)
}

fn retry_due(failed_ms: u64, failures: u32, now_ms: u64) -> bool {
    failed_ms == 0 || now_ms.saturating_sub(failed_ms) >= retry_delay_ms(failures)
}

impl AllocatorCell {
    const fn new() -> Self {
        Self { made: OnceLock::new(), making: Mutex::new(()), failed_ms: AtomicU64::new(0), failures: AtomicU32::new(0) }
    }

    fn get(&self) -> Option<&Allocator> {
        self.made.get()
    }

    fn get_or_make(&self, now: impl Fn() -> u64, make: impl FnOnce() -> Option<Allocator>) -> Option<&Allocator> {
        if let Some(a) = self.get() {
            return Some(a);
        }
        let due = || retry_due(self.failed_ms.load(Relaxed), self.failures.load(Relaxed), now());
        if !due() {
            return None;
        }
        let _making = self.making.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(a) = self.get() {
            return Some(a);
        }
        if !due() {
            return None;
        }
        match make() {
            Some(a) => {
                self.failures.store(0, Relaxed);
                self.failed_ms.store(0, Relaxed);
                let _ = self.made.set(a);
                self.get()
            }
            None => {
                self.failures.fetch_add(1, Relaxed);
                self.failed_ms.store(now().max(1), Relaxed);
                None
            }
        }
    }
}

static ALLOCATOR: AllocatorCell = AllocatorCell::new();

static MAKE_FAILURE_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn allocator(host: &crate::host::Host) -> Option<&'static Allocator> {
    ALLOCATOR.get_or_make(crate::host::now_ms, || make_allocator(host))
}

fn make_allocator(host: &crate::host::Host) -> Option<Allocator> {
    let grain = crate::memory::card_budget::small_grain();
    let blocks = *BLOCKS.get_or_init(|| {
        if grain { crate::memory::card_budget::GRAIN_BLOCKS } else { [BLOCK, BLOCK, BLOCK, 0, 0] }
    });
    let bound =
        grain.then_some(crate::memory::card_budget::waste_bound as extern "C" fn(u64, u64, u64) -> i32);
    let made = unsafe {
        (|| -> windows::core::Result<Allocator> {
            let adapter: IDXGIAdapter = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))?
                .EnumAdapterByLuid(host.device.GetAdapterLuid())?;
            let mut allocator = std::ptr::null_mut();
            coroq_d3d12ma_set_narrow_search(i32::from(fast_search()));
            let tight = tight_alignment(host);
            coroq_d3d12ma_set_tight(i32::from(tight));
            refused::set_tight(tight);
            let levels = crate::memory::card_budget::levels_on() || crate::memory::host_pools::small_priorities();
            let by_class = levels && crate::memory::card_budget::by_class();
            let low = i32::from(by_class || !levels && streamed_low())
                | (i32::from(crate::memory::card_budget::pressure::on() || levels) << 1)
                | (i32::from(by_class) << 2);
            coroq_d3d12ma_create(
                host.device.as_raw(),
                adapter.as_raw(),
                blocks.as_ptr(),
                low,
                bound,
                &mut allocator,
            )
            .ok()?;
            pc::open(allocator);
            if crate::host::create_times::on() {
                coroq_d3d12ma_on_create(Some(crate::host::create_times::from_allocator));
            }
            if crate::memory::heaps::later::apart_asked() {
                coroq_d3d12ma_heap_maker(Some(crate::memory::heaps::later::for_the_allocator));
            }
            Ok(Allocator(allocator))
        })()
    };
    match made {
        Ok(allocator) => {
            MAKE_FAILURE_SAID.store(false, Relaxed);
            ahead::start();
            if grain {
                tracing::info!(
                    "placed textures: host textures cut from D3D12 Memory Allocator's heaps in the layer's \
                     pools by size (the small grain): {} MB on 4 KiB, {} MB up to 1 MiB, {} MB up to 4 MiB, {} MB \
                     larger, {} MB for the targets, a heap made while the card's budget and the waste bound \
                     allow",
                    blocks[2] >> 20,
                    blocks[3] >> 20,
                    blocks[4] >> 20,
                    blocks[0] >> 20,
                    blocks[1] >> 20
                );
            } else {
                tracing::info!(
                    "placed textures: host textures cut from D3D12 Memory Allocator's heaps of {} MB in the \
                     layer's pools, a heap made while the card's budget allows",
                    BLOCK >> 20
                );
            }
            Some(allocator)
        }
        Err(e) => {
            if MAKE_FAILURE_SAID.swap(true, Relaxed) {
                tracing::debug!(error = %e, "placed textures: no allocator for their host textures: none is made");
            } else {
                tracing::error!(
                    error = %e,
                    "placed textures: no allocator for their host textures: none is made (made again after a rest of \
                     1 s, doubled at each failure up to a minute)"
                );
            }
            None
        }
    }
}

fn heap_room(host: &crate::host::Host, desc: *const D3D12_RESOURCE_DESC) -> u64 {
    if !crate::memory::card_budget::real_size_on() {
        return block();
    }
    let real = unsafe { host.device.GetResourceAllocationInfo(0, &[*desc]) }.SizeInBytes;
    crate::memory::card_budget::heap_room(true, block(), (real != u64::MAX).then_some(real))
}

fn second_chance(room: u64) -> Option<crate::memory::card_budget::Hold> {
    use crate::memory::card_budget as budget;
    if budget::real_size_on() {
        budget::ceiling_hold(room)
    } else {
        budget::ceiling_room(block()).then(budget::Hold::none)
    }
}

#[track_caller]
pub(crate) fn texture(
    host: &crate::host::Host,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> Result<ID3D12Resource, HRESULT> {
    let started = std::time::Instant::now();
    let allocator = allocator(host).ok_or(E_OUTOFMEMORY)?;
    let mut texture = std::ptr::null_mut();
    let (mut bytes, mut how, mut saved, mut heap) = (0u64, 0u32, 0u64, std::ptr::null_mut());
    let required = unsafe { &*desc }.Flags.0
        & (windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET.0
            | windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL.0)
        != 0;
    crate::memory::card_budget::say_report();
    let gate = crate::memory::card_budget::gate_on();
    let room = if gate { heap_room(host, desc) } else { block() };
    if required {
        crate::memory::card_budget::world_targets::target_made();
    }
    let moving = is_moving();
    #[cfg(test)]
    if FOR_PC.get() {
        return in_pc_memory(host, desc, state, E_OUTOFMEMORY).ok_or(E_OUTOFMEMORY);
    }
    let held_back = !required && !moving && crate::memory::card_budget::world_targets::holds_back(room);
    let hold = if gate && !held_back && !moving { crate::memory::card_budget::gate_hold(room) } else { None };
    let past_cap = !moving && ((gate && hold.is_none()) || held_back);
    let grow = if is_afresh() {
        3
    } else if moving {
        2
    } else if held_back {
        crate::memory::card_budget::held_at_gate();
        2
    } else if !gate {
        i32::from(crate::memory::card_budget::may_grow(block()))
    } else if !past_cap {
        1
    } else {
        crate::memory::card_budget::held_at_gate();
        if required { 0 } else { 2 }
    };
    let mut took = std::time::Instant::now();
    let made = unsafe {
        coroq_d3d12ma_texture(
            allocator.0,
            host.device.as_raw(),
            desc,
            state.0,
            grow,
            &mut texture,
            &mut bytes,
            &mut how,
            &mut saved,
            &mut heap,
        )
    };
    let mut call = took.elapsed();
    drop(hold);
    let made = if grow == 2 && !moving && (made.is_err() || texture.is_null()) {
        crate::memory::card_budget::pressure::ask(block());
        took = std::time::Instant::now();
        let made = unsafe {
            coroq_d3d12ma_texture(
                allocator.0,
                host.device.as_raw(),
                desc,
                state.0,
                2,
                &mut texture,
                &mut bytes,
                &mut how,
                &mut saved,
                &mut heap,
            )
        };
        call = took.elapsed();
        made
    } else {
        made
    };
    let made = if grow == 2 && !moving && (made.is_err() || texture.is_null()) {
        match second_chance(room) {
            Some(held) => {
                crate::memory::card_budget::add(crate::memory::card_budget::GATE_CEILING_HEAPS, 1);
                took = std::time::Instant::now();
                let made = unsafe {
                    coroq_d3d12ma_texture(
                        allocator.0,
                        host.device.as_raw(),
                        desc,
                        state.0,
                        0,
                        &mut texture,
                        &mut bytes,
                        &mut how,
                        &mut saved,
                        &mut heap,
                    )
                };
                call = took.elapsed();
                drop(held);
                made
            }
            None => {
                crate::memory::card_budget::add(crate::memory::card_budget::GATE_CEILING_REFUSED, 1);
                made
            }
        }
    } else {
        made
    };
    let whole = started.elapsed().as_micros() as u64;
    crate::diag::hitch::long_calls::note("a texture placed in a heap", whole);
    if made.is_err() || texture.is_null() {
        if moving {
            return Err(if made.is_err() { made } else { E_FAIL });
        }
        if !required {
            refused::note(bytes);
        }
        if let Some(texture) = in_pc_memory(host, desc, state, made) {
            if past_cap {
                crate::memory::card_budget::add(crate::memory::card_budget::CAP_TEXTURES_PC, 1);
            }
            return Ok(texture);
        }
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::error!(
                error = %windows::core::Error::from(made),
                bytes,
                "placed textures: a host texture could not be placed in a heap: none is made (said once)"
            );
        });
        return Err(if made.is_err() { made } else { E_FAIL });
    }
    let pool = ((how >> HOW_POOL_SHIFT) & 7) as usize;
    if how & HOW_MADE != 0 {
        ahead::made_placing(pool, call, false);
    } else if how & 3 == 2 {
        ahead::made_placing(pool, call, true);
    }
    if how & HOW_AHEAD != 0 {
        ahead::taken(pool);
    }
    match how & 3 {
        1 => {
            crate::memory::card_budget::add(crate::memory::card_budget::PAST_TARGET, 1);
            if past_cap {
                crate::memory::card_budget::past_target(0);
            }
        }
        2 => {
            crate::memory::card_budget::add(crate::memory::card_budget::OWN_HEAP, 1);
            if how & 8 != 0 {
                crate::memory::card_budget::add(crate::memory::card_budget::GRAIN_OWN, 1);
            }
            if past_cap {
                crate::memory::card_budget::past_target(0);
            }
        }
        _ => {}
    }
    crate::memory::card_budget::add(crate::memory::card_budget::PLACED, 1);
    if how & 4 != 0 {
        crate::memory::card_budget::add(crate::memory::card_budget::PLACED_SMALL, 1);
        crate::memory::card_budget::add(crate::memory::card_budget::PLACED_SMALL_SAVED, saved);
    }
    if how & HOW_TIGHT != 0 {
        crate::memory::card_budget::add(crate::memory::card_budget::PLACED_TIGHT, 1);
        crate::memory::card_budget::add(crate::memory::card_budget::PLACED_TIGHT_SAVED, saved);
    }
    crate::diag::objects_made::at("texture placed in a heap", bytes);
    let texture = unsafe { ID3D12Resource::from_raw(texture) };
    if !heap.is_null() && tracked() {
        track(&texture, heap as usize, bytes, required);
    }
    Ok(texture)
}

static IN_PC: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn in_pc_memory(
    host: &crate::host::Host,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
    refused: HRESULT,
) -> Option<ID3D12Resource> {
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE, D3D12_HEAP_FLAG_NONE, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_CUSTOM,
        D3D12_MEMORY_POOL_L0,
    };
    use crate::memory::host_pools::{Pool, committed, placed_in_pc};
    let (texture, bytes) = if let Some((texture, bytes)) = pc::texture(host, desc, state) {
        placed_in_pc(Pool::Streamed, &texture, bytes);
        (texture, bytes)
    } else {
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            CreationNodeMask: 0,
            VisibleNodeMask: 0,
        };
        let mut texture: Option<ID3D12Resource> = None;
        let made = unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut texture) };
        let texture = made.ok().and(texture)?;
        committed(Pool::Streamed, &heap, &texture);
        let bytes = unsafe { host.device.GetResourceAllocationInfo(0, &[texture.GetDesc()]).SizeInBytes };
        (texture, bytes)
    };
    let _ = unsafe { texture.SetPrivateData(&IN_PC_KEY, 1, Some((&raw const IN_PC_MARK).cast())) };
    let n = IN_PC[0].fetch_add(1, Relaxed) + 1;
    let all = IN_PC[1].fetch_add(bytes, Relaxed) + bytes;
    if n == 1 {
        tracing::warn!(
            refused = %windows::core::Error::from(refused),
            mb = bytes >> 20,
            "placed textures: no heap on the card for a host texture: made in the PC's memory, which the card reads over \
             the bus (the next ones are counted at 16, 256 and so on)"
        );
    } else if n.is_power_of_two() && n.trailing_zeros().is_multiple_of(4) {
        tracing::info!("placed textures: {n} host textures made in the PC's memory since the start, {} MB", all >> 20);
    }
    Some(texture)
}

const IN_PC_KEY: windows::core::GUID = windows::core::GUID::from_u128(0x2b7e_4c91_d0a3_4f58_9e16_73c2_a8f5_0d44);
static IN_PC_MARK: u8 = 1;

pub(crate) fn is_in_pc(texture: &ID3D12Resource) -> bool {
    let (mut size, mut mark) = (1u32, 0u8);
    unsafe { texture.GetPrivateData(&IN_PC_KEY, &mut size, Some((&raw mut mark).cast())) }.is_ok() && mark == 1
}

pub(crate) fn in_pc() -> [u64; 2] {
    std::array::from_fn(|i| IN_PC[i].load(Relaxed))
}

pub(crate) fn tracked() -> bool {
    crate::memory::hybrid::give_back::tracks_pieces()
        || (crate::memory::card_budget::cap_may_hold() && crate::memory::hybrid::pool_sizing())
}

#[derive(Default)]
struct Pieces {
    by_texture: HashMap<usize, (usize, u64)>,
    by_heap: HashMap<usize, u64>,
    targets: std::collections::HashSet<usize>,
    sizes: HashMap<usize, u64>,
    held: HashMap<usize, windows::Win32::Graphics::Direct3D12::ID3D12Heap>,
    kept_textures: std::collections::HashSet<usize>,
    kept_by_heap: HashMap<usize, u64>,
    cold: std::collections::HashSet<usize>,
    tier_changes: HashMap<usize, bool>,
    raise: Vec<windows::Win32::Graphics::Direct3D12::ID3D12Heap>,
}

impl Pieces {
    fn retier(&mut self, heap: usize) {
        let taken = self.by_heap.get(&heap).copied().unwrap_or(0);
        let kept = self.kept_by_heap.get(&heap).copied().unwrap_or(0);
        let cold = crate::memory::card_budget::cold_heap(taken, kept, self.targets.contains(&heap));
        if taken == 0 {
            let was_cold = self.cold.remove(&heap);
            let change = self.tier_changes.remove(&heap);
            if ((was_cold && change.is_none()) || (!was_cold && change == Some(false)))
                && let Some(held) = self.held.get(&heap)
            {
                self.raise.push(held.clone());
            }
            self.kept_by_heap.remove(&heap);
            return;
        }
        if cold == self.cold.contains(&heap) {
            return;
        }
        if cold {
            self.cold.insert(heap);
        } else {
            self.cold.remove(&heap);
        }
        match self.tier_changes.get(&heap) {
            Some(&was) if was != cold => {
                self.tier_changes.remove(&heap);
            }
            _ => {
                self.tier_changes.insert(heap, cold);
            }
        }
    }
}
unsafe impl Send for Pieces {}

static PIECES: Mutex<Option<Pieces>> = Mutex::new(None);

pub(crate) fn session_counts() -> Option<(usize, usize)> {
    let pieces = PIECES.try_lock().ok()?;
    Some(pieces.as_ref().map_or((0, 0), |p| (p.by_texture.len(), p.by_heap.len())))
}

fn pieces() -> std::sync::MutexGuard<'static, Option<Pieces>> {
    PIECES.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

mod mixed;
pub(super) use mixed::mixed_pieces;

pub(crate) fn piece_of(texture: &ID3D12Resource) -> Option<(usize, u64)> {
    pieces().as_ref()?.by_texture.get(&(texture.as_raw() as usize)).copied()
}

pub(crate) fn pieces_of(textures: &[usize]) -> Vec<Option<(usize, u64)>> {
    let p = pieces();
    match p.as_ref() {
        Some(p) => textures.iter().map(|t| p.by_texture.get(t).copied()).collect(),
        None => vec![None; textures.len()],
    }
}

pub(crate) fn textures_in(heap: usize) -> crate::host::FastSet<usize> {
    pieces().as_ref().map_or_else(Default::default, |p| {
        p.by_texture.iter().filter(|(_, (h, _))| *h == heap).map(|(&t, _)| t).collect()
    })
}

pub(crate) fn pieces_in(heap: usize) -> crate::host::FastMap<usize, u64> {
    pieces().as_ref().map_or_else(Default::default, |p| {
        p.by_texture.iter().filter(|(_, (h, _))| *h == heap).map(|(&t, &(_, bytes))| (t, bytes)).collect()
    })
}

pub(crate) fn held_and_filled() -> Vec<(windows::Win32::Graphics::Direct3D12::ID3D12Heap, u64)> {
    pieces().as_ref().map_or_else(Vec::new, |p| {
        p.by_heap
            .iter()
            .filter(|(heap, _)| !p.targets.contains(heap))
            .filter_map(|(heap, &taken)| Some((p.held.get(heap)?.clone(), taken)))
            .collect()
    })
}

pub(crate) fn heaps_filled() -> Vec<(usize, u64, u64)> {
    pieces().as_ref().map_or_else(Vec::new, |p| {
        p.by_heap
            .iter()
            .filter(|(heap, _)| !p.targets.contains(heap))
            .map(|(&heap, &taken)| (heap, taken, p.sizes.get(&heap).copied().unwrap_or(0)))
            .collect()
    })
}

pub(crate) fn heaps_taken() -> Vec<(u64, usize)> {
    pieces().as_ref().map_or_else(Vec::new, |p| {
        p.by_heap.iter().filter(|(heap, _)| !p.targets.contains(heap)).map(|(&heap, &taken)| (taken, heap)).collect()
    })
}

thread_local! {
    static MOVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn moving<T>(place: impl FnOnce() -> T) -> T {
    struct Before(bool);
    impl Drop for Before {
        fn drop(&mut self) {
            MOVING.set(self.0);
        }
    }
    let _before = Before(MOVING.replace(true));
    place()
}

thread_local! {
    static AFRESH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn afresh<T>(old: &[usize], place: impl FnOnce() -> T) -> T {
    struct Over;
    impl Drop for Over {
        fn drop(&mut self) {
            AFRESH.set(false);
            unsafe { coroq_d3d12ma_avoid(std::ptr::null(), 0) };
        }
    }
    debug_assert!(old.is_sorted());
    let _over = Over;
    unsafe { coroq_d3d12ma_avoid(old.as_ptr(), old.len()) };
    AFRESH.set(true);
    moving(place)
}

fn is_afresh() -> bool {
    AFRESH.get()
}

pub(crate) fn leaving(heap: Option<usize>) {
    unsafe { coroq_d3d12ma_leaving(heap.map_or(std::ptr::null_mut(), |heap| heap as *mut c_void)) };
}

#[cfg(test)]
thread_local! {
    static FOR_PC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn in_pc_for_test<T>(make: impl FnOnce() -> T) -> T {
    FOR_PC.set(true);
    let made = make();
    FOR_PC.set(false);
    made
}

pub(crate) fn is_moving() -> bool {
    MOVING.get()
}

static DRAINING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn draining() -> bool {
    DRAINING.load(std::sync::atomic::Ordering::Acquire)
}

pub(crate) fn drain(heaps: &[usize]) {
    static LAST: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if last.as_slice() == heaps {
        return;
    }
    DRAINING.store(!heaps.is_empty(), std::sync::atomic::Ordering::Release);
    if crate::memory::card_budget::levels_on() {
        use crate::memory::card_budget::{Kind, LEVEL_BACK, LEVEL_DRAINED, add, level_of};
        use windows::Win32::Graphics::Direct3D12::ID3D12Pageable;
        let (lowered, raised) = {
            let p = pieces();
            let of = |list: Vec<&usize>| -> Vec<Option<ID3D12Pageable>> {
                list.into_iter()
                    .filter_map(|h| p.as_ref()?.held.get(h))
                    .filter_map(|h| h.cast::<ID3D12Pageable>().ok())
                    .map(Some)
                    .collect()
            };
            let cold = |h: &usize| p.as_ref().is_some_and(|p| p.cold.contains(h));
            (
                of(heaps.iter().filter(|h| !last.contains(*h)).collect()),
                of(last.iter().filter(|h| !heaps.contains(*h) && !cold(h)).collect()),
            )
        };
        if crate::memory::host_pools::set_level(&lowered, level_of(Kind::StreamedDrained, false)) {
            add(LEVEL_DRAINED, lowered.len() as u64);
        }
        if crate::memory::host_pools::set_level(&raised, level_of(Kind::StreamedLive, false)) {
            add(LEVEL_BACK, raised.len() as u64);
        }
    }
    last.clear();
    last.extend_from_slice(heaps);
    let raw: Vec<*mut c_void> = heaps.iter().take(4).map(|&h| h as *mut c_void).collect();
    unsafe { coroq_d3d12ma_drain(raw.as_ptr(), raw.len() as u32) };
}

pub(crate) fn living(all: &mut crate::memory::host_pools::Living) {
    use crate::memory::host_pools::{shown, top};
    let pieces = pieces();
    let Some(p) = pieces.as_ref() else { return };
    for (at, heap) in &p.held {
        let made_at = if p.targets.contains(at) { top() } else { shown() };
        all.add_unless_told(heap, p.sizes.get(at).copied().unwrap_or(0), Some(made_at));
    }
}

pub(crate) fn taken_and_size(heaps: &[usize]) -> Vec<[u64; 2]> {
    let p = pieces();
    let of = |heap: &usize| {
        let p = p.as_ref()?;
        Some([*p.by_heap.get(heap)?, p.sizes.get(heap).copied().unwrap_or(0)])
    };
    heaps.iter().map(|heap| of(heap).unwrap_or_default()).collect()
}

pub(crate) fn taken_in(heaps: &[usize]) -> Vec<u64> {
    let p = pieces();
    heaps.iter().map(|h| p.as_ref().and_then(|p| p.by_heap.get(h)).copied().unwrap_or(0)).collect()
}

fn track(texture: &ID3D12Resource, heap: usize, bytes: u64, target: bool) {
    let key = texture.as_raw() as usize;
    {
        let mut p = pieces();
        let p = p.get_or_insert_with(Pieces::default);
        p.by_texture.insert(key, (heap, bytes));
        *p.by_heap.entry(heap).or_default() += bytes;
        if target {
            p.targets.insert(heap);
        }
        p.sizes.entry(heap).or_insert_with(|| {
            let raw = heap as *mut c_void;
            unsafe { windows::Win32::Graphics::Direct3D12::ID3D12Heap::from_raw_borrowed(&raw) }
                .map_or(0, |h| unsafe { h.GetDesc() }.SizeInBytes)
        });
        if crate::memory::card_budget::tiers_on() {
            p.retier(heap);
        }
        if (crate::memory::card_budget::levels_on() || super::mips::moved_back::on()) && !p.held.contains_key(&heap) {
            let raw = heap as *mut c_void;
            if let Some(held) =
                unsafe { windows::Win32::Graphics::Direct3D12::ID3D12Heap::from_raw_borrowed(&raw) }.cloned()
            {
                p.held.insert(heap, held);
            }
        }
    }
    let tag = Box::into_raw(Box::new(Tag { methods: &METHODS, refs: AtomicU32::new(1), key, heap, bytes }));
    let unknown = unsafe { windows::core::IUnknown::from_raw(tag.cast()) };
    let _ = unsafe { texture.SetPrivateDataInterface(&TAG_KEY, &unknown) };
}

pub(crate) fn kept(texture: &ID3D12Resource, kept: bool) {
    if !crate::memory::card_budget::tiers_on() {
        return;
    }
    let key = texture.as_raw() as usize;
    let mut p = pieces();
    let Some(p) = p.as_mut() else { return };
    let Some(&(heap, bytes)) = p.by_texture.get(&key) else { return };
    let changed = if kept { p.kept_textures.insert(key) } else { p.kept_textures.remove(&key) };
    if !changed {
        return;
    }
    let by = p.kept_by_heap.entry(heap).or_default();
    *by = if kept { by.saturating_add(bytes) } else { by.saturating_sub(bytes) };
    p.retier(heap);
}

static TIERS_SET: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn tiers_counts() -> [u64; 3] {
    let cold = pieces().as_ref().map_or(0, |p| p.cold.len() as u64);
    [TIERS_SET[0].load(Relaxed), TIERS_SET[1].load(Relaxed), cold]
}

pub(crate) fn apply_tiers() {
    if !crate::memory::card_budget::tiers_on() {
        return;
    }
    use windows::Win32::Graphics::Direct3D12::ID3D12Pageable;
    let (lowered, raised) = {
        let mut p = pieces();
        let Some(p) = p.as_mut() else { return };
        if p.tier_changes.is_empty() && p.raise.is_empty() {
            return;
        }
        let changes = std::mem::take(&mut p.tier_changes);
        let (mut lowered, mut raised) = (Vec::new(), Vec::new());
        for heap in std::mem::take(&mut p.raise) {
            raised.push(heap.cast::<ID3D12Pageable>().ok());
        }
        for (heap, cold) in changes {
            let Some(pageable) = p.held.get(&heap).and_then(|h| h.cast::<ID3D12Pageable>().ok()) else { continue };
            if cold {
                lowered.push(Some(pageable));
            } else {
                raised.push(Some(pageable));
            }
        }
        (lowered, raised)
    };
    use crate::memory::card_budget::{Kind, level_of};
    if crate::memory::host_pools::set_level(&lowered, level_of(Kind::StreamedCold, true)) {
        TIERS_SET[0].fetch_add(lowered.len() as u64, Relaxed);
    }
    if crate::memory::host_pools::set_level(&raised, level_of(Kind::StreamedLive, true)) {
        TIERS_SET[1].fetch_add(raised.len() as u64, Relaxed);
    }
}

const TAG_KEY: windows::core::GUID = windows::core::GUID::from_u128(0x6f1d_93a2_47be_4c05_8e21_b7a4_0c59_d6e3);

#[repr(C)]
struct Tag {
    methods: &'static Methods,
    refs: AtomicU32,
    key: usize,
    heap: usize,
    bytes: u64,
}

#[repr(C)]
struct Methods {
    query: unsafe extern "system" fn(*mut c_void, *const windows::core::GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

static METHODS: Methods = Methods { query: Tag::query, add_ref: Tag::add_ref, release: Tag::release };

impl Tag {
    unsafe extern "system" fn query(this: *mut c_void, iid: *const windows::core::GUID, out: *mut *mut c_void) -> HRESULT {
        if out.is_null() {
            return windows::Win32::Foundation::E_POINTER;
        }
        unsafe {
            if !iid.is_null() && *iid == windows::core::IUnknown::IID {
                Tag::add_ref(this);
                *out = this;
                return windows::Win32::Foundation::S_OK;
            }
            *out = std::ptr::null_mut();
        }
        windows::Win32::Foundation::E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        unsafe { &*this.cast::<Tag>() }.refs.fetch_add(1, Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let left = unsafe { &*this.cast::<Tag>() }.refs.fetch_sub(1, std::sync::atomic::Ordering::AcqRel) - 1;
        if left == 0 {
            let tag = unsafe { Box::from_raw(this.cast::<Tag>()) };
            let mut p = pieces();
            if let Some(p) = p.as_mut() {
                if p.by_texture.get(&tag.key) == Some(&(tag.heap, tag.bytes)) {
                    p.by_texture.remove(&tag.key);
                    if p.kept_textures.remove(&tag.key)
                        && let Some(kept) = p.kept_by_heap.get_mut(&tag.heap)
                    {
                        *kept = kept.saturating_sub(tag.bytes);
                    }
                }
                let tiers = crate::memory::card_budget::tiers_on();
                if let Some(taken) = p.by_heap.get_mut(&tag.heap) {
                    *taken = taken.saturating_sub(tag.bytes);
                    let gone = *taken == 0;
                    if gone {
                        p.by_heap.remove(&tag.heap);
                        p.targets.remove(&tag.heap);
                        p.sizes.remove(&tag.heap);
                    }
                    if tiers {
                        p.retier(tag.heap);
                    }
                    if gone {
                        p.held.remove(&tag.heap);
                    }
                }
            }
        }
        left
    }
}

pub(crate) fn bytes() -> Option<[u64; 2]> {
    let allocator = ALLOCATOR.get()?;
    let (mut heaps, mut taken) = (0u64, 0u64);
    unsafe { coroq_d3d12ma_bytes(allocator.0, &mut heaps, &mut taken) };
    Some([heaps, taken])
}

pub(crate) fn pool_free_mb() -> Option<[u64; 5]> {
    let allocator = ALLOCATOR.get()?;
    Some(std::array::from_fn(|at| {
        let (mut block, mut held, mut taken, mut ahead) = (0u64, 0u64, 0u64, 0i32);
        unsafe { coroq_d3d12ma_pool(allocator.0, at as i32, &mut block, &mut held, &mut taken, &mut ahead) };
        held.saturating_sub(taken) >> 20
    }))
}

pub(crate) fn blocks() -> Option<[u64; 3]> {
    let allocator = ALLOCATOR.get()?;
    let (mut count, mut pooled, mut all, mut taken) = (0u64, 0u64, 0u64, 0u64);
    unsafe {
        coroq_d3d12ma_blocks(allocator.0, &mut count, &mut pooled);
        coroq_d3d12ma_bytes(allocator.0, &mut all, &mut taken);
    }
    Some([count, pooled, all])
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" {
        fn coroq_d3d12ma_test_tlsf_best_fit() -> HRESULT;
    }

    #[test]
    fn a_move_is_known_on_its_own_thread_while_it_looks_for_a_place() {
        assert!(!is_moving());
        moving(|| {
            assert!(is_moving() && !std::thread::spawn(is_moving).join().unwrap());
            moving(|| ());
            assert!(is_moving());
        });
        assert!(!is_moving());
    }

    #[test]
    fn tlsf_checks_the_request_bucket_when_the_larger_bucket_misses() {
        for narrow in [0, 1] {
            unsafe {
                coroq_d3d12ma_set_narrow_search(narrow);
                coroq_d3d12ma_test_tlsf_best_fit().ok().unwrap();
            }
        }
    }

    #[test]
    fn fast_search_is_on_unless_turned_off() {
        assert!(fast_search_for(None));
        assert!(fast_search_for(Some("1")));
        assert!(fast_search_for(Some(" 1 ")));
        assert!(!fast_search_for(Some("0")));
        assert!(!fast_search_for(Some(" 0")));
    }
}
