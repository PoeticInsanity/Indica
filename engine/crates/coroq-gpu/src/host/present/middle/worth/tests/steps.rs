// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::room::{AT_DLSS_QUALITY, AT_ITS_OWN_SIZE, Drive, Moment, ON_SIX_CORES};
use super::*;

const IN_THE_CALM: Moment = (25.0, 13.0, 27.5, 14.0, 21.0);
const IN_A_FIGHT: Moment = (20.8, 18.1, 41.7, 21.6, 14.0);
const IN_A_HARD_FIGHT: Moment = (22.0, 20.0, 50.0, 23.0, 14.0);
const AT_ITS_WORST: Moment = (26.3, 24.0, 66.7, 27.0, 18.0);
const LOOKS_LIGHTER: Moment = (17.6, 15.2, 35.4, 16.0, 12.0);
const BY_ITS_PROCESSOR: Moment = (33.0, 14.0, 49.0, 15.0, 25.8);
const PAST_THE_CROWD: Moment = (22.0, 12.0, 29.0, 13.0, 17.2);
const IN_A_HITCH: Moment = (25.0, 13.0, 80.0, 14.0, 21.0);
const WITH_DLSS_5: [(Moment, f64); 3] =
    [((24.9, 20.6, 40.4, 21.3, 23.7), 18.7), ((23.0, 17.7, 33.7, 17.8, 21.9), 15.7), ((27.7, 23.5, 44.6, 23.2, 26.4), 20.5)];
const BY_CAR: (Moment, f64) = ((21.9, 20.1, 43.7, 21.6, 14.0), 19.0);
const STANDING: (Moment, f64) = ((20.7, 18.2, 38.2, 18.8, 13.0), 16.3);
const ON_FOOT: (Moment, f64) = ((17.5, 15.2, 34.4, 17.0, 12.0), 14.3);
const FOR_AN_EIGHTH_MORE: (Moment, f64) = ((17.5, 16.0, 31.2, 17.4, 12.0), 12.5);
const NO_LIGHTER_ALONE: (Moment, f64) = ((19.0, 17.1, 35.2, 17.4, 12.0), 14.9);
const WAITS_FOR_THE_GENERATOR: (Moment, f64) = ((17.6, 13.5, 31.4, 14.4, 11.0), 11.4);
const HELD_BY_ITS_THREADS: (Moment, f64) = ((17.6, 11.0, 32.5, 11.8, 13.0), 10.6);
const WAITS_AND_GAINS_LITTLE: (Moment, f64) = ((17.6, 13.5, 34.5, 14.4, 11.0), 13.0);
const WORTH_ITS_STEPS: (Moment, f64) = ((26.2, 19.6, 44.1, 21.2, 18.4), 18.4);
const LIGHTER_AND_NOT_WORTH_THEM: (Moment, f64) = ((20.3, 17.9, 40.3, 19.4, 14.2), 16.8);
const ON_THE_NEXT_STREET: (Moment, f64) = ((21.0, 18.2, 36.0, 19.3, 12.0), 15.6);

fn before(processors: usize) -> Drive {
    let mut drive = Drive::with(processors);
    drive.worth.room = None;
    drive
}

fn enough(processors: usize) -> Drive {
    let mut drive = before(processors);
    drive.worth.by_steps = Steps::Enough;
    drive
}

fn strictly(processors: usize) -> Drive {
    let mut drive = before(processors);
    drive.worth.by_steps = Steps::Strict;
    drive
}

pub(super) fn beside_a_generator(mut drive: Drive) -> Drive {
    (drive.worth.always, drive.worth.beside, drive.worth.by_gain, drive.worth.pictures) = (false, 1, true, 2.0);
    drive
}

fn after_the_calm(mut drive: Drive, (moment, second): (Moment, f64), seconds: f64) -> Drive {
    drive.second_ms = Some(13.0);
    assert!(drive.lives(IN_THE_CALM, 70.0) && drive.changes.len() == 1, "{:?}", drive.changes);
    drive.second_ms = Some(second);
    drive.lives(moment, seconds);
    drive
}

pub(super) fn whatever_it_gives(mut drive: Drive) -> Drive {
    [drive.worth.least_gain, drive.worth.least_gain_alone] = [0.0; 2];
    drive
}

fn both_ways(drive: fn(usize) -> Drive, processors: usize) -> [Drive; 2] {
    [drive(processors), beside_a_generator(drive(processors))]
}

fn always_on(mut drive: Drive) -> Drive {
    let now = drive.now();
    drive.worth.is_only_told(now, true);
    drive
}

fn share(drive: &Drive) -> f64 {
    drive.with_it_ms / drive.ms
}

fn asks(paces: &[Pace], steps: f64, images: f64) -> bool {
    let with = 1e3 / steps;
    Expected { without: images * with / 2.0, with }.lacks(paces) <= 0.0
}

fn lives_at(drive: &mut Drive, steps: f64, seconds: f64) -> bool {
    let with = 1e3 / steps;
    let (card, alone) = (with / 2.05, with - (0.25 * with).min(7.5));
    drive.second_ms = Some(card);
    drive.lives((alone, 0.93 * card, with, card, alone / 1.05), seconds)
}

fn is_let_in(least: u32, (on, slowed): (bool, bool), steps: f64, images: f64) -> bool {
    let (mut worth, with) = (Worth::new(), 1e3 / steps);
    (worth.by_steps, worth.least_steps) = (Steps::Enough, least);
    worth.verdict = if on { Verdict::Pays } else { Verdict::Unknown };
    worth.slowed_at = slowed.then(Instant::now);
    !worth.is_slow(Expected { without: images * with / 2.0, with })
}

#[test]
fn it_leaves_the_title_the_steps_the_player_chose_and_a_few_less_for_many_images() {
    assert_eq!((middle_image::STEPS_LEFT[0], Worth::new().least_steps), (24, 24), "as before the choice was given");
    for least in middle_image::STEPS_LEFT {
        let steps = f64::from(least);
        for images in [0.9, 1.0, 1.12, 1.3, 1.5] {
            let (more, many) = (images >= 1.1, images >= 1.15);
            let table = [
                ((true, false), [(-3.0, false), (-2.0, many), (0.0, more), (2.0, more), (3.0, true), (30.0, true)]),
                ((false, false), [(-3.0, false), (-2.0, many), (0.0, many), (2.0, many), (3.0, true), (30.0, true)]),
                ((false, true), [(-2.0, false), (-1.0, false), (0.0, many), (4.0, many), (5.0, true), (30.0, true)]),
            ];
            for (state, bounds) in table {
                for (more, taken) in bounds {
                    assert_eq!(is_let_in(least, state, steps + more, images), taken, "{least} {state:?}: {more:+} {images}");
                }
            }
        }
    }
    assert!(is_let_in(24, (true, false), 20.0, 1.95), "the title alone would not go faster");
}

#[test]
fn whatever_the_player_chose_it_goes_under_it_and_is_back_past_it() {
    for least in middle_image::STEPS_LEFT {
        for mut drive in both_ways(enough, 32) {
            drive.worth.least_steps = least;
            let steps = f64::from(least);
            assert!(lives_at(&mut drive, steps + 8.0, 80.0), "{least}: {:?}", drive.changes);
            assert!(lives_at(&mut drive, steps + 0.6, 80.0) && drive.changes.len() == 1, "{least}: {:?}", drive.changes);
            assert!(!lives_at(&mut drive, steps - 3.0, 12.0), "{least}: {:?}", drive.changes);
            assert_eq!(drive.worth.verdict, Verdict::TooFewSteps, "{least}");
            assert!(!lives_at(&mut drive, steps - 1.0, 30.0), "{least}, not yet: {:?}", drive.changes);
            assert!(lives_at(&mut drive, steps + 8.0, 30.0), "{least}: {:?}", drive.changes);
            assert_eq!(drive.changes.len(), 3, "{least}: {:?}", drive.changes);
        }
    }
}

fn is_tried_no_sooner_than_it_should(drive: &Drive) {
    let comes: Vec<f64> = drive.changes.iter().filter(|(_, comes)| *comes).map(|(at, _)| *at).collect();
    let apart = |least: f64| comes.windows(2).all(|two| two[1] - two[0] >= least);
    let so = if drive.worth.has_to_be_worth_it() { comes.len() <= 3 && apart(60.0) } else { comes.len() == 1 };
    assert!(so, "{:?}", drive.changes);
}

#[test]
fn just_above_the_steps_chosen_it_stays_only_for_more_images() {
    for least in [20, 24, 30] {
        for mut drive in both_ways(enough, 32) {
            let steps = f64::from(least);
            drive.worth.least_steps = least;
            assert!(lives_at(&mut drive, steps + 8.0, 80.0), "{least}: {:?}", drive.changes);
            assert!(lives_at(&mut drive, steps + 1.0, 60.0) && drive.changes.len() == 1, "{least}: {:?}", drive.changes);
            let with = 1e3 / (steps + 1.0);
            let for_nothing: Moment = (0.5 * with, 0.45 * with, with, 0.5 * with, 0.3 * with);
            drive.second_ms = Some(0.47 * with);
            assert!(!drive.lives(for_nothing, 9.0), "{least}: {:?}", drive.changes);
            assert_eq!(drive.worth.verdict, Verdict::TooFewSteps, "{least}");
            assert!(!drive.lives(for_nothing, 200.0), "{least}: {:?}", drive.changes);
            is_tried_no_sooner_than_it_should(&drive);
            assert!(lives_at(&mut drive, steps + 8.0, 40.0), "{least}: {:?}", drive.changes);
        }
    }
}

#[test]
fn with_dlss_5_it_leaves_the_title_the_same_steps_and_what_the_model_takes_counts() {
    const MODEL_MS: f64 = 3.4;
    let heavier = |model: f64| -> (Moment, f64) { ((30.0, 24.0, 44.8 + model, 24.6, 28.5), 20.0 + model) };
    let plays = |drive: &mut Drive, (moment, second): (Moment, f64), seconds: f64| {
        drive.second_ms = Some(second);
        drive.lives(moment, seconds)
    };
    for beside in [false, true] {
        let in_the_game = || {
            let mut drive = if beside { beside_a_generator(enough(32)) } else { enough(32) };
            assert!(WITH_DLSS_5.into_iter().all(|moment| plays(&mut drive, moment, 60.0)), "{:?}", drive.changes);
            assert!(drive.changes.len() == 1 || (!beside && drive.changes.len() == 3), "{:?}", drive.changes);
            drive
        };
        assert!(plays(&mut in_the_game(), heavier(0.0), 60.0), "22 steps for a third more images");
        let mut drive = in_the_game();
        assert!(!plays(&mut drive, heavier(MODEL_MS), 6.0), "21 steps: {:?}", drive.changes);
        assert_eq!(drive.worth.verdict, Verdict::TooFewSteps);
        let mut drive = in_the_game();
        let now = drive.now();
        drive.worth.leaves_at_least(now, 30);
        assert!(!plays(&mut drive, WITH_DLSS_5[0], 6.0), "the player asked for 30: {:?}", drive.changes);
        assert_eq!(drive.worth.verdict, Verdict::TooFewSteps);
    }
}

#[test]
fn beside_a_generator_it_goes_where_it_takes_half_the_steps_for_next_to_nothing() {
    for (scene, verdict) in [(BY_CAR, Verdict::TooFewSteps), (STANDING, Verdict::TooFewSteps), (ON_FOOT, Verdict::AddsTooLittle)] {
        let mut drive = after_the_calm(beside_a_generator(enough(32)), scene, 14.0);
        assert!(!drive.worth.on() && drive.worth.verdict == verdict, "{scene:?}: {:?} {:?}", drive.worth.verdict, drive.changes);
        assert!(!drive.lives(scene.0, 40.0) && drive.changes.len() == 2, "{scene:?}: {:?}", drive.changes);
    }
    let mut waits = beside_a_generator(enough(32));
    waits.second_ms = Some(WAITS_AND_GAINS_LITTLE.1);
    assert!(!waits.lives(WAITS_AND_GAINS_LITTLE.0, 60.0) && waits.changes.len() == 2, "{:?}", waits.changes);
    let kept = after_the_calm(whatever_it_gives(beside_a_generator(enough(32))), ON_FOOT, 300.0);
    assert!(kept.worth.on() && kept.changes.len() == 1, "for 1.7 % more images: {:?}", kept.changes);
}

#[test]
fn beside_a_generator_it_is_tried_again_after_one_then_two_then_four_minutes() {
    let mut drive = beside_a_generator(enough(32));
    drive.second_ms = Some(ON_FOOT.1);
    drive.lives(ON_FOOT.0, 780.0);
    let away: Vec<f64> = drive.changes.windows(2).filter(|two| !two[0].1).map(|two| two[1].0 - two[0].0).collect();
    assert_eq!(away.len(), 4, "{:?}", drive.changes);
    assert!(away.iter().zip([60.0, 120.0, 240.0, 240.0]).all(|(away, least)| (least..least + 8.0).contains(away)), "{away:?}");
    assert!(share(&drive) < 0.1, "{} {:?}", share(&drive), drive.changes);
    let remembers = |beside: bool, gain: f64| {
        let mut worth = if beside { beside_a_generator(enough(32)) } else { enough(32) }.worth;
        ([worth.least_gain, worth.least_gain_alone], worth.in_vain) = ([gain; 2], 1);
        worth.remembers_for()
    };
    let asked = [(true, 0.05), (true, 0.0), (false, 0.1), (false, 0.0)];
    assert_eq!(asked.map(|(beside, gain)| remembers(beside, gain).as_secs()), [60, 240, 60, 240]);
}

#[test]
fn beside_a_generator_it_is_tried_at_once_where_the_title_s_pace_changes_and_once_a_minute_at_most() {
    let mut drive = after_the_calm(beside_a_generator(enough(32)), ON_FOOT, 20.0);
    assert!(!drive.worth.on() && drive.changes.len() == 2, "{:?}", drive.changes);
    let ((alone, card_alone, with, card, update), second) = ON_FOOT;
    drive.second_ms = Some(1.1 * second);
    assert!(!drive.lives((1.1 * alone, 1.1 * card_alone, 1.1 * with, 1.1 * card, update), 10.0), "a tenth slower: {:?}", drive.changes);
    drive.second_ms = Some(ON_THE_NEXT_STREET.1);
    assert!(!drive.lives(ON_THE_NEXT_STREET.0, 2.5), "not for two seconds: {:?}", drive.changes);
    assert!(drive.lives(ON_THE_NEXT_STREET.0, 4.0), "{:?}", drive.changes);
    assert!(drive.lives(ON_THE_NEXT_STREET.0, 300.0) && drive.changes.len() == 3, "{:?}", drive.changes);
    let mut soon = beside_a_generator(enough(32));
    soon.second_ms = Some(ON_FOOT.1);
    assert!(!soon.lives(ON_FOOT.0, 20.0) && soon.changes.len() == 2, "{:?}", soon.changes);
    soon.second_ms = Some(ON_THE_NEXT_STREET.1);
    soon.lives(ON_THE_NEXT_STREET.0, 60.0);
    let apart = soon.changes[2].0 - soon.changes[0].0;
    assert!(soon.worth.on() && (60.0..64.0).contains(&apart), "{apart} {:?}", soon.changes);
}

#[test]
fn beside_a_generator_what_the_title_waited_in_a_calm_does_not_keep_it_in_the_fight_that_follows() {
    let mut drive = beside_a_generator(enough(32));
    drive.second_ms = Some(WAITS_FOR_THE_GENERATOR.1);
    assert!(drive.lives(WAITS_FOR_THE_GENERATOR.0, 70.0) && drive.changes.len() == 1, "{:?}", drive.changes);
    drive.second_ms = Some(BY_CAR.1);
    assert!(!drive.lives(BY_CAR.0, 6.0) && drive.worth.verdict == Verdict::TooFewSteps, "{:?}", drive.changes);
}

#[test]
fn beside_a_generator_a_scene_that_grows_lighter_once_it_came_does_not_keep_it_for_next_to_nothing() {
    for dice in (1..=12).map(|k| 7 * k) {
        let mut drive = beside_a_generator(enough(32));
        (drive.dice, drive.second_ms) = (dice, Some(WORTH_ITS_STEPS.1));
        while !drive.worth.on() && drive.ms < 2e4 {
            drive.lives(WORTH_ITS_STEPS.0, 0.1);
        }
        assert!(drive.lives(WORTH_ITS_STEPS.0, 1.5), "{dice}: {:?}", drive.changes);
        drive.second_ms = Some(LIGHTER_AND_NOT_WORTH_THEM.1);
        assert!(!drive.lives(LIGHTER_AND_NOT_WORTH_THEM.0, 12.0), "for 1 % more images: {dice} {:?}", drive.changes);
    }
}

#[test]
fn beside_a_generator_it_stays_for_a_twelfth_more_images() {
    let on_every_core = [FOR_AN_EIGHTH_MORE, NO_LIGHTER_ALONE, WAITS_FOR_THE_GENERATOR].map(|known| (known, 32));
    for ((moment, second), processors) in on_every_core.into_iter().chain([(HELD_BY_ITS_THREADS, 12)]) {
        let mut anew = beside_a_generator(enough(processors));
        anew.second_ms = Some(second);
        assert!(anew.lives(moment, 600.0) && anew.changes.len() == 1, "{moment:?}: {:?}", anew.changes);
    }
    let six = [enough(12), whatever_it_gives(enough(12))].map(|drive| {
        let mut six = beside_a_generator(drive);
        six.goes_through(&ON_SIX_CORES);
        (six.changes, six.with_it_ms / six.ms)
    });
    assert!(six[0].1 > 0.97 && six[0] == six[1], "{six:?}");
}

#[test]
fn each_gain_asked_counts_where_it_is_asked_and_the_one_of_a_generator_never_under_the_steps_that_leave_it_free() {
    for scene in [BY_CAR, STANDING, ON_FOOT, FOR_AN_EIGHTH_MORE] {
        let asks = |beside: f64, alone: f64| {
            let mut drive = enough(32);
            [drive.worth.least_gain, drive.worth.least_gain_alone] = [beside, alone];
            drive
        };
        let same = [asks(0.05, 0.1), asks(0.0, 0.1)].map(|drive| after_the_calm(drive, scene, 300.0));
        assert_eq!((&same[0].changes, share(&same[0])), (&same[1].changes, share(&same[1])), "{scene:?}, without a generator");
        let same = [asks(0.05, 0.1), asks(0.05, 0.0)].map(|drive| after_the_calm(beside_a_generator(drive), scene, 300.0));
        assert_eq!((&same[0].changes, share(&same[0])), (&same[1].changes, share(&same[1])), "{scene:?}, beside a generator");
        if scene.0.2 > 1e3 / 27.0 + JUST_PAST_MS {
            let beside = [enough(32), whatever_it_gives(enough(32))].map(beside_a_generator);
            let [weighed, not] = beside.map(|drive| after_the_calm(drive, scene, 40.0));
            assert_eq!((&weighed.changes, share(&weighed)), (&not.changes, share(&not)), "{scene:?}, beside a generator");
        }
    }
}

fn gives(step: f64, images: f64) -> (Moment, f64) {
    let alone = images * step / 2.0;
    ((alone, 0.97 * alone, step, 1.05 * alone, 0.4 * alone), 0.97 * step - 1.05 * alone)
}

#[test]
fn without_a_generator_it_stays_only_for_eighteen_more_images_in_a_hundred_whatever_the_steps() {
    for step in [18.0, 22.0, 25.0, 28.0, 33.0, 36.0, 38.0, 41.0] {
        let kept = after_the_calm(enough(32), gives(step, 1.28), 120.0);
        assert!(kept.worth.on() && kept.changes.len() == 1, "{step}: {:?}", kept.changes);
        let left = after_the_calm(enough(32), gives(step, 1.14), 16.0);
        assert!(!left.worth.on() && left.changes.len() == 2, "{step}: {:?}", left.changes);
        let mut left = after_the_calm(enough(32), gives(step, 1.04), 16.0);
        assert!(!left.worth.on() && left.changes.len() == 2, "{step}: {:?}", left.changes);
        let (after, too_few) = (left.changes[1].0 - 70.0, step > 1e3 / 27.0);
        let [soonest, latest] = if too_few { [2.0, 4.0] } else { [8.0, 12.0] };
        assert!(soonest <= after && after <= latest, "{step}: {:?}", left.changes);
        assert_eq!(left.worth.verdict, if too_few { Verdict::TooFewSteps } else { Verdict::AddsTooLittle }, "{step}");
        let (scene, second) = gives(step, 1.04);
        left.second_ms = Some(second);
        assert!(!left.lives(scene, 284.0), "{step}: {:?}", left.changes);
        is_tried_no_sooner_than_it_should(&left);
        let old = after_the_calm(whatever_it_gives(enough(32)), gives(step, 1.04), 120.0);
        assert_eq!(old.worth.on(), step <= 1e3 / 27.0, "as before, with none asked: {step} {:?}", old.changes);
    }
}

#[test]
fn it_comes_for_more_than_it_stays_for_and_waits_ten_seconds_at_least() {
    let told = |on: bool, images: f64| {
        let (mut drive, step) = (enough(32), 30.0);
        drive.worth.verdict = if on { Verdict::Pays } else { Verdict::Unknown };
        let (alone, second_of_first) = (images * step / 2.0, 0.8);
        let first = if on { alone / OF_THE_CARD_ALONE } else { step * OF_THE_CARD_ALONE / (1.0 + second_of_first) };
        let mut little = false;
        for _ in 0..800 {
            drive.ms += 20.0;
            let now = drive.now();
            drive.worth.steps.add(now, if on { step } else { alone });
            drive.worth.firsts.add(now, first);
            drive.worth.renders.add(now, 1.0);
            drive.worth.update_waits.add(now, if on { step } else { alone });
            little = drive.worth.adds_too_little(now);
        }
        little
    };
    assert_eq!([1.17, 1.185, 1.215, 1.23].map(|images| told(true, images)), [true, false, false, false], "to stay");
    assert_eq!([1.17, 1.185, 1.215, 1.23].map(|images| told(false, images)), [true, true, true, false], "to come");
    for (scene, second) in [gives(30.0, 1.04), gives(36.0, 1.04)] {
        let mut drive = after_the_calm(enough(32), (scene, second), 16.0);
        let gone = drive.changes[1].0;
        drive.second_ms = Some(13.0);
        assert!(drive.lives(IN_THE_CALM, 30.0), "{:?}", drive.changes);
        assert!(drive.changes[2].0 - gone >= 10.0, "{:?}", drive.changes);
    }
}

#[test]
fn the_log_gives_the_figures_it_was_judged_by_and_what_was_learned_only_where_it_counted() {
    let judged = |drive: &mut Drive, verdict| {
        let now = drive.now();
        drive.worth.judged_on(now, verdict).map(|judged_on| (judged_on.expected.images(), judged_on.learned.is_some()))
    };
    let mut drive = after_the_calm(enough(32), gives(30.0, 1.28), 20.0);
    drive.worth.beside_its_image = 1.05;
    let (images, learned) = judged(&mut drive, Verdict::Pays).unwrap();
    assert!((1.2..1.35).contains(&images) && learned, "{images}");
    let (steps, learned) = judged(&mut drive, Verdict::TooFewSteps).unwrap();
    assert!((steps - images).abs() < 0.03 && learned, "{steps} of {images}");
    drive.worth.least_steps = 40;
    let (fewer, learned) = judged(&mut drive, Verdict::TooFewSteps).unwrap();
    assert!(fewer < images && !learned, "under the steps chosen: {fewer} of {images}");
    assert_eq!([Verdict::ScreenFed, Verdict::LimitFed, Verdict::CardShort].map(|verdict| judged(&mut drive, verdict)), [None; 3]);
    let mut drive = after_the_calm(beside_a_generator(enough(32)), WORTH_ITS_STEPS, 5.0);
    let learned = judged(&mut drive, Verdict::TooFewSteps).is_some_and(|(_, learned)| learned);
    assert!(learned, "beside a generator it counts for both");
    let mut drive = after_the_calm(whatever_it_gives(enough(32)), gives(30.0, 1.18), 20.0);
    assert_eq!(judged(&mut drive, Verdict::Pays), None, "as before, with none asked");
}

#[test]
fn turned_on_it_stays_whatever_it_gives() {
    for (scene, second) in [ON_FOOT, BY_CAR, gives(30.0, 0.9), gives(44.0, 0.9)] {
        let mut drive = always_on(enough(32));
        drive.second_ms = Some(second);
        assert!(drive.lives(scene, 120.0) && drive.changes.is_empty(), "{scene:?}: {:?}", drive.changes);
    }
}

#[test]
fn the_least_gain_is_a_percentage_and_none_brings_back_what_was_done_before() {
    let gain = |said| taken(GAIN_ALONE_SWITCH, said, gain_by, "a number of percent");
    assert_eq!([None, Some(""), Some("some"), Some("10%"), Some("-1"), Some("51")].map(gain), [None; 6]);
    assert_eq!([Some("0"), Some(" 8 "), Some("12.5")].map(gain), [Some(0.0), Some(0.08), Some(0.125)]);
}

#[test]
fn a_choice_made_while_the_game_runs_is_followed_within_seconds() {
    let mut drive = enough(32);
    assert!(lives_at(&mut drive, 32.0, 80.0), "{:?}", drive.changes);
    let picks = |drive: &mut Drive, least: u32| {
        let now = drive.now();
        drive.worth.leaves_at_least(now, least);
    };
    picks(&mut drive, 30);
    assert!(lives_at(&mut drive, 32.0, 30.0) && drive.changes.len() == 1, "{:?}", drive.changes);
    picks(&mut drive, 40);
    assert!(!lives_at(&mut drive, 32.0, 10.0), "{:?}", drive.changes);
    assert_eq!(drive.worth.verdict, Verdict::TooFewSteps);
    assert!(!lives_at(&mut drive, 32.0, 30.0), "{:?}", drive.changes);
    picks(&mut drive, 20);
    assert!(lives_at(&mut drive, 32.0, 12.0), "it does not wait for the time it was to stay away: {:?}", drive.changes);
}

#[test]
fn strictly_the_fewer_steps_it_leaves_the_more_images_it_has_to_add() {
    let comes = [(41.0, 1.0), (39.0, 1.15), (31.0, 1.15), (29.0, 1.2), (24.5, 1.2)];
    let does_not = [(39.0, 1.14), (31.0, 1.1), (29.0, 1.19), (24.5, 1.15), (23.5, 1.3), (20.0, 1.6)];
    assert!(comes.into_iter().all(|(steps, images)| asks(COMES_AT_STRICTLY, steps, images)));
    assert!(does_not.into_iter().all(|(steps, images)| !asks(COMES_AT_STRICTLY, steps, images)));
    for steps in [23.0, 24.5, 28.0, 31.0, 35.0, 39.0, 41.0, 60.0] {
        for images in [0.9, 1.0, 1.05, 1.1, 1.15, 1.2, 1.4] {
            let come_and_gone = asks(COMES_AT_STRICTLY, steps, images) && !asks(STAYS_AT_STRICTLY, steps, images);
            assert!(!come_and_gone, "{steps} {images}");
        }
    }
    assert!(!asks(STAYS_AT_STRICTLY, 24.0, 1.0) && !asks(STAYS_AT_STRICTLY, 15.0, 1.5));
}

#[test]
fn above_twenty_eight_steps_only_the_gain_asked_decides_otherwise_than_before() {
    let steady = |moments: &[Moment]| moments.iter().copied().filter(|moment| moment.2 <= 1e3 / 28.0).collect::<Vec<_>>();
    let drives = [(ON_SIX_CORES[..26].to_vec(), 12), (AT_DLSS_QUALITY.to_vec(), 32), (steady(&AT_ITS_OWN_SIZE), 32)];
    for (moments, processors) in &drives {
        let (mut old, mut new) = (before(*processors), whatever_it_gives(enough(*processors)));
        assert_eq!(old.goes_through(moments), new.goes_through(moments));
        assert_eq!((&old.changes, share(&old)), (&new.changes, share(&new)), "{processors}");
    }
    let mut beside = beside_a_generator(enough(12));
    beside.goes_through(&ON_SIX_CORES);
    assert!(share(&beside) > 0.9 && beside.changes.len() == 1, "{} {:?}", share(&beside), beside.changes);
    let mut full = whatever_it_gives(enough(32));
    full.goes_through(&AT_ITS_OWN_SIZE);
    assert!(share(&full) > 0.7 && full.changes.len() <= 5, "{} {:?}", share(&full), full.changes);
    let mut weighed = enough(32);
    let images = weighed.goes_through(&AT_ITS_OWN_SIZE);
    assert!(share(&weighed) < 0.05 && images > 0.995, "{} {images} {:?}", share(&weighed), weighed.changes);
    let mut six = enough(12);
    let images = six.goes_through(&ON_SIX_CORES);
    assert!(share(&six) > 0.9 && images > 1.25, "{} {images} {:?}", share(&six), six.changes);
    for (moments, processors) in [(&SIX_CORES, 12), (&EIGHT_CORES, 16)] {
        let [mut old, mut new] = [Played::always(SECOND), Played::always(SECOND)];
        (new.worth.by_steps, new.worth.slower_alone) = (Steps::Enough, slower_alone(processors));
        assert_eq!(old.plays_what_was_measured(moments), new.plays_what_was_measured(moments));
        assert_eq!(old.changes, new.changes);
    }
}

#[test]
fn strictly_it_comes_once_and_stays_on_six_and_eight_cores() {
    for drive in [&ON_SIX_CORES[..], &ON_SIX_CORES[26..]] {
        let mut six = strictly(12);
        let images = six.goes_through(drive);
        assert_eq!(six.changes.len(), 1, "{:?}", six.changes);
        assert!(share(&six) > 0.95 && images > 1.2, "{} {images}", share(&six));
    }
    for (moments, processors) in [(&SIX_CORES, 12), (&EIGHT_CORES, 16)] {
        let mut played = Played::always(SECOND);
        (played.worth.by_steps, played.worth.slower_alone) = (Steps::Strict, slower_alone(processors));
        let shown = played.plays_what_was_measured(moments);
        assert!(shown > 0.9 && played.changes.len() <= 3, "{processors}: {shown} {:?}", played.changes);
    }
}

#[test]
fn on_the_heaviest_road_of_six_cores_it_only_goes_where_it_gives_too_little() {
    let mut old = before(12);
    let all = old.goes_through(&ON_SIX_CORES);
    let mut six = enough(12);
    let images = six.goes_through(&ON_SIX_CORES);
    eprintln!("MEASURE six cores: before {all} {}, enough {images} {} {:?}", share(&old), share(&six), six.changes);
    assert!(six.changes.len() <= 5 && share(&six) > 0.92 && images > 1.25, "{} {images} {:?}", share(&six), six.changes);
}

#[test]
fn strictly_it_stays_only_above_forty_steps_where_the_card_is_full() {
    let mut old = before(32);
    old.goes_through(&AT_ITS_OWN_SIZE);
    assert!(share(&old) > 0.9, "{} {:?}", share(&old), old.changes);
    let mut new = strictly(32);
    let images = new.goes_through(&AT_ITS_OWN_SIZE);
    assert!(share(&new) < 0.05 && images > 0.99, "{} {images} {:?}", share(&new), new.changes);
    let (in_town, by_night) = AT_DLSS_QUALITY.split_at(26);
    let slow: Vec<Moment> = in_town.iter().copied().filter(|moment| moment.2 > 27.5).chain(by_night.iter().copied()).collect();
    let mut new = strictly(32);
    let images = new.goes_through(&slow);
    assert!(share(&new) < 0.1 && images > 0.98, "{} {images} {:?}", share(&new), new.changes);
}

#[test]
fn strictly_it_never_comes_in_a_fight_that_fills_the_card() {
    for mut drive in both_ways(strictly, 32) {
        assert!(!drive.lives(IN_A_FIGHT, 300.0), "{:?}", drive.changes);
        assert_eq!((drive.changes.len(), drive.worth.verdict), (0, Verdict::TooFewSteps));
    }
    assert!(before(32).lives(IN_A_FIGHT, 300.0), "half the steps for as many images");
}

#[test]
fn it_goes_within_four_seconds_of_a_sudden_fight() {
    let softer = [(enough as fn(usize) -> Drive, IN_A_HARD_FIGHT), (strictly, IN_A_FIGHT)];
    for (drive, fight) in softer.into_iter().chain([(enough as fn(usize) -> Drive, AT_ITS_WORST), (strictly, AT_ITS_WORST)]) {
        for mut drive in both_ways(drive, 32) {
            assert!(drive.lives(IN_THE_CALM, 70.0), "{:?}", drive.changes);
            assert!(!drive.lives(fight, 4.0), "{fight:?} {:?}", drive.changes);
            assert_eq!(drive.worth.verdict, Verdict::TooFewSteps);
            assert!(!drive.lives(fight, 200.0) && drive.changes.len() == 2, "{:?}", drive.changes);
        }
    }
    let mut old = before(32);
    old.lives(IN_THE_CALM, 70.0);
    assert!(old.lives(IN_A_HARD_FIGHT, 10.0), "{:?}", old.changes);
    old.lives(IN_A_HARD_FIGHT, 194.0);
    assert!(old.changes.len() > 2, "it came back into the same fight: {:?}", old.changes);
}

#[test]
fn it_is_back_after_the_fight_and_not_between_its_blows() {
    for (drive, fight) in [(enough as fn(usize) -> Drive, IN_A_HARD_FIGHT), (strictly, IN_A_FIGHT)] {
        for mut drive in both_ways(drive, 32) {
            drive.lives(IN_THE_CALM, 70.0);
            drive.lives(fight, 60.0);
            assert_eq!(drive.changes.len(), 2, "{:?}", drive.changes);
            assert!(drive.lives(IN_THE_CALM, 12.0), "{:?}", drive.changes);
            let (before_it, since) = (drive.changes.len(), drive.ms);
            for _ in 0..20 {
                drive.lives(fight, 10.0);
                drive.lives(IN_THE_CALM, 10.0);
            }
            let changes = drive.changes.len() - before_it;
            let most = if drive.worth.has_to_be_worth_it() { 15 } else { 10 };
            assert!(changes <= most, "{changes} in {} s: {:?}", (drive.ms - since) / 1e3, drive.changes);
        }
    }
}

#[test]
fn what_it_cost_is_remembered_so_it_is_not_tried_again_for_the_same() {
    let mut drive = strictly(32);
    drive.lives(LOOKS_LIGHTER, 200.0);
    assert_eq!(drive.changes.len(), 2, "it comes once, and sees what it costs: {:?}", drive.changes);
    assert!(drive.changes[1].0 - drive.changes[0].0 < 6.0, "{:?}", drive.changes);
    drive.lives(LOOKS_LIGHTER, 1000.0);
    assert!(drive.changes.len() <= 12 && share(&drive) < 0.03, "{:?}", drive.changes);
    let mut old = before(32);
    old.lives(LOOKS_LIGHTER, 1200.0);
    assert!(share(&old) > share(&drive), "{} {}", share(&old), share(&drive));
}

#[test]
fn what_it_costs_the_processor_is_remembered_too() {
    for mut drive in both_ways(enough, 12).into_iter().chain(both_ways(strictly, 12)) {
        drive.second_ms = Some(10.0);
        drive.lives(BY_ITS_PROCESSOR, 200.0);
        is_tried_no_sooner_than_it_should(&drive);
        assert!(drive.changes[1].0 - drive.changes[0].0 < 10.0, "{:?}", drive.changes);
        assert_eq!(drive.worth.verdict, Verdict::TooFewSteps);
        let soon = if drive.worth.has_to_be_worth_it() { 65.0 } else { 25.0 };
        assert!(drive.lives(PAST_THE_CROWD, soon), "less is asked of the processor, and it is back: {:?}", drive.changes);
    }
}

#[test]
fn a_hitch_of_two_seconds_does_not_take_it_away_and_a_longer_one_not_for_long() {
    for processors in [12, 16, 32] {
        for mut drive in both_ways(enough, processors).into_iter().chain(both_ways(strictly, processors)) {
            drive.second_ms = Some(13.0);
            assert!(drive.lives(IN_THE_CALM, 80.0), "{:?}", drive.changes);
            assert!(drive.lives(IN_A_HITCH, 2.0) && drive.lives(IN_THE_CALM, 80.0), "{:?}", drive.changes);
            assert_eq!(drive.changes.len(), 1, "{processors}: {:?}", drive.changes);
            assert!(!drive.lives(IN_A_HITCH, 5.0), "{:?}", drive.changes);
            assert!(drive.lives(IN_THE_CALM, 14.0), "{processors}: {:?}", drive.changes);
        }
    }
}

#[test]
fn a_step_that_waits_for_the_screen_is_on_the_right_side_of_the_bounds() {
    let on_the_right_side = |paces: &[Pace], hertz: f64, refreshes: f64, images: f64| {
        let with = refreshes * 1e3 / hertz + 0.1;
        assert!(Expected { without: 1.001 * images * with / 2.0, with }.lacks(paces) <= 0.0, "{refreshes} of {hertz} Hz");
    };
    let exactly = [(24, 48.0, 2.0), (24, 120.0, 5.0), (30, 60.0, 2.0), (30, 120.0, 4.0), (40, 120.0, 3.0)];
    let just_above = [(28, 60.0, 2.0), (28, 144.0, 5.0), (35, 144.0, 4.0)];
    for (steps, hertz, refreshes) in exactly.into_iter().chain(just_above) {
        on_the_right_side(&[Pace::of(steps, 0.0)], hertz, refreshes, 1.0);
    }
    for (hertz, refreshes, images) in [(60.0, 2.0, 1.15), (48.0, 2.0, 1.2), (120.0, 3.0, 1.0), (144.0, 6.0, 1.2), (240.0, 10.0, 1.2)] {
        on_the_right_side(COMES_AT_STRICTLY, hertz, refreshes, images);
    }
    for (hertz, refreshes, images) in [(144.0, 4.0, 1.0), (240.0, 11.0, 1.1)] {
        on_the_right_side(STAYS_AT_STRICTLY, hertz, refreshes, images);
    }
}

#[test]
fn it_does_not_come_and_go_at_any_of_its_bounds() {
    for step in [24.0, 25.5, 28.0, 30.0, 34.0, 35.8, 37.0, 39.0, 42.0, 44.0, 46.0, 48.0] {
        for images in [0.95, 1.0, 1.05, 1.1, 1.15, 1.2, 1.25, 1.3, 1.5] {
            let alone: f64 = images * step / 2.0;
            let card = alone.min(step / 2.05);
            for mut drive in [enough(32), strictly(32)] {
                drive.lives((alone, 0.93 * card, step, card, alone / 1.05), 300.0);
                assert!(drive.changes.len() <= 9, "{:?} {step} {images}: {:?}", drive.worth.by_steps, drive.changes);
            }
        }
    }
}

#[test]
fn a_pc_that_is_as_slow_without_it_keeps_it() {
    for mut drive in [enough(12), strictly(12)] {
        assert!(drive.lives((46.0, 20.0, 47.0, 21.0, 38.0), 120.0), "{:?}", drive.changes);
        assert_eq!(drive.changes.len(), 1, "{:?}", drive.changes);
    }
}

#[test]
fn strictly_a_title_held_by_a_limit_says_the_limit() {
    let mut drive = strictly(32);
    drive.worth.least = [16.7, 33.4];
    assert!(!drive.lives((16.7, 9.0, 33.4, 10.0, 8.0), 120.0), "{:?}", drive.changes);
    assert_eq!(drive.worth.verdict, Verdict::LimitFed);
}

#[test]
fn always_on_it_is_told_where_it_costs_the_steps_auto_would_not_let_it_take() {
    for (drive, fight) in [(enough as fn(usize) -> Drive, IN_A_HARD_FIGHT), (strictly, IN_A_FIGHT)] {
        let mut drive = always_on(drive(32));
        drive.lives(IN_THE_CALM, 60.0);
        assert!(drive.worth.on() && !drive.worth.costs_steps);
        drive.lives(fight, 8.0);
        assert!(drive.worth.on() && drive.worth.costs_steps, "it stays, and says so");
        drive.lives(IN_THE_CALM, 8.0);
        assert!(!drive.worth.costs_steps);
        drive.lives(fight, 8.0);
        let now = drive.now();
        drive.worth.held_by_another(now);
        assert!(!drive.worth.costs_steps, "it is not shown any more");
        assert_eq!((drive.changes.as_slice(), share(&drive)), (&[][..], 1.0));
    }
    let [mut full, mut told] = [always_on(enough(32)), always_on(strictly(32))];
    full.goes_through(&AT_ITS_OWN_SIZE);
    told.goes_through(&AT_ITS_OWN_SIZE);
    assert_eq!([full.worth.costs_steps, told.worth.costs_steps], [false, true], "Auto would leave it on, or not");
    let mut six = always_on(strictly(12));
    for moment in ON_SIX_CORES {
        six.lives(moment, 5.0);
        assert!(!six.worth.costs_steps, "{moment:?}");
    }
    let mut beside = always_on(beside_a_generator(strictly(32)));
    beside.lives(IN_A_FIGHT, 10.0);
    assert!(beside.worth.costs_steps);
    let now = beside.now();
    beside.worth.is_only_told(now, false);
    assert!(!beside.worth.on() && !beside.worth.costs_steps, "weighed again, from the start");
}

#[test]
fn it_takes_more_than_it_adds_under_a_third_more_images_or_a_fifth_with_a_generator() {
    let more = |images: f64, pictures: f64| {
        Expected { without: images * 20.0, with: 40.0 }.costs_more_steps_than_it_adds_images(pictures)
    };
    assert_eq!([1.3, 1.36].map(|images| more(images, 1.0)), [true, false]);
    assert_eq!([1.17, 1.23].map(|images| more(images, 2.0)), [true, false]);
}

#[test]
fn the_switch_asks_for_enough_steps_unless_it_says_strict_or_nothing() {
    let steps = |value| taken(STEPS_SWITCH, value, steps_by, "0, 1 or strict");
    assert_eq!([None, Some(""), Some("enough")].map(steps), [None; 3]);
    assert_eq!([Some("1"), Some(" strict ")].map(steps), [Some(Steps::Enough), Some(Steps::Strict)]);
    assert_eq!([Some("0"), Some(" off "), Some("false")].map(steps), [Some(Steps::Unwatched); 3]);
    let left = |value| taken(LEAST_SWITCH, value, left_by, "one of those proposed");
    assert_eq!([Some("24"), Some(" 30 ")].map(left), [Some(24), Some(30)]);
    assert_eq!([None, Some("strict"), Some("0"), Some("28")].map(left), [None; 4]);
}

#[test]
fn what_the_threads_took_alone_is_forgotten_once_the_player_changes_a_setting_or_a_generator_starts() {
    let learned = || {
        let mut drive = after_the_calm(enough(32), gives(28.0, 1.28), 20.0);
        let now = drive.now();
        drive.worth.is_set_to(now, ([2560, 1440], 0, false));
        let threads = drive.worth.threads_over(now, SETTLED_OVER).unwrap();
        drive.worth.threads_alone = Some(1.3 * threads);
        drive.worth.learns_what_the_threads_took_alone(now, threads);
        assert!((drive.worth.of_the_threads_alone.unwrap() - 1.3).abs() < 1e-6);
        (drive.worth.left_wrongly, drive.worth.left_for_little_at) = (2, Some(now));
        drive
    };
    let table = |drive: &Drive| {
        assert!(drive.worth.of_the_threads_alone.is_none() && drive.worth.threads_alone.is_none());
        assert!(drive.worth.left_wrongly == 0 && drive.worth.left_for_little_at.is_none());
    };
    let mut same = learned();
    let now = same.now();
    same.worth.is_set_to(now, ([2560, 1440], 0, false));
    assert!(same.worth.of_the_threads_alone.is_some(), "nothing changed");
    for other in [([1920, 1080], 0, false), ([2560, 1440], 1, false), ([2560, 1440], 0, true)] {
        let mut drive = learned();
        drive.worth.is_set_to(now, other);
        table(&drive);
    }
    let mut drive = learned();
    drive.worth.goes_beside(now, 1);
    table(&drive);
}

#[test]
fn it_does_not_go_to_look_again_where_it_could_not_be_back() {
    let mut drive = enough(32);
    let [before, _, too_few_to_come] = WITH_DLSS_5;
    for ((moment, second), seconds) in [(before, 60.0), (too_few_to_come, 300.0)] {
        drive.second_ms = Some(second);
        assert!(drive.lives(moment, seconds) && drive.changes.len() == 1, "{:?}", drive.changes);
    }
}

#[test]
fn once_come_it_stays_ten_seconds_even_where_it_adds_too_little_at_once() {
    let mut drive = enough(32);
    let (does_not, second) = gives(28.0, 1.04);
    drive.second_ms = Some(13.0);
    let came = (0..200).any(|_| drive.lives(IN_THE_CALM, 0.1));
    assert!(came && drive.changes.len() == 1, "{:?}", drive.changes);
    drive.second_ms = Some(second);
    assert!(!drive.lives(does_not, 20.0) && drive.changes.len() == 2, "{:?}", drive.changes);
    assert!(drive.changes[1].0 - drive.changes[0].0 >= 10.0, "{:?}", drive.changes);
}

#[test]
fn each_time_it_left_where_it_pays_it_waits_twice_as_long_before_it_leaves_again() {
    let pays = (19.0, 13.0, 29.0, 14.0, 15.2);
    let mut drive = after_the_calm(enough(16), (pays, 13.0), 20.0);
    let lives = |drive: &mut Drive, seconds: usize, mistaken: bool| {
        for _ in 0..10 * seconds {
            drive.worth.least_gain_alone = if mistaken && drive.worth.on() { 0.5 } else { GAIN_ALONE };
            drive.lives(pays, 0.1);
        }
    };
    lives(&mut drive, 400, true);
    let stays: Vec<f64> = drive.changes[1..].windows(2).filter(|two| two[0].1).map(|two| two[1].0 - two[0].0).collect();
    let doubled = stays.iter().zip([16.0, 32.0, 64.0, 64.0]).all(|(stay, least)| (least..least + 3.0).contains(stay));
    assert!(stays.len() >= 4 && doubled, "{stays:?} {:?}", drive.changes);
    let left = drive.changes.len();
    lives(&mut drive, 200, false);
    assert!(drive.worth.on() && drive.changes.len() <= left + 1, "{:?}", drive.changes);
    let (now, was) = (drive.now(), drive.worth.left_wrongly);
    assert_eq!(was, MOST_LEFT_WRONGLY);
    (drive.worth.verdict, drive.worth.left_for_little_at) = (Verdict::Pays, now.checked_sub(BACK_AT_ONCE + SLOW_FOR));
    drive.worth.turned(now);
    assert_eq!(drive.worth.left_wrongly, 0, "it had left for good reason");
}

#[test]
fn a_screen_whose_rate_is_not_told_is_filled_by_the_title_alone_like_any_other() {
    let quick: (Moment, f64) = ((9.0, 7.5, 16.0, 8.2, 7.0), 6.8);
    let lives = |hz: f64, is_told: bool, (moment, second): (Moment, f64)| {
        let mut drive = enough(12).waits_for_a_screen(hz, is_told);
        drive.stays_in_a_menu(5.0);
        drive.second_ms = Some(second);
        drive.lives(moment, 600.0);
        (drive.worth.verdict, drive.changes)
    };
    for is_told in [true, false] {
        for hz in [50.0, 60.0, 75.0, 100.0] {
            let (verdict, changes) = lives(hz, is_told, quick);
            assert_eq!((verdict, changes.len()), (Verdict::ScreenFed, 0), "{hz} Hz, told: {is_told}: {changes:?}");
        }
        let (verdict, changes) = lives(60.0, is_told, (IN_THE_CALM, 13.0));
        assert_eq!((verdict, changes.len()), (Verdict::Pays, 1), "40 images a second alone, 60 with it, told: {is_told}: {changes:?}");
    }
}

const FILLS_IT_ALONE: [(Moment, f64); 3] =
    [((9.0, 7.5, 16.0, 8.2, 7.0), 6.8), ((6.0, 5.0, 10.0, 5.4, 4.5), 4.6), ((14.0, 11.0, 24.0, 12.0, 10.0), 10.5)];

fn on_a_screen_nobody_knows(hz: f64, less: bool) -> Drive {
    let mut drive = enough(12).waits_for_a_screen(hz, false).whose_rate_moved();
    drive.returns_less = less;
    drive.stays_in_a_menu(5.0);
    drive
}

fn came(drive: &Drive) -> Vec<f64> {
    drive.changes.iter().filter(|(_, comes)| *comes).map(|(at, _)| *at).collect()
}

#[test]
fn on_a_screen_nobody_knows_it_is_back_once_in_five_minutes_from_the_third_time_it_left() {
    let mut fewer = 0;
    for (moment, second) in FILLS_IT_ALONE {
        for hz in [50.0, 60.0, 75.0, 100.0] {
            let [often, less] = [false, true].map(|less| {
                let mut drive = on_a_screen_nobody_knows(hz, less);
                drive.second_ms = Some(second);
                drive.lives(moment, 1_800.0);
                came(&drive)
            });
            println!("{hz} Hz, {moment:?}: {often:.0?} then {less:.0?}");
            assert_eq!(often[..often.len().min(3)], less[..less.len().min(3)], "{hz} Hz: the first times are as before");
            let apart: Vec<f64> = less.windows(2).skip(2).map(|two| two[1] - two[0]).collect();
            assert!(apart.iter().all(|apart| *apart >= 300.0), "{hz} Hz, {moment:?}: {less:?}");
            fewer += usize::from(less.len() < often.len());
        }
    }
    assert!(fewer > 2, "it left too often on {fewer} screens only");
}

#[test]
fn where_the_scene_keeps_changing_it_is_back_once_in_five_minutes_too() {
    let (mut most, mut left) = (0, Vec::new());
    for hz in [60.0, 75.0, 100.0, 120.0, 144.0] {
        for seconds in [10.0, 20.0, 30.0, 45.0, 90.0] {
            let [often, less] = [false, true].map(|less| {
                let mut drive = on_a_screen_nobody_knows(hz, less);
                let scenes = FILLS_IT_ALONE.iter().cycle().take((1_800.0 / seconds) as usize);
                for (moment, second) in scenes {
                    drive.second_ms = Some(*second);
                    drive.lives(*moment, seconds);
                }
                came(&drive)
            });
            println!("{hz} Hz, another scene every {seconds} s: {often:.0?} then {less:.0?}");
            let settled = less.windows(2).position(|two| two[1] - two[0] >= 300.0).unwrap_or(less.len());
            if settled > 6 || less.windows(2).skip(settled).any(|two| two[1] - two[0] < 300.0) {
                left.push((hz, seconds, less.clone()));
            }
            most = most.max(often.len().saturating_sub(less.len()));
        }
    }
    assert_eq!(left, []);
    assert!(most >= 15, "at best it came {most} times less in half an hour");
}

#[test]
fn a_setting_or_a_screen_that_changes_lets_it_come_back_as_soon_as_before() {
    let (moment, second) = FILLS_IT_ALONE[0];
    let left_often = || {
        let mut drive = on_a_screen_nobody_knows(60.0, true);
        drive.second_ms = Some(second);
        while drive.worth.left_for.iter().all(|times| *times <= LEFT_AS_BEFORE) {
            assert!(drive.ms < 1.8e6, "{:?}", drive.changes);
            drive.lives(moment, 1.0);
        }
        drive
    };
    let next = |mut drive: Drive| {
        let (before, last) = (drive.changes.len(), *came(&drive).last().expect("it came"));
        drive.lives(moment, last + 299.0 - drive.ms / 1e3);
        drive.changes.get(before).copied()
    };
    let drive = left_often();
    assert!(!drive.worth.rests_for(drive.now()).is_zero());
    assert_eq!(next(drive), None);
    for change in 0..5 {
        let mut drive = left_often();
        let (now, least, screens) = (drive.now(), drive.worth.least, drive.worth.screens);
        match change {
            0 => drive.worth.waits_for(screens + 1, true, least),
            1 => drive.worth.waits_for(screens, true, [least[0] + 1.0, least[1]]),
            2 => drive.worth.leaves_at_least(now, drive.worth.least_steps + 6),
            3 => drive.worth.forgets_what_was_seen_before(),
            _ => drive.worth.waits_for(screens, false, least),
        }
        assert!(drive.worth.rests_for(now).is_zero(), "change {change}");
    }
    let mut drive = left_often();
    drive.worth.waits_for(drive.worth.screens + 1, true, drive.worth.least);
    assert!(next(drive).is_some_and(|(_, comes)| comes), "on another screen it is back as soon as before");
}

#[test]
fn each_reason_is_counted_apart_and_what_could_not_be_drawn_never() {
    let mut drive = on_a_screen_nobody_knows(60.0, true);
    let now = drive.now();
    (drive.worth.came_on, drive.worth.on_a_screen_nobody_knows) = (Some(now), true);
    let mut leaves = |verdict: Verdict| {
        drive.worth.verdict = verdict;
        drive.worth.leaves_once_more();
        drive.worth.rests_for(now)
    };
    for verdict in [Verdict::NoneDrawn, Verdict::NoneDrawn, Verdict::NoneDrawn, Verdict::CardShort, Verdict::TooFewSteps] {
        assert_eq!(leaves(verdict), Duration::ZERO, "{verdict:?}");
    }
    assert_eq!([Verdict::CardShort, Verdict::TooFewSteps].map(&mut leaves), [Duration::ZERO; 2]);
    assert_eq!(leaves(Verdict::CardShort), COMES_BACK_EVERY);
}

#[test]
fn a_rate_that_is_known_or_a_stay_that_lasts_changes_nothing_to_when_it_is_back() {
    for is_told in [true, false] {
        for (moment, second) in [FILLS_IT_ALONE[0], (IN_THE_CALM, 13.0), FOR_AN_EIGHTH_MORE, NO_LIGHTER_ALONE] {
            let [often, less] = [false, true].map(|less| {
                let mut drive = enough(12).waits_for_a_screen(60.0, is_told);
                (drive.returns_less, drive.second_ms) = (less, Some(second));
                drive.lives(moment, 900.0);
                drive.changes
            });
            assert_eq!(often, less, "told: {is_told}, {moment:?}");
        }
    }
}
