// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const OF_ANOTHER_PROCESS: [u32; 5] = [u32::MAX; 5];

pub(crate) fn carries(r: &Record) -> bool {
    let [slot, low, high, position, check] = r.carried;
    let words = Carried { index: 0, slot, serial: u64::from(low) | u64::from(high) << 32, position };
    r.carried == OF_ANOTHER_PROCESS || carried_words(r, &words)[4] == check
}

pub(crate) fn as_written(r: &Record) -> bool {
    if r.carried == [0; 5] { r.generation >> KIND_SHIFT < PLACED } else { carries(r) }
}

pub(crate) fn uncarried(r: &Record) -> Record {
    Record { carried: OF_ANOTHER_PROCESS, ..*r }
}

pub(crate) fn carried_here(r: &Record) -> Record {
    let name = || {
        let named = NAMED.lock().unwrap_or_else(|e| e.into_inner());
        named.as_ref()?.by_record.get(&(u64::from(r.generation) << 32 | u64::from(r.i))).copied()
    };
    let carried = match carried_entry(r) {
        Some(_) => name().map_or([0; 5], |(i, generation)| entry_words(r, i, generation)),
        None if carried_bytes(r).is_some() => r.carried,
        None => [0; 5],
    };
    Record { carried, ..*r }
}

#[cfg(test)]
pub(crate) fn carrying_bytes(i: u32, generation: u32, at: u64, len: u32) -> Record {
    let r = Record { i, generation, carried: [0; 5] };
    Record { carried: bytes_words(&r, at, len), ..r }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_of_another_process_is_not_taken_for_one_of_this_process() {
        const PLACE: u64 = 0x7654_3210_0000;
        let [known, unknown] = [21, 22].map(|i| Record { i, generation: PLACED << KIND_SHIFT | 5, carried: [0; 5] });
        let key = |r: &Record| u64::from(r.generation) << 32 | u64::from(r.i);
        let (i, generation) = named(key(&known), PLACE).expect("a name");
        let there = |r: &Record| Record { carried: entry_words(r, i + 7, generation + 3), ..*r };
        assert_eq!(carried_entry(&there(&known)), Some((i + 7, generation + 3)));
        assert_eq!(carried_entry(&carried_here(&there(&known))), Some((i, generation)), "the name this process gave the same view");
        assert_eq!(carried_here(&there(&unknown)).carried, [0; 5]);
        places_left(&[PLACE]);
        assert_eq!(carried_here(&there(&known)).carried, [0; 5], "its name has ended");
        let slot = Carried { index: 0, slot: 9, serial: 4, position: 2 };
        assert_eq!(carried_here(&Record { carried: carried_words(&known, &slot), ..known }).carried, [0; 5]);
        let bytes = carrying_bytes(21, PLACED << KIND_SHIFT | 5, 0x12_3456_7800, 512);
        assert_eq!(carried_bytes(&carried_here(&bytes)), Some((0x12_3456_7800, 512)), "a place in the title's memory is the same everywhere");
    }

    #[test]
    fn words_written_over_by_the_title_are_told_from_those_the_layer_wrote() {
        let placed = carrying_bytes(3, PLACED << KIND_SHIFT | 1, 0x1000, 64);
        let but = |carried: [u32; 5]| Record { carried, ..placed };
        assert!(carries(&placed) && as_written(&placed));
        assert!(carries(&uncarried(&placed)) && as_written(&uncarried(&placed)));
        let [slot, .., check] = placed.carried;
        for over in [[slot, 0, 0, 0, 0], [slot, 1, 2, 3, 4], [slot, 0, 0, 0, check], [0; 5]] {
            assert!(!carries(&but(over)) && !as_written(&but(over)), "{over:x?}");
        }
        let constant = Record { i: 3, generation: 1, carried: [0; 5] };
        assert!(!carries(&constant) && as_written(&constant), "one that never carries more than its name");
        assert!(!as_written(&Record { carried: [0, 0, 0, 0, 1.0f32.to_bits()], ..constant }));
        for of_nobody in [placed, but(OF_ANOTHER_PROCESS)].map(|r| uncarried(&r)) {
            assert!(carried_entry(&of_nobody).is_none() && carried_bytes(&of_nobody).is_none() && carried(&of_nobody).is_none());
        }
    }
}
