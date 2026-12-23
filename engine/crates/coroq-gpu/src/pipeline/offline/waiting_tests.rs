// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;
use std::sync::OnceLock;

use coroq_base::store::CONTAINERS_TAG;

use super::{Built, Essential, Job, Plan, holding, sources};
use crate::pipeline::{containers, created};

const COUNT: &str = include_str!("../../../../../../launcher/src/launcher/testdata/case-prep-count.txt");
const RUN: &str = include_str!("../../../../../../launcher/src/launcher/testdata/case-prep-run.txt");

fn listed(shader: &[u8]) -> created::Listed {
    let hash = u64::from_str_radix(&containers::short_hash(blake3::hash(shader)), 16).unwrap();
    let mut body = vec![1, 5];
    body.extend(hash.to_le_bytes());
    body.push(0);
    created::listed(&body).unwrap()
}

fn plan(saved: usize, unsaved: usize, own: usize, made: usize) -> Plan {
    let shaders: Vec<Vec<u8>> = (0..saved + unsaved).map(|n| format!("shader {n}").into_bytes()).collect();
    let mut bytes = CONTAINERS_TAG.to_vec();
    for shader in &shaders[..saved] {
        bytes.extend((shader.len() as u32).to_le_bytes());
        bytes.extend(shader);
    }
    let list: Vec<_> = shaders.iter().map(|shader| listed(shader)).collect();
    let jobs: Vec<_> =
        list.iter().enumerate().map(|(record, item)| Job { record, key: item.key(), quad: false, cost: 0 }).collect();
    Plan {
        essential: Some(Essential { total: made + jobs.len(), made }),
        list,
        jobs,
        waiting: Vec::new(),
        stamp: None,
        own,
        manifest: None,
        containers: OnceLock::from(containers::index_containers(&bytes, true)),
        source: PathBuf::new(),
        without: None,
    }
}

#[test]
fn the_pipelines_of_the_programs_left_out_are_found_by_their_program() {
    let list = [&b"walk"[..], b"kept", b"shades what a ray hit"].map(listed);
    let [walk, kept, shades] = [0, 1, 2].map(|i: usize| list[i].shaders[0].1.clone());
    assert_eq!(holding(&list, |hash| hash == walk || hash == shades), [0, 2].into());
    assert_eq!(holding(&list, |hash| hash == kept), [1].into());
    assert!(holding(&list, |_| false).is_empty() && holding(&[], |_| true).is_empty());
}

#[test]
fn a_preparation_made_without_some_programs_only_counts_where_they_are_left_out() {
    let mark = |set| sources::completion(&sources::without("host", set), "stamp", sources::Token::Used("digest"));
    let counts = |saved: &str, set| {
        [None, set].into_iter().any(|set| sources::completes(saved, &sources::without("host", set), "stamp", Some("digest")))
    };
    let (whole, partial) = (mark(None), mark(Some(7)));
    assert_eq!(whole, sources::completion("host", "stamp", sources::Token::Used("digest")));
    assert!(counts(&whole, None) && counts(&whole, Some(7)));
    assert!(counts(&partial, Some(7)));
    assert!(!counts(&partial, None) && !counts(&partial, Some(8)));
}

fn numbers(line: &str) -> Vec<usize> {
    line.split_ascii_whitespace().filter_map(|word| word.parse().ok()).collect()
}

#[test]
fn a_count_and_a_run_ask_for_the_same_pipelines() {
    let mut plan = plan(10, 54, 64, 9_445);
    assert_eq!((plan.outstanding(), plan.buildable()), (64, 10));
    let missing = plan.own_without_containers();
    let waiting = plan.set_waiting_apart();
    let left = plan.outstanding();
    assert_eq!((left, plan.buildable(), waiting), (10, 10, 54));
    assert_eq!((missing, plan.own_without_containers()), (54, 54));
    assert_eq!(plan.set_waiting_apart(), 54);
    let total = plan.essential().unwrap().total;
    let count: Vec<_> = COUNT.lines().map(numbers).collect();
    assert_eq!(count[..3], [vec![left], vec![left, total], vec![waiting]]);
    let run: Vec<_> = RUN.lines().map(numbers).collect();
    assert_eq!(run[..3], [vec![left, total], vec![0, left, 0], vec![left, left, 0]]);
}

#[test]
fn a_run_still_says_how_many_wait_for_the_game() {
    let mut built = Built::new(10, 8);
    built.done = 10;
    built.seconds = 2.5;
    built.wait(54);
    assert_eq!(built.waiting_for_containers(), 54);
    let said = RUN.lines().last().unwrap().trim_end();
    assert_eq!(format!("precompile: summary: {built}"), said);
}

#[test]
fn nothing_saved_leaves_nothing_to_make() {
    let mut plan = plan(0, 3, 2, 0);
    assert_eq!(plan.set_waiting_apart(), 3);
    assert_eq!((plan.outstanding(), plan.buildable(), plan.own_without_containers()), (0, 0, 2));
}
