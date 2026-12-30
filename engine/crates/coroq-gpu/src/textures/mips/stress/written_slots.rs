// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::diag::hitch::{Activity, counted};
use crate::submission::descriptor::mirror_batch;
use crate::submission::descriptor::passes::HELPED_FOR_TEST;
use crate::submission::descriptor::written_ahead::{SEEN_FOR_TEST, WORTH_FOR_TEST, rests_for_test};
use crate::submission::draw::title_for_test::in_a_process_with;
use crate::textures::events::{slots_showing, slots_wait};

const TEXTURES: usize = 240;
const SLOTS: usize = 3_000;
const WRITERS: u64 = 8;
const A_FEW: usize = 8;
const WIDE: &str = "COROQ_WIDE_THREADS";

pub(super) struct Shown {
    desc: [u32; 14],
    view: [u32; 16],
    pub(super) handle: u64,
}

pub(super) fn brought(content: usize) -> Shown {
    let range = range_of(content);
    let handle = hand_out(&range);
    assert!(wants_reads(handle));
    let at = read_into(handle, 0, range.size).expect("memory for the read") as usize;
    issued(handle);
    unsafe { std::slice::from_raw_parts_mut(at as *mut u32, range.size as usize / 4) }.fill(word_of(content));
    landed(destination(at, range.size as usize), Ok(()), None);
    let mut view = view_of_all(&range.desc, handle);
    view[4] = (content / 32) as u32 % view[5];
    view[5] -= view[4];
    Shown { desc: range.desc, view, handle }
}

pub(super) fn write(shown: &Shown, slot: u64) {
    unsafe { view(&shown.desc, &shown.view, slot) };
}

pub(super) fn submit() {
    crate::submission::frame::pass_for_test(1);
    crate::host::host().unwrap().execute(&[]);
}

fn sent() {
    until("the slots shown", || {
        submit();
        !slots_wait()
    });
}

pub(super) fn made_ahead(on: bool) {
    until("the thread of the slots at rest", rests_for_test);
    WORTH_FOR_TEST.store(if on { A_FEW } else { usize::MAX }, Relaxed);
}

fn seen_ahead() -> usize {
    SEEN_FOR_TEST.load(Relaxed) as usize
}

fn agree(shown: &[Shown], first_slot: u64, of: impl Fn(usize) -> usize, bytes: &[Vec<u8>], what: &str) {
    let mut slots = vec![Vec::new(); shown.len()];
    for place in 0..SLOTS {
        let (slot, of) = (first_slot + 32 * place as u64, of(place));
        assert!(shows_its_texture(slot, shown[of].handle), "{what}: place {place} does not show texture {of}");
        assert!(title::bytes_for_test(slot) == bytes[of], "{what}: place {place}, the card's view of texture {of}");
        slots[of].push(slot);
    }
    for (shown, slots) in shown.iter().zip(&slots) {
        let mut showing = slots_showing(shown.handle);
        showing.sort_unstable();
        assert_eq!(&showing, slots, "{what}: the slots that show {:#x}", shown.handle);
    }
}

fn ready() -> (u64, Vec<Shown>, Vec<Vec<u8>>) {
    crate::host::install_warp_or_say_why();
    crate::host::host().expect("a device");
    crate::overlay::bench::a_flight_for_test();
    made_ahead(false);
    let first_slot = heap_of_views(SLOTS);
    let shown: Vec<Shown> = (0..TEXTURES).map(brought).collect();
    submit();
    until("the card at rest", crate::host::idle);
    let slot = |place: usize| first_slot + 32 * place as u64;
    for place in 0..2 * TEXTURES {
        write(&shown[place % TEXTURES], slot(place));
    }
    sent();
    let bytes: Vec<Vec<u8>> = (0..2 * TEXTURES).map(|place| title::bytes_for_test(slot(place))).collect();
    assert!(bytes[..TEXTURES] == bytes[TEXTURES..], "the same view twice is not the same bytes");
    let distinct: HashSet<&Vec<u8>> = bytes.iter().collect();
    assert_eq!(distinct.len(), TEXTURES, "two views of two textures are the same bytes");
    assert_eq!(seen_ahead(), 0);
    (first_slot, shown, bytes)
}

fn alone_with(name: &str, more: &[(&str, &str)]) {
    for shown_apart in ["0", "1"] {
        in_a_process_with(module_path!(), name, true, &[more, &[(super::SLOTS, shown_apart)]].concat());
    }
}

fn alone_with_it_on(name: &str) {
    alone_with(name, &[(AHEAD, "1")]);
}

fn helped() -> u64 {
    HELPED_FOR_TEST.load(Relaxed)
}

fn over_in_time() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(90));
        eprintln!("not over after 90 s");
        std::process::abort();
    });
}

#[test]
fn the_slots_made_ahead_are_those_the_submitting_thread_makes() {
    if !is_the_child() {
        return alone_with_it_on("the_slots_made_ahead_are_those_the_submitting_thread_makes");
    }
    let (first_slot, shown, bytes) = ready();
    for turn in 0..16 {
        let (ahead, waited_for) = (turn % 2 == 1, turn % 4 == 1);
        made_ahead(ahead);
        let before = seen_ahead();
        let of = |place: usize| (place * 7 + turn / 2 * 31 + place / 97) % TEXTURES;
        let other = |place: usize| (of(place) + 1 + place % 5) % TEXTURES;
        (0..SLOTS).for_each(|place| write(&shown[other(place)], first_slot + 32 * place as u64));
        (0..SLOTS).rev().for_each(|place| write(&shown[of(place)], first_slot + 32 * place as u64));
        if waited_for {
            until("the thread of the slots at rest", rests_for_test);
            let made = |place: &usize| shows_its_texture(first_slot + 32 * *place as u64, shown[of(*place)].handle);
            let made = (0..SLOTS).filter(made).count();
            assert!(made + A_FEW > SLOTS, "turn {turn}: {made} of {SLOTS} slots made before the submission");
        }
        sent();
        agree(&shown, first_slot, of, &bytes, &format!("turn {turn}, made ahead {ahead}"));
        let seen = seen_ahead() - before;
        let as_asked = if ahead { !waited_for || seen != 0 } else { seen == 0 };
        assert!(as_asked, "turn {turn}, made ahead {ahead}: {seen} slots seen ahead of the submission");
    }
}

#[test]
fn the_slots_several_threads_make_are_those_one_thread_makes() {
    if !is_the_child() {
        let turns = [(SHARED, "16"), (WIDE, "4"), (TURNS, "COROQ_SLOTS_SHARED:1f")];
        return alone_with("the_slots_several_threads_make_are_those_one_thread_makes", &turns);
    }
    over_in_time();
    crate::diag::turns::next_frame();
    let (first_slot, shown, bytes) = ready();
    assert_eq!(helped(), 0);
    let mut turn = 0;
    while turn < 16 || helped() == 0 {
        crate::diag::turns::next_frame();
        let (several, before) = (turn % 2 == 0, helped());
        let of = |place: usize| (place * 7 + turn / 2 * 31 + place / 97) % TEXTURES;
        let other = |place: usize| (of(place) + 1 + place % 5) % TEXTURES;
        (0..SLOTS).for_each(|place| write(&shown[other(place)], first_slot + 32 * place as u64));
        (0..SLOTS).rev().for_each(|place| write(&shown[of(place)], first_slot + 32 * place as u64));
        sent();
        agree(&shown, first_slot, of, &bytes, &format!("turn {turn}, by several threads {several}"));
        assert!(several || helped() == before, "turn {turn}: {} slots made by other threads", helped() - before);
        turn += 1;
    }
    println!("{turn} turns, {} slots made by the threads that help", helped());
}

#[test]
fn passes_over_the_same_slots_in_opposite_orders_end() {
    if !is_the_child() {
        let few_locks = [(SHARED, "16"), (WIDE, "4"), ("COROQ_RECORD_STAND", "0"), ("COROQ_VIEW_HEAP_STRIPES", "8")];
        return alone_with("passes_over_the_same_slots_in_opposite_orders_end", &few_locks);
    }
    over_in_time();
    let (first_slot, shown, bytes) = ready();
    let onward: Vec<u64> = (0..SLOTS).map(|place| first_slot + 32 * place as u64).collect();
    let back: Vec<u64> = onward.iter().rev().copied().collect();
    for turn in 0..12 {
        let of = |place: usize| (place * 11 + turn * 17) % TEXTURES;
        onward.iter().enumerate().for_each(|(place, &slot)| write(&shown[of(place)], slot));
        std::thread::scope(|threads| {
            for slots in [&onward, &back, &onward, &back] {
                threads.spawn(|| mirror_batch(slots));
            }
        });
        sent();
        agree(&shown, first_slot, of, &bytes, &format!("turn {turn}"));
    }
}

#[test]
fn slots_of_a_heap_the_card_does_not_have_yet_are_made_with_it() {
    if !is_the_child() {
        let name = "slots_of_a_heap_the_card_does_not_have_yet_are_made_with_it";
        return alone_with(name, &[(SHARED, "16"), (WIDE, "4")]);
    }
    over_in_time();
    let (_, shown, bytes) = ready();
    let heap = heap_of_the_title(SLOTS);
    let places = (0..SLOTS).map(|place| (heap.end() - 32 * (SLOTS - place) as u64, (place * 3 + 1) % TEXTURES));
    places.clone().for_each(|(slot, of)| write(&shown[of], slot));
    submit();
    assert!(heap.host().is_some(), "no heap of views on the card's side");
    sent();
    for (slot, of) in places {
        assert!(shows_its_texture(slot, shown[of].handle), "{slot:#x} does not show texture {of}");
        assert!(title::bytes_for_test(slot) == bytes[of], "{slot:#x}, the card's view of texture {of}");
    }
}

#[test]
fn no_heap_goes_while_its_slots_are_made_together() {
    if !is_the_child() {
        return alone_with("no_heap_goes_while_its_slots_are_made_together", &[(SHARED, "16"), (WIDE, "2")]);
    }
    over_in_time();
    let (first_slot, shown, bytes) = ready();
    let of = |place: usize| (place + 1) % TEXTURES;
    let slots: Vec<u64> = (0..SLOTS).map(|place| first_slot + 32 * place as u64).collect();
    slots.iter().enumerate().for_each(|(place, &slot)| write(&shown[of(place)], slot));
    let stays = || {
        (0..20).all(|_| {
            std::thread::sleep(Duration::from_millis(1));
            !title::a_heap_may_go_for_test()
        })
    };
    std::thread::scope(|threads| {
        title::slot_held_for_test(slots[0], || {
            threads.spawn(|| mirror_batch(&slots[..A_FEW]));
            until("the heaps kept by the pass", stays);
        });
    });
    until("the heaps free to go", title::a_heap_may_go_for_test);
    sent();
    agree(&shown, first_slot, of, &bytes, "after the pass that waited");
}

#[test]
fn a_slot_written_again_while_several_threads_make_the_slots_shows_the_last() {
    if !is_the_child() {
        let name = "a_slot_written_again_while_several_threads_make_the_slots_shows_the_last";
        return alone_with(name, &[(SHARED, "16"), (WIDE, "4")]);
    }
    over_in_time();
    written_by_all_while_submitted(false);
    assert!(helped() > 0, "no thread ever helped");
}

#[test]
fn a_slot_written_again_while_another_thread_makes_the_slots_shows_the_last() {
    if !is_the_child() {
        return alone_with_it_on("a_slot_written_again_while_another_thread_makes_the_slots_shows_the_last");
    }
    let (written, submissions) = written_by_all_while_submitted(true);
    let seen = seen_ahead();
    assert!(seen > 10_000, "{seen} slots seen ahead of {submissions} submissions, of {written} writes");
}

fn written_by_all_while_submitted(ahead: bool) -> (u64, u32) {
    let (first_slot, shown, bytes) = ready();
    made_ahead(ahead);
    let last: Vec<Mutex<usize>> = (0..SLOTS).map(|_| Mutex::new(usize::MAX)).collect();
    let stop = AtomicBool::new(false);
    let writes = |seed: u64| {
        let (mut dice, mut written) = (Dice(seed * 15_485_863 + 11), 0u64);
        while !stop.load(Relaxed) || last.iter().any(|last| *last.lock().unwrap() == usize::MAX) {
            for _ in 0..dice.below(200) {
                let place = dice.below(SLOTS);
                let mut last = last[place].lock().unwrap();
                for _ in 0..1 + dice.below(3) {
                    *last = dice.below(TEXTURES);
                    write(&shown[*last], first_slot + 32 * place as u64);
                    written += 1;
                }
            }
            dice.sleep_below(300);
        }
        written
    };
    let (written, submissions) = std::thread::scope(|threads| {
        let writes = &writes;
        let writers: Vec<_> = (1..=WRITERS).map(|seed| threads.spawn(move || writes(seed))).collect();
        let (began, mut submissions) = (Instant::now(), 0);
        while began.elapsed() < Duration::from_secs(3) || !writers.iter().all(|writer| writer.is_finished()) {
            submit();
            submissions += 1;
            stop.store(began.elapsed() >= Duration::from_secs(3), Relaxed);
        }
        (writers.into_iter().map(|writer| writer.join().unwrap()).sum::<u64>(), submissions)
    });
    sent();
    println!(
        "{written} writes by {WRITERS} threads, {submissions} submissions, {} slots seen ahead of one, {} made by the threads \
         that help",
        seen_ahead(),
        helped()
    );
    agree(&shown, first_slot, |place| *last[place].lock().unwrap(), &bytes, "after the writers");
    (written, submissions)
}

#[test]
fn a_slot_made_ahead_never_shows_a_texture_the_card_has_not_yet() {
    if !is_the_child() {
        return alone_with_it_on("a_slot_made_ahead_never_shows_a_texture_the_card_has_not_yet");
    }
    const EACH: usize = 64;
    let (first_slot, shown, _) = ready();
    let slot = |place: usize| first_slot + 32 * (2 * TEXTURES + place) as u64;
    let before_it = |place: usize| match place % 3 {
        0 => None,
        1 => Some(&shown[place / 3]),
        _ => Some(&shown[place / 3 + 1]),
    };
    for place in 0..3 * EACH {
        before_it(place).into_iter().for_each(|before| write(before, slot(place)));
    }
    sent();
    until("the card at rest", crate::host::idle);
    let new: Vec<Shown> = (0..EACH).map(|i| brought(4 * 64 + i)).collect();
    made_ahead(true);
    WORTH_FOR_TEST.store(1, Relaxed);
    let all = seen_ahead() + 3 * EACH;
    (0..3 * EACH).for_each(|place| write(&new[place / 3], slot(place)));
    until("the new textures' slots seen ahead", || seen_ahead() == all);
    for place in 0..3 * EACH {
        assert!(!shows_its_texture(slot(place), new[place / 3].handle), "place {place}: shown before its copy is sent");
        if let Some(before) = before_it(place) {
            assert!(shows_its_texture(slot(place), before.handle), "place {place}: its texture let go too soon");
        }
    }
    let made_late = || counted(Activity::HeldSlots)[2];
    let before = made_late();
    submit();
    for place in (0..3 * EACH).filter(|&place| before_it(place).is_none()) {
        let shows = shows_its_texture(slot(place), new[place / 3].handle);
        assert!(shows, "place {place}: it showed nothing, and still does after the submission that brings its texture");
    }
    if crate::host::slots_shown_apart() {
        sent();
    } else {
        assert_eq!(made_late(), before, "slots made after the pass over those the title wrote");
    }
    for place in 0..3 * EACH {
        let shows = shows_its_texture(slot(place), new[place / 3].handle);
        assert!(shows, "place {place}: not shown by the submission that brings its texture");
    }
    let all = seen_ahead() + EACH;
    (0..EACH).for_each(|place| write(&shown[2 * EACH + place], slot(place)));
    until("the known textures' slots seen ahead", || seen_ahead() == all);
    for place in 0..EACH {
        let shows = shows_its_texture(slot(place), shown[2 * EACH + place].handle);
        assert!(shows, "place {place}: a texture the card has is not shown ahead of the submission");
    }
}

#[test]
#[ignore = "a measure of time, run alone"]
fn what_a_run_of_changed_slots_takes() {
    crate::host::install_warp_or_say_why();
    crate::host::host().expect("a device");
    crate::overlay::bench::a_flight_for_test();
    made_ahead(false);
    let [many, crowd, turns] = [("SLOTS", 1_300), ("CROWD", 34_000), ("TURNS", 12)]
        .map(|(what, some)| number(&format!("COROQ_BURST_{what}"), some) as usize);
    let first_slot = heap_of_views(crowd + many);
    let mut slots: Vec<u64> = (0..crowd + many).map(|place| first_slot + 32 * place as u64).collect();
    let mut dice = Dice(7);
    (1..slots.len()).rev().for_each(|i| slots.swap(i, dice.below(i + 1)));
    let (slots, others) = slots.split_at(many);
    let shown: Vec<Shown> = (0..many).map(brought).collect();
    submit();
    until("the card at rest", crate::host::idle);
    let far = |nth: usize| crate::textures::mips::HANDLE | 7 << 24 | (100_000 + nth as u64);
    crate::textures::events::a_crowd_for_test(others.iter().enumerate().map(|(nth, slot)| (far(nth), *slot)));
    let mut elsewhere = vec![1u64; 16 << 20];
    let mut took = Duration::ZERO;
    for turn in 0..=turns {
        (0..many).for_each(|place| write(&shown[(place + turn * 7) % many], slots[place]));
        elsewhere.iter_mut().step_by(8).for_each(|word| *word = std::hint::black_box(*word + 1));
        let began = Instant::now();
        submit();
        took += if turn == 0 { Duration::ZERO } else { began.elapsed() };
        sent();
        until("the card at rest", crate::host::idle);
    }
    let each = took.as_secs_f64() * 1e6 / (turns * many) as f64;
    println!("{many} slots changed among {crowd} others, {turns} times: {each:.2} us a slot, submission and all");
}
