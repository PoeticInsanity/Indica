// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_hle::modules::storage::dstorage::watch::Flow;

use super::*;

fn seen(stops: &mut Stops, total: &mut u64, met: &[u64]) -> Vec<Seen> {
    met.iter()
        .map(|&met| {
            *total += met;
            stops.look(*total)
        })
        .filter(|seen| *seen != Seen::Nothing)
        .collect()
}

#[test]
fn a_stop_is_told_once_and_so_is_its_end() {
    let (mut stops, mut total) = (Stops::default(), 5_000);
    assert_eq!(seen(&mut stops, &mut total, &[13; 11]), []);
    assert_eq!(seen(&mut stops, &mut total, &[0, 1, 0, 0, 2]), []);
    assert_eq!(seen(&mut stops, &mut total, &[1]), [Seen::Stopped { stop: 1, met: 4, before: 130 }]);
    assert_eq!(seen(&mut stops, &mut total, &[0, 5, 0]), []);
    assert_eq!(seen(&mut stops, &mut total, &[70]), [Seen::Over { stop: 1, looks: 10 }]);
    assert_eq!(seen(&mut stops, &mut total, &[0; 40]), []);
    assert_eq!(seen(&mut stops, &mut total, &[13; 10]), []);
    assert_eq!(seen(&mut stops, &mut total, &[0; 6]), [Seen::Stopped { stop: 2, met: 0, before: 130 }]);
}

#[test]
fn a_place_with_few_changes_is_no_stop() {
    let (mut stops, mut total) = (Stops::default(), 0);
    assert_eq!(seen(&mut stops, &mut total, &[3; 60]), []);
    assert_eq!(seen(&mut stops, &mut total, &[0; 60]), []);
    assert_eq!(seen(&mut stops, &mut total, &[12, 0, 0, 1, 0].repeat(20)), []);
}

#[test]
fn only_so_many_stops_are_told() {
    let (mut stops, mut total) = (Stops::default(), 0);
    let told: Vec<Seen> = (0..40)
        .flat_map(|_| {
            let flowing = seen(&mut stops, &mut total, &[9; 11]);
            [flowing, seen(&mut stops, &mut total, &[0; 6])].concat()
        })
        .filter(|seen| matches!(seen, Seen::Stopped { .. }))
        .collect();
    assert_eq!(told.len(), TOLD_MOST as usize);
}

fn standing(id: u32, outside: &[&str], title: &[usize]) -> Standing {
    Standing {
        id,
        name: "loader".to_owned(),
        outside: outside.iter().map(|&place| place.to_owned()).collect(),
        title: title.to_vec(),
    }
}

#[test]
fn a_thread_is_told_again_only_from_another_place_of_the_title() {
    let mut threads = Threads::default();
    assert!(threads.moved(&standing(8, &["ntdll.dll+0x9d4e4"], &[0x15B_4AA0, 0x40])));
    assert!(threads.moved(&standing(9, &[], &[0x50])));
    assert!(!threads.moved(&standing(8, &["ntdll.dll+0x9d504"], &[0x15B_4AA0, 0x40])));
    assert!(threads.moved(&standing(9, &[], &[0x60])));
    assert!(!threads.moved(&standing(9, &[], &[0x60])));
}

#[test]
fn a_place_goes_from_the_last_call_to_the_first() {
    let waits = standing(8, &["ntdll.dll+0x9d4e4", "coroq-engine.exe+0x1230"], &[0x15B_4AA0, 0x40]);
    assert_eq!(place(&waits), "8 \"loader\" ntdll.dll+0x9d4e4 < coroq-engine.exe+0x1230 < title 0x15b4aa0 < 0x40");
    assert_eq!(place(&standing(9, &[], &[0x50])), "9 \"loader\" title 0x50");
    assert_eq!(place(&standing(9, &[], &[1; 40])).matches(" < ").count(), CALLS_MOST - 1);
}

#[test]
fn each_group_of_queues_says_who_sent_last() {
    let flow = Flow { class: 1, capacity: 256, waiting: 40, running: 6, oldest: Duration::from_millis(12), ..Flow::default() };
    let reads = Reads { flow, since: Duration::from_micros(640_250), thread: 4321 };
    assert_eq!(reads_standing(&[reads]), " reads1x256=40/6/12.0 last_sent=640.2 by=4321");
    assert_eq!(reads_standing(&[]), "");
}
