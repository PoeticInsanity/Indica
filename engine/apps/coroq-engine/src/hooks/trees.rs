// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use coroq_game::hooks::GuestFunction;
use coroq_hle::settings::trees;
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const SETUP: GuestFunction = GuestFunction {
    rva: 0x529_0580,
    entry: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54],
    rip_relative: &[],
};
const SETUP_REST: [u8; 8] = [0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38];
const LOD_READ: (usize, [u8; 13]) = (0x529_0688, [0xC4, 0xE1, 0xFA, 0x2C, 0x4B, 0x60, 0x66, 0x89, 0x8E, 0x88, 0x00, 0x00, 0x00]);
const INSTANCES_READ: (usize, [u8; 15]) =
    (0x529_06B3, [0xC4, 0xE1, 0xFA, 0x2C, 0x8B, 0x68, 0x01, 0x00, 0x00, 0x89, 0x8E, 0xE8, 0x00, 0x00, 0x00]);

const DEF_LOD: usize = 0x60;
const DEF_INSTANCES: usize = 0x168;
const FARTHEST: f32 = 32_767.0;

const RECORD_POOL: usize = 0x8F2_37C8;
const POOL_READ: (usize, [u8; 7]) = (0x4F3_FADC, [0x48, 0x8B, 0x0D, 0xE5, 0x3C, 0xFE, 0x03]);
const POOL_HEAD: usize = 0x28;
const POOL_STRIDE: usize = 48;
const POOL_MOST: u32 = 0x1_FFFF;
const HOLD: f32 = 0.70;
const RESUME: f32 = 0.55;
const EVERY_MS: u64 = 250;

const HOLD_LARGER: f32 = 0.45;
const RESUME_LARGER: f32 = 0.35;
const LARGER_FROM: u32 = 60_000;
const FARTHEST_WITHOUT: f32 = 1.5;

static CAP: AtomicU32 = AtomicU32::new(0x7F80_0000);

fn thresholds(count: u32) -> (f32, f32) {
    if count >= LARGER_FROM { (HOLD_LARGER, RESUME_LARGER) } else { (HOLD, RESUME) }
}

fn scale_within(scale: f32, pool: u32, cap: f32) -> f32 {
    let cap = if pool >= LARGER_FROM { cap } else { FARTHEST_WITHOUT };
    scale.min(cap)
}

fn scale_now() -> f32 {
    scale_within(
        f32::from_bits(SCALE.load(Ordering::Relaxed)),
        super::record_pools::record48_count(),
        f32::from_bits(CAP.load(Ordering::Relaxed)),
    )
}

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static SCALE: AtomicU32 = AtomicU32::new(0x3F80_0000);
static BATCHES: AtomicU64 = AtomicU64::new(0);
static KEPT: AtomicU64 = AtomicU64::new(0);
static RESTORED: AtomicU64 = AtomicU64::new(0);
static CAPPED_SAID: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Scaled {
    lod: u32,
    instances: u32,
    map_lod: u32,
    map_instances: u32,
}

static DONE: Mutex<Option<HashMap<usize, Scaled>>> = Mutex::new(None);

fn scaled(lod: f32, instances: f32, scale: f32) -> Option<(f32, Option<f32>)> {
    if !(lod.is_finite() && lod > 0.0) {
        return None;
    }
    let far = |d: f32| (d * scale).min(FARTHEST.max(d));
    Some((far(lod), (instances.is_finite() && instances > 0.0).then(|| far(instances))))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Plan {
    Keep,
    Scale(f32, Option<f32>),
    Restore(f32, f32),
    Held,
}

fn plan(lod: f32, instances: f32, scale: f32, before: Option<Scaled>, held: bool) -> Plan {
    let ours = before.filter(|b| b.lod == lod.to_bits() && b.instances == instances.to_bits());
    match (ours, held) {
        (Some(_), false) => Plan::Keep,
        (Some(b), true) => Plan::Restore(f32::from_bits(b.map_lod), f32::from_bits(b.map_instances)),
        (None, held) => match scaled(lod, instances, scale) {
            None => Plan::Keep,
            Some(_) if held => Plan::Held,
            Some((lod, instances)) => Plan::Scale(lod, instances),
        },
    }
}

fn counted(counter: &AtomicU64) -> Option<u64> {
    let n = counter.fetch_add(1, Ordering::Relaxed) + 1;
    (n <= 3 || n.is_power_of_two()).then_some(n)
}

unsafe fn scale_definition(def: usize, held: bool) {
    let (lod_at, instances_at) = ((def + DEF_LOD) as *mut f32, (def + DEF_INSTANCES) as *mut f32);
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    let map = done.get_or_insert_with(HashMap::new);
    let (lod, instances) = unsafe { (lod_at.read_unaligned(), instances_at.read_unaligned()) };
    let scale = scale_now();
    match plan(lod, instances, scale, map.get(&def).copied(), held) {
        Plan::Keep => {}
        Plan::Scale(new_lod, new_instances) => {
            let new_instances = new_instances.unwrap_or(instances);
            unsafe {
                lod_at.write_unaligned(new_lod);
                instances_at.write_unaligned(new_instances);
            }
            let left = Scaled {
                lod: new_lod.to_bits(),
                instances: new_instances.to_bits(),
                map_lod: lod.to_bits(),
                map_instances: instances.to_bits(),
            };
            map.insert(def, left);
            drop(done);
            if let Some(n) = counted(&BATCHES) {
                tracing::info!(
                    "trees: {n} batch definitions scaled (the latest: LOD {lod} -> {new_lod} m, instances {instances} -> {new_instances} m)"
                );
            }
        }
        Plan::Restore(map_lod, map_instances) => {
            unsafe {
                lod_at.write_unaligned(map_lod);
                instances_at.write_unaligned(map_instances);
            }
            map.remove(&def);
            drop(done);
            if let Some(n) = counted(&RESTORED) {
                tracing::info!(
                    "trees: {n} batch definitions given their map's distances back while the record pool is held (the latest: LOD {lod} -> {map_lod} m)"
                );
            }
        }
        Plan::Held => {
            drop(done);
            if let Some(n) = counted(&KEPT) {
                tracing::info!("trees: {n} batches set up with the map's distances while the record pool is held");
            }
        }
    }
}

struct Pool {
    at: AtomicUsize,
    held: AtomicBool,
    read_at: AtomicU64,
    share: AtomicU32,
    most: AtomicU32,
    count: AtomicU32,
    holds: AtomicU64,
    flags: Mutex<Vec<u8>>,
}

static POOL: Pool = Pool {
    at: AtomicUsize::new(0),
    held: AtomicBool::new(false),
    read_at: AtomicU64::new(0),
    share: AtomicU32::new(0),
    most: AtomicU32::new(0),
    count: AtomicU32::new(0),
    holds: AtomicU64::new(0),
    flags: Mutex::new(Vec::new()),
};

fn start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

pub(super) fn read_into(address: usize, into: &mut [u8]) -> bool {
    let mut done = 0;
    let ok = unsafe {
        ReadProcessMemory(GetCurrentProcess(), address as *const _, into.as_mut_ptr().cast(), into.len(), &mut done)
    };
    ok != 0 && done == into.len()
}

fn pool_taken(at: usize, flags: &mut Vec<u8>) -> Option<(u32, u32)> {
    let mut word = [0; 8];
    if !read_into(at, &mut word) {
        return None;
    }
    let pool = usize::from_le_bytes(word);
    let mut head = [0; POOL_HEAD];
    if pool == 0 || !read_into(pool, &mut head) {
        return None;
    }
    let flags_at = usize::from_le_bytes(head[0..8].try_into().ok()?);
    let stride = u32::from_le_bytes(head[0x20..0x24].try_into().ok()?);
    let count = u32::from_le_bytes(head[0x24..0x28].try_into().ok()?);
    if flags_at == 0 || stride as usize != POOL_STRIDE || count == 0 || count > POOL_MOST {
        return None;
    }
    flags.resize(count as usize, 0);
    if !read_into(flags_at, flags) {
        return None;
    }
    Some((count, flags.iter().filter(|f| *f & 1 != 0).count() as u32))
}

fn holds(was: bool, share: f32, (hold, resume): (f32, f32)) -> bool {
    if was { share >= resume } else { share >= hold }
}

impl Pool {
    fn held(&self) -> bool {
        let at = self.at.load(Ordering::Relaxed);
        if at == 0 {
            return false;
        }
        let now = start().elapsed().as_millis() as u64;
        let read_at = self.read_at.load(Ordering::Relaxed);
        if now.saturating_sub(read_at) >= EVERY_MS
            && self.read_at.compare_exchange(read_at, now, Ordering::Relaxed, Ordering::Relaxed).is_ok()
            && let Ok(mut flags) = self.flags.try_lock()
            && let Some((count, taken)) = pool_taken(at, &mut flags)
        {
            drop(flags);
            self.read(count, taken);
        }
        self.held.load(Ordering::Relaxed)
    }

    fn read(&self, count: u32, taken: u32) {
        let share = taken as f32 / count as f32;
        let tenths = (share * 1000.0).round() as u32;
        self.share.store(tenths, Ordering::Relaxed);
        let (hold, resume) = thresholds(count);
        if self.count.swap(count, Ordering::Relaxed) == 0 {
            tracing::info!(
                "trees: the title's draw record pool (title+{RECORD_POOL:#x}): {count} records, {taken} taken ({:.1} %); \
                 from {:.0} % taken new tree batches keep the map's distances, until under {:.0} %",
                share * 100.0,
                hold * 100.0,
                resume * 100.0
            );
            if count < LARGER_FROM {
                CAP.store(FARTHEST_WITHOUT.to_bits(), Ordering::Relaxed);
            }
        }
        let most = self.most.fetch_max(tenths, Ordering::Relaxed);
        if tenths / 100 > most / 100 && tenths >= 500 {
            tracing::info!("trees: the draw record pool has reached {:.1} % ({taken} of {count} records)", share * 100.0);
        }
        let was = self.held.load(Ordering::Relaxed);
        let now = holds(was, share, (hold, resume));
        if now == was || self.held.compare_exchange(was, now, Ordering::Relaxed, Ordering::Relaxed).is_err() {
            return;
        }
        if now {
            let n = self.holds.fetch_add(1, Ordering::Relaxed) + 1;
            if n <= 10 || n.is_power_of_two() {
                tracing::warn!(
                    "trees: the draw record pool is {:.1} % taken ({taken} of {count}): new tree batches keep the map's \
                     distances until it is under {:.0} % (held {n} times since the start)",
                    share * 100.0,
                    resume * 100.0
                );
            }
        } else if self.holds.load(Ordering::Relaxed) <= 10 {
            tracing::info!("trees: the draw record pool is down to {:.1} % taken: tree batches scaled again", share * 100.0);
        }
    }
}

fn say_cap() {
    let asked = f32::from_bits(SCALE.load(Ordering::Relaxed));
    let now = scale_now();
    if now < asked && !CAPPED_SAID.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            pool = super::record_pools::record48_count(),
            "trees: the draw record pool holds fewer than {LARGER_FROM} records: the tree batches' distances x{now} at most \
             (tree_distance asks x{asked})"
        );
    }
}

extern "system" fn batch_setup(batch: usize, def: usize, archetype: usize, flags: u32, extra: usize) -> u64 {
    let original: extern "system" fn(usize, usize, usize, u32, usize) -> u64 =
        unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    if def != 0 {
        let held = POOL.held();
        say_cap();
        unsafe { scale_definition(def, held) };
    }
    original(batch, def, archetype, flags, extra)
}

fn same(base: usize, rva: usize, bytes: &[u8]) -> bool {
    unsafe { std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) == bytes }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    let percent = trees::distance();
    if percent == trees::DISTANCES[0] {
        tracing::info!("trees: the batches keep the map's distances ({}: 150 to 400)", trees::DISTANCE_SWITCH);
        return;
    }
    const WITHOUT: &str = "the tree batches keep the map's distances";
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("trees: no site for this build (batch setup): {WITHOUT}");
        return;
    }
    let f = &SETUP;
    let known = same(base, f.rva, f.entry)
        && same(base, f.rva + f.entry.len(), &SETUP_REST)
        && same(base, LOD_READ.0, &LOD_READ.1)
        && same(base, INSTANCES_READ.0, &INSTANCES_READ.1);
    if !known {
        tracing::warn!("trees: the batch setup at title+{:#x} is not the code read for this option: {WITHOUT}", f.rva);
        return;
    }
    if !same(base, POOL_READ.0, &POOL_READ.1) {
        tracing::warn!("trees: the draw record pool is not read at title+{:#x} as expected: {WITHOUT}", POOL_READ.0);
        return;
    }
    start();
    POOL.at.store(base + RECORD_POOL, Ordering::Relaxed);
    let scale = percent as f32 / 100.0;
    SCALE.store(scale.to_bits(), Ordering::Relaxed);
    match unsafe { coroq_loader::detour(base + f.rva, f.entry, f.rip_relative, batch_setup as *const () as usize, &ORIGINAL) } {
        Ok(()) => tracing::info!(
            "trees: detour at title+{:#x}: the tree batches' two distances x{scale} ({} {percent}; experimental; 100 keeps \
             the map's; x{FARTHEST_WITHOUT} at most unless the draw record pool holds {LARGER_FROM} records or more)",
            f.rva,
            trees::DISTANCE_SWITCH
        ),
        Err(e) => tracing::warn!("trees: the detour at title+{:#x} not placed: {e}; {WITHOUT}", f.rva),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn left(lod: f32, instances: f32, map_lod: f32, map_instances: f32) -> Scaled {
        Scaled {
            lod: lod.to_bits(),
            instances: instances.to_bits(),
            map_lod: map_lod.to_bits(),
            map_instances: map_instances.to_bits(),
        }
    }

    #[test]
    fn both_distances_are_multiplied_once() {
        assert_eq!(scaled(564.6, 550.0, 4.0), Some((2258.4, Some(2200.0))));
        assert_eq!(plan(155.0, 75.0, 2.0, None, false), Plan::Scale(310.0, Some(150.0)));
        let before = Some(left(310.0, 150.0, 155.0, 75.0));
        assert_eq!(plan(310.0, 150.0, 2.0, before, false), Plan::Keep);
        assert_eq!(plan(155.0, 75.0, 2.0, before, false), Plan::Scale(310.0, Some(150.0)));
        let far = Some(left(32_768.0, 16_000.0, 32_768.0, 4_000.0));
        assert_eq!(plan(32_768.0, 16_000.0, 4.0, far, false), Plan::Keep);
        assert_eq!(plan(32_768.0, 4_000.0, 4.0, far, false), Plan::Scale(32_768.0, Some(16_000.0)));
    }

    #[test]
    fn what_is_not_a_distance_is_left_alone() {
        assert_eq!(scaled(0.0, 200.0, 2.0), None);
        assert_eq!(scaled(f32::NAN, 200.0, 2.0), None);
        assert_eq!(scaled(-1.0, 200.0, 2.0), None);
        assert_eq!(scaled(100.0, 0.0, 2.0), Some((200.0, None)));
        assert_eq!(scaled(100.0, f32::INFINITY, 2.0), Some((200.0, None)));
        assert_eq!(plan(0.0, 200.0, 2.0, None, false), Plan::Keep);
        assert_eq!(plan(0.0, 200.0, 2.0, None, true), Plan::Keep);
    }

    #[test]
    fn a_distance_stays_within_the_batchs_sixteen_bits() {
        assert_eq!(scaled(30_000.0, 100.0, 4.0), Some((FARTHEST, Some(400.0))));
        assert_eq!(scaled(70_000.0, 100.0, 4.0), Some((70_000.0, Some(400.0))));
    }

    #[test]
    fn a_held_pool_keeps_the_maps_distances() {
        assert_eq!(plan(155.0, 75.0, 2.0, None, true), Plan::Held);
        let before = Some(left(310.0, 150.0, 155.0, 75.0));
        assert_eq!(plan(310.0, 150.0, 2.0, before, true), Plan::Restore(155.0, 75.0));
        assert_eq!(plan(155.0, 75.0, 2.0, before, true), Plan::Held);
    }

    #[test]
    fn the_hold_has_two_thresholds() {
        assert!(RESUME < HOLD && HOLD < 1.0);
        for small in [20_000, 40_000] {
            let t = thresholds(small);
            assert_eq!(t, (HOLD, RESUME));
            assert!(!holds(false, 0.69, t));
            assert!(holds(false, 0.70, t));
            assert!(holds(true, 0.55, t));
            assert!(!holds(true, 0.549, t));
        }
        let larger = thresholds(65_535);
        assert_eq!(larger, (HOLD_LARGER, RESUME_LARGER));
        assert!(!holds(false, 0.44, larger));
        assert!(holds(false, 0.45, larger));
        assert!(holds(true, 0.35, larger));
        assert!(!holds(true, 0.349, larger));
    }

    #[test]
    fn the_larger_pool_is_held_with_room_to_spare() {
        let records = 65_535u32;
        let hold = (HOLD_LARGER * records as f32) as u32;
        let resume = (RESUME_LARGER * records as f32) as u32;
        assert!(resume > 20_000, "{resume}");
        assert!(records - hold > 30_000, "{hold}");
        assert!(LARGER_FROM > 40_000 && LARGER_FROM < records);
    }

    #[test]
    fn the_cap_holds_back_the_scale() {
        assert_eq!(scale_within(4.0, 40_000, f32::INFINITY), FARTHEST_WITHOUT);
        assert_eq!(scale_within(4.0, 0, f32::INFINITY), FARTHEST_WITHOUT);
        assert_eq!(scale_within(4.0, 65_535, f32::INFINITY), 4.0);
        assert_eq!(scale_within(4.0, 65_535, FARTHEST_WITHOUT), FARTHEST_WITHOUT);
        assert_eq!(scale_within(1.0, 20_000, f32::INFINITY), 1.0);
    }

    #[test]
    fn the_pool_is_read_where_the_allocator_reads_it() {
        let (at, bytes) = POOL_READ;
        assert_eq!(bytes[..3], [0x48, 0x8B, 0x0D]);
        let disp = i32::from_le_bytes(bytes[3..7].try_into().unwrap());
        assert_eq!((at + bytes.len()) as i64 + disp as i64, RECORD_POOL as i64);
    }

    #[test]
    fn a_pool_that_cannot_be_read_is_not_counted() {
        let mut flags = Vec::new();
        assert_eq!(pool_taken(0x10, &mut flags), None);
        let words: [usize; 1] = [0];
        assert_eq!(pool_taken(words.as_ptr() as usize, &mut flags), None);
    }

    #[test]
    fn a_pool_is_counted_by_its_flags() {
        let records = [0u8; 5 * POOL_STRIDE];
        let flags = [1u8, 0, 3, 2, 0];
        let mut head = [0u8; POOL_HEAD];
        head[0..8].copy_from_slice(&(flags.as_ptr() as usize).to_le_bytes());
        head[0x10..0x18].copy_from_slice(&(records.as_ptr() as usize).to_le_bytes());
        head[0x20..0x24].copy_from_slice(&(POOL_STRIDE as u32).to_le_bytes());
        head[0x24..0x28].copy_from_slice(&5u32.to_le_bytes());
        let pointer: [usize; 1] = [head.as_ptr() as usize];
        let mut seen = Vec::new();
        assert_eq!(pool_taken(pointer.as_ptr() as usize, &mut seen), Some((5, 2)));
        head[0x20..0x24].copy_from_slice(&64u32.to_le_bytes());
        assert_eq!(pool_taken(pointer.as_ptr() as usize, &mut seen), None);
    }

    #[test]
    fn the_entry_displaced_is_whole_instructions() {
        assert_eq!(SETUP.entry.len(), 8);
        assert!(SETUP.entry.chunks(2).all(|push| push[0] == 0x41 && (0x54..=0x57).contains(&push[1])));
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
    fn the_bytes_are_those_of_the_title_image_on_this_machine() {
        let Some(local) = std::env::var_os("LOCALAPPDATA") else { return };
        let Some(path) = coroq_base::names::cached_image(std::path::Path::new(&local), "series-x", &IMAGE[..16]) else { return };
        let Ok(image) = std::fs::read(&path) else { return };
        assert_eq!(in_file(&image, SETUP.rva, SETUP.entry.len()), Some(SETUP.entry));
        assert_eq!(in_file(&image, SETUP.rva + SETUP.entry.len(), SETUP_REST.len()), Some(&SETUP_REST[..]));
        assert_eq!(in_file(&image, LOD_READ.0, LOD_READ.1.len()), Some(&LOD_READ.1[..]));
        assert_eq!(in_file(&image, INSTANCES_READ.0, INSTANCES_READ.1.len()), Some(&INSTANCES_READ.1[..]));
        assert_eq!(in_file(&image, POOL_READ.0, POOL_READ.1.len()), Some(&POOL_READ.1[..]));
    }
}
