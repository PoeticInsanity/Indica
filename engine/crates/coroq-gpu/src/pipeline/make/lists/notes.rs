// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use super::super::first_drawn::Lines;
use super::blobs;

const NAME: &str = "lists-keys.txt";
const MOST_READ: u64 = 4 << 20;

struct Notes {
    earlier: HashSet<String>,
    now: Mutex<HashSet<String>>,
    file: Lines,
}

fn read(file: &Path, keys: &mut HashSet<String>) {
    let mut bytes = Vec::new();
    if File::open(file).and_then(|file| file.take(MOST_READ).read_to_end(&mut bytes)).is_ok() {
        let text = String::from_utf8_lossy(&bytes);
        keys.extend(text.lines().map(str::trim).filter(|key| !key.is_empty()).map(str::to_owned));
    }
}

impl Notes {
    fn of(folder: Option<&Path>) -> Notes {
        let mut earlier = HashSet::new();
        let beside = folder.and_then(|folder| folder.parent()?.read_dir().ok());
        for of_a_driver in beside.into_iter().flatten().flatten() {
            read(&of_a_driver.path().join(NAME), &mut earlier);
        }
        Notes { earlier, now: Mutex::default(), file: Lines::of(folder.map(|folder| folder.join(NAME))) }
    }

    fn knows(&self, pipeline: &str) -> bool {
        self.earlier.contains(pipeline)
    }

    fn add(&self, pipeline: &str) -> bool {
        let new = !self.knows(pipeline)
            && self.now.lock().unwrap_or_else(PoisonError::into_inner).insert(pipeline.to_owned());
        if new {
            self.file.add(pipeline);
        }
        new
    }
}

fn notes() -> &'static Notes {
    static NOTES: OnceLock<Notes> = OnceLock::new();
    NOTES.get_or_init(|| Notes::of(blobs::dir().map(PathBuf::as_path)))
}

pub(super) fn known(pipeline: &str) -> bool {
    notes().knows(pipeline)
}

pub(super) fn earlier() -> usize {
    notes().earlier.len()
}

pub(super) fn add(pipeline: &str) -> bool {
    notes().add(pipeline)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("coroq-lists-notes-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            ["a", "b"].iter().for_each(|driver| std::fs::create_dir_all(folder.join(driver)).expect("a folder"));
            Folder(folder)
        }

        fn of(&self, driver: &str) -> Notes {
            Notes::of(Some(&self.0.join(driver)))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn what_a_run_drew_is_known_to_the_next_under_another_driver_too() {
        let folder = Folder::new("next");
        let first = folder.of("a");
        assert!(!first.knows("one"));
        assert_eq!(["one", "two", "one"].map(|key| first.add(key)), [true, true, false]);
        assert!(!first.knows("one"), "for the next run, not for this one");
        blobs::end();
        for driver in ["a", "b"] {
            let next = folder.of(driver);
            assert_eq!(["one", "two", "three"].map(|key| next.knows(key)), [true, true, false], "{driver}");
            assert!(!next.add("one"), "it is written once");
        }
        assert_eq!(std::fs::read_to_string(folder.0.join("a").join(NAME)).expect("the notes"), "one\ntwo\n");
    }

    #[test]
    fn damaged_notes_lose_what_is_damaged_and_nothing_else() {
        let folder = Folder::new("damaged");
        let file = folder.0.join("a").join(NAME);
        std::fs::write(&file, b"one\n\xff\xfe\x00tw\n\n  three  \nfou").expect("the notes");
        let notes = folder.of("a");
        assert_eq!(["one", "two", "three", "four"].map(|key| notes.knows(key)), [true, false, true, false]);
        std::fs::remove_file(&file).expect("the notes");
        assert!(folder.of("a").earlier.is_empty());
        assert!(Notes::of(None).earlier.is_empty(), "no folder at all");
        assert!(Notes::of(None).add("one"));
    }
}
