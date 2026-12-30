// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::time::{Duration, UNIX_EPOCH};

const GOLDEN: &str = include_str!("../../../../../../launcher/src/preload_process/case-check-answer.txt");
const CONFIG: &str = r#"<Game><ExecutableList><Executable Name="Game.exe" Id="Game"/></ExecutableList></Game>"#;
const CONSOLE: &str = r"cache\series-x\pipelines\series-x";
const JOURNAL: &str = r"cache\series-x\pipelines\series-x\warm-contexts\0123.keys";
const FILES: &[(&str, &str)] = &[
    (r"engine\coroq-engine.exe", "engine"),
    (r"engine\build.json", "{ }"),
    (r"engine\manifest\pipelines-series-x.cqm", "manifest"),
    (r"engine\shader-replace\a.dxil", "a"),
    (r"engine\shader-replace\b.dxil", "bb"),
    (r"engine\D3D12\D3D12Core.dll", "core"),
    (r"game\MicrosoftGame.config", CONFIG),
    (r"game\Game.exe", "game"),
    (r"settings\graphics.json", r#"{"version":1}"#),
    (r"cache\series-x\pipelines\series-x\created-pipelines.bin", "a list with records"),
    (r"cache\series-x\pipelines\series-x\precompile-complete.txt", "whole"),
    (JOURNAL, "keys"),
    (r"cache\shared\created-shaders.bin", "containers"),
    (r"cache\shared\blobs\blobs.index", "index"),
    (r"cache\shared\blobs\00\old", "loose"),
];
const ANSWER: &str = "precompile-check 0\nprecompile scope essential 0 9509";

struct Tree(PathBuf);

impl Tree {
    fn new(name: &str) -> Tree {
        let root = std::env::temp_dir().join(format!("coroq-kept-answer-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let tree = Tree(root);
        for (at, (path, text)) in FILES.iter().enumerate() {
            tree.write(path, text, at as u64);
        }
        const WRITE_ATTRIBUTES: u32 = 0x100;
        const BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let loose = tree.0.join(r"cache\shared\blobs\00");
        let loose = OpenOptions::new().access_mode(WRITE_ATTRIBUTES).custom_flags(BACKUP_SEMANTICS).open(loose);
        loose.unwrap().set_modified(time(99)).unwrap();
        tree
    }

    fn write(&self, path: &str, text: &str, at: u64) {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        self.date(&path, at);
    }

    fn date(&self, path: &Path, at: u64) {
        File::options().write(true).open(self.0.join(path)).unwrap().set_modified(time(at)).unwrap();
    }

    fn asked(&self, variables: &[(&str, &str)]) -> Option<Asked> {
        let set = variables.iter().map(|(name, value)| (OsString::from(name), OsString::from(value)));
        Asked::of(
            Sources {
                pipelines: self.0.join(CONSOLE),
                shared: Some(self.0.join(r"cache\shared")),
                console: "series-x",
                manifest: Some(self.0.join(r"engine\manifest\pipelines-series-x.cqm")),
                scope: offline::Scope::Essential,
            },
            Around {
                engine: self.0.join(r"engine\coroq-engine.exe"),
                settings: self.0.join(r"settings\graphics.json"),
                game: self.0.join("game"),
                variables: super::variables(set)?,
                cards: || Some(vec!["10de-2c02-1-a1-20".to_owned()]),
                pc: Some("64 8+16".to_owned()),
            },
        )
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn time(at: u64) -> std::time::SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_700_000_000 + at)
}

#[test]
fn the_answer_is_written_as_the_launcher_reads_it() {
    let tree = Tree::new("golden");
    let mut asked = tree
        .asked(&[
            ("COROQ_PRECOMPILE_SCOPE", "essential"),
            ("COROQ_LAUNCHER_JOURNAL", "1"),
            ("COROQ_CACHE_DIR", "the cache"),
            ("coroq_release", "1.4.2"),
            ("COROQ_LANGUAGE", "fr"),
            ("PATH", "elsewhere"),
        ])
        .unwrap();
    asked.least = Some((5, tree.0.join(r"windows\21666b775bbf0a9a\card.dxcache")));
    let root = tree.0.to_str().unwrap();
    assert_eq!(asked.with(ANSWER).unwrap().replace(root, "ROOT"), GOLDEN.replace('\r', ""));
}

#[test]
fn an_answer_kept_does_not_change_what_the_next_one_is_read_from() {
    let tree = Tree::new("twice");
    let first = tree.asked(&[]).unwrap();
    first.keep(ANSWER);
    let kept = std::fs::read_to_string(first.place()).unwrap();
    assert!(first.place().ends_with("check-answer-essential.txt"));
    assert_eq!(kept, first.with(ANSWER).unwrap());
    let second = tree.asked(&[]).unwrap();
    assert_eq!(second.first, first.first);
    second.keep(ANSWER);
    assert_eq!(kept, std::fs::read_to_string(second.place()).unwrap());
}

#[test]
fn what_the_check_marks_itself_is_kept_as_it_leaves_it() {
    let tree = Tree::new("marks");
    let asked = tree.asked(&[]).unwrap();
    tree.date(Path::new(JOURNAL), 500);
    tree.write(&format!(r"{CONSOLE}\precompile-complete.txt"), "whole again", 501);
    tree.write(r"cache\shared\windows-cache-0123-10de-2c02.txt", "a record", 502);
    let kept = asked.with(ANSWER).unwrap();
    assert!(kept.contains("file 4-1700000500000000000 0123.keys\n"));
    assert!(kept.contains("file 11-1700000501000000000 precompile-complete.txt\n"));
    assert!(kept.contains("file 8-1700000502000000000 windows-cache-0123-10de-2c02.txt\n"));
    assert!(!kept.contains("\nleast "), "no file of the card in Windows' shader cache");
    std::fs::remove_file(tree.0.join(CONSOLE).join(MARK)).unwrap();
    assert!(!asked.with(ANSWER).unwrap().contains(MARK));
}

#[test]
fn an_answer_is_not_kept_when_a_file_changes_under_the_check() {
    for (at, path) in [
        JOURNAL,
        r"cache\series-x\pipelines\series-x\created-pipelines.bin",
        r"cache\series-x\pipelines\series-x\drawn-keys.txt",
        r"cache\series-x\pipelines\series-x\warm-contexts\4567.keys",
        r"cache\shared\blobs\blobs.index",
        r"cache\shared\blobs\00\new",
        r"settings\graphics.json",
        r"engine\coroq-engine.exe",
    ]
    .into_iter()
    .enumerate()
    {
        let tree = Tree::new(&format!("under-{at}"));
        let asked = tree.asked(&[]).unwrap();
        assert!(asked.with(ANSWER).is_some());
        tree.write(path, "something else", 500);
        assert!(asked.with(ANSWER).is_none(), "{path}");
        asked.keep(ANSWER);
        assert!(!asked.place().exists(), "{path}");
    }
}

#[test]
fn a_console_with_no_list_of_its_own_keeps_no_answer() {
    let tree = Tree::new("no-list");
    tree.write(r"cache\series-x\pipelines\series-x\created-pipelines.bin", "VICPSOS1", 0);
    assert!(tree.asked(&[]).is_none());
}

#[test]
fn a_variable_over_two_lines_keeps_no_answer() {
    let set = |value: &str| variables([(OsString::from("COROQ_ONE"), OsString::from(value))].into_iter());
    assert_eq!(set("a b"), Some(vec!["var COROQ_ONE=a b".to_owned()]));
    assert_eq!(set("a\nb"), None);
}
