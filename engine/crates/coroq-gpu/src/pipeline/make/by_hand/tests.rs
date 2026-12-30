// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

use coroq_shader::emit::{EVERY_ENTRY, HostShader, SLOT_SHIFTS, SLOT_STRIDES, SLOT_TABLES, StaticSampler, UserData};
use coroq_shader::{Container, HwStage, RootType};
use windows::Win32::Foundation::E_FAIL;

use super::super::super::containers::short_hash;
use super::super::super::host::Refusal;
use super::super::super::replacement_retry::retry;
use super::super::super::sampler_table::{Entry, place};
use super::super::super::{generation, guard, pressure, shader_replace};
use super::super::cards::{self, as_translated, next_container, program as title, translate_for_the_card_asked_for, why};
use super::lists::NOTHING_OUTSIDE;
use super::*;
use crate::host::card_as::tests::{self as simulated, has_mesh_shaders, missing, of_each_card, that_are};
use crate::host::card_as::sheet;
use crate::host::vendor_profile::{AMD, INTEL};
use crate::presentation::upscale::rr::denoise::{evaluated, forget};
use crate::presentation::upscale::rr::hit::RESOLVE;
use crate::raytracing::reflections::{full_at_every_tier, tests::panes_counted};
use crate::submission::descriptor::host::{title_end, view_heap_size};
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

mod given_back;
mod into_view;
mod light_hold;
mod light_hold_numbers;
mod packets;
mod panes;
mod raw;
mod rayless;

const MICROSOFT: u32 = 0x1414;

const PRECISE: &str = "COROQ_BY_HAND_PRECISE";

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
        static_samplers: vec![PLAIN; 7],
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

fn brings_a_sampler(program: &Program) -> bool {
    program.lists[1].contains("sampler ")
}

fn lists_form_of(program: &Program) -> HostShader {
    let mut host = lists_form();
    if brings_a_sampler(program) {
        host.static_samplers.clear();
    }
    if picks_buffers_by_number(program) {
        host.root_srvs.push(SLOT_STRIDES);
    }
    if runs_launches_together(program) {
        tells_its_launches(&mut host);
    }
    host
}

fn tells_its_launches(host: &mut HostShader) {
    let told = |index| UserData { index, slot: 2, root: RootType::Constants, dword: index - 6 };
    host.user_data.extend([6, 7].map(told));
}

pub(in crate::pipeline) fn a_run_of_ours(at: usize) -> (Arc<Shader>, [&'static str; 4]) {
    let one = &OF_A_RUN[at];
    let program = named(one.hash);
    let [together] = in_the_place_of(program, one);
    assert!(OF_A_RUN_MADE[at].set(made_of(&[together], one.hash)).is_ok());
    let mut host = lists_form_of(program);
    tells_its_launches(&mut host);
    let alone = written(&of_the_title(program), program, as_translated(host)).expect("ours");
    (Arc::new(alone), program.lists)
}

pub(in crate::pipeline) fn a_run_of([alone, together]: [Vec<u8>; 2], stores: &'static str) -> Arc<Shader> {
    let one = &OF_A_RUN[0];
    let title = of_the_title(one);
    let ours = |code: Vec<u8>, reads: bool| {
        let mut host = lists_form();
        tells_its_launches(&mut host);
        if reads {
            launch_runs::reads_its_launch(&mut host).expect("its launches");
        }
        let program = Program { code: code.leak(), cuts: &[], lists: ["", "", "", stores], ..*one };
        Arc::new(written(&title, &program, as_translated(host)).expect("ours"))
    };
    assert!(OF_A_RUN_MADE[0].set(made_of(&[ours(together, true)], one.hash)).is_ok());
    ours(alone, false)
}

fn runs_launches_together(program: &Program) -> bool {
    OF_A_RUN.iter().any(|one| std::ptr::eq(one, program))
}

fn bound(program: &Program) -> HostShader {
    let mut host = lists_form_of(program);
    if runs_launches_together(program) {
        launch_runs::reads_its_launch(&mut host).expect("its launches");
    }
    Lists::read(program.lists).expect("its lists").bind(&mut host).expect("its bindings");
    host.dxil = program.code().to_vec();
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
    every_program().find(|program| program.hash == hash).expect("a program of ours")
}

fn every_form() -> impl Iterator<Item = &'static Program> {
    let at_rest = AT_REST.iter().map(|one| &one.program);
    let beside = [&PANES_FILTER, &RAW_REFLECTIONS, &EVERY_RAY, &LONGER_NOISE, &LIGHT_HOLD, &LOOKS_SHARED, &LOOKS_SHARED_AT_REST];
    PROGRAMS.iter().chain(beside).chain(&WIDE_PACKETS).chain(&OF_A_RUN).chain(at_rest)
}

fn known_views_of(program: &Program) -> Vec<(u8, u32)> {
    let row = |row: &str| match row.split_whitespace().collect::<Vec<_>>()[..] {
        [_, _, _, "raw"] => None,
        [register, table, entry, ..] => {
            register.parse::<u8>().ok()?;
            Some((table.parse().expect("a table"), entry.parse().expect("an entry")))
        }
        _ => None,
    };
    let [constants, _, views, stores] = program.lists;
    [constants, views, stores].iter().flat_map(|list| list.lines()).filter_map(row).collect()
}

fn reads(title: &HostShader, table: u8, entry: u32) -> bool {
    const WORDS_OF_A_VIEW: u32 = 8;
    let view = |&(slot, at): &(u8, u32)| slot == table && (at == entry || at == EVERY_ENTRY);
    let constants = |&(slot, word, ..): &(u8, u32, u32, u32)| slot == table && word == entry * WORDS_OF_A_VIEW;
    title.slot_views.iter().any(view) || title.constant_reads.iter().any(constants)
}

fn cut_forms() -> impl Iterator<Item = (&'static Program, &'static Cut)> {
    PROGRAMS.iter().flat_map(|program| program.cuts.iter().map(move |cut| (program, cut)))
}

fn runs_ours(program: &Program, vendor: u32, mesh_shaders: bool) -> bool {
    chosen(program, (std::env::var(SWITCH).ok().as_deref(), super::named(program)), vendor, mesh_shaders, false)
}

#[test]
fn ours_run_unasked_where_they_were_timed_faster_with_mesh_shaders_and_no_card_lost() {
    let asked = [None, Some("0"), Some(" 0 "), Some("1"), Some("all")];
    for ((vendor, mesh_shaders, lost), allowed) in [
        ((NVIDIA, true, false), true),
        ((NVIDIA, true, true), false),
        ((NVIDIA, false, false), false),
        ((AMD, true, false), true),
        ((AMD, true, true), false),
        ((AMD, false, false), false),
        ((INTEL, true, false), true),
        ((MICROSOFT, true, false), true),
    ] {
        for (program, named) in PROGRAMS.iter().flat_map(|program| [(program, false), (program, true)]) {
            let runs = program.on(vendor);
            assert_eq!(
                asked.map(|value| chosen(program, (value, named), vendor, mesh_shaders, lost)),
                [allowed && (runs == Unasked || named && runs == Asked), false, false, runs != Never, true],
                "{} on {vendor:04x}, named {named}, mesh shaders {mesh_shaders}, a card lost before {lost}",
                program.hash
            );
        }
    }
}

#[test]
fn a_radeon_runs_unasked_those_timed_faster_there_and_both_makers_leave_out_those_that_cost_them_more() {
    let of_them = |vendor: u32, runs: Runs| {
        PROGRAMS.iter().filter(|program| program.on(vendor) == runs).map(|program| program.hash).collect::<Vec<_>>()
    };
    assert_eq!(of_them(NVIDIA, Unasked).len(), PROGRAMS.len());
    let timed = [
        "940c2635dc1312f4",
        "34fb51b8a0312e82",
        "f0c91b4d2578f5bf",
        "8cb27ccf2d50c606",
        "cf7a9d328289d2a8",
        "191ecaed66eea3b1",
        "577248728544d74b",
        "3811b0734e389cd6",
        "117143a278e9a631",
        "0e366d15868e17bd",
        "fd46520032208bed",
        "e535cfd7baac93b8",
        "3d002bca51069e01",
        "f753697c1c03772b",
        "5964b734c70b91eb",
        "7842e2ce8ccd9280",
        "5e3dd99e0f067aee",
        "bc6ca78d5425c179",
    ];
    for (vendor, unasked, left_out) in [
        (AMD, &timed[..], &["b1317a69b11072be", "17af15c4015cb4b6", "55679a0547649d0b"][..]),
        (INTEL, &[], &["2809db6c31de483d", "b1317a69b11072be"]),
        (MICROSOFT, &[], &[]),
    ] {
        assert_eq!((of_them(vendor, Unasked), of_them(vendor, Never)), (unasked.to_vec(), left_out.to_vec()), "{vendor:04x}");
    }
}

#[test]
fn a_radeon_alone_does_without_what_costs_it_more_or_draws_otherwise_than_the_titles_unless_told_otherwise() {
    for (program, cut) in cut_forms() {
        for vendor in [AMD, INTEL, NVIDIA, MICROSOFT] {
            assert_eq!(
                [None, Some(""), Some(" 0 "), Some(" 1 ")].map(|value| cut.made(|_| value.map(str::to_owned), vendor)),
                [vendor == AMD, vendor == AMD, true, false],
                "{} without {} on {vendor:04x}",
                program.hash,
                cut.switch
            );
        }
    }
}

#[test]
fn a_radeon_runs_ours_without_the_precise_marks_and_the_other_cards_with_them() {
    let both = "COROQ_GI_DISOCCLUSION_FILL+COROQ_BY_HAND_PRECISE";
    let form = |program: &Program, vendor: u32, fill: Option<&str>, precise: Option<&str>| {
        let value = |switch: &str| if switch == FILL { fill } else { precise }.map(str::to_owned);
        program.cut_by(value, vendor).map(|cut| cut.switch)
    };
    let light = named("34fb51b8a0312e82");
    for (vendor, fill, precise, expected) in [
        (AMD, None, None, Some(both)),
        (AMD, None, Some("1"), Some(FILL)),
        (AMD, Some("1"), None, Some(PRECISE)),
        (AMD, Some("1"), Some("1"), None),
        (NVIDIA, None, None, None),
        (NVIDIA, Some("0"), None, Some(FILL)),
        (NVIDIA, None, Some("0"), Some(PRECISE)),
        (NVIDIA, Some("0"), Some("0"), Some(both)),
        (INTEL, None, None, None),
    ] {
        assert_eq!(form(light, vendor, fill, precise), expected, "{vendor:04x}, fill {fill:?}, precise {precise:?}");
    }
    let others = ["940c2635dc1312f4", "f0c91b4d2578f5bf", "8cb27ccf2d50c606", "191ecaed66eea3b1", "577248728544d74b"];
    for hash in others {
        let forms = [(AMD, None), (AMD, Some("1")), (NVIDIA, None), (INTEL, None), (INTEL, Some("0"))]
            .map(|(vendor, precise)| form(named(hash), vendor, None, precise));
        assert_eq!(forms, [Some(PRECISE), None, None, None, Some(PRECISE)], "{hash}");
    }
    let as_delivered = ["0e366d15868e17bd", "e535cfd7baac93b8", "3d002bca51069e01", "f753697c1c03772b"];
    for program in PROGRAMS.iter().filter(|program| program.on(AMD) == Unasked) {
        let without_them = form(program, AMD, None, None).is_some_and(|form| form.ends_with(PRECISE));
        assert_eq!(without_them, !as_delivered.contains(&program.hash), "{}", program.hash);
    }
}

#[test]
fn nothing_rests_with_ours_in_the_sessions_after_a_lost_card_unless_asked_for() {
    let asked = [None, Some("0"), Some(" 0 "), Some("1")];
    assert_eq!(asked.map(|value| may_rest(value, false)), [true; 4]);
    assert_eq!(asked.map(|value| may_rest(value, true)), [false, false, false, true]);
}

#[test]
fn a_list_reads_whole_or_not_at_all() {
    let lists = Lists::read([
        "128 1 18\n",
        "shift 7\n128 0 28 2028\n",
        "0 0 35 raw\n\n8 0 89 tex1d\n9 0 56 tex2du\n20 0 71 texcube\n",
        "0 1 14 tex2d\n",
    ]);
    let mut host = lists_form();
    lists.expect("lists").bind(&mut host).expect("bindings");
    assert_eq!(host.promoted_cbvs, [(128, 1, 18)]);
    assert_eq!(host.promoted_srvs, [(128, 0, 28, 2028)]);
    assert_eq!(host.promoted_table_srvs, [(0, 0, 35, 11), (8, 0, 89, 1), (9, 0, 56, 0x82), (20, 0, 71, 5)]);
    assert_eq!(host.promoted_table_uavs, [(0, 1, 14, 2)]);
    for wrong in [
        ["128 1", "", "", ""],
        ["", "128 0 28", "", ""],
        ["", "", "0 0 35 cloud", ""],
        ["", "", "", "0 1 14 raw 3"],
        ["300 1 18", "", "", ""],
        ["", "heap up", "", ""],
        ["", "heap", "", ""],
        ["", "sampler", "", ""],
        ["", "sampler s0", "", ""],
    ] {
        assert!(Lists::read(wrong).is_none(), "{wrong:?}");
    }
}

#[test]
fn a_program_takes_the_words_the_title_leaves_and_no_list_of_its_tables() {
    for program in every_form() {
        let host = bound(program);
        assert!(Container::parse(&host.dxil).is_ok(), "{}", program.hash);
        assert!(!host.root_srvs.contains(&SLOT_TABLES), "{}", program.hash);
        assert!(host.root_dwords() + 4 <= 64, "{}: {} words", program.hash, host.root_dwords());
        assert_eq!(host.slot_views, [(0, EVERY_ENTRY), (1, EVERY_ENTRY)]);
        assert_eq!((host.half_views.len(), host.half_accesses, host.lds_meetings), (0, 0, [0; 2]));
        let mut again = host;
        let lists = Lists::read(program.lists).expect("its lists");
        assert!(lists.bind(&mut again).is_err(), "{}: bound twice", program.hash);
        let mut taken = lists_form_of(program);
        taken.user_data.extend((2..32).map(|index| UserData { index, slot: 9, root: RootType::Constants, dword: 0 }));
        let takes_a_word = program.lists[1].contains("shift ");
        assert_eq!(lists.bind(&mut taken).is_err(), takes_a_word, "{}: over the title's words", program.hash);
    }
}

#[test]
fn a_program_that_picks_buffers_by_number_keeps_what_it_needs_of_the_heap_and_no_other_does() {
    for program in every_program() {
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
    for text in [
        include_str!("../../../../../../shaders/by-hand/place.hlsli"),
        include_str!("../../../../../../shaders/by-hand/probe_rays.hlsli"),
        include_str!("../../../../../../shaders/by-hand/sun_shadows.hlsli"),
        include_str!("../../../../../../shaders/by-hand/5cf00dc39042edaf.compute.hlsl"),
        include_str!("../../../../../../shaders/by-hand/6697dff15287e544.compute.hlsl"),
    ] {
        let named = |line: &'static str| ["SLOT ", "VIEW "].iter().find_map(|name| line.strip_prefix("#define LAST_")?.strip_prefix(name));
        let ends: Vec<_> = text.lines().filter_map(named).collect();
        assert_eq!(ends, [end.to_string()], "a text names another end of the heap");
    }
    assert!(up_to(end).is_ok());
    for other in [end - 1, end + 1] {
        assert!(up_to(other).is_err(), "a heap that ends at {end}, not at {other}");
    }
}

fn text_of(folder: &Path, file: &str, taken: &mut BTreeSet<String>) -> String {
    if !taken.insert(file.to_owned()) {
        return String::new();
    }
    let text = std::fs::read_to_string(folder.join(file)).unwrap_or_else(|error| panic!("{file}: {error}"));
    let named = |line: &str| line.strip_prefix("#include \"")?.strip_suffix('"').map(str::to_owned);
    let others: Vec<_> = text.lines().filter_map(named).collect();
    others.iter().fold(text, |all, other| all + &text_of(folder, other, taken))
}

#[test]
fn each_raw_buffer_of_a_program_begins_where_the_engine_says() {
    let folder = std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| env!("CARGO_MANIFEST_DIR").into(), PathBuf::from);
    let folder = folder.join("../../shaders/by-hand");
    let mut seen = 0;
    for program in every_form() {
        let text = text_of(&folder, &format!("{}.compute.hlsl", program.hash), &mut BTreeSet::new());
        if text.contains(">> (30 - (i << 1))) & 3) << 2") {
            continue;
        }
        for line in program.lists[2].lines() {
            let words: Vec<_> = line.split_whitespace().collect();
            let [register, _, _, "raw"] = words[..] else { continue };
            let bits = 2 * (15 - register.parse::<u32>().expect("a register"));
            let forms = [format!(">> {}) & 12", bits - 2), format!(">> {bits} << 2)")];
            assert!(forms.iter().any(|form| text.contains(form)), "{}: t{register} is not read from bit {bits}", program.hash);
            seen += 1;
        }
    }
    assert!(seen >= 60, "{seen} buffers seen");
}

#[test]
fn a_sampler_of_ours_comes_after_the_titles_and_is_one_of_the_table() {
    let asks_for = |register: usize| Lists::read(["", &format!("sampler {register}\n"), "", ""]).expect("lists");
    for titles in [0, 2, 5] {
        let form = || HostShader { static_samplers: vec![PLAIN; titles], ..lists_form() };
        let mut host = form();
        asks_for(titles).bind(&mut host).expect("the next sampler");
        assert_eq!((host.static_samplers.len(), host.static_samplers.last()), (titles + 1, Some(&NOTHING_OUTSIDE)));
        for other in [titles + 1, titles.wrapping_sub(1)] {
            assert!(asks_for(other).bind(&mut form()).is_err(), "s{other} after {titles} of the title's");
        }
    }
    let ours = NOTHING_OUTSIDE;
    let [u, v, w] = ours.address;
    let [bias, low, high] = [ours.mip_lod_bias, ours.min_lod, ours.max_lod].map(f32::to_bits);
    let its = Entry::of([ours.filter, u, v, w, bias, ours.max_anisotropy, ours.comparison, ours.border, low, high]);
    assert!(place(&its).is_some(), "ours would move the samplers of the driver's table");
}

#[test]
fn ours_is_known_from_the_titles_and_from_no_other_program() {
    for program in every_program() {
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
fn a_program_asks_nothing_that_a_card_which_runs_it_unasked_lacks() {
    let unasked = |program: &Program, vendor: u32| program.on(vendor) == Unasked;
    let cards = that_are(|sheet| has_mesh_shaders(sheet) && PROGRAMS.iter().any(|program| unasked(program, sheet.vendor)));
    assert!(cards.len() >= 8);
    for sheet in cards {
        for program in every_form().filter(|program| unasked(program, sheet.vendor)) {
            assert_eq!(missing(sheet, program.code), None, "{} on {}", program.hash, sheet.word);
        }
        for (program, cut) in cut_forms().filter(|(program, _)| unasked(program, sheet.vendor)) {
            assert_eq!(missing(sheet, cut.code), None, "{} without {} on {}", program.hash, cut.switch, sheet.word);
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
    for program in every_program() {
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

fn lots_to_ask_for() -> impl Iterator<Item = (&'static str, &'static str)> {
    LOTS.iter().filter(|lot| !lot.unasked).map(|lot| (lot.switch, "1"))
}

fn with_every_lot(more: &[(&'static str, &'static str)]) -> Vec<(&'static str, &'static str)> {
    [(SWITCH, "1")].into_iter().chain(lots_to_ask_for()).chain(more.iter().copied()).collect()
}

fn alone(name: &str, more: &[(&str, &str)]) -> bool {
    if is_the_child() {
        crate::host::install_warp();
        return true;
    }
    in_a_process_with(module_path!(), name, true, more);
    false
}

pub(in crate::pipeline) fn made_at_rest(one: &'static AtRest) -> &'static HostPipeline {
    one.made.get_or_init(|| made_of(&ours(&one.program), one.program.hash))
}

#[test]
fn each_program_is_made_by_the_card_and_one_it_refuses_gives_way_to_the_titles() {
    if !alone("each_program_is_made_by_the_card_and_one_it_refuses_gives_way_to_the_titles", &[]) {
        return;
    }
    for program in every_form() {
        let made = made_of(&ours(program), program.hash);
        assert!(made.compute && runs(&made), "{}", program.hash);
        let broken = Program { code: &program.code[..program.code.len() / 2], cuts: &[], ..*program };
        let made = made_of(&in_the_place_of(program, &broken), program.hash);
        assert!(made.compute && !runs(&made), "{}: the title's", program.hash);
    }
}

#[test]
fn a_switch_at_zero_takes_the_form_of_a_program_without_its_change() {
    let zero: Vec<_> = cut_forms().flat_map(|(_, cut)| cut.switches()).map(|switch| (switch, " 0 ")).collect();
    if !alone("a_switch_at_zero_takes_the_form_of_a_program_without_its_change", &zero) {
        for (program, cut) in cut_forms() {
            assert!(program.code != cut.code, "{}", program.hash);
            let named = cut.switches().all(|switch| switch.starts_with("COROQ_"));
            assert!(named && Container::parse(cut.code).is_ok(), "{}", cut.switch);
        }
        return;
    }
    for (program, cut) in cut_forms() {
        let it_alone = Program { code: cut.code, cuts: &[], ..*program };
        let made = made_of(&in_the_place_of(program, &it_alone), program.hash);
        assert!(runs(&made), "{} without {}: refused", program.hash, cut.switch);
    }
    for (program, cut) in PROGRAMS.iter().filter_map(|program| Some((program, program.cuts.first()?))) {
        assert_ne!(program.digest(), Program { cuts: &[], ..*program }.digest(), "{}: another program", program.hash);
        let ours = ours(program);
        let code = ours[0].code(false, false).expect("its code");
        assert!(code[..] == *cut.code, "{} without {}", program.hash, cut.switch);
        assert!(runs(&made_of(&ours, program.hash)), "{} without {}", program.hash, cut.switch);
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

fn put_in_place_of(hash: &str) -> Option<&'static Program> {
    replaced_by(&of_the_title(named(hash)))
}

#[test]
fn without_the_titles_denoisers_the_raw_form_takes_the_place_of_the_smoothing_one() {
    let raw: &Program = &RAW_REFLECTIONS;
    for (asked, resolve) in [
        ([("COROQ_RR_RT_BLEND", "title"), (RAW.switch, "1")], Some(named(RESOLVE))),
        ([("COROQ_RR_RT_BLEND", "strip"), (RAW.switch, "1")], Some(raw)),
        ([("COROQ_RR_RT_BLEND", "raw"), (RAW.switch, "1")], Some(raw)),
        ([("COROQ_RR_RT_BLEND", "raw"), (RAW.switch, "0")], None),
        ([("COROQ_RR_RT_BLEND", "0.5"), (RAW.switch, "1")], None),
    ] {
        if !is_the_child() {
            let name = "without_the_titles_denoisers_the_raw_form_takes_the_place_of_the_smoothing_one";
            in_a_process_with(module_path!(), name, true, &with_every_lot(&asked));
            continue;
        }
        if asked.iter().any(|(name, value)| std::env::var(name).ok().as_deref() != Some(*value)) {
            continue;
        }
        crate::host::install_warp();
        let same = |a: &Program, b: &Program| std::ptr::eq(a, b);
        assert!(match (put_in_place_of(RESOLVE), resolve) {
            (Some(ours), Some(wanted)) => same(ours, wanted),
            (ours, wanted) => ours.is_none() && wanted.is_none(),
        });
        assert_eq!(left_to_the_title(), if resolve.is_none() { vec![RESOLVE] } else { Vec::new() });
        return;
    }
}

#[test]
fn rays_that_few_others_share_a_light_with_stay_alone_only_where_it_is_asked_for() {
    for (value, wanted) in [("1", &RAW_REFLECTIONS), ("0", &EVERY_RAY)] {
        let asked = [("COROQ_RR_RT_BLEND", "raw"), (SPREAD_RAYS.switch, value)];
        if !is_the_child() {
            let name = "rays_that_few_others_share_a_light_with_stay_alone_only_where_it_is_asked_for";
            in_a_process_with(module_path!(), name, true, &with_every_lot(&asked));
            continue;
        }
        if std::env::var(SPREAD_RAYS.switch).ok().as_deref() != Some(value) {
            continue;
        }
        crate::host::install_warp();
        assert!(put_in_place_of(RESOLVE).is_some_and(|ours| std::ptr::eq::<Program>(ours, wanted)), "{value}");
        return;
    }
}

#[test]
fn raw_reflections_with_and_without_few_rays_spread_take_turns() {
    let turns = format!("{}:2f,{}:1f", RAW.switch, SPREAD_RAYS.switch);
    let asked = [(SWITCH, "1"), ("COROQ_RR_RT_BLEND", "raw"), ("COROQ_TURNS", turns.as_str())];
    let name = "raw_reflections_with_and_without_few_rays_spread_take_turns";
    if !without_a_folder_of_replacements(name, &asked) {
        return;
    }
    let pending = pending_raw();
    let _ = EVERY_RAY_MADE.set(made_of(&ours(&EVERY_RAY), RESOLVE));
    evaluated(true, Some(true), false);
    let made = pending.made.get().and_then(Option::as_ref).expect("made");
    let runs = [0, 1, 2, 3].map(|turn| {
        crate::diag::turns::of_a_replay(turn);
        let now = of_this_turn(&pending, made);
        let form = [Some(made), EVERY_RAY_MADE.get()].iter().position(|form| form.is_some_and(|form| std::ptr::eq(form, now)));
        (now.stages[0].translated().replaced, form)
    });
    assert_eq!(runs, [(true, Some(0)), (true, Some(1)), (false, None), (false, None)]);
}

#[test]
fn the_points_that_get_a_ray_are_chosen_with_the_longer_noise_in_its_turns_with_beer_alone() {
    let name = "the_points_that_get_a_ray_are_chosen_with_the_longer_noise_in_its_turns_with_beer_alone";
    if !without_a_folder_of_replacements(name, &[(SWITCH, "1"), ("COROQ_TURNS", "COROQ_RR_BEER_LONGER_NOISE:1f")]) {
        return;
    }
    let pending = Pending::holding(made_of(&ours(named(LONGER_NOISE.hash)), LONGER_NOISE.hash));
    let _ = LONGER_NOISE_MADE.set(made_of(&ours(&LONGER_NOISE), LONGER_NOISE.hash));
    let made = pending.made.get().and_then(Option::as_ref).expect("made");
    let longer = |turn| {
        crate::diag::turns::of_a_replay(turn);
        LONGER_NOISE_MADE.get().is_some_and(|longer| std::ptr::eq(longer, of_this_turn(&pending, made)))
    };
    assert_eq!([0, 1, 2].map(longer), [false; 3], "beer is off");
    beer::arm(Ok(()));
    assert_eq!([0, 1, 2].map(longer), [false; 3], "no image has gone to Ray Reconstruction");
    evaluated(true, Some(true), false);
    assert_eq!(beer::image_begins(), Some(true));
    assert_eq!([0, 1, 2].map(longer), [true, false, true]);
    forget();
    assert_eq!(beer::image_begins(), Some(false));
    assert_eq!([0, 1, 2].map(longer), [false; 3], "Ray Reconstruction rests, beer with it");
}

#[test]
fn the_looks_around_what_comes_into_view_are_shared_in_their_turns_alone_and_where_ours_looks() {
    let name = "the_looks_around_what_comes_into_view_are_shared_in_their_turns_alone_and_where_ours_looks";
    let turns = format!("{}:1f", SHARED_LOOKS.switch);
    if !without_a_folder_of_replacements(name, &[(SWITCH, "1"), ("COROQ_TURNS", &turns)]) {
        return;
    }
    let pending = |program: &Program| Pending::holding(made_of(&ours(program), program.hash));
    let [light, other] = [named(LOOKS_SHARED.hash), named("2dc364df5d3278b8")].map(pending);
    let _ = LOOKS_SHARED_MADE.set(made_of(&ours(&LOOKS_SHARED), LOOKS_SHARED.hash));
    let shared = |pending: &Pending, turn| {
        crate::diag::turns::of_a_replay(turn);
        let made = pending.made.get().and_then(Option::as_ref).expect("made");
        LOOKS_SHARED_MADE.get().is_some_and(|shared| std::ptr::eq(shared, of_this_turn(pending, made)))
    };
    assert_eq!([0, 1, 2].map(|turn| shared(&light, turn)), [true, false, true]);
    assert_eq!([0, 1, 2].map(|turn| shared(&other, turn)), [false; 3]);
}

fn pending_raw() -> Pending {
    Pending::holding(made_of(&ours(&RAW_REFLECTIONS), RESOLVE))
}

fn without_a_folder_of_replacements(name: &str, more: &[(&str, &str)]) -> bool {
    if is_the_child() {
        crate::host::install_warp();
        shader_replace::open().expect("an empty folder");
        return true;
    }
    let folder = std::env::temp_dir().join(format!("coroq-no-replacement-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let none = ("COROQ_SHADER_REPLACE", folder.to_str().expect("a path"));
    in_a_process_with(module_path!(), name, true, &[&[none], more].concat());
    std::fs::remove_dir(&folder).expect("an empty folder");
    false
}

#[test]
fn raw_reflections_run_only_while_ray_reconstruction_denoises_smaller_reflections() {
    let name = "raw_reflections_run_only_while_ray_reconstruction_denoises_smaller_reflections";
    for blend in ["strip", "raw"] {
        if !without_a_folder_of_replacements(name, &[(SWITCH, "1"), ("COROQ_RR_RT_BLEND", blend)]) {
            continue;
        }
        let pending = pending_raw();
        assert!(!runs_ours_now(&pending), "before its first picture");
        evaluated(true, Some(true), false);
        assert!(runs_ours_now(&pending));
        full_at_every_tier(true);
        assert!(!runs_ours_now(&pending), "reflections of the full size");
        full_at_every_tier(false);
        assert!(runs_ours_now(&pending));
        evaluated(true, Some(false), false);
        assert!(!runs_ours_now(&pending), "Super Resolution answers");
        forget();
        assert!(!runs_ours_now(&pending), "Ray Reconstruction is off");
        return;
    }
}

#[test]
fn raw_reflections_take_turns_with_the_titles() {
    let turns = format!("{}:1f", RAW.switch);
    let asked = [(SWITCH, "1"), ("COROQ_RR_RT_BLEND", "raw"), ("COROQ_TURNS", turns.as_str())];
    if !without_a_folder_of_replacements("raw_reflections_take_turns_with_the_titles", &asked) {
        return;
    }
    let pending = pending_raw();
    evaluated(true, Some(true), false);
    let runs = [0, 1, 2, 3].map(|turn| {
        crate::diag::turns::of_a_replay(turn);
        runs_ours_now(&pending)
    });
    assert_eq!(runs, [true, false, true, false]);
}

fn left_to_the_title() -> Vec<&'static str> {
    PROGRAMS.iter().map(|program| program.hash).filter(|hash| replaced_by(&of_the_title(named(hash))).is_none()).collect()
}

#[test]
fn the_suns_shadows_stay_the_titles_without_the_wide_words_of_the_tiles() {
    if !alone("the_suns_shadows_stay_the_titles_without_the_wide_words_of_the_tiles", &with_every_lot(&[])) {
        return;
    }
    assert!(left_to_the_title().is_empty());
    assert_eq!(coroq_shader::wide_tiles::without(left_to_the_title), SUN_SHADOWS);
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
fn a_lot_asked_for_by_its_own_name_runs_alone_on_a_card_that_waits_to_be_asked() {
    let turns = format!("{}:1f", SUN.switch);
    for (switch, value, expected) in [
        (SUN.switch, "1", &["191ecaed66eea3b1"][..]),
        ("COROQ_TURNS", turns.as_str(), &["191ecaed66eea3b1"]),
        (SUN.switch, "0", &[]),
        (GROUPS.switch, "1", &["17af15c4015cb4b6", "55679a0547649d0b"]),
        (GROUPS.switch, "0", &[]),
        (RAY_PACKETS.switch, "1", &[]),
    ] {
        if !is_the_child() {
            let name = "a_lot_asked_for_by_its_own_name_runs_alone_on_a_card_that_waits_to_be_asked";
            in_a_process_with(module_path!(), name, true, &[(switch, value)]);
            continue;
        }
        if std::env::var(switch).ok().as_deref() != Some(value) {
            continue;
        }
        crate::host::install_warp();
        assert_eq!(super::here(), expected, "{switch}={value}");
        for vendor in [AMD, INTEL] {
            let runs: Vec<_> = PROGRAMS.iter().filter(|program| runs_ours(program, vendor, true)).collect();
            let more = runs.iter().filter(|program| program.on(vendor) == Asked).map(|program| program.hash);
            assert!(more.eq(expected.iter().copied().filter(|_| vendor == INTEL)), "{switch}={value} on {vendor:04x}");
        }
        return;
    }
}

#[test]
fn a_lot_to_ask_for_runs_only_when_asked_for() {
    if is_the_child() {
        crate::host::install_warp();
        let to_ask_for = |program: &&Program| program.lot.is_some_and(|lot| !lot.unasked);
        let on_a_geforce = |program: &&Program| of_the_cards_of(NVIDIA).any(|form| form.program == program.hash);
        let there = PROGRAMS.iter().filter(to_ask_for).filter(on_a_geforce).map(|program| program.hash);
        assert_eq!(there.collect::<Vec<_>>(), ["5964b734c70b91eb"], "the light in the air alone runs there unasked");
        let asked = |lot: &Lot| std::env::var(lot.switch).is_ok_and(|value| value == "1");
        let left = PROGRAMS.iter().filter(to_ask_for).filter(|program| !program.lot.is_some_and(asked));
        let left: Vec<_> = left.map(|program| program.hash).collect();
        assert!(left.len() < PROGRAMS.len());
        assert_eq!(left_to_the_title(), left);
        let unwanted = PROGRAMS.iter().filter(|program| !ours_is_wanted(&of_the_title(program)));
        assert_eq!(unwanted.map(|program| program.hash).collect::<Vec<_>>(), left, "a program nobody asked for is no refusal");
        return;
    }
    let name = "a_lot_to_ask_for_runs_only_when_asked_for";
    in_a_process_with(module_path!(), name, true, &[(SWITCH, "1")]);
    for lot in LOTS.iter().filter(|lot| !lot.unasked) {
        for asked in ["0", "1"] {
            in_a_process_with(module_path!(), name, true, &[(SWITCH, "1"), (lot.switch, asked)]);
        }
    }
}

#[test]
fn the_choice_of_whole_objects_stays_the_titles_on_every_card_that_is_not_asked() {
    let of_the_lot = |program: &&Program| program.lot.is_some_and(|lot| lot.switch == GROUPS.switch);
    let its: Vec<_> = PROGRAMS.iter().filter(of_the_lot).map(|program| program.hash).collect();
    assert_eq!(its, ["17af15c4015cb4b6", "55679a0547649d0b"]);
    for vendor in [AMD, NVIDIA, INTEL, MICROSOFT] {
        assert!(!GROUPS.unasked_by(vendor), "{vendor:04x}");
        assert!(of_the_cards_of(vendor).all(|form| !its.contains(&form.program)), "{vendor:04x}: kept with a version");
    }
}

#[test]
fn the_clouds_and_the_programs_of_the_screen_stay_the_titles_on_every_card_that_is_not_asked() {
    let of = |its: &Lot| -> Vec<_> {
        let of_the_lot = |program: &&Program| program.lot.is_some_and(|lot| lot.switch == its.switch);
        PROGRAMS.iter().filter(of_the_lot).map(|program| program.hash).collect()
    };
    let (clouds, screen) = (of(&CLOUDS), of(&SCREEN));
    assert_eq!(clouds, ["982f3cccd5c04294"]);
    let others = ["117143a278e9a631", "731a39171b568298", "0e366d15868e17bd", "fd46520032208bed", "e535cfd7baac93b8"];
    assert_eq!(screen, others);
    for vendor in [AMD, NVIDIA, INTEL, MICROSOFT] {
        assert!(!CLOUDS.unasked_by(vendor) && !SCREEN.unasked_by(vendor), "{vendor:04x}");
        let left = |hash: &str| !clouds.contains(&hash) && !screen.contains(&hash);
        assert!(of_the_cards_of(vendor).all(|form| left(form.program)), "{vendor:04x}: kept with a version");
    }
}

#[test]
fn the_light_in_the_air_is_ours_unasked_on_a_geforce_and_a_radeon() {
    let on = |vendor: u32| of_the_cards_of(vendor).any(|form| form.program == "5964b734c70b91eb");
    assert_eq!([AMD, NVIDIA, INTEL, MICROSOFT].map(on), [true, true, false, false]);
    assert_eq!([AMD, NVIDIA, INTEL, MICROSOFT].map(|vendor| VOLUME.unasked_by(vendor)), [true, true, false, false]);
}

#[test]
fn ours_make_the_small_steps_of_the_light_around_unasked() {
    if alone("ours_make_the_small_steps_of_the_light_around_unasked", &[(SWITCH, "1")]) {
        let its = ["3811b0734e389cd6", "51b2cf55e244b3f5", "cb6adcc6da2613ff"];
        assert!(its.into_iter().all(|hash| put_in_place_of(hash).is_some()));
    }
}

#[test]
fn the_packets_of_rays_are_listed_by_1024_lanes_unless_told_not_to() {
    let name = "the_packets_of_rays_are_listed_by_1024_lanes_unless_told_not_to";
    let [of_1024, of_64] = [&RAY_PACKETS, &RAYS].map(|lot| format!("{}:1f", lot.switch));
    let (off, on) = ([false; 2], [true; 2]);
    for (asked, wide, runs, counted) in [
        ((RAY_PACKETS.switch, "1"), Some(true), on, [0, 4]),
        ((RAY_PACKETS.switch, "0"), Some(false), on, [0, 0]),
        ((RAYS.switch, "0"), None, off, [0, 0]),
        (("COROQ_TURNS", of_1024.as_str()), Some(true), [true, false], [2, 2]),
        (("COROQ_TURNS", of_64.as_str()), Some(false), [true, false], [0, 0]),
        ((SWITCH, "1"), Some(true), on, [0, 4]),
    ] {
        if !is_the_child() {
            in_a_process_with(module_path!(), name, true, &[(SWITCH, "1"), asked]);
            continue;
        }
        if std::env::var(asked.0).ok().as_deref() != Some(asked.1) {
            continue;
        }
        crate::host::install_warp();
        for form in &WIDE_PACKETS {
            let taken = put_in_place_of(form.hash);
            assert_eq!(taken.map(|taken| std::ptr::eq(taken, form)), wide, "{}, {asked:?}", form.hash);
            let pending = taken.map(|taken| Pending::holding(made_of(&ours(taken), form.hash)));
            let seen = [0, 1].map(|turn| {
                crate::diag::turns::of_a_replay(turn);
                pending.as_ref().is_some_and(runs_ours_now)
            });
            assert_eq!(seen, runs, "{}, {asked:?}", form.hash);
        }
        assert_eq!(PACKETS_BY.each_ref().map(|times| times.load(Relaxed)), counted, "{asked:?}: by the title's, by ours");
        return;
    }
}

#[test]
fn ours_blur_what_shows_through_transparent_surfaces_unasked() {
    if alone("ours_blur_what_shows_through_transparent_surfaces_unasked", &[(SWITCH, "1")]) {
        let its = ["3d002bca51069e01", "f753697c1c03772b"];
        assert!(its.into_iter().all(|hash| put_in_place_of(hash).is_some()));
    }
}

#[test]
fn ours_make_what_burns_and_march_through_its_smoke_unasked_but_on_an_arc() {
    if alone("ours_make_what_burns_and_march_through_its_smoke_unasked_but_on_an_arc", &[(SWITCH, "1")]) {
        let its = ["7842e2ce8ccd9280", "5e3dd99e0f067aee", "bc6ca78d5425c179"];
        assert!(its.into_iter().all(|hash| put_in_place_of(hash).is_some()));
        let on = |vendor: u32| its.map(|hash| of_the_cards_of(vendor).any(|form| form.program == hash));
        assert_eq!([NVIDIA, AMD, INTEL].map(on), [[true; 3], [true; 3], [false; 3]]);
        let of_ours = |hash: &str| PROGRAMS.iter().find(|program| program.hash == hash).expect("one of ours");
        let with_all = |hash: &str| {
            let program = of_ours(hash);
            chosen(program, (Some("1"), false), INTEL, true, false) && program.lot.is_some_and(Lot::wanted)
        };
        assert!(its.into_iter().all(with_all), "an Arc takes them with all the others of our own");
    }
}

#[test]
fn the_digest_of_a_program_moves_with_its_code_and_with_each_of_its_lists() {
    for program in &PROGRAMS {
        let with = |code, lists| Program { code, cuts: &[], lists, ..*program }.digest();
        let mut digests = vec![program.digest(), with(&program.code[1..], program.lists)];
        for n in 0..program.lists.len() {
            let mut lists = program.lists;
            lists[n] = "7 7 77 raw\n";
            digests.push(with(program.code, lists));
        }
        let of_all = digests.len();
        digests.sort_unstable();
        digests.dedup();
        assert_eq!(digests.len(), of_all, "{}", program.hash);
    }
}

#[test]
fn where_a_version_is_kept_the_titles_program_runs_until_ours_is_ready() {
    const READY: &str = "COROQ_TEST_READY";
    let name = "where_a_version_is_kept_the_titles_program_runs_until_ours_is_ready";
    if !simulated::is_the_child() {
        let geforce = that_are(|sheet| sheet.word == "rtx3070");
        assert_eq!(geforce.len(), 1);
        for (set, runs) in [
            (&[][..], "ours"),
            (&[(READY, "none")], "the title's"),
            (&[(READY, "another code")], "the title's"),
            (&[(READY, "ours")], "ours"),
            (&[(READY, "none"), (SWITCH, "1")], "ours"),
            (&[(READY, "ours"), (SWITCH, "0")], "the title's"),
            (&[(READY, "none"), ("COROQ_RR_RT_BLEND", "raw")], "the title's"),
            (&[(READY, "ours"), ("COROQ_RR_RT_BLEND", "raw")], "ours"),
        ] {
            let set: Vec<_> = set.iter().copied().chain(lots_to_ask_for()).collect();
            for (_, said) in simulated::of_cards(&geforce, module_path!(), name, &set) {
                let said: Vec<_> = said.lines().filter_map(|line| line.strip_prefix("card| ")).collect();
                assert_eq!(said, [runs], "{set:?}");
            }
        }
        return;
    }
    crate::host::install_warp_or_say_why();
    let ours: Vec<_> = taken_here().collect();
    let another = |&(hash, [first, ref others @ ..]): &(&'static str, [u8; 32])| {
        let mut code = [first ^ 1; 32];
        code[1..].copy_from_slice(others);
        (hash, code)
    };
    match std::env::var(READY).as_deref() {
        Ok("none") => generation::tests::keep(&[]),
        Ok("another code") => generation::tests::keep(&ours.iter().map(another).collect::<Vec<_>>()),
        Ok(_) => generation::tests::keep(&ours),
        Err(_) => assert!(generation::kept().is_none(), "no version is kept unasked"),
    }
    let renewed = |kept: &generation::Kept| kept.programs_of(every_program().map(|program| program.hash)).len();
    assert_eq!(generation::kept().map_or(ours.len(), renewed), ours.len());
    let titles = left_to_the_title().len();
    let ours_run = titles == 0;
    assert!(ours_run || titles == PROGRAMS.len(), "{titles} of {}", PROGRAMS.len());
    let panes = replaced_by(&of_the_title(&PANES_FILTER)).is_some();
    assert_eq!(panes, ours_run && asked_for(&PANES_FILTER), "the filter of the panes counts where it is asked for");
    println!("\ncard| {}", if ours_run { "ours" } else { "the title's" });
}

#[test]
fn each_lot_takes_its_own_turns_and_the_other_programs_none() {
    let asked = [("COROQ_TURNS", "COROQ_BY_HAND_SUN:1f,COROQ_BY_HAND_SORTS:2f,COROQ_BY_HAND_GROUPS:3f")];
    if !alone("each_lot_takes_its_own_turns_and_the_other_programs_none", &asked) {
        return;
    }
    for program in &PROGRAMS {
        let pending = Pending::holding(made_of(&ours(program), program.hash));
        let made = pending.made.get().and_then(Option::as_ref).expect("made");
        let runs = [0, 1, 2, 3].map(|frame| {
            crate::diag::turns::of_a_replay(frame);
            of_this_turn(&pending, made).stages[0].translated().replaced
        });
        let its = match program.lot.map(|lot| lot.switch) {
            Some("COROQ_BY_HAND_SUN") => [true, false, true, false],
            Some("COROQ_BY_HAND_SORTS") => [true, true, false, false],
            Some("COROQ_BY_HAND_GROUPS") => [true, true, true, false],
            _ => [true; 4],
        };
        assert_eq!(runs, its, "{}", program.hash);
    }
    assert!(!TURNS.takes_turns());
}

fn pending_panes() -> Pending {
    Pending::holding(made_of(&ours(&PANES_FILTER), PANES_FILTER.hash))
}

fn runs_ours_now(pending: &Pending) -> bool {
    let made = pending.made.get().and_then(Option::as_ref).expect("made");
    of_this_turn(pending, made).stages[0].translated().replaced
}

#[test]
fn panes_run_ours_only_while_ray_reconstruction_denoises_smaller_reflections() {
    for blend in ["strip", "raw"] {
        if !is_the_child() {
            let name = "panes_run_ours_only_while_ray_reconstruction_denoises_smaller_reflections";
            let asked = [(SWITCH, "1"), ("COROQ_RR_RT_BLEND", blend), (PANES_SWITCH, "ours")];
            in_a_process_with(module_path!(), name, true, &asked);
            continue;
        }
        crate::host::install_warp();
        assert!(replaced_by(&of_the_title(&PANES_FILTER)).is_some() && !panes_have_every_ray());
        let pending = pending_panes();
        assert!(!runs_ours_now(&pending), "before its first picture");
        evaluated(true, Some(true), false);
        assert!(runs_ours_now(&pending) && panes_have_every_ray());
        full_at_every_tier(true);
        assert!(!runs_ours_now(&pending) && !panes_have_every_ray());
        full_at_every_tier(false);
        assert!(runs_ours_now(&pending));
        evaluated(true, Some(false), false);
        assert!(!runs_ours_now(&pending) && !panes_have_every_ray(), "Super Resolution answers");
        forget();
        assert!(!runs_ours_now(&pending), "Ray Reconstruction is off");
        return;
    }
}

#[test]
fn panes_stay_the_titles_with_its_own_denoisers_or_with_the_switch_off() {
    for asked in [("COROQ_RR_RT_BLEND", "title"), (PANES_SWITCH, "0")] {
        if !is_the_child() {
            let name = "panes_stay_the_titles_with_its_own_denoisers_or_with_the_switch_off";
            in_a_process_with(module_path!(), name, true, &[(SWITCH, "1"), ("COROQ_RR_RT_BLEND", "raw"), asked]);
            continue;
        }
        crate::host::install_warp();
        evaluated(true, Some(true), false);
        assert!(replaced_by(&of_the_title(&PANES_FILTER)).is_none());
        assert!(!panes_have_every_ray());
        return;
    }
}

#[test]
fn panes_take_turns_with_the_titles() {
    let turns = format!("{PANES_SWITCH}:1f");
    let asked =
        [(SWITCH, "1"), ("COROQ_RR_RT_BLEND", "raw"), (PANES_SWITCH, "ours"), ("COROQ_TURNS", turns.as_str())];
    if !alone("panes_take_turns_with_the_titles", &asked) {
        return;
    }
    let pending = pending_panes();
    evaluated(true, Some(true), false);
    let runs = [0, 1, 2, 3, 4].map(|turn| {
        crate::diag::turns::of_a_replay(turn);
        (runs_ours_now(&pending), panes_have_every_ray())
    });
    assert_eq!(runs, [(true, true), (false, false), (true, true), (false, false), (true, true)]);
    assert_eq!(panes_counted(), [2, 3], "the title's, ours");
}

#[test]
fn panes_keep_the_titles_filter_but_have_every_ray_unless_ours_is_asked_for() {
    for asked in [("COROQ_RR_RT_BLEND", "strip"), ("COROQ_RR_RT_BLEND", "raw"), (PANES_SWITCH, "rays")] {
        if !is_the_child() {
            let name = "panes_keep_the_titles_filter_but_have_every_ray_unless_ours_is_asked_for";
            in_a_process_with(module_path!(), name, true, &[(SWITCH, "1"), ("COROQ_RR_RT_BLEND", "raw"), asked]);
            continue;
        }
        crate::host::install_warp();
        let pending = pending_panes();
        assert!(!runs_ours_now(&pending) && !panes_have_every_ray(), "before its first picture");
        evaluated(true, Some(true), false);
        assert!(!runs_ours_now(&pending) && panes_have_every_ray());
        forget();
        assert!(!runs_ours_now(&pending) && !panes_have_every_ray(), "Ray Reconstruction is off");
        assert_eq!(panes_counted(), [3, 0], "the title's, ours");
        return;
    }
}

#[test]
fn the_titles_program_put_off_for_want_of_memory_is_made_once_there_is_room() {
    for blend in ["title", "raw"] {
        if !is_the_child() {
            let name = "the_titles_program_put_off_for_want_of_memory_is_made_once_there_is_room";
            in_a_process_with(module_path!(), name, true, &[(SWITCH, "1"), ("COROQ_RR_RT_BLEND", blend)]);
            continue;
        }
        crate::host::install_warp();
        let program = if asked_for(&PANES_FILTER) { &PANES_FILTER } else { named(RESOLVE) };
        full_at_every_tier(true);
        let pending = Pending { live: true, ..Pending::new(ours(program).to_vec(), None) };
        pending.asked.store(0, Relaxed);
        pressure::room_for(Some(1));
        assert!(!pending.make() && !pending.finished(), "ours without the title's");
        pressure::room_for(None);
        assert!(!pressure::deferred(), "the next pipeline made is kept");
        assert!(pending.make() && pending.available());
        assert!(!runs_ours_now(&pending), "the title's");
        let pending = Pending::holding(made_of(&ours(program), program.hash));
        pressure::room_for(Some(0));
        assert!(runs_ours_now(&pending) && !pressure::deferred(), "nothing else is there yet");
        pressure::room_for(None);
        assert!(!runs_ours_now(&pending), "the title's at a later picture");
        return;
    }
}

#[test]
fn each_card_runs_ours_or_the_titles() {
    if !simulated::is_the_child() {
        of_each_card(module_path!(), "each_card_runs_ours_or_the_titles");
        return;
    }
    crate::host::install_warp_or_say_why();
    let card = sheet().expect("a card");
    let ours: &[&str] = if crate::host::made().is_some() { here() } else { &[] };
    let expected: Vec<_> = PROGRAMS
        .iter()
        .filter(|program| runs_ours(program, card.vendor, has_mesh_shaders(card)))
        .map(|program| program.hash)
        .collect();
    assert_eq!(ours, expected, "{}", card.word);
    for program in &PROGRAMS {
        let its = program.cut_by(|_| None, card.vendor).map_or(program.code, |cut| cut.code);
        assert!(program.code() == its, "{} on {}", program.hash, card.word);
    }
    let run: BTreeMap<_, _> = taken_here().collect();
    let by_themselves = of_the_cards_of(card.vendor).filter(|form| form.without.is_none() || form.unasked);
    let kept: BTreeMap<_, _> = by_themselves.map(|form| (form.program, form.digest)).collect();
    let by_itself = |program: &Program| program.lot.is_none_or(|lot| lot.unasked_by(card.vendor));
    let unasked = |program: &&Program| ours.contains(&program.hash) && by_itself(program);
    assert_eq!(run.len(), PROGRAMS.iter().filter(unasked).count(), "{}", card.word);
    assert!(run.is_empty() || run == kept, "{}: a version does not keep what its cards run", card.word);
}

fn written_in(folder: &PathBuf) {
    std::fs::create_dir_all(folder).expect("a folder");
    for program in every_program() {
        let file = |kind: &str| folder.join(format!("{}.compute.{kind}", program.hash));
        std::fs::write(file("dxil"), program.code).expect("a program");
        let lists = ["cbvs", "srvs", "tsrvs", "tuavs"].into_iter().zip(program.lists);
        for (kind, list) in lists.filter(|(_, list)| !list.is_empty()) {
            std::fs::write(file(kind), list).expect("a list");
        }
    }
}

fn by_the_folder(program: &Program, mut host: HostShader) -> Option<HostShader> {
    let taken = shader_replace::apply_with_original(program.hash, "compute", &mut host).is_some();
    let stores_in_a_buffer = ["buf", "raw"].iter().any(|kind| program.lists[3].contains(kind));
    let foreign = stores_in_a_buffer || picks_buffers_by_number(program) || brings_a_sampler(program);
    assert_eq!(taken, !foreign, "{}: the folder takes no buffer written to, end of the heap or sampler", program.hash);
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
    for program in every_program() {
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
    let (mut ran, mut taken) = (0, 0);
    while let Some(container) = next_container(&mut file) {
        let title = Arc::new(title(short_hash(blake3::hash(&container)), "compute", &container, OnceLock::new()));
        let program = of(&title).unwrap_or_else(|| panic!("{}: no program of ours", title.hash));
        let made = HostPipeline::with_replacements(std::slice::from_ref(&title), None, false);
        let made = made.unwrap_or_else(|refusal| panic!("{}: {:?}", title.hash, refusal.map(why)));
        let wanted = program.lot.is_none_or(Lot::wanted) && runs_ours(program, card.vendor, has_mesh_shaders(card));
        let expected = wanted && missing(card, program.code).is_none();
        assert_eq!(runs(&made), expected, "{} on {}", title.hash, card.word);
        let lists_form = || translate(&title.container, false, None, 0, true).expect("the lists' form");
        let form = lists_form().host;
        let foreign: Vec<_> = known_views_of(program).into_iter().filter(|&(table, entry)| !reads(&form, table, entry)).collect();
        let (views, constants) = (&form.slot_views, &form.constant_reads);
        assert!(foreign.is_empty(), "{}: {foreign:?} are not the title's, {views:?}, {constants:?}", title.hash);
        let plain = translate(&title.container, false, None, 0, false).expect("the title's form");
        assert_eq!(lists_form().host.static_samplers, plain.host.static_samplers, "{}: the samplers of both forms", title.hash);
        if runs(&made)
            && by_folder
            && let Some(folders) = by_the_folder(program, lists_form().host)
        {
            let host = HostShader { dxil: program.code.to_vec(), ..made.stages[0].translated().host.clone() };
            assert_eq!(host, folders, "{} on {}", title.hash, card.word);
        }
        let broken = Program { code: &program.code[..program.code.len() / 2], cuts: &[], ..*program };
        let made = made_of(&[Arc::new(written(&title, &broken, lists_form()).expect("ours"))], program.hash);
        assert!(!runs(&made) && made.stages[0].shader.hash == title.hash, "{} on {}: the title's", title.hash, card.word);
        ran += 1;
        taken += usize::from(expected);
    }
    println!("\ncard| {ran} programs, {taken} of ours, then the title's at a refusal, and {} of the title's", ran - taken);
}
