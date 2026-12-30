// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::path::PathBuf;

use super::super::{NOT_QUEUED, PHASES_HOOKED, QUEUED, Queue, REQUESTED, background, ready};
use super::*;
use crate::pipeline::blobs;
use crate::pipeline::manifest::format::{BuildId, Console, Entry, FAMILIES, Manifest, Mark};
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
use crate::submission::indirect::unwritten;
use crate::submission::list::missing_tests::program;

const OFTEN_HIT: u64 = 0x0ae6_9044_bfd1_5035;
const SELDOM_HIT: u64 = 0x3d10_c5ac_254b_9a3d;
const SELDOM_HIT_ONES: [u64; 5] =
    [0x002f_8eb4_802d_eb36, 0x008f_3e09_ac72_b1e0, 0x0094_11de_14bd_af7c, 0x0158_32d7_2477_fb26, 0x015c_cbad_2657_9e10];
const VERTEX: u8 = 0;
const COMPUTE: u8 = 5;

fn key_of_a(stage: &str, n: u64) -> String {
    crate::pipeline::make::key_with([(stage, format!("{n:016x}").as_str())].into_iter(), "")
}

fn key(n: u64) -> String {
    key_of_a("vertex", n)
}

fn compute_key(n: u64) -> String {
    key_of_a("compute", n)
}

fn text(numbers: impl IntoIterator<Item = u64>) -> String {
    numbers.into_iter().map(|n| key(n) + "\n").collect()
}

fn list(records: &[(u8, u64)], met: &[(u64, u32)]) -> Manifest {
    let at = |n: u64| records.iter().position(|record| record.1 == n).expect("a record") as u32;
    let mark =
        |(rank, &(n, seen)): (u32, &(u64, u32))| Mark { record: at(n), drawn: Some(rank), seen, ..Mark::default() };
    Manifest {
        console: Console::SeriesS,
        build: BuildId::default(),
        shaders: records.to_vec(),
        names: Vec::new(),
        layouts: Vec::new(),
        states: Vec::new(),
        records: (0..).zip(records).map(|(i, _)| Entry { flags: 0, shaders: vec![i], state: None }).collect(),
        quads: Vec::new(),
        drawn: Vec::new(),
        marks: (0..).zip(met).map(mark).collect(),
    }
}

fn known(stage: u8, met: &[(u64, u32)]) -> play::Known {
    let records: Vec<_> = met.iter().map(|&(n, _)| (stage, n)).collect();
    play::Known::of(&list(&records, met), None)
}

fn named(key: &str) -> Arc<Pending> {
    Arc::new(Pending { key: key.to_owned(), ..Pending::new(Vec::new(), None) })
}

fn state(p: &Pending) -> u8 {
    p.queue_state.load(Ordering::Relaxed)
}

fn taken(queue: &mut Queue, at_once: usize) -> Option<String> {
    queue.take_later(|_| at_once).map(|(p, ahead)| {
        assert!(ahead && state(&p) == MAKING);
        p.key.clone()
    })
}

#[test]
fn it_is_off_unless_asked_for_and_a_number_says_how_many_of_the_most_met() {
    assert_eq!([None, Some(""), Some("0"), Some("on"), Some("-1")].map(most_met), [None; 5]);
    assert_eq!([Some(" 1 "), Some("2"), Some("4000")].map(most_met), [Some(MOST_MET), Some(2), Some(4_000)]);
}

#[test]
fn those_this_pc_met_last_come_first_then_its_dispatched_ones_then_the_most_met() {
    let drawn = text([7, 5, 7]) + "not a key\n" + &text([3]);
    let known = known(VERTEX, &[(1, 1), (9, 6), (5, 4), (8, 4)]);
    let needed = Needed::ordered(&drawn, &text([2, 5]), &known, 2);
    assert_eq!(needed.counts(), [4, 1]);
    assert_eq!([7, 5, 3, 2, 9, 8, 1].map(|n| needed.place(&key(n))), [0, 1, 2, 3, 4, 5, 6]);
    assert_eq!([7, 2, 9, 8, 1, 4].map(|n| needed.block(&key(n))), [Some(0), Some(0), Some(1), None, None, None]);
    let mut order = [4, 1, 8, 9, 2, 3, 5, 7].map(key);
    needed.sort(&mut order, |key| key);
    assert_eq!(order, [7, 5, 3, 2, 9, 8, 1, 4].map(key));
}

#[test]
fn a_long_history_gives_its_latest_ones_and_the_older_ones_come_right_after_what_is_waited_for() {
    let latest = LATEST_HERE as u64;
    let drawn = text(0..latest + 3);
    let known = known(VERTEX, &[(latest + 2, 3), (9_000, 2), (9_001, 1)]);
    let needed = Needed::ordered(&drawn, "", &known, 2);
    assert_eq!(needed.counts(), [LATEST_HERE as u32, 2]);
    let after = [latest + 2, 9_000, latest, latest + 1, 9_001].map(|n| needed.place(&key(n)));
    assert_eq!(after, [0, 1, 2, 3, 4].map(|n| LATEST_HERE as u32 + n));
}

#[test]
fn every_one_a_dispatch_waits_for_is_needed_but_those_that_seldom_shade_what_the_rays_hit() {
    let known = known(COMPUTE, &[(1, 8), (2, 1), (OFTEN_HIT, 4), (SELDOM_HIT, 3), (3, 7)]);
    let needed = |here: &str| Needed::ordered("", here, &known, 1);
    let places = |needed: &Needed| [1, 2, OFTEN_HIT, 3, SELDOM_HIT].map(|n| needed.place(&compute_key(n)));
    let one = needed("");
    assert_eq!((one.counts(), places(&one)), ([0, 4], [0, 1, 2, 3, 4]));
    let one = needed(&(compute_key(SELDOM_HIT) + "\n" + &compute_key(3)));
    assert_eq!((one.counts(), places(&one)), ([1, 3], [1, 2, 3, 0, 4]));
    assert_eq!(one.block(&compute_key(SELDOM_HIT)), None);
}

#[test]
fn with_the_shipped_lists_a_card_of_any_brand_waits_for_the_same_ones() {
    let folder =
        std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| env!("CARGO_MANIFEST_DIR").into(), PathBuf::from);
    for console in [Console::SeriesX, Console::SeriesS] {
        let file = folder.join(format!("../../manifest/pipelines-{}.cqm", console.name()));
        let list = crate::pipeline::manifest::read(&file).expect("the shipped list");
        let waited = |family| {
            let known = play::Known::of(&list, family);
            let needed = Needed::ordered("", "", &known, MOST_MET);
            let first = |&(_, &place): &(&String, &u32)| place < needed.first;
            (needed.places.iter().filter(first).map(|(key, _)| key.clone()).collect::<BTreeSet<_>>(), known)
        };
        let (ones, known) = waited(None);
        for (family, brand) in FAMILIES.iter().enumerate() {
            assert!(waited(Some(family)).0 == ones, "{} of {brand}", console.name());
        }
        let [few, all] = [ones.len(), known.drawn.len()];
        assert!(few >= MOST_MET && few * 5 < all * 2, "{few} of {all}");
        assert!(known.dispatched().all(|key| ones.contains(key)), "a dispatch waits for each of its own");
        assert!(!known.seldom_hit.is_empty() && known.seldom_hit.is_disjoint(&ones.iter().cloned().collect()));
    }
}

#[test]
fn only_what_is_needed_is_waited_for_until_the_player_goes_on_or_the_world_is_there() {
    let never = || unreachable!("one that is not needed is never waited for");
    assert!(!waited_for(false, never, never));
    assert!(waited_for(true, || false, || false));
    assert!(!waited_for(true, || true, || false) && !waited_for(true, || false, || true));
}

#[test]
fn those_behind_are_made_by_their_place_those_the_game_creates_in_play_first() {
    let mut queue = Queue::new();
    let [often, seldom, in_play, unknown] = ["often", "seldom", "in play", "unknown"].map(named);
    for (p, created_in_play, place) in
        [(&unknown, false, UNKNOWN), (&seldom, false, 40), (&often, false, 3), (&in_play, true, 90)]
    {
        assert!(queue.push_later(p, at(created_in_play, place)));
        assert!(!queue.push_later(p, 0));
    }
    assert_eq!((queue.left_later(), queue.has_work()), (4, true));
    assert_eq!(taken(&mut queue, 0), None);
    assert_eq!(taken(&mut queue, 2).as_deref(), Some("in play"));
    queue.bring_forward(&seldom, at(true, 40));
    assert_eq!((queue.left_later(), seldom.later.load(Ordering::Relaxed)), (3, at(true, 40)));
    assert_eq!(taken(&mut queue, 2).as_deref(), Some("seldom"));
    assert_eq!((taken(&mut queue, 2), queue.ahead_now), (None, 2));
    queue.ahead_now = 0;
    assert_eq!([(); 3].map(|()| taken(&mut queue, 9)), [Some("often".to_owned()), Some("unknown".to_owned()), None]);
    assert!(!queue.has_work());
}

#[test]
fn a_draw_takes_its_own_to_the_front_and_one_put_back_for_want_of_memory_keeps_its_place() {
    let mut queue = Queue::new();
    let [first, second, third] = ["first", "second", "third"].map(named);
    for (place, p) in [&first, &second, &third].into_iter().enumerate() {
        assert!(queue.push_later(p, at(false, place as u32)));
    }
    assert_eq!(queue.push(&second, REQUESTED), Some(true));
    assert_eq!(
        queue.pop_within(|| 0, || 0).map(|(p, ahead)| (p.key.clone(), ahead)),
        Some(("second".to_owned(), false))
    );
    assert_eq!(taken(&mut queue, 1).as_deref(), Some("first"));
    assert!(!queue.restore(&first, true));
    assert_eq!((state(&first), queue.ahead_now), (AHEAD, 0));
    assert_eq!(taken(&mut queue, 1).as_deref(), Some("first"));
    first.met_by_a_draw(7);
    assert!(queue.restore(&first, true), "a draw waits for it now");
    assert_eq!(state(&first), REQUESTED);
    assert_eq!(queue.pop_within(|| 0, || 0).map(|(p, _)| p.key.clone()).as_deref(), Some("first"));
    assert_eq!(taken(&mut queue, 1).as_deref(), Some("third"));
}

#[test]
fn few_are_made_at_once_while_the_player_plays_and_none_before_the_start_is_over() {
    assert_eq!([4, 8, 12, 16, 24, 32, 64].map(by_processors), [1, 1, 1, 2, 3, 4, 4]);
    let not_asked = || unreachable!("the workers are not counted");
    let [start, loading, in_play] = [[false, false], [true, false], [true, true]];
    assert_eq!(limit(4, false, start, false, false, not_asked), 0);
    assert_eq!(limit(1, false, loading, true, false, not_asked), 0, "a small processor loads the world first");
    assert_eq!(limit(2, false, loading, false, false, || 7), 7);
    assert_eq!(limit(2, false, loading, false, true, || 7), 2);
    assert_eq!(limit(2, false, in_play, false, false, not_asked), 2);
    assert_eq!(limit(4, false, in_play, false, true, not_asked), 2);
    assert_eq!(limit(0, false, loading, false, false, not_asked), 0);
    assert_eq!(limit(0, false, in_play, false, false, not_asked), 0);
    assert_eq!([start, loading, in_play].map(|now| limit(1, true, now, true, false, || 7)), [7; 3], "one it lacks now");
    assert_eq!(limit(1, true, in_play, true, true, || 7), 2);
}

#[test]
fn a_preparation_passed_over_counts_for_the_start_that_follows() {
    let said = [(true, Some(" 1 ")), (true, Some("0")), (true, None), (false, Some("1"))];
    assert_eq!(said.map(|(on, value)| skip::passed_over(on, value)), [true, false, false, false]);
}

#[test]
fn nothing_changes_while_it_is_off() {
    let p = named("p");
    assert!(!on() && !is_later(&p) && !later(&p) && !slow_one_later(&p));
    made_and_let_go(&p);
    created(&p);
    assert!(!leave_the_rest());
    assert_eq!(state(&p), NOT_QUEUED);
}

fn a_start(name: &str, met: &[(u64, u32)], known: impl IntoIterator<Item = u64>, dispatched: &[&str]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("coroq-needed-{name}-{}", std::process::id()));
    let folder = root.join("series-s");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(folder.join(DISPATCHED_FILE), dispatched.join("\n")).expect("those dispatched here");
    unsafe {
        std::env::set_var(SWITCH, "2");
        std::env::set_var(THREADS, "1");
        std::env::set_var("COROQ_PIPELINE_PRECOMPILE", "0");
        std::env::set_var("COROQ_DRIVER_CACHE_TRIM", "0");
    }
    blobs::use_pipeline_cache(folder);
    let records: Vec<_> = known.into_iter().map(|n| (COMPUTE, n)).collect();
    assert!(play::use_in_play(list(&records, met)));
    root
}

fn of(number: u64) -> Pending {
    Pending::new(vec![program(number)], None)
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let began = Instant::now();
    while !done() {
        assert!(began.elapsed() < Duration::from_secs(60), "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_start_waits_for_what_is_needed_and_the_rest_is_made_behind_the_game_one_at_a_time() {
    if !is_the_child() {
        let name = "a_start_waits_for_what_is_needed_and_the_rest_is_made_behind_the_game_one_at_a_time";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    crate::host::install_warp();
    PHASES_HOOKED.store(true, Ordering::Relaxed);
    let [a, b, c, d, e] = SELDOM_HIT_ONES;
    let met = [(a, 3), (b, 3), (3, 9), (e, 1), (5, 9), (6, 0), (c, 2), (d, 2)];
    let known = [a, b, c, d, e, 3, 5, 6, 9, 10, 11, 12, 13];
    let root = a_start("start", &met, known, &[&of(6).key, &of(13).key]);
    let made: HashMap<u64, Arc<Pending>> = known[..12].iter().map(|&n| (n, super::super::created(of(n)))).collect();
    let finished = |numbers: &[u64]| numbers.iter().filter(|n| made[n].finished()).count();
    until("those the start waits for", || finished(&[3, 5, 6]) == 3 && WAITING.load(Ordering::Relaxed) == 0);
    let behind = [a, b, c, d, e, 9, 10, 11, 12];
    assert!(behind.iter().all(|n| is_later(&made[n])) && ![3, 5, 6].iter().any(|n| is_later(&made[n])));
    super::super::start(&made[&12], REQUESTED);
    until("the one a dispatch waits for", || made[&12].finished());
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(finished(&behind[..8]), 0, "none is made behind the start itself");
    crate::diag::capture::show_the_scene();
    background::phases_built();
    let in_play = super::super::created(of(13));
    assert!(is_later(&in_play), "needed, but the player plays: it goes behind too");
    let mut most = 0;
    until("all of them", || {
        most = most.max(QUEUE.lock().unwrap().ahead_now);
        let from_the_last: Vec<bool> = behind[..8].iter().rev().map(|n| made[n].finished()).collect();
        assert!(from_the_last.is_sorted(), "the most often met first: {from_the_last:?}");
        from_the_last[0] && in_play.finished()
    });
    assert!(most <= 1, "one at a time, not {most}");
    assert_eq!(WAITING.load(Ordering::Relaxed), 0);
    until("the last one's end", || QUEUE.lock().unwrap().ahead_now == 0);
    assert_eq!(MADE[0].load(Ordering::Relaxed), 9);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_dispatch_that_shades_what_the_rays_hit_goes_on_without_its_own_which_is_made_first() {
    if !is_the_child() {
        let name = "a_dispatch_that_shades_what_the_rays_hit_goes_on_without_its_own_which_is_made_first";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    crate::host::install_warp();
    PHASES_HOOKED.store(true, Ordering::Relaxed);
    let [often, asked, ..] = SELDOM_HIT_ONES;
    let root = a_start("hits", &[(1, 9), (often, 3), (asked, 1)], [1, often, asked], &[]);
    let [needed, often, asked] = [1, often, asked].map(|n| super::super::created(of(n)));
    until("the one the start waits for", || needed.finished());
    std::thread::sleep(Duration::from_millis(200));
    assert!([&often, &asked].iter().all(|p| is_later(p) && !p.finished()));
    let began = Instant::now();
    assert!(ready(&asked).is_none());
    assert!(began.elapsed() < Duration::from_millis(400), "the dispatch waited {:?}", began.elapsed());
    assert!(!unwritten::doubted(), "it writes no numbers: the indirect calls need no bound");
    assert_eq!((asked.later.load(Ordering::Relaxed), WITHOUT.load(Ordering::Relaxed) > 0), (MISSED, true));
    until("the one a dispatch went without", || ready(&asked).is_some());
    std::thread::sleep(Duration::from_millis(200));
    assert!(!often.finished(), "one no dispatch asked for waits for the world");
    crate::pipeline::blobs::end();
    let noted = std::fs::read_to_string(root.join("series-s").join(DISPATCHED_FILE)).expect("those dispatched here");
    assert!(noted.lines().any(|line| line == asked.key));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_player_goes_on_without_what_no_one_made_yet() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_player_goes_on_without_what_no_one_made_yet", true);
    }
    crate::host::install_warp();
    let root = a_start("skip", &[(1, 3), (2, 2), (3, 1)], 1..=4, &[]);
    let [often, slow, prepared, done] = [1, 2, 3, 4].map(|n| Arc::new(of(n)));
    prepared.warmed.store(true, Ordering::Relaxed);
    {
        let mut queue = QUEUE.lock().unwrap();
        assert_eq!(queue.push_slow(&slow, 3_000), Some(true));
        slow.slow.store(true, Ordering::Relaxed);
        assert!([&often, &prepared, &done].into_iter().all(|p| queue.push(p, QUEUED) == Some(true)));
    }
    assert!(done.made.set(None).is_ok());
    WAITING.fetch_add(4, Ordering::Relaxed);
    assert!(!leave_the_rest(), "the player waits");
    assert_eq!(WAITING.load(Ordering::Relaxed), 4);
    skip::ready();
    assert!(skip::signal(std::process::id()).expect("the player's word"));
    assert!(!leave_the_rest(), "one that was prepared is still loaded");
    assert_eq!([&often, &slow, &prepared, &done].map(|p| state(p)), [AHEAD, AHEAD, QUEUED, QUEUED]);
    assert_eq!((WAITING.load(Ordering::Relaxed), slow.slow.load(Ordering::Relaxed)), (2, false));
    prepared.queue_state.store(MAKING, Ordering::Relaxed);
    assert!(leave_the_rest());
    assert_eq!(WAITING.load(Ordering::Relaxed), 2);
    let _ = std::fs::remove_dir_all(root);
}
