// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use coroq_game::hooks::GuestFunction;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const WEATHER_TYPE_COUNT: usize = 0x0AB4_5E80;
pub(super) const WEATHER_TYPES_PTR: usize = 0x0AB4_5EB8;
pub(super) const PREV_TYPE_IDX: usize = 0x0AB4_6190;
pub(super) const NEXT_TYPE_IDX: usize = 0x0AB4_6194;
pub(super) const INTERP: usize = 0x0AB4_6198;
const RAIN_FX_OVERRIDE: usize = 0x09E6_FFD0;
const ON_MISSION_FLAG: usize = 0x09E4_0E38;
const ATMOS_PRESET_MGR_PTR: usize = 0x0856_E340;
pub(super) const FORCE_TYPE_IDX: usize = 0x0AB4_61CC;
pub(super) const OVERRIDE_TYPE_IDX: usize = 0x0AB4_6418;

#[derive(Clone, Copy, Debug)]
struct WeatherGlobals {
    on_mission_flag: usize,
    atmos_preset_mgr_ptr: usize,
    force_type_idx: usize,
    override_type_idx: usize,
}

const GLOBALS: WeatherGlobals = WeatherGlobals {
    on_mission_flag: ON_MISSION_FLAG,
    atmos_preset_mgr_ptr: ATMOS_PRESET_MGR_PTR,
    force_type_idx: FORCE_TYPE_IDX,
    override_type_idx: OVERRIDE_TYPE_IDX,
};

#[derive(Clone, Copy)]
struct Weather {
    update_dynamic: &'static GuestFunction,
    globals: WeatherGlobals,
}

pub(super) const TYPE_STRIDE: usize = 0x38;
pub(super) const TYPE_ATMOSPHERE: usize = 0x04;
const TYPE_PARTICLES: usize = 0x0C;
const TYPE_PRESET: usize = 0x28;
const TYPE_KIND: usize = 0x30;
const PRESET_RAIN: usize = 0x18;
const FIRST_CYCLE_TYPE: usize = 17;
const MAX_TYPES: u32 = 512;

const RAINY_BASE_TYPES: [usize; 5] = [7, 8, 10, 11, 12];
const NO_PARTICLES: u32 = 0x03AB_85B6;
const STORM_PARTICLES: u32 = 0x7534_96AE;
const THUNDER: u32 = 0xB677_829F;
const THUNDER_LIGHTNING: u32 = 0x606D_FA69;
const SHOWER_BASE: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wet {
    Drizzle,
    Rain,
    HeavyRain,
}

const PRECIPITATIONS: [(u32, Wet, f32); 15] = [
    (0xCCF4_59BC, Wet::Drizzle, 0.2),
    (0x342D_C4B6, Wet::Drizzle, 0.4),
    (0x2C20_7B4E, Wet::Drizzle, 0.6),
    (0xCE5F_F86F, Wet::Drizzle, 0.8),
    (0x2ADD_2736, Wet::Drizzle, 1.0),
    (0x2F81_3006, Wet::Rain, 0.2),
    (0xDAB7_C79C, Wet::Rain, 0.4),
    (STORM_PARTICLES, Wet::Rain, 0.6),
    (0x341E_67D4, Wet::Rain, 0.8),
    (0x2045_4440, Wet::Rain, 1.0),
    (0xF959_E7D1, Wet::HeavyRain, 0.2),
    (0xE45B_8E26, Wet::HeavyRain, 0.4),
    (0xF10E_1333, Wet::HeavyRain, 0.6),
    (0x2574_1297, Wet::HeavyRain, 0.8),
    (0x60CE_51BB, Wet::HeavyRain, 1.0),
];

fn precipitation(particles: u32) -> Option<(Wet, f32)> {
    PRECIPITATIONS.iter().find(|&&(hash, ..)| hash == particles).map(|&(_, wet, strength)| (wet, strength))
}

fn storm_particles_for(kind: u32, current: u32) -> Option<u32> {
    (storm_rain_on() && matches!(kind, THUNDER | THUNDER_LIGHTNING) && current == NO_PARTICLES).then_some(STORM_PARTICLES)
}

fn storm_rain_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| storm_rain_asked(std::env::var("COROQ_STORM_RAIN").ok().as_deref()))
}

fn storm_rain_asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn rainy_base(kind: u32) -> Option<usize> {
    Some(match kind {
        0x54A6_9840 => 8,
        0x7D71_0BF6 => 10,
        0xE726_79D5 => 12,
        0x031E_5073 => 12,
        0xE7CB_5783 => 10,
        0x995C_7F44 => 7,
        0x7C1C_4A13 => 10,
        0x6515_D1FA => 11,
        0x320D_0951 => 11,
        THUNDER if storm_rain_on() => 10,
        THUNDER => 8,
        THUNDER_LIGHTNING => 10,
        _ => return None,
    })
}

fn rainy_base_for(kind: u32, particles: u32) -> Option<usize> {
    let base = rainy_base(kind)?;
    if base != SHOWER_BASE {
        return Some(base);
    }
    Some(match precipitation(particles) {
        Some((Wet::HeavyRain, strength)) if strength >= 0.6 => 10,
        Some((Wet::HeavyRain, _)) => 8,
        Some((Wet::Rain, strength)) if strength >= 0.6 => 8,
        Some((Wet::Rain, strength)) if strength >= 0.4 => 7,
        _ => base,
    })
}

fn sanitize_interp(interp: f32) -> f32 {
    if interp.is_finite() {
        interp.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn blend_rain(prev: f32, next_idx: i32, next: f32, interp: f32) -> f32 {
    if next_idx < 0 {
        prev
    } else {
        prev * (1.0 - interp) + next * interp
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MappedRegion {
    base: usize,
    end: usize,
    writable: bool,
}

impl MappedRegion {
    const EMPTY: Self = Self {
        base: 0,
        end: 0,
        writable: false,
    };
}

struct MappedCache {
    entries: [MappedRegion; 16],
    len: usize,
    next: usize,
}

impl MappedCache {
    const fn new() -> Self {
        Self {
            entries: [MappedRegion::EMPTY; 16],
            len: 0,
            next: 0,
        }
    }

    fn clear(&mut self) {
        self.len = 0;
        self.next = 0;
    }

    fn record(&mut self, region: MappedRegion) {
        for slot in &mut self.entries[..self.len] {
            if slot.base == region.base && slot.end == region.end {
                slot.writable |= region.writable;
                return;
            }
        }
        if self.len < self.entries.len() {
            self.entries[self.len] = region;
            self.len += 1;
        } else {
            self.entries[self.next] = region;
            self.next = (self.next + 1) % self.entries.len();
        }
    }

    fn check(&mut self, addr: usize, len: usize, write: bool) -> bool {
        let Some(end) = addr.checked_add(len) else {
            return false;
        };
        if addr < 0x10000 || len == 0 {
            return false;
        }
        for entry in &self.entries[..self.len] {
            if entry.base <= addr && end <= entry.end && (!write || entry.writable) {
                return true;
            }
        }
        let Some(region) = query_mapped_region(addr, len, write) else {
            return false;
        };
        self.record(region);
        true
    }
}

impl Default for MappedCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
thread_local! {
    static REGION_PROBES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn query_mapped_region(addr: usize, len: usize, write: bool) -> Option<MappedRegion> {
    #[repr(C)]
    struct MemoryBasicInformation {
        base_address: usize,
        allocation_base: usize,
        allocation_protect: u32,
        partition_id: u16,
        region_size: usize,
        state: u32,
        protect: u32,
        kind: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn VirtualQuery(
            address: *const core::ffi::c_void,
            buffer: *mut MemoryBasicInformation,
            length: usize,
        ) -> usize;
    }
    const MEM_COMMIT: u32 = 0x1000;
    const PAGE_GUARD: u32 = 0x100;
    const READ: u32 = 0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80;
    const WRITE: u32 = 0x04 | 0x08 | 0x40 | 0x80;
    let end = addr.checked_add(len)?;
    if addr < 0x10000 || len == 0 {
        return None;
    }
    let mut info = std::mem::MaybeUninit::<MemoryBasicInformation>::uninit();
    let size = size_of::<MemoryBasicInformation>();
    #[cfg(test)]
    REGION_PROBES.set(REGION_PROBES.get() + 1);
    if unsafe { VirtualQuery(addr as *const _, info.as_mut_ptr(), size) } != size {
        return None;
    }
    let info = unsafe { info.assume_init() };
    let limit = info.base_address.checked_add(info.region_size)?;
    let writable = info.protect & WRITE != 0;
    let readable = info.protect & READ != 0;
    (info.state == MEM_COMMIT
        && info.protect & PAGE_GUARD == 0
        && if write { writable } else { readable }
        && info.base_address <= addr
        && end <= limit)
        .then_some(MappedRegion {
            base: info.base_address,
            end: limit,
            writable,
        })
}

fn mapped(addr: usize, len: usize, write: bool) -> bool {
    query_mapped_region(addr, len, write).is_some()
}

unsafe fn word(addr: usize) -> u32 {
    unsafe { (addr as *const u32).read_volatile() }
}

unsafe fn pointer(addr: usize) -> usize {
    unsafe { (addr as *const usize).read_volatile() }
}

unsafe fn byte(addr: usize) -> u8 {
    unsafe { (addr as *const u8).read_volatile() }
}

fn preset_rain_with(preset: usize, cache: &mut MappedCache) -> Option<f32> {
    if preset == 0 {
        return Some(0.0);
    }
    if !preset.is_multiple_of(4) || !cache.check(preset, PRESET_RAIN + 4, false) {
        return None;
    }
    let value = f32::from_bits(unsafe { word(preset + PRESET_RAIN) });
    value.is_finite().then(|| value.max(0.0))
}

#[cfg(test)]
fn preset_rain(preset: usize) -> Option<f32> {
    let mut cache = MappedCache::new();
    preset_rain_with(preset, &mut cache)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Types {
    table: usize,
    count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Patch {
    index: usize,
    kind: u32,
    original: usize,
    replacement: usize,
    atmosphere: (u32, u32),
    particles: Option<(u32, u32)>,
}

impl Patch {
    fn sky_alone(self) -> Option<Patch> {
        let borrowed = self.atmosphere.0 != self.atmosphere.1;
        borrowed.then_some(Patch { replacement: self.original, particles: None, ..self })
    }

    fn without_the_sky_of(self, wanted: &[Option<Patch>; 2]) -> Patch {
        let same = wanted.iter().flatten().any(|w| (w.index, w.kind, w.atmosphere) == (self.index, self.kind, self.atmosphere));
        let mine = self.atmosphere.1;
        if same { Patch { atmosphere: (mine, mine), ..self } } else { self }
    }
}

type Weathers = [Option<(usize, u32)>; 2];

impl Types {
    fn checked_with(table: usize, count: u32, cache: &mut MappedCache) -> Option<Self> {
        let count = count as usize;
        if count <= FIRST_CYCLE_TYPE || count > MAX_TYPES as usize {
            return None;
        }
        (table.is_multiple_of(align_of::<AtomicUsize>())
            && cache.check(table, count * TYPE_STRIDE, true))
        .then_some(Self { table, count })
    }

    #[cfg(test)]
    fn checked(table: usize, count: u32) -> Option<Self> {
        let mut cache = MappedCache::new();
        Self::checked_with(table, count, &mut cache)
    }

    fn record(&self, index: usize) -> Option<usize> {
        (index < self.count).then(|| self.table + index * TYPE_STRIDE)
    }

    fn kind(&self, index: usize, cache: &mut MappedCache) -> Option<u32> {
        let record = self.record(index)?;
        let named = unsafe { pointer(record + TYPE_KIND) };
        if named == 0 {
            return Some(if index < FIRST_CYCLE_TYPE {
                unsafe { word(record) }
            } else {
                0
            });
        }
        if !named.is_multiple_of(4) || !cache.check(named, 4, false) {
            return None;
        }
        Some(unsafe { word(named) })
    }

    fn word_slot(&self, index: usize, offset: usize) -> Option<&AtomicU32> {
        let record = self.record(index)?;
        Some(unsafe { AtomicU32::from_ptr((record + offset) as *mut u32) })
    }

    fn atmosphere(&self, index: usize) -> Option<u32> {
        Some(self.word_slot(index, TYPE_ATMOSPHERE)?.load(Ordering::Relaxed))
    }

    fn particles(&self, index: usize) -> Option<u32> {
        Some(self.word_slot(index, TYPE_PARTICLES)?.load(Ordering::Relaxed))
    }

    fn slot(&self, index: usize) -> Option<&AtomicUsize> {
        let record = self.record(index)?;
        Some(unsafe { AtomicUsize::from_ptr((record + TYPE_PRESET) as *mut usize) })
    }

    fn preset(&self, index: usize) -> Option<usize> {
        Some(self.slot(index)?.load(Ordering::Relaxed))
    }

    fn sample(
        &self,
        index: usize,
        old: &[Option<Patch>; 2],
        own_sky: &Weathers,
        cache: &mut MappedCache,
    ) -> Option<(f32, Option<Patch>)> {
        let current = self.preset(index)?;
        let kind = self.kind(index, cache)?;
        let rain = preset_rain_with(current, cache)?;
        let sky = self.atmosphere(index)?;
        let particles = self.particles(index)?;
        let before = old.iter().flatten().find(|p| p.index == index && p.kind == kind);
        let own_particles = before.and_then(|p| p.particles).filter(|&(_, mine)| mine == particles);
        let asked = own_particles.map_or(particles, |(original, _)| original);
        let Some(base) = rainy_base_for(kind, asked) else {
            return Some((rain, None));
        };
        let ours =
            before.filter(|p| p.replacement == current || (p.original == current && p.atmosphere.1 == sky));
        let original = ours.map_or(current, |p| p.original);
        let own_rain = if original == current { rain } else { preset_rain_with(original, cache)? };
        let (replacement, amount) = if own_rain > 0.0 {
            (original, own_rain)
        } else {
            let replacement = self.preset(base)?;
            (replacement, if replacement == current { rain } else { preset_rain_with(replacement, cache)? })
        };
        let amount = precipitation(asked).map_or(amount, |(_, strength)| amount.max(strength));
        if amount <= 0.0 {
            return None;
        }
        let sky = ours.map_or(sky, |p| p.atmosphere.0);
        let atmosphere = (sky, if own_sky.contains(&Some((index, kind))) { sky } else { self.atmosphere(base)? });
        let borrowed = replacement != original;
        let particles = if borrowed {
            own_particles.or_else(|| storm_particles_for(kind, particles).map(|want| (particles, want)))
        } else {
            None
        };
        Some((
            amount,
            (borrowed || atmosphere.0 != atmosphere.1).then_some(Patch {
                index,
                kind,
                original,
                replacement,
                atmosphere,
                particles,
            }),
        ))
    }

    fn plan(
        &self,
        blend: Blend,
        old: &[Option<Patch>; 2],
        own_sky: &Weathers,
        cache: &mut MappedCache,
    ) -> Option<Plan> {
        let (prev, a) = self.sample(usize::try_from(blend.prev).ok()?, old, own_sky, cache)?;
        let (next, b) = if blend.next == -1 || blend.next == blend.prev {
            (prev, None)
        } else {
            self.sample(usize::try_from(blend.next).ok()?, old, own_sky, cache)?
        };
        let amount = blend_rain(prev, blend.next, next, sanitize_interp(blend.interp));
        if amount <= 0.0 {
            return None;
        }
        let patches = [a, b];
        if patches != *old && patches.iter().any(Option::is_some) {
            for base in RAINY_BASE_TYPES {
                if preset_rain_with(self.preset(base)?, cache)? <= 0.0 {
                    return None;
                }
            }
        }
        Some(Plan {
            patches,
            intensity: amount.min(1.0),
        })
    }

    fn claim(&self, patch: Patch) -> bool {
        let Some(slot) = self.slot(patch.index) else {
            return true;
        };
        let taken = slot.load(Ordering::Relaxed) != patch.replacement;
        if taken && !swap(slot, patch.original, patch.replacement) {
            return false;
        }
        let (original, mine) = patch.atmosphere;
        if original != mine
            && let Some(sky) = self.word_slot(patch.index, TYPE_ATMOSPHERE)
            && sky.load(Ordering::Relaxed) != mine
            && sky.compare_exchange(original, mine, Ordering::Relaxed, Ordering::Relaxed).is_err()
        {
            if taken {
                swap(slot, patch.replacement, patch.original);
            }
            return false;
        }
        if let Some((original, mine)) = patch.particles
            && let Some(particles) = self.word_slot(patch.index, TYPE_PARTICLES)
        {
            let _ = particles.compare_exchange(original, mine, Ordering::Relaxed, Ordering::Relaxed);
        }
        true
    }

    fn restore(&self, patch: Patch, cache: &mut MappedCache) {
        if self.kind(patch.index, cache) != Some(patch.kind) {
            return;
        }
        let Some(slot) = self.slot(patch.index) else {
            return;
        };
        let preset = slot.load(Ordering::Relaxed);
        if patch.original != patch.replacement
            && preset == patch.replacement
            && preset_rain_with(patch.original, cache).is_some()
        {
            swap(slot, patch.replacement, patch.original);
        }
        if preset != patch.replacement && preset != patch.original {
            return;
        }
        for (offset, change) in [(TYPE_ATMOSPHERE, Some(patch.atmosphere)), (TYPE_PARTICLES, patch.particles)] {
            if let Some((original, mine)) = change
                && original != mine
                && let Some(word) = self.word_slot(patch.index, offset)
            {
                let _ = word.compare_exchange(mine, original, Ordering::Relaxed, Ordering::Relaxed);
            }
        }
    }
}

fn swap(slot: &AtomicUsize, from: usize, to: usize) -> bool {
    slot.compare_exchange(from, to, Ordering::Relaxed, Ordering::Relaxed).is_ok()
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Blend {
    prev: i32,
    next: i32,
    interp: f32,
}

const SEEN_SHARE: f32 = 0.02;

impl Blend {
    fn shows(self, index: usize) -> bool {
        let next = if self.next < 0 || self.next == self.prev { 0.0 } else { sanitize_interp(self.interp) };
        [(self.prev, 1.0 - next), (self.next, next)]
            .into_iter()
            .any(|(slot, share)| usize::try_from(slot) == Ok(index) && share > SEEN_SHARE)
    }

    fn shown(self, types: Types, cache: &mut MappedCache) -> Weathers {
        [self.prev, self.next].map(|slot| {
            let index = usize::try_from(slot).ok().filter(|&index| self.shows(index))?;
            Some((index, types.kind(index, cache)?))
        })
    }
}

struct Plan {
    patches: [Option<Patch>; 2],
    intensity: f32,
}

#[derive(Default)]
struct State {
    table: Option<Types>,
    patches: [Option<Patch>; 2],
    own_sky: Weathers,
    rained: bool,
    fx: Option<(u32, u32)>,
    logged_active: Option<(i32, i32, u8)>,
    last_roots: (usize, usize),
    mapped_cache: MappedCache,
}

impl State {
    fn release_fx(&mut self, fx: &AtomicU32) {
        if let Some((original, mine)) = self.fx.take() {
            let _ = fx.compare_exchange(mine, original, Ordering::Relaxed, Ordering::Relaxed);
        }
    }

    fn take_table(&mut self, types: Option<Types>, fx: &AtomicU32) -> Option<Types> {
        let Some(types) = types else {
            self.release_fx(fx);
            return None;
        };
        if self.table.is_some_and(|old| old.table != types.table) {
            self.release_fx(fx);
            self.patches = [None; 2];
            (self.own_sky, self.rained) = ([None; 2], false);
        }
        self.table = Some(types);
        Some(types)
    }

    fn hold(&mut self, types: Option<Types>, blend: Blend, fx: &AtomicU32) {
        let Some(types) = self.take_table(types, fx) else { return };
        self.release_fx(fx);
        let kept = self.patches.map(|p| p.filter(|p| blend.shows(p.index)).and_then(Patch::sky_alone));
        if self.rained {
            let borrowed = |&(index, kind): &(usize, u32)| kept.iter().flatten().any(|p| (p.index, p.kind) == (index, kind));
            self.own_sky = blend.shown(types, &mut self.mapped_cache).map(|w| w.filter(|w| !borrowed(w)));
        }
        self.place(types, kept, fx);
    }

    fn update(&mut self, types: Option<Types>, blend: Option<Blend>, fx: &AtomicU32) {
        let Some(types) = self.take_table(types, fx) else { return };
        let shown = blend.map_or([None; 2], |b| b.shown(types, &mut self.mapped_cache));
        self.own_sky = self.own_sky.map(|w| w.filter(|w| shown.contains(&Some(*w))));
        self.rained = blend.is_some();
        let plan = blend.and_then(|b| types.plan(b, &self.patches, &self.own_sky, &mut self.mapped_cache));
        let wanted = plan.as_ref().map_or([None; 2], |p| p.patches);
        if !self.place(types, wanted, fx) {
            return;
        }
        let Some(plan) = plan else {
            self.release_fx(fx);
            return;
        };
        self.drive_fx(plan.intensity, fx);
    }

    fn place(&mut self, types: Types, wanted: [Option<Patch>; 2], fx: &AtomicU32) -> bool {
        let mut kept_unresolved = [None; 2];
        let mut unresolved_n = 0usize;
        for &patch in self.patches.iter().flatten() {
            if !wanted.contains(&Some(patch)) {
                if patch.index < types.count {
                    types.restore(patch.without_the_sky_of(&wanted), &mut self.mapped_cache);
                } else if unresolved_n < kept_unresolved.len() {
                    kept_unresolved[unresolved_n] = Some(patch);
                    unresolved_n += 1;
                }
            }
        }
        if unresolved_n != 0 {
            for &patch in self.patches.iter().flatten() {
                if wanted.contains(&Some(patch)) && patch.index < types.count {
                    types.restore(patch, &mut self.mapped_cache);
                }
            }
            self.patches = kept_unresolved;
            self.release_fx(fx);
            return false;
        }
        for (i, change) in wanted.iter().enumerate() {
            let Some(patch) = *change else { continue };
            if types.claim(patch) {
                continue;
            }
            for &p in wanted[..i].iter().chain(&self.patches).flatten() {
                types.restore(p, &mut self.mapped_cache);
            }
            self.patches = [None; 2];
            self.release_fx(fx);
            return false;
        }
        self.patches = wanted;
        true
    }

    fn drive_fx(&mut self, intensity: f32, fx: &AtomicU32) {
        let now = fx.load(Ordering::Relaxed);
        let owned = self.fx.filter(|&(_, mine)| mine == now);
        if owned.is_none() {
            self.fx = None;
            let current = f32::from_bits(now);
            if !(current.is_finite() && current < 0.0) {
                return;
            }
        }
        let original = owned.map_or(now, |(saved, _)| saved);
        let mine = intensity.to_bits();
        if self.fx == Some((original, mine)) && now == mine {
            return;
        }
        if fx
            .compare_exchange(now, mine, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            self.fx = Some((original, mine));
        }
    }
}

struct Site {
    base: usize,
    globals: WeatherGlobals,
}

static SITE: OnceLock<Site> = OnceLock::new();
static STATE: Mutex<State> = Mutex::new(State {
    table: None,
    patches: [None; 2],
    own_sky: [None; 2],
    rained: false,
    fx: None,
    logged_active: None,
    last_roots: (0, 0),
    mapped_cache: MappedCache::new(),
});
static ORIG_UPDATE_DYNAMIC: AtomicUsize = AtomicUsize::new(0);

fn supported(hash: &str) -> Option<Weather> {
    if hash != IMAGE {
        return None;
    }
    let table = coroq_game::hooks::find_build_hooks(hash)?.weather.as_ref()?;
    Some(Weather { update_dynamic: &table.update, globals: GLOBALS })
}

fn valid_image(base: usize, size: usize, w: &Weather) -> bool {
    let g = &w.globals;
    let fields = [
        (WEATHER_TYPES_PTR, 8),
        (WEATHER_TYPE_COUNT, 4),
        (PREV_TYPE_IDX, 4),
        (NEXT_TYPE_IDX, 4),
        (INTERP, 4),
        (RAIN_FX_OVERRIDE, 4),
        (g.on_mission_flag, 1),
        (g.atmos_preset_mgr_ptr, 8),
        (g.force_type_idx, 4),
        (g.override_type_idx, 4),
    ];
    let f = w.update_dynamic;
    base >= 0x10000
        && base.checked_add(size).is_some()
        && f.rva
            .checked_add(f.entry.len())
            .is_some_and(|end| end <= size)
        && mapped(base + f.rva, f.entry.len(), false)
        && fields.into_iter().all(|(rva, len)| {
            rva.checked_add(len).is_some_and(|end| end <= size)
                && (base + rva).is_multiple_of(len)
                && mapped(base + rva, len, rva == RAIN_FX_OVERRIDE)
        })
}

impl Site {
    fn mission_or_cutscene_with(&self, cache: &mut MappedCache) -> bool {
        let g = &self.globals;
        unsafe {
            if byte(self.base + g.on_mission_flag) != 0 {
                return true;
            }
            let mgr = pointer(self.base + g.atmos_preset_mgr_ptr);
            mgr != 0
                && (!mgr.is_multiple_of(4) || !cache.check(mgr, 8, false) || word(mgr + 4) != 0)
        }
    }

    #[cfg(test)]
    fn mission_or_cutscene(&self) -> bool {
        let mut cache = MappedCache::new();
        self.mission_or_cutscene_with(&mut cache)
    }

    fn active_blend(&self) -> Blend {
        let g = &self.globals;
        unsafe {
            let override_idx = word(self.base + g.override_type_idx) as i32;
            if override_idx >= 0 {
                return Blend {
                    prev: override_idx,
                    next: -1,
                    interp: 0.0,
                };
            }
            let force_idx = word(self.base + g.force_type_idx) as i32;
            if force_idx >= 0 {
                return Blend {
                    prev: force_idx,
                    next: -1,
                    interp: 0.0,
                };
            }
            Blend {
                prev: word(self.base + PREV_TYPE_IDX) as i32,
                next: word(self.base + NEXT_TYPE_IDX) as i32,
                interp: f32::from_bits(word(self.base + INTERP)),
            }
        }
    }
}

pub(crate) unsafe fn tick() {
    let Some(site) = SITE.get() else { return };
    let enabled = coroq_hle::rain_fix::on();
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    unsafe { tick_at(site, &mut state, enabled) }
}

unsafe fn tick_at(site: &Site, state: &mut State, enabled: bool) {
    if !enabled && state.fx.is_none() && state.patches == [None; 2] && !state.rained {
        return;
    }
    unsafe {
        let base = site.base;
        let raw_table = pointer(base + WEATHER_TYPES_PTR);
        let raw_mgr = pointer(base + site.globals.atmos_preset_mgr_ptr);
        if raw_table == 0 || (raw_table, raw_mgr) != state.last_roots {
            state.mapped_cache.clear();
            state.last_roots = (raw_table, raw_mgr);
        }
        let types = Types::checked_with(
            raw_table,
            word(base + WEATHER_TYPE_COUNT),
            &mut state.mapped_cache,
        );
        let mission = site.mission_or_cutscene_with(&mut state.mapped_cache);
        let blend = enabled.then(|| site.active_blend());
        let fx = AtomicU32::from_ptr((base + RAIN_FX_OVERRIDE) as *mut u32);
        match blend {
            Some(blend) if mission => state.hold(types, blend, fx),
            _ => state.update(types, blend, fx),
        }
        let active_key = state.fx.map(|(_, mine)| {
            let b = blend.unwrap_or(Blend {
                prev: -1,
                next: -1,
                interp: 0.0,
            });
            let patched = state.patches.iter().flatten().count() as u8;
            (b.prev, b.next, patched, f32::from_bits(mine))
        });
        let compact = active_key.map(|(p, n, c, _)| (p, n, c));
        if compact != state.logged_active {
            state.logged_active = compact;
            if let Some((prev, next, patched, intensity)) = active_key {
                let sky = state.patches.iter().flatten().map(|p| p.atmosphere).find(|(original, mine)| original != mine);
                tracing::info!(
                    prev,
                    next,
                    patched,
                    intensity,
                    sky = sky.map(|(original, mine)| format!("{original:#010x} to {mine:#010x}")),
                    "rain fix: driving falling rain"
                );
            } else {
                let reason = if !enabled {
                    "disabled"
                } else if mission {
                    "mission_or_cutscene"
                } else {
                    "dry_or_external"
                };
                let sky_kept = state.patches.iter().any(Option::is_some);
                tracing::info!(reason, sky_kept, "rain fix: released");
            }
        }
    }
}

extern "system" fn hook_update_dynamic() {
    let orig: extern "system" fn() =
        unsafe { std::mem::transmute(ORIG_UPDATE_DYNAMIC.load(Ordering::Acquire)) };
    orig();
    unsafe { tick() };
}

fn kept_dry(benchmark: bool, forced: Option<bool>) -> bool {
    benchmark && forced != Some(true)
}

pub(crate) fn install(hash: &str, base: usize, size: usize, weather_hooked: bool) {
    let benchmark = std::env::var_os("BENCHMARK_RUN_DIR").is_some_and(|v| !v.is_empty());
    if kept_dry(benchmark, coroq_hle::rain_fix::forced()) {
        tracing::info!("rain fix: not placed during a benchmark (COROQ_RAIN_FIX=1 places it there too)");
        return;
    }
    let Some(w) = supported(hash) else {
        tracing::info!("rain fix: no table for this build");
        return;
    };
    if !valid_image(base, size, &w) {
        tracing::warn!("rain fix: invalid weather image ranges");
        return;
    }
    if !weather_hooked {
        let f = w.update_dynamic;
        if let Err(e) = unsafe {
            coroq_loader::detour(
                base + f.rva,
                f.entry,
                f.rip_relative,
                hook_update_dynamic as *const () as usize,
                &ORIG_UPDATE_DYNAMIC,
            )
        } {
            tracing::warn!("rain fix: weather update hook unavailable: {e}");
            return;
        }
    }
    let _ = SITE.set(Site { base, globals: w.globals });
    coroq_hle::rain_fix::set_hooked();
    tracing::info!(
        enabled = coroq_hle::rain_fix::on(),
        forced = ?coroq_hle::rain_fix::forced(),
        shared = weather_hooked,
        storm_rain = storm_rain_on(),
        "rain fix: placed, it follows the F10 and launcher setting at once (COROQ_RAIN_FIX=1 or 0 forces it); the \
         sky of a wet weather follows its rain; dry thunder rains as a thunderstorm with its particles \
         (COROQ_STORM_RAIN=0: as before)"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interp_and_missing_next_type_preserve_rain() {
        assert_eq!(sanitize_interp(f32::NAN), 0.0);
        assert_eq!(sanitize_interp(1.5), 1.0);
        assert_eq!(sanitize_interp(-0.2), 0.0);
        assert_eq!(blend_rain(0.75, -1, 0.0, 1.0), 0.75);
        assert_eq!(blend_rain(0.75, 8, 0.25, 0.5), 0.5);
    }

    #[test]
    fn a_benchmark_stays_dry_unless_the_variable_asks_for_rain() {
        for forced in [None, Some(false), Some(true)] {
            assert!(!kept_dry(false, forced));
            assert_eq!(kept_dry(true, forced), forced != Some(true));
        }
    }

    #[test]
    fn every_wet_kind_has_a_rainy_base_type() {
        for kind in [
            0x54A6_9840,
            0x7D71_0BF6,
            0xE726_79D5,
            0x995C_7F44,
            0x7C1C_4A13,
            0x6515_D1FA,
            0xB677_829F,
            0x606D_FA69,
        ] {
            assert!(
                rainy_base(kind).is_some_and(|b| (7..=12).contains(&b) && b != 9),
                "{kind:#x}"
            );
        }
        assert_eq!(rainy_base(0x614A_1F91), None);
    }

    #[test]
    fn a_shower_s_precipitation_picks_a_matching_base_and_strength() {
        for (particles, base) in [
            (0x2045_4440, 8),
            (0x7534_96AE, 8),
            (0x341E_67D4, 8),
            (0xDAB7_C79C, 7),
            (0x2F81_3006, 12),
            (0x2ADD_2736, 12),
            (0x60CE_51BB, 10),
            (0xF10E_1333, 10),
            (0xE45B_8E26, 8),
            (0xF959_E7D1, 8),
            (0, 12),
        ] {
            assert_eq!(rainy_base_for(SHOWER, particles), Some(base), "{particles:#x}");
        }
        assert_eq!(rainy_base_for(0x995C_7F44, 0x60CE_51BB), Some(7));
        assert_eq!(rainy_base_for(0x614A_1F91, 0x60CE_51BB), None);
        assert_eq!(precipitation(0x2045_4440), Some((Wet::Rain, 1.0)));
        assert_eq!(precipitation(NO_PARTICLES), None);
        assert_eq!(precipitation(0), None);
    }

    fn joaat(name: &str) -> u32 {
        let mut hash = 0u32;
        for byte in name.bytes() {
            hash = hash.wrapping_add(u32::from(byte.to_ascii_lowercase()));
            hash = hash.wrapping_add(hash << 10);
            hash ^= hash >> 6;
        }
        hash = hash.wrapping_add(hash << 3);
        hash ^= hash >> 11;
        hash.wrapping_add(hash << 15)
    }

    #[test]
    fn the_precipitations_are_the_hashes_of_their_names() {
        assert_eq!(joaat("w_mod_precip_0"), NO_PARTICLES);
        assert_eq!(joaat("w_mod_atmos_hipr"), OWN_SKY);
        for (hash, wet, strength) in PRECIPITATIONS {
            let wet = match wet {
                Wet::Drizzle => "drizzle",
                Wet::Rain => "rain",
                Wet::HeavyRain => "heavyrain",
            };
            let name = format!("w_mod_precip_{}_{wet}", (strength * 100.0).round() as u32);
            assert_eq!(joaat(&name), hash, "{name}");
        }
    }

    const SHOWER: u32 = 0xE726_79D5;
    const OWN_SKY: u32 = 0x11B4_94D3;

    fn set_word(types: Types, index: usize, offset: usize, value: u32) {
        types.word_slot(index, offset).unwrap().store(value, Ordering::Relaxed);
    }

    const WET: Blend = Blend {
        prev: 17,
        next: -1,
        interp: 1.0,
    };
    const DRY: Blend = Blend {
        prev: 0,
        next: -1,
        interp: 0.0,
    };

    struct World {
        records: [AtomicUsize; 19 * TYPE_STRIDE / 8],
        wet: [AtomicU32; 7],
        dry: [AtomicU32; 7],
        kind: AtomicU32,
        fx: AtomicU32,
    }

    impl World {
        fn new() -> Self {
            Self {
                records: std::array::from_fn(|_| AtomicUsize::new(0)),
                wet: std::array::from_fn(|_| AtomicU32::new(0.75f32.to_bits())),
                dry: std::array::from_fn(|_| AtomicU32::new(0)),
                kind: AtomicU32::new(0x54A6_9840),
                fx: AtomicU32::new((-1.0f32).to_bits()),
            }
        }

        fn init(&self) -> Types {
            let table = self.records.as_ptr() as usize;
            let types = Types::checked(table, 19).unwrap();
            for i in RAINY_BASE_TYPES {
                types
                    .slot(i)
                    .unwrap()
                    .store(self.wet.as_ptr() as usize, Ordering::Relaxed);
            }
            for i in [17, 18] {
                self.records[(i * TYPE_STRIDE + TYPE_KIND) / 8]
                    .store(self.kind.as_ptr() as usize, Ordering::Relaxed);
                types
                    .slot(i)
                    .unwrap()
                    .store(self.dry.as_ptr() as usize, Ordering::Relaxed);
            }
            types
        }

        fn intensity(&self) -> f32 {
            f32::from_bits(self.fx.load(Ordering::Relaxed))
        }
    }

    #[test]
    fn exact_build_and_checked_addresses_only() {
        let w = supported(IMAGE).unwrap();
        assert!(supported(&IMAGE[1..]).is_none());
        assert!(!valid_image(usize::MAX - 1, usize::MAX, &w));
        assert!(!valid_image(0x10000, 32, &w));
        for addr in [0, 1, 0x10000 - 8, usize::MAX - 7, usize::MAX] {
            assert!(Types::checked(addr, 19).is_none());
        }
        let world = World::new();
        let types = world.init();
        assert!(Types::checked(types.table, MAX_TYPES + 1).is_none());
        assert!(Types::checked(types.table, 17).is_none());
        assert!(Types::checked(types.table + 1, 19).is_none());
        assert!(types.record(usize::MAX).is_none());
        assert!(types.record(19).is_none());
        assert!(preset_rain(usize::MAX - 3).is_none());
    }

    #[test]
    fn dry_thunder_rains_with_the_storm_s_particles_until_it_clears() {
        let world = World::new();
        world.kind.store(THUNDER, Ordering::Relaxed);
        let types = world.init();
        set_word(types, 17, TYPE_PARTICLES, NO_PARTICLES);
        set_word(types, 18, TYPE_PARTICLES, 0x1234_5678);
        let mut state = State::default();
        state.update(Some(types), Some(Blend { next: 18, interp: 0.5, ..WET }), &world.fx);
        assert_eq!(types.preset(17), types.preset(10));
        assert_eq!(types.particles(17), Some(STORM_PARTICLES));
        assert_eq!(types.particles(18), Some(0x1234_5678));
        state.update(Some(types), Some(Blend { next: 18, interp: 0.5, ..WET }), &world.fx);
        assert_eq!(types.particles(17), Some(STORM_PARTICLES));
        state.update(Some(types), Some(DRY), &world.fx);
        assert_eq!(types.preset(17), Some(world.dry.as_ptr() as usize));
        assert_eq!(types.particles(17), Some(NO_PARTICLES));
        assert_eq!(types.particles(18), Some(0x1234_5678));
        assert!(storm_rain_asked(None));
        assert!(!storm_rain_asked(Some("0")));
    }

    #[test]
    fn dry_thunder_keeps_the_storm_s_own_strength_and_its_particles_are_claimed_again() {
        let world = World::new();
        world.kind.store(THUNDER, Ordering::Relaxed);
        world.wet[PRESET_RAIN / 4].store(0.4f32.to_bits(), Ordering::Relaxed);
        let types = world.init();
        set_word(types, 17, TYPE_PARTICLES, NO_PARTICLES);
        let mut state = State::default();
        for _ in 0..3 {
            state.update(Some(types), Some(WET), &world.fx);
            assert_eq!(world.intensity(), 0.4);
            assert_eq!(types.particles(17), Some(STORM_PARTICLES));
        }
        set_word(types, 17, TYPE_PARTICLES, NO_PARTICLES);
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.particles(17), Some(STORM_PARTICLES));
        types.slot(17).unwrap().store(world.dry.as_ptr() as usize, Ordering::Relaxed);
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(world.intensity(), 0.4);
        assert_eq!(types.preset(17), types.preset(10));
        state.update(Some(types), None, &world.fx);
        assert_eq!(types.particles(17), Some(NO_PARTICLES));
        assert_eq!(types.preset(17), Some(world.dry.as_ptr() as usize));
    }

    #[test]
    fn the_precipitation_raises_but_never_lowers_the_rain() {
        let world = World::new();
        world.kind.store(SHOWER, Ordering::Relaxed);
        let types = world.init();
        set_word(types, 17, TYPE_PARTICLES, 0x2045_4440);
        let mut state = State::default();
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.preset(17), types.preset(8));
        assert_eq!(world.intensity(), 1.0);
        set_word(types, 17, TYPE_PARTICLES, 0x2F81_3006);
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(world.intensity(), 0.75);
        state.update(Some(types), None, &world.fx);
        assert_eq!(types.particles(17), Some(0x2F81_3006));
        assert_eq!(world.intensity(), -1.0);
    }

    #[test]
    fn the_sky_of_a_wet_weather_follows_its_rain_and_comes_back() {
        const BASE_SKY: u32 = 0x42;
        let world = World::new();
        let types = world.init();
        let dry = Some(world.dry.as_ptr() as usize);
        set_word(types, 17, TYPE_ATMOSPHERE, OWN_SKY);
        set_word(types, 8, TYPE_ATMOSPHERE, BASE_SKY);
        let mut state = State::default();
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.preset(17), types.preset(8));
        assert_eq!(types.atmosphere(17), Some(BASE_SKY));
        state.update(Some(types), None, &world.fx);
        assert_eq!(types.preset(17), dry);
        assert_eq!(types.atmosphere(17), Some(OWN_SKY));
        set_word(types, 18, TYPE_ATMOSPHERE, BASE_SKY);
        state.update(Some(types), Some(Blend { prev: 18, ..WET }), &world.fx);
        assert_eq!(types.atmosphere(18), Some(BASE_SKY));
        state.update(Some(types), None, &world.fx);
        assert_eq!(types.atmosphere(18), Some(BASE_SKY));
        assert_eq!(types.preset(18), dry);
    }

    #[test]
    fn a_mission_stops_the_rain_at_once_and_keeps_the_sky_until_its_weather_leaves() {
        let world = World::new();
        world.kind.store(THUNDER, Ordering::Relaxed);
        let types = world.init();
        let dry = Some(world.dry.as_ptr() as usize);
        set_word(types, 17, TYPE_ATMOSPHERE, OWN_SKY);
        set_word(types, 17, TYPE_PARTICLES, NO_PARTICLES);
        let mut state = State::default();
        for _ in 0..2 {
            state.update(Some(types), Some(WET), &world.fx);
            assert_eq!((types.preset(17), types.atmosphere(17)), (types.preset(10), Some(0)));
            assert_eq!((types.particles(17), world.intensity()), (Some(STORM_PARTICLES), 0.75));
            for _ in 0..2 {
                state.hold(Some(types), WET, &world.fx);
                assert_eq!((types.preset(17), types.atmosphere(17)), (dry, Some(0)));
                assert_eq!((types.particles(17), world.intensity()), (Some(NO_PARTICLES), -1.0));
            }
        }
        for (interp, sky) in [(0.5, 0), (0.97, 0), (0.99, OWN_SKY)] {
            state.hold(Some(types), Blend { prev: 17, next: 0, interp }, &world.fx);
            assert_eq!(types.atmosphere(17), Some(sky), "{interp}");
        }
        assert_eq!(state.patches, [None; 2]);
    }

    #[test]
    fn turning_the_rain_off_during_a_mission_gives_the_sky_back_at_once() {
        let world = World::new();
        let types = world.init();
        set_word(types, 17, TYPE_ATMOSPHERE, OWN_SKY);
        let mut state = State::default();
        state.update(Some(types), Some(WET), &world.fx);
        state.hold(Some(types), WET, &world.fx);
        state.update(Some(types), None, &world.fx);
        assert_eq!(types.atmosphere(17), Some(OWN_SKY));
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.atmosphere(17), Some(0));
    }

    #[test]
    fn a_weather_that_came_during_a_mission_rains_under_its_own_sky_until_it_leaves() {
        let world = World::new();
        let types = world.init();
        set_word(types, 17, TYPE_ATMOSPHERE, OWN_SKY);
        let mut state = State::default();
        state.update(Some(types), Some(DRY), &world.fx);
        state.hold(Some(types), WET, &world.fx);
        assert_eq!((state.patches, types.atmosphere(17)), ([None; 2], Some(OWN_SKY)));
        for blend in [WET, WET, Blend { next: 0, interp: 0.5, ..WET }] {
            state.update(Some(types), Some(blend), &world.fx);
            assert_eq!((types.preset(17), types.atmosphere(17)), (types.preset(8), Some(OWN_SKY)));
        }
        state.hold(Some(types), WET, &world.fx);
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!((types.atmosphere(17), world.intensity()), (Some(OWN_SKY), 0.75));
        state.update(Some(types), Some(DRY), &world.fx);
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.atmosphere(17), Some(0));
    }

    #[test]
    fn the_sky_is_borrowed_after_a_mission_while_its_weather_hardly_shows_or_when_nothing_was_seen_before() {
        let world = World::new();
        let types = world.init();
        set_word(types, 17, TYPE_ATMOSPHERE, OWN_SKY);
        let coming = |interp| Blend { prev: 0, next: 17, interp };
        let mut state = State::default();
        state.update(Some(types), Some(DRY), &world.fx);
        state.hold(Some(types), coming(0.01), &world.fx);
        state.update(Some(types), Some(coming(0.015)), &world.fx);
        assert_eq!(types.atmosphere(17), Some(0));
        state.update(Some(types), None, &world.fx);
        let mut state = State::default();
        state.hold(Some(types), WET, &world.fx);
        assert_eq!(types.atmosphere(17), Some(OWN_SKY));
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.atmosphere(17), Some(0));
    }

    #[test]
    fn a_weather_shows_from_two_hundredths_of_the_blend() {
        let blend = |prev, next, interp| Blend { prev, next, interp };
        assert!(blend(17, 18, 0.5).shows(17) && blend(17, 18, 0.5).shows(18) && !blend(17, 18, 0.5).shows(0));
        assert!(!blend(17, 18, 0.01).shows(18) && !blend(17, 18, 0.99).shows(17));
        assert!(blend(17, -1, 1.0).shows(17) && blend(17, 17, 1.0).shows(17) && blend(17, 18, f32::NAN).shows(17));
        assert!(!blend(-1, -1, 0.0).shows(0));
    }

    #[test]
    fn a_rewritten_sky_is_claimed_again_and_a_new_one_is_left_alone() {
        let world = World::new();
        let types = world.init();
        set_word(types, 17, TYPE_ATMOSPHERE, OWN_SKY);
        let mut state = State::default();
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.atmosphere(17), Some(0));
        set_word(types, 17, TYPE_ATMOSPHERE, OWN_SKY);
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.atmosphere(17), Some(0));
        assert_eq!(types.preset(17), types.preset(8));
        set_word(types, 17, TYPE_ATMOSPHERE, 0x1234_5678);
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.atmosphere(17), Some(0x1234_5678));
        assert_eq!(types.preset(17), Some(world.dry.as_ptr() as usize));
        assert_eq!(world.intensity(), -1.0);
    }

    #[test]
    fn a_weather_that_rains_by_itself_only_gets_the_sky() {
        let world = World::new();
        let types = world.init();
        let wet = world.wet.as_ptr() as usize;
        types.slot(17).unwrap().store(wet, Ordering::Relaxed);
        set_word(types, 17, TYPE_ATMOSPHERE, OWN_SKY);
        let mut state = State::default();
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.preset(17), Some(wet));
        assert_eq!(types.atmosphere(17), Some(0));
        assert_eq!(world.intensity(), 0.75);
        state.update(Some(types), Some(DRY), &world.fx);
        assert_eq!(types.atmosphere(17), Some(OWN_SKY));
        assert_eq!(types.preset(17), Some(wet));
        assert_eq!(world.intensity(), -1.0);
        set_word(types, 17, TYPE_ATMOSPHERE, 0);
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(state.patches, [None; 2]);
        assert_eq!(world.intensity(), 0.75);
    }

    #[test]
    fn a_weather_that_starts_raining_by_itself_gets_its_preset_back_and_keeps_the_sky() {
        let world = World::new();
        world.kind.store(THUNDER, Ordering::Relaxed);
        let types = world.init();
        set_word(types, 17, TYPE_ATMOSPHERE, OWN_SKY);
        set_word(types, 17, TYPE_PARTICLES, NO_PARTICLES);
        let mut state = State::default();
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.preset(17), types.preset(10));
        assert_eq!(types.particles(17), Some(STORM_PARTICLES));
        world.dry[PRESET_RAIN / 4].store(0.5f32.to_bits(), Ordering::Relaxed);
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.preset(17), Some(world.dry.as_ptr() as usize));
        assert_eq!(types.atmosphere(17), Some(0));
        assert_eq!(types.particles(17), Some(NO_PARTICLES));
        assert_eq!(world.intensity(), 0.5);
        state.update(Some(types), None, &world.fx);
        assert_eq!(types.atmosphere(17), Some(OWN_SKY));
    }

    #[test]
    fn the_rainy_sky_stays_when_only_the_preset_is_put_back() {
        let world = World::new();
        let types = world.init();
        let dry = world.dry.as_ptr() as usize;
        set_word(types, 17, TYPE_ATMOSPHERE, OWN_SKY);
        let mut state = State::default();
        state.update(Some(types), Some(WET), &world.fx);
        types.slot(17).unwrap().store(dry, Ordering::Relaxed);
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.preset(17), types.preset(8));
        assert_eq!(types.atmosphere(17), Some(0));
        assert_eq!(world.intensity(), 0.75);
        state.update(Some(types), Some(DRY), &world.fx);
        assert_eq!(types.preset(17), Some(dry));
        assert_eq!(types.atmosphere(17), Some(OWN_SKY));
        assert_eq!(world.intensity(), -1.0);
    }

    #[test]
    fn the_sky_comes_back_after_the_preset_did_but_not_under_another_preset() {
        let world = World::new();
        let types = world.init();
        let dry = world.dry.as_ptr() as usize;
        set_word(types, 17, TYPE_ATMOSPHERE, OWN_SKY);
        let mut state = State::default();
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.atmosphere(17), Some(0));
        types.slot(17).unwrap().store(dry, Ordering::Relaxed);
        state.update(Some(types), None, &world.fx);
        assert_eq!(types.atmosphere(17), Some(OWN_SKY));
        state.update(Some(types), Some(WET), &world.fx);
        let other = world.wet.as_ptr() as usize + 4;
        types.slot(17).unwrap().store(other, Ordering::Relaxed);
        state.update(Some(types), None, &world.fx);
        assert_eq!(types.atmosphere(17), Some(0));
        assert_eq!(types.preset(17), Some(other));
    }

    #[test]
    fn a_rebuilt_record_of_another_kind_keeps_its_own_words() {
        let world = World::new();
        world.kind.store(THUNDER, Ordering::Relaxed);
        let types = world.init();
        set_word(types, 17, TYPE_PARTICLES, NO_PARTICLES);
        let mut state = State::default();
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.particles(17), Some(STORM_PARTICLES));
        world.kind.store(0x614A_1F91, Ordering::Relaxed);
        state.update(Some(types), None, &world.fx);
        assert_eq!(types.particles(17), Some(STORM_PARTICLES));
        assert_eq!(types.preset(17), types.preset(10));
    }

    #[test]
    fn wet_blend_releases_both_presets_and_fx_on_dry_or_disable() {
        let world = World::new();
        let types = world.init();
        let mut state = State::default();
        for stop in [Some(DRY), None] {
            state.update(
                Some(types),
                Some(Blend {
                    next: 0,
                    interp: 0.5,
                    ..WET
                }),
                &world.fx,
            );
            assert_eq!(world.intensity(), 0.375);
            assert_eq!(types.preset(17), types.preset(8));
            assert_eq!(types.preset(18), Some(world.dry.as_ptr() as usize));
            state.update(Some(types), Some(Blend { next: 18, ..WET }), &world.fx);
            assert_eq!(types.preset(18), types.preset(8));
            assert_eq!(world.intensity(), 0.75);
            state.update(Some(types), stop, &world.fx);
            for index in [17, 18] {
                assert_eq!(types.preset(index), Some(world.dry.as_ptr() as usize));
            }
            assert_eq!(world.intensity(), -1.0);
        }
    }

    #[test]
    fn load_rechecks_rebuilt_records_and_never_restores_into_another_table() {
        let a = World::new();
        let b = World::new();
        let mut state = State::default();
        let first = a.init();
        state.update(Some(first), Some(WET), &a.fx);
        a.init();
        state.update(Some(first), Some(WET), &a.fx);
        assert_eq!(first.preset(17), first.preset(8));
        let second = b.init();
        state.update(Some(second), Some(WET), &a.fx);
        assert_eq!(second.preset(17), second.preset(8));
        state.update(Some(second), None, &a.fx);
        assert_eq!(second.preset(17), Some(b.dry.as_ptr() as usize));
        assert_eq!(first.preset(17), first.preset(8));
        assert_eq!(a.intensity(), -1.0);
        state.update(Some(second), Some(WET), &a.fx);
        state.update(None, None, &a.fx);
        assert_eq!(a.intensity(), -1.0);
    }

    #[test]
    fn shrunk_count_at_same_table_preserves_patch_until_recovery() {
        let world = World::new();
        let full = world.init();
        let mut state = State::default();
        state.update(Some(full), Some(Blend { prev: 18, next: -1, interp: 0.0 }), &world.fx);
        assert_eq!(full.preset(18), full.preset(8));
        assert_eq!(world.intensity(), 0.75);
        let shrunk = Types::checked(full.table, 18).unwrap();
        state.update(Some(shrunk), None, &world.fx);
        assert_eq!(world.intensity(), -1.0);
        state.update(Some(full), None, &world.fx);
        assert_eq!(full.preset(18), Some(world.dry.as_ptr() as usize));
        assert_eq!(world.intensity(), -1.0);
    }

    #[test]
    fn transient_unavailable_table_preserves_patches_until_restore() {
        let world = World::new();
        let types = world.init();
        let mut state = State::default();
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.preset(17), types.preset(8));
        assert_eq!(world.intensity(), 0.75);
        state.update(None, Some(WET), &world.fx);
        assert_eq!(world.intensity(), -1.0);
        state.update(Some(types), None, &world.fx);
        assert_eq!(types.preset(17), Some(world.dry.as_ptr() as usize));
        assert_eq!(world.intensity(), -1.0);
    }

    #[test]
    fn new_game_owned_values_survive_release_and_wet_updates() {
        let world = World::new();
        let types = world.init();
        let mut state = State::default();
        for special in [0.25f32, f32::INFINITY, f32::NAN] {
            let bits = special.to_bits();
            world.fx.store(bits, Ordering::Relaxed);
            state.update(Some(types), Some(WET), &world.fx);
            assert_eq!(world.fx.load(Ordering::Relaxed), bits);
            state.update(Some(types), None, &world.fx);
            assert_eq!(world.fx.load(Ordering::Relaxed), bits);
        }

        world.fx.store((-1.0f32).to_bits(), Ordering::Relaxed);
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(world.intensity(), 0.75);
        types.slot(17).unwrap().store(0, Ordering::Relaxed);
        world.fx.store(0.1f32.to_bits(), Ordering::Relaxed);
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(types.preset(17), types.preset(8));
        assert_eq!(world.intensity(), 0.1);
        state.update(Some(types), None, &world.fx);
        assert_eq!(types.preset(17), Some(0));
        assert_eq!(world.intensity(), 0.1);
        world.fx.store((-1.0f32).to_bits(), Ordering::Relaxed);
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(world.intensity(), 0.75);
        state.update(Some(types), None, &world.fx);
        assert_eq!(world.intensity(), -1.0);
        assert_eq!(types.preset(17), Some(0));
    }

    #[test]
    fn invalid_or_partial_weather_never_leaves_a_partial_patch() {
        let world = World::new();
        let types = world.init();
        let mut state = State::default();
        let bad = usize::MAX - 3;
        for index in [12, 18] {
            types.slot(index).unwrap().store(bad, Ordering::Relaxed);
            state.update(Some(types), Some(Blend { next: 18, ..WET }), &world.fx);
            assert_eq!(types.preset(17), Some(world.dry.as_ptr() as usize));
            assert_eq!(world.intensity(), -1.0);
            world.init();
        }
        state.update(Some(types), Some(WET), &world.fx);
        state.update(Some(types), Some(Blend { next: 19, ..WET }), &world.fx);
        assert_eq!(world.intensity(), -1.0);
        assert_eq!(types.preset(17), Some(world.dry.as_ptr() as usize));
        world.wet[6].store(f32::NAN.to_bits(), Ordering::Relaxed);
        state.update(Some(types), Some(WET), &world.fx);
        assert_eq!(world.intensity(), -1.0);
    }

    #[test]
    fn working_rain_is_left_in_place_and_particle_intensity_is_capped() {
        let world = World::new();
        let types = world.init();
        world.wet[6].store(1.5f32.to_bits(), Ordering::Relaxed);
        let mut state = State::default();
        state.update(Some(types), Some(Blend { prev: 8, ..WET }), &world.fx);
        assert_eq!(state.patches, [None; 2]);
        assert_eq!(world.intensity(), 1.0);
        state.update(Some(types), Some(DRY), &world.fx);
        assert_eq!(world.intensity(), -1.0);
    }

    #[test]
    fn mission_and_cutscene_own_weather_while_forced_freeroam_stays_active() {
        use std::sync::atomic::AtomicU8;
        let mission = AtomicU8::new(0);
        let manager = [AtomicU32::new(0), AtomicU32::new(0)];
        let mgr = AtomicUsize::new(manager.as_ptr() as usize);
        let force = AtomicU32::new(17);
        let override_type = AtomicU32::new(u32::MAX);
        let globals = WeatherGlobals {
            on_mission_flag: mission.as_ptr() as usize,
            atmos_preset_mgr_ptr: mgr.as_ptr() as usize,
            force_type_idx: force.as_ptr() as usize,
            override_type_idx: override_type.as_ptr() as usize,
        };
        let site = Site { base: 0, globals };
        assert!(!site.mission_or_cutscene());
        assert_eq!(
            site.active_blend(),
            Blend {
                prev: 17,
                next: -1,
                interp: 0.0,
            }
        );
        override_type.store(18, Ordering::Relaxed);
        assert_eq!(
            site.active_blend(),
            Blend {
                prev: 18,
                next: -1,
                interp: 0.0,
            }
        );
        let world = World::new();
        let types = world.init();
        let mut state = State::default();
        state.update(Some(types), Some(site.active_blend()), &world.fx);
        assert_eq!(types.preset(18), types.preset(8));
        assert_eq!(world.intensity(), 0.75);

        mission.store(1, Ordering::Relaxed);
        assert!(site.mission_or_cutscene());
        state.hold(Some(types), site.active_blend(), &world.fx);
        assert_eq!((state.patches, world.intensity()), ([None; 2], -1.0));
        mission.store(0, Ordering::Relaxed);
        assert!(!site.mission_or_cutscene());

        manager[1].store(1, Ordering::Relaxed);
        assert!(site.mission_or_cutscene());
        manager[1].store(0, Ordering::Relaxed);
        assert!(!site.mission_or_cutscene());

        mgr.store(usize::MAX - 3, Ordering::Relaxed);
        assert!(site.mission_or_cutscene());
    }

    #[test]
    fn shrink_and_blend_change_with_two_owned_patches_restores_in_bounds_slot() {
        let world = World::new();
        let types = world.init();
        let mut state = State::default();
        let orig_17 = types.preset(17);
        let orig_18 = types.preset(18);
        assert_ne!(orig_17, types.preset(8));
        assert_ne!(orig_18, types.preset(8));

        state.update(
            Some(types),
            Some(Blend { prev: 17, next: 18, interp: 0.5 }),
            &world.fx,
        );
        assert_eq!(types.preset(17), types.preset(8));
        assert_eq!(types.preset(18), types.preset(8));

        let shrunk = Types { count: 18, ..types };
        state.update(
            Some(shrunk),
            Some(Blend { prev: 17, next: -1, interp: 0.0 }),
            &world.fx,
        );
        assert_eq!(types.preset(17), orig_17);
        assert_eq!(types.preset(18), types.preset(8));
        assert_eq!(world.intensity(), -1.0);

        state.update(
            Some(types),
            Some(Blend { prev: 0, next: -1, interp: 0.0 }),
            &world.fx,
        );
        assert_eq!(types.preset(17), orig_17);
        assert_eq!(types.preset(18), orig_18);
    }

    #[test]
    fn all_region_probes_use_the_counted_call_site() {
        let calls = include_str!("rain.rs")
            .lines()
            .filter(|line| !line.trim_start().starts_with("fn VirtualQuery"))
            .map(|line| line.matches(concat!("VirtualQuery", "(")).count())
            .sum::<usize>();
        assert_eq!(calls, 1);
    }

    #[test]
    fn weather_ticks_probe_only_on_warmup_and_root_changes() {
        let world = World::new();
        let replacement = World::new();
        let table = world.init().table;
        let other_table = replacement.init().table;
        let managers = [const { [const { AtomicU32::new(0) }; 2] }; 2];
        let mgr = managers[0].as_ptr() as usize;
        let other_mgr = managers[1].as_ptr() as usize;
        let mut state = State::default();

        let mut image = vec![0u64; (INTERP - RAIN_FX_OVERRIDE) / 8 + 1];
        let site = Site {
            base: image.as_mut_ptr() as usize - RAIN_FX_OVERRIDE,
            globals: WeatherGlobals {
                on_mission_flag: RAIN_FX_OVERRIDE + 4,
                atmos_preset_mgr_ptr: RAIN_FX_OVERRIDE + 8,
                force_type_idx: RAIN_FX_OVERRIDE + 16,
                override_type_idx: RAIN_FX_OVERRIDE + 20,
            },
        };
        let field = |rva| unsafe { AtomicU32::from_ptr((site.base + rva) as *mut u32) };
        field(WEATHER_TYPE_COUNT).store(19, Ordering::Relaxed);
        field(site.globals.force_type_idx).store(u32::MAX, Ordering::Relaxed);
        field(site.globals.override_type_idx).store(u32::MAX, Ordering::Relaxed);
        field(RAIN_FX_OVERRIDE).store((-1.0f32).to_bits(), Ordering::Relaxed);
        let mut run = |table: usize, manager: usize, prev: u32, next: u32, interp: f32, expected: f32| {
            field(PREV_TYPE_IDX).store(prev, Ordering::Relaxed);
            field(NEXT_TYPE_IDX).store(next, Ordering::Relaxed);
            field(INTERP).store(interp.to_bits(), Ordering::Relaxed);
            REGION_PROBES.set(0);
            unsafe {
                ((site.base + WEATHER_TYPES_PTR) as *mut usize).write(table);
                ((site.base + site.globals.atmos_preset_mgr_ptr) as *mut usize).write(manager);
                tick_at(&site, &mut state, true);
            }
            assert_eq!(field(RAIN_FX_OVERRIDE).load(Ordering::Relaxed), expected.to_bits());
            REGION_PROBES.get()
        };
        assert!(run(table, mgr, 17, 18, 0.5, 0.75) > 0);
        for _ in 0..32 {
            assert_eq!(run(table, mgr, 17, 18, 0.25, 0.75), 0);
            assert_eq!(run(table, mgr, 18, 0, 0.5, 0.375), 0);
            assert_eq!(run(table, mgr, 0, u32::MAX, 0.0, -1.0), 0);
            assert_eq!(run(table, mgr, 0, 17, 0.75, 0.5625), 0);
        }
        for (table, manager) in [(other_table, mgr), (other_table, other_mgr), (other_table, 0), (other_table, mgr)] {
            assert!(run(table, manager, 17, 18, 0.5, 0.75) > 0);
            assert_eq!(run(table, manager, 17, 18, 0.5, 0.75), 0);
        }
        assert!(run(0, mgr, 17, 18, 0.5, -1.0) > 0);
        assert_eq!(run(0, 0, 17, 18, 0.5, -1.0), 0);
        assert!(run(other_table, mgr, 17, 18, 0.5, 0.75) > 0);
        assert_eq!(run(other_table, mgr, 17, 18, 0.5, 0.75), 0);

        let tick = |state: &mut State, enabled| {
            REGION_PROBES.set(0);
            unsafe { tick_at(&site, state, enabled) };
            assert_eq!(REGION_PROBES.get(), 0);
        };
        for owner in [field(site.globals.on_mission_flag), &managers[0][1]] {
            assert!(state.patches.iter().any(Option::is_some));
            owner.store(1, Ordering::Relaxed);
            for _ in 0..8 {
                tick(&mut state, true);
                assert_eq!(state.patches, [None; 2]);
                assert!(state.fx.is_none());
            }
            owner.store(0, Ordering::Relaxed);
            tick(&mut state, true);
        }

        field(WEATHER_TYPE_COUNT).store(18, Ordering::Relaxed);
        for _ in 0..8 {
            tick(&mut state, false);
            assert!(state.patches.iter().flatten().any(|p| p.index == 18));
            assert!(state.fx.is_none());
        }
        field(WEATHER_TYPE_COUNT).store(19, Ordering::Relaxed);
        tick(&mut state, false);
        assert_eq!(state.patches, [None; 2]);
    }

    #[test]
    fn mapped_cache_rechecks_permissions_and_cleared_regions() {
        let world = World::new();
        let types = world.init();
        REGION_PROBES.set(0);
        let mut cache = MappedCache::new();
        cache.record(MappedRegion {
            base: types.table,
            end: types.table + 0x1000,
            writable: false,
        });
        assert!(cache.check(types.table, 8, false));
        assert_eq!(REGION_PROBES.get(), 0);
        assert!(cache.check(types.table, 8, true));
        assert_eq!(REGION_PROBES.get(), 1);

        assert!(!cache.check(0, 4, false));
        assert!(!cache.check(usize::MAX - 3, 4, false));

        let before_clear = REGION_PROBES.get();
        cache.clear();
        assert!(cache.check(types.table, 8, true));
        assert_eq!(REGION_PROBES.get(), before_clear + 1);
    }
}
