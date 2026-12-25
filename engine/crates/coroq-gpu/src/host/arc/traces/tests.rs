// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
use crate::host::vendor_profile::{AMD, NVIDIA};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("coroq-arc-traces-{name}-{}", std::process::id()));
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
fn the_mark_of_a_lost_arc_lasts_until_the_next_version() {
    let folder = Folder::new("version");
    let dir = folder.0.as_path();
    assert_eq!(kept(dir, VERSION, None), None);
    for vendor in [AMD, NVIDIA] {
        after_a_loss(dir, vendor);
        assert_eq!(folder.mark(), None, "{vendor:#06x}");
    }
    after_a_loss(dir, INTEL);
    for start in 0..3 {
        assert_eq!(kept(dir, VERSION, None).as_deref(), Some(LOST), "start {start}");
    }
    assert_eq!(kept(dir, "99.0.0", None), None);
    assert_eq!(folder.mark(), None, "the next version starts as if nothing had happened");
    std::fs::write(dir.join(MARK), "").expect("a mark cut short");
    assert_eq!(kept(dir, VERSION, None).as_deref(), Some(LOST));
    assert_eq!(folder.mark(), Some(format!("coroq {VERSION}: {LOST}\n")));
}

fn report(cause: &str, places: &[&str]) -> Option<String> {
    let mut text = format!("cause: {cause}\ncode: 0xC0000005\nengine: coroq 1.5.0\nsummary: words.\n\nbacktrace:\n");
    for (at, place) in places.iter().enumerate() {
        text.push_str(&format!("  #{at:<2} {place}\n"));
    }
    text.push_str("\nlast log lines:\n  #0  igd12umd64.dll+0x1\n");
    Some(text)
}

#[test]
fn an_end_counts_when_the_driver_may_be_its_cause() {
    const DRIVER: &str = "igd12umd64.dll+0x12aa3fb";
    const OURS: &str = "coroq-engine.exe+0x80958b";
    const LEFT: &str = "unix time 1700000000, process 12, coroq 1.5.0\n";
    const LATER: &str = "unix time 99999999999, process 12, coroq 1.5.0\n";
    let ends = [
        (LEFT, None, Some(NO_REPORT)),
        (LEFT, report("device-removed", &[OURS]), Some(LOST)),
        (LEFT, report("hang", &[]), Some(FROZE)),
        (LEFT, report("crash", &[DRIVER, "D3D12Core.dll+0x10", OURS]), Some(STOPPED)),
        (LEFT, report("crash", &["ntdll.dll+0x1", "igc64.dll+0x2", OURS]), Some(STOPPED)),
        (LEFT, report("crash", &["D3D12Core.dll+0x1", OURS, DRIVER]), None),
        (LEFT, report("crash", &[OURS, DRIVER]), None),
        (LEFT, report("crash", &[]), None),
        (LEFT, report("out-of-memory", &[DRIVER]), None),
        (LEFT, report("other", &[]), None),
        (LATER, report("crash", &[OURS]), Some(NO_REPORT)),
        ("unix time 1700000000, process 12, coroq 1.4.2\n", None, None),
        ("", None, None),
    ];
    for (n, (left, report, expected)) in ends.into_iter().enumerate() {
        let folder = Folder::new(&format!("end-{n}"));
        if let Some(text) = report {
            std::fs::write(folder.0.join("crash-20261224-031500.txt"), text).expect("a report");
        }
        assert_eq!(kept(&folder.0, "1.5.0", Some(left)).as_deref(), expected, "end {n}");
        assert_eq!(kept(&folder.0, "1.5.0", None).as_deref(), expected, "the start after it, end {n}");
        assert_eq!(folder.mark().is_some(), expected.is_some(), "end {n}");
    }
}

const TRACED: &str = "COROQ_TEST_ARC_TRACED";

const LOSES: &str = "COROQ_TEST_ARC_LOSES";

fn a_session() {
    coroq_base::logging::init_session().expect("a log");
    crate::host::install_warp();
    crate::host::host().expect("the software card");
    let traced = std::env::var_os(TRACED).is_some();
    let on = [crate::host::dred_by_card(crate::host::vendor_profile::vendor()), crate::diag::gpu_markers::on()];
    assert_eq!(on, [traced; 2]);
    if std::env::var_os(LOSES).is_some() {
        assert!(crate::host::remove_device_for_test());
        crate::host::log_removal_context();
    } else {
        unclean_end::clean_exit();
    }
    coroq_base::logging::shutdown();
    coroq_base::logging::flush();
}

#[test]
fn an_arc_lost_once_is_traced_again_until_the_next_version() {
    const NAME: &str = "an_arc_lost_once_is_traced_again_until_the_next_version";
    if is_the_child() {
        return a_session();
    }
    let folder = Folder::new("sessions");
    let play = |word: &str, set: &[(&str, &str)]| {
        let logs = folder.0.to_str().expect("a path");
        let set = [&[("COROQ_LOG_DIR", logs), ("COROQ_DRED_SESSIONS", "0")], set].concat();
        of_cards(&that_are(|card| card.word == word), module_path!(), NAME, &set);
        let log = std::fs::read_to_string(folder.0.join("engine.log")).expect("the session's log");
        log.lines().filter(|line| line.contains("Arc: ")).map(str::to_owned).collect::<Vec<_>>().join("\n")
    };
    let mark = Some(format!("coroq {VERSION}: {LOST}\n"));
    assert_eq!(play("b580", &[(LOSES, "1")]), "", "before a loss");
    assert_eq!(folder.mark(), mark);
    for start in 0..2 {
        let said = play("b580", &[(TRACED, "1")]);
        assert!(said.contains(LOST) && said.contains(MARK), "start {start}: {said}");
    }
    assert_eq!(play("b580", &[("COROQ_ARC_DRED", "0")]), "", "left out by hand");
    assert_eq!(play("rtx5080", &[]), "", "another card");
    assert_eq!(folder.mark(), mark);
    std::fs::write(folder.0.join(MARK), format!("coroq 0.0.1: {LOST}\n")).expect("an earlier version's mark");
    let said = play("b580", &[]);
    assert!(said.contains("Indica 0.0.1"), "{said}");
    assert_eq!(folder.mark(), None);
}
