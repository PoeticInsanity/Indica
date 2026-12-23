// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::{self, File};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;

use super::super::{graphics, keep_choices_for_next_start, load};
use super::tests::{MANAGER, that_waits};
use super::*;

const HOME: &str = "COROQ_TEST_START_HOME";
const WAITS: &str = "COROQ_TEST_START_WAITS";
const PICKS: &str = "COROQ_TEST_START_PICKS";
const LEAVES: &str = "COROQ_TEST_START_LEAVES";
const LOCKED: &str = "COROQ_TEST_START_LOCKED";
const GAME: &str = "0123456789abcdef";
const LAUNCHER: &str = r#"{"format":"coroq-graphics","version":1,"language":"fr","upscaler":"fsr","dlss_mode":"performance","frame_rate_cap":40,"display":{"mode":"windowed"},"title_settings":{"motion_blur":"off"}}"#;
const PANEL: &str = "[overlay]\nopacity = 55\nkey = \"Insert\"\n";
const TAKEN: [&str; 4] = ["upscaler=fsr", "upscaler_mode=performance", "motion_blur=off", "opacity=55"];

struct Pc(PathBuf);

impl Pc {
    fn new() -> Pc {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let home = std::env::temp_dir().join(format!("coroq-start-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&home);
        let pc = Pc(home);
        fs::create_dir_all(pc.graphics().parent().unwrap()).unwrap();
        fs::write(pc.graphics(), LAUNCHER).unwrap();
        fs::write(pc.panel(), PANEL).unwrap();
        pc
    }

    fn graphics(&self) -> PathBuf {
        self.0.join("launcher/games").join(GAME).join("graphics.json")
    }

    fn panel(&self) -> PathBuf {
        self.graphics().with_file_name("overlay.toml")
    }

    fn apart(&self, name: &str) -> PathBuf {
        self.0.join("data/settings-apart").join(GAME).join(name)
    }

    fn lock(&self, on: bool) {
        for file in [self.graphics(), self.panel()] {
            let mut rights = fs::metadata(&file).unwrap().permissions();
            rights.set_readonly(on);
            fs::set_permissions(&file, rights).unwrap();
        }
    }

    fn start(&self, given: &[(&str, &str)]) -> Child {
        for name in ["loaded", "said"] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let mut run = Command::new(std::env::current_exe().unwrap());
        run.args(["settings::menu::start_tests::a_start", "--exact", "--ignored", "--nocapture"]);
        for (name, _) in std::env::vars_os().filter(|(name, _)| name.to_string_lossy().starts_with("COROQ_")) {
            run.env_remove(name);
        }
        run.env(HOME, &self.0)
            .env("COROQ_GRAPHICS_FILE", self.graphics())
            .env("COROQ_DATA_DIR", self.0.join("data"))
            .env("APPDATA", &self.0)
            .env("LOCALAPPDATA", &self.0)
            .envs(given.iter().copied())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }

    fn end(&self, start: Child) -> Vec<String> {
        let out = start.wait_with_output().unwrap();
        let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        assert!(out.status.success(), "{}\n{}", said(&out.stdout), said(&out.stderr));
        fs::read_to_string(self.0.join("said")).unwrap().lines().map(str::to_owned).collect()
    }

    fn played(&self, given: &[(&str, &str)]) -> Vec<String> {
        self.end(self.start(given))
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        self.lock(false);
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn has(said: &[String], lines: &[&str]) {
    for line in lines {
        assert!(said.iter().any(|l| l == line), "{line} in {said:?}");
    }
}

fn fields(file: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

fn held(file: &Path) -> File {
    File::options().read(true).share_mode(0).open(file).unwrap()
}

fn in_force(s: &State) -> Vec<String> {
    let picks = s.opts.iter().filter(|o| o.wanted.is_some()).map(|o| format!("{}={}", o.def.key, o.text(o.wanted)));
    picks.chain([format!("opacity={}", profile::current().opacity)]).collect()
}

#[test]
#[ignore = "alone in its process: started by the tests of a start"]
fn a_start() {
    let Some(home) = std::env::var_os(HOME).map(PathBuf::from) else { return };
    graphics::configure_display();
    load(home.join("settings.ini"));
    fs::write(home.join("loaded"), "").unwrap();
    if let Ok(line) = std::env::var(WAITS) {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            let mut guard = state();
            let s = guard.as_mut().unwrap();
            graphics::reread(s, false);
            if in_force(s).contains(&line) {
                break;
            }
            drop(guard);
            assert!(Instant::now() < until, "{line} never in force");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    if let Ok(pick) = std::env::var(PICKS) {
        let mut guard = state();
        let s = guard.as_mut().unwrap();
        let (key, value) = pick.split_once('=').unwrap();
        let i = s.opts.iter().position(|o| o.def.key == key).unwrap();
        let k = s.opts[i].def.choices.iter().position(|c| c.text == value).unwrap();
        assert!(pick::write(s, pick::Change { picks: vec![(i, Some(k))], fields: Vec::new() }, ""), "{:?}", s.menu.note);
        assert!(s.menu.note.as_ref().is_some_and(|note| note.contains("graphics.json")), "{:?}", s.menu.note);
        assert!(pick::edit_profile(s, |p| p.shader_badge = !p.shader_badge));
        assert!(s.menu.note.as_ref().is_some_and(|note| note.contains("overlay.toml")), "{:?}", s.menu.note);
    }
    let mut left = Vec::new();
    if std::env::var_os(LEAVES).is_some() {
        let mut guard = state();
        let s = guard.as_mut().unwrap();
        (s.manager, s.live) = (Some(&MANAGER), true);
        open(s, None);
        let item = that_waits(s);
        let Item::Setting(i) = item else { panic!("{item:?}") };
        let k = usize::from(s.opts[i].wanted == Some(0));
        let before = fs::read_to_string(editor::path()).unwrap();
        assert!(pick::choose(s, item, k), "{:?}", s.menu.note);
        assert!(s.menu.staged.get(i).is_some(), "{} waits", s.opts[i].def.key);
        assert_eq!(fs::read_to_string(editor::path()).unwrap(), before);
        left.push(format!("left {}={}", s.opts[i].def.key, s.opts[i].text(s.menu.staged.get(i).unwrap())));
        drop(guard);
        keep_choices_for_next_start();
    }
    if let Ok(key) = std::env::var(LOCKED) {
        let mut guard = state();
        let s = guard.as_mut().unwrap();
        (s.manager, s.live) = (Some(&MANAGER), true);
        let i = s.opts.iter().position(|o| o.def.key == key).unwrap();
        left.push(format!("{key}: {:?}", model::reason(s, Item::Setting(i))));
    }
    let mut guard = state();
    let said = in_force(guard.as_mut().unwrap());
    fs::write(home.join("said"), said.into_iter().chain(left).collect::<Vec<_>>().join("\n")).unwrap();
}

#[test]
fn a_file_that_can_be_written_is_the_one_in_use() {
    let pc = Pc::new();
    has(&pc.played(&[]), &TAKEN);
    assert!(!pc.0.join("data").exists());
}

#[test]
fn a_size_chosen_in_the_launcher_can_be_changed_in_the_game() {
    let pc = Pc::new();
    let sizes = [
        r#""display":{"width":2560,"height":1440},"title_settings":{"resolution":"2560x1440"}"#,
        r#""display":{"shape":"16:9","width":1920,"height":1080},"title_settings":{"resolution":"1920x1080"}"#,
        r#""display":{"shape":"screen","lines":1080}"#,
    ];
    for size in sizes {
        fs::write(pc.graphics(), format!(r#"{{"format":"coroq-graphics","version":1,{size}}}"#)).unwrap();
        has(&pc.played(&[(LOCKED, "resolution")]), &["resolution: None"]);
    }
}

#[test]
fn a_file_held_for_a_moment_is_waited_for() {
    let pc = Pc::new();
    let (graphics, panel) = (held(&pc.graphics()), held(&pc.panel()));
    let start = pc.start(&[]);
    std::thread::sleep(Duration::from_millis(900));
    drop((graphics, panel));
    has(&pc.end(start), &TAKEN);
    assert!(!pc.0.join("data").exists());
}

#[test]
fn a_file_held_during_the_whole_start_is_read_once_it_is_free() {
    let pc = Pc::new();
    let graphics = held(&pc.graphics());
    let start = pc.start(&[(WAITS, TAKEN[0])]);
    let until = Instant::now() + Duration::from_secs(60);
    while !pc.0.join("loaded").exists() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(graphics);
    has(&pc.end(start), &TAKEN);
    assert!(!pc.0.join("data").exists());
}

#[test]
fn a_refused_file_is_read_and_the_choices_of_the_game_are_kept_apart() {
    let pc = Pc::new();
    fs::create_dir_all(pc.0.join("data")).unwrap();
    fs::write(pc.0.join("data/graphics.json"), r#"{"format":"coroq-graphics","version":1,"upscaler":"xess"}"#).unwrap();
    pc.lock(true);
    has(&pc.played(&[]), &TAKEN);
    assert_eq!(fs::read_to_string(pc.apart("graphics.json")).unwrap(), LAUNCHER);
    assert_eq!(fs::read_to_string(pc.apart("overlay.toml")).unwrap(), PANEL);

    has(&pc.played(&[(PICKS, "upscaler_mode=quality")]), &["upscaler=fsr", "upscaler_mode=quality", "motion_blur=off", "opacity=55"]);
    assert_eq!(fs::read_to_string(pc.graphics()).unwrap(), LAUNCHER);
    assert_eq!(fs::read_to_string(pc.panel()).unwrap(), PANEL);
    assert_eq!(fs::read_to_string(pc.apart("graphics.start.json")).unwrap(), LAUNCHER);
    assert_eq!(fs::read_to_string(pc.apart("overlay.start.toml")).unwrap(), PANEL);
    let apart = fields(&pc.apart("graphics.json"));
    assert_eq!((apart["dlss_mode"].as_str(), apart["frame_rate_cap"].as_u64()), (Some("quality"), Some(40)));
    assert_ne!(fs::read_to_string(pc.apart("overlay.toml")).unwrap(), PANEL);

    has(&pc.played(&[]), &["upscaler=fsr", "upscaler_mode=quality", "opacity=55"]);

    pc.lock(false);
    fs::write(pc.graphics(), LAUNCHER.replace("performance", "balanced")).unwrap();
    pc.lock(true);
    has(&pc.played(&[]), &["upscaler=fsr", "upscaler_mode=balanced", "opacity=55"]);
}

#[test]
fn the_game_closed_with_the_menu_open_keeps_the_choice_that_waited() {
    let pc = Pc::new();
    let said = pc.played(&[(LEAVES, "1")]);
    let left = said.iter().find_map(|line| line.strip_prefix("left ")).expect("a choice that waits");
    has(&pc.played(&[]), &[left, TAKEN[0]]);
}

#[test]
fn the_switch_gives_the_end_with_the_menu_open_back() {
    let pc = Pc::new();
    pc.played(&[(LEAVES, "1"), ("COROQ_F10_KEEP_AT_END", "0")]);
    assert_eq!(fs::read_to_string(pc.graphics()).unwrap(), LAUNCHER);
}

#[test]
fn the_switch_gives_the_former_place_of_the_choices_back() {
    let pc = Pc::new();
    pc.lock(true);
    let said = pc.played(&[("COROQ_SETTINGS_CARRIED", "0")]);
    assert!(!said.contains(&TAKEN[0].to_owned()), "{said:?}");
    assert!(!pc.0.join("data/settings-apart").exists());
}
