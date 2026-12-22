// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Mutex, OnceLock};

use crate::modules::storage::files::host;
use coroq_gpu::platform::processors::{RankedCpuSet, cpu_as};
use coroq_gpu::platform::thread_policy::HybridTopology;
use crate::{HleModule, hle_export};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupAffinity {
    mask: usize,
    group: u16,
    reserved: [u16; 3],
}

const CONSOLE_PROCESSORS: usize = 14;

#[derive(Clone, Copy)]
enum CoreMapFailure {
    NotTold,
    Groups,
    Few(usize),
}

fn core_map() -> &'static Result<[u64; CONSOLE_PROCESSORS], CoreMapFailure> {
    static CORE_MAP: OnceLock<Result<[u64; CONSOLE_PROCESSORS], CoreMapFailure>> = OnceLock::new();
    CORE_MAP.get_or_init(|| {
        let cores = console_core_masks();
        match &cores {
            Ok(cores) => tracing::info!(
                "thread placement: a console processor is a host core; console processors 0 to {} are the host's \
                 processors {}",
                CONSOLE_PROCESSORS - 1,
                cores.iter().map(|&core| mask_ranges(core)).collect::<Vec<_>>().join(", ")
            ),
            Err(why) => tracing::info!(
                "thread placement: the host has no core for each of the console's {CONSOLE_PROCESSORS} processors \
                 ({}); the title's placement of its threads is not passed on",
                match why {
                    CoreMapFailure::NotTold => "it would not describe its cores".to_owned(),
                    CoreMapFailure::Groups => "its processors are in more than one group".to_owned(),
                    CoreMapFailure::Few(cores) => format!("it has {cores} cores of its fastest kind"),
                }
            ),
        }
        cores
    })
}

const RELATION_CORE: u32 = 0;
const RELATION_CACHE: u32 = 2;

fn processor_entries(relation: u32) -> Option<Vec<Vec<u8>>> {
    let describe = host!("kernel32.dll", "GetLogicalProcessorInformationEx": extern "system" fn(u32, *mut u8, *mut u32) -> i32);
    let mut len = 0u32;
    describe(relation, std::ptr::null_mut(), &mut len);
    let mut words = vec![0u64; (len as usize).div_ceil(8)];
    if len == 0 || describe(relation, words.as_mut_ptr().cast(), &mut len) == 0 {
        return None;
    }
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).take(len as usize).collect();
    let mut entries = Vec::new();
    let mut at = 0;
    while at + 8 <= bytes.len() {
        let size = read_le(&bytes, at + 4, 4) as usize;
        if size < 8 || at + size > bytes.len() {
            return None;
        }
        if read_le(&bytes, at, 4) as u32 == relation {
            entries.push(bytes[at..at + size].to_vec());
        }
        at += size;
    }
    Some(entries)
}

fn read_le(bytes: &[u8], at: usize, n: usize) -> u64 {
    bytes[at..at + n].iter().rev().fold(0u64, |v, &b| v << 8 | u64::from(b))
}

fn cores_with_class() -> Result<Vec<(u8, u64)>, CoreMapFailure> {
    const CORE_ENTRY_LEN: usize = 48;
    let mut found = Vec::new();
    for entry in processor_entries(RELATION_CORE).ok_or(CoreMapFailure::NotTold)? {
        if entry.len() < CORE_ENTRY_LEN {
            return Err(CoreMapFailure::NotTold);
        }
        if read_le(&entry, 30, 2) != 1 || read_le(&entry, 40, 2) != 0 {
            return Err(CoreMapFailure::Groups);
        }
        found.push((entry[9], read_le(&entry, 32, 8)));
    }
    Ok(cpu_as::cores(found))
}

fn l3_caches() -> Vec<(u64, u64)> {
    const CACHE_ENTRY_LEN: usize = 56;
    let found = processor_entries(RELATION_CACHE)
        .unwrap_or_default()
        .iter()
        .filter(|entry| entry.len() >= CACHE_ENTRY_LEN && entry[8] == 3 && read_le(entry, 48, 2) == 0)
        .map(|entry| (read_le(entry, 12, 4), read_le(entry, 40, 8)))
        .collect();
    cpu_as::caches(found)
}

fn better_core_mask(cores: &[(u8, u64)], caches: &[(u64, u64)], allowed: u64, min: u32) -> Option<u64> {
    let one = one_l3();
    let better = better_of(cores, caches, allowed, one, min)?;
    let all = better_of(cores, caches, allowed, false, min)?;
    if better != all {
        tracing::info!(
            better = mask_ranges(better),
            all = mask_ranges(all),
            "thread placement: L3 caches of the same size share the fastest cores; the first that gives the title \
             enough processors is taken, so that its threads and the layer's frame threads share one cache \
             (COROQ_CORES_L3=all: all of them, as before)"
        );
    }
    Some(better)
}

fn better_of(cores: &[(u8, u64)], caches: &[(u64, u64)], allowed: u64, one: bool, min: u32) -> Option<u64> {
    let fastest = cores.iter().map(|core| core.0).max()?;
    let fast = cores.iter().filter(|core| core.0 == fastest).fold(0, |all, core| all | core.1);
    let shared: Vec<(u64, u64)> = caches.iter().copied().filter(|cache| cache.1 & fast != 0).collect();
    let largest = shared.iter().map(|cache| cache.0).max();
    let mut domains: Vec<u64> = shared.iter().filter(|cache| Some(cache.0) == largest).map(|cache| cache.1).collect();
    domains.sort_unstable_by_key(|mask| mask.trailing_zeros());
    if one && domains.len() > 1 {
        let enough = |mask: &&u64| (**mask & fast & allowed).count_ones() >= min.max(1);
        if let Some(first) = domains.iter().find(enough) {
            return Some(first & fast);
        }
    }
    let under = domains.iter().fold(0, |all, mask| all | mask);
    Some(if under & fast != 0 { under & fast } else { fast })
}

fn one_l3() -> bool {
    static ONE: OnceLock<bool> = OnceLock::new();
    *ONE.get_or_init(|| one_l3_asked(std::env::var("COROQ_CORES_L3").ok().as_deref()))
}

fn one_l3_asked(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim), Some("all" | "0" | "off"))
}

pub(crate) fn process_cores() -> Option<usize> {
    static CORES: OnceLock<Option<usize>> = OnceLock::new();
    *CORES.get_or_init(|| {
        let process = host!("kernel32.dll", "GetCurrentProcess": extern "system" fn() -> *mut c_void)();
        let get = host!("kernel32.dll", "GetProcessAffinityMask": extern "system" fn(*mut c_void, *mut usize, *mut usize) -> i32);
        let (mut allowed, mut system) = (0usize, 0usize);
        if get(process, &mut allowed, &mut system) == 0 {
            return None;
        }
        let cores = cores_with_class().ok()?;
        Some(cores.iter().filter(|core| core.1 & allowed as u64 != 0).count())
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlacementMode {
    #[default]
    Fast,
    Title,
    Free,
    Auto,
    NoLpe,
}

pub const WORDS: [&str; 5] = ["fast", "title", "free", "auto", "no-lpe"];

impl PlacementMode {
    pub const ALL: [PlacementMode; 5] =
        [PlacementMode::Fast, PlacementMode::Title, PlacementMode::Free, PlacementMode::Auto, PlacementMode::NoLpe];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn word(self) -> &'static str {
        WORDS[self.index()]
    }

    pub fn of_word(word: &str) -> Option<PlacementMode> {
        let word = word.trim();
        if word.eq_ignore_ascii_case("nolpe") || word.eq_ignore_ascii_case("no_lpe") {
            return Some(PlacementMode::NoLpe);
        }
        PlacementMode::ALL.into_iter().find(|m| m.word().eq_ignore_ascii_case(word))
    }
}

static SETTING: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_setting(mode: PlacementMode) {
    SETTING.store(mode as u8, Relaxed);
    if let Some(decided) = PLACEMENT_MODE.get()
        && *decided != mode
    {
        tracing::info!(asked = mode.word(), kept = decided.word(), "thread placement: decided already; cpu_placement waits for the next start");
    }
}

fn setting() -> PlacementMode {
    PlacementMode::ALL.get(usize::from(SETTING.load(Relaxed))).copied().unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ByTopology {
    Auto,
    NoLpe,
}

fn by_topology_of(mode: PlacementMode) -> Option<ByTopology> {
    match mode {
        PlacementMode::Auto => Some(ByTopology::Auto),
        PlacementMode::NoLpe => Some(ByTopology::NoLpe),
        PlacementMode::Fast | PlacementMode::Title | PlacementMode::Free => None,
    }
}

fn by_topology() -> Option<ByTopology> {
    static BY: OnceLock<Option<ByTopology>> = OnceLock::new();
    *BY.get_or_init(|| by_topology_of(forced().unwrap_or_else(setting)))
}

fn forced_of(value: Option<&str>) -> Option<PlacementMode> {
    let value = value.map(str::trim).filter(|v| !v.is_empty())?;
    Some(PlacementMode::of_word(value).unwrap_or_else(|| {
        tracing::warn!("thread placement: COROQ_CORES={value} is none of fast, title, free, auto and no-lpe; fast is used");
        PlacementMode::Fast
    }))
}

pub fn forced() -> Option<PlacementMode> {
    static FORCED: OnceLock<Option<PlacementMode>> = OnceLock::new();
    *FORCED.get_or_init(|| forced_of(std::env::var("COROQ_CORES").ok().as_deref()))
}

fn mode_from(forced: Option<PlacementMode>, file: PlacementMode) -> (PlacementMode, &'static str) {
    match forced {
        Some(mode) => (mode, "COROQ_CORES"),
        None => (file, "graphics.json's cpu_placement (fast where it has none)"),
    }
}

static PLACEMENT_MODE: OnceLock<PlacementMode> = OnceLock::new();

fn mode() -> PlacementMode {
    *PLACEMENT_MODE.get_or_init(|| {
        if let Some(by) = by_topology() {
            let source = if forced().is_some() { "COROQ_CORES" } else { "graphics.json's cpu_placement" };
            tracing::info!(mode = ?by, "thread placement: chosen from the CPU's topology ({source})");
            return PlacementMode::Fast;
        }
        let (mode, by) = mode_from(forced(), setting());
        tracing::info!(mode = mode.word(), "thread placement: the mode as {by} says");
        if mode == PlacementMode::Free {
            tracing::info!("thread placement: free; nothing is bound");
        }
        mode
    })
}

pub fn start() {
    boost_start();
    let mask = bind_mask();
    if let Some(offload) = offload_mask() {
        coroq_gpu::platform::processors::set_offload(offload);
    }
    if let Some((frame, slower)) = hybrid_split() {
        coroq_gpu::platform::processors::set_hybrid(frame, slower);
    }
    if cpu_set_report(std::env::var("COROQ_HYBRID_CPUSETS").ok().as_deref()) {
        tracing::info!(
            mode = ?mode(),
            title_and_frame_mask = ?mask.map(|m| format!("{m:#x}")),
            "thread placement: COROQ_HYBRID_CPUSETS=1"
        );
        coroq_gpu::platform::processors::report_cpu_sets();
    } else {
        tracing::info!("thread placement: COROQ_HYBRID_CPUSETS=0");
    }
    if bind_plan() != BindPlan::None {
        coroq_gpu::on_frame_thread(bind_frame_thread);
        #[cfg(feature = "diagnostics")]
        coroq_gpu::on_report(report);
    }
}

fn cpu_set_report(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BindPlan {
    Hard(usize),
    Split { title: usize, layer: usize, console: bool },
    NoLpe(u64),
    None,
}

fn bind_plan() -> BindPlan {
    static PLAN: OnceLock<BindPlan> = OnceLock::new();
    *PLAN.get_or_init(|| match by_topology() {
        Some(by) => topology_plan(by),
        None if mode() == PlacementMode::Fast => pick_bind_plan(),
        None => BindPlan::None,
    })
}

fn bind_mask() -> Option<usize> {
    match bind_plan() {
        BindPlan::Hard(mask) | BindPlan::Split { title: mask, .. } => Some(mask),
        BindPlan::NoLpe(_) | BindPlan::None => None,
    }
}

static OFFLOAD: AtomicU64 = AtomicU64::new(0);

fn offload_mask() -> Option<u64> {
    let _ = bind_plan();
    Some(OFFLOAD.load(Relaxed)).filter(|&mask| mask != 0)
}

static SLOWER: AtomicU64 = AtomicU64::new(0);

const SLOWER_MIN: u32 = 4;

fn slower_beside(cores: &[(u8, u64)], allowed: u64, frame: u64) -> u64 {
    let fastest = cores.iter().map(|core| core.0).max().unwrap_or_default();
    let slower = cores.iter().filter(|core| core.0 < fastest).fold(0, |all, core| all | core.1) & allowed & !frame;
    if slower.count_ones() >= SLOWER_MIN { slower } else { 0 }
}

fn hybrid_split() -> Option<(usize, usize)> {
    let frame = bind_mask()?;
    let slower = SLOWER.load(Relaxed);
    (slower != 0).then(|| (frame.count_ones() as usize, slower.count_ones() as usize))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CcdMode {
    Ccd,
    Split,
    Console,
    Off,
}

fn ccd_mode_of(value: Option<&str>) -> CcdMode {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off" | "fast" | "false" | "no") => CcdMode::Off,
        Some("split") => CcdMode::Split,
        Some("console" | "ccx") => CcdMode::Console,
        _ => CcdMode::Ccd,
    }
}

fn ccd_mode() -> CcdMode {
    static MODE: OnceLock<CcdMode> = OnceLock::new();
    *MODE.get_or_init(|| {
        use coroq_gpu::platform::thread_policy::{CpuVendor, cpu_vendor};
        if cpu_vendor() != CpuVendor::Amd {
            return CcdMode::Off;
        }
        let mode = ccd_mode_of(std::env::var("COROQ_CORES_CCD").ok().as_deref());
        tracing::info!(
            mode = ?mode,
            "thread placement: on an AMD processor with several L3 domains, the title's and the layer's frame threads \
             share one and the other takes background work (COROQ_CORES_CCD: ccd by default, split keeps the layer's \
             frame threads on the other domain, console also places the title's threads by the console core complex \
             they ask for, 0 places as fast)"
        );
        mode
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CcdPlan {
    Colocate { title: u64, offload: u64 },
    Split { title: u64, layer: u64 },
    None,
}

fn ccd_plan(cores: &[(u8, u64)], allowed: u64, preferred: u64, mode: CcdMode) -> CcdPlan {
    let Some(fastest) = cores.iter().map(|core| core.0).max() else { return CcdPlan::None };
    let fast = cores.iter().filter(|core| core.0 == fastest).fold(0, |all, core| all | core.1);
    let mut title = preferred & allowed;
    if title == 0 {
        title = fast & allowed;
    }
    if title == 0 {
        title = allowed;
    }
    let rest = fast & allowed & !title;
    let alike = cores.iter().all(|&(_, mask)| mask & !fast == 0);
    if mode == CcdMode::Off || rest.count_ones() < 8 || !alike {
        return CcdPlan::None;
    }
    let console = title.count_ones() >= CONSOLE_PROCESSORS as u32;
    if mode == CcdMode::Ccd && console {
        return CcdPlan::Colocate { title, offload: rest };
    }
    if title == preferred || console { CcdPlan::Split { title, layer: rest } } else { CcdPlan::None }
}

fn ccd_layout(caches: &[(u64, u64)], fast: u64) -> &'static str {
    let mut domains: Vec<(u64, u64)> = Vec::new();
    for &(size, mask) in caches {
        let mask = mask & fast;
        if size == 0 || mask == 0 {
            continue;
        }
        match domains.iter_mut().find(|domain| domain.1 == mask) {
            Some(domain) => domain.0 = domain.0.max(size),
            None => domains.push((size, mask)),
        }
    }
    let sizes = || domains.iter().map(|domain| domain.0);
    match domains.len() {
        0 => "unknown",
        1 => "single-l3",
        _ if sizes().max() == sizes().min() => "multi-ccd",
        _ => "multi-ccd-x3d",
    }
}

fn caches_text(caches: &[(u64, u64)]) -> String {
    caches.iter().map(|&(size, mask)| format!("{} MiB over {}", size >> 20, mask_ranges(mask))).collect::<Vec<_>>().join("; ")
}

fn cores_are_hybrid(cores: &[(u8, u64)]) -> bool {
    cores.first().is_some_and(|first| cores.iter().any(|core| core.0 != first.0))
}

fn no_lpe_mask(topo: &HybridTopology, allowed: u64) -> Option<u64> {
    if topo.lpe_lps.is_empty() {
        return None;
    }
    let non_lpe = topo.p_l3_mask & allowed;
    let lpe = topo.lpe_mask & allowed;
    (non_lpe != 0 && lpe != 0 && non_lpe != allowed).then_some(non_lpe)
}

fn leaves_the_console_its_processors(topo: &HybridTopology, allowed: u64) -> bool {
    !topo.ring_e_lps.is_empty() && (topo.p_l3_mask & allowed).count_ones() >= CONSOLE_PROCESSORS as u32
}

fn plan_for_topology(by: ByTopology, intel: bool, topo: Option<&HybridTopology>, cores: &[(u8, u64)], allowed: u64) -> Option<Option<u64>> {
    let lpe_topology = topo.filter(|t| t.is_hybrid && !t.lpe_lps.is_empty());
    match by {
        ByTopology::NoLpe => Some(lpe_topology.and_then(|t| no_lpe_mask(t, allowed))),
        ByTopology::Auto if intel && cores_are_hybrid(cores) => Some(
            lpe_topology
                .filter(|t| leaves_the_console_its_processors(t, allowed))
                .and_then(|t| no_lpe_mask(t, allowed)),
        ),
        ByTopology::Auto => None,
    }
}

fn topology_plan(by: ByTopology) -> BindPlan {
    use coroq_gpu::platform::thread_policy::{CpuVendor, cpu_vendor, hybrid_topology};
    let process = host!("kernel32.dll", "GetCurrentProcess": extern "system" fn() -> *mut c_void)();
    let get = host!("kernel32.dll", "GetProcessAffinityMask": extern "system" fn(*mut c_void, *mut usize, *mut usize) -> i32);
    let (mut allowed, mut system) = (0usize, 0usize);
    if get(process, &mut allowed, &mut system) == 0 {
        tracing::warn!("thread placement: the host would not say the process's processors; nothing is bound");
        return BindPlan::None;
    }
    let Ok(cores) = cores_with_class() else {
        tracing::info!("thread placement: the host does not describe its cores in one group; nothing is bound");
        return BindPlan::None;
    };
    let topo = hybrid_topology()
        .cloned()
        .or_else(|| HybridTopology::from_masks(&cores, &l3_caches(), allowed as u64));
    let intel = cpu_vendor() == CpuVendor::Intel;
    match plan_for_topology(by, intel, topo.as_ref(), &cores, allowed as u64) {
        Some(Some(non_lpe)) => {
            let lpe = topo.as_ref().map_or(0, |t| t.lpe_mask & allowed as u64);
            tracing::info!(
                non_lpe = mask_ranges(non_lpe),
                lpe_excluded = mask_ranges(lpe),
                p = topo.as_ref().map_or(0, |t| t.p_lps.len()),
                ring_e = topo.as_ref().map_or(0, |t| t.ring_e_lps.len()),
                "thread placement: the title's threads and the layer's frame threads keep off the L3-less LP-E cores \
                 (soft CPU sets, nothing bound hard)"
            );
            BindPlan::NoLpe(non_lpe)
        }
        Some(None) => {
            tracing::info!(
                processors = mask_ranges(allowed as u64),
                "thread placement: no automatic binding on this topology; nothing is bound"
            );
            BindPlan::None
        }
        None => pick_bind_plan(),
    }
}

fn pick_bind_plan() -> BindPlan {
    let process = host!("kernel32.dll", "GetCurrentProcess": extern "system" fn() -> *mut c_void)();
    let get = host!("kernel32.dll", "GetProcessAffinityMask": extern "system" fn(*mut c_void, *mut usize, *mut usize) -> i32);
    let (mut allowed, mut system) = (0usize, 0usize);
    if get(process, &mut allowed, &mut system) == 0 {
        tracing::warn!("thread placement: the host would not say the process's processors; nothing is bound");
        return BindPlan::None;
    }
    let min = cores_min();
    let cores = cores_with_class().ok();
    let caches = l3_caches();
    let trial = trial_mask(allowed as u64);
    let found = trial.or_else(|| better_core_mask(cores.as_deref()?, &caches, allowed as u64, min));
    let Some(better) = found else {
        tracing::info!("thread placement: the host does not describe its cores in one group; nothing is bound");
        return BindPlan::None;
    };
    if trial.is_none()
        && let Some(cores) = cores.as_deref()
    {
        let fastest = cores.iter().map(|core| core.0).max().unwrap_or_default();
        let fast = cores.iter().filter(|core| core.0 == fastest).fold(0, |all, core| all | core.1);
        match ccd_plan(cores, allowed as u64, better, ccd_mode()) {
            CcdPlan::Colocate { title, offload } => {
                OFFLOAD.store(offload, Relaxed);
                tracing::info!(
                    layout = ccd_layout(&caches, fast & allowed as u64),
                    frame = mask_ranges(title),
                    background = mask_ranges(offload),
                    l3 = %caches_text(&caches),
                    "thread placement: several L3 domains; the title's threads and the layer's frame and audio threads \
                     are bound to one (the larger cache on X3D), the in-world pipeline workers prefer the other's \
                     processors (COROQ_CORES_CCD=split: the layer's frame threads there too; =0: as fast)"
                );
                return BindPlan::Hard(title as usize);
            }
            CcdPlan::Split { title, layer } => {
                OFFLOAD.store(layer, Relaxed);
                let console = ccd_mode() == CcdMode::Console;
                if console {
                    tracing::info!(
                        layout = ccd_layout(&caches, fast & allowed as u64),
                        sim = mask_ranges(title),
                        render = mask_ranges(layer),
                        l3 = %caches_text(&caches),
                        "thread placement: several L3 domains, COROQ_CORES_CCD=console; the title's threads start on its \
                         preferred one and are placed by the console core complex they ask for: the second complex alone \
                         on the other domain, anything else on the preferred one, exactly the first complex on a physical \
                         core of its own; the layer's frame and audio threads and the in-world pipeline workers on the \
                         other domain"
                    );
                } else {
                    tracing::info!(
                        layout = ccd_layout(&caches, fast & allowed as u64),
                        title = mask_ranges(title),
                        layer = mask_ranges(layer),
                        l3 = %caches_text(&caches),
                        "thread placement: several L3 domains; the title's threads are bound to its preferred one, the \
                         layer's frame and audio threads and the in-world pipeline workers to the other (COROQ_CORES_CCD=0: \
                         as fast)"
                    );
                }
                return BindPlan::Split { title: title as usize, layer: layer as usize, console };
            }
            CcdPlan::None => {}
        }
    }
    match bind_choice(better, allowed as u64, min) {
        BindChoice::AllAlike => {
            tracing::info!(
                processors = mask_ranges(allowed as u64),
                "thread placement: the host's cores are all alike to the process; nothing is bound"
            );
            BindPlan::None
        }
        BindChoice::TooFew(given) => {
            tracing::info!(
                better = mask_ranges(better & allowed as u64),
                "thread placement: the better cores give {given} processors, fewer than the {min} the title is made for; \
                 nothing is bound (COROQ_CORES_MIN)"
            );
            BindPlan::None
        }
        BindChoice::Bind(wanted) => {
            SLOWER.store(cores.as_deref().map_or(0, |cores| slower_beside(cores, allowed as u64, wanted)), Relaxed);
            tracing::info!(
                bound = mask_ranges(wanted),
                free = mask_ranges(allowed as u64),
                "thread placement: the title's threads and the layer's frame threads are bound to the host's better cores \
                 as each starts; every other thread (pipeline compiles, the layer's writers, storage and XMA, the host \
                 libraries' threads) runs on all of the process's processors"
            );
            BindPlan::Hard(wanted as usize)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BindChoice {
    Bind(u64),
    AllAlike,
    TooFew(u32),
}

const CORES_MIN: u32 = CONSOLE_PROCESSORS as u32;

fn bind_choice(better: u64, allowed: u64, min: u32) -> BindChoice {
    let wanted = better & allowed;
    if wanted == 0 || wanted == allowed {
        return BindChoice::AllAlike;
    }
    let given = wanted.count_ones();
    if given < min { BindChoice::TooFew(given) } else { BindChoice::Bind(wanted) }
}

fn cores_min() -> u32 {
    let Ok(text) = std::env::var("COROQ_CORES_MIN") else { return CORES_MIN };
    match text.trim().parse::<u32>() {
        Ok(min) => {
            tracing::info!(min, "thread placement: the better cores are bound to only when they give at least this many processors (COROQ_CORES_MIN)");
            min
        }
        Err(_) => {
            tracing::warn!("thread placement: COROQ_CORES_MIN={text} is not a number; {CORES_MIN} is used");
            CORES_MIN
        }
    }
}

fn trial_mask(allowed: u64) -> Option<u64> {
    let text = std::env::var("COROQ_CORES_MASK").ok()?;
    match parse_mask(&text).map(|mask| mask & allowed) {
        Some(mask) if mask != 0 => {
            tracing::info!(
                better = mask_ranges(mask),
                process = mask_ranges(allowed),
                "thread placement: COROQ_CORES_MASK={} stands for the host's better cores",
                text.trim()
            );
            Some(mask)
        }
        _ => {
            tracing::warn!(
                process = mask_ranges(allowed),
                "thread placement: COROQ_CORES_MASK={text} is no hexadecimal mask naming some of the process's \
                 processors; the host's better cores are used"
            );
            None
        }
    }
}

fn parse_mask(text: &str) -> Option<u64> {
    let text = text.trim();
    let digits = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")).unwrap_or(text);
    coroq_base::hex::number(digits).filter(|&mask| mask != 0)
}

#[derive(Clone, Copy)]
enum ThreadOwner {
    Title,
    Engine,
}

static BIND_COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn bind_thread(thread: *mut c_void, side: ThreadOwner) {
    let mask = match (bind_plan(), side) {
        (BindPlan::Hard(mask), _) | (BindPlan::Split { title: mask, .. }, ThreadOwner::Title) => mask,
        (BindPlan::Split { layer, .. }, ThreadOwner::Engine) => layer,
        (BindPlan::NoLpe(mask), _) => return soft_bind(thread, side, mask),
        (BindPlan::None, _) => return,
    };
    let set = host!("kernel32.dll", "SetThreadAffinityMask": extern "system" fn(*mut c_void, usize) -> usize);
    if set(thread, mask) == 0 {
        if BIND_COUNTS[2].fetch_add(1, Relaxed) == 0 {
            tracing::warn!(
                error = %std::io::Error::last_os_error(),
                "thread placement: the host refused to bind a thread; it runs on all of the process's processors"
            );
        }
        return;
    }
    BIND_COUNTS[side as usize].fetch_add(1, Relaxed);
}

fn soft_bind(thread: *mut c_void, side: ThreadOwner, mask: u64) {
    use coroq_gpu::platform::thread_policy::{PlacementOutcome, apply_soft_cpuset_mask_to_thread};
    let label = match side {
        ThreadOwner::Title => "title-no-lpe",
        ThreadOwner::Engine => "frame-no-lpe",
    };
    match apply_soft_cpuset_mask_to_thread(thread, label, mask, true) {
        PlacementOutcome::Applied => {
            BIND_COUNTS[side as usize].fetch_add(1, Relaxed);
        }
        PlacementOutcome::TemporarilyIneligible => {}
        PlacementOutcome::Unsupported | PlacementOutcome::ApiError => {
            if BIND_COUNTS[2].fetch_add(1, Relaxed) == 0 {
                tracing::warn!(
                    error = %std::io::Error::last_os_error(),
                    "thread placement: the host refused soft CPU sets for a thread; it keeps the system's default"
                );
            }
        }
    }
}

fn current_thread() -> *mut c_void {
    host!("kernel32.dll", "GetCurrentThread": extern "system" fn() -> *mut c_void)()
}

pub fn title_thread() {
    console_float_mode();
    bind_thread(current_thread(), ThreadOwner::Title);
}

fn default_on(value: Option<&std::ffi::OsStr>) -> bool {
    value.and_then(|v| v.to_str()).map(str::trim).is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("off"))
}

const FTZ_DAZ: u32 = 0x8000 | 0x0040;

fn flush_denormals() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let value = std::env::var_os("COROQ_DENORMALS");
        let keep = value.as_deref().and_then(|v| v.to_str()).is_some_and(|v| v.trim().eq_ignore_ascii_case("keep"));
        let on = default_on(value.as_deref()) && !keep;
        tracing::info!(on, "title threads: denormal floats flushed to zero as on the console (COROQ_DENORMALS; keep or 0 turns it off)");
        on
    })
}

pub fn console_float_mode() {
    if flush_denormals() {
        set_ftz_daz();
    }
}

fn set_ftz_daz() {
    #[cfg(target_arch = "x86_64")]
    {
        let mut csr = 0u32;
        unsafe {
            std::arch::asm!("stmxcsr [{}]", in(reg) &raw mut csr, options(nostack, preserves_flags));
            csr |= FTZ_DAZ;
            std::arch::asm!("ldmxcsr [{}]", in(reg) &raw const csr, options(nostack, preserves_flags));
        }
    }
}

struct Start {
    start: extern "system" fn(*mut c_void) -> u32,
    parameter: *mut c_void,
}

extern "system" fn title_start(start: *mut c_void) -> u32 {
    let Start { start, parameter } = *unsafe { Box::from_raw(start.cast::<Start>()) };
    console_float_mode();
    start(parameter)
}

fn bind_frame_thread() {
    bind_thread(current_thread(), ThreadOwner::Engine);
}

#[cfg(feature = "diagnostics")]
fn report() {
    static LAST_LOGGED_COUNTS: Mutex<[u64; 3]> = Mutex::new([0; 3]);
    let now: [u64; 3] = std::array::from_fn(|i| BIND_COUNTS[i].load(Relaxed));
    let mut said = LAST_LOGGED_COUNTS.lock().unwrap_or_else(|e| e.into_inner());
    if *said == now {
        return;
    }
    *said = now;
    tracing::debug!(
        "thread placement: bound to the better cores so far: {} title threads, {} of the layer's frame threads; \
         {} binds refused",
        now[0],
        now[1],
        now[2]
    );
}

const CREATE_SUSPENDED: u32 = 4;

pub extern "system" fn CreateThread(
    attributes: *const c_void,
    stack: usize,
    start: *const c_void,
    parameter: *mut c_void,
    flags: u32,
    id: *mut u32,
) -> *mut c_void {
    let create = host!("kernel32.dll", "CreateThread": extern "system" fn(*const c_void, usize, *const c_void, *mut c_void, u32, *mut u32) -> *mut c_void);
    let (start, parameter, wrapped) = if !start.is_null() && flush_denormals() {
        let routine = unsafe { std::mem::transmute::<*const c_void, extern "system" fn(*mut c_void) -> u32>(start) };
        let wrapped = Box::into_raw(Box::new(Start { start: routine, parameter }));
        (title_start as *const c_void, wrapped.cast::<c_void>(), Some(wrapped))
    } else {
        (start, parameter, None)
    };
    let free_if_not_made = |thread: *mut c_void| {
        if thread.is_null()
            && let Some(wrapped) = wrapped
        {
            drop(unsafe { Box::from_raw(wrapped) });
        }
        thread
    };
    if bind_plan() == BindPlan::None {
        return free_if_not_made(create(attributes, stack, start, parameter, flags, id));
    }
    let thread = free_if_not_made(create(attributes, stack, start, parameter, flags | CREATE_SUSPENDED, id));
    if thread.is_null() {
        return thread;
    }
    bind_thread(thread, ThreadOwner::Title);
    if flags & CREATE_SUSPENDED == 0 {
        host!("kernel32.dll", "ResumeThread": extern "system" fn(*mut c_void) -> u32)(thread);
    }
    thread
}

fn set_affinity(thread: *mut c_void, mask: u64) -> u64 {
    host!("kernel32.dll", "SetThreadAffinityMask": extern "system" fn(*mut c_void, usize) -> usize)(thread, mask as usize) as u64
}

fn current_affinity(thread: *mut c_void) -> u64 {
    coroq_gpu::platform::thread_policy::query_thread_hard_affinity(thread)
        .or_else(process_mask)
        .unwrap_or(CONSOLE_ALL)
}

pub extern "system" fn SetThreadAffinityMask(thread: *mut c_void, mask: usize) -> usize {
    static AFFINITY_IGNORED_LOGGED: std::sync::Once = std::sync::Once::new();
    let asked = mask as u64;
    match bind_plan() {
        BindPlan::Split { title, layer, console: true } => {
            if asked == 0 {
                return set_affinity(thread, asked) as usize;
            }
            let sides = Sides { sim: title as u64, render: layer as u64 };
            let before = current_affinity(thread);
            let placed = place_by_side(sides, thread, asked);
            note_mask("SetThreadAffinityMask", asked, placed, placed.is_some());
            placed.map_or(0, |_| sides.console_of(before, worker_cores()) as usize)
        }
        BindPlan::Hard(bound) | BindPlan::Split { title: bound, .. } => {
            AFFINITY_IGNORED_LOGGED.call_once(|| {
                tracing::debug!(
                    asked = mask_ranges(asked),
                    "thread placement: a title image places a thread with SetThreadAffinityMask; not passed on"
                )
            });
            bound
        }
        BindPlan::NoLpe(_) => {
            AFFINITY_IGNORED_LOGGED.call_once(|| {
                tracing::debug!(
                    asked = mask_ranges(asked),
                    "thread placement: soft CPU sets in use; a title image's SetThreadAffinityMask is not passed on"
                )
            });
            current_affinity(thread) as usize
        }
        BindPlan::None => match title_masks(asked) {
            MaskOutcome::AsItIs => set_affinity(thread, asked) as usize,
            MaskOutcome::Host(host) => {
                let before = set_affinity(thread, host);
                note_mask("SetThreadAffinityMask", asked, Some(host), before != 0);
                match core_map() {
                    Ok(cores) if before != 0 => host_to_console(before, cores) as usize,
                    _ => before as usize,
                }
            }
            MaskOutcome::Dropped => {
                note_mask("SetThreadAffinityMask", asked, None, true);
                current_affinity(thread) as usize
            }
        },
    }
}

fn given_priority(asked: i32, raise: bool, max: Option<i32>) -> i32 {
    const IDLE: i32 = -15;
    const LOWEST: i32 = -2;
    const BELOW_NORMAL: i32 = -1;
    const TIME_CRITICAL: i32 = 15;
    if !(IDLE..=TIME_CRITICAL).contains(&asked) {
        return asked;
    }
    let raised = if raise && (IDLE..=LOWEST).contains(&asked) { BELOW_NORMAL } else { asked };
    match max {
        Some(max) if raised != TIME_CRITICAL => raised.min(max),
        _ => raised,
    }
}

fn raises_priorities() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = default_on(std::env::var_os("COROQ_TITLE_PRIORITIES").as_deref());
        tracing::info!(
            on,
            "thread priorities: a title thread asking for idle or lowest is given below normal, so its streaming threads are \
             not starved (COROQ_TITLE_PRIORITIES=0: as asked)"
        );
        on
    })
}

fn priority_max() -> Option<i32> {
    static MAX: OnceLock<Option<i32>> = OnceLock::new();
    *MAX.get_or_init(|| {
        let max = priority_max_for(std::env::var("COROQ_TITLE_PRIORITY_MAX").ok().as_deref());
        if let Some(n) = max {
            tracing::info!(n, "thread priorities: the title's threads are held at this priority at most, time critical kept (COROQ_TITLE_PRIORITY_MAX)");
        }
        max
    })
}

fn priority_max_for(value: Option<&str>) -> Option<i32> {
    match value.map(str::trim) {
        Some("off") => None,
        Some(v) => Some(v.parse::<i32>().map_or(0, |n| n.clamp(-1, 2))),
        None => Some(0),
    }
}

pub extern "system" fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32 {
    let error = unsafe { windows_sys::Win32::Foundation::GetLastError() };
    static ASKED: Mutex<Vec<i32>> = Mutex::new(Vec::new());
    let given = given_priority(priority, raises_priorities(), priority_max());
    {
        let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
        if !asked.contains(&priority) {
            asked.push(priority);
            tracing::info!(asked = priority, given, "thread priorities: a title thread asks for this priority (said once per value)");
        }
    }
    let set = host!("kernel32.dll", "SetThreadPriority": extern "system" fn(*mut c_void, i32) -> i32);
    unsafe { windows_sys::Win32::Foundation::SetLastError(error) };
    let done = crate::modules::media::title_priority::apply(thread, priority, given, |given| {
        crate::modules::media::priority::apply(thread, given, || set(thread, given))
    });
    if done != 0 && priority == TIME_CRITICAL {
        title_audio_thread(thread);
    }
    done
}

const TIME_CRITICAL: i32 = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AudioCores {
    Fast,
    Primary,
    All,
}

impl AudioCores {
    fn parse(value: Option<&str>) -> Option<AudioCores> {
        match value.map(str::trim) {
            None | Some("") => Some(AudioCores::Fast),
            Some(v) if v.eq_ignore_ascii_case("fast") => Some(AudioCores::Fast),
            Some(v) if v.eq_ignore_ascii_case("primary") => Some(AudioCores::Primary),
            Some(v) if v.eq_ignore_ascii_case("all") => Some(AudioCores::All),
            Some(_) => None,
        }
    }

    fn get() -> AudioCores {
        static POLICY: OnceLock<AudioCores> = OnceLock::new();
        *POLICY.get_or_init(|| {
            let value = std::env::var("COROQ_AUDIO_CORES").ok();
            let policy = AudioCores::parse(value.as_deref()).unwrap_or_else(|| {
                tracing::warn!(
                    "audio: COROQ_AUDIO_CORES={} is none of fast, primary and all; fast is used",
                    value.as_deref().unwrap_or_default().trim()
                );
                AudioCores::Fast
            });
            tracing::info!(
                ?policy,
                primary = ?audio_masks().primary.map(mask_ranges),
                "audio: where the audio workers run (COROQ_AUDIO_CORES: fast beside the frame threads, primary one \
                 hardware thread per core, all unbound)"
            );
            policy
        })
    }

    fn overrides_title(self, mode: PlacementMode) -> bool {
        self == AudioCores::Primary && mode != PlacementMode::Title
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct AudioMasks {
    primary: Option<u64>,
    physical: usize,
    frame: usize,
}

fn primary_threads(cores: &[(u8, u64)], region: u64) -> u64 {
    cores.iter().fold(0, |all, &(_, siblings)| {
        let available = siblings & region;
        all | (available & available.wrapping_neg())
    })
}

fn audio_masks_of(cores: &[(u8, u64)], allowed: u64, placed: Option<u64>, better: Option<u64>, usable: usize) -> AudioMasks {
    let frame = placed.map_or(usable, |mask| (mask & allowed).count_ones() as usize).max(1);
    let region = placed.or(better).map(|mask| mask & allowed).filter(|&mask| mask != 0).unwrap_or(allowed);
    let primary = primary_threads(cores, region);
    AudioMasks {
        primary: (primary != 0 && primary != allowed).then_some(primary),
        physical: if primary == 0 { (frame / 2).max(1) } else { primary.count_ones() as usize },
        frame,
    }
}

fn process_mask() -> Option<u64> {
    let process = host!("kernel32.dll", "GetCurrentProcess": extern "system" fn() -> *mut c_void)();
    let get = host!("kernel32.dll", "GetProcessAffinityMask": extern "system" fn(*mut c_void, *mut usize, *mut usize) -> i32);
    let (mut allowed, mut system) = (0usize, 0usize);
    (get(process, &mut allowed, &mut system) != 0 && allowed != 0).then_some(allowed as u64)
}

fn audio_masks() -> AudioMasks {
    static MASKS: OnceLock<AudioMasks> = OnceLock::new();
    *MASKS.get_or_init(|| {
        let usable = coroq_gpu::platform::processors::usable();
        let placed = match bind_plan() {
            BindPlan::Hard(mask) | BindPlan::Split { layer: mask, .. } => Some(mask as u64),
            BindPlan::NoLpe(mask) => Some(mask),
            BindPlan::None => None,
        };
        let Some(allowed) = process_mask() else {
            return audio_masks_of(&[], u64::MAX, placed, None, usable);
        };
        let cores = cores_with_class().unwrap_or_default();
        let better = placed.is_none().then(|| better_of(&cores, &l3_caches(), allowed, one_l3(), 1)).flatten();
        audio_masks_of(&cores, allowed, placed, better, usable)
    })
}

pub(crate) fn audio_frame_threads() -> usize {
    audio_masks().frame
}

pub(crate) fn audio_physical_cores() -> usize {
    audio_masks().physical
}

static AUDIO_BIND_REFUSED: AtomicU64 = AtomicU64::new(0);

fn title_primary() -> Option<u64> {
    static MASK: OnceLock<Option<u64>> = OnceLock::new();
    *MASK.get_or_init(|| {
        let BindPlan::Split { title, .. } = bind_plan() else { return audio_masks().primary };
        let primary = primary_threads(&cores_with_class().unwrap_or_default(), title as u64);
        Some(primary).filter(|&mask| mask != 0)
    })
}

fn bind_audio(thread: *mut c_void, policy: AudioCores) {
    bind_audio_as(thread, policy, false);
}

fn bind_audio_as(thread: *mut c_void, policy: AudioCores, title: bool) {
    let plan = bind_plan();
    let primary = match policy {
        AudioCores::All => return,
        AudioCores::Primary if title => title_primary(),
        AudioCores::Primary => audio_masks().primary,
        AudioCores::Fast => None,
    };
    let (mask, soft) = match (primary, plan) {
        (Some(primary), BindPlan::NoLpe(_)) => (primary, true),
        (Some(primary), _) => (primary, false),
        (None, BindPlan::Hard(mask) | BindPlan::Split { layer: mask, .. }) => (mask as u64, false),
        (None, BindPlan::NoLpe(mask)) => (mask, true),
        (None, BindPlan::None) => return,
    };
    let done = if soft {
        use coroq_gpu::platform::thread_policy::{PlacementOutcome, apply_soft_cpuset_mask_to_thread};
        !matches!(
            apply_soft_cpuset_mask_to_thread(thread, "audio", mask, true),
            PlacementOutcome::Unsupported | PlacementOutcome::ApiError
        )
    } else {
        let set = host!("kernel32.dll", "SetThreadAffinityMask": extern "system" fn(*mut c_void, usize) -> usize);
        set(thread, mask as usize) != 0
    };
    if !done && AUDIO_BIND_REFUSED.fetch_add(1, Relaxed) == 0 {
        tracing::warn!(
            error = %std::io::Error::last_os_error(),
            processors = mask_ranges(mask),
            "audio: the host refused to place an audio thread; it runs where it was"
        );
    }
}

fn keep_full_speed(thread: *mut c_void) -> bool {
    use windows_sys::Win32::System::Threading::{
        SetThreadInformation, THREAD_POWER_THROTTLING_CURRENT_VERSION, THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        THREAD_POWER_THROTTLING_STATE, ThreadPowerThrottling,
    };
    let state = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    unsafe {
        SetThreadInformation(thread, ThreadPowerThrottling, (&raw const state).cast(), size_of_val(&state) as u32) != 0
    }
}

fn opt_in(value: Option<&str>) -> bool {
    value.map(str::trim).is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true"))
}

pub(crate) fn audio_mmcss() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = opt_in(std::env::var("COROQ_AUDIO_MMCSS").ok().as_deref());
        tracing::info!(
            on,
            "audio: the Opus and DSP workers and the title's output and mixer threads in MMCSS's Pro Audio task \
             (COROQ_AUDIO_MMCSS=1; off by default, the XMA decoders follow COROQ_AUDIO_REALTIME)"
        );
        on
    })
}

pub(crate) fn audio_worker(role: &'static str, raised: bool) {
    console_float_mode();
    let thread = current_thread();
    let policy = AudioCores::get();
    bind_audio(thread, policy);
    let full_speed = raised && keep_full_speed(thread);
    static SAID: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if !said.contains(&role) {
        said.push(role);
        tracing::info!(role, ?policy, raised, full_speed, "audio: a worker thread placed");
    }
}

fn title_audio_thread(thread: *mut c_void) {
    let full_speed = keep_full_speed(thread);
    let primary = AudioCores::get().overrides_title(mode());
    if primary {
        bind_audio_as(thread, AudioCores::Primary, true);
    }
    static SAID: OnceLock<()> = OnceLock::new();
    SAID.get_or_init(|| tracing::info!(full_speed, primary, "audio: a title thread raised to time critical"));
}

fn console_core_masks() -> Result<[u64; CONSOLE_PROCESSORS], CoreMapFailure> {
    let found = cores_with_class()?;
    let fastest = found.iter().map(|core| core.0).max().ok_or(CoreMapFailure::NotTold)?;
    let mut masks: Vec<u64> = found.iter().filter(|core| core.0 == fastest && core.1 != 0).map(|core| core.1).collect();
    masks.sort_unstable_by_key(|mask| mask.trailing_zeros());
    if masks.len() < CONSOLE_PROCESSORS {
        return Err(CoreMapFailure::Few(masks.len()));
    }
    Ok(std::array::from_fn(|k| masks[k]))
}

fn mask_ranges(mask: u64) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut n = 0;
    while n < 64 {
        if mask >> n & 1 == 0 {
            n += 1;
            continue;
        }
        let first = n;
        while n < 64 && mask >> n & 1 == 1 {
            n += 1;
        }
        out.push(if n - 1 == first { format!("{first}") } else { format!("{first}-{}", n - 1) });
    }
    out.join(", ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MaskOutcome {
    Host(u64),
    Dropped,
    AsItIs,
}

const CONSOLE_ALL: u64 = (1 << CONSOLE_PROCESSORS) - 1;

fn console_to_host(mask: u64, cores: &[u64; CONSOLE_PROCESSORS]) -> u64 {
    (0..CONSOLE_PROCESSORS).filter(|k| mask >> k & 1 == 1).fold(0, |host, k| host | cores[k])
}

fn host_to_console(host: u64, cores: &[u64; CONSOLE_PROCESSORS]) -> u64 {
    let console = (0..CONSOLE_PROCESSORS)
        .filter(|&k| cores[k] != 0 && cores[k] & !host == 0)
        .fold(0, |console, k| console | 1 << k);
    if console == 0 { host } else { console }
}

fn placed_on(mask: u64, cores: Option<&[u64; CONSOLE_PROCESSORS]>) -> MaskOutcome {
    if mask == 0 || mask >> CONSOLE_PROCESSORS != 0 {
        return MaskOutcome::AsItIs;
    }
    match cores {
        Some(cores) => MaskOutcome::Host(console_to_host(mask, cores)),
        None => MaskOutcome::Dropped,
    }
}

fn title_masks(mask: u64) -> MaskOutcome {
    if mode() == PlacementMode::Title { placed_on(mask, core_map().as_ref().ok()) } else { MaskOutcome::Dropped }
}

fn note_mask(call: &'static str, asked: u64, host: Option<u64>, done: bool) {
    const KEPT: usize = 16;
    static TOTAL: AtomicU64 = AtomicU64::new(0);
    static NOTED_MASKS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
    let total = TOTAL.fetch_add(1, Relaxed) + 1;
    let mut said = NOTED_MASKS.lock().unwrap_or_else(|e| e.into_inner());
    if said.contains(&asked) || said.len() >= KEPT {
        return;
    }
    said.push(asked);
    match host {
        Some(host) => tracing::info!(
            call,
            mask = format_args!("{asked:#x}"),
            console = mask_ranges(asked),
            host = mask_ranges(host),
            accepted = done,
            total,
            "thread placement: the title places a thread on console processors; it runs on the host's (said once per \
             mask, {KEPT} masks at most)"
        ),
        None => tracing::info!(
            call,
            mask = format_args!("{asked:#x}"),
            console = mask_ranges(asked),
            total,
            "thread placement: the title places a thread on console processors; not passed on (said once per mask, \
             {KEPT} masks at most)"
        ),
    }
}

pub extern "system" fn SetThreadGroupAffinity(
    thread: *mut c_void,
    affinity: *const GroupAffinity,
    previous: *mut GroupAffinity,
) -> i32 {
    let set = host!("kernel32.dll", "SetThreadGroupAffinity": extern "system" fn(*mut c_void, *const GroupAffinity, *mut GroupAffinity) -> i32);
    if affinity.is_null() {
        return set(thread, affinity, previous);
    }
    let asked = unsafe { affinity.read_unaligned() };
    if let Some(sides) = console_sides()
        && asked.mask != 0
        && asked.group == 0
    {
        let before = current_affinity(thread);
        let placed = place_by_side(sides, thread, asked.mask as u64);
        note_mask("SetThreadGroupAffinity", asked.mask as u64, placed, placed.is_some());
        if placed.is_none() {
            return 0;
        }
        if !previous.is_null() {
            let was = GroupAffinity { mask: sides.console_of(before, worker_cores()) as usize, group: 0, reserved: [0; 3] };
            unsafe { previous.write_unaligned(was) };
        }
        return 1;
    }
    match title_masks(asked.mask as u64) {
        MaskOutcome::AsItIs => set(thread, affinity, previous),
        MaskOutcome::Host(mask) => {
            let host = GroupAffinity { mask: mask as usize, ..asked };
            let done = set(thread, &host, previous);
            note_mask("SetThreadGroupAffinity", asked.mask as u64, Some(mask), done != 0);
            if done != 0
                && !previous.is_null()
                && let Ok(cores) = core_map()
            {
                let mut was = unsafe { previous.read_unaligned() };
                if was.group == 0 {
                    was.mask = host_to_console(was.mask as u64, cores) as usize;
                    unsafe { previous.write_unaligned(was) };
                }
            }
            done
        }
        MaskOutcome::Dropped => {
            note_mask("SetThreadGroupAffinity", asked.mask as u64, None, true);
            if previous.is_null() {
                return 1;
            }
            let get = host!("kernel32.dll", "GetThreadGroupAffinity": extern "system" fn(*mut c_void, *mut GroupAffinity) -> i32);
            get(thread, previous)
        }
    }
}

const FIRST_COMPLEX: u64 = 0x00ff;
const SECOND_COMPLEX: u64 = 0xff00;
const COMPLEX_WORKERS: usize = FIRST_COMPLEX.count_ones() as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Sim,
    Render,
}

fn side_of(mask: u64) -> Side {
    if mask & FIRST_COMPLEX == 0 && mask & SECOND_COMPLEX != 0 { Side::Render } else { Side::Sim }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sides {
    sim: u64,
    render: u64,
}

impl Sides {
    fn cpus(self, side: Side) -> u64 {
        match side {
            Side::Sim => self.sim,
            Side::Render => self.render,
        }
    }

    fn console_of(self, host: u64, workers: Option<&[u64; COMPLEX_WORKERS]>) -> u64 {
        if host != 0 && host & !self.render == 0 {
            SECOND_COMPLEX & CONSOLE_ALL
        } else if workers.is_some_and(|cores| cores.contains(&host)) {
            FIRST_COMPLEX
        } else {
            CONSOLE_ALL
        }
    }
}

fn console_sides() -> Option<Sides> {
    match bind_plan() {
        BindPlan::Split { title, layer, console: true } => Some(Sides { sim: title as u64, render: layer as u64 }),
        _ => None,
    }
}

fn place_by_side(sides: Sides, thread: *mut c_void, mask: u64) -> Option<u64> {
    if mask == FIRST_COMPLEX
        && let Some(cores) = worker_cores()
        && let Some(core) = worker_core(thread, cores)
    {
        return Some(core);
    }
    let cpus = sides.cpus(side_of(mask));
    (set_affinity(thread, cpus) != 0).then_some(cpus)
}

fn cpu_sets() -> &'static [RankedCpuSet] {
    static SETS: OnceLock<Vec<RankedCpuSet>> = OnceLock::new();
    SETS.get_or_init(coroq_gpu::platform::processors::ranked_cpu_sets)
}

fn rank_of(ranks: &[(u8, u8)], core: u64) -> u8 {
    ranks.iter().filter(|&&(lp, _)| lp < 64 && core >> lp & 1 == 1).map(|&(_, rank)| rank).max().unwrap_or(0)
}

fn worker_cores_of(cores: &[(u8, u64)], ranks: &[(u8, u8)], sim: u64) -> Option<[u64; COMPLEX_WORKERS]> {
    let mut found: Vec<(u8, u64)> = Vec::new();
    let mut covered = 0u64;
    for &(_, siblings) in cores.iter().filter(|core| core.1 & sim != 0) {
        let pair = siblings & sim;
        if pair.count_ones() != 2 {
            return None;
        }
        covered |= pair;
        found.push((rank_of(ranks, pair), pair));
    }
    if covered != sim || found.len() != COMPLEX_WORKERS {
        return None;
    }
    found.sort_by_key(|&(rank, pair)| (std::cmp::Reverse(rank), pair.trailing_zeros()));
    Some(std::array::from_fn(|at| found[at].1))
}

fn worker_cores() -> Option<&'static [u64; COMPLEX_WORKERS]> {
    static CORES: OnceLock<Option<[u64; COMPLEX_WORKERS]>> = OnceLock::new();
    CORES
        .get_or_init(|| {
            let sides = console_sides()?;
            let ranks: Vec<(u8, u8)> = cpu_sets().iter().map(|set| (set.processor, set.rank)).collect();
            let found = cores_with_class().ok().and_then(|cores| worker_cores_of(&cores, &ranks, sides.sim));
            match &found {
                Some(cores) => tracing::info!(
                    cores = cores.iter().map(|&core| mask_ranges(core)).collect::<Vec<_>>().join("; "),
                    ranks = ?cores.iter().map(|&core| rank_of(&ranks, core)).collect::<Vec<_>>(),
                    "thread placement: COROQ_CORES_CCD=console; a title thread asking for exactly the console's first \
                     core complex is given a physical core of its own on the preferred domain, the best ranked by the \
                     CPU's scheduling class first"
                ),
                None => tracing::info!(
                    sim = mask_ranges(sides.sim),
                    "thread placement: COROQ_CORES_CCD=console; the preferred domain is not {COMPLEX_WORKERS} cores of \
                     two hardware threads each, so a title thread asking for exactly the console's first core complex \
                     shares the whole domain"
                ),
            }
            found
        })
        .as_ref()
}

static WORKER_OWNERS: Mutex<[u32; COMPLEX_WORKERS]> = Mutex::new([0; COMPLEX_WORKERS]);

fn worker_slot(owners: &[u32], tid: u32, left: impl Fn(usize) -> bool) -> Option<usize> {
    owners
        .iter()
        .position(|&owner| owner == tid)
        .or_else(|| owners.iter().position(|&owner| owner == 0))
        .or_else(|| (0..owners.len()).find(|&at| left(at)))
}

fn worker_core(thread: *mut c_void, cores: &[u64; COMPLEX_WORKERS]) -> Option<u64> {
    let tid = unsafe { windows_sys::Win32::System::Threading::GetThreadId(thread) };
    if tid == 0 {
        return None;
    }
    let mut owners = WORKER_OWNERS.lock().unwrap_or_else(|e| e.into_inner());
    let at = worker_slot(&owners[..], tid, |at| owner_left(owners[at], cores[at]))?;
    let core = cores[at];
    if set_affinity(thread, core) == 0 {
        return None;
    }
    owners[at] = tid;
    drop(owners);
    tracing::debug!(tid, core = mask_ranges(core), "thread placement: a title thread of the console's first core complex on its own core");
    Some(core)
}

fn owner_left(tid: u32, core: u64) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{GetExitCodeThread, OpenThread, THREAD_QUERY_LIMITED_INFORMATION};
    let thread = unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, tid) };
    if thread.is_null() {
        return true;
    }
    let mut code = 0u32;
    let alive = unsafe { GetExitCodeThread(thread, &mut code) } != 0 && code == STILL_ACTIVE as u32;
    let moved = alive
        && coroq_gpu::platform::thread_policy::query_thread_hard_affinity(thread).is_some_and(|mask| mask & !core != 0);
    unsafe { CloseHandle(thread) };
    !alive || moved
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ideal {
    Host(u32),
    Kept,
    AsItIs,
}

const MAXIMUM_PROCESSORS: u32 = 64;

fn nth_processor(mask: u64, k: u32) -> Option<u32> {
    let n = mask.count_ones();
    if n == 0 {
        return None;
    }
    let mut rest = mask;
    for _ in 0..k % n {
        rest &= rest - 1;
    }
    Some(rest.trailing_zeros())
}

fn ideal_of(k: u32, title_mode: bool, cores: Option<&[u64; CONSOLE_PROCESSORS]>, plan: BindPlan, process: u64) -> Ideal {
    if k as usize >= CONSOLE_PROCESSORS {
        return Ideal::AsItIs;
    }
    if title_mode {
        return cores.map_or(Ideal::Kept, |cores| Ideal::Host(cores[k as usize].trailing_zeros()));
    }
    let (set, at) = match plan {
        BindPlan::Split { title, layer, console: true } => match side_of(1 << k) {
            Side::Sim => (title as u64, k),
            Side::Render => (layer as u64, k - FIRST_COMPLEX.count_ones()),
        },
        BindPlan::Hard(mask) | BindPlan::Split { title: mask, .. } => (mask as u64, k),
        BindPlan::NoLpe(mask) => (mask, k),
        BindPlan::None => (process, k),
    };
    nth_processor(set, at).map_or(Ideal::Kept, Ideal::Host)
}

fn ideal_target(k: u32) -> Ideal {
    let title_mode = bind_plan() == BindPlan::None && mode() == PlacementMode::Title;
    ideal_of(k, title_mode, core_map().as_ref().ok(), bind_plan(), process_mask().unwrap_or(0))
}

fn note_ideal(asked: u32, host: Option<u32>) {
    static NOTED_IDEALS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    let mut said = NOTED_IDEALS.lock().unwrap_or_else(|e| e.into_inner());
    if said.contains(&asked) {
        return;
    }
    said.push(asked);
    match host {
        Some(host) => tracing::info!(
            console = asked,
            host,
            "thread placement: the title gives a thread an ideal console processor; the host's processor is given \
             (said once per processor)"
        ),
        None => tracing::info!(
            console = asked,
            "thread placement: the title gives a thread an ideal console processor; not passed on (said once per \
             processor)"
        ),
    }
}

pub extern "system" fn SetThreadIdealProcessor(thread: *mut c_void, ideal: u32) -> u32 {
    let set = host!("kernel32.dll", "SetThreadIdealProcessor": extern "system" fn(*mut c_void, u32) -> u32);
    match ideal_target(ideal) {
        Ideal::AsItIs => set(thread, ideal),
        Ideal::Host(host) => {
            note_ideal(ideal, Some(host));
            set(thread, host)
        }
        Ideal::Kept => {
            note_ideal(ideal, None);
            set(thread, MAXIMUM_PROCESSORS)
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessorNumber {
    group: u16,
    number: u8,
    reserved: u8,
}

pub extern "system" fn SetThreadIdealProcessorEx(
    thread: *mut c_void,
    ideal: *const ProcessorNumber,
    previous: *mut ProcessorNumber,
) -> i32 {
    let set = host!("kernel32.dll", "SetThreadIdealProcessorEx": extern "system" fn(*mut c_void, *const ProcessorNumber, *mut ProcessorNumber) -> i32);
    if ideal.is_null() {
        return set(thread, ideal, previous);
    }
    let asked = unsafe { ideal.read_unaligned() };
    let target = if asked.group == 0 { ideal_target(u32::from(asked.number)) } else { Ideal::AsItIs };
    match target {
        Ideal::AsItIs => set(thread, ideal, previous),
        Ideal::Host(host) => {
            note_ideal(u32::from(asked.number), Some(host));
            let host = ProcessorNumber { number: host as u8, ..asked };
            set(thread, &host, previous)
        }
        Ideal::Kept => {
            note_ideal(u32::from(asked.number), None);
            if previous.is_null() {
                return 1;
            }
            let get = host!("kernel32.dll", "GetThreadIdealProcessorEx": extern "system" fn(*mut c_void, *mut ProcessorNumber) -> i32);
            get(thread, previous)
        }
    }
}

fn cpu_set_mask(sets: &[RankedCpuSet], ids: &[u32]) -> Option<u64> {
    ids.iter().try_fold(0u64, |mask, &id| {
        let set = sets.iter().find(|set| set.id == id)?;
        (set.processor < 64).then(|| mask | 1 << set.processor)
    })
}

fn cpu_set_ids(sets: &[RankedCpuSet], mask: u64) -> Vec<u32> {
    sets.iter().filter(|set| set.processor < 64 && mask >> set.processor & 1 == 1).map(|set| set.id).collect()
}

pub extern "system" fn SetThreadSelectedCpuSets(thread: *mut c_void, ids: *const u32, count: u32) -> i32 {
    let set = host!("kernel32.dll", "SetThreadSelectedCpuSets": extern "system" fn(*mut c_void, *const u32, u32) -> i32);
    let title_mode = bind_plan() == BindPlan::None && mode() == PlacementMode::Title;
    if ids.is_null() || count == 0 {
        return if title_mode { set(thread, ids, count) } else { 1 };
    }
    let asked = unsafe { std::slice::from_raw_parts(ids, count as usize) };
    let Some(mask) = cpu_set_mask(cpu_sets(), asked) else {
        return set(thread, ids, count);
    };
    if let Some(sides) = console_sides() {
        let placed = place_by_side(sides, thread, mask);
        note_mask("SetThreadSelectedCpuSets", mask, placed, placed.is_some());
        return i32::from(placed.is_some());
    }
    match title_masks(mask) {
        MaskOutcome::AsItIs => set(thread, ids, count),
        MaskOutcome::Host(host) => {
            let given = cpu_set_ids(cpu_sets(), host);
            let done = set(thread, given.as_ptr(), given.len() as u32);
            note_mask("SetThreadSelectedCpuSets", mask, Some(host), done != 0);
            done
        }
        MaskOutcome::Dropped => {
            note_mask("SetThreadSelectedCpuSets", mask, None, true);
            1
        }
    }
}

pub extern "system" fn SetProcessAffinityMask(process: *mut c_void, mask: usize) -> i32 {
    let id = host!("kernel32.dll", "GetProcessId": extern "system" fn(*mut c_void) -> u32)(process);
    if id == 0 || id != host!("kernel32.dll", "GetCurrentProcessId": extern "system" fn() -> u32)() {
        return host!("kernel32.dll", "SetProcessAffinityMask": extern "system" fn(*mut c_void, usize) -> i32)(process, mask);
    }
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        tracing::info!(
            mask = format_args!("{mask:#x}"),
            "thread placement: the title asks for its process's processors; not passed on, its threads are placed one \
             by one"
        )
    });
    1
}

const ATTRIBUTE_GROUP_AFFINITY: usize = 0x0003_0003;
const ATTRIBUTE_IDEAL_PROCESSOR: usize = 0x0003_0005;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Attribute<T> {
    Given(T),
    Dropped,
    AsItIs,
}

fn created_affinity(asked: GroupAffinity) -> Attribute<GroupAffinity> {
    if asked.group != 0 || asked.mask == 0 {
        return Attribute::AsItIs;
    }
    let mask = asked.mask as u64;
    let given = |host: u64| Attribute::Given(GroupAffinity { mask: host as usize, ..asked });
    if let Some(sides) = console_sides() {
        return given(sides.cpus(side_of(mask)));
    }
    match bind_plan() {
        BindPlan::Hard(bound) | BindPlan::Split { title: bound, .. } => given(bound as u64),
        BindPlan::NoLpe(_) => Attribute::Dropped,
        BindPlan::None => match title_masks(mask) {
            MaskOutcome::Host(host) => given(host),
            MaskOutcome::Dropped => Attribute::Dropped,
            MaskOutcome::AsItIs => Attribute::AsItIs,
        },
    }
}

fn created_ideal(asked: ProcessorNumber) -> Attribute<ProcessorNumber> {
    if asked.group != 0 {
        return Attribute::AsItIs;
    }
    match ideal_target(u32::from(asked.number)) {
        Ideal::Host(host) => Attribute::Given(ProcessorNumber { number: host as u8, ..asked }),
        Ideal::Kept => Attribute::Dropped,
        Ideal::AsItIs => Attribute::AsItIs,
    }
}

fn kept_value<T: Copy + PartialEq + 'static>(store: &Mutex<Vec<&'static T>>, value: T) -> *const c_void {
    let mut kept = store.lock().unwrap_or_else(|e| e.into_inner());
    let at: &'static T = match kept.iter().find(|&&held| *held == value) {
        Some(&held) => held,
        None => {
            let held: &'static T = Box::leak(Box::new(value));
            kept.push(held);
            held
        }
    };
    (at as *const T).cast()
}

pub extern "system" fn UpdateProcThreadAttribute(
    list: *mut c_void,
    flags: u32,
    attribute: usize,
    value: *const c_void,
    size: usize,
    previous: *mut c_void,
    returned: *mut usize,
) -> i32 {
    static GIVEN_AFFINITIES: Mutex<Vec<&'static GroupAffinity>> = Mutex::new(Vec::new());
    static GIVEN_IDEALS: Mutex<Vec<&'static ProcessorNumber>> = Mutex::new(Vec::new());
    let update = host!("kernel32.dll", "UpdateProcThreadAttribute": extern "system" fn(*mut c_void, u32, usize, *const c_void, usize, *mut c_void, *mut usize) -> i32);
    let given = match attribute {
        ATTRIBUTE_GROUP_AFFINITY if !value.is_null() && size == size_of::<GroupAffinity>() => {
            let asked = unsafe { value.cast::<GroupAffinity>().read_unaligned() };
            match created_affinity(asked) {
                Attribute::Given(host) => {
                    note_mask("UpdateProcThreadAttribute", asked.mask as u64, Some(host.mask as u64), true);
                    Attribute::Given(kept_value(&GIVEN_AFFINITIES, host))
                }
                Attribute::Dropped => {
                    note_mask("UpdateProcThreadAttribute", asked.mask as u64, None, true);
                    Attribute::Dropped
                }
                Attribute::AsItIs => Attribute::AsItIs,
            }
        }
        ATTRIBUTE_IDEAL_PROCESSOR if !value.is_null() && size == size_of::<ProcessorNumber>() => {
            let asked = unsafe { value.cast::<ProcessorNumber>().read_unaligned() };
            match created_ideal(asked) {
                Attribute::Given(host) => {
                    note_ideal(u32::from(asked.number), Some(u32::from(host.number)));
                    Attribute::Given(kept_value(&GIVEN_IDEALS, host))
                }
                Attribute::Dropped => {
                    note_ideal(u32::from(asked.number), None);
                    Attribute::Dropped
                }
                Attribute::AsItIs => Attribute::AsItIs,
            }
        }
        _ => Attribute::AsItIs,
    };
    match given {
        Attribute::Given(host) => update(list, flags, attribute, host, size, previous, returned),
        Attribute::Dropped => 1,
        Attribute::AsItIs => update(list, flags, attribute, value, size, previous, returned),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Boost {
    Off,
    Report,
    Keep,
}

fn boost_mode() -> Boost {
    static MODE: OnceLock<Boost> = OnceLock::new();
    *MODE.get_or_init(|| {
        let value = std::env::var("COROQ_PRIORITY_BOOST");
        match value.as_deref().map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Err(_) | Ok("1") | Ok("keep") => Boost::Keep,
            Ok("") | Ok("0") | Ok("off") => Boost::Off,
            Ok("report") => Boost::Report,
            Ok(other) => {
                tracing::warn!("priority boost: COROQ_PRIORITY_BOOST={other} is not keep/report/off; keep");
                Boost::Keep
            }
        }
    })
}

fn boost_text() -> &'static str {
    match boost_mode() {
        Boost::Off => "off",
        Boost::Report => "report",
        Boost::Keep => "keep",
    }
}

static BOOST_CALLS: [[AtomicU64; 3]; 2] = [const { [const { AtomicU64::new(0) }; 3] }; 2];

fn boost_now_text() -> &'static str {
    let process = host!("kernel32.dll", "GetCurrentProcess": extern "system" fn() -> *mut c_void)();
    let get = host!("kernel32.dll", "GetProcessPriorityBoost": extern "system" fn(*mut c_void, *mut i32) -> i32);
    let mut disabled = 0i32;
    match get(process, &mut disabled) {
        0 => "not told",
        _ if disabled != 0 => "off",
        _ => "on",
    }
}

fn boost_call(kind: usize, disable: i32, own: Option<bool>, pass_on: impl FnOnce() -> i32) -> i32 {
    let mode = boost_mode();
    if mode == Boost::Off {
        return pass_on();
    }
    let name = ["SetProcessPriorityBoost", "SetThreadPriorityBoost"][kind];
    let n = BOOST_CALLS[kind][0].fetch_add(1, Relaxed);
    if disable != 0 {
        BOOST_CALLS[kind][1].fetch_add(1, Relaxed);
    }
    if disable != 0 && mode == Boost::Keep {
        BOOST_CALLS[kind][2].fetch_add(1, Relaxed);
        if n < 4 {
            tracing::info!(
                disable,
                own_process = ?own,
                calls = n + 1,
                boost_now = boost_now_text(),
                "priority boost (COROQ_PRIORITY_BOOST=keep): the title's {name} asks the wake boost off; answered done, not passed on"
            );
        }
        return 1;
    }
    let done = pass_on();
    if n < 4 || mode == Boost::Report {
        tracing::info!(
            disable,
            own_process = ?own,
            done,
            calls = n + 1,
            boost_now = boost_now_text(),
            "priority boost (COROQ_PRIORITY_BOOST={}): the title's {name} passed on as asked",
            boost_text()
        );
    }
    done
}

pub extern "system" fn SetProcessPriorityBoost(process: *mut c_void, disable: i32) -> i32 {
    let own = {
        let id = host!("kernel32.dll", "GetProcessId": extern "system" fn(*mut c_void) -> u32)(process);
        id != 0 && id == host!("kernel32.dll", "GetCurrentProcessId": extern "system" fn() -> u32)()
    };
    boost_call(0, disable, Some(own), || {
        host!("kernel32.dll", "SetProcessPriorityBoost": extern "system" fn(*mut c_void, i32) -> i32)(process, disable)
    })
}

pub extern "system" fn SetThreadPriorityBoost(thread: *mut c_void, disable: i32) -> i32 {
    boost_call(1, disable, None, || {
        host!("kernel32.dll", "SetThreadPriorityBoost": extern "system" fn(*mut c_void, i32) -> i32)(thread, disable)
    })
}

fn boost_start() {
    tracing::info!(
        "priority boost (COROQ_PRIORITY_BOOST={}): {}; the process's wake boost is {} now",
        boost_text(),
        match boost_mode() {
            Boost::Keep => "the title's calls asking the wake boost off are answered done and not passed on",
            Boost::Report => "the title's calls are said and passed on as asked",
            Boost::Off => "the title's calls are passed on as asked",
        },
        boost_now_text()
    );
}

#[cfg(test)]
mod audio_tests;

#[cfg(test)]
mod ccd_tests;

#[cfg(test)]
mod mask_tests;

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "placement",
        dlls: &[
            "kernel32.dll",
            "kernelbase.dll",
            "api-ms-win-core-processtopology-*",
            "api-ms-win-core-processthreads-*",
        ],
        exports: vec![
            hle_export!(SetThreadGroupAffinity),
            hle_export!(SetThreadAffinityMask),
            hle_export!(SetThreadIdealProcessor),
            hle_export!(SetThreadIdealProcessorEx),
            hle_export!(SetThreadSelectedCpuSets),
            hle_export!(SetProcessAffinityMask),
            hle_export!(UpdateProcThreadAttribute),
            hle_export!(CreateThread),
            hle_export!(SetThreadPriority),
            hle_export!(SetProcessPriorityBoost),
            hle_export!(SetThreadPriorityBoost),
        ],
    }
}
