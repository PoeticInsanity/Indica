// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::middle;

const BY_THE_TITLE: &str = "show each image, and the one half way to a next the mouse turns to";
const AS_IT_WENT: &str = "show each image and the one in the middle, the next camera never told in time";
const BY_THE_MOUSE: &str = "show each image and the one in the middle where the mouse turns it, the next camera never told in time";

const TOLD_AT_WORK: &str = "show each image and the one in the middle, the next camera told after the last look, the card still at work";

const NEVER_TOLD: [&str; 2] = [AS_IT_WENT, BY_THE_MOUSE];

const FORESEEN: &str = "COROQ_MIDDLE_IMAGE_FORESEEN";
const QUEUED: &str = "COROQ_MIDDLE_IMAGE_QUEUED";
const IMAGES: RangeInclusive<u64> = 5..=14;
const LEARNT: u64 = 9;
const A_COUNT: f64 = 1e-5;
const WENT_THERE: &str = ", 1 of them half way to where the mouse turned the camera";
const TOLD_IN_TIME: &str = ", 1 to one it chose while the card was at work";
const NOT_IN_TIME: &str = ", 1 as it went, none was chosen in time";

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if is_late(role) {
        child.env(SWITCH, "1").env(NEXT_CAMERA, "1");
    }
    if [BY_THE_MOUSE, TOLD_AT_WORK].contains(&role) {
        child.env(FORESEEN, "late");
    }
    if role == TOLD_AT_WORK {
        child.env(QUEUED, "1");
    }
}

fn is_late(role: &str) -> bool {
    NEVER_TOLD.contains(&role) || role == TOLD_AT_WORK
}

fn next_is_chosen_at_work() -> bool {
    static ASKED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    let image = NEXT.load(Ordering::Acquire);
    let again = ASKED[0].swap(image, Ordering::AcqRel) == image;
    if again {
        next_is_chosen();
    }
    !again || ASKED[1].swap(image, Ordering::AcqRel) != image
}

pub(super) fn told_late(role: &str) -> Option<[fn(); 2]> {
    if role == TOLD_AT_WORK {
        middle::LAST_LOOK_IS_DUE_FOR_TEST.set(()).expect("set once");
        middle::AT_WORK_FOR_TEST.set(next_is_chosen_at_work).expect("set once");
    }
    is_late(role).then_some([|| (), next_is_chosen])
}

pub(super) fn is_read(role: &str, image: u64) {
    if is_late(role) {
        middle::READ_AT_ANY_TIME_FOR_TEST.get_or_init(|| ());
        let turned = eye(image, 0.0).turned_by_since(&eye(image - 1, 0.0));
        let counts = turned.map(|by| (by / A_COUNT).round() as i32);
        middle::title_mouse_moved(counts);
        middle::title_camera_took_the_mouse(counts);
        middle::title_mouse_turns_by([A_COUNT as f32; 2]);
    }
}

#[test]
fn a_camera_not_told_in_time_is_foreseen_by_the_mouse() {
    if let Some((role, folder)) = role() {
        let title = Title::new(&role);
        let each = if role == BY_THE_TITLE { &[Taken::AsItIs, Taken::HalfWay][..] } else { &EACH[..1] };
        shows(&title, &role, &folder, (IMAGES, each), |list, sent, image, taken| title.recorded(list, sent % PLACES, image, taken));
        return;
    }
    let test = "whole::guessed::a_camera_not_told_in_time_is_foreseen_by_the_mouse";
    let (told, [title, went, foreseen]) = told_and_kept(test, [BY_THE_TITLE, AS_IT_WENT, BY_THE_MOUSE], |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let many = [told[1].matches(NOT_IN_TIME), told[2].matches(WENT_THERE)].map(|said| said.count() as u64);
    assert!(many.iter().all(|&many| many >= IMAGES.end() - LEARNT), "{many:?} told late, and foreseen");
    assert!(!told[1].contains(WENT_THERE));
    let (mut all, mut wrong) = ([0.0; 2], Vec::new());
    for image in LEARNT..=*IMAGES.end() {
        let of = |shown: &Shown| match &shown[image as usize - 1][..] {
            [whole, middle] => [whole.clone(), middle.clone()],
            shown => panic!("image {image}: {} shown", shown.len()),
        };
        let [title, went, foreseen] = [&title, &went, &foreseen].map(of);
        assert!(title[0] == went[0] && title[0] == foreseen[0], "image {image}: the title's own one is not as it draws it");
        let held = apart(&title[0], &title[1]);
        let off = [&went, &foreseen].map(|shown| apart(&shown[1], &title[1]));
        let said = format!("image {image}: {held:.2} % apart when held, {:.3} as it went, {:.3} where the mouse turns it", off[0], off[1]);
        println!("{said}");
        if off[1] >= at_most(image, held, true) {
            wrong.push(said);
        }
        all = from_fn(|n| all[n] + off[n]);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(all[1] < 0.2 * all[0], "{all:?}");
}

#[test]
fn a_camera_told_before_the_card_is_free_comes_before_the_mouse() {
    if let Some((role, folder)) = role() {
        let title = Title::new(&role);
        let each = if role == BY_THE_TITLE { &[Taken::AsItIs, Taken::HalfWay][..] } else { &EACH[..1] };
        shows(&title, &role, &folder, (IMAGES, each), |list, sent, image, taken| title.recorded(list, sent % PLACES, image, taken));
        return;
    }
    let test = "whole::guessed::a_camera_told_before_the_card_is_free_comes_before_the_mouse";
    let (told, [title, late]) = told_and_kept(test, [BY_THE_TITLE, TOLD_AT_WORK], |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let [in_time, foreseen] = [TOLD_IN_TIME, WENT_THERE].map(|said| told[1].matches(said).count() as u64);
    assert!(in_time >= IMAGES.end() - IMAGES.start() && foreseen == 0, "{in_time} told in time, {foreseen} by the mouse");
    for image in LEARNT..=*IMAGES.end() {
        let ([_, title], [_, late]) = (&title[image as usize - 1][..], &late[image as usize - 1][..]) else {
            panic!("image {image}: not two shown");
        };
        let off = apart(late, title);
        println!("image {image}: {off:.3} % apart");
        assert!(off < 0.05, "image {image}: {off:.3} % apart");
    }
}
