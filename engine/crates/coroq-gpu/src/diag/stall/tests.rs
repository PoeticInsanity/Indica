// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::stand::Looks;
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};
use crate::submission::frame;

pub(super) static LEAPT_MS: AtomicU64 = AtomicU64::new(0);

static PLAYS: AtomicBool = AtomicBool::new(true);

static ENDED_AFTER_S: AtomicU64 = AtomicU64::new(u64::MAX);

const NIGHT_MS: u64 = 8 * 3600 * 1000;

fn the_run_ends(seconds: u64, _stall: &str) -> ! {
    ENDED_AFTER_S.store(seconds, Relaxed);
    loop {
        std::thread::park();
    }
}

fn ended() -> Option<u64> {
    Some(ENDED_AFTER_S.load(Relaxed)).filter(|&s| s != u64::MAX)
}

fn wait(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn a_night_asleep(counts: bool) {
    super::on_hang(the_run_ends);
    super::start();
    std::thread::spawn(|| {
        loop {
            if PLAYS.load(Relaxed) {
                frame::pass_for_test(1);
            }
            wait(5);
        }
    });
    wait(500);
    PLAYS.store(false, Relaxed);
    wait(300);
    assert_eq!(ended(), None);
    LEAPT_MS.fetch_add(NIGHT_MS, Relaxed);
    wait(700);
    if counts {
        let since = Instant::now();
        while ended().is_none() && since.elapsed() < Duration::from_secs(90) {
            wait(20);
        }
        assert!(ended().is_some_and(|s| s >= NIGHT_MS / 1000), "the night counts as a hang: {:?}", ended());
        return;
    }
    assert_eq!(ended(), None, "a PC that slept is no hang");
    PLAYS.store(true, Relaxed);
    wait(500);
    PLAYS.store(false, Relaxed);
    let since = Instant::now();
    let mut leapt_to = 0;
    while ended().is_none() && since.elapsed() < Duration::from_secs(90) {
        if super::COARSE_CLOCK_MS.load(Relaxed) >= leapt_to {
            LEAPT_MS.fetch_add(1000, Relaxed);
            leapt_to = super::read_clock_ms();
        }
        wait(20);
    }
    let hung = ended().expect("a game that begins no frame any more is still ended");
    println!("a game that hangs after a night asleep: ended once it stood {hung} s");
    assert!((30..200).contains(&hung), "{hung}");
}

#[test]
fn a_pc_that_slept_with_the_game_open_does_not_end_it() {
    const NAME: &str = "a_pc_that_slept_with_the_game_open_does_not_end_it";
    if is_the_child() {
        return a_night_asleep(super::stand::away_counts());
    }
    for counts in ["", "0"] {
        let output = a_process_for(module_path!(), NAME, false)
            .envs([("COROQ_HOST_DEVICE", "0"), ("COROQ_STALL_S", "1"), ("COROQ_HANG_S", "30"), ("COROQ_STALL_AWAY", counts)])
            .output()
            .expect("run the test in a process of its own");
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && said.contains("1 passed"), "COROQ_STALL_AWAY={counts:?}\n{said}");
        print!("{said}");
    }
}

#[test]
fn a_look_that_comes_seconds_late_is_time_away_unless_it_counts() {
    let mut looks = Looks::new(1_000, false);
    assert_eq!([1_100, 1_200, 6_199, 11_199, 11_299].map(|now| looks.away(now)), [None, None, None, Some(5_000), None]);
    assert_eq!(looks.away(11_299 + NIGHT_MS), Some(NIGHT_MS));
    assert_eq!(looks.away(11_000), None, "a clock that goes back is no time away");
    let mut looks = Looks::new(1_000, true);
    assert_eq!(looks.away(1_000 + NIGHT_MS), None);
}
