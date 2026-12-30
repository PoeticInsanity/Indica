// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::path::PathBuf;

use coroq_shader::emit::mesh_fold::probe::{self, Source};

use super::package::open;
use super::*;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let package = std::env::temp_dir().join(format!("coroq-generation-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&package);
        let folder = Self(package.join("shader-replace"));
        std::fs::create_dir_all(folder.0.join("intel")).unwrap();
        folder.write("1111111111111111.compute.dxil", b"one");
        folder.write("1111111111111111.compute.views", b"k 0 0");
        folder.write("intel/2222222222222222.compute.dxil", b"two");
        folder.write("../engine-switches.txt", b"COROQ_VRAM_SPILL=0\n");
        folder
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        std::fs::write(self.0.join(name), bytes).unwrap();
    }

    fn remove(&self, name: &str) {
        std::fs::remove_file(self.0.join(name)).unwrap();
    }

    fn key(&self) -> String {
        offline::key_of(&self.0).unwrap()
    }

    fn seal(&self) -> Package {
        let package = Package { here: self.key(), ..whole() };
        self.write("../shader-generation.txt", package.text().as_bytes());
        package
    }

    fn open(&self) -> Result<Option<Package>, String> {
        open(&self.0, &self.key())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

fn whole() -> Package {
    let digest = |n: u8| [n; 32];
    Package {
        here: "aa".repeat(32),
        base: "5f".repeat(32),
        base_by_maker: vec![("nvidia".into(), "60".repeat(32)), ("amd".into(), "61".repeat(32))],
        tables: "04".repeat(32),
        by_cores: false,
        switches: vec!["COROQ_ONE".into(), "COROQ_TWO".into()],
        forms: vec![
            Form {
                signature: [1; 16],
                was: [2; 16],
                source: digest(3),
                amd: 0,
                rules: HashMap::from([(0x0a5e_cfee_6b79_e13b, digest(13)), (0x0a5e_cfee_6b79_e13c, digest(14))]),
                renewed: HashMap::from([(0x1111_1111_1111_1111, 1), (0x0a5e_cfee_6b79_e13b, 7)]),
            },
            Form {
                signature: [4; 16],
                was: [5; 16],
                source: digest(6),
                amd: 0x1f,
                rules: HashMap::new(),
                renewed: HashMap::new(),
            },
        ],
        digests: vec![(digest(7), digest(8)), (digest(9), digest(10))],
        cards: vec![
            Cards {
                vendor: 0x10de,
                devices: 0..=0xffff,
                files: vec![("1111111111111111.compute.dxil".into(), digest(11)), ("a b.views".into(), digest(12))],
                left: vec!["3333333333333333".into()],
            },
            Cards { vendor: 0x8086, devices: 0x5690..=0x56bf, files: Vec::new(), left: Vec::new() },
        ],
    }
}

pub(in crate::pipeline) fn keep(ready: &[(&'static str, Digest)]) {
    let package: &'static Package = Box::leak(Box::new(whole()));
    let form = &package.forms[1];
    let lines: String = with_ours(&form.renewed, ready.iter().copied()).into_iter().map(ready_line).collect();
    let kept = Kept::of(package, form, true, "c".repeat(32), Receipts::parse(&lines));
    assert!(KEPT.set(Some(kept)).is_ok(), "decided before");
}

#[test]
fn the_proof_falls_with_the_least_file_touched_after_it() {
    let touches: [(&str, fn(&Folder)); 11] = [
        ("a replacement changed by one byte", |f| f.write("1111111111111111.compute.dxil", b"onf")),
        ("a replacement cut", |f| f.write("1111111111111111.compute.dxil", b"on")),
        ("its views changed", |f| f.write("1111111111111111.compute.views", b"k 0 1")),
        ("a replacement of another card changed", |f| f.write("intel/2222222222222222.compute.dxil", b"twp")),
        ("a replacement added", |f| f.write("3333333333333333.compute.dxil", b"three")),
        ("any file added", |f| f.write("a note.txt", b"")),
        ("a replacement removed", |f| f.remove("1111111111111111.compute.dxil")),
        ("a replacement moved", |f| {
            f.remove("intel/2222222222222222.compute.dxil");
            f.write("2222222222222222.compute.dxil", b"two");
        }),
        ("a switch of the package changed", |f| f.write("../engine-switches.txt", b"COROQ_VRAM_SPILL=1\n")),
        ("a switch of the package added", |f| f.write("../engine-switches.txt", b"COROQ_VRAM_SPILL=0\nCOROQ_AMD_ROOTS=0\n")),
        ("the switches of the package removed", |f| f.remove("../engine-switches.txt")),
    ];
    for (number, (what, touch)) in touches.into_iter().enumerate() {
        let folder = Folder::new(&format!("touched-{number}"));
        assert_eq!(folder.open(), Ok(None), "no proof yet");
        let sealed = folder.seal();
        assert_eq!(folder.open(), Ok(Some(sealed.clone())), "the proof holds as long as nothing is touched");
        touch(&folder);
        let refused = folder.open().expect_err(what);
        assert!(refused.starts_with("it was made for "), "{what}: {refused}");
        folder.seal();
        assert!(folder.open().is_ok_and(|package| package.is_some()), "{what}: a proof made again holds");
    }
}

#[test]
fn the_proof_falls_with_another_engine() {
    let folder = Folder::new("engine");
    folder.seal();
    let mut other = folder.key().into_bytes();
    other[63] = if other[63] == b'0' { b'1' } else { b'0' };
    let other = String::from_utf8(other).unwrap();
    assert!(open(&folder.0, &other).is_err());
}

#[test]
fn a_proof_cut_or_changed_by_one_bit_is_not_used() {
    let folder = Folder::new("cut");
    folder.seal();
    let whole = std::fs::read(folder.0.with_file_name(FILE)).unwrap();
    assert!(folder.open().unwrap().is_some());
    let refused = |bytes: &[u8]| {
        folder.write("../shader-generation.txt", bytes);
        folder.open().is_err()
    };
    for length in 0..whole.len() {
        assert!(refused(&whole[..length]), "cut at {length} of {}", whole.len());
    }
    for at in 0..whole.len() {
        let mut changed = whole.clone();
        changed[at] ^= 1;
        assert!(refused(&changed), "changed at {at}");
    }
    assert!(refused(&[&whole[..], b"renewed 1111111111111111 2\n"].concat()));
    folder.write("../shader-generation.txt", String::from_utf8(whole).unwrap().replace('\n', "\r\n").as_bytes());
    assert!(folder.open().unwrap().is_some(), "only the ends of the lines were rewritten");
}

fn sealed(body: &str) -> String {
    format!("{body}end {}\n", blake3::hash(body.as_bytes()))
}

#[test]
fn what_a_proof_says_is_read_back_whole() {
    let package = whole();
    let text = package.text();
    assert_eq!(Package::parse(&text).as_ref(), Ok(&package), "{text}");
    assert_eq!(package.form([4; 16]).map(|form| form.source), Some([6; 32]));
    assert_eq!(package.form([2; 16]), None);
    assert_eq!(["nvidia", "amd", "intel"].map(|maker| package.base_on(maker)), ["60", "61", "5f"].map(|byte| byte.repeat(32)));
    let cards = |vendor, device| package.cards_with((vendor, device)).map(|cards| cards.files.len());
    assert_eq!([cards(0x10de, 0x2c02), cards(0x8086, 0x56a0), cards(0x8086, 0xe20b), cards(0x1002, 0x744c)], [Some(2), Some(0), None, None]);
}

#[test]
fn a_proof_that_is_not_understood_whole_is_not_used() {
    let text = whole().text();
    let body = text.rsplit_once("end ").unwrap().0;
    assert!(Package::parse(&sealed(body)).is_ok());
    for more in [
        "something else",
        "",
        "here 00",
        "base intel 00",
        "base other 5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f5f",
        "renewed 4444444444444444 0",
        "renewed 4444444444444444",
        "renewed 444444444444444 1",
        "form 01010101010101010101010101010101 02020202020202020202020202020202 03 00",
        "views cores",
        "switches COROQ_THREE",
        "left 33",
    ] {
        assert!(Package::parse(&sealed(&format!("{body}{more}\n"))).is_err(), "{more}");
    }
    for part in ["here", "base", "tables", "views"] {
        let without: String = body.lines().filter(|line| !line.starts_with(part)).map(|line| format!("{line}\n")).collect();
        assert!(Package::parse(&sealed(&without)).is_err(), "without {part}");
    }
    assert!(Package::parse(&sealed(&body.replacen("generation 1", "generation 2", 1))).is_err());
    let rules = |then: &str| format!("rules 0a5ecfee6b79e13b {}\n", then.repeat(32));
    for (once, again) in [
        ("renewed 1111111111111111 1\n".to_owned(), "renewed 1111111111111111 2\n".to_owned()),
        (rules("0d"), rules("0e")),
        (format!("base amd {}\n", "61".repeat(32)), format!("base amd {}\n", "62".repeat(32))),
    ] {
        let twice = body.replacen(&once, &format!("{once}{again}"), 1);
        assert_ne!(twice, body, "{once}");
        assert!(Package::parse(&sealed(&twice)).is_err(), "{again}");
    }
    for first in [
        format!("file {} a.dxil", "01".repeat(32)),
        format!("rules 1111111111111111 {}", "01".repeat(32)),
        "left 3333333333333333".into(),
        "renewed 1111111111111111 1".into(),
    ] {
        let alone = body.replacen("coroq shader generation 1\n", &format!("coroq shader generation 1\n{first}\n"), 1);
        assert!(Package::parse(&sealed(&alone)).is_err(), "{first}");
    }
}

#[test]
fn a_program_runs_as_before_until_it_is_renewed_and_ready() {
    let renewed = whole().forms.remove(0).renewed;
    let ready = |revision| move |asked| asked == revision;
    assert_eq!(way(&renewed, 5, ready(1)), Way::Before);
    assert_eq!(way(&renewed, 0x1111_1111_1111_1111, ready(1)), Way::Renewed(1));
    assert_eq!(way(&renewed, 0x1111_1111_1111_1111, ready(0)), Way::Held(1));
    assert_eq!(way(&renewed, 0x0a5e_cfee_6b79_e13b, ready(1)), Way::Held(7), "the revision before is not this one");
    let programs = programs_of(&renewed, ["1111111111111111", "0000000000000005", "0a5ecfee6b79e13b", "1111111111111111", "x"]);
    assert_eq!(programs, [(0x0a5e_cfee_6b79_e13b, 7), (0x1111_1111_1111_1111, 1)]);
}

#[test]
fn a_program_of_our_own_is_renewed_by_its_code_and_by_the_list() {
    const LISTED: &str = "0000000000000002";
    const ALONE: &str = "0000000000000003";
    let with = |revision: u32, code: u8| {
        let listed = HashMap::from([(1, 5), (2, revision)]);
        with_ours(&listed, [(LISTED, [code; 32]), (ALONE, [code; 32])].into_iter())
    };
    let (first, other_code, other_list) = (with(7, 1), with(7, 2), with(8, 1));
    assert_eq!([first.len(), other_code.len(), other_list.len()], [3; 3]);
    assert!([&first, &other_code, &other_list].iter().all(|renewed| renewed[&1] == 5 && renewed[&3] != 0));
    assert!(first[&2] != 7 && first[&2] != other_code[&2] && first[&2] != other_list[&2]);
    assert!(first[&3] != other_code[&3] && first[&3] == other_list[&3], "the list does not name it");
    let listed = HashMap::from([(2, 7)]);
    assert_eq!(with_ours(&listed, std::iter::empty()), listed, "none of ours runs on this card or in this session");
}

#[test]
fn the_programs_before_are_kept_unless_as_many_of_this_version_are_ready() {
    for (before, own, kept) in [
        (0, 0, true),
        (1, 0, true),
        (9_509, 0, true),
        (0, 1, false),
        (9_509, 9_508, true),
        (9_509, 9_509, false),
        (9_509, 10_400, false),
    ] {
        assert_eq!(stays(before, own), kept, "{before} before, {own} of this version");
    }
}

#[test]
fn a_pass_with_a_switch_of_its_own_is_off_for_the_programs_kept() {
    const SINCE: [&str; 16] = [
        "COROQ_AMD_WHOLE_LANE_READS",
        "COROQ_EVEN_WAITS",
        "COROQ_FEWER_WAITS",
        "COROQ_LISTED_SHIFTS",
        "COROQ_LOOP_LIMIT_NESTS",
        "COROQ_MESH_FOLD_FORKS",
        "COROQ_MESH_KEEP",
        "COROQ_OWN_LIGHTS",
        "COROQ_RANGES_BY_BITS",
        "COROQ_ROAD_RELIEF",
        "COROQ_SCALARS_ALIKE",
        "COROQ_SIZES_ONCE",
        "COROQ_STORE_WAITS",
        "COROQ_TABLES_EARLY",
        "COROQ_WHOLE_ZERO_RULE",
        "COROQ_ZERO_TESTS_PROVED",
    ];
    let names = coroq_shader::SWITCHES.iter().copied().chain(coroq_shader::emit::key::makers_switches());
    let before: Vec<&str> = names.filter(|name| !SINCE.contains(name)).collect();
    assert_eq!(
        (before.len(), &*blake3::hash(before.join(" ").as_bytes()).to_hex()),
        (134, "b4c70101b68e91ae4489df330f18e3cc6a96acf7a5f031073a1f66d1f947efe5"),
        "not the switches of 1.5.1 any more: `was::as_it_was` has to turn a new pass off, then its switch is named here"
    );
}

#[test]
fn a_mesh_program_kept_is_folded_as_it_was() {
    let ways = |source: &Source<'_>| {
        let made = || probe::with_waves(32, || probe::translated(source, true)).unwrap();
        [(false, None), (true, Some(0))].map(|(levels, least)| probe::with_levels(levels, || probe::keeping(least, made)))
    };
    let mut moved = [0; 2];
    for seed in 0..20 {
        for (kind, source) in [Source::Parting(seed), Source::Copies(seed)].iter().enumerate() {
            let [before, now] = ways(source);
            moved[kind] += usize::from(before != now);
            let [before, now] = was::as_it_was(|| ways(source));
            assert!(before == now, "program {seed} of kind {kind}");
        }
    }
    assert!(moved.iter().all(|&moved| moved > 5), "{moved:?}");
}
