use std::cell::RefCell;
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use iced_x86::{Decoder, DecoderOptions, FlowControl};

mod clock;
mod context_clears;
mod job_packets;
mod native_jobs;
mod priority_scan;
mod read_first;
mod rt_collector;
mod sim_pieces;
#[cfg(test)]
mod test_image;

const TITLE_IMAGE_BLAKE3: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const PSO_LOOKUP_RVA: usize = 0x00b5_a5d0;
const PSO_LOOKUP_PROLOGUE: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];

const PSO_TEARDOWN_RVA: usize = 0x0248_2c70;
const PSO_TEARDOWN_PROLOGUE: [u8; 6] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53];

const PSO_TABLE_CAP_RVA: usize = 0x075d_5ad8;
const PSO_TABLE_PTR_RVA: usize = 0x075d_5ae0;
const BLEND_TBL_RVA: usize = 0x075a_7ee0;
const DS_TBL_RVA: usize = 0x075a_58d0;
const RS_TBL_RVA: usize = 0x075a_5080;
const DS_FALLBACK_RVA: usize = 0x09dd_6f40;

const BLEND_TBL_CAP: usize = 512;
const DS_TBL_CAP: usize = 270;
const RS_TBL_CAP: usize = 78;

const PSO_SETS: usize = 128;
const PSO_GEN_MASK: u64 = (1u64 << 40) - 1;

const TANF_IAT_RVA: usize = 0x0679_4710;

static TITLE_BASE: AtomicUsize = AtomicUsize::new(0);
static ORIG_PSO_LOOKUP: AtomicUsize = AtomicUsize::new(0);
static ORIG_PSO_TEARDOWN: AtomicUsize = AtomicUsize::new(0);
static ORIG_TANF: AtomicUsize = AtomicUsize::new(0);

static PSO_GEN: AtomicU64 = AtomicU64::new(1);
static TABLE_WAS_NONEMPTY: AtomicBool = AtomicBool::new(false);
static PSO_CACHE_VERIFY: AtomicBool = AtomicBool::new(false);
static PSO_PARITY_OK: AtomicU64 = AtomicU64::new(0);
static PSO_PARITY_MISMATCH: AtomicU64 = AtomicU64::new(0);

fn env_opt_in(name: &str) -> bool {
    matches!(
        std::env::var(name).ok().as_deref().map(str::trim),
        Some("1" | "true" | "TRUE" | "on" | "ON" | "yes" | "YES")
    )
}

fn parse_env_bool(name: &str) -> Option<bool> {
    let v = std::env::var(name).ok()?;
    match v.trim().to_ascii_lowercase().as_str() {
        "0" | "false" | "off" | "no" => Some(false),
        "1" | "true" | "on" | "yes" => Some(true),
        _ => None,
    }
}

fn env_default_on(name: &str) -> bool {
    parse_env_bool(name).unwrap_or(true)
}

fn check_title_code(base: usize, info: &coroq_image::Image, rva: usize, len: usize, blake3_hex: &str) -> Result<(), String> {
    const EXECUTE: u32 = 0x2000_0000;
    let end = rva + len;
    let mapped = end <= info.size_of_image as usize
        && info.sections.iter().any(|s| {
            let start = s.rva as usize;
            s.characteristics & EXECUTE != 0 && start <= rva && end - start <= s.virtual_size.min(s.file_size) as usize
        });
    if !mapped {
        return Err(format!("the image has no code at {rva:#x}"));
    }
    let code = unsafe { std::slice::from_raw_parts((base + rva) as *const u8, len) };
    if blake3::hash(code).to_hex().as_str() != blake3_hex {
        return Err(format!("the title's code at {rva:#x} differs"));
    }
    Ok(())
}

#[inline(always)]
fn bump_pso_gen(counter: &AtomicU64) -> u64 {
    loop {
        let cur = counter.load(Ordering::Acquire);
        let mut next = (cur.wrapping_add(1)) & PSO_GEN_MASK;
        if next == 0 {
            next = 1;
        }
        if counter
            .compare_exchange_weak(cur, next, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            return next;
        }
    }
}

#[inline(always)]
fn load_pso_gen(counter: &AtomicU64) -> u64 {
    let g = counter.load(Ordering::Acquire) & PSO_GEN_MASK;
    if g == 0 { 1 } else { g }
}

#[repr(C, align(64))]
#[derive(Clone, Copy, Default)]
struct PsoEntry {
    prog_hash: u64,
    blend_hash: u64,
    ds_hash: u64,
    rs_hash: u64,
    tail_hi: u64,
    tail_lo_gen: u64,
    pso: usize,
    _pad: usize,
}

const _: () = {
    assert!(std::mem::size_of::<PsoEntry>() == 64);
    assert!(std::mem::align_of::<PsoEntry>() == 64);
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct PsoKey {
    prog_hash: u64,
    blend_hash: u64,
    ds_hash: u64,
    rs_hash: u64,
    tail_hi: u64,
    tail_lo_gen: u64,
}

impl PsoKey {
    #[inline(always)]
    fn set_index(&self) -> usize {
        let mut h = self.prog_hash
            ^ self.blend_hash.wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ self.ds_hash.wrapping_mul(0xbf58_476d_1ce4_e5b9)
            ^ self.rs_hash.wrapping_mul(0x94d0_49bb_1331_11eb)
            ^ self.tail_hi.wrapping_mul(0x517c_c1b7_2722_0a95)
            ^ (self.tail_lo_gen & 0x00FF_FFFF).wrapping_mul(0x2545_f491_4f6c_dd1d);
        h ^= h >> 32;
        h ^= h >> 16;
        (h as usize) & (PSO_SETS - 1)
    }

    #[inline(always)]
    fn matches(&self, e: &PsoEntry) -> bool {
        e.tail_lo_gen == self.tail_lo_gen
            && e.prog_hash == self.prog_hash
            && e.blend_hash == self.blend_hash
            && e.ds_hash == self.ds_hash
            && e.rs_hash == self.rs_hash
            && e.tail_hi == self.tail_hi
    }
}

struct PsoCache {
    sets: [[PsoEntry; 2]; PSO_SETS],
    lru: [u8; PSO_SETS],
}

impl PsoCache {
    fn new() -> Self {
        Self {
            sets: [[PsoEntry::default(); 2]; PSO_SETS],
            lru: [0; PSO_SETS],
        }
    }

    #[inline(always)]
    fn lookup(&mut self, key: &PsoKey) -> usize {
        let set_idx = key.set_index();
        let set = &self.sets[set_idx];
        if key.matches(&set[0]) {
            self.lru[set_idx] = 1;
            return set[0].pso;
        }
        if key.matches(&set[1]) {
            self.lru[set_idx] = 0;
            return set[1].pso;
        }
        0
    }

    #[inline(always)]
    fn insert(&mut self, key: &PsoKey, pso: usize) {
        let set_idx = key.set_index();
        let way = if key.matches(&self.sets[set_idx][0]) {
            0
        } else if key.matches(&self.sets[set_idx][1]) {
            1
        } else {
            (self.lru[set_idx] & 1) as usize
        };
        self.sets[set_idx][way] = PsoEntry {
            prog_hash: key.prog_hash,
            blend_hash: key.blend_hash,
            ds_hash: key.ds_hash,
            rs_hash: key.rs_hash,
            tail_hi: key.tail_hi,
            tail_lo_gen: key.tail_lo_gen,
            pso,
            _pad: 0,
        };
        self.lru[set_idx] = (way ^ 1) as u8;
    }
}

thread_local! {
    static TL_PSO_CACHE: RefCell<Option<Box<PsoCache>>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy)]
struct GuestPsoTables {
    table_cap: *const u32,
    table_ptr: *const usize,
    blend_tbl: *const *const u8,
    ds_tbl: *const *const u8,
    rs_tbl: *const *const u8,
    ds_fallback: *const u16,
}

impl GuestPsoTables {
    #[inline(always)]
    fn from_base(base: usize) -> Self {
        Self {
            table_cap: (base + PSO_TABLE_CAP_RVA) as *const u32,
            table_ptr: (base + PSO_TABLE_PTR_RVA) as *const usize,
            blend_tbl: (base + BLEND_TBL_RVA) as *const *const u8,
            ds_tbl: (base + DS_TBL_RVA) as *const *const u8,
            rs_tbl: (base + RS_TBL_RVA) as *const *const u8,
            ds_fallback: (base + DS_FALLBACK_RVA) as *const u16,
        }
    }

    #[inline(always)]
    unsafe fn table_live(&self) -> bool {
        let cap = unsafe { self.table_cap.read_volatile() };
        let ptr = unsafe { self.table_ptr.read_volatile() };
        cap != 0 && ptr != 0
    }

    #[inline(always)]
    unsafe fn extract_key(&self, desc: *const u8, pso_gen: u64) -> Option<PsoKey> {
        if desc.is_null() {
            return None;
        }
        let prog = unsafe { (desc as *const *const u8).read() };
        if prog.is_null() {
            return None;
        }
        let extra = unsafe { (desc.add(8) as *const *const u8).read() };
        if !extra.is_null() {
            let prog8 = unsafe { (prog.add(8) as *const *const u8).read() };
            if !prog8.is_null() && unsafe { (*prog8.add(0x56) & 0x10) == 0 } {
                return None;
            }
        }

        let blend_slot = usize::from(unsafe { (desc.add(0x10) as *const u16).read_unaligned() });
        if blend_slot >= BLEND_TBL_CAP {
            return None;
        }
        let tail_hi = unsafe { (desc.add(0x18) as *const u64).read_unaligned() };
        let dsv_format = (tail_hi >> 56) as u8;
        let ds_slot = if dsv_format == 0 {
            usize::from(unsafe { self.ds_fallback.read_volatile() })
        } else {
            usize::from(unsafe { (desc.add(0x12) as *const u16).read_unaligned() })
        };
        if ds_slot >= DS_TBL_CAP {
            return None;
        }
        let rs_slot = usize::from(unsafe { *desc.add(0x14) });
        if rs_slot >= RS_TBL_CAP {
            return None;
        }

        let blend_ptr = unsafe { self.blend_tbl.add(blend_slot).read_volatile() };
        if blend_ptr.is_null() {
            return None;
        }
        let ds_ptr = unsafe { self.ds_tbl.add(ds_slot).read_volatile() };
        if ds_ptr.is_null() {
            return None;
        }
        let rs_ptr = unsafe { self.rs_tbl.add(rs_slot).read_volatile() };
        if rs_ptr.is_null() {
            return None;
        }

        let prog_hash = unsafe { (prog.add(0x68) as *const u64).read() };
        let blend_hash = unsafe { (blend_ptr.add(8) as *const u64).read() };
        let ds_hash = unsafe { (ds_ptr.add(8) as *const u64).read() };
        let rs_hash = unsafe { (rs_ptr.add(8) as *const u64).read() };

        let b15 = u64::from(unsafe { *desc.add(0x15) & 0x7f });
        let b16 = u64::from(unsafe { *desc.add(0x16) });
        let b17 = u64::from(unsafe { *desc.add(0x17) });
        let tail_lo_gen = b15 | (b16 << 8) | (b17 << 16) | (pso_gen << 24);

        Some(PsoKey {
            prog_hash,
            blend_hash,
            ds_hash,
            rs_hash,
            tail_hi,
            tail_lo_gen,
        })
    }
}

trait PsoCacheAccess {
    fn try_with_cache<R>(&mut self, f: impl FnOnce(&mut PsoCache) -> R) -> Option<R>;
}

struct TlsPsoCache;

impl PsoCacheAccess for TlsPsoCache {
    #[inline(always)]
    fn try_with_cache<R>(&mut self, f: impl FnOnce(&mut PsoCache) -> R) -> Option<R> {
        TL_PSO_CACHE
            .try_with(|cell| {
                let mut guard = cell.try_borrow_mut().ok()?;
                let cache = guard.get_or_insert_with(|| Box::new(PsoCache::new()));
                Some(f(cache))
            })
            .ok()
            .flatten()
    }
}

#[cfg(test)]
impl PsoCacheAccess for &mut PsoCache {
    #[inline(always)]
    fn try_with_cache<R>(&mut self, f: impl FnOnce(&mut PsoCache) -> R) -> Option<R> {
        Some(f(self))
    }
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
unsafe fn pso_lookup_with<C, FO>(
    tables: &GuestPsoTables,
    pso_gen: &AtomicU64,
    was_nonempty: &AtomicBool,
    verify_parity: bool,
    cache: &mut C,
    desc: *const u8,
    sync_compile: u8,
    orig: FO,
) -> usize
where
    C: PsoCacheAccess,
    FO: FnOnce(*const u8, u8) -> usize,
{
    if !unsafe { tables.table_live() } {
        if was_nonempty.swap(false, Ordering::AcqRel) {
            bump_pso_gen(pso_gen);
        }
        return orig(desc, sync_compile);
    }
    if sync_compile != 0 {
        return orig(desc, sync_compile);
    }
    if !was_nonempty.load(Ordering::Relaxed) {
        was_nonempty.store(true, Ordering::Relaxed);
    }

    let gen_before = load_pso_gen(pso_gen);
    let Some(key) = (unsafe { tables.extract_key(desc, gen_before) }) else {
        return orig(desc, sync_compile);
    };

    let hit = cache.try_with_cache(|c| c.lookup(&key)).unwrap_or(0);
    if hit != 0 {
        if load_pso_gen(pso_gen) == gen_before {
            if !verify_parity {
                return hit;
            }
            let actual = orig(desc, sync_compile);
            if actual == hit {
                PSO_PARITY_OK.fetch_add(1, Ordering::Relaxed);
            } else {
                let n = PSO_PARITY_MISMATCH.fetch_add(1, Ordering::Relaxed) + 1;
                if n <= 16 {
                    tracing::warn!(
                        cached = format_args!("{hit:#x}"),
                        actual = format_args!("{actual:#x}"),
                        mismatches = n,
                        "title_opt: COROQ_PSO_CACHE_VERIFY mismatch!"
                    );
                }
            }
            return actual;
        }
    }

    let pso = orig(desc, sync_compile);
    if pso != 0 && unsafe { tables.table_live() } {
        let gen_after = load_pso_gen(pso_gen);
        if gen_after == gen_before
            && let Some(key_after) = (unsafe { tables.extract_key(desc, gen_after) })
            && key_after == key
        {
            let _ = cache.try_with_cache(|c| c.insert(&key, pso));
        }
    }
    pso
}

unsafe extern "C" fn hook_pso_lookup(desc: *const u8, sync_compile: u8) -> usize {
    let orig: unsafe extern "C" fn(*const u8, u8) -> usize =
        unsafe { std::mem::transmute(ORIG_PSO_LOOKUP.load(Ordering::Acquire)) };
    let base = TITLE_BASE.load(Ordering::Relaxed);
    let tables = GuestPsoTables::from_base(base);

    unsafe {
        pso_lookup_with(
            &tables,
            &PSO_GEN,
            &TABLE_WAS_NONEMPTY,
            PSO_CACHE_VERIFY.load(Ordering::Relaxed),
            &mut TlsPsoCache,
            desc,
            sync_compile,
            |d, sc| orig(d, sc),
        )
    }
}

unsafe extern "C" fn hook_pso_teardown() {
    bump_pso_gen(&PSO_GEN);
    TABLE_WAS_NONEMPTY.store(false, Ordering::Release);
    let orig: unsafe extern "C" fn() =
        unsafe { std::mem::transmute(ORIG_PSO_TEARDOWN.load(Ordering::Acquire)) };
    unsafe { orig() };
    bump_pso_gen(&PSO_GEN);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CasPatchKind {
    DirectAdd,
    XaddFull,
    XaddNoCmp,
}

struct CasSite {
    lea_rva: usize,
    span_rva: usize,
    kind: CasPatchKind,
    #[cfg_attr(not(test), allow(dead_code))]
    delta: i32,
    expected: &'static [u8],
    patch: &'static [u8],
}

static CAS_SITES: [CasSite; 44] = [
    CasSite {
        lea_rva: 0x0056ABA,
        span_rva: 0x0056AB7,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x0056AE0,
        span_rva: 0x0056ADD,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x0093323,
        span_rva: 0x0093321,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x0E, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x00943C7,
        span_rva: 0x00943C4,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x0F, 0x44, 0x8D, 0x81, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x45, 0x0F, 0xB1, 0x07, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x07, 0x89, 0xC1, 0x44, 0x8D, 0x81, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x00943EB,
        span_rva: 0x00943E8,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x0F, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x17, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x41, 0x0F, 0xC1, 0x07, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x00BFB42,
        span_rva: 0x00BFB40,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x0B, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x13, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x03, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x00BFB66,
        span_rva: 0x00BFB64,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x8B, 0x0B, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x13, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xF0, 0x81, 0x03, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x40, 0x00],
    },
    CasSite {
        lea_rva: 0x00BFC3F,
        span_rva: 0x00BFC3D,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x0B, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x13, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x03, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x00BFC63,
        span_rva: 0x00BFC61,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x8B, 0x0B, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x13, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xF0, 0x81, 0x03, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x40, 0x00],
    },
    CasSite {
        lea_rva: 0x00BFD16,
        span_rva: 0x00BFD14,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x0B, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x13, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x03, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x00BFD3A,
        span_rva: 0x00BFD38,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x8B, 0x0B, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x13, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xF0, 0x81, 0x03, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x40, 0x00],
    },
    CasSite {
        lea_rva: 0x0139B5B,
        span_rva: 0x0139B59,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x8B, 0x0F, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x17, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x0F, 0xC1, 0x07, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x013E3A1,
        span_rva: 0x013E39D,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x0C, 0x24, 0x44, 0x8D, 0x81, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x45, 0x0F, 0xB1, 0x04, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEB],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x04, 0x24, 0x89, 0xC1, 0x44, 0x8D, 0x81, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x013E3C7,
        span_rva: 0x013E3C3,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x0C, 0x24, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x14, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x41, 0x0F, 0xC1, 0x04, 0x24, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x01406B0,
        span_rva: 0x01406AE,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x8B, 0x0F, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x17, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x0F, 0xC1, 0x07, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x02747E5,
        span_rva: 0x02747E2,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x027480B,
        span_rva: 0x0274808,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xF0, 0x81, 0x45, 0x00, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x248CB28,
        span_rva: 0x248CB24,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248CB50,
        span_rva: 0x248CB4C,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x41, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248CC78,
        span_rva: 0x248CC74,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248CCA0,
        span_rva: 0x248CC9C,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x41, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248CD77,
        span_rva: 0x248CD74,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x0E, 0x44, 0x8D, 0x81, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x45, 0x0F, 0xB1, 0x06, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x44, 0x8D, 0x81, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x248CD9B,
        span_rva: 0x248CD98,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x0E, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x41, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x248CE95,
        span_rva: 0x248CE92,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x248CEBB,
        span_rva: 0x248CEB8,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xF0, 0x81, 0x45, 0x00, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x248D093,
        span_rva: 0x248D08F,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248D0BB,
        span_rva: 0x248D0B7,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xF0, 0x41, 0x81, 0x45, 0x00, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x248D23C,
        span_rva: 0x248D238,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x0C, 0x24, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x14, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x04, 0x24, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248D264,
        span_rva: 0x248D260,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x0C, 0x24, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x14, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xF0, 0x41, 0x81, 0x04, 0x24, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x248D3E3,
        span_rva: 0x248D3DF,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248D40B,
        span_rva: 0x248D407,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xF0, 0x41, 0x81, 0x45, 0x00, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x248D58C,
        span_rva: 0x248D588,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x0C, 0x24, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x14, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x04, 0x24, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x0F, 0x1F, 0x00],
    },
    CasSite {
        lea_rva: 0x248D5B4,
        span_rva: 0x248D5B0,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x0C, 0x24, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x14, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xF0, 0x41, 0x81, 0x04, 0x24, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x2490E46,
        span_rva: 0x2490E44,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x8B, 0x0E, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x2490E9F,
        span_rva: 0x2490E9D,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x0E, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x24921C9,
        span_rva: 0x24921C7,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x8B, 0x0E, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x24921DF,
        span_rva: 0x24921DD,
        kind: CasPatchKind::XaddFull,
        delta: -67108864,
        expected: &[0x8B, 0x0E, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0xFC, 0xF0, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x39, 0xC1, 0x90],
    },
    CasSite {
        lea_rva: 0x325B229,
        span_rva: 0x325B229,
        kind: CasPatchKind::XaddNoCmp,
        delta: 67108864,
        expected: &[0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEE],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x90],
    },
    CasSite {
        lea_rva: 0x4E33EA0,
        span_rva: 0x4E33E94,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x45, 0x00, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x4E33ED0,
        span_rva: 0x4E33EC4,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x4D, 0x00, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x55, 0x00, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xF0, 0x41, 0x81, 0x45, 0x00, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x555E6B0,
        span_rva: 0x555E6A4,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x66, 0x66, 0x66, 0x2E, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x06, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x90],
    },
    CasSite {
        lea_rva: 0x555E6E0,
        span_rva: 0x555E6D3,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x0E, 0x66, 0x2E, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x16, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xED],
        patch: &[0xF0, 0x41, 0x81, 0x06, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x555E890,
        span_rva: 0x555E881,
        kind: CasPatchKind::XaddFull,
        delta: 67108864,
        expected: &[0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x2E, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x14, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xB8, 0x00, 0x00, 0x00, 0x04, 0xF0, 0x41, 0x0F, 0xC1, 0x04, 0x24, 0x89, 0xC1, 0x8D, 0x91, 0x00, 0x00, 0x00, 0x04, 0x39, 0xC1, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    CasSite {
        lea_rva: 0x555E8C0,
        span_rva: 0x555E8B4,
        kind: CasPatchKind::DirectAdd,
        delta: -67108864,
        expected: &[0x41, 0x8B, 0x0C, 0x24, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x8D, 0x91, 0x00, 0x00, 0x00, 0xFC, 0x89, 0xC8, 0xF0, 0x41, 0x0F, 0xB1, 0x14, 0x24, 0x39, 0xC1, 0x89, 0xC1, 0x75, 0xEC],
        patch: &[0xF0, 0x41, 0x81, 0x04, 0x24, 0x00, 0x00, 0x00, 0xFC, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
];

fn verify_cas_spans_no_interior_targets(
    code_sections: &[(u32, &[u8])],
    pdata_entries: &[(u32, u32, u32)],
    chained_entries: &[(u32, u32)],
    sites: &[CasSite],
) -> Result<(), String> {
    let mut spans: Vec<PatchSpan> = sites
        .iter()
        .map(|s| {
            let start = s.span_rva as u64;
            let end = (s.span_rva + s.expected.len()) as u64;
            let own_jne_ip = end.saturating_sub(2);
            (start, end, Some((own_jne_ip, s.lea_rva as u64)))
        })
        .collect();
    verify_spans_no_interior_targets(code_sections, pdata_entries, chained_entries, &mut spans)
}

type PatchSpan = (u64, u64, Option<(u64, u64)>);

const SHORT_BRANCH_REACH: u64 = 0x90;

fn verify_spans_no_interior_targets(
    code_sections: &[(u32, &[u8])],
    pdata_entries: &[(u32, u32, u32)],
    chained_entries: &[(u32, u32)],
    spans: &mut [PatchSpan],
) -> Result<(), String> {
    spans.sort_unstable_by_key(|s| s.0);

    let hits_interior = |target: u64, src_ip: Option<u64>| -> Option<(u64, u64)> {
        let idx = spans.partition_point(|s| s.1 <= target);
        if idx < spans.len() {
            let (s0, s1, own_edge) = spans[idx];
            if target > s0 && target < s1 {
                if src_ip.is_some_and(|source| own_edge == Some((source, target))) {
                    return None;
                }
                return Some((s0, s1));
            }
        }
        None
    };

    in_order(pdata_entries, |functions| {
        for &(b, e, _) in functions {
            if let Some((s0, s1)) = hits_interior(b as u64, None) {
                return Err(format!(".pdata begin {b:#x} lands inside patch span [{s0:#x}, {s1:#x})"));
            }
            if let Some((s0, s1)) = hits_interior(e as u64, None) {
                return Err(format!(".pdata end {e:#x} splits patch span [{s0:#x}, {s1:#x})"));
            }
        }
        Ok(())
    })?;
    for &(cb, ce) in chained_entries {
        if let Some((s0, s1)) = hits_interior(cb as u64, None) {
            return Err(format!("chained unwind begin {cb:#x} lands inside patch span [{s0:#x}, {s1:#x})"));
        }
        if let Some((s0, s1)) = hits_interior(ce as u64, None) {
            return Err(format!("chained unwind end {ce:#x} splits patch span [{s0:#x}, {s1:#x})"));
        }
    }

    let targets = coroq_loader::Targets::new(spans.iter().map(|s| s.0 as u32..s.1 as u32));
    let within_a_short_branch = |start: u64, end: u64| {
        let next = spans.partition_point(|s| s.1 + SHORT_BRANCH_REACH <= start);
        spans.get(next).is_some_and(|s| s.0 < end + SHORT_BRANCH_REACH)
    };
    for &(sec_rva, bytes) in code_sections {
        let sec_start = sec_rva as usize;
        let sec_end = sec_start + bytes.len();
        let shares = coroq_loader::shares(bytes.len(), coroq_loader::SEARCHED_BY_A_THREAD);
        let displacements: Vec<u64> = coroq_loader::in_shares(bytes.len(), shares, |part| {
            let mut leading_in = Vec::new();
            let Ok(()) = coroq_loader::possible_references_in(bytes, part, sec_rva, &targets, |offset, value| {
                let at = u64::from(sec_rva) + offset as u64;
                let target = (at + 4).wrapping_add_signed(i64::from(value as i32));
                if hits_interior(target, None).is_some() {
                    leading_in.push(at);
                }
                Ok::<(), Infallible>(())
            });
            leading_in
        })
        .concat();
        in_order(pdata_entries, |functions| {
            for &(fb, fe, _) in functions {
                let fb_u = fb as usize;
                let fe_u = fe as usize;
                if fb_u < sec_start || fe_u > sec_end || fe_u <= fb_u {
                    continue;
                }
                let (start, end) = (u64::from(fb), u64::from(fe));
                let first = displacements.partition_point(|&at| at < start);
                let holds_one = displacements.get(first).is_some_and(|&at| at + 4 <= end);
                if !holds_one && !within_a_short_branch(start, end) {
                    continue;
                }
                branches_stay_out(&bytes[(fb_u - sec_start)..(fe_u - sec_start)], fb, &hits_interior)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

const FUNCTIONS_OF_A_THREAD: usize = 1 << 15;

fn in_order<F: Sync>(functions: &[F], check: impl Fn(&[F]) -> Result<(), String> + Sync) -> Result<(), String> {
    let shares = coroq_loader::shares(functions.len(), FUNCTIONS_OF_A_THREAD);
    coroq_loader::in_shares(functions.len(), shares, |part| check(&functions[part])).into_iter().collect()
}

fn branches_stay_out(
    function: &[u8],
    rva: u32,
    hits_interior: &impl Fn(u64, Option<u64>) -> Option<(u64, u64)>,
) -> Result<(), String> {
    let mut dec = Decoder::with_ip(64, function, u64::from(rva), DecoderOptions::NONE);
    while dec.can_decode() {
        let ins = dec.decode();
        if ins.is_invalid() {
            break;
        }
        match ins.flow_control() {
            FlowControl::UnconditionalBranch | FlowControl::ConditionalBranch | FlowControl::Call => {
                let tgt = ins.near_branch_target();
                if let Some((s0, s1)) = hits_interior(tgt, Some(ins.ip())) {
                    return Err(format!(
                        "branch at {:#x} targets {tgt:#x} inside patch span [{s0:#x}, {s1:#x})",
                        ins.ip()
                    ));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn verify_image_cas_targets(base: usize, info: &coroq_image::Image) -> Result<(), String> {
    verify_image_patch_targets(base, info, |code, pdata, chained| {
        verify_cas_spans_no_interior_targets(code, pdata, chained, &CAS_SITES)
    })
}

fn verify_image_spans(base: usize, info: &coroq_image::Image, spans: &mut [PatchSpan]) -> Result<(), String> {
    verify_image_patch_targets(base, info, |code, pdata, chained| {
        verify_spans_no_interior_targets(code, pdata, chained, spans)
    })
}

fn verify_image_patch_targets(
    base: usize,
    info: &coroq_image::Image,
    verify: impl FnOnce(&[(u32, &[u8])], &[(u32, u32, u32)], &[(u32, u32)]) -> Result<(), String>,
) -> Result<(), String> {
    const SCN_MEM_EXECUTE: u32 = 0x2000_0000;
    const UNW_FLAG_CHAININFO: u8 = 0x04;

    let mapped_end = info.sections.iter().map(|s| s.rva as usize + s.virtual_size as usize).max().unwrap_or(0);
    let mut pdata_entries: Vec<(u32, u32, u32)> = Vec::new();
    let mut chained_entries: Vec<(u32, u32)> = Vec::new();
    if let Some(psec) = info.sections.iter().find(|s| s.name == ".pdata") {
        let len = psec.virtual_size as usize;
        let bytes = unsafe { std::slice::from_raw_parts((base + psec.rva as usize) as *const u8, len) };
        for chunk in bytes.chunks_exact(12) {
            let b = u32::from_le_bytes(chunk[0..4].try_into().unwrap());
            let e = u32::from_le_bytes(chunk[4..8].try_into().unwrap());
            let u = u32::from_le_bytes(chunk[8..12].try_into().unwrap());
            if b == 0 && e == 0 {
                break;
            }
            if e > b {
                pdata_entries.push((b, e, u));
                if u != 0 && (u as usize) + 16 <= mapped_end {
                    let hdr = unsafe { std::slice::from_raw_parts((base + u as usize) as *const u8, 4) };
                    let flags = hdr[0] >> 3;
                    if flags & UNW_FLAG_CHAININFO != 0 {
                        let code_count = hdr[2] as usize;
                        let aligned_codes = (code_count + 1) & !1;
                        let chain_off = (u as usize) + 4 + aligned_codes * 2;
                        if chain_off + 12 <= mapped_end {
                            let cbytes = unsafe {
                                std::slice::from_raw_parts((base + chain_off) as *const u8, 12)
                            };
                            let cb = u32::from_le_bytes(cbytes[0..4].try_into().unwrap());
                            let ce = u32::from_le_bytes(cbytes[4..8].try_into().unwrap());
                            if ce > cb {
                                chained_entries.push((cb, ce));
                            }
                        }
                    }
                }
            }
        }
    }

    let code_sections: Vec<(u32, &[u8])> = info
        .sections
        .iter()
        .filter(|s| s.characteristics & SCN_MEM_EXECUTE != 0)
        .map(|s| {
            let slice = unsafe {
                std::slice::from_raw_parts((base + s.rva as usize) as *const u8, s.virtual_size as usize)
            };
            (s.rva, slice)
        })
        .collect();

    verify(&code_sections, &pdata_entries, &chained_entries)
}

fn install_cas_to_lock_add(base: usize, info: &coroq_image::Image) {
    if let Err(reason) = verify_image_cas_targets(base, info) {
        tracing::warn!(
            reason = %reason,
            "title_opt: CAS interior-branch/unwind check failed; aborting all 44 patches"
        );
        return;
    }

    for site in &CAS_SITES {
        if site.expected.len() != site.patch.len() {
            tracing::warn!(
                lea_rva = format_args!("{:#x}", site.lea_rva),
                "title_opt: CAS site length mismatch; leaving COROQ_CAS_TO_LOCK_ADD off"
            );
            return;
        }
        let current = unsafe {
            std::slice::from_raw_parts((base + site.span_rva) as *const u8, site.expected.len())
        };
        if current != site.expected {
            tracing::warn!(
                lea_rva = format_args!("{:#x}", site.lea_rva),
                span_rva = format_args!("{:#x}", site.span_rva),
                "title_opt: CAS site byte mismatch; aborting all 44 patches transactionally"
            );
            return;
        }
    }

    let mut applied: Vec<&CasSite> = Vec::with_capacity(CAS_SITES.len());
    let mut direct_add = 0usize;
    let mut xadd_full = 0usize;
    let mut xadd_nocmp = 0usize;
    for site in &CAS_SITES {
        match unsafe { coroq_loader::patch(base + site.span_rva, site.expected, site.patch) } {
            Ok(()) => {
                applied.push(site);
                match site.kind {
                    CasPatchKind::DirectAdd => direct_add += 1,
                    CasPatchKind::XaddFull => xadd_full += 1,
                    CasPatchKind::XaddNoCmp => xadd_nocmp += 1,
                }
            }
            Err(e) => {
                tracing::warn!(
                    lea_rva = format_args!("{:#x}", site.lea_rva),
                    "title_opt: CAS patch failed ({e}); rolling back {} sites",
                    applied.len()
                );
                for prev in applied.into_iter().rev() {
                    let _ = unsafe { coroq_loader::patch(base + prev.span_rva, prev.patch, prev.expected) };
                }
                return;
            }
        }
    }

    tracing::info!(
        total = applied.len(),
        direct_add,
        xadd_full,
        xadd_nocmp,
        "title_opt: 44-site [gfxContext+0x12198] CAS -> LOCK ADD/XADD active (COROQ_CAS_TO_LOCK_ADD=1)"
    );
}

const SCAN_4DA9EC0_RVA: usize = 0x04da_9ec0;
const SCAN_4DA9EC0_PROLOGUE: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28];
const SCAN_4DA9EC0_FULL_BODY: [u8; 129] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0xE8, 0x42, 0x0B, 0x0E, 0x00, 0xBF, 0x40,
    0xDB, 0x00, 0x00, 0x66, 0x66, 0x66, 0x66, 0x2E, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x48, 0x8B, 0x14, 0x3E, 0x48, 0x85, 0xD2, 0x75, 0x0F, 0x48, 0x83, 0xC7, 0x08, 0x48, 0x81, 0xFF,
    0x00, 0xE8, 0x00, 0x00, 0x75, 0xEA, 0xEB, 0x12, 0x48, 0x89, 0xF1, 0xE8, 0x50, 0x00, 0x00, 0x00,
    0x48, 0xC7, 0x04, 0x3E, 0x00, 0x00, 0x00, 0x00, 0xEB, 0xDF, 0xBF, 0x00, 0xE8, 0x00, 0x00, 0x90,
    0x48, 0x8B, 0x14, 0x3E, 0x48, 0x85, 0xD2, 0x75, 0x0F, 0x48, 0x83, 0xC7, 0x08, 0x48, 0x81, 0xFF,
    0x80, 0x21, 0x01, 0x00, 0x75, 0xEA, 0xEB, 0x12, 0x48, 0x89, 0xF1, 0xE8, 0x20, 0x00, 0x00, 0x00,
    0x48, 0xC7, 0x04, 0x3E, 0x00, 0x00, 0x00, 0x00, 0xEB, 0xDF, 0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E,
    0xC3,
];
const SCAN_4DA9EC0_SETUP_RVA: usize = 0x04e8_aa10;
const SCAN_4DA9EC0_CB_RVA: usize = 0x04da_9f50;
static ORIG_SCAN_4DA9EC0: AtomicUsize = AtomicUsize::new(0);

fn install_div4_patch(base: usize) {
    const HELPER_4D9F3C0: [u8; 23] = [
        0x84, 0xC9, 0x7E, 0x10, 0xFE, 0xC9, 0x48, 0x8D, 0x15, 0xEB, 0xE1, 0x44, 0x01,
        0x0F, 0xB6, 0xC1, 0x8B, 0x04, 0x82, 0xC3, 0x31, 0xC0, 0xC3,
    ];
    const PRE_DIV_WINDOW: [u8; 30] = [
        0x4C, 0x89, 0xF0, 0x31, 0xD2, 0xC1, 0xE9, 0x03,
        0x4C, 0x89, 0x44, 0x24, 0x20,
        0xC7, 0x44, 0x24, 0x28, 0x88, 0x16, 0x00, 0x00,
        0x48, 0xC7, 0x44, 0x24, 0x30, 0x00, 0x00, 0x00, 0x00,
    ];
    const POST_DIV_WINDOW: [u8; 26] = [
        0x48, 0xB9, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
        0x89, 0x44, 0x24, 0x38,
        0x48, 0x8B, 0x05, 0xB0, 0xE7, 0x07, 0x05,
        0x48, 0x89, 0x4C, 0x24, 0x3C,
    ];
    let checks_ok = unsafe {
        std::slice::from_raw_parts((base + 0x04d9_f28e) as *const u8, 2) == [0xB1, 0x27]
            && std::slice::from_raw_parts((base + 0x04d9_f2da) as *const u8, PRE_DIV_WINDOW.len()) == PRE_DIV_WINDOW
            && std::slice::from_raw_parts((base + 0x04d9_f2fb) as *const u8, POST_DIV_WINDOW.len()) == POST_DIV_WINDOW
            && std::slice::from_raw_parts((base + 0x04d9_f3c0) as *const u8, HELPER_4D9F3C0.len()) == HELPER_4D9F3C0
            && ((base + 0x061e_d5b8 + 0x26 * 4) as *const u32).read_unaligned() == 32
    };
    if !checks_ok {
        tracing::warn!("title_opt: div4 patch skipped (context/helper/table verification mismatch)");
        return;
    }
    let sites: &[(usize, &[u8], &[u8])] = &[
        (0x04d9_f2c9, &[0xE8, 0xF2, 0x00, 0x00, 0x00], &[0x0F, 0x1F, 0x44, 0x00, 0x00]),
        (0x04d9_f2ce, &[0x89, 0xC1], &[0x66, 0x90]),
        (0x04d9_f2df, &[0xC1, 0xE9, 0x03], &[0x0F, 0x1F, 0x00]),
        (0x04d9_f2f8, &[0x48, 0xF7, 0xF1], &[0xC1, 0xE8, 0x02]),
    ];
    for &(rva, old, _) in sites {
        if unsafe { std::slice::from_raw_parts((base + rva) as *const u8, old.len()) } != old {
            tracing::warn!(rva = format_args!("{rva:#x}"), "title_opt: div4 patch skipped (byte mismatch)");
            return;
        }
    }
    for &(rva, old, new) in sites {
        if let Err(e) = unsafe { coroq_loader::patch(base + rva, old, new) } {
            tracing::warn!(rva = format_args!("{rva:#x}"), "title_opt: div4 patch failed: {e}");
            return;
        }
    }
    tracing::info!("title_opt: 0x4d9f200 div-by-4 patched to 1-cycle shr eax, 2 (COROQ_DIV4_PATCH=1)");
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn scan_sparse_qwords_avx2(
    gctx: *mut u8,
    cb: unsafe extern "system" fn(*mut u8, usize),
) {
    use std::arch::x86_64::*;
    let mut ptr = unsafe { gctx.add(0xdb40) as *mut usize };
    let end128 = unsafe { gctx.add(0xdb40 + 140 * 128) as *mut usize };
    while ptr < end128 {
        let v0 = unsafe { _mm256_loadu_si256(ptr as *const __m256i) };
        let v1 = unsafe { _mm256_loadu_si256(ptr.add(4) as *const __m256i) };
        let v2 = unsafe { _mm256_loadu_si256(ptr.add(8) as *const __m256i) };
        let v3 = unsafe { _mm256_loadu_si256(ptr.add(12) as *const __m256i) };
        let any = _mm256_or_si256(_mm256_or_si256(v0, v1), _mm256_or_si256(v2, v3));
        if _mm256_testz_si256(any, any) == 0 {
            for k in 0..16usize {
                let slot = unsafe { ptr.add(k) };
                let val = unsafe { slot.read_unaligned() };
                if val != 0 {
                    unsafe {
                        cb(gctx, val);
                        slot.write_unaligned(0);
                    }
                }
            }
        }
        ptr = unsafe { ptr.add(16) };
    }
    let v0 = unsafe { _mm256_loadu_si256(ptr as *const __m256i) };
    let v1 = unsafe { _mm256_loadu_si256(ptr.add(4) as *const __m256i) };
    let any = _mm256_or_si256(v0, v1);
    if _mm256_testz_si256(any, any) == 0 {
        for k in 0..8usize {
            let slot = unsafe { ptr.add(k) };
            let val = unsafe { slot.read_unaligned() };
            if val != 0 {
                unsafe {
                    cb(gctx, val);
                    slot.write_unaligned(0);
                }
            }
        }
    }
}

unsafe extern "system" fn hook_scan_4da9ec0(gctx: *mut u8) {
    let base = TITLE_BASE.load(Ordering::Acquire);
    let setup: unsafe extern "system" fn(*mut u8) =
        unsafe { std::mem::transmute(base + SCAN_4DA9EC0_SETUP_RVA) };
    let cb: unsafe extern "system" fn(*mut u8, usize) =
        unsafe { std::mem::transmute(base + SCAN_4DA9EC0_CB_RVA) };
    unsafe {
        setup(gctx);
        #[cfg(target_arch = "x86_64")]
        scan_sparse_qwords_avx2(gctx, cb);
    }
}

fn install_fast_scan_4da9ec0(base: usize) {
    #[cfg(target_arch = "x86_64")]
    if !std::arch::is_x86_feature_detected!("avx2") {
        return;
    }
    let target = base + SCAN_4DA9EC0_RVA;
    let body = unsafe { std::slice::from_raw_parts(target as *const u8, SCAN_4DA9EC0_FULL_BODY.len()) };
    if body != SCAN_4DA9EC0_FULL_BODY {
        tracing::warn!("title_opt: 0x4da9ec0 AVX2 scan skipped (full 129-byte body mismatch)");
        return;
    }
    match unsafe {
        coroq_loader::detour(
            target,
            &SCAN_4DA9EC0_PROLOGUE,
            &[],
            hook_scan_4da9ec0 as *const () as usize,
            &ORIG_SCAN_4DA9EC0,
        )
    } {
        Ok(()) => tracing::info!(
            target = format_args!("{SCAN_4DA9EC0_RVA:#x}"),
            "title_opt: AVX2 128B vptest sparse scan installed (COROQ_FAST_SCAN_4DA9EC0=1)"
        ),
        Err(e) => tracing::warn!("title_opt: 0x4da9ec0 AVX2 scan skipped: {e}"),
    }
}

#[inline(always)]
fn fast_tanf_core(x: f32) -> f32 {
    const INV_HALF_PI: f64 = 0.636_619_772_367_581_4;
    const HALF_PI_HI: f64 = 1.570_796_326_734_125_6;
    const HALF_PI_LO: f64 = 6.077_100_506_506_192e-11;

    let xd = x as f64;
    let kf = (xd * INV_HALF_PI).round();
    let k = kf as i64;
    let r = (xd - kf * HALF_PI_HI) - kf * HALF_PI_LO;
    let r2 = r * r;
    let num = r * (135_135.0 + r2 * (-17_325.0 + r2 * (378.0 - r2)));
    let den = 135_135.0 + r2 * (-62_370.0 + r2 * (3_150.0 - 28.0 * r2));
    if (k & 1) == 0 {
        (num / den) as f32
    } else {
        (-den / num) as f32
    }
}

extern "C" fn hook_fast_tanf(x: f32) -> f32 {
    if x.is_finite() && x.abs() <= 1.0e5 {
        fast_tanf_core(x)
    } else {
        let orig: extern "C" fn(f32) -> f32 =
            unsafe { std::mem::transmute(ORIG_TANF.load(Ordering::Acquire)) };
        orig(x)
    }
}

fn install_fast_tanf(base: usize) {
    let jmp_check = unsafe { std::slice::from_raw_parts((base + 0x05f4_0840) as *const u8, 6) };
    if jmp_check != [0xFF, 0x25, 0xCA, 0x3E, 0x85, 0x00] {
        tracing::warn!("title_opt: fast tanf skipped (0x5f40840 thunk mismatch)");
        return;
    }
    let iat_addr = base + TANF_IAT_RVA;
    let old_ptr = unsafe { (iat_addr as *const usize).read_unaligned() };
    if old_ptr == 0 {
        tracing::warn!("title_opt: fast tanf skipped (null IAT slot)");
        return;
    }
    ORIG_TANF.store(old_ptr, Ordering::Release);
    let old_bytes = old_ptr.to_le_bytes();
    let new_bytes = (hook_fast_tanf as *const () as usize).to_le_bytes();
    match unsafe { coroq_loader::patch(iat_addr, &old_bytes, &new_bytes) } {
        Ok(()) => tracing::info!(
            iat = format_args!("{TANF_IAT_RVA:#x}"),
            "title_opt: <0.5 ULP Padé [7/6] fast tanf installed (COROQ_FAST_TANF=1)"
        ),
        Err(e) => tracing::warn!("title_opt: fast tanf IAT patch failed: {e}"),
    }
}

pub fn install(blake3_hex: &str, base: usize, info: &coroq_image::Image) {
    let pso_on = env_default_on("COROQ_PSO_CACHE");
    let pso_verify = env_opt_in("COROQ_PSO_CACHE_VERIFY");
    let cas_on = parse_env_bool("COROQ_CAS_TO_LOCK_ADD").unwrap_or(true);
    let div4_on = env_default_on("COROQ_DIV4_PATCH");
    let tanf_on = env_default_on("COROQ_FAST_TANF");
    let scan_on = env_default_on("COROQ_FAST_SCAN_4DA9EC0");
    let rt_prefetch_on = env_opt_in("COROQ_RT_COLLECTOR_PREFETCH");
    let priority_scan_on = env_opt_in("COROQ_FAST_SCAN_4D9D9F0");
    let native_jobs_on = env_default_on("COROQ_NATIVE_JOBS");
    let native_loops_on = native_jobs_on && env_default_on("COROQ_NATIVE_LOOPS");
    let read_first_on = env_default_on("COROQ_READ_BIT_FIRST");
    let job_packets_on = env_opt_in("COROQ_JOB_PACKETS");
    let sim_pieces_on = env_opt_in("COROQ_SIM_PIECES");
    let update_ahead_on =
        sim_pieces::ahead_wanted(parse_env_bool("COROQ_UPDATE_AHEAD"), sim_pieces_on, coroq_hle::platform::processors::usable());
    let clock_carry_on = env_default_on("COROQ_CLOCK_CARRY");
    let step_floors_on = env_default_on("COROQ_STEP_FLOORS");
    let clock_told_on = env_default_on("COROQ_CLOCK_TOLD");
    let script_rate_on = env_default_on("COROQ_SCRIPT_RATE");
    let context_clears_on = context_clears::wanted();
    PSO_CACHE_VERIFY.store(pso_verify, Ordering::Release);
    tracing::info!(
        COROQ_PSO_CACHE = u8::from(pso_on),
        COROQ_PSO_CACHE_VERIFY = u8::from(pso_verify),
        COROQ_CAS_TO_LOCK_ADD = u8::from(cas_on),
        COROQ_DIV4_PATCH = u8::from(div4_on),
        COROQ_FAST_TANF = u8::from(tanf_on),
        COROQ_FAST_SCAN_4DA9EC0 = u8::from(scan_on),
        COROQ_FAST_SCAN_4D9D9F0 = u8::from(priority_scan_on),
        COROQ_NATIVE_JOBS = u8::from(native_jobs_on),
        COROQ_NATIVE_LOOPS = u8::from(native_loops_on),
        COROQ_READ_BIT_FIRST = u8::from(read_first_on),
        COROQ_JOB_PACKETS = u8::from(job_packets_on),
        COROQ_SIM_PIECES = u8::from(sim_pieces_on),
        COROQ_UPDATE_AHEAD = u8::from(update_ahead_on),
        COROQ_CLOCK_CARRY = u8::from(clock_carry_on),
        COROQ_STEP_FLOORS = u8::from(step_floors_on),
        COROQ_CLOCK_TOLD = u8::from(clock_told_on),
        COROQ_SCRIPT_RATE = u8::from(script_rate_on),
        "title_opt: COROQ_PSO_CACHE={} COROQ_PSO_CACHE_VERIFY={} COROQ_CAS_TO_LOCK_ADD={} COROQ_DIV4_PATCH={} COROQ_FAST_TANF={} COROQ_FAST_SCAN_4DA9EC0={} COROQ_NATIVE_JOBS={} COROQ_NATIVE_LOOPS={} COROQ_READ_BIT_FIRST={} COROQ_JOB_PACKETS={} COROQ_SIM_PIECES={} COROQ_UPDATE_AHEAD={} COROQ_CLOCK_CARRY={} COROQ_STEP_FLOORS={} COROQ_CLOCK_TOLD={} COROQ_SCRIPT_RATE={}",
        u8::from(pso_on),
        u8::from(pso_verify),
        u8::from(cas_on),
        u8::from(div4_on),
        u8::from(tanf_on),
        u8::from(scan_on),
        u8::from(native_jobs_on),
        u8::from(native_loops_on),
        u8::from(read_first_on),
        u8::from(job_packets_on),
        u8::from(sim_pieces_on),
        u8::from(update_ahead_on),
        u8::from(clock_carry_on),
        u8::from(step_floors_on),
        u8::from(clock_told_on),
        u8::from(script_rate_on),
    );
    if !(pso_on
        || cas_on
        || div4_on
        || tanf_on
        || scan_on
        || rt_prefetch_on
        || priority_scan_on
        || native_jobs_on
        || read_first_on
        || job_packets_on
        || sim_pieces_on
        || update_ahead_on
        || clock_carry_on
        || step_floors_on
        || clock_told_on
        || script_rate_on
        || context_clears_on)
    {
        return;
    }
    if blake3_hex != TITLE_IMAGE_BLAKE3 {
        tracing::warn!("title_opt: unknown title hash; skipping guest engine optimizations");
        return;
    }

    TITLE_BASE.store(base, Ordering::Release);

    if pso_on {
        let lookup_target = base + PSO_LOOKUP_RVA;
        let teardown_target = base + PSO_TEARDOWN_RVA;
        let lookup_ok = unsafe {
            std::slice::from_raw_parts(lookup_target as *const u8, PSO_LOOKUP_PROLOGUE.len())
        } == PSO_LOOKUP_PROLOGUE;
        let teardown_ok = unsafe {
            std::slice::from_raw_parts(teardown_target as *const u8, PSO_TEARDOWN_PROLOGUE.len())
        } == PSO_TEARDOWN_PROLOGUE;
        if !lookup_ok || !teardown_ok {
            tracing::warn!(
                lookup_ok,
                teardown_ok,
                "title_opt: prologue mismatch; leaving COROQ_PSO_CACHE off"
            );
        } else if let Err(e) = unsafe {
            coroq_loader::detour(
                teardown_target,
                &PSO_TEARDOWN_PROLOGUE,
                &[],
                hook_pso_teardown as *const () as usize,
                &ORIG_PSO_TEARDOWN,
            )
        } {
            tracing::warn!("title_opt: teardown hook skipped: {e}; leaving COROQ_PSO_CACHE off");
        } else {
            match unsafe {
                coroq_loader::detour(
                    lookup_target,
                    &PSO_LOOKUP_PROLOGUE,
                    &[],
                    hook_pso_lookup as *const () as usize,
                    &ORIG_PSO_LOOKUP,
                )
            } {
                Ok(()) => tracing::info!(
                    lookup = format_args!("{PSO_LOOKUP_RVA:#x}"),
                    teardown = format_args!("{PSO_TEARDOWN_RVA:#x}"),
                    sets = PSO_SETS,
                    ways = 2,
                    entry_bytes = std::mem::size_of::<PsoEntry>(),
                    blend_cap = BLEND_TBL_CAP,
                    ds_cap = DS_TBL_CAP,
                    rs_cap = RS_TBL_CAP,
                    "title_opt: content-keyed lock-free PSO L1 cache active (COROQ_PSO_CACHE=1)"
                ),
                Err(e) => tracing::warn!("title_opt: PSO lookup hook skipped: {e}"),
            }
        }
    }

    if cas_on {
        install_cas_to_lock_add(base, info);
    }
    if div4_on {
        install_div4_patch(base);
    }
    if tanf_on {
        install_fast_tanf(base);
    }
    if scan_on {
        install_fast_scan_4da9ec0(base);
    }
    if rt_prefetch_on {
        rt_collector::install(base, info);
    }
    if priority_scan_on {
        priority_scan::install(base, info);
    }
    if native_jobs_on {
        native_jobs::install(base, info, native_loops_on);
    }
    if sim_pieces_on || update_ahead_on {
        sim_pieces::install(base, info, sim_pieces_on, update_ahead_on);
    }
    if read_first_on {
        read_first::install(base, info);
    }
    if job_packets_on {
        job_packets::install(base, info);
    }
    if clock_carry_on {
        clock::carry_milliseconds(base, info);
    }
    if step_floors_on || clock_told_on {
        clock::follow(base, step_floors_on, clock_told_on);
    }
    if script_rate_on {
        clock::tell_scripts_a_known_rate(base);
    }
    if context_clears_on {
        context_clears::install(base, info);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced_x86::{Decoder, DecoderOptions, Mnemonic, OpKind, Register};
    use std::cell::Cell;
    use std::sync::atomic::{AtomicPtr, AtomicU16, AtomicU32};

    #[repr(C)]
    struct MockProg {
        _pad0: u64,
        prog8: *const u8,
        _pad1: [u8; 0x58],
        hash: u64,
    }

    #[repr(C)]
    struct MockState {
        _hdr: u64,
        content_hash: u64,
    }

    #[repr(C)]
    struct MockDesc {
        prog: *const u8,
        extra: *const u8,
        blend_slot: u16,
        ds_slot: u16,
        rs_slot: u8,
        b15: u8,
        b16: u8,
        b17: u8,
        rtv_and_dsv: [u8; 8],
    }

    const _: () = {
        assert!(std::mem::offset_of!(MockProg, prog8) == 0x08);
        assert!(std::mem::offset_of!(MockProg, hash) == 0x68);
        assert!(std::mem::offset_of!(MockState, content_hash) == 0x08);
        assert!(std::mem::offset_of!(MockDesc, blend_slot) == 0x10);
        assert!(std::mem::offset_of!(MockDesc, ds_slot) == 0x12);
        assert!(std::mem::offset_of!(MockDesc, rs_slot) == 0x14);
        assert!(std::mem::offset_of!(MockDesc, rtv_and_dsv) == 0x18);
        assert!(std::mem::size_of::<MockDesc>() == 0x20);
    };

    fn run_prod_lookup(
        tables: &GuestPsoTables,
        pso_gen: &AtomicU64,
        was_nonempty: &AtomicBool,
        cache: &mut PsoCache,
        desc: &MockDesc,
        orig: impl FnOnce(*const u8, u8) -> usize,
    ) -> usize {
        run_prod_lookup_opts(tables, pso_gen, was_nonempty, false, cache, desc, 0, orig)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_prod_lookup_opts(
        tables: &GuestPsoTables,
        pso_gen: &AtomicU64,
        was_nonempty: &AtomicBool,
        verify_parity: bool,
        cache: &mut PsoCache,
        desc: &MockDesc,
        sync_compile: u8,
        orig: impl FnOnce(*const u8, u8) -> usize,
    ) -> usize {
        let desc_ptr = (desc as *const MockDesc).cast::<u8>();
        let mut access = cache;
        unsafe {
            pso_lookup_with(
                tables,
                pso_gen,
                was_nonempty,
                verify_parity,
                &mut access,
                desc_ptr,
                sync_compile,
                orig,
            )
        }
    }

    #[test]
    fn lifo_state_slot_recycle_misses_and_returns_new_pso() {
        let table_cap = AtomicU32::new(1024);
        let table_ptr = AtomicUsize::new(0xDEAD_BEE0);
        let ds_fallback = AtomicU16::new(0);

        let blend_a = MockState { _hdr: 0, content_hash: 0x1111_2222_3333_4444 };
        let blend_b = MockState { _hdr: 0, content_hash: 0xAAAA_BBBB_CCCC_DDDD };
        let ds_a = MockState { _hdr: 0, content_hash: 0x5555_6666_7777_8888 };
        let rs_a = MockState { _hdr: 0, content_hash: 0x9999_0000_1111_2222 };
        let rs_b = MockState { _hdr: 0, content_hash: 0xCAFE_BABE_DEAD_F00D };

        let blend_tbl: [AtomicPtr<u8>; 4] = [const { AtomicPtr::new(std::ptr::null_mut()) }; 4];
        let ds_tbl: [AtomicPtr<u8>; 4] = [const { AtomicPtr::new(std::ptr::null_mut()) }; 4];
        let rs_tbl: [AtomicPtr<u8>; 4] = [const { AtomicPtr::new(std::ptr::null_mut()) }; 4];
        blend_tbl[1].store((&blend_a as *const MockState).cast::<u8>().cast_mut(), Ordering::Relaxed);
        ds_tbl[2].store((&ds_a as *const MockState).cast::<u8>().cast_mut(), Ordering::Relaxed);
        rs_tbl[3].store((&rs_a as *const MockState).cast::<u8>().cast_mut(), Ordering::Relaxed);

        let prog = MockProg { _pad0: 0, prog8: std::ptr::null(), _pad1: [0; 0x58], hash: 0x7777_8888_9999_AAAA };
        let desc = MockDesc {
            prog: (&prog as *const MockProg).cast(),
            extra: std::ptr::null(),
            blend_slot: 1,
            ds_slot: 2,
            rs_slot: 3,
            b15: 0x12,
            b16: 0x34,
            b17: 0x56,
            rtv_and_dsv: [1, 2, 3, 4, 5, 6, 7, 1],
        };

        let tables = GuestPsoTables {
            table_cap: table_cap.as_ptr(),
            table_ptr: table_ptr.as_ptr(),
            blend_tbl: blend_tbl.as_ptr().cast(),
            ds_tbl: ds_tbl.as_ptr().cast(),
            rs_tbl: rs_tbl.as_ptr().cast(),
            ds_fallback: ds_fallback.as_ptr(),
        };
        let pso_gen = AtomicU64::new(1);
        let was_nonempty = AtomicBool::new(false);
        let mut cache = PsoCache::new();
        let calls = Cell::new(0usize);

        let p1 = run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| {
            calls.set(calls.get() + 1);
            0x1000
        });
        assert_eq!(p1, 0x1000);
        assert_eq!(calls.get(), 1);

        let p2 = run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| {
            calls.set(calls.get() + 1);
            0x9999
        });
        assert_eq!(p2, 0x1000);
        assert_eq!(calls.get(), 1);

        blend_tbl[1].store((&blend_b as *const MockState).cast::<u8>().cast_mut(), Ordering::Relaxed);
        let p3 = run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| {
            calls.set(calls.get() + 1);
            0x2000
        });
        assert_eq!(p3, 0x2000, "LIFO blend slot reuse must NOT return stale PSO_A");
        assert_eq!(calls.get(), 2);

        rs_tbl[3].store((&rs_b as *const MockState).cast::<u8>().cast_mut(), Ordering::Relaxed);
        let p4 = run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| {
            calls.set(calls.get() + 1);
            0x3000
        });
        assert_eq!(p4, 0x3000, "LIFO rasterizer slot reuse must NOT return stale PSO");
        assert_eq!(calls.get(), 3);
    }

    #[test]
    fn exact_scarlett_state_slot_bounds_delegate_without_oob_read() {
        let table_cap = AtomicU32::new(1024);
        let table_ptr = AtomicUsize::new(0x1111_0000);
        let ds_fallback = AtomicU16::new((DS_TBL_CAP - 1) as u16);

        let blend = MockState { _hdr: 0, content_hash: 0x10 };
        let ds = MockState { _hdr: 0, content_hash: 0x20 };
        let rs = MockState { _hdr: 0, content_hash: 0x30 };
        let mut blend_tbl = vec![std::ptr::null::<u8>(); BLEND_TBL_CAP];
        let mut ds_tbl = vec![std::ptr::null::<u8>(); DS_TBL_CAP];
        let mut rs_tbl = vec![std::ptr::null::<u8>(); RS_TBL_CAP];
        blend_tbl[BLEND_TBL_CAP - 1] = (&blend as *const MockState).cast();
        ds_tbl[DS_TBL_CAP - 1] = (&ds as *const MockState).cast();
        rs_tbl[RS_TBL_CAP - 1] = (&rs as *const MockState).cast();

        let prog = MockProg { _pad0: 0, prog8: std::ptr::null(), _pad1: [0; 0x58], hash: 0x40 };
        let tables = GuestPsoTables {
            table_cap: table_cap.as_ptr(),
            table_ptr: table_ptr.as_ptr(),
            blend_tbl: blend_tbl.as_ptr(),
            ds_tbl: ds_tbl.as_ptr(),
            rs_tbl: rs_tbl.as_ptr(),
            ds_fallback: ds_fallback.as_ptr(),
        };
        let pso_gen = AtomicU64::new(1);
        let was_nonempty = AtomicBool::new(false);
        let mut cache = PsoCache::new();

        let max_valid = MockDesc {
            prog: (&prog as *const MockProg).cast(),
            extra: std::ptr::null(),
            blend_slot: (BLEND_TBL_CAP - 1) as u16,
            ds_slot: (DS_TBL_CAP - 1) as u16,
            rs_slot: (RS_TBL_CAP - 1) as u8,
            b15: 0, b16: 0, b17: 0,
            rtv_and_dsv: [0, 0, 0, 0, 0, 0, 0, 1],
        };
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &max_valid, |_, _| 0x4200), 0x4200);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &max_valid, |_, _| 0x9999), 0x4200);

        let oob_blend = MockDesc { blend_slot: BLEND_TBL_CAP as u16, ..max_valid };
        let oob_ds = MockDesc { ds_slot: DS_TBL_CAP as u16, ..max_valid };
        let oob_rs = MockDesc { rs_slot: RS_TBL_CAP as u8, ..max_valid };
        for (i, d) in [&oob_blend, &oob_ds, &oob_rs].into_iter().enumerate() {
            assert!(unsafe { tables.extract_key((d as *const MockDesc).cast(), 1) }.is_none(), "case {i}");
            assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, d, |_, _| 0x5000 + i), 0x5000 + i);
        }
        ds_fallback.store(DS_TBL_CAP as u16, Ordering::Relaxed);
        let oob_fb = MockDesc { rtv_and_dsv: [0; 8], ..max_valid };
        assert!(unsafe { tables.extract_key((&oob_fb as *const MockDesc).cast(), 1) }.is_none());
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &oob_fb, |_, _| 0x6000), 0x6000);
    }

    #[test]
    fn teardown_generation_invalidates_even_under_table_address_aba_and_concurrent_miss() {
        let table_cap = AtomicU32::new(1024);
        let table_ptr = AtomicUsize::new(0xABCD_0000);
        let ds_fallback = AtomicU16::new(0);

        let blend = MockState { _hdr: 0, content_hash: 0x101 };
        let ds = MockState { _hdr: 0, content_hash: 0x202 };
        let rs = MockState { _hdr: 0, content_hash: 0x303 };
        let blend_tbl = [(&blend as *const MockState).cast::<u8>()];
        let ds_tbl = [(&ds as *const MockState).cast::<u8>()];
        let rs_tbl = [(&rs as *const MockState).cast::<u8>()];

        let prog = MockProg { _pad0: 0, prog8: std::ptr::null(), _pad1: [0; 0x58], hash: 0x404 };
        let desc = MockDesc {
            prog: (&prog as *const MockProg).cast(),
            extra: std::ptr::null(),
            blend_slot: 0, ds_slot: 0, rs_slot: 0,
            b15: 0x05, b16: 0x06, b17: 0x07,
            rtv_and_dsv: [0; 8],
        };
        let tables = GuestPsoTables {
            table_cap: table_cap.as_ptr(),
            table_ptr: table_ptr.as_ptr(),
            blend_tbl: blend_tbl.as_ptr(),
            ds_tbl: ds_tbl.as_ptr(),
            rs_tbl: rs_tbl.as_ptr(),
            ds_fallback: ds_fallback.as_ptr(),
        };
        let pso_gen = AtomicU64::new(1);
        let was_nonempty = AtomicBool::new(false);
        let mut cache = PsoCache::new();

        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| 0xA001), 0xA001);

        bump_pso_gen(&pso_gen);
        bump_pso_gen(&pso_gen);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| 0xB002), 0xB002);

        bump_pso_gen(&pso_gen);
        let p3 = run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| {
            bump_pso_gen(&pso_gen);
            0xDEAD_F001
        });
        assert_eq!(p3, 0xDEAD_F001);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| 0xC003), 0xC003);

        table_cap.store(0, Ordering::Relaxed);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| 0), 0);
        table_cap.store(1024, Ordering::Relaxed);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| 0xD004), 0xD004);
    }

    #[test]
    fn custom_vtx_decl_and_null_state_entries_delegate_without_caching() {
        let table_cap = AtomicU32::new(1024);
        let table_ptr = AtomicUsize::new(0x1234_0000);
        let ds_fallback = AtomicU16::new(0);

        let blend = MockState { _hdr: 0, content_hash: 0x11 };
        let ds = MockState { _hdr: 0, content_hash: 0x22 };
        let rs = MockState { _hdr: 0, content_hash: 0x33 };
        let blend_tbl = [AtomicPtr::new((&blend as *const MockState).cast::<u8>().cast_mut())];
        let ds_tbl = [(&ds as *const MockState).cast::<u8>()];
        let rs_tbl = [(&rs as *const MockState).cast::<u8>()];

        let mut prog8_buf = [0u8; 0x60];
        prog8_buf[0x56] = 0x00;
        let prog = MockProg { _pad0: 0, prog8: prog8_buf.as_ptr(), _pad1: [0; 0x58], hash: 0x44 };
        let extra_dummy: u64 = 1;
        let mut desc = MockDesc {
            prog: (&prog as *const MockProg).cast(),
            extra: (&extra_dummy as *const u64).cast(),
            blend_slot: 0, ds_slot: 0, rs_slot: 0,
            b15: 0x81, b16: 0x02, b17: 0x03,
            rtv_and_dsv: [0, 0, 0, 0, 0, 0, 0, 1],
        };
        let tables = GuestPsoTables {
            table_cap: table_cap.as_ptr(),
            table_ptr: table_ptr.as_ptr(),
            blend_tbl: blend_tbl.as_ptr().cast(),
            ds_tbl: ds_tbl.as_ptr(),
            rs_tbl: rs_tbl.as_ptr(),
            ds_fallback: ds_fallback.as_ptr(),
        };
        let pso_gen = AtomicU64::new(1);
        let was_nonempty = AtomicBool::new(false);
        let mut cache = PsoCache::new();
        let calls = Cell::new(0usize);

        for expected in [0x5001, 0x5002] {
            let p = run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| {
                calls.set(calls.get() + 1);
                expected
            });
            assert_eq!(p, expected);
        }
        assert_eq!(calls.get(), 2);

        desc.extra = std::ptr::null();
        blend_tbl[0].store(std::ptr::null_mut(), Ordering::Relaxed);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| {
            calls.set(calls.get() + 1);
            0x6001
        }), 0x6001);
        assert_eq!(calls.get(), 3);

        blend_tbl[0].store((&blend as *const MockState).cast::<u8>().cast_mut(), Ordering::Relaxed);
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| {
            calls.set(calls.get() + 1);
            0x7001
        }), 0x7001);
        assert_eq!(calls.get(), 4);
        desc.b15 = 0x01;
        assert_eq!(run_prod_lookup(&tables, &pso_gen, &was_nonempty, &mut cache, &desc, |_, _| {
            calls.set(calls.get() + 1);
            0x9999
        }), 0x7001);
        assert_eq!(calls.get(), 4);
    }

    #[test]
    fn all_44_cas_sites_decode_cleanly_and_match_verified_templates() {
        assert_eq!(CAS_SITES.len(), 44);
        let (mut add_n, mut xadd_n, mut nocmp_n) = (0usize, 0usize, 0usize);
        for site in &CAS_SITES {
            assert_eq!(site.expected.len(), site.patch.len(), "len mismatch at {:#x}", site.lea_rva);
            assert!(site.delta == 0x0400_0000 || site.delta == -0x0400_0000);
            let mut dec_exp = Decoder::with_ip(64, site.expected, site.span_rva as u64, DecoderOptions::NONE);
            let mut exp_insns = Vec::new();
            while dec_exp.can_decode() {
                let ins = dec_exp.decode();
                assert!(!ins.is_invalid(), "invalid expected insn at {:#x}", site.lea_rva);
                exp_insns.push(ins);
            }
            let exp_cmpxchg = exp_insns
                .iter()
                .find(|i| i.mnemonic() == Mnemonic::Cmpxchg && i.has_lock_prefix())
                .expect("expected lock cmpxchg");
            let exp_lea = exp_insns
                .iter()
                .find(|i| i.mnemonic() == Mnemonic::Lea && i.ip() == site.lea_rva as u64)
                .expect("expected lea at lea_rva");
            let exp_jne = exp_insns.last().unwrap();
            assert_eq!(exp_jne.mnemonic(), Mnemonic::Jne);
            assert_eq!(
                exp_jne.near_branch_target(),
                site.lea_rva as u64,
                "jne must jump back to lea_rva at {:#x}",
                site.lea_rva
            );

            let mut dec_pat = Decoder::with_ip(64, site.patch, site.span_rva as u64, DecoderOptions::NONE);
            let mut pat_insns = Vec::new();
            while dec_pat.can_decode() {
                let ins = dec_pat.decode();
                assert!(!ins.is_invalid(), "invalid patch insn at {:#x}", site.lea_rva);
                pat_insns.push(ins);
            }
            match site.kind {
                CasPatchKind::DirectAdd => {
                    add_n += 1;
                    assert_eq!(pat_insns[0].mnemonic(), Mnemonic::Add);
                    assert!(pat_insns[0].has_lock_prefix());
                    assert_eq!(pat_insns[0].op0_kind(), OpKind::Memory);
                    assert_eq!(pat_insns[0].immediate32to64() as i32, site.delta);
                    assert!(pat_insns[1..].iter().all(|i| i.mnemonic() == Mnemonic::Nop));
                }
                CasPatchKind::XaddFull => {
                    xadd_n += 1;
                    assert_eq!(pat_insns[0].mnemonic(), Mnemonic::Mov);
                    assert_eq!(pat_insns[0].op0_register(), Register::EAX);
                    assert_eq!(pat_insns[0].immediate32() as i32, site.delta);
                    assert_eq!(pat_insns[1].mnemonic(), Mnemonic::Xadd);
                    assert!(pat_insns[1].has_lock_prefix());
                    assert_eq!(pat_insns[1].op1_register(), Register::EAX);
                    assert_eq!(pat_insns[2].mnemonic(), Mnemonic::Mov);
                    assert_eq!(pat_insns[2].op0_register(), Register::ECX);
                    assert_eq!(pat_insns[2].op1_register(), Register::EAX);
                    assert_eq!(pat_insns[3].mnemonic(), Mnemonic::Lea);
                    assert_eq!(pat_insns[4].mnemonic(), Mnemonic::Cmp);
                    assert_eq!(pat_insns[4].op0_register(), Register::ECX);
                    assert_eq!(pat_insns[4].op1_register(), Register::EAX);
                    assert!(pat_insns[5..].iter().all(|i| i.mnemonic() == Mnemonic::Nop));
                }
                CasPatchKind::XaddNoCmp => {
                    nocmp_n += 1;
                    assert_eq!(site.lea_rva, 0x0325_B229);
                    assert_eq!(pat_insns[0].mnemonic(), Mnemonic::Mov);
                    assert_eq!(pat_insns[0].op0_register(), Register::EAX);
                    assert_eq!(pat_insns[1].mnemonic(), Mnemonic::Xadd);
                    assert!(pat_insns[1].has_lock_prefix());
                    assert_eq!(pat_insns[2].mnemonic(), Mnemonic::Mov);
                    assert_eq!(pat_insns[3].mnemonic(), Mnemonic::Lea);
                    assert!(pat_insns[4..].iter().all(|i| i.mnemonic() == Mnemonic::Nop));
                }
            }
            let pat_atomic = match site.kind {
                CasPatchKind::DirectAdd => &pat_insns[0],
                CasPatchKind::XaddFull | CasPatchKind::XaddNoCmp => &pat_insns[1],
            };
            assert_eq!(pat_atomic.memory_base(), exp_cmpxchg.memory_base(), "mem base mismatch at {:#x}", site.lea_rva);
            assert_eq!(pat_atomic.memory_index(), exp_cmpxchg.memory_index(), "mem index mismatch at {:#x}", site.lea_rva);
            assert_eq!(pat_atomic.memory_index_scale(), exp_cmpxchg.memory_index_scale(), "mem scale mismatch at {:#x}", site.lea_rva);
            assert_eq!(pat_atomic.memory_displacement64(), exp_cmpxchg.memory_displacement64(), "mem disp mismatch at {:#x}", site.lea_rva);
            if matches!(site.kind, CasPatchKind::XaddFull | CasPatchKind::XaddNoCmp) {
                let pat_lea = &pat_insns[3];
                assert_eq!(pat_lea.op0_register(), exp_lea.op0_register(), "lea dst reg mismatch at {:#x}", site.lea_rva);
                assert_eq!(pat_lea.memory_displacement64(), exp_lea.memory_displacement64(), "lea disp mismatch at {:#x}", site.lea_rva);
            }
        }
        assert_eq!((add_n, xadd_n, nocmp_n), (12, 31, 1));
    }

    #[test]
    fn sync_compile_bypasses_pso_cache_and_verify_mode_detects_parity() {
        let table_cap = AtomicU32::new(64);
        let table_ptr = AtomicUsize::new(0x1000_0000);
        let ds_fallback = AtomicU16::new(0);
        let blend = MockState { _hdr: 0, content_hash: 0xAA };
        let ds = MockState { _hdr: 0, content_hash: 0xBB };
        let rs = MockState { _hdr: 0, content_hash: 0xCC };
        let blend_tbl = [(&blend as *const MockState).cast::<u8>()];
        let ds_tbl = [(&ds as *const MockState).cast::<u8>()];
        let rs_tbl = [(&rs as *const MockState).cast::<u8>()];
        let prog = MockProg { _pad0: 0, prog8: std::ptr::null(), _pad1: [0; 0x58], hash: 0xDD };
        let desc = MockDesc {
            prog: (&prog as *const MockProg).cast(),
            extra: std::ptr::null(),
            blend_slot: 0,
            ds_slot: 0,
            rs_slot: 0,
            b15: 0,
            b16: 0,
            b17: 0,
            rtv_and_dsv: [0; 8],
        };
        let tables = GuestPsoTables {
            table_cap: table_cap.as_ptr(),
            table_ptr: table_ptr.as_ptr(),
            blend_tbl: blend_tbl.as_ptr(),
            ds_tbl: ds_tbl.as_ptr(),
            rs_tbl: rs_tbl.as_ptr(),
            ds_fallback: ds_fallback.as_ptr(),
        };
        let pso_gen = AtomicU64::new(1);
        let was_nonempty = AtomicBool::new(false);
        let mut cache = PsoCache::new();
        let calls = Cell::new(0usize);

        let s1 = run_prod_lookup_opts(&tables, &pso_gen, &was_nonempty, false, &mut cache, &desc, 1, |_, sc| {
            assert_eq!(sc, 1);
            calls.set(calls.get() + 1);
            0x5501
        });
        assert_eq!(s1, 0x5501);
        assert_eq!(calls.get(), 1);

        let a1 = run_prod_lookup_opts(&tables, &pso_gen, &was_nonempty, false, &mut cache, &desc, 0, |_, sc| {
            assert_eq!(sc, 0);
            calls.set(calls.get() + 1);
            0x4401
        });
        assert_eq!(a1, 0x4401);
        assert_eq!(calls.get(), 2);

        let s2 = run_prod_lookup_opts(&tables, &pso_gen, &was_nonempty, false, &mut cache, &desc, 1, |_, sc| {
            assert_eq!(sc, 1);
            calls.set(calls.get() + 1);
            0x5502
        });
        assert_eq!(s2, 0x5502);
        assert_eq!(calls.get(), 3);

        let ok_before = PSO_PARITY_OK.load(Ordering::Relaxed);
        let mis_before = PSO_PARITY_MISMATCH.load(Ordering::Relaxed);
        let v_ok = run_prod_lookup_opts(&tables, &pso_gen, &was_nonempty, true, &mut cache, &desc, 0, |_, _| 0x4401);
        assert_eq!(v_ok, 0x4401);
        assert_eq!(PSO_PARITY_OK.load(Ordering::Relaxed), ok_before + 1);

        let v_mis = run_prod_lookup_opts(&tables, &pso_gen, &was_nonempty, true, &mut cache, &desc, 0, |_, _| 0x9999);
        assert_eq!(v_mis, 0x9999);
        assert_eq!(PSO_PARITY_MISMATCH.load(Ordering::Relaxed), mis_before + 1);

        let gen_before_empty = load_pso_gen(&pso_gen);
        table_cap.store(0, Ordering::Release);
        let s_empty = run_prod_lookup_opts(&tables, &pso_gen, &was_nonempty, false, &mut cache, &desc, 1, |_, sc| {
            assert_eq!(sc, 1);
            0x5503
        });
        assert_eq!(s_empty, 0x5503);
        assert!(!was_nonempty.load(Ordering::Acquire));
        assert!(load_pso_gen(&pso_gen) > gen_before_empty);

        table_cap.store(64, Ordering::Release);
        let a_after = run_prod_lookup_opts(&tables, &pso_gen, &was_nonempty, false, &mut cache, &desc, 0, |_, sc| {
            assert_eq!(sc, 0);
            0x6601
        });
        assert_eq!(a_after, 0x6601);
    }

    #[test]
    fn nested_lookup_and_concurrent_teardown_never_panic_or_return_stale() {
        let table_cap = AtomicU32::new(128);
        let table_ptr = AtomicUsize::new(0x2000_0000);
        let ds_fallback = AtomicU16::new(0);
        let blend = MockState { _hdr: 0, content_hash: 0x101 };
        let ds = MockState { _hdr: 0, content_hash: 0x202 };
        let rs = MockState { _hdr: 0, content_hash: 0x303 };
        let blend_tbl = [(&blend as *const MockState).cast::<u8>()];
        let ds_tbl = [(&ds as *const MockState).cast::<u8>()];
        let rs_tbl = [(&rs as *const MockState).cast::<u8>()];
        let prog = MockProg { _pad0: 0, prog8: std::ptr::null(), _pad1: [0; 0x58], hash: 0x404 };
        let desc = MockDesc {
            prog: (&prog as *const MockProg).cast(),
            extra: std::ptr::null(),
            blend_slot: 0,
            ds_slot: 0,
            rs_slot: 0,
            b15: 0,
            b16: 0,
            b17: 0,
            rtv_and_dsv: [0; 8],
        };
        let tables = GuestPsoTables {
            table_cap: table_cap.as_ptr(),
            table_ptr: table_ptr.as_ptr(),
            blend_tbl: blend_tbl.as_ptr(),
            ds_tbl: ds_tbl.as_ptr(),
            rs_tbl: rs_tbl.as_ptr(),
            ds_fallback: ds_fallback.as_ptr(),
        };
        let pso_gen = AtomicU64::new(1);
        let was_nonempty = AtomicBool::new(false);
        let desc_ptr = (&desc as *const MockDesc).cast::<u8>();

        let outer = unsafe {
            pso_lookup_with(&tables, &pso_gen, &was_nonempty, false, &mut TlsPsoCache, desc_ptr, 0, |d, sc| {
                let inner = pso_lookup_with(&tables, &pso_gen, &was_nonempty, false, &mut TlsPsoCache, d, sc, |_, _| 0x7777);
                assert_eq!(inner, 0x7777);
                0x8888
            })
        };
        assert_eq!(outer, 0x8888);

        struct SyncPtr<T>(*const T);
        unsafe impl<T> Send for SyncPtr<T> {}
        unsafe impl<T> Sync for SyncPtr<T> {}
        let t_ptr = SyncPtr(&tables);
        let d_ptr = SyncPtr(desc_ptr);
        let g_ptr = SyncPtr(&pso_gen);
        let w_ptr = SyncPtr(&was_nonempty);
        let stop = AtomicBool::new(false);
        let s_ptr = SyncPtr(&stop);

        let start_barrier = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for _ in 0..3 {
                let (t_ref, d_ref, g_ref, w_ref, s_ref, bar) =
                    (&t_ptr, &d_ptr, &g_ptr, &w_ptr, &s_ptr, &start_barrier);
                scope.spawn(move || {
                    let tables = unsafe { &*t_ref.0 };
                    let pso_gen = unsafe { &*g_ref.0 };
                    let was_nonempty = unsafe { &*w_ref.0 };
                    let stop = unsafe { &*s_ref.0 };
                    bar.wait();
                    let mut iters = 0usize;
                    while iters == 0 || !stop.load(Ordering::Acquire) {
                        let gen_before = load_pso_gen(pso_gen);
                        let got = unsafe {
                            pso_lookup_with(tables, pso_gen, was_nonempty, false, &mut TlsPsoCache, d_ref.0, 0, |_, _| {
                                (load_pso_gen(pso_gen) as usize) | 0x1_0000
                            })
                        };
                        let returned_gen = (got & !0x1_0000) as u64;
                        assert!(
                            returned_gen >= gen_before,
                            "stale cached generation returned under concurrent teardown: returned={returned_gen} < before={gen_before}"
                        );
                        iters += 1;
                    }
                    assert!(iters > 0);
                });
            }
            start_barrier.wait();
            for _ in 0..500 {
                bump_pso_gen(&pso_gen);
                std::thread::yield_now();
            }
            stop.store(true, Ordering::Release);
        });
        let final_gen = load_pso_gen(&pso_gen);
        let post = unsafe {
            pso_lookup_with(&tables, &pso_gen, &was_nonempty, false, &mut TlsPsoCache, desc_ptr, 0, |_, _| {
                (load_pso_gen(&pso_gen) as usize) | 0x1_0000
            })
        };
        assert_eq!((post & !0x1_0000) as u64, final_gen);
    }

    #[test]
    fn cas_interior_branch_checker_rejects_external_jump_into_span() {
        let site = &CAS_SITES[0];
        let sec_rva = site.span_rva as u32;
        let mut sec = site.expected.to_vec();
        let jmp_ip = site.span_rva + sec.len();
        let target = site.span_rva + 3;
        let rel32 = (target as isize - (jmp_ip as isize + 5)) as i32;
        sec.push(0xE9);
        sec.extend_from_slice(&rel32.to_le_bytes());

        let clean_end = sec_rva + site.expected.len() as u32;
        assert!(
            verify_cas_spans_no_interior_targets(
                &[(sec_rva, &sec)],
                &[(sec_rva, clean_end, 0)],
                &[],
                std::slice::from_ref(site),
            )
            .is_ok()
        );

        let full_end = sec_rva + sec.len() as u32;
        assert!(
            verify_cas_spans_no_interior_targets(
                &[(sec_rva, &sec)],
                &[(sec_rva, clean_end, 0), (clean_end, full_end, 0)],
                &[],
                std::slice::from_ref(site),
            )
            .is_err()
        );
    }

    fn every_function_decoded(
        code_sections: &[(u32, &[u8])],
        pdata_entries: &[(u32, u32, u32)],
        spans: &[PatchSpan],
    ) -> Result<(), String> {
        let hits_interior = |target: u64, source: Option<u64>| {
            let at = spans.partition_point(|s| s.1 <= target);
            spans.get(at).filter(|s| target > s.0 && target < s.1).and_then(|&(s0, s1, own_edge)| {
                let own = source.is_some_and(|source| own_edge == Some((source, target)));
                (!own).then_some((s0, s1))
            })
        };
        for &(rva, bytes) in code_sections {
            for &(start, end, _) in pdata_entries {
                if start >= rva && end as usize <= rva as usize + bytes.len() {
                    let function = &bytes[(start - rva) as usize..(end - rva) as usize];
                    branches_stay_out(function, start, &hits_interior)?;
                }
            }
        }
        Ok(())
    }

    #[test]
    fn a_branch_into_a_patch_is_found_from_any_function_as_when_all_are_decoded() {
        const RVA: u32 = 0x4000;
        const FUNCTION: u32 = 0x120;
        const FUNCTIONS: u32 = 300;
        let span = |k: u32, from: u32, to: u32| {
            let start = u64::from(RVA + k * FUNCTION);
            (start + u64::from(from), start + u64::from(to), Some((start + u64::from(to) - 2, start + u64::from(from) + 12)))
        };
        let mut spans = [span(200, 0, 0x20), span(40, 0x70, 0x90), span(41, 0x100, 0x120)];
        let functions: Vec<_> = (0..FUNCTIONS).map(|k| (RVA + k * FUNCTION, RVA + (k + 1) * FUNCTION, 0)).collect();
        let mut quiet = vec![0x90; (FUNCTIONS * FUNCTION) as usize];
        for k in 0..FUNCTIONS {
            let start = (k * FUNCTION) as usize;
            let to = ((k * 7919) % FUNCTIONS) as i32 * FUNCTION as i32;
            quiet[start + 0x40] = 0xE8;
            quiet[start + 0x41..start + 0x45].copy_from_slice(&(to - (start as i32 + 0x45)).to_le_bytes());
            quiet[start + 0xE0] = 0xC3;
        }
        let mut both = |code: &[u8]| {
            let found = verify_spans_no_interior_targets(&[(RVA, code)], &functions, &[], &mut spans);
            assert_eq!(found, every_function_decoded(&[(RVA, code)], &functions, &spans));
            found
        };
        assert_eq!(both(&quiet), Ok(()));

        let long: [&[u8]; 3] = [&[0xE8], &[0xE9], &[0x0F, 0x84]];
        for from in [0, 3, 39, 40, 41, 199, 200, 201, FUNCTIONS - 1] {
            for (opcode, target) in long.iter().flat_map(|o| [(o, 200 * FUNCTION + 5), (o, 40 * FUNCTION + 0x8F)]) {
                let mut code = quiet.clone();
                let at = (from * FUNCTION + 0xB0) as usize;
                let end = at + opcode.len() + 4;
                code[at..at + opcode.len()].copy_from_slice(opcode);
                code[end - 4..end].copy_from_slice(&(target as i32 - end as i32).to_le_bytes());
                assert!(both(&code).is_err(), "from function {from} to {target:#x}");
            }
        }
        for (at, target) in [(39 * FUNCTION + 0x11E, 40 * FUNCTION + 0x71), (42 * FUNCTION, 41 * FUNCTION + 0x101), (201 * FUNCTION, 200 * FUNCTION + 0x1F)] {
            let distance = target as i32 - (at as i32 + 2);
            let mut code = quiet.clone();
            code[at as usize..at as usize + 2].copy_from_slice(&[0xEB, distance as i8 as u8]);
            assert_eq!(both(&code).is_err(), i8::try_from(distance).is_ok(), "from {at:#x} to {target:#x}");
        }
        let mut own = quiet.clone();
        let at = (200 * FUNCTION + 0x1E) as usize;
        own[at..at + 2].copy_from_slice(&[0x75, (12 - 0x20_i32) as u8]);
        assert_eq!(both(&own), Ok(()));
        own[at + 1] += 1;
        assert!(both(&own).is_err());
    }

    #[test]
    fn the_first_refusal_in_the_order_of_the_functions_is_the_one_given() {
        let functions: Vec<usize> = (0..5 * FUNCTIONS_OF_A_THREAD).collect();
        let refused = |from: usize| {
            in_order(&functions, |part| match part.iter().find(|&&f| f >= from && f % 1000 == 7) {
                Some(first) => Err(first.to_string()),
                None => Ok(()),
            })
        };
        for (from, first) in [(0, "7"), (40_000, "40007"), (100_008, "101007"), (163_000, "163007")] {
            assert_eq!(refused(from), Err(first.to_owned()));
        }
        assert_eq!(refused(usize::MAX), Ok(()));
    }

    #[test]
    #[ignore = "requires COROQ_NATIVE_JOBS_TEST_IMAGE pointing at the retail image"]
    fn the_whole_retail_image_is_searched_alike() {
        use std::time::Instant;
        let (file, info) = test_image::retail_image();
        let image = test_image::TitleImage::whole(&file, &info);
        let started = Instant::now();
        let found = verify_image_cas_targets(image.base(), &info);
        let searched = started.elapsed();
        let started = Instant::now();
        let decoded = verify_image_patch_targets(image.base(), &info, |code, pdata, _| {
            let mut spans: Vec<PatchSpan> = CAS_SITES
                .iter()
                .map(|s| {
                    let end = (s.span_rva + s.expected.len()) as u64;
                    (s.span_rva as u64, end, Some((end - 2, s.lea_rva as u64)))
                })
                .collect();
            spans.sort_unstable_by_key(|s| s.0);
            println!("{} functions", pdata.len());
            every_function_decoded(code, pdata, &spans)
        });
        println!("patch targets: searched in {searched:.1?}, all decoded in {:.1?}", started.elapsed());
        assert_eq!(found, decoded);
        assert_eq!(found, Ok(()));

        let threads = coroq_game::hooks::find_build_hooks(TITLE_IMAGE_BLAKE3).and_then(|h| h.subrender).unwrap();
        let moved: Vec<coroq_loader::Moved> = threads
            .tables
            .iter()
            .map(|t| coroq_loader::Moved {
                rva: t.rva as u32,
                len: t.len as u32,
                room: t.len as u32,
                sites: coroq_loader::Sites::Searched(t.sites),
                extra: t.extra,
                fields: t.fields,
                subtracting: &[],
            })
            .collect();
        let started = Instant::now();
        let homes = unsafe { coroq_loader::move_data(image.base(), &moved) }.unwrap();
        println!("{} arrays moved in {:.1?}", homes.len(), started.elapsed());
        assert_eq!(homes.len(), moved.len());
        let started = Instant::now();
        assert!(unsafe { coroq_loader::function_ends(image.base(), &[CAS_SITES[0].span_rva as u32]) }.len() == 1);
        println!("one function's end found in {:.1?}", started.elapsed());
    }

    #[test]
    fn all_44_cas_sites_execute_with_identical_memory_registers_and_flags() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree,
        };

        #[repr(C)]
        #[derive(Default, Debug, PartialEq, Eq)]
        struct ExecOut {
            eax: u32,
            ecx: u32,
            edx: u32,
            r8d: u32,
            eflags: u64,
        }

        fn gpr_code(reg: Register) -> u8 {
            match reg {
                Register::RAX => 0,
                Register::RCX => 1,
                Register::RDX => 2,
                Register::RBX => 3,
                Register::RBP => 5,
                Register::RSI => 6,
                Register::RDI => 7,
                Register::R8 => 8,
                Register::R9 => 9,
                Register::R10 => 10,
                Register::R11 => 11,
                Register::R12 => 12,
                Register::R13 => 13,
                Register::R14 => 14,
                Register::R15 => 15,
                other => panic!("unexpected base register {other:?}"),
            }
        }

        fn emit_mov_r64_imm64(buf: &mut Vec<u8>, code: u8, val: u64) {
            buf.push(0x48 | ((code >> 3) & 1));
            buf.push(0xB8 + (code & 7));
            buf.extend_from_slice(&val.to_le_bytes());
        }

        fn run_snippet(
            rwx: *mut u8,
            snippet: &[u8],
            base_reg: Register,
            base_val: u64,
            init_ecx: u32,
        ) -> ExecOut {
            let mut code = Vec::with_capacity(128 + snippet.len());
            code.extend_from_slice(&[
                0x53, 0x55, 0x56, 0x57,
                0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57,
                0x51,
            ]);
            emit_mov_r64_imm64(&mut code, 0, 0xDEAD_BEEF);
            emit_mov_r64_imm64(&mut code, 1, u64::from(init_ecx));
            emit_mov_r64_imm64(&mut code, 2, 0x3333_4444);
            emit_mov_r64_imm64(&mut code, 8, 0x5555_6666);
            let bc = gpr_code(base_reg);
            assert!(
                !matches!(bc, 0 | 1 | 2 | 8),
                "base_reg {base_reg:?} collided with CAS scratch reg"
            );
            emit_mov_r64_imm64(&mut code, bc, base_val);

            code.extend_from_slice(snippet);

            code.extend_from_slice(&[
                0x9C,
                0x41, 0x5B,
                0x41, 0x5A,
                0x41, 0x89, 0x02,
                0x41, 0x89, 0x4A, 0x04,
                0x41, 0x89, 0x52, 0x08,
                0x45, 0x89, 0x42, 0x0C,
                0x4D, 0x89, 0x5A, 0x10,
                0x41, 0x5F, 0x41, 0x5E, 0x41, 0x5D, 0x41, 0x5C,
                0x5F, 0x5E, 0x5D, 0x5B,
                0xC3,
            ]);
            assert!(code.len() <= 4096);
            unsafe {
                std::ptr::copy_nonoverlapping(code.as_ptr(), rwx, code.len());
                let func: extern "C" fn(*mut ExecOut) = std::mem::transmute(rwx);
                let mut out = ExecOut::default();
                func(&mut out);
                out
            }
        }

        let rwx = unsafe {
            VirtualAlloc(std::ptr::null(), 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE)
        } as *mut u8;
        assert!(!rwx.is_null(), "VirtualAlloc RWX failed");

        let mut backing = vec![0u8; 0x20000];
        const ARITH_FLAGS_MASK: u64 = 0x08D5;
        let test_vals: [u32; 5] = [0x0000_0000, 0x1234_5678, 0xFC00_0000, 0x7FFF_FFFF, 0xFFFF_FFFF];

        for site in &CAS_SITES {
            let mut dec = Decoder::with_ip(64, site.expected, site.span_rva as u64, DecoderOptions::NONE);
            let mut insns = Vec::new();
            while dec.can_decode() {
                insns.push(dec.decode());
            }
            let cmpxchg = insns
                .iter()
                .find(|i| i.mnemonic() == Mnemonic::Cmpxchg && i.has_lock_prefix())
                .unwrap();
            let lea = insns
                .iter()
                .find(|i| i.mnemonic() == Mnemonic::Lea && i.ip() == site.lea_rva as u64)
                .unwrap();
            let base_reg = cmpxchg.memory_base();
            let disp = cmpxchg.memory_displacement64() as usize;
            assert!(disp + 4 <= backing.len(), "disp {disp:#x} too large for test buffer");
            let base_val = backing.as_ptr() as u64;

            for &init in &test_vals {
                backing[disp..disp + 4].copy_from_slice(&init.to_le_bytes());
                let out_exp = run_snippet(rwx, site.expected, base_reg, base_val, init);
                let mem_exp = u32::from_le_bytes(backing[disp..disp + 4].try_into().unwrap());

                backing[disp..disp + 4].copy_from_slice(&init.to_le_bytes());
                let out_pat = run_snippet(rwx, site.patch, base_reg, base_val, init);
                let mem_pat = u32::from_le_bytes(backing[disp..disp + 4].try_into().unwrap());

                let expected_mem = init.wrapping_add(site.delta as u32);
                assert_eq!(mem_exp, expected_mem, "exp mem wrong at {:#x} init={init:#x}", site.lea_rva);
                assert_eq!(mem_pat, expected_mem, "pat mem mismatch at {:#x} init={init:#x}", site.lea_rva);

                if matches!(site.kind, CasPatchKind::XaddFull | CasPatchKind::XaddNoCmp) {
                    assert_eq!(out_pat.eax, out_exp.eax, "EAX mismatch at {:#x} init={init:#x}", site.lea_rva);
                    assert_eq!(out_pat.ecx, out_exp.ecx, "ECX mismatch at {:#x} init={init:#x}", site.lea_rva);
                    match lea.op0_register() {
                        Register::EDX => assert_eq!(out_pat.edx, out_exp.edx, "EDX mismatch at {:#x}", site.lea_rva),
                        Register::R8D => assert_eq!(out_pat.r8d, out_exp.r8d, "R8D mismatch at {:#x}", site.lea_rva),
                        other => panic!("unexpected lea dst {other:?} at {:#x}", site.lea_rva),
                    }
                }
                if site.kind == CasPatchKind::XaddFull {
                    assert_eq!(
                        out_pat.eflags & ARITH_FLAGS_MASK,
                        out_exp.eflags & ARITH_FLAGS_MASK,
                        "EFLAGS mismatch at {:#x} init={init:#x}",
                        site.lea_rva
                    );
                }
            }
        }

        unsafe { VirtualFree(rwx.cast(), 0, MEM_RELEASE) };
    }

    #[test]
    fn fast_tanf_matches_f32_tan_within_1_ulp() {
        let mut max_ulp: u32 = 0;
        let mut samples: Vec<f32> = Vec::with_capacity(200_000);
        for i in -100_000i32..=100_000 {
            samples.push((i as f32) * 0.000_137);
        }
        for k in [-3i32, -1, 1, 3, 101, 50_001] {
            let pole = (k as f64 * std::f64::consts::FRAC_PI_2) as f32;
            let base_bits = pole.to_bits();
            for d in -20i32..=20 {
                samples.push(f32::from_bits(base_bits.wrapping_add(d as u32)));
            }
        }
        samples.extend([0.0f32, -0.0, 1e-30, -1e-30, f32::MIN_POSITIVE, -f32::MIN_POSITIVE, 99_999.5, -99_999.5]);
        for x in samples {
            let got = fast_tanf_core(x);
            let want = x.tan();
            if want == 0.0 && got == 0.0 {
                continue;
            }
            assert_eq!(got.is_sign_negative(), want.is_sign_negative(), "sign mismatch at x={x}");
            let ulp = got.to_bits().abs_diff(want.to_bits());
            if ulp > max_ulp {
                max_ulp = ulp;
            }
            assert!(ulp <= 1, "x={x}: got={got} ({:#x}) want={want} ({:#x}) ulp={ulp}", got.to_bits(), want.to_bits());
        }
        assert!(max_ulp <= 1);
    }
}
