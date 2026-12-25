// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::host::vendor_profile::{self, Lever, Setting};
use crate::presentation::upscale::regeneration::{self, KeptOut};

pub(crate) const UNDER: u64 = 12 << 30;

pub(crate) fn apart_on(card: (u32, u32)) -> bool {
    vendor_profile::default_on(Lever::AliasShare, card) == Setting::Off
}

pub(crate) fn under(regeneration: bool) -> u64 {
    if regeneration { super::share_line() } else { UNDER }
}

fn shares(budget: u64, regeneration: bool) -> bool {
    budget < under(regeneration)
}

pub(crate) fn apart(rays_off: bool) -> bool {
    rays_off
}

static DECIDED_AT: AtomicU64 = AtomicU64::new(0);

pub(super) fn decide(budget: u64) -> bool {
    DECIDED_AT.store(budget, Relaxed);
    if !shares(budget, false) {
        return false;
    }
    if apart_on(crate::host::profile_card()) {
        tracing::info!(
            budget_mb = budget >> 20,
            "alias pool: no shared host copies on a card of this maker, where textures that lie over one another can \
             show wrong colours (COROQ_ALIAS_SHARE=1 or the setting alias_share still asks for them)"
        );
        return false;
    }
    let budget_mb = budget >> 20;
    if apart(crate::raytracing::structures::rays_off()) {
        tracing::info!(
            budget_mb,
            "alias pool: no shared host copies with ray tracing off (COROQ_ALIAS_SHARE=1 still asks for them)"
        );
        return false;
    }
    let share = shares(budget, regeneration::asked_on(crate::host::vendor(), crate::host::device_id()));
    if share {
        tracing::info!(
            budget_mb,
            under_mb = UNDER >> 20,
            "alias pool: its host copies share memory as the title's resources share pages (budget under the line)"
        );
    } else {
        tracing::info!(
            budget_mb,
            under_mb = UNDER >> 20,
            under_with_regeneration_mb = under(true) >> 20,
            "alias pool: no shared host copies on this card while FSR Ray Regeneration is asked for, which reads copies \
             that keep their own memory (COROQ_ALIAS_SHARE=1 or the setting alias_share still asks for them)"
        );
    }
    share
}

pub(crate) fn keeps_regeneration_out() -> Option<KeptOut> {
    super::pool_shared()?.then(|| kept_out(super::share_forced().is_some(), DECIDED_AT.load(Relaxed)))
}

fn kept_out(asked_for: bool, budget: u64) -> KeptOut {
    if asked_for || shares(budget, true) { KeptOut::SharedMemory } else { KeptOut::UntilNextStart }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;

    #[test]
    fn an_arc_keeps_its_copies_apart_and_the_other_makers_go_by_their_memory() {
        use crate::host::vendor_profile::{AMD, INTEL, NVIDIA};
        for (card, apart) in [
            ((INTEL, 0x56a0), true),
            ((INTEL, 0xe20b), true),
            ((AMD, 0x744c), false),
            ((NVIDIA, 0x2882), false),
            ((0, 0), false),
        ] {
            assert_eq!(apart_on(card), apart, "{card:x?}");
        }
    }

    #[test]
    fn a_card_of_twelve_gigabytes_shares_unless_the_player_asked_for_ray_regeneration() {
        for (budget, plain, with_regeneration) in [
            (7 * GIB, true, true),
            (10 * GIB - 1, true, true),
            (10 * GIB, true, false),
            (11 * GIB + GIB / 4, true, false),
            (12 * GIB - 1, true, false),
            (12 * GIB, false, false),
            (15 * GIB, false, false),
        ] {
            assert_eq!((shares(budget, false), shares(budget, true)), (plain, with_regeneration), "{budget}");
        }
    }

    #[test]
    fn the_line_of_the_streamed_heaps_floor_stays_at_ten_gigabytes() {
        assert_eq!(super::super::share_line(), 10 * GIB);
    }

    #[test]
    fn ray_regeneration_waits_for_the_next_start_only_where_that_start_leaves_it_the_memory() {
        assert_eq!(kept_out(false, 11 * GIB), KeptOut::UntilNextStart);
        assert_eq!(kept_out(false, 8 * GIB), KeptOut::SharedMemory);
        assert_eq!(kept_out(true, 11 * GIB), KeptOut::SharedMemory);
    }
}
