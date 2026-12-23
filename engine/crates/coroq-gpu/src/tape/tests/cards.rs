// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;
use std::process::Command;

use super::super::{Player, sends};
use super::super::record::LEAST_MB;
use super::{CARD, FOLDER, Has, ROLE, a_card, record, role};

const SIMULATED: &str = "COROQ_CARD_AS";
const LIMIT: &str = "COROQ_SENDS_ALONE_MS";
const PIECES: [(&str, &str); 2] = [("COROQ_ARC_COMMANDS", "1"), ("COROQ_ARC_LIST_UNITS", "4")];
const CUT: &str = "a title list goes on in another host list";
const WAVES_LEFT_FREE: (&str, &str) = ("COROQ_AMD_WAVE32", "0");
const LONGEST_MS: &str = "500";
const TOO_LONG: i32 = 40;

fn child(test: &str, role: &str, folder: &Path, with: &[(&str, &str)]) -> (Option<i32>, String) {
    let replacements = folder.join("no-replacement");
    std::fs::create_dir_all(&replacements).expect("an empty folder of replacements");
    let mut child = Command::new(std::env::current_exe().expect("test executable"));
    child.args(["--exact", &format!("tape::tests::cards::{test}"), "--include-ignored", "--nocapture", "--test-threads=1"]);
    child.env_remove(SIMULATED).env_remove(LIMIT).env_remove(CARD);
    child.env(ROLE, role).env(FOLDER, folder).env("COROQ_D3D12_DEBUG", "1").env("COROQ_SHADER_REPLACE", &replacements);
    let output = child.envs(with.iter().copied()).output().expect("run the test in a process of its own");
    let text = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    println!("{role} {with:?}: {text}");
    (output.status.code(), text)
}

fn recorded(test: &str, folder: &Path) {
    let (code, text) = child(test, "record", folder, &[("COROQ_D3D12_WARP", "1")]);
    assert!(code == Some(0) && text.contains("DONE"), "the recording: {code:?}");
}

fn in_a_folder(name: &str, with: impl FnOnce(&Path)) {
    let folder = std::env::temp_dir().join(format!("coroq-tape-cards-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder for the recording");
    with(&folder);
    std::fs::remove_dir_all(&folder).expect("the recording's folder");
}

fn play(folder: &Path) {
    a_card();
    let mut player = Player::open(folder, None).expect("a recording");
    player.prepare().expect("ready");
    println!("before the first frame: {:?}", sends());
    let mut unlike = Vec::new();
    for n in 0..player.frames() {
        let played = player.frame(n).expect("played");
        let plane = &played.planes[0];
        let likeness = plane.likeness().expect("a picture of the same shape");
        println!("frame {}: {:?}; {likeness}; {:?}", n + 1, plane.difference(), sends());
        if likeness.blocks_apart > 0 || likeness.near < 1.0 {
            unlike.push((n + 1, likeness));
        }
    }
    crate::host::host().expect("a card").log_messages();
    assert!(player.skipped().is_empty(), "{:?}", player.skipped());
    assert!(unlike.is_empty(), "{unlike:#?}");
}

fn played(test: &str, has: Has, cards: impl FnOnce(&Path)) {
    match role() {
        Some((role, folder)) if role == "record" => record(&folder, has, LEAST_MB),
        Some((_, folder)) => play(&folder),
        None => in_a_folder(test, |folder| {
            recorded(test, folder);
            cards(folder);
        }),
    }
}

#[test]
fn a_recording_is_played_as_the_card_of_another_maker_and_in_pieces() {
    const TEST: &str = "a_recording_is_played_as_the_card_of_another_maker_and_in_pieces";
    played(TEST, Has::Streams, |folder| {
        for card in ["rx6600", "b580"] {
            let with = [&PIECES[..], &[("COROQ_D3D12_WARP", "1"), (SIMULATED, card), WAVES_LEFT_FREE]].concat();
            let (code, text) = child(TEST, "play", folder, &with);
            assert!(code == Some(0) && text.contains(CUT), "{card}: {code:?}");
        }
        let alone = [&PIECES[..], &[("COROQ_D3D12_WARP", "1"), (LIMIT, "20000")]].concat();
        let (code, text) = child(TEST, "play", folder, &alone);
        assert!(code == Some(0) && text.contains(CUT) && text.contains("Some(Sends { lists: "), "each list alone: {code:?}");
        let hurried = [&PIECES[..], &[("COROQ_D3D12_WARP", "1"), (LIMIT, "1")]].concat();
        let (code, text) = child(TEST, "play", folder, &hurried);
        assert!(code == Some(TOO_LONG) && text.contains("nothing more is sent"), "a list over the limit ends it: {code:?}");
    });
}

fn on_a_card_of_this_pc(test: &str, has: Has) {
    played(test, has, |folder| {
        let card = std::env::var(CARD).expect("the number of the card, as 1002:73ff");
        let chosen = [(CARD, card.as_str()), ("COROQ_PREFERRED_PCI", &card), ("COROQ_RANKED_PROBES", "1"), (LIMIT, LONGEST_MS)];
        let (code, text) = child(test, "play", folder, &[&PIECES[..], &chosen].concat());
        assert!(code == Some(0) && text.contains(CUT), "{card}: {code:?}");
    });
}

#[test]
#[ignore = "runs on a graphics card of this PC, whose number COROQ_TEST_TAPE_CARD gives"]
fn a_recording_is_played_on_a_card_of_this_pc() {
    on_a_card_of_this_pc("a_recording_is_played_on_a_card_of_this_pc", Has::Nothing);
}

#[test]
#[ignore = "runs on a graphics card of this PC, whose number COROQ_TEST_TAPE_CARD gives"]
fn what_the_title_streams_is_played_on_a_card_of_this_pc() {
    on_a_card_of_this_pc("what_the_title_streams_is_played_on_a_card_of_this_pc", Has::Streams);
}
