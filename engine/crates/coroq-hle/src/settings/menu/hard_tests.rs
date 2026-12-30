// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use coroq_gpu::device::console::Console;
use coroq_gpu::overlay::menu::Timing;
use coroq_gpu::presentation::framegen::offer::Tier;
use serde_json::{Map, Value, json};

use super::super::{graphics, keep_choices_for_next_start, later, profile_text, write_lock};
use super::sync_tests::{Bench, alone, home};
use super::*;

const GAME: &str = r#"{"format":"coroq-graphics","version":1,"upscaler":"fsr","dlss_mode":"performance","frame_rate_cap":40,"a_newer_field":{"kept":[1,2]},"title_settings":{"motion_blur":"off","a_newer_option":"high"}}"#;
const PANEL: &str = "# written by the player\n[overlay]\nopacity = 55\na_newer_line = 3\nkey = \"Insert\"\n";
const LAUNCHER_LOCK: &str = include_str!("../../../../../../launcher/src/launcher/SettingsWriteLock.cs");

fn fields() -> Map<String, Value> {
    serde_json::from_str(&fs::read_to_string(editor::path()).unwrap()).unwrap()
}

fn texts() -> [String; 2] {
    [editor::path(), profile::path()].map(|file| fs::read_to_string(file).unwrap())
}

fn in_force(bench: &Bench) -> Vec<String> {
    let opts = &bench.s.opts;
    let picks = opts.iter().filter(|o| o.wanted.is_some()).map(|o| format!("{}={}", o.def.key, o.text(o.wanted)));
    let panel = profile::current();
    picks.chain([format!("opacity={}", panel.opacity), format!("corner={}", panel.corner)]).collect()
}

fn picked(bench: &mut Bench, key: &str, word: &str) -> bool {
    let i = model::option(&bench.s, key).unwrap();
    let k = bench.s.opts[i].def.choices.iter().position(|choice| choice.text == word).unwrap();
    bench.s.menu.note = None;
    pick::write(&mut bench.s, pick::Change { picks: vec![(i, Some(k))], fields: Vec::new() }, "")
}

fn told(bench: &Bench, file: &str) {
    assert!(bench.s.menu.note.as_ref().is_some_and(|note| note.contains(file)), "{:?}", bench.s.menu.note);
}

fn child(name: &str) {
    let _ = fs::remove_dir_all(alone(&format!("hard_tests::{name}"), &[]));
}

const LONG: Duration = Duration::from_secs(120);

fn alone_to_write(file: &Path) -> write_lock::Held {
    std::iter::repeat_with(|| write_lock::hold_within(write_lock::WAIT, file)).take(60).flatten().next().unwrap()
}

#[test]
#[ignore = "alone in its process"]
fn damaged_while_playing() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    bench.start(GAME, PANEL);
    let taken = in_force(&bench);
    assert!(["upscaler=fsr", "opacity=55"].iter().all(|line| taken.iter().any(|l| l == line)), "{taken:?}");
    for damaged in [&GAME[..60], "", "\0\0\0\0", "null", "[1,2]", "{}", r#"{"format":"another","upscaler":"xess"}"#] {
        bench.given(damaged, PANEL);
        assert_eq!(in_force(&bench), taken, "{damaged:?}");
        assert!(!picked(&mut bench, "upscaler", "xess"), "{damaged:?}");
        told(&bench, "graphics.json");
        assert_eq!(texts(), [damaged, PANEL]);
        assert_eq!(in_force(&bench), taken, "{damaged:?}: not written, not in force");

        bench.given(GAME, PANEL);
        assert_eq!(in_force(&bench), taken, "{damaged:?}, then whole again");
        assert!(picked(&mut bench, "upscaler", "xess"), "{:?}", bench.s.menu.note);
        let now = fields();
        assert_eq!(now["upscaler"], "xess");
        assert_eq!(now["a_newer_field"], json!({ "kept": [1, 2] }));
        assert_eq!(now["title_settings"]["a_newer_option"], "high");
        bench.given(GAME, PANEL);
    }
}

#[test]
fn a_file_damaged_while_playing_changes_nothing() {
    child("damaged_while_playing");
}

fn look(bench: &mut Bench) {
    graphics::reread(&mut bench.s, true);
    profile::look_at_once();
}

#[test]
#[ignore = "alone in its process"]
fn missing_at_one_look() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    bench.start(GAME, PANEL);
    let taken = in_force(&bench);
    for times in 0..3 {
        fs::remove_file(editor::path()).unwrap();
        fs::remove_file(profile::path()).unwrap();
        look(&mut bench);
        assert_eq!(in_force(&bench), taken, "gone at one look, time {times}");
        bench.given(GAME, PANEL);
        assert_eq!(in_force(&bench), taken, "there again, time {times}");
    }
    fs::remove_file(profile::path()).unwrap();
    look(&mut bench);
    look(&mut bench);
    assert_eq!(profile::current().opacity, profile::Profile::default().opacity, "a file taken away for good gives the defaults");
    bench.given(GAME, PANEL);
    assert_eq!(in_force(&bench), taken);
}

#[test]
fn a_file_missing_at_one_look_changes_nothing() {
    child("missing_at_one_look");
}

#[test]
#[ignore = "alone in its process"]
fn two_writers() {
    if home().is_none() {
        return;
    }
    const TIMES: usize = 60;
    let mut bench = Bench::new();
    bench.start(GAME, PANEL);
    write_lock::AS_PLAYED.store(true, Ordering::Relaxed);
    let (graphics, panel) = (editor::path(), profile::path());
    std::thread::scope(|threads| {
        threads.spawn(|| {
            for n in 1..=TIMES {
                let writing = alone_to_write(graphics);
                let mut now = fields();
                assert_eq!(now.get("the_launchers").and_then(Value::as_u64), (n > 1).then_some(n as u64 - 1));
                if n % 10 == 0 {
                    std::thread::sleep(Duration::from_millis(250));
                }
                now.insert("the_launchers".into(), json!(n));
                editor::replace(graphics, serde_json::to_string(&now).unwrap()).unwrap();
                drop(writing);
                let writing = alone_to_write(panel);
                let now = fs::read_to_string(panel).unwrap();
                let line = |n: usize| format!("a_newer_line = {}\n", n + 2);
                assert!(now.contains(&line(n)), "{n}: {now}");
                editor::replace(panel, now.replace(&line(n), &line(n + 1))).unwrap();
                drop(writing);
            }
        });
        for n in 0..TIMES {
            let word = |n: usize| ["dlss", "fsr", "xess"][n % 3];
            assert!(picked(&mut bench, "upscaler", word(n)), "{:?}", bench.s.menu.note);
            assert!(pick::edit_profile(&mut bench.s, |p| p.corner = n % 4), "{:?}", bench.s.menu.note);
            assert!(later::settled(LONG));
            assert_eq!(fields()["upscaler"], word(n));
            assert_eq!(profile_text::parse(&texts()[1]).corner, n % 4);
        }
    });
    let now = fields();
    assert_eq!((now["the_launchers"].as_u64(), now["upscaler"].as_str()), (Some(TIMES as u64), Some("xess")));
    assert_eq!(now["a_newer_field"], json!({ "kept": [1, 2] }));
    let text = &texts()[1];
    for line in ["# written by the player", "opacity = 55", "a_newer_line = 63", "corner = \"bottom-right\"", "key = \"Insert\""] {
        assert!(text.contains(line), "{line} in {text}");
    }
    let left: Vec<_> = fs::read_dir(graphics.parent().unwrap()).unwrap().map(|f| f.unwrap().file_name()).collect();
    assert!(left.iter().all(|name| !name.to_string_lossy().ends_with(".tmp")), "{left:?}");
}

#[test]
fn two_programs_that_write_at_once_lose_nothing() {
    assert!(LAUNCHER_LOCK.contains(write_lock::NAME), "the launcher takes the same lock");
    child("two_writers");
}

fn slow_program(kept: Duration, meanwhile: impl FnOnce(Sender<()>)) {
    let (started, start) = channel();
    let (writes, told) = channel();
    std::thread::scope(|threads| {
        threads.spawn(move || {
            let (graphics, panel) = (editor::path(), profile::path());
            let writing = alone_to_write(graphics);
            let (mut now, text) = (fields(), fs::read_to_string(panel).unwrap());
            started.send(()).unwrap();
            std::thread::sleep(kept);
            let _ = told.recv_timeout(LONG);
            now.insert("the_launchers".into(), json!(1));
            now.insert("frame_rate_cap".into(), json!(60));
            editor::replace(graphics, serde_json::to_string(&now).unwrap()).unwrap();
            editor::replace(panel, text.replace("opacity = 55", "opacity = 70")).unwrap();
            drop(writing);
        });
        start.recv().unwrap();
        meanwhile(writes);
    });
}

fn both_kept(corner: usize) {
    let now = fields();
    let game = (now["upscaler"].as_str(), now["title_settings"]["motion_blur"].as_str(), now["the_launchers"].as_u64(), now["frame_rate_cap"].as_u64());
    assert_eq!(game, (Some("xess"), Some("on"), Some(1), Some(60)), "{now:?}");
    assert_eq!((&now["a_newer_field"], &now["title_settings"]["a_newer_option"]), (&json!({ "kept": [1, 2] }), &json!("high")));
    let text = &texts()[1];
    let panel = profile_text::parse(text);
    assert_eq!((panel.corner, panel.opacity, panel.scale), (corner, 70, 125), "{text}");
    for line in ["# written by the player", "a_newer_line = 3", "key = \"Insert\""] {
        assert!(text.contains(line), "{line} in {text}");
    }
}

#[test]
#[ignore = "alone in its process"]
fn held_longer_than_the_wait() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    bench.start(GAME, PANEL);
    write_lock::AS_PLAYED.store(true, Ordering::Relaxed);
    let shown = |bench: &Bench, corner: usize| {
        let now = in_force(bench);
        let corner = format!("corner={corner}");
        assert!(["upscaler=xess", "motion_blur=on", &corner].iter().all(|line| now.iter().any(|l| l == line)), "{now:?}");
    };
    let kept = write_lock::WAIT + Duration::from_millis(1500);
    slow_program(kept, |writes| {
        assert!(picked(&mut bench, "upscaler", "xess"), "{:?}", bench.s.menu.note);
        drop(writes);
    });
    look(&mut bench);
    assert!(later::settled(LONG));
    let now = fields();
    assert_eq!((now["upscaler"].as_str(), now["the_launchers"].as_u64()), (Some("xess"), Some(1)), "the player's choice, written over");
    bench.start(GAME, PANEL);
    slow_program(kept, |writes| {
        assert!(picked(&mut bench, "upscaler", "fsr") && picked(&mut bench, "upscaler", "xess"), "{:?}", bench.s.menu.note);
        assert!(picked(&mut bench, "motion_blur", "on"), "{:?}", bench.s.menu.note);
        assert!(pick::edit_profile(&mut bench.s, |p| p.corner = 3), "{:?}", bench.s.menu.note);
        assert!(pick::edit_profile(&mut bench.s, |p| p.scale = 125), "{:?}", bench.s.menu.note);
        assert_eq!(texts(), [GAME, PANEL], "nothing written while the other program writes");
        look(&mut bench);
        shown(&bench, 3);
        drop(writes);
    });
    assert!(later::settled(LONG));
    both_kept(3);
    look(&mut bench);
    shown(&bench, 3);
    let now = in_force(&bench);
    assert!(["frame_rate=60", "opacity=70"].iter().all(|line| now.iter().any(|l| l == line)), "{now:?}");
    assert!(picked(&mut bench, "upscaler", "dlss") && later::settled(LONG), "{:?}", bench.s.menu.note);
    assert_eq!((fields()["upscaler"].as_str(), fields()["the_launchers"].as_u64()), (Some("dlss"), Some(1)), "a choice made later wins");
}

#[test]
fn a_program_that_writes_for_longer_than_the_wait_loses_no_choice() {
    child("held_longer_than_the_wait");
}

fn choose(bench: &mut Bench, corner: usize) {
    assert!(picked(bench, "upscaler", "xess") && picked(bench, "motion_blur", "on"), "{:?}", bench.s.menu.note);
    assert!(pick::edit_profile(&mut bench.s, |p| (p.corner, p.scale) = (corner, 125)), "{:?}", bench.s.menu.note);
}

#[test]
#[ignore = "alone in its process"]
fn held_as_the_game_ends() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    bench.start(GAME, PANEL);
    write_lock::AS_PLAYED.store(true, Ordering::Relaxed);
    slow_program(Duration::ZERO, |writes| {
        choose(&mut bench, 3);
        drop(writes);
        later::at_end(LONG);
        both_kept(3);
    });
    bench.start(GAME, PANEL);
    slow_program(Duration::ZERO, |writes| {
        choose(&mut bench, 2);
        keep_choices_for_next_start();
        let now = fields();
        assert_eq!((now["upscaler"].as_str(), profile_text::parse(&texts()[1]).corner), (Some("xess"), 2), "kept although the other never ended");
        drop(writes);
    });
}

#[test]
fn a_choice_that_waits_is_written_as_the_game_ends() {
    child("held_as_the_game_ends");
}

#[test]
#[ignore = "alone in its process"]
fn held_before_there_is_a_file() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    write_lock::AS_PLAYED.store(true, Ordering::Relaxed);
    let files = [editor::path(), profile::path()];
    for there in [false, true] {
        bench.start(GAME, PANEL);
        files.iter().for_each(|file| fs::remove_file(file).unwrap());
        let writing = channel::<()>();
        std::thread::scope(|threads| {
            let (held, holds) = channel();
            let done = writing.1;
            threads.spawn(move || {
                let lock = alone_to_write(files[0]);
                held.send(()).unwrap();
                let _ = done.recv();
                if there {
                    editor::replace(files[0], r#"{"format":"coroq-graphics","version":1,"upscaler":"fsr","the_launchers":1}"#).unwrap();
                    editor::replace(files[1], "[overlay]\nopacity = 70\n").unwrap();
                }
                drop(lock);
            });
            holds.recv().unwrap();
            assert!(picked(&mut bench, "upscaler", "xess") && picked(&mut bench, "upscaler_mode", "quality"), "{:?}", bench.s.menu.note);
            assert!(pick::edit_profile(&mut bench.s, |p| p.corner = 3), "{:?}", bench.s.menu.note);
            assert!(files.iter().all(|file| !file.exists()));
            drop(writing.0);
        });
        assert!(later::settled(LONG));
        let now = fields();
        assert_eq!((now["format"].as_str(), now["upscaler"].as_str(), now["dlss_mode"].as_str()), (Some("coroq-graphics"), Some("xess"), Some("quality")));
        assert_eq!(now.get("the_launchers").is_some(), there);
        let panel = profile_text::parse(&texts()[1]);
        assert_eq!((panel.corner, panel.opacity), (3, if there { 70 } else { 55 }));
    }
}

#[test]
fn a_choice_made_before_there_is_a_file_waits_too() {
    child("held_before_there_is_a_file");
}

#[test]
#[ignore = "alone in its process"]
fn no_room_for_a_new_file() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    bench.start(GAME, PANEL);
    let taken = in_force(&bench);
    let files = [editor::path(), profile::path()];
    let in_the_way: Vec<PathBuf> =
        files.iter().flat_map(|file| (0..200).map(|n| file.with_extension(format!("{}.{n}.tmp", std::process::id())))).collect();
    for file in &in_the_way {
        fs::write(file, "").unwrap();
    }
    assert!(!picked(&mut bench, "upscaler", "xess"));
    told(&bench, "graphics.json");
    assert!(!pick::edit_profile(&mut bench.s, |p| p.corner = 3));
    told(&bench, "overlay.toml");
    let e = editor::display_field(&bench.s.opts, "mode", json!("windowed")).unwrap_err();
    mode_not_kept(Some(&mut bench.s), &e);
    told(&bench, "graphics.json");
    assert_eq!(texts(), [GAME, PANEL]);
    assert_eq!(in_force(&bench), taken);

    for file in &in_the_way {
        fs::remove_file(file).unwrap();
    }
    assert!(picked(&mut bench, "upscaler", "xess"), "{:?}", bench.s.menu.note);
    assert!(pick::edit_profile(&mut bench.s, |p| p.corner = 3), "{:?}", bench.s.menu.note);
    assert_eq!(fields()["upscaler"], "xess");
    assert!(texts()[1].contains("corner = \"bottom-right\""));
}

#[test]
fn a_file_that_cannot_be_written_stays_as_it_was() {
    child("no_room_for_a_new_file");
}

#[test]
#[ignore = "alone in its process"]
fn from_another_version() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    bench.start(GAME, PANEL);
    let taken = in_force(&bench);
    let newer = GAME.replace("\"version\":1", "\"version\":2");
    bench.start(&newer, PANEL);
    assert_eq!(in_force(&bench), taken);
    assert!(!picked(&mut bench, "upscaler", "xess"));
    told(&bench, "graphics.json");
    assert_eq!(texts(), [newer.as_str(), PANEL]);

    let unknown = GAME.replace("\"fsr\"", "\"a newer upscaler\"").replace("\"motion_blur\":\"off\"", "\"motion_blur\":\"a newer word\"");
    bench.start(&unknown, PANEL);
    let now = in_force(&bench);
    assert!(now.contains(&"upscaler=off".to_owned()) && !now.iter().any(|line| line.starts_with("motion_blur=")), "{now:?}");
    assert!(picked(&mut bench, "upscaler_mode", "quality"), "{:?}", bench.s.menu.note);
    let now = fields();
    assert_eq!((now["upscaler"].as_str(), now["dlss_mode"].as_str()), (Some("a newer upscaler"), Some("quality")));
    assert_eq!(now["title_settings"], json!({ "motion_blur": "a newer word", "a_newer_option": "high" }));
}

#[test]
fn a_file_of_another_version_is_read_and_never_spoiled() {
    child("from_another_version");
}

#[test]
#[ignore = "alone in its process"]
fn the_choice_already_shown() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    model::card::shown_as(Some(Tier::Rtx50));
    bench.start(&GAME.replace("\"frame_rate_cap\":40", "\"frame_rate_cap\":30"), PANEL);
    let rate = model::option(&bench.s, "frame_rate").unwrap();
    let rates = bench.s.opts[rate].def.choices;
    let thirty = rates.iter().position(|choice| choice.text == "30").unwrap();
    bench.s.opts[rate].title = Some(rates[thirty].value);
    let shown = |bench: &Bench, item: Item| model::choices(&bench.s, item).unwrap().now;
    assert_eq!((bench.s.opts[rate].wanted, shown(&bench, Item::Setting(rate))), (None, Some(thirty)));
    assert!(pick::choose(&mut bench.s, Item::Setting(rate), thirty), "{:?}", bench.s.menu.note);
    assert_eq!(fields()["title_settings"]["frame_rate"], "30", "the rate of the game, asked by name");

    assert!(presets::choose(&mut bench.s, 2) && bench.s.menu.undo.is_some(), "{:?}", bench.s.menu.note);
    let written = texts();
    let rows = ["upscaler", "reflex", "frame_rate"].map(|key| Item::Setting(model::option(&bench.s, key).unwrap()));
    for item in rows.into_iter().chain([Item::Tearing, Item::Corner]) {
        let now = shown(&bench, item).expect("a choice in force");
        assert!(pick::choose(&mut bench.s, item, now), "{item:?}: {:?}", bench.s.menu.note);
        assert!(texts() == written && bench.s.menu.undo.is_some(), "{item:?}: the choice already in force changes nothing");
    }
    let other = usize::from(shown(&bench, Item::Corner) == Some(0));
    assert!(pick::choose(&mut bench.s, Item::Corner, other));
    assert!(texts() != written && bench.s.menu.undo.is_none());
}

#[test]
fn a_click_on_the_choice_already_shown_changes_nothing() {
    child("the_choice_already_shown");
}

#[test]
#[ignore = "alone in its process"]
fn ray_tracing_put_back() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    let with = |mode: &str| GAME.replace("\"version\":1", &format!("\"version\":1,\"ray_tracing_mode\":\"{mode}\""));
    for (card, chosen, back) in [(Tier::Intel, "dxr", Some("off")), (Tier::Rtx50, "off", None), (Tier::Amd, "off", None)] {
        model::card::shown_as(Some(card));
        bench.start(&with(chosen), PANEL);
        assert!(pick::reset(&mut bench.s, &[Item::RayTracing]), "{card:?}: {:?}", bench.s.menu.note);
        assert_eq!(fields().get("ray_tracing_mode").and_then(Value::as_str), back, "{card:?}");
        let on = usize::from(back.is_none());
        assert_eq!(model::choices(&bench.s, Item::RayTracing).unwrap().now, Some(on), "{card:?}");
    }
}

#[test]
fn ray_tracing_goes_back_to_what_the_card_starts_with() {
    child("ray_tracing_put_back");
}

#[test]
#[ignore = "alone in its process"]
fn fps_first_while_the_game_traces() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    model::card::shown_as(Some(Tier::Rtx50));
    let waits = |bench: &Bench| model::waits(&bench.s, Item::RayTracing);
    for start in [GAME.to_owned(), GAME.replace("\"version\":1", "\"version\":1,\"ray_tracing_mode\":\"dxr\"")] {
        bench.start(&start, PANEL);
        let before = fields();
        assert_eq!(waits(&bench), Timing::None);
        let listed = presets::picker(&bench.s).list;
        let Some(at) = listed.iter().position(|one| one.name == model::tr("preset.fps")) else {
            return;
        };
        assert_eq!(listed[at - 1].name, model::tr("choice.performance"));

        assert!(presets::choose(&mut bench.s, at), "{:?}", bench.s.menu.note);
        assert_eq!(fields()["ray_tracing_mode"], "off");
        assert_eq!(waits(&bench), Timing::Launch, "ray tracing goes at the next launch");
        let bar = changes::bar(&bench.s, String::new()).expect("a bar that says so");
        let next = model::tell("menu.changes.next", &[&model::tr("menu.rt")]);
        let (last, longer) = bar.lines.split_last().unwrap();
        assert!(bar.waits == Timing::Launch && longer.iter().all(|line| line.contains(&next)), "{:?}", bar.lines);
        assert!(last.starts_with(&model::tr("menu.rt")), "{last}");

        assert!(presets::undo(&mut bench.s), "{:?}", bench.s.menu.note);
        assert_eq!(fields().get("ray_tracing_mode"), before.get("ray_tracing_mode"));
        assert!(waits(&bench) == Timing::None && !changes::shown(&bench.s), "undone: nothing waits any more");

        assert!(presets::choose(&mut bench.s, at), "{:?}", bench.s.menu.note);
        changes::run(&mut bench.s, changes::Act::Discard);
        assert_eq!((waits(&bench), model::choices(&bench.s, Item::RayTracing).unwrap().now), (Timing::None, Some(1)), "given up from the bar");
    }
}

#[test]
fn fps_first_turns_ray_tracing_off_at_the_next_launch_and_undo_puts_it_back() {
    child("fps_first_while_the_game_traces");
}

fn asking(console: &str) -> String {
    GAME.replace("\"version\":1", &format!("\"version\":1,\"console_request\":\"{console}\""))
}

fn console_row(bench: &Bench) -> (Option<String>, Option<usize>, bool) {
    let row = Item::Console;
    (model::reason(&bench.s, row), model::choices(&bench.s, row).unwrap().now, model::waits(&bench.s, row) == Timing::Launch)
}

#[test]
#[ignore = "alone in its process"]
fn on_the_console_of_the_launcher() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    for (runs, console, other) in [(1, Console::SeriesS, "series-x"), (0, Console::SeriesX, "series-s")] {
        bench.start(GAME, PANEL);
        graphics::select_console(Some(console));
        assert_eq!(console_row(&bench), (None, Some(runs), false), "{console:?} given at the start");

        assert!(pick::choose(&mut bench.s, Item::Console, 1 - runs) && pick::commit(&mut bench.s, "the test"));
        assert_eq!(fields()["console_request"], other);
        assert_eq!(console_row(&bench), (None, Some(1 - runs), true), "{console:?}: the other one asked in the game");
        pick::reset(&mut bench.s, &[Item::Console]);
        assert!(pick::commit(&mut bench.s, "the test"));
        assert_eq!(console_row(&bench), (None, Some(runs), false), "{console:?}: back to it");

        bench.given(&asking(other), PANEL);
        assert_eq!(console_row(&bench), (None, Some(1 - runs), true), "{console:?}: the other one asked in the launcher");
        bench.given(GAME, PANEL);
        assert_eq!(console_row(&bench), (None, Some(runs), false), "{console:?}: nothing asked any more");
    }
}

#[test]
fn the_console_of_a_game_can_be_changed_when_the_launcher_starts_it() {
    let _ = fs::remove_dir_all(alone("hard_tests::on_the_console_of_the_launcher", &[("COROQ_LAUNCHER", "1")]));
}

const WITH_THE_MAKERS: &str = "COROQ_TEST_STARTED_WITH_THE_MAKERS";

#[test]
#[ignore = "alone in its process"]
fn one_low_latency_after_the_other() {
    if home().is_none() {
        return;
    }
    let here = if std::env::var_os(WITH_THE_MAKERS).is_some() { 2 } else { 1 };
    let started = GAME.replace("\"version\":1", &format!("\"version\":1,\"reflex\":\"on\",\"vendor_latency\":{}", here == 2));
    editor::observe(&serde_json::from_str(&started).unwrap());
    let mut bench = Bench::new();
    model::card::own_wait_as(Some(true));
    for card in [Tier::Amd, Tier::Intel] {
        model::card::shown_as(Some(card));
        bench.start(&started, PANEL);
        let row = Item::Setting(model::option(&bench.s, "reflex").unwrap());
        let state = |bench: &Bench| {
            let s = &bench.s;
            (model::choices(s, row).unwrap().now, model::timing(s, row), model::waits(s, row), changes::shown(s))
        };
        let as_picked = |k: usize| match k != 0 && k != here {
            true => (Some(k), Timing::Launch, Timing::Launch, true),
            false => (Some(k), Timing::Live, Timing::None, false),
        };
        assert_eq!(state(&bench), as_picked(here), "{card:?}: as the game started");
        for k in [0, here, 3 - here, 0, 3 - here, here, 3 - here] {
            assert!(pick::choose(&mut bench.s, row, k), "{card:?}, {k}: {:?}", bench.s.menu.note);
            assert_eq!(state(&bench), as_picked(k), "{card:?}, {k}");
            let now = fields();
            let written = (now["reflex"].as_str(), now.get("vendor_latency") == Some(&json!(true)));
            assert_eq!(written, (Some(if k == 0 { "off" } else { "on" }), k == 2), "{card:?}, {k}");
        }
        changes::run(&mut bench.s, changes::Act::Discard);
        assert_eq!(state(&bench), as_picked(here), "{card:?}: given up");
        assert!(pick::reset(&mut bench.s, &[row]), "{card:?}: {:?}", bench.s.menu.note);
        assert_eq!(state(&bench), as_picked(1), "{card:?}: put back to its default");
    }
}

#[test]
fn only_the_low_latency_of_the_cards_maker_waits_for_the_next_launch() {
    let _ = fs::remove_dir_all(alone("hard_tests::one_low_latency_after_the_other", &[]));
    let _ = fs::remove_dir_all(alone("hard_tests::one_low_latency_after_the_other", &[(WITH_THE_MAKERS, "1")]));
}

fn warp_row(bench: &Bench) -> (Option<usize>, Timing, Timing, bool) {
    let (s, row) = (&bench.s, Item::FrameWarp);
    (model::choices(s, row).unwrap().now, model::timing(s, row), model::waits(s, row), changes::shown(s))
}

#[test]
#[ignore = "alone in its process"]
fn frame_warp_by_who_presents() {
    if home().is_none() {
        return;
    }
    let warped = GAME.replace("\"version\":1", "\"version\":1,\"frame_warp\":true");
    let mut bench = Bench::new();
    for another in [false, true] {
        model::card::ANOTHER_PRESENTS.set(another);
        bench.start(GAME, PANEL);
        let (when, waits) = if another { (Timing::Launch, Timing::Launch) } else { (Timing::Live, Timing::None) };
        let (off, on) = ((Some(0), when, Timing::None, false), (Some(1), when, waits, another));
        assert_eq!(warp_row(&bench), off, "{another}: as the game started");

        assert!(pick::choose(&mut bench.s, Item::FrameWarp, 1), "{another}: {:?}", bench.s.menu.note);
        assert_eq!(fields()["frame_warp"], true);
        assert_eq!(warp_row(&bench), on, "{another}: turned on in the game");
        assert_eq!(model::facts(&bench.s, Item::FrameWarp).is_empty(), another, "{another}: its state only where it can work");
        for row in [Item::FrameWarpReach, Item::FrameWarpEdges] {
            assert_eq!((model::timing(&bench.s, row), model::waits(&bench.s, row)), (when, Timing::None), "{another}: {row:?}");
        }
        assert!(pick::choose(&mut bench.s, Item::FrameWarp, 0), "{another}: {:?}", bench.s.menu.note);
        assert_eq!(warp_row(&bench), off, "{another}: turned off again");

        bench.given(&warped, PANEL);
        assert_eq!(warp_row(&bench), on, "{another}: turned on in the launcher");
        if another {
            changes::run(&mut bench.s, changes::Act::Discard);
            assert_ne!(fields().get("frame_warp"), Some(&json!(true)));
        } else {
            bench.given(GAME, PANEL);
        }
        assert_eq!(warp_row(&bench), off, "{another}: given up");
    }
}

#[test]
fn frame_warp_waits_for_the_next_launch_where_another_program_presents() {
    child("frame_warp_by_who_presents");
}

#[test]
#[ignore = "alone in its process"]
fn on_a_console_given_by_hand() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    bench.start(&asking("series-x"), PANEL);
    graphics::select_console(Some(Console::SeriesS));
    let (why, now, waits) = console_row(&bench);
    assert!(why.is_some_and(|why| why.contains("--console")));
    assert_eq!((now, waits), (Some(1), false), "the console the game runs on, not the one of the file");
}

#[test]
fn a_console_given_on_the_command_line_holds_its_row() {
    child("on_a_console_given_by_hand");
}

#[test]
#[ignore = "alone in its process"]
fn the_settings_before_a_preset() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    model::card::shown_as(Some(Tier::Rtx50));
    bench.start(GAME, PANEL);
    let custom = |bench: &Bench| {
        let list = presets::picker(&bench.s).list;
        list.iter().position(|one| one.name == model::tr("preset.custom")).map(|at| (at, list[at].line.clone()))
    };
    let of_the_player = |now: &Map<String, Value>| {
        let mut title = now["title_settings"].as_object().unwrap().clone();
        title.retain(|_, word| word != "default");
        (["upscaler", "dlss_mode", "frame_rate_cap"].map(|key| now[key].clone()), title)
    };
    let marks = |now: &Map<String, Value>| ["custom", "preset"].map(|key| now.contains_key(key));
    let start = fields();
    assert!(presets::picker(&bench.s).custom && custom(&bench).is_none());

    assert!(presets::choose(&mut bench.s, 2), "{:?}", bench.s.menu.note);
    assert_eq!(fields()["custom"]["settings"]["upscaler"], "fsr");
    assert!(custom(&bench).is_some_and(|(_, line)| line.starts_with("FSR ")));
    assert!(presets::undo(&mut bench.s));
    assert_eq!((of_the_player(&fields()), marks(&fields())), (of_the_player(&start), [false; 2]), "undone: as if no preset had been picked");
    assert!(custom(&bench).is_none());

    assert!(presets::choose(&mut bench.s, 2) && presets::choose(&mut bench.s, 3), "{:?}", bench.s.menu.note);
    pick::commit(&mut bench.s, "");
    assert_ne!(of_the_player(&fields()), of_the_player(&start));
    let (at, _) = custom(&bench).unwrap();
    assert!(presets::choose(&mut bench.s, at), "{:?}", bench.s.menu.note);
    pick::commit(&mut bench.s, "");
    assert_eq!((of_the_player(&fields()), marks(&fields())), (of_the_player(&start), [false; 2]));
    assert!(presets::picker(&bench.s).custom && custom(&bench).is_none());
}

#[test]
fn the_settings_before_a_preset_come_back_from_the_list() {
    child("the_settings_before_a_preset");
}

fn group_of(item: &str) -> usize {
    placement::table().groups.iter().position(|group| group.rows.contains(&item)).unwrap()
}

#[test]
#[ignore = "alone in its process"]
fn the_keys_of_a_whole_group() {
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    bench.start(GAME, "[keys]\nX = \"G\"\n\n[on_foot]\nwalk_scale = 0.7\n");
    let changed = |bench: &Bench| {
        let (now, first) = (profile::current(), profile_text::Profile::default());
        assert!(bench.s.menu.note.is_none(), "{:?}", bench.s.menu.note);
        [now.keys != first.keys, now.on_foot != first.on_foot]
    };
    assert_eq!(changed(&bench), [true; 2]);
    let all = placement::inside(&bench.s, group_of("keys.context"));
    assert!(all.contains(&Item::KeyContext));
    assert!(pick::reset(&mut bench.s, &all));
    assert_eq!(changed(&bench), [false; 2]);
}

#[test]
fn a_whole_group_of_keys_goes_back_to_its_defaults() {
    child("the_keys_of_a_whole_group");
}

#[test]
#[ignore = "alone in its process"]
fn the_buttons_of_each_vehicle() {
    use padmap::Button::{A, B, X, Y};
    if home().is_none() {
        return;
    }
    let mut bench = Bench::new();
    bench.start(GAME, "[pad]\nA = \"B\"\nB = \"A\"\n");
    let plays = |bench: &Bench| {
        let map = model::pad_map(&bench.s, &profile::current());
        [A, B, X, Y].map(|button| map.target(button))
    };
    let sections = || {
        let text = fs::read_to_string(profile::path()).unwrap();
        ["[pad]", "[pad.vehicle]", "[pad.boat]", "[pad.aircraft]"].map(|section| text.lines().filter(|line| *line == section).count())
    };
    let taken = |bench: &mut Bench, console: padmap::Button, physical: padmap::Button| {
        bench.s.menu.pad_capture = Some(padmap::Capture { console });
        super::pad_capture(&mut bench.s, 1 << physical.index());
        assert!(bench.s.menu.pad_capture.is_none());
    };
    let context = |bench: &mut Bench, k| assert!(pick::choose(&mut bench.s, Item::PadContext, k), "{:?}", bench.s.menu.note);
    let names = model::choices(&bench.s, Item::PadContext).unwrap();
    let words = ["on_foot", "vehicle", "boat", "aircraft"].map(|word| model::tr(&format!("menu.keys.context.{word}")));
    assert_eq!((names.names.as_slice(), names.now), (words.as_slice(), Some(0)));

    context(&mut bench, 1);
    assert_eq!((plays(&bench), sections()), ([B, A, X, Y], [1, 0, 0, 0]), "nothing written before a change");
    taken(&mut bench, X, Y);
    assert_eq!((plays(&bench), sections()), ([B, A, Y, X], [1, 1, 0, 0]));
    for k in [0, 2, 3] {
        context(&mut bench, k);
        assert_eq!(plays(&bench), [B, A, X, Y], "{k}");
    }
    taken(&mut bench, A, A);
    assert_eq!((plays(&bench), sections()), ([A, B, X, Y], [1, 1, 0, 1]));

    assert!(pick::reset(&mut bench.s, &[Item::PadButton(A)]));
    assert_eq!((plays(&bench), sections()), ([B, A, X, Y], [1, 1, 0, 0]), "the same as on foot again");
    context(&mut bench, 1);
    let all = placement::inside(&bench.s, group_of("pad.context"));
    assert!(all.contains(&Item::PadContext));
    assert!(pick::reset(&mut bench.s, &all));
    assert_eq!((plays(&bench), sections()), ([B, A, X, Y], [1, 0, 0, 0]), "the vehicle's alone");
    context(&mut bench, 0);
    assert!(pick::reset(&mut bench.s, &all));
    assert_eq!((plays(&bench), sections()), ([A, B, X, Y], [1, 0, 0, 0]));
}

#[test]
fn each_vehicle_has_buttons_of_its_own_in_the_menu() {
    child("the_buttons_of_each_vehicle");
}
