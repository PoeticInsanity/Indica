// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::Interface;

use crate::host::gpu_upload::shares_memory;

const K64: u64 = 64 << 10;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    if let Some(&on) = ON.get() {
        return on;
    }
    let shared = shares_memory();
    let default = if shared { super::DIRECT_READS_ON_SHARED_CHIPS } else { super::DIRECT_READS_DEFAULT };
    let on = super::switch("COROQ_DIRECT_READS", default);
    if crate::host::made().is_none() {
        return on;
    }
    *ON.get_or_init(|| {
        if on {
            tracing::info!(
                "direct reads on: {} read by the card in the title's memory, not copied{} (COROQ_DIRECT_READS)",
                if shared { "the buffer objects the CPU writes, from 64 KiB on," } else { "the cold buffer objects the CPU writes" },
                if shared { ": this chip shares the PC's memory" } else { ", while the card is short of room for their copies" }
            );
        }
        on
    })
}

pub(crate) fn by_warmth() -> bool {
    on() && !shares_memory()
}

fn chosen(shared: bool, len: u64, cold_and_short: impl FnOnce() -> bool) -> bool {
    if shared { len >= K64 } else { cold_and_short() }
}

pub(crate) fn wanted(len: u64, bytes: u64, demoted: impl FnOnce() -> bool) -> bool {
    on() && chosen(shares_memory(), len, || demoted() && crate::memory::card_budget::room_short(bytes))
}

static STATS: [AtomicU64; 12] = [const { AtomicU64::new(0) }; 12];
const ALIVE: usize = 0;
const ALIVE_BYTES: usize = 1;
const OPENED: usize = 2;
const ARENA: usize = 3;
const GPU_OWNED: usize = 4;
const NOT_PRIVATE: usize = 5;
const HOST: usize = 6;
const WRITTEN: usize = 7;
const BYTES: usize = 5;

pub(crate) fn in_place_bytes() -> u64 {
    STATS[ALIVE_BYTES].load(Relaxed)
}

fn refused(kind: usize, bytes: u64) {
    STATS[kind].fetch_add(1, Relaxed);
    STATS[kind + BYTES].fetch_add(bytes, Relaxed);
}

fn device13() -> Option<&'static ID3D12Device13> {
    static DEVICE13: OnceLock<Option<ID3D12Device13>> = OnceLock::new();
    if let Some(device) = DEVICE13.get() {
        return device.as_ref();
    }
    let host = crate::host::host()?;
    DEVICE13
        .get_or_init(|| {
            let device = host.device.cast::<ID3D12Device13>().ok();
            if device.is_none() {
                tracing::warn!("direct reads: the runtime has no ID3D12Device13 (OpenExistingHeapFromAddress1): objects are copied");
            }
            device
        })
        .as_ref()
}

fn private_committed(start: usize, len: usize) -> bool {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery,
    };
    crate::tape::seen_by_windows([start as *const u8; 2], len);
    let end = start + len;
    let (mut at, mut protect) = (start, None);
    while at < end {
        let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        if unsafe { VirtualQuery(at as *const _, &mut m, size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
            return false;
        }
        if m.State != MEM_COMMIT || m.Type != MEM_PRIVATE || m.Protect & (PAGE_GUARD | PAGE_NOACCESS) != 0 {
            return false;
        }
        if *protect.get_or_insert(m.Protect) != m.Protect {
            return false;
        }
        let next = m.BaseAddress as usize + m.RegionSize;
        if next <= at {
            return false;
        }
        at = next;
    }
    true
}

pub(crate) fn placed(at: usize, len: usize) -> windows::core::Result<(ID3D12Resource, ID3D12Heap)> {
    let device13 = device13().ok_or_else(windows::core::Error::empty)?;
    let heap: ID3D12Heap = unsafe { device13.OpenExistingHeapFromAddress1(at as *const _, len)? };
    Ok((buffer_in(&heap, 0, len)?, heap))
}

pub(crate) fn buffer_in(heap: &ID3D12Heap, offset: u64, len: usize) -> windows::core::Result<ID3D12Resource> {
    let host = crate::host::host().ok_or_else(windows::core::Error::empty)?;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: len as u64,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_CROSS_ADAPTER | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut buffer: Option<ID3D12Resource> = None;
    unsafe { host.device.CreatePlacedResource(heap, offset, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut buffer)? };
    buffer.ok_or_else(windows::core::Error::empty)
}

pub(crate) struct Opened {
    pub(crate) buffer: ID3D12Resource,
    _heap: ID3D12Heap,
    _after: Closed,
}

struct Closed;

impl Drop for Closed {
    fn drop(&mut self) {
        crate::memory::wc_heap::commit_on_use::give_back_kept();
    }
}

pub(crate) fn open(start: u64, len: u64, object: (u64, u64)) -> Option<Opened> {
    if !start.is_multiple_of(K64) || !len.is_multiple_of(K64) || len == 0 {
        return None;
    }
    let (at, n) = (start as usize, len as usize);
    let (own, own_len) = (object.0 as usize, object.1 as usize);
    if crate::memory::pager::meets_window(object.0, object.1) {
        refused(ARENA, object.1);
        return None;
    }
    if crate::memory::regions::touches_owned(own, own_len) || crate::memory::regions::touches_taken(own, own_len) {
        refused(GPU_OWNED, object.1);
        return None;
    }
    crate::memory::wc_heap::commit_on_use::commit_around(at, n);
    if !private_committed(at, n) {
        refused(NOT_PRIVATE, object.1);
        return None;
    }
    STATS[ALIVE_BYTES].fetch_add(len, Relaxed);
    let made = placed(at, n).map(|(buffer, heap)| Opened { buffer, _heap: heap, _after: Closed });
    match made {
        Ok(opened) => {
            STATS[ALIVE].fetch_add(1, Relaxed);
            if STATS[OPENED].fetch_add(1, Relaxed) == 0 {
                tracing::info!(
                    start = format_args!("{start:#x}"),
                    len,
                    "direct reads: the first buffer object read in place (COROQ_DIRECT_READS)"
                );
            }
            Some(opened)
        }
        Err(e) => {
            STATS[ALIVE_BYTES].fetch_sub(len, Relaxed);
            STATS[HOST + BYTES].fetch_add(object.1, Relaxed);
            if STATS[HOST].fetch_add(1, Relaxed) < 4 {
                tracing::warn!(start = format_args!("{start:#x}"), len, error = %e, "direct reads: the host would not open title memory; a copy instead (said 4 times; counted)");
            }
            None
        }
    }
}

pub(crate) fn closed(len: u64) {
    STATS[ALIVE].fetch_sub(1, Relaxed);
    STATS[ALIVE_BYTES].fetch_sub(len, Relaxed);
}

pub(crate) fn written(address: usize, len: usize) {
    if len == 0 {
        return;
    }
    STATS[WRITTEN].fetch_add(1, Relaxed);
    crate::memory::watch::our_write(address, len, || {
        let end = address + len;
        let mut at = address;
        while at < end {
            unsafe { std::sync::atomic::AtomicU8::from_ptr(at as *mut u8).fetch_or(0, Relaxed) };
            at = (at & !0xFFF) + 0x1000;
        }
    });
}

pub(crate) fn log_activity() {
    let s: [u64; 12] = std::array::from_fn(|i| STATS[i].load(Relaxed));
    let [demoted, promoted] = crate::memory::shadow::direct_moves();
    tracing::info!(
        "direct reads: {} buffer objects in place ({} MB), {} opened since the start; refused {} in the arena, {} in \
         memory the GPU owns, {} not private memory committed whole, {} by the host; cold copies moved in place {}, \
         hot ones moved back {}",
        s[ALIVE],
        s[ALIVE_BYTES] >> 20,
        s[OPENED],
        s[ARENA],
        s[GPU_OWNED],
        s[NOT_PRIVATE],
        s[HOST],
        demoted,
        promoted,
    );
}

pub(crate) fn census() -> String {
    let s: [u64; 12] = std::array::from_fn(|i| STATS[i].load(Relaxed));
    let mb = |b: u64| b >> 20;
    let [uploaded, uploaded_bytes] = crate::memory::shadow::uploaded_copies();
    let [taken, taken_bytes] = crate::memory::shadow::taken_copies();
    let [demoted, promoted] = crate::memory::shadow::direct_moves();
    format!(
        "direct reads: {} buffer objects in place ({} MB), {} opened since the start; refused: {} in the arena ({} MB), {} in \
         memory the GPU owns ({} MB), {} not private memory committed whole ({} MB), {} by the host ({} MB); {} ranges told written; copies in the card's memory: buffer objects {} ({} MB), taken buffers {} ({} \
         MB); cold copies moved in place {}, hot ones moved back {}",
        s[ALIVE],
        mb(s[ALIVE_BYTES]),
        s[OPENED],
        s[ARENA],
        mb(s[ARENA + BYTES]),
        s[GPU_OWNED],
        mb(s[GPU_OWNED + BYTES]),
        s[NOT_PRIVATE],
        mb(s[NOT_PRIVATE + BYTES]),
        s[HOST],
        mb(s[HOST + BYTES]),
        s[WRITTEN],
        uploaded,
        mb(uploaded_bytes),
        taken,
        mb(taken_bytes),
        demoted,
        promoted,
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_READWRITE, VirtualAlloc, VirtualQuery,
    };

    use super::*;
    use crate::host::Host;
    use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
    use crate::memory::alias_pool::tiles::tests::Card;
    use crate::memory::buffer_objects::{self, Heap, Object};
    use crate::memory::host_pools::Pool;
    use crate::memory::wc_heap::commit_on_use;
    use crate::memory::{regions, shadow};

    const ALLOCATOR: usize = 0x51;
    const RESERVED: usize = 4 << 20;
    const PAGE: usize = 0x1000;
    const MEM_WRITE_WATCH: u32 = 0x20_0000;

    #[test]
    fn a_shared_chip_reads_every_large_object_in_place_and_a_card_the_cold_ones_it_has_no_room_for() {
        for cold in [false, true] {
            assert!(chosen(true, K64, || cold) && !chosen(true, K64 - 1, || cold));
            assert_eq!(chosen(false, K64, || cold), cold);
        }
    }

    fn title_heap() -> usize {
        let base = unsafe { VirtualAlloc(std::ptr::null(), RESERVED, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE) } as usize;
        assert_ne!(base, 0);
        commit_on_use::arm(ALLOCATOR);
        regions::reserved(base, RESERVED, 0x2000_3000, 0x283, 0x2404, false);
        commit_on_use::reserved(base, RESERVED, PAGE_READWRITE);
        base
    }

    fn made(at: usize, len: usize) -> Arc<Object> {
        commit_on_use::allocated(ALLOCATOR, at, len);
        let object = Object::new(at, len, 0, 0, Heap::WcHeap, true, false);
        assert!(buffer_objects::created(&object).is_empty());
        shadow::register_object(object.clone());
        object
    }

    fn gone(object: &Arc<Object>) {
        assert!(buffer_objects::released(object.start).is_some());
        shadow::let_go_object(object);
        commit_on_use::freeing(ALLOCATOR, object.start);
    }

    fn words(object: &Object) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(object.start as *mut u32, object.len / 4) }
    }

    fn read_by_the_card(host: &Host, card: &Card, object: &Object) -> Vec<u32> {
        let (at, len) = (object.start as u64, object.len as u64);
        let there = host.read_back_buffer(Pool::ReadBack, len).expect("a buffer to read in");
        let held = shadow::find(at, len).expect("a buffer the card reads");
        card.run(host, |list| unsafe { list.CopyBufferRegion(&there, 0, &held.buffer, held.offset(at), len) });
        let mut seen = std::ptr::null_mut();
        unsafe { there.Map(0, None, Some(&mut seen)) }.expect("mapped");
        unsafe { std::slice::from_raw_parts(seen.cast::<u32>(), object.len / 4) }.to_vec()
    }

    fn committed(from: usize, to: usize) -> Vec<usize> {
        let is = |&at: &usize| {
            let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            assert_ne!(unsafe { VirtualQuery(at as *const _, &mut m, size_of::<MEMORY_BASIC_INFORMATION>()) }, 0);
            m.State == MEM_COMMIT
        };
        (from..to).step_by(PAGE).filter(is).collect()
    }

    fn what_the_title_writes_is_read_there(host: &Host) {
        let base = title_heap();
        let card = Card::new(host);
        let (from, to) = (base + 0x1_0000, base + 0x4_0000);
        for round in 0..2u32 {
            let large = made(from + 0x3000, 0x2_5000);
            let small = made(from + 0x2_9000, PAGE);
            for word in [0x1234_5678u32, 0x9abc_def0 ^ round] {
                words(&large).iter_mut().enumerate().for_each(|(at, to)| *to = word ^ at as u32);
                shadow::object_written(&large);
                assert!(read_by_the_card(host, &card, &large) == words(&large), "round {round}, {word:#x}");
            }
            assert!(shadow::find(small.start as u64, 4).is_some());
            assert_eq!(in_place_bytes(), (to - from) as u64, "the large one alone, with the pages around it");
            let held = shadow::find(large.start as u64, 4).expect("in place");
            gone(&large);
            assert!(shadow::find(small.start as u64, 4).is_some());
            println!("round {round}: {} pages committed while the card may read it", committed(from, to).len());
            drop(held);
            assert_eq!(in_place_bytes(), 0);
            commit_on_use::give_back_kept();
            assert_eq!(committed(from, to), [small.start], "round {round}: what Windows refused then is given back once it is closed");
            gone(&small);
            assert!(committed(from, to).is_empty());
        }
        let [arena, owned, not_whole, host_refused] = [ARENA, GPU_OWNED, NOT_PRIVATE, HOST].map(|n| STATS[n].load(Relaxed));
        assert_eq!([arena, owned, not_whole, host_refused], [0; 4]);
        assert_eq!(STATS[OPENED].load(Relaxed), 2);
    }

    #[test]
    fn a_shared_chip_reads_a_buffer_object_where_the_title_writes_it() {
        const NAME: &str = "a_shared_chip_reads_a_buffer_object_where_the_title_writes_it";
        if !is_the_child() {
            let chips = that_are(|card| card.offer.shared_memory);
            for (_, said) in of_cards(&chips, module_path!(), NAME, &[("COROQ_DIRECT_READS", "1")]) {
                print!("{said}");
            }
            return;
        }
        crate::host::install_warp();
        assert!(on() && !by_warmth());
        what_the_title_writes_is_read_there(crate::host::host().expect("the software card"));
    }

    #[test]
    #[ignore = "opens a chip of this PC, the one of COROQ_PREFERRED_PCI=vendor:device, with COROQ_DIRECT_READS=1"]
    fn a_buffer_object_is_read_where_the_title_writes_it_on_a_card_of_this_pc() {
        let host = crate::host::host().expect("a card");
        assert!(shares_memory() && on() && !by_warmth());
        what_the_title_writes_is_read_there(host);
    }
}
