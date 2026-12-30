// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;

use windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12Fence};

use super::*;
use crate::host::Slower;
use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
use crate::host::fence_state::tests::{a_list_open, sent, until};
use crate::presentation::middle_image;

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

    fn play(&self, name: &str, set: &[(&str, &str)]) -> Option<String> {
        let set = [&[("COROQ_LOG_DIR", self.0.to_str().expect("a path")), ("COROQ_ALIAS_SHARE", "0")], set].concat();
        of_cards(&that_are(|card| card.word == "rtx5080"), module_path!(), name, &set);
        self.mark().map(|mark| mark.lines().next().and_then(|line| line.rsplit_once(", ")).expect("a mark").1.to_owned())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const LOSS: &str = "unix time 1796851931, coroq 1.5.1";

const SESSIONS: u32 = 3;

const BY_ITSELF: (&str, &str) = (SWITCH, "3");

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
        assert_eq!(lost.ours(), Ours::ALL, "a mark that does not say it: anything may have done it");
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
        once(most(Some(asked)).expect("a number"));
    }
    for mark in ["unix time 1796851931, coroq 1.5.0\n", "", "unix time 1, coroq 2.0.0, lost after a while\n"] {
        std::fs::write(dir.join(MARK), mark).expect("a mark");
        once(SESSIONS);
    }
    assert_eq!([None, Some(""), Some("-1"), Some("many"), Some(" 5 ")].map(most), [None, None, None, None, Some(5)]);
}

#[test]
fn a_mark_says_what_of_ours_ran_when_the_card_was_lost() {
    let folder = Folder::new("ours");
    let dir = folder.0.as_path();
    let [flow, shaders] = [Ours { flow: true, shaders: false }, Ours { flow: false, shaders: true }];
    for (ours, words) in [(Ours::ALL, "flow shaders"), (flow, "flow"), (shaders, "shaders"), (Ours::NOTHING, "none")] {
        let mut marks = Marks::new();
        marks.stands(dir, ours);
        let mark = folder.mark().expect("a mark");
        assert!(mark.ends_with(&format!(" s, traced 0\nours: {words}\n")), "{mark:?}");
        assert_eq!(Lost::read(&mark).ours(), ours);
        let later = Lost { kept: Some(Kept { lost_after: Duration::from_secs(9), traced: 1 }), ..Lost::read(&mark) };
        later.write(dir);
        assert_eq!(Lost::read(&folder.mark().expect("a mark")), later);
        marks.goes_on(dir);
    }
    for damaged in ["", "ours:", "ours: everything", "theirs: flow", "flow"] {
        let read = Lost::read(&format!("{LOSS}, lost after 9 s, traced 0\n{damaged}\n"));
        assert_eq!((read.kept.map(|kept| kept.traced), read.ours()), (Some(0), Ours::ALL), "{damaged:?}");
    }
}

#[test]
fn what_may_have_done_it_rests_one_session_and_nothing_is_traced_unasked() {
    use crate::host::removal::{After, after};
    let of = |traced, ours| Lost { was: LOSS.to_owned(), stood: false, kept: Some(Kept { lost_after: Duration::ZERO, traced }), ours };
    let none = After { just_before: false, traced: false, rests: Ours::NOTHING };
    let flow = Ours { flow: true, shaders: false };
    assert_eq!([after(None, false), after(None, true)], [none; 2]);
    assert_eq!(after(Some(&of(0, Some(flow))), false), After { just_before: true, traced: false, rests: flow });
    assert_eq!(after(Some(&of(0, None)), false), After { just_before: true, traced: false, rests: Ours::ALL });
    for traced in 1..3 {
        assert_eq!(after(Some(&of(traced, None)), false), none, "what an earlier version had left for a third session");
        assert_eq!(after(Some(&of(traced, Some(flow))), true), After { just_before: false, traced: true, rests: Ours::ALL });
    }
}

#[test]
fn a_session_that_ends_a_trace_lasts_twenty_minutes_at_least() {
    let [soon, late] = [186, 1_530].map(Duration::from_secs);
    let ends = |asked, lost_after: Duration| lost_after.max(least(asked)).as_secs();
    for asked in [None, Some(""), Some("-1"), Some("many"), Some(" 20 ")] {
        assert_eq!([ends(asked, soon), ends(asked, late)], [1_200, 1_530], "{asked:?}");
    }
    assert_eq!([ends(Some("0"), soon), ends(Some("0"), late)], [186, 1_530], "as long as the one that lost the card");
    assert_eq!([ends(Some("60"), soon), ends(Some("60"), late)], [3_600; 2]);
    assert_eq!(least(Some("18446744073709551615")), Duration::from_secs(u64::MAX));
    let lost = Lost { was: LOSS.to_owned(), stood: false, kept: Some(Kept { lost_after: soon, traced: 1 }), ours: None };
    let why = lost.why();
    assert!(why.contains("after 3 min") && why.contains("none of 20 min or more has ended well"), "{why}");
}

const TRACED: &str = "COROQ_TEST_TRACED";

const RESTS: &str = "COROQ_TEST_FLOW_RESTS";

const RUNS: &str = "COROQ_TEST_THE_IMAGE_RUNS";

const PREPARES: &str = "COROQ_TEST_PREPARES_THE_SHADERS";

const LOSES: &str = "COROQ_TEST_LOSES_THE_CARD";

const STOPS: &str = "COROQ_TEST_STOPS_THE_CARD";

const HOLDS: &str = "COROQ_TEST_HOLDS_THE_CALLS";

const LOSES_AS_IT_STANDS: &str = "COROQ_TEST_LOSES_THE_CARD_AS_IT_STANDS";

const PROGRAM: &str = "a program that does not end";

const NOT_SHOWN: &str = "nothing shows that the card has the work: submission";

fn our_thread_is_late_with_the_calls() {
    let host = crate::host::host().expect("the software card");
    let dir = coroq_base::logging::log_dir().expect("a folder");
    crate::diag::stall::start();
    host.makes_each_call_late(4_000_000);
    sent(host, a_list_open());
    until("the wait is said", || {
        std::thread::sleep(Duration::from_millis(100));
        coroq_base::logging::flush();
        std::fs::read_to_string(dir.join("engine.log")).is_ok_and(|log| log.contains(NOT_SHOWN))
    });
    assert!(!dir.join(MARK).exists(), "a mark for a card that had nothing to do");
    host.makes_each_call_late(0);
}

fn the_card_stops_then_goes_on() {
    const BYTES: u64 = 1 << 16;
    let host = crate::host::host().expect("the software card");
    let mark = coroq_base::logging::log_dir().expect("a folder").join(MARK);
    crate::diag::stall::start();
    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    unsafe { host.graphics().0.Wait(&gate, 1) }.expect("a card that waits");
    let pool = crate::memory::host_pools::Pool::Diagnostics;
    let [from, to] = std::array::from_fn(|_| host.uav_buffer(pool, BYTES).expect("a buffer"));
    let opened = a_list_open();
    crate::submission::list::with_state(opened, |list, _| {
        list.used_pipeline(PROGRAM);
        list.list.copy_buffer(&to, 0, &from, 0, BYTES);
    });
    sent(host, opened);
    until("the card stands", || std::fs::read_to_string(&mark).is_ok_and(|left| left.ends_with('\n')));
    std::fs::copy(&mark, mark.with_extension(KEPT)).expect("the mark as it stood");
    unsafe { gate.Signal(1) }.expect("a card that goes on");
    until("the card goes on", || !mark.exists());
}

fn the_card_is_lost_as_it_stands() {
    leave_standing(coroq_base::logging::log_dir().expect("a folder"), Ours::NOTHING);
    assert!(crate::host::remove_device_for_test());
    crate::host::card_goes_on(6_000);
}

const KEPT: &str = "kept";

fn a_session() {
    if std::env::var_os(PREPARES).is_some() {
        coroq_base::logging::init_prepare(false).expect("a log");
    } else {
        coroq_base::logging::init_session().expect("a log");
    }
    crate::host::install_warp();
    crate::host::host().expect("the software card");
    let traced = std::env::var_os(TRACED).is_some();
    let rests = traced || std::env::var_os(RESTS).is_some();
    assert_eq!([crate::host::removal::dred_on(), crate::diag::gpu_markers::on()], [traced; 2]);
    assert_eq!(middle_image::kept_out(), rests.then_some(middle_image::Stopped::CardLost));
    assert_eq!(middle_image::comes_by_itself(), !rests, "the image in the middle, after a lost card");
    let told = if traced { Some(Slower::Traced) } else { rests.then_some(Slower::AfterALoss { flow: true, shaders: false }) };
    assert_eq!(crate::host::slower(), told, "what F9 says of the session");
    if std::env::var_os(RUNS).is_some() {
        middle_image::may_follow(true);
        middle_image::sends();
    }
    if std::env::var_os(LOSES).is_some() {
        assert!(crate::host::remove_device_for_test());
        crate::host::log_removal_context();
    }
    if std::env::var_os(STOPS).is_some() {
        the_card_stops_then_goes_on();
    }
    if std::env::var_os(HOLDS).is_some() {
        our_thread_is_late_with_the_calls();
    }
    if std::env::var_os(LOSES_AS_IT_STANDS).is_some() {
        the_card_is_lost_as_it_stands();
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
    let play = |set: &[(&str, &str)]| folder.play(NAME, &[&[BY_ITSELF], set].concat());
    assert_eq!(play(&[]), None, "before any loss");
    assert_eq!(play(&[(LOSES, "1")]).as_deref(), Some("traced 0"));
    folder.lost_after(0);
    for left in [Some("traced 1"), Some("traced 2"), None] {
        assert_eq!(play(&[(TRACED, "1")]).as_deref(), left, "as long as the one that lost the card, too short to tell");
    }
    folder.lost_after(0);
    let as_before = (LEAST_SWITCH, "0");
    assert_eq!(play(&[(TRACED, "1"), as_before]), None, "it lasted as long as the one that lost the card");

    folder.lost_after(3_600);
    for left in [Some("traced 1"), Some("traced 2"), None] {
        let left_by = play(&[(TRACED, "1"), as_before]);
        assert_eq!(left_by.as_deref(), left, "sessions shorter than the one that lost the card");
    }
    assert_eq!(play(&[]), None);

    folder.lost_after(3_600);
    assert_eq!(play(&[(TRACED, "1"), (LOSES, "1")]).as_deref(), Some("traced 0"), "lost again");
    assert_eq!(folder.play(NAME, &[(TRACED, "1"), (SWITCH, "0")]), None, "the next session only");
}

#[test]
fn a_lost_card_leaves_the_next_session_untraced_and_rests_only_what_ran() {
    const NAME: &str = "a_lost_card_leaves_the_next_session_untraced_and_rests_only_what_ran";
    if is_the_child() {
        return a_session();
    }
    let folder = Folder::new("once-only");
    let play = |set: &[(&str, &str)]| folder.play(NAME, set);
    let ours = || folder.mark().and_then(|mark| mark.lines().nth(1).map(str::to_owned));

    assert_eq!(play(&[(LOSES, "1")]).as_deref(), Some("traced 0"));
    assert_eq!(ours().as_deref(), Some("ours: none"), "neither Indica Flow nor a program of our own ran");
    assert_eq!(play(&[]), None, "nothing is traced, Indica Flow comes");

    assert_eq!(play(&[(LOSES, "1"), (RUNS, "1")]).as_deref(), Some("traced 0"));
    assert_eq!(ours().as_deref(), Some("ours: flow"));
    assert_eq!(play(&[(LATER_SWITCH, "0")]).as_deref(), Some("traced 0"), "a benchmark leaves it to the next game");
    assert_eq!(play(&[(PREPARES, "1")]).as_deref(), Some("traced 0"), "so does what prepares the shaders");
    assert_eq!(play(&[(RESTS, "1")]), None, "one session");
    assert_eq!(play(&[]), None, "as before the loss");

    assert_eq!(play(&[(LOSES, "1"), (RUNS, "1"), ("COROQ_MIDDLE_IMAGE_LOSSES", "0")]).as_deref(), Some("traced 0"));
    let asked = [(TRACED, "1"), ("COROQ_D3D12_DRED", "1"), ("COROQ_MIDDLE_IMAGE_LOSSES", "0")];
    assert_eq!(play(&asked), None, "the player asks for the diagnostics: that session alone");
    assert_eq!(play(&[("COROQ_MIDDLE_IMAGE_LOSSES", "0")]), None);
}

#[test]
fn a_card_that_stops_unsaid_names_its_programs_and_is_traced_like_a_lost_one() {
    const NAME: &str = "a_card_that_stops_unsaid_names_its_programs_and_is_traced_like_a_lost_one";
    if is_the_child() {
        return a_session();
    }
    let folder = Folder::new("stops");
    assert_eq!(folder.play(NAME, &[(STOPS, "1"), ("COROQ_CARD_STANDS_S", "1")]), None, "the card went on");
    let log = std::fs::read_to_string(folder.0.join("engine.log")).expect("a log");
    for said in ["the card stands: a work sent to it has not ended", PROGRAM, "the card goes on"] {
        assert!(log.contains(said), "{said}: {log}");
    }
    let mark = folder.0.join(MARK);
    std::fs::rename(mark.with_extension(KEPT), &mark).expect("the mark of a session that ended there");
    assert!(folder.mark().is_some_and(|mark| mark.contains(", standing after ")), "{:?}", folder.mark());
    assert!(folder.mark().is_some_and(|mark| mark.ends_with("\nours: none\n")), "a program of a test, Indica Flow did not run");
    assert_eq!(folder.play(NAME, &[]), None);
}

#[test]
fn a_card_lost_as_it_stands_does_not_go_on() {
    const NAME: &str = "a_card_lost_as_it_stands_does_not_go_on";
    if is_the_child() {
        return a_session();
    }
    let folder = Folder::new("lost-standing");
    assert_eq!(folder.play(NAME, &[(LOSES_AS_IT_STANDS, "1")]).as_deref(), Some("traced 0"));
    assert!(folder.mark().is_some_and(|mark| mark.contains(", standing after ")), "{:?}", folder.mark());
    let log = std::fs::read_to_string(folder.0.join("engine.log")).expect("a log");
    assert!(!log.contains("the card goes on"), "{log}");
    assert_eq!(folder.play(NAME, &[]), None);
}

const WORK: &str = "COROQ_TEST_WORK_AT_THE_LOSS";

const HELD: &str = "COROQ_TEST_WORKS_HELD_AT_THE_LOSS";

static ENDED: OnceLock<()> = OnceLock::new();

fn the_run_ends(_: &crate::host::HostFailure) -> ! {
    let _ = ENDED.set(());
    loop {
        std::thread::park();
    }
}

fn a_card_lost_at_its_works() {
    coroq_base::logging::init_session().expect("a log");
    crate::host::install_warp();
    crate::host::on_failure(the_run_ends);
    let host = crate::host::host().expect("the software card");
    let by_hand = crate::pipeline::host::HostPipeline::by_hand_here();
    let program = by_hand.first().expect("a program of our own");
    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    unsafe { host.graphics().0.Wait(&gate, 1) }.expect("a card that waits");
    for work in std::env::var(WORK).expect("the works, in order").split(' ') {
        let opened = a_list_open();
        let ran = if work == SHADERS { format!("[compute {program}]") } else { PROGRAM.to_owned() };
        crate::submission::list::with_state(opened, |list, _| list.used_pipeline(&ran));
        sent(host, opened);
    }
    until("the card has the work", || crate::host::card_stands(5_000));
    if std::env::var_os(HELD).is_some() {
        crate::host::removal::seen_at_loss(&crate::host::flights::line_snapshot(0).expect("the works"));
        let (taken, holds) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _line = crate::host::flights::line();
            taken.send(()).expect("told");
            std::thread::sleep(Duration::from_secs(20));
        });
        holds.recv().expect("another thread has the works");
    }
    std::thread::spawn(|| {
        assert!(crate::host::remove_device_for_test());
        crate::host::fail(format_args!("a card lost at a work"));
    });
    until("the run ends", || ENDED.get().is_some());
}

#[test]
fn the_report_of_a_loss_says_whether_a_program_of_ours_was_at_work() {
    const NAME: &str = "the_report_of_a_loss_says_whether_a_program_of_ours_was_at_work";
    if is_the_child() {
        return a_card_lost_at_its_works();
    }
    for (work, said) in [(SHADERS, "ours: shaders"), (NONE, "ours: none")] {
        let folder = Folder::new("at-work");
        assert_eq!(folder.play(NAME, &[(WORK, work), ("COROQ_BY_HAND", "1")]).as_deref(), Some("traced 0"));
        let mark = folder.mark().expect("a mark");
        assert!(mark.contains(", lost after "), "{mark}");
        assert_eq!(mark.lines().nth(1), Some(said), "{mark}");
    }
}

#[test]
fn our_programs_rest_only_if_the_oldest_of_the_works_in_flight_ran_one() {
    const NAME: &str = "our_programs_rest_only_if_the_oldest_of_the_works_in_flight_ran_one";
    if is_the_child() {
        return a_card_lost_at_its_works();
    }
    let lost_at = |works: &str| {
        let folder = Folder::new("oldest");
        assert_eq!(folder.play(NAME, &[(WORK, works), ("COROQ_BY_HAND", "1")]).as_deref(), Some("traced 0"));
        folder.mark().and_then(|mark| mark.lines().nth(1).map(str::to_owned)).expect("what ran")
    };
    let plays = [
        ("shaders none none none none", "ours: shaders"),
        ("none shaders none none none", "ours: none"),
        ("none none none none shaders", "ours: none"),
        ("shaders shaders none none shaders", "ours: shaders"),
    ];
    assert_eq!(plays.map(|(works, _)| lost_at(works)), plays.map(|(_, said)| said.to_owned()));
}

#[test]
fn works_nobody_could_read_at_the_loss_rest_our_programs() {
    const NAME: &str = "works_nobody_could_read_at_the_loss_rest_our_programs";
    if is_the_child() {
        return a_card_lost_at_its_works();
    }
    let folder = Folder::new("unread");
    assert_eq!(folder.play(NAME, &[(WORK, "none none"), (HELD, "1"), ("COROQ_BY_HAND", "1")]).as_deref(), Some("traced 0"));
    assert!(folder.mark().is_some_and(|mark| mark.ends_with("\nours: shaders\n")), "{:?}", folder.mark());
}

#[test]
fn a_second_loss_in_a_row_rests_everything_for_a_session() {
    const NAME: &str = "a_second_loss_in_a_row_rests_everything_for_a_session";
    if is_the_child() {
        return a_session();
    }
    let folder = Folder::new("in-a-row");
    let ours = || folder.mark().and_then(|mark| mark.lines().nth(1).map(str::to_owned));
    let lost = |set: &[(&str, &str)], said: &str| {
        assert_eq!(folder.play(NAME, &[&[(LOSES, "1")], set].concat()).as_deref(), Some("traced 0"));
        assert_eq!(ours().as_deref(), Some(said));
    };
    lost(&[], "ours: none");
    lost(&[], "ours: flow shaders");
    lost(&[(RESTS, "1")], "ours: flow shaders");
    assert_eq!(folder.play(NAME, &[(RESTS, "1")]), None, "one session, which ended well");
    lost(&[], "ours: none");
}

#[test]
fn a_wait_for_a_work_the_card_was_not_given_yet_leaves_no_mark() {
    const NAME: &str = "a_wait_for_a_work_the_card_was_not_given_yet_leaves_no_mark";
    if is_the_child() {
        return a_session();
    }
    let folder = Folder::new("held");
    assert_eq!(folder.play(NAME, &[(HOLDS, "1"), ("COROQ_CARD_STANDS_S", "1")]), None);
    let log = std::fs::read_to_string(folder.0.join("engine.log")).expect("a log");
    assert!(log.contains(NOT_SHOWN) && log.contains("coroq-card-calls") && !log.contains("the card stands"), "{log}");
}

#[test]
fn whatever_comes_first_the_mark_left_is_the_right_one() {
    let folder = Folder::new("orders");
    let dir = folder.0.as_path();
    let says = |words: &str| folder.mark().is_some_and(|mark| mark.contains(words));

    let mut marks = Marks::new();
    marks.lost(dir);
    marks.stands(dir, Ours::ALL);
    assert!(says(", lost after "), "lost while it was looked at");
    marks.goes_on(dir);
    marks.ended_well(dir);
    assert!(says(", lost after "), "a card that is lost does not go on");

    let mut marks = Marks::new();
    marks.stands(dir, Ours::ALL);
    marks.lost(dir);
    marks.goes_on(dir);
    assert!(says(", lost after "), "it stood, then it was lost");

    folder.lost_after(1_530);
    let before = folder.mark();
    let mut marks = Marks::new();
    marks.stands(dir, Ours::ALL);
    marks.ended_well(dir);
    assert!(says(", standing after "), "closed while the card stands");
    marks.goes_on(dir);
    assert_eq!(folder.mark(), before);
    marks.ended_well(dir);
    assert_eq!(folder.mark(), None);
}

#[test]
fn a_card_that_goes_on_leaves_the_mark_there_was() {
    let folder = Folder::new("goes-on");
    let dir = folder.0.as_path();
    let mut marks = Marks::new();
    marks.stands(dir, Ours::ALL);
    let stood = Lost::read(&folder.mark().expect("a mark"));
    assert!(stood.just_before() && stood.why().contains("ended with the card stopped"), "{}", stood.why());
    let later = Lost { kept: Some(Kept { lost_after: Duration::from_secs(1_530), traced: 1 }), ..stood };
    later.write(dir);
    assert_eq!(Lost::read(&folder.mark().expect("a mark")), later);
    assert!(later.why().starts_with("a session saw the card stop after 25 min"), "{}", later.why());
    marks.goes_on(dir);
    assert_eq!(folder.mark(), None);

    folder.lost_after(1_530);
    let before = folder.mark();
    marks.stands(dir, Ours::ALL);
    marks.stands(dir, Ours::ALL);
    assert!(folder.mark().is_some_and(|mark| mark.contains(", standing after ")), "{:?}", folder.mark());
    marks.goes_on(dir);
    assert_eq!(folder.mark(), before);
    marks.goes_on(dir);
    assert_eq!(folder.mark(), before);
}
