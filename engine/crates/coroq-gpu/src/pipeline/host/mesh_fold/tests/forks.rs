// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn parting(seeds: std::ops::Range<u64>) -> impl Iterator<Item = (String, Source<'static>)> {
    seeds.map(|seed| (format!("program {seed} whose threads part"), Source::Parting(seed)))
}

#[test]
fn threads_that_part_for_arithmetic_alone_still_give_the_counts() {
    let random = |levels| probe::with_levels(levels, || probe::with_waves(32, || probe::random_parting(0..300)));
    let [before, after] = [false, true].map(|levels| random(levels).unwrap_or_else(|e| panic!("{levels}: {e}")));
    let [fixed, other] = [&before, &after].map(|t| t.fixed.values().sum::<u32>());
    let nothing = after.refused.values().sum::<u32>();
    assert_eq!((before.folded, before.levelled, fixed), (300, 0, 300), "{before:#?} {after:#?}");
    assert_eq!((after.folded + nothing, after.levelled + other), (300, after.folded), "{before:#?} {after:#?}");
    assert!(after.levelled > 150 && other > 60 && nothing < 10, "{before:#?} {after:#?}");
    let seen = &after.compared;
    assert!(seen.empty > 0 && seen.fewer > 0 && seen.shown > 0 && seen.unlike > 0 && seen.stray == 0, "{after:#?}");
    assert!(5 * seen.vertices < 4 * before.compared.vertices, "{before:#?} {after:#?}");
    assert!(seen.issued[1] < before.compared.issued[1], "{before:#?} {after:#?}");
}

#[test]
fn threads_that_part_for_arithmetic_alone_draw_the_same_on_warp() {
    if card_as::sheet().is_some_and(|card| !card.offer.features.has(Feature::Mesh)) {
        return;
    }
    let _alone = crate::host::software_device_alone();
    let card = Card::new(true).expect("WARP");
    let tally = probe::with_levels(true, || card.all_alike(parting(0..60)));
    assert!(tally.drawn > 40 && tally.partial > 0 && tally.full > 0 && tally.stray == 0, "{tally:?}");
    assert!(tally.shown > 0 && tally.pixels > 0, "{tally:?}");
}

#[test]
#[ignore = "reads the programs of the folder COROQ_MESH_PROGRAMS"]
fn the_programs_of_this_machine_whose_forks_are_levelled_draw_the_same_on_warp() {
    let _alone = crate::host::software_device_alone();
    let card = Card::new(true).expect("WARP");
    let tally = probe::with_levels(true, || card.programs_of_this_machine());
    println!("waves of {}, as for {:?}: {tally:?}", card.lanes, card.make);
    assert!(4 * tally.dull <= tally.drawn, "{tally:?}");
}

#[test]
#[ignore = "reads the programs of the folder COROQ_MESH_PROGRAMS"]
fn how_each_program_of_this_machine_folds() {
    set_host_vendor(Vendor::Nvidia);
    for (name, program) in programs_of_this_machine() {
        take_said();
        let made = probe::with_waves(32, || probe::translated(&Source::Container(&program), true));
        println!("{name}\t{}\t{:?}", made.map_or_else(|e| e, |dxil| dxil.len().to_string()), take_said());
    }
}
