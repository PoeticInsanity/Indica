// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

use coroq_shader::HwStage;
use coroq_shader::emit::tried::{FEWER_WAITS, FORKS, KEEP, PLAIN_PRODUCTS, SLOT_SHIFTS};
use coroq_shader::emit::{self, key};

use super::super::super::{EVERY_COMPUTE, Plan, Role, Taken, context_before, exact_key, set_role, warm};
use super::*;
use crate::pipeline::containers::{self, short_hash};
use crate::pipeline::generation::{Cards, FILE, Form, Package, SWITCH, Way};
use crate::pipeline::host::HostPipeline;
use crate::pipeline::manifest::{DISPATCHED_FILE, SLOW_FILE};
use crate::pipeline::{shader_cache, shader_replace};
use crate::submission::draw::title_for_test::{a_process_for, in_a_process_with, is_the_child};

const FOLDER_VAR: &str = "COROQ_TEST_GENERATION_FOLDER";
const STEP_VAR: &str = "COROQ_TEST_GENERATION_STEP";
const AFTER_ANOTHER: &str = "a_program_renewed_is_the_only_one_made_again";
const NEW_PLAYER: &str = "a_new_player_has_the_renewed_programs_in_the_same_pass";
const ESSENTIAL: &str = "the_essential_part_has_every_compute_program_of_the_title";
const BY_TURNS: &str = "the_preparation_makes_both_forms_of_the_programs_of_this_machine";
const PROGRAMS_HERE: &str = "COROQ_TEST_PROGRAMS";
const PROGRAMS: u32 = 6;
const RENEWED: u32 = 3;
const COMPUTE: u8 = 5;
const MESH: u8 = 7;
const BASE_SOURCE: [u8; 32] = [7; 32];

struct Folder(PathBuf);

impl Folder {
    fn pipelines(&self) -> PathBuf {
        self.0.join("pipelines")
    }

    fn package(&self) -> PathBuf {
        self.0.join("engine").join(FILE)
    }

    fn journals(&self, kind: &str) -> Vec<(String, String)> {
        let folder = self.pipelines().join(super::super::FOLDER).read_dir().into_iter().flatten().flatten();
        let mut found: Vec<(String, String)> = folder
            .map(|entry| (entry.file_name().into_string().unwrap(), entry.path()))
            .filter(|(name, _)| name.ends_with(kind))
            .map(|(name, path)| (name, std::fs::read_to_string(path).unwrap()))
            .collect();
        found.sort();
        found
    }
}

fn words(into: &mut [u8], at: usize, words: &[u32]) {
    for (n, word) in words.iter().enumerate() {
        into[at + 4 * n..][..4].copy_from_slice(&word.to_le_bytes());
    }
}

fn compute_program(threads: u32) -> Vec<u8> {
    const END_OF_PROGRAM: u32 = 0xBF81_0000;
    const RECORD: usize = 0x68;
    const STAGE_DATA: usize = RECORD + 0x54;
    const CODE: usize = STAGE_DATA + 0x40;
    let mut payload = vec![0u8; CODE + 4];
    payload[..8].copy_from_slice(&6u64.to_le_bytes());
    for slot in [0x08, 0x10, 0x18, 0x20, 0x28, 0x30, 0x48] {
        payload[slot..slot + 8].copy_from_slice(&0xDEAD_BEEF_DEAD_BEEFu64.to_le_bytes());
    }
    words(&mut payload, 0x60, &[RECORD as u32, 0]);
    words(&mut payload, RECORD, &[CODE as u32, 0, 4, 0]);
    words(&mut payload, RECORD + 0x50, &[4 | 31 << 20]);
    words(&mut payload, STAGE_DATA + 0x28, &[threads, 1, 1]);
    words(&mut payload, CODE, &[END_OF_PROGRAM]);
    let programs = [b"FSSM".to_vec(), 0x101u32.to_le_bytes().to_vec(), (payload.len() as u64).to_le_bytes().to_vec(), payload].concat();
    let mut packed = vec![0u8; zlib_rs::compress_bound(programs.len())];
    let (packed, done) = zlib_rs::compress_slice(&mut packed, &programs, zlib_rs::DeflateConfig::new(6));
    assert_eq!(done, zlib_rs::ReturnCode::Ok);
    let native = [
        b"XBCH".to_vec(),
        3u32.to_le_bytes().to_vec(),
        (packed.len() as u64).to_le_bytes().to_vec(),
        (programs.len() as u64).to_le_bytes().to_vec(),
        packed.to_vec(),
    ]
    .concat();
    let mut part = vec![0u8; 0x18];
    part.extend_from_slice(b"XDAT");
    for word in [1, 0x24, 0x0d, 0x30, native.len() as u32] {
        part.extend_from_slice(&u32::to_le_bytes(word));
    }
    part.extend_from_slice(&native);
    let body = [b"DXIL".to_vec(), (part.len() as u32).to_le_bytes().to_vec(), part].concat();
    let mut container = b"DXBC".to_vec();
    container.extend_from_slice(&[0; 16]);
    for word in [1, 36 + body.len() as u32, 1, 36] {
        container.extend_from_slice(&u32::to_le_bytes(word));
    }
    container.extend_from_slice(&body);
    container
}

fn hash_of(threads: u32) -> String {
    short_hash(blake3::hash(&compute_program(threads)))
}

fn title(folder: &Folder, programs: &[Vec<u8>]) {
    let bodies: Vec<&[u8]> = programs.iter().map(Vec::as_slice).collect();
    coroq_base::store::append_containers(&folder.pipelines().join(coroq_base::store::CONTAINERS), 0, &bodies).unwrap();
    let mut list = created::TAG.to_vec();
    for program in programs {
        let hash = u64::from_str_radix(&short_hash(blake3::hash(program)), 16).unwrap();
        let (stage, state) = if key::translation_stage(program) == Some(HwStage::Ms) { (MESH, 1) } else { (COMPUTE, 0) };
        let record = [&[1, stage][..], &hash.to_le_bytes(), &[state]].concat();
        list.extend_from_slice(&(record.len() as u32).to_le_bytes());
        list.extend_from_slice(&record);
    }
    std::fs::write(folder.pipelines().join(created::FILE), list).unwrap();
}

fn programs(renewed: &[(u32, u32)]) -> HashMap<u64, u32> {
    let program = |threads: u32| u64::from_str_radix(&hash_of(threads), 16).unwrap();
    renewed.iter().map(|&(threads, revision)| (program(threads), revision)).collect()
}

fn package(renewed: &[(u32, u32)]) -> Package {
    crate::submission::descriptor::host::probe_view_limit();
    let settings = key::effective_settings_with(emit::promote_bindings_for_this_pc(false));
    let signature = key::signature_of(&settings);
    let (vendor, device) = crate::host::vendor_profile::card();
    let renewed = programs(renewed);
    Package {
        here: exact_key().unwrap().to_owned(),
        base: "5f".repeat(32),
        base_by_maker: Vec::new(),
        tables: "04".repeat(32),
        by_cores: false,
        switches: vec!["COROQ_SHADER_OPT".into()],
        forms: vec![Form { signature, was: [2; 16], source: BASE_SOURCE, amd: 0, rules: HashMap::new(), renewed }],
        digests: Vec::new(),
        cards: vec![Cards { vendor, devices: device..=device, files: Vec::new(), left: Vec::new() }],
    }
}

fn installed(folder: &Folder, renewed: Option<&[(u32, u32)]>, preparing: bool) {
    unsafe { std::env::set_var("COROQ_DRIVER_CACHE_TRIM", "0") };
    crate::platform::processors::few_cores::choose();
    shader_cache::use_shader_cache(folder.0.join("shaders"));
    crate::host::install_warp();
    if let Some(renewed) = renewed {
        std::fs::write(folder.package(), package(renewed).text()).unwrap();
    }
    shader_replace::open().expect("the replacements");
    assert!(generation::kept().is_none(), "nothing is decided before the store is known");
    assert_eq!(emit::promote_bindings_settled(), None);
    crate::pipeline::use_pipeline_cache(folder.pipelines());
    if preparing {
        set_role(Role::Single);
    }
}

fn started(folder: &Folder, preparing: bool) {
    installed(folder, None, preparing);
}

fn prepare() -> usize {
    let plan = Plan::load(Taken::None).expect("a plan");
    let left = plan.outstanding();
    println!("left {left}, renewed {:?}", plan.renewed());
    let built = plan.build(&AtomicBool::new(false), |_| Ok(())).expect("a preparation");
    assert_eq!((built.done, built.failed), (left, 0), "{built}");
    plan.settle().expect("a journal");
    left
}

fn left() -> (usize, Option<usize>) {
    let plan = Plan::load(Taken::None).expect("a plan");
    plan.settle().expect("a journal");
    (plan.outstanding(), plan.renewed().map(|again| again.left))
}

fn translated_now() -> u64 {
    let before = shader_cache::counts().1;
    for threads in 1..=PROGRAMS {
        let shader = containers::shader("compute", &compute_program(threads));
        assert!(shader.translated().is_some(), "{threads} threads");
    }
    shader_cache::counts().1 - before
}

fn way_of(threads: u32) -> Way {
    let program = u64::from_str_radix(&hash_of(threads), 16).unwrap();
    generation::kept().expect("the programs before are kept").way(program)
}

fn the_views_are_read_as_the_version_before_did() {
    let (now, before) = (emit::global_promote_bindings_enabled(), emit::promote_bindings_for_this_pc(false));
    assert_eq!(now, before, "the same way to the views");
}

fn records() -> Vec<String> {
    created::offline_list(blobs::dir().unwrap()).unwrap().iter().map(created::Listed::key).collect()
}

fn a_new_player_prepares_all(folder: &Folder) {
    installed(folder, Some(&[(RENEWED, 1)]), true);
    assert_eq!(way_of(RENEWED), Way::Renewed(1));
    assert_eq!(way_of(RENEWED + 1), Way::Before);
    assert_eq!(prepare(), PROGRAMS as usize);
}

fn the_version_before_prepares_all(folder: &Folder) {
    installed(folder, Some(&[]), true);
    let package = generation::package().expect("a proof that holds");
    let context = context_before(package, &package.forms[0]).expect("a context");
    assert_eq!(generation::kept().expect("the programs before are kept").context(), context);
    the_views_are_read_as_the_version_before_did();
    assert_eq!(prepare(), PROGRAMS as usize);
}

fn the_version_before_lacks_only_the_renewed_one(folder: &Folder) {
    started(folder, true);
    assert_eq!(left(), (1, Some(0)));
}

fn nothing_changed_nothing_is_made(folder: &Folder) {
    started(folder, true);
    assert_eq!(left(), (0, Some(0)));
    assert_eq!(translated_now(), 0);
}

fn the_game_goes_on_as_before(folder: &Folder) {
    started(folder, false);
    the_views_are_read_as_the_version_before_did();
    assert_eq!(way_of(RENEWED), Way::Held(1));
    assert_eq!(way_of(RENEWED + 1), Way::Before);
    assert!(records().iter().all(|key| warm(key)), "every pipeline is ready");
    assert_eq!(translated_now(), 0, "nothing is translated beside the game");
}

fn one_changed_one_is_made(folder: &Folder) {
    started(folder, true);
    assert_eq!(way_of(RENEWED), Way::Renewed(1));
    assert_eq!(prepare(), 1);
    assert_eq!(shader_cache::counts().1, 1, "one translation");
}

fn the_game_takes_the_renewed_one(folder: &Folder) {
    started(folder, false);
    assert_eq!(way_of(RENEWED), Way::Renewed(1));
    assert!(records().iter().all(|key| warm(key)), "every pipeline is ready");
    assert_eq!(translated_now(), 0, "nothing is translated beside the game");
}

fn another_revision_is_made_alone(folder: &Folder) {
    started(folder, true);
    let plan = Plan::load(Taken::None).expect("a plan");
    assert_eq!((plan.outstanding(), plan.renewed().map(|again| again.left)), (1, Some(1)));
}

type Step = (&'static str, &'static [(u32, u32)], fn(&Folder));

const STEPS: [Step; 8] = [
    ("the version before", &[], the_version_before_prepares_all),
    ("nothing changed", &[], nothing_changed_nothing_is_made),
    ("the game first", &[(RENEWED, 1)], the_game_goes_on_as_before),
    ("one changed", &[(RENEWED, 1)], one_changed_one_is_made),
    ("nothing left", &[(RENEWED, 1)], nothing_changed_nothing_is_made),
    ("the game next", &[(RENEWED, 1)], the_game_takes_the_renewed_one),
    ("back to the version before", &[], nothing_changed_nothing_is_made),
    ("another revision", &[(RENEWED, 2)], another_revision_is_made_alone),
];

const STEPS_OF_A_NEW_PLAYER: [Step; 4] = [
    ("a new player", &[(RENEWED, 1)], a_new_player_prepares_all),
    ("nothing left", &[(RENEWED, 1)], nothing_changed_nothing_is_made),
    ("the game", &[(RENEWED, 1)], the_game_takes_the_renewed_one),
    ("back to the version before", &[], the_version_before_lacks_only_the_renewed_one),
];

fn run(folder: &Folder, name: &str, step: &str) {
    let of_this_version_alone: &[_] = &[("COROQ_FEW_CORES_LISTS", "1"), ("COROQ_LISTS_UNDER_GIB", "1048576")];
    let output = a_process_for(module_path!(), name, true)
        .envs(if name == AFTER_ANOTHER { of_this_version_alone } else { &[] }.iter().copied())
        .env(FOLDER_VAR, &folder.0)
        .env(STEP_VAR, step)
        .env(SWITCH, "1")
        .env("COROQ_SHADER_REPLACE", folder.0.join("engine").join("shader-replace"))
        .output()
        .expect("a process");
    let said = String::from_utf8_lossy(&output.stdout);
    let passed = output.status.success() && said.contains("1 passed");
    assert!(passed, "{step}: {}\n{said}\n{}", output.status, String::from_utf8_lossy(&output.stderr));
}

fn as_the_child(steps: &[Step]) -> bool {
    if !is_the_child() {
        return false;
    }
    let folder = Folder(std::env::var_os(FOLDER_VAR).expect("a folder").into());
    let asked = std::env::var(STEP_VAR).expect("a step");
    steps.iter().find(|(step, ..)| *step == asked).expect("a known step").2(&folder);
    true
}

fn a_folder(name: &str) -> Folder {
    a_folder_of(name, &(1..=PROGRAMS).map(compute_program).collect::<Vec<_>>())
}

fn a_folder_of(name: &str, programs: &[Vec<u8>]) -> Folder {
    let folder = Folder(std::env::temp_dir().join(format!("coroq-renewed-{name}-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&folder.0);
    std::fs::create_dir_all(folder.pipelines()).unwrap();
    std::fs::create_dir_all(folder.0.join("engine").join("shader-replace")).unwrap();
    std::fs::write(folder.0.join("engine").join("shader-replace").join("note.txt"), "no replacement").unwrap();
    title(&folder, programs);
    folder
}

fn all_steps(folder: &Folder, name: &str, steps: &[Step]) {
    let mut first = None;
    for (step, renewed, _) in steps {
        if folder.package().exists() {
            say(folder, renewed);
        }
        run(folder, name, step);
        let journals = folder.journals(".keys");
        let first = first.get_or_insert_with(|| journals.clone());
        assert_eq!(&journals, first, "{step}: the receipts of the version before are left alone");
    }
}

fn receipts_begun_by(text: &str, word: &str) -> usize {
    text.lines().filter(|line| line.starts_with(word)).count()
}

fn say(folder: &Folder, renewed: &[(u32, u32)]) {
    let text = std::fs::read_to_string(folder.package()).unwrap();
    let mut package = Package::parse(&text).unwrap();
    package.forms[0].renewed = programs(renewed);
    std::fs::write(folder.package(), package.text()).unwrap();
}

#[test]
fn a_program_renewed_is_the_only_one_made_again() {
    if as_the_child(&STEPS) {
        return;
    }
    let folder = a_folder("after");
    all_steps(&folder, AFTER_ANOTHER, &STEPS);
    let (before, renewed) = (folder.journals(".keys"), folder.journals(".renewed"));
    assert_eq!([before.len(), renewed.len()], [1, 1]);
    assert_eq!(before[0].1.lines().count(), PROGRAMS as usize, "{before:?}");
    assert_eq!(["made ", "ready "].map(|word| receipts_begun_by(&renewed[0].1, word)), [1, 1], "{renewed:?}");
    let _ = std::fs::remove_dir_all(&folder.0);
}

#[test]
fn a_new_player_has_the_renewed_programs_in_the_same_pass() {
    if as_the_child(&STEPS_OF_A_NEW_PLAYER) {
        return;
    }
    let folder = a_folder("new");
    all_steps(&folder, NEW_PLAYER, &STEPS_OF_A_NEW_PLAYER);
    let (before, renewed) = (folder.journals(".keys"), folder.journals(".renewed"));
    assert_eq!([before.len(), renewed.len()], [1, 1]);
    assert_eq!(before[0].1.lines().count(), PROGRAMS as usize - 1, "{before:?}");
    assert_eq!(["made ", "ready "].map(|word| receipts_begun_by(&renewed[0].1, word)), [1, 1], "{renewed:?}");
    let _ = std::fs::remove_dir_all(&folder.0);
}

#[test]
fn the_essential_part_has_every_compute_program_of_the_title() {
    if is_the_child() {
        started(&Folder(std::env::var_os(FOLDER_VAR).expect("a folder").into()), true);
        let all = Plan::load(Taken::None).expect("a plan").essential().expect("the essential part").total;
        assert_eq!(format!("{} of {all}", prepare()), std::env::var(STEP_VAR).expect("what is left"));
        return;
    }
    let folder = a_folder("essential");
    let pipelines = folder.pipelines();
    let keys: Vec<_> = created::offline_list(&pipelines).unwrap().iter().map(created::Listed::key).collect();
    std::fs::write(pipelines.join(DISPATCHED_FILE), keys[..2].join("\n")).unwrap();
    std::fs::write(pipelines.join(SLOW_FILE), format!("{} - 12000\n{} - 1500\n", keys[2], keys[3])).unwrap();
    let replace = folder.0.join("engine").join("shader-replace");
    for (every_compute, left) in [("0", "3 of 3"), ("", "3 of 6"), ("", "0 of 6")] {
        let more = [
            (FOLDER_VAR, folder.0.to_str().unwrap()),
            (STEP_VAR, left),
            ("COROQ_SHADER_REPLACE", replace.to_str().unwrap()),
            ("COROQ_PRECOMPILE_SCOPE", "essential"),
            (EVERY_COMPUTE, every_compute),
        ];
        in_a_process_with(module_path!(), ESSENTIAL, true, &more);
    }
    let _ = std::fs::remove_dir_all(&folder.0);
}

fn the_game_makes_every_pipeline(folder: &Folder) {
    started(folder, false);
    let containers = created::containers();
    for listed in &created::list() {
        let shaders = listed.shaders(&containers, &mut created::Resolution::default()).expect("its programs");
        assert!(HostPipeline::with_replacements(&shaders, listed.graphics().as_deref(), false).is_ok(), "{shaders:?}");
        let blob = blobs::named().expect("the name of its blob");
        assert!(super::super::super::noted(&listed.key(), &blob), "{shaders:?}: the receipt names another blob");
    }
    blobs::end();
}

#[test]
#[ignore = "reads the programs of the folder COROQ_TEST_PROGRAMS"]
fn the_preparation_makes_both_forms_of_the_programs_of_this_machine() {
    if is_the_child() {
        let folder = Folder(std::env::var_os(FOLDER_VAR).expect("a folder").into());
        if std::env::var(STEP_VAR).is_ok_and(|step| step == "the preparation") {
            started(&folder, true);
            prepare();
        } else {
            the_game_makes_every_pipeline(&folder);
        }
        let [draw, compute] = HostPipeline::made_in_two_forms();
        return println!("\nmade| {draw} {compute} {} {}", shader_cache::counts().1, blobs::compiled_total());
    }
    let files = std::path::PathBuf::from(std::env::var_os(PROGRAMS_HERE).expect(PROGRAMS_HERE)).read_dir();
    let programs: Vec<Vec<u8>> = files.unwrap().map(|file| std::fs::read(file.unwrap().path()).unwrap()).collect();
    let folder = a_folder_of("turns", &programs);
    let made = |step: &str, turns: &str| {
        let output = a_process_for(module_path!(), BY_TURNS, true)
            .env(FOLDER_VAR, &folder.0)
            .env(STEP_VAR, step)
            .env("COROQ_TURNS", turns)
            .envs([KEEP, FORKS].map(|switch| (switch, "0")))
            .env(SLOT_SHIFTS, "1")
            .env("COROQ_CARD_AS", "rtx5080")
            .env("COROQ_SHADER_REPLACE", folder.0.join("engine").join("shader-replace"))
            .output()
            .expect("a process");
        let said = String::from_utf8_lossy(&output.stdout);
        let passed = output.status.success() && said.contains("1 passed");
        assert!(passed, "{step}, {turns}: {}\n{said}\n{}", output.status, String::from_utf8_lossy(&output.stderr));
        let counts = said.lines().find_map(|line| line.strip_prefix("made| ")).expect("what was made");
        println!("{step}, {turns:?}: {counts} (second forms of draws and of compute, translations, pipelines compiled)");
        let counts: Vec<usize> = counts.split(' ').map(|count| count.parse().unwrap()).collect();
        [counts[0], counts[1], counts[2], counts[3]]
    };
    let each = [KEEP, FORKS, SLOT_SHIFTS, FEWER_WAITS, PLAIN_PRODUCTS].map(|switch| format!("{switch}:8f"));
    let together = each.join(",");
    let [draw, compute, translated, compiled] = made("the preparation", &together);
    assert!(draw > 0 && compute > 0 && translated > programs.len(), "{draw} and {compute} of {} programs", programs.len());
    assert_eq!(compiled, programs.len() + draw + compute);
    assert_eq!(made("the game", &together), [draw, compute, 0, 0]);
    assert_eq!(made("the game", ""), [0; 4]);
    let changed = [[true, false], [true, false], [true, true], [false, true], [false, true]];
    for (one, changes) in each.iter().zip(changed) {
        let [draw, compute, translated, compiled] = made("the game", one);
        assert_eq!([draw > 0, compute > 0], changes, "{one}: what it changes, {draw} and {compute}");
        assert!(translated > 0 && compiled <= draw + compute, "{one}: the game makes what the preparation did not");
        assert_eq!(made("the game", one), [draw, compute, 0, 0]);
    }
    let _ = std::fs::remove_dir_all(&folder.0);
}
