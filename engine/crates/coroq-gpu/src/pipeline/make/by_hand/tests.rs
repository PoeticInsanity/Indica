// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::File;
use std::path::PathBuf;

use coroq_shader::emit::{EVERY_ENTRY, HostShader, SLOT_SHIFTS, SLOT_STRIDES, SLOT_TABLES, StaticSampler, UserData};
use coroq_shader::{Container, HwStage, RootType};
use windows::Win32::Foundation::E_FAIL;

use super::super::super::containers::short_hash;
use super::super::super::host::Refusal;
use super::super::super::replacement_retry::retry;
use super::super::super::{guard, shader_replace};
use super::super::cards::{self, as_translated, next_container, program as title, translate_for_the_card_asked_for, why};
use super::*;
use crate::host::card_as::tests::{self as simulated, missing, of_each_card, that_are};
use crate::host::card_as::sheet;
use crate::host::vendor_profile::{AMD, INTEL};
use crate::presentation::upscale::rr::hit::RESOLVE;
use crate::raytracing::reflections::full_at_every_tier;
use crate::submission::descriptor::host::{title_end, view_heap_size};
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

const PLAIN: StaticSampler = StaticSampler {
    filter: 0,
    address: [3; 3],
    mip_lod_bias: 0.0,
    max_anisotropy: 1,
    comparison: 1,
    border: 0,
    min_lod: 0.0,
    max_lod: 1000.0,
};

fn lists_form() -> HostShader {
    let table = |slot: u8| UserData { index: slot.into(), slot, root: RootType::Table, dword: 0 };
    HostShader {
        stage: HwStage::Cs,
        dxil: Vec::new(),
        user_data: vec![table(0), table(1)],
        samplers: Vec::new(),
        static_samplers: vec![PLAIN; 5],
        root_cbvs: Vec::new(),
        root_srvs: vec![SLOT_TABLES, SLOT_SHIFTS],
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
        half_views: vec![(0, 3)],
        half_accesses: 5,
        lds_meetings: [1; 2],
        constant_reads: Vec::new(),
        slot_views: vec![(1, 7)],
        direct_cbvs: Vec::new(),
        promoted_cbvs: Vec::new(),
        promoted_srvs: Vec::new(),
        promoted_table_srvs: Vec::new(),
        promoted_bundle: 0,
        promoted_samplers: Vec::new(),
        promoted_table_uavs: Vec::new(),
        raw_uav_shift_base: 0,
        packed_shifts: false,
    }
}

fn picks_buffers_by_number(program: &Program) -> bool {
    program.lists[1].contains("heap ")
}

fn lists_form_of(program: &Program) -> HostShader {
    let mut host = lists_form();
    if picks_buffers_by_number(program) {
        host.root_srvs.push(SLOT_STRIDES);
    }
    host
}

fn bound(program: &Program) -> HostShader {
    let mut host = lists_form_of(program);
    Lists::read(program.lists).expect("its lists").bind(&mut host).expect("its bindings");
    host.dxil = program.code.to_vec();
    host
}

fn of_the_title(program: &Program) -> Arc<Shader> {
    let translated = OnceLock::from(Some(as_translated(bound(program))));
    Arc::new(title(program.hash.to_owned(), "compute", b"no console program", translated))
}

fn in_the_place_of(title: &Program, program: &Program) -> [Arc<Shader>; 1] {
    [Arc::new(written(&of_the_title(title), program, as_translated(lists_form_of(program))).expect("ours"))]
}

fn ours(program: &Program) -> [Arc<Shader>; 1] {
    in_the_place_of(program, program)
}

fn named(hash: &str) -> &'static Program {
    PROGRAMS.iter().find(|program| program.hash == hash).expect("a program of ours")
}

fn runs_ours(vendor: u32, card: &str) -> bool {
    vendor == NVIDIA && !card.starts_with("gtx10")
}

#[test]
fn ours_run_on_the_geforce_cards_with_mesh_shaders_unless_told_otherwise() {
    let asked = [None, Some("0"), Some(" 0 "), Some("1")];
    for ((vendor, mesh_shaders, lost), runs) in [
        ((NVIDIA, true, false), [true, false, false, true]),
        ((NVIDIA, true, true), [false, false, false, true]),
        ((NVIDIA, false, false), [false, false, false, true]),
        ((AMD, true, false), [false, false, false, true]),
        ((INTEL, true, false), [false, false, false, true]),
    ] {
        assert_eq!(
            asked.map(|value| chosen(value, vendor, mesh_shaders, lost)),
            runs,
            "{vendor:04x}, mesh shaders {mesh_shaders}, a card lost before {lost}"
        );
    }
}

#[test]
fn a_list_reads_whole_or_not_at_all() {
    let lists = Lists::read(["128 1 18\n", "shift 7\n128 0 28 2028\n", "0 0 35 raw\n\n8 0 89 tex1d\n9 0 56 tex2du\n", "0 1 14 tex2d\n"]);
    let mut host = lists_form();
    lists.expect("lists").bind(&mut host).expect("bindings");
    assert_eq!(host.promoted_cbvs, [(128, 1, 18)]);
    assert_eq!(host.promoted_srvs, [(128, 0, 28, 2028)]);
    assert_eq!(host.promoted_table_srvs, [(0, 0, 35, 11), (8, 0, 89, 1), (9, 0, 56, 0x82)]);
    assert_eq!(host.promoted_table_uavs, [(0, 1, 14, 2)]);
    for wrong in [
        ["128 1", "", "", ""],
        ["", "128 0 28", "", ""],
        ["", "", "0 0 35 cloud", ""],
        ["", "", "", "0 1 14 raw 3"],
        ["300 1 18", "", "", ""],
        ["", "heap up", "", ""],
        ["", "heap", "", ""],
    ] {
        assert!(Lists::read(wrong).is_none(), "{wrong:?}");
    }
}

#[test]
fn a_program_takes_the_words_the_title_leaves_and_no_list_of_its_tables() {
    for program in &PROGRAMS {
        let host = bound(program);
        assert!(Container::parse(&host.dxil).is_ok(), "{}", program.hash);
        assert!(!host.root_srvs.contains(&SLOT_TABLES), "{}", program.hash);
        assert!(host.root_dwords() + 4 <= 64, "{}: {} words", program.hash, host.root_dwords());
        assert_eq!(host.slot_views, [(0, EVERY_ENTRY), (1, EVERY_ENTRY)]);
        assert_eq!((host.half_views.len(), host.half_accesses, host.lds_meetings), (0, 0, [0; 2]));
        let mut again = host;
        let lists = Lists::read(program.lists).expect("its lists");
        assert!(lists.bind(&mut again).is_err(), "{}: bound twice", program.hash);
        let mut taken = lists_form();
        taken.user_data.extend((2..32).map(|index| UserData { index, slot: 9, root: RootType::Constants, dword: 0 }));
        assert!(lists.bind(&mut taken).is_err(), "{}: over the title's words", program.hash);
    }
}

#[test]
fn a_program_that_picks_buffers_by_number_keeps_what_it_needs_of_the_heap_and_no_other_does() {
    for program in &PROGRAMS {
        let host = bound(program);
        for slot in [SLOT_SHIFTS, SLOT_STRIDES] {
            assert_eq!(host.root_srvs.contains(&slot), picks_buffers_by_number(program), "{}: {slot}", program.hash);
        }
    }
    let up_to = |last: u32| {
        let lists = Lists::read(["", &format!("shift 9\nheap {last}\n128 0 1 456\n"), "", ""]).expect("lists");
        lists.bind(&mut lists_form())
    };
    let end = title_end(view_heap_size());
    let text = include_str!("../../../../../../shaders/by-hand/meshlets.hlsli");
    assert!(
        text.lines().any(|line| line == format!("#define LAST_SLOT {end}")),
        "the text names another end than {end}"
    );
    assert!(up_to(end).is_ok());
    for other in [end - 1, end + 1] {
        assert!(up_to(other).is_err(), "a heap that ends at {end}, not at {other}");
    }
}

#[test]
fn ours_is_known_from_the_titles_and_from_no_other_program() {
    for program in &PROGRAMS {
        let title = of_the_title(program);
        assert_eq!(of(&title).map(|program| program.hash), Some(program.hash));
        let [ours] = ours(program);
        assert!(of(&ours).is_none(), "{}: ours in place of ours", program.hash);
        assert!(ours.translated().is_some_and(|translated| translated.replaced));
        assert_eq!(title_of(&ours).map(|title| title.hash.as_str()), Some(program.hash));
        assert!(title_of(&title).is_none());
        title.keep_original(title.translated().expect("translated"), lists_form());
        assert!(title.original.get().is_some() && title_of(&title).is_none(), "{}: the folder's is not ours", program.hash);
    }
    let other = title("0123456789abcdef".to_owned(), "compute", b"no console program", OnceLock::new());
    assert!(of(&other).is_none());
}

#[test]
fn a_program_asks_nothing_that_a_geforce_with_mesh_shaders_lacks() {
    let cards = that_are(|sheet| runs_ours(sheet.vendor, sheet.word));
    assert!(cards.len() >= 8);
    for sheet in cards {
        for program in &PROGRAMS {
            assert_eq!(missing(sheet, program.code), None, "{} on {}", program.hash, sheet.word);
        }
    }
}

#[test]
fn ours_gives_way_to_the_titles_when_the_drivers_compiler_faults_on_it() {
    let made = |shaders: &[Arc<Shader>]| {
        let mut asked = Vec::new();
        let made = retry(shaders, |stages, _| {
            let replaced = stages[0].translated().is_some_and(|translated| translated.replaced);
            asked.push(replaced);
            if !replaced {
                return Ok(());
            }
            guard::stop();
            Err(Some(Refusal::Host { what: "compute pipeline", error: E_FAIL.into(), debug: None }))
        });
        guard::begin();
        (asked, made.is_ok())
    };
    let another = || {
        let translated = OnceLock::from(Some(as_translated(lists_form())));
        Arc::new(title("0123456789abcdef".to_owned(), "compute", b"no console program", translated))
    };
    for program in &PROGRAMS {
        assert_eq!(made(&ours(program)), (vec![true, false], true), "{}", program.hash);
        let [replaced] = ours(program);
        let replaced = Arc::into_inner(replaced).expect("its only holder");
        let replaced = Arc::new(Shader { original: OnceLock::from(another()), ..replaced });
        assert_eq!(made(&[replaced]), (vec![true], false), "{}: another replacement", program.hash);
    }
}

fn made_of(shaders: &[Arc<Shader>], hash: &str) -> HostPipeline {
    let refused = |refusal: Option<Refusal>| panic!("{hash}: {}", refusal.map_or_else(|| "no reason".to_owned(), why));
    HostPipeline::of_stages(shaders, None, false).unwrap_or_else(refused)
}

fn alone(name: &str, more: &[(&str, &str)]) -> bool {
    if is_the_child() {
        crate::host::install_warp();
        return true;
    }
    in_a_process_with(module_path!(), name, true, more);
    false
}

#[test]
fn each_program_is_made_by_the_card_and_one_it_refuses_gives_way_to_the_titles() {
    if !alone("each_program_is_made_by_the_card_and_one_it_refuses_gives_way_to_the_titles", &[]) {
        return;
    }
    for program in &PROGRAMS {
        let made = made_of(&ours(program), program.hash);
        assert!(made.compute && runs(&made), "{}", program.hash);
        let broken = Program { code: &program.code[..program.code.len() / 2], ..*program };
        let made = made_of(&in_the_place_of(program, &broken), program.hash);
        assert!(made.compute && !runs(&made), "{}: the title's", program.hash);
    }
}

#[test]
fn with_turns_ours_and_the_titles_run_one_after_the_other() {
    if !alone("with_turns_ours_and_the_titles_run_one_after_the_other", &[("COROQ_TURNS", "COROQ_BY_HAND:1f")]) {
        return;
    }
    for program in &PROGRAMS {
        let made = made_of(&ours(program), program.hash);
        let pending = Pending::holding(made);
        let made = pending.made.get().and_then(Option::as_ref).expect("made");
        let runs = [0, 1, 2, 3].map(|turn| {
            crate::diag::turns::of_a_replay(turn);
            of_this_turn(&pending, made).stages[0].translated().replaced
        });
        assert_eq!(runs, [true, false, true, false], "{}", program.hash);
    }
}

#[test]
fn reflections_of_the_full_size_are_smoothed_by_the_titles_program() {
    if !alone("reflections_of_the_full_size_are_smoothed_by_the_titles_program", &[]) {
        return;
    }
    for program in &PROGRAMS {
        let pending = Pending::holding(made_of(&ours(program), program.hash));
        let made = pending.made.get().and_then(Option::as_ref).expect("made");
        let runs = [false, true, false].map(|full| {
            full_at_every_tier(full);
            of_this_turn(&pending, made).stages[0].translated().replaced
        });
        assert_eq!(runs, [true, program.hash != RESOLVE, true], "{}", program.hash);
    }
}

#[test]
fn a_program_with_a_stripped_form_for_ray_reconstruction_stays_the_titles() {
    let asked = [(SWITCH, "1"), ("COROQ_RR_RT_BLEND", "strip")];
    if !alone("a_program_with_a_stripped_form_for_ray_reconstruction_stays_the_titles", &asked) {
        return;
    }
    let titles: Vec<_> =
        PROGRAMS.iter().map(|program| program.hash).filter(|hash| replaced_by(&of_the_title(named(hash))).is_none()).collect();
    assert_eq!(titles, [RESOLVE]);
}

fn left_to_the_title() -> Vec<&'static str> {
    PROGRAMS.iter().map(|program| program.hash).filter(|hash| replaced_by(&of_the_title(named(hash))).is_none()).collect()
}

#[test]
fn the_suns_shadows_stay_the_titles_without_the_wide_words_of_the_tiles() {
    if !alone("the_suns_shadows_stay_the_titles_without_the_wide_words_of_the_tiles", &[(SWITCH, "1")]) {
        return;
    }
    assert!(left_to_the_title().is_empty());
    assert_eq!(coroq_shader::wide_tiles::without(left_to_the_title), [SUN_SHADOWS]);
}

#[test]
fn a_lot_switched_off_leaves_its_programs_to_the_title() {
    for lot in LOTS {
        assert!(PROGRAMS.iter().any(|program| program.lot.is_some_and(|its| its.switch == lot.switch)), "{}", lot.switch);
        let name = "a_lot_switched_off_leaves_its_programs_to_the_title";
        if !is_the_child() {
            in_a_process_with(module_path!(), name, true, &[(SWITCH, "1"), (lot.switch, " 0 ")]);
            continue;
        }
        crate::host::install_warp();
        let off: Vec<_> = PROGRAMS.iter().filter(|program| program.lot.is_some_and(|lot| !lot.wanted())).collect();
        assert_eq!(left_to_the_title(), off.iter().map(|program| program.hash).collect::<Vec<_>>());
        assert!(!off.is_empty() && off.len() < PROGRAMS.len());
        return;
    }
}

#[test]
fn a_lot_takes_turns_without_the_others() {
    let asked: Vec<String> = LOTS.iter().map(|lot| format!("{}:8f", lot.switch)).collect();
    if !alone("a_lot_takes_turns_without_the_others", &[("COROQ_TURNS", &asked[0])]) {
        return;
    }
    for program in &PROGRAMS {
        let its = program.lot.map(|lot| lot.switch);
        let made = made_of(&ours(program), program.hash);
        assert!(runs(&made), "{}", program.hash);
        assert_eq!(lot_in_turns(&made).map(|lot| lot.switch), its.filter(|switch| *switch == LOTS[0].switch), "{}", program.hash);
    }
    assert!(!TURNS.takes_turns());
}

#[test]
fn each_card_runs_ours_or_the_titles() {
    if !simulated::is_the_child() {
        of_each_card(module_path!(), "each_card_runs_ours_or_the_titles");
        return;
    }
    crate::host::install_warp_or_say_why();
    let card = sheet().expect("a card");
    assert_eq!(crate::host::made().is_some() && on(), runs_ours(card.vendor, card.word), "{}", card.word);
}

fn written_in(folder: &PathBuf) {
    std::fs::create_dir_all(folder).expect("a folder");
    for program in &PROGRAMS {
        let file = |kind: &str| folder.join(format!("{}.compute.{kind}", program.hash));
        std::fs::write(file("dxil"), program.code).expect("a program");
        for (kind, list) in ["cbvs", "srvs", "tsrvs", "tuavs"].into_iter().zip(program.lists) {
            std::fs::write(file(kind), list).expect("a list");
        }
    }
}

fn by_the_folder(program: &Program, mut host: HostShader) -> Option<HostShader> {
    let taken = shader_replace::apply_with_original(program.hash, "compute", &mut host).is_some();
    let writes_typed_buffers = program.lists[3].contains("buf");
    assert_eq!(taken, !writes_typed_buffers, "{}: the folder takes no list of typed buffers a program writes", program.hash);
    taken.then_some(host)
}

#[test]
fn ours_is_bound_as_the_folder_of_replacements_binds_the_same_files() {
    let folder = std::env::temp_dir().join(format!("coroq-by-hand-{}", std::process::id()));
    if !is_the_child() {
        written_in(&folder);
    }
    let asked = [
        ("COROQ_SHADER_REPLACE", folder.to_str().expect("a path")),
        ("COROQ_PROMOTED_REPLACEMENTS", "1"),
        ("COROQ_PROMOTE_BINDINGS", "1"),
    ];
    if !alone("ours_is_bound_as_the_folder_of_replacements_binds_the_same_files", &asked) {
        std::fs::remove_dir_all(&folder).expect("the folder");
        return;
    }
    shader_replace::open().expect("the folder");
    for program in &PROGRAMS {
        if let Some(host) = by_the_folder(program, lists_form()) {
            assert_eq!(bound(program), host, "{}", program.hash);
        }
    }
}

#[test]
#[ignore = "makes the pipelines of the console programs of the file named by COROQ_TEST_PROGRAMS, which have one of ours each; \
            with COROQ_SHADER_REPLACE naming a folder of ours and COROQ_PROMOTED_REPLACEMENTS=1, compares both ways of binding"]
fn the_titles_own_programs_give_way_to_ours_and_come_back_at_a_refusal() {
    let name = "the_titles_own_programs_give_way_to_ours_and_come_back_at_a_refusal";
    if !simulated::is_the_child() {
        for (sheet, said) in of_each_card(module_path!(), name) {
            println!("{}: {}", sheet.word, said.lines().filter_map(|line| line.strip_prefix("card| ")).collect::<String>());
        }
        return;
    }
    crate::host::install_warp_or_say_why();
    let card = sheet().expect("COROQ_CARD_AS");
    if crate::host::made().is_none() {
        println!("\ncard| no device");
        return;
    }
    translate_for_the_card_asked_for();
    let by_folder = std::env::var_os("COROQ_PROMOTED_REPLACEMENTS").is_some();
    let mut file = File::open(std::env::var_os(cards::PROGRAMS).expect("COROQ_TEST_PROGRAMS")).expect("the programs");
    let mut ran = 0;
    while let Some(container) = next_container(&mut file) {
        let title = Arc::new(title(short_hash(blake3::hash(&container)), "compute", &container, OnceLock::new()));
        let program = of(&title).unwrap_or_else(|| panic!("{}: no program of ours", title.hash));
        let made = HostPipeline::with_replacements(std::slice::from_ref(&title), None, false);
        let made = made.unwrap_or_else(|refusal| panic!("{}: {:?}", title.hash, refusal.map(why)));
        assert_eq!(runs(&made), runs_ours(card.vendor, card.word), "{} on {}", title.hash, card.word);
        let lists_form = || translate(&title.container, false, None, 0, true).expect("the lists' form");
        let plain = translate(&title.container, false, None, 0, false).expect("the title's form");
        assert_eq!(lists_form().host.static_samplers, plain.host.static_samplers, "{}: the samplers of both forms", title.hash);
        if runs(&made)
            && by_folder
            && let Some(folders) = by_the_folder(program, lists_form().host)
        {
            let host = HostShader { dxil: program.code.to_vec(), ..made.stages[0].translated().host.clone() };
            assert_eq!(host, folders, "{} on {}", title.hash, card.word);
        }
        let broken = Program { code: &program.code[..program.code.len() / 2], ..*program };
        let made = made_of(&[Arc::new(written(&title, &broken, lists_form()).expect("ours"))], program.hash);
        assert!(!runs(&made) && made.stages[0].shader.hash == title.hash, "{} on {}: the title's", title.hash, card.word);
        ran += 1;
    }
    println!("\ncard| {ran} programs, {}", if runs_ours(card.vendor, card.word) { "ours, then the title's at a refusal" } else { "the title's" });
}
