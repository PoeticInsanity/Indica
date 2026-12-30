// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::growth::Probe;
use super::pool::{REFUSE_COOLDOWN, Refusal};
use super::{
    Kind, Wait, activity, ahead, card_heap_made, demand, fixed_heap_size, full_card, geometry_in_pc, join_uploads,
    mapped_heap_size, pc_heap_made, pc_tiles_heap, pc_tiles_refused, pools,
};
use std::sync::atomic::Ordering;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

#[track_caller]
pub(super) fn take(
    device: &ID3D12Device,
    kind: Kind,
    len: u64,
    geometry: bool,
    wait: Wait,
) -> Option<(ID3D12Heap, usize, u64, Kind)> {
    ahead::start();
    let key = if kind == Kind::Upload && join_uploads() {
        device.as_raw() as usize
    } else {
        0
    };
    let best = ahead::give_back();
    let (gate, since) = {
        let mut pools = pools();
        let pool = &mut pools[kind as usize];
        match pool.probe(key, len, best) {
            Probe::Cut((heap, number, at)) => {
                let low = ahead::cut(pool, kind, len);
                drop(pools);
                if low {
                    ahead::want(kind);
                }
                return Some((heap, number, at, kind));
            }
            Probe::Refused => {
                if activity::tracking() {
                    activity::of(kind).misses.fetch_add(1, Ordering::Relaxed);
                }
                return None;
            }
            Probe::Full => (pool.gate(key), pool.publications),
        }
    };
    let activity = activity::tracking().then(|| activity::of(kind));
    if let Some(a) = activity {
        a.misses.fetch_add(1, Ordering::Relaxed);
    }
    if ahead::turns(kind) {
        return take_in_turn(device, kind, key, len, geometry, since, activity);
    }
    let Some(gate) = gate else {
        return grow(device, kind, key, len, geometry, since, activity);
    };
    gate.upload(
        wait,
        activity::of(kind),
        || retry_upload(key, len),
        || grow(device, kind, key, len, geometry, since, activity),
    )
}

pub(super) fn take_existing(kind: Kind, len: u64) -> Option<(ID3D12Heap, usize, u64, Kind)> {
    let mut pools = match super::POOLS.try_lock() {
        Ok(pools) => pools,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return None,
    };
    match pools[kind as usize].probe(0, len, ahead::give_back()) {
        Probe::Cut((heap, number, at)) => Some((heap, number, at, kind)),
        Probe::Full | Probe::Refused => None,
    }
}

pub(super) fn take_ready(kind: Kind, len: u64) -> Option<(ID3D12Heap, usize, u64, Kind)> {
    let taken = take_existing(kind, len);
    if taken.is_none() || ahead::cut(&pools()[kind as usize], kind, len) {
        ahead::want(kind);
    }
    taken
}

pub(super) fn take_on_card(device: &ID3D12Device, kind: Kind, len: u64) -> Option<(ID3D12Heap, usize, u64, Kind)> {
    use crate::memory::card_budget::{ceiling_hold, gate_take, past_target, ungrow};
    match pools()[kind as usize].probe(0, len, ahead::give_back()) {
        Probe::Cut((heap, number, at)) => return Some((heap, number, at, kind)),
        Probe::Refused => return None,
        Probe::Full => {}
    }
    let size = heap_size(kind);
    let under_target = gate_take(size);
    let held = if under_target { None } else { Some(ceiling_hold(size)?) };
    let made = make_heap(device, kind, size, None, "a heap of placed buffers");
    match made {
        Ok(_) if !under_target => past_target(size),
        Err(_) if under_target => ungrow(size),
        _ => {}
    }
    drop(held);
    let heap = made.ok()?;
    let number = pools()[kind as usize].install_for(0, heap.clone(), size, len);
    Some((heap, number, 0, kind))
}

#[track_caller]
fn take_in_turn(
    device: &ID3D12Device,
    kind: Kind,
    key: usize,
    len: u64,
    geometry: bool,
    since: u64,
    activity: Option<&activity::Activity>,
) -> Option<(ID3D12Heap, usize, u64, Kind)> {
    let best = ahead::give_back();
    loop {
        let turn = ahead::making_turn(kind);
        let found = {
            let mut pools = pools();
            let pool = &mut pools[kind as usize];
            match pool.probe(key, len, best) {
                Probe::Cut(piece) => Some((piece, ahead::cut(pool, kind, len))),
                Probe::Refused => return None,
                Probe::Full => None,
            }
        };
        if let Some(((heap, number, at), low)) = found {
            if turn.is_some() {
                ahead::found_at_second_look(kind);
            }
            drop(turn);
            if low {
                ahead::want(kind);
            }
            return Some((heap, number, at, kind));
        }
        if let Some(turn) = turn {
            let made = grow(device, kind, key, len, geometry, since, activity);
            drop(turn);
            return made;
        }
    }
}

pub(super) fn retry_upload(key: usize, len: u64) -> Probe<(ID3D12Heap, usize, u64, Kind)> {
    match pools()[Kind::Upload as usize].probe(key, len, ahead::give_back()) {
        Probe::Cut((heap, number, at)) => Probe::Cut((heap, number, at, Kind::Upload)),
        Probe::Full => Probe::Full,
        Probe::Refused => Probe::Refused,
    }
}

#[track_caller]
fn grow(
    device: &ID3D12Device,
    kind: Kind,
    key: usize,
    len: u64,
    geometry: bool,
    since: u64,
    activity: Option<&activity::Activity>,
) -> Option<(ID3D12Heap, usize, u64, Kind)> {
    let mut size = heap_size(kind);
    let mut taken = 0;
    if kind.on_card() && crate::memory::card_budget::gate_on() {
        use crate::memory::card_budget::{GATE_SMALL_HEAP, Grow, gate_take};
        if gate_take(size) {
            taken = size;
        } else {
            crate::memory::card_budget::held_at_gate();
            crate::memory::card_budget::pressure::ask(size);
            if let Some((heap, number, at)) = pools()[kind as usize].cut(len, ahead::give_back()) {
                return Some((heap, number, at, kind));
            }
            let small = !kind.fixed() && gate_take(GATE_SMALL_HEAP);
            let route = crate::memory::card_budget::gate_route(
                false,
                small,
                len,
                geometry,
                geometry_in_pc(),
            );
            if small && route != Grow::Small {
                crate::memory::card_budget::ungrow(GATE_SMALL_HEAP);
            }
            match route {
                Grow::Small => {
                    size = GATE_SMALL_HEAP;
                    taken = size;
                    crate::memory::card_budget::add(
                        crate::memory::card_budget::GATE_SMALL_HEAPS,
                        1,
                    );
                }
                Grow::Pc => {
                    if let Some(pc) = take(device, Kind::PcTiles, len, false, Wait::Immediate) {
                        return Some(pc);
                    }
                    crate::memory::card_budget::past_target(size);
                    taken = size;
                }
                Grow::Fits | Grow::Past => {
                    crate::memory::card_budget::past_target(size);
                    taken = size;
                }
            }
        }
    }
    size = demand::copies(kind, size);
    if kind.in_card_upload() && !crate::host::gpu_upload::card_room(size) {
        return None;
    }
    if kind == Kind::PcTiles {
        let [wanted, least] = demand::tiles(len);
        match crate::memory::commit::room().pc_block(wanted, least, demand::instead(wanted)) {
            Some(block) => size = block,
            None => {
                pc_tiles_refused(len);
                return None;
            }
        }
    }
    let began = ahead::demand_begins(kind);
    let made = make_heap(device, kind, size, activity, "a heap of placed buffers");
    ahead::demand_ends(kind, began, made.is_ok());
    let heap = match made {
        Ok(heap) => heap,
        Err(error) => {
            crate::memory::card_budget::ungrow(taken);
            let out_of_memory = error == Some(windows::Win32::Foundation::E_OUTOFMEMORY);
            let refusal = pools()[kind as usize].creation(key).refuse(out_of_memory, std::time::Instant::now);
            match refusal {
                Some(Refusal::Paused) => tracing::warn!(
                    kind = kind as usize,
                    cooldown_s = REFUSE_COOLDOWN.as_secs(),
                    "no heap for placed buffers (out of memory): buffers of this kind are committed until the \
                     cooldown ends or a heap of the kind is released"
                ),
                Some(Refusal::Closed) => tracing::warn!(
                    kind = kind as usize,
                    ?error,
                    "no heap for placed buffers: buffers of this kind are committed from now on"
                ),
                None => {}
            }
            return None;
        }
    };
    let kept = heap.clone();
    let number = {
        let mut pools = pools();
        let pool = &mut pools[kind as usize];
        if let Some(a) = activity
            && kind == Kind::Upload
            && pool.fits_since(key, len, since)
        {
            a.new_heap_fits.fetch_add(1, Ordering::Relaxed);
        }
        let number = pool.install_for(key, kept, size, len);
        pool.belongs(number, full_card::side(kind, &heap));
        if pool.resumed(key) {
            tracing::info!(kind = kind as usize, "heaps for placed buffers: made again after a refusal for lack of memory");
        }
        number
    };
    Some((heap, number, 0, kind))
}

pub(super) fn heap_size(kind: Kind) -> u64 {
    if let Some(fixed) = fixed_heap_size(kind) {
        fixed
    } else if kind == Kind::Card && crate::memory::card_budget::small_grain() {
        crate::memory::card_budget::GATE_SMALL_HEAP
    } else if kind == Kind::Upload {
        upload_heap_size(crate::host::gpu_upload::has_left())
    } else {
        mapped_heap_size(kind, crate::memory::commit::compact::small_heaps)
    }
}

pub(super) fn upload_heap_size(left: bool) -> u64 {
    mapped_heap_size(Kind::Upload, || crate::memory::commit::compact::small_heaps() || full_card::small_heaps(left))
}

pub(super) fn desc(device: &ID3D12Device, kind: Kind, size: u64) -> Option<D3D12_HEAP_DESC> {
    Some(D3D12_HEAP_DESC {
        SizeInBytes: size,
        Properties: match kind {
            Kind::Card | Kind::CardTilesFixed | Kind::CardGeometryTiles | Kind::CardTextureTiles => D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_DEFAULT,
                ..Default::default()
            },
            Kind::Upload => crate::host::upload_heap(device),
            Kind::ReadBack => D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_READBACK,
                ..Default::default()
            },
            Kind::Shared => D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_CUSTOM,
                CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
                MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
                ..Default::default()
            },
            Kind::PcTiles => pc_tiles_heap(),
            Kind::CardWindow => return None,
        },
        Alignment: 0,
        Flags: if kind == Kind::CardTextureTiles {
            D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES
        } else {
            D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS
        },
    })
}

pub(super) fn make_heap(
    device: &ID3D12Device,
    kind: Kind,
    size: u64,
    activity: Option<&activity::Activity>,
    name: &'static str,
) -> Result<ID3D12Heap, Option<windows::core::HRESULT>> {
    let desc = desc(device, kind, size).ok_or(None)?;
    let mut heap: Option<ID3D12Heap> = None;
    let started = crate::host::create_times::start();
    let made = activity::creation(activity, || {
        heap = if kind == Kind::Card { super::later::heap(device, &desc) } else { None };
        heap = heap.take().or_else(|| super::later::apart(device, &desc));
        if heap.is_some() { Ok(()) } else { unsafe { device.CreateHeap(&desc, &mut heap) } }
    });
    if let Some(started) = started {
        crate::host::create_times::heap(started, size, kind.place());
    }
    let heap = match (made, heap) {
        (Ok(()), Some(heap)) => heap,
        (made, _) => return Err(made.err().map(|e| e.code())),
    };
    crate::diag::objects_made::at("heap of placed buffers", size);
    crate::memory::host_pools::heap_of_pieces(kind.place(), size);
    if kind.in_card_upload() {
        crate::memory::host_pools::gpu_upload(size, true);
    }
    if activity.is_some() {
        activity::made(kind, size);
    }
    if kind == Kind::CardTilesFixed {
        crate::memory::host_pools::prioritize_structures(&heap, kind.place());
    } else {
        crate::memory::host_pools::prioritize(&heap, kind.place());
    }
    crate::host::name(&heap, || name.into());
    match kind {
        Kind::Card => card_heap_made(),
        Kind::CardTilesFixed | Kind::CardGeometryTiles | Kind::CardTextureTiles => {}
        _ => pc_heap_made(),
    }
    if kind == Kind::PcTiles {
        crate::memory::card_budget::add(crate::memory::card_budget::CAP_PC_HEAPS, 1);
    }
    ahead::made(kind, size);
    Ok(heap)
}
