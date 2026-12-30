// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::memory::host_pools::Pool;

pub(crate) mod again;
mod ahead;
pub(crate) use ahead::{ahead_hold, ahead_pressed};
mod cap_source;
#[cfg(test)]
mod city;
pub(crate) mod config_fit;
pub(crate) use cap_source::{Source, taken_by_others};
mod drain;
pub(crate) mod features;
mod gate;
mod grain;
pub(crate) mod hysteresis;
pub(crate) mod idle_rollback;
mod levels;
pub mod limits;
pub(crate) mod middle_room;
pub mod observed;
pub(crate) mod physical;
pub(crate) mod pool_sharing;
pub(crate) mod pressure;
mod reservation;
mod reset_grace;
mod rules;
pub(crate) mod six_gb;
pub mod small_profile;
pub(crate) mod trim;
pub(crate) mod vram_model;
pub(crate) mod world_targets;

use drain::whole_heaps_on;
pub(crate) use drain::{drain, draining};
use gate::cap_rule;
pub(crate) use gate::{
    Hold, cap_may_hold, ceiling_hold, ceiling_room, gate_hold, gate_on, gate_route, gate_take, held_at_gate, holds_at_gate, past_cap,
    past_cap_bytes, past_target, real_size_on, required_heap, say_report, ungrow,
};
use grain::GRAIN_ON;
pub(crate) use grain::{GRAIN_BLOCKS, small_grain, waste_bound};
use levels::{LEVELS_ON, TIERS_ON};
pub(crate) use levels::{Kind, Level, by_class, level_of, levels_on, rays_after_buffers, tiers_on};
#[cfg(test)]
pub(crate) use rules::copy_placement_cap;
pub(crate) use rules::{
    CAP_UNDER, EVACUATE_BYTES, GATE_SMALL_HEAP, Grow, SPARSE_PCT, WholeHeap, cold_heap, evacuate_first, evacuate_fits,
    heap_room, sparse, whole_heaps,
};

pub(crate) fn up_to_ten_gb() -> bool {
    rules::up_to_ten_gb(crate::memory::ballast::effective_size())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Class {
    Cache = 0,
    Placeable,
    TitleDemand,
    Required,
}

pub(crate) const CLASSES: [(Class, &str); 4] = [
    (Class::Cache, "cache"),
    (Class::Placeable, "placeable"),
    (Class::TitleDemand, "the title's streaming"),
    (Class::Required, "required"),
];

pub(crate) fn class(pool: Pool) -> Class {
    match pool {
        Pool::Streamed | Pool::Geometry => Class::TitleDemand,
        Pool::Copies | Pool::Bind => Class::Placeable,
        Pool::Textures
        | Pool::FedHeap
        | Pool::RayTracing
        | Pool::FrameGen
        | Pool::Sharpen
        | Pool::Upload
        | Pool::ReadBack
        | Pool::Diagnostics
        | Pool::AliasPool => Class::Required,
    }
}

static ASKED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn requested() -> u64 {
    ASKED.load(Relaxed)
}

static FIXED:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
pub fn budget_fixed()->bool {FIXED.load(Relaxed)}

pub fn ask(budget: Option<u64>) {
    FIXED.store(budget.is_some(),Relaxed);
    ASKED.store(budget.unwrap_or(0), Relaxed);
    if let Some(b) = budget {
        tracing::info!("card memory: budget {} MB; the lower of it and the system's holds", b >> 20);
    }
}

pub fn set_file_limit(mb: u64) {
    let cli = ASKED.load(Relaxed);
    if cli == 0 {
        ASKED.store(mb << 20, Relaxed);
    } else if (cli >> 20) != mb {
        tracing::warn!("graphics: vram_limit_mb={mb} not applied: overridden by --card-budget");
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Figures {
    pub(crate) budget: u64,
    pub(crate) system: u64,
    pub(crate) used: u64,
    pub(crate) shared: u64,
}

impl Figures {
    pub(crate) fn target(&self) -> u64 {
        limits::target(self.budget)
    }

    pub(crate) fn optional_target(&self) -> u64 {
        rules::optional_target(self.budget, self.target(), features::generation_margin())
    }

    pub(crate) fn mapped_target(&self) -> u64 {
        if self.budget < CAP_UNDER { self.target() } else { self.optional_target() }
    }

    pub(crate) fn reserve(&self) -> u64 {
        rules::reserve(self.budget)
    }

    pub(crate) fn kept_asked(&self) -> u64 {
        rules::kept_asked(self.used, self.reserve(), self.target())
    }

    pub(crate) fn pressed(&self, was: bool) -> bool {
        rules::pressed(self.used, self.target(), self.reserve(), was)
    }

    pub(crate) fn ceiling(&self) -> u64 {
        rules::ceiling(self.budget)
    }

    pub(crate) fn hold_recent(&self) -> bool {
        rules::hold_recent(self.used, self.budget, 0)
    }

    pub(crate) fn shown(&self) -> (u64, u64) {
        (self.used, self.budget)
    }

    pub(crate) fn over_budget(&self) -> bool {
        self.budget != 0 && self.used > self.budget
    }
}

pub(crate) fn pressure_figures(card: Option<Figures>) -> Option<Figures> {
    card.filter(|f| f.budget != 0)
}

fn latched_by_budget(
    cache: &OnceLock<bool>,
    sample: impl FnOnce() -> Option<Figures>,
    decide: impl FnOnce(Figures) -> bool,
) -> bool {
    match cache.get() {
        Some(&on) => on,
        None => pressure_figures(sample()).is_some_and(|f| *cache.get_or_init(|| decide(f))),
    }
}

fn answered_figures() -> Option<Figures> {
    figures().filter(|_| crate::host::card_budget_answered())
}

pub(crate) fn tight_budget() -> bool {
    static TIGHT: OnceLock<bool> = OnceLock::new();
    latched_by_budget(&TIGHT, answered_figures, |f| f.budget < CAP_UNDER)
}

const HELD: Duration = Duration::from_millis(50);

struct Look {
    frame: u64,
    at: Option<Instant>,
    figures: Option<(Figures, Source)>,
    heaps: u64,
    slabs: u64,
    admission: u64,
    history: hysteresis::History,
}

impl Look {
    fn read(&self, growth: bool) -> (Option<Figures>, u64) {
        let figures = self.figures.map(|(f, _)| {
            if growth { Figures { budget: self.admission, ..f } } else { f }
        });
        (figures, self.heaps)
    }
}

static LOOK: std::sync::LazyLock<Mutex<Look>> = std::sync::LazyLock::new(|| Mutex::new(Look {
    frame: 0, at: None, figures: None, heaps: 0, slabs: 0, admission: 0, history: Default::default(),
}));
static ADJUSTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SAMPLE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn sample_id() -> u64 {
    SAMPLE.load(Relaxed)
}

pub(crate) fn adjusting() -> bool {
    ADJUSTING.load(Relaxed)
}

pub(crate) fn last_figures() -> Option<Figures> {
    LOOK.try_lock().ok()?.figures.map(|(f, _)| f)
}

fn look(growth: bool) -> (Option<Figures>, u64) {
    sampled_look(growth).1
}

fn sampled_look(growth: bool) -> (u64, (Option<Figures>, u64)) {
    let l = current_look();
    let read = (sample_id(), l.read(growth));
    let figures = l.figures.map(|(f, _)| f);
    drop(l);
    reservation::look(figures);
    read
}

fn current_look() -> std::sync::MutexGuard<'static, Look> {
    let frame = crate::submission::frame::current();
    let mut l = LOOK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if l.at.is_some_and(|at| l.frame == frame && at.elapsed() < HELD) {
        return l;
    }
    let asked = ASKED.load(Relaxed);
    let ballast = crate::memory::ballast::bytes();
    let groups = crate::host::host().and_then(|h| h.video_memory());
    let now = hysteresis::sample_time(*hysteresis::ENABLED, *hysteresis::PULSE, Instant::now);
    let sampled = groups.map(|groups @ [system, used, nonlocal, shared]| {
        SHARED[0].store(nonlocal, Relaxed);
        SHARED[1].store(shared, Relaxed);
        let emulated = crate::memory::ballast::emulated();
        let system = now.map_or(system, |at| l.history.input(at, system));
        let [budget, system, used] = rules::figures(system, used, ballast, emulated, asked);
        let asked_stage = budget;
        let own = budget;
        let mut budget = budget.saturating_sub(crate::memory::commit::margin::card_cut()).max(own / 2);
        if let Some(cap) = crate::memory::commit::margin::card_cap_mb(own >> 20, used >> 20) {
            budget = budget.min(cap << 20).max(own / 2);
        }
        let margined = budget;
        let raw = physical::bound(budget, own, system);
        let source = cap_source::source_of(system, asked_stage, margined, raw);
        l.admission = raw;
        let budget = if let Some(at) = now
            && *hysteresis::ENABLED
        {
            let hard = [asked, emulated]
                .into_iter()
                .filter(|&v| v > 0)
                .min()
                .unwrap_or(u64::MAX);
            let emergency = crate::memory::commit::margin::arena_emergency_for(0);
            l.history.observe_local(
                at,
                raw,
                hard,
                [groups[0], groups[1]],
                emergency,
                *hysteresis::DXGI_GUARD,
            )
        } else {
            raw
        };
        let f = Figures { budget, system, used, shared };
        cap_source::say(source, raw);
        if now.is_some() {
            l.history.record(source, groups, raw, f);
        }
        (f, source)
    });
    if sampled.is_none()
        && now.is_some_and(|at| *hysteresis::ENABLED && l.history.interrupted(at))
    {
        l.admission = 0;
    } else {
        l.figures = sampled;
    }
    if now.is_some() {
        ADJUSTING.store(
            l.figures.is_some_and(|(f, _)| f.budget > l.admission),
            Relaxed,
        );
    }
    l.heaps = crate::textures::heap::bytes().map_or(0, |[heaps, _]| heaps);
    l.slabs = crate::memory::heaps::copy_slab_kept();
    PLACED_SINCE.store(0, Relaxed);
    CAP_SINCE.store(0, Relaxed);
    (l.frame, l.at) = (frame, Some(Instant::now()));
    SAMPLE.fetch_add(1, Relaxed);
    add(LOOKS, 1);
    if l.figures.is_some_and(|(f, _)| f.budget != 0 && f.used > f.target()) {
        add(LOOKS_OVER, 1);
    }
    l
}

pub(crate) fn panel_figures() -> Option<(Figures, Source)> {
    current_look().figures
}

pub(crate) fn last_budget() -> Option<(u64, Source)> {
    LOOK.try_lock()
        .ok()?
        .figures
        .map(|(f, source)| (f.budget, source))
}

pub(crate) fn held_by() -> Option<(u64, Source)> {
    let look = LOOK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    look.figures.map(|(f, source)| (f.budget, source))
}

pub(crate) fn held_for_windows() -> bool {
    held_by().is_some_and(|(_, source)| source == Source::Margin)
}

pub(crate) fn figures() -> Option<Figures> {
    look(false).0
}

pub(crate) fn sampled_figures() -> (u64, Option<Figures>) {
    let (sample, (figures, _)) = sampled_look(false);
    (sample, figures)
}

pub(crate) fn figures_now() -> Option<Figures> {
    LOOK.lock().unwrap_or_else(std::sync::PoisonError::into_inner).at = None;
    look(false).0
}

static TEXTURE_DROP: AtomicU64 = AtomicU64::new(0);

static TEXTURE_DROP_PLACED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn ask_texture_detail(levels: Option<u32>) {
    small_profile::player_chose(levels == Some(0));
    ask_texture_drop(levels.unwrap_or(0));
}

pub fn full_textures_only_advised(large_too: bool) {
    small_profile::only_advised(large_too);
}

pub fn ask_texture_drop(levels: u32) {
    let levels = levels.min(MOST_TEXTURE_DROP);
    if TEXTURE_DROP.swap(u64::from(levels), Relaxed) != u64::from(levels) {
        tracing::info!("card memory: streamed textures {levels} levels below the title's choice");
    }
}

const MOST_TEXTURE_DROP: u32 = 2;

pub fn texture_drop() -> u32 {
    TEXTURE_DROP.load(Relaxed) as u32
}

pub fn texture_drop_at(band: u32) -> u32 {
    texture_drop().max(small_profile::band_drop(small_profile::step(), band)).min(MOST_TEXTURE_DROP)
}

pub fn texture_drop_placed() {
    TEXTURE_DROP_PLACED.store(true, Relaxed);
}

pub fn texture_drop_status() -> String {
    if TEXTURE_DROP_PLACED.load(Relaxed) {
        String::new()
    } else {
        "not in effect: the title's band choice is not the layer's on this build".to_owned()
    }
}

pub(crate) fn may_grow(bytes: u64) -> bool {
    may_grow_to(bytes, Figures::target)
}

pub(crate) fn may_grow_optional(bytes: u64) -> bool {
    may_grow_to(bytes, Figures::optional_target)
}

pub(crate) fn may_map(bytes: u64) -> bool {
    may_grow_to(bytes, Figures::mapped_target)
}

pub(crate) fn may_bring_back(bytes: u64) -> bool {
    may_grow_to(bytes, again::may_fill_to)
}

fn may_grow_to(bytes: u64, target: fn(&Figures) -> u64) -> bool {
    let ((Some(f), at_look), slabs) = look_with_slabs(true) else { return true };
    let grown = crate::textures::heap::bytes().map_or(0, |[heaps, _]| heaps.saturating_sub(at_look));
    let since = grown.saturating_add(slabs).saturating_add(PLACED_SINCE.load(Relaxed));
    rules::may_grow(f.used, since, bytes, target(&f))
}

fn look_with_slabs(growth: bool) -> ((Option<Figures>, u64), u64) {
    let l = current_look();
    let since = crate::memory::heaps::copy_slab_reserved().saturating_sub(l.slabs);
    (l.read(growth), since)
}

fn upscaler_on() -> bool {
    crate::presentation::upscale::rr::running() || features::reconstruction_kept() || features::generated_each() > 0
}

fn admit_reserve() -> Option<u64> {
    static RESERVE: std::sync::LazyLock<Option<u64>> = std::sync::LazyLock::new(|| {
        let asked = std::env::var("COROQ_COPY_ADMIT_RESERVE_MB").ok().and_then(|v| v.trim().parse::<u64>().ok());
        tracing::info!(
            "card memory: copies of title memory stop at four fifths of the budget less {} (COROQ_COPY_ADMIT_RESERVE_MB; \
             unset: 512 MB, 768 MB with Ray Reconstruction or frame generation, on a budget under 10240 MB, and what \
             the picture's paused features held where that is more; =0: the plain four fifths)",
            asked.map_or_else(|| "the default room".to_owned(), |mb| format!("{mb} MB"))
        );
        asked.map(|mb| mb.saturating_mul(1 << 20))
    });
    *RESERVE
}

fn placement_cap(budget: u64) -> u64 {
    rules::copy_placement_cap(budget, upscaler_on(), features::paused(), admit_reserve())
}

pub(crate) fn copy_cap(budget: u64) -> u64 {
    placement_cap(budget)
}

pub(crate) fn compaction_threshold(f: Figures) -> u64 {
    compaction_threshold_for(f, upscaler_on())
}

pub(crate) fn compaction_threshold_for(f: Figures, upscaler: bool) -> u64 {
    f.target().saturating_sub(256 << 20).min(rules::copy_placement_cap(f.budget, upscaler, 0, admit_reserve()))
}

pub(crate) fn may_place(bytes: u64) -> bool {
    let ((Some(f), _), slabs) = look_with_slabs(true) else { return true };
    if let Some(at_change) = reset_grace::used_at_change() {
        let old_ones_gone = crate::presentation::upscale::reset::old_targets_go_first();
        let used = if old_ones_gone { at_change } else { f.used };
        let may = reset_grace::place(used, at_change, bytes, f.mapped_target());
        if may {
            PLACED_SINCE.fetch_add(bytes, Relaxed);
        }
        return may;
    }
    let (margin, cap) = (pressure::margin(f.budget), placement_cap(f.budget));
    rules::claim(&PLACED_SINCE, bytes, |placed| {
        rules::may_place(f.used, placed.saturating_add(slabs), bytes, f.budget, margin, cap)
    })
}

pub(crate) fn upscaler_changed(added: Option<u64>) {
    if !reset_grace::on() {
        return;
    }
    if let Some(f) = figures_now() {
        reset_grace::changed(f.used.saturating_add(added.unwrap_or(0)), f.mapped_target());
    }
}

pub(crate) fn room_for_new_targets(added: Option<u64>) -> bool {
    let bytes = added.unwrap_or_else(|| crate::textures::resource::HOST_TEXTURES[1].load(Relaxed));
    bytes == 0 || figures().is_none_or(|f| f.used.saturating_add(bytes) <= f.target())
}

pub(crate) fn room_short(bytes: u64) -> bool {
    let ((f, _), slabs) = look_with_slabs(false);
    f.is_some_and(|f| {
        let placed = PLACED_SINCE.load(Relaxed).saturating_add(slabs);
        !rules::may_place(f.used, placed, bytes, f.budget, pressure::margin(f.budget), placement_cap(f.budget))
    })
}

static SHARE_BY_BUDGET: OnceLock<bool> = OnceLock::new();

pub(crate) fn log_sizing() {
    use std::sync::atomic::Ordering::Relaxed as R;
    crate::textures::mips::grace::report();
    let f = figures();
    let budget = f.map_or(0, |f| f.budget);
    tracing::info!(
        "pool sizing: budget {} MB ({} 12288 MB); alias pool {}; kept mip textures {} MB, the cache {}; drops held back for \
         a texture let go less than {} s ago {}",
        budget >> 20,
        if budget < SIZED_SHARE_UNDER { "sized: under" } else { "not sized: at or over" },
        match pool_shared() {
            Some(true) => "shared",
            Some(false) => "not shared",
            None => "not laid out yet",
        },
        crate::textures::mips::kept_bytes() >> 20,
        if crate::textures::mips::SIZING_PRESSED.load(R) { "giving way to pressure (the use past the target)" } else { "kept" },
        crate::textures::mips::kept_recent_s(),
        crate::textures::mips::SIZING_HELD_BACK.load(R),
    );
    static SAID: AtomicU64 = AtomicU64::new(0);
    let recent = crate::textures::mips::SIZING_RECENT_DROPPED.load(R);
    if SAID.swap(recent, R) != recent {
        tracing::info!(
            "pool sizing: kept mip textures let go less than {} s ago dropped all the same, the card's use past its budget \
             less {} MB (now {} MB): {} since the start",
            crate::textures::mips::kept_recent_s(),
            pressure::margin(budget) >> 20,
            budget >> 20,
            recent
        );
    }
}

pub(crate) const SIZED_SHARE_UNDER: u64 = 12 << 30;

pub(crate) fn share_pool() -> bool {
    share_forced()
        .unwrap_or_else(|| latched_by_budget(&SHARE_BY_BUDGET, answered_figures, |f| pool_sharing::decide(f.budget)))
}

pub(crate) fn pool_shared() -> Option<bool> {
    share_forced().or_else(|| SHARE_BY_BUDGET.get().copied())
}

static SHARE_SETTING: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_share_setting(share: Option<bool>) {
    SHARE_SETTING.store(
        match share {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        },
        Relaxed,
    );
}

pub(crate) fn share_setting() -> Option<bool> {
    match SHARE_SETTING.load(Relaxed) {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

pub(crate) fn share_forced() -> Option<bool> {
    share_asked().or_else(share_setting)
}

pub(crate) fn share_asked() -> Option<bool> {
    static ASKED: std::sync::LazyLock<Option<bool>> =
        std::sync::LazyLock::new(|| match std::env::var("COROQ_ALIAS_SHARE").as_deref() {
            Ok("1") => Some(true),
            Ok("0") => Some(false),
            _ => None,
        });
    *ASKED
}

pub(crate) fn share_line() -> u64 {
    SHARE_UNDER
}

const SHARE_UNDER: u64 = 10 << 30;

static PLACED_SINCE: AtomicU64 = AtomicU64::new(0);

static SHARED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn shared_policy_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !std::env::var("COROQ_SHARED_PRESSURE").is_ok_and(|v| matches!(v.trim(), "0" | "off" | "false"));
        tracing::info!(
            on,
            "card memory: the PC memory the card shares, 80 % used, {} (COROQ_SHARED_PRESSURE, on by default: idle \
             copies go after 5 s, upload arenas and spare scratch are not kept, texture heaps are not made ahead; =0: \
             no change)",
            if on { "tightens what is kept" } else { "changes nothing" }
        );
        on
    })
}

pub(crate) fn shared_pressed() -> bool {
    static LATCH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !shared_policy_on() {
        return false;
    }
    let (budget, used) = (SHARED[0].load(Relaxed), SHARED[1].load(Relaxed));
    let was = LATCH.load(Relaxed);
    let now = rules::shared_pressed(used, budget, was);
    if now != was && LATCH.compare_exchange(was, now, Relaxed, Relaxed).is_ok() {
        tracing::info!(
            used_mb = used >> 20,
            budget_mb = budget >> 20,
            "card memory: the shared PC memory is {}",
            if now { "pressed: idle copies, arenas and spares are let go sooner" } else { "eased" }
        );
    }
    now
}

static CAP_SINCE: AtomicU64 = AtomicU64::new(0);

pub(crate) const LOOKS: usize = 0;
pub(crate) const LOOKS_OVER: usize = 1;
pub(crate) const KEPT_DROPPED: usize = 2;
pub(crate) const KEPT_DROPPED_BYTES: usize = 3;
pub(crate) const PAST_TARGET: usize = 4;
pub(crate) const OWN_HEAP: usize = 5;
pub(crate) const PLACED: usize = 6;
pub(crate) const PLACED_SMALL: usize = 7;
pub(crate) const PLACED_SMALL_SAVED: usize = 8;
pub(crate) const PAST_CAP: usize = 9;
pub(crate) const CAP_CARD_HEAPS: usize = 10;
pub(crate) const CAP_PC_HEAPS: usize = 11;
pub(crate) const CAP_TEXTURES_PC: usize = 12;
pub(crate) const CAP_WHOLE_HEAPS: usize = 13;
pub(crate) const CAP_WHOLE_BYTES: usize = 14;
pub(crate) const GATE_SMALL_HEAPS: usize = 15;
pub(crate) const GATE_CEILING_HEAPS: usize = 16;
pub(crate) const PC_NOT_KEPT: usize = 17;
pub(crate) const DRAIN_LOOKS: usize = 18;
pub(crate) const DRAIN_DROPPED: usize = 19;
pub(crate) const DRAIN_DROPPED_BYTES: usize = 20;
pub(crate) const GRAIN_REFUSED: usize = 21;
pub(crate) const GRAIN_OWN: usize = 22;
pub(crate) const LEVEL_TOP: usize = 23;
pub(crate) const LEVEL_MIDDLE: usize = 24;
pub(crate) const LEVEL_DRAINED: usize = 25;
pub(crate) const LEVEL_BACK: usize = 26;
pub(crate) const GATE_CEILING_REFUSED: usize = 27;
pub(crate) const PLACED_TIGHT: usize = 28;
pub(crate) const PLACED_TIGHT_SAVED: usize = 29;
pub(crate) const COUNTS: usize = 30;

static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];
static TOTAL: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

pub(crate) fn add(what: usize, n: u64) {
    COUNT[what].fetch_add(n, Relaxed);
    TOTAL[what].fetch_add(n, Relaxed);
}

pub(crate) fn totals() -> [u64; COUNTS] {
    std::array::from_fn(|i| TOTAL[i].load(Relaxed))
}

pub(crate) fn line(a: &crate::memory::host_pools::Account, kept: u64) -> String {
    let c: [u64; COUNTS] = std::array::from_fn(|i| COUNT[i].swap(0, Relaxed));
    let mb = |b: u64| b >> 20;
    let Some(f) = figures() else {
        return "; the card's budget: the system reports no figures, so nothing is bounded".to_owned();
    };
    let mut by = [0u64; CLASSES.len()];
    for (pool, bytes) in a.largest(crate::memory::host_pools::Place::Card) {
        by[class(pool) as usize] += bytes;
    }
    let kept = kept.min(by[Class::TitleDemand as usize]);
    by[Class::TitleDemand as usize] -= kept;
    by[Class::Cache as usize] += kept + a.free[crate::memory::host_pools::Place::Card as usize];
    let named: u64 = by.iter().sum();
    by[Class::Required as usize] += f.used.saturating_sub(named);
    let classes = CLASSES.iter().map(|&(class, name)| format!("{name} {}", mb(by[class as usize]))).collect::<Vec<_>>().join(", ");
    let tiers = crate::textures::heap::tiers_counts();
    let heaps = crate::textures::heap::blocks().map_or(String::new(), |[blocks, pooled, all]| {
        let free = crate::textures::heap::pool_free_mb().unwrap_or_default();
        format!(
            "; the streamed textures' heaps: {blocks} of {} MB, {} MB in heaps of one texture, free in the pools (over \
             4 MiB, targets, 4 KiB, up to 1 MiB, up to 4 MiB) {free:?} MB",
            mb(crate::textures::heap::block()),
            mb(all.saturating_sub(pooled))
        )
    });
    let rt = crate::raytracing::structures::memory();
    let placed_free = crate::memory::heaps::card_free_mb().map_or_else(
        || "busy at the look".to_owned(),
        |[card, fixed, geometry]| {
            format!("{card} MB in the general ones, {fixed} MB in ray tracing's fixed ones, {geometry} MB in geometry's")
        },
    );
    let heaps = format!(
        "{heaps}; ray tracing's structure slabs: {} MB in {} ({} of one structure, {} of compacted structures), {} MB \
         of them leased ({} MB the title's); since the start: the title's compaction copies {}, its compaction copies \
         made as clones for a size not read yet {} ({} of them asked their own size), prebuilt compactions {} ({} MB to \
         {} MB), {} abandoned; the build calls' own buffers {} MB; free in the card's heaps of placed buffers: \
         {placed_free}",
        mb(rt.slabs),
        rt.slab_count,
        rt.own_slabs,
        rt.compacted_slabs,
        mb(rt.leased),
        mb(rt.title_in_slabs),
        rt.title_compacted,
        rt.compact_unread,
        rt.unread_queries,
        rt.prebuilt_compacted,
        mb(rt.compacted_from),
        mb(rt.compacted_to),
        rt.abandoned,
        mb(rt.transient)
    );
    format!(
        "; the card's budget: target {} of a budget of {}{}, the use {} it by {}; by class: {classes} (what no pool names \
         is with the required){heaps}; since the last line: {} of {} looks over the target, {} kept textures dropped for \
         it ({} MB), {} textures placed in a heap made past it, {} given a heap of their own; of {} streamed textures \
         placed {} on 4 KiB or less, {} MB less than at 64 KiB, {} of them on the tight alignment ({} MB less, \
         COROQ_TIGHT_ALIGNMENT); the growth gate {} (COROQ_CARD_GATE), its line the target, the \
         use {} MB past it, its ceiling {} MB; since the last line: {} heaps held at the gate, {} heaps made past target \
         (the required), {} heaps of placed buffers of 32 MB, {} heaps of geometry's tiles in the PC's memory, {} \
         streamed textures in the PC's memory, {} streamed heaps emptied whole ({} MB of kept textures), {} streamed \
         heaps made under the ceiling, {} streamed textures of the PC's memory let go and not kept; whole heaps \
         (COROQ_CARD_WHOLE_HEAPS) {}: {} looks draining, {} kept textures dropped from the drained heaps ({} MB); the \
         small grain (COROQ_CARD_SMALL_GRAIN) {}: {} heaps refused by the waste bound, {} textures given a heap of \
         their own for it; the residency levels (COROQ_CARD_RESIDENCY_LEVELS) {}: {} objects at the top, {} at the \
         middle, {} streamed heaps lowered as drained, {} raised back; the residency tiers (COROQ_RESIDENCY_TIERS) {}: \
         {} streamed heaps of kept textures alone lowered since the start, {} raised back, {} low now{}{}",
        mb(f.target()),
        mb(f.budget),
        if f.budget < f.system && *hysteresis::ENABLED {
            " (capped)"
        } else if f.budget < f.system {
            " (--card-budget)"
        } else {
            ""
        },
        if f.used > f.target() { "over" } else { "under" },
        mb(f.used.abs_diff(f.target())),
        c[LOOKS_OVER],
        c[LOOKS],
        c[KEPT_DROPPED],
        mb(c[KEPT_DROPPED_BYTES]),
        c[PAST_TARGET],
        c[OWN_HEAP],
        c[PLACED],
        c[PLACED_SMALL],
        mb(c[PLACED_SMALL_SAVED]),
        c[PLACED_TIGHT],
        mb(c[PLACED_TIGHT_SAVED]),
        if rules::cap_on(cap_rule(), f.budget) { "on" } else { "off" },
        mb(past_cap_bytes(&f)),
        mb(rules::ceiling(f.budget)),
        c[PAST_CAP],
        c[CAP_CARD_HEAPS],
        c[GATE_SMALL_HEAPS],
        c[CAP_PC_HEAPS],
        c[CAP_TEXTURES_PC],
        c[CAP_WHOLE_HEAPS],
        mb(c[CAP_WHOLE_BYTES]),
        c[GATE_CEILING_HEAPS],
        c[PC_NOT_KEPT],
        if whole_heaps_on() { "on" } else { "off" },
        c[DRAIN_LOOKS],
        c[DRAIN_DROPPED],
        mb(c[DRAIN_DROPPED_BYTES]),
        if GRAIN_ON.get() == Some(&true) { "on" } else { "off" },
        c[GRAIN_REFUSED],
        c[GRAIN_OWN],
        if LEVELS_ON.get() == Some(&true) { "on" } else { "off" },
        c[LEVEL_TOP],
        c[LEVEL_MIDDLE],
        c[LEVEL_DRAINED],
        c[LEVEL_BACK],
        if TIERS_ON.get() == Some(&true) { "on" } else { "off" },
        tiers[0],
        tiers[1],
        tiers[2],
        physical::line(),
        crate::textures::heap::ahead_line(),
    )
}

#[cfg(test)]
mod latch_tests {
    use super::*;

    #[test]
    fn caches_only_the_first_usable_budget() {
        const GIB: u64 = 1 << 30;
        let roomy = Figures { budget: 14 * GIB, system: 14 * GIB, used: 4 * GIB, shared: 0 };
        let unknown = Figures { budget: 0, system: 0, ..roomy };
        let tight = Figures { budget: 7 * GIB, system: 7 * GIB, ..roomy };
        let under = |f: Figures| f.budget < CAP_UNDER;
        for (initial, expected) in [(roomy, false), (tight, true)] {
            let cache = OnceLock::new();
            assert!(!latched_by_budget(&cache, || None, under));
            assert!(!latched_by_budget(&cache, || Some(unknown), under));
            assert_eq!(cache.get(), None);
            assert_eq!(latched_by_budget(&cache, || Some(initial), under), expected);
            assert_eq!(latched_by_budget(&cache, || panic!("a usable budget is already latched"), under), expected);
        }
    }
}
