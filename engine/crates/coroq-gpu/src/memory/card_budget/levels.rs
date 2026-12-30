// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::rules;
use crate::memory::host_pools::Pool;

pub(crate) use super::rules::Level;

pub(super) static LEVELS_ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

pub(crate) fn levels_on() -> bool {
    if let Some(&on) = LEVELS_ON.get() {
        return on;
    }
    let rule =
        rules::cap_rule_of(std::env::var("COROQ_CARD_RESIDENCY_LEVELS").ok().as_deref(), rules::LEVELS_DEFAULT);
    let own = crate::host::dedicated_memory();
    if rule == rules::CapRule::ByBudget && own == 0 {
        return false;
    }
    let emulated = crate::memory::ballast::emulated();
    let card = if emulated > 0 { own.min(emulated) } else { own };
    let on = crate::memory::hybrid::residency_priority() && rules::levels_on(rule, card, super::six_gb::on());
    *LEVELS_ON.get_or_init(|| {
        tracing::info!(
            on,
            card_mb = card >> 20,
            "card memory: the residency levels {} (COROQ_CARD_RESIDENCY_LEVELS: =1 on, =0 off, unset or =auto on a card \
             of {} MB of its own or more, or a smaller one with COROQ_SIX_GB_CARD): past the card's room the system \
             moves first the cold copies, then the streamed heaps drained, the streamed textures, the buffers \
             (geometry, the fed graphics heap, the copies, binding, the heaps of placed buffers), and last the targets \
             (the texture objects, the alias pool, frame generation, the sharpening) and, with COROQ_RESIDENCY_RAYS, \
             ray tracing{}",
            if on { "on" } else { "off" },
            rules::LEVELS_FROM >> 20,
            if crate::memory::hybrid::residency_priority() { "" } else { "; off with COROQ_RESIDENCY_PRIORITY=0" }
        );
        on
    })
}

pub(super) static TIERS_ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

pub(crate) fn tiers_on() -> bool {
    if let Some(&on) = TIERS_ON.get() {
        return on;
    }
    let levels = levels_on();
    if LEVELS_ON.get().is_none() {
        return false;
    }
    let asked = rules::flag_on(std::env::var("COROQ_RESIDENCY_TIERS").ok().as_deref());
    *TIERS_ON.get_or_init(|| {
        let on = asked && levels;
        tracing::info!(
            on,
            "card memory: the residency tiers {} (COROQ_RESIDENCY_TIERS: =0 off, unset or =1 on with the \
             residency levels{}): a streamed heap whose pieces are all kept mip textures goes low, under the heaps of \
             the textures a frame samples, and back to normal at its first live piece",
            if on { "on" } else { "off" },
            if levels { "" } else { ", which are off" }
        );
        on
    })
}

pub(crate) fn rays_after_buffers() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if let Some(&on) = ON.get() {
        return on;
    }
    let levels = levels_on();
    if LEVELS_ON.get().is_none() {
        return false;
    }
    *ON.get_or_init(|| {
        let on = levels && rules::flag_on(std::env::var("COROQ_RESIDENCY_RAYS").ok().as_deref());
        tracing::info!(
            on,
            "card memory: past the card's room, the ray tracing structures leave it {} (COROQ_RESIDENCY_RAYS: =0 off, \
             unset or =1 on with the residency levels{})",
            if on {
                "last, with the targets"
            } else {
                "as readily as the copies and the geometry"
            },
            if levels { "" } else { ", which are off" }
        );
        on
    })
}

pub(crate) fn by_class() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = rules::flag_on(std::env::var("COROQ_RESIDENCY_CLASSES").ok().as_deref());
        tracing::info!(
            on,
            "card memory: {} (COROQ_RESIDENCY_CLASSES)",
            if on {
                "the streamed textures are of the system's low class, what the driver keeps of the normal one, the \
                 engine's buffers and the targets of the high one: what has left the card takes back a texture's place"
            } else {
                "the streamed textures, what the driver keeps and the engine's buffers are of the system's normal class"
            }
        );
        on
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Pool(Option<Pool>),
    StreamedLive,
    StreamedCold,
    StreamedDrained,
    ColdCopy,
}

pub(crate) fn level_of(kind: Kind, tiers: bool) -> Level {
    level_among(kind, tiers, by_class())
}

fn level_among(kind: Kind, tiers: bool, by_class: bool) -> Level {
    let [shown, kept] = if by_class { [Level::Low, Level::Lower] } else { [Level::Normal, Level::Low] };
    match kind {
        Kind::Pool(Some(Pool::Textures | Pool::AliasPool | Pool::FrameGen | Pool::Sharpen | Pool::Diagnostics)) => {
            Level::Top
        }
        Kind::Pool(Some(Pool::Streamed)) | Kind::StreamedLive => shown,
        Kind::StreamedCold if tiers => kept,
        Kind::StreamedCold => shown,
        Kind::StreamedDrained => kept,
        Kind::ColdCopy => Level::Minimum,
        Kind::Pool(
            None
            | Some(
                Pool::Copies
                | Pool::FedHeap
                | Pool::Geometry
                | Pool::RayTracing
                | Pool::Bind
                | Pool::Upload
                | Pool::ReadBack,
            ),
        ) => Level::Middle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_RESIDENCY_PRIORITY_HIGH, D3D12_RESIDENCY_PRIORITY_LOW, D3D12_RESIDENCY_PRIORITY_NORMAL,
    };

    const LOWEST: usize = 0;
    const LOW: usize = 1;
    const NORMAL: usize = 2;
    const HIGH: usize = 3;

    const ORDER: [Kind; 6] = [
        Kind::ColdCopy,
        Kind::StreamedCold,
        Kind::StreamedDrained,
        Kind::StreamedLive,
        Kind::Pool(Some(Pool::Geometry)),
        Kind::Pool(Some(Pool::AliasPool)),
    ];

    fn told(kind: Kind, by_class: bool) -> u32 {
        level_among(kind, true, by_class).among(by_class)
    }

    fn class_of(kind: Kind, by_class: bool) -> usize {
        let from = [D3D12_RESIDENCY_PRIORITY_LOW, D3D12_RESIDENCY_PRIORITY_NORMAL, D3D12_RESIDENCY_PRIORITY_HIGH];
        from.iter().filter(|from| told(kind, by_class) >= from.0 as u32).count()
    }

    #[test]
    fn a_full_card_gives_up_the_same_things_in_the_same_order_with_or_without_the_classes() {
        for by_class in [false, true] {
            assert!(ORDER.map(|kind| told(kind, by_class)).is_sorted(), "by class {by_class}");
        }
        let before = [0x2800_0000, 0x5000_0000, 0x5000_0000, 0x7800_0000, 0x8c00_0000, 0xa001_0000];
        assert_eq!(ORDER.map(|kind| told(kind, false)), before);
    }

    #[test]
    fn textures_shown_and_buffers_are_on_each_side_of_what_has_no_rank_of_its_own() {
        assert_eq!(ORDER.map(|kind| class_of(kind, true)), [LOWEST, LOWEST, LOWEST, LOW, HIGH, HIGH]);
        for pool in [None, Some(Pool::Copies), Some(Pool::FedHeap), Some(Pool::Bind), Some(Pool::RayTracing)] {
            assert_eq!(class_of(Kind::Pool(pool), true), HIGH, "{pool:?}");
        }
        let before = [Kind::StreamedLive, Kind::Pool(Some(Pool::Geometry))].map(|kind| class_of(kind, false));
        assert_eq!(before, [NORMAL; 2]);
    }

    #[test]
    fn a_heap_of_kept_textures_leaves_no_sooner_without_the_tiers() {
        for by_class in [false, true] {
            let [kept, shown] = [Kind::StreamedCold, Kind::StreamedLive].map(|kind| level_among(kind, false, by_class));
            assert_eq!(kept, shown);
        }
    }
}
