// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::OnceLock;

use super::{config_fit, pool_sharing, rules};
use crate::memory::ballast;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_BY_ROOM";
const CARDS_OF_8_GB: Range<u64> = (6_656 << 20)..(8 << 30);
const CARDS_OF_10_GB: Range<u64> = (8 << 30)..(10 << 30);
const CARDS_OF_12_GB: Range<u64> = (10_752 << 20)..pool_sharing::UNDER;
const MIDDLE: Line = Line { from: 200.0, by_million: 50.0 };
const MB: u64 = 1 << 20;

struct Line {
    from: f64,
    by_million: f64,
}

impl Line {
    fn bytes(&self, [across, down]: [u32; 2]) -> u64 {
        let millions = f64::from(across) * f64::from(down) / 1e6;
        ((self.from + self.by_million * millions).max(0.0) as u64) << 20
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Room {
    Enough,
    Short,
}

#[derive(Clone, Copy, Debug)]
struct Case {
    room: u64,
    starts_with: u64,
    drawn: [u32; 2],
}

impl Case {
    fn with_the_middle(&self) -> u64 {
        self.starts_with.saturating_add(MIDDLE.bytes(self.drawn))
    }

    fn found(&self) -> Room {
        if self.with_the_middle() <= self.room { Room::Enough } else { Room::Short }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    ByCard,
    Never,
    WhereItIsOpen,
    Alone,
}

fn asked_by(value: Option<&str>) -> Asked {
    match value.map(str::trim) {
        Some("0") => Asked::Never,
        Some("1") => Asked::WhereItIsOpen,
        Some("alone") => Asked::Alone,
        _ => Asked::ByCard,
    }
}

fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| asked_by(std::env::var(SWITCH).ok().as_deref()))
}

fn open(budget: u64, own: u64) -> bool {
    let ten = super::rules::up_to_ten_gb(own) && CARDS_OF_10_GB.contains(&budget);
    budget <= own && (ten || [CARDS_OF_8_GB, CARDS_OF_12_GB].iter().any(|cards| cards.contains(&budget)))
}

fn alone_on(asked: Asked, budget: u64, own: u64) -> bool {
    asked == Asked::Alone || asked == Asked::ByCard && open(budget, own)
}

pub(crate) fn on() -> bool {
    asked() == Asked::WhereItIsOpen || alone()
}

pub(crate) fn alone() -> bool {
    alone_on(asked(), pool_sharing::budget_at_the_start(), ballast::own_size())
}

fn whole(bytes: u64) -> u64 {
    bytes / MB * MB
}

fn room(budget: u64) -> u64 {
    budget.saturating_sub(whole((budget / 16).max(rules::margin_floor(budget))))
}

fn looked_at(budget: u64, forced: Option<bool>) -> bool {
    (1..pool_sharing::UNDER).contains(&budget) && forced != Some(true)
}

pub(crate) fn at_the_start(rays_off: bool) -> Option<Room> {
    beside(rays_off, 1)
}

pub(crate) fn beside(rays_off: bool, generated: u32) -> Option<Room> {
    if !on() {
        return None;
    }
    let budget = whole(pool_sharing::budget_at_the_start());
    if !looked_at(budget, super::share_forced()) {
        return None;
    }
    let start = config_fit::at_the_start(budget, rays_off || crate::raytracing::structures::rays_off(), generated)?;
    let case = Case { room: room(budget), starts_with: start.bytes, drawn: start.render };
    let found = case.found();
    let ([width, height], [across, down]) = (start.output, start.render);
    tracing::info!(
        budget_mb = budget >> 20,
        room_mb = case.room >> 20,
        starts_with_mb = start.bytes >> 20,
        with_the_middle_mb = case.with_the_middle() >> 20,
        frame_generation = start.times,
        "the image in the middle: by the settings the game starts with, {width}x{height} drawn at {across}x{down}, this card has \
         {} for it ({SWITCH}=0: by the size of the card alone, 1: by both, alone: by the room on every card under 12 GB)",
        if found == Room::Enough { "room" } else { "no room" }
    );
    Some(found)
}

#[cfg(test)]
pub(super) fn on_a_card(budget: u64, starts_with: u64, drawn: [u32; 2]) -> (u64, u64, Room) {
    let case = Case { room: room(budget), starts_with, drawn };
    (case.with_the_middle(), case.room, case.found())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(budget: u64, starts_with: u64, drawn: [u32; 2]) -> Case {
        Case { room: room(budget * MB), starts_with: starts_with * MB, drawn }
    }

    #[test]
    fn left_to_the_card_it_goes_by_the_room_on_cards_of_8_10_and_12_gb_with_memory_of_their_own() {
        for value in [None, Some(""), Some("on"), Some("2")] {
            assert_eq!(asked_by(value), Asked::ByCard, "{value:?}");
        }
        assert_eq!([" 0 ", " 1 ", "alone"].map(|said| asked_by(Some(said))), [Asked::Never, Asked::WhereItIsOpen, Asked::Alone]);
        for (what, budget, own, by_card) in [
            ("no card yet", 0, 0, false),
            ("6 GB", 5_187, 5_955, false),
            ("8 GB", 7_189, 7_957, true),
            ("10 GB", 9_283, 10_053, true),
            ("12 GB with little of it left", 9_283, 12_029, false),
            ("11 GB", 10_338, 11_107, false),
            ("12 GB", 10_900, 12_029, true),
            ("16 GB", 15_209, 15_977, false),
            ("a chip that takes the PC's memory", 11_000, 421, false),
        ] {
            let alone = |asked| alone_on(asked, budget * MB, own * MB);
            let all = [Asked::ByCard, Asked::Never, Asked::WhereItIsOpen, Asked::Alone].map(alone);
            assert_eq!(all, [by_card, false, false, true], "{what}");
        }
    }

    #[test]
    fn a_large_card_an_unknown_one_and_copies_made_to_share_go_by_the_other_rules() {
        for (budget, forced, looked) in [
            (0, None, false),
            (4_520 * MB, None, true),
            (7_209 * MB, Some(false), true),
            (7_209 * MB, Some(true), false),
            (pool_sharing::UNDER - 1, None, true),
            (pool_sharing::UNDER, None, false),
        ] {
            assert_eq!(looked_at(budget, forced), looked, "{budget}, {forced:?}");
        }
    }

    #[test]
    fn the_room_follows_the_settings_and_not_the_size_of_the_card_alone() {
        use Room::{Enough, Short};
        for (what, budget, starts_with, drawn, found) in [
            ("6 GB, 1080p, DLSS Performance, Series S", 4_520, 5_970, [960, 540], Short),
            ("8 GB, 1080p, DLSS Quality, Series S", 7_209, 5_980, [1280, 720], Enough),
            ("8 GB, 1440p, DLSS Performance, Series S", 7_209, 5_999, [1280, 720], Enough),
            ("8 GB, 1440p, DLSS Quality, Series S", 7_209, 6_683, [1712, 960], Short),
            ("8 GB, 1080p, DLSS Quality, Series X", 7_209, 6_780, [1280, 720], Short),
            ("10 GB, 1080p, DLSS Quality, Series X", 9_283, 6_780, [1280, 720], Enough),
            ("10 GB, 1440p, DLSS Quality, Series X", 9_283, 7_633, [1712, 960], Enough),
            ("10 GB, 1440p at its full size, Series X", 9_283, 9_578, [2560, 1440], Short),
            ("12 GB, 1440p, DLSS Quality, Series X", 10_900, 8_053, [1712, 960], Enough),
            ("12 GB, 1440p at its full size, Series X", 10_900, 9_998, [2560, 1440], Short),
            ("12 GB, 4K, DLSS Performance, Series X", 10_900, 8_947, [1920, 1080], Enough),
            ("12 GB, 4K, DLSS Quality, Series X", 10_900, 10_482, [2560, 1440], Short),
        ] {
            let case = case(budget, starts_with, drawn);
            assert_eq!(case.found(), found, "{what}: {case:?}");
        }
    }

    #[test]
    fn at_the_last_megabyte_it_answers_as_the_launcher_does() {
        let drawn = [1280, 720];
        let beside = MIDDLE.bytes(drawn) / MB;
        for budget in 5_000..12_288 {
            let left = budget - (budget / 16).max(if budget < 7_680 { 512 } else { 256 });
            assert_eq!(room(budget * MB), left * MB, "{budget}");
            assert_eq!([left, left + 1].map(|with| case(budget, with - beside, drawn).found()), [Room::Enough, Room::Short], "{budget}");
        }
        assert_eq!([0, 1, MB - 1].map(|more| whole(8_586 * MB + more)), [8_586 * MB; 3]);
    }

    #[test]
    fn the_image_in_the_middle_takes_more_as_what_is_drawn_grows() {
        let at = |drawn| MIDDLE.bytes(drawn) / MB;
        assert_eq!([at([960, 540]), at([1280, 720]), at([1712, 960]), at([2560, 1440])], [225, 246, 282, 384]);
    }
}
