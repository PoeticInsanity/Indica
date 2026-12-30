// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use crate::host::vendor_profile::{self, Lever, Setting};
use crate::presentation::upscale::regeneration::{self, KeptOut};

pub(crate) const UNDER: u64 = 12 << 30;
const NEED_UNDER: u64 = 17 << 30;
const GROWS_BY: u64 = 2_560 << 20;
const BY_NEED: &str = "COROQ_ALIAS_SHARE_BY_NEED";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ByNeed {
    Never,
    AfterTheMiddle,
    First,
}

fn by_need_of(value: Option<&str>) -> ByNeed {
    match value.map(str::trim) {
        Some("1") => ByNeed::AfterTheMiddle,
        Some("first") => ByNeed::First,
        _ => ByNeed::Never,
    }
}

fn by_need() -> ByNeed {
    static ASKED: OnceLock<ByNeed> = OnceLock::new();
    *ASKED.get_or_init(|| by_need_of(std::env::var(BY_NEED).ok().as_deref()))
}

pub(crate) fn goes_by_need() -> bool {
    by_need() != ByNeed::Never
}

fn room(budget: u64, on_the_card: Option<(u64, u64)>) -> u64 {
    let beside = on_the_card.map_or(budget, |(total, others)| total.saturating_sub(others));
    let least = budget.min(beside);
    least - least / 16
}

fn fills(budget: u64, room: u64, starts_with: u64) -> bool {
    (UNDER..NEED_UNDER).contains(&budget) && starts_with.saturating_add(GROWS_BY) > room
}

fn needs(budget: u64) -> bool {
    static NEEDS: OnceLock<bool> = OnceLock::new();
    if !(UNDER..NEED_UNDER).contains(&budget) {
        return false;
    }
    if let Some(&needs) = NEEDS.get() {
        return needs;
    }
    let rays_off = crate::raytracing::structures::rays_off();
    let Some(start) = super::config_fit::at_the_start(budget, rays_off, 1) else { return false };
    let ours = super::figures().map_or(0, |figures| figures.used);
    let on_the_card = super::physical::beside(ours);
    *NEEDS.get_or_init(|| {
        let room = room(budget, on_the_card);
        let needs = fills(budget, room, start.bytes);
        let ([width, height], [across, down]) = (start.output, start.render);
        tracing::info!(
            budget_mb = budget >> 20,
            others_mb = on_the_card.map(|(_, others)| others >> 20),
            room_mb = room >> 20,
            starts_with_mb = start.bytes >> 20,
            grows_by_mb = GROWS_BY >> 20,
            "alias pool: by the settings the game starts with, {width}x{height} drawn at {across}x{down}, this card {} \
             ({BY_NEED}=1: its host copies share memory where it would be full, unless the image in the middle is asked for; \
             first: before that image; off by default)",
            if needs { "would be full" } else { "keeps room" }
        );
        needs
    })
}

fn need_shares(budget: u64, first: bool) -> bool {
    let wanted = if first { by_need() == ByNeed::First } else { by_need() != ByNeed::Never };
    wanted
        && !apart_on(vendor_profile::card())
        && !regeneration::asked_on(crate::host::vendor(), crate::host::device_id())
        && needs(budget)
}

pub(crate) fn apart_on(card: (u32, u32)) -> bool {
    vendor_profile::default_on(Lever::AliasShare, card) == Setting::Off
}

pub(crate) fn under(regeneration: bool) -> u64 {
    if regeneration { super::share_line() } else { UNDER }
}

fn small(budget: u64, regeneration: bool) -> bool {
    budget < under(regeneration)
}

pub(crate) fn apart(rays_off: bool) -> bool {
    rays_off
}

pub(crate) fn budget_at_the_start() -> u64 {
    super::answered_figures().map_or(0, |figures| figures.budget)
}

pub(crate) fn will_share(rays_off: bool) -> bool {
    super::share_forced().unwrap_or_else(|| {
        let budget = budget_at_the_start();
        !rays_off && !crate::raytracing::structures::rays_off() && !small(budget, false) && need_shares(budget, true)
    })
}

pub(crate) fn will_hold_back(rays_off: bool) -> bool {
    super::share_forced().is_none()
        && !rays_off
        && !crate::raytracing::structures::rays_off()
        && would_hold_back(budget_at_the_start(), vendor_profile::card())
}

pub(crate) fn full_with_rays(rays_off: bool) -> bool {
    let card = vendor_profile::card();
    !rays_off && would_be_full(budget_at_the_start(), card) && !crate::raytracing::structures::rays_off()
}

fn would_be_full(budget: u64, card: (u32, u32)) -> bool {
    budget != 0 && small(budget, false) && apart_on(card)
}

fn would_hold_back(budget: u64, card: (u32, u32)) -> bool {
    budget != 0 && small(budget, false) && !apart_on(card)
}

static DECIDED_AT: AtomicU64 = AtomicU64::new(0);
static HELD_BACK: AtomicBool = AtomicBool::new(false);
static REGENERATION_OUT: AtomicBool = AtomicBool::new(false);

pub(crate) fn held_back() -> bool {
    HELD_BACK.load(Relaxed)
}

#[cfg(test)]
pub(crate) fn hold_back_for_test(back: bool) -> bool {
    HELD_BACK.swap(back, Relaxed)
}

pub(super) fn decide(budget: u64) -> bool {
    DECIDED_AT.store(budget, Relaxed);
    if !small(budget, false) {
        let rays = !apart(crate::raytracing::structures::rays_off());
        let together = || by_need() == ByNeed::First || crate::host::middle::goes_with_shared_memory();
        let share = rays && need_shares(budget, false) && (together() || !crate::host::middle::asked());
        if share {
            tracing::info!(
                budget_mb = budget >> 20,
                "alias pool: its host copies share memory as the title's resources share pages, this card would be full \
                 without ({BY_NEED})"
            );
        }
        return share;
    }
    let not_played = !apart_on(crate::host::profile_card())
        && !apart(crate::raytracing::structures::rays_off())
        && small(budget, regeneration::asked_on(crate::host::vendor(), crate::host::device_id()));
    let held_back = not_played && !crate::presentation::middle_image::goes_by_room_alone();
    HELD_BACK.store(held_back, Relaxed);
    REGENERATION_OUT.store(not_played, Relaxed);
    tracing::info!(
        budget_mb = budget >> 20,
        "alias pool: each host copy has memory of its own (COROQ_ALIAS_SHARE=1 or the setting alias_share on: they share it \
         as the title's resources share pages){}",
        match (not_played, held_back) {
            (true, true) => {
                "; with ray tracing on this card, the image in the middle and FSR Ray Regeneration stay out as before: neither has \
                 been played there"
            }
            (true, false) => "; with ray tracing on this card, FSR Ray Regeneration stays out as before: it has not been played there",
            _ => "",
        }
    );
    false
}

pub(crate) fn regeneration_stays_out() -> bool {
    super::share_pool() || REGENERATION_OUT.load(Relaxed)
}

pub(crate) fn keeps_regeneration_out() -> Option<KeptOut> {
    let kept = super::pool_shared()? || REGENERATION_OUT.load(Relaxed);
    kept.then(|| kept_out(super::share_forced().is_some(), DECIDED_AT.load(Relaxed)))
}

fn kept_out(asked_for: bool, budget: u64) -> KeptOut {
    match (asked_for, small(budget, true)) {
        (true, _) => KeptOut::SharedMemory,
        (false, true) => KeptOut::SmallCard,
        (false, false) => KeptOut::UntilNextStart,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;

    #[test]
    fn an_arc_never_shares_and_the_other_makers_may_when_asked() {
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
    fn a_card_of_twelve_gigabytes_is_small_unless_the_player_asked_for_ray_regeneration() {
        for (budget, plain, with_regeneration) in [
            (7 * GIB, true, true),
            (10 * GIB - 1, true, true),
            (10 * GIB, true, false),
            (11 * GIB + GIB / 4, true, false),
            (12 * GIB - 1, true, false),
            (12 * GIB, false, false),
            (15 * GIB, false, false),
        ] {
            assert_eq!((small(budget, false), small(budget, true)), (plain, with_regeneration), "{budget}");
        }
    }

    #[test]
    fn the_need_is_asked_for_by_name_only() {
        for value in [None, Some(""), Some("0"), Some("on"), Some("true")] {
            assert_eq!(by_need_of(value), ByNeed::Never, "{value:?}");
        }
        assert_eq!(by_need_of(Some(" 1 ")), ByNeed::AfterTheMiddle);
        assert_eq!(by_need_of(Some("first")), ByNeed::First);
    }

    #[test]
    fn a_large_card_shares_only_when_what_the_game_will_hold_does_not_fit() {
        const MB: u64 = 1 << 20;
        for (what, budget, others, starts_with, full) in [
            ("4K, DLSS Quality, few other programs", 15_209, 1_500, 11_069, false),
            ("4K, DLSS Quality, held at 12,400 MB", 12_400, 3_135, 11_069, true),
            ("4K, DLSS Quality, other programs at 3.5 GB", 14_424, 3_500, 11_069, true),
            ("2K, the console's scale", 15_209, 2_341, 8_141, false),
            ("2K, DLAA, other programs at 3.5 GB", 14_424, 3_500, 10_578, true),
            ("4K at its full size", 15_209, 2_341, 15_400, true),
            ("a card of 11 GB, too small to be looked at", 11_264, 600, 11_069, false),
            ("a card of 24 GB", 23_000, 1_500, 21_400, false),
        ] {
            let room = room(budget * MB, Some((16_303.max(budget + 1_000) * MB, others * MB)));
            assert_eq!(fills(budget * MB, room, starts_with * MB), full, "{what}: {} MB of room", room / MB);
        }
    }

    #[test]
    fn a_card_whose_other_programs_nobody_tells_goes_by_its_budget() {
        assert_eq!(room(16 * GIB, None), 15 * GIB);
        assert_eq!(room(16 * GIB, Some((16 * GIB, 4 * GIB))), 12 * GIB / 16 * 15);
        assert_eq!(room(8 * GIB, Some((16 * GIB, 20 * GIB))), 0);
    }

    #[test]
    fn what_a_start_will_keep_out_is_told_before_it_is_decided() {
        use crate::host::vendor_profile::{INTEL, NVIDIA};
        let (geforce, arc) = ((NVIDIA, 0x2882), (INTEL, 0x56a0));
        for (budget, card, held_back) in [
            (11 * GIB, geforce, true),
            (12 * GIB - 1, geforce, true),
            (12 * GIB, geforce, false),
            (15 * GIB, geforce, false),
            (7 * GIB, arc, false),
            (0, geforce, false),
        ] {
            assert_eq!(would_hold_back(budget, card), held_back, "{budget}, {card:x?}");
        }
        for (budget, card, full) in [(11 * GIB, arc, true), (12 * GIB, arc, false), (0, arc, false), (11 * GIB, geforce, false)] {
            assert_eq!(would_be_full(budget, card), full, "{budget}, {card:x?}: its copies stay apart");
        }
    }

    #[test]
    fn the_line_of_the_streamed_heaps_floor_stays_at_ten_gigabytes() {
        assert_eq!(super::super::share_line(), 10 * GIB);
    }

    #[test]
    fn ray_regeneration_waits_for_the_next_start_only_where_that_start_leaves_it_the_memory() {
        assert_eq!(kept_out(false, 11 * GIB), KeptOut::UntilNextStart);
        assert_eq!(kept_out(false, 8 * GIB), KeptOut::SmallCard);
        assert_eq!(kept_out(true, 11 * GIB), KeptOut::SharedMemory);
    }
}
