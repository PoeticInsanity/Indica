// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::time::{Duration, Instant, SystemTime};

const GOLDEN: &str = include_str!("../case-check-answer.txt");
const SETTINGS: &str = r#"{"version":1}"#;
const CARD: &str = "10de-2c02-1-a1-20";

struct Tree {
    root: PathBuf,
    kept: String,
}

impl Tree {
    fn new(name: &str) -> Tree {
        let root = std::env::temp_dir().join(format!("coroq-answer-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let kept = GOLDEN.replace('\r', "").replace("ROOT", root.to_str().unwrap());
        let mut dir = PathBuf::new();
        let mut timed = false;
        let mut dated = Vec::new();
        for line in kept.lines() {
            let (kind, rest) = line.split_once(' ').unwrap_or((line, ""));
            match kind {
                "engine" | "single" | "file" => {
                    let (stamp, at) = rest.split_once(' ').unwrap();
                    let (length, time) = stamp.split_once('-').unwrap();
                    file(&dir.join(at), &"x".repeat(length.parse().unwrap()), time.parse().unwrap());
                }
                "text" => file(Path::new(rest.split_once(' ').unwrap().1), SETTINGS, 0),
                "folder" | "tree" => {
                    dir = PathBuf::from(rest);
                    timed = kind == "tree";
                    std::fs::create_dir_all(&dir).unwrap();
                }
                "sub" if timed => {
                    let (time, name) = rest.split_once(' ').unwrap();
                    std::fs::create_dir_all(dir.join(name)).unwrap();
                    dated.push((dir.join(name), time.parse().unwrap()));
                }
                "sub" => std::fs::create_dir_all(dir.join(rest)).unwrap(),
                _ => {}
            }
        }
        for (dir, nanos) in dated {
            date(&dir, nanos);
        }
        Tree { root, kept }
    }

    fn asked(&self) -> Asked {
        let engine = self.root.join(r"engine\coroq-engine.exe");
        let mut check = Command::new(engine);
        check.args(["precompile", "--check", "--console", "series-x", "--manifest"]);
        check.arg(self.root.join(r"engine\manifest\pipelines-series-x.cqm"));
        check.env("COROQ_CACHE_DIR", "the cache").env("COROQ_RELEASE", "1.4.2");
        check.env("COROQ_PRECOMPILE_SCOPE", "essential").env("COROQ_LAUNCHER_JOURNAL", "1");
        let given: Vec<String> = check.get_envs().map(|(name, _)| name.to_str().unwrap().to_owned()).collect();
        let mut asked = Asked::of(&check).unwrap();
        asked.variables.retain(|name, _| given.contains(name));
        asked
    }

    fn stands(&self) -> bool {
        self.asked().still(&self.kept, || Some(vec![CARD.into()]))
    }

    fn at(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn date(path: &Path, nanos: u64) {
    const WRITE_ATTRIBUTES: u32 = 0x100;
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let held = OpenOptions::new().access_mode(WRITE_ATTRIBUTES).custom_flags(BACKUP_SEMANTICS).open(path).unwrap();
    held.set_modified(UNIX_EPOCH + Duration::from_nanos(nanos)).unwrap();
}

fn file(path: &Path, text: &str, nanos: u64) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    date(path, nanos);
}

fn append(path: &Path) {
    use std::io::Write;
    OpenOptions::new().append(true).open(path).unwrap().write_all(b"x").unwrap();
}

#[test]
fn an_answer_stands_while_nothing_it_was_read_from_has_changed() {
    let tree = Tree::new("same");
    assert!(tree.stands());
    file(&tree.at(r"cache\series-x\pipelines\series-x\check-answer-essential.txt"), &tree.kept, 5);
    assert!(tree.stands());
}

#[test]
fn any_file_that_changes_has_the_shaders_checked_again() {
    for (at, path) in [
        r"engine\coroq-engine.exe",
        r"engine\build.json",
        r"engine\manifest\pipelines-series-x.cqm",
        r"engine\shader-replace\b.dxil",
        r"engine\D3D12\D3D12Core.dll",
        r"game\MicrosoftGame.config",
        r"game\Game.exe",
        r"settings\graphics.json",
        r"cache\series-x\pipelines\series-x\created-pipelines.bin",
        r"cache\series-x\pipelines\series-x\precompile-complete.txt",
        r"cache\series-x\pipelines\series-x\warm-contexts\0123.keys",
        r"cache\shared\created-shaders.bin",
        r"cache\shared\blobs\blobs.index",
    ]
    .into_iter()
    .enumerate()
    {
        let tree = Tree::new(&format!("longer-{at}"));
        append(&tree.at(path));
        assert!(!tree.stands(), "{path} is longer");
        let tree = Tree::new(&format!("gone-{at}"));
        std::fs::remove_file(tree.at(path)).unwrap();
        assert!(!tree.stands(), "{path} is gone");
    }
}

#[test]
fn a_file_or_a_folder_that_appears_has_the_shaders_checked_again() {
    for (at, path) in [
        r"engine\engine-switches.txt",
        r"engine\shader-replace\c.dxil",
        r"cache\series-x\pipelines\series-x\warm-contexts\4567.keys",
        r"cache\series-x\pipelines\series-s\created-pipelines.bin",
        r"cache\shared\shaders\shaders.index",
        r"cache\shared\blobs\00\new",
        r"cache\shared\blobs\01\new",
    ]
    .into_iter()
    .enumerate()
    {
        let tree = Tree::new(&format!("new-{at}"));
        assert!(tree.stands());
        file(&tree.at(path), "new", 7);
        assert!(!tree.stands(), "{path} is new");
    }
}

#[test]
fn a_time_alone_that_changes_has_the_shaders_checked_again() {
    let tree = Tree::new("time");
    let list = tree.at(r"cache\series-x\pipelines\series-x\created-pipelines.bin");
    let text = std::fs::read_to_string(&list).unwrap();
    file(&list, &text, 9);
    assert!(!tree.stands());
}

#[test]
fn another_card_a_new_driver_or_no_card_has_the_shaders_checked_again() {
    let tree = Tree::new("card");
    for cards in [
        None,
        Some(vec!["10de-2c02-1-a1-21".to_owned()]),
        Some(vec![CARD.to_owned(), "8086-1-1-1-1".to_owned()]),
    ] {
        assert!(!tree.asked().still(&tree.kept, || cards));
    }
}

#[test]
fn a_variable_that_matters_has_the_shaders_checked_again() {
    let tree = Tree::new("variable");
    let with = |change: &dyn Fn(&mut Asked)| {
        let mut asked = tree.asked();
        change(&mut asked);
        asked.still(&tree.kept, || Some(vec![CARD.into()]))
    };
    assert!(with(&|_| {}));
    assert!(with(&|a| drop(a.variables.insert("COROQ_LANGUAGE".into(), "de".into()))));
    assert!(with(&|a| drop(a.variables.insert("COROQ_LAUNCHER_DARK".into(), "0".into()))));
    assert!(!with(&|a| drop(a.variables.insert("COROQ_NEW".into(), "1".into()))));
    assert!(!with(&|a| drop(a.variables.insert("COROQ_RELEASE".into(), "1.4.3".into()))));
    assert!(!with(&|a| drop(a.variables.remove("COROQ_PRECOMPILE_SCOPE"))));
    assert!(!with(&|a| a.console = "series-s".into()));
    assert!(!with(&|a| a.manifest = String::new()));
    assert!(!with(&|a| a.engine = tree.at(r"engine\build.json")));
}

#[test]
fn an_answer_cut_short_changed_or_with_work_left_is_not_taken() {
    let tree = Tree::new("text");
    let taken = |kept: &str| tree.asked().still(kept, || Some(vec![CARD.into()]));
    assert!(taken(&tree.kept));
    let lines: Vec<&str> = tree.kept.lines().collect();
    for count in 0..lines.len() {
        assert!(!taken(&lines[..count].join("\n")), "cut after {count} lines");
    }
    assert!(!taken(&tree.kept.replace("precompile-check 0", "precompile-check 1")));
    assert!(!taken(&tree.kept.replace(HEAD, "coroq-check 2")));
    assert!(!taken(&format!("{}more\n", tree.kept)));
}

#[test]
fn the_answer_is_looked_for_where_the_engine_keeps_it() {
    let tree = Tree::new("place");
    let mut asked = tree.asked();
    let folder = Path::new("the cache").join("pipelines").join("series-x");
    assert_eq!(asked.place().unwrap(), folder.join("check-answer-essential.txt"));
    asked.variables.remove("COROQ_PRECOMPILE_SCOPE");
    assert_eq!(asked.place().unwrap(), folder.join("check-answer.txt"));
    asked.variables.remove("COROQ_CACHE_DIR");
    assert!(asked.place().is_none());
}

#[test]
#[ignore = "asks the engine COROQ_TEST_ENGINE itself, in the environment given, with a cache of its own"]
fn an_engine_s_own_answer_stands_until_a_file_changes() {
    let engine = PathBuf::from(std::env::var_os("COROQ_TEST_ENGINE").unwrap());
    let manifest = engine.with_file_name("manifest").join("pipelines-series-x.cqm");
    let ask = || {
        let mut check = Command::new(&engine);
        check.args(["precompile", "--check", "--console", "series-x", "--manifest"]).arg(&manifest);
        check.current_dir(engine.parent().unwrap());
        check
    };
    let place = Asked::of(&ask()).unwrap().place().unwrap();
    let _ = std::fs::remove_file(&place);
    assert!(!stands(&ask()));
    for time in ["first", "second"] {
        let began = Instant::now();
        let said = ask().output().unwrap();
        println!("{time} check: {} ms, {}", began.elapsed().as_millis(), String::from_utf8_lossy(&said.stdout).trim());
        assert!(said.status.success(), "{}", String::from_utf8_lossy(&said.stderr));
        let began = Instant::now();
        let kept = stands(&ask());
        println!("{time} answer: stands {kept}, {:.1} ms", began.elapsed().as_secs_f64() * 1e3);
        assert!(kept, "{}", std::fs::read_to_string(&place).unwrap_or_default());
    }
    let list = place.with_file_name("created-pipelines.bin");
    let was = list.metadata().unwrap().modified().unwrap();
    let held = OpenOptions::new().write(true).open(&list).unwrap();
    held.set_modified(SystemTime::now()).unwrap();
    assert!(!stands(&ask()));
    held.set_modified(was).unwrap();
    drop(held);
    assert!(stands(&ask()));
}
