// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const A: &str = "02737aba304c298a";
const B: &str = "0e64f14fae060d04";
const OTHER: &str = "07fb4c723c4241ed";

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn shipped(name: &str) -> Vec<u8> {
    let crate_folder = std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    std::fs::read(Path::new(&crate_folder).join("../../shaders/replace-dxil").join(name)).expect(name)
}

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("coroq-before-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("before").join("one")).unwrap();
        let folder = Folder(folder);
        for name in [format!("{A}.compute.dxil"), format!("{A}.compute.views"), format!("{B}.compute.dxil")] {
            folder.write(&name, &shipped(&name));
        }
        folder
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        std::fs::write(self.0.join(name), bytes).unwrap();
    }

    fn before(&self, files: &[(&str, &[u8])], left: &[&str]) -> HashMap<Program, Option<File>> {
        let mut paths: Vec<PathBuf> =
            self.0.read_dir().unwrap().flatten().map(|entry| entry.path()).filter(|path| path.is_file()).collect();
        paths.sort();
        let cards = Cards {
            vendor: 0,
            devices: 0..=0,
            files: files.iter().map(|&(name, bytes)| (name.to_owned(), *blake3::hash(bytes).as_bytes())).collect(),
            left: left.iter().map(|&program| program.to_owned()).collect(),
        };
        files_before(&self.0, &cards, &paths)
    }
}

fn of_a_and_b<'a>(a: &'a [u8], views: &'a [u8], b: &'a [u8]) -> Vec<(&'static str, &'a [u8])> {
    vec![("02737aba304c298a.compute.dxil", a), ("02737aba304c298a.compute.views", views), ("0e64f14fae060d04.compute.dxil", b)]
}

fn named(before: &HashMap<Program, Option<File>>) -> Vec<(&str, bool)> {
    let mut named: Vec<(&str, bool)> = before.iter().map(|((hash, _), file)| (hash.as_str(), file.is_some())).collect();
    named.sort_unstable();
    named
}

#[test]
fn a_program_whose_files_did_not_move_is_the_installed_one() {
    let folder = Folder::new("same");
    let [a, views, b] = ["02737aba304c298a.compute.dxil", "02737aba304c298a.compute.views", "0e64f14fae060d04.compute.dxil"].map(shipped);
    assert!(folder.before(&of_a_and_b(&a, &views, &b), &[]).is_empty());
}

#[test]
fn a_program_whose_file_moved_runs_the_file_before() {
    let folder = Folder::new("moved");
    let [a, views, b] = [&format!("{OTHER}.compute.dxil"), &format!("{A}.compute.views"), &format!("{B}.compute.dxil")]
        .map(|name| shipped(name));
    assert_ne!(a, shipped(&format!("{A}.compute.dxil")));
    assert!(folder.before(&of_a_and_b(&a, &views, &b), &[]).is_empty(), "the file before is not in the package");
    folder.write(&format!("before/one/{A}.compute.dxil"), &shipped(&format!("{B}.compute.dxil")));
    assert!(folder.before(&of_a_and_b(&a, &views, &b), &[]).is_empty(), "another file of the same name");
    std::fs::create_dir_all(folder.0.join("before").join("two")).unwrap();
    folder.write(&format!("before/two/{A}.compute.dxil"), &a);
    let before = folder.before(&of_a_and_b(&a, &views, &b), &[]);
    assert_eq!(named(&before), [(A, true)]);
    let file = before.values().next().unwrap().as_ref().unwrap();
    assert_eq!(file.bytes[20..], a[20..]);
    assert!(!file.views.is_empty(), "its views, which did not move, come from the installed ones");
}

#[test]
fn a_program_written_since_runs_its_translation_until_it_is_renewed() {
    let folder = Folder::new("written");
    let b = shipped(&format!("{B}.compute.dxil"));
    let before = folder.before(&[("0e64f14fae060d04.compute.dxil", &b)], &[]);
    assert_eq!(named(&before), [(A, false)]);
}

#[test]
fn a_program_withdrawn_since_runs_the_file_before() {
    let folder = Folder::new("withdrawn");
    let [a, views, b] = ["02737aba304c298a.compute.dxil", "02737aba304c298a.compute.views", "0e64f14fae060d04.compute.dxil"].map(shipped);
    std::fs::remove_file(folder.0.join(format!("{B}.compute.dxil"))).unwrap();
    folder.write(&format!("before/one/{B}.compute.dxil"), &b);
    let before = folder.before(&of_a_and_b(&a, &views, &b), &[]);
    assert_eq!(named(&before), [(B, true)]);
}

#[test]
fn a_program_the_version_before_left_to_its_translation_is_left_to_it() {
    let folder = Folder::new("left");
    let [a, views, b] = ["02737aba304c298a.compute.dxil", "02737aba304c298a.compute.views", "0e64f14fae060d04.compute.dxil"].map(shipped);
    let before = folder.before(&of_a_and_b(&a, &views, &b), &[B]);
    assert_eq!(named(&before), [(B, false)]);
}
