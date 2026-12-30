// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::{CHECKED, FOLDER, ROLE};
use super::*;
use crate::host::Screen;
use crate::host::middle::{MEANWHILE_FOR_TEST, MOVES_FOR_TEST, ONLY_GUESSES_FOR_TEST, is_over};
use crate::presentation::middle_image::{self, Player};
use crate::submission::draw::title_for_test::a_process_for;
use crate::submission::frame::slowed_unseen_for_test;

const NOT_SHOWN: std::ops::Range<u64> = 5..9;
const CHOSEN: std::ops::Range<u64> = 3..8;
const STILL: &str = "show each image, and the one in the middle where it is drawn";
const MOVING: &str = "show each image and the one in the middle, what moves half a step on";
const BY_ITSELF: &str = "show each image, and the one in the middle where it is chosen";
const BY_ITSELF_AGAIN: &str = "show each image, and the one in the middle where it is chosen, kept away for a while";
const ALWAYS: &str = "show each image and the one in the middle the player always wants, kept away for a while";
const TURNED: &str = "show each image and the one in the middle, which the player turns off and on again";
const RESTED: &str = "show each image and the one in the middle, which the player turns off for long and on again";
const MOVING_RESTED: &str = "show each image and the one in the middle, half a step on, which the player turns off for long";
const MOVING_AWAY: &str = "show each image and the one in the middle, half a step on, which the player turns off for longer";
const GOING_ON: &str = "show each image and the one in the middle, the title going on meanwhile";
const GUESSES: &str = "show each image alone, the camera turning at once and the next one not known";
const THREAD: &str = "COROQ_MIDDLE_IMAGE_THREAD";
const NEXT_CAMERA: &str = "COROQ_MIDDLE_IMAGE_NEXT_CAMERA";
const RESTS_AFTER: &str = "COROQ_MIDDLE_IMAGE_RESTS_AFTER";
const NOTES_REST: &str = "COROQ_MIDDLE_IMAGE_NOTES_REST";
const AWAY_FOR_LONG: std::ops::Range<u64> = 5..205;
const BACK: u64 = AWAY_FOR_LONG.end + 9;
const LONG: u64 = BACK + 6;
const A_WHILE: Duration = Duration::from_millis(20);
const SHOWN_AGAIN: u64 = 3;
const LET_GO: u64 = 6;
const LANDS: u64 = 9;

static MOVED: AtomicU64 = AtomicU64::new(0);

fn still(_: &Image<'_>, _: f32) -> Vec<Patch> {
    Vec::new()
}

fn meanwhile() {
    match MOVED.load(Ordering::Acquire) {
        LANDS => waits_for_all(),
        _ => std::thread::sleep(A_WHILE),
    }
}

fn going_on(image: &Image<'_>, ahead: f32) -> Vec<Patch> {
    if ahead >= 0.0 && RECORDED.load(Ordering::Relaxed) == LET_GO {
        std::thread::spawn(crate::host::settle_for_sync).join().expect("all that was sent has landed");
    }
    moving(image, ahead)
}

fn once_it_has_moved(image: u64) {
    let mut patience = Patience::begins();
    while MOVED.load(Ordering::Acquire) < image {
        assert!(!patience.is_lost(), "nothing moves for image {image}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn moving(image: &Image<'_>, ahead: f32) -> Vec<Patch> {
    let number = RECORDED.load(Ordering::Relaxed);
    if number == 0 {
        return Vec::new();
    }
    let mut was = [0u8; 16];
    assert!((image.read_all)(&[(place_of(number), was.len())], &mut was));
    let now = if ahead < 0.0 { as_told(number) } else { in_the_middle(number) };
    if ahead >= 0.0 {
        MOVED.store(number, Ordering::Release);
    }
    vec![Patch { at: place_of(number), was: was.into(), now: now.into_iter().flat_map(f32::to_le_bytes).collect() }]
}

fn presented(queue: This, picture: This) {
    let shown = [picture];
    let mut plane = [0u64; 9];
    (plane[1], plane[2]) = (1, at(&shown));
    assert_eq!(queued(queue, 30, [1, at(&plane), 0]) as i32, 0);
}

fn images_of(role: &str) -> u64 {
    if [RESTED, MOVING_RESTED, MOVING_AWAY].contains(&role) { LONG } else { IMAGES }
}

fn away(role: &str) -> std::ops::Range<u64> {
    match role {
        RESTED | MOVING_RESTED => AWAY_FOR_LONG,
        MOVING_AWAY => AWAY_FOR_LONG.start..BACK,
        _ => NOT_SHOWN,
    }
}

fn shown(role: &str) {
    let images = images_of(role);
    let rested = images == LONG;
    let scene = Moving::new();
    crate::pipeline::wait_until_all_made();
    let goes_on = role == GOING_ON;
    let moves = match role {
        GOING_ON => going_on,
        MOVING | MOVING_RESTED | MOVING_AWAY => moving,
        _ => still,
    };
    MOVES_FOR_TEST.set(moves).expect("set once");
    if role == GUESSES {
        ONLY_GUESSES_FOR_TEST.set(()).expect("set once");
    }
    if goes_on {
        stops_if_it_stands_still();
        MEANWHILE_FOR_TEST.set(meanwhile).expect("set once");
    }
    if std::env::var(FOR_TEST).is_err() {
        crate::presentation::keep_alive::off_for_test();
    }
    if [STILL, BY_ITSELF, BY_ITSELF_AGAIN, ALWAYS, TURNED, RESTED].contains(&role) {
        let program = crate::pipeline::program_hashes(scene.averaging).next().expect("a program").to_owned();
        crate::host::middle::stands_for_test(&program);
    }
    scene.begun();
    let host = crate::host::host().expect("a card");
    let screen = Screen::new(host, [SIDE; 2]);
    let sum = |texels: &[[u8; 4]]| format!("{:016x}", summed(texels.iter().flatten().copied()));
    let said = |(image, before, stored): (u64, u32, This)| {
        is_over();
        waited_for_all();
        let shown: Vec<_> = screen.last(screen.presents() - before).iter().map(|texels| sum(texels)).collect();
        println!("image {image} ends as {:016x} and is shown {}", summed(texels(stored).into_iter()), shown.join(" then "));
    };
    let mut last = None;
    for image in 1..=images {
        waited(scene.images.fence, image.saturating_sub(PLACES));
        let kept_away = away(role).contains(&image);
        slowed_unseen_for_test(![BY_ITSELF, GOING_ON, TURNED].contains(&role) && !rested && kept_away);
        match role {
            _ if (role == TURNED || rested) && kept_away => middle_image::turn(Player::Never),
            _ if role == ALWAYS || role == TURNED || rested => middle_image::turn(Player::Always),
            _ => {}
        }
        let list = scene.images.opened(image % PLACES);
        scene.recorded_moving(list, image, false);
        scene.images.sent(list, image);
        if middle_image::alone_since().is_some() {
            println!("image {image} comes alone after others that did not");
        }
        last.take().into_iter().for_each(&said);
        let [_, stored] = scene.turned(image);
        let before = screen.presents();
        crate::host::middle_image_chosen_for_test(role == BY_ITSELF_AGAIN || CHOSEN.contains(&image));
        presented(scene.images.queue, stored);
        if goes_on {
            once_it_has_moved(image);
        }
        if goes_on && image == SHOWN_AGAIN {
            presented(scene.images.queue, stored);
        }
        if goes_on && image != LANDS {
            last = Some((image, before, stored));
        } else {
            said((image, before, stored));
        }
    }
    last.into_iter().for_each(said);
    waited(scene.images.fence, images);
    host.log_messages();
}

struct Seen {
    end: String,
    shown: Vec<String>,
}

fn played(role: &str, asked: &str) -> (String, Vec<Seen>) {
    played_with(role, asked, None)
}

fn played_with(role: &str, asked: &str, with: Option<(&str, &str)>) -> (String, Vec<Seen>) {
    static PLAYED: AtomicU64 = AtomicU64::new(0);
    let folder = std::env::temp_dir().join(format!("coroq-shown-{}-{}", std::process::id(), PLAYED.fetch_add(1, Ordering::Relaxed)));
    let replacements = folder.join("no-replacement");
    std::fs::create_dir_all(&replacements).expect("an empty folder of replacements");
    let mut child = a_process_for(module_path!(), "a_title_shows_both_images_in_their_order", true);
    child.env(ROLE, role).env(FOLDER, &folder).env("COROQ_SHADER_REPLACE", &replacements).env_remove("COROQ_CARD_TIMES");
    child.env(CHECKED, "1").env("COROQ_NV_TARGET_HEAPS", "0").env("COROQ_LISTS_NOTED", "0").env(SWITCH, asked).env(WITH_RAYS, "1");
    child.envs(with);
    copied_by_the_processor_unless_told(&mut child);
    let output = child.output().expect("a process");
    std::fs::remove_dir_all(&folder).expect("the folder");
    let told = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success() && told.contains("1 passed"), "{}\n{told}", output.status);
    let seen = |line: &str| {
        let (end, shown) = line.split_once(" ends as ")?.1.split_once(" and is shown ")?;
        Some(Seen { end: end.to_owned(), shown: shown.split(" then ").map(str::to_owned).collect() })
    };
    let seen = told.lines().filter_map(seen).collect();
    (told, seen)
}

fn shown_twice(seen: &[Seen]) -> Vec<u64> {
    (1..).zip(seen).filter(|(_, seen)| seen.shown.len() == 2).map(|(image, _)| image).collect()
}

fn alone_again(told: &str) -> Vec<u64> {
    let image = |line: &str| line.strip_suffix(" comes alone after others that did not")?.rsplit(' ').next()?.parse().ok();
    told.lines().filter_map(image).collect()
}

fn asked_of_the_card(told: &str) -> Option<usize> {
    told.lines().filter_map(|line| number_before(line, " launches recorded to run in the first image only")).max()
}

fn number_before(line: &str, what: &str) -> Option<usize> {
    line.split_once(what)?.0.rsplit(' ').next()?.parse().ok()
}

#[test]
fn a_title_shows_both_images_in_their_order() {
    if let Some((role, _)) = role() {
        shown(&role);
        return;
    }
    let (told, once) = played(STILL, "0");
    assert_eq!((once.len(), alone_again(&told)), (IMAGES as usize, vec![]), "started without it");
    for (image, seen) in (1..=IMAGES).zip(&once) {
        assert_eq!(seen.shown, [seen.end.as_str()], "image {image}: one a step, as it ended");
    }
    assert!(once.windows(2).all(|two| two[0].end != two[1].end), "nothing moves");

    let (told, both) = played(STILL, "1");
    without_a_fault(&told);
    let twice = |image: u64| if NOT_SHOWN.contains(&image) { 1 } else { 2 };
    for (image, (seen, once)) in (1..=IMAGES).zip(both.iter().zip(&once)) {
        assert_eq!((seen.shown.len(), seen.end.as_str()), (twice(image), once.end.as_str()), "image {image}");
        assert!(seen.shown.iter().all(|shown| *shown == once.end), "image {image}: nothing moved between both");
    }

    let (told, moved) = played(MOVING, "1");
    without_a_fault(&told);
    assert_eq!(moved[0].shown[0], once[0].end, "the first image is the one the title draws");
    for (image, seen) in (1..=IMAGES).zip(&moved) {
        assert_eq!((seen.shown.len(), seen.shown.last()), (twice(image), Some(&seen.end)), "image {image}");
        assert!(seen.shown.len() == 1 || seen.shown[0] != seen.shown[1], "image {image}: the whole one first");
    }
    assert!(told.contains("none is shown, the window is in the background, where the frame rate is limited"));
    assert!(told.contains("shown half a step after the title's own"));

    let (told, chosen) = played(BY_ITSELF, "auto");
    without_a_fault(&told);
    let shown = shown_twice(&chosen);
    assert_eq!(shown, (CHOSEN.start + 2..=CHOSEN.end).collect::<Vec<_>>());
    assert_eq!(told.matches("not drawn, one of its lists was recorded before it was known to come").count(), 1);
    let drawn = told.lines().filter_map(|line| number_before(line, " drawn since the last line"));
    assert_eq!(drawn.sum::<usize>(), shown.len(), "every image drawn in the middle is shown");
    let held = asked_of_the_card(&told);
    assert!(held.is_some_and(|held| (shown.len()..=shown.len() + 1).contains(&held)), "the others ask nothing of the card: {held:?}");
}

#[test]
fn it_is_back_with_the_first_image_after_what_kept_it_away() {
    let seen = |role| {
        let (told, seen) = played(role, "auto");
        without_a_fault(&told);
        (shown_twice(&seen), asked_of_the_card(&told), alone_again(&told))
    };
    let all_others: Vec<_> = (1..=IMAGES).filter(|image| !NOT_SHOWN.contains(image)).collect();
    let how_many = all_others.len();
    let away: Vec<_> = NOT_SHOWN.collect();
    let in_the_background = (all_others.clone(), Some(IMAGES as usize), away.clone());
    assert_eq!(seen(ALWAYS), in_the_background, "the window in the background for a while");
    assert_eq!(seen(TURNED), (all_others, Some(how_many + 1), away), "turned off for a while, it asks nothing more of the card");
    let (shown, _, alone) = seen(BY_ITSELF_AGAIN);
    assert_eq!((shown, alone), (vec![3, 4, 11, 12], (5..10).collect()), "by itself: the steps are told only once it has come");
}

#[test]
fn what_keeps_it_away_for_long_leaves_the_card_alone() {
    let seen = |after| {
        let (told, seen) = played_with(ALWAYS, "auto", Some((RESTS_AFTER, after)));
        without_a_fault(&told);
        (shown_twice(&seen), asked_of_the_card(&told))
    };
    assert_eq!(seen("2"), (vec![1, 2, 3, 4, 10, 11, 12], Some(9)), "kept away for four images, the card is left alone after two");
    assert_eq!(seen("0"), (vec![1, 2, 3, 4, 9, 10, 11, 12], Some(12)), "never left alone");
}

#[test]
fn an_image_that_would_only_guess_where_the_camera_goes_is_not_shown() {
    let (_, once) = played(STILL, "0");
    for next_camera in ["0", "1"] {
        let (told, seen) = played_with(GUESSES, "1", Some((NEXT_CAMERA, next_camera)));
        without_a_fault(&told);
        assert_eq!(seen.len(), IMAGES as usize);
        for (image, (seen, once)) in (1..=IMAGES).zip(seen.iter().zip(&once)) {
            assert_eq!((&seen.end, &seen.shown), (&once.end, &once.shown), "image {image}, {NEXT_CAMERA}={next_camera}");
        }
        assert!(told.contains("the camera is not where it was going"), "{told}");
    }
}

#[test]
fn a_title_that_goes_on_meanwhile_shows_the_same_images() {
    let played = |thread| {
        let (told, seen) = played_with(GOING_ON, "1", Some((THREAD, thread)));
        without_a_fault(&told);
        assert_eq!(told.matches("the image in the middle: not drawn, the layer had to wait for its lists").count(), 1);
        (told, seen)
    };
    let [(waits, before), (told, after)] = ["0", "1"].map(played);
    assert_eq!([before.len(), after.len()], [IMAGES as usize; 2]);
    for (image, (before, after)) in (1..=IMAGES).zip(before.iter().zip(&after)) {
        assert_eq!((&after.end, &after.shown), (&before.end, &before.shown), "image {image}");
        let times = match image {
            SHOWN_AGAIN => 3,
            LET_GO => 1,
            _ => 2,
        };
        assert_eq!((after.shown.len(), after.shown.last()), (times, Some(&after.end)), "image {image}");
        assert!(times == 1 || after.shown[0] != after.shown[1], "image {image}: the whole one first");
    }
    let stood = |told: &str| -> u64 {
        let behind = |line: &str| line.split_once("the title's next lists stood behind ")?.1.split_once(" of them")?.0.parse::<u64>().ok();
        told.lines().filter_map(behind).sum()
    };
    assert_eq!(stood(&waits), 0);
    assert!(stood(&told) >= IMAGES / 3, "{told}");
}

#[test]
fn what_it_notes_rests_while_the_player_has_it_off() {
    const RESTING: &str = "what the title's lists do is no longer noted (";
    const WHOLE_AGAIN: &str = "all the title's lists are noted again";
    let ends = |seen: &[Seen]| seen.iter().map(|seen| seen.end.clone()).collect::<Vec<_>>();
    let all_but = |away: std::ops::Range<u64>| (1..=LONG).filter(|image| !away.contains(image)).collect::<Vec<_>>();
    let (_, once) = played(RESTED, "0");
    for (role, like, rests_after) in [(RESTED, RESTED, "1"), (MOVING_RESTED, MOVING_AWAY, "2")] {
        let (always, before) = played_with(like, "auto", Some((NOTES_REST, "0")));
        let (rests, after) = played_with(role, "auto", Some((NOTES_REST, rests_after)));
        [&always, &rests].into_iter().for_each(|told| without_a_fault(told));
        assert_eq!([once.len(), before.len(), after.len()], [LONG as usize; 3]);
        assert_eq!([RESTING, WHOLE_AGAIN].map(|line| always.matches(line).count()), [0, 0], "asked for by nobody");
        assert_eq!([RESTING, WHOLE_AGAIN].map(|line| rests.matches(line).count()), [1, 1], "{rests}");
        assert_eq!(shown_twice(&before), all_but(away(like)), "always noted, it is back at once");
        assert_eq!(shown_twice(&after), all_but(AWAY_FOR_LONG.start..BACK), "back once enough images are noted, and it stays");
        assert_eq!(ends(&before), ends(&after), "{role}: the title's own images are the same");
        assert!(role != RESTED || ends(&once) == ends(&after), "and as without any in the middle");
        for image in all_but(AWAY_FOR_LONG.start..BACK) {
            let [before, after] = [&before, &after].map(|seen| &seen[image as usize - 1].shown);
            assert_eq!(before, after, "{role}: image {image} is shown the same, to the bit");
            assert_eq!(before[0] == before[1], role == RESTED, "{role}: image {image} moves half a step on");
        }
    }
}
