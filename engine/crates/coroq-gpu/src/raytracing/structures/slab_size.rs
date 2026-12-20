// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

const REGULAR: u64 = crate::memory::heaps::FIXED_TILE_HEAP;

const SMALL: u64 = 2 << 20;

const TIGHT_BELOW: u64 = 10 << 30;

pub(super) fn regular() -> u64 {
    static BYTES: OnceLock<u64> = OnceLock::new();
    *BYTES.get_or_init(|| {
        let dedicated = crate::host::dedicated_memory();
        let bytes = regular_for(std::env::var("COROQ_RT_SMALL_SLABS").ok().as_deref(), dedicated);
        tracing::info!(
            slab_mb = bytes >> 20,
            card_mb = dedicated >> 20,
            "host ray tracing: prebuilt structures share slabs of {} MB, a structure over half a slab has a buffer of \
             its own (COROQ_RT_SMALL_SLABS: 1 always 2 MB, 0 always 4 MB; by default 2 MB on a card of less than 10 GB)",
            bytes >> 20
        );
        bytes
    })
}

fn regular_for(value: Option<&str>, dedicated: u64) -> u64 {
    let small = match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true" | "yes") => true,
        Some("0" | "off" | "false" | "no") => false,
        _ => tight(dedicated),
    };
    if small { SMALL } else { REGULAR }
}

fn tight(dedicated: u64) -> bool {
    dedicated != 0 && dedicated < TIGHT_BELOW
}

pub(super) fn tight_card() -> bool {
    static TIGHT: OnceLock<bool> = OnceLock::new();
    *TIGHT.get_or_init(|| tight(crate::host::dedicated_memory()))
}

pub(super) fn layout(size: u64, regular: u64) -> (u64, u64, bool) {
    let len = size.max(1).next_multiple_of(256);
    let own = len > regular / 2;
    (len, if own { len } else { regular }, own)
}

pub(super) fn heap_bytes(whole: u64, own: bool) -> u64 {
    if own { whole } else { REGULAR }
}

pub(super) fn segregated() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted(std::env::var("COROQ_RT_COMPACT_SEGREGATE").ok().as_deref());
        tracing::info!(
            on,
            "host ray tracing: {} (COROQ_RT_COMPACT_SEGREGATE)",
            if on {
                "compacted structures and fresh builds lie in slabs apart, a range goes to the fullest slab of its kind \
                 with room, a compacted range is not built over in place, and where prebuilt compaction runs a copy \
                 that could not compact for want of its size asks the card for its own"
            } else {
                "a range goes to the first slab with room, compacted or not"
            }
        );
        on
    })
}

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slab_follows_the_card_and_a_switch_wins() {
        let gib = 1u64 << 30;
        for (dedicated, mib) in [(0, 4), (8 * gib, 2), (10 * gib - 1, 2), (10 * gib, 4), (16 * gib, 4)] {
            assert_eq!(regular_for(None, dedicated), mib << 20);
        }
        assert_eq!(regular_for(Some(" 1 "), 16 * gib), SMALL);
        assert_eq!(regular_for(Some("off"), 8 * gib), REGULAR);
        assert_eq!(regular_for(Some("auto"), 8 * gib), SMALL);
    }

    #[test]
    fn a_range_over_half_a_slab_has_its_own() {
        for regular in [SMALL, REGULAR] {
            let half = regular / 2;
            assert_eq!(layout(1, regular), (256, regular, false));
            assert_eq!(layout(half, regular), (half, regular, false));
            assert_eq!(layout(half + 1, regular), (half + 256, half + 256, true));
            assert_eq!(layout(regular + 1, regular), (regular + 256, regular + 256, true));
            assert_eq!(heap_bytes(regular, false), REGULAR);
            assert_eq!(heap_bytes(half + 256, true), half + 256);
        }
    }

    #[test]
    fn segregation_is_on_unless_turned_off() {
        assert!(wanted(None) && wanted(Some("1")));
        for value in ["0", " off ", "FALSE", "No"] {
            assert!(!wanted(Some(value)));
        }
    }
}
