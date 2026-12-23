// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::{containers, locate_container};
use super::{Attempt, Open, Update, current};
use std::fs;
use std::os::windows::fs::OpenOptionsExt;

#[test]
fn a_new_save_is_written_whole_when_an_old_one_of_its_name_is_free_again() {
    written_whole(false);
}

#[test]
fn a_new_save_is_written_whole_when_the_game_lists_its_saves_before_it_is_sent() {
    written_whole(true);
}

fn written_whole(listed_before_it_is_sent: bool) {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("coroq-save-late-{}-{unique}", std::process::id()));
    let old = root.join("SARC%200001");
    fs::create_dir_all(&old).unwrap();
    for (file, data) in [(".display", "Chapter 2"), ("head", "old head"), ("slot%201", "old save")] {
        fs::write(old.join(file), data).unwrap();
    }
    let other_program = fs::OpenOptions::new().read(true).share_mode(0).open(old.join("slot%201")).unwrap();
    assert!(containers(&root).is_empty());

    let dir = locate_container(&root, "SARC 0001");
    let update = Update {
        watch: None,
        name: "SARC 0001".to_owned(),
        dir: dir.clone(),
        display: Some("Chapter 1".to_owned()),
        changes: vec![("slot 1".to_owned(), Some(b"new game".to_vec()))],
        _open: Open::on(&dir),
    };
    drop(other_program);
    if listed_before_it_is_sent {
        assert!(containers(&root).is_empty());
    }
    assert!(update.submit(&mut Attempt::default()).is_ok());
    drop(update);
    for _ in 0..2 {
        assert_eq!(containers(&root), [("SARC 0001".to_owned(), dir.clone())]);
        let version = current(&dir).unwrap().unwrap();
        assert_eq!((version.display.as_str(), &version.blobs[..]), ("Chapter 1", &["slot 1".to_owned()][..]));
        assert_eq!(fs::read(version.blob(0)).unwrap(), b"new game");
    }
    let aside = root.join("SARC%200001~old");
    for (file, data) in [(".display", "Chapter 2"), ("head", "old head"), ("slot%201", "old save")] {
        assert_eq!(fs::read_to_string(aside.join(file)).unwrap(), data);
    }
    fs::remove_dir_all(root).unwrap();
}
