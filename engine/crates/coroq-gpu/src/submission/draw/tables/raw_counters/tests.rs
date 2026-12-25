// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;

use vendor_profile::{AMD, INTEL, NVIDIA};

use super::*;

const COUNT_IN_THEIR_FIRST_TWO_CELLS: [(&str, &[u32]); 7] = [
    ("002e93a6cc2aa355", &[12]),
    ("07c93bfb77fecebb", &[12]),
    ("0e64f14fae060d04", &[12]),
    ("4e816e1ef600ddcf", &[5]),
    ("559d9f0184e15fe3", &[5]),
    ("96ccb14ef981fd85", &[12]),
    ("dbdbf36298727135", &[12]),
];

const FIND_A_VIEW_OF_BYTES: [&str; 3] = ["1aa247ed3653b616", "d3c330847c597f3c", "ecbdc68c0c21db6f"];

fn names(text: &str) -> impl DoubleEndedIterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').filter(|name| !name.is_empty())
}

fn meaning<'a>(before: &[&'a str], name: &str) -> Option<&'a str> {
    let defined = |line: &&'a str| line.split_once(" = ").filter(|(left, _)| left.rsplit(' ').next() == Some(name));
    before.iter().rev().find_map(defined).map(|(_, right)| right)
}

fn added_to(line: &str) -> Option<&str> {
    let before = line[..line.find(".Interlocked")?].trim_start();
    let mut open = 0;
    let first = before.char_indices().rev().find(|&(_, c)| {
        open += i32::from(c == ')') - i32::from(c == '(');
        open == 0 && (c == '(' || c == ' ')
    });
    Some(&before[first.map_or(0, |(at, _)| at)..])
}

fn place(text: &str) -> Option<(&str, u32)> {
    let left = match text.split_once("u) >> 5u") {
        Some((left, _)) => left,
        None => text.split_once("rt_table_offset(")?.1.split_once("u)")?.0,
    };
    let (base, offset) = left.rsplit_once(" + ")?;
    Some((names(base).next_back()?, offset.parse().ok()?))
}

fn word_of(before: &[&str], base: &str) -> Option<u32> {
    let (row, part) = meaning(before, base)?.trim_end_matches(';').split_once('.')?;
    let row = meaning(before, row)?.strip_prefix("asuint(")?.split_once("_m0[")?.1.split_once("u]")?.0;
    Some(4 * row.parse::<u32>().ok()? + "xyzw".find(part)? as u32)
}

fn entry_of<'a>(before: &[&'a str], mut text: &'a str) -> Option<u32> {
    for _ in 0..10 {
        if let Some((base, offset)) = place(text) {
            return (word_of(before, base) == Some(TABLE_WORD)).then_some(offset / 32);
        }
        text = names(text).find_map(|name| meaning(before, name))?;
    }
    None
}

#[test]
fn every_program_that_counts_through_a_view_of_its_table_is_known() {
    let crate_folder = std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    let folder = std::path::Path::new(&crate_folder).join("../../shaders/replace");
    let mut found: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    let mut others = Vec::new();
    for file in folder.read_dir().unwrap() {
        let path = file.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        let Some(hash) = name.strip_suffix(".compute.hlsl") else { continue };
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (at, view) in lines.iter().enumerate().filter_map(|(at, line)| Some((at, added_to(line)?))) {
            match entry_of(&lines[..at], view) {
                Some(entry) => found.entry(hash.to_owned()).or_default().push(entry),
                None => others.push(hash.to_owned()),
            }
        }
    }
    found.values_mut().for_each(|entries| {
        entries.sort_unstable();
        entries.dedup();
    });
    let known = PROGRAMS.iter().chain(&COUNT_IN_THEIR_FIRST_TWO_CELLS);
    let known: BTreeMap<String, Vec<u32>> = known.map(|(hash, entries)| ((*hash).to_owned(), entries.to_vec())).collect();
    assert_eq!(found, known);
    others.sort_unstable();
    assert_eq!(others, FIND_A_VIEW_OF_BYTES);
    assert!(PROGRAMS.is_sorted());
}

#[test]
fn only_a_view_of_32_bit_integers_is_turned_into_one_of_bytes() {
    const RESOURCE: usize = 0x1000;
    let words = |format: u32, dimension: u32, stride: u32, flags: u32| [format, dimension, 3, 0, 8_194, stride, 0, 0, flags, 0];
    let object = |desc| View::Unordered(RESOURCE, 0, Some(desc));
    for format in [42, 43] {
        assert_eq!(raw(&object(words(format, 1, 0, 0))), Some(object(words(39, 1, 0, 1))));
    }
    for left in [words(41, 1, 0, 0), words(0, 1, 16, 0), words(39, 1, 0, 1), words(42, 4, 0, 0)] {
        assert_eq!(raw(&object(left)), None, "{left:?}");
    }
    assert_eq!(raw(&View::Unordered(RESOURCE, 0, None)), None);
    assert_eq!(raw(&View::Shader(RESOURCE, Some(words(42, 1, 0, 0)))), None);

    let placed = |unordered: bool, dimension: u32, desc: [u32; 10]| {
        let mut resource = [0; 14];
        resource[0] = dimension;
        let mut whole = [0; 16];
        whole[..10].copy_from_slice(&desc);
        (whole[10], whole[11]) = (0x4000, 0x30);
        View::Placed(unordered, resource, whole)
    };
    assert_eq!(raw(&placed(true, 1, words(42, 1, 0, 0))), Some(placed(true, 1, words(39, 1, 0, 1))));
    assert_eq!(raw(&placed(false, 1, words(42, 1, 0, 0))), None);
    assert_eq!(raw(&placed(true, 3, words(42, 4, 0, 0))), None);
}

#[test]
fn only_intel_cards_count_so_unless_asked() {
    let on = |vendor, value| vendor_profile::state(Lever::ArcRawCounters, value, vendor) == Some(true);
    assert!(on(INTEL, None) && !on(INTEL, Some("0")));
    assert!(!on(NVIDIA, None) && !on(AMD, None) && on(NVIDIA, Some("1")));
}
