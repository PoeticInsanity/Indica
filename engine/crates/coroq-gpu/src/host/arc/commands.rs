// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

pub(crate) const WORK: u64 = 4;
pub(crate) const MESH: u64 = 16;
const DEFAULT_UNITS: u64 = 256;
const MIN_UNITS: u64 = WORK;
const MAX_UNITS: u64 = 4096;
const AHEAD: usize = 4;

static VENDOR: AtomicU32 = AtomicU32::new(0);
static DEVICE: AtomicU32 = AtomicU32::new(0);

static CUTS: AtomicU64 = AtomicU64::new(0);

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

fn xe_hpg(vendor: u32, device: u32) -> bool {
    vendor == 0x8086 && device & 0xff00 == 0x5600
}

fn units_of(value: Option<&str>, xe_hpg: bool) -> u64 {
    match value.map(str::trim) {
        Some("0") => 0,
        Some(v) => v
            .parse::<u64>()
            .map_or(DEFAULT_UNITS, |u| u.clamp(MIN_UNITS, MAX_UNITS)),
        None if xe_hpg => 0,
        None => DEFAULT_UNITS,
    }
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
}

pub(crate) fn configure(vendor: u32, device: u32) {
    VENDOR.store(vendor, Relaxed);
    DEVICE.store(device, Relaxed);
    let on = decide(asked(), vendor);
    tracing::info!(
        target: "coroq_gpu::host",
        on,
        vendor = format_args!("{vendor:#06x}"),
        device = format_args!("{device:#06x}"),
        units = units(),
        per_list = per_list(),
        ahead = ahead(),
        "Arc command memory: allocators and host lists kept; title lists cut into host lists of at most this many \
         units (0: no cut) and one allocator per host list, both off on Alchemist; this many times as many host \
         lists before the card as without a cut (COROQ_ARC_COMMANDS: auto on Intel cards, 0 off, 1 on; \
         COROQ_ARC_LIST_UNITS: units, 0 no cut; COROQ_ARC_ALLOCATOR_PER_LIST: 0 or 1; COROQ_ARC_LISTS_AHEAD: 0 as \
         without a cut)"
    );
}

fn on_alchemist() -> bool {
    xe_hpg(VENDOR.load(Relaxed), DEVICE.load(Relaxed))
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
    *UNITS.get_or_init(|| units_of(std::env::var("COROQ_ARC_LIST_UNITS").ok().as_deref(), on_alchemist()))
}

pub(crate) fn goes_on(limit: u64, so_far: u64, units: u64) -> bool {
    limit > 0 && so_far > 0 && so_far.saturating_add(units) > limit
}

pub(crate) fn per_list() -> bool {
    static PER_LIST: OnceLock<bool> = OnceLock::new();
    on() && *PER_LIST.get_or_init(|| {
        per_list_of(std::env::var("COROQ_ARC_ALLOCATOR_PER_LIST").ok().as_deref(), on_alchemist())
    })
}

pub(crate) fn ahead() -> usize {
    static ASKED: OnceLock<Option<String>> = OnceLock::new();
    ahead_of(ASKED.get_or_init(|| std::env::var("COROQ_ARC_LISTS_AHEAD").ok()).as_deref(), units())
}

pub(crate) fn keep() -> bool {
    on()
}

pub(crate) fn cut_made(units: u64) {
    let n = CUTS.fetch_add(1, Relaxed) + 1;
    if n <= 2 || n.is_power_of_two() {
        tracing::info!(target: "coroq_gpu::host", cuts = n, units, "Arc command memory: a title list goes on in another host list");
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
    use super::{AHEAD, DEFAULT_UNITS, MIN_UNITS, ahead_of, per_list_of, units_of, xe_hpg};

    #[test]
    fn alchemist_is_neither_cut_nor_given_an_allocator_a_list_and_a_set_value_wins() {
        assert!(xe_hpg(0x8086, 0x56a0));
        assert!(xe_hpg(0x8086, 0x5693));
        assert!(!xe_hpg(0x8086, 0xe20b), "Battlemage");
        assert!(!xe_hpg(0x1002, 0x5600), "not Intel");
        assert_eq!(units_of(None, true), 0, "Alchemist: no cut");
        assert_eq!(units_of(None, false), DEFAULT_UNITS, "other Intel: cut");
        assert_eq!(units_of(Some("256"), true), 256, "a set value on Alchemist");
        assert_eq!(units_of(Some(" 0 "), false), 0, "0: no cut");
        assert_eq!(units_of(Some("1"), false), MIN_UNITS, "a list for each draw at the least");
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
