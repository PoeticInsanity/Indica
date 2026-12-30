// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::arc::commands;
use crate::host::card_as::tests::{is_the_child, of_cards, that_are};

const LOSES: &str = "COROQ_TEST_ARC_EARLY_LOSES";

const LIKE_B: &str = "COROQ_TEST_ARC_EARLY_LISTS";

struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("coroq-arc-early-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        Folder(folder)
    }

    fn mark(&self) -> Option<String> {
        std::fs::read_to_string(self.0.join(MARK)).ok()
    }

    fn says(&self, words: &str) -> bool {
        let files = std::fs::read_dir(&self.0).expect("the folder").map(|entry| entry.expect("a file").path());
        files.filter_map(|path| std::fs::read(path).ok()).any(|log| String::from_utf8_lossy(&log).contains(words))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn only_a_loss_in_the_first_minute_counts_and_a_second_one_ends_the_trial() {
    let folder = Folder::new("marks");
    let dir = folder.0.as_path();
    lost(dir, "1.5.0", EARLY + Duration::from_secs(1), false);
    assert_eq!(folder.mark(), None, "a loss after an hour of play says nothing of these lists");
    lost(dir, "1.5.0", EARLY, false);
    assert_eq!(kept(dir, "1.5.0"), Some(FIRST));
    lost(dir, "1.5.0", EARLY * 2, true);
    assert_eq!(kept(dir, "1.5.0"), Some(FIRST), "it held for a minute");
    lost(dir, "1.5.0", Duration::ZERO, true);
    assert_eq!(kept(dir, "1.5.0"), Some(AGAIN));
    lost(dir, "1.5.0", Duration::ZERO, false);
    assert_eq!(kept(dir, "1.5.0"), Some(AGAIN), "it is not tried twice in a version");
    assert_eq!(kept(dir, "1.6.0"), None);
    assert_eq!(folder.mark(), None, "the next version starts as if nothing had happened");
    std::fs::write(dir.join(MARK), "coroq").expect("a mark cut short");
    assert_eq!(kept(dir, "1.5.0"), None);
}

#[test]
fn an_alchemist_lost_at_once_has_the_lists_of_a_b580_until_they_fail_too() {
    const NAME: &str = "an_alchemist_lost_at_once_has_the_lists_of_a_b580_until_they_fail_too";
    if is_the_child() {
        coroq_base::logging::init_prepare(false).expect("a log");
        crate::host::install_warp();
        crate::host::host().expect("the software card");
        let like_b = std::env::var_os(LIKE_B).is_some();
        assert_eq!((commands::units(), commands::per_list()), if like_b { (256, true) } else { (0, false) });
        if std::env::var_os(LOSES).is_some() {
            assert!(crate::host::remove_device_for_test());
            crate::host::log_removal_context();
        }
        coroq_base::logging::shutdown();
        coroq_base::logging::flush();
        return;
    }
    let folder = Folder::new("starts");
    let play = |word: &str, set: &[(&str, &str)]| {
        let logs = folder.0.to_str().expect("a path");
        of_cards(&that_are(|card| card.word == word), module_path!(), NAME, &[&[("COROQ_LOG_DIR", logs)], set].concat());
        folder.mark()
    };
    let mark = |why| Some(format!("coroq {VERSION}: {why}\n"));
    assert_eq!(play("b580", &[(LOSES, "1"), (LIKE_B, "1")]), None, "a B580 has them already");
    assert_eq!(play("a750", &[(LOSES, "1"), (SWITCH, "0")]), None);
    assert_eq!(play("a750", &[(LOSES, "1")]), mark(FIRST));
    assert!(!folder.says("lists are made as those of a B580"));
    for _ in 0..2 {
        assert_eq!(play("a750", &[(LIKE_B, "1")]), mark(FIRST));
    }
    assert!(folder.says("lists are made as those of a B580"), "the log says when the trial is on");
    play("a750", &[(SWITCH, "0")]);
    let own = |units, per_list| [("COROQ_ARC_LIST_UNITS", units), ("COROQ_ARC_ALLOCATOR_PER_LIST", per_list), (LOSES, "1")];
    assert_eq!(play("a750", &own("0", "0")), mark(FIRST), "the lists of a B580 were not tried");
    assert_eq!(play("a750", &[(LOSES, "1"), (LIKE_B, "1")]), mark(AGAIN));
    assert_eq!(play("a750", &[]), mark(AGAIN));
    assert!(folder.says("they did not help"));
    std::fs::remove_file(folder.0.join(MARK)).expect("the mark");
    let set = [&own("256", "1")[..], &[(LIKE_B, "1")]].concat();
    assert_eq!(play("a750", &set), mark(AGAIN), "the player had tried them");
}
