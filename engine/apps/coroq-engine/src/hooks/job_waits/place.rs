// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use coroq_hle::diag::turns::Turns;
use coroq_hle::platform::processors::apart;

use super::seat::pool_of;

const SWITCH: &str = "COROQ_JOB_PLACE";
const POOLS: [&str; 4] = ["eight", "five", "back", "sound"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    pools: u32,
    processors: usize,
}

fn place_of(asked: &str, processors_of: impl FnOnce(&str) -> usize) -> Option<Place> {
    let (who, place) = asked.trim().split_once(':')?;
    let number = |name| POOLS.iter().position(|pool| *pool == name);
    let pools = who.split('+').try_fold(0u32, |pools, name| Some(pools | 1 << number(name)?))?;
    let processors = processors_of(place);
    (processors != 0).then_some(Place { pools, processors })
}

fn place() -> Option<Place> {
    static PLACE: OnceLock<Option<Place>> = OnceLock::new();
    *PLACE.get_or_init(|| {
        let asked = std::env::var(SWITCH).unwrap_or_default();
        let place = place_of(&asked, apart::asked_for);
        let names = |pools: u32| {
            let asked = POOLS.iter().enumerate().filter(|&(number, _)| pools >> number & 1 == 1);
            asked.map(|(_, name)| *name).collect::<Vec<_>>().join(" and ")
        };
        tracing::info!(
            %asked,
            "SysDependency workers: {} ({SWITCH}=<pools>:<place>; the pools, joined by +: eight, five, the one that works \
             in the background, back, and the one that mixes the sound, sound; the place: other, the processors of the \
             other L3 domain where there are two; any, those of both; 0x..., these processors)",
            place.map_or_else(
                || "they run where the title's threads do".to_owned(),
                |Place { pools, processors }| format!("{} run on {processors:#x}", names(pools))
            )
        );
        place
    })
}

impl Place {
    fn covers(self, slot: usize) -> bool {
        pool_of(slot).is_some_and(|pool| self.pools.checked_shr(pool).is_some_and(|pools| pools & 1 == 1))
    }
}

pub(super) fn settle(slot: usize) {
    static TURNS: Turns = Turns::of(SWITCH);
    if let Some(place) = place().filter(|place| place.covers(slot)) {
        apart::settle_on(if TURNS.on() { place.processors } else { 0 });
    }
}

#[cfg(test)]
mod tests {
    use super::{Place, place_of};

    #[test]
    fn the_place_is_read_from_the_switch() {
        let of = |asked| place_of(asked, |place| if place == "other" { 0xFF00 } else { 0 });
        assert_eq!(
            ["", "five", "other", ":other", "six:other", "five+:other", "five:", "five:here"].map(of),
            [None; 8]
        );
        assert_eq!(
            [" five:other ", "eight+five:other", "sound:other", "back+five+five:other"].map(of),
            [0b10, 0b11, 0b1000, 0b110].map(|pools| Some(Place { pools, processors: 0xFF00 }))
        );
    }

    #[test]
    fn only_the_pools_asked_for_are_placed() {
        let covers = |pools: u32| {
            [0u64, 1, 2, 3, 40].map(|number| {
                let pool = [0, 0, number, 0];
                let slot = [0, pool.as_ptr() as u64, 0, 0];
                Place { pools, processors: 1 }.covers(slot.as_ptr() as usize)
            })
        };
        assert_eq!(covers(0b10), [false, true, false, false, false]);
        assert_eq!(covers(0b1011), [true, true, false, true, false]);
        assert!(!Place { pools: 0b1111, processors: 1 }.covers([0u64; 4].as_ptr() as usize));
    }
}
