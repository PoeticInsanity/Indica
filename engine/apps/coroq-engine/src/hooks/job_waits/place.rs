// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use coroq_hle::diag::turns::Turns;
use coroq_hle::platform::processors::apart;

use super::seat::pool_of;

const POOLS: [&str; 4] = ["eight", "five", "back", "sound"];

struct Asked {
    switch: &'static str,
    pools: &'static str,
    values: &'static str,
    place: OnceLock<Option<Place>>,
    turns: Turns,
}

static SOUND: Asked = Asked::of(
    "COROQ_SOUND_PLACE",
    "sound:",
    "<place> for the one that mixes the sound alone, before what COROQ_JOB_PLACE says of it",
);
static JOBS: Asked = Asked::of(
    "COROQ_JOB_PLACE",
    "",
    "<pools>:<place>; the pools, joined by +: eight, five, the one that works in the background, back, and the one that \
     mixes the sound, sound; the place: other, the processors of the other L3 domain where there are two; any, those of \
     both; 0x..., these processors",
);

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

impl Asked {
    const fn of(switch: &'static str, pools: &'static str, values: &'static str) -> Asked {
        Asked { switch, pools, values, place: OnceLock::new(), turns: Turns::of(switch) }
    }

    fn place(&self) -> Option<Place> {
        *self.place.get_or_init(|| {
            let asked = std::env::var(self.switch).unwrap_or_default();
            let place = place_of(&format!("{}{}", self.pools, asked.trim()), apart::asked_for);
            let names = |pools: u32| {
                let asked = POOLS.iter().enumerate().filter(|&(number, _)| pools >> number & 1 == 1);
                asked.map(|(_, name)| *name).collect::<Vec<_>>().join(" and ")
            };
            tracing::info!(
                %asked,
                "SysDependency workers: {} ({}={})",
                place.map_or_else(
                    || "they run where the title's threads do".to_owned(),
                    |Place { pools, processors }| format!("{} run on {processors:#x}", names(pools))
                ),
                self.switch,
                self.values
            );
            place
        })
    }
}

impl Place {
    fn covers(self, slot: usize) -> bool {
        pool_of(slot).is_some_and(|pool| self.pools.checked_shr(pool).is_some_and(|pools| pools & 1 == 1))
    }
}

fn first_to_cover(places: [Option<Place>; 2], slot: usize) -> Option<(usize, usize)> {
    let mut asked = places.into_iter().enumerate();
    asked.find_map(|(at, place)| place.filter(|place| place.covers(slot)).map(|place| (at, place.processors)))
}

pub(super) fn settle(slot: usize) {
    let asked = [&SOUND, &JOBS];
    if let Some((at, processors)) = first_to_cover(asked.map(Asked::place), slot) {
        apart::settle_on(if asked[at].turns.on() { processors } else { 0 });
    }
}

#[cfg(test)]
mod tests {
    use super::{Place, first_to_cover, place_of};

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
    fn the_sound_follows_its_own_switch_before_the_other() {
        let place = |pools, processors| Some(Place { pools, processors });
        let pools = [0u32, 1, 3].map(|number| [0, 0, u64::from(number), 0]);
        let slots = pools.each_ref().map(|pool| [0, pool.as_ptr() as u64, 0, 0]);
        let met = |places| slots.each_ref().map(|slot| first_to_cover(places, slot.as_ptr() as usize));
        assert_eq!(met([None, None]), [None; 3]);
        assert_eq!(met([place(0b1000, 7), None]), [None, None, Some((0, 7))]);
        assert_eq!(met([None, place(0b1010, 5)]), [None, Some((1, 5)), Some((1, 5))]);
        assert_eq!(met([place(0b1000, 7), place(0b1010, 5)]), [None, Some((1, 5)), Some((0, 7))]);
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
