// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::time::Duration;

use super::*;
use crate::host::middle::{self, TurnedByHand};
use crate::presentation::between::CameraStep;
use crate::presentation::{framewarp, middle_image};

const BY_THE_TITLE: &str = "show each image, and the one half way to the next, turned by the hand";
const TURNED_ONCE_MORE: &str = "show each image and the one in the middle, turned once more by the mouse";
const STOPPED: &str = "show each image and the one in the middle, turned by a mouse that stops once it is placed";
const AS_IT_COMES: &str = "show each image and the one in the middle, turned by the mouse with nothing asked but the image in the middle";
const ROUND_BY_THE_TITLE: &str = "show each image, and the one half way to the next, turned by the hand, its eye going round with it";
const GOES_ROUND: &str = "show each image and the one in the middle, turned once more by the mouse, its eye going round with it";
const SENT_TWICE: &str = "show each image, sent twice, and the one in the middle, turned once more by the mouse, its eye going round with it";
const TOLD_ASIDE: &str = "show each image and the one in the middle, its eye going round, the next image told by a thread that waits for nothing";
const TWICE_TOLD_ASIDE: &str = "show each image, sent twice, and the one in the middle, its eye going round, both told by a thread that waits for nothing";
const NOT_ASKED: &str = "show each image and the one in the middle, with a mouse that turns nothing more";
const FOR_FRAME_WARP: &str = "show each image alone, turned by the mouse while Frame Warp rests in third person";
const NOTED_ANEW: &str = "show each image alone, as the title drew it, while its lists have only just begun to be noted again";
const FRAME_WARP_RESTS: &str = "show each image alone, as the title drew it, while Frame Warp rests in third person";

pub(super) const POSED_LATE: &str = "show each image turned by the mouse, and the one half way to the next, its walker posed as there once he is placed";
pub(super) const CHOSEN_LATE: &str = "show each image turned by the mouse, and the one in the middle once the next camera is chosen";

const FRESH: &str = "COROQ_FRESH_CAMERA";
const EYE: &str = "COROQ_FRESH_CAMERA_EYE";
const NOTES_REST: &str = "COROQ_MIDDLE_IMAGE_NOTES_REST";
const NOTED_AGAIN: &str = "it comes back, what the title's lists do is noted again";
const WARP_THIRD_PERSON: &str = "COROQ_FRAME_WARP_THIRD_PERSON";
const WARP_RESTS: &str = "COROQ_FRESH_CAMERA_FOR_FRAME_WARP";
const LAST_LOOK: &str = "COROQ_FRESH_CAMERA_LAST_LOOK";
const READ_LATER: &str = "COROQ_FRESH_CAMERA_LATER";
const QUEUED: &str = "COROQ_MIDDLE_IMAGE_QUEUED";
const BY_A_THREAD: &str = "COROQ_MIDDLE_IMAGE_TOLD_ASIDE";
const NEXT_BODY: &str = "COROQ_MIDDLE_IMAGE_NEXT_BODY";
const EYE_GOES_ROUND: [&str; 4] = [GOES_ROUND, SENT_TWICE, TOLD_ASIDE, TWICE_TOLD_ASIDE];
const BY_THE_MOUSE: [&str; 9] =
    [TURNED_ONCE_MORE, CHOSEN_LATE, POSED_LATE, STOPPED, AS_IT_COMES, NOT_ASKED, FOR_FRAME_WARP, NOTED_ANEW, FRAME_WARP_RESTS];
const COMES_AS_BY_DEFAULT: [&str; 4] = [AS_IT_COMES, FOR_FRAME_WARP, NOTED_ANEW, FRAME_WARP_RESTS];
const ARM: [f64; 3] = [0.4, -0.05, 2.7];
const TOO_FAR: [f64; 2] = [0.02, -0.01];
const MOVES: [i32; 2] = [-12, 4];
const RADIANS: f32 = -0.002;
const BESIDE_ITS_OWN_TURNS: [f64; 2] = [0.4, 1.0];
const STEPS_SINCE_IT_WAS_READ: f64 = 2.0;
const EACH_A_NEW_MOVE: Duration = Duration::from_millis(30);
pub(super) const AS_FAR_AS: [f32; 4] = [12.0; 4];
pub(super) const AGAIN: &str = "the title's own camera turned once more by the mouse in 1 images";
const COMES_BY_ITSELF: &str = "by_itself=true";
const READ_LATE: &str = "ms after they left (COROQ_FRESH_CAMERA_LATER)";
const LEAST_AS_IT_COMES: u64 = 2;
const RESTS_FROM: usize = 2;
const TOLD_BY_A_THREAD: &str = " times an image the next one told aside by a thread of our own";
const HARDLY_APART: f64 = 0.1;
const PLACED_AGAIN: &str = "1 in the middle waited to see where the hand went, 1 placed again 1.28 degrees from where it was going";

static BY: OnceLock<[[f64; 2]; 2]> = OnceLock::new();
static FOLLOWS: OnceLock<f64> = OnceLock::new();
static GOES_ROUND_BY: OnceLock<[f64; 3]> = OnceLock::new();

fn is_by_the_mouse(role: &str) -> bool {
    BY_THE_MOUSE.into_iter().chain(EYE_GOES_ROUND).any(|by| by == role) || pieces::is_one(role)
}

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if is_by_the_mouse(role) {
        child.env(SWITCH, "1").env(NEXT_CAMERA, "1");
    }
    if COMES_AS_BY_DEFAULT.contains(&role) {
        [SWITCH, NEXT_CAMERA, FRESH, READ_LATER].into_iter().for_each(|switch| _ = child.env_remove(switch));
    }
    if [FOR_FRAME_WARP, NOTED_ANEW, FRAME_WARP_RESTS].contains(&role) {
        child.env(WARP_THIRD_PERSON, "0").env(WARP_RESTS, if role == FRAME_WARP_RESTS { "0" } else { "1" });
    }
    if role == NOTED_ANEW {
        child.env(NOTES_REST, "2");
    }
    if [TURNED_ONCE_MORE, CHOSEN_LATE, POSED_LATE, STOPPED].contains(&role) || pieces::is_one(role) {
        child.env(FRESH, "1");
    }
    if EYE_GOES_ROUND.contains(&role) {
        child.env(FRESH, "1").env(EYE, "1");
    }
    if [TOLD_ASIDE, TWICE_TOLD_ASIDE].contains(&role) {
        child.env(BY_A_THREAD, "1");
    }
    if role == STOPPED {
        child.env(QUEUED, "1").env(LAST_LOOK, "1");
    }
    if role == CHOSEN_LATE {
        child.env(NEXT_BODY, "1");
    }
}

pub(super) fn is_sent_twice(role: &str) -> bool {
    [SENT_TWICE, TWICE_TOLD_ASIDE].contains(&role)
}

fn stops(role: &str) {
    if role == STOPPED {
        middle::LAST_LOOK_IS_DUE_FOR_TEST.set(()).expect("set once");
        middle::AT_WORK_FOR_TEST.set(|| true).expect("set once");
        middle::STOPS_FOR_TEST.set(TOO_FAR).expect("set once");
    }
}

pub(super) fn turned_by() -> [[f64; 2]; 2] {
    let a_step = MOVES.map(|counts| f64::from(counts) * f64::from(RADIANS));
    [STEPS_SINCE_IT_WAS_READ, STEPS_SINCE_IT_WAS_READ - 0.5].map(|steps| a_step.map(|by| steps * by))
}

pub(super) fn turns_the_title(by_the_title: bool, since: u64) {
    FOLLOWS.set(since as f64).expect("set once");
    if by_the_title {
        BY.set(turned_by()).expect("set once");
    }
}

fn a_generator_is_told_where_both_were_seen_from(role: &str) {
    let mut told = std::mem::take(&mut *middle::CAMERAS_FOR_TEST.lock().unwrap());
    let told = told.split_off(told.len() - WALKS.count());
    let [title, half_way] = turned_by();
    for image in WALKS.skip(1) {
        let (turned, camera) = told[image as usize - 1];
        let (chosen, middle) = (eye(image, 0.0), camera.expect("one in the middle"));
        let middle = eye_half_way(image).turned_by_hand(half_way, ARM).off(&chosen, &middle);
        let TurnedByHand::By(turned) = turned else { panic!("{role}, image {image}: {turned:?}") };
        let [own, left] = [turned, CameraStep { by: [0.0; 3], ..turned }].map(|step| chosen.turned_by_hand(title, ARM).off(&chosen, &step));
        println!("image {image}: {own:.6?} m and degrees off, {middle:.6?} in the middle, {left:.4?} for the turn alone");
        assert!(own[0].max(middle[0]) < 1e-3 && own[1].max(middle[1]) < 0.01, "{role}, image {image}: {own:?} {middle:?}");
        assert!(left[0] > 0.05, "{role}, image {image}: the eye hardly goes round, {left:?}");
    }
}

pub(super) fn of_the_title(eye: Eye, half_way: bool) -> Eye {
    BY.get().map_or(eye, |by| eye.turned_by_hand(by[usize::from(half_way)], GOES_ROUND_BY.get().copied().unwrap_or_default()))
}

pub(super) fn follows_the_hand(images: f64) -> [f64; 2] {
    let by = |n: usize| BESIDE_ITS_OWN_TURNS[n] * (f64::from(MOVES[n]) * f64::from(RADIANS)).to_degrees();
    FOLLOWS.get().map_or([0.0; 2], |since| [by(0), by(1)].map(|by| by * (images - since)))
}

pub(super) fn is_read(role: &str) {
    if is_by_the_mouse(role) {
        middle::READ_AT_ANY_TIME_FOR_TEST.get_or_init(|| ());
        middle::title_looks_beyond(AS_FAR_AS);
        middle::title_camera_took_the_mouse(MOVES);
        middle::title_mouse_turns_by([RADIANS; 2]);
    }
}

pub(super) fn moves(role: &str) {
    if is_by_the_mouse(role) {
        std::thread::sleep(EACH_A_NEW_MOVE);
        middle::title_mouse_moved(MOVES);
    }
}

#[test]
fn the_hand_turns_both_images_and_leaves_the_arm_where_the_title_held_it() {
    if let Some((role, folder)) = role() {
        turns_the_title(role == BY_THE_TITLE, 0);
        stops(&role);
        if role == AS_IT_COMES {
            middle_image::KNOWN_AT_ANY_TIME_FOR_TEST.set(()).expect("set once");
            middle_image::starts_with(middle_image::Start { always: true, ..Default::default() });
        }
        let title = Title::new(&role);
        let each = if role == BY_THE_TITLE { &[Taken::AsItIs, Taken::HalfWay][..] } else { &EACH[..1] };
        shows(&title, &role, &folder, (WALKS, each), |list, sent, image, taken| title.recorded(list, sent % PLACES, image, taken));
        return;
    }
    let test = "whole::by_hand::the_hand_turns_both_images_and_leaves_the_arm_where_the_title_held_it";
    let roles = [BY_THE_TITLE, TURNED_ONCE_MORE, CHOSEN_LATE, STOPPED, AS_IT_COMES, NOT_ASKED];
    let (told, [title, ours, late, stopped, comes, former]) = told_and_kept(test, roles, |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let turned = [1, 2, 3, 4].map(|n| told[n].matches(AGAIN).count() as u64);
    assert!(turned[..3].iter().all(|turned| *turned >= *WALKS.end() - 1), "{turned:?} images were turned");
    assert!(turned[3] >= LEAST_AS_IT_COMES, "{turned:?} images were turned");
    let again = told[3].matches(PLACED_AGAIN).count() as u64;
    assert!(again >= *WALKS.end() - 1, "{again} images were placed again");
    let as_it_comes = [COMES_BY_ITSELF, READ_LATE].map(|line| told[4].contains(line));
    assert_eq!(as_it_comes, [true; 2], "{}", told[4]);
    let mut wrong = Vec::new();
    for image in WALKS.skip(1) {
        let of = |shown: &Shown| match &shown[image as usize - 1][..] {
            [whole, middle] => [whole.clone(), middle.clone()],
            shown => panic!("image {image}: {} shown", shown.len()),
        };
        let [title, ours, late, stopped, comes, former] = [&title, &ours, &late, &stopped, &comes, &former].map(of);
        for (n, what) in ["the title's own", "the one in the middle"].into_iter().enumerate() {
            let [off, late, stopped, held] = [&ours, &late, &stopped, &former].map(|shown| apart(&shown[n], &title[n]));
            let is_turned = image + turned[3] > *WALKS.end();
            let comes = apart(&comes[n], if is_turned { &title[n] } else { &former[n] });
            let said = format!(
                "image {image}, {what}: {off:.3} % apart, {late:.3} chosen late, {stopped:.3} once the hand stopped, {comes:.3} as it \
                 comes (turned: {is_turned}), {held:.2} where the hand turns nothing more"
            );
            println!("{said}");
            if held < 2.0 || off.max(late).max(stopped).max(comes) > held / 20.0 {
                wrong.push(said);
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn while_frame_warp_rests_in_third_person_the_mouse_turns_the_title_s_images_alone() {
    if let Some((role, folder)) = role() {
        turns_the_title(role == BY_THE_TITLE, 0);
        if role != BY_THE_TITLE {
            middle_image::starts_with(middle_image::Start { always: true, ..Default::default() });
            middle_image::turn(middle_image::Player::Never);
            crate::presentation::framegen::dlssfg::set_camera_source(|| None);
            framewarp::input::set_input_source(framewarp::input::Input::default);
            framewarp::set_setting(true);
        }
        let title = Title::new(&role);
        shows(&title, &role, &folder, (WALKS, &EACH[..1]), |list, sent, image, taken| title.recorded(list, sent % PLACES, image, taken));
        return;
    }
    let test = "whole::by_hand::while_frame_warp_rests_in_third_person_the_mouse_turns_the_title_s_images_alone";
    let roles = [BY_THE_TITLE, FOR_FRAME_WARP, FRAME_WARP_RESTS, NOTED_ANEW];
    let (told, [title, ours, former, anew]) = told_and_kept(test, roles, |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let noted_again = [1, 2, 3].map(|n| told[n].contains(NOTED_AGAIN));
    assert_eq!(noted_again, [false, false, true], "the title's lists are noted again once Frame Warp rests");
    let mut wrong = Vec::new();
    for image in WALKS.skip(RESTS_FROM) {
        let [title, ours, former, anew] = [&title, &ours, &former, &anew].map(|shown| &shown[image as usize - 1]);
        assert_eq!([title, ours, former, anew].map(Vec::len), [1; 4], "image {image}: none in the middle");
        let early = apart(&anew[0], &former[0]);
        let [off, held] = [ours, former].map(|shown| apart(&shown[0], &title[0]));
        println!("image {image}: {off:.3} % apart, {held:.2} without the switch; turned by {early:.3} % before its lists are whole");
        if held < 2.0 || off > held / 20.0 || early > 0.0 {
            wrong.push(format!("image {image}: {off:.3} against {held:.2}, {early:.3} too early"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn goes_round(role: &str, folder: &Path) {
    if role == ROUND_BY_THE_TITLE {
        GOES_ROUND_BY.set(ARM).expect("set once");
    }
    turns_the_title(role == ROUND_BY_THE_TITLE, 0);
    middle::ARM_FOR_TEST.set(ARM).expect("set once");
    let title = Title::new(role);
    let each = if role == ROUND_BY_THE_TITLE { &[Taken::AsItIs, Taken::HalfWay][..] } else { &EACH[..1] };
    shows(&title, role, folder, (WALKS, each), |list, sent, image, taken| title.recorded(list, sent % PLACES, image, taken));
    if EYE_GOES_ROUND.contains(&role) {
        a_generator_is_told_where_both_were_seen_from(role);
    }
}

#[test]
fn the_eye_goes_round_as_well_where_a_quick_thread_tells_the_next_image() {
    if let Some((role, folder)) = role() {
        if role != ROUND_BY_THE_TITLE {
            middle::TELLS_AT_ONCE_FOR_TEST.set(()).expect("set once");
        }
        goes_round(&role, &folder);
        return;
    }
    let test = "whole::by_hand::the_eye_goes_round_as_well_where_a_quick_thread_tells_the_next_image";
    let roles = [ROUND_BY_THE_TITLE, TOLD_ASIDE, TWICE_TOLD_ASIDE];
    let (told, [title, once, twice]) = told_and_kept(test, roles, |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let aside = [1, 2].map(|n| told[n].matches(TOLD_BY_A_THREAD).count() as u64);
    assert!(aside.iter().all(|aside| *aside >= *WALKS.end() - 1), "{aside:?} images were told aside");
    let mut wrong = Vec::new();
    for image in WALKS.skip(1) {
        let [title, once, twice] = [&title, &once, &twice].map(|shown| &shown[image as usize - 1]);
        assert_eq!([title.len(), once.len(), twice.len()], [2; 3], "image {image}");
        for (n, what) in ["the title's own", "the one in the middle"].into_iter().enumerate() {
            let [once, twice] = [once, twice].map(|shown| apart(&shown[n], &title[n]));
            let said = format!("image {image}, {what}: {once:.3} % apart, {twice:.3} sent twice");
            println!("{said}");
            if once.max(twice) > HARDLY_APART {
                wrong.push(said);
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_eye_goes_round_with_the_hand_in_both_images() {
    if let Some((role, folder)) = role() {
        goes_round(&role, &folder);
        return;
    }
    let test = "whole::by_hand::the_eye_goes_round_with_the_hand_in_both_images";
    let roles = [ROUND_BY_THE_TITLE, GOES_ROUND, SENT_TWICE, TURNED_ONCE_MORE];
    let (told, [title, ours, twice, former]) = told_and_kept(test, roles, |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let mut wrong = Vec::new();
    for image in WALKS.skip(1) {
        let of = |shown: &Shown| match &shown[image as usize - 1][..] {
            [whole, middle] => [whole.clone(), middle.clone()],
            shown => panic!("image {image}: {} shown", shown.len()),
        };
        let [title, ours, twice, former] = [&title, &ours, &twice, &former].map(of);
        for (n, what) in ["the title's own", "the one in the middle"].into_iter().enumerate() {
            let [off, twice, held] = [&ours, &twice, &former].map(|shown| apart(&shown[n], &title[n]));
            let said = format!(
                "image {image}, {what}: {off:.3} % apart, {twice:.3} sent twice, {held:.2} where the eye turns without going anywhere"
            );
            println!("{said}");
            if held < 2.0 || off.max(twice) > held / 20.0 {
                wrong.push(said);
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
