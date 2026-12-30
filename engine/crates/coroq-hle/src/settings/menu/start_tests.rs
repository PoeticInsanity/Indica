// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::{self, File};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use serde_json::Value;

use super::super::{applying, asking, get, graphics, keep_choices_for_next_start, levels, load, put, switches, title_menu, world_lod};
use super::sync_tests::NO_DEVICE;
use super::tests::{MANAGER, NOWHERE, that_waits};
use super::*;
use crate::modules::input::gameinput::leave_menu;
use coroq_game::hooks::GuestSettingsManager;
use coroq_game::settings::SETTINGS_BLOCK_LEN;
use coroq_gpu::presentation::{middle_image, upscale::dlss};

const HOME: &str = "COROQ_TEST_START_HOME";
const WAITS: &str = "COROQ_TEST_START_WAITS";
const PICKS: &str = "COROQ_TEST_START_PICKS";
const LEAVES: &str = "COROQ_TEST_START_LEAVES";
const LOCKED: &str = "COROQ_TEST_START_LOCKED";
const TITLE: &str = "COROQ_TEST_START_TITLE";
const IN_PLAY: &str = "COROQ_TEST_START_IN_PLAY";
const TOLD: &str = "COROQ_TEST_START_TOLD";
const NO_RESET: &str = "COROQ_TEST_START_NO_RESET";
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
            .envs(given.iter().copied().chain([NO_DEVICE]))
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

fn launcher_sets(file: &Path, key: &str, value: &str) {
    let mut own = fields(file);
    own["title_settings"][key] = value.into();
    own["updated_by"] = "launcher".into();
    std::thread::sleep(Duration::from_millis(50));
    editor::replace(file, own.to_string()).unwrap();
}

fn held(file: &Path) -> File {
    File::options().read(true).share_mode(0).open(file).unwrap()
}

fn in_force(s: &State) -> Vec<String> {
    let picks = s.opts.iter().filter(|o| o.wanted.is_some()).map(|o| format!("{}={}", o.def.key, o.text(o.wanted)));
    picks.chain([format!("opacity={}", profile::current().opacity)]).collect()
}

static PAGE: AtomicUsize = AtomicUsize::new(0);

fn title_plays(steps: &str) -> String {
    let mut words = vec![0u128; SETTINGS_BLOCK_LEN.div_ceil(16)];
    let block = words.as_mut_ptr().cast::<u8>();
    leave_menu::page_at(&raw const PAGE as usize, "");
    {
        let mut guard = state();
        let s = guard.as_mut().unwrap();
        (s.manager, s.live) = (Some(&MANAGER), true);
    }
    let option = |key: &str| state().as_ref().unwrap().opts.iter().position(|o| o.def.key == key).unwrap();
    let target = |i: usize| state().as_ref().unwrap().opts[i].def.target;
    for step in steps.split(' ') {
        match step.split_once('=') {
            None => PAGE.store(usize::from(step == "opens"), Ordering::Release),
            Some((key, value)) => {
                let (from, key) = key.split_once(':').unwrap_or(("title", key));
                let i = option(key);
                if from != "title" {
                    let mut guard = state();
                    let s = guard.as_mut().unwrap();
                    let k = s.opts[i].def.choices.iter().position(|c| c.text == value);
                    if from == "launcher" {
                        launcher_sets(editor::path(), key, value);
                        graphics::reread(s, true);
                    } else {
                        let change = pick::Change { picks: vec![(i, k)], fields: Vec::new() };
                        assert!(k.is_some() && pick::write(s, change, ""), "{:?}", s.menu.note);
                    }
                    let queued = s.opts[i].take_queued(|_, _| ());
                    assert_eq!(queued, Some(k), "{step}");
                }
                unsafe {
                    put(block, target(i), value.parse().unwrap());
                    applying(block);
                }
            }
        }
        title_menu::look(state().as_mut().unwrap());
    }
    let now = |key: &str| unsafe { get(block, target(option(key))) }.unwrap();
    format!("title gamma={} hdr_black_level={}", now("gamma"), now("hdr_black_level"))
}

const BLOCK_AT: usize = 0x100;

static HAS_A_BLOCK: GuestSettingsManager = GuestSettingsManager {
    apply: NOWHERE,
    update: NOWHERE,
    needs_update: NOWHERE,
    current_at: BLOCK_AT,
    pending_flag_at: 0x10,
    restart_flag_at: 0x11,
    set_slot: 0,
    world_lod_scale: 0,
    open_page: 0,
    saved_in: "",
    hdr_peak_chosen_at: 0x480,
};

static SETS: AtomicUsize = AtomicUsize::new(0);

extern "system" fn title_sets(manager: usize, block: usize) -> u8 {
    SETS.fetch_add(1, Ordering::Relaxed);
    unsafe { std::ptr::copy_nonoverlapping(block as *const u8, (manager + BLOCK_AT) as *mut u8, SETTINGS_BLOCK_LEN) };
    1
}

fn picked_in_play(steps: &str) -> Vec<String> {
    let functions = [title_sets as *const () as usize];
    let mut memory = vec![0u128; (BLOCK_AT + SETTINGS_BLOCK_LEN).div_ceil(16)];
    let manager = memory.as_mut_ptr() as usize;
    unsafe { (manager as *mut usize).write(functions.as_ptr() as usize) };
    let block = (manager + BLOCK_AT) as *mut u8;
    {
        let mut guard = state();
        let s = guard.as_mut().unwrap();
        (s.manager, s.live) = (Some(&HAS_A_BLOCK), true);
    }
    if std::env::var_os(NO_RESET).is_none() {
        dlss::reset_hooked(1);
        dlss::render_thread_hooked();
    }
    let field = |key: &str| {
        let target = state().as_ref().unwrap().opts.iter().find(|o| o.def.key == key).unwrap().def.target;
        unsafe { get(block, target) }.unwrap()
    };
    let told = |step: &str, key: &str| {
        let sets = SETS.swap(0, Ordering::Relaxed);
        format!(
            "{step}: engine {:?}{}, title {} in {sets} sets",
            levels::held_level(key),
            if levels::taken_here() { " taken" } else { "" },
            field(key)
        )
    };
    let mut said = Vec::new();
    for step in steps.split(' ') {
        let (key, value) = step.split_once('=').unwrap();
        if value == "start" {
            unsafe { applying(block) };
        } else {
            launcher_sets(editor::path(), key, value);
            graphics::reread(state().as_mut().unwrap(), true);
            unsafe { asking(manager) };
        }
        said.push(told(step, key));
    }
    said
}

#[test]
#[ignore = "alone in its process: started by the tests of a start"]
fn a_start() {
    let Some(home) = std::env::var_os(HOME).map(PathBuf::from) else { return };
    graphics::configure_display();
    if std::env::var_os(TOLD).is_some() {
        switches::export();
    }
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
    if let Ok(steps) = std::env::var(TITLE) {
        left.push(title_plays(&steps));
        left.push(format!("a world farther than the title's: {}", world_lod::held_farther()));
    }
    if let Ok(steps) = std::env::var(IN_PLAY) {
        left.extend(picked_in_play(&steps));
    }
    if std::env::var_os(TOLD).is_some() {
        left.push(format!("{} steps a second left to the title", middle_image::least_steps()));
    }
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
fn a_test_is_never_in_the_files_of_the_player() {
    if std::env::var_os("COROQ_GRAPHICS_FILE").is_some() || std::env::var_os("COROQ_SETTINGS").is_some() {
        return;
    }
    let own = std::env::temp_dir().join("coroq-tests");
    for file in [editor::asked(), editor::path(), profile::path()] {
        assert!(file.starts_with(&own), "{}", file.display());
    }
}

#[test]
fn a_file_that_can_be_written_is_the_one_in_use() {
    let pc = Pc::new();
    has(&pc.played(&[]), &TAKEN);
    assert!(!pc.0.join("data").exists());
}

#[test]
fn the_steps_chosen_before_are_left_to_the_title_from_the_start() {
    let pc = Pc::new();
    for (chosen, by_hand, left) in [("35", "", 35), ("40", "", 40), ("auto", "", 24), ("35", "20", 24)] {
        let mut own = fields(&pc.graphics());
        own["middle_image_steps"] = chosen.into();
        fs::write(pc.graphics(), own.to_string()).unwrap();
        let line = format!("{left} steps a second left to the title");
        has(&pc.played(&[(TOLD, "1"), ("COROQ_MIDDLE_IMAGE_LEAST_STEPS", by_hand)]), &[&line]);
    }
}

#[test]
fn a_farther_world_is_held_with_a_draw_distance_and_without() {
    let pc = Pc::new();
    for (scale, part, farther) in [("1", 100, false), ("4", 100, true), ("1", 200, true), ("0.5", 125, false)] {
        launcher_sets(&pc.graphics(), "lod_scale", scale);
        let mut own = fields(&pc.graphics());
        own["draw_distance"] = part.into();
        fs::write(pc.graphics(), own.to_string()).unwrap();
        let line = format!("a world farther than the title's: {farther}");
        has(&pc.played(&[(TITLE, "lod_scale=1")]), &[&line]);
    }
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
fn the_settings_of_the_game_are_played_and_not_the_shared_ones() {
    let pc = Pc::new();
    let shared = [pc.0.join("launcher/graphics.json"), pc.0.join("Indica/graphics.json")];
    let others = LAUNCHER.replace("fsr", "xess").replace("performance", "dlaa");
    for file in &shared {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, &others).unwrap();
        fs::write(file.with_file_name("overlay.toml"), "[overlay]\nopacity = 20\n").unwrap();
    }
    has(&pc.played(&[(LEAVES, "1")]), &[TAKEN[0], TAKEN[2], TAKEN[3]]);
    assert_ne!(fs::read_to_string(pc.graphics()).unwrap(), LAUNCHER);
    for file in &shared {
        assert_eq!(fs::read_to_string(file).unwrap(), others);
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
fn the_engine_takes_a_level_of_its_own_at_once_and_the_title_is_never_given_it() {
    const NOTHING_WAITS: (&str, &str) = ("COROQ_HDR_REFRESH", "0");
    let held_here = [
        ("reflection_rays", ("low", 0), ("ultra", 3)),
        ("distant_sun_shadows", ("off", 0), ("high", 2)),
        ("screen_occlusion", ("low", 0), ("high", 2)),
        ("water_lighting", ("low", 0), ("high", 2)),
    ];
    for (key, low, high) in held_here {
        let steps = ["start", low.0, high.0, "default"].map(|value| format!("{key}={value}"));
        let left = "title 0 in 0 sets";
        has(
            &Pc::new().played(&[(IN_PLAY, &steps.join(" ")), NOTHING_WAITS]),
            &[
                &format!("{}: engine None taken, {left}", steps[0]),
                &format!("{}: engine Some({}) taken, {left}", steps[1], low.1),
                &format!("{}: engine Some({}) taken, {left}", steps[2], high.1),
                &format!("{}: engine None taken, {left}", steps[3]),
            ],
        );
        let said = Pc::new().played(&[(IN_PLAY, &steps.join(" ")), NOTHING_WAITS, (levels::SWITCH, "0")]);
        has(&said, &[&format!("{}: engine None, {left}", steps[1])]);
    }
}

#[test]
fn a_level_that_needs_the_titles_reset_waits_for_the_next_start_without_it() {
    let pc = Pc::new();
    let played = |steps: &str| pc.played(&[(IN_PLAY, steps), ("COROQ_HDR_REFRESH", "0"), (NO_RESET, "1")]);
    has(&played("water_lighting=start water_lighting=low"), &["water_lighting=low: engine None, title 0 in 0 sets"]);
    has(&played("water_lighting=start"), &["water_lighting=start: engine Some(0) taken, title 0 in 0 sets"]);
}

#[test]
fn the_size_of_the_waters_reflections_changes_at_a_start_alone() {
    let pc = Pc::new();
    let key = "full_water_reflections";
    let played = |then: &str, said: [&str; 2]| {
        let steps = ["start", then].map(|value| format!("{key}={value}"));
        let lines: [String; 2] = std::array::from_fn(|i| format!("{}: engine {}, title 0 in 0 sets", steps[i], said[i]));
        has(&pc.played(&[(IN_PLAY, &steps.join(" ")), ("COROQ_HDR_REFRESH", "0")]), &lines.each_ref().map(String::as_str));
    };
    played("on", ["None taken", "None"]);
    played("off", ["Some(1) taken", "Some(1)"]);
    played("on", ["Some(0) taken", "Some(0)"]);
}

fn chosen(pc: &Pc, key: &str) -> Option<String> {
    fields(&pc.graphics())["title_settings"][key].as_str().map(str::to_owned)
}

#[test]
fn the_brightness_chosen_in_the_title_menu_is_the_choice_of_the_next_start() {
    let pc = Pc::new();
    let said = pc.played(&[(TITLE, "gamma=15 opens gamma=16 gamma=17 closes gamma=17")]);
    has(&said, &["gamma=17", "title gamma=17 hdr_black_level=0", TAKEN[2]]);
    assert_eq!(chosen(&pc, "gamma").as_deref(), Some("17"));
    has(&pc.played(&[(TITLE, "gamma=15")]), &["gamma=17", "title gamma=17 hdr_black_level=0"]);
}

#[test]
fn the_last_choice_wins_between_f10_and_the_title_menu() {
    let pc = Pc::new();
    let said = pc.played(&[(TITLE, "gamma=15 f10:gamma=20 opens gamma=21 closes")]);
    has(&said, &["gamma=21", "title gamma=21 hdr_black_level=0"]);
    let said = pc.played(&[(TITLE, "gamma=21 opens gamma=22 f10:gamma=5 closes gamma=22")]);
    has(&said, &["gamma=5", "title gamma=5 hdr_black_level=0"]);
    assert_eq!(chosen(&pc, "gamma").as_deref(), Some("5"));
}

#[test]
fn a_brightness_set_in_the_launcher_after_one_of_the_title_menu_is_the_one_played() {
    let pc = Pc::new();
    pc.played(&[(TITLE, "gamma=15 gamma=17 opens gamma=18 closes")]);
    assert_eq!(chosen(&pc, "gamma").as_deref(), Some("18"));
    launcher_sets(&pc.graphics(), "gamma", "20");
    has(&pc.played(&[(TITLE, "gamma=15 gamma=18")]), &["gamma=20", "title gamma=20 hdr_black_level=0"]);
    let said = pc.played(&[(TITLE, "gamma=15 gamma=18 opens gamma=21 gamma=22 closes")]);
    has(&said, &["gamma=22", "title gamma=22 hdr_black_level=0"]);
    assert_eq!(chosen(&pc, "gamma").as_deref(), Some("22"));
}

#[test]
fn a_brightness_set_in_the_launcher_with_the_title_menu_open_counts_until_the_next_step() {
    let pc = Pc::new();
    let said = pc.played(&[(TITLE, "gamma=22 opens gamma=23 launcher:gamma=10")]);
    has(&said, &["gamma=10", "title gamma=10 hdr_black_level=0"]);
    let said = pc.played(&[(TITLE, "gamma=23 opens launcher:gamma=12 gamma=13 closes")]);
    has(&said, &["gamma=13", "title gamma=13 hdr_black_level=0"]);
    assert_eq!(chosen(&pc, "gamma").as_deref(), Some("13"));
}

#[test]
fn a_brightness_given_up_in_the_title_menu_is_the_title_s_own_again() {
    let pc = Pc::new();
    let said = pc.played(&[(TITLE, "gamma=15 opens gamma=16 gamma=15 closes")]);
    assert!(!said.iter().any(|line| line.starts_with("gamma=")), "{said:?}");
    assert_eq!(chosen(&pc, "gamma").as_deref(), Some("default"));
    has(&pc.played(&[(TITLE, "gamma=18")]), &["title gamma=18 hdr_black_level=0"]);
}

#[test]
fn the_switch_puts_the_choice_of_f10_back_over_the_title_menu() {
    let pc = Pc::new();
    let said = pc.played(&[(TITLE, "gamma=15 f10:gamma=20 opens gamma=21 closes"), (title_menu::SWITCH, "0")]);
    has(&said, &["gamma=20", "title gamma=20 hdr_black_level=0"]);
    assert_eq!(chosen(&pc, "gamma").as_deref(), Some("20"));
}

#[test]
fn the_switch_gives_the_former_place_of_the_choices_back() {
    let pc = Pc::new();
    pc.lock(true);
    let said = pc.played(&[("COROQ_SETTINGS_CARRIED", "0")]);
    assert!(!said.contains(&TAKEN[0].to_owned()), "{said:?}");
    assert!(!pc.0.join("data/settings-apart").exists());
}
