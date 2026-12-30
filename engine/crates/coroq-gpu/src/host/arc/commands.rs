// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

pub(crate) const STATE: u64 = 1;
pub(crate) const COPY: u64 = 1;
pub(crate) const TARGETS: u64 = 2;
pub(crate) const HEAPS: u64 = 2;
pub(crate) const WAIT: u64 = 2;
pub(crate) const WORK: u64 = 4;
pub(crate) const MESH_PIPELINE: u64 = 12;
pub(crate) const MESH: u64 = MESH_PIPELINE + WORK;
const MOST_MESH_UNITS: u64 = 1024;
pub(crate) const SECTION: u64 = 16;
const MOST_BARRIERS: u64 = 64;
const DEFAULT_UNITS: u64 = 256;
const UNITS_BY_CALL: u64 = 168;
const MIN_UNITS: u64 = WORK;
const MAX_UNITS: u64 = 4096;
const AHEAD: usize = 4;

static VENDOR: AtomicU32 = AtomicU32::new(0);
static DEVICE: AtomicU32 = AtomicU32::new(0);

static BY_CALL: AtomicBool = AtomicBool::new(false);
static BESIDES: AtomicBool = AtomicBool::new(false);

static CUTS: AtomicU64 = AtomicU64::new(0);
static FULLEST: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Auto,
    Off,
    On,
}

fn asked_of(value: Option<&str>) -> Asked {
    match value.map(str::trim) {
        Some("0") => Asked::Off,
        Some("1") => Asked::On,
        _ => Asked::Auto,
    }
}

fn decide(asked: Asked, vendor: u32) -> bool {
    match asked {
        Asked::Off => false,
        Asked::On => true,
        Asked::Auto => vendor == 0x8086,
    }
}

pub(super) fn xe_hpg(vendor: u32, device: u32) -> bool {
    vendor == 0x8086 && device & 0xff00 == 0x5600
}

fn units_of(value: Option<&str>, xe_hpg: bool, by_call: bool) -> u64 {
    let unasked = if by_call { UNITS_BY_CALL } else { DEFAULT_UNITS };
    match value.map(str::trim) {
        Some("0") => 0,
        Some(v) => v
            .parse::<u64>()
            .map_or(unasked, |u| u.clamp(MIN_UNITS, MAX_UNITS)),
        None if xe_hpg => 0,
        None => unasked,
    }
}

fn mesh_units_of(value: Option<&str>, units: u64, battlemage: bool) -> u64 {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) => v.parse::<u64>().map_or(MESH, |u| u.clamp(MESH, MOST_MESH_UNITS)),
        None if battlemage && units > DEFAULT_UNITS => (MESH * units).div_ceil(DEFAULT_UNITS).min(MOST_MESH_UNITS),
        None => MESH,
    }
}

fn asked_for(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

fn besides_of(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("2")
}

fn per_list_of(value: Option<&str>, xe_hpg: bool) -> bool {
    match value.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => !xe_hpg,
    }
}

fn ahead_of(value: Option<&str>, units: u64) -> usize {
    if units == 0 || value.is_some_and(|v| v.trim() == "0") { 1 } else { AHEAD }
}

fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| asked_of(std::env::var("COROQ_ARC_COMMANDS").ok().as_deref()))
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_ON: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    pub(crate) static TEST_BY_CALL: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    pub(crate) static TEST_BESIDES: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    pub(crate) static TEST_PARTS_LATE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn configure(vendor: u32, device: u32) {
    VENDOR.store(vendor, Relaxed);
    DEVICE.store(device, Relaxed);
    let on = decide(asked(), vendor);
    let cost = std::env::var("COROQ_ARC_LIST_COST").ok();
    BY_CALL.store(on && asked_for(cost.as_deref()), Relaxed);
    BESIDES.store(on && besides_of(cost.as_deref()), Relaxed);
    if units() == 0 {
        BY_CALL.store(false, Relaxed);
        BESIDES.store(false, Relaxed);
    }
    tracing::info!(
        target: "coroq_gpu::host",
        on,
        vendor = format_args!("{vendor:#06x}"),
        device = format_args!("{device:#06x}"),
        units = units(),
        mesh_units = mesh(),
        by_call = by_call(),
        besides = besides(),
        per_list = per_list(),
        one_stock = one_stock(),
        parts_opened_late = parts_opened_late(),
        ahead = ahead(),
        "Arc command memory: allocators and host lists kept; title lists cut into host lists of at most this many \
         units (0: no cut) and one allocator per host list, both off on Alchemist but after a card lost in its first \
         minute (COROQ_ARC_EARLY_LOSS=0: then too); this many times as many host lists before the card as without a \
         cut (COROQ_ARC_COMMANDS: auto on Intel cards, 0 off, 1 on; \
         COROQ_ARC_LIST_UNITS: units, 0 no cut; COROQ_ARC_MESH_UNITS: units of a mesh draw, on Battlemage past 256 \
         units as many more as the limit is longer; COROQ_ARC_LIST_COST: 1 counts what each call writes in the host \
         list, instead of the title's calls, 2 adds to these its barriers, copies, clears, resolves, ray tracing \
         builds and the layer's own work; COROQ_ARC_ALLOCATOR_PER_LIST: 0 or 1; COROQ_ARC_ONE_STOCK: 1 takes the \
         allocators of every thread from one stock; COROQ_ARC_PARTS_OPENED_LATE: 1 opens the lists a long one goes on \
         in where they are written; COROQ_ARC_LISTS_AHEAD: 0 as without a cut)"
    );
}

pub(super) fn on_alchemist() -> bool {
    xe_hpg(VENDOR.load(Relaxed), DEVICE.load(Relaxed))
}

fn shares_its_command_memory() -> bool {
    on_alchemist() && !super::early::taken()
}

fn on_battlemage() -> bool {
    VENDOR.load(Relaxed) == 0x8086 && super::BATTLEMAGE.contains(&DEVICE.load(Relaxed))
}

pub(crate) fn on() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_ON.get() {
        return on;
    }
    decide(asked(), VENDOR.load(Relaxed))
}

pub(crate) fn units() -> u64 {
    static UNITS: OnceLock<u64> = OnceLock::new();
    if !on() {
        return 0;
    }
    *UNITS.get_or_init(|| {
        units_of(std::env::var("COROQ_ARC_LIST_UNITS").ok().as_deref(), shares_its_command_memory(), by_call())
    })
}

pub(crate) fn mesh() -> u64 {
    static MESH_UNITS: OnceLock<u64> = OnceLock::new();
    *MESH_UNITS.get_or_init(|| {
        mesh_units_of(std::env::var("COROQ_ARC_MESH_UNITS").ok().as_deref(), units(), on_battlemage())
    })
}

#[inline]
pub(crate) fn by_call() -> bool {
    #[cfg(test)]
    if let Some(by_call) = TEST_BY_CALL.get() {
        return by_call;
    }
    BY_CALL.load(Relaxed)
}

pub(crate) fn counted(units: u64) -> u64 {
    if by_call() { units.saturating_sub(MESH) } else { units }
}

#[inline]
pub(crate) fn besides() -> bool {
    #[cfg(test)]
    if let Some(besides) = TEST_BESIDES.get() {
        return besides || by_call();
    }
    by_call() || BESIDES.load(Relaxed)
}

pub(crate) fn barriers(count: usize) -> u64 {
    (count as u64).min(MOST_BARRIERS)
}

pub(crate) fn goes_on(limit: u64, so_far: u64, units: u64) -> bool {
    limit > 0 && so_far > 0 && so_far.saturating_add(units) > limit
}

pub(crate) fn per_list() -> bool {
    static PER_LIST: OnceLock<bool> = OnceLock::new();
    on() && *PER_LIST.get_or_init(|| {
        per_list_of(std::env::var("COROQ_ARC_ALLOCATOR_PER_LIST").ok().as_deref(), shares_its_command_memory())
    })
}

pub(crate) fn one_stock() -> bool {
    static ONE_STOCK: OnceLock<bool> = OnceLock::new();
    per_list() && *ONE_STOCK.get_or_init(|| asked_for(std::env::var("COROQ_ARC_ONE_STOCK").ok().as_deref()))
}

pub(crate) fn parts_opened_late() -> bool {
    static LATE: OnceLock<bool> = OnceLock::new();
    #[cfg(test)]
    if let Some(late) = TEST_PARTS_LATE.get() {
        return late;
    }
    on() && *LATE.get_or_init(|| asked_for(std::env::var("COROQ_ARC_PARTS_OPENED_LATE").ok().as_deref()))
}

pub(crate) fn ahead() -> usize {
    static ASKED: OnceLock<Option<String>> = OnceLock::new();
    ahead_of(ASKED.get_or_init(|| std::env::var("COROQ_ARC_LISTS_AHEAD").ok()).as_deref(), units())
}

pub(crate) fn keep() -> bool {
    on()
}

pub(crate) fn closed(units: u64) {
    if besides() && units > FULLEST.load(Relaxed) {
        FULLEST.fetch_max(units, Relaxed);
    }
}

pub(crate) fn cut_made(units: u64) {
    let n = CUTS.fetch_add(1, Relaxed) + 1;
    if n <= 2 || n.is_power_of_two() {
        tracing::info!(
            target: "coroq_gpu::host",
            cuts = n,
            units,
            fullest = FULLEST.load(Relaxed),
            "Arc command memory: a title list goes on in another host list"
        );
    }
}

pub(crate) fn canonical_va(va: u64) -> u64 {
    if va >> 47 == 1 {
        va | 0xFFFF_0000_0000_0000
    } else {
        va
    }
}

#[cfg(test)]
mod alchemist_tests {
    use super::{
        AHEAD, DEFAULT_UNITS, MESH, MIN_UNITS, MOST_MESH_UNITS, UNITS_BY_CALL, ahead_of, asked_for, besides_of, mesh_units_of,
        per_list_of, units_of, xe_hpg,
    };

    #[test]
    fn a_battlemage_list_holds_as_many_mesh_draws_as_at_256_units() {
        const STATE: u64 = super::STATE;
        for units in [512, 700, 1024, 1500, 2048, 4096] {
            let mesh = mesh_units_of(None, units, true) + STATE;
            assert_eq!(units / mesh, DEFAULT_UNITS / (MESH + STATE), "{units} units: as many mesh draws as at 256");
        }
        assert_eq!(mesh_units_of(None, 1024, true), MESH * 4, "1024 units: a mesh draw counts four times");
        assert_eq!(mesh_units_of(None, DEFAULT_UNITS, true), MESH, "256 units: as before");
        assert_eq!(mesh_units_of(None, 0, true), MESH, "no cut");
        assert_eq!(mesh_units_of(None, 1024, false), MESH, "other cards: as before");
        assert_eq!(mesh_units_of(Some(" 16 "), 1024, true), MESH, "a set value wins");
        assert_eq!(mesh_units_of(Some("128"), 1024, false), 128);
        assert_eq!(mesh_units_of(Some("1"), 1024, true), MESH, "never less than a mesh draw's own units");
        assert_eq!(mesh_units_of(Some("99999"), 1024, true), MOST_MESH_UNITS);
        assert_eq!(mesh_units_of(Some("x"), 1024, true), MESH);
    }

    #[test]
    fn alchemist_is_neither_cut_nor_given_an_allocator_a_list_and_a_set_value_wins() {
        assert!(xe_hpg(0x8086, 0x56a0));
        assert!(xe_hpg(0x8086, 0x5693));
        assert!(!xe_hpg(0x8086, 0xe20b), "Battlemage");
        assert!(!xe_hpg(0x1002, 0x5600), "not Intel");
        for (by_call, unasked) in [(false, DEFAULT_UNITS), (true, UNITS_BY_CALL)] {
            assert_eq!(units_of(None, true, by_call), 0, "Alchemist: no cut");
            assert_eq!(units_of(None, false, by_call), unasked, "other Intel: cut");
            assert_eq!(units_of(Some("256"), true, by_call), 256, "a set value on Alchemist");
            assert_eq!(units_of(Some(" 0 "), false, by_call), 0, "0: no cut");
            assert_eq!(units_of(Some("1"), false, by_call), MIN_UNITS, "a list for each draw at the least");
        }
        assert_eq!([None, Some(" 1 "), Some("0"), Some("2")].map(asked_for), [false, true, false, false], "only when asked");
        assert_eq!([None, Some("1"), Some("0"), Some(" 2 ")].map(besides_of), [false, false, false, true], "only when asked");
        assert!(!per_list_of(None, true), "Alchemist: shared");
        assert!(per_list_of(None, false), "other Intel: one a list");
        assert!(per_list_of(Some("1"), true));
        assert!(!per_list_of(Some(" 0 "), false));
    }

    #[test]
    fn a_frame_cut_into_pieces_has_room_for_them_before_the_card() {
        assert_eq!([None, Some("1"), Some("")].map(|asked| ahead_of(asked, DEFAULT_UNITS)), [AHEAD; 3]);
        assert_eq!([None, Some("1"), Some("0")].map(|asked| ahead_of(asked, 0)), [1; 3], "no cut: as on the other cards");
        assert_eq!(ahead_of(Some(" 0 "), DEFAULT_UNITS), 1);
    }
}
