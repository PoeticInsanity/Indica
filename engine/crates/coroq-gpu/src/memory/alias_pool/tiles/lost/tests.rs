// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;

use super::*;
use crate::host::card_as::tests::{is_the_child, of_cards, that_are};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("coroq-pool-pages-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        Folder(folder)
    }

    fn mark(&self) -> Option<String> {
        std::fs::read_to_string(self.0.join(MARK)).ok()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_mark_lasts_until_the_next_version() {
    let folder = Folder::new("version");
    let dir = folder.0.as_path();
    assert!(!kept(dir, "1.6.0"));
    leave(dir, "1.6.0");
    for start in 0..3 {
        assert!(kept(dir, "1.6.0"), "start {start}");
    }
    assert!(!kept(dir, "1.6.1"));
    assert_eq!(folder.mark(), None, "the next version starts as if nothing had happened");
    std::fs::write(dir.join(MARK), "cor").expect("a mark cut short");
    assert!(kept(dir, "1.6.1"));
    assert_eq!(folder.mark().as_deref(), Some("coroq 1.6.1\n"));
}

const PAGES: &str = "COROQ_TEST_POOL_PAGES";

const LOSES: &str = "COROQ_TEST_POOL_LOSES";

fn a_session() {
    coroq_base::logging::init_session().expect("a log");
    crate::host::install_warp();
    crate::host::host().expect("the software card");
    let pages = std::env::var(PAGES).expect("what the session finds");
    assert_eq!((super::super::on(), crate::memory::alias_pool::seats::on()), (pages != "none", pages == "all"));
    if std::env::var_os(LOSES).is_some() {
        assert!(crate::host::remove_device_for_test());
        crate::host::log_removal_context();
    }
    coroq_base::logging::shutdown();
    coroq_base::logging::flush();
}

#[test]
fn a_card_lost_with_its_pool_in_pages_has_blocks_until_the_next_version() {
    const NAME: &str = "a_card_lost_with_its_pool_in_pages_has_blocks_until_the_next_version";
    if is_the_child() {
        return a_session();
    }
    let folder = Folder::new("sessions");
    let play = |word: &str, set: &[(&str, &str)]| {
        let set = [&[("COROQ_LOG_DIR", folder.0.to_str().expect("a path"))], set].concat();
        of_cards(&that_are(|card| card.word == word), module_path!(), NAME, &set);
        std::fs::read_to_string(folder.0.join("engine.log")).expect("the session's log").contains(MARK)
    };
    let mark = Some(format!("coroq {VERSION}\n"));
    const AUTO: (&str, &str) = ("COROQ_ALIAS_TILES", "auto");
    assert!(!play("rtx4060", &[(PAGES, "none"), (LOSES, "1")]));
    assert_eq!(folder.mark(), None, "a card lost with its pool in blocks, as they are unless asked otherwise");
    assert!(!play("rtx4060", &[(PAGES, "all"), AUTO]));
    assert_eq!(folder.mark(), None, "a session that ends well");
    assert!(!play("rtx4060", &[(PAGES, "all"), AUTO, (LOSES, "1")]));
    assert_eq!(folder.mark(), mark);
    for start in 0..2 {
        assert!(play("rtx4060", &[(PAGES, "none"), AUTO]), "start {start}");
    }
    assert!(!play("rtx4060", &[(PAGES, "some"), ("COROQ_ALIAS_TILES", "1")]), "asked by hand");
    assert_eq!(folder.mark(), mark);
    std::fs::write(folder.0.join(MARK), "coroq 0.0.1\n").expect("an earlier version's mark");
    assert!(!play("rtx4060", &[(PAGES, "all"), AUTO]));
    assert_eq!(folder.mark(), None);
}
