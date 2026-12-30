// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::textures::events::registry_tests::Rng;

fn a_place(rng: &mut Rng) -> u64 {
    let index = rng.below(3_000) as u64;
    match rng.below(16) {
        0..10 => HANDLE | index,
        10 | 11 => HANDLE | (1 + rng.below(3) as u64) << 24 | index % 40,
        12 => HANDLE | 1 << 50 | index % 20,
        _ => 0x2_0000_0000 + index * 0x1_0000,
    }
}

#[test]
fn only_a_yes_puts_it_on() {
    let read = [Some("1"), Some(" on "), None, Some(""), Some("0")].map(switch_on);
    assert_eq!(read, [true, true, false, false, false]);
}

#[test]
fn places_answer_as_an_ordered_map_does() {
    [false, true].into_iter().for_each(answers_as_an_ordered_map_does);
}

fn answers_as_an_ordered_map_does(by_place: bool) {
    let mut rng = Rng(0x5EED_0B1E);
    let (mut places, mut ordered) = (ByPlace::new(by_place), BTreeMap::new());
    let mut met = [0; 4];
    for step in 0..400_000_u64 {
        let place = a_place(&mut rng);
        match rng.below(12) {
            0..4 => assert_eq!(places.insert(place, step), ordered.insert(place, step)),
            4..7 => assert_eq!(places.remove(&place), ordered.remove(&place)),
            7 => {
                places.change(place, |value: &mut u64| *value += step);
                *ordered.entry(place).or_default() += step;
            }
            8 => {
                let (one, other) = (places.get_mut(&place), ordered.get_mut(&place));
                assert_eq!(one, other);
                one.into_iter().chain(other).for_each(|value| *value ^= step);
            }
            9 if step % 16 == 0 => {
                let end = place + [1, 0x1_0000, 0x10_0000, 0x40_0000][rng.below(4)];
                let within: Vec<u64> = ordered.range(place..end).map(|(at, _)| *at).collect();
                met[usize::from(place >= HANDLE) + 2 * usize::from(within.len() > 1)] += 1;
                assert_eq!(places.within(place, end), within);
            }
            _ => {}
        }
        assert_eq!(places.get(&place), ordered.get(&place));
        assert_eq!((places.contains_key(&place), places.len()), (ordered.contains_key(&place), ordered.len()));
        if step % 20_000 == 0 {
            let mut all: Vec<(u64, u64)> = places.all().map(|(at, value)| (at, *value)).collect();
            all.sort_unstable();
            assert!(all.into_iter().eq(ordered.iter().map(|(at, value)| (*at, *value))));
            assert!(places.in_memory().range(..HANDLE).eq(ordered.range(..HANDLE)));
        }
    }
    assert!(places.strays > 0 && met.iter().all(|times| *times > 100), "{met:?}");
    assert_eq!(places.seated > 1_000, by_place, "{} seated", places.seated);
    assert_eq!(places.seated == 0, !by_place, "{} seated", places.seated);
    for place in ordered.keys() {
        assert!(places.remove(place).is_some());
    }
    assert_eq!((places.len(), places.strays, places.all().count()), (0, 0, 0));
}
