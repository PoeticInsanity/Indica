// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::title_for_test::Dice;
use super::*;

const TABLES: usize = 24;
const ENTRIES: usize = 48;

#[repr(C, align(32))]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Record([u64; 4]);

fn some_records(dice: &mut Dice) -> Vec<Record> {
    (0..TABLES * ENTRIES).map(|_| Record([0; 4].map(|_| if dice.one_in(3) { u64::from(dice.below(3)) } else { dice.roll() }))).collect()
}

fn some_entries(dice: &mut Dice) -> Vec<u32> {
    let picked: Vec<u32> = (0..ENTRIES as u32).filter(|_| dice.one_in(3)).collect();
    picked.into_iter().map(|k| k | dice.below(4) << tablefill::CLASS_SHIFT).collect()
}

fn content(records: &[Record], table: usize, entries: &[u32]) -> Vec<[u64; 4]> {
    entries.iter().map(|&e| records[table * ENTRIES + (e & tablefill::INDEX) as usize].0).collect()
}

#[test]
fn a_list_is_found_by_its_content_alone() {
    let mut dice = Dice(0x3C6E_F372_FE94_F82B);
    let mut records = some_records(&mut dice);
    let layouts: Vec<Vec<u32>> = (0..6).map(|_| some_entries(&mut dice)).collect();
    let mut lists = KeptLists::default();
    let mut told: Vec<(u64, Vec<[u64; 4]>)> = Vec::new();
    let (mut found, mut near) = (0, 0);
    for step in 0..60_000 {
        let table = dice.below(TABLES as u32) as usize;
        let at = table * ENTRIES + dice.below(ENTRIES as u32) as usize;
        match dice.below(16) {
            0..=2 => {
                let word = dice.below(4) as usize;
                records[at].0[word] ^= 1 << dice.below(64);
                near += 1;
            }
            3 => records[at].0.swap(0, 1),
            4 => records[at].0.swap(1, 3),
            5 | 6 => {
                let from = dice.below(TABLES as u32) as usize * ENTRIES;
                records.copy_within(from..from + ENTRIES, table * ENTRIES);
            }
            7 if dice.one_in(40) => {
                lists.forget();
                told.clear();
            }
            _ => {
                let layout = dice.below(layouts.len() as u32) as usize;
                let (entries, layout) = (&layouts[layout], layout as u64 + 1);
                let shown = content(&records, table, entries);
                let known = told.iter().rposition(|(l, c)| *l == layout && *c == shown);
                let address = records.as_ptr() as u64 + (table * ENTRIES * 32) as u64;
                let built = Built {
                    layout,
                    count: ENTRIES as u32,
                    entries: entries.clone(),
                    words: vec![1; ENTRIES],
                    at: vec![0; ENTRIES],
                    records: shown.clone(),
                    ..Default::default()
                };
                let key = unsafe { lists.read(address, entries, layout, ENTRIES as u32) };
                let at = lists.find(key, layout, ENTRIES as u32, entries).map(|at| at as usize);
                assert_eq!(at, known, "step {step}: another list is found");
                if at.is_none() && told.len() < 150 {
                    assert!(lists.keep(key, &built, 0), "step {step}: a list is not kept");
                }
                found += u64::from(known.is_some());
                if known.is_none() && told.len() < 150 {
                    told.push((layout, shown));
                }
            }
        }
    }
    println!("{found} lists found by their content, {near} records changed by one bit");
    assert!(found > 5_000 && near > 5_000);
}
