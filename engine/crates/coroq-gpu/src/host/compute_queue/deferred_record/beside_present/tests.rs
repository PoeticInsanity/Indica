// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::SeqCst;

const LONG: Duration = Duration::from_secs(20);
const DRIVERS_LIMIT: u64 = 16;
const WROTE: &str = "a bind wrote into a freed record";
const READ: &str = "a later Present read a freed record";

fn until(what: &str, there: impl Fn() -> bool) {
    let from = Instant::now();
    while !there() {
        assert!(from.elapsed() < LONG, "{what}: never came");
        std::thread::yield_now();
    }
}

fn state(hold: &Hold) -> (u64, u64) {
    let now = hold.state.load(SeqCst);
    (now & PRESENTS_IN, (now & BINDS_IN) / BIND)
}

#[test]
fn only_an_nvidia_card_is_asked_and_by_three_words() {
    for (value, way) in [
        (None, Way::Nothing),
        (Some(""), Way::Nothing),
        (Some("0"), Way::Nothing),
        (Some("on"), Way::Nothing),
        (Some("1"), Way::Keeps),
        (Some(" 1\r"), Way::Keeps),
        (Some("wide"), Way::Wide),
        (Some("count"), Way::Counts),
    ] {
        assert_eq!(parse(value, true), way, "{value:?}");
        assert_eq!(parse(value, false), Way::Nothing, "{value:?} on another card");
    }
}

#[test]
fn a_bind_is_dated_from_the_last_one_or_from_the_making() {
    static HERE: Stamps = Stamps::new();
    let key = 0x1f3_4567_89a0;
    let slot = |key: usize| std::ptr::from_ref(HERE.of(key).0);
    assert_eq!(HERE.age(key, 0, 0), Age::Unknown, "a pipeline nobody marked");
    HERE.mark(key, 0, true);
    assert_eq!(HERE.age(key, 7, 0), Age::AtLeast(7), "made 7 presents ago");
    HERE.mark(key, 7, false);
    assert_eq!([7, 9, 1_007].map(|presented| HERE.age(key, presented, 0)), [Age::Of(0), Age::Of(2), Age::Of(1_000)]);
    assert_eq!(HERE.age(key, 6, 0), Age::Of(0), "a thread that read the count before another one's mark");
    assert_eq!(HERE.age(key, 9, 8), Age::Unknown, "bound before presents that were not counted");
    assert_eq!(HERE.age(key, 9, 7), Age::Of(2));

    let other = (1..).map(|n| key + n * 0x10).find(|&other| slot(other) == slot(key)).expect("a pipeline in the same slot");
    assert_eq!(HERE.age(other, 9, 0), Age::Unknown, "taken for the pipeline it shares a slot with");
    HERE.mark(other, 9, false);
    assert_eq!(HERE.age(key, 9, 0), Age::Unknown, "the one it took the slot from");
}

#[test]
fn only_a_bind_the_tidying_can_meet_takes_the_hold() {
    for edge in [OLD, OLD_AT_MOST] {
        for (age, held, wide) in [
            (Age::Unknown, true, true),
            (Age::AtLeast(0), true, true),
            (Age::AtLeast(GONE - 1), true, true),
            (Age::AtLeast(GONE), false, true),
            (Age::Of(0), false, false),
            (Age::Of(edge - 1), false, false),
            (Age::Of(edge), true, true),
            (Age::Of(GONE - 1), true, true),
            (Age::Of(GONE), false, true),
            (Age::Of(1_000_000), false, true),
        ] {
            assert_eq!([GONE, NEVER_GONE].map(|gone| age.in_reach(edge, gone)), [held, wide], "{age:?} from {edge}");
        }
    }
}

#[test]
fn the_edge_follows_the_presents_of_one_image_of_the_title() {
    for (each, edge) in [(1, 10), (2, 10), (6, 10), (8, 10), (9, 11), (10, 12), (12, 14), (16, 14), (100, 14)] {
        let mut pace = (u32::MAX - 3, 50);
        let frames = FRAMES_A_PACE;
        let before = pace;
        assert_eq!(edge_for(&mut pace, before.0.wrapping_add(frames - 1), 5_000), None);
        assert_eq!(pace, before);
        let (frame, presented) = (before.0.wrapping_add(frames), 50 + each * u64::from(frames));
        assert_eq!(edge_for(&mut pace, frame, presented), Some(edge), "{each} presents an image");
        assert_eq!(pace, (frame, presented));
    }
}

struct Driver {
    presented: AtomicU64,
    used: AtomicU64,
    linked: AtomicBool,
    record: Mutex<Record>,
    wrong: Mutex<Vec<&'static str>>,
}

struct Record {
    job: bool,
    freed: bool,
}

impl Driver {
    fn with_a_job_used(presents_ago: u64) -> Driver {
        Driver {
            presented: AtomicU64::new(100 + presents_ago),
            used: AtomicU64::new(100),
            linked: AtomicBool::new(true),
            record: Mutex::new(Record { job: true, freed: false }),
            wrong: Mutex::new(Vec::new()),
        }
    }

    fn bind_takes_the_job_out(&self) -> bool {
        let mut record = self.record.lock().unwrap();
        !record.freed && std::mem::take(&mut record.job)
    }

    fn bind_puts_it_back(&self) {
        self.used.store(self.presented.load(SeqCst), SeqCst);
        let mut record = self.record.lock().unwrap();
        if record.freed {
            self.wrong.lock().unwrap().push(WROTE);
        }
        record.job = true;
    }

    fn present_finds_it_old(&self) -> bool {
        let presented = self.presented.fetch_add(1, SeqCst);
        if !self.linked.load(SeqCst) || presented - self.used.load(SeqCst) <= DRIVERS_LIMIT {
            return false;
        }
        let freed = self.record.lock().unwrap().freed;
        if freed {
            self.wrong.lock().unwrap().push(READ);
        }
        !freed
    }

    fn present_frees_the_record(&self) {
        let mut record = self.record.lock().unwrap();
        if std::mem::take(&mut record.job) {
            self.linked.store(false, SeqCst);
        }
        record.freed = true;
    }

    fn wrong(&self) -> Vec<&'static str> {
        self.wrong.lock().unwrap().clone()
    }
}

fn a_present_comes_inside_a_bind(hold: Option<&Hold>) -> Vec<&'static str> {
    let driver = Driver::with_a_job_used(DRIVERS_LIMIT + 5);
    let (told, out, ended) = (Side::new(), AtomicBool::new(false), AtomicBool::new(false));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let _held = hold.map(|hold| hold.binds(LONG, &told));
            let took = driver.bind_takes_the_job_out();
            out.store(true, SeqCst);
            until("the present", || ended.load(SeqCst) || hold.is_some_and(|hold| state(hold).0 > 0));
            if took {
                driver.bind_puts_it_back();
            }
        });
        until("the bind", || out.load(SeqCst));
        let held = hold.map(|hold| hold.presents(LONG, &told));
        if driver.present_finds_it_old() {
            driver.present_frees_the_record();
        }
        drop(held);
        ended.store(true, SeqCst);
    });
    driver.wrong()
}

fn a_bind_comes_inside_a_present(hold: Option<&Hold>) -> Vec<&'static str> {
    let driver = Driver::with_a_job_used(DRIVERS_LIMIT + 5);
    let (told, aged, out, ended) = (Side::new(), AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            until("the present", || aged.load(SeqCst));
            let _held = hold.map(|hold| hold.binds(LONG, &told));
            let took = driver.bind_takes_the_job_out();
            out.store(true, SeqCst);
            until("the next present", || ended.load(SeqCst) || hold.is_some_and(|hold| state(hold).0 > 0));
            if took {
                driver.bind_puts_it_back();
            }
        });
        let held = hold.map(|hold| hold.presents(LONG, &told));
        let old = driver.present_finds_it_old();
        aged.store(true, SeqCst);
        if hold.is_some() {
            std::thread::sleep(Duration::from_millis(50));
            assert!(!out.load(SeqCst), "the bind came in beside the present");
        } else {
            until("the bind", || out.load(SeqCst));
        }
        if old {
            driver.present_frees_the_record();
        }
        drop(held);
        let held = hold.map(|hold| hold.presents(LONG, &told));
        if driver.present_finds_it_old() {
            driver.present_frees_the_record();
        }
        drop(held);
        ended.store(true, SeqCst);
    });
    driver.wrong()
}

#[test]
fn the_race_does_harm_in_both_orders_without_the_hold_and_in_none_with_it() {
    assert_eq!(a_present_comes_inside_a_bind(None), [WROTE]);
    assert_eq!(a_bind_comes_inside_a_present(None), [READ, WROTE]);
    let hold = Hold::new();
    for _ in 0..5 {
        assert!(a_present_comes_inside_a_bind(Some(&hold)).is_empty());
        assert!(a_bind_comes_inside_a_present(Some(&hold)).is_empty());
        assert_eq!(state(&hold), (0, 0));
    }
}

#[test]
fn the_one_present_that_drops_a_job_is_within_reach_with_room_on_both_sides() {
    let (driver, mut dropped) = (Driver::with_a_job_used(0), Vec::new());
    for presents in 0..5 * DRIVERS_LIMIT {
        if driver.present_finds_it_old() {
            driver.present_frees_the_record();
            dropped.push(presents);
        }
    }
    assert_eq!(dropped, [DRIVERS_LIMIT + 1], "a job stays, or is met twice");
    for presents in dropped[0] - 3..=dropped[0] + 3 {
        let bound = Age::Of(presents);
        assert!([OLD, OLD_AT_MOST].iter().all(|&edge| bound.in_reach(edge, GONE)), "{presents} presents after its last bind");
    }
    for presents in 0..=dropped[0] + 3 {
        assert!(Age::AtLeast(presents).in_reach(OLD, GONE), "made, or bound for long, {presents} presents ago");
    }
    assert!(driver.wrong().is_empty());
}

#[test]
fn present_goes_on_beside_a_bind_that_lasts_and_never_waits_for_it_again() {
    let (hold, binds, presents) = (Hold::new(), Side::new(), Side::new());
    let bound = Duration::from_millis(5);
    let lasting = hold.binds(LONG, &binds).expect("nothing presents");
    let from = Instant::now();
    drop(hold.presents(bound, &presents));
    let took = from.elapsed();
    assert!(took >= bound && took < LONG / 4, "{took:?}");
    drop(hold.presents(LONG, &presents));
    let told = presents.take();
    assert_eq!((told.asked, told.waits, told.beside), (2, 1, 1));
    assert!(told.longest >= nanos(bound) && told.waited == told.longest, "{told:?}");

    let next = hold.binds(LONG, &binds).expect("nothing presents");
    drop(lasting);
    assert_eq!(state(&hold), (0, 1), "the bind left behind let the next one's hold go");
    drop(next);
    assert_eq!(state(&hold), (0, 0));
}

#[test]
fn a_present_that_lasts_holds_all_the_binds_of_a_thread_for_one_bound() {
    let (hold, binds, presents) = (Hold::new(), Side::new(), Side::new());
    let bound = Duration::from_millis(50);
    let lasting = hold.presents(LONG, &presents);
    let from = Instant::now();
    for _ in 0..400 {
        assert!(hold.binds(bound, &binds).is_none());
    }
    let took = from.elapsed();
    assert!(took < LONG / 4, "each bind waited anew: {took:?}");
    let told = binds.take();
    assert_eq!((told.asked, told.beside), (400, 400));
    assert!(told.waits <= 1, "{told:?}");
    drop(lasting);
    drop(hold.binds(bound, &binds).expect("the present has ended"));
    assert_eq!(state(&hold), (0, 0));
}

#[test]
fn old_binds_run_together_never_beside_a_present_and_leave_nothing_held() {
    let (hold, told) = (Hold::new(), Side::new());
    let (inside, presenting) = (AtomicU64::new(0), AtomicBool::new(false));
    std::thread::scope(|scope| {
        let binding = || {
            for _ in 0..500 {
                let held = hold.binds(LONG, &told);
                inside.fetch_add(1, SeqCst);
                let beside = presenting.load(SeqCst);
                inside.fetch_sub(1, SeqCst);
                assert!(held.is_some() && !beside, "a bind ran beside a present");
            }
        };
        let threads = [(); 4].map(|()| scope.spawn(binding));
        while !threads.iter().all(|thread| thread.is_finished()) {
            let held = hold.presents(LONG, &told);
            presenting.store(true, SeqCst);
            assert_eq!(inside.load(SeqCst), 0, "a present ran beside a bind");
            presenting.store(false, SeqCst);
            drop(held);
            std::thread::yield_now();
        }
    });
    assert_eq!(state(&hold), (0, 0));
    assert_eq!(told.take().beside, 0);

    let one = hold.binds(LONG, &told).expect("nothing presents");
    let other = hold.binds(LONG, &told).expect("a bind does not wait for another");
    assert_eq!(state(&hold), (0, 2));
    drop((one, other));
    assert_eq!(state(&hold), (0, 0));
}

#[test]
fn the_line_tells_the_counts_of_both_sides() {
    let binds = Told { asked: 7, waits: 3, waited: 2_500_000, longest: 1_250_000, beside: 1 };
    let presents = Told { asked: 4_000, waits: 2, waited: 1_100_000, longest: 1_000_000, beside: 5 };
    let line = said(Way::Keeps, binds, presents, 12, 9);
    for part in [
        "now from 12 presents without a bind to 20",
        "7 binds asked for the hold, 3 waited for a Present, 2.50 ms in all and 1.25 ms at most, and 1 went on beside one",
        "4000 presents, 2 waited for a bind, 1.10 ms in all and 1.00 ms at most, and left 5 binds running beside them",
        "9 presents through the swap chain of XeSS, Streamline or AMD, nothing kept apart",
        SWITCH,
    ] {
        assert!(line.contains(part), "{part:?} is not in {line:?}");
    }
    assert!(said(Way::Wide, binds, presents, 12, 9).contains("now from 12 presents without a bind to any number"));
}

#[test]
fn the_count_tells_binds_by_age_for_each_image_and_starts_again() {
    let counted = Counted::new();
    let ages = [
        (Age::Of(0), None, 40),
        (Age::Of(1), Some(true), 60),
        (Age::Of(2), None, 7),
        (Age::Of(9), None, 13),
        (Age::Of(10), Some(true), 1),
        (Age::Of(20), None, 2),
        (Age::Of(21), Some(false), 6),
        (Age::Of(400), Some(true), 3),
        (Age::AtLeast(3), Some(true), 4),
        (Age::AtLeast(90), Some(true), 1),
        (Age::AtLeast(21), None, 2),
        (Age::Unknown, None, 5),
    ];
    for (age, shares, times) in ages {
        (0..times).for_each(|_| counted.note(age, OLD, shares));
    }
    let line = counted.said(10, OLD, 3);
    for part in [
        "each of the title's 10 images",
        "10.0 after 0 or 1, 2.0 after 2 to 9, 0.30 after 10 to 20, 0.90 beyond 20",
        "or the next after one that lasted: 0.40 up to 20, 0.30 beyond 20",
        "0.50 not known",
        "beyond 20 in all 1.20, of which 0.40 with a shader last bound 10 to 20 presents before by another pipeline",
        "and 0.20 of a pipeline whose shaders are not told",
        "1.20 of them all would take the hold with 1 and 2.40 with wide, now from 10 presents",
        "in whole numbers for all these images: 3 after 10 to 20, 9 beyond 20, 4 first ones up to 20, 3 first ones beyond 20, ",
        " 5 not known, 4 beyond 20 with a shader lately bound by another pipeline, 2 beyond 20 with shaders not told; ",
        "3 presents through the swap chain of XeSS",
        "COROQ_PSO_BIND_BESIDE_PRESENT=count",
    ] {
        assert!(line.contains(part), "{part:?} is not in {line:?}");
    }
    assert!(counted.said(0, OLD, 0).contains("0.00 of them all"), "the counts were not taken");
    counted.note(Age::Of(GONE), OLD, Some(true));
    let line = counted.said(3_600, OLD, 0);
    for part in ["of which 0.00 with a shader last bound", ", 1 beyond 20 with a shader lately bound by another pipeline, 0 "] {
        assert!(line.contains(part), "one in a minute: {part:?} is not in {line:?}");
    }
}

#[test]
fn a_shader_is_dated_by_the_last_bind_of_any_pipeline_made_of_it() {
    let [ordinary, twin, another, untold] = [0x10, 0x20, 0x30, 0x40];
    let [pixel, vertex, mesh] = [[1; 32], [2; 32], [3; 32]];
    let mut programs = Programs::default();
    programs.made_of(ordinary, vec![mesh, pixel]);
    programs.made_of(twin, vec![vertex, pixel]);
    programs.made_of(another, vec![mesh]);
    assert_eq!(programs.bound(untold, 5, 0), None, "a pipeline made without a word");
    assert_eq!(programs.bound(ordinary, 100, 0), Some(false), "shaders never bound");
    assert_eq!(programs.bound(twin, 100 + OLD - 1, 0), Some(false), "too early");
    assert_eq!(programs.bound(ordinary, 100 + OLD - 1 + 17, 0), Some(true), "17 presents after the twin");
    assert_eq!(programs.bound(another, 100 + OLD - 1 + 17, 0), Some(false), "bound in the same image");
    assert_eq!(programs.bound(twin, 200, 0), Some(false), "long after");
    assert_eq!(programs.bound(ordinary, 220, 201), Some(false), "a count that was not followed in between");
    assert_eq!(programs.bound(twin, 240, 201), Some(true), "20 presents after");
    programs.made_of(twin, vec![vertex]);
    assert_eq!(programs.bound(ordinary, 300, 0), Some(false));
    assert_eq!(programs.bound(twin, 315, 0), Some(false), "another pipeline made where the twin was");
}

#[test]
fn both_presents_of_our_swap_chain_and_every_keyed_bind_go_through_here() {
    let chain = include_str!("../../../present/tearing.rs");
    assert_eq!(chain.matches("self.raw.Present(").count(), 2);
    assert_eq!(chain.matches("beside_present::present(|| self.raw.Present(").count(), 2);
    let binds = include_str!("../first_bind.rs");
    assert!(binds.contains("beside_present::bind(key, || unsafe { list.SetPipelineState(pso) })"));
    assert!(binds.contains("beside_present::born(key)"));
    let made = include_str!("../../../../pipeline/guard.rs");
    assert_eq!(made.matches("\n    first_bind::made_of(&pso, ").count(), 3);
    assert_eq!(made.matches("\n    beside_present::made_of(&pso, ").count(), 3);
}

#[test]
fn the_engines_own_binds_and_presents_go_through_the_hold_only_where_asked() {
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
    use windows::Win32::Graphics::Dxgi::DXGI_ERROR_WAS_STILL_DRAWING;
    if !is_the_child() {
        let name = "the_engines_own_binds_and_presents_go_through_the_hold_only_where_asked";
        for value in ["0", "count", "1", "wide"] {
            in_a_process_with(module_path!(), name, false, &[("COROQ_VENDOR_AS", "nvidia"), (SWITCH, value)]);
        }
        return;
    }
    let value = std::env::var(SWITCH).expect("a value");
    let (keeps, wide, counts) = (value == "1" || value == "wide", value == "wide", value == "count");
    let held = |key: usize| {
        let mut inside = (0, 0);
        bind(key, || inside = state(&HOLD));
        inside == (0, 1)
    };
    let presents = |result: HRESULT| {
        let call = || {
            assert_eq!(state(&HOLD), (u64::from(keeps), 0));
            result
        };
        assert_eq!(present(call), result);
    };
    let [usual, late, gone] = [0x1f3_4567_0010, 0x1f3_4567_0020, 0x1f3_4567_0030];
    [usual, late, gone].iter().for_each(|&key| born(key));
    assert!(!held(usual), "nothing was presented yet");
    presents(S_OK);
    for key in [usual, late, gone] {
        assert_eq!(held(key), keeps, "the first bind");
        assert!(!held(key), "the next one");
    }
    for _ in 0..17 {
        presents(S_OK);
        assert!(!held(usual), "bound in every image");
    }
    assert_eq!(held(late), keeps, "17 presents after its last bind");
    (0..4).for_each(|_| presents(S_OK));
    assert_eq!(held(gone), wide, "21 presents after its last bind");
    presents(DXGI_ERROR_WAS_STILL_DRAWING);
    assert_eq!(held(gone), keeps, "after an image Windows left out");
    assert!(!held(gone));
    assert_eq!(state(&HOLD), (0, 0));
    let line = COUNTED.said(1, OLD, 0);
    let told = if counts { "21.0 after 0 or 1, 0.0 after 2 to 9, 1.00 after 10 to 20, 1.00 beyond 20" } else { "0.0 after 0 or 1" };
    assert!(line.contains(told), "{line}");
}
