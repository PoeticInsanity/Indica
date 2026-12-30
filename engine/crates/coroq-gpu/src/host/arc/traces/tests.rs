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

fn start(dir: &Path, version: &str, left: Option<&str>) -> Option<(String, Traces)> {
    kept(dir, version, left, Turn::Game).map(|kept| (kept.why, kept.traces))
}

fn traced(why: &str, traces: Traces) -> Option<(String, Traces)> {
    Some((why.to_owned(), traces))
}

#[test]
fn a_lost_arc_is_traced_in_one_session_and_marked_until_the_next_version() {
    let folder = Folder::new("version");
    let dir = folder.0.as_path();
    assert_eq!(start(dir, VERSION, None), None);
    for vendor in [AMD, NVIDIA] {
        after_a_loss(dir, vendor);
        assert_eq!(folder.mark(), None, "{vendor:#06x}");
    }
    for loss in 0..2 {
        after_a_loss(dir, INTEL);
        assert_eq!(kept(dir, VERSION, None, Turn::Later).map(|kept| kept.traces), Some(Traces::Later), "loss {loss}, left for later");
        assert_eq!(start(dir, VERSION, None), traced(LOST, Traces::Now), "the session after loss {loss}");
        for n in 0..3 {
            assert_eq!(start(dir, VERSION, None), traced(LOST, Traces::Before), "start {n} after that one, loss {loss}");
        }
    }
    assert_eq!(start(dir, "99.0.0", None), None);
    assert_eq!(folder.mark(), None, "the next version starts as if nothing had happened");
    std::fs::write(dir.join(MARK), "").expect("a mark cut short");
    assert_eq!(start(dir, VERSION, None), traced(LOST, Traces::Now));
    assert_eq!(folder.mark(), Some(format!("coroq {VERSION}: {LOST}{SINCE}\n")));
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
        let traced = |traces| expected.map(|why| (why.to_owned(), traces));
        assert_eq!(start(&folder.0, "1.5.0", Some(left)), traced(Traces::Now), "end {n}");
        assert_eq!(start(&folder.0, "1.5.0", None), traced(Traces::Before), "the start after it, end {n}");
        assert_eq!(folder.mark(), expected.map(|why| format!("coroq 1.5.0: {why}{SINCE}\n")), "end {n}");
    }
}

const TRACED: &str = "COROQ_TEST_ARC_TRACED";

const LOSES: &str = "COROQ_TEST_ARC_LOSES";

const CLOSED: &str = "COROQ_TEST_ARC_CLOSED_FROM_OUTSIDE";

const PREPARES: &str = "COROQ_TEST_ARC_PREPARES";

fn a_session() {
    match std::env::var_os(PREPARES) {
        Some(_) => coroq_base::logging::init_prepare(false),
        None => coroq_base::logging::init_session(),
    }
    .expect("a log");
    crate::host::install_warp();
    crate::host::host().expect("the software card");
    let traced = std::env::var_os(TRACED).is_some();
    let on = [crate::host::dred_by_card(crate::host::vendor_profile::vendor()), crate::diag::gpu_markers::on()];
    assert_eq!(on, [traced; 2]);
    if std::env::var_os(LOSES).is_some() {
        assert!(crate::host::remove_device_for_test());
        crate::host::log_removal_context();
    } else if std::env::var_os(CLOSED).is_none() {
        unclean_end::clean_exit();
    }
    coroq_base::logging::shutdown();
    coroq_base::logging::flush();
}

#[test]
fn an_arc_lost_once_is_traced_in_the_session_after_it() {
    const NAME: &str = "an_arc_lost_once_is_traced_in_the_session_after_it";
    if is_the_child() {
        return a_session();
    }
    let folder = Folder::new("sessions");
    let play = |word: &str, set: &[(&str, &str)]| {
        let logs = folder.0.to_str().expect("a path");
        let set = [&[("COROQ_LOG_DIR", logs)], set].concat();
        of_cards(&that_are(|card| card.word == word), module_path!(), NAME, &set);
        let log = std::fs::read_to_string(folder.0.join("engine.log")).expect("the session's log");
        log.lines().filter(|line| line.contains("Arc: ")).map(str::to_owned).collect::<Vec<_>>().join("\n")
    };
    let mark = |since| Some(format!("coroq {VERSION}: {LOST}{since}\n"));
    assert_eq!(play("b580", &[(LOSES, "1")]), "", "before a loss");
    assert_eq!(folder.mark(), mark(""));
    let said = play("b580", &[("COROQ_ARC_DRED", "0")]);
    assert!(said.contains(LOST) && said.contains("left for later"), "left out by hand: {said}");
    assert_eq!(play("rtx5080", &[]), "", "another card");
    assert_eq!(folder.mark(), mark(""));
    let said = play("b580", &[(TRACED, "1")]);
    assert!(said.contains(LOST) && said.contains("In this session alone"), "{said}");
    assert_eq!(folder.mark(), mark(SINCE));
    for n in 0..2 {
        let said = play("b580", &[]);
        assert!(said.contains(LOST) && said.contains("the traces are off again"), "start {n}: {said}");
    }
    play("b580", &[(TRACED, "1"), ("COROQ_ARC_DRED", "1")]);
    assert_eq!(play("b580", &[(LOSES, "1")]).lines().count(), 1, "another loss");
    assert_eq!(folder.mark(), mark(""));
    play("b580", &[(TRACED, "1")]);
    std::fs::write(folder.0.join(MARK), format!("coroq 0.0.1: {LOST}\n")).expect("an earlier version's mark");
    let said = play("b580", &[]);
    assert!(said.contains("Indica 0.0.1"), "{said}");
    assert_eq!(folder.mark(), None);
}

#[test]
fn a_session_closed_from_outside_is_traced_after_and_no_more_once_one_ended_well() {
    const NAME: &str = "a_session_closed_from_outside_is_traced_after_and_no_more_once_one_ended_well";
    if is_the_child() {
        return a_session();
    }
    let folder = Folder::new("closed");
    let play = |set: &[(&str, &str)]| {
        let logs = folder.0.to_str().expect("a path");
        of_cards(&that_are(|card| card.word == "a750"), module_path!(), NAME, &[&[("COROQ_LOG_DIR", logs)], set].concat());
    };
    play(&[(CLOSED, "1")]);
    assert_eq!(folder.mark(), None);
    play(&[(TRACED, "1")]);
    assert_eq!(folder.mark(), Some(format!("coroq {VERSION}: {NO_REPORT}{SINCE}\n")));
    play(&[]);
    play(&[(CLOSED, "1")]);
    play(&[]);
    play(&[(TRACED, "1"), ("COROQ_ARC_DRED", "1")]);
}

#[test]
fn preparing_the_shaders_leaves_the_traced_session_to_the_next_game() {
    const NAME: &str = "preparing_the_shaders_leaves_the_traced_session_to_the_next_game";
    if is_the_child() {
        return a_session();
    }
    let folder = Folder::new("prepares");
    let play = |set: &[(&str, &str)]| {
        let logs = folder.0.to_str().expect("a path");
        of_cards(&that_are(|card| card.word == "a750"), module_path!(), NAME, &[&[("COROQ_LOG_DIR", logs)], set].concat());
        folder.mark()
    };
    let mark = |since| Some(format!("coroq {VERSION}: {LOST}{since}\n"));
    assert_eq!(play(&[(PREPARES, "1")]), None);
    for loses in [&[(LOSES, "1")][..], &[(LOSES, "1"), (PREPARES, "1")]] {
        assert_eq!(play(loses), mark(""), "{loses:?}");
        for n in 0..2 {
            assert_eq!(play(&[(PREPARES, "1"), (TRACED, "1")]), mark(""), "preparation {n} after {loses:?}");
        }
        assert_eq!(play(&[(TRACED, "1")]), mark(SINCE), "the game after them");
        assert_eq!(play(&[(PREPARES, "1")]), mark(SINCE), "a preparation after that game");
        assert_eq!(play(&[]), mark(SINCE), "the next game");
    }
}

#[test]
fn ends_without_a_report_are_traced_once_in_a_version() {
    const LEFT: &str = "unix time 1700000000, process 12, coroq 1.5.0\n";
    let folder = Folder::new("no-report");
    let dir = folder.0.as_path();
    assert_eq!(start(dir, "1.5.0", Some(LEFT)), traced(NO_REPORT, Traces::Now), "the first of them");
    for n in 0..3 {
        let next = [Some(LEFT), None].map(|left| start(dir, "1.5.0", left));
        assert_eq!(next, [(); 2].map(|_| traced(NO_REPORT, Traces::Before)), "the ones after it, {n}");
    }
    std::fs::write(dir.join("crash-20261227-200000.txt"), report("hang", &[]).expect("a text")).expect("a report");
    assert_eq!(start(dir, "1.5.0", Some(LEFT)), traced(FROZE, Traces::Now), "a freeze is traced all the same");
    assert_eq!(start(dir, "1.5.0", None), traced(FROZE, Traces::Before));
    assert_eq!(start(dir, "1.6.0", Some(LEFT)), None, "another version forgets");
    leave(dir, VERSION, NO_REPORT, false);
    assert_eq!(start(dir, VERSION, None), traced(NO_REPORT, Traces::Now), "a mark of an earlier build is used up once");
    assert_eq!(start(dir, VERSION, None), traced(NO_REPORT, Traces::Before));
    leave(dir, "1.5.0", NO_REPORT, false);
    let put_off = kept(dir, "1.5.0", Some(LEFT), Turn::Later).map(|kept| (kept.why, kept.traces));
    assert_eq!(put_off, traced(FROZE, Traces::Later), "a freeze counts while an end without a report waits");
    assert_eq!(start(dir, "1.5.0", None), traced(FROZE, Traces::Now));
}

#[test]
fn the_log_says_when_an_arc_is_traced_and_who_records_its_lists() {
    let say = |why: &str, traces, title| said(&Kept { why: why.to_owned(), traces }, title);
    let lists = "Until the next version of Indica, the title's own threads record its lists";
    for why in [LOST, STOPPED, FROZE] {
        assert!(say(why, Traces::Now, true).contains("In this session alone, each command is traced"), "{why}");
        assert!(say(why, Traces::Preparing, true).contains("it will be in the next game"), "{why}");
        assert!(say(why, Traces::Before, true).contains("the traces are off again"), "{why}");
        assert!([Traces::Now, Traces::Preparing, Traces::Later, Traces::Before].iter().all(|&t| say(why, t, true).contains(lists)), "{why}");
        assert!(!say(why, Traces::Before, false).contains("record its lists"), "{why}, by COROQ_DEFERRED_RECORD=1");
    }
    assert!(!say(NO_REPORT, Traces::Before, false).contains("record its lists"));
}

const TITLE: &str = "COROQ_TEST_ARC_TITLE_RECORDS";

fn a_session_with_a_list() {
    coroq_base::logging::init_session().expect("a log");
    crate::host::install_warp();
    crate::host::host().expect("the software card");
    let list = crate::submission::list::compute_tests::list_of(0);
    let ours = crate::submission::list::host_list(list).expect("a list of the host's").list.captures();
    assert_eq!(ours, std::env::var_os(TITLE).is_none(), "the engine's threads record it");
    assert_eq!(crate::diag::gpu_markers::on(), std::env::var_os(TRACED).is_some(), "it is traced");
    unclean_end::clean_exit();
}

#[test]
fn the_title_records_its_lists_itself_after_a_loss_traced_or_not() {
    const NAME: &str = "the_title_records_its_lists_itself_after_a_loss_traced_or_not";
    if is_the_child() {
        return a_session_with_a_list();
    }
    let folder = Folder::new("records");
    let play = |word: &str, set: &[(&str, &str)]| {
        let logs = folder.0.to_str().expect("a path");
        of_cards(&that_are(|card| card.word == word), module_path!(), NAME, &[&[("COROQ_LOG_DIR", logs)], set].concat());
    };
    play("b580", &[]);
    leave(&folder.0, VERSION, LOST, false);
    play("b580", &[(TITLE, "1"), (TRACED, "1")]);
    play("b580", &[(TITLE, "1")]);
    play("b580", &[(TITLE, "1"), ("COROQ_ARC_DRED", "0")]);
    play("b580", &[("COROQ_ARC_DRED", "0"), ("COROQ_DEFERRED_RECORD", "1")]);
    play("rtx5080", &[]);
    std::fs::write(folder.0.join(MARK), format!("coroq 0.0.1: {LOST}\n")).expect("an earlier version's mark");
    play("b580", &[]);
}
