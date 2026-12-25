// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;

use super::*;
use crate::host::card_as::tests::{is_the_child, of_cards, that_are};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("coroq-traced-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        Folder(folder)
    }

    fn mark(&self) -> Option<String> {
        std::fs::read_to_string(self.0.join(MARK)).ok()
    }

    fn lost_after(&self, seconds: u64) {
        std::fs::write(self.0.join(MARK), format!("{LOSS}, lost after {seconds} s, traced 0\n")).expect("a mark");
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const LOSS: &str = "unix time 1796851931, coroq 1.5.1";

#[test]
fn a_loss_is_traced_for_in_three_sessions_at_most() {
    let folder = Folder::new("most");
    let dir = folder.0.as_path();
    assert_eq!(taken(dir, SESSIONS), None);
    folder.lost_after(1_530);
    for traced in 0..3 {
        let lost = taken(dir, SESSIONS).expect("a session traced");
        assert_eq!(lost.kept, Some(Kept { lost_after: Duration::from_secs(1_530), traced }));
        assert_eq!(lost.just_before(), traced == 0);
        assert!(lost.why().contains(LOSS) && lost.why().contains("25 min") == (traced > 0), "{}", lost.why());
        let left = (traced < 2).then(|| format!("{LOSS}, lost after 1530 s, traced {}\n", traced + 1));
        assert_eq!(folder.mark(), left);
    }
    assert_eq!(taken(dir, SESSIONS), None);
}

#[test]
fn a_loss_is_traced_for_once_where_it_is_asked_so_or_said_by_an_earlier_version() {
    let folder = Folder::new("once");
    let dir = folder.0.as_path();
    let once = |most| {
        assert!(taken(dir, most).expect("the session after the loss").just_before());
        assert_eq!(folder.mark(), None);
    };
    for asked in ["0", "1"] {
        folder.lost_after(1_530);
        once(most(Some(asked)));
    }
    for mark in ["unix time 1796851931, coroq 1.5.0\n", "", "unix time 1, coroq 2.0.0, lost after a while\n"] {
        std::fs::write(dir.join(MARK), mark).expect("a mark");
        once(SESSIONS);
    }
    assert_eq!([None, Some(""), Some("-1"), Some("many"), Some(" 5 ")].map(most), [3, 3, 3, 3, 5]);
}

const TRACED: &str = "COROQ_TEST_TRACED";

const LOSES: &str = "COROQ_TEST_LOSES_THE_CARD";

fn a_session() {
    coroq_base::logging::init_session().expect("a log");
    crate::host::install_warp();
    crate::host::host().expect("the software card");
    let traced = std::env::var_os(TRACED).is_some();
    assert_eq!([crate::host::removal::dred_on(), crate::diag::gpu_markers::on()], [traced; 2]);
    if std::env::var_os(LOSES).is_some() {
        assert!(crate::host::remove_device_for_test());
        crate::host::log_removal_context();
    }
    crate::diag::unclean_end::clean_exit();
    coroq_base::logging::shutdown();
    coroq_base::logging::flush();
}

#[test]
fn a_card_lost_late_is_traced_until_a_session_lasts_as_long() {
    const NAME: &str = "a_card_lost_late_is_traced_until_a_session_lasts_as_long";
    if is_the_child() {
        return a_session();
    }
    let folder = Folder::new("sessions");
    let play = |set: &[(&str, &str)]| {
        let set = [&[("COROQ_LOG_DIR", folder.0.to_str().expect("a path"))], set].concat();
        of_cards(&that_are(|card| card.word == "rtx5080"), module_path!(), NAME, &set);
        folder.mark().map(|mark| mark.trim().rsplit_once(", ").expect("a mark").1.to_owned())
    };
    assert_eq!(play(&[]), None, "before any loss");
    assert_eq!(play(&[(LOSES, "1")]).as_deref(), Some("traced 0"));
    folder.lost_after(0);
    assert_eq!(play(&[(TRACED, "1")]), None, "it lasted as long as the one that lost the card");

    folder.lost_after(3_600);
    for left in [Some("traced 1"), Some("traced 2"), None] {
        assert_eq!(play(&[(TRACED, "1")]).as_deref(), left, "sessions shorter than the one that lost the card");
    }
    assert_eq!(play(&[]), None);

    folder.lost_after(3_600);
    assert_eq!(play(&[(TRACED, "1"), (LOSES, "1")]).as_deref(), Some("traced 0"), "lost again");
    assert_eq!(play(&[(TRACED, "1"), (SWITCH, "0")]), None, "the next session only");
}
