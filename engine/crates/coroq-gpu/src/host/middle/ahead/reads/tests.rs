// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const MANY: usize = 32;

fn title() -> Vec<f32> {
    (0..MANY).map(|n| n as f32).collect()
}

fn at(title: &[f32]) -> u64 {
    title.as_ptr() as u64
}

fn bytes(of: &[f32]) -> Vec<u8> {
    of.iter().flat_map(|word| word.to_le_bytes()).collect()
}

fn read_from(title: &[f32]) -> Looked {
    let mut looked = Looked::default();
    looked.takes(at(title), &bytes(title));
    looked
}

fn one(looked: &Looked) -> (usize, usize, When, f32) {
    let [found] = &looked.found[..] else { panic!("{:?}", looked.found) };
    (found.first, found.words, found.when, f32::from_le_bytes(found.now))
}

#[test]
fn what_the_title_writes_after_it_was_read_is_found_once_with_its_first_byte() {
    let mut title = title();
    let mut looked = read_from(&title);
    looked.looks_again(When::BeforeItWent);
    assert_eq!(looked.found, [], "nothing was written");
    (title[7], title[9]) = (70.0, 90.0);
    looked.looks_again(When::WhileItWasDrawn);
    assert_eq!(one(&looked), (28, 2, When::WhileItWasDrawn, 70.0));
    looked.looks_again(When::WhileItWasDrawn);
    assert_eq!(looked.found.len(), 1, "it is told once");
}

#[test]
fn what_was_read_otherwise_than_it_was_sent_is_found() {
    let mut title = title();
    let mut looked = Looked::default();
    looked.sent.takes(at(&title), &bytes(&title)[..64]);
    looked.sent.takes(at(&title) + 64, &bytes(&title)[64..100]);
    title[20] = 200.0;
    looked.takes(at(&title) + 32, &bytes(&title)[32..]);
    assert_eq!(looked.compared_with_what_was_sent(), 100 - 32, "the rest was not read as its list was sent");
    assert_eq!(one(&looked), (80 - 32, 1, When::BeforeItWasRead, 200.0));
    assert!(!looked.read.places[0].as_sent);
}

#[test]
fn what_was_read_as_it_was_sent_is_known_to_be_whole() {
    let mut title = title();
    let mut looked = read_from(&title);
    looked.sent.takes(at(&title), &bytes(&title));
    assert_eq!(looked.compared_with_what_was_sent(), 4 * MANY as u64);
    title[3] = 30.0;
    looked.looks_again(When::BeforeItWent);
    assert!(looked.found[0].was_read_whole, "it was written once it had been read");
}

#[test]
fn a_place_read_twice_for_one_image_and_otherwise_is_found() {
    let mut title = title();
    let mut looked = read_from(&title);
    looked.takes(at(&title), &bytes(&title));
    assert_eq!(looked.found, []);
    title[1] = 10.0;
    looked.takes(at(&title), &bytes(&title));
    assert_eq!(one(&looked), (4, 1, When::TwiceRead, 10.0));
}

#[test]
fn what_our_own_lists_wrote_is_not_taken_for_the_title_s() {
    let (was, now) = (bytes(&title()), {
        let mut now = title();
        (now[2], now[5]) = (20.0, 50.0);
        bytes(&now)
    });
    let ours = |at: usize, word: &[u8]| at == 8 && word == 20.0f32.to_le_bytes();
    assert_eq!(otherwise(&was, &now, ours), (vec![20], 1));
    assert_eq!(otherwise(&was, &now, |_, _| true), (vec![], 2));
    assert_eq!(otherwise(&was, &was, |_, _| false), (vec![], 0));
}

#[test]
fn what_was_not_worked_from_and_never_reached_the_card_changes_nothing() {
    use Reaches::*;
    let of = |when, known| [true, false].map(|on_the_card| Reaches::of(when, known, on_the_card));
    assert_eq!(of(When::BeforeItWasRead, false), [Both, OnlyWhatIsWorkedOut]);
    assert_eq!(of(When::BeforeItWent, true), [OnlyTheCard, Nothing]);
    assert_eq!(of(When::WhileItWasDrawn, false), [OnlyTheCard, Nothing], "it had been read long before");
}

#[test]
fn only_what_an_image_reads_for_itself_is_noted() {
    let into = Looks::default();
    let title = title();
    read(at(&title), &bytes(&title));
    assert!(notes_now(Some(into.clone())).is_none());
    read(at(&title), &bytes(&title));
    let before = notes_now(None);
    read(at(&title) + 4, &bytes(&title)[4..]);
    assert_eq!(lock(&into).read.places.len(), 1);
    assert!(before.is_some_and(|before| Arc::ptr_eq(&before, &into)));
}

#[test]
fn a_pose_known_already_is_kept_with_the_image_that_knew_it() {
    noted::begins();
    let into = Looks::default();
    notes_now(Some(into.clone()));
    noted::known_already(64, 48);
    let outer = notes_now(None);
    noted::known_already(640, 48);
    notes_now(outer);
    notes_now(None);
    assert_eq!(lock(&into).known_already, [64..112], "a look of the trials' own in between takes nothing away");
}
