// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};

use super::*;
use crate::presentation::screenshot;

const FOLDER: &str = "COROQ_SCREENSHOTS";

fn the_title_s_own(n: u32) -> Vec<u8> {
    let [width, height] = SIZE.map(|size| size as i32);
    let moved = STEP * n as i32;
    let mut raw = Vec::new();
    for y in 0..height {
        raw.push(0);
        for x in 0..width {
            let texel = if interface(x, y) { u32::MAX } else { world(x - moved, y) };
            raw.extend_from_slice(&texel.to_le_bytes()[..3]);
        }
    }
    crate::diag::capture::png(SIZE[0], SIZE[1], &raw)
}

fn saved(folder: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path());
    files.filter(|file| file.extension().is_some_and(|kind| kind == "png")).collect()
}

fn plays() {
    let folder = PathBuf::from(std::env::var_os(FOLDER).expect("a folder"));
    let mut title = generating_with_a_stand_in();
    title.settled();

    screenshot::request("a key");
    assert!(title.frame(1, false), "the picture asked for");
    let kept = until("the picture asked for", || saved(&folder).pop());
    assert!(std::fs::read(&kept).expect("the picture") == the_title_s_own(1), "not the title's own picture");

    title.settled();
    let game = std::thread::spawn(|| screenshot::take_and_wait("the game"));
    let mut n = 1;
    until("the game's own capture", || {
        n += 1;
        assert!(title.frame(n, false), "picture {n}");
        title.settled();
        game.is_finished().then_some(())
    });
    let name = game.join().expect("answered").expect("saved while the game waited");
    let taken = std::fs::read(folder.join(format!("{name}.png"))).expect("the game's picture");
    assert!((2..=n).any(|n| taken == the_title_s_own(n)), "not one of the title's own pictures");
    assert_eq!(saved(&folder).len(), 2);
    title.ends();
}

#[test]
fn a_screenshot_is_the_title_s_own_picture_while_frames_are_generated() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let test = "a_screenshot_is_the_title_s_own_picture_while_frames_are_generated";
    let folder = std::env::temp_dir().join(format!("coroq-photo-{}", std::process::id()));
    let more = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (FOLDER, folder.to_str().expect("a path"))];
    let (_, ended_well) = in_a_process_of_its_own(module_path!(), test, "0", &more);
    let _ = std::fs::remove_dir_all(&folder);
    assert!(ended_well);
}
