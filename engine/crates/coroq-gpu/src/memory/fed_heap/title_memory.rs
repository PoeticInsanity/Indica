// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use windows::Win32::Graphics::Direct3D12::{ID3D12Heap, ID3D12Resource};

use crate::memory::unified::early::{self, Early};

const ON_SHARED_CHIPS: bool = false;

fn asked(value: Option<&str>, shared: bool) -> bool {
    match value.map(str::trim) {
        Some("all") => true,
        Some("1") => shared,
        Some("0") => false,
        _ => shared && ON_SHARED_CHIPS,
    }
}

fn switch() -> Option<String> {
    std::env::var("COROQ_GRAPHICS_HEAP_IN_PLACE").ok()
}

pub fn wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    if !asked(switch().as_deref(), true) || crate::tape::on() {
        return false;
    }
    let Some(host) = crate::host::host() else { return false };
    *WANTED.get_or_init(|| {
        let shared = crate::host::gpu_upload::may_read_in_place(&host.device);
        let wanted = asked(switch().as_deref(), shared);
        tracing::info!(
            shared,
            "the title's graphics heap is {} (COROQ_GRAPHICS_HEAP_IN_PLACE: 0 copied for the card; 1 read where the title \
             writes it, on a chip that shares the PC's memory; all, on every card, for trials)",
            if wanted { "to be read where the title writes it" } else { "copied for the card" }
        );
        wanted
    })
}

pub fn to_be_opened() -> bool {
    wanted() || super::fetched::wanted()
}

pub(crate) struct Opened {
    pub(crate) buffer: ID3D12Resource,
    pub(crate) heap: ID3D12Heap,
    pub(crate) section: usize,
    pub(crate) offset: u64,
    pub(crate) early: Arc<Early>,
}

pub(crate) fn opened(start: u64, len: u64) -> Option<Opened> {
    wanted().then(|| opened_for_the_card(start, len)).flatten()
}

pub(crate) fn opened_for_the_card(start: u64, len: u64) -> Option<Opened> {
    let Some((section, offset)) = crate::textures::views::title_pages::one_section(start as usize, len as usize) else {
        tracing::warn!(
            "the title's graphics heap {start:#x}+{len:#x}: its pages are not one piece of memory in their order; copied for \
             the card"
        );
        return None;
    };
    let Some(early) = early::of(section) else {
        tracing::warn!(
            "the title's graphics heap {start:#x}+{len:#x}: its memory was not opened to the card before the title had it; \
             copied for the card"
        );
        return None;
    };
    let heap = early.heap.clone();
    crate::memory::hybrid::direct_reads::buffer_in(&heap, offset, len as usize)
        .inspect_err(|error| {
            tracing::warn!(%error, "the title's graphics heap {start:#x}+{len:#x}: the host would not open it for the card; copied")
        })
        .ok()
        .map(|buffer| Opened { buffer, heap, section, offset, early })
}

static STANDS: AtomicBool = AtomicBool::new(false);

pub fn stands() -> bool {
    STANDS.load(Ordering::Acquire)
}

pub(super) fn stand() {
    STANDS.store(true, Ordering::Release);
}

pub(super) fn view_mapped(at: usize, len: usize) {
    let (start, end) = super::published();
    if !stands() || at >= end || at + len <= start {
        return;
    }
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        tracing::error!(
            "the title's graphics heap: the title maps {at:#x}+{len:#x} again while the card reads the heap where it stood; \
             what it writes there is not seen (said once)"
        )
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    use std::ffi::c_void;

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, MEM_COMMIT, MEM_RESERVE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile3, PAGE_READWRITE,
        SEC_COMMIT, UnmapViewOfFile2, VirtualAlloc,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    use crate::host::Host;
    use crate::memory::alias_pool::tiles::tests::Card;
    use crate::memory::host_pools::Pool;
    use crate::memory::shadow::{self, Shadow};
    use crate::memory::{fed_heap, regions, unified};
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
    use crate::textures::views::title_pages;

    const SWITCH: &str = "COROQ_GRAPHICS_HEAP_IN_PLACE";
    const START: usize = 0x31_0000_0000;
    const LEN: usize = 10 << 20;
    const VIEW: usize = 4 << 20;

    #[test]
    fn only_a_chip_that_shares_the_memory_reads_in_place_unless_all_do() {
        let of = |value| [false, true].map(|shared| asked(value, shared));
        assert_eq!(of(Some("all")), [true, true]);
        assert_eq!(of(Some(" 1 ")), [false, true]);
        assert_eq!(of(Some("0")), [false, false]);
        assert_eq!([None, Some("")].map(of), [[false, ON_SHARED_CHIPS]; 2]);
    }

    fn seen_at(section: usize, at: usize, offset: usize, len: usize) -> usize {
        let (me, none) = (unsafe { GetCurrentProcess() }, std::ptr::null_mut());
        let (at, offset) = (at as *const c_void, offset as u64);
        unsafe { MapViewOfFile3(section as *mut c_void, me, at, offset, len, 0, PAGE_READWRITE, none, 0) }.Value
            as usize
    }

    pub(crate) fn shown_to_the_layer(at: usize, len: usize) -> u64 {
        if [SWITCH, fed_heap::fetched::SWITCH].iter().all(|name| std::env::var_os(name).is_none()) {
            let at =
                unsafe { VirtualAlloc(at as *const c_void, len, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
            assert_ne!(at, 0);
            title_pages::title_memory_view(at, len, 1, 0);
            return at as u64;
        }
        let whole = len.next_multiple_of(unified::GRAIN);
        let section = unified::memory_for_both(whole) as usize;
        for from in (0..whole).step_by(VIEW) {
            let bytes = VIEW.min(whole - from);
            assert_eq!(seen_at(section, at + from, from, bytes), at + from);
            title_pages::title_memory_view(at + from, bytes, section, from as u64);
        }
        at as u64
    }

    pub(crate) fn heap_of(start: u64, len: usize) -> Arc<Shadow> {
        fed_heap::hooked();
        regions::reserved(start as usize, len, MEM_RESERVE, regions::GRAPHICS_HEAP, PAGE_READWRITE, false);
        shadow::register(1, start, len as u64);
        shadow::find(start, 256).expect("a copy")
    }

    fn word(at: u64) -> &'static std::sync::atomic::AtomicU32 {
        unsafe { &*(at as *const std::sync::atomic::AtomicU32) }
    }

    pub(crate) fn read_back(host: &Host, card: &Card, buffer: &ID3D12Resource, from: u64, words: usize) -> Vec<u32> {
        let len = words as u64 * 4;
        let there = host.read_back_buffer(Pool::ReadBack, len).expect("a buffer to read in");
        card.run(host, |list| unsafe { list.CopyBufferRegion(&there, 0, buffer, from, len) });
        let mut seen = std::ptr::null_mut();
        unsafe { there.Map(0, None, Some(&mut seen)) }.expect("mapped");
        unsafe { std::slice::from_raw_parts(seen.cast::<u32>(), words) }.to_vec()
    }

    fn the_card_and_the_title_share_the_heap(host: &Host) {
        let below = shown_to_the_layer(START, LEN + (3 << 16));
        let start = below + (3 << 16);
        assert_eq!(title_pages::one_section(start as usize, LEN).map(|(_, offset)| offset), Some(3 << 16));
        assert_eq!(title_pages::one_section(start as usize, LEN + 1), None);
        word(start + 64).store(7, Ordering::Relaxed);
        let heap = heap_of(start, LEN);
        assert_eq!(
            [heap.fed(), heap.is_the_titles(), stands(), fed_heap::on(), fed_heap::made()],
            [true, true, true, false, true]
        );
        assert!(fed_heap::copy_holding(start + LEN as u64 - 256, 256).is_some_and(|copy| Arc::ptr_eq(copy, &heap)));
        let card = Card::new(host);
        assert_eq!(read_back(host, &card, &heap.buffer, 64, 1), [7], "what stood there before");
        let places = [0, 4096 + 16, (4 << 20) - (3 << 16) - 8, (8 << 20) - 4, LEN as u64 - 64];
        for round in 1..4u32 {
            places.iter().zip(1..).for_each(|(at, n)| word(start + at).store(round << 8 | n, Ordering::Relaxed));
            fed_heap::written(start as usize, 256, fed_heap::Event::WriteBack);
            assert!(!fed_heap::queued(), "nothing goes through the copy queue");
            let seen = places.map(|at| read_back(host, &card, &heap.buffer, at, 1)[0]);
            assert_eq!(seen, [1, 2, 3, 4, 5].map(|n| round << 8 | n), "round {round}: written, not announced");
        }
        let (buffer, at, _) = heap.on_element(start + 4096 + 16, 12).expect("on its grid of twelve bytes");
        assert_eq!((at % 12, read_back(host, &card, &buffer, at, 1)[0]), (0, 3 << 8 | 2));
        let (from, to) = (&heap.buffer, 6 << 20);
        card.run(host, |list| unsafe { list.CopyBufferRegion(from, to, &buffer, at, 4) });
        assert_eq!(word(start + to).load(Ordering::Relaxed), 3 << 8 | 2, "the title sees what the card writes");
    }

    fn asked_of_every_card() {
        unsafe { std::env::set_var(SWITCH, "all") };
    }

    #[test]
    fn the_card_reads_the_heap_where_the_title_writes_it() {
        if !is_the_child() {
            in_a_process_of_its_own(module_path!(), "the_card_reads_the_heap_where_the_title_writes_it", true);
            return;
        }
        asked_of_every_card();
        crate::host::install_warp();
        the_card_and_the_title_share_the_heap(crate::host::host().expect("the software card"));
    }

    #[test]
    fn a_chip_that_shares_the_memory_reads_the_heap_in_place_and_a_card_of_its_own_has_a_copy() {
        use crate::host::card_as::{self, tests as cards};
        const NAME: &str = "a_chip_that_shares_the_memory_reads_the_heap_in_place_and_a_card_of_its_own_has_a_copy";
        if !cards::is_the_child() {
            let chips = cards::that_are(|card| card.offer.shared_memory);
            assert_eq!(chips.iter().map(|chip| chip.word).collect::<Vec<_>>(), ["780m", "140v"]);
            let separate =
                cards::that_are(|card| ["rtx2060", "rtx4060", "rx6600", "a750", "b580"].contains(&card.word));
            assert_eq!(separate.len(), 5);
            cards::of_cards(&chips, module_path!(), NAME, &[(SWITCH, "1")]);
            cards::of_cards(&chips, module_path!(), NAME, &[(SWITCH, "1"), ("COROQ_GPU_UPLOAD_HEAPS", "none")]);
            cards::of_cards(&chips, module_path!(), NAME, &[(SWITCH, "0")]);
            cards::of_cards(&separate, module_path!(), NAME, &[(SWITCH, "1")]);
            return;
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("the software card");
        let sheet = card_as::sheet().expect("a card");
        let in_place = sheet.offer.shared_memory && switch().as_deref() == Some("1");
        assert_eq!(wanted(), in_place, "{}", sheet.word);
        if in_place {
            the_card_and_the_title_share_the_heap(host);
            return;
        }
        let heap = heap_of(shown_to_the_layer(START, LEN), LEN);
        assert_eq!(
            [heap.fed(), heap.is_the_titles(), stands(), fed_heap::on()],
            [true, false, false, true],
            "{}",
            sheet.word
        );
    }

    #[test]
    #[ignore = "opens a card of this PC, the one of COROQ_PREFERRED_PCI=vendor:device"]
    fn the_card_reads_the_heap_where_the_title_writes_it_on_a_card_of_this_pc() {
        asked_of_every_card();
        the_card_and_the_title_share_the_heap(crate::host::host().expect("a card"));
    }

    const LONG: usize = 64 << 20;

    fn opened_and_closed() {
        let start = START + 3 * unified::GRAIN;
        let section = unified::memory_for_both(LONG);
        for from in (0..LONG).step_by(VIEW) {
            assert_eq!(seen_at(section as usize, START + from, from, VIEW), START + from);
            title_pages::title_memory_view(START + from, VIEW, section as usize, from as u64);
        }
        word(start as u64).store(9, Ordering::Relaxed);
        let opened = opened_for_the_card(start as u64, (LONG - 3 * unified::GRAIN) as u64).expect("opened to the card");
        assert_eq!((opened.section, opened.offset), (section as usize, 3 << 16));
        title_pages::views_gone(START, LONG);
        for from in (0..LONG).step_by(VIEW) {
            let view = MEMORY_MAPPED_VIEW_ADDRESS { Value: (START + from) as *mut c_void };
            assert_ne!(unsafe { UnmapViewOfFile2(GetCurrentProcess(), view, 0) }, 0);
        }
        unified::memory_for_both_closed(section);
        assert_ne!(unsafe { CloseHandle(section) }, 0);
        assert!(early::of(section as usize).is_none(), "another piece of memory may take its number");
        let host = crate::host::host().expect("the software card");
        assert_eq!(read_back(host, &Card::new(host), &opened.buffer, 0, 1), [9], "the card may still read it");
    }

    #[test]
    fn memory_opened_to_the_card_goes_back_to_windows_once_closed() {
        const NAME: &str = "memory_opened_to_the_card_goes_back_to_windows_once_closed";
        if !is_the_child() {
            in_a_process_of_its_own(module_path!(), NAME, true);
            return;
        }
        crate::host::install_warp();
        unified::tests::nothing_stays_engaged(4, LONG, opened_and_closed);
    }

    #[test]
    fn memory_the_title_had_before_the_card_is_never_opened() {
        const NAME: &str = "memory_the_title_had_before_the_card_is_never_opened";
        if !is_the_child() {
            in_a_process_of_its_own(module_path!(), NAME, true);
            return;
        }
        crate::host::install_warp();
        let (none, how) = (std::ptr::null(), PAGE_READWRITE | SEC_COMMIT);
        let section =
            unsafe { CreateFileMappingW(INVALID_HANDLE_VALUE, none, how, 0, VIEW as u32, std::ptr::null()) } as usize;
        assert_eq!(seen_at(section, START, 0, VIEW), START);
        title_pages::title_memory_view(START, VIEW, section, 0);
        assert_eq!(title_pages::one_section(START, VIEW), Some((section, 0)));
        assert!(opened_for_the_card(START as u64, VIEW as u64).is_none());
    }

    #[test]
    fn pages_of_several_pieces_of_memory_or_out_of_order_are_not_one_section() {
        let at = 0x7f10_0000_0000usize;
        for (k, (section, offset)) in [(5, 0), (5, 1), (6, 2), (5, 4), (5, 5)].into_iter().enumerate() {
            title_pages::title_memory_view(at + (k << 16), 1 << 16, section, offset << 16);
        }
        let one = |first: usize, n: usize| title_pages::one_section(at + (first << 16), n << 16);
        assert_eq!([one(0, 2), one(1, 1), one(3, 2)], [Some((5, 0)), Some((5, 1 << 16)), Some((5, 4 << 16))]);
        assert_eq!([one(0, 3), one(1, 2), one(2, 2), one(4, 2)], [None; 4]);
        assert_eq!(title_pages::one_section(at + 4096, 4096), Some((5, 4096)));
    }
}
