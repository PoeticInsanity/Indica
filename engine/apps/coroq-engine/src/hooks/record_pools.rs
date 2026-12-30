use std::cell::UnsafeCell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use coroq_game::hooks::{GuestFunction, RecordFull, RecordPools};

use super::frame_pages::more::{self, More};

const R3_EXTRA_BYTES: u64 = 4 * 1024 * 1024;
const R4_EXTRA_BYTES: u64 = 4 * 1024 * 1024;
const SLAB_HEADROOM_BYTES: u64 = 1024 * 1024;

const RECORD48_STRIDE: u64 = 48;
const RECORD32_STRIDE: u64 = 32;

const MIN_RECORD_COUNT: u32 = 20_000;
const DEFAULT_RECORD_COUNT: u32 = 40_000;
const MAX_RECORD_COUNT: u32 = 40_000;
const TREES_RECORD_COUNT: u32 = 65_535;

const LARGER_IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const BLOCK_SIZES_READ: (usize, [u8; 8]) = (0x5C5_FF68, [0xC5, 0xF9, 0xD4, 0x05, 0xA8, 0x39, 0xCE, 0x04]);
const COUNT_READ: (usize, [u8; 14]) =
    (0xCC_83E7, [0x48, 0x8B, 0x44, 0x24, 0x58, 0x8B, 0x40, 0x18, 0xC1, 0xE0, 0x04, 0x8D, 0x1C, 0x40]);
const BLOCK_A_TEST: (usize, [u8; 10]) = (0xCC_84F6, [0x48, 0x3B, 0x0D, 0x1B, 0x66, 0xAE, 0x06, 0x76, 0x01, 0xCC]);
const POOL_LIMIT: (usize, [u8; 8]) = (0xCC_133D, [0x81, 0xFF, 0xFF, 0xFF, 0x5F, 0x00, 0x77, 0x40]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PoolConfig {
    Default,
    Explicit(u32),
}

struct At {
    rp: RecordPools,
    base: usize,
    cfg: PoolConfig,
    larger: bool,
    pages: Option<More>,
}

static AT: OnceLock<At> = OnceLock::new();
static SLABS_GROWN: AtomicBool = AtomicBool::new(false);
static LOGGED_RECORD32: AtomicBool = AtomicBool::new(false);
static RECORD48_COUNT: AtomicU32 = AtomicU32::new(0);

static ORIG_GPU_SLABS_INIT: AtomicUsize = AtomicUsize::new(0);
static ORIG_FRAMEHEAP_LAYOUT_INIT: AtomicUsize = AtomicUsize::new(0);
static ORIG_GPUPOOL_COUNT_LOOKUP: AtomicUsize = AtomicUsize::new(0);

#[repr(align(64))]
struct Scratch {
    cell: UnsafeCell<[u8; 64]>,
}

thread_local! {
    static SCRATCH: Scratch = const { Scratch { cell: UnsafeCell::new([0; 64]) } };
}

static REFUSED: AtomicU64 = AtomicU64::new(0);

extern "system" fn record_full() -> *mut u8 {
    let n = REFUSED.fetch_add(1, Ordering::Relaxed) + 1;
    if n.is_power_of_two() {
        tracing::warn!(count = n, "poolfix: 48-byte record pool full; affected draws may temporarily lack textures");
    }
    SCRATCH.with(|scratch| scratch.cell.get().cast())
}

fn taken_stub(full: usize, none: usize) -> Vec<u8> {
    let mut stub = vec![0x48, 0x85, 0xFF, 0x75, 0];
    stub.extend([0x48, 0x83, 0xEC, 0x28, 0x48, 0xB8]);
    stub.extend((full as u64).to_le_bytes());
    stub.extend([0xFF, 0xD0, 0x48, 0x83, 0xC4, 0x28, 0x48, 0x89, 0xC7, 0x48, 0xB9]);
    stub.extend((none as u64).to_le_bytes());
    stub.extend([0x8B, 0x01]);
    stub[4] = (stub.len() - 5) as u8;
    stub.extend([0x89, 0x06, 0x48, 0x89, 0xF8, 0xC3]);
    stub
}

fn guard_full(full: &RecordFull, base: usize) {
    let stub = taken_stub(record_full as *const () as usize, base + full.none);
    match unsafe { coroq_loader::call_stub(base + full.taken.rva, full.taken.entry, &stub) } {
        Ok(()) => tracing::info!(
            "poolfix: a full 48-byte record pool hands out the empty record and per-thread scratch instead of faulting at title+{:#x} (COROQ_RECORD_POOL)",
            full.taken.rva + 0xD
        ),
        Err(e) => tracing::warn!("poolfix: the 48-byte record pool's end not caught at title+{:#x} ({e})", full.taken.rva),
    }
}

fn at() -> &'static At {
    AT.get().expect("poolfix hooks installed before title runs")
}

fn parse_config(value: Option<&str>) -> Result<Option<PoolConfig>, String> {
    let Some(raw) = value else {
        return Ok(Some(PoolConfig::Default));
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Some(PoolConfig::Default));
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "0" | "off" | "false" | "no" => Ok(None),
        "1" | "on" | "true" | "auto" | "yes" => Ok(Some(PoolConfig::Default)),
        _ => match trimmed.parse::<u32>() {
            Ok(0) => Ok(None),
            Ok(n) => Ok(Some(PoolConfig::Explicit(n.clamp(MIN_RECORD_COUNT, MAX_RECORD_COUNT)))),
            Err(_) => Err(format!("invalid COROQ_RECORD_POOL={raw:?}")),
        },
    }
}

fn bounded_target(stock: u32, desired: u32, stride: u64, extra_slab_bytes: u64, most: u32) -> u32 {
    if stock == 0 {
        return 0;
    }
    let usable = extra_slab_bytes.saturating_sub(SLAB_HEADROOM_BYTES);
    let max_delta = (usable / stride).min(u64::from(u32::MAX)) as u32;
    let budget_cap = stock.saturating_add(max_delta).min(most);
    desired.min(budget_cap).max(stock)
}

fn record48_target_count(stock: u32, cfg: PoolConfig, trees: bool) -> u32 {
    let (desired, most) = match cfg {
        PoolConfig::Default if trees => (TREES_RECORD_COUNT, TREES_RECORD_COUNT),
        PoolConfig::Default => (DEFAULT_RECORD_COUNT, MAX_RECORD_COUNT),
        PoolConfig::Explicit(n) => (n, MAX_RECORD_COUNT),
    };
    bounded_target(stock, desired, RECORD48_STRIDE, R3_EXTRA_BYTES, most)
}

fn record32_target_count(stock: u32, cfg: PoolConfig) -> u32 {
    let desired = match cfg {
        PoolConfig::Default => DEFAULT_RECORD_COUNT.max(stock.saturating_mul(2)),
        PoolConfig::Explicit(n) => n,
    };
    bounded_target(stock, desired, RECORD32_STRIDE, R4_EXTRA_BYTES, MAX_RECORD_COUNT)
}

pub(crate) fn record48_count() -> u32 {
    RECORD48_COUNT.load(Ordering::Acquire)
}

fn trees_asked() -> bool {
    coroq_hle::settings::trees::distance() > coroq_hle::settings::trees::DISTANCES[0]
}

fn larger_code_known(blake3_hex: &str, base: usize) -> bool {
    let same = |rva: usize, bytes: &[u8]| unsafe { core::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) == bytes };
    blake3_hex.eq_ignore_ascii_case(LARGER_IMAGE)
        && same(BLOCK_SIZES_READ.0, &BLOCK_SIZES_READ.1)
        && same(COUNT_READ.0, &COUNT_READ.1)
        && same(BLOCK_A_TEST.0, &BLOCK_A_TEST.1)
        && same(POOL_LIMIT.0, &POOL_LIMIT.1)
}

extern "system" fn hook_gpu_slabs_init() -> u64 {
    let t = at();
    let turns = |pages, stock| unsafe { more::takes_turns(t.base, pages, stock) };
    unsafe { more::made((t.base + t.rp.page_count) as *mut u32, t.pages, || slabs_made(t), turns) }
}

fn slabs_made(t: &At) -> u64 {
    let orig: extern "system" fn() -> u64 =
        unsafe { std::mem::transmute(ORIG_GPU_SLABS_INIT.load(Ordering::Acquire)) };
    let r3_ptr = (t.base + t.rp.r3_slab_size) as *mut u64;
    let r4_ptr = (t.base + t.rp.r4_slab_size) as *mut u64;

    let (old_r3, old_r4) = unsafe { (r3_ptr.read_unaligned(), r4_ptr.read_unaligned()) };
    if old_r3 == 0 || old_r4 == 0 {
        return orig();
    }

    let new_r3 = old_r3.saturating_add(R3_EXTRA_BYTES);
    let new_r4 = old_r4.saturating_add(R4_EXTRA_BYTES);
    unsafe {
        r3_ptr.write_unaligned(new_r3);
        r4_ptr.write_unaligned(new_r4);
    }

    let ret = orig();
    if (ret as u8) != 0 {
        SLABS_GROWN.store(true, Ordering::Release);
        tracing::info!(
            "poolfix: grew GPU slabs R3 {} -> {} MiB, R4 {} -> {} MiB",
            old_r3 >> 20,
            new_r3 >> 20,
            old_r4 >> 20,
            new_r4 >> 20
        );
        return ret;
    }

    SLABS_GROWN.store(false, Ordering::Release);
    unsafe {
        r3_ptr.write_unaligned(old_r3);
        r4_ptr.write_unaligned(old_r4);
    }
    tracing::warn!("poolfix: expanded R3/R4 slab allocation failed; retrying with stock slab sizes");
    orig()
}

extern "system" fn hook_frameheap_layout_init(cfg_ptr: usize, r4_bytes: usize, param_3: i32) {
    let orig: extern "system" fn(usize, usize, i32) =
        unsafe { std::mem::transmute(ORIG_FRAMEHEAP_LAYOUT_INIT.load(Ordering::Acquire)) };
    grow_record48(cfg_ptr);
    orig(cfg_ptr, r4_bytes, param_3);
}

pub(crate) fn grow_record48(cfg_ptr: usize) {
    let Some(t) = AT.get() else {
        return;
    };
    if SLABS_GROWN.load(Ordering::Acquire) && cfg_ptr != 0 {
        let count_ptr = (cfg_ptr + t.rp.record48_count_offset) as *mut u32;
        let old_n = unsafe { count_ptr.read_unaligned() };
        let trees = t.larger && trees_asked();
        let new_n = record48_target_count(old_n, t.cfg, trees);
        if new_n > old_n {
            unsafe { count_ptr.write_unaligned(new_n) };
            let extra_kib = (u64::from(new_n - old_n) * RECORD48_STRIDE) >> 10;
            tracing::info!(
                trees,
                "poolfix: 48-byte render record pool {old_n} -> {new_n} (+{extra_kib} KiB in R3)"
            );
        }
        RECORD48_COUNT.store(new_n.max(old_n), Ordering::Release);
    }
    if cfg_ptr != 0 {
        super::small_constants::grow(t.base, cfg_ptr);
    }
}

extern "system" fn hook_gpupool_count_lookup(pool_idx: u32) -> u32 {
    let t = at();
    let orig: extern "system" fn(u32) -> u32 =
        unsafe { std::mem::transmute(ORIG_GPUPOOL_COUNT_LOOKUP.load(Ordering::Acquire)) };
    let stock = orig(pool_idx);

    if pool_idx == t.rp.record32_pool_index && SLABS_GROWN.load(Ordering::Acquire) {
        let grown = record32_target_count(stock, t.cfg);
        if grown > stock && !LOGGED_RECORD32.swap(true, Ordering::AcqRel) {
            let extra_kib = (u64::from(grown - stock) * RECORD32_STRIDE) >> 10;
            tracing::info!(
                "poolfix: 32-byte GPU record pool[{pool_idx}] {stock} -> {grown} (+{extra_kib} KiB in R4)"
            );
        }
        return grown;
    }

    stock
}

fn install_all_atomic<FDetour, FRestore>(
    base: usize,
    detours: &[(&str, GuestFunction, usize, &AtomicUsize)],
    mut apply_detour: FDetour,
    mut restore_bytes: FRestore,
) -> Result<usize, String>
where
    FDetour: FnMut(usize, &[u8], &[usize], usize, &AtomicUsize) -> Result<(), String>,
    FRestore: FnMut(usize, &[u8]),
{
    let mut placed: Vec<(usize, &'static [u8], &AtomicUsize)> = Vec::with_capacity(detours.len());
    for &(name, f, hook, original) in detours {
        if let Err(e) = apply_detour(base + f.rva, f.entry, f.rip_relative, hook, original) {
            for (addr, orig_bytes, orig_tramp) in placed.into_iter().rev() {
                restore_bytes(addr, orig_bytes);
                orig_tramp.store(0, Ordering::Release);
            }
            return Err(format!("{name} at title+{:#x} not detoured: {e}; rolled back all poolfix hooks", f.rva));
        }
        placed.push((base + f.rva, f.entry, original));
    }
    Ok(placed.len())
}

unsafe fn restore_code_bytes(target: usize, orig: &[u8]) {
    let mut current = vec![0u8; orig.len()];
    unsafe { core::ptr::copy_nonoverlapping(target as *const u8, current.as_mut_ptr(), orig.len()) };
    if current != orig {
        if let Err(e) = unsafe { coroq_loader::patch(target, &current, orig) } {
            tracing::error!("poolfix: rollback at {target:#x} failed: {e}");
        }
    }
}

pub fn install(blake3_hex: &str, base: usize) {
    let raw = std::env::var("COROQ_RECORD_POOL").ok();
    let cfg = match parse_config(raw.as_deref()) {
        Ok(Some(c)) => c,
        Ok(None) => {
            tracing::info!("poolfix: disabled (COROQ_RECORD_POOL=0/off)");
            return;
        }
        Err(why) => {
            tracing::warn!("poolfix: {why}; using default expansion");
            PoolConfig::Default
        }
    };

    let hooks = coroq_game::hooks::find_build_hooks(blake3_hex);
    if let Some(full) = hooks.and_then(|h| h.record_full) {
        guard_full(&full, base);
    }

    let Some(rp) = hooks.and_then(|h| h.record_pools) else {
        tracing::debug!("poolfix: no hook table for this build");
        return;
    };

    let shared = super::rings_detoured();
    let expected: [(&str, usize, &[u8]); 3] = [
        ("gpu_slabs_init", rp.gpu_slabs_init.rva, rp.gpu_slabs_init.entry),
        ("frameheap_layout_init", rp.frameheap_layout_init.rva, rp.frameheap_layout_init.entry),
        ("gpupool_count_lookup", rp.gpupool_count_lookup.rva, rp.gpupool_count_lookup.entry),
    ];
    for (name, rva, want) in expected {
        if shared && rva == rp.frameheap_layout_init.rva {
            continue;
        }
        let got = unsafe { core::slice::from_raw_parts((base + rva) as *const u8, want.len()) };
        if got != want {
            tracing::warn!("poolfix: title+{rva:#x} ({name}) bytes do not match this build; left out");
            return;
        }
    }

    let mut detours: Vec<(&str, GuestFunction, usize, &AtomicUsize)> = vec![
        (
            "gpu_slabs_init",
            rp.gpu_slabs_init,
            hook_gpu_slabs_init as *const () as usize,
            &ORIG_GPU_SLABS_INIT,
        ),
        (
            "gpupool_count_lookup",
            rp.gpupool_count_lookup,
            hook_gpupool_count_lookup as *const () as usize,
            &ORIG_GPUPOOL_COUNT_LOOKUP,
        ),
    ];
    if !shared {
        detours.insert(
            1,
            (
                "frameheap_layout_init",
                rp.frameheap_layout_init,
                hook_frameheap_layout_init as *const () as usize,
                &ORIG_FRAMEHEAP_LAYOUT_INIT,
            ),
        );
    }

    match install_all_atomic(
        base,
        &detours,
        |addr, entry, rip_rel, hook, orig| {
            unsafe { coroq_loader::detour(addr, entry, rip_rel, hook, orig) }.map_err(|e| e.to_string())
        },
        |addr, orig| unsafe { restore_code_bytes(addr, orig) },
    ) {
        Ok(placed) => {
            let larger = super::release_lists::install(blake3_hex, base) && larger_code_known(blake3_hex, base);
            if trees_asked() && !larger {
                tracing::warn!(
                    "poolfix: the frame heaps' layout or the title's release lists are not known to hold more than \
                     {MAX_RECORD_COUNT} records: the tree batches keep a smaller pool"
                );
            }
            let _ = AT.set(At { rp, base, cfg, larger, pages: more::wanted(base) });
            tracing::info!(
                "poolfix: record48 + 32-byte GPU pool expansion installed ({placed}/{} hooks{})",
                detours.len(),
                if shared { ", the slicing step through the descriptor rings detour" } else { "" }
            );
        }
        Err(why) => {
            tracing::warn!("poolfix: {why}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::release_lists;
    use super::*;

    #[test]
    fn env_config_parses_default_disable_and_clamped_explicit() {
        assert_eq!(parse_config(None), Ok(Some(PoolConfig::Default)));
        assert_eq!(parse_config(Some("")), Ok(Some(PoolConfig::Default)));
        assert_eq!(parse_config(Some("1")), Ok(Some(PoolConfig::Default)));
        assert_eq!(parse_config(Some("auto")), Ok(Some(PoolConfig::Default)));
        assert_eq!(parse_config(Some("0")), Ok(None));
        assert_eq!(parse_config(Some("off")), Ok(None));
        assert_eq!(parse_config(Some("FALSE")), Ok(None));
        assert_eq!(parse_config(Some("32000")), Ok(Some(PoolConfig::Explicit(32_000))));
        assert_eq!(parse_config(Some("50000")), Ok(Some(PoolConfig::Explicit(40_000))));
        assert_eq!(parse_config(Some("500")), Ok(Some(PoolConfig::Explicit(MIN_RECORD_COUNT))));
        assert_eq!(parse_config(Some("999999")), Ok(Some(PoolConfig::Explicit(MAX_RECORD_COUNT))));
        assert!(parse_config(Some("bogus")).is_err());
    }

    #[test]
    fn targets_respect_u16_sentinel_and_slab_budgets() {
        assert!(MAX_RECORD_COUNT < u32::from(u16::MAX));
        assert!(MAX_RECORD_COUNT < 0x1_FFFF);
        assert!(u64::from(MAX_RECORD_COUNT) * RECORD48_STRIDE < 0x60_0000);

        assert_eq!(record48_target_count(0, PoolConfig::Default, false), 0);
        assert_eq!(record32_target_count(0, PoolConfig::Default), 0);

        assert_eq!(MAX_RECORD_COUNT as usize, release_lists::BUILT);
        assert_eq!(record48_target_count(20_000, PoolConfig::Default, false), 40_000);
        assert_eq!(record32_target_count(20_000, PoolConfig::Default), 40_000);
        assert_eq!(record32_target_count(40_000, PoolConfig::Default), 40_000);
        assert_eq!(record48_target_count(50_000, PoolConfig::Default, false), 50_000);
        let r48 = record48_target_count(20_000, PoolConfig::Explicit(60_000), true);
        assert_eq!(r48, 40_000);
        assert!(u64::from(r48 - 20_000) * RECORD48_STRIDE <= R3_EXTRA_BYTES - SLAB_HEADROOM_BYTES);
        let r32 = record32_target_count(16_384, PoolConfig::Explicit(65_000));
        assert_eq!(r32, 40_000);
        assert!(u64::from(r32 - 16_384) * RECORD32_STRIDE <= R4_EXTRA_BYTES - SLAB_HEADROOM_BYTES);
    }

    const RECORD48_BYTES_MOST: u64 = 0x5F_FFFF;
    const RECORD_INDEX_MOST: u32 = 0x1_FFFF;

    #[test]
    fn the_trees_pool_stays_within_the_titles_limits() {
        assert!(TREES_RECORD_COUNT <= 0xFFFF);
        assert!(TREES_RECORD_COUNT < RECORD_INDEX_MOST);
        assert!(u64::from(TREES_RECORD_COUNT) * RECORD48_STRIDE <= RECORD48_BYTES_MOST);
        assert!(TREES_RECORD_COUNT as usize <= release_lists::ROOM);
        let r48 = record48_target_count(20_000, PoolConfig::Default, true);
        assert_eq!(r48, TREES_RECORD_COUNT);
        assert!(u64::from(r48 - 20_000) * RECORD48_STRIDE <= R3_EXTRA_BYTES - SLAB_HEADROOM_BYTES);
        assert_eq!(record48_target_count(20_000, PoolConfig::Explicit(30_000), true), 30_000);
    }

    #[test]
    fn the_larger_pool_reads_where_the_title_does() {
        let at = |(rva, bytes): (usize, &[u8]), disp_at: usize| {
            let disp = i32::from_le_bytes(bytes[disp_at..disp_at + 4].try_into().unwrap());
            (rva + disp_at + 4) as i64 + disp as i64
        };
        let rp = coroq_game::hooks::find_build_hooks(LARGER_IMAGE)
            .and_then(|h| h.record_pools)
            .expect("record_pools table");
        assert_eq!(at((BLOCK_SIZES_READ.0, &BLOCK_SIZES_READ.1), 4), rp.r3_slab_size as i64);
        assert_eq!(at((more::COUNT_READ.0, &more::COUNT_READ.1), 2), rp.page_count as i64);
        assert_eq!(COUNT_READ.1[7] as usize, rp.record48_count_offset);
        assert!(rp.frameheap_layout_init.rva < COUNT_READ.0 && COUNT_READ.0 < BLOCK_A_TEST.0);
    }

    fn in_file(image: &[u8], rva: usize, len: usize) -> Option<&[u8]> {
        let u16_at = |o: usize| image.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let u32_at = |o: usize| image.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let pe = u32_at(0x3C)? as usize;
        let sections = usize::from(u16_at(pe + 6)?);
        let optional = usize::from(u16_at(pe + 20)?);
        (0..sections).find_map(|k| {
            let at = pe + 24 + optional + 40 * k;
            let (size, va, raw) = (u32_at(at + 8)? as usize, u32_at(at + 12)? as usize, u32_at(at + 20)? as usize);
            if !(va..va + size).contains(&rva) {
                return None;
            }
            image.get(raw + rva - va..raw + rva - va + len)
        })
    }

    #[test]
    fn the_larger_pool_bytes_are_those_of_the_title_image_on_this_machine() {
        let Some(local) = std::env::var_os("LOCALAPPDATA") else { return };
        let Some(path) = coroq_base::names::cached_image(std::path::Path::new(&local), "series-x", &LARGER_IMAGE[..16]) else { return };
        let Ok(image) = std::fs::read(&path) else { return };
        for (rva, bytes) in [
            (more::COUNT_READ.0, &more::COUNT_READ.1[..]),
            (more::ENOUGH_READ.0, &more::ENOUGH_READ.1[..]),
            (BLOCK_SIZES_READ.0, &BLOCK_SIZES_READ.1[..]),
            (COUNT_READ.0, &COUNT_READ.1[..]),
            (BLOCK_A_TEST.0, &BLOCK_A_TEST.1[..]),
            (POOL_LIMIT.0, &POOL_LIMIT.1[..]),
        ] {
            assert_eq!(in_file(&image, rva, bytes.len()), Some(bytes), "title+{rva:#x}");
        }
    }

    static NONE: u32 = 77;
    type Allocator = extern "system" fn(&mut u32, *mut u8, u32) -> *mut u8;

    fn full_table() -> RecordFull {
        coroq_game::hooks::find_build_hooks(LARGER_IMAGE).and_then(|h| h.record_full).expect("record_full table")
    }

    fn with_stub(test: impl FnOnce(Allocator)) {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree,
        };
        let stub = taken_stub(record_full as *const () as usize, &raw const NONE as usize);
        assert_eq!(full_table().taken.entry, &stub[stub.len() - 6..stub.len() - 1]);
        let mut code = vec![0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0x48, 0x89, 0xD7, 0x44, 0x89, 0xC0];
        code.extend([0xE8, 7, 0, 0, 0, 0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E, 0xC3]);
        code.extend(&stub);
        unsafe {
            let page = VirtualAlloc(std::ptr::null(), 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) as *mut u8;
            assert!(!page.is_null());
            std::ptr::copy_nonoverlapping(code.as_ptr(), page, code.len());
            test(std::mem::transmute::<*mut u8, Allocator>(page));
            assert_ne!(VirtualFree(page.cast(), 0, MEM_RELEASE), 0);
        }
    }

    #[test]
    fn a_full_record_pool_gives_the_empty_record_and_scratch_of_ours() {
        with_stub(|run| {
            let mut index = 0;
            let mut record = [0u8; 48];
            assert_eq!(run(&mut index, record.as_mut_ptr(), 5), record.as_mut_ptr());
            assert_eq!(index, 5);
            let fallback = run(&mut index, std::ptr::null_mut(), 0xDEAD);
            assert_eq!(fallback, SCRATCH.with(|scratch| scratch.cell.get().cast()));
            assert_eq!(index, NONE);
        });
    }

    #[test]
    fn concurrent_full_record_pool_writes_have_distinct_scratch() {
        const WORKERS: usize = 8;
        assert!(RECORD48_STRIDE as usize <= size_of::<Scratch>());
        assert_eq!(size_of::<Scratch>(), 64);
        let ready = std::sync::Barrier::new(WORKERS);
        with_stub(|run| {
            std::thread::scope(|scope| {
                let mut workers = Vec::new();
                for pattern in 1..=WORKERS as u8 {
                    let ready = &ready;
                    workers.push(scope.spawn(move || {
                        let mut index = 0;
                        let ptr = run(&mut index, std::ptr::null_mut(), 0xDEAD);
                        ready.wait();
                        assert_eq!(index, NONE);
                        assert_eq!(ptr, SCRATCH.with(|scratch| scratch.cell.get().cast()));
                        assert_eq!(ptr.addr() % 64, 0);
                        unsafe {
                            ptr.write_bytes(pattern, RECORD48_STRIDE as usize);
                            assert_eq!(ptr.cast::<[u8; 48]>().read(), [pattern; 48]);
                        }
                        ptr.addr()
                    }));
                }
                let addresses: std::collections::HashSet<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
                assert_eq!(addresses.len(), WORKERS);
            })
        });
    }

    #[test]
    fn partial_detour_failure_rolls_back_all_three_sites() {
        let rp = coroq_game::hooks::find_build_hooks("b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93")
            .and_then(|h| h.record_pools)
            .expect("1.0.2.1 record_pools table");
        let origs: [AtomicUsize; 3] = std::array::from_fn(|_| AtomicUsize::new(0));
        let detours = [
            ("gpu_slabs_init", rp.gpu_slabs_init, 1, &origs[0]),
            ("frameheap_layout_init", rp.frameheap_layout_init, 2, &origs[1]),
            ("gpupool_count_lookup", rp.gpupool_count_lookup, 3, &origs[2]),
        ];
        let patched: std::cell::RefCell<std::collections::BTreeMap<usize, Vec<u8>>> =
            std::cell::RefCell::new(std::collections::BTreeMap::new());
        let mut calls = 0usize;
        let res = install_all_atomic(
            0x2000_0000,
            &detours,
            |addr, entry, _rip, _hook, orig| {
                calls += 1;
                if calls == 3 {
                    return Err("injected failure on detour #3".to_owned());
                }
                patched.borrow_mut().insert(addr, vec![0xE9; entry.len()]);
                orig.store(0xBEEF_0000 + calls, Ordering::Release);
                Ok(())
            },
            |addr, orig_bytes| {
                patched.borrow_mut().insert(addr, orig_bytes.to_vec());
            },
        );
        assert!(res.is_err());
        assert!(AT.get().is_none());
        let patched = patched.borrow();
        assert_eq!(
            patched.get(&(0x2000_0000 + rp.gpu_slabs_init.rva)).map(Vec::as_slice),
            Some(rp.gpu_slabs_init.entry)
        );
        assert_eq!(
            patched.get(&(0x2000_0000 + rp.frameheap_layout_init.rva)).map(Vec::as_slice),
            Some(rp.frameheap_layout_init.entry)
        );
        for orig in &origs {
            assert_eq!(orig.load(Ordering::Acquire), 0);
        }
    }
}
