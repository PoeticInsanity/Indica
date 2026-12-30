// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::emit::by_hash::{Lowering, enter_lowering};
use crate::emit::exact_check::{capture, module_of};
use crate::emit::lower::{TEST_HOST_WAVE, with_first_lane_own};
use crate::emit::{take_fired, tests};

use super::*;

const BY_PIXEL: u64 = 16;
const ONE_OBJECT: u64 = 17;
const PIXELS_WITH_AN_OBJECT: usize = 63;

const ONE: &[u32] = &[0x7E02_0280];
const UPPER_AND_LOWER: &[u32] = &[0x2C02_0085];
const LEFT_AND_RIGHT: &[u32] = &[0x2C02_0082, 0x3602_0281];
const LAST_ROW: &[u32] = &[0x2C02_0083, 0x4A02_0281, 0x2C02_0283];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Rule {
    EachHalfItsOwn,
    OfTheWholeWave,
}

fn tile(objects: &[u32]) -> Vec<u32> {
    let mut words = objects.to_vec();
    words.extend([0x3404_0282, 0xE030_1000, 0x8002_0102]);
    words.extend([0x7D88_00BF, 0xBE90_046A, 0xBE8C_246A, 0xBF88_0002]);
    words.extend([0x7E0A_0501, 0x7D84_0205]);
    words.extend([0xBEFE_040C, 0xBE86_106A, 0xBE87_1010, 0xBF06_0706, 0x850E_9091, 0x7E02_020E]);
    words
}

fn made(objects: &[u32], wave: u32, rule: Rule) -> (Module, Vec<&'static str>) {
    let lanes = TEST_HOST_WAVE.replace(Some(wave));
    let entered = enter_lowering(Lowering { exact_first_lane: rule == Rule::OfTheWholeWave, ..Lowering::default() });
    take_fired();
    let make = || capture(|| tests::storing_v1(&tile(objects), 64).unwrap());
    let (host, kept) = match rule {
        Rule::EachHalfItsOwn => with_first_lane_own(make),
        Rule::OfTheWholeWave => make(),
    };
    drop(entered);
    TEST_HOST_WAVE.set(lanes);
    (module_of(kept, &host.dxil).unwrap(), take_fired())
}

fn told(m: &Module, lanes: u32, last_first: bool, seed: u64) -> Vec<u64> {
    let group = Group { threads: [64, 1, 1], lanes, last_first, seats: Seats::InOrder };
    let played = play(m, seed, group, None, STEPS);
    let of = |(thread, trace): (usize, &Trace)| {
        assert_eq!(trace.end, End::Ret, "thread {thread}");
        let answer = |e: &Event| match e {
            Event::Call { name, args } if name.contains("ufferStore") => args[4].bits(),
            _ => None,
        };
        let answers: Vec<u64> = trace.events.iter().filter_map(answer).collect();
        assert!(!answers.is_empty() && answers.windows(2).all(|two| two[0] == two[1]), "thread {thread} tells {answers:?}");
        answers[0]
    };
    played.threads.iter().take(PIXELS_WITH_AN_OBJECT).enumerate().map(of).collect()
}

#[test]
fn a_tile_of_two_objects_is_told_from_a_tile_of_one_by_the_first_lane_of_the_whole_wave() {
    let tiles = [
        ("one object", ONE, ONE_OBJECT),
        ("upper and lower", UPPER_AND_LOWER, BY_PIXEL),
        ("left and right", LEFT_AND_RIGHT, BY_PIXEL),
        ("last row", LAST_ROW, BY_PIXEL),
    ];
    for (name, objects, right) in tiles {
        let (console, _) = made(objects, 64, Rule::OfTheWholeWave);
        let (host, met) = made(objects, 32, Rule::OfTheWholeWave);
        assert!(!met.contains(&"TILES-FIRST-OWN"), "{name}: {met:?}");
        let (own, fired) = made(objects, 32, Rule::EachHalfItsOwn);
        assert!(fired.contains(&"TILES-FIRST-OWN"), "{name}: {fired:?}");
        let alone = if objects == UPPER_AND_LOWER { ONE_OBJECT } else { right };
        for (seed, last_first) in (0..4).flat_map(|seed| [(seed, false), (seed, true)]) {
            assert_eq!(told(&console, 64, false, seed), [right; PIXELS_WITH_AN_OBJECT], "{name}, a wave of 64");
            assert_eq!(told(&host, 32, last_first, seed), [right; PIXELS_WITH_AN_OBJECT], "{name}, two halves");
            assert_eq!(told(&own, 32, last_first, seed), [alone; PIXELS_WITH_AN_OBJECT], "{name}, each half its own first lane");
        }
    }
}
