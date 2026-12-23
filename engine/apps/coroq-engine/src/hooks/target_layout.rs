// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use coroq_game::alias_pool::PAGE;
use coroq_game::alias_pool::layout::{Target, place};

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_TARGET_LAYOUT";

const LAYS_OUT: usize = 0x247_3E20;
const LAYS_OUT_ENTRY: [u8; 5] = [0x55, 0x41, 0x57, 0x41, 0x56];
const MEASURES: usize = 0x1A0_DA90;
const RESERVES: usize = 0x5EB_1FA0;
const MAPS: usize = 0x5F3_FCE0;
const MAPS_ONE: usize = 0x247_4660;
const MAKES: usize = 0x131_A270;
const SHARES: usize = 0x146_F230;
const READS_PAGES: usize = 0x247_3FA1;
const KNOWN: [(usize, &[u8]); 7] = [
    (MEASURES, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38]),
    (RESERVES, &[0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCA, 0x41, 0xB9, 0x23, 0x00, 0x00, 0x00, 0x31, 0xC9, 0x41]),
    (MAPS, &[0xFF, 0x25]),
    (MAPS_ONE, &[0x48, 0x83, 0xEC, 0x28, 0x4C, 0x8D, 0x44, 0x24, 0x20, 0x49, 0x89, 0x10, 0xBA, 0x01, 0x00, 0x00]),
    (MAKES, &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x0F, 0xB7, 0x41, 0x10, 0x48, 0x89, 0xCE, 0x25, 0x80, 0x1F, 0x00]),
    (SHARES, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x4C, 0x8B, 0x61]),
    (READS_PAGES, &[0x4C, 0x8D, 0x1D]),
];

const POOL_PAGES: usize = 0x75E_AEB8;
const PLACES: usize = 0x75E_AED0;
const SIZES: usize = 0x75E_AED8;

const FLAGS: usize = 0x10;
const HAS_ITS_OWN_MEMORY: u8 = 4;

#[repr(C)]
struct Entry {
    holder: *const Holder,
    bytes: u32,
    at: usize,
}

#[repr(C)]
struct Holder {
    resource: usize,
    other: usize,
    first: u32,
    last: u32,
}

#[repr(C, align(16))]
struct Memory {
    contents: [usize; 2],
    at: usize,
    bytes: usize,
    other: u32,
    flag: u8,
}

type LaysOut = extern "system" fn(u32, *mut Entry, usize) -> u64;
type Measures = extern "system" fn(*mut Entry, usize, *mut u32, *mut u32, *mut u32) -> u64;
type Reserves = extern "system" fn(u64) -> usize;
type Maps = extern "system" fn(usize, usize, *const usize) -> usize;
type MapsOne = extern "system" fn(usize, usize);
type Makes = extern "system" fn(usize, *const Memory);
type Shares = extern "system" fn(usize, u32, *const usize);

static TITLE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static OURS: AtomicBool = AtomicBool::new(true);

struct Laid {
    peak: u64,
    mapping: Duration,
    making: Duration,
}

unsafe fn global<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_volatile() }
}

unsafe fn page_table(base: usize) -> *const usize {
    let distance = unsafe { ((base + READS_PAGES + 3) as *const i32).read_unaligned() };
    (base + READS_PAGES + 7).wrapping_add_signed(distance as isize) as *const usize
}

unsafe fn map(base: usize, at: usize, pages: &[usize]) {
    let (maps, maps_one) =
        unsafe { (std::mem::transmute::<usize, Maps>(base + MAPS), std::mem::transmute::<usize, MapsOne>(base + MAPS_ONE)) };
    if !pages.is_empty() && maps(at, pages.len(), pages.as_ptr()) == 0 {
        for (k, &page) in pages.iter().enumerate() {
            maps_one(at + k * PAGE as usize, page);
        }
    }
}

unsafe fn lay_out(base: usize, pool: u32, entries: &mut [Entry]) -> Option<Laid> {
    let (measures, reserves, makes, shares) = unsafe {
        (
            std::mem::transmute::<usize, Measures>(base + MEASURES),
            std::mem::transmute::<usize, Reserves>(base + RESERVES),
            std::mem::transmute::<usize, Makes>(base + MAKES),
            std::mem::transmute::<usize, Shares>(base + SHARES),
        )
    };
    let (mut align, mut first, mut last) = (PAGE as u32, 0, 0);
    let peak = measures(entries.as_mut_ptr(), entries.len(), &mut align, &mut first, &mut last);
    if peak > unsafe { global::<u64>(base + POOL_PAGES) } * PAGE {
        return None;
    }
    let total = entries.iter().map(|entry| u64::from(entry.bytes)).sum();
    unsafe { global::<*mut u64>(base + SIZES).add(pool as usize).write(total) };
    let start = reserves(total);
    unsafe { global::<*mut usize>(base + PLACES).add(pool as usize).write(start) };

    let holder = |entry: &Entry| unsafe { &*entry.holder };
    let resources: Vec<usize> = entries.iter().map(|entry| holder(entry).resource).collect();
    let targets: Vec<Target> =
        entries.iter().map(|entry| Target { bytes: entry.bytes, first: holder(entry).first, last: holder(entry).last }).collect();
    let after = |next: &mut usize, target: &Target| Some(std::mem::replace(next, *next + target.bytes as usize));
    let addresses: Vec<usize> = targets.iter().scan(start, after).collect();
    let layout = place(&targets, first..=last, (peak / PAGE) as usize);
    let table = unsafe { page_table(base) };
    let (mut mapping, mut making) = (Duration::ZERO, Duration::ZERO);
    for step in first..=last {
        for (k, target) in targets.iter().enumerate().filter(|(_, target)| target.first == step) {
            let numbers = layout.pages(k).into_iter().flatten();
            let pages: Vec<usize> = numbers.map(|&page| unsafe { table.add(page as usize).read() }).collect();
            let began = Instant::now();
            unsafe { map(base, addresses[k], &pages) };
            let mapped = Instant::now();
            let memory = Memory { contents: [0; 2], at: addresses[k], bytes: target.bytes as usize, other: 0, flag: 0 };
            makes(resources[k], &memory);
            entries[k].at = addresses[k];
            mapping += mapped - began;
            making += mapped.elapsed();
        }
    }
    let own_memory = |k: usize| unsafe { global::<u8>(resources[k] + FLAGS) } & HAS_ITS_OWN_MEMORY != 0;
    layout.each_neighbours(|k, neighbours| {
        let neighbours = neighbours.iter().map(|&other| other as usize).filter(|&other| other > k || !own_memory(other));
        let neighbours: Vec<usize> = neighbours.map(|other| resources[other]).collect();
        shares(resources[k], neighbours.len() as u32, neighbours.as_ptr());
    });
    Some(Laid { peak, mapping, making })
}

extern "system" fn laid_out(pool: u32, entries: *mut Entry, count: usize) -> u64 {
    let base = TITLE.load(Ordering::Acquire);
    let began = Instant::now();
    let ours = (OURS.load(Ordering::Relaxed) && count != 0)
        .then(|| unsafe { lay_out(base, pool, std::slice::from_raw_parts_mut(entries, count)) })
        .flatten();
    let peak = ours.as_ref().map(|laid| laid.peak).unwrap_or_else(|| {
        let title: LaysOut = unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
        title(pool, entries, count)
    });
    let ms = |time: Duration| time.as_secs_f32() * 1000.0;
    let took = ms(began.elapsed());
    let mib = unsafe { global::<*const u64>(base + SIZES).add(pool as usize).read() } >> 20;
    match ours {
        Some(laid) => tracing::info!(
            "render targets: {count} of the title's pool {pool}, {mib} MiB on {} MiB of its memory, laid out in {took:.1} ms: \
             {:.1} to map each in one call, {:.1} to make them ({SWITCH}=0: the title maps them 64 KB at a time)",
            peak >> 20,
            ms(laid.mapping),
            ms(laid.making)
        ),
        None => tracing::info!(
            "render targets: {count} of the title's pool {pool}, {mib} MiB on {} MiB of its memory, laid out by the title in \
             {took:.1} ms, 64 KB at a time",
            peak >> 20
        ),
    }
    peak
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "the title maps its render targets 64 KB at a time";
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::debug!("render targets: their layout is not known in this build; {WITHOUT}");
        return;
    }
    if let Err(e) = unsafe { title_has(base, &KNOWN) } {
        tracing::warn!("render targets: {e}; {WITHOUT}");
        return;
    }
    let quick = coroq_hle::dlss::quick_reset();
    OURS.store(super::pool_walk::switch_on(std::env::var(SWITCH).ok().as_deref(), quick), Ordering::Relaxed);
    TITLE.store(base, Ordering::Release);
    let hook = laid_out as *const () as usize;
    match unsafe { coroq_loader::detour(base + LAYS_OUT, &LAYS_OUT_ENTRY, &[], hook, &ORIGINAL) } {
        Ok(()) if OURS.load(Ordering::Relaxed) => {
            tracing::info!("render targets: each of the title's is mapped in one call ({SWITCH}=0: as before, 64 KB at a time)");
        }
        Ok(()) => tracing::info!("render targets: {WITHOUT} ({SWITCH})"),
        Err(e) => tracing::warn!("render targets: {e}; {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::super::title_image;
    use super::*;

    const ALLOCATES: usize = 0x4F9_7130;
    const GIVES_BACK: usize = 0x4D9_C130;
    const ALLOCATES_LIST: usize = 0x4D9_C140;
    const MEASURES_ONE: usize = 0x51F_BD80;
    const COPIES: usize = 0x5F4_0560;
    const FILLS: usize = 0x5F4_0580;
    const CODE: [(usize, usize); 6] =
        [(LAYS_OUT, 0x511), (MEASURES, 0x1B0), (MAPS_ONE, 0x23), (SHARES, 0xE8), (0x146_F320, 0x12), (0x564_7140, 0x4E)];
    const DATA: std::ops::Range<usize> = 0x75E_A000..0x760_2000;
    const FIRST_PAGE: usize = 0x10_0000;
    const RESERVED: usize = 0x30_0000_0000;
    const TEXTURE: u16 = 0x980;
    const LISTS: usize = 0x30;
    const SIZE: usize = 0x38;

    #[derive(Clone, Debug, PartialEq)]
    enum Done {
        Reserved(u64),
        Mapped(usize, usize),
        Made(usize, [usize; 4], u32, u8),
    }

    thread_local! {
        static DONE: RefCell<Vec<Done>> = const { RefCell::new(Vec::new()) };
        static REFUSED: Cell<bool> = const { Cell::new(false) };
    }

    fn done(what: Done) {
        DONE.with_borrow_mut(|all| all.push(what));
    }

    extern "system" fn allocates(bytes: usize) -> usize {
        Vec::leak(vec![0u128; bytes.div_ceil(16).max(1)]).as_ptr() as usize
    }

    extern "system" fn allocates_list(_: usize, bytes: usize) -> usize {
        allocates(bytes)
    }

    extern "system" fn measures_one(size: *const u32, _: u32, bytes: *mut u32, align: *mut u32) {
        unsafe {
            bytes.write(size.read());
            align.write(0x1000);
        }
    }

    extern "system" fn reserves(bytes: u64) -> usize {
        done(Done::Reserved(bytes));
        RESERVED
    }

    extern "system" fn maps(at: usize, count: usize, pages: *const usize) -> usize {
        if count > 1 && REFUSED.get() {
            return 0;
        }
        for k in 0..count {
            done(Done::Mapped(at + k * PAGE as usize, unsafe { pages.add(k).read() }));
        }
        at
    }

    extern "system" fn makes(resource: usize, memory: *const Memory) {
        let memory = unsafe { &*memory };
        let [contents, length] = memory.contents;
        done(Done::Made(resource, [contents, length, memory.at, memory.bytes], memory.other, memory.flag));
    }

    extern "system" fn copies(to: *mut u8, from: *const u8, len: usize) -> *mut u8 {
        unsafe { std::ptr::copy(from, to, len) };
        to
    }

    extern "system" fn fills(to: *mut u8, value: u32, len: usize) -> *mut u8 {
        unsafe { std::ptr::write_bytes(to, value as u8, len) };
        to
    }

    fn jump(at: usize, to: usize) {
        let mut code = [0x48, 0xB8, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xE0];
        code[2..10].copy_from_slice(&to.to_le_bytes());
        title_image::write(at, &code);
    }

    fn write<T>(at: usize, value: T) {
        unsafe { (at as *mut T).write(value) };
    }

    fn a_title() -> Option<usize> {
        let image = title_image::record(title_image::BUILD)?;
        for (rva, bytes) in KNOWN.into_iter().chain([(LAYS_OUT, &LAYS_OUT_ENTRY[..])]) {
            title_image::assert_holds(rva, bytes);
        }
        let stood_in: [(usize, usize); 9] = [
            (ALLOCATES, allocates as *const () as usize),
            (GIVES_BACK, 0),
            (ALLOCATES_LIST, allocates_list as *const () as usize),
            (MEASURES_ONE, measures_one as *const () as usize),
            (RESERVES, reserves as *const () as usize),
            (MAPS, maps as *const () as usize),
            (MAKES, makes as *const () as usize),
            (COPIES, copies as *const () as usize),
            (FILLS, fills as *const () as usize),
        ];
        let page = |rva: usize| rva & !0xFFF..(rva & !0xFFF) + 0x1000;
        let code = CODE.iter().flat_map(|&(rva, len)| [page(rva), page(rva + len - 1)]);
        let pages: Vec<_> = code.chain(stood_in.iter().map(|&(rva, _)| page(rva))).chain([DATA]).collect();
        let base = title_image::with_pages(DATA.end, &pages);
        for (rva, len) in CODE {
            title_image::write(base + rva, image.at(rva, len)?);
        }
        for (rva, to) in stood_in {
            match to {
                0 => title_image::write(base + rva, &[0xC3]),
                to => jump(base + rva, to),
            }
        }
        write(base + POOL_PAGES, 0x2_000usize);
        write(base + PLACES, allocates(0x40));
        write(base + SIZES, allocates(0x40));
        let table = unsafe { page_table(base) } as usize;
        for k in 0..0x2_000 {
            write(table + 8 * k, FIRST_PAGE + 16 * k);
        }
        Some(base)
    }

    fn below(state: &mut u64, n: u64) -> u64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state % n
    }

    #[derive(Debug, PartialEq)]
    struct Outcome {
        peak: u64,
        pool: [usize; 2],
        entries: Vec<(u32, usize)>,
        neighbours: Vec<Vec<usize>>,
        done: Vec<Done>,
    }

    fn some_targets(mut state: u64) -> Vec<Entry> {
        (0..1 + below(&mut state, 150))
            .map(|_| {
                let resource = allocates(0x80);
                let own_memory = if below(&mut state, 12) == 0 { u16::from(HAS_ITS_OWN_MEMORY) } else { 0 };
                write(resource + FLAGS, TEXTURE | own_memory);
                let pages = below(&mut state, 40) * below(&mut state, 3);
                write(resource + SIZE, (pages * PAGE + below(&mut state, 2) * 0x1234) as u32);
                if below(&mut state, 5) == 0 {
                    let node = allocates(0x20);
                    write(node, 1usize);
                    write(resource + LISTS, node);
                }
                let first = below(&mut state, 40) as u32;
                let last = first + below(&mut state, 12) as u32;
                let holder = Box::leak(Box::new(Holder { resource, other: 0, first, last }));
                Entry { holder, bytes: 0, at: 0 }
            })
            .collect()
    }

    fn outcome(base: usize, seed: u64, lays_out: impl FnOnce(u32, &mut [Entry]) -> u64) -> Outcome {
        const POOL: u32 = 1;
        let mut entries = some_targets(seed);
        let resources: Vec<usize> = entries.iter().map(|entry| unsafe { &*entry.holder }.resource).collect();
        DONE.take();
        let peak = lays_out(POOL, &mut entries);
        let which = |resource: usize| resources.iter().position(|&r| r == resource).expect("one of ours");
        let neighbours = |&resource: &usize| {
            let node: usize = unsafe { global(resource + LISTS) };
            assert_eq!(unsafe { global::<usize>(node) } & 7, 2);
            let count: u32 = unsafe { global(node + 0x14) };
            (0..count as usize).map(|k| which(unsafe { global(node + 0x18 + 8 * k) })).collect()
        };
        let made = |done: Done| match done {
            Done::Made(resource, memory, other, flag) => Done::Made(which(resource), memory, other, flag),
            done => done,
        };
        Outcome {
            peak,
            pool: [PLACES, SIZES].map(|rva| unsafe { global::<*const usize>(base + rva).add(POOL as usize).read() }),
            entries: entries.iter().map(|entry| (entry.bytes, entry.at)).collect(),
            neighbours: resources.iter().map(neighbours).collect(),
            done: DONE.take().into_iter().map(made).collect(),
        }
    }

    #[test]
    fn the_title_s_targets_get_from_us_exactly_what_its_own_code_gives_them() {
        let Some(base) = a_title() else { return };
        let title: LaysOut = unsafe { std::mem::transmute(base + LAYS_OUT) };
        let (mut shared, mut mapped) = (0, 0);
        for seed in 1..200 {
            let own = outcome(base, seed, |pool, entries| title(pool, entries.as_mut_ptr(), entries.len()));
            let ours = |refused: bool| {
                REFUSED.set(refused);
                let ours = outcome(base, seed, |pool, entries| unsafe { lay_out(base, pool, entries) }.expect("room").peak);
                REFUSED.set(false);
                ours
            };
            assert_eq!(ours(false), own, "{seed}");
            assert_eq!(ours(true), own, "{seed}, a page at a time once the whole is refused");
            shared += own.neighbours.iter().map(Vec::len).sum::<usize>();
            mapped += own.done.iter().filter(|done| matches!(done, Done::Mapped(..))).count();
        }
        assert!(shared > 10_000 && mapped > 100_000, "{shared} {mapped}");
    }

    #[test]
    fn a_pool_too_small_is_left_to_the_title() {
        let Some(base) = a_title() else { return };
        let mut entries = some_targets(7);
        for (pages, laid) in [(1usize, false), (0x2_000, true)] {
            write(base + POOL_PAGES, pages);
            DONE.take();
            assert_eq!(unsafe { lay_out(base, 0, &mut entries) }.is_some(), laid);
            assert_eq!(DONE.take().is_empty(), !laid);
        }
    }
}
