// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_hle::fog_rests::{self, Fog};

use super::super::title_image::{with_pages, write};
use super::far_sun::for_test::{ABOVE, Done, Slice};
use super::title::for_test as quiet_title;
use super::*;

const CALLED: usize = 0x876_E800;
const OF_THE_TESTS: u16 = 0b111 | 1 << WATER;

fn counted(rva: usize, entry: &[u8], called: usize, back: &[u8]) -> Vec<u8> {
    let field = rva + entry.len() + 2;
    let distance = ((CALLED + 4 * called) as i32 - field as i32 - 4).to_le_bytes();
    [entry, &[0xFF, 0x05], &distance, back].concat()
}

fn a_title() -> usize {
    let pages: Vec<_> = quiet_title::PAGES
        .into_iter()
        .chain(light::for_test::PAGES)
        .chain(probes::for_test::PAGES)
        .chain(far_sun::for_test::PAGES)
        .chain(water::for_test::PAGES)
        .collect();
    let end = pages.iter().map(|page| page.end).max().expect("the title's pages");
    let base = with_pages(end, &pages);
    quiet_title::quiet(base);
    let back = [0x48, 0x81, 0xC4, 0xE8, 0, 0, 0, 0x5B, 0x5F, 0x5E, 0x41, 0x5E, 0xC3];
    write(base + UPDATE, &counted(UPDATE, &UPDATE_ENTRY, 0, &back));
    probes::for_test::at_work(base, counted);
    far_sun::for_test::at_work(base);
    water::for_test::at_work(base);
    view::for_test::looks(base, view::for_test::STILL);
    base
}

fn call(at: usize) -> u32 {
    let code: extern "system" fn() -> u32 = unsafe { std::mem::transmute(at) };
    code()
}

fn long_settled(base: usize, fps: f64) {
    let mut state = state();
    let played = beat::for_test::Played::settled(LEVERS.map(|lever| lever.rank), fps);
    (state.beat, state.rules, state.view) = (played.beat, played.rules, view::for_test::long_still(base));
}

fn halved_and_a_picture_after_a_rest(fps: f64) {
    let mut played = beat::for_test::Played::settled_at(Pace::Halved, LEVERS.map(|lever| lever.rank), fps);
    while played.play([1.0 / fps], beat::for_test::ON)[0][PROBES] != Step::Rest {}
    let next = played.at + Duration::from_secs_f64(1.05 / fps);
    let mut state = state();
    (state.beat, state.rules) = (played.beat, played.rules);
    drop(state);
    std::thread::sleep(next.saturating_duration_since(Instant::now()));
}

#[test]
fn what_rests_leaves_the_rest_of_the_picture_as_the_title_makes_it() {
    let base = a_title();
    let refused = unsafe { place(base, OF_THE_TESTS) }.expect("a title that is as it was read");
    assert!(refused.is_empty() && PLACED.load(Acquire) == OF_THE_TESTS, "{refused:?}");
    let object = far_sun::for_test::object();
    let called = || [0, 1, 2].map(|k| unsafe { ((base + CALLED + 4 * k) as *const u32).read_volatile() });
    let at_work = |sites: &[usize]| sites.iter().filter(|&&site| call(base + site) & 0xFF != 0).count();
    let lights = || probes::for_test::LIGHTS.map(|read| call(base + read));
    let mut held = Slice { mark: 0, camera: [0.0; 3], angle: 0.0, radius: 221.0 };
    let (mut fogs, mut steps_of_the_water) = (Vec::new(), Vec::new());
    let mut picture = |number: u32| {
        let slice = Slice {
            mark: number as u8,
            camera: [3000.0 + 0.4 * f64::from(number), 500.0, 30.0],
            angle: 0.3 + 3e-5 * f64::from(number),
            radius: 221.0,
        };
        let (before, lit, angle) = (called(), lights(), slice.angle);
        unsafe { slice.made(base) };
        far_sun::for_test::slices(base);
        let new = unsafe { slice.is_what_is_read(base, angle) };
        if new {
            held = slice;
        }
        assert!(unsafe { held.is_what_is_read(base, angle) }, "picture {number}: the slice drawn last or this one");
        far_sun::for_test::flips(base);
        call(base + UPDATE);
        probes::for_test::tables(base);
        far_sun::for_test::draws(base, &object);
        let after = called();
        let probes_ran = after[0] - before[0];
        assert_eq!([1, 2].map(|k| after[k] - before[k]), [probes_ran, 1 - probes_ran]);
        assert_eq!(at_work(&probes::for_test::RESTED), 21 * probes_ran as usize);
        assert_eq!(at_work(&probes::for_test::SMOKE), 5);
        assert_eq!(lights(), lit.map(|list| 1 - list), "the lights turn in every picture");
        fogs.push(fog_rests::chosen());
        let (made, waves) = water::for_test::picture(base, number);
        let [whole, at_rest] = [water::for_test::a_whole_picture(base), water::for_test::a_picture_at_rest()];
        assert_eq!(waves, if made { whole } else { at_rest }, "picture {number}");
        steps_of_the_water.push(made);
        (probes_ran == 1, new, far_sun::for_test::taken())
    };
    let drawn = [Done::Made, Done::Drawn(0), Done::Cleared(None), Done::Drawn(1), Done::Drawn(2), Done::Drawn(3)];
    assert_eq!(picture(1), (true, true, drawn.to_vec()), "the start: two calm seconds");
    long_settled(base, 100.0);
    let pictures: Vec<_> = (2..26).map(&mut picture).collect();
    let rest = [
        Done::Made,
        Done::Drawn(0),
        Done::Cleared(ABOVE),
        Done::Drawn(1),
        Done::Drawn(2),
        Done::Entered(0x1A, 0),
        Done::Raster(0xB),
        Done::Bias([70, 71, 72]),
        Done::Left,
    ];
    for (number, (_, new, done)) in pictures.iter().enumerate() {
        assert_eq!(&done[..], if *new { &drawn[..] } else { &rest[..] }, "picture {number}");
    }
    for ran in [|picture: &(bool, bool, Vec<Done>)| picture.0, |picture: &(bool, bool, Vec<Done>)| picture.1] {
        let runs = pictures.iter().filter(|picture| ran(picture)).count();
        assert!((8..=10).contains(&runs), "{runs} of 24");
    }
    assert!(pictures[3..].iter().all(|(probes, sun, _)| !(*probes && *sun)), "never both in one picture");
    assert_eq!(probes::for_test::budgets(base), [256; 4], "at the console's pace the title keeps its own budgets");
    halved_and_a_picture_after_a_rest(30.0);
    assert!(picture(26).0 && probes::for_test::budgets(base) == [512; 4], "a run after a rest looks after twice as many");
    let next = (27..32).find(|&number| picture(number).0);
    assert!(next.is_some() && probes::for_test::budgets(base) == [256; 4], "{next:?}: and soon after it as many as the title");
    long_settled(base, 100.0);
    let ([yaw, tilt], fov_degrees, place) = view::for_test::STILL;
    view::for_test::looks(base, ([yaw + 5.0, tilt], fov_degrees, place));
    let probes_ran = (32..62).filter(|&number| picture(number).0).count();
    let fogs_at_rest = fogs[fogs.len() - 30..].iter().filter(|&&fog| fog == Fog::Rests).count();
    let as_before = (8..=12).contains(&probes_ran) && (18..=22).contains(&fogs_at_rest);
    assert!(as_before, "{probes_ran} runs of the probes and {fogs_at_rest} rests of the fog in 30 pictures of a view that turned");
    assert_eq!(fogs[0], Fog::Runs, "the start: two calm seconds");
    let at_the_pace = &fogs[1..25];
    let [kept, rested] = [Fog::Keeps, Fog::Rests].map(|what| at_the_pace.iter().filter(|&&fog| fog == what).count());
    assert!((8..=9).contains(&kept) && (14..=16).contains(&rested), "one run in three, always kept: {at_the_pace:?}");
    let told = at_the_pace.windows(2).all(|two| two[1] != Fog::Rests || two[0] != Fog::Runs);
    assert!(told, "a picture is kept before the first that rests: {at_the_pace:?}");
    let steps = steps_of_the_water[1..25].iter().filter(|made| **made).count();
    assert!(steps_of_the_water[0] && (7..=8).contains(&steps), "{steps} steps of the water in 24 pictures of 10 ms");
}

#[test]
fn what_is_kept_by_its_place_on_the_screen_waits_for_the_light_of_a_view_that_turned() {
    let base = a_title();
    let played = beat::for_test::Played::settled(LEVERS.map(|lever| lever.rank), 100.0);
    let (mut now, still) = (played.at, view::for_test::long_still(base));
    let mut state = State { beat: played.beat, rules: played.rules, view: still, ..State::new() };
    let ([mut yaw, tilt], fov_degrees, place) = view::for_test::STILL;
    let [still, turning, settling, after] = [(60, 0.0), (17, 2.0), (15, 0.0), (60, 0.0)].map(|(pictures, degrees_each)| {
        let mut rests = [0; LEVERS.len()];
        for _ in 0..pictures {
            (now, yaw) = (now + Duration::from_millis(10), yaw + degrees_each);
            view::for_test::looks(base, ([yaw, tilt], fov_degrees, place));
            state.beat.begins(now);
            unsafe { state.view.turns(Title(base)) };
            for (lever, rests) in rests.iter_mut().enumerate() {
                let step = state.choose(lever, now, beat::for_test::ON);
                state.rules[lever].did(now, step);
                *rests += u32::from(step == Step::Rest);
            }
        }
        rests
    });
    for (lever, named) in LEVERS.iter().enumerate() {
        let (word, rested) = (named.word, turning[lever] + settling[lever]);
        assert!([still, after].iter().all(|rests| (38..=42).contains(&rests[lever])), "{word}: {still:?} {after:?}");
        let on_the_screen = ["diffuse", "reflections"].contains(&word);
        assert!(if on_the_screen { rested == 0 } else { rested >= 18 }, "{word}: {rested} of 32 at rest");
    }
}

#[test]
fn the_probes_keep_the_pace_unless_told_otherwise_by_word_or_the_first_two_by_number() {
    let values = [None, Some(""), Some("0"), Some("1"), Some(" 1 "), Some("2"), Some("1,2"), Some("2, 1,1"), Some("7,x,2")];
    assert_eq!(unasked() & 0b11, 1, "the probes, and not the sun's far shadows");
    assert_eq!(values.map(asked), [unasked(), 0, 0, 1, 1, 2, 3, 3, 2].map(|levers| (levers, Pace::Consoles)));
    assert_eq!([Some("1,half"), Some("half, 2,1")].map(asked), [1, 3].map(|levers| (levers, Pace::Halved)));
    assert_eq!(asked(Some("half")).0, 0, "a pace alone rests nothing");
    for (lever, named) in LEVERS.iter().enumerate() {
        let word = named.word;
        assert_eq!(asked(Some(&format!("{word}, nothing,"))).0, 1 << lever, "{word}");
        assert!(word != HALVED && word.parse::<usize>().is_err(), "{word}");
        assert_eq!(LEVERS.iter().filter(|other| other.word == word).count(), 1, "{word}");
        assert_eq!(asked(Some(&(lever + 1).to_string())).0, u16::from(lever < NUMBERED.len()) << lever, "{word}");
    }
    let all = LEVERS.map(|lever| lever.word).join(",");
    assert_eq!(asked(Some(&all)).0.count_ones() as usize, LEVERS.len());
    assert!([&all[..], "", "0", " 1, 2,half,"].into_iter().all(|value| unknown(value).is_empty()));
    assert_eq!(unknown("probes, waters,9, far sun"), ["waters", "9", "far sun"]);
}

#[test]
fn what_waits_for_a_view_that_turned_may_be_told_by_word_to_rest_all_the_same() {
    let both = 1 << DIFFUSE | 1 << REFLECTIONS;
    let values = [None, Some(""), Some("0"), Some("1"), Some("reflections"), Some("diffuse, reflections"), Some("probes,fog")];
    assert_eq!(values.map(turning), [0, 0, 0, both, 1 << REFLECTIONS, both, 0]);
    assert_eq!(LEVERS.iter().filter(|lever| lever.of_the_view).count(), 2);
}

#[test]
fn turns_take_the_levers_one_after_the_other() {
    let turns = |placed: u16| [None, Some(0), Some(1), Some(2), Some(3), Some(4)].map(|turn| in_turn(placed, turn));
    assert_eq!(turns(0b11), [0b11, 0b01, 0, 0b10, 0, 0b01]);
    assert_eq!(turns(0b10), [0b10, 0b10, 0, 0b10, 0, 0b10]);
    assert_eq!(turns(0), [0; 6]);
}

#[test]
fn each_lever_may_take_turns_of_its_own_beside_the_others() {
    let mixes: Vec<_> = (0..8u32).map(|turn| those_in(0b111, |lever| turn >> lever & 1 == 0)).collect();
    assert_eq!(mixes, [0b111, 0b110, 0b101, 0b100, 0b011, 0b010, 0b001, 0]);
    assert_eq!(those_in(0b101, |_| true), 0b101);
    assert!((0..LEVERS.len()).all(own_turn), "no COROQ_TURNS names them");
}

#[test]
fn it_tells_once_a_minute_unless_the_switch_was_given() {
    let (mut told, start) = (Told::new(), Instant::now());
    PLACED.fetch_or(0b11, Release);
    let mut steps = NONE;
    steps[PROBES] = Some(Step::Rest);
    let mut picture = |k: u32| told.picture(start + Duration::from_millis(10) * k, 0b01, steps, (0.0, 0.0));
    let said = (0..12_001).filter(|&k| !picture(k).is_empty());
    assert_eq!(said.collect::<Vec<_>>(), [0, 6000, 12_000]);
}

#[test]
fn it_tells_every_ten_seconds_when_asked_how_often_they_ran_and_why() {
    let (mut told, start) = (Told { every: TOLD_EVERY_WHEN_ASKED, ..Told::new() }, Instant::now());
    PLACED.fetch_or(OF_THE_TESTS, Release);
    let step = |k: u32| if k % 2 == 0 { Step::Run(if k < 200 { Why::Calm } else { Why::Due }) } else { Step::Rest };
    let picture = |k: u32| {
        let mut steps = NONE;
        (steps[PROBES], steps[FAR_SUN], steps[FOG]) = (Some(step(k)), Some(Step::Run(Why::Off)), Some(step(k)));
        steps[WATER] = (k >= 500).then_some(if k % 5 < 2 { Step::Run(Why::Due) } else { Step::Rest });
        told.picture(start + Duration::from_millis(10) * k, 0b01, steps, if k % 2 == 0 { (1.5, 1.25) } else { (0.0, 0.0) })
    };
    let lines: Vec<_> = (0..1001).flat_map(picture).collect();
    let [on, probes, sun, fog, water] = &lines[..] else { panic!("{lines:?}") };
    assert!(on.ends_with("from this picture on: the light probes"), "{on}");
    let pace = "the light probes ran 50.0 times a second with the work of 75.0 of the game's own runs (a run has 1.25 budgets \
                at most) in 100.0 pictures a second, and rested in 500 of 1000 pictures";
    assert!(probes.contains(pace) && sun.contains("rested in 0 of 1000 pictures"), "{lines:?}");
    let of_the_fog = "the fog ran 50.0 times a second in 100.0 pictures a second, and rested in 500 of 1000 pictures";
    assert!(fog.contains(of_the_fog), "{fog}");
    let of_the_water = "the waves of the shallow water ran 20.0 times a second in 100.0 pictures a second, and rested in 300 \
                        of 500 pictures";
    assert!(water.contains(of_the_water), "of those that show it: {water}");
    assert!(probes.contains("at their turn 400,") && probes.contains("change of the light 100,"), "{probes}");
    assert_eq!(told.pictures, 1);
    let card = [(0b10, (14.0, 1)), (0, (29.0, 2)), (0b11, (0.0, 0))]
        .map(|(resting, (busy_ms, frames))| (resting, rested_frames::Card { busy_ms, frames }));
    let lines = told.lines(10.0, &card);
    let of_the_card = "the card worked 14.50 ms with nothing at rest (2 pictures), 14.00 ms with the sun's far shadows at \
                       rest (1 pictures)";
    assert!(lines.last().is_some_and(|line| line.contains(of_the_card)), "{lines:?}");
    let many: Vec<_> = (0..20u16).map(|k| (k, rested_frames::Card { busy_ms: 10.0, frames: 1 + u32::from(k) })).collect();
    let line = told.lines(10.0, &many).pop().expect("a line of the card");
    let told_of = [" ms with ", "(20 pictures)", "(12 pictures)"].map(|what| line.matches(what).count());
    assert_eq!(told_of, [MIXES_TOLD, 1, 0], "the mixes with the most pictures: {line}");
}
