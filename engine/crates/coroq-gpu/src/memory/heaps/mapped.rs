// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use windows::Win32::Foundation::E_OUTOFMEMORY;
use windows::Win32::Graphics::Direct3D12::*;

use super::Kind;
use super::pool::{Creation, REFUSE_COOLDOWN, Refusal};
use super::slabs::{LARGEST, MAPPED_SLABS, Producer, SlabHeap, Slabs, Where};
use crate::host::{create_times, gpu_upload};
use crate::memory::card_budget;
use crate::memory::host_pools::{self, Pool};

const TWELVE_GB_CARD: u64 = 11 << 30;

fn asked_for(value: Option<&str>, card: u64) -> bool {
    match value.map(str::trim) {
        Some("1") => true,
        Some("auto") => card >= TWELVE_GB_CARD,
        _ => false,
    }
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let card = crate::memory::ballast::own_size();
        let asked = asked_for(std::env::var("COROQ_OBJECT_HEAPS").ok().as_deref(), card);
        let on = asked && super::fresh::fresh_on() && super::slabs::reuse_on();
        tracing::info!(
            on,
            card_mb = card >> 20,
            "buffer objects the processor writes on the card: {} (COROQ_OBJECT_HEAPS; 1: on every card with Resizable \
             BAR, auto: on those of 12 GB or more, unset or 0: off)",
            if on { "side by side in shared heaps of 4 MiB" } else { "each committed on its own" }
        );
        on
    })
}

static CREATION: Mutex<Creation> = Mutex::new(Creation::Open);

fn creation() -> MutexGuard<'static, Creation> {
    CREATION.lock().unwrap_or_else(|e| e.into_inner())
}

static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

const SPARES: usize = 4;

fn spares_asked(value: Option<&str>) -> usize {
    value.and_then(|v| v.trim().parse::<usize>().ok()).map_or(SPARES, |n| n.min(16))
}

pub(super) fn spares() -> usize {
    static KEPT: OnceLock<usize> = OnceLock::new();
    let kept = *KEPT.get_or_init(|| {
        let kept = spares_asked(std::env::var("COROQ_OBJECT_HEAPS_AHEAD").ok().as_deref());
        tracing::info!(
            kept,
            "buffer objects the processor writes on the card: the empty heaps kept for the next ones, made on a thread \
             of its own (COROQ_OBJECT_HEAPS_AHEAD; unset: {SPARES}, 0: made where an object needs one)"
        );
        kept
    });
    if card_budget::tight_budget() { kept.min(1) } else { kept }
}

pub(crate) fn buffer(device: &ID3D12Device, pool: Pool, size: u64) -> Option<(ID3D12Resource, *mut u8)> {
    if !gpu_upload::card_mapped() || !on() || !super::slabs::mapped_owned_by(device) {
        return None;
    }
    let cut = cut(device, &MAPPED_SLABS, pool, size, |capacity| {
        if creation().refused(Instant::now) || !gpu_upload::card_room(capacity) || !card_budget::gate_take(capacity) {
            return None;
        }
        let made = on_the_card(device, capacity);
        if made.is_none() {
            card_budget::ungrow(capacity);
        }
        made
    });
    if opened_since() {
        super::ahead::look_now();
    }
    cut
}

fn on_the_card(device: &ID3D12Device, capacity: u64) -> Option<Arc<SlabHeap>> {
    let properties = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_GPU_UPLOAD, ..Default::default() };
    heap(device, properties, capacity).map_err(|error| refuse(&error)).ok()
}

static OPENED: AtomicU64 = AtomicU64::new(0);
static SHORT: AtomicBool = AtomicBool::new(false);

fn opened_since() -> bool {
    let opened = MAPPED_SLABS.opened();
    let new = OPENED.load(Relaxed) != opened && OPENED.swap(opened, Relaxed) != opened;
    if new {
        SHORT.store(true, Relaxed);
    }
    new
}

pub(super) fn make_ahead() {
    if !SHORT.swap(false, Relaxed) {
        return;
    }
    let Some(host) = crate::host::made() else { return };
    let made = |capacity| {
        if creation().refused(Instant::now) || !gpu_upload::card_room(capacity) {
            return None;
        }
        let _room = super::ahead::room_for(Kind::Card, capacity)?;
        Some((on_the_card(&host.device, capacity)?, capacity))
    };
    while MAPPED_SLABS.stock(Producer::Uploaded, super::fresh::slab_capacity(), made) {
        COUNTS[3].fetch_add(1, Relaxed);
    }
}

fn cut(
    device: &ID3D12Device,
    slabs: &'static Slabs<Arc<SlabHeap>>,
    pool: Pool,
    size: u64,
    make: impl FnOnce(u64) -> Option<Arc<SlabHeap>>,
) -> Option<(ID3D12Resource, *mut u8)> {
    if size > LARGEST {
        return None;
    }
    let capacity = super::fresh::slab_capacity();
    let taken = slabs.allocate(Producer::Uploaded, size.max(1), capacity, |_| true, |bytes| Some((make(bytes)?, bytes)))?;
    let flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS | super::packed::flags(taken.offset, size);
    let buffer = super::fresh::slab_piece(device, Kind::Card, taken, pool, size, D3D12_RESOURCE_STATE_COMMON, flags)?;
    let mut data = std::ptr::null_mut();
    unsafe { buffer.Map(0, None, Some(&mut data)) }.ok()?;
    COUNTS[0].fetch_add(1, Relaxed);
    (!data.is_null()).then_some((buffer, data.cast()))
}

fn heap(device: &ID3D12Device, properties: D3D12_HEAP_PROPERTIES, size: u64) -> windows::core::Result<Arc<SlabHeap>> {
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: size,
        Properties: properties,
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let started = Instant::now();
    let mut heap: Option<ID3D12Heap> = None;
    unsafe { device.CreateHeap(&desc, &mut heap) }?;
    let heap = heap.ok_or_else(windows::core::Error::empty)?;
    let mapped = SlabHeap::mapped(device, heap.clone(), size, Where::CardMapped).ok_or_else(windows::core::Error::empty)?;
    host_pools::heap_of_pieces(Kind::Card.place(), size);
    host_pools::gpu_upload(size, true);
    host_pools::prioritize(&heap, Kind::Card.place());
    COUNTS[1].fetch_add(1, Relaxed);
    COUNTS[2].fetch_add(started.elapsed().as_micros() as u64, Relaxed);
    create_times::note(create_times::Kind::CopiesHeap, started);
    crate::diag::objects_made::at("heap of objects written on the card", size);
    crate::host::name(&heap, || "a reusable heap of objects the processor writes on the card".into());
    creation().reopen();
    Ok(mapped)
}

fn refuse(error: &windows::core::Error) {
    match creation().refuse(error.code() == E_OUTOFMEMORY, Instant::now) {
        Some(Refusal::Paused) => tracing::warn!(
            cooldown_s = REFUSE_COOLDOWN.as_secs(),
            "no heap for the objects written on the card (out of memory): each is committed until the cooldown ends"
        ),
        Some(Refusal::Closed) => {
            tracing::warn!(%error, "no heap for the objects written on the card: each is committed from now on")
        }
        None => {}
    }
}

pub(super) fn line() -> String {
    let [pieces, heaps, micros, ahead] = COUNTS.each_ref().map(|c| c.swap(0, Relaxed));
    let [live, kept, reserved] = MAPPED_SLABS.stats();
    if pieces == 0 && reserved == 0 {
        return String::new();
    }
    let [held, _, reused, cleared] = MAPPED_SLABS.line_counts();
    format!(
        "; written on the card by the processor (COROQ_OBJECT_HEAPS) pieces={pieces} heaps_made={heaps} ({:.1} ms) \
         ahead={ahead} reusable heaps={held} live_mb={} kept_mb={} reserved_mb={} reused={reused} cleared_kb={} released={}",
        micros as f64 / 1e3,
        live >> 20,
        kept >> 20,
        reserved >> 20,
        cleared >> 10,
        super::slabs::released_since(Where::CardMapped),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::heaps::costs;

    const OBJECT: u64 = 64 << 10;

    fn seen_by_both(card: bool) -> D3D12_HEAP_PROPERTIES {
        if card {
            return D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_GPU_UPLOAD, ..Default::default() };
        }
        D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        }
    }

    fn slabs() -> &'static Slabs<Arc<SlabHeap>> {
        Box::leak(Box::new(super::super::slabs::mapped_slabs()))
    }

    fn words(at: *mut u8) -> &'static mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(at.cast(), OBJECT as usize / 4) }
    }

    fn left_by_another(device: &ID3D12Device, heap: &SlabHeap, size: u64) {
        let whole = super::super::slabs::placed(device, &heap.heap, 0, size).expect("a buffer");
        let mut at = std::ptr::null_mut();
        unsafe {
            whole.Map(0, None, Some(&mut at)).expect("mapped");
            std::ptr::write_bytes(at.cast::<u8>(), 0xff, size as usize);
        }
    }

    fn zeros(at: *mut u8) -> bool {
        words(at).iter().step_by(1024).all(|word| unsafe { std::ptr::from_ref(word).read_volatile() } == 0)
    }

    #[test]
    fn they_share_heaps_only_where_it_is_asked_and_by_itself_from_12_gb() {
        let gb = 1u64 << 30;
        for (card, large) in [(6 * gb, false), (8 * gb, false), (10 * gb, false), (12_282 << 20, true), (16 * gb, true)] {
            assert!(!asked_for(None, card) && !asked_for(Some(" 0 "), card));
            assert!(asked_for(Some("1"), card));
            assert_eq!(asked_for(Some("auto"), card), large, "{} MB", card >> 20);
        }
    }

    #[test]
    fn the_number_of_heaps_kept_ahead_is_the_one_asked_for() {
        assert_eq!([None, Some("no"), Some("0"), Some(" 2 "), Some("99")].map(spares_asked), [SPARES, SPARES, 0, 2, 16]);
    }

    #[test]
    fn objects_lie_side_by_side_and_each_starts_on_zeros_whatever_its_heap_or_another_object_left() {
        let _one = crate::host::software_device_alone();
        let device: ID3D12Device = windows::core::Interface::cast(&costs::device(false)).expect("a device");
        let slabs = slabs();
        let made = std::cell::Cell::new(0);
        let object = || {
            cut(&device, slabs, Pool::Copies, OBJECT, |capacity| {
                made.set(made.get() + 1);
                let heap = heap(&device, seen_by_both(false), capacity).ok()?;
                left_by_another(&device, &heap, capacity);
                Some(heap)
            })
            .expect("a place")
        };
        let mut held = std::collections::VecDeque::new();
        for turn in 1..=2_000u32 {
            let (buffer, at) = object();
            assert_eq!(unsafe { buffer.GetDesc() }.Width, OBJECT);
            assert!(words(at).iter().all(|&w| w == 0), "object {turn} starts on what another left");
            words(at).fill(turn);
            held.push_back((buffer, at, turn));
            if held.len() > 200 {
                let (gone, at, turn) = held.pop_front().unwrap();
                assert!(words(at).iter().all(|&w| w == turn), "object {turn} was written over while in use");
                drop(gone);
            }
        }
        let [live, kept, _] = slabs.stats();
        assert_eq!(live, 200 * OBJECT);
        assert!(kept <= live + 2 * (4 << 20), "{} KiB held for {} in use", kept >> 10, live >> 10);
        assert!(made.get() <= 6, "{} heaps made for 2,000 objects, 200 at a time", made.get());
        held.clear();
        let kept = made.get().min(spares().max(1)) as u64 * (4 << 20);
        assert_eq!(slabs.stats(), [0, kept, kept], "the empty heaps kept for the next objects");
    }

    #[test]
    #[ignore = "a measure, on the card with COROQ_COSTS_CARD=1"]
    fn what_the_objects_of_a_world_cost_each_way() {
        const OBJECTS: usize = 3_300;
        let _one = crate::host::software_device_alone();
        let card = std::env::var("COROQ_COSTS_CARD").is_ok_and(|v| v == "1");
        let device: ID3D12Device = windows::core::Interface::cast(&costs::device(card)).expect("a device");
        let committed = || {
            let mut made: Option<ID3D12Resource> = None;
            let mut at = std::ptr::null_mut();
            let mut desc = costs::buffer_desc(OBJECT);
            desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
            unsafe {
                let state = D3D12_RESOURCE_STATE_COMMON;
                device
                    .CreateCommittedResource(&seen_by_both(card), D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made)
                    .expect("a buffer");
                made.as_ref().expect("a buffer").Map(0, None, Some(&mut at)).expect("mapped");
            }
            (made.expect("a buffer"), at.cast::<u8>())
        };
        for threads in [1, 7] {
            for shared in [false, true, false, true] {
                let slabs = slabs();
                let began = Instant::now();
                let mut all: Vec<Vec<(ID3D12Resource, usize)>> = std::thread::scope(|s| {
                    let makers: Vec<_> = (0..threads)
                        .map(|thread| {
                            let (device, committed) = (&device, &committed);
                            s.spawn(move || {
                                let part = (thread..OBJECTS).step_by(threads);
                                part.map(|_| {
                                    let (buffer, at) = if shared {
                                        let make = |capacity| heap(device, seen_by_both(card), capacity).ok();
                                        cut(device, slabs, Pool::Copies, OBJECT, make).expect("a place")
                                    } else {
                                        committed()
                                    };
                                    (buffer, at as usize)
                                })
                                .collect()
                            })
                        })
                        .collect();
                    makers.into_iter().map(|maker| maker.join().expect("made")).collect()
                });
                let made = began.elapsed().as_secs_f64() * 1e3;
                for (_, at) in all.iter().flatten() {
                    assert!(zeros(*at as *mut u8), "an object starts on what another left");
                    words(*at as *mut u8).fill(u32::MAX);
                }
                let began = Instant::now();
                all.clear();
                println!(
                    "{OBJECTS} objects of 64 KiB, {} thread(s), {}: {made:.1} ms, let go in {:.1} ms",
                    threads,
                    if shared { "in shared heaps" } else { "each committed" },
                    began.elapsed().as_secs_f64() * 1e3
                );
            }
        }
    }
}
