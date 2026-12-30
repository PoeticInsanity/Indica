// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::key::hex;

use super::*;

const NVIDIA: u32 = 0x10de;
const PROGRAM: u64 = 0x1111_1111_1111_1111;
const OTHER: u64 = 0x2222_2222_2222_2222;

fn cards(devices: std::ops::RangeInclusive<u32>, files: &[(&str, u8)], left: &[u64]) -> Cards {
    let files = files.iter().map(|(name, digest)| ((*name).to_owned(), [*digest; 32])).collect();
    Cards { vendor: NVIDIA, devices, files, left: left.iter().map(|program| format!("{program:016x}")).collect() }
}

fn version(n: u8) -> Version {
    Version {
        program: "coroq-engine.exe".into(),
        key: hex(&[n; 32]),
        sources: hex(&[n + 1; 32]),
        tables: hex(&[2; 32]),
        digests: vec![("pipeline-host".into(), [n; 32]), ("sampler-table".into(), [9; 32]), (KERNELS.into(), [7; 32])],
        package: vec![("fast/a.compute.dxil".into(), [5; 32]), ("b.compute.dxil".into(), [n; 32])],
        cards: vec![cards(0..=0xffff, &[], &[])],
        forms: vec![Form { profile: "nvidia".into(), direct: true, signature: [n; 16], ..Form::default() }],
        ..Version::default()
    }
}

#[test]
fn what_moved_is_paired_with_what_it_was_and_the_rest_is_refused() {
    let (base, own) = (version(1), version(3));
    let package = begun(&base, &own).unwrap();
    assert_eq!((package.here.as_str(), package.base.as_str()), (own.key.as_str(), base.key.as_str()));
    assert_eq!(package.tables, base.sources);
    assert_eq!(package.digests, [([3; 32], [1; 32])], "only the one that moved");
    let listed = |mut version: Version| {
        version.digests.push(("lists-amd".into(), [4; 32]));
        version
    };
    assert_eq!(begun(&base, &listed(own.clone())).unwrap().digests, package.digests, "lists the version before did not count");
    let both = begun(&listed(base.clone()), &listed(own.clone())).unwrap();
    assert_eq!(both.digests, [([3; 32], [1; 32]), ([4; 32], [4; 32])], "lists the version before counted, moved or not");
    let refused = |change: &dyn Fn(&mut Version)| {
        let mut own = own.clone();
        change(&mut own);
        begun(&base, &own).unwrap_err().to_string()
    };
    assert!(refused(&|own| own.program = "other.exe".into()).contains("other.exe"));
    assert!(refused(&|own| own.tables = own.sources.clone()).contains("tables"));
    assert!(refused(&|own| own.package[0].1 = [6; 32]).contains("fast/"));
    assert!(refused(&|own| own.package.push(("raw/c.pixel.dxil".into(), [1; 32]))).contains("raw/"));
    assert!(refused(&|own| own.digests[2].1 = [8; 32]).contains("kernels"));
    assert!(refused(&|own| drop(own.digests.remove(0))).contains("pipeline-host"));
    assert!(refused(&|own| own.digests[1].1 = [3; 32]).contains("two before"));
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("coroq-generation-write-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }

    fn write(&self, name: &str, bytes: &[u8]) -> (String, Digest) {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
        (name.to_owned(), *blake3::hash(bytes).as_bytes())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn only_the_files_of_the_version_kept_that_are_gone_are_brought_back() {
    let (then, now) = (Folder::new("then"), Folder::new("now"));
    let same = then.write("a.compute.dxil", b"same");
    let changed = then.write("b.compute.dxil", b"old");
    let gone = then.write("intel/c.compute.dxil", b"gone");
    then.write("d.compute.dxil", b"never used");
    now.write("a.compute.dxil", b"same");
    now.write("b.compute.dxil", b"new");
    let mut base = version(1);
    base.cards[0].files = vec![same, changed.clone(), gone];
    assert_eq!(bring_back(&base, &then.0, &now.0).unwrap(), 2);
    let said = |name: &str| std::fs::read(now.0.join(BEFORE).join(name)).unwrap();
    assert_eq!((said("b.compute.dxil"), said("intel/c.compute.dxil")), (b"old".to_vec(), b"gone".to_vec()));
    assert!(!now.0.join(BEFORE).join("a.compute.dxil").exists() && !now.0.join(BEFORE).join("d.compute.dxil").exists());
    assert_eq!(std::fs::read(now.0.join("b.compute.dxil")).unwrap(), b"new");
    assert_eq!(bring_back(&base, &then.0, &now.0).unwrap(), 2, "again, the same files");
    now.write("before/e.compute.dxil", b"of another version");
    assert!(bring_back(&base, &then.0, &now.0).is_err());
    std::fs::remove_file(now.0.join("before/e.compute.dxil")).unwrap();
    then.write("b.compute.dxil", b"not that one");
    assert!(bring_back(&base, &then.0, &now.0).is_err());
}

#[test]
fn a_listed_program_is_made_again_only_if_something_of_it_moved() {
    let file = "1111111111111111.compute.dxil";
    let of = |cards: Vec<Cards>| Version { cards, ..version(1) };
    let base = of(vec![cards(0..=0xffff, &[(file, 1)], &[])]);
    let made = |then: u8, now: u8| Form {
        profile: "nvidia".into(),
        made: BTreeMap::from([(PROGRAM, [[then; 32], [now; 32]])]),
        ..Form::default()
    };
    let then = &base.forms[0];
    assert!(revisions(&base, &base, then, &made(1, 1)).unwrap().is_empty());
    let translation = revisions(&base, &base, then, &made(1, 2)).unwrap();
    assert_eq!(translation.len(), 1);
    assert_eq!(translation, revisions(&base, &base, then, &made(3, 2)).unwrap(), "what it becomes counts, not what it was");
    assert_ne!(translation, revisions(&base, &base, then, &made(1, 3)).unwrap());

    let on_some = |digest: u8| {
        of(vec![cards(0..=0x25ff, &[(file, digest)], &[]), cards(0x2600..=0x2fff, &[], &[]), cards(0x3000..=0xffff, &[(file, digest)], &[])])
    };
    let files = revisions(&base, &on_some(1), then, &made(1, 1)).unwrap();
    assert_eq!(files.len(), 1, "without its file on some cards");
    assert_ne!(files, revisions(&base, &on_some(2), then, &made(1, 1)).unwrap());
    let left = of(vec![cards(0..=0xffff, &[(file, 1)], &[PROGRAM])]);
    assert_eq!(revisions(&base, &left, then, &made(1, 1)).unwrap().len(), 1, "its file is there but not used");
    let never_used = of(vec![cards(0..=0xffff, &[], &[])]);
    assert!(revisions(&left, &never_used, then, &made(1, 1)).unwrap().is_empty(), "a file nothing used is gone");
}

#[test]
fn a_revision_stays_when_only_another_program_moves() {
    let file = "1111111111111111.compute.dxil";
    let other = "2222222222222222.compute.dxil";
    let of = |cards: Vec<Cards>| Version { cards, ..version(1) };
    let whole = of(vec![cards(0..=0xffff, &[(file, 1), (other, 2)], &[])]);
    let split = of(vec![cards(0..=0x25ff, &[(file, 1)], &[]), cards(0x2600..=0xffff, &[(file, 1), (other, 3)], &[])]);
    assert_eq!(revision(&whole, NVIDIA, PROGRAM, &[4; 32]), revision(&split, NVIDIA, PROGRAM, &[4; 32]));
    assert_ne!(revision(&whole, NVIDIA, OTHER, &[4; 32]), revision(&split, NVIDIA, OTHER, &[4; 32]));
}

#[test]
fn the_file_written_is_the_one_read_back() {
    let folder = Folder::new("put");
    let mut package = begun(&version(1), &version(3)).unwrap();
    package.forms.push(kept::Form {
        signature: [3; 16],
        was: [1; 16],
        source: [4; 32],
        amd: 0,
        rules: HashMap::from([(PROGRAM, [6; 32])]),
        renewed: HashMap::from([(OTHER, 0xffff_ffff)]),
    });
    let at = folder.0.join(FILE);
    put(&at, &package).unwrap();
    assert_eq!(Package::parse(&std::fs::read_to_string(&at).unwrap()).unwrap(), package);
    package.forms[0].renewed.insert(PROGRAM, 0);
    assert!(put(&at, &package).is_err(), "a revision the engine would refuse");
}

#[test]
fn a_program_the_version_kept_did_not_name_is_asked_of_it_first() {
    let folder = Folder::new("named");
    let kept = Kept(&folder.0);
    let base = version(1);
    let own = Version { cards: vec![cards(0..=0xffff, &[("1111111111111111.compute.dxil", 1)], &[])], ..version(3) };
    let list = folder.0.join("list.txt");
    std::fs::write(&list, "2222222222222222 nvidia\n3333333333333333 intel\n").unwrap();
    let renewed = List::read(Some(&list)).unwrap();
    std::fs::write(&list, "").unwrap();
    let ours = List::read(Some(&list)).unwrap().of("nvidia").unwrap();
    let at = kept.names(&base.forms[0]);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    let look = |programs: &[u64]| {
        let programs = ours.iter().chain(programs).map(|program| format!("{program:016x}")).collect();
        std::fs::write(&at, Named { key: base.key.clone(), programs, ..Named::default() }.text()).unwrap();
        every_one_named(&kept, &base, &own, &renewed)
    };
    look(&[PROGRAM, OTHER]).unwrap();
    assert!(!kept.wanted().exists());
    for (programs, unnamed) in [(&[OTHER][..], "kept: 1."), (&[], "kept: 2.")] {
        assert!(look(programs).unwrap_err().to_string().contains(unnamed), "{programs:x?}");
        let asked = List::read(Some(&kept.wanted())).unwrap();
        assert_eq!(asked.of("nvidia").unwrap(), &ours | &[PROGRAM, OTHER].into(), "what this version replaces too");
        assert_eq!(wanted(&[&base], &asked, "nvidia").unwrap(), wanted(&[&base, &own], &renewed, "nvidia").unwrap());
    }
}
