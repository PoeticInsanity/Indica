// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;

use super::super::format::{BuildId, Console, Manifest, Mark};
use super::super::read;
use super::*;

const CASCADES: [(f32, f32); 4] = [(0.003, 1.8125), (0.00225, 2.084375), (0.003, 2.265625), (0.003 * 1.25, 2.265625)];
const PIXEL: u8 = 1;

fn bias(cascade: usize, width: u16) -> Bias {
    let (clamp, slope) = CASCADES[cascade];
    at_width([clamp.to_bits(), slope.to_bits()], width)
}

fn form(program: u64, cull: u32, bias: Bias) -> Normalized {
    let rasterizer = vec![3, cull, 1, 0, bias[0], bias[1], 0, 0, 0, 0, 0];
    let state = vec![Sub::Fields(16, vec![55]), Sub::Fields(RASTERIZER, rasterizer), Sub::Fields(14, vec![3])];
    Normalized { shaders: vec![(MESH, program)], state: Some(state) }
}

fn one_sided(program: u64) -> Vec<Normalized> {
    let widths = |cascade| WIDTHS.map(|width| form(program, ONE_SIDED, bias(cascade, width)));
    (0..CASCADES.len()).flat_map(widths).collect()
}

fn listing(records: &[Normalized]) -> Builder {
    let mut builder = Builder::new(Console::SeriesX, BuildId::default());
    for n in records {
        assert!(builder.push(n, Batch::Unknown));
    }
    builder
}

fn added(records: &[Normalized]) -> Vec<Normalized> {
    let mut builder = listing(records);
    let many = complete(&mut builder, 0);
    let after = builder.records();
    assert_eq!((&after[..records.len()], after.len()), (records, records.len() + many));
    assert_eq!(complete(&mut builder, many), 0, "nothing is left to add");
    after[records.len()..].to_vec()
}

#[test]
fn a_shadow_met_two_sided_at_one_width_is_added_at_the_others() {
    let met = [(0, 1024), (0, 2048), (1, 1280)];
    let mut records = one_sided(5);
    records.extend(met.map(|(cascade, width)| form(5, TWO_SIDED, bias(cascade, width))));
    records.extend(one_sided(6));
    let mut wanted: Vec<_> = [0, 1]
        .into_iter()
        .flat_map(|cascade| WIDTHS.map(|width| (cascade, width)))
        .filter(|at| !met.contains(at))
        .map(|(cascade, width)| (bias(cascade, width), form(5, TWO_SIDED, bias(cascade, width))))
        .collect();
    wanted.sort_by_key(|(bias, _)| *bias);
    assert_eq!(added(&records), wanted.into_iter().map(|(_, n)| n).collect::<Vec<_>>());
}

#[test]
fn an_added_form_comes_last_among_the_drawn_and_is_seen_by_no_run() {
    let mut records = one_sided(5);
    records.push(form(5, TWO_SIDED, bias(2, 4096)));
    let mut builder = listing(&records);
    let first = records.len();
    *builder.mark(3) = Mark { record: 3, drawn: Some(0), seen: 9, ..Mark::default() };
    assert_eq!(complete(&mut builder, 1), 4);
    let list = builder.finish();
    assert_eq!(list.mark(3).map(|m| (m.drawn, m.seen)), Some((Some(0), 9)));
    let ranks: Vec<_> = (first..first + 4).map(|i| list.mark(i).map(|m| (m.drawn, m.seen))).collect();
    assert_eq!(ranks, [1, 2, 3, 4].map(|rank| Some((Some(rank), 0))));
    assert_eq!(list.marks.len(), 5);
}

#[test]
fn nothing_is_added_where_the_list_does_not_show_the_rule() {
    let two = form(5, TWO_SIDED, bias(0, 1024));
    let with = |change: &dyn Fn(&mut Vec<Normalized>)| {
        let mut records = one_sided(5);
        records.push(two.clone());
        change(&mut records);
        added(&records).len()
    };
    let changed = |at: usize, value: u32| {
        let mut n = two.clone();
        for sub in n.state.iter_mut().flatten() {
            if let Sub::Fields(RASTERIZER, values) = sub {
                values[at] = value;
            }
        }
        n
    };
    assert_eq!(with(&|_| {}), 4);
    assert_eq!(with(&|records| drop(records.pop())), 0, "never met two-sided");
    assert_eq!(with(&|records| drop(records.remove(3))), 0, "the one-sided form of a width is not listed");
    assert_eq!(with(&|records| *records.last_mut().unwrap() = changed(2, 0)), 0, "not the one-sided form's own state");
    assert_eq!(with(&|records| *records.last_mut().unwrap() = changed(CLAMP, 7)), 0, "a bias no one-sided form has");
    assert_eq!(with(&|records| *records.last_mut().unwrap() = changed(CULL, 2)), 0, "the front faces left out");
    assert_eq!(with(&|records| *records.last_mut().unwrap() = changed(SLOPE, 0)), 0, "no shadow bias");
    let pixels = |records: &mut Vec<Normalized>| records.iter_mut().for_each(|n| n.shaders.push((PIXEL, 9)));
    assert_eq!(with(&pixels), 0, "with a pixel program the title makes them all as it loads");
}

fn rebuilt(list: &Manifest, keep: impl Fn(usize) -> bool) -> Builder {
    let mut builder = Builder::new(list.console, list.build);
    builder.take_keys(list);
    for i in (0..list.records.len()).filter(|&i| keep(i)) {
        let (at, _) = builder.push_at(&list.normalized(i), list.records[i].batch());
        if let Some(mark) = list.mark(i) {
            *builder.mark(at) = Mark { record: at as u32, ..mark.clone() };
        }
    }
    builder
}

#[test]
fn the_shipped_lists_hold_these_shadows_at_every_width() {
    let folder = std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| env!("CARGO_MANIFEST_DIR").into(), PathBuf::from);
    for (console, unseen) in [(Console::SeriesX, 63), (Console::SeriesS, 77)] {
        let list = read(&folder.join(format!("../../manifest/pipelines-{}.cqm", console.name()))).unwrap();
        let ruled = |i: usize| list.mark(i).is_some_and(|mark| mark.drawn.is_some() && mark.seen == 0);
        let mut programs: BTreeMap<u64, usize> = BTreeMap::new();
        for i in 0..list.records.len() {
            let n = list.normalized(i);
            let two = n.shaders[0].0 == MESH && n.shaders.len() == 1
                && rasterizer(&n).is_some_and(|values| values[CULL] == TWO_SIDED && values[SLOPE] != 0);
            if two {
                *programs.entry(n.shaders[0].1).or_default() += 1;
            }
            assert!(two || !ruled(i), "record {i}");
        }
        assert_eq!(programs.into_values().collect::<Vec<_>>(), [3 * WIDTHS.len(); 7], "{}", console.name());
        let drawn = list.marks.iter().filter(|mark| mark.drawn.is_some()).count();
        assert_eq!(complete(&mut rebuilt(&list, |_| true), drawn), 0);
        let mut met = rebuilt(&list, |i| !ruled(i));
        assert_eq!(complete(&mut met, drawn - unseen), unseen, "{}", console.name());
        assert!(met.finish() == list, "{}: not the list the rule gives", console.name());
    }
}
