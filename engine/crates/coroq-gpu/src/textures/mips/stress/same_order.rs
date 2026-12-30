// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::hash::{Hash, Hasher};

use super::written_slots::{Shown, brought, made_ahead, submit, write};
use super::*;
use crate::host::order_for_test::{self, Sent};
use crate::submission::draw::title_for_test::a_process_for;

const BY_PLACE: &str = "COROQ_SLOTS_BY_PLACE";
const TEXTURES: usize = 700;
const VIEW_SLOTS: usize = 1_500;
const TURNS: usize = 10;
const NEW_EACH_TURN: usize = TEXTURES / TURNS;

fn names(shown: &[Shown]) -> HashMap<usize, usize> {
    use windows::core::Interface;
    let made = |handle| {
        with_mips_read(|m| Some(record_ref(m, handle).ok()?.shown.as_ref()?.2.clone()))?.made().map(|made| made.as_raw() as usize)
    };
    (0..).zip(shown).filter_map(|(nth, shown)| Some((made(shown.handle)?, nth))).collect()
}

fn told(turn: usize, first_slot: u64, shown: &[Shown]) -> [usize; 2] {
    let sent = order_for_test::heard();
    let names = names(shown);
    let name = |texture: usize| *names.get(&texture).expect("a texture of this test");
    let hashed = |lines: &[&String]| {
        let mut hash = std::hash::DefaultHasher::new();
        lines.hash(&mut hash);
        hash.finish()
    };
    let mut count = [0; 2];
    let lines: Vec<String> = sent
        .iter()
        .map(|sent| match *sent {
            Sent::Upload { into, subresource, size } => {
                count[0] += 1;
                format!("upload {} {subresource} {size:?}", name(into))
            }
            Sent::Copy { from, into, subresources } => {
                count[0] += 1;
                format!("copy {} {} {subresources:?}", name(from), name(into))
            }
            Sent::View { slot, texture } => {
                count[1] += 1;
                format!("view {} {:?}", (slot - first_slot) / 32, texture.map(name))
            }
        })
        .collect();
    let (mut views, copies): (Vec<&String>, Vec<&String>) = lines.iter().partition(|line| line.starts_with("view"));
    println!("ORDER turn {turn}: {} copies, {} views, {:016x}", count[0], count[1], hashed(&lines.iter().collect::<Vec<_>>()));
    views.sort_unstable();
    println!("ORDER whole {turn}: {} copies {:016x}, views {:016x}", count[0], hashed(&copies), hashed(&views));
    for line in lines.iter().step_by(97) {
        println!("ORDER   {line}");
    }
    count
}

fn a_title_that_changes_its_textures() {
    crate::host::install_warp_or_say_why();
    crate::host::host().expect("a device");
    crate::overlay::bench::a_flight_for_test();
    made_ahead(false);
    let first_slot = heap_of_views(VIEW_SLOTS);
    let slot = |place: usize| first_slot + 32 * place as u64;
    let (mut dice, mut shown, mut shows) = (Dice(0x5A3E), Vec::new(), vec![None; VIEW_SLOTS]);
    let mut all = [0; 2];
    order_for_test::listen();
    for turn in 0..TURNS {
        shown.extend((shown.len()..shown.len() + NEW_EACH_TURN).map(brought));
        for _ in 0..VIEW_SLOTS / 2 {
            let (place, of) = (dice.below(VIEW_SLOTS), dice.below(shown.len()));
            write(&shown[of], slot(place));
            shows[place] = Some(of);
        }
        for _ in 0..3 {
            submit();
            until("the card at rest", crate::host::idle);
        }
        let count = told(turn, first_slot, &shown);
        (0..2).for_each(|i| all[i] += count[i]);
        for (place, of) in shows.iter().enumerate() {
            let Some(of) = *of else { continue };
            assert!(shows_its_texture(slot(place), shown[of].handle), "turn {turn}: place {place} does not show texture {of}");
        }
    }
    assert!(all[0] >= TEXTURES && all[1] >= VIEW_SLOTS, "{all:?} copies and views");
}

fn order_with(by_place: &str, shared: &str) -> Vec<String> {
    let name = "the_same_copies_and_views_leave_in_the_same_order_however_a_slot_is_found";
    let mut test = a_process_for(module_path!(), name, true);
    let set_up = [(BY_PLACE, by_place), (SHARED, shared), (super::SLOTS, "0"), (AHEAD, "0"), (LISTS, "0")];
    let output = test.envs(set_up).output().expect("a process");
    let said = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && said.contains("1 passed"), "{by_place}: {}\n{said}\n{errors}", output.status);
    said.lines().filter_map(|line| line.split_once("ORDER ")).map(|(_, line)| line.to_owned()).collect()
}

#[test]
fn the_same_copies_and_views_leave_in_the_same_order_however_a_slot_is_found() {
    if is_the_child() {
        assert_eq!(crate::textures::events::slots_by_place(), std::env::var(BY_PLACE).is_ok_and(|on| on != "0"));
        return a_title_that_changes_its_textures();
    }
    let [ordered, by_place] = ["0", "1"].map(|by_place| order_with(by_place, "0"));
    assert_eq!(ordered.iter().filter(|line| line.starts_with("turn")).count(), TURNS);
    for (one, other) in ordered.iter().zip(&by_place) {
        assert_eq!(one, other, "in ordered maps, then by its place");
    }
    assert_eq!(ordered.len(), by_place.len());
    ordered.iter().filter(|line| line.starts_with("turn")).for_each(|line| println!("{line}"));
}

#[test]
fn the_same_copies_leave_in_the_same_order_and_the_same_views_are_made_by_several_threads() {
    let whole = |shared| -> Vec<String> {
        order_with("1", shared).into_iter().filter(|line| line.starts_with("whole")).collect()
    };
    let alone = whole("0");
    assert_eq!(alone.len(), TURNS);
    assert_eq!(alone, whole("16"), "by one thread, then by several");
}
