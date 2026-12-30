// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{OnceLock, mpsc};
use std::time::Duration;

use super::super::{ListReport, line};
use super::*;
use crate::host::HostFailure;
use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
use crate::host::fence_state::tests::{a_list_open, sent_together, until};
use crate::submission::list;

const WORKS: usize = 10;

const LISTS: usize = 24;

fn program(work: usize, list: usize) -> String {
    format!("[compute {work:08x}{list:08x}]")
}

fn programs_of(work: usize) -> impl Iterator<Item = String> {
    (0..LISTS).map(move |list| program(work, list))
}

fn ten_long_works() -> Vec<FlightReport> {
    let list = |work: usize, index: usize| ListReport {
        index,
        order: index,
        pipelines: Some(BTreeSet::from([program(work, index)])),
        #[cfg(feature = "diagnostics")]
        notes: None,
    };
    let work = |work: usize| FlightReport {
        number: 11_549 + work as u64,
        queue: host_queues::GRAPHICS,
        fence: 13_236 + work as u64,
        total: LISTS,
        lists: (0..LISTS).map(|index| list(work, index)).collect(),
    };
    (0..WORKS).map(work).collect()
}

fn names_the_oldest_alone(told: &str) {
    assert!(programs_of(0).all(|program| told.contains(&program)), "{told}");
    assert!(programs_of(1).all(|program| !told.contains(&program)), "{told}");
}

#[test]
fn the_oldest_work_is_told_whole_and_those_after_it_are_counted() {
    let works = ten_long_works();
    let mut known = Known::default();
    known.keep(Seen::AtLoss, 0, &works);
    known.keep(Seen::Standing, 0, &works[3..]);
    known.keep(Seen::Landing, 0, &works[4..]);
    known.keep(Seen::AtLoss, 0, &[]);
    let told = known.told(0, false);
    names_the_oldest_alone(&told);
    let oldest = "\nthe oldest work in flight at the loss: submission 11549 (graphics queue, fence 13236), 24 lists, 9 works after it";
    assert!(told.starts_with(oldest), "{told}");
    assert!(told.contains("\n  after it, submission 11558 (graphics queue, fence 13245): 24 lists, 24 programs"), "{told}");
    assert!(told.ends_with("not known without breadcrumbs (COROQ_D3D12_DRED=1 turns them on)"), "{told}");
    let place = Some("submission=11549 list=3".to_owned());
    known.left = Some(Left { index: Some(3), place, text: "a list stopped".to_owned() });
    let first = "\nthe first list the card had not finished: submission=11549 list=3, a list stopped";
    assert!(known.told(0, true).ends_with(first));
}

#[test]
fn a_work_sent_after_the_loss_was_read_does_not_take_the_place_of_the_oldest() {
    let works = ten_long_works();
    let mut known = Known::default();
    known.keep(Seen::Standing, 0, &works[2..]);
    known.keep(Seen::Standing, 0, &works[1..]);
    known.keep(Seen::AtLoss, 0, &works[..9]);
    known.keep(Seen::AtLoss, 0, &works[9..]);
    let told = known.told(0, false);
    names_the_oldest_alone(&told);
    assert!(told.starts_with("\nthe oldest work in flight at the loss: submission 11549 "), "{told}");
}

#[test]
fn only_the_work_each_queue_of_the_card_was_at_may_have_stopped_it() {
    let at = |works: &[FlightReport], programs: &[String]| {
        may_run_one_of(works, &programs.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let mut works = ten_long_works();
    let [oldest, next, last] = [program(0, 7), program(1, 7), program(WORKS - 1, 7)];
    assert!(at(&works, &[last.clone(), oldest.clone()]));
    assert!(!at(&works, &[next.clone(), last.clone()]) && !at(&[], &[oldest.clone()]));

    works[1].queue = host_queues::COMPUTE;
    assert!(at(&works, &[next.clone()]), "the other queue runs at the same time");
    assert!(!at(&works, &[program(2, 7), last.clone()]));

    works[2].lists[3].pipelines = None;
    assert!(!at(&works, &[last.clone()]), "a list nothing is known of, behind the oldest");
    works[0].lists[3].pipelines = None;
    assert!(at(&works, &[last.clone()]), "a list nothing is known of, in the oldest");
    works[0].lists.remove(3);
    assert!(at(&works, &[last.clone()]), "a list that could not be read at all");

    let mut works = ten_long_works();
    works.insert(0, FlightReport { number: 11_548, queue: host_queues::GRAPHICS, fence: 13_235, total: 0, lists: Vec::new() });
    assert!(at(&works, &[last]), "a work without its lists, as those of the image in the middle");
}

#[test]
fn works_that_cannot_be_read_are_said_so_with_what_was_seen_before() {
    let mut known = Known { held: true, ..Known::default() };
    let why = "\nthe works in flight at the loss were not read: another thread held them for more than 250 ms";
    assert!(known.told(0, false).starts_with(&format!("{why}; none was noted before\n")));
    known.keep(Seen::Standing, 2_000, &ten_long_works());
    let told = known.told(10_973_000, false);
    let before = "the oldest 10971 ms before, when the card was found standing: submission 11549 ";
    assert!(told.starts_with(&format!("{why}\n{before}")), "{told}");
    names_the_oldest_alone(&told);

    known.held = false;
    let why = "\nthe works in flight at the loss were not read: another thread was at the report\n";
    assert!(known.told(0, false).starts_with(why));
    known.keep(Seen::AtLoss, 0, &[]);
    assert!(known.told(0, false).starts_with("\nno work was in flight at the loss\n"), "the ones it stood at have ended");
    known.keep(Seen::Landing, 0, &ten_long_works());
    let landing = "\nthe oldest work being landed at the loss, which the card may have ended: submission 11549 ";
    assert!(known.told(0, false).starts_with(landing));
}

const HOLDS: &str = "COROQ_TEST_HOLDS_THE_WORKS";

static CONTEXT: OnceLock<String> = OnceLock::new();

fn the_run_ends(failure: &HostFailure) -> ! {
    let _ = CONTEXT.set(failure.context.to_owned());
    loop {
        std::thread::park();
    }
}

fn another_thread_holds_the_works() {
    let (taken, holds) = mpsc::channel();
    std::thread::spawn(move || {
        let _line = line();
        taken.send(()).expect("told");
        std::thread::sleep(Duration::from_secs(20));
    });
    holds.recv().expect("another thread has the works");
}

fn a_card_lost_with_ten_long_works() {
    const BYTES: u64 = 64 << 20;
    coroq_base::logging::init_session().expect("a log");
    crate::host::install_warp();
    crate::host::on_failure(the_run_ends);
    let host = crate::host::host().expect("the software card");
    let pool = crate::memory::host_pools::Pool::Diagnostics;
    let [from, to] = std::array::from_fn(|_| host.uav_buffer(pool, BYTES).expect("a buffer"));
    for work in 0..WORKS {
        let opened: Vec<_> = (0..LISTS).map(|_| a_list_open()).collect();
        for (n, &opened) in opened.iter().enumerate() {
            list::with_state(opened, |l, _| {
                l.used_pipeline(&program(work, n));
                let copies = if work + n == 0 { 400 } else { 0 };
                for _ in 0..copies {
                    l.list.copy_buffer(&to, 0, &from, 0, BYTES);
                }
            });
        }
        sent_together(host, &opened);
    }
    let holds = std::env::var_os(HOLDS).is_some();
    if holds {
        until("the card has the works", || crate::host::card_stands(5_000));
        another_thread_holds_the_works();
    }
    std::thread::spawn(|| {
        assert!(crate::host::remove_device_for_test());
        crate::host::fail(format_args!("a card lost with ten long works"));
    });
    until("the run ends", || CONTEXT.get().is_some());
    let context = CONTEXT.get().expect("the report");
    names_the_oldest_alone(context);
    if holds {
        assert!(context.contains("were not read: another thread held them for more than 250 ms\nthe oldest "), "{context}");
        return;
    }
    assert!(!context.contains("were not read"), "{context}");
    coroq_base::logging::flush();
    let mut last = Vec::new();
    assert!(coroq_base::logging::recent_lines(&mut |line| last.push(line.to_owned())));
    let left = |work| programs_of(work).filter(|program| last.iter().any(|line| line.contains(program))).count();
    assert_eq!([left(0), left(WORKS - 1)], [0, LISTS], "the last {} lines of the log", last.len());
}

#[test]
fn ten_long_works_leave_the_oldest_in_the_report_of_a_lost_card() {
    if is_the_child() {
        return a_card_lost_with_ten_long_works();
    }
    let folder = std::env::temp_dir().join(format!("coroq-oldest-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let logs = ("COROQ_LOG_DIR", folder.to_str().expect("a path"));
    for set in [&[logs][..], &[logs, (HOLDS, "1")]] {
        let name = "ten_long_works_leave_the_oldest_in_the_report_of_a_lost_card";
        of_cards(&that_are(|card| card.word == "rtx5080"), module_path!(), name, set);
    }
    let _ = std::fs::remove_dir_all(&folder);
}
