// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use coroq_base::code_only;
use coroq_shader::emit::{self, Vendor, key::translation_format as key_format};

use super::super::{code_digest, translator};
use super::build_key;

#[path = "../../../../coroq-shader/build/adapter.rs"]
mod adapter;
#[path = "../../../../coroq-shader/build/identity.rs"]
mod identity;
#[allow(dead_code)]
#[path = "../../../../coroq-shader/build/key.rs"]
mod key;

use adapter::{AMD, Files, INTEL, MAKERS, Maker, NVIDIA};
use identity::{Digest, Identities};
use key::{Part, Parts, Tok};

const ASKED_ON_EVERY_CARD: &[(&str, usize)] = &[
    ("emit/any_width.rs: Intel any_width", 1),
    ("emit/any_width.rs: Intel intel_profile", 1),
    ("emit/bitcode/opt.rs: Vendor::Amd", 1),
    ("emit/bitcode/opt/early.rs: AMD amd_profile", 1),
    ("emit/bitcode/opt/early.rs: AMD dimensions", 1),
    ("emit/bitcode/opt/zero_tests.rs: Vendor::Amd", 1),
    ("emit/by_hash.rs: Vendor::Amd", 1),
    ("emit/by_hash.rs: Vendor::Nvidia", 2),
    ("emit/key.rs: AMD OWN_SWITCHES", 3),
    ("emit/key.rs: AMD amd_profile", 1),
    ("emit/key.rs: Intel OWN_SWITCHES", 3),
    ("emit/key.rs: Intel intel_profile", 1),
    ("emit/key.rs: NVIDIA OWN_SWITCHES", 3),
    ("emit/key.rs: NVIDIA own_lights", 1),
    ("emit/lower.rs: AMD MAX_MIN", 1),
    ("emit/lower.rs: Intel VIEW_INTEGER", 1),
    ("emit/lower.rs: Intel VIEW_SIGNED", 1),
    ("emit/lower.rs: Vendor::Amd", 2),
    ("emit/lower.rs: Vendor::Intel", 2),
    ("emit/mod.rs: AMD amd_profile", 1),
    ("emit/mod.rs: AMD rdna3", 1),
    ("emit/mod.rs: Intel intel_profile", 2),
    ("emit/mod.rs: Intel wide_forms", 1),
    ("emit/mod.rs: Intel wide_light", 1),
    ("emit/mod.rs: Vendor::Amd", 2),
    ("emit/mod.rs: Vendor::Intel", 6),
    ("emit/mod.rs: Vendor::Nvidia", 1),
    ("emit/mod.rs: exact_check", 1),
    ("emit/native_float.rs: Vendor::Nvidia", 1),
    ("emit/profile.rs: Vendor::Amd", 3),
    ("emit/profile.rs: Vendor::Intel", 3),
    ("emit/profile.rs: Vendor::Nvidia", 3),
    ("emit/promoted.rs: Intel intel_profile", 1),
    ("emit/promoted.rs: Intel table_atomics", 1),
    ("emit/shader.rs: AMD kept_first_lane", 1),
    ("emit/shader.rs: AMD kept_heap_marks", 1),
    ("emit/shader.rs: Intel intel_profile", 1),
    ("emit/shader.rs: Intel last_waits", 1),
    ("emit/shader.rs: Vendor::Amd", 1),
    ("emit/shader.rs: Vendor::Nvidia", 1),
    ("emit/shader.rs: exact_check", 1),
];

fn sources() -> Files {
    let mut files = Files::new();
    let mut rest = emit::key::TOLD;
    while let Some((head, after)) = rest.split_once('\n') {
        let (rel, length) = head.rsplit_once(' ').expect("a file and its length");
        let (text, next) = after.split_at(length.parse().expect("a length"));
        files.insert(rel.to_owned(), text.to_owned());
        rest = next;
    }
    files
}

fn identities(files: &Files, makers: &[Maker<'_>; 3]) -> Result<Identities, Vec<String>> {
    let parts = Parts { parts: files.keys().map(|rel| (rel.clone(), Part::Key)).collect(), unsure: None };
    identity::of(files, &parts, false, makers)
}

fn keys(files: &Files, makers: &[Maker<'_>; 3]) -> [Digest; 3] {
    let made = identities(files, makers).unwrap_or_else(|lost| panic!("{lost:#?}"));
    [made.common, made.amd, made.intel]
}

fn moved(before: [Digest; 3], files: &Files, makers: &[Maker<'_>; 3]) -> [bool; 3] {
    let now = keys(files, makers);
    [0, 1, 2].map(|at| now[at] != before[at])
}

fn opens_attribute(t: &[Tok], k: usize) -> bool {
    t.get(k) == Some(&Tok::Punct(b'#')) && t.get(k + 1) == Some(&Tok::Punct(b'['))
}

fn live(text: &str) -> Vec<Tok> {
    let t = key::tokens(text);
    let mut kept = Vec::with_capacity(t.len());
    let mut k = 0;
    while k < t.len() {
        if !opens_attribute(&t, k) {
            kept.push(t[k].clone());
            k += 1;
            continue;
        }
        let end = key::group_end(&t, k + 1);
        let attribute = &t[k + 2..end - 1];
        if attribute != [Tok::Ident("test".into())] && !key::test_cfg(attribute) {
            kept.extend_from_slice(&t[k..end]);
            k = end;
            continue;
        }
        k = end;
        while opens_attribute(&t, k) {
            k = key::group_end(&t, k + 1);
        }
        k = item_end(&t, k);
    }
    kept
}

fn item_end(t: &[Tok], mut k: usize) -> usize {
    const WORDS: [&str; 21] = [
        "async", "const", "enum", "extern", "fn", "for", "if", "impl", "let", "loop", "match", "mod", "pub", "return",
        "static", "struct", "trait", "type", "unsafe", "use", "while",
    ];
    let item = matches!(t.get(k), Some(Tok::Ident(word)) if WORDS.contains(&word.as_str()));
    while let Some(tok) = t.get(k) {
        match tok {
            Tok::Punct(b'{') => return key::group_end(t, k),
            Tok::Punct(b'(' | b'[') => k = key::group_end(t, k),
            Tok::Punct(b';') => return k + 1,
            Tok::Punct(b',') if !item => return k + 1,
            Tok::Punct(b'}') => return k,
            _ => k += 1,
        }
    }
    k
}

#[derive(Default)]
struct Names<'a> {
    functions: BTreeSet<&'a str>,
    methods: BTreeSet<&'a str>,
    items: BTreeSet<&'a str>,
}

fn names<'a>(code: impl Iterator<Item = &'a Vec<Tok>>) -> Names<'a> {
    let mut names = Names::default();
    for t in code {
        let mut blocks = Vec::new();
        let mut of_a_type = false;
        for (k, tok) in t.iter().enumerate() {
            let word = match tok {
                Tok::Punct(b'{') => {
                    blocks.push(std::mem::take(&mut of_a_type));
                    continue;
                }
                Tok::Punct(b'}') => {
                    blocks.pop();
                    continue;
                }
                Tok::Ident(word) => word.as_str(),
                _ => continue,
            };
            let first = match k.checked_sub(1).map(|k| &t[k]) {
                None | Some(Tok::Punct(b'{' | b'}' | b';' | b']' | b')')) => true,
                Some(Tok::Ident(before)) => matches!(before.as_str(), "pub" | "unsafe"),
                _ => false,
            };
            if matches!(word, "impl" | "trait") && first {
                of_a_type = true;
            }
            if !matches!(word, "fn" | "struct" | "enum" | "const" | "static" | "type" | "trait" | "union") {
                continue;
            }
            let mut rest = t[k + 1..].iter().skip_while(|tok| **tok == Tok::Ident("mut".into()));
            let Some(Tok::Ident(name)) = rest.next() else { continue };
            if matches!(name.as_str(), "_" | "async" | "extern" | "fn" | "unsafe") {
                continue;
            }
            let kind = match (word, blocks.last()) {
                ("fn", Some(true)) => &mut names.methods,
                ("fn", _) => &mut names.functions,
                _ => &mut names.items,
            };
            kind.insert(name);
        }
    }
    names
}

fn asked<'a>(t: &'a [Tok], own: &Names<'_>, everyones: &Names<'_>) -> Vec<&'a str> {
    let follows = |k: usize, c: u8| t.get(k + 1) == Some(&Tok::Punct(c));
    let leads_on = |k: usize| follows(k, b':') && follows(k + 1, b':') && matches!(t.get(k + 3), Some(Tok::Ident(_)));
    let mut asked = Vec::new();
    for (k, tok) in t.iter().enumerate() {
        let Tok::Ident(word) = tok else { continue };
        let word = word.as_str();
        let function = own.functions.contains(word) && !everyones.functions.contains(word);
        let method = own.methods.contains(word) && !everyones.methods.contains(word);
        let item = own.items.contains(word) && !everyones.items.contains(word);
        let found = match k.checked_sub(1).map(|k| &t[k]) {
            Some(Tok::Punct(b'.')) => method && (follows(k, b'(') || follows(k, b':')),
            Some(Tok::Punct(b':')) => {
                item || !leads_on(k) && (function || method && !everyones.functions.contains(word))
            }
            Some(Tok::Ident(before)) if before == "fn" => false,
            _ => item || function && follows(k, b'('),
        };
        if found {
            asked.push(word);
        }
    }
    asked
}

fn makers_named(t: &[Tok]) -> impl Iterator<Item = &str> {
    t.windows(4).filter_map(|w| match w {
        [Tok::Ident(vendor), Tok::Punct(b':'), Tok::Punct(b':'), Tok::Ident(name)]
            if vendor == "Vendor" && matches!(name.as_str(), "Amd" | "Intel" | "Nvidia") =>
        {
            Some(name.as_str())
        }
        [Tok::Ident(vendor), Tok::Punct(b':'), Tok::Punct(b':'), Tok::Punct(b'{' | b'*')] if vendor == "Vendor" => {
            Some("*")
        }
        _ => None,
    })
}

fn modules(t: &[Tok]) -> impl Iterator<Item = &str> {
    t.windows(2).filter_map(|w| match w {
        [Tok::Ident(word), Tok::Ident(name)] if word == "mod" => Some(name.as_str()),
        _ => None,
    })
}

fn stem(rel: &str) -> &str {
    let rel = rel.trim_end_matches(".rs").trim_end_matches("/mod");
    rel.rsplit('/').next().unwrap_or(rel)
}

struct Seen<'a> {
    times: usize,
    file: &'a str,
    made: bool,
    of_another: bool,
}

fn words(code: &BTreeMap<String, Vec<Tok>>) -> BTreeMap<&str, Seen<'_>> {
    let mut words = BTreeMap::new();
    for (file, t) in code {
        for (k, tok) in t.iter().enumerate() {
            let Tok::Ident(word) = tok else { continue };
            let (made, of_another) = match k.checked_sub(1).map(|k| &t[k]) {
                Some(Tok::Ident(before)) if before == "mod" => continue,
                Some(Tok::Ident(before)) => {
                    (matches!(before.as_str(), "fn" | "struct" | "enum" | "const" | "static" | "type" | "trait"), false)
                }
                before => (false, matches!(before, Some(Tok::Punct(b'.' | b':')))),
            };
            words.entry(word.as_str()).or_insert(Seen { times: 0, file, made, of_another }).times += 1;
        }
    }
    words
}

fn left_to_every_card(files: &Files, makers: &[Maker<'_>; 3]) -> BTreeMap<String, usize> {
    let mut whole = files.clone();
    let mut lost = adapter::without_emulation(&mut whole);
    lost.extend(adapter::without_mesh_fold(&mut whole));
    let mut shared = whole.clone();
    for maker in makers {
        lost.extend(adapter::without(&mut shared, maker));
    }
    let [whole, shared] = [whole, shared]
        .map(|files| files.iter().map(|(rel, text)| (rel.clone(), live(text))).collect::<BTreeMap<String, Vec<Tok>>>());
    let mut left = BTreeMap::new();
    let mut note = |what: String| *left.entry(what).or_insert(0) += 1;
    lost.into_iter().for_each(&mut note);
    let everyones = names(shared.values());
    let declared: BTreeSet<&str> = shared.values().flat_map(|t| modules(t)).collect();
    let stems: BTreeSet<&str> = shared.keys().map(|rel| stem(rel)).collect();
    for (rel, t) in &shared {
        makers_named(t).for_each(|name| note(format!("{rel}: Vendor::{name}")));
        for _ in t.iter().filter(|tok| matches!(tok, Tok::Ident(word) if word == "exact_check")) {
            note(format!("{rel}: exact_check"));
        }
        if rel != "lib.rs" && !declared.contains(stem(rel)) {
            note(format!("{rel}: declared by nothing left"));
        }
    }
    for maker in makers {
        let own = names(maker.files.iter().filter_map(|&rel| whole.get(rel)));
        for (rel, t) in &shared {
            asked(t, &own, &everyones).iter().for_each(|word| note(format!("{rel}: {} {word}", maker.cards)));
        }
        for &file in maker.files {
            for (rel, t) in &shared {
                let gone = |name: &&str| *name == stem(file) && !stems.contains(name);
                modules(t).filter(gone).for_each(|name| note(format!("{rel}: mod {name}")));
            }
            let others = |name: &&str| !name.eq_ignore_ascii_case(maker.cards);
            let named = whole.get(file).map(Vec::as_slice).unwrap_or_default();
            makers_named(named).filter(others).for_each(|name| note(format!("{file}: Vendor::{name}")));
        }
    }
    let all = words(&whole);
    for (word, seen) in words(&shared) {
        let alone = seen.times == 1 && !seen.of_another && (seen.made || !declared.contains(word));
        if alone && all[word].times > 1 {
            note(format!("{}: {word} is used by nothing left", seen.file));
        }
    }
    left
}

fn unknown(left: &BTreeMap<String, usize>) -> Vec<String> {
    let known: BTreeMap<&str, usize> = ASKED_ON_EVERY_CARD.iter().copied().collect();
    let new = left.iter().filter(|(what, times)| known.get(what.as_str()) != Some(times));
    new.map(|(what, _)| what.clone()).collect()
}

#[test]
fn the_lines_and_files_of_one_makers_cards_are_all_found_where_they_are_listed() {
    let made = identities(&sources(), &MAKERS).unwrap_or_else(|lost| panic!("coroq-shader/build/adapter.rs: {lost:#?}"));
    let engine = [
        *coroq_shader::sources(),
        *emit::amd_sources(),
        *emit::intel_sources(),
        *emit::emulated::sources(),
        *emit::mesh_fold::sources(),
    ];
    assert_eq!([made.common, made.amd, made.intel, made.emulated, made.mesh_fold], engine);
    let apart: BTreeSet<Digest> = engine.into_iter().collect();
    assert_eq!(apart.len(), engine.len(), "two makers share one key: the build could not tell their code apart");
    assert_ne!(code_digest::PIPELINE_HOST, build_key::AMD_HOST, "coroq-gpu/build/adapter.rs lost a line of the AMD roots");
}

#[test]
fn no_test_counts_in_the_key_of_the_prepared_pipelines() {
    let files = [code_digest::PIPELINE_PATH_FILES, code_digest::TRANSLATION_PATH_FILES].concat();
    assert!(files.contains(&"src/pipeline/generation/package.rs") && files.contains(&"src/pipeline/shader_cache/policy.rs"));
    let tests: Vec<&str> = files.into_iter().filter(|file| file.contains("tests")).collect();
    assert!(tests.is_empty(), "{tests:?}");
}

#[test]
fn a_card_without_forms_of_its_own_still_has_the_key_of_its_maker() {
    use crate::host::vendor_profile::Maker::{Amd, Intel, Nvidia, Other};

    let of = |card| [[1, 0], [0, 1], [0, 0]].map(|forms| translator::maker_of(forms, card));
    assert_eq!(of(Vendor::Amd), [Amd, Intel, Amd], "a Radeon older than RDNA has no form");
    assert_eq!(of(Vendor::Intel), [Amd, Intel, Intel]);
    assert_eq!(of(Vendor::Nvidia), [Amd, Intel, Nvidia]);
    assert_eq!(of(Vendor::Other), [Amd, Intel, Other]);
}

const IN_NO_MAKERS_KEY: [&str; 9] = [
    "../../Cargo.lock",
    "../../Cargo.toml",
    "../../rust-toolchain.toml",
    "Cargo.toml",
    "build.rs",
    "build/adapter.rs",
    "build/identity.rs",
    "build/key.rs",
    "translation_format.rs",
];

const OF_THE_TRIANGLE_LISTS_IN_NO_KEY: [&str; 4] = [
    "src/emit/bitcode/emulated/walk.rs",
    "src/emit/emulated/shared.rs",
    "src/emit/emulated/shared/probe.rs",
    "src/emit/emulated/shared/reads.rs",
];

fn every_file(root: &Path, dir: &Path, names: &mut Vec<String>) {
    for entry in dir.read_dir().unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            every_file(root, &path, names);
        } else {
            names.push(path.strip_prefix(root).expect("under the crate").to_string_lossy().replace('\\', "/"));
        }
    }
}

#[test]
fn a_file_of_the_key_of_every_card_is_in_a_makers_key_or_named_here() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../coroq-shader");
    let files = key::read(&root.join("src"));
    let parts = key::parts(&files, false);
    let told = sources();
    let mut names = key_format::INPUTS.map(String::from).to_vec();
    key_format::SOURCE_DIRS.iter().for_each(|dir| every_file(&root, &root.join(dir), &mut names));
    let counted = |name: &String| {
        let rel = name.strip_prefix("src/")?;
        Some(match parts.parts.get(rel)? {
            Part::Key => told.contains_key(rel),
            Part::Data | Part::Test | Part::Check => true,
        })
    };
    let (lists, others): (Vec<&String>, Vec<&String>) = names
        .iter()
        .filter(|name| counted(name) != Some(true))
        .partition(|name| OF_THE_TRIANGLE_LISTS_IN_NO_KEY.contains(&name.as_str()));
    let [mut lists, mut left] = [lists, others];
    lists.sort();
    assert_eq!(lists, OF_THE_TRIANGLE_LISTS_IN_NO_KEY, "a file of the triangle lists is gone, or counts in a key");
    left.sort();
    assert_eq!(left, IN_NO_MAKERS_KEY, "a file of the translator moves the key of every card and no maker's");

    let beside: Vec<(&str, String)> = key::LISTS_BESIDE
        .iter()
        .map(|&(cards, name)| (cards, std::fs::read_to_string(root.join(name)).expect("a list")))
        .collect();
    assert!(beside.iter().all(|(cards, _)| emit::key::MAKERS.contains(cards)), "a list for the cards of nobody");
    let lists = |files: &Files| key::CARDS.map(|cards| key::lists(files, &parts, &beside, cards));
    let engine = key::CARDS.map(|cards| *emit::key::lists(Vendor::parse(cards).expect("a maker")));
    let before = lists(&files);
    assert_eq!(before, engine, "the lists of the engine are not those of its sources");
    let data: Vec<&String> = files.keys().filter(|rel| parts.parts.get(*rel) == Some(&Part::Data)).collect();
    assert!(data.iter().any(|rel| *rel == "emit/by_hash/code.rs") && data.iter().any(|rel| *rel == "emit/sites/table.rs"));
    for rel in data {
        let mut changed = files.clone();
        changed.get_mut(rel).expect("a list").push_str("\n0x1");
        assert!(lists(&changed).iter().zip(&before).all(|(now, then)| now != then), "{rel}");
    }

    let apart = |file: &&&str| !code_digest::COUNTED_FILES.contains(*file);
    let left: Vec<&&str> = code_digest::TRANSLATION_PATH_FILES.iter().filter(apart).collect();
    assert!(left.is_empty(), "{left:?} choose the translations and count in no maker's key (coroq-gpu/build.rs)");
}

#[test]
fn a_change_for_one_makers_cards_moves_the_key_of_those_cards_alone() {
    const CHANGE: &str = "\nconst CHANGED: () = ();\n";
    let files = sources();
    let before = keys(&files, &MAKERS);
    for (at, maker) in MAKERS.iter().enumerate() {
        let alone = [0, 1, 2].map(|other| other == at);
        for &rel in maker.files {
            let mut changed = files.clone();
            changed.get_mut(rel).expect("a listed file").push_str(CHANGE);
            assert_eq!(moved(before, &changed, &MAKERS), alone, "{}: {rel}", maker.cards);
        }
        let mut changed = files.clone();
        let texts: Vec<String> = maker.lines.iter().map(|(_, line)| format!("{line}{CHANGE}")).collect();
        let lines: Vec<(&str, &str)> = maker.lines.iter().zip(&texts).map(|(&(rel, _), text)| (rel, text.as_str())).collect();
        for (&(rel, line), text) in maker.lines.iter().zip(&texts) {
            let source = changed.get_mut(rel).expect("a listed file");
            *source = source.replace(line, text);
        }
        let mut makers: [Maker<'_>; 3] = MAKERS;
        makers[at].lines = &lines;
        assert_eq!(moved(before, &changed, &makers), alone, "{}: the lines in everyone's files", maker.cards);
    }
    let mut changed = files;
    changed.get_mut("emit/shader.rs").expect("a file every card counts").push_str(CHANGE);
    assert_eq!(moved(before, &changed, &MAKERS), [true; 3]);
}

#[test]
fn nothing_for_one_makers_cards_is_left_in_what_every_card_counts() {
    let left = left_to_every_card(&sources(), &MAKERS);
    let gone: Vec<&str> = ASKED_ON_EVERY_CARD.iter().map(|&(what, _)| what).filter(|&what| !left.contains_key(what)).collect();
    let new = unknown(&left);
    assert!(
        new.is_empty() && gone.is_empty(),
        "a change for one maker's cards would have every player prepare the shaders again, or would not count for its own \
         cards: list it in coroq-shader/build/adapter.rs, and only here a question the other cards answer as before.\n\
         new or in other numbers: {new:#?}\nno longer there: {gone:#?}"
    );
}

#[test]
fn the_next_fix_for_one_makers_cards_is_refused_until_every_piece_of_it_is_listed() {
    const FILE: &str = "emit/bitcode/opt/next_fix.rs";
    const MODULE: (&str, &str) = ("emit/bitcode/opt.rs", "mod next_fix;");
    const CALL: (&str, &str) = (
        "emit/shader.rs",
        "if super::amd::next_fix_on() && self.m.next_fix() > 0 {
            super::fired(\"AMD-NEXT-FIX\");
        }",
    );
    let files = sources();
    let before = keys(&files, &MAKERS);
    let after = |files: &Files, rel: &str, line: &str, new: &str| {
        let mut files = files.clone();
        let source = files.get_mut(rel).expect("a source");
        assert_eq!(source.matches(line).count(), 1, "{rel}: {line}");
        *source = source.replace(line, &format!("{line}{new}"));
        files
    };
    let renamed = after(&files, "emit/mod.rs", "set_amd_profile, whole_lane_reads,", " next_fix_on,");
    let lost = identities(&renamed, &MAKERS).err().expect("a line of the AMD cards is no longer there");
    assert!(lost.iter().any(|why| why.starts_with("AMD cards: emit/mod.rs no longer holds")), "{lost:?}");
    assert!(!unknown(&left_to_every_card(&renamed, &MAKERS)).is_empty());
    let named = "\nif super::host_vendor() == super::Vendor::Intel {\nself.flags |= flags::WAVE_OPS;\n}\n";
    let straight = after(&files, CALL.0, "self.m.single_latches();", named);
    assert_eq!(unknown(&left_to_every_card(&straight, &MAKERS)), ["emit/shader.rs: Vendor::Intel"]);

    let mut fixed = after(&files, CALL.0, "self.m.single_latches();", CALL.1);
    fixed = after(&fixed, MODULE.0, "mod nests;", MODULE.1);
    fixed.get_mut("emit/amd.rs").expect("a source").push_str("\npub(super) fn next_fix_on() -> bool {\namd_profile().rdna3()\n}\n");
    fixed.insert(FILE.into(), "impl super::Module {\npub(crate) fn next_fix(&mut self) -> usize {\n0\n}\n}\n".into());
    let told = |lines: &[(&str, &str)], modules: &[&str]| {
        let (lines, modules) = ([AMD.lines, lines].concat(), [AMD.files, modules].concat());
        let makers = [NVIDIA, Maker { cards: AMD.cards, lines: &lines, files: &modules }, INTEL];
        (unknown(&left_to_every_card(&fixed, &makers)), moved(before, &fixed, &makers))
    };
    let all = [true; 3];
    assert_eq!(told(&[], &[]), (vec!["emit/shader.rs: AMD next_fix_on".into()], all));
    assert_eq!(told(&[CALL], &[]), (vec![format!("{FILE}: next_fix is used by nothing left")], all));
    assert_eq!(told(&[CALL], &[FILE]), (vec!["emit/bitcode/opt.rs: mod next_fix".into()], all));
    assert_eq!(told(&[CALL, MODULE], &[]).0, [format!("{FILE}: declared by nothing left"), format!("{FILE}: next_fix is used by nothing left")]);
    assert_eq!(told(&[CALL, MODULE], &[FILE]), (vec![], [false, true, false]));
}
