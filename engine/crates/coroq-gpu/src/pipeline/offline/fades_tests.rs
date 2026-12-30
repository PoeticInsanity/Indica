// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use super::{Plan, Role, Taken, manifest, set_role};
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

const FOLDER_VAR: &str = "COROQ_TEST_FADES_FOLDER";
const SAID_VAR: &str = "COROQ_TEST_FADES";
const UNASKED: &str = "a_new_player_prepares_more_fades_without_asking";
const DRAWN: &str = "a_new_player_prepares_only_the_recorded_fades_unless_asked";
const LISTED: &str = "a_new_player_prepares_the_fade_of_every_pipeline_the_list_knows_as_drawn";
const OFTEN: &str = "a_number_of_games_keeps_the_fades_of_what_was_met_as_often";

fn the_lists() -> [manifest::Manifest; 2] {
    let at = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifest");
    ["series-x", "series-s"].map(|console| manifest::read(&at.join(format!("pipelines-{console}.cqm"))).expect("the shipped list"))
}

fn fades_wanted(list: &manifest::Manifest, games: Option<u32>) -> BTreeSet<String> {
    let listed: Vec<_> = (0..list.records.len()).filter_map(|i| Some((list.listed_at(i)?, list.mark(i)))).collect();
    let recorded = |i: usize| listed[i].1.is_some_and(|mark| mark.quad);
    let state = |i: usize| listed[i].0.graphics();
    let targets: HashSet<String> =
        (0..listed.len()).filter(|&i| recorded(i)).filter_map(|i| Some(state(i)?.target_set())).collect();
    (0..listed.len())
        .filter(|&i| {
            let met = listed[i].1.is_some_and(|mark| mark.drawn.is_some() && games.is_some_and(|games| mark.seen >= games));
            recorded(i) || (met && state(i).is_some_and(|g| g.takes_quad_mask() && targets.contains(&g.target_set())))
        })
        .map(|i| listed[i].0.key())
        .collect()
}

fn a_new_player(name: &str, asked: &str, games: Option<u32>) {
    if !is_the_child() {
        let folder = std::env::temp_dir().join(format!("coroq-fades-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let more = [
            (FOLDER_VAR, folder.to_str().expect("a name")),
            ("COROQ_QUAD_PREWARM", asked),
            ("COROQ_PRECOMPILE_SCOPE", "essential"),
        ];
        in_a_process_with(module_path!(), name, true, &more);
        let _ = std::fs::remove_dir_all(&folder);
        return;
    }
    let folder = PathBuf::from(std::env::var_os(FOLDER_VAR).expect("a folder"));
    crate::host::install_warp();
    crate::pipeline::use_pipeline_cache(folder.join("pipelines"));
    set_role(Role::Single);
    for list in &the_lists() {
        let plan = Plan::load(Taken::Used { manifest: list, digest: "a list" }).expect("a plan");
        let of = |quad: bool| plan.jobs.iter().filter(move |job| job.quad == quad);
        let made: BTreeSet<String> = of(true).map(|job| plan.list[job.record].key()).collect();
        assert_eq!(made.len(), of(true).count());
        let wanted = fades_wanted(list, games);
        println!("{SAID_VAR} {asked:?}: {} fades beside {} pipelines", made.len(), of(false).count());
        assert_eq!(made.symmetric_difference(&wanted).count(), 0, "{} made, {} wanted", made.len(), wanted.len());
        let recorded = fades_wanted(list, None);
        assert_eq!(made.len() > recorded.len(), games.is_some());
        assert!(made.is_superset(&recorded));
        let of_a_fade = |job: &&super::Job| made.contains(&job.key);
        assert_eq!(of(false).filter(of_a_fade).count(), made.len(), "each fade beside its pipeline");
    }
}

#[test]
fn a_new_player_prepares_more_fades_without_asking() {
    a_new_player(UNASKED, "", Some(1));
}

#[test]
fn a_new_player_prepares_only_the_recorded_fades_unless_asked() {
    a_new_player(DRAWN, "drawn", None);
}

#[test]
fn a_new_player_prepares_the_fade_of_every_pipeline_the_list_knows_as_drawn() {
    a_new_player(LISTED, "listed", Some(1));
}

#[test]
fn a_number_of_games_keeps_the_fades_of_what_was_met_as_often() {
    a_new_player(OFTEN, "listed:20", Some(20));
}
