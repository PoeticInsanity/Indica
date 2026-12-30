// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::AtomicBool;

use super::*;
use crate::host::present::middle::{Refused, refused as refused_now};
use crate::host::present_queue::COUNTS;
use crate::host::present_queue::elsewhere::gives_up;
use crate::host::present_queue::elsewhere::tests::{Player, a_folder, a_player_s_process, faults};
use crate::presentation::middle_image::{Stopped, held, stopped};
use crate::submission::draw::title_for_test::is_the_child;

const ROOM: &str = "COROQ_TEST_STAND_INS";

static HAS_ROOM: AtomicBool = AtomicBool::new(false);

pub(super) fn refuses(place: Place, made: usize) -> bool {
    if HAS_ROOM.load(Relaxed) {
        return false;
    }
    match std::env::var(ROOM).as_deref() {
        Ok("for one") => place == Place::Card && made == 1,
        Ok("in the PC") => place == Place::Card,
        Ok("nowhere" | "never") => true,
        _ => false,
    }
}

fn a_session(room: &str) {
    let mut player = Player::on_its_own_screen();
    let card = || unsafe { player.host.device.GetDeviceRemovedReason() }.err().map_or(0, |lost| lost.code().0 as u32);
    let mut shown = Vec::new();
    for step in 1..=8 {
        if step == 5 {
            HAS_ROOM.store(true, Relaxed);
            std::thread::sleep(CARD_AGAIN * 2);
        }
        shown.push(player.plays());
        crate::host::idle();
        println!("{room}: image {step}: shown {:?}, the card {:#010x}", shown[step - 1], card());
        if card() != 0 {
            return;
        }
    }
    let nowhere = room == "nowhere";
    let (without, with) = shown.split_at(4);
    assert!(without.iter().all(|&(title, between)| title != nowhere && !(between && nowhere)), "{without:?}");
    assert!(with.iter().all(|&(title, _)| title) && with.iter().any(|&(_, between)| between), "{with:?}");
    assert_eq!(COUNTS[2].load(Relaxed), 0, "each buffer is written by the queue that shows it");
    println!("{room}: as it should");
}

fn a_session_without_room_for_long() {
    let mut player = Player::on_its_own_screen();
    let alive = || unsafe { player.host.device.GetDeviceRemovedReason() }.is_ok();
    let (began, mut in_vain) = (Instant::now(), 0);
    while !gives_up() {
        assert_eq!(player.plays(), (false, false), "nowhere to draw it");
        in_vain += 1;
        assert!(in_vain < 500, "the same image stays on screen for good: {in_vain} in vain in {:?}", began.elapsed());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(in_vain >= IN_VAIN_AT_LEAST && began.elapsed() >= IN_VAIN_FOR, "{in_vain} in vain in {:?}", began.elapsed());
    HAS_ROOM.store(true, Relaxed);
    for step in 1..=12 {
        assert_eq!(player.plays(), (true, false), "{step} images after the last one in vain, from the graphics queue");
        assert!(crate::host::swap_chain_queue().is_none() && alive());
        std::thread::sleep(Duration::from_millis(100));
    }
    crate::host::idle();
    assert_eq!((refused_now(), stopped(), held()), (Some(Refused::Queue), Some(Stopped::NoRoom), None));
    assert_eq!(COUNTS[2].load(Relaxed), 0, "each buffer is written by the queue that shows it");
    println!("never: as it should");
}

#[test]
fn a_card_without_room_for_long_shows_the_game_again_without_the_extra_image() {
    const NAME: &str = "a_card_without_room_for_long_shows_the_game_again_without_the_extra_image";
    if is_the_child() {
        return a_session_without_room_for_long();
    }
    let dir = a_folder("stand-ins-never");
    let output = a_player_s_process(module_path!(), NAME, &dir).env(ROOM, "never").output().expect("a process");
    let [told, why] = [&output.stdout, &output.stderr].map(|out| String::from_utf8_lossy(out).into_owned());
    assert!(told.contains("as it should"), "{told}\n{why}");
    assert_eq!(faults(&dir.join("layer.txt")), Vec::<String>::new(), "each queue writes its own buffers");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_card_without_room_never_has_a_buffer_written_by_another_queue() {
    const NAME: &str = "a_card_without_room_never_has_a_buffer_written_by_another_queue";
    if is_the_child() {
        return a_session(&std::env::var(ROOM).expect("where there is room"));
    }
    for (room, on) in [("for one", "1"), ("in the PC", "1"), ("nowhere", "1"), ("in the PC", "0")] {
        let dir = a_folder("stand-ins");
        let output = a_player_s_process(module_path!(), NAME, &dir).env(ROOM, room).env(SWITCH, on).output().expect("a process");
        let [told, why] = [&output.stdout, &output.stderr].map(|out| String::from_utf8_lossy(out).into_owned());
        told.lines().filter(|line| line.contains(room)).for_each(|line| println!("{SWITCH}={on}, {line}"));
        assert_eq!(told.contains("as it should"), on == "1", "{room}: {told}\n{why}");
        assert_eq!(format!("{told}{why}").to_ascii_lowercase().contains("0x887a002b"), on == "0", "{room}: {told}\n{why}");
        assert_eq!(faults(&dir.join("layer.txt")).is_empty(), on == "1", "{room}: {:?}", faults(&dir.join("layer.txt")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
